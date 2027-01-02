//! What an encoder hears about the pictures it gets.
//!
//! The better way is to say how coarse every single one has to be. All encoders that are made for
//! Windows should know that, but not all of them do what they are told. The others hear how many
//! bits there are per second, and decide themselves.

use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonMaxBitRate, CODECAPI_AVEncCommonMeanBitRate,
    CODECAPI_AVEncCommonQualityVsSpeed, CODECAPI_AVEncCommonRateControlMode,
    CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize, CODECAPI_AVEncVideoEncodeQP,
    CODECAPI_AVEncVideoMaxNumRefFrame, CODECAPI_AVEncVideoMinQP, CODECAPI_AVEncVideoSelectLayer,
    CODECAPI_AVEncVideoTemporalLayerCount, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFMediaType,
    IMFTransform, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_VIDEO_PROFILE, MFVideoFormat_NV12,
    MFVideoInterlace_Progressive, eAVEncAV1VProfile_Main_420_8, eAVEncCommonRateControlMode_CBR,
    eAVEncCommonRateControlMode_PeakConstrainedVBR, eAVEncCommonRateControlMode_Quality,
    eAVEncCommonRateControlMode_UnconstrainedVBR, eAVEncH264VProfile_Base, eAVEncH264VProfile_High,
    eAVEncH264VProfile_Main, eAVEncH265VProfile_Main_420_8,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::GUID;

use super::{flag, foundation, number, pack, wide};
use crate::codec::{FINEST, Recipe, VideoError};
use crate::format::Format;
use crate::pace::scarcity;
use crate::ration::Kind;

/// Pictures between two starts that nobody has asked for: practically never.
const NEVER: u32 = 1 << 20;

/// What may be needed for a moment.
const fn peak(bits: u32) -> u32 {
    bits.saturating_add(bits / 2)
}

/// Bits per second that an encoder may ever hear of. Some of them begin anew every time that they
/// get more than in the beginning. Slow lines begin with few bits, and pictures share all of them
/// when there are fewer than expected, so that would happen again and again.
pub(super) fn ceiling(recipe: Recipe) -> u32 {
    let most = recipe.most.max(recipe.bits);
    most.saturating_mul(scarcity(recipe.rate))
}

/// Tells an encoder how many bits per second there are.
pub(super) fn budget(api: &ICodecAPI, bits: u32) -> windows::core::Result<()> {
    // SAFETY: Both values outlive the calls.
    unsafe {
        // Not every encoder knows a maximum.
        let _ = api.SetValue(&CODECAPI_AVEncCommonMaxBitRate, &number(peak(bits)));
        api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &number(bits))
    }
}

/// Tells an encoder about something. Whatever it does not know, it does its own way.
fn set(api: &ICodecAPI, name: &str, property: &GUID, value: &VARIANT) -> bool {
    // SAFETY: The value outlives the call.
    let result = unsafe { api.SetValue(property, &raw const *value) };
    if let Err(error) = &result {
        tracing::debug!(%error, name, "an encoder does not know this");
    }
    result.is_ok()
}

/// Tells an encoder how to work that decides itself how large pictures are. Returns whether
/// nothing builds on every second one.
pub(super) fn tune(api: &ICodecAPI, recipe: Recipe) -> bool {
    // Still pictures should cost nothing, which rules out a constant rate.
    let ways = [
        eAVEncCommonRateControlMode_UnconstrainedVBR,
        eAVEncCommonRateControlMode_PeakConstrainedVBR,
        eAVEncCommonRateControlMode_CBR,
    ];
    for way in ways {
        let way = number(way.0 as u32);
        let property = &CODECAPI_AVEncCommonRateControlMode;
        if set(api, "rate control", property, &way) {
            break;
        }
    }
    let bits = recipe.bits;
    let mean = &CODECAPI_AVEncCommonMeanBitRate;
    set(api, "bits", mean, &number(bits));
    let most = &CODECAPI_AVEncCommonMaxBitRate;
    set(api, "peak", most, &number(peak(bits)));
    let finest = &CODECAPI_AVEncVideoMinQP;
    set(api, "finest", finest, &number(FINEST));
    let has_layers = recipe.has_spares && set_layers(api);
    tune_all(api);
    has_layers
}

/// Tells an encoder that it hears how coarse every picture has to be, if it knows that. Returns
/// whether nothing builds on every second one, if that is wanted.
pub(super) fn take_over(api: &ICodecAPI, has_spares: bool) -> Result<bool, VideoError> {
    let has_layers = has_spares && set_layers(api);
    let way = number(eAVEncCommonRateControlMode_Quality.0 as u32);
    let knows = set(api, "quality", &CODECAPI_AVEncCommonRateControlMode, &way)
        && set_step(api, has_layers, Kind::Usual, FINEST).is_ok();
    tune_all(api);
    if knows {
        Ok(has_layers)
    } else {
        let problem = "it does not hear how coarse a picture has to be";
        Err(VideoError::Unsupported(problem.to_owned()))
    }
}

