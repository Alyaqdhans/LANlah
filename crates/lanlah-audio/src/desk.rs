//! Everything that happens to voices, block by block.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use lanlah_keys::Chord;

use crate::cleaner::{Cleaner, Cleaning, Effort};
use crate::encoder::{Kind, Rack};
use crate::gate::Gate;
use crate::limiter::Limiter;
use crate::machine::Machines;
use crate::meter::{Meter, decibels};
use crate::speaker::{Speaker, Track, Who};
use crate::tape::Deck;
use crate::weight::{Shape, Weight, Weights};
use crate::{Activation, BLOCK, Level, Mix, Packet, Reception, Recording, SILENCE, Sound};

/// Blocks that are remembered while nobody talks. A voice is only recognised
/// after it has begun, and nobody should miss that.
const REMEMBERED: usize = 5;
/// How long one hears oneself later during a test.
const TEST_DELAY: usize = 60;

/// How voices are recorded and played.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The microphone to use, or the usual one of the system.
    pub microphone: Option<String>,
    /// The speakers to use, or the usual ones of the system.
    pub speakers: Option<String>,
    /// Volume of the microphone. 1 leaves it as it is.
    pub gain: f32,
    /// Volume of everything that is heard. 1 leaves it as it is.
    pub volume: f32,
    /// What is done to the sound of the microphone.
    pub cleaning: Cleaning,
    /// When others hear the microphone.
    pub activation: Activation,
    /// The key that is held to talk.
    pub key: Chord,
    /// What the packets of the own voice look like for everybody whose connection is good
    /// enough.
    pub shape: Shape,
    /// Holds the voices of others back for at least this long.
    pub buffer: Option<Duration>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            microphone: None,
            speakers: None,
            gain: 1.0,
            volume: 1.0,
            cleaning: Cleaning::default(),
            activation: Activation::default(),
            key: Chord::default(),
            shape: Shape {
                bitrate: 64_000,
                packet: Duration::from_millis(20),
            },
            buffer: None,
        }
    }
}

/// Everything that happens to voices, block by block.
#[expect(
    clippy::struct_excessive_bools,
    reason = "all combinations are possible"
)]
pub(crate) struct Desk {
    settings: Settings,

    cleaner: Cleaner,
    gate: Gate,
    encoders: Rack,
    /// Samples that were recorded so far.
    clock: u32,
    /// The last blocks nobody heard, and when they were recorded.
    remembered: VecDeque<(u32, [f32; BLOCK])>,
    own: Meter,
    pub(crate) is_sending: bool,
    pub(crate) is_muted: bool,
    pub(crate) is_deafened: bool,
    pub(crate) is_key_held: bool,
    /// Blocks one is about to hear oneself say.
    test: Option<VecDeque<[f32; BLOCK]>>,

    speakers: HashMap<Track, Speaker>,
    volumes: HashMap<Track, f32>,
    /// What waits for something that is seen, and for how long.
    held: HashMap<Track, Duration>,
    playing: Vec<(Sound, usize)>,
    sounds: HashMap<Sound, Arc<[f32]>>,
    decks: Vec<Deck>,
    /// How long it takes until somebody hears what is mixed now.
    pub(crate) later: Duration,
    limiter: Limiter,
}

impl Desk {
    pub(crate) fn new(settings: Settings) -> Result<Self, opus::Error> {
        Ok(Self {
            cleaner: Cleaner::new(settings.cleaning),
            gate: Gate::default(),
            encoders: Rack::new(Kind::Voice, settings.shape)?,
            clock: 0,
            remembered: VecDeque::with_capacity(REMEMBERED + 1),
            own: Meter::default(),
            is_sending: false,
            is_muted: false,
            is_deafened: false,
            is_key_held: false,
            test: None,
            speakers: HashMap::new(),
            volumes: HashMap::new(),
            held: HashMap::new(),
            playing: Vec::new(),
            sounds: HashMap::new(),
            decks: Vec::new(),
            later: Duration::ZERO,
            limiter: Limiter::default(),
            settings,
        })
    }

    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    pub(crate) fn configure(&mut self, settings: Settings) {
        self.cleaner.set(settings.cleaning);
        self.encoders.set(settings.shape);
        self.settings = settings;
        for (track, speaker) in &mut self.speakers {
            let held = self.held.get(track).copied();
            speaker.set_buffer(held.max(self.settings.buffer));
        }
    }

