//! Puts still pictures on the screen.
//!
//! Every picture is handed to the graphics adapter once and stays there while somebody looks
//! at it. Movies use the same few buffers again and again, see `film.rs` for the reasons.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::Rectangle;
use iced::advanced::graphics::Viewport;
use iced_wgpu::primitive::{Pipeline, Primitive, Renderer as _};
use iced_wgpu::wgpu;
use lanlah_engine::pictures::Picture;

use crate::render::Renderer;

/// Buffers for a picture that is replaced by others.
const BUFFERS: usize = 3;
/// How long pictures are kept that nobody looks at.
const UNUSED: Duration = Duration::from_secs(4);
/// Ways to look at a picture that are remembered.
const LOOKS: usize = 64;
/// Bytes from one of them to the next.
const STEP: u64 = 256;
/// Bytes of one: where the part begins, how large it is, and how opaque it is.
const LOOK: u64 = 32;

/// Which part of a picture is shown, and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    /// The part, from 0 to 1.
    pub(crate) part: Rectangle,
    /// From 0 to 1.
    pub(crate) opacity: f32,
}

impl Look {
    /// All of it.
    pub(crate) const WHOLE: Self = Self {
        part: Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        opacity: 1.0,
    };

    fn encode(self) -> [u8; LOOK as usize] {
        let Rectangle {
            x,
            y,
            width,
            height,
        } = self.part;
        let mut bytes = [0; LOOK as usize];
        let (places, _) = bytes.as_chunks_mut::<4>();
        let values = [x, y, width, height, self.opacity];
        for (place, value) in places.iter_mut().zip(values) {
            *place = value.to_le_bytes();
        }
        bytes
    }
}

/// Draws a picture. If it belongs to a movie, that has a number, and the pictures of it
/// replace each other.
pub(crate) fn put(
    renderer: &mut Renderer,
    bounds: Rectangle,
    picture: &Arc<Picture>,
    movie: Option<u64>,
    look: Look,
) {
    let copy = Copy {
        key: movie.map_or(Key::Still(Arc::as_ptr(picture) as usize), Key::Movie),
        picture: Arc::clone(picture),
        look,
    };
    renderer.draw_primitive(bounds, copy);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    /// Where it is in memory. It stays there as long as anybody knows it.
    Still(usize),
    Movie(u64),
}

/// A picture that has to be shown.
#[derive(Debug)]
struct Copy {
    key: Key,
    picture: Arc<Picture>,
    look: Look,
}

impl Primitive for Copy {
    type Pipeline = Press;

    fn prepare(
        &self,
        pipeline: &mut Press,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        pipeline.load(device, queue, self);
        pipeline.look(queue, self.look);
    }

    fn draw(&self, pipeline: &Press, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        let mut looks = pipeline.looks.iter();
        let look = looks.position(|(look, _)| *look == self.look);
        if let (Some(plate), Some(look)) = (pipeline.plates.get(&self.key), look)
            && plate.shown.is_some()
        {
            let offset = look as u32 * STEP as u32;
            render_pass.set_pipeline(&pipeline.pipeline);
            render_pass.set_bind_group(0, &plate.group, &[]);
            render_pass.set_bind_group(1, &pipeline.looks_group, &[offset]);
            render_pass.draw(0..4, 0..1);
        }
        true
    }
}

/// What the graphics adapter needs to show pictures.
pub(crate) struct Press {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    plates: HashMap<Key, Plate>,
    /// Ways to look at pictures, and when they were used last.
    looks: Vec<(Look, Instant)>,
    looks_buffer: wgpu::Buffer,
    looks_group: wgpu::BindGroup,
}

/// A picture that the graphics adapter has.
struct Plate {
    size: (u32, u32),
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
    /// Empty for pictures that never change.
    buffers: Vec<Buffer>,
    shown: Option<Arc<Picture>>,
    used: Instant,
}

/// Memory that both the processor and the graphics adapter can reach.
struct Buffer {
    buffer: wgpu::Buffer,
    /// Whether the graphics adapter is done with it.
    is_free: Arc<AtomicBool>,
}

/// Bytes from one row to the next, as the graphics adapter wants it.
const fn stride(width: u32) -> u64 {
    (width as u64 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64)
}

fn buffer(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("a picture"),
        size: stride(width) * u64::from(height),
        usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: true,
    })
}

