//! Understands the headers of H.265: what pictures look like, and which ones they build on.

use std::collections::BTreeMap;

use ash::vk;
use ash::vk::native as std_video;

use super::bits::{Bits, content};
use super::hevc::{NOTHING, blank};
use super::play::{About, Detail, Look, Plan};
use crate::codec::VideoError;
use crate::picture::Size;

/// Bytes of a unit that can belong to its header.
const HEAD: usize = 4096;
/// The longest side of a picture.
const LONGEST: u32 = 16_384;
/// Pictures that a picture can build on, or that have to stay for later ones.
const MOST: usize = 16;
/// The adapter wants to hear about so many of every kind.
const SHOWN: usize = 8;

type Lists = std_video::StdVideoH265ScalingLists;

/// A picture that stays, by how far it is from the one that comes now, and whether that one
/// builds on it.
type Step = (i32, bool);

/// Which pictures stay: those before the one that comes now, and those after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Steps {
    before: Vec<Step>,
    after: Vec<Step>,
}

impl Steps {
    const fn count(&self) -> usize {
        self.before.len() + self.after.len()
    }

    /// Reads steps, which can be described by what is different from others that are `known`
    /// already. A slice can choose any of them instead of the last ones. Also returns how many
    /// steps those have.
    fn read(bits: &mut Bits<'_>, known: &[Self], can_choose: bool) -> Option<(Self, usize)> {
        if known.is_empty() || !bits.bit()? {
            return Some((Self::read_plain(bits)?, 0));
        }
        let last = known.len() - 1;
        let back = if can_choose {
            bits.upto(last as u32)? as usize
        } else {
            0
        };
        let base = known.get(last - back)?;
        let is_less = bits.bit()?;
        let distance = bits.upto(0x7fff)? as i32 + 1;
        let shift = if is_less { -distance } else { distance };
        // For every step of the other one, and for that picture itself.
        let mut uses = Vec::with_capacity(base.count() + 1);
        for _ in 0..=base.count() {
            let is_used = bits.bit()?;
            uses.push((is_used, is_used || bits.bit()?));
        }
        let (own, steps) = uses.split_last()?;
        let (before, after) = steps.split_at(base.before.len());
        let moved = |steps: &[Step], uses: &[(bool, bool)]| -> Vec<Step> {
            let kept = steps.iter().zip(uses).filter(|(_, (_, stays))| *stays);
            let kept = kept.map(|((step, _), (is_used, _))| (step + shift, *is_used));
            kept.collect()
        };
        let (before, after) = (moved(&base.before, before), moved(&base.after, after));
        let itself = own.1.then_some((shift, own.0));
        let is_before = |step: &Step| step.0 < 0;
        let is_after = |step: &Step| step.0 > 0;
        let new = Self {
            before: after
                .iter()
                .rev()
                .copied()
                .filter(is_before)
                .chain(itself.filter(is_before))
                .chain(before.iter().copied().filter(is_before))
                .collect(),
            after: before
                .iter()
                .rev()
                .copied()
                .filter(is_after)
                .chain(itself.filter(is_after))
                .chain(after.iter().copied().filter(is_after))
                .collect(),
        };
        (new.count() <= MOST).then_some((new, base.count()))
    }

    fn read_plain(bits: &mut Bits<'_>) -> Option<Self> {
        let before = bits.upto(MOST as u32)?;
        let after = bits.upto(MOST as u32 - before)?;
        let mut read = |count: u32, sign: i32| -> Option<Vec<Step>> {
            let mut place = 0;
            let steps = (0..count).map(|_| {
                place += sign * (bits.upto(0x7fff)? as i32 + 1);
                Some((place, bits.bit()?))
            });
            steps.collect()
        };
        Some(Self {
            before: read(before, -1)?,
            after: read(after, 1)?,
        })
    }

    /// The same in the words of the standard, without looking at another one.
    fn told(&self) -> std_video::StdVideoH265ShortTermRefPicSet {
        let mut told = blank::<std_video::StdVideoH265ShortTermRefPicSet>();
        let tell = |steps: &[Step], distances: &mut [u16; 16]| -> u16 {
            let mut last = 0_i32;
            let mut uses = 0;
            for (number, (step, is_used)) in steps.iter().take(MOST).enumerate() {
                distances[number] = (step - last).unsigned_abs().saturating_sub(1) as u16;
                uses |= u16::from(*is_used) << number;
                last = *step;
            }
            uses
        };
        told.used_by_curr_pic_s0_flag = tell(&self.before, &mut told.delta_poc_s0_minus1);
        told.used_by_curr_pic_s1_flag = tell(&self.after, &mut told.delta_poc_s1_minus1);
        told.num_negative_pics = self.before.len() as u8;
        told.num_positive_pics = self.after.len() as u8;
        told
    }
}

/// What all pictures of a show have in common.
pub(super) struct Sequence {
    told: std_video::StdVideoH265SequenceParameterSet,
    tier: std_video::StdVideoH265ProfileTierLevel,
    depths: std_video::StdVideoH265DecPicBufMgr,
    lists: Option<Box<Lists>>,
    steps: Vec<Steps>,
    told_steps: Vec<std_video::StdVideoH265ShortTermRefPicSet>,
    far: std_video::StdVideoH265LongTermRefPicsSps,
}

