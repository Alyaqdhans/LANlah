//! Encodes on the graphics adapter, through Media Foundation.
//!
//! Encoders of graphics adapters say by themselves when they want a picture and
//! when one is ready. A thread listens to them, so an encoded picture leaves the
//! moment it is done, no matter when the next one is taken.

use std::mem::ManuallyDrop;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lanlah_punctual::Turn;
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_VIDEO_ENCODER, ID3D11Texture2D,
    ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter1;
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncVideoForceKeyFrame, ICodecAPI, IMFMediaEventGenerator, IMFSample, IMFShutdown,
    IMFTransform, MEError, METransformDrainComplete, METransformHaveOutput, METransformNeedInput,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_EVENT_TYPE, MF_LOW_LATENCY, MF_TRANSFORM_ASYNC_UNLOCK,
    MFSampleExtension_CleanPoint, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
};
use windows::core::Interface;

use super::direct::{self, Direct, Skill};
use super::gpu::{Gpu, Texture};
use super::header::Header;
use super::press::Press;
use super::scaler::Scaler;
use super::{Free, foundation, number, tuning};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::card::{self, Card};
use crate::codec::VideoError;
use crate::codec::{self, Base, Content, Encode, Encoded, Image, KEPT, Outlet, Recipe};
use crate::fidelity::EncodedBy;
use crate::format::{Format, Formats};
use crate::making::Maker;
use crate::picture::{Pixels, Size};
use crate::ration::{COARSEST, Kind, Ration};
use crate::units;

/// Pictures that can be with the encoder at the same time.
const PICTURES: usize = 4;
/// How long a picture waits for a busy encoder before it is left out.
const PATIENCE: Duration = Duration::from_millis(30);
/// How long an encoder may take to hand over what it still has.
const FAREWELL: Duration = Duration::from_millis(300);
/// How long an encoder needs to get used to another budget. If it changes more often than that,
/// some of them use a lot more.
const SETTLES: Duration = Duration::from_millis(1500);
/// How long an encoder may take to begin.
const WARM_UP: Duration = Duration::from_millis(250);
/// How coarse a picture is in two tries that nobody sees. They say how large such pictures are, and
/// whether an encoder does what it is told: then the second one is a lot larger, unless there is
/// next to nothing in it.
const TRIES: [u32; 2] = [42, 35];
const LARGER: usize = 5;
const NOTHING: usize = 3000;
/// All times are so many microseconds later for the encoder, so that there can be something
/// before the first picture.
const SHIFT: u64 = 1_000_000;
/// Two times are the same if they differ by less than this, in units of the system. Pictures are
/// a lot further apart.
const SAME: u64 = 1000;
/// If there is so much time between two pictures, nobody has to do without any.
const SLOW: i64 = 500_000;

/// How the system counts time: in units of 100 nanoseconds.
const fn ticks(time: u64) -> i64 {
    ((time + SHIFT) * 10) as i64
}

/// The other way round.
const fn moment(ticks: i64) -> u64 {
    (ticks / 10) as u64 - SHIFT
}

/// Encodes with the graphics adapter that the pictures are on, or with another one if that cannot
/// do it.
pub(crate) struct Encoder {
    plan: Plan,
    inner: Option<Machine>,
    /// One that is not ready yet.
    making: Option<Making>,
    /// Whatever is not on the adapter that encodes goes here first, and through this one if it is
    /// on another adapter.
    desk: Option<Texture>,
    press: Option<Press>,
}

/// Makes an encoder, and returns how it went.
type Making = JoinHandle<Free<(Plan, Result<Machine, VideoError>)>>;

/// Everything that is needed to make an encoder.
#[derive(Clone)]
struct Plan {
    recipe: Recipe,
    formats: Formats,
    outlet: Outlet,
    /// The adapter that the pictures are on. They may also be in memory.
    home: Option<Arc<Gpu>>,
    /// Whether an encoder that hears how coarse every picture has to be did something else.
    is_deaf: bool,
    /// Whether nothing else will do than the interface of whoever made the adapter.
    is_own: bool,
}

/// An adapter, and how much memory of its own it has.
fn about(adapter: &IDXGIAdapter1) -> (Card, u64) {
    // SAFETY: A plain call.
    let about = unsafe { adapter.GetDesc1() }.unwrap_or_default();
    let card = Card {
        vendor: about.VendorId,
        device: about.DeviceId,
    };
    (card, about.DedicatedVideoMemory as u64)
}

/// The card that should encode instead of the first one of the computer, if there is one.
pub(super) fn better_card() -> Option<Card> {
    let cards: Vec<_> = Gpu::all().ok()?.map(|adapter| about(&adapter)).collect();
    let place = card::pick(&cards, Some(0), card::wish(), has_power())?;
    cards.get(place).map(|(card, _)| *card)
}

/// Whether the computer does not run on its battery. Nobody knows about most of those without one.
fn has_power() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: It writes into the one that is there.
    let is_known = unsafe { GetSystemPowerStatus(&raw mut status) }.is_ok();
    !is_known || status.ACLineStatus != 0
}

