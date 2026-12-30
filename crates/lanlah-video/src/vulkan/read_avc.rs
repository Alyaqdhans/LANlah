//! Understands the headers of H.264: what pictures look like, and which ones they build on.
//!
//! Pictures are only ever taken as a whole. Nobody shares a screen in alternating rows.

use std::collections::BTreeMap;

use ash::vk;
use ash::vk::native as std_video;

use super::bits::{Bits, content};
use super::hevc::blank;
use super::play::{About, Detail, Look, Plan};
use crate::codec::VideoError;
use crate::picture::Size;

/// Bytes of a unit that can belong to its header.
const HEAD: usize = 4096;
/// The longest side of a picture, in blocks of 16 pixels.
const LONGEST: u32 = 1024;
/// Pictures that a picture can build on.
const MOST: u8 = 16;
/// Nothing in the order of pictures is farther away than that.
const FAR: i32 = 1 << 20;

type Lists = std_video::StdVideoH264ScalingLists;

/// What all pictures of a show have in common.
pub(super) struct Sequence {
    told: std_video::StdVideoH264SequenceParameterSet,
    /// How the numbers of pictures go on, if that is told in advance.
    offsets: Vec<i32>,
    lists: Option<Box<Lists>>,
}

impl Sequence {
    pub(super) fn read(bits: &mut Bits<'_>) -> Option<Self> {
        let mut told = blank::<std_video::StdVideoH264SequenceParameterSet>();
        told.profile_idc = bits.number(8)?;
        told.flags.set_constraint_set0_flag(bits.flag()?);
        told.flags.set_constraint_set1_flag(bits.flag()?);
        told.flags.set_constraint_set2_flag(bits.flag()?);
        told.flags.set_constraint_set3_flag(bits.flag()?);
        told.flags.set_constraint_set4_flag(bits.flag()?);
        told.flags.set_constraint_set5_flag(bits.flag()?);
        bits.skip(2)?;
        let level = bits.number(8)?;
        // From 1.0 to 6.2, each of them multiplied by 10.
        let levels = [
            10, 11, 12, 13, 20, 21, 22, 30, 31, 32, 40, 41, 42, 50, 51, 52, 60, 61, 62,
        ];
        let place = levels.iter().position(|known| *known >= level);
        told.level_idc = place.unwrap_or(levels.len() - 1) as _;
        told.seq_parameter_set_id = bits.small(31)?;
        told.chroma_format_idc =
            std_video::StdVideoH264ChromaFormatIdc_STD_VIDEO_H264_CHROMA_FORMAT_IDC_420;
        let mut lists = None;
        match told.profile_idc {
            66 | 77 => {}
            100 => {
                // Only colours for every second pixel, and 8 bits, which is all that anybody
                // sends.
                if bits.upto(3)? != 1 {
                    return None;
                }
                bits.upto(0)?;
                bits.upto(0)?;
                told.flags
                    .set_qpprime_y_zero_transform_bypass_flag(bits.flag()?);
                let has_lists = bits.flag()?;
                told.flags.set_seq_scaling_matrix_present_flag(has_lists);
                if has_lists == 1 {
                    lists = Some(read_lists(bits, 8)?);
                }
            }
            _ => return None,
        }
        told.log2_max_frame_num_minus4 = bits.small(12)?;
        told.pic_order_cnt_type = bits.upto(2)?;
        let mut offsets = Vec::new();
        match told.pic_order_cnt_type {
            0 => told.log2_max_pic_order_cnt_lsb_minus4 = bits.small(12)?,
            1 => {
                told.flags
                    .set_delta_pic_order_always_zero_flag(bits.flag()?);
                told.offset_for_non_ref_pic = bits.within(-FAR..=FAR)?;
                told.offset_for_top_to_bottom_field = bits.within(-FAR..=FAR)?;
                let count = bits.small(255)?;
                told.num_ref_frames_in_pic_order_cnt_cycle = count;
                offsets = (0..count)
                    .map(|_| bits.within(-FAR..=FAR))
                    .collect::<Option<_>>()?;
            }
            _ => {}
        }
        told.max_num_ref_frames = bits.small(MOST)?;
        told.flags
            .set_gaps_in_frame_num_value_allowed_flag(bits.flag()?);
        told.pic_width_in_mbs_minus1 = bits.upto(LONGEST - 1)?;
        told.pic_height_in_map_units_minus1 = bits.upto(LONGEST - 1)?;
        // Whole pictures only.
        if !bits.bit()? {
            return None;
        }
        told.flags.set_frame_mbs_only_flag(1);
        told.flags.set_direct_8x8_inference_flag(bits.flag()?);
        let has_window = bits.flag()?;
        told.flags.set_frame_cropping_flag(has_window);
        if has_window == 1 {
            let most = LONGEST * 8;
            told.frame_crop_left_offset = bits.upto(most)?;
            told.frame_crop_right_offset = bits.upto(most)?;
            told.frame_crop_top_offset = bits.upto(most)?;
            told.frame_crop_bottom_offset = bits.upto(most)?;
        }
        // What comes now says how the picture should be shown, and that is known already.
        Some(Self {
            told,
            offsets,
            lists,
        })
    }