    /// Holds something back for at least this long.
    pub(crate) fn hold(&mut self, track: Track, least: Duration) {
        self.held.insert(track, least);
        if let Some(speaker) = self.speakers.get_mut(&track) {
            speaker.set_buffer(Some(least).max(self.settings.buffer));
        }
    }

    /// Changes how heavy the packets are that somebody needs.
    pub(crate) fn serve(&mut self, weights: Weights) {
        self.encoders.want(weights);
    }

    /// Starts or stops to play what the microphone hears.
    pub(crate) fn set_testing(&mut self, is_testing: bool) {
        if self.test.is_some() != is_testing {
            self.test = is_testing.then(VecDeque::new);
        }
    }

    /// Starts or stops to send what the microphone hears.
    pub(crate) fn set_sending(&mut self, is_sending: bool) {
        if is_sending && !self.is_sending {
            self.cleaner.begin();
        }
        self.is_sending = is_sending;
    }

    /// Lets something else work on the own voice.
    pub(crate) fn fit(&mut self, machines: Machines) {
        self.cleaner.fit(machines);
    }

    /// What it takes at the moment to remove noise.
    pub(crate) fn effort(&self) -> Option<Effort> {
        self.cleaner.effort()
    }

    /// What it takes at the moment to change the own voice.
    pub(crate) fn effect_effort(&self) -> Option<Effort> {
        self.cleaner.effect_effort()
    }

    pub(crate) fn is_testing(&self) -> bool {
        self.test.is_some()
    }

    pub(crate) fn set_volume(&mut self, track: Track, volume: f32) {
        self.volumes.insert(track, volume);
        if let Some(speaker) = self.speakers.get_mut(&track) {
            speaker.set_volume(volume);
        }
    }

    pub(crate) fn receive(&mut self, track: Track, session: u32, packet: &Packet) {
        let volume = self.volumes.get(&track).copied().unwrap_or(1.0);
        let buffer = self.held.get(&track).copied().max(self.settings.buffer);
        self.speakers
            .entry(track)
            .or_insert_with(|| Speaker::new(track, volume, buffer))
            .receive(session, packet);
    }

    pub(crate) fn remove(&mut self, track: Track) {
        self.speakers.remove(&track);
        self.held.remove(&track);
    }

    pub(crate) fn start(&mut self, sound: Sound) {
        self.sounds
            .entry(sound)
            .or_insert_with(|| sound.render().into());
        self.stop(sound);
        self.playing.push((sound, 0));
    }

    pub(crate) fn stop(&mut self, sound: Sound) {
        self.playing.retain(|(playing, _)| *playing != sound);
    }

    /// Plays these from now on, and our own sounds for everything that is not among them.
    pub(crate) fn dub(&mut self, recordings: &HashMap<Sound, Recording>) {
        let recordings = recordings.iter();
        self.sounds = recordings
            .map(|(sound, recording)| (*sound, recording.samples()))
            .collect();
        for (sound, position) in &mut self.playing {
            // Somebody may be calling right now.
            let samples = self.sounds.entry(*sound);
            let samples = samples.or_insert_with(|| sound.render().into());
            *position %= samples.len();
        }
    }

    /// Plays what somebody puts on a tape.
    pub(crate) fn load(&mut self, deck: Deck) {
        self.decks.push(deck);
    }

    /// Whether anything is heard or about to be heard.
    pub(crate) fn is_playing(&self) -> bool {
        !self.playing.is_empty() || self.decks.iter().any(Deck::is_running)
    }

