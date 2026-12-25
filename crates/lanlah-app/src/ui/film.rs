//! Puts moving pictures on the screen.
//!
//! Pictures arrive as brightness and colour, and the graphics adapter makes out
//! of them what a screen shows. They travel through a few buffers that are used
//! again and again: making new ones for every picture takes time, and there are
//! drivers that never give all of it back.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::Rectangle;
use iced::advanced::graphics::Viewport;
use iced_wgpu::primitive::{Pipeline, Primitive, Renderer as _};
use iced_wgpu::wgpu;
use lanlah_engine::{Colours, Planes, Size};

use crate::render::Renderer;

/// Pictures that may be on their way to the graphics adapter.
const BUFFERS: usize = 3;
/// How long textures are kept that nobody looks at.
const UNUSED: Duration = Duration::from_secs(3);

/// Draws a picture. Pictures with the same key replace each other.
pub(crate) fn project(renderer: &mut Renderer, bounds: Rectangle, key: u64, planes: Arc<Planes>) {
    renderer.draw_primitive(bounds, Slide { key, planes });
}

/// A picture that has to be shown.
#[derive(Debug)]
struct Slide {
    key: u64,
    planes: Arc<Planes>,
}

impl Primitive for Slide {
    type Pipeline = Projector;

    fn prepare(
        &self,
        pipeline: &mut Projector,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        pipeline.load(device, queue, self);
    }

    fn draw(&self, pipeline: &Projector, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        // The pass is already limited to where the picture belongs.
        if let Some(reel) = pipeline.reels.get(&self.key) {
            render_pass.set_pipeline(&pipeline.pipeline);
            render_pass.set_bind_group(0, &reel.textures, &[]);
            render_pass.draw(0..4, 0..1);
        }
        true
    }
}

/// What the graphics adapter needs to show pictures.
pub(crate) struct Projector {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    /// Everything that is being shown.
    reels: HashMap<u64, Reel>,
}

/// Pictures that replace each other.
struct Reel {
    size: Size,
    colours: Colours,
    brightness: wgpu::Texture,
    colour: wgpu::Texture,
    textures: wgpu::BindGroup,
    buffers: [Buffer; BUFFERS],
    /// The picture in the textures. As long as it is kept here, nobody paints
    /// over it, so it can be told from the next one.
    shown: Option<Arc<Planes>>,
    /// When it was looked at last.
    used: Instant,
}

/// Memory that both the processor and the graphics adapter can reach.
struct Buffer {
    buffer: wgpu::Buffer,
    /// Whether the graphics adapter is done with it.
    is_free: Arc<AtomicBool>,
}

/// Bytes from one row to the next, as the graphics adapter wants it.
const fn stride(row: u32) -> u64 {
    (row as u64).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64)
}

/// Where the colours begin. Direct3D wants a multiple of 512 here, and wgpu
/// makes up for anything else with memory that it never frees.
const fn middle(size: Size) -> u64 {
    (stride(size.width) * size.height as u64).next_multiple_of(512)
}

fn texture(device: &wgpu::Device, size: Size, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("a show"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

impl Projector {
    fn reel(&self, device: &wgpu::Device, size: Size, colours: Colours) -> Reel {
        let brightness = texture(device, size, wgpu::TextureFormat::R8Unorm);
        let count = colours.count(size);
        let colour = texture(device, count, wgpu::TextureFormat::Rg8Unorm);
        let view = |texture: &wgpu::Texture| texture.create_view(&<_>::default());
        let textures = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("a show"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view(&brightness)),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view(&colour)),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let bytes = middle(size) + stride(2 * count.width) * u64::from(count.height);
        let buffers = std::array::from_fn(|_| Buffer {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("a show"),
                size: bytes,
                usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            }),
            is_free: Arc::new(AtomicBool::new(true)),
        });
        Reel {
            size,
            colours,
            brightness,
            colour,
            textures,
            buffers,
            shown: None,
            used: Instant::now(),
        }
    }

    /// Makes sure that the textures contain the picture.
    fn load(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slide: &Slide) {
        let (size, colours) = (slide.planes.size(), slide.planes.colours());
        let is_fitting = |reel: &Reel| (reel.size, reel.colours) == (size, colours);
        if !self.reels.get(&slide.key).is_some_and(is_fitting) {
            let reel = self.reel(device, size, colours);
            self.reels.insert(slide.key, reel);
        }
        let Some(reel) = self.reels.get_mut(&slide.key) else {
            return;
        };
        reel.used = Instant::now();
        let is_shown = |shown: &Arc<Planes>| Arc::ptr_eq(shown, &slide.planes);
        if !reel.shown.as_ref().is_some_and(is_shown) && reel.fill(device, queue, &slide.planes) {
            reel.shown = Some(Arc::clone(&slide.planes));
        }
    }
}

impl Reel {
    /// Hands a picture over. Returns whether there was a buffer for it.
    fn fill(&self, device: &wgpu::Device, queue: &wgpu::Queue, planes: &Planes) -> bool {
        let free = |buffer: &&Buffer| buffer.is_free.load(Ordering::Acquire);
        let Some(Buffer { buffer, is_free }) = self.buffers.iter().find(free) else {
            // The graphics adapter is busy. The next picture is not far away.
            return false;
        };
        is_free.store(false, Ordering::Relaxed);
        let middle = middle(self.size);
        // There are two values for every colour.
        let rows = [self.size.width, 2 * self.colours.count(self.size).width];
        {
            let mut memory = buffer.slice(..).get_mapped_range_mut();
            let (brightness, colour) = memory.split_at_mut(middle as usize);
            let targets = [(brightness, planes.brightness()), (colour, planes.colour())];
            for ((target, source), width) in targets.into_iter().zip(rows) {
                let targets = target.chunks_mut(stride(width) as usize);
                let width = width as usize;
                for (target, source) in targets.zip(source.chunks_exact(width)) {
                    target[..width].copy_from_slice(source);
                }
            }
        }
        buffer.unmap();
        let mut encoder = device.create_command_encoder(&<_>::default());
        let textures = [(0, &self.brightness), (middle, &self.colour)];
        for ((offset, texture), width) in textures.into_iter().zip(rows) {
            encoder.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset,
                        bytes_per_row: Some(stride(width) as u32),
                        rows_per_image: None,
                    },
                },
                texture.as_image_copy(),
                texture.size(),
            );
        }
        queue.submit([encoder.finish()]);
        let is_free = Arc::clone(is_free);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Write, move |result| {
                if result.is_ok() {
                    is_free.store(true, Ordering::Release);
                }
            });
        true
    }
}

impl Pipeline for Projector {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("film.wgsl"));
        let is_linear = if format.is_srgb() { 1.0 } else { 0.0 };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shows"),
            layout: None,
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
                targets: &[Some(format.into())],
            }),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shows"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..<_>::default()
        });
        Self {
            pipeline,
            sampler,
            reels: HashMap::new(),
        }
    }

    /// Forgets whatever nobody looks at any more. This is called after every window,
    /// and what one of them does not show can be in another one.
    fn trim(&mut self) {
        self.reels.retain(|_, reel| reel.used.elapsed() < UNUSED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_colours_begin_where_every_adapter_accepts_it() {
        for (width, height) in [(1920, 1080), (1366, 768), (2, 2), (1000, 562)] {
            let size = Size::new(width, height);
            assert_eq!(stride(width) % 256, 0);
            assert_eq!(middle(size) % 512, 0);
            assert!(middle(size) >= stride(width) * u64::from(height));
        }
    }
}
