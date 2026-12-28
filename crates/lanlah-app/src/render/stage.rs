//! Opens a graphics adapter, if possible before there is a window.
//!
//! Nothing at the start takes longer, so it happens next to everything else: while the
//! window is still being made, its adapter is already open.

use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use iced::advanced::graphics::Shell;
use iced::futures::FutureExt;
use iced_wgpu::wgpu;
use lanlah_engine::settings::{Adapter, Graphics};

#[cfg(windows)]
use super::direct3d;
use super::{describe, instance, preferred, same_adapter};

/// What nearly every window wants to be drawn in.
const USUAL: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// The adapter that is being opened for a window that is not there yet.
static EARLY: Mutex<Option<JoinHandle<Result<Stage, String>>>> = Mutex::new(None);

/// An open adapter with everything that draws.
pub(super) struct Stage {
    pub(super) instance: wgpu::Instance,
    pub(super) adapter: wgpu::Adapter,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) engine: iced_wgpu::Engine,
    pub(super) format: wgpu::TextureFormat,
}

/// Begins to open the adapter for the first window in the background.
pub(super) fn prepare(wish: Graphics) {
    let work = move || {
        // Whether the window can be drawn with it remains to be seen. OpenGL has to know the
        // window before anything else, but it is only the last resort.
        let backends = preferred(wish.backend)[0];
        if backends == wgpu::Backends::GL {
            return Err("OpenGL has to wait for the window".to_owned());
        }
        // Only in a browser there is something to wait for.
        Stage::open(instance(backends), backends, &wish, None)
            .now_or_never()
            .unwrap_or_else(|| Err("the graphics adapter does not answer".to_owned()))
    };
    match thread::Builder::new()
        .name("graphics".to_owned())
        .spawn(work)
    {
        Ok(thread) => {
            *EARLY.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread);
        }
        Err(error) => tracing::warn!(%error, "the graphics adapter has to wait for the window"),
    }
}

/// What was opened before there was a window. Only the first one gets it.
pub(super) fn early() -> Option<Stage> {
    let thread = EARLY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()?;
    let problem = match thread.join() {
        Ok(Ok(stage)) => return Some(stage),
        Ok(Err(problem)) => problem,
        Err(_) => "the thread has panicked".to_owned(),
    };
    tracing::info!(problem, "no adapter was opened before the window");
    None
}

impl Stage {
    /// Opens the best match for a wish. If the window is known, it has to suit that one.
    pub(super) async fn open(
        instance: wgpu::Instance,
        backends: wgpu::Backends,
        wish: &Graphics,
        surface: Option<&wgpu::Surface<'static>>,
    ) -> Result<Self, String> {
        let adapter = pick(&instance, backends, wish, surface)
            .await
            .ok_or_else(|| format!("no adapter for {backends:?}"))?;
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
                    let engine = engine(&adapter, &device, &queue, USUAL);
                    return Ok(Self {
                        instance,
                        adapter,
                        device,
                        queue,
                        engine,
                        format: USUAL,
                    });
                }
                Err(error) => problem = error.to_string(),
            }
        }
        Err(problem)
    }

    /// Makes everything that draws anew if a window wants something unusual.
    pub(super) fn suit(&mut self, format: wgpu::TextureFormat) {
        if format != self.format {
            self.engine = engine(&self.adapter, &self.device, &self.queue, format);
            self.format = format;
        }
    }
}

/// Everything iced draws with.
fn engine(
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
) -> iced_wgpu::Engine {
    // Whatever is not a rectangle smooths its own edges. The shell would only be there for
    // pictures that iced loads itself, and there are none.
    let (antialiasing, shell) = (None, Shell::headless());
    iced_wgpu::Engine::new(
        adapter,
        device.clone(),
        queue.clone(),
        format,
        antialiasing,
        shell,
    )
}

async fn pick(
    instance: &wgpu::Instance,
    backends: wgpu::Backends,
    wish: &Graphics,
    surface: Option<&wgpu::Surface<'static>>,
) -> Option<wgpu::Adapter> {
    if let Some(wanted) = &wish.adapter {
        let found = alone(Some(wanted), || instance.enumerate_adapters(backends))
            .unwrap_or_else(|| instance.enumerate_adapters(backends))
            .into_iter()
            .find(|adapter| {
                same_adapter(wanted, &describe(&adapter.get_info()).adapter)
                    && surface.is_none_or(|surface| adapter.is_surface_supported(surface))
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
    let options = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: surface,
        force_fallback_adapter: false,
    };
    let frugal = alone(None, || instance.request_adapter(&options));
    if let Some(request) = frugal
        && let Ok(adapter) = request.await
    {
        return Some(adapter);
    }
    instance.request_adapter(&options).await.ok()
}

/// Does something while no other adapter can be opened, or nothing if that is not possible.
/// Without a wish it is the one that saves power.
///
/// To list the adapters, wgpu opens all of them with Direct3D. A card that sleeps in a laptop
/// needs a second to wake up for that, only to hear that nobody needs it.
#[cfg_attr(
    not(windows),
    expect(unused_variables, reason = "only Direct3D is like that")
)]
fn alone<T>(wanted: Option<&Adapter>, work: impl FnOnce() -> T) -> Option<T> {
    #[cfg(windows)]
    {
        let _others_sleep = direct3d::Alone::with(wanted)?;
        Some(work())
    }
    #[cfg(not(windows))]
    None
}