/// Lets nothing build on every second picture, so whoever has less room than others can do without
/// those. Everybody else would need a tenth fewer bits without that. Returns whether it is possible.
fn set_layers(api: &ICodecAPI) -> bool {
    let property = &CODECAPI_AVEncVideoTemporalLayerCount;
    set(api, "layers", property, &number(2))
}

fn tune_all(api: &ICodecAPI) {
    set(api, "latency", &CODECAPI_AVLowLatencyMode, &flag(true));
    set(api, "starts", &CODECAPI_AVEncMPVGOPSize, &number(NEVER));
    let order = &CODECAPI_AVEncMPVDefaultBPictureCount;
    set(api, "order", order, &number(0));
    let references = &CODECAPI_AVEncVideoMaxNumRefFrame;
    set(api, "references", references, &number(1));
    // Everybody waits for as long as it takes, and a game needs the adapter as well. Compared to
    // the usual way, an Intel adapter needs half the time for HEVC, which costs 0.1 to 0.3 dB.
    let speed = &CODECAPI_AVEncCommonQualityVsSpeed;
    set(api, "speed", speed, &number(0));
}

/// Says how coarse the next picture has to be.
pub(super) fn set_step(
    api: &ICodecAPI,
    has_layers: bool,
    kind: Kind,
    step: u32,
) -> windows::core::Result<()> {
    // SAFETY: Both values outlive the calls.
    unsafe {
        if has_layers {
            let layer = number(u32::from(kind == Kind::Spare));
            api.SetValue(&CODECAPI_AVEncVideoSelectLayer, &raw const layer)?;
        }
        let step = wide(step.into());
        api.SetValue(&CODECAPI_AVEncVideoEncodeQP, &raw const step)
    }
}

/// Says what goes in and what comes out.
pub(super) fn agree(
    transform: &IMFTransform,
    recipe: Recipe,
    format: Format,
    (input, output): (u32, u32),
) -> Result<(), VideoError> {
    let room = recipe.size.in_blocks();
    let common = |name: &GUID| -> windows::core::Result<IMFMediaType> {
        let kind = foundation::kind(name)?;
        let size = pack(room.width, room.height);
        // SAFETY: All values outlive the calls.
        unsafe {
            kind.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            kind.SetUINT64(&MF_MT_FRAME_RATE, pack(recipe.rate.max(1), 1))?;
            kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
            let progressive = MFVideoInterlace_Progressive.0 as u32;
            kind.SetUINT32(&MF_MT_INTERLACE_MODE, progressive)?;
        }
        Ok(kind)
    };
    // The better ones first.
    let profiles: &[i32] = match format {
        Format::Av1 => &[eAVEncAV1VProfile_Main_420_8.0],
        Format::Hevc => &[eAVEncH265VProfile_Main_420_8.0],
        Format::H264 => &[
            eAVEncH264VProfile_High.0,
            eAVEncH264VProfile_Main.0,
            eAVEncH264VProfile_Base.0,
        ],
    };
    // SAFETY: As above.
    unsafe {
        let kind = common(&foundation::name(format))?;
        kind.SetUINT32(&MF_MT_AVG_BITRATE, recipe.bits)?;
        let mut result = Ok(());
        for profile in profiles {
            kind.SetUINT32(&MF_MT_VIDEO_PROFILE, *profile as u32)?;
            result = transform.SetOutputType(output, &kind, 0);
            if result.is_ok() {
                break;
            }
        }
        result?;
        transform.SetInputType(input, &common(&MFVideoFormat_NV12)?, 0)?;
    }
    Ok(())
}

/// The numbers of the first stream in each direction.
pub(super) fn streams(transform: &IMFTransform) -> (u32, u32) {
    let (mut input, mut output) = ([0], [0]);
    // SAFETY: Both arrays outlive the call. Without an answer, the numbers are 0.
    let _ = unsafe { transform.GetStreamIDs(&mut input, &mut output) };
    (input[0], output[0])
}

/// What an encoder says about its pictures.
pub(super) fn description(kind: &IMFMediaType) -> Vec<u8> {
    // SAFETY: The buffer is as large as the encoder has asked for.
    unsafe {
        let Ok(size) = kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) else {
            return Vec::new();
        };
        let mut data = vec![0; size as usize];
        match kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut data, None) {
            Ok(()) => data,
            Err(_) => Vec::new(),
        }
    }
}