    /// Takes a block from the microphone and hands over the packets it leads to.
    pub(crate) fn record(
        &mut self,
        mut block: [f32; BLOCK],
        send: &mut impl FnMut(Weight, Packet),
    ) {
        let time = self.clock;
        self.clock = time.wrapping_add(BLOCK as u32);
        for sample in &mut block {
            *sample = (*sample * self.settings.gain).clamp(-1.0, 1.0);
        }
        let is_silent = self.is_muted || self.is_deafened;
        let is_wanted = self.test.is_some() || self.is_sending && !is_silent;
        let voice = self.cleaner.clean(&mut block, is_wanted);
        let was_open = self.gate.is_open();
        let is_heard = if is_silent {
            self.gate.close();
            false
        } else {
            let activation = if self.test.is_some() && !self.is_sending {
                // Nobody holds a key to try the microphone.
                match self.settings.activation {
                    Activation::Key => Activation::Always,
                    other => other,
                }
            } else {
                self.settings.activation
            };
            self.gate
                .pass(activation, voice, decibels(&block), self.is_key_held)
        };
        self.own.add(&block, is_heard);
        if let Some(test) = &mut self.test {
            test.push_back(if is_heard { block } else { [0.0; BLOCK] });
        }
        if !self.is_sending {
            self.remembered.clear();
            return;
        }
        if is_heard {
            for (time, block) in self.remembered.drain(..) {
                self.encoders.push(time, &block, send);
            }
            self.encoders.push(time, &block, send);
        } else {
            if was_open {
                self.encoders.pause(send);
            }
            if is_silent {
                // Nothing that is said now may be heard later.
                self.remembered.clear();
            } else {
                self.remembered.push_back((time, block));
                if self.remembered.len() > REMEMBERED {
                    self.remembered.pop_front();
                }
            }
        }
    }

    /// Ends what is being said, for instance before leaving.
    pub(crate) fn hush(&mut self, send: &mut impl FnMut(Weight, Packet)) {
        if self.gate.is_open() {
            self.gate.close();
            self.encoders.pause(send);
        }
        self.remembered.clear();
    }

    /// Mixes the next block for the speakers.
    pub(crate) fn play(&mut self) -> Mix {
        let mut mix = SILENCE;
        for speaker in self.speakers.values_mut() {
            speaker.play(&mut mix);
        }
        if self.is_deafened {
            mix = SILENCE;
        }
        self.decks.retain(|deck| !deck.is_gone());
        for deck in &mut self.decks {
            deck.play(&mut mix, self.later);
        }
        for (sound, position) in &mut self.playing {
            let samples = &self.sounds[sound];
            for moment in &mut mix {
                let sample = samples.get(*position).copied().unwrap_or_default();
                *moment = moment.map(|sum| sum + sample);
                *position += 1;
                if sound.goes_on() {
                    *position %= samples.len();
                }
            }
        }
        self.playing
            .retain(|(sound, position)| *position < self.sounds[sound].len());
        if let Some(test) = &mut self.test
            && test.len() > TEST_DELAY
            && let Some(block) = test.pop_front()
        {
            for (moment, own) in mix.iter_mut().zip(block) {
                *moment = moment.map(|sum| sum + own);
            }
            test.truncate(2 * TEST_DELAY);
        }
        for sample in mix.as_flattened_mut() {
            *sample *= self.settings.volume;
        }
        self.limiter.run(&mut mix);
        self.cleaner
            .hear(&mix.map(|[left, right]| f32::midpoint(left, right)));
        mix
    }

    /// How loud everybody is.
    pub(crate) fn levels(&self) -> (Level, Vec<(Who, Level)>) {
        let others = self.speakers.iter();
        let others = others.filter_map(|(track, speaker)| Some((track.voice()?, speaker.level())));
        (self.own.level(), others.collect())
    }