/// The adapter that a picture is on.
const fn home<'a>(image: &Image<'a>) -> Option<&'a Arc<Gpu>> {
    match image {
        Image::Texture(texture) => Some(&texture.gpu),
        Image::Memory(_) => None,
    }
}

impl Plan {
    /// Whether it is for pictures that are here.
    fn is_for(&self, home: Option<&Arc<Gpu>>) -> bool {
        match (&self.home, home) {
            (Some(known), Some(home)) => Arc::ptr_eq(known, home),
            (known, home) => known.is_none() && home.is_none(),
        }
    }

    /// Makes an encoder that knows already how large pictures like this one get.
    fn prepare(&mut self, model: Option<&Texture>, time: u64) -> Result<Machine, VideoError> {
        let mut inner = self.start(time)?;
        if let Some(model) = model.filter(|model| Arc::ptr_eq(&model.gpu, inner.gpu()))
            && let Machine::Usual(usual) = &mut inner
            && !usual.prepare(model)?
        {
            drop(inner);
            inner = self.give_up(time)?;
        }
        Ok(inner)
    }

    /// The last encoder did not do what it was told, so another one decides everything itself.
    fn give_up(&mut self, time: u64) -> Result<Machine, VideoError> {
        tracing::debug!("an encoder does not do what it is told");
        self.is_deaf = true;
        self.start(time)
    }

    /// The first encoder that works. The first picture is taken at this time.
    fn start(&self, time: u64) -> Result<Machine, VideoError> {
        let mut problem = VideoError::Unsupported("there is no encoder".to_owned());
        if let Some(adapter) = self.better()? {
            let result = Gpu::open(&adapter).and_then(|gpu| self.start_on(&gpu, time));
            match result {
                Ok(inner) => return Ok(inner),
                Err(error) => problem = error,
            }
        }
        if let Some(gpu) = &self.home {
            match self.start_on(gpu, time) {
                Ok(inner) => return Ok(inner),
                Err(error) => problem = error,
            }
        }
        // Not every adapter can encode, and some only do if they are the first one of the
        // computer. To carry pictures to another one is a lot less work than to encode them.
        for adapter in Gpu::all()? {
            let is_home = |home: &Arc<Gpu>| home.is_same(&adapter);
            if self.home.as_ref().is_some_and(is_home) || !self.can_encode(&adapter) {
                continue;
            }
            let result = Gpu::open(&adapter).and_then(|gpu| self.start_on(&gpu, time));
            match result {
                Ok(inner) => return Ok(inner),
                Err(error) => problem = error,
            }
        }
        Err(problem)
    }

    /// Another adapter than the one with the pictures, if the user wants that one or if it is a
    /// lot stronger, which mostly means that everything looks better.
    fn better(&self) -> Result<Option<IDXGIAdapter1>, VideoError> {
        let mut all: Vec<_> = Gpu::all()?.collect();
        all.retain(|adapter| self.can_encode(adapter));
        let is_home = |adapter: &IDXGIAdapter1| {
            let home = self.home.as_ref();
            home.is_some_and(|home| home.is_same(adapter))
        };
        let home = all.iter().position(is_home);
        let cards: Vec<_> = all.iter().map(about).collect();
        let place = card::pick(&cards, home, card::wish(), has_power());
        Ok(place.map(|place| all.swap_remove(place)))
    }

    /// Whether an adapter says that it has an encoder.
    fn can_encode(&self, adapter: &IDXGIAdapter1) -> bool {
        // SAFETY: A plain call.
        let Ok(description) = (unsafe { adapter.GetDesc1() }) else {
            return false;
        };
        if direct::is_known(description.VendorId) {
            // It has one of its own, even where the system does not find any.
            return true;
        }
        let adapter = description.AdapterLuid;
        self.formats.iter().any(|format| {
            let encoders = foundation::encoders(adapter, format);
            !has_refused(adapter, format) && encoders.is_ok_and(|encoders| !encoders.is_empty())
        })
    }

    /// The encoder of an adapter, in the newest format that works.
    fn start_on(&self, gpu: &Arc<Gpu>, time: u64) -> Result<Machine, VideoError> {
        if let Some(own) = self.start_own(gpu) {
            return Ok(own);
        }
        let mut problem = VideoError::Unsupported("there is no encoder".to_owned());
        if self.is_own {
            return Err(problem);
        }
        for (format, is_told) in self.formats.iter().flat_map(|format| {
            // Nobody has tried out yet which steps there are in the newest format.
            let can_be_told = format != Format::Av1 && !self.is_deaf;
            [(format, can_be_told), (format, false)]
                .into_iter()
                .skip(usize::from(!can_be_told))
        }) {
            let outlet = Arc::clone(&self.outlet);
            match Inner::new(gpu, self.recipe, format, is_told, time, outlet) {
                Ok(inner) => {
                    let (adapter, name) = (&gpu.name, format.name());
                    let recipe = self.recipe;
                    tracing::debug!(%adapter, name, is_told, ?recipe, "an adapter encodes");
                    return Ok(Machine::Usual(Box::new(inner)));
                }
                Err(error) => {
                    let (adapter, name) = (&gpu.name, format.name());
                    tracing::debug!(%adapter, name, is_told, %error, "no encoder");
                    problem = error;
                }
            }
        }
        Err(problem)
    }
}

