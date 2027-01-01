//! Draws the window with exactly the graphics adapter the user picked.
//!
//! iced only lets an application ask for "low power" or "high performance". On a
//! computer with two adapters that is a guess at best, so this module opens the
//! adapter itself and wraps iced's own renderer around it.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

use iced::advanced::graphics::compositor::{self, Display, Information, SurfaceError, Window};
use iced::advanced::graphics::error::Reason;
use iced::advanced::graphics::{self, Mesh, Shell, Viewport, mesh, text as raw};
use iced::advanced::{image, renderer, text};
use iced::window::raw_window_handle::{RawWindowHandle, WindowHandle};
use iced::{Background, Color, Font, Pixels, Point, Rectangle, Size, Transformation};
use iced_wgpu::{primitive, wgpu};
use lanlah_engine::settings::{Adapter, Backend, Graphics};

mod afterimage;
#[cfg(windows)]
mod direct3d;
mod sight;
mod stage;
mod turns;

pub(crate) use afterimage::Afterimage;
pub(crate) use turns::{Calls, begin, next_picture};

use self::afterimage::Stroke;
use self::sight::Sight;
use self::stage::Stage;
use crate::logging::uptime;
use crate::splash;
use crate::ui::opening;

/// iced's renderer on an adapter of our choice, for a single window.
pub(crate) struct Renderer {
    inner: iced_wgpu::Renderer,
    sight: Sight,
    /// What has been drawn, while somebody wants to remember it.
    strokes: Option<Vec<Stroke>>,
    /// What has been opened, and has nothing in it so far.
    ///
    /// iced 0.14 puts layers together that are cut off at the same edges. It can put one into
    /// an empty layer below it that has other edges, and then half of it is missing. So it does
    /// not hear of any layer before there is something to draw in it.
    opened: Vec<Opened>,
}

/// Something that everything drawn in it depends on.
#[derive(Clone, Copy)]
enum Opened {
    Layer(Rectangle),
    Transformation(Transformation),
}

impl Renderer {
    const fn of(inner: iced_wgpu::Renderer, sight: Sight) -> Self {
        Self {
            inner,
            sight,
            strokes: None,
            opened: Vec::new(),
        }
    }

    /// iced's renderer, for something that is drawn now.
    fn pen(&mut self) -> &mut iced_wgpu::Renderer {
        use renderer::Renderer as _;

        for opened in self.opened.drain(..) {
            match opened {
                Opened::Layer(bounds) => self.inner.start_layer(bounds),
                Opened::Transformation(transformation) => {
                    self.inner.start_transformation(transformation);
                }
            }
        }
        &mut self.inner
    }

    /// Whether nobody can see the window that is drawn with this.
    pub(crate) fn is_hidden(&self) -> bool {
        self.sight.is_hidden()
    }
}

/// What the user asked for, set once before the window opens.
static WISH: OnceLock<Graphics> = OnceLock::new();
/// What the window is drawn with.
static CURRENT: RwLock<Option<Gpu>> = RwLock::new(None);
/// Lets other threads ask for a new picture.
static SHELL: OnceLock<Shell> = OnceLock::new();
/// Whether the user has seen anything yet.
static IS_SHOWN: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Whether the window that is being drawn looks the same as before.
    static IS_SAME: Cell<bool> = const { Cell::new(false) };
    /// Whether the next window is the main one.
    static IS_MAIN: Cell<bool> = const { Cell::new(false) };
    /// The main window, as long as it is open.
    static MAIN: Cell<Option<RawWindowHandle>> = const { Cell::new(None) };
}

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

/// Remembers which adapter to use. Call this before opening a window. If there will be one
/// soon, the adapter is being opened already.
pub(crate) fn wish(graphics: Graphics, is_soon: bool) {
    #[cfg(windows)]
    direct3d::help();
    if is_soon {
        stage::prepare(graphics.clone());
    }
    drop(WISH.set(graphics));
}

/// What the window is drawn with, once it is open.
pub(crate) fn current() -> Option<Gpu> {
    CURRENT.read().ok()?.clone()
}

/// Whether the processor draws, because there is no driver for a graphics adapter.
pub(crate) fn is_software() -> bool {
    current().is_some_and(|gpu| gpu.kind == GpuKind::Software)
}

/// Whether there can be more than one window.
///
/// Without a driver for a graphics adapter, Windows draws with the processor. That is
/// slow, and it mixes up numbers that belong to different windows: letters take the size
/// of the window that was opened last. wgpu knows about it as "temporary CPU descriptors
/// are still used by the runtime".
pub(crate) fn has_windows() -> bool {
    !(cfg!(windows) && is_software())
}