impl Sequence {
    pub(super) fn read(bits: &mut Bits<'_>) -> Option<Self> {
        let mut told = blank::<std_video::StdVideoH265SequenceParameterSet>();
        told.sps_video_parameter_set_id = bits.number(4)? as u8;
        let layers = bits.number(3).filter(|layers| *layers <= 6)? as usize;
        told.sps_max_sub_layers_minus1 = layers as u8;
        told.flags.set_sps_temporal_id_nesting_flag(bits.flag()?);
        let tier = read_tier(bits, layers)?;
        told.sps_seq_parameter_set_id = bits.small(15)?;
        // Only colours for every second pixel, and 8 bits, which is all that anybody sends.
        if bits.upto(3)? != 1 {
            return None;
        }
        told.chroma_format_idc =
            std_video::StdVideoH265ChromaFormatIdc_STD_VIDEO_H265_CHROMA_FORMAT_IDC_420;
        told.pic_width_in_luma_samples = bits.upto(LONGEST).filter(|side| *side >= 8)?;
        told.pic_height_in_luma_samples = bits.upto(LONGEST).filter(|side| *side >= 8)?;
        let has_window = bits.flag()?;
        told.flags.set_conformance_window_flag(has_window);
        if has_window == 1 {
            told.conf_win_left_offset = bits.upto(LONGEST)?;
            told.conf_win_right_offset = bits.upto(LONGEST)?;
            told.conf_win_top_offset = bits.upto(LONGEST)?;
            told.conf_win_bottom_offset = bits.upto(LONGEST)?;
        }
        bits.upto(0)?;
        bits.upto(0)?;
        told.log2_max_pic_order_cnt_lsb_minus4 = bits.small(12)?;

        let is_told_for_all = bits.flag()?;
        told.flags
            .set_sps_sub_layer_ordering_info_present_flag(is_told_for_all);
        let first = if is_told_for_all == 1 { 0 } else { layers };
        let depths = read_depths(bits, first, layers)?;

        told.log2_min_luma_coding_block_size_minus3 = bits.small(3)?;
        told.log2_diff_max_min_luma_coding_block_size = bits.small(3)?;
        told.log2_min_luma_transform_block_size_minus2 = bits.small(3)?;
        told.log2_diff_max_min_luma_transform_block_size = bits.small(3)?;
        told.max_transform_hierarchy_depth_inter = bits.small(4)?;
        told.max_transform_hierarchy_depth_intra = bits.small(4)?;
        let largest = 3
            + told.log2_min_luma_coding_block_size_minus3
            + told.log2_diff_max_min_luma_coding_block_size;
        let block = 1_u32 << (3 + told.log2_min_luma_coding_block_size_minus3);
        let sides = [
            told.pic_width_in_luma_samples,
            told.pic_height_in_luma_samples,
        ];
        let is_whole = sides.iter().all(|side| side.is_multiple_of(block));
        if !(4..=6).contains(&largest) || !is_whole {
            return None;
        }

        let has_lists = bits.flag()?;
        told.flags.set_scaling_list_enabled_flag(has_lists);
        let mut lists = None;
        if has_lists == 1 && bits.bit()? {
            told.flags.set_sps_scaling_list_data_present_flag(1);
            lists = Some(read_lists(bits)?);
        }
        told.flags.set_amp_enabled_flag(bits.flag()?);
        told.flags
            .set_sample_adaptive_offset_enabled_flag(bits.flag()?);
        let has_raw = bits.flag()?;
        told.flags.set_pcm_enabled_flag(has_raw);
        if has_raw == 1 {
            told.pcm_sample_bit_depth_luma_minus1 = bits.number(4)? as u8;
            told.pcm_sample_bit_depth_chroma_minus1 = bits.number(4)? as u8;
            told.log2_min_pcm_luma_coding_block_size_minus3 = bits.small(2)?;
            told.log2_diff_max_min_pcm_luma_coding_block_size = bits.small(2)?;
            told.flags.set_pcm_loop_filter_disabled_flag(bits.flag()?);
        }

        let count = bits.upto(64)? as usize;
        let mut steps: Vec<Steps> = Vec::with_capacity(count);
        for _ in 0..count {
            let (next, _) = Steps::read(bits, &steps, false)?;
            steps.push(next);
        }
        told.num_short_term_ref_pic_sets = count as u8;
        let mut far = blank::<std_video::StdVideoH265LongTermRefPicsSps>();
        let has_far = bits.flag()?;
        told.flags.set_long_term_ref_pics_present_flag(has_far);
        if has_far == 1 {
            let count = bits.small(32)?;
            told.num_long_term_ref_pics_sps = count;
            for number in 0..usize::from(count) {
                far.lt_ref_pic_poc_lsb_sps[number] =
                    bits.number(count_bits(told.log2_max_pic_order_cnt_lsb_minus4))?;
                far.used_by_curr_pic_lt_sps_flag |= bits.flag()? << number;
            }
        }
        told.flags.set_sps_temporal_mvp_enabled_flag(bits.flag()?);
        told.flags
            .set_strong_intra_smoothing_enabled_flag(bits.flag()?);
        // What comes now says how the picture should be shown, and that is known already.
        let told_steps = steps.iter().map(Steps::told).collect();
        Some(Self {
            told,
            tier,
            depths,
            lists,
            steps,
            told_steps,
            far,
        })
    }

    /// Everything about it in the words of the standard, for as long as this is there.
    pub(super) fn told(&self) -> std_video::StdVideoH265SequenceParameterSet {
        let mut told = self.told;
        told.pProfileTierLevel = &raw const self.tier;
        told.pDecPicBufMgr = &raw const self.depths;
        if let Some(lists) = &self.lists {
            told.pScalingLists = &raw const **lists;
        }
        if !self.told_steps.is_empty() {
            told.pShortTermRefPicSet = self.told_steps.as_ptr();
        }
        if told.num_long_term_ref_pics_sps > 0 {
            told.pLongTermRefPicsSps = &raw const self.far;
        }
        told
    }

    /// The header above it. Whatever else that says does not matter for decoding.
    pub(super) fn told_above(&self) -> std_video::StdVideoH265VideoParameterSet {
        let mut told = blank::<std_video::StdVideoH265VideoParameterSet>();
        let nests = self.told.flags.sps_temporal_id_nesting_flag();
        told.flags.set_vps_temporal_id_nesting_flag(nests);
        told.flags.set_vps_sub_layer_ordering_info_present_flag(1);
        told.vps_video_parameter_set_id = self.told.sps_video_parameter_set_id;
        told.vps_max_sub_layers_minus1 = self.told.sps_max_sub_layers_minus1;
        told.pDecPicBufMgr = &raw const self.depths;
        told.pProfileTierLevel = &raw const self.tier;
        told
    }

