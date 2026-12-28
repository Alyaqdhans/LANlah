//! The voice of somebody else, or the sound of what they show.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use lanlah_shield::shielded;
use neteq::{
    AudioFrame, Config, NetEq, OutputSpeechType, RtpHeader, RtpPacketInfo, SdpAudioFormat,
};

use crate::decoder::Decoders;
use crate::meter::{Level, Meter};
use crate::rests::{Next, Rests};
use crate::{BLOCK, Mix, Packet, RATE};

/// What packets call Opus. Any number does.
const OPUS: u8 = 1;

/// Identifies a person.
pub type Who = u64;

/// Something of somebody that is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Track {
    /// Their voice.
    Voice(Who),
    /// The sound of what they show.
    Show(Who),
}

impl Track {
    /// Whose voice it is, if it is one.
    pub(crate) fn voice(self) -> Option<Who> {
        match self {
            Self::Voice(who) => Some(who),
            Self::Show(_) => None,
        }
    }
}

/// How well a voice arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reception {
    /// How long packets are held back so that late ones are not missed.
    pub buffer: Duration,
    /// Share of the sound that had to be made up, because packets were lost or
    /// far too late.
    pub invented: f32,
}

/// The voice of somebody else, or the sound of what they show.
///
/// Packets arrive too early, too late, in the wrong order or not at all. The
/// jitter buffer of `WebRTC` makes a steady voice out of that: it holds packets back
/// just as long as necessary, speaks a little faster or slower to change that
/// time, and fills gaps. When they have to wait for pictures, [`Rests`] help it.
pub(crate) struct Speaker {
    jitter: NetEq,
    channels: usize,
    /// What the packets in the buffer belong to.
    session: Option<u32>,
    /// How long packets are held back at least, in milliseconds.
    least: i32,
    rests: Rests,
    /// The last packets, as long as it waits. If it has to catch up at once, only some of them
    /// are played.
    last: VecDeque<Packet>,
    frame: AudioFrame,
    volume: f32,
    meter: Meter,
    /// Samples that were played and made up when the reception was asked for last.
    before: (u64, u64),
}

/// Packets that can be held back. Some are only 10 ms long, and a quarter of the room has to stay
/// free, so this is enough for three seconds.
const SHELF: usize = 400;

fn milliseconds(buffer: Option<Duration>) -> i32 {
    buffer.unwrap_or_default().as_millis() as i32
}

/// An empty jitter buffer that holds packets back for at least this long.
fn jitter(channels: usize, least: i32) -> NetEq {
    let config = Config {
        sample_rate_hz: RATE as i32,
        max_packets_in_buffer: SHELF,
        enable_muted_state: true,
        ..Config::default()
    };
    let mut jitter = NetEq::builder(config)
        .decoder_factory(Arc::new(Decoders))
        .build();
    let format = SdpAudioFormat::new("opus", RATE as i32, channels);
    jitter.set_codecs(&BTreeMap::from([(i32::from(OPUS), format)]));
    jitter.set_base_minimum_delay_ms(least);
    jitter
}

