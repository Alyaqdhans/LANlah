//! Opens and closes microphones and speakers.
//!
//! This happens on a thread of its own, because it can take a while, and voices
//! must not wait for it. The thread also notices when a device disappears or
//! when the system chooses another one, and switches over.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, DeviceDirection, ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig,
    SupportedBufferSize, SupportedStreamConfig,
};
use rtrb::{Consumer, Producer, RingBuffer};

use lanlah_punctual::Turn;

use crate::{BLOCK, RATE};

/// How often everything is looked at while a device is open.
const PULSE: Duration = Duration::from_secs(2);
/// Time that fits between a device and the thread that works on voices.
const SLACK: usize = 4;

/// A microphone or speakers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Stays the same after a restart.
    pub id: String,
    /// What the system calls it.
    pub name: String,
}

/// The devices of this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    /// Everything that records.
    pub microphones: Vec<Device>,
    /// Everything that plays.
    pub speakers: Vec<Device>,
    /// The microphone the system uses unless told otherwise.
    pub usual_microphone: Option<String>,
    /// The speakers the system uses unless told otherwise.
    pub usual_speakers: Option<String>,
}

/// One of both directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// Recording.
    Microphone,
    /// Playing.
    Speakers,
}

/// Why a device does not work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trouble {
    /// There is none.
    Missing,
    /// The system does not allow it.
    Forbidden,
    /// Another application keeps it for itself.
    Busy,
    /// It does not work for another reason.
    Broken,
}

/// Fills blocks as a microphone would.
pub type Voice = dyn Fn(&mut [f32]) + Send + Sync;
/// Receives what speakers would play, left and right in turns.
pub type Ear = dyn Fn(&[f32]) + Send + Sync;

/// Where sound comes from and goes to.
#[derive(Clone, Default)]
pub enum Hardware {
    /// The devices of the computer.
    #[default]
    Real,
    /// Devices that only exist in memory, for tests and clients without
    /// anybody in front of them.
    Imagined {
        /// What is recorded.
        microphone: Arc<Voice>,
        /// Who hears what is played.
        speakers: Arc<Ear>,
    },
}

impl fmt::Debug for Hardware {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Real => "Real",
            Self::Imagined { .. } => "Imagined",
        })
    }
}

/// Which device should be open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Choice {
    /// None.
    #[default]
    Closed,
    /// The one that the system uses.
    Usual,
    /// The one with this id.
    Certain(String),
}

/// Which devices should be open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wish {
    pub(crate) microphone: Choice,
    pub(crate) speakers: Choice,
}

/// What the device thread is asked to do.
pub(crate) enum Order {
    Want(Wish),
    /// Lists all devices.
    List,
    /// A device stopped working.
    Lost(Side, u64),
    Quit,
}

/// What a microphone records.
pub(crate) struct Source {
    /// One channel.
    pub(crate) samples: Consumer<f32>,
    pub(crate) rate: u32,
}

/// What speakers play.
pub(crate) struct Sink {
    /// One sample for each of the two channels. They only come together. Otherwise, the
    /// channels would trade places as soon as one is taken while the other is on its way.
    pub(crate) samples: Producer<[f32; 2]>,
    pub(crate) rate: u32,
    /// How many samples per channel are taken at once.
    pub(crate) period: Arc<AtomicUsize>,
    /// How often there were not enough.
    pub(crate) shortages: Arc<AtomicU32>,
}

/// What the device thread has to say.
pub(crate) enum News {
    Source(Option<Source>),
    Sink(Option<Sink>),
    Devices(Devices),
    /// A device does not work, or works again.
    Trouble(Side, Option<Trouble>),
}

/// Keeps a device open.
enum Stream {
    Real(#[expect(dead_code, reason = "closes the device when dropped")] cpal::Stream),
    Imagined(Arc<AtomicBool>),
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Self::Imagined(is_open) = self {
            is_open.store(false, Ordering::Relaxed);
        }
    }
}

struct Open {
    #[expect(dead_code, reason = "closes the device when dropped")]
    stream: Stream,
    id: Option<String>,
    generation: u64,
}

/// The thread that opens and closes devices.
pub(crate) struct Attendant {
    hardware: Hardware,
    host: Option<cpal::Host>,
    orders: Receiver<Order>,
    /// To hear from devices that were lost.
    own: Sender<Order>,
    news: Box<dyn Fn(News) + Send>,
    /// The thread that wants to know when there is something to do.
    desk: Thread,
    wish: Wish,
    microphone: Option<Open>,
    speakers: Option<Open>,
    troubles: [Option<Trouble>; 2],
    generation: u64,
}

