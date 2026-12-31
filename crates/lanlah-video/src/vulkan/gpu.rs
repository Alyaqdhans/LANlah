//! A graphics adapter that can encode or decode, and the memory on it.

use std::ffi::CStr;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use ash::{khr, vk};

use super::profile;
use super::work::PICTURES;
use crate::card;
use crate::codec::VideoError;
use crate::format::{Format, Formats};

/// What an adapter is used for. For each of them, it is opened on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Task {
    Encode,
    Decode,
}

impl Task {
    /// Everything that is needed for it, whatever the format is.
    const fn needs(self) -> [&'static CStr; 2] {
        let queue = match self {
            Self::Encode => khr::video_encode_queue::NAME,
            Self::Decode => khr::video_decode_queue::NAME,
        };
        [khr::video_queue::NAME, queue]
    }

    const fn verb(self) -> &'static str {
        match self {
            Self::Encode => "encode",
            Self::Decode => "decode",
        }
    }
}

impl From<vk::Result> for VideoError {
    fn from(error: vk::Result) -> Self {
        Self::Broken(error.to_string())
    }
}

/// A queue of an adapter. Only one thread may use it at a time.
pub(super) struct Lane {
    pub(super) family: u32,
    queue: Mutex<vk::Queue>,
}

impl Lane {
    pub(super) fn queue(&self) -> MutexGuard<'_, vk::Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The library of the system, and how this program uses it.
struct Library {
    instance: ash::Instance,
    entry: ash::Entry,
}

impl Library {
    fn open() -> Result<Self, VideoError> {
        let missing = |error: &dyn ToString| VideoError::Unsupported(error.to_string());
        // SAFETY: The library of the system is what it says it is.
        let entry = unsafe { ash::Entry::load() }.map_err(|error| missing(&error))?;
        // SAFETY: Plain calls.
        unsafe {
            let version = entry.try_enumerate_instance_version()?;
            if version.is_none_or(|version| version < vk::API_VERSION_1_3) {
                return Err(missing(&"Vulkan is too old"));
            }
            let about = vk::ApplicationInfo::default()
                .application_name(c"LANlah")
                .api_version(vk::API_VERSION_1_3);
            let info = vk::InstanceCreateInfo::default().application_info(&about);
            // The library can be there without a driver for any adapter.
            let instance = entry.create_instance(&info, None);
            let instance = instance.map_err(|error| missing(&error))?;
            Ok(Self { instance, entry })
        }
    }
}

impl Library {
    /// All adapters: the one that the user has chosen, and then those that save power.
    fn adapters(&self) -> Result<Vec<vk::PhysicalDevice>, VideoError> {
        // SAFETY: Plain calls about adapters that were just returned.
        unsafe {
            let mut all = self.instance.enumerate_physical_devices()?;
            all.sort_by_key(|adapter| {
                let about = self.instance.get_physical_device_properties(*adapter);
                let is_wished = card::aimed().is_some_and(|card| {
                    (card.vendor, card.device) == (about.vendor_id, about.device_id)
                });
                let is_own = about.device_type != vk::PhysicalDeviceType::INTEGRATED_GPU;
                (!is_wished, is_own)
            });
            Ok(all)
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: Every adapter keeps it, so all of them are closed.
        unsafe { self.instance.destroy_instance(None) };
    }
}

/// A graphics adapter that can encode or decode.
pub(super) struct Gpu {
    task: Task,
    /// Who has made it, and which one it is.
    id: (u32, u32),
    pub(super) name: Arc<str>,
    pub(super) formats: Formats,
    pub(super) physical: vk::PhysicalDevice,
    memory: vk::PhysicalDeviceMemoryProperties,
    /// Asks what the adapter can do.
    pub(super) asks: khr::video_queue::InstanceFn,
    pub(super) device: ash::Device,
    pub(super) video: khr::video_queue::DeviceFn,
    /// Only one of them may be used, depending on what it is there for.
    pub(super) encode: khr::video_encode_queue::DeviceFn,
    pub(super) decode: khr::video_decode_queue::DeviceFn,
    /// One queue does the work. If it cannot copy, another one carries the pictures.
    pub(super) worker: Lane,
    pub(super) carrier: Option<Lane>,
    _library: Arc<Library>,
}

/// Adapters that are in use. To open one takes a while.
static OPEN: Mutex<Vec<Weak<Gpu>>> = Mutex::new(Vec::new());

#[cfg(test)]
thread_local! {
    /// Whether another queue has to copy, even if that is not necessary. The adapters of some
    /// makers cannot do without, and nobody has all of them.
    pub(super) static NEEDS_CARRIER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn needs_carrier() -> bool {
    #[cfg(test)]
    return NEEDS_CARRIER.get();
    #[cfg(not(test))]
    false
}

/// What a queue family can do.
struct Family {
    flags: vk::QueueFlags,
    videos: vk::VideoCodecOperationFlagsKHR,
}

impl Family {
    /// Whether it can copy. Those that can draw or compute never say so.
    fn copies(&self) -> bool {
        let any = vk::QueueFlags::TRANSFER | vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE;
        self.flags.intersects(any)
    }
}

impl Gpu {
    /// Tries one adapter after the other until something works. Those that are in use come first,
    /// and then the ones that save power. Whoever plays needs all of the other one.
    pub(super) fn first<T>(
        task: Task,
        mut run: impl FnMut(&Arc<Self>) -> Result<T, VideoError>,
    ) -> Result<T, VideoError> {
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|gpu| gpu.strong_count() > 0);
        let known: Vec<_> = open.iter().filter_map(Weak::upgrade).collect();
        let needs_carrier = needs_carrier();
        let is_fit =
            |gpu: &Arc<Self>| gpu.task == task && (!needs_carrier || gpu.carrier.is_some());
        let known: Vec<_> = known.into_iter().filter(is_fit).collect();
        let mut problem = VideoError::Unsupported(format!("no adapter can {}", task.verb()));
        for gpu in &known {
            match run(gpu) {
                Ok(result) => return Ok(result),
                Err(error) => problem = error,
            }
        }
        let library = Arc::new(Library::open()?);
        for physical in library.adapters()? {
            // SAFETY: It was just returned.
            let gpu = match unsafe { Self::open(&library, physical, task) } {
                Ok(Some(gpu)) => Arc::new(gpu),
                Ok(None) => continue,
                Err(error) => {
                    problem = error;
                    continue;
                }
            };
            if known.iter().any(|known| known.id == gpu.id) {
                continue;
            }
            match run(&gpu) {
                Ok(result) => {
                    open.push(Arc::downgrade(&gpu));
                    return Ok(result);
                }
                Err(error) => problem = error,
            }
        }
        Err(problem)
    }

    /// Opens an adapter, if it can do that.
    ///
    /// # Safety
    ///
    /// The library knows the adapter.
    unsafe fn open(
        library: &Arc<Library>,
        physical: vk::PhysicalDevice,
        task: Task,
    ) -> Result<Option<Self>, VideoError> {
        let Library { instance, entry } = &**library;
        // SAFETY: Plain calls about an adapter that exists.
        unsafe {
            let about = instance.get_physical_device_properties(physical);
            if about.api_version < vk::API_VERSION_1_3 {
                return Ok(None);
            }
            let known = instance.enumerate_device_extension_properties(physical)?;
            let has = |name: &CStr| {
                let mut names = known.iter().map(|known| known.extension_name_as_c_str());
                names.any(|known| known == Ok(name))
            };
            let needed = task.needs();
            if !needed.iter().all(|name| has(name)) {
                return Ok(None);
            }
            let families = families(instance, physical);
            let formats: Formats = [Format::Hevc, Format::H264]
                .into_iter()
                .filter(|format| {
                    let operation = profile::operation(task, *format);
                    let can = |family: &Family| family.videos.contains(operation);
                    has(profile::extension(task, *format)) && families.iter().any(can)
                })
                .collect();
            let is_fit = |family: &Family| {
                let mut formats = formats.iter();
                formats.any(|format| family.videos.contains(profile::operation(task, format)))
            };
            let Some(worker) = families.iter().position(is_fit) else {
                return Ok(None);
            };
            let carrier = if families[worker].copies() && !needs_carrier() {
                None
            } else {
                let mut others = families.iter().enumerate();
                let other = others.find(|(place, family)| *place != worker && family.copies());
                other.map(|(place, _)| place)
            };
            let first = [1.0_f32];
            let queues: Vec<_> = [Some(worker), carrier]
                .into_iter()
                .flatten()
                .map(|family| {
                    vk::DeviceQueueCreateInfo::default()
                        .queue_family_index(family as u32)
                        .queue_priorities(&first)
                })
                .collect();
            let own = formats
                .iter()
                .map(|format| profile::extension(task, format));
            let names: Vec<_> = needed.into_iter().chain(own).map(CStr::as_ptr).collect();
            let mut features = vk::PhysicalDeviceVulkan13Features::default().synchronization2(true);
            let info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_extension_names(&names)
                .push_next(&mut features);
            let device = instance.create_device(physical, &info, None)?;
            let lane = |family: usize| Lane {
                family: family as u32,
                queue: Mutex::new(device.get_device_queue(family as u32, 0)),
            };
            let name = about.device_name_as_c_str().unwrap_or(c"?");
            Ok(Some(Self {
                task,
                id: (about.vendor_id, about.device_id),
                name: name.to_string_lossy().into(),
                formats,
                physical,
                memory: instance.get_physical_device_memory_properties(physical),
                asks: khr::video_queue::Instance::new(entry, instance)
                    .fp()
                    .clone(),
                video: khr::video_queue::Device::new(instance, &device)
                    .fp()
                    .clone(),
                encode: khr::video_encode_queue::Device::new(instance, &device)
                    .fp()
                    .clone(),
                decode: khr::video_decode_queue::Device::new(instance, &device)
                    .fp()
                    .clone(),
                worker: lane(worker),
                carrier: carrier.map(lane),
                device,
                _library: Arc::clone(library),
            }))
        }
    }

    /// Whether the quickest level of its encoder is as good as the others. That was measured with
    /// an RTX 2060.
    pub(super) const fn is_good_when_quick(&self) -> bool {
        const NVIDIA: u32 = 0x10de;
        self.id.0 == NVIDIA
    }

    /// The families that something has to belong to that is filled by one queue and read by the
    /// other.
    pub(super) fn sharers(&self) -> Vec<u32> {
        let carrier = self.carrier.as_ref().map(|lane| lane.family);
        [Some(self.worker.family), carrier]
            .into_iter()
            .flatten()
            .collect()
    }

    /// Takes memory for something. It has everything that is `needed`, and also what is `better`
    /// if there is any like that. Returns it together with what it has.
    fn take(
        &self,
        size: vk::MemoryRequirements,
        needed: vk::MemoryPropertyFlags,
        better: vk::MemoryPropertyFlags,
    ) -> Result<(vk::DeviceMemory, vk::MemoryPropertyFlags), VideoError> {
        let kinds = self.memory.memory_types_as_slice();
        let find = |wanted: vk::MemoryPropertyFlags| {
            let mut kinds = kinds.iter().enumerate();
            kinds.find(|(place, kind)| {
                size.memory_type_bits & (1 << place) != 0 && kind.property_flags.contains(wanted)
            })
        };
        let none = || VideoError::Unsupported("no such memory".to_owned());
        let found = find(needed | better).or_else(|| find(needed));
        let (place, kind) = found.ok_or_else(none)?;
        let info = vk::MemoryAllocateInfo::default()
            .allocation_size(size.size)
            .memory_type_index(place as u32);
        // SAFETY: The kind of memory exists.
        let memory = unsafe { self.device.allocate_memory(&info, None) }?;
        Ok((memory, kind.property_flags))
    }

    /// Takes memory that only the adapter uses.
    pub(super) fn take_own(
        &self,
        size: vk::MemoryRequirements,
    ) -> Result<vk::DeviceMemory, VideoError> {
        let (none, own) = (
            vk::MemoryPropertyFlags::empty(),
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        );
        Ok(self.take(size, none, own)?.0)
    }
}

/// What every queue family of an adapter can do.
fn families(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Vec<Family> {
    // SAFETY: Plain calls. There is room for as many as there are.
    unsafe {
        let count = instance.get_physical_device_queue_family_properties2_len(physical);
        let mut videos = vec![vk::QueueFamilyVideoPropertiesKHR::default(); count];
        let mut all: Vec<_> = videos
            .iter_mut()
            .map(|video| vk::QueueFamilyProperties2::default().push_next(video))
            .collect();
        instance.get_physical_device_queue_family_properties2(physical, &mut all);
        let flags: Vec<_> = all
            .iter()
            .map(|family| family.queue_family_properties.queue_flags)
            .collect();
        let both = flags.into_iter().zip(videos);
        both.map(|(flags, video)| Family {
            flags,
            videos: video.video_codec_operations,
        })
        .collect()
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: Whatever was made on it keeps it, so all of that is gone.
        unsafe {
            let _ = self.device.device_wait_idle();
            self.device.destroy_device(None);
        }
    }
}

/// Memory that this computer and the adapter both use.
pub(super) struct Room {
    gpu: Arc<Gpu>,
    pub(super) buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    place: NonNull<u8>,
    size: usize,
    /// Whether what one side writes has to be announced to the other.
    is_shy: bool,
}

// SAFETY: The memory belongs to it alone, and everything goes through its methods.
unsafe impl Send for Room {}

impl Room {
    /// Room for so many bytes. If it is for a video queue, that has to know the profile.
    pub(super) fn new(
        gpu: &Arc<Gpu>,
        size: usize,
        usage: vk::BufferUsageFlags,
        profile: Option<&vk::VideoProfileInfoKHR<'_>>,
    ) -> Result<Self, VideoError> {
        let profiles: Vec<_> = profile.copied().into_iter().collect();
        let mut list = vk::VideoProfileListInfoKHR::default().profiles(&profiles);
        let mut info = vk::BufferCreateInfo::default()
            .size(size as u64)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        if !profiles.is_empty() {
            info = info.push_next(&mut list);
        }
        let device = &gpu.device;
        // SAFETY: Everything that was made is given back if something goes wrong.
        unsafe {
            let buffer = device.create_buffer(&info, None)?;
            let needed = vk::MemoryPropertyFlags::HOST_VISIBLE;
            let better = vk::MemoryPropertyFlags::HOST_CACHED;
            let size_there = device.get_buffer_memory_requirements(buffer);
            let (memory, kind) = match gpu.take(size_there, needed, better) {
                Ok(taken) => taken,
                Err(error) => {
                    device.destroy_buffer(buffer, None);
                    return Err(error);
                }
            };
            let place = device
                .bind_buffer_memory(buffer, memory, 0)
                .and_then(|()| {
                    let all = vk::MemoryMapFlags::empty();
                    device.map_memory(memory, 0, vk::WHOLE_SIZE, all)
                })
                .map(|place| NonNull::new(place.cast::<u8>()));
            let Ok(Some(place)) = place else {
                device.destroy_buffer(buffer, None);
                device.free_memory(memory, None);
                return Err(VideoError::Broken("no room".to_owned()));
            };
            Ok(Self {
                gpu: Arc::clone(gpu),
                buffer,
                memory,
                place,
                size,
                is_shy: !kind.contains(vk::MemoryPropertyFlags::HOST_COHERENT),
            })
        }
    }

    pub(super) const fn size(&self) -> usize {
        self.size
    }

    const fn range(&self) -> vk::MappedMemoryRange<'static> {
        vk::MappedMemoryRange {
            s_type: vk::StructureType::MAPPED_MEMORY_RANGE,
            p_next: std::ptr::null(),
            memory: self.memory,
            offset: 0,
            size: vk::WHOLE_SIZE,
            _marker: std::marker::PhantomData,
        }
    }

    /// Fills it. The adapter must not use it at the moment.
    pub(super) fn fill<T>(&mut self, work: impl FnOnce(&mut [u8]) -> T) -> Result<T, VideoError> {
        // SAFETY: It is as large as that, and nobody else uses it.
        let bytes = unsafe { std::slice::from_raw_parts_mut(self.place.as_ptr(), self.size) };
        let result = work(bytes);
        if self.is_shy {
            // SAFETY: It belongs to the memory that is mapped.
            unsafe { self.gpu.device.flush_mapped_memory_ranges(&[self.range()]) }?;
        }
        Ok(result)
    }

    /// What the adapter has written. It must be done with that.
    pub(super) fn read(&self) -> Result<&[u8], VideoError> {
        if self.is_shy {
            // SAFETY: It belongs to the memory that is mapped.
            unsafe {
                self.gpu
                    .device
                    .invalidate_mapped_memory_ranges(&[self.range()])
            }?;
        }
        // SAFETY: It is as large as that, and nobody else uses it.
        Ok(unsafe { std::slice::from_raw_parts(self.place.as_ptr(), self.size) })
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        // SAFETY: Whoever has used it waits until the adapter is done.
        unsafe {
            self.gpu.device.destroy_buffer(self.buffer, None);
            self.gpu.device.free_memory(self.memory, None);
        }
    }
}

/// Pictures on the adapter, in several layers.
pub(super) struct Sheet {
    gpu: Arc<Gpu>,
    pub(super) image: vk::Image,
    pub(super) view: vk::ImageView,
    memory: vk::DeviceMemory,
}

impl Sheet {
    pub(super) fn new(
        gpu: &Arc<Gpu>,
        extent: vk::Extent2D,
        layers: u32,
        usage: vk::ImageUsageFlags,
        profile: &vk::VideoProfileInfoKHR<'_>,
    ) -> Result<Self, VideoError> {
        let form = form(gpu, usage, profile)?;
        let profiles = [*profile];
        let mut list = vk::VideoProfileListInfoKHR::default().profiles(&profiles);
        let sharers = gpu.sharers();
        let carried = vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::TRANSFER_SRC;
        let is_shared = usage.intersects(carried) && sharers.len() > 1;
        let mut info = vk::ImageCreateInfo::default()
            .flags(form.image_create_flags)
            .image_type(vk::ImageType::TYPE_2D)
            .format(form.format)
            .extent(extent.into())
            .mip_levels(1)
            .array_layers(layers)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(form.image_tiling)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut list);
        if is_shared {
            info = info
                .sharing_mode(vk::SharingMode::CONCURRENT)
                .queue_family_indices(&sharers);
        }
        let device = &gpu.device;
        // SAFETY: Everything that was made is given back if something goes wrong.
        unsafe {
            let image = device.create_image(&info, None)?;
            let memory = match gpu.take_own(device.get_image_memory_requirements(image)) {
                Ok(memory) => memory,
                Err(error) => {
                    device.destroy_image(image, None);
                    return Err(error);
                }
            };
            let view = device.bind_image_memory(image, memory, 0).and_then(|()| {
                let kind = if layers > 1 {
                    vk::ImageViewType::TYPE_2D_ARRAY
                } else {
                    vk::ImageViewType::TYPE_2D
                };
                let info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(kind)
                    .format(form.format)
                    .subresource_range(all_layers(layers));
                device.create_image_view(&info, None)
            });
            match view {
                Ok(view) => Ok(Self {
                    gpu: Arc::clone(gpu),
                    image,
                    view,
                    memory,
                }),
                Err(error) => {
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                    Err(error.into())
                }
            }
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: Whoever has used it waits until the adapter is done.
        unsafe {
            self.gpu.device.destroy_image_view(self.view, None);
            self.gpu.device.destroy_image(self.image, None);
            self.gpu.device.free_memory(self.memory, None);
        }
    }
}

/// Everything of a picture in so many layers.
pub(super) fn all_layers(layers: u32) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .level_count(1)
        .layer_count(layers)
}

/// How pictures with 8 bits, and colours for every second pixel, have to be made for a use.
fn form(
    gpu: &Gpu,
    usage: vk::ImageUsageFlags,
    profile: &vk::VideoProfileInfoKHR<'_>,
) -> Result<vk::VideoFormatPropertiesKHR<'static>, VideoError> {
    let profiles = [*profile];
    let mut list = vk::VideoProfileListInfoKHR::default().profiles(&profiles);
    let info = vk::PhysicalDeviceVideoFormatInfoKHR::default()
        .image_usage(usage)
        .push_next(&mut list);
    let ask = gpu.asks.get_physical_device_video_format_properties_khr;
    let mut count = 0;
    // SAFETY: There is room for as many answers as there are.
    let all = unsafe {
        ask(
            gpu.physical,
            &raw const info,
            &raw mut count,
            std::ptr::null_mut(),
        )
        .result()?;
        let mut all = vec![vk::VideoFormatPropertiesKHR::default(); count as usize];
        ask(
            gpu.physical,
            &raw const info,
            &raw mut count,
            all.as_mut_ptr(),
        )
        .result()?;
        all
    };
    let found = all.into_iter().find(|form| form.format == PICTURES);
    found.ok_or_else(|| VideoError::Unsupported("no such pictures".to_owned()))
}