    /// Everything about it in the words of the standard, for as long as this is there.
    fn told(&self) -> std_video::StdVideoH264SequenceParameterSet {
        let mut told = self.told;
        if !self.offsets.is_empty() {
            told.pOffsetForRefFrame = self.offsets.as_ptr();
        }
        if let Some(lists) = &self.lists {
            told.pScalingLists = &raw const **lists;
        }
        told
    }

    fn look(&self) -> Option<Look> {
        let told = &self.told;
        let coded = Size::new(
            16 * (told.pic_width_in_mbs_minus1 + 1),
            16 * (told.pic_height_in_map_units_minus1 + 1),
        );
        let window = [
            told.frame_crop_left_offset,
            told.frame_crop_right_offset,
            told.frame_crop_top_offset,
            told.frame_crop_bottom_offset,
        ];
        Look::new(coded, window.map(|side| 2 * side), self.most() + 1)
    }

    /// Pictures that stay at once.
    fn most(&self) -> usize {
        self.told.max_num_ref_frames.max(1).into()
    }

    const fn number_bits(&self) -> u32 {
        self.told.log2_max_frame_num_minus4 as u32 + 4
    }

    const fn order_bits(&self) -> u32 {
        self.told.log2_max_pic_order_cnt_lsb_minus4 as u32 + 4
    }
}

/// How coarse every part of a block is, as far as somebody wants it to be different.
fn read_lists(bits: &mut Bits<'_>, count: usize) -> Option<Box<Lists>> {
    let mut lists = Box::new(blank::<Lists>());
    for number in 0..count {
        if !bits.bit()? {
            continue;
        }
        lists.scaling_list_present_mask |= 1 << number;
        let (small, large) = (number, number.wrapping_sub(6));
        let entries: &mut [u8] = if number < 6 {
            &mut lists.ScalingList4x4[small]
        } else {
            &mut lists.ScalingList8x8[large]
        };
        let (mut last, mut next) = (8_i32, 8_i32);
        let mut is_usual = false;
        for (place, entry) in entries.iter_mut().enumerate() {
            if next != 0 {
                next = (last + bits.within(-128..=127)? + 256) % 256;
                is_usual |= place == 0 && next == 0;
            }
            if next != 0 {
                last = next;
            }
            *entry = last as u8;
        }
        if is_usual {
            lists.use_default_scaling_matrix_mask |= 1 << number;
        }
    }
    Some(lists)
}

/// What some pictures have in common.
pub(super) struct Parameters {
    told: std_video::StdVideoH264PictureParameterSet,
    lists: Option<Box<Lists>>,
}

impl Parameters {
    pub(super) fn read(bits: &mut Bits<'_>) -> Option<Self> {
        let mut told = blank::<std_video::StdVideoH264PictureParameterSet>();
        told.pic_parameter_set_id = bits.small(255)?;
        told.seq_parameter_set_id = bits.small(31)?;
        told.flags.set_entropy_coding_mode_flag(bits.flag()?);
        told.flags
            .set_bottom_field_pic_order_in_frame_present_flag(bits.flag()?);
        // Groups of slices are for lines that nobody has any more.
        bits.upto(0)?;
        told.num_ref_idx_l0_default_active_minus1 = bits.small(31)?;
        told.num_ref_idx_l1_default_active_minus1 = bits.small(31)?;
        told.flags.set_weighted_pred_flag(bits.flag()?);
        told.weighted_bipred_idc = bits.number(2).filter(|kind| *kind < 3)?;
        told.pic_init_qp_minus26 = bits.tiny(-26..=25)?;
        told.pic_init_qs_minus26 = bits.tiny(-26..=25)?;
        told.chroma_qp_index_offset = bits.tiny(-12..=12)?;
        told.flags
            .set_deblocking_filter_control_present_flag(bits.flag()?);
        told.flags.set_constrained_intra_pred_flag(bits.flag()?);
        told.flags.set_redundant_pic_cnt_present_flag(bits.flag()?);
        told.second_chroma_qp_index_offset = told.chroma_qp_index_offset;
        let mut lists = None;
        if bits.has_more() {
            let has_large = bits.flag()?;
            told.flags.set_transform_8x8_mode_flag(has_large);
            let has_lists = bits.flag()?;
            told.flags.set_pic_scaling_matrix_present_flag(has_lists);
            if has_lists == 1 {
                lists = Some(read_lists(bits, 6 + 2 * has_large as usize)?);
            }
            told.second_chroma_qp_index_offset = bits.tiny(-12..=12)?;
        }
        Some(Self { told, lists })
    }