/// Asks for a new picture from any thread, without rebuilding the interface.
pub(crate) fn redraw() {
    turns::note_change();
    ask();
}

/// Asks all windows what they look like now.
fn ask() {
    if let Some(shell) = SHELL.get() {
        shell.request_redraw();
    }
}

/// Leaves the window that is being drawn as it is.
pub(crate) fn keep() {
    IS_SAME.set(true);
}

/// The next window that opens is the main one.
pub(crate) fn expect_main() {
    IS_MAIN.set(true);
}

/// Takes the main window off the screen at once. A graphics card can take a while until it has
/// cleaned up, and nobody has to watch that. Has to come before the window is closed.
pub(crate) fn put_away() {
    let Some(window) = MAIN.take() else {
        return;
    };
    // SAFETY: Whoever closes the window calls this before, so it still exists.
    let window = unsafe { WindowHandle::borrow_raw(window) };
    lanlah_desktop::put_away(&window);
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

/// What somebody may want to choose among these: real cards. Nearly every computer also has
/// something that only looks like one, such as a driver that draws with the processor, and whoever
/// took that by mistake would get a slow window. Without any real card, all of them stay, and so
/// does whatever is `kept` because it was chosen before or draws the window.
pub(crate) fn offered<'a>(
    adapters: &'a [Gpu],
    kept: [Option<&Adapter>; 2],
) -> impl Iterator<Item = &'a Gpu> {
    let is_real = |gpu: &Gpu| matches!(gpu.kind, GpuKind::Dedicated | GpuKind::Integrated);
    let has_real = adapters.iter().any(is_real);
    adapters.iter().filter(move |gpu| {
        let mut kept = kept.into_iter().flatten();
        !has_real || is_real(gpu) || kept.any(|kept| same_adapter(kept, &gpu.adapter))
    })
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
fn preferred(wish: Backend) -> Vec<wgpu::Backends> {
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
    stage: Stage,
    alpha: wgpu::CompositeAlphaMode,
    settings: graphics::Settings,
    /// The window that was opened last. The next renderer is the one it is drawn with.
    window: Cell<Option<RawWindowHandle>>,
}

impl Compositor {
    /// Opens the best match for the wish among the adapters of some backends, unless there
    /// is a stage already.
    async fn open(
        backends: wgpu::Backends,
        wish: &Graphics,
        settings: graphics::Settings,
        window: impl Window + Clone,
        early: Option<Stage>,
    ) -> Result<Self, String> {
        if let Some(stage) = early {
            let surface = stage.instance.create_surface(window.clone());
            let surface = surface.map_err(|error| error.to_string());
            match surface.and_then(|surface| Self::on(stage, &surface, settings)) {
                Ok(this) => return Ok(this),
                Err(problem) => tracing::info!(problem, "the window needs another adapter"),
            }
        }
        let instance = instance(backends);
        let surface = instance
            .create_surface(window)
            .map_err(|error| error.to_string())?;
        let stage = Stage::open(instance, backends, wish, Some(&surface)).await?;
        Self::on(stage, &surface, settings)
    }

