//! Draws the window with exactly the graphics adapter the user picked.
//!
//! iced only lets an application ask for "low power" or "high performance". On a
//! computer with two adapters that is a guess at best, so this module opens the
//! adapter itself and wraps iced's own renderer around it.

use std::borrow::Cow;
use std::sync::{OnceLock, RwLock};

use iced::advanced::graphics::compositor::{self, Display, Information, SurfaceError, Window};
use iced::advanced::graphics::error::Reason;
use iced::advanced::graphics::geometry::frame;
use iced::advanced::graphics::{self, Mesh, Shell, Viewport, geometry, mesh, text as raw};
use iced::advanced::{image, renderer, text};
use iced::{Background, Color, Font, Pixels, Point, Rectangle, Size, Transformation};
use iced_wgpu::{primitive, wgpu};
use lanlah_engine::settings::{Adapter, Backend, Graphics};

/// iced's renderer on an adapter of our choice.
pub(crate) struct Renderer(iced_wgpu::Renderer);

/// What the user asked for, set once before the window opens.
static WISH: OnceLock<Graphics> = OnceLock::new();
/// What the window is drawn with.
static CURRENT: RwLock<Option<Gpu>> = RwLock::new(None);
/// Lets other threads ask for a new picture.
static SHELL: OnceLock<Shell> = OnceLock::new();

/// A graphics adapter as offered in the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Gpu {
    /// Its identity in the settings.
    pub(crate) adapter: Adapter,
    /// Whether it shares memory with the processor and saves power.
    pub(crate) kind: GpuKind,
    /// The interfaces it can be used through.
    pub(crate) backends: Vec<Backend>,
}

/// How an adapter relates to power and speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum GpuKind {
    /// Fast, and hungry on a laptop.
    Dedicated,
    /// Part of the processor.
    Integrated,
    /// Inside a virtual machine, or unknown.
    Virtual,
    /// The processor pretending to be an adapter.
    Software,
}

/// Remembers which adapter to use. Call this before opening a window.
pub(crate) fn wish(graphics: Graphics) {
    drop(WISH.set(graphics));
}

/// What the window is drawn with, once it is open.
pub(crate) fn current() -> Option<Gpu> {
    CURRENT.read().ok()?.clone()
}

/// Asks for a new picture from any thread, without rebuilding the interface.
#[cfg_attr(
    not(feature = "remote"),
    expect(dead_code, reason = "used by the video player")
)]
pub(crate) fn redraw() {
    if let Some(shell) = SHELL.get() {
        shell.request_redraw();
    }
}

/// Lists the graphics adapters of this computer, the most capable first. Takes a
/// moment, so do it in the background.
pub(crate) fn adapters() -> Vec<Gpu> {
    let instance = instance(wgpu::Backends::all());
    let mut found: Vec<Gpu> = Vec::new();
    for adapter in instance.enumerate_adapters(wgpu::Backends::all()) {
        let gpu = describe(&adapter.get_info());
        // OpenGL describes the same adapters again under other names.
        if gpu.backends == [Backend::OpenGl] {
            continue;
        }
        match found
            .iter_mut()
            .find(|known| same_adapter(&known.adapter, &gpu.adapter))
        {
            Some(known) => known.backends.extend(gpu.backends),
            None => found.push(gpu),
        }
    }
    found.sort_by_key(|gpu| gpu.kind);
    found
}

fn instance(backends: wgpu::Backends) -> wgpu::Instance {
    wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends,
        flags: wgpu::InstanceFlags::empty(),
        ..Default::default()
    })
}

fn describe(info: &wgpu::AdapterInfo) -> Gpu {
    let backend = match info.backend {
        wgpu::Backend::Vulkan => Backend::Vulkan,
        wgpu::Backend::Dx12 => Backend::Direct3D,
        wgpu::Backend::Metal => Backend::Metal,
        _ => Backend::OpenGl,
    };
    Gpu {
        adapter: Adapter {
            name: info.name.trim().to_owned(),
            vendor: info.vendor,
            device: info.device,
        },
        kind: match info.device_type {
            wgpu::DeviceType::DiscreteGpu => GpuKind::Dedicated,
            wgpu::DeviceType::IntegratedGpu => GpuKind::Integrated,
            wgpu::DeviceType::Cpu => GpuKind::Software,
            wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => GpuKind::Virtual,
        },
        backends: vec![backend],
    }
}

