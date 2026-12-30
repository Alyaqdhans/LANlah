//! The headers of H.265.

use std::mem;

use ash::vk;
use ash::vk::native as std_video;

use super::profile::Abilities;
use super::session::Shape;
use super::shelf::{Plan, Shelf};

/// The step that slices describe theirs from.
pub(super) const MIDDLE: i32 = 26;
/// Whoever reads it finds the parts of a list that are not used by this.
pub(super) const NOTHING: u8 = 0xff;
/// All colours are those of high definition television.
pub(super) const TELEVISION: u8 = 1;
/// Nobody knows where the picture comes from.
pub(super) const ANY_VIDEO: u8 = 5;
/// Pictures are counted with so many bits.
pub(super) const COUNT_BITS: u8 = 16;

/// Headers without anything in them. All of them are plain numbers and pointers.
pub(super) fn blank<T: Copy>() -> T {
    // SAFETY: This is only used for structures of the video standard, for which nothing but
    // zeros means that nothing is there.
    unsafe { mem::zeroed() }
}

/// The lowest level that allows pictures of this size, and so many of them.
fn level(width: u32, height: u32, rate: u32) -> std_video::StdVideoH265LevelIdc {
    use std_video::{
        StdVideoH265LevelIdc_STD_VIDEO_H265_LEVEL_IDC_3_1 as L31,
        StdVideoH265LevelIdc_STD_VIDEO_H265_LEVEL_IDC_4_0 as L40,
        StdVideoH265LevelIdc_STD_VIDEO_H265_LEVEL_IDC_4_1 as L41,
        StdVideoH265LevelIdc_STD_VIDEO_H265_LEVEL_IDC_5_0 as L50,
        StdVideoH265LevelIdc_STD_VIDEO_H265_LEVEL_IDC_5_1 as L51,
        StdVideoH265LevelIdc_STD_VIDEO_H265_LEVEL_IDC_5_2 as L52,
    };
    let pixels = u64::from(width) * u64::from(height);
    let levels = [
        (983_040, 33_177_600, L31),
        (2_228_224, 66_846_720, L40),
        (2_228_224, 133_693_440, L41),
        (8_912_896, 267_386_880, L50),
        (8_912_896, 534_773_760, L51),
    ];
    let mut levels = levels.into_iter();
    let found = levels
        .find(|(picture, second, _)| pixels <= *picture && pixels * u64::from(rate) <= *second);
    found.map_or(L52, |(.., level)| level)
}

