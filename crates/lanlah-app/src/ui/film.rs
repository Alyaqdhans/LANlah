//! Puts moving pictures on the screen.
//!
//! Pictures arrive as brightness and colour, and the graphics adapter makes out
//! of them what a screen shows. They travel through a few buffers that are used
//! again and again: making new ones for every picture takes time, and there are
//! drivers that never give all of it back.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::advanced::graphics::Viewport;
use iced::{Point, Rectangle};
use iced_wgpu::primitive::{Pipeline, Primitive, Renderer as _};
use iced_wgpu::wgpu;
use lanlah_engine::{Canvas, Colours, Planes, Size, Viewer};

use crate::render::Renderer;

/// Pictures that may be on their way to the graphics adapter.
const BUFFERS: usize = 3;
/// How long textures are kept that nobody looks at.
const UNUSED: Duration = Duration::from_secs(3);
/// The shape of most screens. A show is taken for one until its first picture is there.
pub(crate) const USUAL: Size = Size::new(16, 9);

thread_local! {
    /// Everything that was drawn since the last time somebody asked.
    static PROJECTED: RefCell<Vec<Sheet>> = const { RefCell::new(Vec::new()) };
}

/// A picture as brightness and colours, wherever it comes from.
#[derive(Clone, Debug)]
pub(crate) enum Sheet {
    /// Somebody shows it, or it belongs to what a film looks like.
    Planes(Arc<Planes>),
    /// It is from a film.
    Canvas(Arc<Canvas>),
}

impl From<Arc<Planes>> for Sheet {
    fn from(planes: Arc<Planes>) -> Self {
        Self::Planes(planes)
    }
}

impl From<Arc<Canvas>> for Sheet {
    fn from(canvas: Arc<Canvas>) -> Self {
        Self::Canvas(canvas)
    }
}

impl Sheet {
    fn size(&self) -> Size {
        match self {
            Self::Planes(planes) => planes.size(),
            Self::Canvas(canvas) => {
                let (width, height) = canvas.size();
                Size::new(width, height)
            }
        }
    }

    fn colours(&self) -> Colours {
        match self {
            Self::Planes(planes) => planes.colours(),
            Self::Canvas(_) => Colours::Shared,
        }
    }

    fn brightness(&self) -> &[u8] {
        match self {
            Self::Planes(planes) => planes.brightness(),
            Self::Canvas(canvas) => canvas.light(),
        }
    }

    fn colour(&self) -> &[u8] {
        match self {
            Self::Planes(planes) => planes.colour(),
            Self::Canvas(canvas) => canvas.colour(),
        }
    }

    /// Whether it is this very picture, and not only one that looks the same.
    pub(crate) fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Planes(one), Self::Planes(other)) => Arc::ptr_eq(one, other),
            (Self::Canvas(one), Self::Canvas(other)) => Arc::ptr_eq(one, other),
            _ => false,
        }
    }
}

/// Draws a picture. Pictures with the same key replace each other.
pub(crate) fn project(
    renderer: &mut Renderer,
    bounds: Rectangle,
    key: u64,
    sheet: impl Into<Sheet>,
) {
    let sheet = sheet.into();
    PROJECTED.with_borrow_mut(|projected| projected.push(sheet.clone()));
    renderer.draw_primitive(bounds, Slide { key, sheet });
}

/// Draws the newest picture of a show. Returns whether there is one yet. When something else
/// is in front of the show or of the whole window, nobody looks at it.
pub(crate) fn show(
    renderer: &mut Renderer,
    bounds: Rectangle,
    key: u64,
    viewer: &Viewer,
    is_covered: bool,
) -> bool {
    let picture = if is_covered || renderer.is_hidden() {
        viewer.picture()
    } else {
        viewer.look()
    };
    let has_picture = picture.is_some();
    if let Some(planes) = picture {
        project(renderer, bounds, key, planes);
    }
    has_picture
}

