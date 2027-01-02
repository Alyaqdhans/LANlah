//! Encodes on the graphics adapter, through `VideoToolbox`.

use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::time::Duration;

use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_media::{
    CMFormatDescription, CMSampleBuffer, CMTime,
    CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
    CMVideoFormatDescriptionGetHEVCParameterSetAtIndex, kCMSampleAttachmentKey_NotSync,
    kCMTimeInvalid, kCMVideoCodecType_H264, kCMVideoCodecType_HEVC,
};
use objc2_core_video::{
    kCVImageBufferColorPrimaries_ITU_R_709_2, kCVImageBufferTransferFunction_ITU_R_709_2,
    kCVImageBufferYCbCrMatrix_ITU_R_709_2,
};
use objc2_video_toolbox::{
    VTCompressionSession, VTEncodeInfoFlags, VTSessionSetProperty,
    kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_AverageBitRate,
    kVTCompressionPropertyKey_BaseLayerFrameRate, kVTCompressionPropertyKey_ColorPrimaries,
    kVTCompressionPropertyKey_DataRateLimits, kVTCompressionPropertyKey_ExpectedFrameRate,
    kVTCompressionPropertyKey_MaxKeyFrameInterval, kVTCompressionPropertyKey_ProfileLevel,
    kVTCompressionPropertyKey_RealTime, kVTCompressionPropertyKey_TransferFunction,
    kVTCompressionPropertyKey_YCbCrMatrix, kVTEncodeFrameOptionKey_ForceKeyFrame,
    kVTProfileLevel_H264_High_AutoLevel, kVTProfileLevel_HEVC_Main_AutoLevel,
    kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder,
};

use super::surface::Surface;
use crate::codec::{Base, Encode, Encoded, FINEST, Image, KEPT, Outlet, Recipe, VideoError};
use crate::format::{Format, Formats};
use crate::making::Maker;
use crate::picture::Size;
use crate::units::{add_marked, is_spare, measured_units};

/// Pictures that can be with the encoder at the same time.
const PICTURES: u32 = 4;
/// How long a picture waits for a busy encoder before it is left out.
const PATIENCE: Duration = Duration::from_millis(30);
/// Pictures between two starts that nobody has asked for: practically never.
const NEVER: i32 = 1 << 20;
/// Times are counted in microseconds.
const SECOND: i32 = 1_000_000;

/// Encodes with whatever this Mac has for it.
pub(crate) struct Encoder {
    recipe: Recipe,
    formats: Formats,
    outlet: Outlet,
    inner: Option<Inner>,
}

impl Encoder {
    pub(crate) fn new(recipe: Recipe, formats: Formats, outlet: Outlet) -> Self {
        Self {
            recipe,
            formats,
            outlet,
            inner: None,
        }
    }

    /// The encoder for the newest format that works.
    fn start(&self) -> Result<Inner, VideoError> {
        let mut problem = VideoError::Unsupported("there is no encoder".to_owned());
        for format in self.formats.iter() {
            match Inner::new(self.recipe, format, Arc::clone(&self.outlet)) {
                Ok(inner) => {
                    let (name, recipe) = (format.name(), self.recipe);
                    tracing::debug!(name, ?recipe, "the graphics adapter encodes");
                    return Ok(inner);
                }
                Err(error) => {
                    tracing::debug!(name = format.name(), %error, "no encoder");
                    problem = error;
                }
            }
        }
        Err(problem)
    }
}

impl Encode for Encoder {
    fn maker(&self) -> Option<Maker> {
        Some(Maker::Adapter("VideoToolbox".into()))
    }

    fn encode(&mut self, image: Image<'_>, time: u64, wish: Base) -> Result<bool, VideoError> {
        let is_start = wish != Base::Last;
        let inner = match self.inner.take() {
            Some(inner) => inner,
            None => self.start()?,
        };
        let result = match image {
            Image::Surface(surface) => inner.encode(surface, time, is_start),
            Image::Memory(pixels) => {
                // The encoder may still be busy with the one before, so there has to be
                // a new place for each of them.
                let surface = Surface::empty(pixels.size)?;
                surface.fill(&pixels)?;
                inner.encode(&surface, time, is_start)
            }
        };
        self.inner = Some(inner);
        result
    }

