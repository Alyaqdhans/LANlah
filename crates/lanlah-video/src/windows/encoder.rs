//! Encodes on the graphics adapter, through Media Foundation.
//!
//! Encoders of graphics adapters say by themselves when they want a picture and
//! when one is ready. A thread listens to them, so an encoded picture leaves the
//! moment it is done, no matter when the next one is taken.

use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_VIDEO_ENCODER, ID3D11Texture2D,
    ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonMaxBitRate, CODECAPI_AVEncCommonMeanBitRate,
    CODECAPI_AVEncCommonQualityVsSpeed, CODECAPI_AVEncCommonRateControlMode,
    CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
    CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVEncVideoMaxNumRefFrame, CODECAPI_AVEncVideoMinQP,
    CODECAPI_AVEncVideoTemporalLayerCount, CODECAPI_AVLowLatencyMode, ICodecAPI,
    IMFMediaEventGenerator, IMFMediaType, IMFSample, IMFShutdown, IMFTransform, MEError,
    METransformDrainComplete, METransformHaveOutput, METransformNeedInput,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_EVENT_TYPE, MF_LOW_LATENCY, MF_MT_AVG_BITRATE,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MPEG_SEQUENCE_HEADER,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_VIDEO_PROFILE, MF_TRANSFORM_ASYNC_UNLOCK,
    MFSampleExtension_CleanPoint, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
    eAVEncAV1VProfile_Main_420_8, eAVEncCommonRateControlMode_CBR,
    eAVEncCommonRateControlMode_PeakConstrainedVBR, eAVEncCommonRateControlMode_UnconstrainedVBR,
    eAVEncH264VProfile_Base, eAVEncH264VProfile_High, eAVEncH264VProfile_Main,
    eAVEncH265VProfile_Main_420_8,
};
use windows::core::{GUID, Interface};

use super::gpu::{Gpu, Texture};
use super::header::Header;
use super::scaler::Scaler;
use super::{Free, flag, foundation, number, pack};
use crate::codec::{Base, Encode, Encoded, FINEST, Image, KEPT, Outlet, Recipe, VideoError};
use crate::format::{Format, Formats};
use crate::making::Maker;
use crate::pace::scarcity;
use crate::picture::Size;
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
/// Pictures between two starts that nobody has asked for: practically never.
const NEVER: u32 = 1 << 20;
/// All times are so many microseconds later for the encoder, so that there can be something
/// before the first picture.
const SHIFT: u64 = 1_000_000;

/// How the system counts time: in units of 100 nanoseconds.
const fn ticks(time: u64) -> i64 {
    ((time + SHIFT) * 10) as i64
}

/// Encodes with the graphics adapter that the pictures are on.
pub(crate) struct Encoder {
    recipe: Recipe,
    formats: Formats,
    outlet: Outlet,
    inner: Option<Inner>,
    /// Pictures from memory go here first.
    desk: Option<Texture>,
}

impl Encoder {
    pub(crate) fn new(recipe: Recipe, formats: Formats, outlet: Outlet) -> Self {
        Self {
            recipe,
            formats,
            outlet,
            inner: None,
            desk: None,
        }
    }

    /// The encoder for pictures of an adapter, in the newest format that works. The first one is
    /// taken at this time.
    fn start(&self, gpu: &Rc<Gpu>, time: u64) -> Result<Inner, VideoError> {
        let mut problem = VideoError::Unsupported("there is no encoder".to_owned());
        for format in self.formats.iter() {
            match Inner::new(gpu, self.recipe, format, time, Arc::clone(&self.outlet)) {
                Ok(inner) => {
                    let (name, recipe) = (format.name(), self.recipe);
                    tracing::debug!(name, ?recipe, "the graphics adapter encodes");
                    return Ok(inner);
                }
                Err(error) => {
                    tracing::debug!(name = format.name(), %error, "no encoder");
                    problem = error;
                }
            }
        }
        Err(problem)
    }
}

impl Encode for Encoder {
    fn maker(&self) -> Option<Maker> {
        let gpu = &self.inner.as_ref()?.gpu;
        Some(Maker::Adapter(Arc::clone(&gpu.name)))
    }