    fn look(&self) -> Option<Look> {
        let told = &self.told;
        let coded = Size::new(
            told.pic_width_in_luma_samples,
            told.pic_height_in_luma_samples,
        );
        let window = [
            told.conf_win_left_offset,
            told.conf_win_right_offset,
            told.conf_win_top_offset,
            told.conf_win_bottom_offset,
        ];
        let layer = usize::from(told.sps_max_sub_layers_minus1);
        // Some encoders forget one of them.
        let places = usize::from(self.depths.max_dec_pic_buffering_minus1[layer]) + 2;
        Look::new(coded, window.map(|side| 2 * side), places)
    }

    const fn count_bits(&self) -> u32 {
        count_bits(self.told.log2_max_pic_order_cnt_lsb_minus4)
    }
}

const fn count_bits(told: u8) -> u32 {
    told as u32 + 4
}

/// How many pictures are kept and wait for others, for every layer. The first ones may be the same
/// as another one, which is the first that is told.
fn read_depths(
    bits: &mut Bits<'_>,
    first: usize,
    layers: usize,
) -> Option<std_video::StdVideoH265DecPicBufMgr> {
    let mut depths = blank::<std_video::StdVideoH265DecPicBufMgr>();
    for layer in first..=layers {
        depths.max_dec_pic_buffering_minus1[layer] = bits.small(MOST as u8 - 1)?;
        depths.max_num_reorder_pics[layer] = bits.small(MOST as u8 - 1)?;
        depths.max_latency_increase_plus1[layer] = bits.upto(u32::MAX - 1)?;
    }
    for layer in 0..first {
        depths.max_dec_pic_buffering_minus1[layer] = depths.max_dec_pic_buffering_minus1[first];
        depths.max_num_reorder_pics[layer] = depths.max_num_reorder_pics[first];
        depths.max_latency_increase_plus1[layer] = depths.max_latency_increase_plus1[first];
    }
    Some(depths)
}

/// Profile and level, with those of the layers below.
fn read_tier(
    bits: &mut Bits<'_>,
    layers: usize,
) -> Option<std_video::StdVideoH265ProfileTierLevel> {
    let mut tier = blank::<std_video::StdVideoH265ProfileTierLevel>();
    bits.skip(2)?;
    tier.flags.set_general_tier_flag(bits.flag()?);
    let profile = bits.number(5)?;
    let fits = bits.number(32)?;
    // Those after the third one can do things that others do not know, unless they say that they
    // fit into one of the first two.
    if profile > 3 && fits & 0x6000_0000 == 0 {
        return None;
    }
    tier.general_profile_idc = std_video::StdVideoH265ProfileIdc_STD_VIDEO_H265_PROFILE_IDC_MAIN;
    tier.flags.set_general_progressive_source_flag(bits.flag()?);
    tier.flags.set_general_interlaced_source_flag(bits.flag()?);
    tier.flags
        .set_general_non_packed_constraint_flag(bits.flag()?);
    tier.flags
        .set_general_frame_only_constraint_flag(bits.flag()?);
    bits.skip(44)?;
    let level = bits.number(8)?;
    // 1.0, 2.0, 2.1 and so on up to 6.2, each of them multiplied by 30.
    let levels = [30, 60, 63, 90, 93, 120, 123, 150, 153, 156, 180, 183, 186];
    let place = levels.iter().position(|known| *known >= level);
    tier.general_level_idc = place.unwrap_or(levels.len() - 1) as _;
    let mut parts = 0;
    if layers > 0 {
        for layer in 0..8 {
            let (has_profile, has_level) = (bits.bit()?, bits.bit()?);
            if layer < layers {
                parts += if has_profile { 88 } else { 0 } + if has_level { 8 } else { 0 };
            }
        }
    }
    bits.skip(parts)?;
    Some(tier)
}

/// How coarse every part of a block is, as far as somebody wants it to be different.
fn read_lists(bits: &mut Bits<'_>) -> Option<Box<Lists>> {
    let mut lists = Box::new(blank::<Lists>());
    // Four sizes with six lists each. The largest ones only have two.
    let mut all = [[[16_u8; 64]; 6]; 4];
    let mut firsts = [[16_u8; 6]; 4];
    for size in 0..4 {
        let step = if size == 3 { 3 } else { 1 };
        let count = if size == 0 { 16 } else { 64 };
        for number in (0..6).step_by(step) {
            let usual = if size == 0 {
                [16; 64]
            } else if number < 3 {
                USUAL[0]
            } else {
                USUAL[1]
            };
            if bits.bit()? {
                let mut next = 8_i32;
                if size > 1 {
                    next = bits.within(-7..=247)? + 8;
                    firsts[size][number] = next as u8;
                }
                for entry in &mut all[size][number][..count] {
                    next = (next + bits.within(-128..=127)? + 256) % 256;
                    *entry = next as u8;
                }
            } else {
                // The same as another one, or as usual.
                let back = bits.upto((number / step) as u32)? as usize * step;
                if back == 0 {
                    (all[size][number], firsts[size][number]) = (usual, 16);
                } else {
                    let other = number - back;
                    all[size][number] = all[size][other];
                    firsts[size][number] = firsts[size][other];
                }
            }
        }
    }
    for number in 0..6 {
        lists.ScalingList4x4[number].copy_from_slice(&all[0][number][..16]);
        lists.ScalingList8x8[number] = all[1][number];
        lists.ScalingList16x16[number] = all[2][number];
        lists.ScalingListDCCoef16x16[number] = firsts[2][number];
    }
    for number in 0..2 {
        lists.ScalingList32x32[number] = all[3][3 * number];
        lists.ScalingListDCCoef32x32[number] = firsts[3][3 * number];
    }
    Some(lists)
}

/// The usual lists, for blocks that build on nothing and for those that do.
const USUAL: [[u8; 64]; 2] = [
    [
        16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 16, 17, 16, 17, 18, 17, 18, 18, 17, 18, 21, 19,
        20, 21, 20, 19, 21, 24, 22, 22, 24, 24, 22, 22, 24, 25, 25, 27, 30, 27, 25, 25, 29, 31, 35,
        35, 31, 29, 36, 41, 44, 41, 36, 47, 54, 54, 47, 65, 70, 65, 88, 88, 115,
    ],
    [
        16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 17, 17, 17, 17, 18, 18, 18, 18, 18, 18, 20, 20,
        20, 20, 20, 20, 20, 24, 24, 24, 24, 24, 24, 24, 24, 25, 25, 25, 25, 25, 25, 25, 28, 28, 28,
        28, 28, 28, 33, 33, 33, 33, 33, 41, 41, 41, 41, 54, 54, 54, 71, 71, 91,
    ],
];