/// The shape of what a viewer sees.
pub(crate) fn shape(viewer: &Viewer) -> Size {
    let shape = viewer.figures().shape;
    if shape.pixels() == 0 { USUAL } else { shape }
}

/// How much of a room something of this shape fills. That is in whole pixels of the screen, and
/// only depends on the room and the shape: pictures of a show come in many sizes, and nothing may
/// move when the next one has another one.
pub(crate) fn fit(shape: Size, room: iced::Size, density: f32) -> iced::Size {
    let dots = |side: f32| (side * density).round().max(2.0) as u32 & !1;
    let size = shape.filling(Size::new(dots(room.width), dots(room.height)));
    iced::Size::new(size.width as f32 / density, size.height as f32 / density)
}

/// The closest place that begins with a whole pixel of the screen. Everything is clear there.
pub(crate) fn snap(place: Rectangle, density: f32) -> Rectangle {
    let whole = |at: f32| (at * density).round() / density;
    Rectangle::new(Point::new(whole(place.x), whole(place.y)), place.size())
}

/// The pictures that were drawn since the last time this was asked.
pub(crate) fn projected() -> Vec<Sheet> {
    PROJECTED.take()
}

/// A picture that has to be shown.
#[derive(Debug)]
struct Slide {
    key: u64,
    sheet: Sheet,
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
    shown: Option<Sheet>,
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
        let (size, colours) = (slide.sheet.size(), slide.sheet.colours());
        let is_fitting = |reel: &Reel| (reel.size, reel.colours) == (size, colours);
        if !self.reels.get(&slide.key).is_some_and(is_fitting) {
            let reel = self.reel(device, size, colours);
            self.reels.insert(slide.key, reel);
        }
        let Some(reel) = self.reels.get_mut(&slide.key) else {
            return;
        };
        reel.used = Instant::now();
        let is_shown = |shown: &Sheet| shown.is(&slide.sheet);
        if !reel.shown.as_ref().is_some_and(is_shown) && reel.fill(device, queue, &slide.sheet) {
            reel.shown = Some(slide.sheet.clone());
        }
    }
}

impl Reel {
    /// Hands a picture over. Returns whether there was a buffer for it.
    fn fill(&self, device: &wgpu::Device, queue: &wgpu::Queue, sheet: &Sheet) -> bool {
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
            let targets = [(brightness, sheet.brightness()), (colour, sheet.colour())];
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

impl Projector {
    /// Gets ready to draw. If a processor does that, it has to be `plain`.
    pub(crate) fn open(device: &wgpu::Device, format: wgpu::TextureFormat, is_plain: bool) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("film.wgsl"));
        let number = |is_so: bool| if is_so { 1.0 } else { 0.0 };
        let constants = [
            ("is_linear", number(format.is_srgb())),
            ("is_plain", number(is_plain)),
        ];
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
                    constants: &constants,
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
}

impl Pipeline for Projector {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self::open(device, format, crate::render::is_software())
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
    fn a_place_is_in_whole_pixels() {
        for density in [1.0, 1.25, 1.5, 2.0, 1.1] {
            for width in 0..400 {
                let room = iced::Size::new(300.0 + width as f32 * 1.7, 411.3);
                let size = fit(USUAL, room, density);
                assert!(size.width <= room.width + 1.5 / density, "{size:?}");
                assert!(size.height <= room.height + 1.5 / density, "{size:?}");
                let at = Point::new(17.3, width as f32 * 0.37);
                let place = snap(Rectangle::new(at, size), density);
                for side in [place.x, place.y, place.width, place.height] {
                    let dots = side * density;
                    assert!((dots - dots.round()).abs() < 0.01, "{place:?} at {density}");
                }
            }
        }
        // It fills a screen of its own shape completely.
        let screen = iced::Size::new(1280.0, 720.0);
        assert_eq!(fit(USUAL, screen, 1.5), screen);
    }

