//! The voice of somebody else.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use neteq::{
    AudioFrame, Config, NetEq, OutputSpeechType, RtpHeader, RtpPacketInfo, SdpAudioFormat,
};

use crate::decoder::Decoders;
use crate::meter::{Level, Meter};
use crate::{BLOCK, Packet, RATE};

/// What packets call Opus. Any number does.
const OPUS: u8 = 1;

/// How well a voice arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reception {
    /// How long packets are held back so that late ones are not missed.
    pub buffer: Duration,
    /// Share of the sound that had to be made up, because packets were lost or
    /// far too late.
    pub invented: f32,
}

/// The voice of somebody else.
///
/// Packets arrive too early, too late, in the wrong order or not at all. The
/// jitter buffer of `WebRTC` makes a steady voice out of that: it holds packets back
/// just as long as necessary, speaks a little faster or slower to change that
/// time, and fills gaps.
pub(crate) struct Speaker {
    jitter: NetEq,
    frame: AudioFrame,
    volume: f32,
    meter: Meter,
    /// Samples that were played and made up when the reception was asked for last.
    before: (u64, u64),
}

impl Speaker {
    pub(crate) fn new(volume: f32, buffer: Option<Duration>) -> Self {
        let config = Config {
            sample_rate_hz: RATE as i32,
            enable_muted_state: true,
            ..Config::default()
        };
        let mut jitter = NetEq::builder(config)
            .decoder_factory(Arc::new(Decoders))
            .build();
        let format = SdpAudioFormat::new("opus", RATE as i32, 1);
        jitter.set_codecs(&BTreeMap::from([(i32::from(OPUS), format)]));
        let mut speaker = Self {
            jitter,
            frame: AudioFrame::new(),
            volume,
            meter: Meter::default(),
            before: (0, 0),
        };
        speaker.set_buffer(buffer);
        speaker
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    /// Holds packets back for at least this long.
    pub(crate) fn set_buffer(&mut self, buffer: Option<Duration>) {
        let least = buffer.unwrap_or_default().as_millis() as i32;
        self.jitter.set_base_minimum_delay_ms(least);
    }

    /// Takes a packet. A new session means that the counters start again.
    pub(crate) fn receive(&mut self, session: u32, packet: &Packet) {
        let header = RtpHeader {
            marker_bit: false,
            payload_type: OPUS,
            sequence_number: packet.number,
            timestamp: packet.time,
            ssrc: session,
        };
        let info = RtpPacketInfo::new(&header, None);
        if let Err(error) = self.jitter.insert_packet(&header, &packet.data, info) {
            tracing::debug!(%error, "a voice packet was refused");
        }
    }

    /// Adds the next block of the voice to a mix.
    pub(crate) fn play(&mut self, mix: &mut [f32; BLOCK]) {
        if let Err(error) = self.jitter.get_audio(&mut self.frame, None) {
            tracing::debug!(%error, "a voice could not be played");
            self.meter.add(&[0.0; BLOCK], false);
            return;
        }
        let mut block = [0.0; BLOCK];
        for (sample, value) in block.iter_mut().zip(self.frame.data()) {
            *sample = f32::from(*value) / 32768.0;
        }
        let is_speech = matches!(
            self.frame.speech_type,
            OutputSpeechType::NormalSpeech | OutputSpeechType::Plc
        );
        self.meter.add(&block, is_speech);
        for (sum, sample) in mix.iter_mut().zip(block) {
            *sum += sample * self.volume;
        }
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