    fn adapt(&mut self, recipe: Recipe) -> Result<bool, VideoError> {
        // The number of pictures is only what it expects. If it has not made spare ones so far, it
        // cannot begin with that.
        let has_spares = self.recipe.has_spares || !recipe.has_spares;
        Ok(recipe.size == self.recipe.size && has_spares)
    }

    fn set_budget(&mut self, bits: u32, _rate: f32) -> Result<(), VideoError> {
        // The system finds out from the times of the pictures how many there are.
        self.recipe.bits = bits;
        match &self.inner {
            Some(inner) => inner.set_bits(bits),
            None => Ok(()),
        }
    }
}

/// What becomes of encoded pictures.
struct Exit {
    format: Format,
    size: Size,
    outlet: Outlet,
    /// Pictures that are with the encoder.
    waiting: AtomicU32,
    /// What the encoder has complained about.
    status: AtomicI32,
}

struct Inner {
    session: CFRetained<VTCompressionSession>,
    /// The session knows the address of this.
    exit: Box<Exit>,
}

/// Turns the answer of the system into a result.
fn check(status: i32, what: &str) -> Result<(), VideoError> {
    if status == 0 {
        Ok(())
    } else {
        Err(VideoError::Broken(format!("{what}: {status}")))
    }
}

impl Inner {
    fn new(recipe: Recipe, format: Format, outlet: Outlet) -> Result<Self, VideoError> {
        // SAFETY: Plain constants.
        let (codec, profile) = unsafe {
            match format {
                Format::Hevc => (kCMVideoCodecType_HEVC, kVTProfileLevel_HEVC_Main_AutoLevel),
                Format::H264 => (kCMVideoCodecType_H264, kVTProfileLevel_H264_High_AutoLevel),
                Format::Av1 => {
                    return Err(VideoError::Unsupported(
                        "no Mac encodes AV1 with its hardware".to_owned(),
                    ));
                }
            }
        };
        let exit = Box::new(Exit {
            format,
            size: recipe.size,
            outlet,
            waiting: AtomicU32::new(0),
            status: AtomicI32::new(0),
        });
        let session = open(&exit, recipe, codec)?;
        let inner = Self { session, exit };
        let rate = CFNumber::new_i32(recipe.rate.max(1).cast_signed());
        // SAFETY: Plain constants. All values are of the kinds that the names ask for.
        unsafe {
            inner.set(kVTCompressionPropertyKey_RealTime, CFBoolean::new(true))?;
            inner.set(kVTCompressionPropertyKey_ProfileLevel, profile)?;
            inner.set_bits(recipe.bits)?;
            for (name, value) in [
                (
                    kVTCompressionPropertyKey_AllowFrameReordering,
                    CFBoolean::new(false).as_ref(),
                ),
                (kVTCompressionPropertyKey_ExpectedFrameRate, rate.as_ref()),
                (
                    kVTCompressionPropertyKey_MaxKeyFrameInterval,
                    CFNumber::new_i32(NEVER).as_ref(),
                ),
                (
                    kVTCompressionPropertyKey_ColorPrimaries,
                    kCVImageBufferColorPrimaries_ITU_R_709_2.as_ref(),
                ),
                (
                    kVTCompressionPropertyKey_TransferFunction,
                    kCVImageBufferTransferFunction_ITU_R_709_2.as_ref(),
                ),
                (
                    kVTCompressionPropertyKey_YCbCrMatrix,
                    kCVImageBufferYCbCrMatrix_ITU_R_709_2.as_ref(),
                ),
            ] {
                if let Err(error) = inner.set(name, value) {
                    tracing::debug!(%error, "an encoder does not know this");
                }
            }
            if recipe.has_spares {
                // Then nothing builds on every second picture, and whoever has less room than
                // others can do without those.
                let name = kVTCompressionPropertyKey_BaseLayerFrameRate;
                let half = CFNumber::new_f64(f64::from(recipe.rate.max(2)) / 2.0);
                if let Err(error) = inner.set(name, half.as_ref()) {
                    tracing::debug!(%error, "an encoder makes no spare pictures");
                }
            }
            // Older systems do not know this name, not even as a symbol.
            let finest = CFNumber::new_i32(FINEST.cast_signed());
            let name = CFString::from_static_str("MinAllowedFrameQP");
            if let Err(error) = inner.set(&name, finest.as_ref()) {
                tracing::debug!(%error, "an encoder does not know this");
            }
            let _ = inner.session.prepare_to_encode_frames();
        }
        Ok(inner)
    }

