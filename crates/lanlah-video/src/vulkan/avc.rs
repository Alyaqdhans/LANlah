//! The headers of H.264.
//!
//! In this format, only the last picture is kept. To name older ones is a lot of work, and
//! everybody who can encode this can also encode the newer one.

use ash::vk;
use ash::vk::native as std_video;

use super::hevc::{ANY_VIDEO, COUNT_BITS, MIDDLE, NOTHING, TELEVISION, blank};
use super::profile::Abilities;
use super::session::Shape;
use super::shelf::Plan;

/// Pictures that the adapter keeps: the last one, and the one it makes.
pub(super) const PLACES: u32 = 2;
/// Pixels on every side of a block.
const BLOCK: u32 = 16;

/// The lowest level that allows pictures of so many blocks, and so many of them.
fn level(blocks: u32, rate: u32) -> std_video::StdVideoH264LevelIdc {
    use std_video::{
        StdVideoH264LevelIdc_STD_VIDEO_H264_LEVEL_IDC_3_1 as L31,
        StdVideoH264LevelIdc_STD_VIDEO_H264_LEVEL_IDC_4_0 as L40,
        StdVideoH264LevelIdc_STD_VIDEO_H264_LEVEL_IDC_4_2 as L42,
        StdVideoH264LevelIdc_STD_VIDEO_H264_LEVEL_IDC_5_0 as L50,
        StdVideoH264LevelIdc_STD_VIDEO_H264_LEVEL_IDC_5_1 as L51,
        StdVideoH264LevelIdc_STD_VIDEO_H264_LEVEL_IDC_5_2 as L52,
    };
    let levels = [
        (3_600, 108_000, L31),
        (8_192, 245_760, L40),
        (8_704, 522_240, L42),
        (22_080, 589_824, L50),
        (36_864, 983_040, L51),
    ];
    let mut levels = levels.into_iter();
    let found = levels.find(|(picture, second, _)| blocks <= *picture && blocks * rate <= *second);
    found.map_or(L52, |(.., level)| level)
}