impl Plan {
    /// The encoder of an adapter through the interface of whoever made it, in the newest format
    /// that works like that. It is only used once it has shown what it can.
    fn start_own(&self, gpu: &Arc<Gpu>) -> Option<Machine> {
        for format in self.formats.iter() {
            let recipe = match direct::skill(gpu, format) {
                Skill::Nothing => continue,
                Skill::Plain => Recipe {
                    has_spares: false,
                    ..self.recipe
                },
                Skill::Everything => self.recipe,
            };
            let (adapter, name) = (&gpu.name, format.name());
            match Direct::new(gpu, recipe, format, Arc::clone(&self.outlet)) {
                Ok(own) => {
                    tracing::debug!(%adapter, name, ?recipe, "an adapter encodes its own way");
                    return Some(Machine::Direct(Box::new(own)));
                }
                Err(error) => tracing::info!(%adapter, name, %error, "it does not go its own way"),
            }
        }
        None
    }
}

/// Loads whatever the first encoder needs, elsewhere and only once. That takes half a second, and
/// three seconds next to a game that keeps the whole processor busy.
pub(crate) fn warm_up() {
    static ONCE: Once = Once::new();
    let work = || {
        let size = Size::new(640, 360);
        let mut plan = Plan {
            recipe: Recipe {
                size,
                full: size,
                rate: 30,
                bits: 1_000_000,
                most: 1_000_000,
                content: Content::Lively,
                by: EncodedBy::Adapter,
                has_spares: false,
                patience: Duration::ZERO,
            },
            formats: codec::known_formats(),
            outlet: Arc::new(drop),
            home: Gpu::usual().ok(),
            is_deaf: false,
            is_own: false,
        };
        if let Err(error) = plan.prepare(None, 0) {
            tracing::debug!(%error, "no adapter will encode");
        }
    };
    ONCE.call_once(|| {
        let thread = thread::Builder::new().name("warm-up".to_owned());
        // Otherwise, whoever shows something waits for it.
        drop(thread.spawn(work));
    });
}

impl Encoder {
    pub(crate) fn new(recipe: Recipe, formats: Formats, outlet: Outlet) -> Self {
        Self {
            plan: Plan {
                recipe,
                formats,
                outlet,
                home: None,
                is_deaf: false,
                is_own: false,
            },
            inner: None,
            making: None,
            desk: None,
            press: None,
        }
    }

    /// One that only works through the interface of whoever made the adapter.
    pub(super) fn own(recipe: Recipe, formats: Formats, outlet: Outlet) -> Self {
        let mut encoder = Self::new(recipe, formats, outlet);
        encoder.plan.is_own = true;
        encoder
    }

    /// Gives a picture to an encoder, no matter where it is.
    fn give(
        &mut self,
        inner: &mut Machine,
        image: Image<'_>,
        time: u64,
        wish: Base,
    ) -> Result<Answer, VideoError> {
        let gpu = Arc::clone(inner.gpu());
        let desk = match image {
            Image::Texture(texture) if inner.reaches(texture) => {
                return inner.encode(texture, time, wish);
            }
            Image::Texture(texture) => {
                // There is less to carry if it has the right size already.
                let size = self.plan.recipe.size;
                let press = match self.press.take() {
                    Some(press) if press.fits(texture, size) => press,
                    _ => Press::new(texture, size)?,
                };
                let desk = press.run(texture, |pixels| self.put(&gpu, pixels))??;
                self.press = Some(press);
                desk
            }
            Image::Memory(pixels) => self.put(&gpu, &pixels)?,
        };
        let result = inner.encode(&desk, time, wish);
        self.desk = Some(desk);
        result
    }

    /// Brings a picture from memory to an adapter.
    fn put(&mut self, gpu: &Arc<Gpu>, pixels: &Pixels<'_>) -> Result<Texture, VideoError> {
        let is_right = |desk: &Texture| desk.size == pixels.size && Arc::ptr_eq(&desk.gpu, gpu);
        let desk = match self.desk.take().filter(is_right) {
            Some(desk) => desk,
            None => Texture::new(Arc::clone(gpu), pixels.size)?,
        };
        desk.upload(pixels);
        Ok(desk)
    }

    /// With this, LANlah decides itself how large every picture is, if the encoder allows that.
    fn ration(&self) -> Option<MutexGuard<'_, Ration>> {
        match self.inner.as_ref()? {
            Machine::Usual(inner) => inner.ration(),
            Machine::Direct(_) => None,
        }
    }

    /// The encoder that shares the bits itself among all pictures there could be, with as many as
    /// that makes if there are only `rate` of them.
    fn share(&self, bits: u32, rate: f32) -> u32 {
        let share = self.plan.recipe.rate as f32 / rate.max(1.0);
        (f64::from(bits) * f64::from(share.max(1.0))) as u32
    }
}

impl Encode for Encoder {
    fn maker(&self) -> Option<Maker> {
        let gpu = self.inner.as_ref()?.gpu();
        Some(Maker::Adapter(Arc::clone(&gpu.name)))
    }