    /// Everything about it in the words of the standard, for as long as this is there.
    fn told(&self) -> std_video::StdVideoH264PictureParameterSet {
        let mut told = self.told;
        if let Some(lists) = &self.lists {
            told.pScalingLists = &raw const **lists;
        }
        told
    }
}

/// What happens to pictures that others build on, as soon as this one is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    /// The one that came so many pictures before this one goes.
    Forget(u32),
    /// The one that was put aside there goes.
    ForgetFar(u32),
    /// The one that came so many pictures before this one is put aside there.
    PutAside(u32, u32),
    /// Only so many can be put aside.
    Limit(u32),
    /// Everything goes.
    ForgetAll,
    /// This one is put aside there.
    PutAsideThis(u32),
}

/// What the first slice of a picture says about all of it.
#[derive(Debug, Default)]
struct Slice {
    is_start: bool,
    /// Whether others build on it.
    is_useful: bool,
    parameters: u8,
    number: u32,
    start: u32,
    /// The end of its place in the order, or how that is different from what one would expect.
    order: u32,
    below: i32,
    shifts: [i32; 2],
    /// Without any marks, the oldest one goes as soon as there are too many.
    marks: Option<Vec<Mark>>,
    /// Whether a picture that builds on nothing is put aside.
    is_far: bool,
}

impl Slice {
    fn read(unit: &[u8], reader: &Reader) -> Option<Self> {
        let (first, rest) = unit.split_first()?;
        let data = content(rest, HEAD);
        let mut bits = Bits::new(&data);
        let mut slice = Self {
            is_start: first & 31 == 5,
            is_useful: first >> 5 & 3 != 0,
            ..Self::default()
        };
        // Everything begins with the first one.
        bits.upto(0)?;
        let kind = bits.upto(9)? % 5;
        slice.parameters = bits.small(255)?;
        let (sequence, parameters) = reader.about(slice.parameters)?;
        slice.number = bits.number(sequence.number_bits())?;
        if slice.is_start {
            slice.start = bits.upto(0xffff)?;
        }
        let flags = &parameters.told.flags;
        let has_below = flags.bottom_field_pic_order_in_frame_present_flag() == 1;
        match sequence.told.pic_order_cnt_type {
            0 => {
                slice.order = bits.number(sequence.order_bits())?;
                if has_below {
                    slice.below = bits.within(-FAR..=FAR)?;
                }
            }
            1 if sequence.told.flags.delta_pic_order_always_zero_flag() == 0 => {
                slice.shifts[0] = bits.within(-FAR..=FAR)?;
                if has_below {
                    slice.shifts[1] = bits.within(-FAR..=FAR)?;
                }
            }
            _ => {}
        }
        if flags.redundant_pic_cnt_present_flag() == 1 {
            bits.upto(127)?;
        }
        if slice.is_useful {
            skip_lists(&mut bits, kind, parameters)?;
            slice.read_marks(&mut bits)?;
        }
        Some(slice)
    }

    fn read_marks(&mut self, bits: &mut Bits<'_>) -> Option<()> {
        if self.is_start {
            bits.bit()?;
            self.is_far = bits.bit()?;
            return Some(());
        }
        if !bits.bit()? {
            return Some(());
        }
        let mut marks = Vec::new();
        // More than that would do the same twice.
        while marks.len() < 66 {
            let most = 0xffff;
            marks.push(match bits.upto(6)? {
                0 => {
                    self.marks = Some(marks);
                    return Some(());
                }
                1 => Mark::Forget(bits.upto(most)? + 1),
                2 => Mark::ForgetFar(bits.upto(most)?),
                3 => Mark::PutAside(bits.upto(most)? + 1, bits.upto(most)?),
                4 => Mark::Limit(bits.upto(most)?),
                5 => Mark::ForgetAll,
                _ => Mark::PutAsideThis(bits.upto(most)?),
            });
        }
        None
    }
}