/// Describes all pictures of a session.
pub(super) fn with_parameters<T>(
    shape: Shape,
    abilities: &Abilities,
    run: impl FnOnce(&vk::VideoEncodeH264SessionParametersCreateInfoKHR<'_>) -> T,
) -> T {
    type Can = vk::VideoEncodeH264StdFlagsKHR;
    let can = |flag| u32::from(abilities.blocks.avc.contains(flag));
    let mut look = blank::<std_video::StdVideoH264SequenceParameterSetVui>();
    look.flags.set_video_signal_type_present_flag(1);
    look.flags.set_color_description_present_flag(1);
    look.video_format = ANY_VIDEO;
    look.colour_primaries = TELEVISION;
    look.transfer_characteristics = TELEVISION;
    look.matrix_coefficients = TELEVISION;
    // Pictures are shown in the order in which they come, so nobody has to wait for the next one.
    look.flags.set_bitstream_restriction_flag(1);
    look.max_num_reorder_frames = 0;
    look.max_dec_frame_buffering = 1;

    let mut pictures = blank::<std_video::StdVideoH264SequenceParameterSet>();
    let (coded, shown) = (shape.coded, shape.shown);
    let flags = &mut pictures.flags;
    flags.set_direct_8x8_inference_flag(1);
    flags.set_frame_mbs_only_flag(1);
    flags.set_vui_parameters_present_flag(1);
    flags.set_frame_cropping_flag(u32::from(
        (coded.width, coded.height) != (shown.width, shown.height),
    ));
    pictures.frame_crop_right_offset = (coded.width - shown.width) / 2;
    pictures.frame_crop_bottom_offset = (coded.height - shown.height) / 2;
    pictures.profile_idc = std_video::StdVideoH264ProfileIdc_STD_VIDEO_H264_PROFILE_IDC_HIGH;
    let (columns, rows) = (coded.width / BLOCK, coded.height / BLOCK);
    pictures.level_idc = level(columns * rows, shape.rate);
    pictures.chroma_format_idc =
        std_video::StdVideoH264ChromaFormatIdc_STD_VIDEO_H264_CHROMA_FORMAT_IDC_420;
    pictures.log2_max_frame_num_minus4 = COUNT_BITS - 4;
    pictures.log2_max_pic_order_cnt_lsb_minus4 = COUNT_BITS - 4;
    pictures.max_num_ref_frames = 1;
    pictures.pic_width_in_mbs_minus1 = columns - 1;
    pictures.pic_height_in_map_units_minus1 = rows - 1;
    pictures.pSequenceParameterSetVui = &raw const look;

    let mut picture = blank::<std_video::StdVideoH264PictureParameterSet>();
    let flags = &mut picture.flags;
    flags.set_transform_8x8_mode_flag(can(Can::TRANSFORM_8X8_MODE_FLAG_SET));
    flags.set_entropy_coding_mode_flag(can(Can::ENTROPY_CODING_MODE_FLAG_SET));

    let (pictures, picture) = ([pictures], [picture]);
    let sets = vk::VideoEncodeH264SessionParametersAddInfoKHR::default()
        .std_sp_ss(&pictures)
        .std_pp_ss(&picture);
    let info = vk::VideoEncodeH264SessionParametersCreateInfoKHR::default()
        .max_std_sps_count(1)
        .max_std_pps_count(1)
        .parameters_add_info(&sets);
    run(&info)
}

/// Every picture counts twice, because it could consist of two halves.
const fn order(order: i32) -> i32 {
    2 * order
}

const fn kind(is_start: bool) -> std_video::StdVideoH264PictureType {
    if is_start {
        std_video::StdVideoH264PictureType_STD_VIDEO_H264_PICTURE_TYPE_IDR
    } else {
        std_video::StdVideoH264PictureType_STD_VIDEO_H264_PICTURE_TYPE_P
    }
}

/// What a picture is that others can build on: its number among those, and among all.
pub(super) fn reference(number: u32, place: i32) -> std_video::StdVideoEncodeH264ReferenceInfo {
    let mut info = blank::<std_video::StdVideoEncodeH264ReferenceInfo>();
    info.primary_pic_type = kind(place == 0);
    info.FrameNum = number;
    info.PicOrderCnt = order(place);
    info
}

/// Describes a single picture.
pub(super) fn with_picture<T>(
    plan: &Plan,
    step: i32,
    run: impl FnOnce(&mut vk::VideoEncodeH264PictureInfoKHR<'_>) -> T,
) -> T {
    let is_start = plan.from.is_none();
    let mut slice = blank::<std_video::StdVideoEncodeH264SliceHeader>();
    slice.slice_type = if is_start {
        std_video::StdVideoH264SliceType_STD_VIDEO_H264_SLICE_TYPE_I
    } else {
        std_video::StdVideoH264SliceType_STD_VIDEO_H264_SLICE_TYPE_P
    };
    slice.slice_qp_delta = (step - MIDDLE) as i8;

    let mut lists = blank::<std_video::StdVideoEncodeH264ReferenceListsInfo>();
    lists.RefPicList0 = [NOTHING; 32];
    lists.RefPicList1 = [NOTHING; 32];
    if let Some(from) = plan.from {
        lists.RefPicList0[0] = from as u8;
    }
    let mut picture = blank::<std_video::StdVideoEncodeH264PictureInfo>();
    picture.flags.set_IdrPicFlag(u32::from(is_start));
    picture.flags.set_is_reference(u32::from(!plan.is_spare));
    picture.idr_pic_id = plan.start;
    picture.primary_pic_type = kind(is_start);
    picture.frame_num = plan.number;
    picture.PicOrderCnt = order(plan.order);
    picture.pRefLists = &raw const lists;

    let slices = [vk::VideoEncodeH264NaluSliceInfoKHR::default()
        .constant_qp(step)
        .std_slice_header(&slice)];
    let mut info = vk::VideoEncodeH264PictureInfoKHR::default()
        .nalu_slice_entries(&slices)
        .std_picture_info(&picture);
    run(&mut info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_grow_with_the_pictures() {
        let found = [
            (80 * 45, 30),
            (120 * 68, 30),
            (120 * 68, 60),
            (240 * 135, 60),
        ]
        .map(|(blocks, rate)| level(blocks, rate));
        assert!(found.is_sorted() && found[0] < found[3]);
    }
}