    fn encode(&mut self, image: Image<'_>, time: u64, wish: Base) -> Result<bool, VideoError> {
        let from_memory = match image {
            Image::Texture(_) => None,
            Image::Memory(pixels) => {
                let desk = match self.desk.take() {
                    Some(desk) if desk.size == pixels.size => desk,
                    _ => Texture::new(Gpu::usual()?, pixels.size)?,
                };
                desk.upload(&pixels);
                Some(desk)
            }
        };
        let texture = match (&from_memory, image) {
            (Some(desk), _) => desk,
            (None, Image::Texture(texture)) => texture,
            (None, Image::Memory(_)) => return Ok(false),
        };
        let mut inner = match self.inner.take() {
            Some(inner) if Rc::ptr_eq(&inner.gpu, &texture.gpu) => inner,
            other => {
                drop(other);
                self.start(&texture.gpu, time)?
            }
        };
        let result = inner.encode(texture, time, wish != Base::Last);
        self.inner = Some(inner);
        self.desk = from_memory;
        result
    }

    fn adapt(&mut self, recipe: Recipe) -> Result<bool, VideoError> {
        // With fewer pictures, every single one gets more bits, see below.
        let known = self.recipe;
        Ok(recipe.size == known.size && recipe.rate <= known.rate)
    }

    fn set_budget(&mut self, bits: u32, rate: f32) -> Result<(), VideoError> {
        // Encoders share the bits among all pictures there could be, and that number
        // cannot be changed any more.
        let share = self.recipe.rate as f32 / rate.max(1.0);
        let bits = (f64::from(bits) * f64::from(share.max(1.0))) as u32;
        self.recipe.bits = bits;
        if let Some(inner) = &self.inner {
            budget(&inner.api, bits)?;
        }
        Ok(())
    }

    fn settles(&self) -> Duration {
        SETTLES
    }
}

/// What may be needed for a moment.
const fn peak(bits: u32) -> u32 {
    bits.saturating_add(bits / 2)
}

/// Bits per second that an encoder may ever hear of. Some of them begin anew every time that they
/// get more than in the beginning. Slow lines begin with few bits, and pictures share all of them
/// when there are fewer than expected, so that would happen again and again.
fn ceiling(recipe: Recipe) -> u32 {
    let most = recipe.most.max(recipe.bits);
    most.saturating_mul(scarcity(recipe.rate))
}

/// Tells an encoder how many bits per second there are.
fn budget(api: &ICodecAPI, bits: u32) -> windows::core::Result<()> {
    // SAFETY: Both values outlive the calls.
    unsafe {
        // Not every encoder knows a maximum.
        let _ = api.SetValue(&CODECAPI_AVEncCommonMaxBitRate, &number(peak(bits)));
        api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &number(bits))
    }
}

/// Tells an encoder how to work. Whatever it does not know, it does its own way.
fn tune(api: &ICodecAPI, recipe: Recipe) {
    let set = |name: &str, property: &GUID, value| {
        // SAFETY: The value outlives the call.
        let result = unsafe { api.SetValue(property, &raw const value) };
        if let Err(error) = &result {
            tracing::debug!(%error, name, "an encoder does not know this");
        }
        result.is_ok()
    };
    set("latency", &CODECAPI_AVLowLatencyMode, flag(true));
    // Still pictures should cost nothing, which rules out a constant rate.
    let ways = [
        eAVEncCommonRateControlMode_UnconstrainedVBR,
        eAVEncCommonRateControlMode_PeakConstrainedVBR,
        eAVEncCommonRateControlMode_CBR,
    ];
    for way in ways {
        let way = number(way.0 as u32);
        if set("rate control", &CODECAPI_AVEncCommonRateControlMode, way) {
            break;
        }
    }
    let bits = recipe.bits;
    set("bits", &CODECAPI_AVEncCommonMeanBitRate, number(bits));
    set("peak", &CODECAPI_AVEncCommonMaxBitRate, number(peak(bits)));
    set("finest", &CODECAPI_AVEncVideoMinQP, number(FINEST));
    set("starts", &CODECAPI_AVEncMPVGOPSize, number(NEVER));
    set("order", &CODECAPI_AVEncMPVDefaultBPictureCount, number(0));
    set("references", &CODECAPI_AVEncVideoMaxNumRefFrame, number(1));
    set("speed", &CODECAPI_AVEncCommonQualityVsSpeed, number(33));
    // Then nothing builds on every second picture, and whoever has less room than others can do
    // without those. That costs next to nothing.
    set("layers", &CODECAPI_AVEncVideoTemporalLayerCount, number(2));
}

