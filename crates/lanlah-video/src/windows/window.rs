//! Pictures of a window, from Windows Graphics Capture.
//!
//! They show the window alone, even when others are in front of it. Windows 10
//! draws a yellow frame around it meanwhile, and only Windows 11 lets us do without.

use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_TEXTURE2D_DESC, ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};
use windows::core::{Interface, factory};

use super::gpu::{Gpu, Texture};
use super::judge::Judge;
use super::{Library, screen, text};
use crate::capture::Capture;
use crate::codec::{Image, VideoError};
use crate::picture::Size;

/// Pictures that the system may have ready at the same time.
const BUFFERS: i32 = 2;
/// Time between two looks at a window in which nothing happens: in the beginning,
/// and after a while.
const LOOK: Duration = Duration::from_millis(8);
const GLANCE: Duration = Duration::from_millis(30);
/// How long nothing has to happen for that.
const CALM: Duration = Duration::from_millis(1500);
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// What the system tells us from threads of its own.
#[derive(Default)]
struct News {
    has_picture: bool,
    is_closed: bool,
}

#[derive(Default)]
struct Bell {
    news: Mutex<News>,
    rung: Condvar,
}

impl Bell {
    fn news(&self) -> MutexGuard<'_, News> {
        self.news.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ring(&self, change: impl FnOnce(&mut News)) {
        change(&mut self.news());
        self.rung.notify_all();
    }
}

/// Takes pictures of a window, or of a screen where nothing else works.
pub(super) struct Feed {
    window: Option<HWND>,
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    /// The size that the pictures of the pool have.
    room: SizeInt32,
    device: IDirect3DDevice,
    bell: Arc<Bell>,
    picture: Option<Picture>,
    /// When something has changed last.
    changed: Instant,
    gpu: Rc<Gpu>,
    /// Says when the window is closed, as long as it is kept.
    _item: GraphicsCaptureItem,
    /// Is dropped last.
    _library: Library,
}

/// Our own copy of what the window shows.
struct Picture {
    texture: Texture,
    judge: Judge,
    view: ID3D11ShaderResourceView,
}

impl Picture {
    fn new(gpu: &Rc<Gpu>, size: Size) -> Result<Self, VideoError> {
        let texture = Texture::new(Rc::clone(gpu), size)?;
        let judge = Judge::new(gpu, size)?;
        Ok(Self {
            view: judge.view(&texture.inner)?,
            judge,
            texture,
        })
    }
}

fn is_closed(window: HWND) -> bool {
    // SAFETY: Any number may be asked about.
    !unsafe { IsWindow(Some(window)) }.as_bool()
}

fn is_aside(window: HWND) -> bool {
    // SAFETY: Any number may be asked about.
    unsafe { IsIconic(window) }.as_bool()
}

fn interop() -> Result<IGraphicsCaptureItemInterop, VideoError> {
    let is_known = GraphicsCaptureSession::IsSupported().unwrap_or(false);
    if !is_known {
        let reason = "Windows cannot capture windows".to_owned();
        return Err(VideoError::Unsupported(reason));
    }
    Ok(factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?)
}

impl Feed {
    pub(super) fn of_window(number: u64) -> Result<Self, VideoError> {
        let library = Library::open()?;
        super::see_real_pixels();
        let window = HWND(number as *mut std::ffi::c_void);
        if is_closed(window) {
            return Err(VideoError::Gone);
        }
        // SAFETY: A plain call.
        let item = unsafe { interop()?.CreateForWindow(window)? };
        Self::start(library, Gpu::usual()?, item, Some(window))
    }

    pub(super) fn of_screen(name: &str) -> Result<Self, VideoError> {
        let library = Library::open()?;
        super::see_real_pixels();
        for (adapter, output) in screen::outputs()? {
            // SAFETY: Plain calls.
            unsafe {
                let description = output.GetDesc()?;
                if text(&description.DeviceName) == name {
                    let item = interop()?.CreateForMonitor(description.Monitor)?;
                    return Self::start(library, Gpu::open(&adapter)?, item, None);
                }
            }
        }
        Err(VideoError::Gone)
    }