/// Passes by everything about the order in which a slice builds on other pictures.
fn skip_lists(bits: &mut Bits<'_>, kind: u32, parameters: &Parameters) -> Option<()> {
    let told = &parameters.told;
    let (is_one_way, is_both_ways) = (matches!(kind, 0 | 3), kind == 1);
    if is_both_ways {
        bits.bit()?;
    }
    let mut counts = [
        u32::from(told.num_ref_idx_l0_default_active_minus1),
        u32::from(told.num_ref_idx_l1_default_active_minus1),
    ];
    let ways = usize::from(is_one_way) + 2 * usize::from(is_both_ways);
    if ways > 0 && bits.bit()? {
        for count in &mut counts[..ways] {
            *count = bits.upto(31)?;
        }
    }
    for _ in 0..ways {
        if !bits.bit()? {
            continue;
        }
        // Nobody changes more places than there are.
        let mut left = 0..66;
        while bits.upto(3)? != 3 {
            bits.upto(u32::MAX)?;
            left.next()?;
        }
    }
    let is_weighted = (told.flags.weighted_pred_flag() == 1 && is_one_way)
        || (told.weighted_bipred_idc == 1 && is_both_ways);
    if is_weighted {
        bits.upto(7)?;
        bits.upto(7)?;
        for count in &counts[..ways] {
            for _ in 0..=*count {
                for values in [2, 4] {
                    if bits.bit()? {
                        for _ in 0..values {
                            bits.within(-128..=127)?;
                        }
                    }
                }
            }
        }
    }
    Some(())
}

/// A picture that others can build on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    number: u32,
    /// Where it was put aside, if it was.
    aside: Option<u32>,
    orders: [i32; 2],
    /// Whether it never came. Others are counted as if it had.
    is_missing: bool,
}

impl Held {
    fn told(self) -> About {
        let mut told = blank::<std_video::StdVideoDecodeH264ReferenceInfo>();
        told.flags
            .set_used_for_long_term_reference(self.aside.is_some().into());
        told.flags.set_is_non_existing(self.is_missing.into());
        told.FrameNum = self.aside.unwrap_or(self.number) as u16;
        told.PicOrderCnt = self.orders;
        About::Avc(told)
    }
}

/// What the order of the next picture is counted from.
#[derive(Clone, Copy, Debug, Default)]
struct Count {
    /// The last picture that others build on: rounds and the end of its place.
    rounds: i32,
    end: i32,
    /// The number of the last picture, and what was added to it.
    number: u32,
    offset: i32,
}

/// Reads a stream picture by picture, and knows which ones the adapter still has.
#[derive(Default)]
pub(super) struct Reader {
    sequences: BTreeMap<u8, (Vec<u8>, Sequence)>,
    parameters: BTreeMap<u8, (Vec<u8>, Parameters)>,
    places: Vec<Option<Held>>,
    /// The number of the last picture that others build on.
    last: u32,
    count: Count,
}

impl Reader {
    /// Whether a unit belongs to a picture.
    pub(super) fn is_slice(unit: &[u8]) -> bool {
        matches!(unit, [first, _, ..] if matches!(first & 31, 1 | 5))
    }

