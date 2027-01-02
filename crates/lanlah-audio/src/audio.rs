//! The thread that works on voices, and the handle to it.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle, Thread};
use std::time::{Duration, Instant};

use lanlah_keys::Reach;
use lanlah_punctual::{Rush, Turn};

use crate::cleaner::Effort;
use crate::desk::{Desk, Settings};
use crate::devices::{
    Attendant, Choice, Devices, Hardware, News, Order, Side, Sink, Source, Trouble, Wish,
};
use crate::machine::Machines;
use crate::resample::Resampler;
use crate::tape::{self, Deck, Tape};
use crate::weight::{Weight, Weights};
use crate::{Activation, BLOCK, Level, Packet, RATE, Reception, Recording, Sound, Track, Who};

/// Time between two reports about how loud everybody is.
const LEVELS: Duration = Duration::from_millis(50);
/// Time between two reports about how well everybody is received.
const RECEPTIONS: Duration = Duration::from_secs(1);
/// How long the speakers stay open after the last sound.
const LINGER: Duration = Duration::from_secs(3);
/// Blocks that may wait between the desk and the speakers in addition to what
/// they take at once. Only used when they have run dry before.
const SPARE: usize = 4;

/// The sound cannot be used.
#[derive(Debug, thiserror::Error)]
#[error("the sound cannot be used: {0}")]
pub struct AudioError(String);

/// What the sound has to report.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Event {
    /// A piece of the own voice is ready to be sent to everybody who gets a voice of this
    /// weight.
    Packet(Weight, Packet),
    /// How loud everybody is at the moment.
    Levels {
        /// The own voice.
        own: Level,
        /// The voices of others.
        others: Vec<(Who, Level)>,
    },
    /// How well everybody was received in the last second.
    Receptions(Vec<(Who, Reception)>),
    /// What it took in the last second to remove noise.
    Effort(Effort),
    /// What it took in the last second to change the own voice, if something does that.
    EffectEffort(Effort),
    /// The devices of this computer, as asked for.
    Devices(Devices),
    /// A device does not work, or it works again.
    Trouble(Side, Option<Trouble>),
}

enum Message {
    Settings(Box<Settings>),
    Fit(Machines),
    Talk(bool),
    Mute(bool),
    Deafen(bool),
    Press(bool),
    Serve(Weights),
    Test(bool),
    Receive(Track, u32, Packet),
    Remove(Track),
    Volume(Track, f32),
    Hold(Track, Duration),
    Start(Sound),
    Stop(Sound),
    Dub(HashMap<Sound, Recording>),
    Load(Deck),
    Source(Option<Source>),
    Sink(Option<Sink>),
    Quit,
}

type Report = Arc<dyn Fn(Event) + Send + Sync>;

/// Records the own voice and plays those of others.
///
/// Devices are only open while they are needed.
pub struct Audio {
    messages: Sender<Message>,
    orders: Sender<Order>,
    desk: Thread,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for Audio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Audio").finish_non_exhaustive()
    }
}

