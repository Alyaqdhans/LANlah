//! The sound of what somebody shows.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lanlah_punctual::Turn;

use crate::devices::Trouble;
use crate::encoder::{Kind, Rack};
use crate::tap::{Origin, Sample, Tap};
use crate::weight::{Shape, Weight, Weights};
use crate::{BLOCK, Packet, RATE};

/// Length of the heaviest packets.
const LENGTH: Duration = Duration::from_millis(20);
/// Blocks without any sound after which nothing is sent any more.
const PATIENCE: u32 = 30;
/// What nobody can hear, not even with the volume turned up.
const FAINT: f32 = 1e-5;
/// How long to wait before a lost sound is looked for again.
const PAUSE: Duration = Duration::from_millis(500);

/// What the thread that listens has to know.
#[derive(Debug)]
struct Wishes {
    /// Whether it should go on.
    is_wanted: AtomicBool,
    /// Bits per second of the heaviest packets.
    bitrate: AtomicU32,
    /// How heavy the packets are that somebody needs.
    weights: AtomicU8,
}

/// Records what the computer plays and encodes it, for as long as it exists.
#[derive(Debug)]
pub struct Soundtrack {
    wishes: Arc<Wishes>,
    thread: Option<JoinHandle<()>>,
}

impl Soundtrack {
    /// What the packets look like for everybody whose connection is good enough.
    #[must_use]
    pub const fn shape(bitrate: u32) -> Shape {
        Shape {
            bitrate,
            packet: LENGTH,
        }
    }

    /// Starts to listen. The times of the packets count from `began`.
    ///
    /// `report` is called for every packet from the thread that listens. If the
    /// sound cannot be recorded, it hears about that once, and then nothing more.
    ///
    /// # Errors
    ///
    /// Fails when there is not enough memory for a thread.
    pub fn open(
        origin: Origin,
        bitrate: u32,
        began: Instant,
        report: impl FnMut(Result<(Weight, Packet), Trouble>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let wishes = Arc::new(Wishes {
            is_wanted: AtomicBool::new(true),
            bitrate: AtomicU32::new(bitrate),
            weights: AtomicU8::new(Weights::from(Weight::Full).to_bits()),
        });
        let thread = {
            let wishes = Arc::clone(&wishes);
            thread::Builder::new()
                .name("soundtrack".to_owned())
                .spawn(move || record(&origin, &wishes, began, report))?
        };
        Ok(Self {
            wishes,
            thread: Some(thread),
        })
    }

    /// Changes how many bits per second are used at most.
    pub fn set_bitrate(&self, bitrate: u32) {
        self.wishes.bitrate.store(bitrate, Ordering::Relaxed);
    }

    /// Changes how heavy the packets are that somebody needs. At first, everybody gets [the
    /// heaviest ones](Weight::Full).
    pub fn serve(&self, weights: Weights) {
        let weights = weights.to_bits();
        self.wishes.weights.store(weights, Ordering::Relaxed);
    }
}

impl Drop for Soundtrack {
    fn drop(&mut self) {
        self.wishes.is_wanted.store(false, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            drop(thread.join());
        }
    }
}

fn record(
    origin: &Origin,
    wishes: &Wishes,
    began: Instant,
    mut report: impl FnMut(Result<(Weight, Packet), Trouble>),
) {
    Turn::First.take();
    let mut press = match Press::new(wishes.bitrate.load(Ordering::Relaxed)) {
        Ok(press) => press,
        Err(error) => {
            tracing::error!(%error, "there is no encoder for the sound of a show");
            return report(Err(Trouble::Broken));
        }
    };
    let mut tap = match Tap::open(origin) {
        Ok(tap) => tap,
        Err(trouble) => return report(Err(trouble)),
    };
    press.jump(began.elapsed());
    while wishes.is_wanted.load(Ordering::Relaxed) {
        let bitrate = wishes.bitrate.load(Ordering::Relaxed);
        let weights = wishes.weights.load(Ordering::Relaxed);
        press.encoders.set(Soundtrack::shape(bitrate));
        press.encoders.want(Weights::from_bits(weights));
        let mut send = |weight, packet| report(Ok((weight, packet)));
        let result = tap.listen(&mut |samples| press.take(samples, &mut send));
        if result.is_err() {
            // This happens when somebody restarts the sound of the whole computer.
            press.rest(&mut send);
            thread::park_timeout(PAUSE);
            tap = match Tap::open(origin) {
                Ok(tap) => tap,
                Err(trouble) => return report(Err(trouble)),
            };
            press.jump(began.elapsed());
        }
    }
}

/// Makes packets out of samples.
struct Press {
    encoders: Rack,
    /// Moments since the show began.
    clock: u32,
    /// Samples that do not fill a block yet.
    waiting: Vec<Sample>,
    /// Blocks since something was heard.
    quiet: u32,
}

impl Press {
    fn new(bitrate: u32) -> Result<Self, opus::Error> {
        Ok(Self {
            encoders: Rack::new(Kind::Everything, Soundtrack::shape(bitrate))?,
            clock: 0,
            waiting: Vec::with_capacity(2 * BLOCK),
            quiet: PATIENCE,
        })
    }

