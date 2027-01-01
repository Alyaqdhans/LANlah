//! Encodes with libaom, in its mode for live pictures.

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_int, c_long, c_ulong};
use std::mem::MaybeUninit;
use std::thread;

use libaom_sys as aom;

use super::novelty::{Novelty, difference, glimpse};
use super::references::{KEPT, Plan, References};
use crate::codec::{Base, Content, Encode, Encoded, Image, Outlet, Recipe, VideoError};
use crate::convert::{Converter, Tables};
use crate::format::Format;
use crate::making::Maker;
use crate::picture::Colours;

/// Settings that every picture needs. Most of them do without tools that take more
/// time than live pictures have.
const LIVE: [(&CStr, &CStr); 19] = [
    (c"row-mt", c"1"),
    (c"aq-mode", c"3"),
    (c"deltaq-mode", c"0"),
    (c"enable-tpl-model", c"0"),
    (c"enable-order-hint", c"0"),
    (c"enable-obmc", c"0"),
    (c"enable-global-motion", c"0"),
    (c"enable-warped-motion", c"0"),
    (c"enable-ref-frame-mvs", c"0"),
    (c"enable-cfl-intra", c"0"),
    (c"enable-smooth-intra", c"0"),
    (c"enable-angle-delta", c"0"),
    (c"enable-filter-intra", c"0"),
    (c"coeff-cost-upd-freq", c"3"),
    (c"mode-cost-upd-freq", c"3"),
    (c"mv-cost-upd-freq", c"3"),
    // The colours of high definition television.
    (c"color-primaries", c"bt709"),
    (c"transfer-characteristics", c"bt709"),
    (c"matrix-coefficients", c"bt709"),
];

/// The finest step between two values, from 0 to 63. With a finer one, calm pictures take up to
/// ten times as many bits, and nobody sees the difference. Letters get a little more.
const FINEST: u32 = 15;
const FINEST_LETTERS: u32 = 10;

/// The coarsest one.
const COARSEST: u32 = 63;
/// When more than this share shows something else, a new start of letters is as small as a
/// repair, and a lot sharper.
const MOVED: f64 = 0.05;

/// Asks for a picture that does not build on others.
const START: c_long = aom::AOM_EFLAG_FORCE_KF as c_long;

/// Encodes with the processor.
pub(crate) struct Encoder {
    context: Box<aom::aom_codec_ctx_t>,
    settings: Box<aom::aom_codec_enc_cfg_t>,
    recipe: Recipe,
    references: References,
    /// What the pictures looked like that are kept, and when they were taken.
    glimpses: VecDeque<(u64, Vec<u8>)>,
    novelty: Novelty,
    converter: Converter,
    tables: Tables,
    outlet: Outlet,
    /// When the last picture was taken. Every one has to be later.
    time: Option<u64>,
    /// How long a picture is shown, in microseconds.
    length: c_ulong,
}

/// Turns the code of a call into a result.
pub(crate) fn check(
    context: &aom::aom_codec_ctx_t,
    code: aom::aom_codec_err_t,
) -> Result<(), VideoError> {
    if code == aom::AOM_CODEC_OK {
        return Ok(());
    }
    // SAFETY: The texts belong to the library, and one of them may be missing.
    let texts = unsafe {
        [
            aom::aom_codec_error(context),
            aom::aom_codec_error_detail(context),
        ]
        .map(|text| (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy()))
    };
    let texts: Vec<_> = texts.into_iter().flatten().collect();
    Err(VideoError::Broken(texts.join(": ")))
}

/// How little time a picture may take. Whatever is large gets the highest speed.
const fn speed(recipe: Recipe) -> u32 {
    match recipe.content {
        Content::Still => 9,
        Content::Lively if recipe.size.pixels() < 1_000_000 => 10,
        Content::Lively => 11,
    }
}

