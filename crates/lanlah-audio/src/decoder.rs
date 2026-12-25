//! Lets the jitter buffer decode Opus.

use neteq::SdpAudioFormat;
use neteq::api::audio_decoder::{
    AudioDecoder, AudioDecoderFactory, DecodeResult, EncodedAudioFrame, ParseResult, SpeechType,
};
use opus::{Channels, packet};

use crate::RATE;

/// Makes a decoder for every person.
pub(crate) struct Decoders;

impl AudioDecoderFactory for Decoders {
    fn make_decoder(&self, format: &SdpAudioFormat) -> Option<Box<dyn AudioDecoder>> {
        let channels = match format.num_channels {
            1 => Channels::Mono,
            _ => Channels::Stereo,
        };
        let opus = opus::Decoder::new(RATE, channels).ok()?;
        Some(Box::new(Decoder {
            opus,
            channels,
            is_paused: false,
        }))
    }
}

struct Decoder {
    opus: opus::Decoder,
    channels: Channels,
    /// Whether the last packet said that a pause begins.
    is_paused: bool,
}

/// A packet that waits to be decoded.
struct Waiting {
    data: Vec<u8>,
    /// Samples per channel.
    length: usize,
}

impl EncodedAudioFrame for Waiting {
    fn duration(&self) -> usize {
        self.length
    }

    fn is_dtx_packet(&self) -> bool {
        self.data.len() <= 2
    }

    #[expect(clippy::similar_names, reason = "the names come from the trait")]
    fn decode(&self, decoder: &mut dyn AudioDecoder, decoded: &mut [i16]) -> Option<DecodeResult> {
        let mut speech_type = SpeechType::Speech;
        let samples = decoder.decode(&self.data, RATE as i32, decoded, &mut speech_type);
        Some(DecodeResult {
            num_decoded_samples: usize::try_from(samples).ok()?,
            speech_type,
        })
    }
}

impl AudioDecoder for Decoder {
    fn parse_payload(&mut self, payload: Vec<u8>, timestamp: u32) -> Vec<ParseResult> {
        let Ok(length) = packet::get_nb_samples(&payload, RATE) else {
            return Vec::new();
        };
        let waiting = Waiting {
            data: payload,
            length,
        };
        vec![ParseResult::new(timestamp, 0, Box::new(waiting))]
    }

    fn decode_internal(
        &mut self,
        encoded: &[u8],
        _sample_rate_hz: i32,
        decoded: &mut [i16],
        speech_type: &mut SpeechType,
    ) -> i32 {
        let channels = self.channels as usize;
        if encoded.len() > 2 {
            self.is_paused = false;
            *speech_type = SpeechType::Speech;
            return match self.opus.decode(encoded, decoded, false) {
                Ok(samples) => (samples * channels) as i32,
                Err(_) => -1,
            };
        }
        // A pause. Real silence is better than invented noise.
        let length = match packet::get_nb_samples(encoded, RATE) {
            Ok(length) if !encoded.is_empty() => length,
            _ => RATE as usize / 100,
        };
        self.is_paused = true;
        *speech_type = SpeechType::ComfortNoise;
        let samples = (length * channels).min(decoded.len());
        decoded[..samples].fill(0);
        samples as i32
    }

    fn reset(&mut self) {
        // Fails only for broken decoders, which will show soon enough.
        let _ = self.opus.reset_state();
        self.is_paused = false;
    }

    fn packet_duration(&self, encoded: &[u8]) -> i32 {
        packet::get_nb_samples(encoded, RATE).map_or(0, |samples| samples as i32)
    }

    fn sample_rate_hz(&self) -> i32 {
        RATE as i32
    }

    fn channels(&self) -> usize {
        self.channels as usize
    }
}