impl Attendant {
    pub(crate) fn start(
        hardware: Hardware,
        desk: Thread,
        news: impl Fn(News) + Send + 'static,
    ) -> std::io::Result<Sender<Order>> {
        let (sender, orders) = mpsc::channel();
        let own = sender.clone();
        thread::Builder::new()
            .name("devices".to_owned())
            .spawn(move || {
                Self {
                    hardware,
                    host: None,
                    orders,
                    own,
                    news: Box::new(news),
                    desk,
                    wish: Wish::default(),
                    microphone: None,
                    speakers: None,
                    troubles: [None; 2],
                    generation: 0,
                }
                .run();
            })?;
        Ok(sender)
    }

    fn run(mut self) {
        loop {
            // Nobody looks for new devices while none is needed.
            let pulse = if self.wish == Wish::default() {
                Duration::from_secs(3600)
            } else {
                PULSE
            };
            match self.orders.recv_timeout(pulse) {
                Ok(Order::Want(wish)) => self.wish = wish,
                Ok(Order::List) => {
                    let devices = self.list();
                    (self.news)(News::Devices(devices));
                }
                Ok(Order::Lost(side, generation)) => {
                    let open = self.side(side);
                    if open.as_ref().is_some_and(|o| o.generation == generation) {
                        self.close(side);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Order::Quit) | Err(RecvTimeoutError::Disconnected) => return,
            }
            self.adjust(Side::Speakers);
            self.adjust(Side::Microphone);
        }
    }

    fn side(&mut self, side: Side) -> &mut Option<Open> {
        match side {
            Side::Microphone => &mut self.microphone,
            Side::Speakers => &mut self.speakers,
        }
    }

    fn close(&mut self, side: Side) {
        if self.side(side).take().is_some() {
            (self.news)(match side {
                Side::Microphone => News::Source(None),
                Side::Speakers => News::Sink(None),
            });
        }
    }

    /// Opens, closes or switches a device until it is what is wished for.
    fn adjust(&mut self, side: Side) {
        let choice = match side {
            Side::Microphone => &self.wish.microphone,
            Side::Speakers => &self.wish.speakers,
        };
        let wish = match choice {
            Choice::Closed => {
                self.close(side);
                self.note(side, None);
                return;
            }
            Choice::Usual => None,
            Choice::Certain(id) => Some(id.clone()),
        };
        let result = if let Hardware::Imagined { .. } = self.hardware {
            if self.side(side).is_none() {
                self.imagine(side);
            }
            Ok(())
        } else {
            self.open(side, wish.as_deref())
        };
        self.note(side, result.err());
    }

    /// Tells others about trouble, but only once.
    fn note(&mut self, side: Side, trouble: Option<Trouble>) {
        let known = &mut self.troubles[side as usize];
        if *known != trouble {
            *known = trouble;
            (self.news)(News::Trouble(side, trouble));
        }
    }

    fn open(&mut self, side: Side, wish: Option<&str>) -> Result<(), Trouble> {
        let host = self.host.get_or_insert_with(host);
        // A device that is not there right now is replaced by the usual one.
        let device = wish
            .and_then(|id| host.device_by_id(&id.parse().ok()?))
            .or_else(|| match side {
                Side::Microphone => host.default_input_device(),
                Side::Speakers => host.default_output_device(),
            });
        let Some(device) = device else {
            self.close(side);
            return Err(Trouble::Missing);
        };
        let id = device.id().ok().map(|id| id.to_string());
        if self.side(side).as_ref().is_some_and(|open| open.id == id) {
            return Ok(());
        }
        self.generation += 1;
        let generation = self.generation;
        let known = self.troubles[side as usize];
        let lost = {
            let own = self.own.clone();
            move |error: cpal::Error| match error.kind() {
                ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {
                    tracing::trace!(%error, ?side, "a device stumbled");
                }
                _ => {
                    tracing::info!(%error, ?side, "a device was lost");
                    // Nobody listens any more while everything shuts down.
                    drop(own.send(Order::Lost(side, generation)));
                }
            }
        };
        let desk = self.desk.clone();
        let (stream, news) = match side {
            Side::Microphone => record(&device, desk, lost)
                .map(|(stream, source)| (stream, News::Source(Some(source)))),
            Side::Speakers => {
                play(&device, desk, lost).map(|(stream, sink)| (stream, News::Sink(Some(sink))))
            }
        }
        .map_err(|error| {
            let trouble = match error.kind() {
                ErrorKind::PermissionDenied => Trouble::Forbidden,
                ErrorKind::DeviceBusy => Trouble::Busy,
                ErrorKind::DeviceNotAvailable => Trouble::Missing,
                _ => Trouble::Broken,
            };
            // It is tried again and again, but it only has to be said once.
            if known != Some(trouble) {
                tracing::warn!(%error, %device, ?side, "a device cannot be opened");
            }
            trouble
        })?;
        tracing::info!(%device, ?side, "a device is open");
        (self.news)(news);
        *self.side(side) = Some(Open {
            stream: Stream::Real(stream),
            id,
            generation,
        });
        Ok(())
    }

    /// Opens a device that does not exist.
    fn imagine(&mut self, side: Side) {
        let Hardware::Imagined {
            microphone,
            speakers,
        } = self.hardware.clone()
        else {
            return;
        };
        let is_open = Arc::new(AtomicBool::new(true));
        let desk = self.desk.clone();
        let mut turn: Box<dyn FnMut() + Send> = match side {
            Side::Microphone => {
                let (mut samples, consumer) = RingBuffer::new(BLOCK * 20);
                (self.news)(News::Source(Some(Source {
                    samples: consumer,
                    rate: RATE,
                })));
                Box::new(move || {
                    let mut block = [0.0; BLOCK];
                    microphone(&mut block);
                    for sample in block {
                        // Too much is as bad as nothing.
                        let _ = samples.push(sample);
                    }
                })
            }
            Side::Speakers => {
                let (producer, mut samples) = RingBuffer::new(BLOCK * 20);
                let period = Arc::new(AtomicUsize::new(BLOCK));
                let shortages = Arc::<AtomicU32>::default();
                (self.news)(News::Sink(Some(Sink {
                    samples: producer,
                    rate: RATE,
                    period,
                    shortages: Arc::clone(&shortages),
                })));
                let mut is_running = false;
                Box::new(move || {
                    let is_short = samples.slots() < BLOCK;
                    if is_short && is_running {
                        shortages.fetch_add(1, Ordering::Relaxed);
                    }
                    is_running = !is_short;
                    let block: [[f32; 2]; BLOCK] =
                        std::array::from_fn(|_| samples.pop().unwrap_or_default());
                    speakers(block.as_flattened());
                })
            }
        };
        let running = Arc::clone(&is_open);
        let result = thread::Builder::new()
            .name("imagined device".to_owned())
            .spawn(move || {
                Turn::First.take();
                let mut next = Instant::now();
                while running.load(Ordering::Relaxed) {
                    next += Duration::from_millis(10);
                    thread::sleep(next.saturating_duration_since(Instant::now()));
                    turn();
                    desk.unpark();
                }
            });
        if let Err(error) = result {
            tracing::warn!(%error, "an imagined device cannot be opened");
        }
        *self.side(side) = Some(Open {
            stream: Stream::Imagined(is_open),
            id: None,
            generation: 0,
        });
    }

    fn list(&mut self) -> Devices {
        if let Hardware::Imagined { .. } = self.hardware {
            let device = |name: &str| Device {
                id: format!("imagined:{name}"),
                name: name.to_owned(),
            };
            return Devices {
                microphones: vec![device("Microphone"), device("Headset")],
                speakers: vec![device("Speakers"), device("Headset")],
                usual_microphone: Some("Microphone".to_owned()),
                usual_speakers: Some("Speakers".to_owned()),
            };
        }
        let host = self.host.get_or_insert_with(host);
        let mut devices = Devices {
            usual_microphone: host.default_input_device().map(|device| device.to_string()),
            usual_speakers: host
                .default_output_device()
                .map(|device| device.to_string()),
            ..Devices::default()
        };
        let all = match host.devices() {
            Ok(all) => all,
            Err(error) => {
                tracing::warn!(%error, "the devices cannot be listed");
                return devices;
            }
        };
        for device in all {
            let (Ok(id), Ok(description)) = (device.id(), device.description()) else {
                continue;
            };
            let (records, plays) = match description.direction() {
                DeviceDirection::Input => (true, false),
                DeviceDirection::Output => (false, true),
                DeviceDirection::Duplex => (true, true),
                _ => (device.supports_input(), device.supports_output()),
            };
            let device = Device {
                id: id.to_string(),
                name: device.to_string(),
            };
            if device.id == "alsa:null" {
                // Swallows everything, and says nothing.
                continue;
            }
            // What speakers play can be recorded as well, but not by a microphone.
            if records && !device.id.ends_with(".monitor") {
                devices.microphones.push(device.clone());
            }
            if plays {
                devices.speakers.push(device);
            }
        }
        devices
    }
}

pub(crate) fn host() -> cpal::Host {
    // The sound server knows devices by names that people understand, and
    // shares them with other applications.
    #[cfg(target_os = "linux")]
    if cpal::available_hosts().contains(&cpal::HostId::PulseAudio) {
        match cpal::host_from_id(cpal::HostId::PulseAudio) {
            Ok(host) => return host,
            Err(error) => tracing::info!(%error, "the sound server cannot be reached"),
        }
    }
    cpal::default_host()
}

/// Asks for small pieces where the system would choose large ones.
fn configure(config: &SupportedStreamConfig) -> StreamConfig {
    let mut result = config.config();
    if cfg!(target_os = "linux") {
        let wanted = config.sample_rate() / 100;
        result.buffer_size = match config.buffer_size() {
            SupportedBufferSize::Range { min, max } if min <= max => {
                BufferSize::Fixed(wanted.clamp(*min, *max))
            }
            _ => BufferSize::Fixed(wanted),
        };
    }
    result
}

/// Calls a generic function with the type of the samples of a device.
macro_rules! with_format {
    ($format:expr, $function:ident($($argument:expr),*)) => {
        match $format {
            SampleFormat::I8 => $function::<i8>($($argument),*),
            SampleFormat::I16 => $function::<i16>($($argument),*),
            SampleFormat::I24 => $function::<cpal::I24>($($argument),*),
            SampleFormat::I32 => $function::<i32>($($argument),*),
            SampleFormat::U8 => $function::<u8>($($argument),*),
            SampleFormat::U16 => $function::<u16>($($argument),*),
            SampleFormat::F64 => $function::<f64>($($argument),*),
            _ => $function::<f32>($($argument),*),
        }
    };
}

/// The threads of devices come from somewhere else, and most of them wait for their turn like
/// everybody. So this is called from in there every time, and asks for more once. On a Mac, the
/// system takes care of them.
fn hurry() -> impl FnMut() + Send + 'static {
    let mut is_done = cfg!(target_os = "macos");
    move || {
        if !std::mem::replace(&mut is_done, true) {
            Turn::First.take();
        }
    }
}