/// How coarse something may be that is entirely new. The finer it is, the longer it is on its way.
fn coarsest(recipe: Recipe) -> u32 {
    let (hurried, patient, patience) = match recipe.content {
        // Letters that nobody can read are of no use to anybody.
        Content::Still => (50.0, 40.0, 0.5),
        Content::Lively => (55.0, 40.0, 1.0),
    };
    let share = (recipe.patience.as_secs_f32() / patience).min(1.0);
    (hurried + (patient - hurried) * share) as u32
}

/// Threads and columns that are encoded at the same time (as a power of two).
fn share(recipe: Recipe) -> (u32, u32) {
    let cores = thread::available_parallelism().map_or(1, |count| count.get() as u32);
    let useful = match recipe.full.pixels() {
        0..400_000 => 1,
        400_000..1_000_000 => 2,
        _ => 4,
    };
    // Others need the processor as well.
    let threads = useful.min(cores / 2).max(1);
    (threads, threads.ilog2().min(1))
}

impl Encoder {
    pub(crate) fn new(recipe: Recipe, outlet: Outlet) -> Result<Self, VideoError> {
        let colours = match recipe.content {
            Content::Still => Colours::Full,
            Content::Lively => Colours::Shared,
        };
        // SAFETY: This only returns a table that belongs to the library.
        let interface = unsafe { aom::aom_codec_av1_cx() };
        let mut settings = MaybeUninit::uninit();
        // SAFETY: Fills in all settings unless it fails.
        let code = unsafe {
            let usage = aom::AOM_USAGE_REALTIME;
            aom::aom_codec_enc_config_default(interface, settings.as_mut_ptr(), usage)
        };
        if code != aom::AOM_CODEC_OK {
            return Err(VideoError::Unsupported("no live pictures".to_owned()));
        }
        // SAFETY: See above.
        let mut settings = Box::new(unsafe { settings.assume_init() });
        let (threads, columns) = share(recipe);
        settings.g_threads = threads;
        settings.g_profile = u32::from(colours == Colours::Full);
        settings.g_w = recipe.size.width;
        settings.g_h = recipe.size.height;
        if recipe.content == Content::Lively {
            // Then they can become larger without beginning anew. Letters never become smaller.
            settings.g_forced_max_frame_width = recipe.full.width;
            settings.g_forced_max_frame_height = recipe.full.height;
        }
        settings.g_timebase.num = 1;
        settings.g_timebase.den = 1_000_000;
        settings.g_pass = aom::AOM_RC_ONE_PASS;
        settings.g_lag_in_frames = 0;
        // Only pictures that somebody asks for stand alone.
        settings.kf_mode = aom::AOM_KF_DISABLED;
        settings.rc_end_usage = aom::AOM_CBR;
        settings.rc_target_bitrate = kilobits(recipe.bits);
        settings.rc_min_quantizer = match recipe.content {
            Content::Still => FINEST_LETTERS,
            Content::Lively => FINEST,
        };
        settings.rc_max_quantizer = COARSEST;
        settings.rc_undershoot_pct = 50;
        settings.rc_overshoot_pct = 50;
        // In milliseconds.
        settings.rc_buf_initial_sz = 600;
        settings.rc_buf_optimal_sz = 600;
        settings.rc_buf_sz = 1000;

        let mut context = Box::new(MaybeUninit::<aom::aom_codec_ctx_t>::zeroed());
        // SAFETY: The library copies the settings. After a failure, there is
        // nothing to give back.
        let mut context = unsafe {
            let version = aom::AOM_ENCODER_ABI_VERSION as i32;
            let place = context.as_mut_ptr();
            let code =
                aom::aom_codec_enc_init_ver(place, interface, &raw const *settings, 0, version);
            let context = context.assume_init();
            check(&context, code)?;
            context
        };
        let tuning = match recipe.content {
            Content::Still => c"screen",
            Content::Lively => c"default",
        };
        let number = |value: u32| CString::new(value.to_string()).unwrap_or_default();
        let (speed, columns) = (number(speed(recipe)), number(columns));
        let own = [
            (c"cpu-used", speed.as_c_str()),
            (c"tune-content", tuning),
            (c"tile-columns", columns.as_c_str()),
            // A picture that changes completely may take this many times the room
            // of an average one. The next ones make it better.
            (c"max-intra-rate", c"600"),
            (c"max-inter-rate", c"600"),
        ];
        for (name, value) in own.into_iter().chain(LIVE) {
            // SAFETY: Both texts outlive the call.
            let code = unsafe {
                aom::aom_codec_set_option(&raw mut *context, name.as_ptr(), value.as_ptr())
            };
            if let Err(error) = check(&context, code) {
                tracing::debug!(?name, %error, "the encoder does not know this");
            }
        }
        Ok(Self {
            context,
            settings,
            recipe,
            references: References::new(recipe.size),
            glimpses: VecDeque::new(),
            novelty: Novelty::default(),
            converter: Converter::default(),
            tables: Tables::new(recipe.size, colours),
            outlet,
            time: None,
            length: length(recipe.rate as f32),
        })
    }

