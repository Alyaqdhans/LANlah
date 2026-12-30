//! A session, in which an adapter encodes pictures of one size.
//!
//! Everything happens in turn: a picture is brought over, encoded and read back. That takes a few
//! milliseconds, in which the processor has nothing to do.

use std::sync::Arc;

use ash::vk;

use super::gpu::{Gpu, Lane, Room, Sheet, all_layers};
use super::profile::{Abilities, with_profile};
use super::shelf::{Plan, Shelf};
use super::{avc, hevc};
use crate::codec::VideoError;
use crate::convert::Tables;
use crate::format::Format;
use crate::picture::Size;

/// Nanoseconds that an adapter may take for a picture. Something is wrong then.
const PATIENCE: u64 = 2_000_000_000;
/// The largest picture has less than this many bytes for every pixel.
const BYTES: usize = 2;
/// Whatever is done to a picture is done to its brightness and to its colours.
const PLANES: [vk::ImageAspectFlags; 2] =
    [vk::ImageAspectFlags::PLANE_0, vk::ImageAspectFlags::PLANE_1];

/// How large pictures are, and how many there are.
#[derive(Clone, Copy)]
pub(super) struct Shape {
    /// The size in whole blocks, and what is shown of that.
    pub(super) coded: vk::Extent2D,
    pub(super) shown: vk::Extent2D,
    /// Pictures per second.
    pub(super) rate: u32,
}

impl Shape {
    fn new(size: Size, rate: u32) -> Self {
        let extent = |size: Size| vk::Extent2D {
            width: size.width,
            height: size.height,
        };
        Self {
            coded: extent(size.in_blocks()),
            shown: extent(size),
            rate,
        }
    }

    /// The bytes of the brightness, and those of the colours.
    const fn bytes(&self) -> (usize, usize) {
        let pixels = self.coded.width as usize * self.coded.height as usize;
        (pixels, pixels / 2)
    }
}

/// Commands for one queue.
struct Orders {
    gpu: Arc<Gpu>,
    pool: vk::CommandPool,
    buffer: vk::CommandBuffer,
}

impl Orders {
    fn new(gpu: &Arc<Gpu>, lane: &Lane) -> Result<Self, VideoError> {
        let info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(lane.family);
        // SAFETY: The pool is given back if something goes wrong.
        unsafe {
            let pool = gpu.device.create_command_pool(&info, None)?;
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .command_buffer_count(1);
            match gpu.device.allocate_command_buffers(&info) {
                Ok(buffers) => Ok(Self {
                    gpu: Arc::clone(gpu),
                    pool,
                    buffer: buffers[0],
                }),
                Err(error) => {
                    gpu.device.destroy_command_pool(pool, None);
                    Err(error.into())
                }
            }
        }
    }

    /// Writes down what has to be done.
    fn write(
        &self,
        work: impl FnOnce(vk::CommandBuffer) -> Result<(), VideoError>,
    ) -> Result<(), VideoError> {
        let info = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: Nothing runs that was written before, because everybody waits for it.
        unsafe {
            self.gpu.device.begin_command_buffer(self.buffer, &info)?;
            work(self.buffer)?;
            self.gpu.device.end_command_buffer(self.buffer)?;
        }
        Ok(())
    }
}

impl Drop for Orders {
    fn drop(&mut self) {
        // SAFETY: Nothing runs any more.
        unsafe { self.gpu.device.destroy_command_pool(self.pool, None) };
    }
}

/// The session itself, with its memory and the headers.
struct Core {
    gpu: Arc<Gpu>,
    session: vk::VideoSessionKHR,
    memories: Vec<vk::DeviceMemory>,
    parameters: vk::VideoSessionParametersKHR,
    queries: vk::QueryPool,
    /// Says that a picture was brought over, and that it was encoded.
    brought: vk::Semaphore,
    done: vk::Fence,
}