    /// Finds out how a window has to be drawn.
    fn on(
        mut stage: Stage,
        surface: &wgpu::Surface<'static>,
        settings: graphics::Settings,
    ) -> Result<Self, String> {
        let capabilities = surface.get_capabilities(&stage.adapter);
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
        stage.suit(format);
        Ok(Self {
            stage,
            alpha,
            settings,
            window: Cell::new(None),
        })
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
        let mut early = stage::early();
        for backends in preferred(wish.backend) {
            let window = compatible_window.clone();
            let attempt = Self::open(backends, &wish, settings, window, early.take());
            match attempt.await {
                Ok(this) => {
                    let gpu = describe(&this.stage.adapter.get_info());
                    tracing::info!(
                        ?gpu,
                        format = ?this.stage.format,
                        after = ?uptime(),
                        "drawing the window"
                    );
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
        let inner = iced_wgpu::Renderer::new(
            self.stage.engine.clone(),
            self.settings.default_font,
            self.settings.default_text_size,
        );
        Renderer::of(inner, Sight::of(self.window.take()))
    }

    fn create_surface<W: Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let handle = window.window_handle().ok().map(|window| window.as_raw());
        self.window.set(handle);
        if IS_MAIN.take() {
            MAIN.set(handle);
            // It is not shown yet, and nobody has to see it before there is something in it.
            splash::veil(&window);
        }
        let mut surface = self
            .stage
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
            &self.stage.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.stage.format,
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
        let info = self.stage.adapter.get_info();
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
        let result = if IS_SAME.take() {
            Ok(())
        } else {
            let result = iced_wgpu::window::compositor::present(
                &mut renderer.inner,
                surface,
                viewport,
                background_color,
                on_pre_present,
            );
            splash::is_there(opening::is_on());
            result
        };
        turns::end();
        if !IS_SHOWN.swap(true, Ordering::Relaxed) {
            tracing::info!(after = ?uptime(), "the first picture is there");
        }
        result
    }

    fn screenshot(
        &mut self,
        renderer: &mut Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        renderer.inner.screenshot(viewport, background_color)
    }
}

// Everything below hands over to iced's renderer.

impl compositor::Default for Renderer {
    type Compositor = Compositor;
}

impl renderer::Renderer for Renderer {
    fn start_layer(&mut self, bounds: Rectangle) {
        self.note(|| Some(Stroke::Layer(bounds)));
        self.opened.push(Opened::Layer(bounds));
    }

    fn end_layer(&mut self) {
        self.note(|| Some(Stroke::LayerEnd));
        // Whatever is opened last is closed first, and nothing was drawn in it.
        if self.opened.pop().is_none() {
            self.inner.end_layer();
        }
    }

    fn start_transformation(&mut self, transformation: Transformation) {
        self.note(|| Some(Stroke::Transformation(transformation)));
        self.opened.push(Opened::Transformation(transformation));
    }

    fn end_transformation(&mut self) {
        self.note(|| Some(Stroke::TransformationEnd));
        if self.opened.pop().is_none() {
            self.inner.end_transformation();
        }
    }

    fn fill_quad(&mut self, quad: renderer::Quad, background: impl Into<Background>) {
        let background = background.into();
        self.note(|| Some(Stroke::Quad(quad, background)));
        self.pen().fill_quad(quad, background);
    }

    fn reset(&mut self, new_bounds: Rectangle) {
        self.opened.clear();
        self.inner.reset(new_bounds);
    }

    fn allocate_image(
        &mut self,
        handle: &image::Handle,
        callback: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
    ) {
        self.inner.allocate_image(handle, callback);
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
        self.inner.default_font()
    }

    fn default_size(&self) -> Pixels {
        self.inner.default_size()
    }

    fn fill_paragraph(
        &mut self,
        text: &Self::Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.note(|| {
            Some(Stroke::Paragraph(
                text.clone(),
                position,
                color,
                clip_bounds,
            ))
        });
        self.pen()
            .fill_paragraph(text, position, color, clip_bounds);
    }

    fn fill_editor(
        &mut self,
        editor: &Self::Editor,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.pen().fill_editor(editor, position, color, clip_bounds);
    }

    fn fill_text(
        &mut self,
        text: text::Text,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        self.note(|| {
            Some(Stroke::Text(
                Box::new(text.clone()),
                position,
                color,
                clip_bounds,
            ))
        });
        self.pen().fill_text(text, position, color, clip_bounds);
    }
}

impl raw::Renderer for Renderer {
    fn fill_raw(&mut self, raw: raw::Raw) {
        self.note(|| Stroke::raw(&raw));
        self.pen().fill_raw(raw);
    }
}

impl mesh::Renderer for Renderer {
    fn draw_mesh(&mut self, mesh: Mesh) {
        self.note(|| Some(Stroke::Mesh(mesh.clone())));
        self.pen().draw_mesh(mesh);
    }

    fn draw_mesh_cache(&mut self, cache: mesh::Cache) {
        self.note(|| Some(Stroke::Meshes(cache.clone())));
        self.pen().draw_mesh_cache(cache);
    }
}

impl primitive::Renderer for Renderer {
    fn draw_primitive(&mut self, bounds: Rectangle, primitive: impl primitive::Primitive) {
        self.pen().draw_primitive(bounds, primitive);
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
        inner.await.map(|inner| Self::of(inner, Sight::default()))
    }

    fn name(&self) -> String {
        renderer::Headless::name(&self.inner)
    }

    fn screenshot(
        &mut self,
        size: Size<u32>,
        scale_factor: f32,
        background_color: Color,
    ) -> Vec<u8> {
        renderer::Headless::screenshot(&mut self.inner, size, scale_factor, background_color)
    }
}

/// Lets tests use the graphics adapter one after the other.
///
/// Direct3D has a single device for each adapter in a program. Where the processor is the
/// adapter, that one is lost when several tests use it at once.
#[cfg(test)]
pub(crate) fn my_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    // A test that has failed does not keep the others from trying.
    TURN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Draws a small picture without a window, and returns the red, green and blue of its middle in
/// every row. Nothing, if there is nothing here that can draw.
#[cfg(test)]
pub(crate) fn rows_of(size: u32, draw: impl FnOnce(&mut Renderer, Rectangle)) -> Vec<[u8; 3]> {
    use iced::advanced::Renderer as _;
    use iced::advanced::renderer::Headless;

    let _turn = my_turn();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let opened = <Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), None);
    let Some(mut renderer) = runtime.block_on(opened) else {
        println!("nothing here can draw");
        return Vec::new();
    };
    let all = Rectangle::with_size(Size::new(size as f32, size as f32));
    renderer.reset(all);
    draw(&mut renderer, all);
    let picture = Size::new(size, size);
    let pixels = Headless::screenshot(&mut renderer, picture, 1.0, Color::BLACK);
    let (pixels, _) = pixels.as_chunks::<4>();
    let rows = pixels.chunks_exact(size as usize);
    rows.map(|row| row[size as usize / 2])
        .map(|[red, green, blue, _]| [red, green, blue])
        .collect()
}

