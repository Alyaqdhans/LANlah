//! What an adapter can do in a format.

use std::ffi::CStr;

use ash::vk::native::{
    StdVideoH264ProfileIdc_STD_VIDEO_H264_PROFILE_IDC_HIGH,
    StdVideoH265ProfileIdc_STD_VIDEO_H265_PROFILE_IDC_MAIN,
};
use ash::{khr, vk};

use super::gpu::Gpu;
use crate::codec::VideoError;
use crate::format::Format;
use crate::picture::Size;

/// What encoding in a format is called.
pub(super) const fn operation(format: Format) -> vk::VideoCodecOperationFlagsKHR {
    match format {
        Format::Hevc => vk::VideoCodecOperationFlagsKHR::ENCODE_H265,
        Format::H264 => vk::VideoCodecOperationFlagsKHR::ENCODE_H264,
        // Nobody could ask for it yet.
        Format::Av1 => vk::VideoCodecOperationFlagsKHR::NONE,
    }
}

pub(super) const fn extension(format: Format) -> &'static CStr {
    match format {
        Format::Hevc => khr::video_encode_h265::NAME,
        _ => khr::video_encode_h264::NAME,
    }
}

/// Describes what is encoded: live pictures with 8 bits, and colours for every second pixel.
pub(super) fn with_profile<T>(
    format: Format,
    run: impl FnOnce(&vk::VideoProfileInfoKHR<'_>) -> T,
) -> T {
    let mut usage = vk::VideoEncodeUsageInfoKHR::default()
        .video_usage_hints(vk::VideoEncodeUsageFlagsKHR::STREAMING)
        .video_content_hints(vk::VideoEncodeContentFlagsKHR::RENDERED)
        .tuning_mode(vk::VideoEncodeTuningModeKHR::ULTRA_LOW_LATENCY);
    let mut hevc = vk::VideoEncodeH265ProfileInfoKHR::default()
        .std_profile_idc(StdVideoH265ProfileIdc_STD_VIDEO_H265_PROFILE_IDC_MAIN);
    let mut avc = vk::VideoEncodeH264ProfileInfoKHR::default()
        .std_profile_idc(StdVideoH264ProfileIdc_STD_VIDEO_H264_PROFILE_IDC_HIGH);
    let profile = vk::VideoProfileInfoKHR::default()
        .video_codec_operation(operation(format))
        .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
        .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .push_next(&mut usage);
    let profile = match format {
        Format::Hevc => profile.push_next(&mut hevc),
        _ => profile.push_next(&mut avc),
    };
    run(&profile)
}

/// What an adapter can do in a format.
#[derive(Clone, Copy)]
pub(super) struct Abilities {
    least: vk::Extent2D,
    most: vk::Extent2D,
    /// It reads and writes pictures in pieces of this size, also where they end earlier.
    piece: vk::Extent2D,
    /// Pictures it can keep.
    pub(super) slots: u32,
    /// Encoded pictures begin at multiples of this, and their room is a multiple of that.
    pub(super) alignment: (u64, u64),
    /// Levels from quick to good.
    pub(super) qualities: u32,
    /// The finest and the coarsest step.
    pub(super) steps: (i32, i32),
    /// The version of the headers that it understands.
    pub(super) header: vk::ExtensionProperties,
    /// Blocks and their parts, and everything else that can be switched on.
    pub(super) blocks: Blocks,
}

/// How a format cuts pictures into pieces.
#[derive(Clone, Copy, Default)]
pub(super) struct Blocks {
    /// Sides of the largest blocks and of the parts whose colours are encoded together, as powers
    /// of two.
    pub(super) largest: u8,
    pub(super) parts: (u8, u8),
    pub(super) hevc: vk::VideoEncodeH265StdFlagsKHR,
    pub(super) avc: vk::VideoEncodeH264StdFlagsKHR,
}

impl Abilities {
    pub(super) fn of(gpu: &Gpu, format: Format) -> Result<Self, VideoError> {
        let mut hevc = vk::VideoEncodeH265CapabilitiesKHR::default();
        let mut avc = vk::VideoEncodeH264CapabilitiesKHR::default();
        let mut encodes = vk::VideoEncodeCapabilitiesKHR::default();
        let mut all = vk::VideoCapabilitiesKHR::default().push_next(&mut encodes);
        all = match format {
            Format::Hevc => all.push_next(&mut hevc),
            _ => all.push_next(&mut avc),
        };
        with_profile(format, |profile| {
            let ask = gpu.asks.get_physical_device_video_capabilities_khr;
            // SAFETY: Everything that is asked about is there.
            unsafe { ask(gpu.physical, profile, &raw mut all) }.result()
        })?;
        let (least, most) = (all.min_coded_extent, all.max_coded_extent);
        let piece = all.picture_access_granularity;
        let (slots, references) = (all.max_dpb_slots, all.max_active_reference_pictures);
        let alignment = (
            all.min_bitstream_buffer_offset_alignment.max(1),
            all.min_bitstream_buffer_size_alignment.max(1),
        );
        let header = all.std_header_version;
        let no = |what: &str| Err(VideoError::Unsupported(what.to_owned()));
        // LANlah decides itself how coarse every picture is.
        if !(encodes.rate_control_modes).contains(vk::VideoEncodeRateControlModeFlagsKHR::DISABLED)
        {
            return no("it wants to decide everything itself");
        }
        let told = vk::VideoEncodeFeedbackFlagsKHR::BITSTREAM_BUFFER_OFFSET
            | vk::VideoEncodeFeedbackFlagsKHR::BITSTREAM_BYTES_WRITTEN;
        if !encodes.supported_encode_feedback_flags.contains(told) || slots < 2 || references < 1 {
            return no("it says too little");
        }
        let (steps, blocks) = if format == Format::Hevc {
            ((hevc.min_qp, hevc.max_qp), Blocks::of_hevc(&hevc))
        } else {
            let blocks = Blocks {
                avc: avc.std_syntax_flags,
                ..Blocks::default()
            };
            ((avc.min_qp, avc.max_qp), blocks)
        };
        Ok(Self {
            least,
            most,
            piece,
            slots,
            alignment,
            qualities: encodes.max_quality_levels,
            steps,
            header,
            blocks,
        })
    }

    /// How much room a picture needs. With less, the end of it would lie on the next one.
    pub(super) fn room(&self, picture: vk::Extent2D) -> vk::Extent2D {
        vk::Extent2D {
            width: picture.width.next_multiple_of(self.piece.width.max(1)),
            height: picture.height.next_multiple_of(self.piece.height.max(1)),
        }
    }

    /// Whether pictures can have this size.
    pub(super) const fn fits(&self, size: Size) -> bool {
        size.width >= self.least.width
            && size.height >= self.least.height
            && size.width <= self.most.width
            && size.height <= self.most.height
    }
}

impl Blocks {
    fn of_hevc(can: &vk::VideoEncodeH265CapabilitiesKHR<'_>) -> Self {
        type Largest = vk::VideoEncodeH265CtbSizeFlagsKHR;
        type Part = vk::VideoEncodeH265TransformBlockSizeFlagsKHR;
        let largest = [
            (Largest::TYPE_64, 6),
            (Largest::TYPE_32, 5),
            (Largest::TYPE_16, 4),
        ];
        let mut largest = largest
            .into_iter()
            .filter(|(flag, _)| can.ctb_sizes.contains(*flag));
        let parts = [
            (Part::TYPE_4, 2),
            (Part::TYPE_8, 3),
            (Part::TYPE_16, 4),
            (Part::TYPE_32, 5),
        ];
        let sizes = can.transform_block_sizes;
        let mut parts = parts.into_iter().filter(|(flag, _)| sizes.contains(*flag));
        let (_, smallest) = parts.next().unwrap_or((Part::TYPE_4, 2));
        let (_, greatest) = parts.next_back().unwrap_or((Part::TYPE_32, 5));
        let (_, largest) = largest.next().unwrap_or((Largest::TYPE_32, 5));
        Self {
            largest,
            parts: (smallest, greatest.min(largest)),
            hevc: can.std_syntax_flags,
            ..Self::default()
        }
    }
}