/// What some pictures have in common.
pub(super) struct Parameters {
    told: std_video::StdVideoH265PictureParameterSet,
    lists: Option<Box<Lists>>,
}

impl Parameters {
    pub(super) fn read(bits: &mut Bits<'_>) -> Option<Self> {
        let mut told = blank::<std_video::StdVideoH265PictureParameterSet>();
        told.pps_pic_parameter_set_id = bits.small(63)?;
        told.pps_seq_parameter_set_id = bits.small(15)?;
        told.flags
            .set_dependent_slice_segments_enabled_flag(bits.flag()?);
        told.flags.set_output_flag_present_flag(bits.flag()?);
        told.num_extra_slice_header_bits = bits.number(3)? as u8;
        told.flags.set_sign_data_hiding_enabled_flag(bits.flag()?);
        told.flags.set_cabac_init_present_flag(bits.flag()?);
        told.num_ref_idx_l0_default_active_minus1 = bits.small(14)?;
        told.num_ref_idx_l1_default_active_minus1 = bits.small(14)?;
        told.init_qp_minus26 = bits.tiny(-26..=25)?;
        told.flags.set_constrained_intra_pred_flag(bits.flag()?);
        told.flags.set_transform_skip_enabled_flag(bits.flag()?);
        let changes = bits.flag()?;
        told.flags.set_cu_qp_delta_enabled_flag(changes);
        if changes == 1 {
            told.diff_cu_qp_delta_depth = bits.small(3)?;
        }
        told.pps_cb_qp_offset = bits.tiny(-12..=12)?;
        told.pps_cr_qp_offset = bits.tiny(-12..=12)?;
        told.flags
            .set_pps_slice_chroma_qp_offsets_present_flag(bits.flag()?);
        told.flags.set_weighted_pred_flag(bits.flag()?);
        told.flags.set_weighted_bipred_flag(bits.flag()?);
        told.flags.set_transquant_bypass_enabled_flag(bits.flag()?);
        let has_tiles = bits.flag()?;
        told.flags.set_tiles_enabled_flag(has_tiles);
        told.flags
            .set_entropy_coding_sync_enabled_flag(bits.flag()?);
        told.flags.set_loop_filter_across_tiles_enabled_flag(1);
        if has_tiles == 1 {
            told.num_tile_columns_minus1 = bits.small(19)?;
            told.num_tile_rows_minus1 = bits.small(21)?;
            let is_even = bits.flag()?;
            told.flags.set_uniform_spacing_flag(is_even);
            if is_even == 0 {
                for column in 0..usize::from(told.num_tile_columns_minus1) {
                    told.column_width_minus1[column] = bits.upto(LONGEST)? as u16;
                }
                for row in 0..usize::from(told.num_tile_rows_minus1) {
                    told.row_height_minus1[row] = bits.upto(LONGEST)? as u16;
                }
            }
            told.flags
                .set_loop_filter_across_tiles_enabled_flag(bits.flag()?);
        }
        told.flags
            .set_pps_loop_filter_across_slices_enabled_flag(bits.flag()?);
        let has_filter = bits.flag()?;
        told.flags
            .set_deblocking_filter_control_present_flag(has_filter);
        if has_filter == 1 {
            told.flags
                .set_deblocking_filter_override_enabled_flag(bits.flag()?);
            let is_off = bits.flag()?;
            told.flags.set_pps_deblocking_filter_disabled_flag(is_off);
            if is_off == 0 {
                told.pps_beta_offset_div2 = bits.tiny(-6..=6)?;
                told.pps_tc_offset_div2 = bits.tiny(-6..=6)?;
            }
        }
        let has_lists = bits.flag()?;
        told.flags.set_pps_scaling_list_data_present_flag(has_lists);
        let lists = if has_lists == 1 {
            Some(read_lists(bits)?)
        } else {
            None
        };
        told.flags.set_lists_modification_present_flag(bits.flag()?);
        told.log2_parallel_merge_level_minus2 = bits.small(4)?;
        told.flags
            .set_slice_segment_header_extension_present_flag(bits.flag()?);
        // More than that only matters for other profiles.
        Some(Self { told, lists })
    }

    /// Everything about it in the words of the standard, for as long as this is there. The
    /// sequence says what is above both of them.
    pub(super) fn told(&self, sequence: &Sequence) -> std_video::StdVideoH265PictureParameterSet {
        let mut told = self.told;
        told.sps_video_parameter_set_id = sequence.told.sps_video_parameter_set_id;
        if let Some(lists) = &self.lists {
            told.pScalingLists = &raw const **lists;
        }
        told
    }
}

/// A picture that does not follow the last one, but goes further back.
#[derive(Debug, PartialEq, Eq)]
struct Far {
    /// The end of its number, and how many times that has begun anew since then, if that is said.
    order: u32,
    rounds: Option<u32>,
    is_used: bool,
}

/// What the first slice of a picture says about all of it.
struct Slice {
    kind: u8,
    layer: u8,
    parameters: u8,
    /// The end of its number.
    order: u32,
    steps: Steps,
    /// Whether the sequence knows these steps. Otherwise, they take so many bits, and others that
    /// they are described by have so many steps.
    is_known: bool,
    bits: u16,
    others: u8,
    far: Vec<Far>,
}

/// Bits that are needed to tell so many things apart.
const fn bits_for(count: u32) -> u32 {
    (count - 1).bit_width()
}

impl Slice {
    /// Whether nothing after it needs anything from before it.
    const fn is_entrance(&self) -> bool {
        matches!(self.kind, 16..=23)
    }

    const fn is_start(&self) -> bool {
        matches!(self.kind, 19 | 20)
    }