    /// Goes on at a later time.
    fn jump(&mut self, time: Duration) {
        self.clock = (time.as_micros() * u128::from(RATE) / 1_000_000) as u32;
    }

    fn take(&mut self, samples: &[Sample], send: &mut impl FnMut(Weight, Packet)) {
        self.waiting.extend_from_slice(samples);
        let (blocks, _) = self.waiting.as_chunks::<BLOCK>();
        let done = blocks.len() * BLOCK;
        for block in blocks {
            let samples = block.as_flattened();
            if samples.iter().any(|sample| sample.abs() > FAINT) {
                self.quiet = 0;
            } else {
                self.quiet = self.quiet.saturating_add(1);
            }
            if self.quiet < PATIENCE {
                self.encoders.push(self.clock, samples, send);
            } else if self.quiet == PATIENCE {
                self.encoders.pause(send);
            }
            self.clock = self.clock.wrapping_add(BLOCK as u32);
        }
        self.waiting.drain(..done);
    }

    /// Nothing will be heard for a while.
    fn rest(&mut self, send: &mut impl FnMut(Weight, Packet)) {
        self.waiting.clear();
        if self.quiet < PATIENCE {
            self.quiet = PATIENCE;
            self.encoders.pause(send);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;
    use std::sync::mpsc;

    use super::*;
    use crate::SILENCE;
    use crate::speaker::{Speaker, Track};
    use crate::tap::PITCHES;

    /// The strength of a tone on each side.
    fn strengths(blocks: &[crate::Mix], pitch: f32) -> [f32; 2] {
        std::array::from_fn(|side| {
            let mut sum = 0.0;
            for block in blocks {
                let (mut a, mut b) = (0.0, 0.0);
                for (position, moment) in block.iter().enumerate() {
                    let angle = position as f32 * pitch * TAU / RATE as f32;
                    a += moment[side] * angle.sin();
                    b += moment[side] * angle.cos();
                }
                sum += a.hypot(b) * 2.0 / BLOCK as f32;
            }
            sum / blocks.len() as f32
        })
    }

    #[test]
    fn both_sides_arrive_where_they_belong() {
        let (sender, packets) = mpsc::channel();
        let report = move |packet| drop(sender.send(packet));
        let began = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
        let soundtrack = Soundtrack::open(Origin::Imagination, 128_000, began, report).unwrap();
        let mut speaker = Speaker::new(Track::Show(1), 1.0, None);
        let mut heard = Vec::new();
        for count in 0..60 {
            let packet = packets.recv_timeout(Duration::from_secs(5)).unwrap();
            let (_, packet) = packet.unwrap();
            if count == 0 {
                // It has begun a second later than the show, and a busy computer takes a moment.
                assert!((48_000..96_000).contains(&packet.time), "{}", packet.time);
            }
            speaker.receive(1, &packet);
            for _ in 0..2 {
                let mut mix = SILENCE;
                speaker.play(&mut mix);
                heard.push(mix);
            }
        }
        // Nothing is recorded any more once it is gone.
        drop(soundtrack);
        assert!(packets.iter().count() < 10);
        let [low, high] = PITCHES.map(|pitch| strengths(&heard[60..], pitch));
        assert!((0.04..0.06).contains(&low[0]) && low[1] < 0.02, "{low:?}");
        assert!(
            (0.04..0.06).contains(&high[1]) && high[0] < 0.02,
            "{high:?}"
        );
    }

    #[test]
    fn nothing_is_sent_while_nothing_is_heard() {
        let mut press = Press::new(96_000).unwrap();
        let mut packets = Vec::new();
        let mut play = |press: &mut Press, blocks: usize, loudness: f32| {
            packets.clear();
            for _ in 0..blocks {
                let block: [Sample; BLOCK] =
                    std::array::from_fn(|i| [(i as f32 * 0.1).sin() * loudness; 2]);
                press.take(&block, &mut |_, packet| packets.push(packet));
            }
            packets.clone()
        };
        assert_eq!(play(&mut press, 100, 0.0), [], "nothing has begun yet");
        assert_eq!(play(&mut press, 20, 0.2).len(), 10);
        // It goes on for a moment, and then it says that there is a pause.
        let end = play(&mut press, 200, 0.0);
        let (sound, pause): (Vec<_>, Vec<_>) = end.iter().partition(|p| p.data.len() > 1);
        assert_eq!((sound.len(), pause.len()), (15, 2));
        let next = &play(&mut press, 2, 0.2)[0];
        // The time goes on during a pause.
        assert_eq!(next.time as usize, 320 * BLOCK);
    }

    /// A tone that is far too quiet for people is played and recorded again. There
    /// may be no speakers, and then there is nothing to be tested.
    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn the_own_sound_is_only_heard_on_its_own() {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

        // Whatever else the computer plays at the moment has next to nothing up here.
        const PITCH: f32 = 17_000.0;
        const LOUDNESS: f32 = 0.001;

        let Some(device) = crate::devices::host().default_output_device() else {
            return;
        };
        let Ok(config) = device.default_output_config() else {
            return;
        };
        let (rate, channels) = (config.sample_rate(), usize::from(config.channels()));
        let mut position = 0;
        let tone = move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            for frame in data.chunks_exact_mut(channels) {
                position = (position + 1) % rate;
                let time = position as f32 / rate as f32;
                frame.fill((time * PITCH * TAU).sin() * LOUDNESS);
            }
        };
        let stream = device.build_output_stream(config.config(), tone, |_| {}, None);
        let Some(stream) = stream.ok().filter(|stream| stream.play().is_ok()) else {
            return;
        };
        thread::sleep(Duration::from_millis(300));
        let hear = |origin| {
            let mut tap = Tap::open(&origin).unwrap();
            let mut samples: Vec<Sample> = Vec::new();
            while samples.len() < 50 * BLOCK {
                tap.listen(&mut |more| samples.extend_from_slice(more))
                    .unwrap();
            }
            strengths(&samples.as_chunks::<BLOCK>().0[10..], PITCH)
        };
        let own = hear(Origin::Program(std::process::id()));
        let others = hear(Origin::Everything);
        drop(stream);
        for side in own {
            assert!((side - LOUDNESS).abs() < LOUDNESS * 0.3, "{own:?}");
        }
        // Other programs may play something as well, but not this.
        let is_heard = others
            .iter()
            .all(|side| (side - LOUDNESS).abs() < LOUDNESS * 0.3);
        assert!(!is_heard, "{others:?}");
    }
}
