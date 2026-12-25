//! Draws the shapes of a picture without interrupting the graphics adapter.
//!
//! For every layer that contains triangles, iced ends what it is doing, draws
//! them, and begins again. Every icon and every line is made of triangles, so that
//! adds up. Here, all shapes of a picture are handed over at once and drawn in
//! between everything else.

use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use iced::advanced::graphics::Viewport;
use iced::advanced::graphics::mesh::{Indexed, SolidVertex2D};
use iced::{Rectangle, Transformation};
use iced_wgpu::{primitive, wgpu};

/// The shapes of one picture.
#[derive(Debug, Default)]
struct Sheet {
    corners: Vec<SolidVertex2D>,
    indices: Vec<u32>,
    /// Whether the graphics adapter has them.
    is_handed_over: bool,
}

/// Collects the shapes of the picture that is being drawn.
#[derive(Default)]
pub(super) struct Shapes {
    sheet: Arc<Mutex<Sheet>>,
    /// Where things are moved to at the moment, the innermost last.
    transformations: Vec<Transformation>,
}

fn open(sheet: &Mutex<Sheet>) -> MutexGuard<'_, Sheet> {
    sheet.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shapes {
    /// Begins a new picture.
    pub(super) fn reset(&mut self) {
        self.transformations.clear();
        if let Some(sheet) = Arc::get_mut(&mut self.sheet) {
            let sheet = sheet.get_mut().unwrap_or_else(PoisonError::into_inner);
            sheet.corners.clear();
            sheet.indices.clear();
            sheet.is_handed_over = false;
        } else {
            // Somebody still holds on to the last one.
            self.sheet = Arc::default();
        }
    }

    pub(super) fn start_transformation(&mut self, transformation: Transformation) {
        self.transformations.push(self.current() * transformation);
    }

    pub(super) fn end_transformation(&mut self) {
        self.transformations.pop();
    }

    fn current(&self) -> Transformation {
        self.transformations
            .last()
            .copied()
            .unwrap_or(Transformation::IDENTITY)
    }

    /// Adds a shape to the picture.
    pub(super) fn add(
        &mut self,
        mesh: &Indexed<SolidVertex2D>,
        transformation: Transformation,
    ) -> Shape {
        let transformation = self.current() * transformation;
        let (scale, shift) = (transformation.scale_factor(), transformation.translation());
        let mut sheet = open(&self.sheet);
        let first = sheet.corners.len();
        sheet.corners.extend(mesh.vertices.iter().map(|corner| {
            let [x, y] = corner.position;
            SolidVertex2D {
                position: [x * scale + shift.x, y * scale + shift.y],
                color: corner.color,
            }
        }));
        let begin = sheet.indices.len();
        sheet.indices.extend_from_slice(&mesh.indices);
        let indices = begin as u32..sheet.indices.len() as u32;
        drop(sheet);
        Shape {
            sheet: Arc::clone(&self.sheet),
            first: first as i32,
            indices,
        }
    }
}

/// One shape of a picture.
#[derive(Debug)]
pub(super) struct Shape {
    sheet: Arc<Mutex<Sheet>>,
    /// Its first corner.
    first: i32,
    indices: Range<u32>,
}

impl primitive::Primitive for Shape {
    type Pipeline = Press;

    fn prepare(
        &self,
        pipeline: &mut Press,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        // The picture is complete by now, so the first shape takes all others along.
        let mut sheet = open(&self.sheet);
        if !std::mem::replace(&mut sheet.is_handed_over, true) {
            pipeline.take(device, queue, &sheet, viewport);
        }
    }

    fn draw(&self, pipeline: &Press, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        // iced has already limited the pass to where the shape may be seen.
        let (width, height) = pipeline.size;
        render_pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, &pipeline.window, &[]);
        render_pass.set_vertex_buffer(0, pipeline.data.slice(..pipeline.middle));
        let indices = pipeline.data.slice(pipeline.middle..);
        render_pass.set_index_buffer(indices, wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(self.indices.clone(), self.first, 0..1);
        true
    }
}