    /// Whether the next ones are counted from it. Pictures that not everybody gets are left out.
    const fn counts(&self) -> bool {
        let is_useful = self.kind > 14 || self.kind % 2 == 1;
        self.layer == 0 && is_useful && !matches!(self.kind, 6..=9)
    }

    fn read(unit: &[u8], reader: &Reader) -> Option<Self> {
        let [first, second, rest @ ..] = unit else {
            return None;
        };
        let data = content(rest, HEAD);
        let mut bits = Bits::new(&data);
        let mut slice = Self {
            kind: first >> 1 & 63,
            layer: (second & 7).checked_sub(1)?,
            parameters: 0,
            order: 0,
            steps: Steps::default(),
            is_known: false,
            bits: 0,
            others: 0,
            far: Vec::new(),
        };
        // Everything begins with the first one.
        if !bits.bit()? {
            return None;
        }
        if slice.is_entrance() {
            bits.bit()?;
        }
        slice.parameters = bits.small(63)?;
        let (sequence, parameters) = reader.about(slice.parameters)?;
        bits.skip(parameters.told.num_extra_slice_header_bits.into())?;
        bits.upto(2)?;
        if parameters.told.flags.output_flag_present_flag() == 1 {
            bits.bit()?;
        }
        if slice.is_start() {
            return Some(slice);
        }
        slice.order = bits.number(sequence.count_bits())?;
        slice.is_known = bits.bit()?;
        if slice.is_known {
            let count = sequence.steps.len() as u32;
            let number = bits.number(bits_for(count.max(1)))?;
            slice.steps = sequence.steps.get(number as usize)?.clone();
        } else {
            let begin = bits.place();
            let (steps, others) = Steps::read(&mut bits, &sequence.steps, true)?;
            slice.bits = (bits.place() - begin) as u16;
            (slice.steps, slice.others) = (steps, others as u8);
        }
        if sequence.told.flags.long_term_ref_pics_present_flag() == 1 {
            slice.far = Self::read_far(&mut bits, sequence)?;
        }
        Some(slice)
    }

    fn read_far(bits: &mut Bits<'_>, sequence: &Sequence) -> Option<Vec<Far>> {
        let known = u32::from(sequence.told.num_long_term_ref_pics_sps);
        let chosen = if known > 0 { bits.upto(known)? } else { 0 };
        let own = bits.upto(MOST as u32)?;
        let mut rounds = 0_u32;
        let far = (0..chosen + own).map(|number| {
            let (order, is_used) = if number < chosen {
                let place = bits.number(bits_for(known))? as usize;
                let order = *sequence.far.lt_ref_pic_poc_lsb_sps.get(place)?;
                let uses = sequence.far.used_by_curr_pic_lt_sps_flag;
                (order, uses >> place & 1 == 1)
            } else {
                (bits.number(sequence.count_bits())?, bits.bit()?)
            };
            let is_told = bits.bit()?;
            let more = if is_told { bits.upto(1 << 24)? } else { 0 };
            // They are counted from the one before, and anew in the second half.
            rounds = if number == 0 || number == chosen {
                more
            } else {
                rounds.checked_add(more)?
            };
            Some(Far {
                order,
                rounds: is_told.then_some(rounds),
                is_used,
            })
        });
        far.collect()
    }
}

/// A picture that stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    order: i32,
    is_far: bool,
}

impl Held {
    fn told(self) -> About {
        let mut told = blank::<std_video::StdVideoDecodeH265ReferenceInfo>();
        told.flags
            .set_used_for_long_term_reference(self.is_far.into());
        told.PicOrderCntVal = self.order;
        About::Hevc(told)
    }
}

/// Reads a stream picture by picture, and knows which ones the adapter still has.
#[derive(Default)]
pub(super) struct Reader {
    sequences: BTreeMap<u8, (Vec<u8>, Sequence)>,
    parameters: BTreeMap<u8, (Vec<u8>, Parameters)>,
    places: Vec<Option<Held>>,
    /// The number of the last picture that everybody has got.
    last: i32,
}

impl Reader {
    /// Whether a unit belongs to a picture, and to the only layer there is.
    pub(super) fn is_slice(unit: &[u8]) -> bool {
        matches!(unit, [first, second, _, ..]
            if matches!(first >> 1 & 63, 0..=9 | 16..=21) && first & 1 == 0 && second >> 3 == 0)
    }

    /// Learns from a header. Returns whether there was anything new in it.
    pub(super) fn learn(&mut self, unit: &[u8]) -> Result<bool, VideoError> {
        let [first, _, rest @ ..] = unit else {
            return Ok(false);
        };
        let kind = first >> 1 & 63;
        let data = content(rest, HEAD);
        let mut bits = Bits::new(&data);
        let strange = || VideoError::Broken("nobody understands the header".to_owned());
        match kind {
            33 => {
                let sequence = Sequence::read(&mut bits).ok_or_else(strange)?;
                let key = sequence.told.sps_seq_parameter_set_id;
                let known = self.sequences.get(&key);
                let is_new = known.is_none_or(|(known, _)| *known != data);
                if is_new {
                    self.sequences.insert(key, (data, sequence));
                }
                Ok(is_new)
            }
            34 => {
                let parameters = Parameters::read(&mut bits).ok_or_else(strange)?;
                let key = parameters.told.pps_pic_parameter_set_id;
                let known = self.parameters.get(&key);
                let is_new = known.is_none_or(|(known, _)| *known != data);
                if is_new {
                    self.parameters.insert(key, (data, parameters));
                }
                Ok(is_new)
            }
            _ => Ok(false),
        }
    }

    fn about(&self, parameters: u8) -> Option<(&Sequence, &Parameters)> {
        let (_, parameters) = self.parameters.get(&parameters)?;
        let sequence = self
            .sequences
            .get(&parameters.told.pps_seq_parameter_set_id);
        Some((&sequence?.1, parameters))
    }

    /// What the picture looks like that begins with this slice.
    pub(super) fn look(&self, unit: &[u8]) -> Option<Look> {
        let slice = Slice::read(unit, self)?;
        self.about(slice.parameters)?.0.look()
    }