/// Backends name the same adapter slightly differently, but the identifiers of
/// the hardware agree.
pub(crate) fn same_adapter(a: &Adapter, b: &Adapter) -> bool {
    if a.device == 0 && b.device == 0 {
        return a.name == b.name;
    }
    (a.vendor, a.device) == (b.vendor, b.device)
}

/// Backends to try for a setting, the preferred ones first.
fn backends(wish: Backend) -> Vec<wgpu::Backends> {
    let platform = if cfg!(windows) {
        // Direct3D presents windows with the least friction on Windows.
        wgpu::Backends::DX12
    } else if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let first = match wish {
        Backend::Automatic => platform,
        Backend::Vulkan => wgpu::Backends::VULKAN,
        Backend::Direct3D => wgpu::Backends::DX12,
        Backend::Metal => wgpu::Backends::METAL,
        Backend::OpenGl => wgpu::Backends::GL,
    };
    let mut order = vec![first];
    for fallback in [platform, wgpu::Backends::VULKAN, wgpu::Backends::GL] {
        if !order.contains(&fallback) {
            order.push(fallback);
        }
    }
    order
}

/// Everything needed to draw to windows.
pub(crate) struct Compositor {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    engine: iced_wgpu::Engine,
    format: wgpu::TextureFormat,
    alpha: wgpu::CompositeAlphaMode,
    settings: graphics::Settings,
}

impl Compositor {
    /// Opens the best match for the wish among the adapters of some backends.
    async fn open(
        backends: wgpu::Backends,
        wish: &Graphics,
        settings: graphics::Settings,
        window: impl Window + Clone,
        shell: Shell,
    ) -> Result<Self, String> {
        let instance = instance(backends);
        let surface = instance
            .create_surface(window)
            .map_err(|error| error.to_string())?;
        let adapter = Self::pick(&instance, backends, wish, &surface)
            .await
            .ok_or_else(|| format!("no adapter for {backends:?}"))?;

        let capabilities = surface.get_capabilities(&adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| {
                !format.is_srgb() && format.required_features() == wgpu::Features::empty()
            })
            .or_else(|| capabilities.formats.first().copied())
            .ok_or("the window cannot be drawn to")?;
        let alpha = [
            wgpu::CompositeAlphaMode::PostMultiplied,
            wgpu::CompositeAlphaMode::PreMultiplied,
        ]
        .into_iter()
        .find(|mode| capabilities.alpha_modes.contains(mode))
        .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let mut problem = String::new();
        for limits in [wgpu::Limits::default(), wgpu::Limits::downlevel_defaults()] {
            let descriptor = wgpu::DeviceDescriptor {
                label: Some("LANlah"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits {
                    max_bind_groups: 2,
                    max_non_sampler_bindings: 2048,
                    ..limits
                },
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
            };
            match adapter.request_device(&descriptor).await {
                Ok((device, queue)) => {
                    let engine = iced_wgpu::Engine::new(
                        &adapter,
                        device.clone(),
                        queue,
                        format,
                        settings.antialiasing,
                        shell,
                    );
                    return Ok(Self {
                        instance,
                        adapter,
                        device,
                        engine,
                        format,
                        alpha,
                        settings,
                    });
                }
                Err(error) => problem = error.to_string(),
            }
        }
        Err(problem)
    }

    async fn pick(
        instance: &wgpu::Instance,
        backends: wgpu::Backends,
        wish: &Graphics,
        surface: &wgpu::Surface<'static>,
    ) -> Option<wgpu::Adapter> {
        if let Some(wanted) = &wish.adapter {
            let found = instance
                .enumerate_adapters(backends)
                .into_iter()
                .find(|adapter| {
                    same_adapter(wanted, &describe(&adapter.get_info()).adapter)
                        && adapter.is_surface_supported(surface)
                });
            if found.is_some() {
                return found;
            }
            tracing::warn!(
                ?wanted,
                ?backends,
                "the chosen graphics adapter is not available"
            );
        }
        // Drawing a chat needs little, so prefer the adapter that saves power.
        instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(surface),
                force_fallback_adapter: false,
            })
            .await
            .ok()
    }
}

