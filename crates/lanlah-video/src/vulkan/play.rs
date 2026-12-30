//! A session, in which an adapter decodes pictures of one size.
//!
//! Everything happens in turn: a picture is decoded, and copied to where this computer can read
//! it. That takes a few milliseconds, in which the processor has nothing to do.

use std::ffi::c_void;
use std::sync::Arc;

use ash::vk;
use ash::vk::native as std_video;

use super::gpu::{Gpu, Room, Sheet, Task, all_layers};
use super::profile::{Limits, with_profile};
use super::work::{Core, Headers, Orders, PICTURES, Relay, extent, parts};
use crate::codec::VideoError;
use crate::format::Format;
use crate::picture::{Layout, Size};

/// Stands before every slice.
const MARK: [u8; 3] = [0, 0, 1];
/// Room for encoded pictures, until one of them needs more.
const ROOM: usize = 1 << 18;
/// The most slices that a picture can consist of.
const SLICES: usize = 600;

/// What a stream says about its pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    /// The size in whole blocks, and the part of it that is shown.
    pub(super) coded: Size,
    pub(super) corner: (usize, usize),
    pub(super) size: Size,
    /// Pictures that have to be kept at once, with the one that comes now.
    pub(super) places: usize,
}

impl Look {
    /// Cuts something off at the left, at the right, at the top and at the bottom, if anything
    /// is left then.
    pub(super) fn new(
        coded: Size,
        [left, right, top, bottom]: [u32; 4],
        places: usize,
    ) -> Option<Self> {
        let cut = |whole: u32, before: u32, after: u32| {
            let rest = whole.checked_sub(before)?.checked_sub(after)?;
            (rest > 1).then_some(rest & !1)
        };
        let size = Size::new(
            cut(coded.width, left, right)?,
            cut(coded.height, top, bottom)?,
        );
        Some(Self {
            coded,
            corner: (left as usize, top as usize),
            size,
            places,
        })
    }

    /// How pictures lie in memory after they were copied.
    pub(super) const fn layout(&self) -> Layout {
        Layout {
            stride: self.coded.width as usize,
            rows: self.coded.height as usize,
            corner: self.corner,
        }
    }
}

/// How a picture is described to an adapter.
#[derive(Clone, Copy)]
pub(super) enum Detail {
    Hevc(std_video::StdVideoDecodeH265PictureInfo),
    Avc(std_video::StdVideoDecodeH264PictureInfo),
}

/// How a picture that others build on is described to it.
#[derive(Clone, Copy)]
pub(super) enum About {
    Hevc(std_video::StdVideoDecodeH265ReferenceInfo),
    Avc(std_video::StdVideoDecodeH264ReferenceInfo),
}

/// What has to be done with a picture.
pub(super) struct Plan {
    pub(super) detail: Detail,
    /// Pictures that stay, by their places, and whether this one builds on them.
    pub(super) held: Vec<(usize, About, bool)>,
    /// The place that it gets itself.
    pub(super) to: usize,
    pub(super) about: About,
}