    fn is_ready(&mut self, image: Image<'_>, time: u64) -> Result<bool, VideoError> {
        let home = home(&image);
        if self.inner.is_some() && self.plan.is_for(home) {
            return Ok(true);
        }
        if let Some(making) = self.making.take() {
            if !making.is_finished() {
                self.making = Some(making);
                return Ok(false);
            }
            let broken = |_| VideoError::Broken("nobody has made the encoder".to_owned());
            let Free((plan, inner)) = making.join().map_err(broken)?;
            // Otherwise, the pictures come from somewhere else by now.
            if plan.is_for(home) {
                self.plan.is_deaf = plan.is_deaf;
                self.plan.home = plan.home;
                let mut inner = inner?;
                inner.set_patience(self.plan.recipe)?;
                self.inner = Some(inner);
                return Ok(true);
            }
        }
        let mut plan = self.plan.clone();
        plan.home = home.cloned();
        let model = match image {
            Image::Texture(texture) => Some(texture.clone()),
            Image::Memory(_) => None,
        };
        let work = Free((plan, model));
        let make = move || {
            Turn::Early.take();
            let work = work;
            let Free((mut plan, model)) = work;
            let inner = plan.prepare(model.as_ref(), time);
            Free((plan, inner))
        };
        let thread = thread::Builder::new().name("maker".to_owned());
        let making = thread.spawn(make);
        self.making = Some(making.map_err(|error| VideoError::Broken(error.to_string()))?);
        Ok(false)
    }

    fn encode(&mut self, image: Image<'_>, time: u64, wish: Base) -> Result<bool, VideoError> {
        let home = home(&image);
        let mut inner = match self.inner.take() {
            Some(inner) if self.plan.is_for(home) => inner,
            other => {
                drop(other);
                self.plan.home = home.cloned();
                self.plan.start(time)?
            }
        };
        let mut answer = self.give(&mut inner, image, time, wish)?;
        if answer == Answer::Deaf {
            drop(inner);
            inner = self.plan.give_up(time)?;
            answer = self.give(&mut inner, image, time, wish)?;
        }
        self.inner = Some(inner);
        Ok(answer == Answer::Taken)
    }

    fn adapt(&mut self, recipe: Recipe) -> Result<bool, VideoError> {
        // With fewer pictures, every single one gets more bits, see below.
        let known = self.plan.recipe;
        let mut is_possible = recipe.size == known.size && recipe.rate <= known.rate;
        if is_possible && let Some(Machine::Direct(own)) = &mut self.inner {
            // The others make spare pictures all the time.
            is_possible = own.set_spares(recipe.has_spares);
        }
        if is_possible && recipe.patience != known.patience {
            self.plan.recipe.patience = recipe.patience;
            if let Some(inner) = &mut self.inner {
                inner.set_patience(self.plan.recipe)?;
            }
        }
        Ok(is_possible)
    }

    fn set_budget(&mut self, bits: u32, rate: f32) -> Result<(), VideoError> {
        let ration = self.ration();
        if ration
            .map(|mut ration| ration.set_budget(bits, rate))
            .is_some()
        {
            self.plan.recipe.bits = bits;
            return Ok(());
        }
        // Encoders share the bits among all pictures there could be, and that number
        // cannot be changed any more.
        let bits = self.share(bits, rate);
        self.plan.recipe.bits = bits;
        match &mut self.inner {
            Some(Machine::Usual(inner)) => tuning::budget(&inner.api, bits)?,
            Some(Machine::Direct(own)) => own.adapt(bits, self.plan.recipe.patience)?,
            None => {}
        }
        Ok(())
    }

    fn demand(&self) -> Option<f64> {
        let bits = match self.inner.as_ref()? {
            Machine::Usual(inner) => inner.ration()?.demand()?,
            Machine::Direct(own) => own.demand()?,
        };
        Some(f64::from(bits) / self.plan.recipe.size.pixels() as f64)
    }

    fn is_owing(&self) -> bool {
        match &self.inner {
            Some(Machine::Usual(inner)) => inner.must_start || inner.shared.news().is_owing,
            Some(Machine::Direct(_)) | None => false,
        }
    }

    fn settles(&self) -> Duration {
        let is_quick = matches!(self.inner, Some(Machine::Direct(_)));
        if is_quick || self.ration().is_some() {
            Duration::ZERO
        } else {
            SETTLES
        }
    }
}

/// Takes encoded pictures out of an encoder.
struct Exit {
    transform: IMFTransform,
    stream: u32,
    format: Format,
    size: Size,
    header: Header,
    outlet: Outlet,
    /// Whether there was a start already. Nobody can do anything with what comes before it.
    has_begun: bool,
    /// Who wants to know how large pictures are.
    ration: Option<Arc<Mutex<Ration>>>,
    shared: Arc<Shared>,
}