impl Core {
    fn new(
        gpu: &Arc<Gpu>,
        format: Format,
        shape: Shape,
        abilities: &Abilities,
        places: u32,
        quality: u32,
        profile: &vk::VideoProfileInfoKHR<'_>,
    ) -> Result<Self, VideoError> {
        let mut core = Self {
            gpu: Arc::clone(gpu),
            session: vk::VideoSessionKHR::null(),
            memories: Vec::new(),
            parameters: vk::VideoSessionParametersKHR::null(),
            queries: vk::QueryPool::null(),
            brought: vk::Semaphore::null(),
            done: vk::Fence::null(),
        };
        let device = &gpu.device;
        let pictures = vk::Format::G8_B8R8_2PLANE_420_UNORM;
        let info = vk::VideoSessionCreateInfoKHR::default()
            .queue_family_index(gpu.encoder.family)
            .video_profile(profile)
            .picture_format(pictures)
            .max_coded_extent(shape.coded)
            .reference_picture_format(pictures)
            .max_dpb_slots(places)
            .max_active_reference_pictures(1)
            .std_header_version(&abilities.header);
        // SAFETY: Whatever was made before something goes wrong is given back when this goes.
        unsafe {
            let make = gpu.video.create_video_session_khr;
            let none = std::ptr::null();
            make(
                device.handle(),
                &raw const info,
                none,
                &raw mut core.session,
            )
            .result()?;
            core.give_memory()?;
            core.parameters = parameters(gpu, core.session, format, shape, abilities, quality)?;

            let mut told = vk::QueryPoolVideoEncodeFeedbackCreateInfoKHR::default()
                .encode_feedback_flags(
                    vk::VideoEncodeFeedbackFlagsKHR::BITSTREAM_BUFFER_OFFSET
                        | vk::VideoEncodeFeedbackFlagsKHR::BITSTREAM_BYTES_WRITTEN,
                );
            let mut profile = *profile;
            let info = vk::QueryPoolCreateInfo::default()
                .query_type(vk::QueryType::VIDEO_ENCODE_FEEDBACK_KHR)
                .query_count(1);
            // Both of them belong to the same chain. The profile has one of its own already.
            told.p_next = (&raw mut profile).cast();
            let info = vk::QueryPoolCreateInfo {
                p_next: (&raw const told).cast(),
                ..info
            };
            core.queries = device.create_query_pool(&info, None)?;
            core.brought = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
            core.done = device.create_fence(&vk::FenceCreateInfo::default(), None)?;
        }
        Ok(core)
    }

    /// Gives the session all the memory that it wants to have.
    fn give_memory(&mut self) -> Result<(), VideoError> {
        let device = self.gpu.device.handle();
        let ask = self.gpu.video.get_video_session_memory_requirements_khr;
        let mut count = 0;
        // SAFETY: There is room for as many answers as there are, and what was taken is given
        // back later.
        unsafe {
            let none = std::ptr::null_mut();
            ask(device, self.session, &raw mut count, none).result()?;
            let mut wanted = vec![vk::VideoSessionMemoryRequirementsKHR::default(); count as usize];
            ask(device, self.session, &raw mut count, wanted.as_mut_ptr()).result()?;
            let mut binds = Vec::with_capacity(wanted.len());
            for wanted in wanted {
                let size = wanted.memory_requirements;
                let memory = self.gpu.take_own(size)?;
                self.memories.push(memory);
                binds.push(
                    vk::BindVideoSessionMemoryInfoKHR::default()
                        .memory_bind_index(wanted.memory_bind_index)
                        .memory(memory)
                        .memory_size(size.size),
                );
            }
            let bind = self.gpu.video.bind_video_session_memory_khr;
            bind(device, self.session, count, binds.as_ptr()).result()?;
        }
        Ok(())
    }
}

/// Describes all pictures of a session to the adapter.
fn parameters(
    gpu: &Gpu,
    session: vk::VideoSessionKHR,
    format: Format,
    shape: Shape,
    abilities: &Abilities,
    quality: u32,
) -> Result<vk::VideoSessionParametersKHR, VideoError> {
    let make = |info: *const std::ffi::c_void| {
        let mut quality = vk::VideoEncodeQualityLevelInfoKHR::default().quality_level(quality);
        quality.p_next = info;
        let info = vk::VideoSessionParametersCreateInfoKHR {
            p_next: (&raw const quality).cast(),
            video_session: session,
            ..vk::VideoSessionParametersCreateInfoKHR::default()
        };
        let mut parameters = vk::VideoSessionParametersKHR::null();
        let make = gpu.video.create_video_session_parameters_khr;
        let device = gpu.device.handle();
        // SAFETY: Everything that is lent to it outlives the call.
        unsafe {
            make(
                device,
                &raw const info,
                std::ptr::null(),
                &raw mut parameters,
            )
        }
        .result_with_success(parameters)
    };
    let result = match format {
        Format::Hevc => {
            hevc::with_parameters(shape, abilities, |info| make((&raw const *info).cast()))
        }
        _ => avc::with_parameters(shape, abilities, |info| make((&raw const *info).cast())),
    };
    Ok(result?)
}