/// A description that hangs on something else.
enum Hung<'a> {
    Hevc(vk::VideoDecodeH265DpbSlotInfoKHR<'a>),
    Avc(vk::VideoDecodeH264DpbSlotInfoKHR<'a>),
}

impl<'a> Hung<'a> {
    fn new(about: &'a About) -> Self {
        match about {
            About::Hevc(about) => {
                Self::Hevc(vk::VideoDecodeH265DpbSlotInfoKHR::default().std_reference_info(about))
            }
            About::Avc(about) => {
                Self::Avc(vk::VideoDecodeH264DpbSlotInfoKHR::default().std_reference_info(about))
            }
        }
    }

    const fn place(&self) -> *const c_void {
        match self {
            Self::Hevc(hung) => (&raw const *hung).cast(),
            Self::Avc(hung) => (&raw const *hung).cast(),
        }
    }
}

/// An adapter that decodes pictures of one size.
pub(super) struct Player {
    // They go in this order. Nothing may run any more then.
    playing: Orders,
    copying: Orders,
    relay: Relay,
    headers: Option<Headers>,
    core: Core,
    /// Pictures that others build on, one in every layer.
    known: Sheet,
    /// Where pictures come out, unless they come out where they are kept.
    exit: Option<Sheet>,
    /// What goes in, and what this computer reads in the end.
    stream: Room,
    desk: Room,
    gpu: Arc<Gpu>,
    format: Format,
    limits: Limits,
    pub(super) look: Look,
    /// How many layers there are.
    pub(super) places: usize,
    /// Whether nothing was decoded yet.
    is_fresh: bool,
    /// The layer that was copied last. It has to become one that others can build on again.
    lent: Option<usize>,
}

impl Player {
    pub(super) fn new(gpu: &Arc<Gpu>, format: Format, look: Look) -> Result<Self, VideoError> {
        let (limits, is_together) = Limits::of_decoder(gpu, format)?;
        let Size { width, height } = look.coded;
        if !limits.fits(look.coded) || limits.slots < 2 {
            let reason = format!("no pictures of {width} x {height}");
            return Err(VideoError::Unsupported(reason));
        }
        // Hardly anybody uses as many as they say.
        let places = (look.places as u32).min(limits.slots);
        let carrier = gpu.carrier.as_ref().unwrap_or(&gpu.worker);
        with_profile(Task::Decode, format, |profile| {
            let info = vk::VideoSessionCreateInfoKHR::default()
                .queue_family_index(gpu.worker.family)
                .video_profile(profile)
                .picture_format(PICTURES)
                .max_coded_extent(extent(look.coded))
                .reference_picture_format(PICTURES)
                .max_dpb_slots(places)
                .max_active_reference_pictures(places.min(limits.references))
                .std_header_version(&limits.header);
            let kept = vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR;
            let out = vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR | vk::ImageUsageFlags::TRANSFER_SRC;
            let room = limits.room(extent(look.coded));
            let (known, exit) = if is_together {
                (Sheet::new(gpu, room, places, kept | out, profile)?, None)
            } else {
                let exit = Sheet::new(gpu, room, 1, out, profile)?;
                (Sheet::new(gpu, room, places, kept, profile)?, Some(exit))
            };
            let back = vk::BufferUsageFlags::TRANSFER_DST;
            Ok(Self {
                playing: Orders::new(gpu, &gpu.worker)?,
                copying: Orders::new(gpu, carrier)?,
                relay: Relay::new(gpu)?,
                headers: None,
                core: Core::new(gpu, &info)?,
                known,
                exit,
                stream: Self::stream(gpu, format, &limits, ROOM)?,
                desk: Room::new(gpu, look.coded.pixels() as usize * 3 / 2, back, None)?,
                gpu: Arc::clone(gpu),
                format,
                limits,
                look,
                places: places as usize,
                is_fresh: true,
                lent: None,
            })
        })
    }

    /// Room for at least so many bytes of encoded pictures.
    fn stream(
        gpu: &Arc<Gpu>,
        format: Format,
        limits: &Limits,
        size: usize,
    ) -> Result<Room, VideoError> {
        let usage = vk::BufferUsageFlags::VIDEO_DECODE_SRC_KHR;
        let size = size
            .next_power_of_two()
            .next_multiple_of(limits.alignment.1 as usize);
        with_profile(Task::Decode, format, |profile| {
            Room::new(gpu, size, usage, Some(profile))
        })
    }

    /// Takes over new headers.
    ///
    /// # Safety
    ///
    /// `about` leads to a description for this format, with everything that belongs to it.
    pub(super) unsafe fn learn(&mut self, about: *const c_void) -> Result<(), VideoError> {
        // SAFETY: Whoever calls this promises the same.
        self.headers = Some(unsafe { Headers::new(&self.core, about) }?);
        Ok(())
    }

    /// Puts slices where the adapter finds them. Returns where they begin, and how much of the
    /// room they need.
    fn load(&mut self, slices: &[&[u8]]) -> Result<(Vec<u32>, u64), VideoError> {
        if slices.len() > SLICES {
            return Err(VideoError::Broken("too many slices".to_owned()));
        }
        let size: usize = slices.iter().map(|slice| MARK.len() + slice.len()).sum();
        let whole = size.next_multiple_of(self.limits.alignment.1 as usize);
        if whole > self.stream.size() {
            self.stream = Self::stream(&self.gpu, self.format, &self.limits, whole)?;
        }
        let begins = self.stream.fill(|room| {
            let (room, _) = room.split_at_mut(whole);
            let mut place = 0;
            let mut begins = Vec::with_capacity(slices.len());
            for slice in slices {
                begins.push(place as u32);
                let end = place + MARK.len() + slice.len();
                let (mark, rest) = room[place..end].split_at_mut(MARK.len());
                mark.copy_from_slice(&MARK);
                rest.copy_from_slice(slice);
                place = end;
            }
            room[place..].fill(0);
            begins
        })?;
        Ok((begins, whole as u64))
    }

    /// Decodes a picture that consists of these slices. If somebody wants to see it, `read` has
    /// it afterwards.
    pub(super) fn play(
        &mut self,
        slices: &[&[u8]],
        plan: &Plan,
        is_seen: bool,
    ) -> Result<(), VideoError> {
        let (begins, size) = self.load(slices)?;
        self.playing.write(|orders| {
            self.prepare(orders);
            self.decode_into(orders, plan, &begins, size);
            if is_seen {
                self.lend(orders, plan.to);
            }
        })?;
        let mut work = vec![(&self.gpu.worker, &self.playing)];
        if is_seen {
            self.copying.write(|orders| self.copy(orders, plan.to))?;
            let carrier = self.gpu.carrier.as_ref().unwrap_or(&self.gpu.worker);
            work.push((carrier, &self.copying));
        }
        self.relay.run(&work)?;
        self.is_fresh = false;
        self.lent = (is_seen && self.exit.is_none()).then_some(plan.to);
        Ok(())
    }

    /// The last picture that somebody wanted to see.
    pub(super) fn read(&self) -> Result<&[u8], VideoError> {
        self.desk.read()
    }

    /// Writes down that everything that is needed is there and complete.
    fn prepare(&self, orders: vk::CommandBuffer) {
        let stage = vk::PipelineStageFlags2::VIDEO_DECODE_KHR;
        let read = vk::AccessFlags2::VIDEO_DECODE_READ_KHR;
        let write = vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR;
        let (nothing, kept) = (
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
        );
        let turn = |image, layers, from, to| {
            vk::ImageMemoryBarrier2::default()
                .dst_stage_mask(stage)
                .dst_access_mask(read | write)
                .old_layout(from)
                .new_layout(to)
                .image(image)
                .subresource_range(layers)
        };
        let mut images = Vec::with_capacity(2);
        if self.is_fresh {
            let all = all_layers(self.places as u32);
            images.push(turn(self.known.image, all, nothing, kept));
        }
        if let Some(lent) = self.lent {
            let from = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
            images.push(turn(self.known.image, layer(lent), from, kept));
        }
        if let Some(exit) = &self.exit {
            let to = vk::ImageLayout::VIDEO_DECODE_DST_KHR;
            images.push(turn(exit.image, layer(0), nothing, to));
        }
        // Pictures build on others that were just finished.
        let finished = [vk::MemoryBarrier2::default()
            .src_stage_mask(stage)
            .src_access_mask(write)
            .dst_stage_mask(stage)
            .dst_access_mask(read | write)];
        let info = vk::DependencyInfo::default()
            .memory_barriers(&finished)
            .image_memory_barriers(&images);
        // SAFETY: Everything exists, and nothing else uses it.
        unsafe { self.gpu.device.cmd_pipeline_barrier2(orders, &info) };
    }

    /// A layer with a picture that others build on.
    fn kept(&self, place: usize) -> vk::VideoPictureResourceInfoKHR<'static> {
        vk::VideoPictureResourceInfoKHR::default()
            .coded_extent(extent(self.look.coded))
            .base_array_layer(place as u32)
            .image_view_binding(self.known.view)
    }

    /// Writes down how a picture is decoded that takes `size` bytes of the stream.
    fn decode_into(&self, orders: vk::CommandBuffer, plan: &Plan, begins: &[u32], size: u64) {
        let Some(headers) = &self.headers else {
            return;
        };
        let held = plan.held.iter();
        let held: Vec<_> = held
            .map(|(place, about, is_used)| (*place, self.kept(*place), Hung::new(about), *is_used))
            .collect();
        let slot = |place: i32, picture, hung| vk::VideoReferenceSlotInfoKHR {
            p_next: hung,
            slot_index: place,
            p_picture_resource: picture,
            ..vk::VideoReferenceSlotInfoKHR::default()
        };
        let (own, hung) = (self.kept(plan.to), Hung::new(&plan.about));
        let used = held.iter().filter(|(.., is_used)| *is_used);
        let used: Vec<_> = used
            .map(|(place, picture, hung, _)| slot(*place as i32, picture, hung.place()))
            .collect();
        let mut all: Vec<_> = held
            .iter()
            .map(|(place, picture, hung, _)| slot(*place as i32, picture, hung.place()))
            .collect();
        // What is there now does not belong to the place yet.
        all.push(slot(-1, &raw const own, hung.place()));
        let begin = vk::VideoBeginCodingInfoKHR::default()
            .video_session(self.core.session)
            .video_session_parameters(headers.handle)
            .reference_slots(&all);

        let own = slot(plan.to as i32, &raw const own, hung.place());
        let exit = self.exit.as_ref().map_or_else(
            || self.kept(plan.to),
            |exit| {
                vk::VideoPictureResourceInfoKHR::default()
                    .coded_extent(extent(self.look.coded))
                    .image_view_binding(exit.view)
            },
        );
        let info = vk::VideoDecodeInfoKHR::default()
            .src_buffer(self.stream.buffer)
            .src_buffer_range(size)
            .dst_picture_resource(exit)
            .setup_reference_slot(&own)
            .reference_slots(&used);
        let video = &self.gpu.video;
        // SAFETY: Everything exists and is described as it is, and nothing else uses it.
        unsafe {
            (video.cmd_begin_video_coding_khr)(orders, &raw const begin);
            if self.is_fresh {
                let anew = vk::VideoCodingControlInfoKHR::default()
                    .flags(vk::VideoCodingControlFlagsKHR::RESET);
                (video.cmd_control_video_coding_khr)(orders, &raw const anew);
            }
            let decode = self.gpu.decode.cmd_decode_video_khr;
            match &plan.detail {
                Detail::Hevc(detail) => {
                    let mut detail = vk::VideoDecodeH265PictureInfoKHR::default()
                        .std_picture_info(detail)
                        .slice_segment_offsets(begins);
                    let info = info.push_next(&mut detail);
                    decode(orders, &raw const info);
                }
                Detail::Avc(detail) => {
                    let mut detail = vk::VideoDecodeH264PictureInfoKHR::default()
                        .std_picture_info(detail)
                        .slice_offsets(begins);
                    let info = info.push_next(&mut detail);
                    decode(orders, &raw const info);
                }
            }
            let end = vk::VideoEndCodingInfoKHR::default();
            (video.cmd_end_video_coding_khr)(orders, &raw const end);
        }
    }

    /// Where the picture in this place comes out: the image, its layer, and what that is for.
    fn exit(&self, place: usize) -> (vk::Image, usize, vk::ImageLayout) {
        self.exit.as_ref().map_or(
            (
                self.known.image,
                place,
                vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
            ),
            |exit| (exit.image, 0, vk::ImageLayout::VIDEO_DECODE_DST_KHR),
        )
    }

    /// Writes down that somebody else may copy the picture as soon as it is there.
    fn lend(&self, orders: vk::CommandBuffer, place: usize) {
        let (image, place, from) = self.exit(place);
        let images = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::VIDEO_DECODE_KHR)
            .src_access_mask(vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .old_layout(from)
            .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
            .image(image)
            .subresource_range(layer(place))];
        let info = vk::DependencyInfo::default().image_memory_barriers(&images);
        // SAFETY: It exists, and nothing else uses it.
        unsafe { self.gpu.device.cmd_pipeline_barrier2(orders, &info) };
    }

    /// Writes down how the picture gets to where this computer can read it.
    fn copy(&self, orders: vk::CommandBuffer, place: usize) {
        let (image, place, _) = self.exit(place);
        let device = &self.gpu.device;
        let from = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
        let parts = parts(extent(self.look.coded), place as u32);
        let written = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COPY)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)];
        let info = vk::DependencyInfo::default().memory_barriers(&written);
        // SAFETY: Both are as large as that, and nobody else uses them.
        unsafe {
            device.cmd_copy_image_to_buffer(orders, image, from, self.desk.buffer, &parts);
            device.cmd_pipeline_barrier2(orders, &info);
        }
    }
}

/// A single layer.
fn layer(place: usize) -> vk::ImageSubresourceRange {
    all_layers(1).base_array_layer(place as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn something_has_to_be_left_of_a_picture() {
        let coded = Size::new(1920, 1088);
        let look = Look::new(coded, [0, 0, 0, 8], 2).unwrap();
        assert_eq!((look.size, look.corner), (Size::new(1920, 1080), (0, 0)));
        let look = Look::new(coded, [2, 3, 4, 0], 2).unwrap();
        assert_eq!((look.size, look.corner), (Size::new(1914, 1084), (2, 4)));
        let layout = look.layout();
        assert_eq!((layout.stride, layout.rows), (1920, 1088));
        for window in [
            [1920, 0, 0, 0],
            [0, 1919, 0, 0],
            [0, 0, 600, 600],
            [u32::MAX; 4],
        ] {
            assert_eq!(Look::new(coded, window, 2), None, "{window:?}");
        }
    }
}