/// What the graphics adapter needs to draw shapes.
pub(super) struct Press {
    pipeline: wgpu::RenderPipeline,
    /// All corners and after them all indices, because handing over one thing
    /// takes half as long as handing over two.
    data: wgpu::Buffer,
    /// Where the indices begin.
    middle: u64,
    /// How the units of the window relate to those of the adapter.
    transform: wgpu::Buffer,
    window: wgpu::BindGroup,
    /// What `transform` contains.
    projection: Option<Transformation>,
    size: (f32, f32),
}

fn buffer(device: &wgpu::Device, kind: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shapes"),
        size,
        usage: kind | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Room for this many bytes of corners and indices, and a few more.
fn room(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    let kind = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX;
    buffer(device, kind, size.next_power_of_two().max(64 << 10))
}

impl Press {
    fn take(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sheet: &Sheet,
        viewport: &Viewport,
    ) {
        let corners: &[u8] = bytemuck::cast_slice(&sheet.corners);
        let indices: &[u8] = bytemuck::cast_slice(&sheet.indices);
        self.middle = corners.len() as u64;
        let size = self.middle + indices.len() as u64;
        if self.data.size() < size {
            self.data = room(device, size);
        }
        if let Some(size) = wgpu::BufferSize::new(size)
            && let Some(mut target) = queue.write_buffer_with(&self.data, 0, size)
        {
            let (first, second) = target.split_at_mut(corners.len());
            first.copy_from_slice(corners);
            second.copy_from_slice(indices);
        }
        let projection = viewport.projection() * Transformation::scale(viewport.scale_factor());
        if self.projection.replace(projection) != Some(projection) {
            let matrix: [f32; 16] = projection.into();
            queue.write_buffer(&self.transform, 0, bytemuck::cast_slice(&matrix));
        }
        let size = viewport.physical_size();
        self.size = (size.width as f32, size.height as f32);
    }
}

impl primitive::Pipeline for Press {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("shapes.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shapes"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("place"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<SolidVertex2D>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
                }],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fill"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        let size = size_of::<[f32; 16]>() as u64;
        let transform = buffer(device, wgpu::BufferUsages::UNIFORM, size);
        let window = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shapes"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: transform.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            data: room(device, 0),
            middle: 0,
            transform,
            window,
            projection: None,
            size: (0.0, 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use iced::advanced::graphics::color;
    use iced::{Color, Vector};

    use super::*;

    fn triangle() -> Indexed<SolidVertex2D> {
        let corner = |x, y| SolidVertex2D {
            position: [x, y],
            color: color::pack(Color::BLACK),
        };
        Indexed {
            vertices: vec![corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0)],
            indices: vec![0, 1, 2],
        }
    }

    #[test]
    fn shapes_follow_each_other_and_are_moved() {
        let mut shapes = Shapes::default();
        shapes.start_transformation(Transformation::translate(10.0, 20.0));
        let first = shapes.add(&triangle(), Transformation::scale(2.0));
        shapes.end_transformation();
        let second = shapes.add(&triangle(), Transformation::IDENTITY);
        assert_eq!((first.first, first.indices), (0, 0..3));
        assert_eq!((second.first, second.indices), (3, 3..6));
        let sheet = open(&shapes.sheet);
        assert_eq!(sheet.corners[1].position, [12.0, 20.0]);
        assert_eq!(sheet.corners[4].position, [1.0, 0.0]);
    }

    #[test]
    fn movements_add_up() {
        let mut shapes = Shapes::default();
        for _ in 0..2 {
            let step = Vector::new(3.0, 4.0);
            shapes.start_transformation(Transformation::translate(step.x, step.y));
        }
        shapes.add(&triangle(), Transformation::IDENTITY);
        assert_eq!(open(&shapes.sheet).corners[0].position, [6.0, 8.0]);
    }

    #[test]
    fn a_new_picture_does_not_disturb_the_last_one() {
        let mut shapes = Shapes::default();
        let last = shapes.add(&triangle(), Transformation::IDENTITY);
        shapes.reset();
        shapes.add(&triangle(), Transformation::IDENTITY);
        assert_eq!(open(&last.sheet).corners.len(), 3);
        assert_eq!(open(&shapes.sheet).corners.len(), 3);
        drop(last);
        shapes.reset();
        assert_eq!(open(&shapes.sheet).corners.len(), 0);
    }
}