#[cfg(test)]
mod tests {
    use iced::advanced::Renderer as _;
    use iced::advanced::renderer::Quad;

    use super::*;

    #[test]
    fn an_empty_layer_cuts_nothing_off() {
        let rows = rows_of(8, |renderer, all| {
            let row = |y: f32| Quad {
                bounds: Rectangle {
                    y,
                    height: 1.0,
                    ..all
                },
                ..Quad::default()
            };
            renderer.fill_quad(row(0.0), Color::WHITE);
            let upper = Rectangle { height: 4.0, ..all };
            renderer.with_layer(upper, |_| {});
            renderer.with_layer(all, |renderer| {
                renderer.with_translation([0.0, 1.0].into(), |_| {});
                renderer.with_layer(upper, |renderer| {
                    renderer.fill_quad(row(2.0), Color::WHITE);
                    renderer.fill_quad(row(5.0), Color::WHITE);
                });
                renderer.fill_quad(row(6.0), Color::WHITE);
            });
        });
        if rows.is_empty() {
            return;
        }
        let is_white: Vec<bool> = rows.iter().map(|color| color[0] > 200).collect();
        let expected: Vec<bool> = (0..8).map(|y| [0, 2, 6].contains(&y)).collect();
        assert_eq!(is_white, expected);
    }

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
    fn only_real_cards_are_offered() {
        let gpu = |name: &str, device, kind| Gpu {
            adapter: adapter(name, 0x1234, device),
            kind,
            backends: vec![Backend::Vulkan],
        };
        let all = [
            gpu("NVIDIA GeForce RTX 2060", 1, GpuKind::Dedicated),
            gpu("Intel(R) UHD Graphics 630", 2, GpuKind::Integrated),
            gpu("Somebody's Virtual Display", 3, GpuKind::Virtual),
            gpu("Microsoft Basic Render Driver", 4, GpuKind::Software),
        ];
        let devices = |adapters, kept| {
            let offered = offered(adapters, kept);
            offered.map(|gpu| gpu.adapter.device).collect::<Vec<_>>()
        };
        assert_eq!(devices(&all, [None, None]), [1, 2]);
        // What was chosen before can be seen and changed, and so can what draws the window.
        let [virtual_one, software] = [&all[2].adapter, &all[3].adapter];
        assert_eq!(devices(&all, [Some(virtual_one), None]), [1, 2, 3]);
        assert_eq!(
            devices(&all, [Some(&all[0].adapter), Some(software)]),
            [1, 2, 4]
        );
        // Something always draws it.
        assert_eq!(devices(&all[2..], [None, None]), [3, 4]);
    }

    #[test]
    fn every_backend_has_a_fallback() {
        for wish in [
            Backend::Automatic,
            Backend::Vulkan,
            Backend::OpenGl,
            Backend::Metal,
        ] {
            let order = preferred(wish);
            assert!(order.len() >= 2, "{wish:?}: {order:?}");
            let mut unique = order.clone();
            unique.dedup();
            assert_eq!(order, unique);
        }
    }
}