    #[test]
    fn rows_and_colours_begin_where_every_adapter_accepts_it() {
        for (width, height) in [(1920, 1080), (1366, 768), (2, 2), (1000, 562)] {
            let size = Size::new(width, height);
            assert_eq!(stride(width) % 256, 0);
            assert_eq!(middle(size) % 512, 0);
            assert!(middle(size) >= stride(width) * u64::from(height));
        }
    }

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    /// Opens an adapter of this computer without a window.
    fn open(adapter: &wgpu::Adapter) -> (wgpu::Device, wgpu::Queue) {
        println!("{}", adapter.get_info().name);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let opened = runtime.block_on(adapter.request_device(&<_>::default()));
        opened.unwrap()
    }

    /// What pictures are drawn on.
    fn paper(device: &wgpu::Device, [width, height]: [u32; 2]) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    /// Begins to draw on it.
    fn pass<'a>(
        encoder: &'a mut wgpu::CommandEncoder,
        paper: &wgpu::Texture,
    ) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &paper.create_view(&<_>::default()),
                depth_slice: None,
                resolve_target: None,
                ops: <_>::default(),
            })],
            ..<_>::default()
        })
    }

    /// Shows pictures side by side without a window, each of them in a place of this size, as the
    /// slowest adapter of this computer does it. Returns the rows that the screen gets.
    fn show(pictures: Vec<Planes>, [width, height]: [u32; 2]) -> Vec<Vec<[u8; 4]>> {
        let _turn = crate::render::my_turn();
        let instance = wgpu::Instance::default();
        let adapters = instance.enumerate_adapters(wgpu::Backends::all());
        let is_software =
            |adapter: &wgpu::Adapter| adapter.get_info().device_type == wgpu::DeviceType::Cpu;
        let adapter = adapters
            .iter()
            .max_by_key(|adapter| is_software(adapter))
            .unwrap();
        let (device, queue) = open(adapter);
        let mut projector = Projector::open(&device, FORMAT, false);
        let target = paper(&device, [width * pictures.len() as u32, height]);
        let slides = (0..).zip(pictures).map(|(key, planes)| Slide {
            key,
            sheet: Arc::new(planes).into(),
        });
        let slides: Vec<_> = slides.collect();
        for slide in &slides {
            projector.load(&device, &queue, slide);
        }
        let row = stride(target.width() * 4);
        let copy = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: row * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&<_>::default());
        let mut pass = pass(&mut encoder, &target);
        for (slide, place) in slides.iter().zip(0_u16..) {
            let left = f32::from(place) * width as f32;
            pass.set_viewport(left, 0.0, width as f32, height as f32, 0.0, 1.0);
            assert!(slide.draw(&projector, &mut pass));
        }
        drop(pass);
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &copy,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row as u32),
                    rows_per_image: None,
                },
            },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        copy.slice(..)
            .map_async(wgpu::MapMode::Read, Result::unwrap);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = copy.slice(..).get_mapped_range();
        let rows = bytes.chunks_exact(row as usize);
        let used = target.width() as usize * 4;
        rows.map(|row| row[..used].as_chunks().0.to_vec()).collect()
    }

    #[test]
    fn colours_are_right_and_shows_are_not_mixed_up() {
        const WIDTH: u32 = 64;

        // What television calls them, and what they are.
        let colours = [
            ([235, 128, 128], [255, 255, 255]),
            ([16, 128, 128], [0, 0, 0]),
            ([63, 102, 240], [255, 0, 0]),
            ([173, 42, 26], [0, 255, 0]),
            ([32, 240, 118], [0, 0, 255]),
        ];
        let plain = |colour| Planes::plain(Size::new(320, 180), Colours::Shared, colour);
        let pictures = colours.map(|(colour, _)| plain(colour));
        let shown = show(pictures.into(), [WIDTH, 1]);
        let shown: Vec<_> = shown[0].iter().step_by(WIDTH as usize).copied().collect();
        println!("{shown:?}");
        for (shown, (_, light)) in shown.into_iter().zip(colours) {
            let mut parts = shown.into_iter().zip(light);
            assert!(parts.all(|(a, b)| a.abs_diff(b) <= 3), "{light:?}");
        }
    }

    /// Thin white lines on black, one for every sixteen pixels, and always at another place there.
    fn lines(size: Size) -> Planes {
        let mut planes = Planes::new(size, Colours::Shared);
        planes.draw(|x, _| {
            if x % 16 == 3 + x / 16 * 5 % 10 {
                235
            } else {
                16
            }
        });
        planes
    }

    #[test]
    fn a_picture_is_shown_as_it_is_in_its_own_size() {
        let size = Size::new(320, 180);
        let shown = show(vec![lines(size)], [size.width, size.height]);
        for (x, dot) in (0_u32..).zip(&shown[90]) {
            let is_white = x % 16 == 3 + x / 16 * 5 % 10;
            assert_eq!(dot[1], if is_white { 255 } else { 0 }, "{x}");
        }
    }

    #[test]
    fn lines_stay_where_they_are_and_none_gets_lost_in_any_place() {
        let size = Size::new(320, 180);
        for (width, height) in [(110, 62), (232, 130), (300, 168), (426, 240), (640, 360)] {
            let shown = show(vec![lines(size)], [width, height]);
            let row = &shown[height as usize / 2];
            let scale = f64::from(width) / f64::from(size.width);
            let mut light = Vec::new();
            for line in 0..20 {
                let from = |line: u32| (f64::from(line * 16) * scale).round() as usize;
                let part = &row[from(line)..from(line + 1)];
                let value = |dot: &[u8; 4]| f64::from(dot[1]) / 255.0;
                let sum: f64 = part.iter().map(value).sum();
                let places = (0_u32..).map(|place| f64::from(place) + 0.5);
                let place: f64 = part.iter().map(value).zip(places).map(|(v, p)| v * p).sum();
                let place = from(line) as f64 + place / sum;
                let wanted = (f64::from(line * 16 + 3 + line * 5 % 10) + 0.5) * scale;
                let away = (place - wanted).abs();
                assert!(away < 0.35, "{width}: line {line} is {away:.2} away");
                light.push(sum / scale);
            }
            let least = light.iter().copied().fold(f64::MAX, f64::min);
            let most = light.iter().copied().fold(0.0, f64::max);
            println!("{width}: between {least:.2} and {most:.2} of the light");
            assert!(least > 0.85 && most < 1.4, "{width}: {light:?}");
        }
    }

    /// How long every adapter of this computer needs to draw a picture, from the smallest place to
    /// the largest one.
    ///
    /// ```sh
    /// cargo test -p lanlah-app --profile fast how_long -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "measures, and does not know what is right"]
    fn how_long_a_picture_takes() {
        const TIMES: u32 = 200;

        let _turn = crate::render::my_turn();
        let instance = wgpu::Instance::default();
        for adapter in instance.enumerate_adapters(wgpu::Backends::all()) {
            let (device, queue) = open(&adapter);
            let is_plain = adapter.get_info().device_type == wgpu::DeviceType::Cpu;
            let mut projector = Projector::open(&device, FORMAT, is_plain);
            for source in [Size::new(1920, 1080), Size::new(960, 540)] {
                let slide = Slide {
                    key: 0,
                    sheet: Arc::new(lines(source)).into(),
                };
                projector.load(&device, &queue, &slide);
                for place in [[668, 376], [1386, 780], [1920, 1080], [2560, 1440]] {
                    let target = paper(&device, place);
                    let draw = |times| {
                        let mut encoder = device.create_command_encoder(&<_>::default());
                        for _ in 0..times {
                            let mut pass = pass(&mut encoder, &target);
                            assert!(slide.draw(&projector, &mut pass));
                        }
                        let begin = Instant::now();
                        queue.submit([encoder.finish()]);
                        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                        begin.elapsed().as_secs_f64() * 1000.0
                    };
                    // The first ones wake it up.
                    let _ = draw(20);
                    let each = draw(TIMES) / f64::from(TIMES);
                    println!("{source:?} in {place:?}: {each:.3} ms");
                }
            }
        }
    }
}