    /// Whether so much has moved since a picture was taken that it is of no use.
    fn has_moved(&self, since: u64) -> bool {
        let mut glimpses = self.glimpses.iter();
        let before = glimpses.find(|(time, _)| *time == since);
        before.is_some_and(|(_, before)| difference(self.novelty.seen(), before) > MOVED)
    }

    /// Looks at the picture in the tables. If it shows something entirely new, it must not become
    /// too coarse.
    fn look(&mut self, time: u64) -> Result<(), VideoError> {
        let picture = glimpse(&self.tables.brightness, self.tables.size.width as usize);
        let coarsest = if self.novelty.look(time, self.recipe.content, picture) {
            coarsest(self.recipe)
        } else {
            COARSEST
        };
        if std::mem::replace(&mut self.settings.rc_max_quantizer, coarsest) == coarsest {
            return Ok(());
        }
        self.configure()
    }

    /// Tells the library about other settings.
    fn configure(&mut self) -> Result<(), VideoError> {
        // SAFETY: The library copies the settings.
        let code = unsafe {
            aom::aom_codec_enc_config_set(&raw mut *self.context, &raw const *self.settings)
        };
        check(&self.context, code)
    }

    /// Decides what the picture in the tables builds on, and tells the library. Returns that, and
    /// whether nothing will build on this one.
    fn plan(&mut self, time: u64, wish: Base) -> Result<(Base, bool), VideoError> {
        let is_text = self.recipe.content == Content::Still;
        let wish = match wish {
            Base::Kept(since) if is_text && self.has_moved(since) => Base::Nothing,
            wish => wish,
        };
        let Plan {
            mut references,
            base,
            is_spare,
        } = self.references.plan(time, wish, self.recipe.has_spares);
        // SAFETY: The library copies what it is told.
        let code = unsafe {
            let name = aom::AV1E_SET_SVC_REF_FRAME_CONFIG as c_int;
            aom::aom_codec_control(&raw mut *self.context, name, &raw mut references)
        };
        check(&self.context, code)?;
        let kept = self.references.kept();
        self.glimpses
            .retain(|(time, _)| kept.contains(&Some(*time)));
        if is_text && kept.contains(&Some(time)) {
            let glimpse = self.novelty.seen().to_vec();
            self.glimpses.push_back((time, glimpse));
        }
        Ok((base, is_spare))
    }

    /// Hands over whatever is ready.
    fn deliver(&mut self, base: Base, is_spare: bool) {
        debug_assert!(self.glimpses.len() <= KEPT);
        let mut place = std::ptr::null();
        loop {
            // SAFETY: What it returns stays valid until the next picture is
            // encoded, and it says which part of it is there.
            let Some(packet) = (unsafe {
                aom::aom_codec_get_cx_data(&raw mut *self.context, &raw mut place).as_ref()
            }) else {
                return;
            };
            if packet.kind != aom::AOM_CODEC_CX_FRAME_PKT {
                continue;
            }
            // SAFETY: As above.
            let (data, frame) = unsafe {
                let frame = packet.data.frame;
                let data = std::slice::from_raw_parts(frame.buf.cast::<u8>(), frame.sz);
                (data, frame)
            };
            (self.outlet)(Encoded {
                format: Format::Av1,
                data: data.to_vec().into(),
                base,
                is_spare,
                kept: self.references.kept(),
                time: frame.pts as u64,
                size: self.recipe.size,
            });
        }
    }
}