    fn set(&self, name: &CFString, value: &CFType) -> Result<(), VideoError> {
        // SAFETY: Whoever calls this gives a value of the right kind.
        let status = unsafe { VTSessionSetProperty(&self.session, name, Some(value)) };
        check(status, &name.to_string())
    }

    /// Says how many bits there are in a second on average.
    fn set_bits(&self, bits: u32) -> Result<(), VideoError> {
        let bits = i64::from(bits);
        // SAFETY: Plain constants.
        let (average, limits) = unsafe {
            (
                kVTCompressionPropertyKey_AverageBitRate,
                kVTCompressionPropertyKey_DataRateLimits,
            )
        };
        self.set(average, &CFNumber::new_i64(bits))?;
        if self.exit.format == Format::H264 {
            // It only takes notice of a smaller number when no second may have more than
            // half as many again. HEVC does by itself, and becomes far too careful with
            // such a limit.
            let most = [bits * 3 / 2 / 8, 1].map(CFNumber::new_i64);
            let most = CFArray::from_retained_objects(&most);
            if let Err(error) = self.set(limits, most.as_opaque()) {
                tracing::debug!(%error, "an encoder knows no limits");
            }
        }
        Ok(())
    }

    fn encode(&self, surface: &Surface, time: u64, is_start: bool) -> Result<bool, VideoError> {
        check(self.exit.status.load(Ordering::Relaxed), "encoding")?;
        let mut patience = PATIENCE;
        while self.exit.waiting.load(Ordering::Relaxed) >= PICTURES {
            let step = Duration::from_millis(1);
            if patience < step {
                return Ok(false);
            }
            std::thread::sleep(step);
            patience -= step;
        }
        self.exit.waiting.fetch_add(1, Ordering::Relaxed);
        // SAFETY: Everything outlives the call, and the session keeps the picture for as
        // long as it needs it.
        let status = unsafe {
            let options = is_start.then(|| {
                CFDictionary::<CFString, CFType>::from_slices(
                    &[kVTEncodeFrameOptionKey_ForceKeyFrame],
                    &[CFBoolean::new(true).as_ref()],
                )
            });
            self.session.encode_frame(
                surface.buffer(),
                CMTime::new(time.cast_signed(), SECOND),
                kCMTimeInvalid,
                options.as_deref().map(CFDictionary::as_opaque),
                null_mut(),
                null_mut(),
            )
        };
        if status != 0 {
            self.exit.waiting.fetch_sub(1, Ordering::Relaxed);
        }
        check(status, "a picture was refused")?;
        Ok(true)
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: Hands over what is left. After that, nobody uses the exit any more.
        unsafe {
            let _ = self.session.complete_frames(kCMTimeInvalid);
            self.session.invalidate();
        }
    }
}

/// Starts a session.
///
/// There is a mode with a low latency, but it leaves out most pictures as soon as there
/// are few bits. Without it, every picture comes out as well before the next one goes in.
fn open(
    exit: &Exit,
    recipe: Recipe,
    codec: u32,
) -> Result<CFRetained<VTCompressionSession>, VideoError> {
    let yes: &CFType = CFBoolean::new(true).as_ref();
    let mut session = null_mut();
    // SAFETY: Everything outlives the call, and the exit outlives the session.
    let status = unsafe {
        let mut names: Vec<&CFString> = Vec::new();
        // The computers that test this have no hardware for it. For real pictures,
        // the processor has something better.
        if !cfg!(test) {
            names.push(kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder);
        }
        let values = vec![yes; names.len()];
        let wish = CFDictionary::<CFString, CFType>::from_slices(&names, &values);
        VTCompressionSession::create(
            None,
            recipe.size.width.cast_signed(),
            recipe.size.height.cast_signed(),
            codec,
            Some(wish.as_opaque()),
            None,
            None,
            Some(finished),
            std::ptr::from_ref(exit).cast_mut().cast(),
            NonNull::from(&mut session),
        )
    };
    check(status, "there is no encoder")?;
    let session = NonNull::new(session);
    let session = session.ok_or_else(|| VideoError::Broken("no encoder was made".to_owned()))?;
    // SAFETY: It was made for us.
    Ok(unsafe { CFRetained::from_raw(session) })
}