    /// Tells everything that is known about sequences and parameters.
    pub(super) fn tell<T>(
        &self,
        run: impl FnOnce(&vk::VideoDecodeH265SessionParametersCreateInfoKHR<'_>) -> T,
    ) -> T {
        let sequences = self.sequences.values().map(|(_, sequence)| sequence);
        // Several of them can have the same header above them.
        let mut above = BTreeMap::new();
        for sequence in sequences.clone() {
            above.insert(sequence.told.sps_video_parameter_set_id, sequence);
        }
        let above: Vec<_> = above.into_values().map(Sequence::told_above).collect();
        let sequences: Vec<_> = sequences.map(Sequence::told).collect();
        let parameters = self.parameters.keys().filter_map(|key| self.about(*key));
        let parameters = parameters.map(|(sequence, parameters)| parameters.told(sequence));
        let parameters: Vec<_> = parameters.collect();
        let sets = vk::VideoDecodeH265SessionParametersAddInfoKHR::default()
            .std_vp_ss(&above)
            .std_sp_ss(&sequences)
            .std_pp_ss(&parameters);
        let info = vk::VideoDecodeH265SessionParametersCreateInfoKHR::default()
            .max_std_vps_count(above.len() as u32)
            .max_std_sps_count(sequences.len() as u32)
            .max_std_pps_count(parameters.len().max(1) as u32)
            .parameters_add_info(&sets);
        run(&info)
    }

    /// Begins anew with so many places.
    pub(super) fn begin(&mut self, places: usize) {
        self.places = vec![None; places];
    }

    /// Finds out what has to be done with the picture that consists of these slices.
    pub(super) fn plan(&mut self, slices: &[&[u8]]) -> Result<Plan, VideoError> {
        let strange = || VideoError::Broken("nobody understands a picture".to_owned());
        let first = slices.first().and_then(|unit| Slice::read(unit, self));
        let slice = first.ok_or_else(strange)?;
        let (sequence, _) = self.about(slice.parameters).ok_or_else(strange)?;
        let round = 1_i32 << sequence.count_bits();
        let above = (
            sequence.told.sps_video_parameter_set_id,
            sequence.told.sps_seq_parameter_set_id,
        );
        let is_empty = self.places.iter().all(Option::is_none);
        // Nothing from before counts after such a picture.
        let is_fresh = slice.is_entrance() && (slice.kind != 21 || is_empty);
        let order = if is_fresh {
            slice.order as i32
        } else {
            whole_order(slice.order as i32, self.last, round)
        };
        let choice = if is_fresh {
            Choice::new(self.places.len())
        } else {
            let missing = || VideoError::Broken("nothing is left to build on".to_owned());
            self.choose(&slice, order, round).ok_or_else(missing)?
        };
        let Choice { mut stays, lists } = choice;
        // There is always one place more than pictures that stay, unless somebody has miscounted.
        let used = |place: &usize| lists.iter().any(|list| list.contains(&(*place as u8)));
        let to = stays.iter().position(Option::is_none).or_else(|| {
            let places = (0..stays.len()).filter(|place| !used(place));
            places.min_by_key(|place| stays[*place].map(|held| held.order))
        });
        let to = to.ok_or_else(|| VideoError::Broken("there is no room left".to_owned()))?;
        stays[to] = None;

        let mut told = blank::<std_video::StdVideoDecodeH265PictureInfo>();
        told.flags.set_IrapPicFlag(slice.is_entrance().into());
        told.flags.set_IdrPicFlag(slice.is_start().into());
        // Every picture is one until a later one says that it is not needed.
        told.flags.set_IsReference(1);
        told.flags
            .set_short_term_ref_pic_set_sps_flag(slice.is_known.into());
        (
            told.sps_video_parameter_set_id,
            told.pps_seq_parameter_set_id,
        ) = above;
        told.pps_pic_parameter_set_id = slice.parameters;
        told.NumDeltaPocsOfRefRpsIdx = slice.others;
        told.NumBitsForSTRefPicSetInSlice = slice.bits;
        told.PicOrderCntVal = order;
        [
            told.RefPicSetStCurrBefore,
            told.RefPicSetStCurrAfter,
            told.RefPicSetLtCurr,
        ] = lists;

        let held = stays.iter().enumerate();
        let held = held.filter_map(|(place, held)| Some((place, (*held)?.told(), used(&place))));
        let held = held.collect();
        let new = Held {
            order,
            is_far: false,
        };
        stays[to] = Some(new);
        self.places = stays;
        if slice.counts() {
            self.last = order;
        }
        Ok(Plan {
            detail: Detail::Hevc(told),
            held,
            to,
            about: new.told(),
        })
    }

    /// Finds the pictures that stay for this one or later ones, and those that it builds on.
    fn choose(&self, slice: &Slice, order: i32, round: i32) -> Option<Choice> {
        let mut choice = Choice::new(self.places.len());
        let find = |is_it: &dyn Fn(i32) -> bool| {
            let mut places = self.places.iter();
            places.position(|held| held.is_some_and(|held| is_it(held.order)))
        };
        // If one of them is not there, the next best one is better than nothing.
        let nearest = |wanted: i32| {
            let held = self.places.iter().enumerate();
            let held = held.filter_map(|(place, held)| Some((place, (*held)?.order)));
            held.min_by_key(|(_, order)| order.abs_diff(wanted))
                .map(|(place, _)| place)
        };
        let both = [(0, &slice.steps.before), (1, &slice.steps.after)];
        for (list, steps) in both {
            for (step, is_used) in steps {
                let wanted = order.checked_add(*step)?;
                let place = find(&|order| order == wanted);
                choice.take(self, list, place, nearest(wanted), *is_used, false)?;
            }
        }
        for far in &slice.far {
            let end = far.order as i32;
            let wanted = far.rounds.map(|rounds| {
                let back = i64::from(rounds) * i64::from(round);
                i64::from(order - order.rem_euclid(round) + end) - back
            });
            let place = match wanted {
                Some(wanted) => find(&|order| i64::from(order) == wanted),
                None => find(&|order| order.rem_euclid(round) == end),
            };
            let near = i32::try_from(wanted.unwrap_or_else(|| end.into())).ok()?;
            choice.take(self, 2, place, nearest(near), far.is_used, true)?;
        }
        Some(choice)
    }
}

/// Pictures that stay, by their places, and three lists of those that the next one builds on.
struct Choice {
    stays: Vec<Option<Held>>,
    lists: [[u8; SHOWN]; 3],
}

impl Choice {
    fn new(places: usize) -> Self {
        Self {
            stays: vec![None; places],
            lists: [[NOTHING; SHOWN]; 3],
        }
    }

