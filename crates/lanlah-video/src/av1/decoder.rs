//! Decodes with rav1d.

use std::sync::Arc;

use rav1d::{PixelLayout, PlanarImageComponent, Rav1dError, Settings};

use crate::codec::{Decode, VideoError};
use crate::making::Maker;
use crate::picture::{Colours, Planes, Pool, Size};

/// Nobody has a larger screen, and nobody may ask for more memory than that.
const MOST_PIXELS: u32 = 8192 * 8192;
/// How often the rest of a picture is offered to the decoder.
const TRIES: usize = 8;

/// Decodes with the processor.
pub(crate) struct Decoder {
    inner: rav1d::Decoder,
    pool: Pool,
}

fn broken(error: Rav1dError) -> VideoError {
    VideoError::Broken(format!("AV1: {error}"))
}

impl Decoder {
    pub(crate) fn new() -> Result<Self, VideoError> {
        let mut settings = Settings::new();
        // Threads of its own could end without anybody noticing. One is fast enough: it
        // takes three milliseconds for a picture that takes two with four of them.
        settings.set_n_threads(1);
        // Pictures come out at once instead of waiting for others.
        settings.set_max_frame_delay(1);
        settings.set_frame_size_limit(MOST_PIXELS);
        Ok(Self {
            inner: rav1d::Decoder::with_settings(&settings).map_err(broken)?,
            pool: Pool::default(),
        })
    }

    /// Asks for the next picture.
    fn next(&mut self) -> Result<Option<rav1d::Picture>, VideoError> {
        match self.inner.get_picture() {
            Ok(picture) => Ok(Some(picture)),
            Err(Rav1dError::TryAgain) => Ok(None),
            Err(error) => Err(broken(error)),
        }
    }

    /// Brings a picture into the form that the window wants.
    fn copy(&mut self, picture: &rav1d::Picture, shown: Size) -> Result<Arc<Planes>, VideoError> {
        let colours = match picture.pixel_layout() {
            PixelLayout::I420 if picture.bit_depth() == 8 => Colours::Shared,
            PixelLayout::I444 if picture.bit_depth() == 8 => Colours::Full,
            _ => {
                let reason = "an unusual kind of AV1".to_owned();
                return Err(VideoError::Unsupported(reason));
            }
        };
        let size = Size::new(picture.width() & !1, picture.height() & !1).overlap(shown);
        let rows = |component| {
            let stride = picture.stride(component) as usize;
            picture.plane(component).chunks(stride)
        };
        Ok(self.pool.paint(size, colours, |planes| {
            let (brightness, pairs) = planes.split_mut();
            let width = size.width as usize;
            let source = rows(PlanarImageComponent::Y);
            for (target, row) in brightness.chunks_exact_mut(width).zip(source) {
                target.copy_from_slice(&row[..width]);
            }
            let width = colours.count(size).width as usize;
            let blue = rows(PlanarImageComponent::U);
            let source = blue.zip(rows(PlanarImageComponent::V));
            for (target, (blue, red)) in pairs.chunks_exact_mut(2 * width).zip(source) {
                let (target, _) = target.as_chunks_mut::<2>();
                for ((target, blue), red) in target.iter_mut().zip(blue).zip(red) {
                    *target = [*blue, *red];
                }
            }
        }))
    }
}

impl Decode for Decoder {
    fn maker(&self) -> Maker {
        Maker::Processor("rav1d")
    }

    fn decode(
        &mut self,
        data: &[u8],
        shown: Option<Size>,
    ) -> Result<Option<Arc<Planes>>, VideoError> {
        if data.is_empty() {
            return Err(broken(Rav1dError::InvalidArgument));
        }
        let mut newest = None;
        let mut sent = self.inner.send_data(data.into(), None, None, None);
        // It takes everything at once unless it has pictures to give first.
        for _ in 0..TRIES {
            let is_done = match sent {
                Ok(()) => true,
                Err(Rav1dError::TryAgain) => false,
                Err(error) => return Err(broken(error)),
            };
            while let Some(picture) = self.next()? {
                if let Some(size) = shown {
                    newest = Some(self.copy(&picture, size)?);
                }
            }
            if is_done {
                return Ok(newest);
            }
            sent = self.inner.send_pending_data();
        }
        Err(VideoError::Broken("the AV1 decoder is stuck".to_owned()))
    }
}