/// Is called by the encoder with every picture.
unsafe extern "C-unwind" fn finished(
    exit: *mut c_void,
    _picture: *mut c_void,
    status: i32,
    _flags: VTEncodeInfoFlags,
    sample: *mut CMSampleBuffer,
) {
    // SAFETY: This is what the session was made with, and it outlives the session.
    let exit = unsafe { &*exit.cast::<Exit>() };
    exit.waiting.fetch_sub(1, Ordering::Relaxed);
    if status != 0 {
        tracing::warn!(status, "a picture could not be encoded");
        exit.status.store(status, Ordering::Relaxed);
        return;
    }
    // SAFETY: There is a sample or nothing, and it exists until this returns.
    let Some(sample) = (unsafe { sample.as_ref() }) else {
        tracing::debug!("the encoder has left out a picture");
        return;
    };
    match unpack(sample, exit.format, exit.size) {
        Ok(encoded) => (exit.outlet)(encoded),
        Err(error) => tracing::warn!(%error, "an encoded picture is unusable"),
    }
}

/// Brings a picture into the form in which others expect it.
fn unpack(sample: &CMSampleBuffer, format: Format, size: Size) -> Result<Encoded, VideoError> {
    let missing = || VideoError::Broken("there is no picture".to_owned());
    // SAFETY: Plain calls about a sample that exists. The memory that is filled is as
    // long as it was said to be.
    let (measured, description, time) = unsafe {
        let block = sample.data_buffer().ok_or_else(missing)?;
        let mut data = vec![0_u8; block.data_length()];
        let place = NonNull::from(data.as_mut_slice()).cast();
        check(block.copy_data_bytes(0, data.len(), place), "reading")?;
        let description = sample.format_description().ok_or_else(missing)?;
        (data, description, sample.presentation_time_stamp())
    };
    let is_start = stands_alone(sample);
    let (sets, head) = describe(&description, format)?;
    let mut data = Vec::with_capacity(measured.len() + 256);
    if is_start {
        // Whoever begins to watch here knows nothing yet.
        for set in &sets {
            add_marked(&mut data, set);
        }
    }
    let units = measured_units(&measured, head);
    for unit in &units {
        add_marked(&mut data, unit);
    }
    Ok(Encoded {
        format,
        data: data.into(),
        base: if is_start { Base::Nothing } else { Base::Last },
        is_spare: !is_start && is_spare(format, units),
        kept: [None; KEPT],
        time: time.value.max(0).cast_unsigned(),
        size,
    })
}

/// Whether a picture does not build on any other.
fn stands_alone(sample: &CMSampleBuffer) -> bool {
    // SAFETY: The list has a dictionary for every sample, and this one has one sample.
    unsafe {
        let Some(all) = sample.sample_attachments_array(false) else {
            return true;
        };
        if all.count() == 0 {
            return true;
        }
        let about = &*all
            .value_at_index(0)
            .cast::<CFDictionary<CFString, CFType>>();
        let depends = about.get(kCMSampleAttachmentKey_NotSync);
        let depends = depends.and_then(|value| value.downcast::<CFBoolean>().ok());
        !depends.is_some_and(|depends| depends.as_bool())
    }
}

/// What describes the pictures, and how many bytes the length of a unit has.
fn describe(
    description: &CMFormatDescription,
    format: Format,
) -> Result<(Vec<Vec<u8>>, usize), VideoError> {
    let read = match format {
        Format::Hevc => CMVideoFormatDescriptionGetHEVCParameterSetAtIndex,
        _ => CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
    };
    let (mut count, mut head) = (0, 0);
    // SAFETY: All pointers lead to variables that outlive the calls. The system says how
    // long the sets are, and they exist as long as the description.
    unsafe {
        let nothing = (null_mut(), null_mut());
        let status = read(
            description,
            0,
            nothing.0,
            nothing.1,
            &raw mut count,
            &raw mut head,
        );
        check(status, "the description")?;
        let mut sets = Vec::with_capacity(count);
        for index in 0..count {
            let (mut data, mut length) = (null(), 0);
            let status = read(
                description,
                index,
                &raw mut data,
                &raw mut length,
                null_mut(),
                null_mut(),
            );
            check(status, "a part of the description")?;
            sets.push(std::slice::from_raw_parts(data, length).to_vec());
        }
        Ok((sets, usize::try_from(head).unwrap_or(4)))
    }
}
