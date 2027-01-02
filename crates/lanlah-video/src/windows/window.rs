//! Pictures of a window, from Windows Graphics Capture.
//!
//! They show the window alone, even when others are in front of it. Windows 10
//! draws a yellow frame around it meanwhile, and only Windows 11 lets us do without.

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
use super::{screen, text};
use crate::capture::Capture;
use crate::codec::{Image, VideoError};
use crate::fidelity::Fidelity;
use crate::picture::Size;

/// Pictures that the system may have ready at the same time.
const BUFFERS: i32 = 2;
/// Time between two looks at a window in which nothing happens: in the beginning,
/// and after a while.
const LOOK: Duration = Duration::from_millis(8);
const GLANCE: Duration = Duration::from_millis(30);
/// How long nothing has to happen for that.
const CALM: Duration = Duration::from_millis(1500);
/// How long the graphics adapter may think about what is new. After that, something is.
const THINKING: Duration = Duration::from_millis(20);
/// After so many new pictures in a row, the next one will be new as well.
const SURE: u32 = 5;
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
    /// What the system gets back once the last picture was encoded.
    held: Option<Direct3D11CaptureFrame>,
    /// When something has changed last.
    changed: Instant,
    gpu: Arc<Gpu>,
    /// Says when the window is closed, as long as it is kept.
    _item: GraphicsCaptureItem,
}

/// Our own copy of what the window shows.
struct Picture {
    texture: Texture,
    judge: Judge,
    /// Lets the judge look at the textures of the system. There are only a few.
    views: Vec<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
    /// How many pictures in a row were new, and whether the judge still has to say something about
    /// one of them.
    streak: u32,
    is_asked: bool,
}

impl Picture {
    fn new(gpu: &Arc<Gpu>, size: Size) -> Result<Self, VideoError> {
        Ok(Self {
            texture: Texture::new(Arc::clone(gpu), size)?,
            judge: Judge::new(gpu, size)?,
            views: Vec::new(),
            streak: 0,
            is_asked: false,
        })
    }

    fn view(&mut self, texture: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView, VideoError> {
        let known = self.views.iter().find(|(known, _)| known == texture);
        if let Some((_, view)) = known {
            return Ok(view.clone());
        }
        let view = self.judge.view(texture)?;
        if self.views.len() > BUFFERS as usize {
            self.views.remove(0);
        }
        self.views.push((texture.clone(), view.clone()));
        Ok(view)
    }

    /// Whether anything in a texture of the system is new.
    fn differs(&mut self, texture: &ID3D11Texture2D) -> Result<bool, VideoError> {
        let now = self.view(texture)?;
        if self.streak < SURE {
            self.judge.ask(&self.texture.view, &now);
            let is_new = self.judge.answer(THINKING)? != Some(0);
            self.streak = if is_new { self.streak + 1 } else { 0 };
            return Ok(is_new);
        }
        // While everything moves, the answer may come later. Next to a game that needs the whole
        // adapter, somebody who waits for it would only see every second picture.
        if self.is_asked {
            match self.judge.answer(Duration::ZERO)? {
                None => return Ok(true),
                Some(0) => {
                    (self.streak, self.is_asked) = (0, false);
                    return self.differs(texture);
                }
                Some(_) => {}
            }
        }
        self.judge.ask(&self.texture.view, &now);
        self.is_asked = true;
        Ok(true)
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
        super::get_ready()?;
        super::see_real_pixels();
        let window = HWND(number as *mut std::ffi::c_void);
        if is_closed(window) {
            return Err(VideoError::Gone);
        }
        // SAFETY: A plain call.
        let item = unsafe { interop()?.CreateForWindow(window)? };
        Self::start(Gpu::usual()?, item, Some(window))
    }

    pub(super) fn of_screen(name: &str) -> Result<Self, VideoError> {
        super::get_ready()?;
        super::see_real_pixels();
        for (adapter, output) in screen::outputs()? {
            // SAFETY: Plain calls.
            unsafe {
                let description = output.GetDesc()?;
                if text(&description.DeviceName) == name {
                    let item = interop()?.CreateForMonitor(description.Monitor)?;
                    return Self::start(Gpu::open(&adapter)?, item, None);
                }
            }
        }
        Err(VideoError::Gone)
    }

    fn start(
        gpu: Arc<Gpu>,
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
            held: None,
            changed: Instant::now(),
            gpu,
            _item: item,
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
            Some(mut picture) if picture.texture.size == size => {
                // The rest of the texture does not belong to the window.
                is_new = picture.differs(&texture)?;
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
        self.finish();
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
        if matches!(result, Ok(true)) {
            self.held = Some(frame);
        } else {
            frame.Close()?;
        }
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

    fn finish(&mut self) {
        if let Some(frame) = self.held.take() {
            // Nothing can be done about it when that fails.
            let _ = frame.Close();
        }
    }

    fn adapt(&mut self, fidelity: &Fidelity) {
        let is_shown = fidelity.has_pointer;
        let _ = self.session.SetIsCursorCaptureEnabled(is_shown);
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