impl Drop for Core {
    fn drop(&mut self) {
        let device = &self.gpu.device;
        let video = &self.gpu.video;
        // SAFETY: Nothing runs any more, and what was never made is ignored.
        unsafe {
            device.destroy_fence(self.done, None);
            device.destroy_semaphore(self.brought, None);
            device.destroy_query_pool(self.queries, None);
            let none = std::ptr::null();
            (video.destroy_video_session_parameters_khr)(device.handle(), self.parameters, none);
            (video.destroy_video_session_khr)(device.handle(), self.session, none);
            for memory in &self.memories {
                device.free_memory(*memory, None);
            }
        }
    }
}

/// An adapter that encodes pictures of one size.
pub(super) struct Session {
    // They go in this order. Nothing may run any more then.
    orders: Orders,
    carrying: Orders,
    core: Core,
    /// The picture that is encoded, where it comes from, and what comes out of it.
    source: Sheet,
    desk: Room,
    stream: Room,
    /// Pictures that others build on, one in every layer.
    known: Sheet,
    pub(super) gpu: Arc<Gpu>,
    pub(super) format: Format,
    shape: Shape,
    abilities: Abilities,
    /// How many layers there are.
    pub(super) places: u32,
    quality: u32,
    /// What everybody needs before a picture that builds on nothing.
    header: Vec<u8>,
    /// Whether nothing was encoded yet, and whether the picture still has to be brought over.
    is_fresh: bool,
    is_new: bool,
}

impl Session {
    pub(super) fn new(
        gpu: &Arc<Gpu>,
        format: Format,
        size: Size,
        rate: u32,
    ) -> Result<Self, VideoError> {
        let abilities = Abilities::of(gpu, format)?;
        let shape = Shape::new(size, rate);
        let coded = Size::new(shape.coded.width, shape.coded.height);
        if !abilities.fits(coded) {
            return Err(VideoError::Unsupported(
                "it is too small or too large".to_owned(),
            ));
        }
        let wanted = match format {
            Format::Hevc => Shelf::needed() as u32,
            _ => avc::PLACES,
        };
        let places = wanted.min(abilities.slots);
        let quality = if gpu.is_good_when_quick() {
            0
        } else {
            // In the middle between quick and good.
            abilities.qualities.saturating_sub(1) / 2
        };
        with_profile(format, |profile| {
            let core = Core::new(gpu, format, shape, &abilities, places, quality, profile)?;
            let from =
                vk::ImageUsageFlags::VIDEO_ENCODE_SRC_KHR | vk::ImageUsageFlags::TRANSFER_DST;
            let kept = vk::ImageUsageFlags::VIDEO_ENCODE_DPB_KHR;
            let extent = abilities.room(shape.coded);
            let (brightness, colours) = shape.bytes();
            let (_, whole) = abilities.alignment;
            let room = (brightness * BYTES).next_multiple_of(whole as usize);
            let carrier = gpu.carrier.as_ref().unwrap_or(&gpu.encoder);
            let mut session = Self {
                orders: Orders::new(gpu, &gpu.encoder)?,
                carrying: Orders::new(gpu, carrier)?,
                source: Sheet::new(gpu, extent, 1, from, profile)?,
                desk: Room::new(
                    gpu,
                    brightness + colours,
                    vk::BufferUsageFlags::TRANSFER_SRC,
                    None,
                )?,
                stream: Room::new(
                    gpu,
                    room,
                    vk::BufferUsageFlags::VIDEO_ENCODE_DST_KHR,
                    Some(profile),
                )?,
                known: Sheet::new(gpu, extent, places, kept, profile)?,
                core,
                gpu: Arc::clone(gpu),
                format,
                shape,
                abilities,
                places,
                quality,
                header: Vec::new(),
                is_fresh: true,
                is_new: false,
            };
            session.header = session.header()?;
            Ok(session)
        })
    }