/// Describes all pictures of a session.
pub(super) fn with_parameters<T>(
    shape: Shape,
    abilities: &Abilities,
    run: impl FnOnce(&vk::VideoEncodeH265SessionParametersCreateInfoKHR<'_>) -> T,
) -> T {
    let blocks = abilities.blocks;
    let can = |flag| u32::from(blocks.hevc.contains(flag));
    let mut depths = blank::<std_video::StdVideoH265DecPicBufMgr>();
    depths.max_dec_pic_buffering_minus1[0] = Shelf::needed() as u8 - 1;
    // Pictures are shown in the order in which they come.
    depths.max_num_reorder_pics[0] = 0;

    let mut tier = blank::<std_video::StdVideoH265ProfileTierLevel>();
    tier.flags.set_general_progressive_source_flag(1);
    tier.flags.set_general_frame_only_constraint_flag(1);
    tier.general_profile_idc = std_video::StdVideoH265ProfileIdc_STD_VIDEO_H265_PROFILE_IDC_MAIN;
    tier.general_level_idc = level(shape.coded.width, shape.coded.height, shape.rate);

    let mut all = blank::<std_video::StdVideoH265VideoParameterSet>();
    all.flags.set_vps_temporal_id_nesting_flag(1);
    all.flags.set_vps_sub_layer_ordering_info_present_flag(1);
    all.pDecPicBufMgr = &raw const depths;
    all.pProfileTierLevel = &raw const tier;

    let mut look = blank::<std_video::StdVideoH265SequenceParameterSetVui>();
    look.flags.set_video_signal_type_present_flag(1);
    look.flags.set_colour_description_present_flag(1);
    look.video_format = ANY_VIDEO;
    look.colour_primaries = TELEVISION;
    look.transfer_characteristics = TELEVISION;
    look.matrix_coeffs = TELEVISION;

    let mut pictures = blank::<std_video::StdVideoH265SequenceParameterSet>();
    let flags = &mut pictures.flags;
    flags.set_sps_temporal_id_nesting_flag(1);
    flags.set_sps_sub_layer_ordering_info_present_flag(1);
    flags.set_amp_enabled_flag(1);
    flags.set_sample_adaptive_offset_enabled_flag(can(
        vk::VideoEncodeH265StdFlagsKHR::SAMPLE_ADAPTIVE_OFFSET_ENABLED_FLAG_SET,
    ));
    flags.set_vui_parameters_present_flag(1);
    let (coded, shown) = (shape.coded, shape.shown);
    flags.set_conformance_window_flag(u32::from(
        (coded.width, coded.height) != (shown.width, shown.height),
    ));
    pictures.conf_win_right_offset = (coded.width - shown.width) / 2;
    pictures.conf_win_bottom_offset = (coded.height - shown.height) / 2;
    pictures.chroma_format_idc =
        std_video::StdVideoH265ChromaFormatIdc_STD_VIDEO_H265_CHROMA_FORMAT_IDC_420;
    pictures.pic_width_in_luma_samples = coded.width;
    pictures.pic_height_in_luma_samples = coded.height;
    pictures.log2_max_pic_order_cnt_lsb_minus4 = COUNT_BITS - 4;
    // The smallest blocks have eight pixels on a side.
    pictures.log2_diff_max_min_luma_coding_block_size = blocks.largest - 3;
    let (smallest, greatest) = blocks.parts;
    pictures.log2_min_luma_transform_block_size_minus2 = smallest - 2;
    pictures.log2_diff_max_min_luma_transform_block_size = greatest - smallest;
    let depth = (blocks.largest - smallest).max(1);
    pictures.max_transform_hierarchy_depth_inter = depth;
    pictures.max_transform_hierarchy_depth_intra = depth;
    pictures.pProfileTierLevel = &raw const tier;
    pictures.pDecPicBufMgr = &raw const depths;
    pictures.pSequenceParameterSetVui = &raw const look;

    let mut picture = blank::<std_video::StdVideoH265PictureParameterSet>();
    let flags = &mut picture.flags;
    flags.set_cu_qp_delta_enabled_flag(1);
    flags.set_pps_loop_filter_across_slices_enabled_flag(1);
    // Letters are sharper with that.
    flags.set_transform_skip_enabled_flag(can(
        vk::VideoEncodeH265StdFlagsKHR::TRANSFORM_SKIP_ENABLED_FLAG_SET,
    ));

    let (all, pictures, picture) = ([all], [pictures], [picture]);
    let sets = vk::VideoEncodeH265SessionParametersAddInfoKHR::default()
        .std_vp_ss(&all)
        .std_sp_ss(&pictures)
        .std_pp_ss(&picture);
    let info = vk::VideoEncodeH265SessionParametersCreateInfoKHR::default()
        .max_std_vps_count(1)
        .max_std_sps_count(1)
        .max_std_pps_count(1)
        .parameters_add_info(&sets);
    run(&info)
}

/// What a picture is that others can build on.
pub(super) fn reference(order: i32) -> std_video::StdVideoEncodeH265ReferenceInfo {
    let mut info = blank::<std_video::StdVideoEncodeH265ReferenceInfo>();
    info.pic_type = if order == 0 {
        std_video::StdVideoH265PictureType_STD_VIDEO_H265_PICTURE_TYPE_IDR
    } else {
        std_video::StdVideoH265PictureType_STD_VIDEO_H265_PICTURE_TYPE_P
    };
    info.PicOrderCntVal = order;
    info
}

/// Says which older pictures have to be kept, and which one is used.
fn keeps(plan: &Plan) -> std_video::StdVideoH265ShortTermRefPicSet {
    let mut set = blank::<std_video::StdVideoH265ShortTermRefPicSet>();
    let mut before = plan.order;
    for (number, kept) in plan.keeps.iter().enumerate() {
        set.delta_poc_s0_minus1[number] = (before - kept.order - 1) as u16;
        let is_used = Some(kept.place) == plan.from;
        set.used_by_curr_pic_s0_flag |= u16::from(is_used) << number;
        before = kept.order;
    }
    set.num_negative_pics = plan.keeps.len() as u8;
    set
}

/// Describes a single picture.
pub(super) fn with_picture<T>(
    plan: &Plan,
    step: i32,
    abilities: &Abilities,
    run: impl FnOnce(&mut vk::VideoEncodeH265PictureInfoKHR<'_>) -> T,
) -> T {
    let is_start = plan.from.is_none();
    let mut slice = blank::<std_video::StdVideoEncodeH265SliceSegmentHeader>();
    let has_offset = abilities
        .blocks
        .hevc
        .contains(vk::VideoEncodeH265StdFlagsKHR::SAMPLE_ADAPTIVE_OFFSET_ENABLED_FLAG_SET);
    slice.flags.set_first_slice_segment_in_pic_flag(1);
    slice.flags.set_slice_sao_luma_flag(u32::from(has_offset));
    slice.flags.set_slice_sao_chroma_flag(u32::from(has_offset));
    slice
        .flags
        .set_slice_loop_filter_across_slices_enabled_flag(1);
    slice.slice_type = if is_start {
        std_video::StdVideoH265SliceType_STD_VIDEO_H265_SLICE_TYPE_I
    } else {
        std_video::StdVideoH265SliceType_STD_VIDEO_H265_SLICE_TYPE_P
    };
    slice.MaxNumMergeCand = 5;
    slice.slice_qp_delta = (step - MIDDLE) as i8;

    let mut lists = blank::<std_video::StdVideoEncodeH265ReferenceListsInfo>();
    lists.RefPicList0 = [NOTHING; 15];
    lists.RefPicList1 = [NOTHING; 15];
    if let Some(from) = plan.from {
        lists.RefPicList0[0] = from as u8;
    }
    let keeps = keeps(plan);
    let mut picture = blank::<std_video::StdVideoEncodeH265PictureInfo>();
    picture.flags.set_is_reference(u32::from(!plan.is_spare));
    picture.flags.set_IrapPicFlag(u32::from(is_start));
    picture.flags.set_pic_output_flag(1);
    picture.pic_type = if is_start {
        std_video::StdVideoH265PictureType_STD_VIDEO_H265_PICTURE_TYPE_IDR
    } else {
        std_video::StdVideoH265PictureType_STD_VIDEO_H265_PICTURE_TYPE_P
    };
    picture.PicOrderCntVal = plan.order;
    picture.pRefLists = &raw const lists;
    picture.pShortTermRefPicSet = &raw const keeps;

    let slices = [vk::VideoEncodeH265NaluSliceSegmentInfoKHR::default()
        .constant_qp(step)
        .std_slice_segment_header(&slice)];
    let mut info = vk::VideoEncodeH265PictureInfoKHR::default()
        .nalu_slice_segment_entries(&slices)
        .std_picture_info(&picture);
    run(&mut info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Base;
    use crate::vulkan::shelf::Kept;

    #[test]
    fn older_pictures_are_counted_back_from_the_last_one() {
        let kept = |place, order| Kept { place, order };
        let plan = Plan {
            base: Base::Last,
            is_spare: false,
            order: 30,
            number: 30,
            start: 0,
            to: Some(4),
            from: Some(1),
            keeps: vec![kept(1, 28), kept(0, 11), kept(2, 2)],
        };
        let set = keeps(&plan);
        assert_eq!(set.num_negative_pics, 3);
        assert_eq!(set.delta_poc_s0_minus1[..3], [1, 16, 8]);
        assert_eq!(set.used_by_curr_pic_s0_flag, 1);
    }

    #[test]
    fn levels_grow_with_the_pictures() {
        let found = [
            (1280, 720, 30),
            (1920, 1088, 30),
            (1920, 1088, 60),
            (3840, 2160, 60),
        ]
        .map(|(width, height, rate)| level(width, height, rate));
        assert!(found.is_sorted() && found[0] < found[3]);
    }
}