    /// Keeps a picture, if it is there, and puts it onto a list, if it is used.
    fn take(
        &mut self,
        reader: &Reader,
        list: usize,
        place: Option<usize>,
        nearest: Option<usize>,
        is_used: bool,
        is_far: bool,
    ) -> Option<()> {
        let place = if is_used { place.or(nearest) } else { place };
        let Some(place) = place else {
            // Nobody needs it now, and perhaps nobody ever does.
            return (!is_used).then_some(());
        };
        let held = reader.places[place]?;
        self.stays[place].get_or_insert(Held { is_far, ..held });
        if is_used {
            let free = self.lists[list].iter_mut().find(|entry| **entry == NOTHING);
            *free? = place as u8;
        }
        Some(())
    }
}

/// The whole number of a picture, of which only the end is sent. It is as close as possible to
/// the last one.
fn whole_order(end: i32, last: i32, round: i32) -> i32 {
    let last_end = last.rem_euclid(round);
    let rounds = last - last_end;
    let rounds = if end < last_end && last_end - end >= round / 2 {
        rounds.saturating_add(round)
    } else if end > last_end && end - last_end > round / 2 {
        rounds.saturating_sub(round)
    } else {
        rounds
    };
    rounds.saturating_add(end)
}

#[cfg(test)]
mod tests {
    use super::super::bits::Pen;
    use super::super::trial;
    use super::*;
    use crate::units::units;

    /// The whole numbers of all pictures that stay, and whether they are far away and used.
    fn held(plan: &Plan) -> Vec<(i32, bool, bool)> {
        let held = plan.held.iter().map(|(_, about, is_used)| match about {
            About::Hevc(about) => {
                let is_far = about.flags.used_for_long_term_reference() == 1;
                (about.PicOrderCntVal, is_far, *is_used)
            }
            About::Avc(_) => panic!("that is another format"),
        });
        let mut held: Vec<_> = held.collect();
        held.sort_unstable();
        held
    }

    fn detail(plan: &Plan) -> std_video::StdVideoDecodeH265PictureInfo {
        match plan.detail {
            Detail::Hevc(detail) => detail,
            Detail::Avc(_) => panic!("that is another format"),
        }
    }