impl Exit {
    /// Takes the next picture out.
    fn take(&mut self) -> Result<(), VideoError> {
        // SAFETY: Everything that is lent to the encoder outlives the calls, and
        // what it returns is released exactly once.
        unsafe {
            let info = self.transform.GetOutputStreamInfo(self.stream)?;
            let brings_own = info.dwFlags as i32
                & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0)
                != 0;
            let sample = if brings_own {
                None
            } else {
                let room = foundation::room(info.cbSize.max(1 << 20) as usize)?;
                Some(foundation::sample(&room)?)
            };
            let mut data = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: self.stream,
                pSample: ManuallyDrop::new(sample),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            let result = self.transform.ProcessOutput(0, &mut data, &raw mut status);
            let sample = ManuallyDrop::take(&mut data[0].pSample);
            ManuallyDrop::drop(&mut data[0].pEvents);
            match result {
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    // It says once more that there is a picture afterwards.
                    let kind = self.transform.GetOutputAvailableType(self.stream, 0)?;
                    self.transform.SetOutputType(self.stream, &kind, 0)?;
                    self.header.learn(tuning::description(&kind));
                    return Ok(());
                }
                other => other?,
            }
            sample.map_or(Ok(()), |sample| self.hand_over(&sample))
        }
    }

    fn hand_over(&mut self, sample: &IMFSample) -> Result<(), VideoError> {
        // SAFETY: Plain calls.
        let (is_start, time, buffer) = unsafe {
            (
                sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0,
                sample.GetSampleTime()?,
                sample.ConvertToContiguousBuffer()?,
            )
        };
        let data = foundation::read(&buffer, |data| {
            if is_start {
                self.header.complete(data)
            } else {
                data.to_vec()
            }
        })?;
        if self.shared.news().is_secret(time, data.len()) {
            return Ok(());
        }
        self.has_begun |= is_start;
        if let Some(ration) = &self.ration {
            let mut ration = ration.lock().unwrap_or_else(PoisonError::into_inner);
            if !self.has_begun {
                ration.lose(moment(time));
            } else if ration.learn(moment(time), data.len()) {
                tracing::debug!(bytes = data.len(), "a picture is far too large");
                self.has_begun = false;
                self.shared.news().is_owing = true;
            }
        }
        if !self.has_begun {
            return Ok(());
        }
        let is_spare = !is_start && units::is_spare(self.format, units::units(&data));
        (self.outlet)(Encoded {
            format: self.format,
            data: data.into(),
            base: if is_start { Base::Nothing } else { Base::Last },
            is_spare,
            kept: [None; KEPT],
            time: moment(time),
            size: self.size,
        });
        Ok(())
    }
}

/// What the thread that listens to an encoder knows.
#[derive(Default)]
struct News {
    /// Pictures the encoder wants to have.
    wanted: u32,
    /// The times of those inside that nobody should see, and how large the last one was.
    secret: Vec<i64>,
    tried: usize,
    /// Whether nobody got the last picture, because it was far too large.
    is_owing: bool,
    /// Set when it has nothing more to say.
    is_over: bool,
    error: Option<VideoError>,
}

impl News {
    /// Whether nobody should see the picture with this time, which has so many bytes.
    fn is_secret(&mut self, time: i64, bytes: usize) -> bool {
        let is_it = |secret: &i64| secret.abs_diff(time) < SAME;
        let Some(place) = self.secret.iter().position(is_it) else {
            return false;
        };
        self.secret.swap_remove(place);
        self.tried = bytes;
        true
    }
}

#[derive(Default)]
struct Shared {
    news: Mutex<News>,
    bell: Condvar,
}

impl Shared {
    fn news(&self) -> MutexGuard<'_, News> {
        self.news.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// An encoder for pictures of one adapter.
enum Machine {
    /// The system knows it.
    Usual(Box<Inner>),
    /// It works through the interface of whoever made the adapter.
    Direct(Box<Direct>),
}

impl Machine {
    const fn gpu(&self) -> &Arc<Gpu> {
        match self {
            Self::Usual(inner) => &inner.gpu,
            Self::Direct(own) => &own.gpu,
        }
    }

    /// Whether it can take a picture from where it is. Otherwise, somebody has to bring it.
    fn reaches(&mut self, source: &Texture) -> bool {
        match self {
            Self::Usual(inner) => Arc::ptr_eq(&source.gpu, &inner.gpu),
            Self::Direct(own) => own.reaches(source),
        }
    }

    fn encode(&mut self, source: &Texture, time: u64, wish: Base) -> Result<Answer, VideoError> {
        match self {
            // It knows nothing older than the last one.
            Self::Usual(inner) => inner.encode(source, time, wish != Base::Last),
            Self::Direct(own) => own.encode(source, time, wish),
        }
    }

    /// Everything may be as late as this recipe says.
    fn set_patience(&mut self, recipe: Recipe) -> Result<(), VideoError> {
        match self {
            Self::Usual(inner) => {
                if let Some(mut ration) = inner.ration() {
                    ration.set_patience(recipe.patience);
                }
                Ok(())
            }
            Self::Direct(own) => own.adapt(recipe.bits, recipe.patience),
        }
    }
}

/// What an encoder says when it gets a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Taken,
    /// It still has too many others.
    Busy,
    /// It does not do what it is told.
    Deaf,
}