impl compositor::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = wgpu::Surface<'static>;

    async fn with_backend(
        settings: graphics::Settings,
        _display: impl Display + Clone,
        compatible_window: impl Window + Clone,
        shell: Shell,
        _backend: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        let wish = WISH.get().cloned().unwrap_or_default();
        let mut problems = Vec::new();
        for backends in backends(wish.backend) {
            let attempt = Self::open(
                backends,
                &wish,
                settings,
                compatible_window.clone(),
                shell.clone(),
            );
            match attempt.await {
                Ok(this) => {
                    let gpu = describe(&this.adapter.get_info());
                    tracing::info!(?gpu, format = ?this.format, "drawing the window");
                    if let Ok(mut current) = CURRENT.write() {
                        *current = Some(gpu);
                    }
                    // Only the first window sets it; all windows share one shell.
                    drop(SHELL.set(shell));
                    return Ok(this);
                }
                Err(problem) => {
                    tracing::warn!(?backends, problem, "the window cannot be drawn this way");
                    problems.push(problem);
                }
            }
        }
        Err(graphics::Error::GraphicsAdapterNotFound {
            backend: "wgpu",
            reason: Reason::RequestFailed(problems.join("; ")),
        })
    }

    fn create_renderer(&self) -> Renderer {
        Renderer(iced_wgpu::Renderer::new(
            self.engine.clone(),
            self.settings.default_font,
            self.settings.default_text_size,
        ))
    }

    fn create_surface<W: Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let mut surface = self
            .instance
            .create_surface(window)
            .expect("a window that is open can be drawn to");
        if width > 0 && height > 0 {
            self.configure_surface(&mut surface, width, height);
        }
        surface
    }

    fn configure_surface(&mut self, surface: &mut Self::Surface, width: u32, height: u32) {
        surface.configure(
            &self.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.format,
                present_mode: if self.settings.vsync {
                    wgpu::PresentMode::AutoVsync
                } else {
                    wgpu::PresentMode::AutoNoVsync
                },
                width,
                height,
                alpha_mode: self.alpha,
                view_formats: vec![],
                desired_maximum_frame_latency: 1,
            },
        );
    }

    fn information(&self) -> Information {
        let info = self.adapter.get_info();
        Information {
            adapter: info.name,
            backend: format!("{:?}", info.backend),
        }
    }

    fn load_font(&mut self, font: Cow<'static, [u8]>) {
        if let Ok(mut fonts) = raw::font_system().write() {
            fonts.load_font(font);
        }
    }

    fn present(
        &mut self,
        renderer: &mut Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), SurfaceError> {
        iced_wgpu::window::compositor::present(
            &mut renderer.0,
            surface,
            viewport,
            background_color,
            on_pre_present,
        )
    }

    fn screenshot(
        &mut self,
        renderer: &mut Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        renderer.0.screenshot(viewport, background_color)
    }
}

// Everything below hands over to iced's renderer.

impl compositor::Default for Renderer {
    type Compositor = Compositor;
}

impl renderer::Renderer for Renderer {
    fn start_layer(&mut self, bounds: Rectangle) {
        self.0.start_layer(bounds);
    }

    fn end_layer(&mut self) {
        self.0.end_layer();
    }

    fn start_transformation(&mut self, transformation: Transformation) {
        self.0.start_transformation(transformation);
    }

    fn end_transformation(&mut self) {
        self.0.end_transformation();
    }

    fn fill_quad(&mut self, quad: renderer::Quad, background: impl Into<Background>) {
        self.0.fill_quad(quad, background);
    }

    fn reset(&mut self, new_bounds: Rectangle) {
        self.0.reset(new_bounds);
    }

    fn allocate_image(
        &mut self,
        handle: &image::Handle,
        callback: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
    ) {
        self.0.allocate_image(handle, callback);
    }
}

impl text::Renderer for Renderer {
    type Font = Font;
    type Paragraph = <iced_wgpu::Renderer as text::Renderer>::Paragraph;
    type Editor = <iced_wgpu::Renderer as text::Renderer>::Editor;

    const ICON_FONT: Font = <iced_wgpu::Renderer as text::Renderer>::ICON_FONT;
    const CHECKMARK_ICON: char = <iced_wgpu::Renderer as text::Renderer>::CHECKMARK_ICON;
    const ARROW_DOWN_ICON: char = <iced_wgpu::Renderer as text::Renderer>::ARROW_DOWN_ICON;
    const ICED_LOGO: char = <iced_wgpu::Renderer as text::Renderer>::ICED_LOGO;
    const SCROLL_UP_ICON: char = <iced_wgpu::Renderer as text::Renderer>::SCROLL_UP_ICON;
    const SCROLL_DOWN_ICON: char = <iced_wgpu::Renderer as text::Renderer>::SCROLL_DOWN_ICON;
    const SCROLL_LEFT_ICON: char = <iced_wgpu::Renderer as text::Renderer>::SCROLL_LEFT_ICON;
    const SCROLL_RIGHT_ICON: char = <iced_wgpu::Renderer as text::Renderer>::SCROLL_RIGHT_ICON;

