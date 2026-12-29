//! Decodes on the graphics adapter, through `VideoToolbox`.

use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::sync::{Arc, Mutex, PoisonError};

use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMTime,
    CMVideoFormatDescriptionCreateFromH264ParameterSets,
    CMVideoFormatDescriptionCreateFromHEVCParameterSets, kCMBlockBufferAssureMemoryNowFlag,
    kCMVideoCodecType_H264, kCMVideoCodecType_HEVC,
};
use objc2_core_video::{
    CVImageBuffer, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_video_toolbox::{
    VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionOutputCallbackRecord,
    VTDecompressionSession, VTIsHardwareDecodeSupported, VTSessionSetProperty,
    kVTDecompressionPropertyKey_RealTime,
};

use super::surface::Surface;
use crate::codec::{Decode, VideoError};
use crate::format::Format;
use crate::making::Maker;
use crate::picture::{Colours, Planes, Pool, Size};
use crate::units::{add_measured, units};

/// Decodes with whatever this Mac has for it.
pub(crate) struct Decoder {
    format: Format,
    /// What describes the pictures at the moment.
    sets: Vec<Vec<u8>>,
    inner: Option<Inner>,
    pool: Pool,
}

struct Inner {
    session: CFRetained<VTDecompressionSession>,
    description: CFRetained<CMFormatDescription>,
    /// Where the decoder leaves a picture. The session knows the address of this.
    market: Box<Mutex<Option<Surface>>>,
}

/// What a unit is good for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Description,
    Extra,
    Picture,
}

fn role(format: Format, unit: &[u8]) -> Role {
    let first = unit.first().copied().unwrap_or_default();
    match format {
        Format::Hevc => match first >> 1 & 0x3f {
            32..=34 => Role::Description,
            35 | 39 | 40 => Role::Extra,
            _ => Role::Picture,
        },
        _ => match first & 0x1f {
            7 | 8 => Role::Description,
            6 | 9 => Role::Extra,
            _ => Role::Picture,
        },
    }
}

fn check(status: i32, what: &str) -> Result<(), VideoError> {
    if status == 0 {
        Ok(())
    } else {
        Err(VideoError::Broken(format!("{what}: {status}")))
    }
}

impl Decoder {
    pub(crate) fn new(format: Format) -> Result<Self, VideoError> {
        let codec = match format {
            Format::Hevc => kCMVideoCodecType_HEVC,
            _ => kCMVideoCodecType_H264,
        };
        // Every Mac can show H.264, but HEVC takes too much of an old processor.
        // SAFETY: A plain call.
        let is_easy = unsafe { VTIsHardwareDecodeSupported(codec) };
        if format == Format::Hevc && !is_easy && !cfg!(test) {
            let reason = format!("this Mac has no hardware for {}", format.name());
            return Err(VideoError::Unsupported(reason));
        }
        Ok(Self {
            format,
            sets: Vec::new(),
            inner: None,
            pool: Pool::default(),
        })
    }
}

impl Decode for Decoder {
    fn maker(&self) -> Maker {
        Maker::Adapter("VideoToolbox".into())
    }

    fn decode(
        &mut self,
        data: &[u8],
        shown: Option<Size>,
    ) -> Result<Option<Arc<Planes>>, VideoError> {
        let (mut sets, mut picture) = (Vec::new(), Vec::with_capacity(data.len() + 16));
        for unit in units(data) {
            match role(self.format, unit) {
                Role::Description => sets.push(unit.to_vec()),
                Role::Extra => {}
                Role::Picture => add_measured(&mut picture, unit),
            }
        }
        if !sets.is_empty() && sets != self.sets {
            self.inner = None;
            self.inner = Some(Inner::new(self.format, &sets)?);
            self.sets = sets;
        }
        let Some(inner) = &self.inner else {
            return Err(VideoError::Broken(
                "nothing describes the pictures".to_owned(),
            ));
        };
        if picture.is_empty() {
            return Ok(None);
        }
        let surface = inner.decode(&mut picture)?;
        let Some((surface, shown)) = surface.zip(shown) else {
            return Ok(None);
        };
        let size = surface.size().overlap(shown);
        let mut result = Ok(());
        let planes = self.pool.paint(size, Colours::Shared, |planes| {
            result = surface.copy(planes);
        });
        result.map(|()| Some(planes))
    }
}