    /// What everybody needs before a picture that builds on nothing, as the adapter wants it.
    fn header(&self) -> Result<Vec<u8>, VideoError> {
        let mut hevc = vk::VideoEncodeH265SessionParametersGetInfoKHR::default()
            .write_std_vps(true)
            .write_std_sps(true)
            .write_std_pps(true);
        let mut avc = vk::VideoEncodeH264SessionParametersGetInfoKHR::default()
            .write_std_sps(true)
            .write_std_pps(true);
        let info = vk::VideoEncodeSessionParametersGetInfoKHR::default()
            .video_session_parameters(self.core.parameters);
        let info = match self.format {
            Format::Hevc => info.push_next(&mut hevc),
            _ => info.push_next(&mut avc),
        };
        let ask = self.gpu.encode.get_encoded_video_session_parameters_khr;
        let device = self.gpu.device.handle();
        let nobody = std::ptr::null_mut();
        let mut size = 0;
        // SAFETY: There is as much room as it has said.
        unsafe {
            let none = std::ptr::null_mut();
            ask(device, &raw const info, nobody, &raw mut size, none).result()?;
            let mut data = vec![0_u8; size];
            let place = data.as_mut_ptr().cast();
            ask(device, &raw const info, nobody, &raw mut size, place).result()?;
            data.truncate(size);
            Ok(data)
        }
    }

    /// Puts the next picture on the desk.
    pub(super) fn load(&mut self, tables: &Tables) -> Result<(), VideoError> {
        let width = self.shape.coded.width as usize;
        let (brightness, _) = self.shape.bytes();
        let own = tables.size.width as usize;
        self.is_new = true;
        self.desk.fill(|desk| {
            let (light, colours) = desk.split_at_mut(brightness);
            let rows = tables.brightness.chunks_exact(own);
            spread(light, width, rows, |row, target| {
                target[..own].copy_from_slice(row);
                target[own..].fill(row[own - 1]);
            });
            let blue = tables.blue.chunks_exact(own / 2);
            let rows = blue.zip(tables.red.chunks_exact(own / 2));
            spread(colours, width, rows, |(blue, red), target| {
                let (pairs, _) = target.as_chunks_mut::<2>();
                for ((pair, blue), red) in pairs.iter_mut().zip(blue).zip(red) {
                    *pair = [*blue, *red];
                }
                let last = pairs[own / 2 - 1];
                pairs[own / 2..].fill(last);
            });
        })
    }