/// Says what goes in and what comes out.
fn agree(
    transform: &IMFTransform,
    recipe: Recipe,
    format: Format,
    (input, output): (u32, u32),
) -> Result<(), VideoError> {
    let room = recipe.size.in_blocks();
    let common = |name: &GUID| -> windows::core::Result<IMFMediaType> {
        let kind = foundation::kind(name)?;
        let size = pack(room.width, room.height);
        // SAFETY: All values outlive the calls.
        unsafe {
            kind.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            kind.SetUINT64(&MF_MT_FRAME_RATE, pack(recipe.rate.max(1), 1))?;
            kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
            let progressive = MFVideoInterlace_Progressive.0 as u32;
            kind.SetUINT32(&MF_MT_INTERLACE_MODE, progressive)?;
        }
        Ok(kind)
    };
    // The better ones first.
    let profiles: &[i32] = match format {
        Format::Av1 => &[eAVEncAV1VProfile_Main_420_8.0],
        Format::Hevc => &[eAVEncH265VProfile_Main_420_8.0],
        Format::H264 => &[
            eAVEncH264VProfile_High.0,
            eAVEncH264VProfile_Main.0,
            eAVEncH264VProfile_Base.0,
        ],
    };
    // SAFETY: As above.
    unsafe {
        let kind = common(&foundation::name(format))?;
        kind.SetUINT32(&MF_MT_AVG_BITRATE, recipe.bits)?;
        let mut result = Ok(());
        for profile in profiles {
            kind.SetUINT32(&MF_MT_VIDEO_PROFILE, *profile as u32)?;
            result = transform.SetOutputType(output, &kind, 0);
            if result.is_ok() {
                break;
            }
        }
        result?;
        transform.SetInputType(input, &common(&MFVideoFormat_NV12)?, 0)?;
    }
    Ok(())
}

/// The numbers of the first stream in each direction.
fn streams(transform: &IMFTransform) -> (u32, u32) {
    let (mut input, mut output) = ([0], [0]);
    // SAFETY: Both arrays outlive the call. Without an answer, the numbers are 0.
    let _ = unsafe { transform.GetStreamIDs(&mut input, &mut output) };
    (input[0], output[0])
}

/// What an encoder says about its pictures.
fn description(kind: &IMFMediaType) -> Vec<u8> {
    // SAFETY: The buffer is as large as the encoder has asked for.
    unsafe {
        let Ok(size) = kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) else {
            return Vec::new();
        };
        let mut data = vec![0; size as usize];
        match kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut data, None) {
            Ok(()) => data,
            Err(_) => Vec::new(),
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
    /// Whatever is older than this is an empty picture that nobody should see.
    first: i64,
    /// Whether there was a start since then. Nobody can do anything with what comes before it.
    has_begun: bool,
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
                    self.header.learn(description(&kind));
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
        self.has_begun |= is_start && time >= self.first;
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
            time: (time / 10) as u64 - SHIFT,
            size: self.size,
        });
        Ok(())
    }
}