/// One that the system knows.
struct Inner {
    gpu: Arc<Gpu>,
    recipe: Recipe,
    scaler: Option<Scaler>,
    pictures: Vec<(ID3D11Texture2D, Option<ID3D11VideoProcessorOutputView>)>,
    /// Which of them is next.
    next: usize,
    /// Whether nothing was encoded yet, and whether the next picture that it takes has to build
    /// on nothing.
    is_fresh: bool,
    must_start: bool,
    /// Decides how coarse every picture has to be, if the encoder can be told.
    ration: Option<Arc<Mutex<Ration>>>,
    /// Whether nothing builds on every second picture. How many there were since the last start,
    /// and when the last one was taken.
    has_layers: bool,
    turn: u32,
    last: i64,
    transform: IMFTransform,
    api: ICodecAPI,
    input: u32,
    shared: Arc<Shared>,
    listener: Option<JoinHandle<()>>,
}

/// Adapters whose encoders for a format do not start, although they are on the list, and when
/// that was tried. It takes a while, and nobody else can start one meanwhile.
static REFUSED: Mutex<Vec<(LUID, Format, Instant)>> = Mutex::new(Vec::new());
/// After this time, it may work.
const AGAIN: Duration = Duration::from_mins(10);

fn has_refused(adapter: LUID, format: Format) -> bool {
    let mut refused = REFUSED.lock().unwrap_or_else(PoisonError::into_inner);
    refused.retain(|(.., time)| time.elapsed() < AGAIN);
    let mut refused = refused.iter();
    refused.any(|(other, known, _)| (*other, *known) == (adapter, format))
}

/// The first encoder on an adapter that starts.
fn find(gpu: &Gpu, format: Format) -> Result<IMFTransform, VideoError> {
    let mut problem = "there is no encoder".to_owned();
    if has_refused(gpu.luid, format) {
        return Err(VideoError::Unsupported("it has refused before".to_owned()));
    }
    for entry in foundation::encoders(gpu.luid, format)? {
        // SAFETY: A plain call.
        match unsafe { entry.ActivateObject::<IMFTransform>() } {
            Ok(transform) => return Ok(transform),
            Err(error) => problem = error.to_string(),
        }
    }
    let mut refused = REFUSED.lock().unwrap_or_else(PoisonError::into_inner);
    refused.push((gpu.luid, format, Instant::now()));
    Err(VideoError::Unsupported(problem))
}

impl Inner {
    fn new(
        gpu: &Arc<Gpu>,
        recipe: Recipe,
        format: Format,
        is_told: bool,
        time: u64,
        outlet: Outlet,
    ) -> Result<Self, VideoError> {
        let transform = find(gpu, format)?;
        // SAFETY: Plain calls. The manager outlives the encoder, because the
        // adapter is kept as long.
        unsafe {
            let attributes = transform.GetAttributes()?;
            attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            let manager = gpu.manager()?.as_raw() as usize;
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager)?;
        }
        let api: ICodecAPI = transform.cast()?;
        let first = Recipe {
            bits: tuning::ceiling(recipe),
            ..recipe
        };
        let ration = is_told.then(|| Arc::new(Mutex::new(Ration::of(recipe))));
        let has_layers = if is_told {
            tuning::take_over(&api)?
        } else {
            tuning::tune(&api, first)
        };
        let (input, output) = tuning::streams(&transform);
        tuning::agree(&transform, first, format, (input, output))?;
        let room = recipe.size.in_blocks();
        let pictures = (0..PICTURES)
            .map(|_| {
                let binding = D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0;
                gpu.texture(room, DXGI_FORMAT_NV12, binding)
                    .or_else(|_refused| {
                        let binding = D3D11_BIND_RENDER_TARGET.0;
                        gpu.texture(room, DXGI_FORMAT_NV12, binding)
                    })
                    .map(|texture| (texture, None))
            })
            .collect::<Result<_, _>>()?;

        // SAFETY: A plain call.
        let kind = unsafe { transform.GetOutputCurrentType(output) };
        let known = kind.as_ref().map_or_default(tuning::description);
        let shared = Arc::<Shared>::default();
        let exit = Exit {
            transform: transform.clone(),
            stream: output,
            format,
            size: recipe.size,
            header: Header::new(
                format,
                if format == Format::Av1 {
                    Vec::new()
                } else {
                    known
                },
            ),
            outlet,
            has_begun: false,
            ration: ration.clone(),
            shared: Arc::clone(&shared),
        };
        let events: IMFMediaEventGenerator = transform.cast()?;
        let ear = Free((events, exit));
        let listener = thread::Builder::new()
            .name("encoder".to_owned())
            .spawn(move || {
                Turn::Early.take();
                let ear = ear;
                let Free((events, mut exit)) = ear;
                let result = listen(&events, &mut exit);
                let mut news = exit.shared.news();
                news.is_over = true;
                news.error = result.err();
                exit.shared.bell.notify_all();
            })
            .map_err(|error| VideoError::Broken(error.to_string()))?;
        // SAFETY: Plain calls.
        unsafe {
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        let mut inner = Self {
            gpu: Arc::clone(gpu),
            recipe,
            scaler: None,
            pictures,
            next: 0,
            is_fresh: true,
            must_start: true,
            ration,
            has_layers,
            turn: 0,
            last: 0,
            transform,
            api,
            input,
            shared,
            listener: Some(listener),
        };
        inner.last = ticks(time) - 5 * inner.length();
        if inner.ration.is_none() {
            inner.warm_up()?;
        }
        Ok(inner)
    }