impl Press {
    fn plate(&self, device: &wgpu::Device, size: (u32, u32), is_movie: bool) -> Plate {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("a picture"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&<_>::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("a picture"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let buffers = (0..if is_movie { BUFFERS } else { 0 }).map(|_| Buffer {
            buffer: buffer(device, size),
            is_free: Arc::new(AtomicBool::new(true)),
        });
        Plate {
            size,
            texture,
            group,
            buffers: buffers.collect(),
            shown: None,
            used: Instant::now(),
        }
    }

    /// Makes sure that the graphics adapter has a picture.
    fn load(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, copy: &Copy) {
        let size = (copy.picture.width, copy.picture.height);
        let most = device.limits().max_texture_dimension_2d;
        if size.0.min(size.1) == 0 || size.0.max(size.1) > most {
            return;
        }
        let is_fitting = |plate: &Plate| plate.size == size;
        if !self.plates.get(&copy.key).is_some_and(is_fitting) {
            let plate = self.plate(device, size, matches!(copy.key, Key::Movie(_)));
            self.plates.insert(copy.key, plate);
        }
        let Some(plate) = self.plates.get_mut(&copy.key) else {
            return;
        };
        plate.used = Instant::now();
        let is_shown = |shown: &Arc<Picture>| Arc::ptr_eq(shown, &copy.picture);
        if !plate.shown.as_ref().is_some_and(is_shown) && plate.fill(device, queue, &copy.picture) {
            plate.shown = Some(Arc::clone(&copy.picture));
        }
    }

    /// Makes sure that the graphics adapter knows a way to look at pictures.
    fn look(&mut self, queue: &wgpu::Queue, look: Look) {
        let now = Instant::now();
        if let Some((_, used)) = self.looks.iter_mut().find(|(known, _)| *known == look) {
            *used = now;
            return;
        }
        let place = if self.looks.len() < LOOKS {
            self.looks.push((look, now));
            self.looks.len() - 1
        } else {
            let ages = self.looks.iter().enumerate();
            let oldest = ages.min_by_key(|(_, (_, used))| *used);
            let place = oldest.map_or(0, |(place, _)| place);
            self.looks[place] = (look, now);
            place
        };
        queue.write_buffer(&self.looks_buffer, place as u64 * STEP, &look.encode());
    }
}

impl Plate {
    /// Hands a picture over. Returns whether there was a buffer for it.
    fn fill(&self, device: &wgpu::Device, queue: &wgpu::Queue, picture: &Picture) -> bool {
        let new;
        let (buffer, is_free) = if self.buffers.is_empty() {
            new = buffer(device, self.size);
            (&new, None)
        } else {
            let mut buffers = self.buffers.iter();
            let free = buffers.find(|buffer| buffer.is_free.load(Ordering::Acquire));
            let Some(Buffer { buffer, is_free }) = free else {
                return false;
            };
            is_free.store(false, Ordering::Relaxed);
            (buffer, Some(is_free))
        };
        let (width, stride) = (self.size.0 as usize * 4, stride(self.size.0));
        {
            let mut memory = buffer.slice(..).get_mapped_range_mut();
            let rows = memory.chunks_mut(stride as usize);
            for (target, source) in rows.zip(picture.pixels.chunks_exact(width)) {
                target[..width].copy_from_slice(source);
            }
        }
        buffer.unmap();
        let mut encoder = device.create_command_encoder(&<_>::default());
        encoder.copy_buffer_to_texture(
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride as u32),
                    rows_per_image: None,
                },
            },
            self.texture.as_image_copy(),
            self.texture.size(),
        );
        queue.submit([encoder.finish()]);
        if let Some(is_free) = is_free {
            let is_free = Arc::clone(is_free);
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Write, move |result| {
                    if result.is_ok() {
                        is_free.store(true, Ordering::Release);
                    }
                });
        }
        true
    }
}

impl Pipeline for Press {
    #[expect(clippy::too_many_lines, reason = "wgpu wants to know everything")]
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("press.wgsl"));
        let looks_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("looks"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(LOOK),
                },
                count: None,
            }],
        });
        let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("a picture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pictures"),
            bind_group_layouts: &[&picture_layout, &looks_layout],
            push_constant_ranges: &[],
        });
        let is_linear = if format.is_srgb() { 1.0 } else { 0.0 };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pictures"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("stretch"),
                compilation_options: <_>::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..<_>::default()
            },
            depth_stencil: None,
            multisample: <_>::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("develop"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[("is_linear", is_linear)],
                    ..<_>::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pictures"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..<_>::default()
        });
        let looks_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("looks"),
            size: STEP * LOOKS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let looks_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("looks"),
            layout: &looks_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &looks_buffer,
                    offset: 0,
                    size: NonZeroU64::new(LOOK),
                }),
            }],
        });
        Self {
            pipeline,
            sampler,
            plates: HashMap::new(),
            looks: Vec::new(),
            looks_buffer,
            looks_group,
        }
    }

    /// Forgets whatever nobody looks at any more.
    fn trim(&mut self) {
        self.plates.retain(|_, plate| plate.used.elapsed() < UNUSED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_begin_where_every_adapter_accepts_it() {
        for width in [1, 63, 64, 65, 1000, 8192] {
            assert!(stride(width).is_multiple_of(256) && stride(width) >= u64::from(width) * 4);
        }
        let look = Look {
            opacity: 0.5,
            ..Look::WHOLE
        };
        let bytes = look.encode();
        assert_eq!(bytes[8..12], 1.0_f32.to_le_bytes());
        assert_eq!(bytes[16..20], 0.5_f32.to_le_bytes());
        assert!(STEP * LOOKS as u64 <= 65_536);
    }
}