    /// Learns from a header. Returns whether there was anything new in it.
    pub(super) fn learn(&mut self, unit: &[u8]) -> Result<bool, VideoError> {
        let Some((first, rest)) = unit.split_first() else {
            return Ok(false);
        };
        let data = content(rest, HEAD);
        let mut bits = Bits::new(&data);
        let strange = || VideoError::Broken("nobody understands the header".to_owned());
        match first & 31 {
            7 => {
                let sequence = Sequence::read(&mut bits).ok_or_else(strange)?;
                let key = sequence.told.seq_parameter_set_id;
                let known = self.sequences.get(&key);
                let is_new = known.is_none_or(|(known, _)| *known != data);
                if is_new {
                    self.sequences.insert(key, (data, sequence));
                }
                Ok(is_new)
            }
            8 => {
                let parameters = Parameters::read(&mut bits).ok_or_else(strange)?;
                let key = parameters.told.pic_parameter_set_id;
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
        let sequence = self.sequences.get(&parameters.told.seq_parameter_set_id);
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
        run: impl FnOnce(&vk::VideoDecodeH264SessionParametersCreateInfoKHR<'_>) -> T,
    ) -> T {
        let sequences = self.sequences.values();
        let sequences: Vec<_> = sequences.map(|(_, sequence)| sequence.told()).collect();
        let parameters = self.parameters.keys().filter_map(|key| self.about(*key));
        let parameters: Vec<_> = parameters.map(|(_, one)| one.told()).collect();
        let sets = vk::VideoDecodeH264SessionParametersAddInfoKHR::default()
            .std_sp_ss(&sequences)
            .std_pp_ss(&parameters);
        let info = vk::VideoDecodeH264SessionParametersCreateInfoKHR::default()
            .max_std_sps_count(sequences.len() as u32)
            .max_std_pps_count(parameters.len().max(1) as u32)
            .parameters_add_info(&sets);
        run(&info)
    }

    /// Begins anew with so many places.
    pub(super) fn begin(&mut self, places: usize) {
        self.places = vec![None; places];
        (self.last, self.count) = (0, Count::default());
    }

    /// Finds out what has to be done with the picture that consists of these slices.
    pub(super) fn plan(&mut self, slices: &[&[u8]]) -> Result<Plan, VideoError> {
        let strange = || VideoError::Broken("nobody understands a picture".to_owned());
        let first = slices.first().and_then(|unit| Slice::read(unit, self));
        let slice = first.ok_or_else(strange)?;
        let (sequence, _) = self.about(slice.parameters).ok_or_else(strange)?;
        let sequence_id = sequence.told.seq_parameter_set_id;
        let round = 1 << sequence.number_bits();
        // Otherwise, whoever has made this does not know about missing pictures either.
        let tells_missing = sequence.told.flags.gaps_in_frame_num_value_allowed_flag() == 1;
        // Whoever has said less than that does not get more either.
        let most = sequence.most().min(self.places.len().saturating_sub(1));
        let (orders, count) = order(&slice, sequence, self.count);
        let is_alone = slices.iter().all(|unit| is_alone(unit));
        if slice.is_start {
            self.places.fill(None);
        } else {
            self.close_gap(slice.number, round, most);
        }
        let mut held = self.places.iter().flatten();
        if !is_alone && held.all(|held| held.is_missing) {
            let nothing = "nothing is left to build on".to_owned();
            return Err(VideoError::Broken(nothing));
        }

        let mut told = blank::<std_video::StdVideoDecodeH264PictureInfo>();
        told.flags.set_is_intra(is_alone.into());
        told.flags.set_IdrPicFlag(slice.is_start.into());
        told.flags.set_is_reference(slice.is_useful.into());
        told.seq_parameter_set_id = sequence_id;
        told.pic_parameter_set_id = slice.parameters;
        told.frame_num = slice.number as u16;
        told.idr_pic_id = slice.start as u16;
        told.PicOrderCnt = orders;

        // Nobody knows which of them it really builds on, so it could be all of them.
        let held = self.places.iter().enumerate();
        let held = held.filter_map(|(place, held)| Some((place, (*held)?)));
        let held = held.filter(|(_, held)| tells_missing || !held.is_missing);
        let held = held.map(|(place, held)| (place, held.told(), !is_alone));
        let held = held.collect();
        // There is always one place more than pictures that stay.
        let to = self.places.iter().position(Option::is_none);
        let to = to.ok_or_else(|| VideoError::Broken("there is no room left".to_owned()))?;
        let new = Held {
            number: slice.number,
            aside: None,
            orders,
            is_missing: false,
        };
        self.count = count;
        if slice.is_useful {
            let kept = self.mark(&slice, new, round, most);
            self.last = kept.number;
            self.places[to] = Some(kept);
        }
        Ok(Plan {
            detail: Detail::Avc(told),
            held,
            to,
            about: new.told(),
        })
    }

    /// Pictures that never came push others out as well.
    fn close_gap(&mut self, number: u32, round: u32, most: usize) {
        // More of them would only push out each other.
        let missing = distance(self.last, number, round).min(most as u32 + 1);
        for back in (1..missing).rev() {
            let number = (number + round - back) % round;
            self.make_room(number, round, most);
            if let Some(place) = self.places.iter_mut().find(|place| place.is_none()) {
                *place = Some(Held {
                    number,
                    aside: None,
                    orders: [0; 2],
                    is_missing: true,
                });
            }
        }
    }

    /// If there are too many pictures, the one goes that came longest ago and was not put aside.
    fn make_room(&mut self, number: u32, round: u32, most: usize) {
        while self.places.iter().flatten().count() >= most.max(1) {
            let held = self.places.iter().enumerate();
            let held = held.filter_map(|(place, held)| Some((place, held.as_ref()?)));
            let age = |held: &Held| (held.aside.is_none(), distance(held.number, number, round));
            if let Some((place, _)) = held.max_by_key(|(_, held)| age(held)) {
                self.places[place] = None;
            }
        }
    }

    /// Lets go of pictures that nobody needs any more after this one. Returns how it is kept
    /// itself.
    fn mark(&mut self, slice: &Slice, mut new: Held, round: u32, most: usize) -> Held {
        let distance = |held: &Held| distance(held.number, slice.number, round);
        let is_near = |held: &Held, far: u32| held.aside.is_none() && distance(held) == far;
        new.aside = slice.is_far.then_some(0);
        for mark in slice.marks.iter().flatten() {
            match *mark {
                Mark::Forget(far) => self.forget(|held| is_near(held, far)),
                Mark::ForgetFar(place) => self.forget(|held| held.aside == Some(place)),
                Mark::PutAside(far, place) => {
                    self.forget(|held| held.aside == Some(place));
                    let held = self.places.iter_mut().flatten();
                    for held in held.filter(|held| is_near(held, far)) {
                        held.aside = Some(place);
                    }
                }
                Mark::Limit(count) => {
                    self.forget(|held| held.aside.is_some_and(|place| place >= count));
                }
                Mark::ForgetAll => {
                    self.forget(|_| true);
                    // It is the first one of all now.
                    let first = new.orders[0].min(new.orders[1]);
                    new.orders = new.orders.map(|order| order.saturating_sub(first));
                    new.number = 0;
                    self.count = Count {
                        end: new.orders[0],
                        ..Count::default()
                    };
                }
                Mark::PutAsideThis(place) => {
                    self.forget(|held| held.aside == Some(place));
                    new.aside = Some(place);
                }
            }
        }
        self.make_room(slice.number, round, most);
        new
    }

    fn forget(&mut self, is_over: impl Fn(&Held) -> bool) {
        for held in &mut self.places {
            held.take_if(|held| is_over(held));
        }
    }
}

/// How many pictures ago something came. They are only counted up to `round`.
const fn distance(then: u32, now: u32, round: u32) -> u32 {
    (now + round - then % round) % round
}

/// Where a picture belongs in the order, for both halves of its rows, and what the next one is
/// counted from.
fn order(slice: &Slice, sequence: &Sequence, last: Count) -> ([i32; 2], Count) {
    let last = if slice.is_start {
        Count::default()
    } else {
        last
    };
    let mut count = last;
    if sequence.told.pic_order_cnt_type == 0 {
        let round = 1_i32 << sequence.order_bits();
        let end = slice.order as i32;
        let rounds = if end < last.end && last.end - end >= round / 2 {
            last.rounds.saturating_add(round)
        } else if end > last.end && end - last.end > round / 2 {
            last.rounds.saturating_sub(round)
        } else {
            last.rounds
        };
        let above = rounds.saturating_add(end);
        if slice.is_useful {
            (count.rounds, count.end) = (rounds, end);
        }
        return ([above, above.saturating_add(slice.below)], count);
    }
    if slice.number < last.number {
        count.offset = last.offset.saturating_add(1 << sequence.number_bits());
    }
    count.number = slice.number;
    let number = count.offset.saturating_add(slice.number as i32);
    let whole = if sequence.told.pic_order_cnt_type == 2 {
        let twice = number.saturating_mul(2);
        let order = if slice.is_useful { twice } else { twice - 1 };
        return ([order; 2], count);
    } else if sequence.offsets.is_empty() {
        0
    } else {
        // So many pictures that others build on, in rounds of a certain length.
        let place = (number - i32::from(!slice.is_useful)).max(0) as usize;
        let sum: i32 = sequence.offsets.iter().sum();
        let (rounds, rest) = match place.checked_sub(1) {
            Some(place) => (
                place / sequence.offsets.len(),
                place % sequence.offsets.len() + 1,
            ),
            None => (0, 0),
        };
        let rest: i32 = sequence.offsets[..rest].iter().sum();
        (rounds as i32).saturating_mul(sum).saturating_add(rest)
    };
    let whole = if slice.is_useful {
        whole
    } else {
        whole.saturating_add(sequence.told.offset_for_non_ref_pic)
    };
    let above = whole.saturating_add(slice.shifts[0]);
    let below = above
        .saturating_add(sequence.told.offset_for_top_to_bottom_field)
        .saturating_add(slice.shifts[1]);
    ([above, below], count)
}

/// Whether a slice builds on nothing outside of its own picture.
fn is_alone(unit: &[u8]) -> bool {
    let data = content(unit.get(1..).unwrap_or_default(), 16);
    let mut bits = Bits::new(&data);
    let kind = bits.upto(u32::MAX).and_then(|_| bits.upto(9));
    kind.is_some_and(|kind| matches!(kind % 5, 2 | 4))
}

#[cfg(test)]
mod tests {
    use super::super::bits::Pen;
    use super::super::trial;
    use super::*;
    use crate::units::units;

    /// What a picture wants to be done, in a short form: its place, and the numbers of those
    /// that are held, with a minus if they were put aside.
    fn short(plan: &Plan) -> (usize, Vec<i32>) {
        let held = plan.held.iter().map(|(_, about, _)| match about {
            About::Avc(about) => {
                let number = i32::from(about.FrameNum);
                if about.flags.used_for_long_term_reference() == 1 {
                    -1 - number
                } else {
                    number
                }
            }
            About::Hevc(_) => panic!("that is another format"),
        });
        let mut held: Vec<_> = held.collect();
        held.sort_unstable();
        (plan.to, held)
    }

    /// Headers for pictures of 64 x 48 pixels, of which `most` stay. They are counted up to 16.
    fn reader(most: u32, has_gaps: u32) -> Reader {
        let sequence = Pen::default()
            .number(8, 77)
            .number(8, 0)
            .number(8, 31)
            // Which one it is, up to where pictures are counted, and that they come in order.
            .any([0, 0, 2, most])
            .flags([has_gaps])
            .any([3, 2])
            .flags([1, 1, 1])
            // Two columns and four rows are cut off.
            .any([0, 1, 0, 2])
            .flags([0]);
        let parameters = Pen::default()
            .any([0, 0])
            .flags([0, 0])
            .any([0, 0, 0])
            .flags([0])
            .number(2, 0)
            .any([0, 0, 0])
            .flags([0, 0, 0])
            .unit(&[0x68]);
        let mut reader = Reader::default();
        assert!(reader.learn(&sequence.unit(&[0x67])).unwrap());
        assert!(reader.learn(&parameters).unwrap());
        assert!(!reader.learn(&parameters).unwrap(), "it is known already");
        reader.begin(most as usize + 1);
        reader
    }

    /// The slice of a picture with this number that builds on others, and marks some of them.
    fn slice(number: u32, marks: &[&[u32]]) -> Vec<u8> {
        let pen = Pen::default()
            .any([0, 5, 0])
            .number(4, number % 16)
            // It uses as many as usual, in the usual order.
            .flags([0, 0]);
        let pen = pen.flags([u32::from(!marks.is_empty())]);
        let pen = marks.iter().fold(pen, |pen, mark| {
            mark.iter().fold(pen, |pen, number| pen.any([*number]))
        });
        let pen = if marks.is_empty() { pen } else { pen.any([0]) };
        pen.any([0]).unit(&[0x41])
    }

    /// The slice of a picture with which everything begins.
    fn start(is_far: u32) -> Vec<u8> {
        Pen::default()
            .any([0, 7, 0])
            .number(4, 0)
            .any([0])
            .flags([0, is_far])
            .any([0])
            .unit(&[0x65])
    }

    #[test]
    fn sizes_come_from_the_headers() {
        let reader = reader(2, 0);
        let look = reader.look(&start(0)).unwrap();
        assert_eq!(
            (look.coded, look.size),
            (Size::new(64, 48), Size::new(62, 44))
        );
        assert_eq!((look.corner, look.places), ((0, 0), 3));
        // Nobody has told anything about the others.
        assert_eq!(Reader::default().look(&start(0)), None);
        for (bytes, is_slice) in [(&[0x65, 1][..], true), (&[0x41, 1], true)] {
            assert_eq!(Reader::is_slice(bytes), is_slice);
        }
        assert!(!Reader::is_slice(&[0x67, 1]) && !Reader::is_slice(&[0x65]));
    }

    #[test]
    fn the_oldest_picture_goes_first() {
        let mut reader = reader(2, 0);
        let mut plan = |unit: &[u8]| reader.plan(&[unit]).map(|plan| short(&plan));
        // Nobody can begin in the middle.
        plan(&slice(1, &[])).unwrap_err();
        assert_eq!(plan(&start(0)), Ok((0, vec![])));
        assert_eq!(plan(&slice(1, &[])), Ok((1, vec![0])));
        assert_eq!(plan(&slice(2, &[])), Ok((2, vec![0, 1])));
        assert_eq!(plan(&slice(3, &[])), Ok((0, vec![1, 2])));
        for number in 4..40 {
            let (_, held) = plan(&slice(number, &[])).unwrap();
            let mut last = vec![(number as i32 - 1) % 16, (number as i32 - 2) % 16];
            last.sort_unstable();
            assert_eq!(held, last);
        }
        assert_eq!(plan(&start(0)), Ok((0, vec![])));
    }

    #[test]
    fn what_was_put_aside_stays() {
        let mut reader = reader(3, 0);
        let mut plan = |unit: &[u8]| short(&reader.plan(&[unit]).unwrap()).1;
        assert_eq!(plan(&start(1)), []);
        assert_eq!(plan(&slice(1, &[])), [-1]);
        // There is room for two others.
        assert_eq!(plan(&slice(2, &[])), [-1, 1]);
        // Only two may be put aside, and the last one is.
        assert_eq!(plan(&slice(3, &[&[4, 2], &[3, 0, 1]])), [-1, 1, 2]);
        assert_eq!(plan(&slice(4, &[])), [-2, -1, 3]);
        // The first one goes, and the one before the last one as well.
        assert_eq!(plan(&slice(5, &[&[2, 0], &[1, 0]])), [-2, -1, 4]);
        // This one is put aside itself.
        assert_eq!(plan(&slice(6, &[&[6, 0]])), [-2, 5]);
        assert_eq!(plan(&slice(7, &[])), [-2, -1, 5]);
        // Everything goes, and the count begins anew.
        assert_eq!(plan(&slice(8, &[&[5]])), [-2, -1, 7]);
        assert_eq!(plan(&slice(1, &[])), [0]);
    }

    #[test]
    fn missing_pictures_are_counted() {
        // Three pictures never came, and pushed out what was there before. If whoever has made
        // this knows that, the adapter hears about them.
        for (has_gaps, held) in [(0, vec![]), (1, vec![3, 4])] {
            let mut reader = reader(2, has_gaps);
            let mut plan = |unit: &[u8]| reader.plan(&[unit]).map(|plan| short(&plan).1);
            assert_eq!(plan(&start(0)), Ok(vec![]));
            assert_eq!(plan(&slice(1, &[])), Ok(vec![0]));
            // Nothing is left.
            plan(&slice(5, &[])).unwrap_err();
            assert_eq!(plan(&start(1)), Ok(vec![]));
            // What was put aside is still there.
            let all: Vec<_> = [-1].into_iter().chain(held.last().copied()).collect();
            assert_eq!(plan(&slice(5, &[])), Ok(all));
            assert_eq!(plan(&slice(6, &[])), Ok(vec![-1, 5]));
        }
    }

    #[test]
    fn the_known_pictures_build_on_each_other() {
        let mut reader = Reader::default();
        let mut plans = Vec::new();
        for shot in trial::shots(trial::H264) {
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
            plans.push(short(&reader.plan(&slices).unwrap()).1);
        }
        assert_eq!(plans, [vec![], vec![0], vec![0], vec![1]]);
    }

    /// Whoever sends something may have made it up.
    #[test]
    fn nothing_can_confuse_it() {
        let mut dice = 1_u32;
        let mut roll = |most: usize| {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 8) as usize % most
        };
        let shots: Vec<_> = trial::shots(trial::H264).collect();
        let mut understood = 0;
        for _ in 0..3000 {
            let mut reader = Reader::default();
            for shot in &shots {
                let mut shot = shot.to_vec();
                for _ in 0..roll(4) {
                    let place = roll(shot.len().min(60));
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