    fn ration(&self) -> Option<MutexGuard<'_, Ration>> {
        let ration = self.ration.as_ref()?;
        Some(ration.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Lets the encoder begin with more bits than it will ever get, and then hear the real
    /// number, by giving it two empty pictures before the first one.
    fn warm_up(&mut self) -> Result<(), VideoError> {
        let empty = self.pictures[0].0.clone();
        if self.is_wanted(WARM_UP)? {
            self.try_out(&empty, self.last + self.length())?;
        }
        tuning::budget(&self.api, self.recipe.bits)?;
        if self.is_wanted(WARM_UP)? {
            self.try_out(&empty, self.last + self.length())?;
        }
        Ok(())
    }

    /// Finds out how large a picture gets that builds on nothing, if the encoder has to be told
    /// how coarse it should be. Nobody sees these tries. Returns whether it does what it is told.
    fn weigh(&mut self, texture: &ID3D11Texture2D) -> Result<bool, VideoError> {
        if self.ration.is_none() {
            return Ok(true);
        }
        let mut tries = Vec::with_capacity(TRIES.len());
        for step in TRIES {
            let time = self.last + 2 * self.length();
            if self.begin_anew(time)? {
                tuning::set_step(&self.api, self.has_layers, Kind::Start, step)?;
                let size = self.try_out(texture, time)?;
                tries.extend(size.map(|size| (step, size)));
            }
            // The next one can only be given if this one was.
            if !self.is_wanted(WARM_UP)? {
                return Err(VideoError::Broken("an encoder does not go on".to_owned()));
            }
        }
        if let [(_, coarse), (_, fine)] = tries[..]
            && fine > NOTHING
            && fine < coarse + coarse / LARGER
        {
            return Ok(false);
        }
        if let Some(mut ration) = self.ration() {
            ration.know(tries);
        }
        Ok(true)
    }

    /// Encodes something that nobody sees, and waits for it. Returns how large it is.
    fn try_out(
        &mut self,
        texture: &ID3D11Texture2D,
        time: i64,
    ) -> Result<Option<usize>, VideoError> {
        self.give_secretly(texture, time)?;
        let news = self.shared.news();
        let is_busy = |news: &mut News| !(news.secret.is_empty() || news.is_over);
        let waited = self.shared.bell.wait_timeout_while(news, WARM_UP, is_busy);
        let (news, _) = waited.unwrap_or_else(PoisonError::into_inner);
        Ok(news.secret.is_empty().then_some(news.tried))
    }

    /// Makes sure that the next picture, which was taken at this time, is not a spare one: if it
    /// was, there is another one before it, which nobody sees. Returns whether the encoder wants
    /// to have it.
    fn avoid_spare(&mut self, time: i64) -> Result<bool, VideoError> {
        if !self.has_layers || self.turn.is_multiple_of(2) {
            return Ok(true);
        }
        // The last one once more costs next to nothing.
        let last = (self.next + PICTURES - 2) % PICTURES;
        let last = self.pictures[last].0.clone();
        if self.ration.is_some() {
            tuning::set_step(&self.api, true, Kind::Spare, COARSEST)?;
        }
        self.give_secretly(&last, i64::midpoint(self.last, time))?;
        self.is_wanted(PATIENCE)
    }

    /// Asks for a picture that builds on nothing, which was taken at this time and comes next.
    /// Returns whether the encoder wants to have it.
    fn begin_anew(&mut self, time: i64) -> Result<bool, VideoError> {
        // Some encoders do that one picture later if this one would be spare.
        if !self.avoid_spare(time)? {
            return Ok(false);
        }
        // SAFETY: The value outlives the call.
        unsafe {
            self.api
                .SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &number(1))?;
        }
        self.turn = 0;
        Ok(true)
    }

    /// Says how coarse the picture has to be that is given next, and was taken at this time.
    fn decide(&self, time: u64) -> Result<(), VideoError> {
        let kind = match self.turn {
            0 => Kind::Start,
            turn if self.has_layers && turn % 2 == 1 => Kind::Spare,
            _ => Kind::Usual,
        };
        let step = self.ration().map(|mut ration| ration.next(time, kind));
        if let Some(step) = step {
            tuning::set_step(&self.api, self.has_layers, kind, step)?;
        }
        Ok(())
    }

    /// How long a picture is shown, in units of the system.
    fn length(&self) -> i64 {
        10_000_000 / i64::from(self.recipe.rate.max(1))
    }

    /// Hands a picture over that nobody should see.
    fn give_secretly(&mut self, texture: &ID3D11Texture2D, time: i64) -> Result<(), VideoError> {
        self.shared.news().secret.push(time);
        self.give(texture, time)
    }