impl Speaker {
    pub(crate) fn new(track: Track, volume: f32, buffer: Option<Duration>) -> Self {
        let least = milliseconds(buffer);
        let channels = match track {
            Track::Voice(_) => 1,
            Track::Show(_) => 2,
        };
        Self {
            jitter: jitter(channels, least),
            channels,
            session: None,
            least,
            rests: Rests::default(),
            last: VecDeque::new(),
            frame: AudioFrame::new(),
            volume,
            meter: Meter::default(),
            before: (0, 0),
        }
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    /// Holds packets back for at least this long.
    pub(crate) fn set_buffer(&mut self, buffer: Option<Duration>) {
        self.least = milliseconds(buffer);
        self.jitter.set_base_minimum_delay_ms(self.least);
    }

    /// Takes a packet. With a new session, for instance because somebody has
    /// started LANlah again, the numbers and times have nothing to do with the
    /// ones before.
    pub(crate) fn receive(&mut self, session: u32, packet: &Packet) {
        if self
            .session
            .replace(session)
            .is_some_and(|before| before != session)
        {
            self.begin_again();
            self.last.clear();
        }
        if self.rests.is_held() {
            self.last.push_back(packet.clone());
            if self.last.len() > SHELF {
                self.last.pop_front();
            }
        } else {
            self.last.clear();
        }
        self.insert(packet);
    }

    /// Puts a packet into the buffer.
    fn insert(&mut self, packet: &Packet) {
        let header = RtpHeader {
            marker_bit: false,
            payload_type: OPUS,
            sequence_number: packet.number,
            timestamp: packet.time,
            ssrc: self.session.unwrap_or_default(),
        };
        let info = RtpPacketInfo::new(&header, None);
        match shielded(|| self.jitter.insert_packet(&header, &packet.data, info)) {
            Some(Ok(())) => {}
            Some(Err(error)) => tracing::debug!(%error, "a piece of sound was refused"),
            None => self.begin_again(),
        }
    }

    /// Forgets everything that has arrived.
    fn begin_again(&mut self) {
        let old = std::mem::replace(&mut self.jitter, jitter(self.channels, self.least));
        // After a failure, nobody knows what state it is in.
        shielded(|| drop(old));
        self.before = (0, 0);
    }

    /// Forgets everything apart from so many of the last milliseconds.
    fn skip(&mut self, stays: i32) {
        self.begin_again();
        let last = std::mem::take(&mut self.last);
        let newest = last.back().map_or(0, |packet| packet.time);
        let stays = stays.unsigned_abs() * (RATE / 1000);
        let is_wanted = |packet: &&Packet| newest.wrapping_sub(packet.time) <= stays;
        for packet in last.iter().filter(is_wanted) {
            self.insert(packet);
        }
        self.last = last;
    }

    /// Gets the next block out of the buffer. Returns whether that was possible.
    fn draw(&mut self) -> bool {
        let played = shielded(|| self.jitter.get_audio(&mut self.frame, None));
        if matches!(played, Some(Ok(_))) {
            return true;
        }
        tracing::debug!("a sound could not be played");
        if played.is_none() {
            self.begin_again();
        }
        false
    }

    /// The highest level of the block that was drawn last.
    fn peak(&self) -> f32 {
        let samples = self.frame.data().iter();
        let peak = samples.map(|sample| sample.unsigned_abs()).max();
        f32::from(peak.unwrap_or_default()) / 32768.0
    }

    /// Adds the next block to a mix.
    pub(crate) fn play(&mut self, mix: &mut Mix) {
        let buffer = self.jitter.current_network_statistics();
        let next = self.rests.next(
            buffer.current_buffer_size_ms.into(),
            self.least,
            buffer.preferred_buffer_size_ms.into(),
        );
        let is_heard = match next {
            Next::Rest => false,
            Next::Skip(stays) => {
                self.skip(stays);
                false
            }
            Next::Play | Next::Begin | Next::End => self.draw(),
        };
        if !is_heard {
            self.meter.add(&[0.0; BLOCK], false);
            return;
        }
        self.rests.hear(self.peak());
        let (mut gain, end) = match next {
            Next::Begin => (0.0, 1.0),
            Next::End => (1.0, 0.0),
            _ => (1.0, 1.0),
        };
        let step = (end - gain) / BLOCK as f32;
        // One channel is in the middle. The first one also stands for how loud
        // it is.
        let channels = self.frame.num_channels.max(1);
        let sample = |value: i16| f32::from(value) / 32768.0;
        let mut first = [0.0; BLOCK];
        let moments = self.frame.data().chunks_exact(channels);
        for ((sum, first), moment) in mix.iter_mut().zip(&mut first).zip(moments) {
            *first = sample(moment[0]);
            sum[0] += *first * self.volume * gain;
            sum[1] += sample(moment[channels - 1]) * self.volume * gain;
            gain += step;
        }
        let is_speech = matches!(
            self.frame.speech_type,
            OutputSpeechType::NormalSpeech | OutputSpeechType::Plc
        );
        self.meter.add(&first, is_speech);
    }

    pub(crate) fn level(&self) -> Level {
        self.meter.level()
    }

    /// How well the voice arrived since this was asked for last.
    pub(crate) fn reception(&mut self) -> Reception {
        let all = self.jitter.lifetime_statistics();
        // Silence that fills a pause is not a gap. The counters are corrected
        // afterwards sometimes, so they can go back a little.
        let gaps = all
            .concealed_samples
            .saturating_sub(all.silent_concealed_samples);
        let played = all.total_samples_received.saturating_sub(self.before.0);
        let invented = gaps.saturating_sub(self.before.1);
        self.before = (all.total_samples_received, gaps);
        Reception {
            buffer: Duration::from_millis(self.jitter.filtered_current_delay_ms().max(0) as u64),
            invented: (invented as f32 / played.max(1) as f32).min(1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use opus::{Application, Channels, Encoder};

    use super::*;
    use crate::SILENCE;

    /// Numbers that look random and are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % sides
        }
    }

    /// Real packets of all lengths, for one channel and for two.
    fn genuine() -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        for channels in [Channels::Mono, Channels::Stereo] {
            for application in [Application::Voip, Application::LowDelay] {
                let mut encoder = Encoder::new(RATE, channels, application).unwrap();
                for length in [120, 240, 480, 960, 1920, 2880] {
                    let sound: Vec<f32> = (0..length * channels as usize)
                        .map(|sample| (sample as f32 * 0.05).sin() * 0.4)
                        .collect();
                    let mut packet = vec![0; 1500];
                    let size = encoder.encode_float(&sound, &mut packet).unwrap();
                    packet.truncate(size);
                    packets.push(packet);
                }
            }
        }
        packets
    }

    /// Sends a tone for two seconds and returns how loud the last second was.
    fn hum(speaker: &mut Speaker, session: u32) -> f32 {
        let mut encoder = Encoder::new(RATE, Channels::Mono, Application::Voip).unwrap();
        let mut loudest = 0.0_f32;
        for step in 0..100_u32 {
            let sound: Vec<f32> = (0..960)
                .map(|sample| ((step * 960 + sample) as f32 * 0.05).sin() * 0.4)
                .collect();
            let packet = Packet {
                number: step as u16,
                time: step * 960,
                data: encoder.encode_vec_float(&sound, 1000).unwrap().into(),
            };
            speaker.receive(session, &packet);
            for _ in 0..2 {
                let mut mix = SILENCE;
                speaker.play(&mut mix);
                if step >= 50 {
                    let samples = mix.as_flattened().iter();
                    loudest = samples.fold(loudest, |most, sample| most.max(sample.abs()));
                }
            }
        }
        loudest
    }

    #[test]
    fn somebody_who_starts_again_is_heard_at_once() {
        for track in [Track::Voice(1), Track::Show(1)] {
            let mut speaker = Speaker::new(track, 1.0, None);
            for session in 0..3 {
                let loudest = hum(&mut speaker, session);
                assert!((0.2..0.7).contains(&loudest), "{session}: {loudest}");
            }
        }
    }

    #[test]
    fn a_voice_waits_for_the_pictures_that_belong_to_it() {
        let mut encoder = Encoder::new(RATE, Channels::Mono, Application::Voip).unwrap();
        let mut speaker = Speaker::new(Track::Voice(1), 1.0, None);
        let mut step = 0_u32;
        let mut talk = |speaker: &mut Speaker, seconds: u32| {
            speaker.reception();
            for _ in 0..seconds * 100 {
                let sound: Vec<f32> = (0..480)
                    .map(|sample| ((step * 480 + sample) as f32 * 0.05).sin() * 0.4)
                    .collect();
                let packet = Packet {
                    number: step as u16,
                    time: step * 480,
                    data: encoder.encode_vec_float(&sound, 1000).unwrap().into(),
                };
                speaker.receive(1, &packet);
                speaker.play(&mut SILENCE.clone());
                step += 1;
            }
            speaker.reception()
        };
        assert!(talk(&mut speaker, 3).buffer < Duration::from_millis(100));
        // That is the longest that a show is ever held back.
        speaker.set_buffer(Some(Duration::from_millis(2400)));
        talk(&mut speaker, 10);
        let reception = talk(&mut speaker, 5);
        assert!(
            (2300..2600).contains(&reception.buffer.as_millis()),
            "{reception:?}"
        );
        assert!(reception.invented < 0.01, "{reception:?}");
        speaker.set_buffer(None);
        talk(&mut speaker, 15);
        let reception = talk(&mut speaker, 5);
        assert!(
            reception.buffer < Duration::from_millis(200),
            "{reception:?}"
        );
        assert!(reception.invented < 0.01, "{reception:?}");
    }

    #[test]
    fn left_and_right_stay_apart() {
        let mut encoder = Encoder::new(RATE, Channels::Stereo, Application::Audio).unwrap();
        let mut speaker = Speaker::new(Track::Show(1), 0.5, None);
        let mut sides = [0.0_f32; 2];
        for step in 0..100_u32 {
            // Only the left side makes a sound.
            let sound: Vec<f32> = (0..960)
                .flat_map(|moment| [((step * 960 + moment) as f32 * 0.05).sin() * 0.4, 0.0])
                .collect();
            let packet = Packet {
                number: step as u16,
                time: step * 960,
                data: encoder.encode_vec_float(&sound, 1000).unwrap().into(),
            };
            speaker.receive(1, &packet);
            for _ in 0..2 {
                let mut mix = SILENCE;
                speaker.play(&mut mix);
                if step >= 50 {
                    for moment in mix {
                        sides[0] = sides[0].max(moment[0].abs());
                        sides[1] = sides[1].max(moment[1].abs());
                    }
                }
            }
        }
        assert!((0.17..0.23).contains(&sides[0]), "{sides:?}");
        assert!(sides[1] < 0.01, "{sides:?}");
    }

    #[test]
    fn whatever_arrives_a_voice_is_heard_again_afterwards() {
        let genuine = genuine();
        for seed in 1..=40_u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let track = if seed % 2 == 0 {
                Track::Voice(1)
            } else {
                Track::Show(1)
            };
            let mut speaker = Speaker::new(track, 1.0, None);
            let (mut number, mut time, mut session) = (0_u16, 0_u32, 0);
            for _ in 0..600 {
                let mut data = genuine[dice.roll(genuine.len() as u64) as usize].clone();
                match dice.roll(8) {
                    0 => data.truncate(dice.roll(data.len() as u64 + 1) as usize),
                    1 => data = (0..dice.roll(1400)).map(|_| dice.roll(256) as u8).collect(),
                    2 => {
                        let place = dice.roll(data.len() as u64) as usize;
                        data[place] ^= dice.roll(255) as u8 + 1;
                    }
                    _ => {}
                }
                match dice.roll(12) {
                    0 => number = dice.roll(1 << 16) as u16,
                    1 => time = dice.roll(1 << 32) as u32,
                    2 => (number, time) = (number.wrapping_sub(3), time.wrapping_sub(2880)),
                    3 => session = dice.roll(4) as u32,
                    4 => time = time.wrapping_add(1 << 31),
                    _ => {}
                }
                let packet = Packet {
                    number,
                    time,
                    data: Bytes::from(data),
                };
                speaker.receive(session, &packet);
                number = number.wrapping_add(1);
                time = time.wrapping_add(960);
                for _ in 0..dice.roll(4) {
                    let mut mix = SILENCE;
                    speaker.play(&mut mix);
                    let mut samples = mix.as_flattened().iter();
                    assert!(samples.all(|sample| sample.is_finite()));
                }
                if dice.roll(50) == 0 {
                    speaker.reception();
                    speaker.set_buffer(Some(Duration::from_millis(dice.roll(400))));
                }
            }
            speaker.set_buffer(None);
            let loudest = hum(&mut speaker, 77);
            assert!((0.2..0.7).contains(&loudest), "{seed}: {loudest}");
        }
    }
}
