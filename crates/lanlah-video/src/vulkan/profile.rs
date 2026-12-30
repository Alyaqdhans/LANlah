//! What an adapter can do in a format.

use std::ffi::CStr;

use ash::vk::native::{
    StdVideoH264ProfileIdc_STD_VIDEO_H264_PROFILE_IDC_HIGH,
    StdVideoH265ProfileIdc_STD_VIDEO_H265_PROFILE_IDC_MAIN,
};
use ash::{khr, vk};

use super::gpu::{Gpu, Task};
use crate::codec::VideoError;
use crate::format::Format;
use crate::picture::Size;

/// What a task is called in a format.
pub(super) const fn operation(task: Task, format: Format) -> vk::VideoCodecOperationFlagsKHR {
    match (task, format) {
        (Task::Encode, Format::Hevc) => vk::VideoCodecOperationFlagsKHR::ENCODE_H265,
        (Task::Encode, Format::H264) => vk::VideoCodecOperationFlagsKHR::ENCODE_H264,
        (Task::Decode, Format::Hevc) => vk::VideoCodecOperationFlagsKHR::DECODE_H265,
        (Task::Decode, Format::H264) => vk::VideoCodecOperationFlagsKHR::DECODE_H264,
        // Nobody could ask for it yet.
        (_, Format::Av1) => vk::VideoCodecOperationFlagsKHR::NONE,
    }
}

pub(super) const fn extension(task: Task, format: Format) -> &'static CStr {
    match (task, format) {
        (Task::Encode, Format::Hevc) => khr::video_encode_h265::NAME,
        (Task::Encode, _) => khr::video_encode_h264::NAME,
        (Task::Decode, Format::Hevc) => khr::video_decode_h265::NAME,
        (Task::Decode, _) => khr::video_decode_h264::NAME,
    }
}

/// Describes the pictures: live ones with 8 bits, and colours for every second pixel.
pub(super) fn with_profile<T>(
    task: Task,
    format: Format,
    run: impl FnOnce(&vk::VideoProfileInfoKHR<'_>) -> T,
) -> T {
    let profile = vk::VideoProfileInfoKHR::default()
        .video_codec_operation(operation(task, format))
        .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
        .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8);
    let (main, high) = (
        StdVideoH265ProfileIdc_STD_VIDEO_H265_PROFILE_IDC_MAIN,
        // Everything that anybody sends fits into it.
        StdVideoH264ProfileIdc_STD_VIDEO_H264_PROFILE_IDC_HIGH,
    );
    if task == Task::Decode {
        let mut hevc = vk::VideoDecodeH265ProfileInfoKHR::default().std_profile_idc(main);
        let mut avc = vk::VideoDecodeH264ProfileInfoKHR::default()
            .std_profile_idc(high)
            .picture_layout(vk::VideoDecodeH264PictureLayoutFlagsKHR::PROGRESSIVE);
        return run(&match format {
            Format::Hevc => profile.push_next(&mut hevc),
            _ => profile.push_next(&mut avc),
        });
    }
    let mut usage = vk::VideoEncodeUsageInfoKHR::default()
        .video_usage_hints(vk::VideoEncodeUsageFlagsKHR::STREAMING)
        .video_content_hints(vk::VideoEncodeContentFlagsKHR::RENDERED)
        .tuning_mode(vk::VideoEncodeTuningModeKHR::ULTRA_LOW_LATENCY);
    let mut hevc = vk::VideoEncodeH265ProfileInfoKHR::default().std_profile_idc(main);
    let mut avc = vk::VideoEncodeH264ProfileInfoKHR::default().std_profile_idc(high);
    let profile = profile.push_next(&mut usage);
    run(&match format {
        Format::Hevc => profile.push_next(&mut hevc),
        _ => profile.push_next(&mut avc),
    })
}

/// What an adapter says about a format, whatever it is used for.
#[derive(Clone, Copy)]
pub(super) struct Limits {
    least: vk::Extent2D,
    most: vk::Extent2D,
    /// It reads and writes pictures in pieces of this size, also where they end earlier.
    piece: vk::Extent2D,
    /// Pictures it can keep, and those that one can build on.
    pub(super) slots: u32,
    pub(super) references: u32,
    /// Encoded pictures begin at multiples of this, and their room is a multiple of that.
    pub(super) alignment: (u64, u64),
    /// The version of the headers that it understands.
    pub(super) header: vk::ExtensionProperties,
}

impl Limits {
    /// Asks an adapter. It also fills whatever hangs on `all`.
    fn ask(
        gpu: &Gpu,
        task: Task,
        format: Format,
        all: &mut vk::VideoCapabilitiesKHR<'_>,
    ) -> Result<Self, VideoError> {
        with_profile(task, format, |profile| {
            let ask = gpu.asks.get_physical_device_video_capabilities_khr;
            // SAFETY: Everything that is asked about is there.
            unsafe { ask(gpu.physical, profile, all) }.result()
        })?;
        Ok(Self {
            least: all.min_coded_extent,
            most: all.max_coded_extent,
            piece: all.picture_access_granularity,
            slots: all.max_dpb_slots,
            references: all.max_active_reference_pictures,
            alignment: (
                all.min_bitstream_buffer_offset_alignment.max(1),
                all.min_bitstream_buffer_size_alignment.max(1),
            ),
            header: all.std_header_version,
        })
    }

    /// What an adapter says about decoding, and whether pictures can come out where they are
    /// kept for later ones. Otherwise, every picture has to be written twice.
    pub(super) fn of_decoder(gpu: &Gpu, format: Format) -> Result<(Self, bool), VideoError> {
        let mut hevc = vk::VideoDecodeH265CapabilitiesKHR::default();
        let mut avc = vk::VideoDecodeH264CapabilitiesKHR::default();
        let mut decodes = vk::VideoDecodeCapabilitiesKHR::default();
        let mut all = vk::VideoCapabilitiesKHR::default().push_next(&mut decodes);
        all = match format {
            Format::Hevc => all.push_next(&mut hevc),
            _ => all.push_next(&mut avc),
        };
        let limits = Self::ask(gpu, Task::Decode, format, &mut all)?;
        let together = vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_COINCIDE;
        Ok((limits, decodes.flags.contains(together)))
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

/// What an adapter can do when it encodes in a format.
#[derive(Clone, Copy)]
pub(super) struct Abilities {
    pub(super) limits: Limits,
    /// Levels from quick to good.
    pub(super) qualities: u32,
    /// The finest and the coarsest step.
    pub(super) steps: (i32, i32),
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
        let limits = Limits::ask(gpu, Task::Encode, format, &mut all)?;
        let no = |what: &str| Err(VideoError::Unsupported(what.to_owned()));
        // LANlah decides itself how coarse every picture is.
        if !(encodes.rate_control_modes).contains(vk::VideoEncodeRateControlModeFlagsKHR::DISABLED)
        {
            return no("it wants to decide everything itself");
        }
        let told = vk::VideoEncodeFeedbackFlagsKHR::BITSTREAM_BUFFER_OFFSET
            | vk::VideoEncodeFeedbackFlagsKHR::BITSTREAM_BYTES_WRITTEN;
        if !encodes.supported_encode_feedback_flags.contains(told) {
            return no("it says too little");
        }
        if limits.slots < 3 || limits.references < 1 {
            return no("it keeps too little");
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
            limits,
            qualities: encodes.max_quality_levels,
            steps,
            blocks,
        })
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