fn record(
    device: &cpal::Device,
    desk: Thread,
    lost: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<(cpal::Stream, Source), cpal::Error> {
    let config = device.default_input_config()?;
    let rate = config.sample_rate();
    let (producer, samples) = RingBuffer::new(rate as usize / SLACK);
    let format = config.sample_format();
    let config = configure(&config);
    let stream = with_format!(format, record_as(device, config, producer, desk, lost))?;
    stream.play()?;
    Ok((stream, Source { samples, rate }))
}

fn record_as<T: SizedSample>(
    device: &cpal::Device,
    config: StreamConfig,
    mut samples: Producer<f32>,
    desk: Thread,
    lost: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let mut hurry = hurry();
    let copy = move |data: &[T], _: &cpal::InputCallbackInfo| {
        hurry();
        for frame in data.chunks_exact(channels) {
            let sum: f32 = frame.iter().map(|s| f32::from_sample_(*s)).sum();
            // When nobody takes the samples, the newest ones are lost.
            let _ = samples.push(sum / channels as f32);
        }
        desk.unpark();
    };
    device.build_input_stream(config, copy, lost, None)
}

fn play(
    device: &cpal::Device,
    desk: Thread,
    lost: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<(cpal::Stream, Sink), cpal::Error> {
    let config = device.default_output_config()?;
    let rate = config.sample_rate();
    let (samples, consumer) = RingBuffer::new(rate as usize / SLACK);
    let sink = Sink {
        samples,
        rate,
        period: Arc::default(),
        shortages: Arc::default(),
    };
    let format = config.sample_format();
    let config = configure(&config);
    let stream = with_format!(format, play_as(device, config, consumer, &sink, desk, lost))?;
    stream.play()?;
    Ok((stream, sink))
}

fn play_as<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    mut samples: Consumer<[f32; 2]>,
    sink: &Sink,
    desk: Thread,
    lost: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels).max(1);
    let (period, shortages) = (Arc::clone(&sink.period), Arc::clone(&sink.shortages));
    let mut is_running = false;
    let mut hurry = hurry();
    let copy = move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
        hurry();
        period.store(data.len() / channels, Ordering::Relaxed);
        let mut is_short = false;
        for frame in data.chunks_exact_mut(channels) {
            let sample = samples.pop();
            is_short |= sample.is_err();
            let [left, right] = sample.unwrap_or_default();
            match frame {
                [only] => *only = T::from_sample_(f32::midpoint(left, right)),
                [first, second, rest @ ..] => {
                    *first = T::from_sample_(left);
                    *second = T::from_sample_(right);
                    rest.fill(T::EQUILIBRIUM);
                }
                [] => {}
            }
        }
        if is_short && is_running {
            shortages.fetch_add(1, Ordering::Relaxed);
        }
        is_running = !is_short;
        desk.unpark();
    };
    device.build_output_stream(config, copy, lost, None)
}