impl Audio {
    /// Prepares everything. No device is opened yet.
    ///
    /// `report` is called from the threads that work on voices, so it has to
    /// return quickly.
    ///
    /// # Errors
    ///
    /// Fails when there is not enough memory for the threads or for Opus.
    pub fn start(
        settings: Settings,
        hardware: Hardware,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self, AudioError> {
        let desk = Desk::new(settings).map_err(|error| AudioError(error.to_string()))?;
        let report: Report = Arc::new(report);
        let (messages, inbox) = mpsc::channel();
        let (sender, receiver) = mpsc::channel::<Sender<Order>>();
        let thread = {
            let report = Arc::clone(&report);
            thread::Builder::new()
                .name("voices".to_owned())
                .spawn(move || {
                    // Nothing can be done without the other thread.
                    if let Ok(orders) = receiver.recv() {
                        Worker::new(desk, inbox, orders, report).run();
                    }
                })
                .map_err(|error| AudioError(error.to_string()))?
        };
        let desk = thread.thread().clone();
        let news = {
            let (messages, desk) = (messages.clone(), desk.clone());
            move |news| {
                let message = match news {
                    News::Source(source) => Message::Source(source),
                    News::Sink(sink) => Message::Sink(sink),
                    News::Devices(devices) => return report(Event::Devices(devices)),
                    News::Trouble(side, trouble) => return report(Event::Trouble(side, trouble)),
                };
                // Fails only while everything shuts down.
                drop(messages.send(message));
                desk.unpark();
            }
        };
        let orders = Attendant::start(hardware, desk.clone(), news)
            .map_err(|error| AudioError(error.to_string()))?;
        drop(sender.send(orders.clone()));
        Ok(Self {
            messages,
            orders,
            desk,
            thread: Some(thread),
        })
    }

    fn send(&self, message: Message) {
        // The thread lives as long as this handle.
        drop(self.messages.send(message));
    }

    fn tell(&self, message: Message) {
        self.send(message);
        self.desk.unpark();
    }

    /// Changes how voices are recorded and played.
    pub fn configure(&self, settings: Settings) {
        self.tell(Message::Settings(Box::new(settings)));
    }

    /// Lets something else work on the own voice, instead of whatever does so at the moment.
    pub fn fit(&self, machines: Machines) {
        self.tell(Message::Fit(machines));
    }

    /// Starts or stops to record the own voice and to play those of others.
    pub fn talk(&self, is_talking: bool) {
        self.tell(Message::Talk(is_talking));
    }

    /// Switches the microphone off or on.
    pub fn mute(&self, is_muted: bool) {
        self.tell(Message::Mute(is_muted));
    }

    /// Stops to play the voices of others, or plays them again. Who hears
    /// nobody is not heard either.
    pub fn deafen(&self, is_deafened: bool) {
        self.tell(Message::Deafen(is_deafened));
    }

    /// Notes whether the key to talk is held, where the system does not say it
    /// by itself.
    pub fn press(&self, is_held: bool) {
        self.tell(Message::Press(is_held));
    }

    /// Changes how heavy the packets of the own voice are that somebody needs. At first,
    /// everybody gets [the heaviest ones](Weight::Full).
    pub fn serve(&self, weights: Weights) {
        self.tell(Message::Serve(weights));
    }

    /// Starts or stops to play what the microphone hears.
    pub fn test(&self, is_testing: bool) {
        self.tell(Message::Test(is_testing));
    }

    /// Takes a piece of what is heard of somebody else. A new session means that
    /// the numbers in the packets start again.
    pub fn receive(&self, track: Track, session: u32, packet: Packet) {
        // Sounds are held back for a while anyway, so nobody has to wake up.
        self.send(Message::Receive(track, session, packet));
    }

    /// Forgets a voice or the sound of a show that is over.
    pub fn remove(&self, track: Track) {
        self.tell(Message::Remove(track));
    }

    /// Changes how loud something is. 1 leaves it as it is.
    pub fn set_volume(&self, track: Track, volume: f32) {
        self.tell(Message::Volume(track, volume));
    }

    /// Holds something back for at least this long, so that it fits to what is seen.
    pub fn hold(&self, track: Track, least: Duration) {
        self.tell(Message::Hold(track, least));
    }

    /// Plays a sound.
    pub fn play(&self, sound: Sound) {
        self.tell(Message::Start(sound));
    }

    /// Stops a sound that goes on.
    pub fn stop(&self, sound: Sound) {
        self.tell(Message::Stop(sound));
    }

    /// Plays these instead of our own sounds.
    pub fn dub(&self, recordings: HashMap<Sound, Recording>) {
        self.tell(Message::Dub(recordings));
    }

    /// Makes a tape for sound that is ready before it is heard, like that of a film. Nobody in a
    /// call hears it, and whoever is deafened still does.
    #[must_use]
    pub fn tape(&self) -> Tape {
        let (tape, deck) = tape::tape(self.desk.clone());
        self.tell(Message::Load(deck));
        tape
    }

    /// Asks for the devices of this computer. They arrive as an event.
    pub fn list(&self) {
        drop(self.orders.send(Order::List));
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        drop(self.orders.send(Order::Quit));
        self.tell(Message::Quit);
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// The thread that works on voices.
struct Worker {
    desk: Desk,
    inbox: Receiver<Message>,
    orders: Sender<Order>,
    report: Report,
    source: Option<(Source, Resampler)>,
    /// Both sides are converted on their own.
    sink: Option<(Sink, [Resampler; 2])>,
    /// Samples as they come from the microphone.
    raw: Vec<f32>,
    /// Samples at the usual rate that do not fill a block yet.
    heard: Vec<f32>,
    /// Samples at the rate of the speakers, for both sides.
    ready: [Vec<f32>; 2],
    /// Blocks that wait in addition, because the speakers have run dry.
    spare: usize,
    shortages: u32,
    wish: Wish,
    /// When something was last to be heard.
    used: Option<Instant>,
    levels: Instant,
    receptions: Instant,
}

impl Worker {
    fn new(desk: Desk, inbox: Receiver<Message>, orders: Sender<Order>, report: Report) -> Self {
        let now = Instant::now();
        Self {
            desk,
            inbox,
            orders,
            report,
            source: None,
            sink: None,
            raw: Vec::new(),
            heard: Vec::new(),
            ready: <_>::default(),
            spare: 0,
            shortages: 0,
            wish: Wish::default(),
            used: None,
            levels: now,
            receptions: now,
        }
    }

    fn run(mut self) {
        Turn::First.take();
        let mut rush = None;
        loop {
            loop {
                match self.inbox.try_recv() {
                    Ok(Message::Quit) | Err(TryRecvError::Disconnected) => return,
                    Ok(message) => self.handle(message),
                    Err(TryRecvError::Empty) => break,
                }
            }
            self.feel();
            self.record();
            self.play();
            self.look_around();
            if self.wish == Wish::default() {
                rush = None;
                thread::park();
            } else {
                rush.get_or_insert_with(Rush::begin);
                // The devices wake this thread when they need something.
                thread::park_timeout(Duration::from_millis(20));
            }
        }
    }

    fn handle(&mut self, message: Message) {
        let report = Arc::clone(&self.report);
        let mut send = |weight, packet| report(Event::Packet(weight, packet));
        let desk = &mut self.desk;
        match message {
            Message::Settings(settings) => desk.configure(*settings),
            Message::Fit(machines) => desk.fit(machines),
            Message::Talk(is_talking) => {
                desk.hush(&mut send);
                desk.set_sending(is_talking);
            }
            Message::Mute(is_muted) => {
                if is_muted {
                    desk.hush(&mut send);
                }
                desk.is_muted = is_muted;
            }
            Message::Deafen(is_deafened) => {
                if is_deafened {
                    desk.hush(&mut send);
                }
                desk.is_deafened = is_deafened;
            }
            Message::Press(is_held) => desk.is_key_held = is_held,
            Message::Serve(weights) => desk.serve(weights),
            Message::Test(is_testing) => desk.set_testing(is_testing),
            Message::Receive(track, session, packet) => desk.receive(track, session, &packet),
            Message::Remove(track) => desk.remove(track),
            Message::Volume(track, volume) => desk.set_volume(track, volume),
            Message::Hold(track, least) => desk.hold(track, least),
            Message::Start(sound) => desk.start(sound),
            Message::Stop(sound) => desk.stop(sound),
            Message::Dub(recordings) => desk.dub(&recordings),
            Message::Load(deck) => desk.load(deck),
            Message::Source(source) => {
                self.heard.clear();
                self.source = source.map(|source| {
                    let resampler = Resampler::new(source.rate, RATE);
                    (source, resampler)
                });
            }
            Message::Sink(sink) => {
                self.spare = 0;
                self.shortages = 0;
                self.sink = sink.map(|sink| {
                    let resamplers = [(); 2].map(|()| Resampler::new(RATE, sink.rate));
                    (sink, resamplers)
                });
            }
            // Ends the loop before it gets here.
            Message::Quit => {}
        }
    }

    /// Finds out whether the key to talk is held.
    fn feel(&mut self) {
        let settings = self.desk.settings();
        let is_known = lanlah_keys::reach() == Reach::Everywhere;
        if is_known && settings.activation == Activation::Key && self.desk.is_sending {
            self.desk.is_key_held = lanlah_keys::is_held(settings.key);
        }
    }

    /// Works on everything the microphone has recorded.
    fn record(&mut self) {
        let Some((source, resampler)) = &mut self.source else {
            return;
        };
        self.raw.clear();
        while let Ok(sample) = source.samples.pop() {
            self.raw.push(sample);
        }
        resampler.process(&self.raw, &mut self.heard);
        // After a hiccup, being on time matters more than being complete.
        let late = (self.heard.len() / BLOCK).saturating_sub(10) * BLOCK;
        self.heard.drain(..late);
        let report = &self.report;
        let (blocks, _) = self.heard.as_chunks::<BLOCK>();
        for block in blocks {
            self.desk.record(*block, &mut |weight, packet| {
                report(Event::Packet(weight, packet));
            });
        }
        let done = blocks.len() * BLOCK;
        self.heard.drain(..done);
    }

    /// Prepares what the speakers will take next.
    fn play(&mut self) {
        let Some((sink, resamplers)) = &mut self.sink else {
            return;
        };
        let shortages = sink.shortages.load(Ordering::Relaxed);
        if shortages != self.shortages {
            self.shortages = shortages;
            self.spare = (self.spare + 1).min(SPARE);
            tracing::debug!(spare = self.spare, "the speakers ran dry");
        }
        let block = sink.rate as usize / 100;
        let period = sink.period.load(Ordering::Relaxed).max(block);
        let wanted = period + self.spare * block;
        let size = sink.samples.buffer().capacity();
        while size - sink.samples.slots() < wanted.min(size - 2 * block) {
            // So much of what was mixed before still has to be heard.
            let waiting = (size - sink.samples.slots() + period) as u32;
            self.desk.later = Duration::from_secs(1) * waiting / sink.rate.max(1);
            let mix = self.desk.play();
            for (side, resampler) in resamplers.iter_mut().enumerate() {
                self.ready[side].clear();
                resampler.process(&mix.map(|moment| moment[side]), &mut self.ready[side]);
            }
            for (left, right) in self.ready[0].iter().zip(&self.ready[1]) {
                // There is room, as was just checked.
                let _ = sink.samples.push([*left, *right]);
            }
        }
    }

    /// Reports what has happened, and asks for devices that are needed now.
    fn look_around(&mut self) {
        let now = Instant::now();
        let is_talking = self.desk.is_sending || self.desk.is_testing();
        if is_talking || self.desk.is_playing() {
            self.used = Some(now);
        }
        let is_used = self.used.is_some_and(|used| now - used < LINGER);
        let settings = self.desk.settings();
        let choose = |is_needed, device: &Option<String>| match device {
            _ if !is_needed => Choice::Closed,
            Some(id) => Choice::Certain(id.clone()),
            None => Choice::Usual,
        };
        let wish = Wish {
            microphone: choose(is_talking, &settings.microphone),
            speakers: choose(is_used, &settings.speakers),
        };
        if wish != self.wish {
            drop(self.orders.send(Order::Want(wish.clone())));
            self.wish = wish;
        }
        if is_talking && now - self.levels >= LEVELS {
            self.levels = now;
            let (own, others) = self.desk.levels();
            (self.report)(Event::Levels { own, others });
        }
        if is_talking && now - self.receptions >= RECEPTIONS {
            self.receptions = now;
            let receptions = self.desk.receptions();
            if !receptions.is_empty() {
                (self.report)(Event::Receptions(receptions));
            }
            if let Some(effort) = self.desk.effort() {
                (self.report)(Event::Effort(effort));
            }
            if let Some(effort) = self.desk.effect_effort() {
                (self.report)(Event::EffectEffort(effort));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;
    use std::sync::Mutex;

    use super::*;
    use crate::{Cleaning, Noise};

    /// Two people who hear each other without any devices.
    #[test]
    fn two_people_hear_each_other() {
        let settings = Settings {
            cleaning: Cleaning {
                echo: false,
                noise: Noise::Kept,
                level: false,
            },
            activation: Activation::Always,
            ..Settings::default()
        };
        let slots: [Arc<Mutex<Option<Audio>>>; 2] = [Arc::default(), Arc::default()];
        let heard: [Arc<Mutex<Vec<f32>>>; 2] = [Arc::default(), Arc::default()];
        for me in 0..2 {
            let position = Mutex::new(0_u32);
            let frequency = [400.0, 700.0][me];
            let microphone = Arc::new(move |block: &mut [f32]| {
                let mut position = position.lock().expect("nobody panics");
                for sample in block {
                    *position += 1;
                    *sample = (*position as f32 * frequency * TAU / 48_000.0).sin() * 0.3;
                }
            });
            let ear = Arc::clone(&heard[me]);
            let speakers = Arc::new(move |block: &[f32]| {
                ear.lock().expect("nobody panics").extend_from_slice(block);
            });
            let other = Arc::clone(&slots[1 - me]);
            let hardware = Hardware::Imagined {
                microphone,
                speakers,
            };
            let audio = Audio::start(settings.clone(), hardware, move |event| {
                if let Event::Packet(_, packet) = event
                    && let Some(other) = &*other.lock().expect("nobody panics")
                {
                    other.receive(Track::Voice(1), 1, packet);
                }
            })
            .expect("threads can be started");
            audio.talk(true);
            *slots[me].lock().expect("nobody panics") = Some(audio);
        }
        // Slow computers need a moment to find out how much they have to hold
        // ready.
        let began = Instant::now();
        for (me, frequency) in [(0, 700.0), (1, 400.0)] {
            loop {
                let left: Vec<f32> = {
                    let samples = heard[me].lock().expect("nobody panics");
                    samples.iter().step_by(2).copied().collect()
                };
                // How often the wave crosses zero tells its frequency.
                let end = &left[left.len().saturating_sub(24_000)..];
                let crossings = end.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
                let measured = crossings as f32 * 2.0;
                if left.len() > 48_000 && (measured - frequency).abs() < 12.0 {
                    break;
                }
                assert!(began.elapsed() < Duration::from_secs(20), "{measured} Hz");
                thread::sleep(Duration::from_millis(50));
            }
        }
        for slot in slots {
            drop(slot.lock().expect("nobody panics").take());
        }
    }
}