    fn start(
        library: Library,
        gpu: Rc<Gpu>,
        item: GraphicsCaptureItem,
        window: Option<HWND>,
    ) -> Result<Self, VideoError> {
        // SAFETY: A plain call.
        let device: IDirect3DDevice = unsafe {
            CreateDirect3D11DeviceFromDXGIDevice(&gpu.device.cast::<IDXGIDevice>()?)?.cast()?
        };
        let room = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, room)?;
        let bell = Arc::<Bell>::default();
        let own = Arc::clone(&bell);
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            own.ring(|news| news.has_picture = true);
            Ok(())
        }))?;
        let own = Arc::clone(&bell);
        item.Closed(&TypedEventHandler::new(move |_, _| {
            own.ring(|news| news.is_closed = true);
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        // Older versions of Windows do not know these.
        let _ = session.SetIsCursorCaptureEnabled(true);
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetIncludeSecondaryWindows(true);
        session.StartCapture()?;
        Ok(Self {
            window,
            session,
            pool,
            room,
            device,
            bell,
            picture: None,
            changed: Instant::now(),
            gpu,
            _item: item,
            _library: library,
        })
    }

    /// Takes over a picture. Returns whether anything is new in it.
    fn take(&mut self, frame: &Direct3D11CaptureFrame) -> Result<bool, VideoError> {
        // Windows that are put aside turn into something tiny.
        if self.window.is_some_and(is_aside) {
            return Ok(false);
        }
        let content = frame.ContentSize()?;
        let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let mut description = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: The pointer leads to a variable that outlives the call.
        let texture = unsafe {
            let texture: ID3D11Texture2D = surface.GetInterface()?;
            texture.GetDesc(&raw mut description);
            texture
        };
        let size = Size::new(
            (content.Width.max(0) as u32).min(description.Width),
            (content.Height.max(0) as u32).min(description.Height),
        );
        if size.width < 2 || size.height < 2 {
            return Ok(false);
        }
        let mut is_new = true;
        let picture = match self.picture.take() {
            Some(picture) if picture.texture.size == size => {
                // The rest of the texture does not belong to the window.
                let now = picture.judge.view(&texture)?;
                is_new = picture.judge.count(&picture.view, &now)? > 0;
                picture
            }
            _ => Picture::new(&self.gpu, size)?,
        };
        let area = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: size.width,
            bottom: size.height,
            back: 1,
        };
        let picture = self.picture.insert(picture);
        if is_new {
            // SAFETY: The area is inside of both textures.
            unsafe {
                self.gpu.context.CopySubresourceRegion(
                    &picture.texture.inner,
                    0,
                    0,
                    0,
                    0,
                    &texture,
                    0,
                    Some(&raw const area),
                );
            }
        }
        if content != self.room && content.Width > 0 && content.Height > 0 {
            // What was cut off comes with the next picture.
            self.room = content;
            self.pool.Recreate(&self.device, FORMAT, BUFFERS, content)?;
        }
        Ok(is_new)
    }

    /// Looks at the newest picture, if there is one within `patience`. Returns
    /// whether anything is new in it.
    fn look(&mut self, patience: Duration) -> Result<bool, VideoError> {
        {
            let is_waiting = |news: &mut News| !(news.has_picture || news.is_closed);
            let bell = &self.bell;
            let waited = bell
                .rung
                .wait_timeout_while(bell.news(), patience, is_waiting);
            let (mut news, _) = waited.unwrap_or_else(PoisonError::into_inner);
            if news.is_closed {
                return Err(VideoError::Gone);
            }
            if !std::mem::take(&mut news.has_picture) {
                return Ok(false);
            }
        }
        // Only the newest one matters.
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(older) = newest.replace(frame) {
                older.Close()?;
            }
        }
        let Some(frame) = newest else {
            return Ok(false);
        };
        let result = self.take(&frame);
        frame.Close()?;
        result
    }
}

impl Capture for Feed {
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError> {
        let end = Instant::now() + patience;
        loop {
            // The system does not always say when a window is closed.
            if self.window.is_some_and(is_closed) {
                return Err(VideoError::Gone);
            }
            let left = end.saturating_duration_since(Instant::now());
            if self.look(left)? {
                self.changed = Instant::now();
                return Ok(true);
            }
            let is_calm = self.changed.elapsed() > CALM;
            let pause = if is_calm { GLANCE } else { LOOK };
            let left = end.saturating_duration_since(Instant::now());
            thread::sleep(pause.min(left));
            if left.is_zero() {
                return Ok(false);
            }
        }
    }

    fn image(&self) -> Option<Image<'_>> {
        let picture = self.picture.as_ref()?;
        Some(Image::Texture(&picture.texture))
    }

    fn size(&self) -> Size {
        self.picture
            .as_ref()
            .map_or(Size::default(), |picture| picture.texture.size)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        // Nothing can be done about it when that fails.
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