    /// Writes down how the picture gets from the desk to the adapter.
    fn carry(&self, orders: vk::CommandBuffer) {
        let device = &self.gpu.device;
        let into = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        let empty = vk::ImageMemoryBarrier2::default()
            .dst_stage_mask(vk::PipelineStageFlags2::COPY)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(into)
            .image(self.source.image)
            .subresource_range(all_layers(1));
        let vk::Extent2D { width, height } = self.shape.coded;
        let (brightness, _) = self.shape.bytes();
        let parts = [(0, 1), (brightness, 2)];
        let parts = parts
            .into_iter()
            .zip(PLANES)
            .map(|((offset, half), plane)| {
                vk::BufferImageCopy::default()
                    .buffer_offset(offset as u64)
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(plane)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width: width / half,
                        height: height / half,
                        depth: 1,
                    })
            });
        let parts: Vec<_> = parts.collect();
        // SAFETY: Both are as large as that, and nobody else uses them.
        unsafe {
            let images = [empty];
            let first = vk::DependencyInfo::default().image_memory_barriers(&images);
            device.cmd_pipeline_barrier2(orders, &first);
            device.cmd_copy_buffer_to_image(
                orders,
                self.desk.buffer,
                self.source.image,
                into,
                &parts,
            );
        }
    }

    /// Writes down that everything that is needed is there and complete.
    fn prepare(&self, orders: vk::CommandBuffer) {
        let stage = vk::PipelineStageFlags2::VIDEO_ENCODE_KHR;
        let read = vk::AccessFlags2::VIDEO_ENCODE_READ_KHR;
        let write = vk::AccessFlags2::VIDEO_ENCODE_WRITE_KHR;
        let mut images = Vec::with_capacity(2);
        if self.is_new {
            images.push(
                vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(stage)
                    .dst_stage_mask(stage)
                    .dst_access_mask(read)
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .new_layout(vk::ImageLayout::VIDEO_ENCODE_SRC_KHR)
                    .image(self.source.image)
                    .subresource_range(all_layers(1)),
            );
        }
        if self.is_fresh {
            images.push(
                vk::ImageMemoryBarrier2::default()
                    .dst_stage_mask(stage)
                    .dst_access_mask(read | write)
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::VIDEO_ENCODE_DPB_KHR)
                    .image(self.known.image)
                    .subresource_range(all_layers(self.places)),
            );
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
        let queries = self.core.queries;
        // SAFETY: Everything exists, and nothing else uses it.
        unsafe {
            self.gpu.device.cmd_pipeline_barrier2(orders, &info);
            self.gpu.device.cmd_reset_query_pool(orders, queries, 0, 1);
        }
    }

    /// A layer with a picture that others build on.
    fn layer(&self, place: usize) -> vk::VideoPictureResourceInfoKHR<'static> {
        vk::VideoPictureResourceInfoKHR::default()
            .coded_extent(self.shape.coded)
            .base_array_layer(place as u32)
            .image_view_binding(self.known.view)
    }

    /// Writes down how the picture is encoded.
    fn encode_into(&self, orders: vk::CommandBuffer, plan: &Plan, step: i32) {
        let device = &self.gpu.device;
        let video = &self.gpu.video;
        let held = plan.keeps.iter();
        let layers: Vec<_> = held
            .map(|kept| (kept.place, self.layer(kept.place)))
            .collect();
        let mut slots: Vec<_> = layers
            .iter()
            .map(|(place, layer)| {
                vk::VideoReferenceSlotInfoKHR::default()
                    .slot_index(*place as i32)
                    .picture_resource(layer)
            })
            .collect();
        // What is there now does not belong to the place yet.
        let taken = plan.to.map(|place| self.layer(place));
        slots.extend(taken.iter().map(|layer| {
            vk::VideoReferenceSlotInfoKHR::default()
                .slot_index(-1)
                .picture_resource(layer)
        }));
        let mode = vk::VideoEncodeRateControlModeFlagsKHR::DISABLED;
        let mut control = vk::VideoEncodeRateControlInfoKHR::default().rate_control_mode(mode);
        let mut begin = vk::VideoBeginCodingInfoKHR::default()
            .video_session(self.core.session)
            .video_session_parameters(self.core.parameters)
            .reference_slots(&slots);
        if !self.is_fresh {
            begin = begin.push_next(&mut control);
        }
        // SAFETY: Everything exists and is described as it is, and nothing else uses it.
        unsafe {
            (video.cmd_begin_video_coding_khr)(orders, &raw const begin);
            if self.is_fresh {
                let mut control =
                    vk::VideoEncodeRateControlInfoKHR::default().rate_control_mode(mode);
                let mut quality =
                    vk::VideoEncodeQualityLevelInfoKHR::default().quality_level(self.quality);
                let info = vk::VideoCodingControlInfoKHR::default()
                    .flags(
                        vk::VideoCodingControlFlagsKHR::RESET
                            | vk::VideoCodingControlFlagsKHR::ENCODE_RATE_CONTROL
                            | vk::VideoCodingControlFlagsKHR::ENCODE_QUALITY_LEVEL,
                    )
                    .push_next(&mut control)
                    .push_next(&mut quality);
                (video.cmd_control_video_coding_khr)(orders, &raw const info);
            }
            let nothing = vk::QueryControlFlags::empty();
            device.cmd_begin_query(orders, self.core.queries, 0, nothing);
            match self.format {
                Format::Hevc => self.order_hevc(orders, plan, step),
                _ => self.order_avc(orders, plan, step),
            }
            device.cmd_end_query(orders, self.core.queries, 0);
            let end = vk::VideoEndCodingInfoKHR::default();
            (video.cmd_end_video_coding_khr)(orders, &raw const end);
            // Then this computer reads it.
            let written = [vk::MemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::VIDEO_ENCODE_KHR)
                .src_access_mask(vk::AccessFlags2::VIDEO_ENCODE_WRITE_KHR)
                .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                .dst_access_mask(vk::AccessFlags2::HOST_READ)];
            let info = vk::DependencyInfo::default().memory_barriers(&written);
            device.cmd_pipeline_barrier2(orders, &info);
        }
    }

    fn order_hevc(&self, orders: vk::CommandBuffer, plan: &Plan, step: i32) {
        let from = plan.keeps.iter().find(|kept| Some(kept.place) == plan.from);
        let from = from.map_or(0, |kept| kept.order);
        let (taken, used) = (hevc::reference(plan.order), hevc::reference(from));
        let describe = |info| vk::VideoEncodeH265DpbSlotInfoKHR::default().std_reference_info(info);
        let (mut taken, mut used) = (describe(&taken), describe(&used));
        hevc::with_picture(plan, step, &self.abilities, |picture| {
            self.order(
                orders,
                plan,
                (&raw const *picture).cast(),
                [(&raw mut taken).cast(), (&raw mut used).cast()],
            );
        });
    }

    fn order_avc(&self, orders: vk::CommandBuffer, plan: &Plan, step: i32) {
        let from = plan.keeps.iter().find(|kept| Some(kept.place) == plan.from);
        let from = from.map_or(0, |kept| kept.order);
        let taken = avc::reference(plan.number, plan.order);
        // It always builds on the last one that others could build on.
        let used = avc::reference(plan.number.saturating_sub(1), from);
        let describe = |info| vk::VideoEncodeH264DpbSlotInfoKHR::default().std_reference_info(info);
        let (mut taken, mut used) = (describe(&taken), describe(&used));
        avc::with_picture(plan, step, |picture| {
            self.order(
                orders,
                plan,
                (&raw const *picture).cast(),
                [(&raw mut taken).cast(), (&raw mut used).cast()],
            );
        });
    }

    /// Orders a picture. It is described by `picture`, and so are the place it takes and the one
    /// that it builds on.
    fn order(
        &self,
        orders: vk::CommandBuffer,
        plan: &Plan,
        picture: *const std::ffi::c_void,
        [taken, used]: [*mut std::ffi::c_void; 2],
    ) {
        let slot = |place: usize, layer, about| vk::VideoReferenceSlotInfoKHR {
            p_next: about,
            slot_index: place as i32,
            p_picture_resource: layer,
            ..vk::VideoReferenceSlotInfoKHR::default()
        };
        let layers = [plan.to, plan.from].map(|place| self.layer(place.unwrap_or(0)));
        let [to, from] = &layers;
        let to = plan.to.map(|place| slot(place, to, taken));
        let from: Vec<_> = plan
            .from
            .map(|place| slot(place, from, used))
            .into_iter()
            .collect();
        let source = vk::VideoPictureResourceInfoKHR::default()
            .coded_extent(self.shape.coded)
            .image_view_binding(self.source.view);
        let (_, colours) = self.shape.bytes();
        let (_, whole) = self.abilities.alignment;
        let room = (2 * colours * BYTES).next_multiple_of(whole as usize);
        let mut info = vk::VideoEncodeInfoKHR::default()
            .dst_buffer(self.stream.buffer)
            .dst_buffer_range(room as u64)
            .src_picture_resource(source)
            .reference_slots(&from);
        info.p_next = picture;
        info.p_setup_reference_slot = to.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
        // SAFETY: Everything that is lent to it outlives the call.
        unsafe { (self.gpu.encode.cmd_encode_video_khr)(orders, &raw const info) };
    }

    /// Encodes the picture on the desk. Whatever builds on nothing begins with the headers.
    pub(super) fn encode(&mut self, plan: &Plan, step: u32) -> Result<Vec<u8>, VideoError> {
        let (finest, coarsest) = self.abilities.steps;
        let step = (step as i32).clamp(finest, coarsest);
        if self.is_new {
            self.carrying.write(|orders| {
                self.carry(orders);
                Ok(())
            })?;
        }
        self.orders.write(|orders| {
            self.prepare(orders);
            self.encode_into(orders, plan, step);
            Ok(())
        })?;
        self.run()?;
        (self.is_fresh, self.is_new) = (false, false);
        self.collect(plan.from.is_none())
    }

    /// Lets the adapter do what was written down, and waits for it.
    fn run(&self) -> Result<(), VideoError> {
        let device = &self.gpu.device;
        let carrier = self.gpu.carrier.as_ref().unwrap_or(&self.gpu.encoder);
        let signal = [vk::SemaphoreSubmitInfo::default()
            .semaphore(self.core.brought)
            .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
        let wait = [vk::SemaphoreSubmitInfo::default()
            .semaphore(self.core.brought)
            .stage_mask(vk::PipelineStageFlags2::VIDEO_ENCODE_KHR)];
        let carry = [vk::CommandBufferSubmitInfo::default().command_buffer(self.carrying.buffer)];
        let encode = [vk::CommandBufferSubmitInfo::default().command_buffer(self.orders.buffer)];
        // SAFETY: Everything that is used stays until the adapter is done, because this waits.
        unsafe {
            let mut info = vk::SubmitInfo2::default().command_buffer_infos(&encode);
            if self.is_new {
                let first = vk::SubmitInfo2::default()
                    .command_buffer_infos(&carry)
                    .signal_semaphore_infos(&signal);
                device.queue_submit2(*carrier.queue(), &[first], vk::Fence::null())?;
                info = info.wait_semaphore_infos(&wait);
            }
            device.queue_submit2(*self.gpu.encoder.queue(), &[info], self.core.done)?;
            let done = [self.core.done];
            if let Err(error) = device.wait_for_fences(&done, true, PATIENCE) {
                // Nothing may be given back before.
                let _ = device.device_wait_idle();
                return Err(error.into());
            }
            device.reset_fences(&done)?;
        }
        Ok(())
    }

    /// Reads what came out.
    fn collect(&self, is_start: bool) -> Result<Vec<u8>, VideoError> {
        let mut told = [[0_u32; 3]];
        // SAFETY: There are three numbers: where it begins, how long it is, and how it went.
        unsafe {
            let flags = vk::QueryResultFlags::WITH_STATUS_KHR | vk::QueryResultFlags::WAIT;
            let queries = self.core.queries;
            let device = &self.gpu.device;
            device.get_query_pool_results(queries, 0, &mut told, flags)?;
        }
        let [[begin, length, status]] = told;
        if status.cast_signed() <= 0 {
            let status = status.cast_signed();
            return Err(VideoError::Broken(format!("a picture failed: {status}")));
        }
        let (begin, length) = (begin as usize, length as usize);
        let stream = self.stream.read()?;
        let found = stream.get(begin..begin + length);
        let found = found.ok_or_else(|| VideoError::Broken("it has lost count".to_owned()))?;
        let header = if is_start { &self.header[..] } else { &[] };
        Ok([header, found].concat())
    }
}

/// Fills a table row by row, and goes on with the last one below them.
fn spread<R: Copy>(
    table: &mut [u8],
    width: usize,
    rows: impl ExactSizeIterator<Item = R>,
    fill: impl Fn(R, &mut [u8]),
) {
    let mut last = None;
    let mut rows = rows;
    for target in table.chunks_exact_mut(width) {
        last = rows.next().or(last);
        if let Some(row) = last {
            fill(row, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::profile::operation;
    use super::*;

    #[test]
    fn what_is_not_shown_looks_like_the_edge() {
        let rows = [[1, 2], [3, 4]];
        let mut table = [0; 12];
        spread(&mut table, 3, rows.iter(), |row, target| {
            target[..2].copy_from_slice(row);
            target[2] = row[1];
        });
        assert_eq!(table, [1, 2, 2, 3, 4, 4, 3, 4, 4, 3, 4, 4]);
    }

    #[test]
    fn shapes_consist_of_whole_blocks() {
        let shape = Shape::new(Size::new(1920, 1080), 60);
        assert_eq!((shape.coded.width, shape.coded.height), (1920, 1088));
        assert_eq!(shape.bytes(), (1920 * 1088, 1920 * 544));
        assert!(operation(Format::Av1).is_empty());
    }
}