    /// Hands a picture over that was taken at this time.
    fn give(&mut self, texture: &ID3D11Texture2D, time: i64) -> Result<(), VideoError> {
        self.last = time;
        self.turn += 1;
        let sample = foundation::sample(&foundation::surface(texture)?)?;
        // SAFETY: Everything that is lent to the encoder keeps itself alive.
        unsafe {
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(self.length())?;
            self.transform.ProcessInput(self.input, &sample, 0)?;
        }
        Ok(())
    }

    /// Waits for so long until the encoder wants a picture. Returns whether it does.
    fn is_wanted(&self, patience: Duration) -> Result<bool, VideoError> {
        let news = self.shared.news();
        let is_waiting = |news: &mut News| news.wanted == 0 && !news.is_over;
        let bell = &self.shared.bell;
        let waited = bell.wait_timeout_while(news, patience, is_waiting);
        let (mut news, _) = waited.unwrap_or_else(PoisonError::into_inner);
        if let Some(error) = &news.error {
            return Err(error.clone());
        }
        if news.is_over {
            return Err(VideoError::Broken("the encoder has stopped".to_owned()));
        }
        let is_wanted = news.wanted > 0;
        news.wanted = news.wanted.saturating_sub(1);
        Ok(is_wanted)
    }

    /// Brings a picture to the size and the colours that the encoder needs.
    fn scale(&mut self, source: &Texture) -> Result<ID3D11Texture2D, VideoError> {
        let size = self.recipe.size;
        let room = size.in_blocks();
        let scaler = match self.scaler.take() {
            Some(scaler) if scaler.from == source.size => scaler,
            _ => {
                self.pictures.iter_mut().for_each(|(_, view)| *view = None);
                Scaler::new(&self.gpu, source.size, size, room, DXGI_FORMAT_NV12)?
            }
        };
        let (texture, view) = &mut self.pictures[self.next];
        self.next = (self.next + 1) % PICTURES;
        let view = match view {
            Some(view) => view,
            None => view.insert(scaler.target(texture)?),
        };
        scaler.run(source, view)?;
        self.scaler = Some(scaler);
        self.gpu.frame(texture, size, room);
        Ok(texture.clone())
    }

    /// Finds out how large pictures like this one get, before anybody needs one. Returns whether
    /// the encoder does what it is told.
    fn prepare(&mut self, source: &Texture) -> Result<bool, VideoError> {
        if !self.is_wanted(WARM_UP)? {
            return Ok(true);
        }
        let texture = self.scale(source)?;
        self.is_fresh = false;
        let is_fine = self.weigh(&texture)?;
        // The place that is left is for the first real one.
        self.shared.news().wanted += 1;
        Ok(is_fine)
    }

    fn encode(
        &mut self,
        source: &Texture,
        time: u64,
        is_start: bool,
    ) -> Result<Answer, VideoError> {
        if !self.is_wanted(PATIENCE)? {
            return Ok(Answer::Busy);
        }
        let texture = self.scale(source)?;
        if std::mem::take(&mut self.is_fresh) && !self.weigh(&texture)? {
            return Ok(Answer::Deaf);
        }
        // If it is too busy for this one, it is still true for the next.
        self.must_start |= is_start || std::mem::take(&mut self.shared.news().is_owing);
        // While hardly anything happens, every picture should make the next one better.
        let is_slow = ticks(time) - self.last > SLOW;
        let is_wanted = if self.must_start {
            self.begin_anew(ticks(time))?
        } else {
            !is_slow || self.avoid_spare(ticks(time))?
        };
        if !is_wanted {
            return Ok(Answer::Busy);
        }
        self.must_start = false;
        self.decide(time)?;
        self.give(&texture, ticks(time))?;
        Ok(Answer::Taken)
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: Plain calls. An encoder that does not answer is shut down, which
        // also ends the thread that listens to it.
        unsafe {
            let transform = &self.transform;
            let _ = transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
            let news = self.shared.news();
            let is_busy = |news: &mut News| !news.is_over;
            let waited = self.shared.bell.wait_timeout_while(news, FAREWELL, is_busy);
            drop(waited);
            if let Ok(shutdown) = transform.cast::<IMFShutdown>() {
                let _ = shutdown.Shutdown();
            }
        }
        let is_over = self.shared.news().is_over;
        if let Some(listener) = self.listener.take().filter(|_| is_over) {
            drop(listener.join());
        }
    }
}

/// Listens to an encoder until it has handed over everything.
#[expect(
    non_upper_case_globals,
    reason = "the system has named its events like this"
)]
fn listen(events: &IMFMediaEventGenerator, exit: &mut Exit) -> Result<(), VideoError> {
    loop {
        // SAFETY: Plain calls. The first one waits.
        let (kind, status) = unsafe {
            let event = events.GetEvent(<_>::default())?;
            (MF_EVENT_TYPE(event.GetType()? as i32), event.GetStatus()?)
        };
        match kind {
            METransformNeedInput => {
                exit.shared.news().wanted += 1;
                exit.shared.bell.notify_all();
            }
            METransformHaveOutput => {
                exit.take()?;
                exit.shared.bell.notify_all();
            }
            METransformDrainComplete => return Ok(()),
            MEError => {
                status.ok()?;
                return Err(VideoError::Broken("the encoder has failed".to_owned()));
            }
            _ => {}
        }
    }
}