/// What the thread that listens to an encoder knows.
#[derive(Default)]
struct News {
    /// Pictures the encoder wants to have, and how many it has made.
    wanted: u32,
    made: u32,
    /// Set when it has nothing more to say.
    is_over: bool,
    error: Option<VideoError>,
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
struct Inner {
    gpu: Rc<Gpu>,
    recipe: Recipe,
    scaler: Option<Scaler>,
    pictures: Vec<(ID3D11Texture2D, Option<ID3D11VideoProcessorOutputView>)>,
    /// Which of them is next.
    next: usize,
    /// Whether nothing was encoded yet that anybody sees.
    is_fresh: bool,
    transform: IMFTransform,
    api: ICodecAPI,
    input: u32,
    shared: Arc<Shared>,
    listener: Option<JoinHandle<()>>,
}

/// The first encoder on an adapter that starts.
fn find(gpu: &Gpu, format: Format) -> Result<IMFTransform, VideoError> {
    let mut problem = "there is no encoder".to_owned();
    for entry in foundation::encoders(gpu.luid, format)? {
        // SAFETY: A plain call.
        match unsafe { entry.ActivateObject::<IMFTransform>() } {
            Ok(transform) => return Ok(transform),
            // Being on the list does not mean that it works.
            Err(error) => problem = error.to_string(),
        }
    }
    Err(VideoError::Unsupported(problem))
}

impl Inner {
    fn new(
        gpu: &Rc<Gpu>,
        recipe: Recipe,
        format: Format,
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
            bits: ceiling(recipe),
            ..recipe
        };
        tune(&api, first);
        let (input, output) = streams(&transform);
        agree(&transform, first, format, (input, output))?;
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
        let known = kind.as_ref().map(description).unwrap_or_default();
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
            first: ticks(time),
            has_begun: false,
        };
        let shared = Arc::<Shared>::default();
        let events: IMFMediaEventGenerator = transform.cast()?;
        let ear = Free((events, exit, Arc::clone(&shared)));
        let listener = thread::Builder::new()
            .name("encoder".to_owned())
            .spawn(move || {
                let ear = ear;
                let Free((events, mut exit, shared)) = ear;
                let result = listen(&events, &mut exit, &shared);
                let mut news = shared.news();
                news.is_over = true;
                news.error = result.err();
                shared.bell.notify_all();
            })
            .map_err(|error| VideoError::Broken(error.to_string()))?;
        // SAFETY: Plain calls.
        unsafe {
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        let inner = Self {
            gpu: Rc::clone(gpu),
            recipe,
            scaler: None,
            pictures,
            next: 0,
            is_fresh: true,
            transform,
            api,
            input,
            shared,
            listener: Some(listener),
        };
        inner.warm_up(time)?;
        Ok(inner)
    }

    /// Lets the encoder begin with more bits than it will ever get, and then hear the real
    /// number, by giving it two empty pictures before the first one that is taken at this time.
    fn warm_up(&self, time: u64) -> Result<(), VideoError> {
        for number in 0..2 {
            if self.is_wanted(WARM_UP)? {
                let time = ticks(time) - i64::from(2 - number) * self.length();
                self.give(&self.pictures[0].0, time)?;
                let news = self.shared.news();
                let is_busy = |news: &mut News| news.made <= number && !news.is_over;
                let bell = &self.shared.bell;
                drop(bell.wait_timeout_while(news, WARM_UP, is_busy));
            }
            if number == 0 {
                budget(&self.api, self.recipe.bits)?;
            }
        }
        Ok(())
    }

    /// How long a picture is shown, in units of the system.
    fn length(&self) -> i64 {
        10_000_000 / i64::from(self.recipe.rate.max(1))
    }

    /// Hands a picture over that was taken at this time.
    fn give(&self, texture: &ID3D11Texture2D, time: i64) -> Result<(), VideoError> {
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

    fn encode(&mut self, source: &Texture, time: u64, is_start: bool) -> Result<bool, VideoError> {
        if !self.is_wanted(PATIENCE)? {
            return Ok(false);
        }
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
        let is_fresh = std::mem::take(&mut self.is_fresh);
        if is_start || is_fresh {
            // SAFETY: The value outlives the call.
            unsafe {
                self.api
                    .SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &number(1))?;
            }
        }
        let texture = texture.clone();
        self.give(&texture, ticks(time))?;
        Ok(true)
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
fn listen(
    events: &IMFMediaEventGenerator,
    exit: &mut Exit,
    shared: &Shared,
) -> Result<(), VideoError> {
    loop {
        // SAFETY: Plain calls. The first one waits.
        let (kind, status) = unsafe {
            let event = events.GetEvent(<_>::default())?;
            (MF_EVENT_TYPE(event.GetType()? as i32), event.GetStatus()?)
        };
        match kind {
            METransformNeedInput => {
                shared.news().wanted += 1;
                shared.bell.notify_all();
            }
            METransformHaveOutput => {
                exit.take()?;
                shared.news().made += 1;
                shared.bell.notify_all();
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
