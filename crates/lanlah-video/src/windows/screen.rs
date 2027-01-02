//! Pictures of a whole screen, from Desktop Duplication.
//!
//! The system hands over what the screen shows and only wakes up when it changes.
//! Unlike the other way, there is no frame around the screen while it is shown.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COMPOSITE_MODE_SOURCE_COPY;
use windows::Win32::Graphics::Direct3D11::{D3D11_BIND_SHADER_RESOURCE, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_ROTATE90,
    DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_DENIED, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE,
    DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_UNSUPPORTED, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_POINTER_SHAPE_INFO, IDXGIAdapter1, IDXGIFactory1,
    IDXGIOutput, IDXGIOutput5, IDXGIOutputDuplication,
};
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use super::easel::{Easel, Sheet};
use super::gpu::{Gpu, Texture};
use super::pointer::Pointer;
use super::text;
use crate::capture::Capture;
use crate::codec::{Image, VideoError};
use crate::fidelity::Fidelity;
use crate::picture::Size;

/// Time between two times of trying while the system hides the screen.
const PAUSE: Duration = Duration::from_millis(250);
/// How often it may fail for no obvious reason.
const CHANCES: u32 = 8;

/// Takes pictures of a screen.
pub(super) struct Screen {
    name: String,
    /// Is missing while the system hides the screen, or after it has changed.
    source: Option<Source>,
    picture: Option<Picture>,
    pointer: Pointer,
    /// Whether the picture is another one although the screen has not changed.
    is_retouched: bool,
    gpu: Arc<Gpu>,
    easel: Easel,
    failures: u32,
}

struct Source {
    duplication: IDXGIOutputDuplication,
    rotation: DXGI_MODE_ROTATION,
    /// The size before it is turned.
    size: Size,
    /// Whether its last picture was not given back yet.
    is_held: bool,
}

/// Our own copy of what the screen shows.
struct Picture {
    texture: Texture,
    canvas: Sheet,
    /// Screens that stand upright are delivered lying down.
    lying: Option<(ID3D11Texture2D, Sheet)>,
}

/// How large a screen is after it was turned.
fn upright(size: Size, rotation: DXGI_MODE_ROTATION) -> Size {
    if matches!(
        rotation,
        DXGI_MODE_ROTATION_ROTATE90 | DXGI_MODE_ROTATION_ROTATE270
    ) {
        Size::new(size.height, size.width)
    } else {
        size
    }
}

/// Turns a picture of this size clockwise.
fn turn(size: Size, rotation: DXGI_MODE_ROTATION) -> Option<Matrix3x2> {
    let (width, height) = (size.width as f32, size.height as f32);
    let matrix = |m11, m12, m21, m22, m31, m32| Matrix3x2 {
        m11,
        m12,
        m21,
        m22,
        m31,
        m32,
    };
    match rotation {
        DXGI_MODE_ROTATION_ROTATE90 => Some(matrix(0.0, 1.0, -1.0, 0.0, height, 0.0)),
        DXGI_MODE_ROTATION_ROTATE180 => Some(matrix(-1.0, 0.0, 0.0, -1.0, width, height)),
        DXGI_MODE_ROTATION_ROTATE270 => Some(matrix(0.0, -1.0, 1.0, 0.0, 0.0, width)),
        _ => None,
    }
}

/// Every screen, with the adapter that it is connected to.
pub(super) fn outputs() -> Result<Vec<(IDXGIAdapter1, IDXGIOutput)>, VideoError> {
    let mut found = Vec::new();
    // SAFETY: Plain calls. Each list ends with an error.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for adapter in (0..).map_while(|number| factory.EnumAdapters1(number).ok()) {
            for output in (0..).map_while(|number| adapter.EnumOutputs(number).ok()) {
                if output.GetDesc()?.AttachedToDesktop.as_bool() {
                    found.push((adapter.clone(), output));
                }
            }
        }
    }
    Ok(found)
}

fn find(name: &str) -> Result<(IDXGIAdapter1, IDXGIOutput5), VideoError> {
    for (adapter, output) in outputs()? {
        // SAFETY: A plain call.
        if text(&unsafe { output.GetDesc()? }.DeviceName) == name {
            return Ok((adapter, output.cast()?));
        }
    }
    Err(VideoError::Gone)
}

impl Screen {
    pub(super) fn open(name: &str) -> Result<Self, VideoError> {
        super::get_ready()?;
        super::see_real_pixels();
        let (adapter, output) = find(name)?;
        let gpu = Gpu::open(&adapter)?;
        // A screen that cannot be captured at all should say so at once.
        let source = Source::open(&gpu, &output)?;
        Ok(Self {
            name: name.to_owned(),
            source,
            picture: None,
            pointer: Pointer::default(),
            is_retouched: false,
            easel: Easel::new(&gpu)?,
            gpu,
            failures: 0,
        })
    }

