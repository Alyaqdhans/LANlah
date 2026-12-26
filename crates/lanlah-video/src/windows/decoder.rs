//! Decodes on the graphics adapter, through Media Foundation.
//!
//! The decoders of Windows use whatever the graphics adapter offers. Where it
//! offers nothing, the processor can still do H.264.

use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::Arc;

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVLowLatencyMode, ICodecAPI, IMFDXGIBuffer, IMFMediaType, IMFSample, IMFTransform,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MINIMUM_DISPLAY_APERTURE,
    MF_MT_SUBTYPE, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
    MFVideoArea, MFVideoFormat_NV12, MFVideoInterlace_MixedInterlaceOrProgressive,
};
use windows::core::Interface;

use super::gpu::{Desk, Gpu};
use super::{foundation, number, pack};
use crate::codec::{Decode, VideoError};
use crate::format::Format;
use crate::making::Maker;
use crate::picture::{Colours, Layout, Planes, Pool, Size};

/// Until the first picture says how large it is.
const GUESS: Size = Size::new(1920, 1080);
/// A decoder has at most this many things to say about one picture.
const ANSWERS: usize = 16;

/// Decodes with whatever this computer has for it.
pub(crate) struct Decoder {
    transform: IMFTransform,
    /// The adapter that decodes, unless the processor does.
    gpu: Option<Rc<Gpu>>,
    /// Brings pictures from there to memory.
    desk: Option<Desk>,
    layout: Layout,
    /// The part of a picture that is shown.
    size: Size,
    pool: Pool,
    /// Counts pictures, because every one needs a time of its own.
    count: i64,
}

/// Starts a decoder of the system.
fn start(format: Format, gpu: Option<&Gpu>) -> Result<IMFTransform, VideoError> {
    let mut problem = VideoError::Unsupported(format!("no {}", format.name()));
    for entry in foundation::decoders(format)? {
        // SAFETY: A plain call.
        let transform = unsafe { entry.ActivateObject::<IMFTransform>() };
        let prepared = transform.map_err(VideoError::from).and_then(|transform| {
            prepare(&transform, format, gpu)?;
            Ok(transform)
        });
        match prepared {
            Ok(transform) => return Ok(transform),
            Err(error) => problem = error,
        }
    }
    Err(problem)
}

fn prepare(transform: &IMFTransform, format: Format, gpu: Option<&Gpu>) -> Result<(), VideoError> {
    // SAFETY: Plain calls. Who calls keeps the adapter as long as the decoder.
    unsafe {
        // Pictures come out at once instead of waiting for others. Decoders know
        // one of these two ways to say so.
        if let Ok(api) = transform.cast::<ICodecAPI>() {
            let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &number(1));
        }
        if let Ok(attributes) = transform.GetAttributes() {
            let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
        }
        if let Some(gpu) = gpu {
            let manager = gpu.manager()?.as_raw() as usize;
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager)?;
        }
        let kind = foundation::kind(&foundation::name(format))?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pack(GUESS.width, GUESS.height))?;
        let any = MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, any)?;
        transform.SetInputType(0, &kind, 0)?;
    }
    Ok(())
}

impl Decoder {
    pub(crate) fn new(format: Format) -> Result<Self, VideoError> {
        let hardware = || {
            let gpu = Gpu::usual()?;
            if !gpu.decodes(format)? {
                let reason = format!("the graphics adapter does not know {}", format.name());
                return Err(VideoError::Unsupported(reason));
            }
            Ok((start(format, Some(&gpu))?, Some(gpu)))
        };
        let (transform, gpu) = match hardware() {
            Ok(both) => both,
            // The others are too much for a processor.
            Err(error) if format == Format::H264 => {
                tracing::info!(%error, "the processor decodes");
                (start(format, None)?, None)
            }
            Err(error) => return Err(error),
        };
        let mut decoder = Self {
            transform,
            gpu,
            desk: None,
            layout: Layout::default(),
            size: Size::default(),
            pool: Pool::default(),
            count: 0,
        };
        decoder.agree()?;
        // SAFETY: Plain calls.
        unsafe {
            let transform = &decoder.transform;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(decoder)
    }

    /// Chooses the format of the pictures, and learns how they lie in memory.
    fn agree(&mut self) -> Result<(), VideoError> {
        for index in 0.. {
            // SAFETY: Plain calls. The first one fails after the last format.
            unsafe {
                let kind = self.transform.GetOutputAvailableType(0, index)?;
                if kind.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    self.transform.SetOutputType(0, &kind, 0)?;
                    (self.layout, self.size) = describe(&kind)?;
                    self.desk = None;
                    break;
                }
            }
        }
        Ok(())
    }