    fn default_font(&self) -> Font {
        self.0.default_font()
    }

    fn default_size(&self) -> Pixels {
        self.0.default_size()
    }

    fn fill_paragraph(
        &mut self,
        text: &Self::Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.0.fill_paragraph(text, position, color, clip_bounds);
    }

    fn fill_editor(
        &mut self,
        editor: &Self::Editor,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.0.fill_editor(editor, position, color, clip_bounds);
    }

    fn fill_text(
        &mut self,
        text: text::Text,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.0.fill_text(text, position, color, clip_bounds);
    }
}

impl raw::Renderer for Renderer {
    fn fill_raw(&mut self, raw: raw::Raw) {
        self.0.fill_raw(raw);
    }
}

impl image::Renderer for Renderer {
    type Handle = image::Handle;

    fn load_image(&self, handle: &image::Handle) -> Result<image::Allocation, image::Error> {
        self.0.load_image(handle)
    }

    fn measure_image(&self, handle: &image::Handle) -> Option<Size<u32>> {
        self.0.measure_image(handle)
    }

    fn draw_image(&mut self, image: image::Image, bounds: Rectangle, clip_bounds: Rectangle) {
        self.0.draw_image(image, bounds, clip_bounds);
    }
}

impl mesh::Renderer for Renderer {
    fn draw_mesh(&mut self, mesh: Mesh) {
        self.0.draw_mesh(mesh);
    }

    fn draw_mesh_cache(&mut self, cache: mesh::Cache) {
        self.0.draw_mesh_cache(cache);
    }
}

impl geometry::Renderer for Renderer {
    type Geometry = <iced_wgpu::Renderer as geometry::Renderer>::Geometry;
    type Frame = <iced_wgpu::Renderer as geometry::Renderer>::Frame;

    fn new_frame(&self, bounds: Rectangle) -> Self::Frame {
        self.0.new_frame(bounds)
    }

    fn draw_geometry(&mut self, geometry: Self::Geometry) {
        self.0.draw_geometry(geometry);
    }
}

impl primitive::Renderer for Renderer {
    fn draw_primitive(&mut self, bounds: Rectangle, primitive: impl primitive::Primitive) {
        self.0.draw_primitive(bounds, primitive);
    }
}

impl renderer::Headless for Renderer {
    async fn new(
        default_font: Font,
        default_text_size: Pixels,
        backend: Option<&str>,
    ) -> Option<Self> {
        type Inner = iced_wgpu::Renderer;
        let inner = <Inner as renderer::Headless>::new(default_font, default_text_size, backend);
        inner.await.map(Self)
    }

    fn name(&self) -> String {
        renderer::Headless::name(&self.0)
    }

    fn screenshot(
        &mut self,
        size: Size<u32>,
        scale_factor: f32,
        background_color: Color,
    ) -> Vec<u8> {
        renderer::Headless::screenshot(&mut self.0, size, scale_factor, background_color)
    }
}

/// Makes sure the frame type can be drawn on, which the canvas widget requires.
const _: fn() = || {
    fn drawable<F: frame::Backend>() {}
    drawable::<<Renderer as geometry::Renderer>::Frame>();
};

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(name: &str, vendor: u32, device: u32) -> Adapter {
        Adapter {
            name: name.to_owned(),
            vendor,
            device,
        }
    }

    #[test]
    fn adapters_are_recognised_across_backends() {
        let vulkan = adapter("NVIDIA GeForce RTX 2060", 0x10de, 0x1f08);
        let direct3d = adapter("NVIDIA GeForce RTX 2060 (Direct3D)", 0x10de, 0x1f08);
        let intel = adapter("Intel(R) UHD Graphics 630", 0x8086, 0x3e92);
        assert!(same_adapter(&vulkan, &direct3d));
        assert!(!same_adapter(&vulkan, &intel));
        assert!(!same_adapter(
            &adapter("llvmpipe", 0, 0),
            &adapter("SwiftShader", 0, 0)
        ));
    }

    #[test]
    fn every_backend_has_a_fallback() {
        for wish in [
            Backend::Automatic,
            Backend::Vulkan,
            Backend::OpenGl,
            Backend::Metal,
        ] {
            let order = backends(wish);
            assert!(order.len() >= 2, "{wish:?}: {order:?}");
            let mut unique = order.clone();
            unique.dedup();
            assert_eq!(order, unique);
        }
    }
}