/// How long a picture is shown, in microseconds. This decides how large it may be.
fn length(rate: f32) -> c_ulong {
    (1e6 / rate.max(1.0)) as c_ulong
}

const fn kilobits(bits: u32) -> u32 {
    if bits < 1000 { 1 } else { bits / 1000 }
}

impl Encode for Encoder {
    fn maker(&self) -> Option<Maker> {
        Some(Maker::Processor("libaom"))
    }

    fn encode(&mut self, image: Image<'_>, time: u64, wish: Base) -> Result<bool, VideoError> {
        self.converter.take(image, &mut self.tables)?;
        let time = self.time.map_or(time, |last| time.max(last + 1));
        self.time = Some(time);
        self.look(time)?;
        let (base, is_spare) = self.plan(time, wish)?;

        let tables = &mut self.tables;
        let width = tables.size.width as i32;
        let half = tables.colours.count(tables.size).width as i32;
        let format = match tables.colours {
            Colours::Shared => aom::AOM_IMG_FMT_I420,
            Colours::Full => aom::AOM_IMG_FMT_I444,
        };
        let mut picture = MaybeUninit::uninit();
        let flags = if base == Base::Nothing { START } else { 0 };
        // SAFETY: The tables are as large as the format says, and they outlive
        // the calls. The library copies them.
        let code = unsafe {
            let first = tables.brightness.as_mut_ptr();
            let size = tables.size;
            if aom::aom_img_wrap(
                picture.as_mut_ptr(),
                format,
                size.width,
                size.height,
                1,
                first,
            )
            .is_null()
            {
                return Err(VideoError::Broken("no room for a picture".to_owned()));
            }
            let mut picture = picture.assume_init();
            picture.planes = [first, tables.blue.as_mut_ptr(), tables.red.as_mut_ptr()];
            picture.stride = [width, half, half];
            aom::aom_codec_encode(
                &raw mut *self.context,
                &raw const picture,
                time as i64,
                self.length,
                flags,
            )
        };
        check(&self.context, code)?;
        self.deliver(base, is_spare);
        Ok(true)
    }

    fn adapt(&mut self, recipe: Recipe) -> Result<bool, VideoError> {
        let (known, most) = (self.recipe, &self.settings);
        let is_new = recipe.size != known.size;
        let has_room = recipe.size.width <= most.g_forced_max_frame_width
            && recipe.size.height <= most.g_forced_max_frame_height;
        if recipe.content != known.content
            || is_new && !(has_room && self.references.resize(recipe.size))
        {
            return Ok(false);
        }
        let bits = known.bits;
        self.recipe = Recipe { bits, ..recipe };
        if is_new {
            (self.settings.g_w, self.settings.g_h) = (recipe.size.width, recipe.size.height);
            self.configure()?;
            // SAFETY: A speed is a number.
            let code = unsafe {
                let name = aom::AOME_SET_CPUUSED as c_int;
                let speed = speed(recipe).cast_signed();
                aom::aom_codec_control(&raw mut *self.context, name, speed)
            };
            check(&self.context, code)?;
            self.tables = Tables::new(recipe.size, self.tables.colours);
        }
        Ok(true)
    }

    fn set_budget(&mut self, bits: u32, rate: f32) -> Result<(), VideoError> {
        self.length = length(rate);
        if kilobits(bits) == self.settings.rc_target_bitrate {
            return Ok(());
        }
        self.recipe.bits = bits;
        self.settings.rc_target_bitrate = kilobits(bits);
        self.configure()
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: Nothing uses it afterwards.
        unsafe { aom::aom_codec_destroy(&raw mut *self.context) };
    }
}