    /// Begins again after something has changed.
    fn reopen(&mut self) -> Result<(), VideoError> {
        let (adapter, output) = find(&self.name)?;
        if !self.gpu.is_same(&adapter) {
            self.gpu = Gpu::open(&adapter)?;
            self.easel = Easel::new(&self.gpu)?;
            self.picture = None;
            self.pointer.reset();
        }
        self.source = Source::open(&self.gpu, &output)?;
        Ok(())
    }

    /// Takes over what has changed. Returns whether anything has.
    fn take(
        &mut self,
        source: &Source,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        texture: &ID3D11Texture2D,
    ) -> Result<bool, VideoError> {
        let size = upright(source.size, source.rotation);
        let (picture, is_first) = match self.picture.take() {
            Some(picture) if picture.fits(source) => (picture, false),
            _ => {
                self.pointer.forget();
                (Picture::new(&self.gpu, &self.easel, source, size)?, true)
            }
        };
        let picture = self.picture.insert(picture);
        let has_moved = info.LastMouseUpdateTime != 0;
        // The first one always has to be taken, whatever it says.
        let has_changed = info.LastPresentTime != 0 || is_first;
        if !(has_changed || has_moved) {
            return Ok(false);
        }

        if has_changed {
            self.pointer.forget();
            picture.copy(&self.gpu, &self.easel, source, texture)?;
        } else {
            self.pointer.wipe(&picture.texture);
        }
        if has_moved {
            let place = info.PointerPosition;
            let is_visible = place.Visible.as_bool();
            self.pointer.place = is_visible.then_some((place.Position.x, place.Position.y));
        }
        if info.PointerShapeBufferSize > 0 {
            let mut data = vec![0_u8; info.PointerShapeBufferSize as usize];
            let mut shape = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
            let mut needed = 0;
            // SAFETY: There is as much room as the system has asked for.
            unsafe {
                source.duplication.GetFramePointerShape(
                    data.len() as u32,
                    data.as_mut_ptr().cast(),
                    &raw mut needed,
                    &raw mut shape,
                )?;
            }
            self.pointer
                .change(&picture.texture, &self.easel, &shape, &data)?;
        }
        self.pointer
            .paint(&picture.texture, &picture.canvas, &self.easel)?;
        // Nobody has to know that it moves if nobody can see it.
        Ok(has_changed || self.pointer.is_shown)
    }
}

impl Source {
    /// Gives the last picture back to the system, unless it has it already.
    fn give_back(&mut self) {
        if std::mem::take(&mut self.is_held) {
            // SAFETY: A plain call. If it fails, the next one does as well.
            let _ = unsafe { self.duplication.ReleaseFrame() };
        }
    }

    /// Returns nothing while the system hides the screen: when it is locked, and
    /// when it asks for a password.
    fn open(gpu: &Gpu, output: &IDXGIOutput5) -> Result<Option<Self>, VideoError> {
        let formats = [DXGI_FORMAT_B8G8R8A8_UNORM];
        // SAFETY: Everything outlives the calls.
        let result = unsafe {
            output
                .DuplicateOutput1(&gpu.device, 0, &formats)
                .or_else(|_| output.DuplicateOutput(&gpu.device))
        };
        match result {
            Ok(duplication) => {
                // SAFETY: A plain call.
                let description = unsafe { duplication.GetDesc() };
                let mode = description.ModeDesc;
                Ok(Some(Self {
                    duplication,
                    rotation: description.Rotation,
                    size: Size::new(mode.Width, mode.Height),
                    is_held: false,
                }))
            }
            Err(error) => match error.code() {
                E_ACCESSDENIED
                | DXGI_ERROR_ACCESS_DENIED
                | DXGI_ERROR_SESSION_DISCONNECTED
                | DXGI_ERROR_NOT_CURRENTLY_AVAILABLE => Ok(None),
                DXGI_ERROR_UNSUPPORTED => Err(VideoError::Unsupported(error.to_string())),
                _ => Err(error.into()),
            },
        }
    }
}

impl Picture {
    fn new(gpu: &Arc<Gpu>, easel: &Easel, source: &Source, size: Size) -> Result<Self, VideoError> {
        let texture = Texture::new(Arc::clone(gpu), size)?;
        let lying = turn(source.size, source.rotation)
            .map(|_| {
                let (format, binding) = (DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE.0);
                let texture = gpu.texture(source.size, format, binding)?;
                let sheet = easel.source(&texture)?;
                Ok::<_, VideoError>((texture, sheet))
            })
            .transpose()?;
        Ok(Self {
            canvas: easel.canvas(&texture.inner)?,
            texture,
            lying,
        })
    }