    /// Asks for the next picture.
    fn take(&self) -> windows::core::Result<Option<IMFSample>> {
        // SAFETY: Everything that is lent to the decoder outlives the calls, and
        // what it returns is released exactly once.
        unsafe {
            let info = self.transform.GetOutputStreamInfo(0)?;
            let brings_own = info.dwFlags as i32 & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 != 0;
            let sample = if brings_own {
                None
            } else {
                Some(foundation::sample(&foundation::room(
                    info.cbSize as usize,
                )?)?)
            };
            let mut data = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(sample),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            let result = self.transform.ProcessOutput(0, &mut data, &raw mut status);
            let sample = ManuallyDrop::take(&mut data[0].pSample);
            ManuallyDrop::drop(&mut data[0].pEvents);
            result.map(|()| sample)
        }
    }

    /// Brings a picture to memory.
    fn fetch(&mut self, sample: &IMFSample, shown: Size) -> Result<Arc<Planes>, VideoError> {
        let size = self.size.overlap(shown);
        // SAFETY: Plain calls.
        let buffer = unsafe { sample.GetBufferByIndex(0)? };
        let mut result = Ok(());
        let planes = if let Some(gpu) = &self.gpu
            && let Ok(surface) = buffer.cast::<IMFDXGIBuffer>()
        {
            let mut texture: Option<ID3D11Texture2D> = None;
            // SAFETY: The pointer leads to a variable of the right kind.
            let index = unsafe {
                surface.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
                surface.GetSubresourceIndex()?
            };
            let texture = texture.ok_or_else(|| VideoError::Broken("no texture".to_owned()))?;
            let desk = match &self.desk {
                Some(desk) => desk,
                None => self.desk.insert(Desk::new(gpu, &texture)?),
            };
            let (corner, rows) = (self.layout.corner, desk.rows);
            self.pool.paint(size, Colours::Shared, |planes| {
                result = desk.read(&texture, index, |data, stride| {
                    let layout = Layout {
                        stride,
                        rows,
                        corner,
                    };
                    planes.cut(data, layout);
                });
            })
        } else {
            let layout = self.layout;
            self.pool.paint(size, Colours::Shared, |planes| {
                let read = foundation::read(&buffer, |data| planes.cut(data, layout));
                result = read.map_err(VideoError::from);
            })
        };
        result.map(|()| planes)
    }
}

/// How pictures of a kind lie in memory, and how large the part is that is shown.
fn describe(kind: &IMFMediaType) -> Result<(Layout, Size), VideoError> {
    let mut area = MFVideoArea::default();
    // SAFETY: The area consists of numbers, so any bytes are a valid one.
    let (whole, stride, has_area) = unsafe {
        let whole = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let bytes =
            std::slice::from_raw_parts_mut((&raw mut area).cast::<u8>(), size_of::<MFVideoArea>());
        (
            Size::new((whole >> 32) as u32, whole as u32),
            kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok(),
            kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None)
                .is_ok(),
        )
    };
    let SIZE { cx, cy } = area.Area;
    let (left, top) = (area.OffsetX.value.max(0), area.OffsetY.value.max(0));
    let (left, top) = (left.unsigned_abs().into(), top.unsigned_abs().into());
    let shown = Size::new(cx.max(0) as u32, cy.max(0) as u32);
    let fits = shown.pixels() > 0
        && left as u32 + shown.width <= whole.width
        && top as u32 + shown.height <= whole.height;
    let (corner, shown) = if has_area && fits {
        ((left, top), shown)
    } else {
        ((0, 0), whole)
    };
    let layout = Layout {
        stride: stride.map_or(whole.width as usize, |stride| {
            stride.cast_signed().unsigned_abs() as usize
        }),
        rows: whole.height as usize,
        corner,
    };
    Ok((layout, shown))
}

impl Decode for Decoder {
    fn maker(&self) -> Maker {
        let gpu = self.gpu.as_ref();
        gpu.map_or(Maker::Processor("Media Foundation"), |gpu| {
            Maker::Adapter(Arc::clone(&gpu.name))
        })
    }

    fn decode(
        &mut self,
        data: &[u8],
        shown: Option<Size>,
    ) -> Result<Option<Arc<Planes>>, VideoError> {
        let sample = foundation::sample(&foundation::memory(&[data])?)?;
        self.count += 1;
        // SAFETY: The decoder keeps what it needs alive.
        unsafe {
            // Any time will do as long as it grows.
            sample.SetSampleTime(self.count * 100_000)?;
            self.transform.ProcessInput(0, &sample, 0)?;
        }
        let mut newest = None;
        for _ in 0..ANSWERS {
            match self.take() {
                Ok(sample) => {
                    if let Some((sample, size)) = sample.zip(shown) {
                        newest = Some(self.fetch(&sample, size)?);
                    }
                }
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.agree()?,
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(newest)
    }
}