    /// How well everybody was received since this was asked for last.
    pub(crate) fn receptions(&mut self) -> Vec<(Who, Reception)> {
        let others = self.speakers.iter_mut();
        others
            .filter_map(|(track, speaker)| Some((track.voice()?, speaker.reception())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;
    use crate::{Noise, RATE};

    /// A steady tone.
    fn tone(frequency: f32, loudness: f32) -> impl FnMut() -> [f32; BLOCK] {
        let mut position = 0;
        move || {
            std::array::from_fn(|_| {
                position += 1;
                (position as f32 * frequency * TAU / RATE as f32).sin() * loudness
            })
        }
    }

    /// Noise that is the same every time.
    fn noise(loudness: f32) -> impl FnMut() -> [f32; BLOCK] {
        let mut state = 1_u32;
        move || {
            std::array::from_fn(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * loudness
            })
        }
    }

    /// What the left ear hears. Voices are in the middle.
    fn left(mix: &Mix) -> [f32; BLOCK] {
        assert!(
            mix.iter()
                .all(|[left, right]| left.to_bits() == right.to_bits())
        );
        mix.map(|[left, _]| left)
    }

    /// Settings that leave the sound alone.
    fn plain() -> Settings {
        Settings {
            cleaning: Cleaning {
                echo: false,
                noise: Noise::Kept,
                level: false,
            },
            activation: Activation::Always,
            ..Settings::default()
        }
    }

    fn shape(bitrate: u32, milliseconds: u64) -> Shape {
        Shape {
            bitrate,
            packet: Duration::from_millis(milliseconds),
        }
    }

    fn desk(settings: Settings) -> Desk {
        let mut desk = Desk::new(settings).expect("Opus works");
        desk.is_sending = true;
        desk
    }

    /// Lets one desk hear what another one records, over a network that decides
    /// when every packet arrives, in blocks from now.
    fn talk(
        blocks: usize,
        sender: &mut Desk,
        receiver: &mut Desk,
        mut voice: impl FnMut() -> [f32; BLOCK],
        mut network: impl FnMut(&Packet) -> Option<usize>,
    ) -> Vec<[f32; BLOCK]> {
        let mut way: Vec<(usize, Packet)> = Vec::new();
        (0..blocks)
            .map(|now| {
                sender.record(voice(), &mut |_, packet| {
                    if let Some(delay) = network(&packet) {
                        way.push((now + delay, packet));
                    }
                });
                way.retain(|(time, packet)| {
                    if *time <= now {
                        receiver.receive(Track::Voice(1), 1, packet);
                    }
                    *time > now
                });
                left(&receiver.play())
            })
            .collect()
    }

    /// Decibels between the parts of a sound at a frequency and everything else.
    fn purity(blocks: &[[f32; BLOCK]], frequency: f32) -> f32 {
        // Short pieces, because speaking faster or slower shifts the wave.
        let mut sum = 0.0;
        for block in blocks {
            let (mut a, mut b, mut all) = (0.0, 0.0, 0.0);
            for (i, sample) in block.iter().enumerate() {
                let angle = i as f32 * frequency * TAU / RATE as f32;
                a += sample * angle.sin();
                b += sample * angle.cos();
                all += sample * sample;
            }
            let kept = 2.0 * (a * a + b * b) / BLOCK as f32;
            sum += 10.0 * (kept / (all - kept).max(1e-9)).log10();
        }
        sum / blocks.len() as f32
    }

    #[test]
    fn a_voice_arrives() {
        for milliseconds in [10, 20, 40] {
            let settings = Settings {
                shape: shape(64_000, milliseconds),
                ..plain()
            };
            let (mut from, mut to) = (desk(settings), desk(plain()));
            let heard = talk(200, &mut from, &mut to, tone(500.0, 0.3), |_| Some(0));
            let purity = purity(&heard[100..], 500.0);
            assert!(purity > 20.0, "{milliseconds} ms: {purity:.0} dB");
            let level = decibels(&heard[150]);
            assert!((level + 13.5).abs() < 1.5, "{level:.1} dB");
            let reception = to.receptions()[0].1;
            assert!(reception.invented < 0.05, "{reception:?}");
        }
    }

    #[test]
    fn packets_that_come_late_or_never_are_hidden() {
        let (mut from, mut to) = (desk(plain()), desk(plain()));
        let mut chance = 7_u32;
        let heard = talk(1000, &mut from, &mut to, tone(500.0, 0.3), |_| {
            chance = chance.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            // Three percent never arrive, the others need up to 40 ms.
            let is_lost = (chance >> 16).is_multiple_of(33);
            (!is_lost).then_some((chance >> 20) as usize % 5)
        });
        let quiet = heard[200..]
            .iter()
            .filter(|block| decibels(block) < -25.0)
            .count();
        assert!(quiet < 12, "{quiet} blocks are missing");
        let purity = purity(&heard[200..], 500.0);
        assert!(purity > 15.0, "{purity:.0} dB");
    }

    #[test]
    fn a_calm_network_needs_little_buffer() {
        let (mut from, mut to) = (desk(plain()), desk(plain()));
        talk(1500, &mut from, &mut to, tone(500.0, 0.3), |_| Some(0));
        let buffer = to.receptions()[0].1.buffer;
        assert!(buffer <= Duration::from_millis(60), "{buffer:?}");
    }

    #[test]
    fn what_waits_for_pictures_is_heard_later() {
        let (mut from, mut to) = (desk(plain()), desk(plain()));
        let track = Track::Voice(1);
        let mut talk = |to: &mut Desk| {
            let heard = talk(600, &mut from, to, tone(500.0, 0.3), |_| Some(0));
            // Nobody hears a gap or a leap when that changes.
            let heard = &heard[100..];
            let quiet = heard.iter().filter(|block| decibels(block) < -25.0);
            assert!(quiet.count() < 5);
            to.receptions()[0].1.buffer.as_millis()
        };
        let usual = talk(&mut to);
        to.hold(track, Duration::from_millis(200));
        let held = talk(&mut to);
        assert!((190..240).contains(&held), "{usual} and {held} ms");
        // The settings do not make it shorter.
        to.configure(Settings {
            buffer: Some(Duration::from_millis(100)),
            ..plain()
        });
        assert!(talk(&mut to) > 180);
        to.hold(track, Duration::ZERO);
        let settled = talk(&mut to);
        assert!((90..150).contains(&settled), "{settled} ms");
        to.configure(plain());
        talk(&mut to);
        assert!(talk(&mut to) <= usual + 20);
    }

    #[test]
    fn everything_can_be_changed_while_talking() {
        let (mut from, mut to) = (desk(plain()), desk(plain()));
        let mut voice = tone(500.0, 0.3);
        let mut heard = Vec::new();
        for step in 0..600 {
            if step % 7 == 0 {
                let bitrate = [16_000, 64_000, 128_000][step / 7 % 3];
                from.configure(Settings {
                    shape: shape(bitrate, [10, 20, 40, 60][step / 7 % 4]),
                    ..plain()
                });
            }
            from.record(voice(), &mut |_, packet| {
                to.receive(Track::Voice(1), 1, &packet);
            });
            heard.push(left(&to.play()));
        }
        let quiet = heard[100..].iter().filter(|b| decibels(b) < -30.0).count();
        assert!(quiet < 25, "{quiet} blocks are missing");
    }

    #[test]
    fn somebody_who_gets_a_lighter_voice_misses_nothing() {
        let (mut from, mut to) = (desk(plain()), desk(plain()));
        let mut voice = tone(500.0, 0.3);
        let mut heard = Vec::new();
        let mut bytes = [0; Weight::ALL.len()];
        // What they get, up to when they have heard everything, and the number of the next
        // packet.
        let (mut weight, mut end, mut number) = (Weight::Full, None, 0);
        for step in 0..1200 {
            // Somebody else needs the others as well now and then.
            let wanted = Weight::ALL[step / 137 % 3];
            let others = [wanted, Weight::ALL[step / 90 % 3]];
            from.serve(others.into_iter().collect());
            from.record(voice(), &mut |other, packet| {
                bytes[other as usize] += packet.data.len();
                if other == wanted && other != weight && end.is_none_or(|end| end == packet.time) {
                    weight = other;
                } else if other == wanted && end == Some(packet.end()) {
                    weight = other;
                    return;
                }
                if other == weight {
                    assert!(end.is_none_or(|end| end == packet.time), "there is a gap");
                    end = Some(packet.end());
                    to.receive(Track::Voice(1), 1, &Packet { number, ..packet });
                    number = number.wrapping_add(1);
                }
            });
            heard.push(left(&to.play()));
        }
        assert!(bytes.iter().all(|bytes| *bytes > 1000), "{bytes:?}");
        let quiet = heard[100..].iter().filter(|b| decibels(b) < -30.0).count();
        assert!(quiet < 6, "{quiet} blocks are missing");
        let purity = purity(&heard[100..], 500.0);
        assert!(purity > 20.0, "{purity:.0} dB");
    }

    #[test]
    fn nothing_is_encoded_for_nobody() {
        let mut desk = desk(plain());
        let mut voice = tone(500.0, 0.3);
        let mut count = |desk: &mut Desk| {
            let mut packets = [0; Weight::ALL.len()];
            for _ in 0..48 {
                desk.record(voice(), &mut |weight, _| packets[weight as usize] += 1);
            }
            packets
        };
        assert_eq!(count(&mut desk), [24, 0, 0]);
        desk.serve(Weights::default());
        assert_eq!(count(&mut desk), [0, 0, 0]);
        desk.serve(Weight::ALL.into_iter().collect());
        assert_eq!(count(&mut desk), [24, 12, 8]);
    }

    #[test]
    fn nothing_is_sent_while_muted() {
        let mut desk = desk(plain());
        let mut voice = tone(500.0, 0.3);
        let mut packets = Vec::new();
        for _ in 0..20 {
            desk.record(voice(), &mut |_, packet| packets.push(packet));
        }
        assert_eq!(packets.len(), 10);
        desk.is_muted = true;
        packets.clear();
        for _ in 0..20 {
            desk.record(voice(), &mut |_, packet| packets.push(packet));
        }
        // Only the news that a pause begins.
        assert_eq!(packets.len(), 2);
        assert!(packets.iter().all(|packet| packet.data.len() == 1));
        desk.is_muted = false;
        packets.clear();
        desk.record(voice(), &mut |_, packet| packets.push(packet));
        desk.record(voice(), &mut |_, packet| packets.push(packet));
        assert_eq!(packets.len(), 1, "what was said while muted stays secret");
    }

    #[test]
    fn pauses_are_silent_and_words_come_back_whole() {
        let (mut from, mut to) = (
            desk(Settings {
                activation: Activation::Voice {
                    threshold: Some(-30.0),
                },
                ..plain()
            }),
            desk(plain()),
        );
        let mut voice = tone(500.0, 0.3);
        let mut now = 0;
        let heard = talk(
            800,
            &mut from,
            &mut to,
            move || {
                now += 1;
                let block = voice();
                if (200..400).contains(&now) {
                    [0.0; BLOCK]
                } else {
                    block
                }
            },
            |_| Some(1),
        );
        assert!(decibels(&heard[190]) > -20.0);
        let pause = &heard[260..395];
        assert!(pause.iter().all(|block| decibels(block) < -55.0));
        let back = heard[395..].iter().position(|b| decibels(b) > -20.0);
        assert!(back.is_some_and(|blocks| blocks < 15), "{back:?}");
        assert!(purity(&heard[440..], 500.0) > 20.0);
    }

    #[test]
    fn echo_is_removed() {
        let settings = |echo| Settings {
            cleaning: Cleaning {
                echo,
                noise: Noise::Kept,
                level: false,
            },
            activation: Activation::Always,
            ..Settings::default()
        };
        let left = [false, true].map(|echo| {
            let mut left = 0.0;
            let mut desk = desk(settings(echo));
            let mut far = noise(0.25);
            // The sound of the speakers reaches the microphone 60 ms later.
            let mut room: VecDeque<[f32; BLOCK]> = VecDeque::from([[0.0; BLOCK]; 6]);
            for step in 0..1200 {
                let played = far();
                desk.cleaner.hear(&played);
                room.push_back(played.map(|sample| sample * 0.4));
                let mut heard = room.pop_front().expect("there are six");
                desk.cleaner.clean(&mut heard, true);
                if step >= 900 {
                    left += decibels(&heard) / 300.0;
                }
            }
            left
        });
        let gain = left[0] - left[1];
        assert!(gain > 25.0, "only {gain:.0} dB of the echo are gone");
    }

    #[test]
    fn steady_noise_is_removed() {
        for kind in [Noise::Steady, Noise::Most, Noise::Everything] {
            let mut cleaner = Cleaner::new(Cleaning {
                echo: false,
                noise: kind,
                level: false,
            });
            let mut fan = noise(0.03);
            let (mut before, mut after) = (0.0, 0.0);
            for step in 0..600 {
                if step % 200 == 0 {
                    // This is not about how long it takes. A busy computer would do less.
                    cleaner.begin();
                }
                let mut block = fan();
                let loud = decibels(&block);
                cleaner.clean(&mut block, true);
                if step >= 400 {
                    before += loud / 200.0;
                    after += decibels(&block) / 200.0;
                }
            }
            let gain = before - after;
            assert!(
                gain > 10.0,
                "{kind:?}: only {gain:.0} dB of the noise are gone"
            );
        }
    }

    #[test]
    fn many_voices_stay_below_the_limit() {
        let mut to = desk(plain());
        for who in 0..8 {
            let mut from = desk(plain());
            let mut voice = tone(200.0 + who as f32 * 90.0, 0.6);
            for _ in 0..40 {
                from.record(voice(), &mut |_, packet| {
                    to.receive(Track::Voice(who), 1, &packet);
                });
            }
        }
        for _ in 0..40 {
            assert!(left(&to.play()).iter().all(|sample| sample.abs() <= 0.96));
        }
    }

    #[test]
    fn sounds_can_be_others() {
        // A quarter of a second, always on the same side.
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        wav.extend([1, 0, 1, 0, 0x80, 0xbb, 0, 0, 0, 0x77, 1, 0, 2, 0, 16, 0]);
        wav.extend(b"data\xff\xff\xff\xff");
        wav.extend([0, 0x40].repeat(12_000));
        let recording = Recording::read(&wav).unwrap();
        let mut desk = desk(plain());
        // In the middle of our own.
        desk.start(Sound::Ring);
        for _ in 0..100 {
            desk.play();
        }
        desk.dub(&HashMap::from([(Sound::Ring, recording)]));
        // What the limiter still holds is from before.
        desk.play();
        for _ in 0..200 {
            let block = left(&desk.play());
            assert!(block.iter().all(|sample| *sample >= -0.001));
        }
        assert!(desk.is_playing(), "it goes on like ours");
        // Whatever is not among them is ours.
        desk.stop(Sound::Ring);
        desk.start(Sound::Join);
        let blocks: Vec<_> = (0..20).flat_map(|_| left(&desk.play())).collect();
        assert!(blocks.iter().any(|sample| *sample < -0.05));
        desk.dub(&HashMap::new());
        desk.stop(Sound::Join);
        desk.start(Sound::Ring);
        let blocks: Vec<_> = (0..20).flat_map(|_| left(&desk.play())).collect();
        assert!(blocks.iter().any(|sample| *sample < -0.05));
    }

    #[test]
    fn sounds_are_played_to_the_end() {
        let mut desk = desk(plain());
        desk.start(Sound::Mute);
        let blocks = (0..200)
            .take_while(|_| {
                desk.play();
                desk.is_playing()
            })
            .count();
        assert!((5..40).contains(&blocks), "{blocks}");
        desk.start(Sound::Ring);
        for _ in 0..1000 {
            desk.play();
        }
        assert!(desk.is_playing(), "it rings until somebody answers");
        desk.stop(Sound::Ring);
        assert!(!desk.is_playing());
    }
}
