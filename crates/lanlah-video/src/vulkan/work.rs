//! What it takes to get work done on an adapter: a session with its memory, orders for a queue,
//! and somebody who waits until all of it is done.

use std::ffi::c_void;
use std::sync::Arc;

use ash::vk;

use super::gpu::{Gpu, Lane};
use crate::codec::VideoError;
use crate::picture::Size;

/// Nanoseconds that an adapter may take for a picture. Something is wrong then.
const PATIENCE: u64 = 2_000_000_000;
/// Whatever is done to a picture is done to its brightness and to its colours.
const PLANES: [vk::ImageAspectFlags; 2] =
    [vk::ImageAspectFlags::PLANE_0, vk::ImageAspectFlags::PLANE_1];
/// How brightness and colours are kept.
pub(super) const PICTURES: vk::Format = vk::Format::G8_B8R8_2PLANE_420_UNORM;

/// A size as Vulkan wants to have it.
pub(super) const fn extent(size: Size) -> vk::Extent2D {
    vk::Extent2D {
        width: size.width,
        height: size.height,
    }
}

/// Commands for one queue.
pub(super) struct Orders {
    gpu: Arc<Gpu>,
    pool: vk::CommandPool,
    buffer: vk::CommandBuffer,
}

impl Orders {
    pub(super) fn new(gpu: &Arc<Gpu>, lane: &Lane) -> Result<Self, VideoError> {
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
    pub(super) fn write(&self, work: impl FnOnce(vk::CommandBuffer)) -> Result<(), VideoError> {
        let info = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: Nothing runs that was written before, because everybody waits for it.
        unsafe {
            self.gpu.device.begin_command_buffer(self.buffer, &info)?;
            work(self.buffer);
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

/// Lets two queues work one after the other, and waits until both are done.
pub(super) struct Relay {
    gpu: Arc<Gpu>,
    /// Says that the first one is done, and that everything is.
    handed: vk::Semaphore,
    done: vk::Fence,
}

impl Relay {
    pub(super) fn new(gpu: &Arc<Gpu>) -> Result<Self, VideoError> {
        let mut relay = Self {
            gpu: Arc::clone(gpu),
            handed: vk::Semaphore::null(),
            done: vk::Fence::null(),
        };
        let device = &gpu.device;
        // SAFETY: Whatever was made before something goes wrong is given back when this goes.
        unsafe {
            relay.handed = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
            relay.done = device.create_fence(&vk::FenceCreateInfo::default(), None)?;
        }
        Ok(relay)
    }

    /// Lets queues do what was written down for them, and waits for it. If there are two, the
    /// second one begins when the first one is done.
    pub(super) fn run(&self, work: &[(&Lane, &Orders)]) -> Result<(), VideoError> {
        debug_assert!(work.len() <= 2, "nobody could tell the others to go on");
        let result = self.order(work);
        if result.is_err() {
            // Nothing may be given back before.
            // SAFETY: A plain call.
            let _ = unsafe { self.gpu.device.device_wait_idle() };
        }
        Ok(result?)
    }

    fn order(&self, work: &[(&Lane, &Orders)]) -> Result<(), vk::Result> {
        let device = &self.gpu.device;
        let handed = [vk::SemaphoreSubmitInfo::default()
            .semaphore(self.handed)
            .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
        for (number, (lane, orders)) in work.iter().enumerate() {
            let orders = [vk::CommandBufferSubmitInfo::default().command_buffer(orders.buffer)];
            let mut info = vk::SubmitInfo2::default().command_buffer_infos(&orders);
            let mut done = vk::Fence::null();
            if number > 0 {
                info = info.wait_semaphore_infos(&handed);
            }
            if number + 1 == work.len() {
                done = self.done;
            } else {
                info = info.signal_semaphore_infos(&handed);
            }
            // SAFETY: Everything that is used stays until the adapter is done, because `run`
            // waits for that.
            unsafe { device.queue_submit2(*lane.queue(), &[info], done) }?;
        }
        let done = [self.done];
        // SAFETY: Somebody was just told to signal it.
        unsafe {
            device.wait_for_fences(&done, true, PATIENCE)?;
            device.reset_fences(&done)
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        let device = &self.gpu.device;
        // SAFETY: Nothing runs any more, and what was never made is ignored.
        unsafe {
            device.destroy_fence(self.done, None);
            device.destroy_semaphore(self.handed, None);
        }
    }
}

/// The session itself, with its memory.
pub(super) struct Core {
    gpu: Arc<Gpu>,
    pub(super) session: vk::VideoSessionKHR,
    memories: Vec<vk::DeviceMemory>,
}

impl Core {
    pub(super) fn new(
        gpu: &Arc<Gpu>,
        info: &vk::VideoSessionCreateInfoKHR<'_>,
    ) -> Result<Self, VideoError> {
        let mut core = Self {
            gpu: Arc::clone(gpu),
            session: vk::VideoSessionKHR::null(),
            memories: Vec::new(),
        };
        let make = gpu.video.create_video_session_khr;
        let device = gpu.device.handle();
        // SAFETY: Everything that is lent to it outlives the call.
        unsafe { make(device, info, std::ptr::null(), &raw mut core.session) }.result()?;
        core.give_memory()?;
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

impl Drop for Core {
    fn drop(&mut self) {
        let device = &self.gpu.device;
        // SAFETY: Nothing runs any more, and what was never made is ignored.
        unsafe {
            let give_back = self.gpu.video.destroy_video_session_khr;
            give_back(device.handle(), self.session, std::ptr::null());
            for memory in &self.memories {
                device.free_memory(*memory, None);
            }
        }
    }
}

/// What a session knows about its pictures.
pub(super) struct Headers {
    gpu: Arc<Gpu>,
    pub(super) handle: vk::VideoSessionParametersKHR,
}

impl Headers {
    /// Describes pictures to a session.
    ///
    /// # Safety
    ///
    /// `about` leads to a description for the format of the session, with everything that belongs
    /// to it.
    pub(super) unsafe fn new(core: &Core, about: *const c_void) -> Result<Self, VideoError> {
        let info = vk::VideoSessionParametersCreateInfoKHR {
            p_next: about,
            video_session: core.session,
            ..vk::VideoSessionParametersCreateInfoKHR::default()
        };
        let gpu = &core.gpu;
        let mut handle = vk::VideoSessionParametersKHR::null();
        let make = gpu.video.create_video_session_parameters_khr;
        let (device, none) = (gpu.device.handle(), std::ptr::null());
        // SAFETY: Everything that is lent to it outlives the call.
        unsafe { make(device, &raw const info, none, &raw mut handle) }.result()?;
        Ok(Self {
            gpu: Arc::clone(gpu),
            handle,
        })
    }
}

impl Drop for Headers {
    fn drop(&mut self) {
        let give_back = self.gpu.video.destroy_video_session_parameters_khr;
        // SAFETY: Nothing runs any more.
        unsafe { give_back(self.gpu.device.handle(), self.handle, std::ptr::null()) };
    }
}

/// Where a picture lies in ordinary memory, and in a layer on the adapter: all of its brightness,
/// and then its colours.
pub(super) fn parts(coded: vk::Extent2D, layer: u32) -> [vk::BufferImageCopy; 2] {
    let vk::Extent2D { width, height } = coded;
    let pixels = u64::from(width) * u64::from(height);
    let part = |offset, half, plane| {
        let layers = vk::ImageSubresourceLayers::default()
            .aspect_mask(plane)
            .base_array_layer(layer)
            .layer_count(1);
        vk::BufferImageCopy::default()
            .buffer_offset(offset)
            .image_subresource(layers)
            .image_extent(vk::Extent3D {
                width: width / half,
                height: height / half,
                depth: 1,
            })
    };
    let [brightness, colours] = PLANES;
    [part(0, 1, brightness), part(pixels, 2, colours)]
}