    fn fits(&self, source: &Source) -> bool {
        let is_lying = turn(source.size, source.rotation).is_some();
        self.texture.size == upright(source.size, source.rotation)
            && self.lying.is_some() == is_lying
    }

    fn copy(
        &self,
        gpu: &Gpu,
        easel: &Easel,
        source: &Source,
        texture: &ID3D11Texture2D,
    ) -> Result<(), VideoError> {
        let turned = turn(source.size, source.rotation).zip(self.lying.as_ref());
        // SAFETY: Both textures have the same size and format.
        unsafe {
            let Some((place, (lying, sheet))) = turned else {
                gpu.context.CopyResource(&self.texture.inner, texture);
                return Ok(());
            };
            gpu.context.CopyResource(lying, texture);
            let mode = D2D1_COMPOSITE_MODE_SOURCE_COPY;
            easel.paint(&self.canvas, &place, &[(sheet, mode)])
        }
    }
}

impl Capture for Screen {
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError> {
        if std::mem::take(&mut self.is_retouched) {
            return Ok(true);
        }
        let Some(mut source) = self.source.take() else {
            match self.reopen() {
                Ok(()) if self.source.is_some() => self.failures = 0,
                // Whoever watches keeps the last picture in the meantime.
                Ok(()) => thread::sleep(PAUSE.min(patience)),
                Err(VideoError::Broken(error)) if self.failures < CHANCES => {
                    tracing::debug!(%error, "the screen cannot be captured at the moment");
                    self.failures += 1;
                    thread::sleep(PAUSE);
                }
                Err(error) => return Err(error),
            }
            return Ok(false);
        };
        source.give_back();
        let (mut info, mut resource) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        // SAFETY: Both pointers lead to variables that outlive the call.
        let result = unsafe {
            let patience = patience.as_millis() as u32;
            source
                .duplication
                .AcquireNextFrame(patience, &raw mut info, &raw mut resource)
        };
        match result {
            Ok(()) => source.is_held = true,
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                self.source = Some(source);
                return Ok(false);
            }
            // The screen has changed, or the system hides it now.
            Err(error) => {
                tracing::debug!(%error, "the screen has changed");
                return Ok(false);
            }
        }
        let texture = resource
            .ok_or_else(|| VideoError::Broken("there is no picture".to_owned()))
            .and_then(|resource| Ok(resource.cast::<ID3D11Texture2D>()?));
        let result = texture.and_then(|texture| self.take(&source, &info, &texture));
        self.source = Some(source);
        result
    }

    fn finish(&mut self) {
        if let Some(source) = &mut self.source {
            source.give_back();
        }
    }

    fn adapt(&mut self, fidelity: &Fidelity) {
        let is_shown = fidelity.has_pointer;
        let was_shown = std::mem::replace(&mut self.pointer.is_shown, is_shown);
        if let Some(picture) = self.picture.as_ref().filter(|_| was_shown != is_shown) {
            self.pointer.wipe(&picture.texture);
            let result = self
                .pointer
                .paint(&picture.texture, &picture.canvas, &self.easel);
            if let Err(error) = result {
                tracing::debug!(%error, "the pointer cannot be painted");
            }
            self.is_retouched = true;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upright_screens_are_turned() {
        let lying = Size::new(1920, 1080);
        let apply = |rotation, (x, y): (f32, f32)| {
            let m = turn(lying, rotation).unwrap();
            (x * m.m11 + y * m.m21 + m.m31, x * m.m12 + y * m.m22 + m.m32)
        };
        // The first corner goes to the top right, and the last one to the bottom left.
        assert_eq!(
            apply(DXGI_MODE_ROTATION_ROTATE90, (0.0, 0.0)),
            (1080.0, 0.0)
        );
        assert_eq!(
            apply(DXGI_MODE_ROTATION_ROTATE90, (1920.0, 1080.0)),
            (0.0, 1920.0)
        );
        assert_eq!(
            apply(DXGI_MODE_ROTATION_ROTATE180, (0.0, 0.0)),
            (1920.0, 1080.0)
        );
        assert_eq!(
            apply(DXGI_MODE_ROTATION_ROTATE270, (0.0, 0.0)),
            (0.0, 1920.0)
        );
        assert_eq!(
            apply(DXGI_MODE_ROTATION_ROTATE270, (1920.0, 1080.0)),
            (1080.0, 0.0)
        );
        assert_eq!(
            upright(lying, DXGI_MODE_ROTATION_ROTATE90),
            Size::new(1080, 1920)
        );
        assert_eq!(upright(lying, DXGI_MODE_ROTATION_ROTATE180), lying);
    }
}