    /// Headers for pictures of 64 x 48 pixels, of which four stay. Their numbers begin anew
    /// after 16, and the sequence knows two ways to go on: from the last one, or from the last
    /// two.
    fn reader() -> Reader {
        let sequence = Pen::default()
            .number(4, 0)
            .number(3, 0)
            .flags([1])
            // The main profile, 3.1.
            .number(8, 1)
            .number(32, 0x6000_0000)
            .number(32, 0)
            .number(16, 0)
            .number(8, 93)
            .any([0, 1, 64, 48])
            // Two columns and four rows are cut off.
            .flags([1])
            .any([0, 1, 0, 2])
            .any([0, 0, 0])
            .flags([1])
            .any([3, 0, 0])
            // Blocks from 8 to 16 pixels, and parts from 4 to 16.
            .any([0, 1, 0, 2, 0, 0])
            .flags([0, 0, 0, 0])
            .any([2])
            // The last one.
            .any([1, 0, 0])
            .flags([1])
            // The same moved by one, together with that one itself.
            .flags([1, 1])
            .any([0])
            .flags([1, 1])
            // Others that are far away can be told, but none of them is known.
            .flags([1])
            .any([0])
            .flags([0, 0, 0]);
        let parameters = Pen::default()
            .any([0, 0])
            .flags([0, 0])
            .number(3, 0)
            .flags([0, 0])
            .any([0, 0, 0])
            .flags([0, 0, 0])
            .any([0, 0])
            .flags([0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
            .any([0])
            .flags([0, 0]);
        let mut reader = Reader::default();
        assert!(reader.learn(&sequence.unit(&[66, 1])).unwrap());
        assert!(reader.learn(&parameters.unit(&[68, 1])).unwrap());
        assert!(!reader.learn(&[64, 1, 7]).unwrap(), "nobody needs that");
        reader.begin(5);
        reader
    }

    fn start() -> Vec<u8> {
        Pen::default()
            .flags([1, 0])
            .any([0, 2])
            .flags([1, 1])
            .unit(&[19 << 1, 1])
    }

    /// The slice of a picture that others build on. `steps` say what stays.
    fn slice(number: u32, steps: impl FnOnce(Pen) -> Pen) -> Vec<u8> {
        let pen = Pen::default().flags([1]).any([0, 1]).number(4, number % 16);
        steps(pen).flags([1, 1]).unit(&[1 << 1, 1])
    }

    /// One of the ways that the sequence knows, and nothing far away.
    fn known(way: u32) -> impl FnOnce(Pen) -> Pen {
        move |pen| pen.flags([1]).number(1, way).any([0])
    }

    #[test]
    fn sizes_come_from_the_headers() {
        let reader = reader();
        let look = reader.look(&start()).unwrap();
        assert_eq!(
            (look.coded, look.size),
            (Size::new(64, 48), Size::new(62, 44))
        );
        assert_eq!((look.corner, look.places), ((0, 0), 5));
        assert_eq!(Reader::default().look(&start()), None);
        assert!(Reader::is_slice(&start()) && !Reader::is_slice(&[66, 1, 1]));
        // Another layer is something else.
        assert!(!Reader::is_slice(&[2, 9, 1]) && !Reader::is_slice(&[3, 1, 1]));
    }

    #[test]
    fn pictures_stay_as_long_as_somebody_says_so() {
        let mut reader = reader();
        let mut plan = |unit: &[u8]| reader.plan(&[unit]);
        // Nobody can begin in the middle.
        assert!(plan(&slice(1, known(0))).is_err());
        let first = plan(&start()).unwrap();
        assert_eq!((held(&first), first.to), (vec![], 0));
        assert_eq!(
            held(&plan(&slice(1, known(0))).unwrap()),
            [(0, false, true)]
        );
        for number in 2..40 {
            // Their numbers go on although only the end of them is sent.
            let plan = plan(&slice(number, known(1))).unwrap();
            let number = number as i32;
            assert_eq!(
                held(&plan),
                [(number - 2, false, true), (number - 1, false, true)]
            );
            let detail = detail(&plan);
            assert_eq!(detail.PicOrderCntVal, number);
            let used = detail.RefPicSetStCurrBefore.iter();
            assert_eq!(used.filter(|place| **place != NOTHING).count(), 2);
            assert_eq!(detail.flags.short_term_ref_pic_set_sps_flag(), 1);
            assert_eq!(detail.NumBitsForSTRefPicSetInSlice, 0);
        }
    }

    #[test]
    fn slices_can_say_what_stays() {
        let mut reader = reader();
        let mut plan = |unit: &[u8]| reader.plan(&[unit]).unwrap();
        plan(&start());
        plan(&slice(1, known(0)));
        // Without looking at the others: two before it, of which only the older one is used.
        let own = |pen: Pen| {
            pen.flags([0, 0])
                .any([2, 0, 0])
                .flags([0])
                .any([0])
                .flags([1])
        };
        let third = plan(&slice(2, |pen| own(pen).any([0])));
        assert_eq!(held(&third), [(0, false, true), (1, false, false)]);
        let about = detail(&third);
        assert_eq!(
            (
                about.NumBitsForSTRefPicSetInSlice,
                about.NumDeltaPocsOfRefRpsIdx
            ),
            (9, 0)
        );
        // By what is different from the first way: the same, moved back by two. The picture
        // itself is not needed.
        let moved = |pen: Pen| {
            let pen = pen.flags([0, 1]).any([1]).flags([1]).any([1]);
            pen.flags([1, 0, 0])
        };
        let fourth = plan(&slice(3, |pen| moved(pen).any([0])));
        assert_eq!(held(&fourth), [(0, false, true)]);
        let about = detail(&fourth);
        assert_eq!(
            (
                about.NumBitsForSTRefPicSetInSlice,
                about.NumDeltaPocsOfRefRpsIdx
            ),
            (11, 1)
        );
    }

    #[test]
    fn pictures_can_be_kept_for_long() {
        let mut reader = reader();
        let mut plan = |unit: &[u8]| reader.plan(&[unit]).unwrap();
        plan(&start());
        for number in 1..20 {
            // The first one is kept, but not used until the last picture. After 16, it takes
            // more than the end of its number.
            let is_used = u32::from(number == 19);
            let rounds = number / 16;
            let far = move |pen: Pen| {
                let pen = pen.flags([1]).number(1, 0).any([1]).number(4, 0);
                let pen = pen.flags([is_used, 1]);
                pen.any([rounds])
            };
            let steps = |pen: Pen| {
                if number == 1 {
                    pen.flags([1]).number(1, 0).any([0])
                } else {
                    far(pen)
                }
            };
            let plan = plan(&slice(number, steps));
            let number = number as i32;
            if number > 1 {
                let first = (0, true, is_used == 1);
                assert_eq!(held(&plan), [first, (number - 1, false, true)]);
                let used = detail(&plan).RefPicSetLtCurr[0];
                assert_eq!(used != NOTHING, is_used == 1);
            }
        }
    }

    #[test]
    fn numbers_go_on_in_both_directions() {
        for (end, last, whole) in [(1, 0, 1), (15, 0, -1), (0, 15, 16), (8, 0, 8), (9, 0, -7)] {
            assert_eq!(whole_order(end, last, 16), whole, "{end} after {last}");
        }
        assert_eq!(whole_order(3, 4 * 16 + 14, 16), 5 * 16 + 3);
    }

    #[test]
    fn the_known_pictures_build_on_each_other() {
        let mut reader = Reader::default();
        let mut plans: Vec<Vec<i32>> = Vec::new();
        for shot in trial::shots(trial::HEVC) {
            let units = units(shot);
            for unit in &units {
                reader.learn(unit).unwrap();
            }
            let slices: Vec<_> = units
                .into_iter()
                .filter(|unit| Reader::is_slice(unit))
                .collect();
            let look = reader.look(slices[0]).unwrap();
            assert_eq!(look.size, Size::new(256, 160));
            if plans.is_empty() {
                reader.begin(look.places);
            }
            let used = held(&reader.plan(&slices).unwrap()).into_iter();
            let used = used.filter(|(.., is_used)| *is_used);
            plans.push(used.map(|(order, ..)| order).collect());
        }
        assert_eq!(plans, [vec![], vec![0], vec![0], vec![2]]);
    }

    /// Whoever sends something may have made it up.
    #[test]
    fn nothing_can_confuse_it() {
        let mut dice = 1_u32;
        let mut roll = |most: usize| {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 8) as usize % most
        };
        let shots: Vec<_> = trial::shots(trial::HEVC).collect();
        let mut understood = 0;
        for _ in 0..3000 {
            let mut reader = Reader::default();
            for shot in &shots {
                let mut shot = shot.to_vec();
                for _ in 0..roll(4) {
                    let place = roll(shot.len().min(120));
                    shot[place] ^= 1 << roll(8);
                }
                let units = units(&shot);
                for unit in &units {
                    let _ = reader.learn(unit);
                }
                let slices = units.into_iter().filter(|unit| Reader::is_slice(unit));
                let slices: Vec<_> = slices.collect();
                let Some(look) = slices.first().and_then(|slice| reader.look(slice)) else {
                    continue;
                };
                if reader.places.is_empty() {
                    reader.begin(look.places.min(5));
                }
                reader.tell(|_| ());
                if let Ok(plan) = reader.plan(&slices) {
                    understood += 1;
                    let places = plan.held.iter().map(|(place, ..)| *place);
                    assert!(plan.to < 5 && places.into_iter().all(|place| place != plan.to));
                }
            }
        }
        assert!(understood > 1000, "{understood}");
    }
}