impl Inner {
    fn new(format: Format, sets: &[Vec<u8>]) -> Result<Self, VideoError> {
        let description = describe(format, sets)?;
        let market = Box::<Mutex<Option<Surface>>>::default();
        let exit = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(finished),
            decompressionOutputRefCon: std::ptr::from_ref(&*market).cast_mut().cast(),
        };
        let nothing = CFDictionary::<CFString, CFType>::empty();
        let kind = CFNumber::new_i32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange.cast_signed());
        let mut session = null_mut();
        // SAFETY: Everything outlives the calls, and the market outlives the session.
        unsafe {
            let wish = CFDictionary::<CFString, CFType>::from_slices(
                &[
                    kCVPixelBufferPixelFormatTypeKey,
                    kCVPixelBufferIOSurfacePropertiesKey,
                ],
                &[kind.as_ref(), nothing.as_opaque().as_ref()],
            );
            let status = VTDecompressionSession::create(
                None,
                &description,
                None,
                Some(wish.as_opaque()),
                &raw const exit,
                NonNull::from(&mut session),
            );
            check(status, "there is no decoder")?;
            let missing = || VideoError::Broken("no decoder was made".to_owned());
            let session = CFRetained::from_raw(NonNull::new(session).ok_or_else(missing)?);
            let yes = CFBoolean::new(true);
            let _ = VTSessionSetProperty(
                &session,
                kVTDecompressionPropertyKey_RealTime,
                Some(yes.as_ref()),
            );
            Ok(Self {
                session,
                description,
                market,
            })
        }
    }

    /// Decodes a picture and waits for it.
    fn decode(&self, picture: &mut [u8]) -> Result<Option<Surface>, VideoError> {
        let length = picture.len();
        let (mut block, mut sample) = (null_mut(), null_mut());
        // SAFETY: Everything outlives the calls, and what they make belongs to us. The
        // block has memory of its own, which is as long as the picture.
        unsafe {
            let status = CMBlockBuffer::create_with_memory_block(
                None,
                null_mut(),
                length,
                None,
                null(),
                0,
                length,
                kCMBlockBufferAssureMemoryNowFlag,
                NonNull::from(&mut block),
            );
            check(status, "room for a picture")?;
            let missing = || VideoError::Broken("there is no room".to_owned());
            let block = CFRetained::from_raw(NonNull::new(block).ok_or_else(missing)?);
            let from = NonNull::from(&mut *picture).cast();
            check(
                CMBlockBuffer::replace_data_bytes(from, &block, 0, length),
                "a picture was not taken",
            )?;
            let status = CMSampleBuffer::create_ready(
                None,
                Some(&block),
                Some(&self.description),
                1,
                0,
                null(),
                1,
                &raw const length,
                NonNull::from(&mut sample),
            );
            check(status, "a picture was refused")?;
            let sample = CFRetained::from_raw(NonNull::new(sample).ok_or_else(missing)?);
            // Without any flags, it returns when the picture is done.
            let status = self.session.decode_frame(
                &sample,
                VTDecodeFrameFlags::empty(),
                null_mut(),
                null_mut(),
            );
            check(status, "decoding")?;
        }
        let mut place = self.market.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(place.take())
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: A plain call. After that, nobody uses the market any more.
        unsafe { self.session.invalidate() };
    }
}

/// Is called by the decoder with every picture.
unsafe extern "C-unwind" fn finished(
    market: *mut c_void,
    _source: *mut c_void,
    status: i32,
    _flags: VTDecodeInfoFlags,
    picture: *mut CVImageBuffer,
    _time: CMTime,
    _duration: CMTime,
) {
    let Some(picture) = NonNull::new(picture).filter(|_| status == 0) else {
        tracing::debug!(status, "a picture could not be decoded");
        return;
    };
    // SAFETY: The market is what the session was made with, and it outlives the session.
    // The picture exists until this returns, so it is kept from here on.
    let (market, picture) = unsafe {
        let market = &*market.cast_const().cast::<Mutex<Option<Surface>>>();
        (market, Surface::new(CFRetained::retain(picture)))
    };
    *market.lock().unwrap_or_else(PoisonError::into_inner) = Some(picture);
}

/// Describes pictures the way the system wants it.
fn describe(
    format: Format,
    sets: &[Vec<u8>],
) -> Result<CFRetained<CMFormatDescription>, VideoError> {
    const HEAD: i32 = 4;

    let mut places: Vec<_> = sets
        .iter()
        .filter_map(|set| NonNull::new(set.as_ptr().cast_mut()))
        .collect();
    let mut lengths: Vec<_> = sets.iter().map(Vec::len).collect();
    let mut made = null();
    // SAFETY: Both lists are as long as it says, and everything outlives the calls.
    // What they make belongs to us.
    unsafe {
        let (count, made_here) = (places.len(), NonNull::from(&mut made));
        let places = NonNull::from(places.as_mut_slice()).cast();
        let lengths = NonNull::from(lengths.as_mut_slice()).cast();
        let status = match format {
            Format::Hevc => CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                None, count, places, lengths, HEAD, None, made_here,
            ),
            _ => CMVideoFormatDescriptionCreateFromH264ParameterSets(
                None, count, places, lengths, HEAD, made_here,
            ),
        };
        check(status, "a strange description")?;
        let made: *const CMFormatDescription = made;
        let missing = || VideoError::Broken("there is no description".to_owned());
        let made = NonNull::new(made.cast_mut()).ok_or_else(missing)?;
        Ok(CFRetained::from_raw(made))
    }
}
