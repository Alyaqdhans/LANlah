//! A graphics adapter.

use std::sync::{Arc, OnceLock};

use windows::Win32::Foundation::{HMODULE, LUID};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
    D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VideoDevice,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
use windows::Win32::Media::MediaFoundation::IMFDXGIDeviceManager;
use windows::core::Interface;

use super::foundation;
use super::scaler::Tools;
use super::shader::missing;
use crate::codec::VideoError;
use crate::format::Format;
use crate::picture::{Pixels, Size};

/// A graphics adapter that pictures stay on.
pub(crate) struct Gpu {
    pub(super) device: ID3D11Device,
    pub(super) context: ID3D11DeviceContext,
    /// Lets codecs use the adapter, once they have asked for it.
    manager: OnceLock<IMFDXGIDeviceManager>,
    /// Lets one thread at a time tell it something.
    lock: ID3D11Multithread,
    /// For its shaders, if they can make pictures smaller. That is found out once.
    pub(super) tools: OnceLock<Option<Tools>>,
    /// Which adapter it is, and who has made it.
    pub(super) luid: LUID,
    pub(super) vendor: u32,
    pub(super) name: Arc<str>,
}

// SAFETY: Any thread may use the device at any time. The context locks itself, which is asked for
// before anybody gets it, and so does the manager.
unsafe impl Send for Gpu {}
// SAFETY: See above.
unsafe impl Sync for Gpu {}

/// A picture on a graphics adapter: four bytes for every pixel, blue first.
#[derive(Clone)]
pub(crate) struct Texture {
    pub(crate) gpu: Arc<Gpu>,
    pub(super) inner: ID3D11Texture2D,
    /// Lets shaders look at it.
    pub(super) view: ID3D11ShaderResourceView,
    pub(crate) size: Size,
}

/// As long as somebody has this, no other thread tells the adapter anything.
pub(super) struct Alone<'a>(&'a ID3D11Multithread);

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        // SAFETY: A plain call. This is the thread that has entered.
        unsafe { self.0.Leave() }
    }
}

impl std::fmt::Debug for Texture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Texture")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Gpu {
    /// Gets an adapter ready.
    pub(super) fn open(adapter: &IDXGIAdapter1) -> Result<Arc<Self>, VideoError> {
        super::get_ready()?;
        let create = |flags| {
            let (mut device, mut context) = (None, None);
            // SAFETY: All pointers lead to variables that outlive the call.
            unsafe {
                D3D11CreateDevice(
                    adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    flags,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&raw mut device),
                    None,
                    Some(&raw mut context),
                )?;
            }
            Ok((device, context))
        };
        // The adapter that Windows has for computers without a real one knows
        // nothing about videos, but everything else.
        let everything = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        let made: windows::core::Result<(Option<ID3D11Device>, Option<ID3D11DeviceContext>)> =
            create(everything).or_else(|_| create(D3D11_CREATE_DEVICE_BGRA_SUPPORT));
        let (device, context) = made?;
        let missing = || VideoError::Unsupported("there is no device".to_owned());
        let (device, context) = device.zip(context).ok_or_else(missing)?;
        // SAFETY: Plain calls.
        unsafe {
            // Codecs use the device from threads of their own.
            let lock: ID3D11Multithread = context.cast()?;
            let _ = lock.SetMultithreadProtected(true);
            let description = adapter.GetDesc1()?;
            let name = description.Description.iter().copied();
            let name: Vec<u16> = name.take_while(|unit| *unit != 0).collect();
            Ok(Arc::new(Self {
                device,
                context,
                manager: OnceLock::new(),
                lock,
                tools: OnceLock::new(),
                luid: description.AdapterLuid,
                vendor: description.VendorId,
                name: String::from_utf16_lossy(&name).trim().into(),
            }))
        }
    }

    /// Keeps other threads out. Every single command does that anyway, but most need others before
    /// them that say where to draw, and with what.
    pub(super) fn alone(&self) -> Alone<'_> {
        // SAFETY: A plain call.
        unsafe { self.lock.Enter() };
        Alone(&self.lock)
    }

    /// Lends the adapter to codecs.
    pub(super) fn manager(&self) -> Result<&IMFDXGIDeviceManager, VideoError> {
        if let Some(manager) = self.manager.get() {
            return Ok(manager);
        }
        let (manager, token) = foundation::manager()?;
        // SAFETY: A plain call. The manager keeps the device alive.
        unsafe { manager.ResetDevice(&self.device, token)? };
        Ok(self.manager.get_or_init(|| manager))
    }

    /// All adapters, the one that the system uses first at the beginning.
    pub(super) fn all() -> Result<impl Iterator<Item = IDXGIAdapter1>, VideoError> {
        super::get_ready()?;
        // SAFETY: Plain calls without pointers. There is an error after the last one.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            Ok((0..).map_while(move |number| factory.EnumAdapters1(number).ok()))
        }
    }

    /// The adapter that the system uses first.
    pub(crate) fn usual() -> Result<Arc<Self>, VideoError> {
        let missing = || VideoError::Unsupported("there is no adapter".to_owned());
        Self::open(&Self::all()?.next().ok_or_else(missing)?)
    }

    /// Fills whatever a texture has beyond a picture with the edge of the picture,
    /// so that nothing shines through once it is encoded.
    pub(super) fn frame(&self, texture: &ID3D11Texture2D, picture: Size, room: Size) {
        // Two pixels always share a colour.
        let area = |left, top, right, bottom| D3D11_BOX {
            left,
            top,
            front: 0,
            right,
            bottom,
            back: 1,
        };
        let copy = |from: D3D11_BOX, x, y| {
            // SAFETY: Both areas are inside of the texture, and never overlap.
            unsafe {
                let from = Some(&raw const from);
                self.context
                    .CopySubresourceRegion(texture, 0, x, y, 0, texture, 0, from);
            }
        };
        let Size { width, height } = picture;
        for x in (width..room.width).step_by(2) {
            copy(area(width - 2, 0, width, height), x, 0);
        }
        for y in (height..room.height).step_by(2) {
            copy(area(0, height - 2, room.width, height), 0, y);
        }
    }

    /// Whether it can still be used, and is this one.
    pub(super) fn is_same(&self, adapter: &IDXGIAdapter1) -> bool {
        // SAFETY: Plain calls.
        unsafe {
            let is_working = self.device.GetDeviceRemovedReason().is_ok();
            let description = adapter.GetDesc1();
            is_working && description.is_ok_and(|other| other.AdapterLuid == self.luid)
        }
    }

    /// Whether the adapter can decode a format.
    pub(super) fn decodes(&self, format: Format) -> Result<bool, VideoError> {
        let wish = match format {
            Format::Av1 => D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0,
            Format::Hevc => D3D11_DECODER_PROFILE_HEVC_VLD_MAIN,
            Format::H264 => D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
        };
        let device: ID3D11VideoDevice = self.device.cast()?;
        // SAFETY: Plain calls.
        let mut known = (0..unsafe { device.GetVideoDecoderProfileCount() })
            .map_while(|number| unsafe { device.GetVideoDecoderProfile(number) }.ok());
        Ok(known.any(|profile| profile == wish))
    }

    /// Makes room for a picture. `binding` says what it will be used for.
    pub(super) fn texture(
        &self,
        size: Size,
        format: DXGI_FORMAT,
        binding: i32,
    ) -> Result<ID3D11Texture2D, VideoError> {
        self.texture_with(&D3D11_TEXTURE2D_DESC {
            Width: size.width,
            Height: size.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: binding as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        })
    }

    pub(super) fn texture_with(
        &self,
        description: &D3D11_TEXTURE2D_DESC,
    ) -> Result<ID3D11Texture2D, VideoError> {
        let mut texture = None;
        // SAFETY: Both pointers lead to variables that outlive the call.
        unsafe {
            self.device
                .CreateTexture2D(description, None, Some(&raw mut texture))?;
        }
        texture.ok_or_else(|| VideoError::Broken("there is no texture".to_owned()))
    }
}

impl Texture {
    /// Room for a picture.
    pub(crate) fn new(gpu: Arc<Gpu>, size: Size) -> Result<Self, VideoError> {
        let binding = D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0;
        let texture = gpu.texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, binding)?;
        let mut view = None;
        // SAFETY: The pointer leads to a variable that outlives the call.
        unsafe {
            gpu.device
                .CreateShaderResourceView(&texture, None, Some(&raw mut view))?;
        }
        Ok(Self {
            gpu,
            inner: texture,
            view: view.ok_or_else(missing)?,
            size,
        })
    }

    /// Takes over a picture from memory.
    pub(crate) fn upload(&self, pixels: &Pixels<'_>) {
        debug_assert_eq!(pixels.size, self.size);
        let area = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: self.size.width,
            bottom: self.size.height,
            back: 1,
        };
        // SAFETY: The rows in memory are as long as `stride` says, and there are
        // as many as the texture has, because the sizes are the same.
        unsafe {
            self.gpu.context.UpdateSubresource(
                &self.inner,
                0,
                Some(&raw const area),
                pixels.data.as_ptr().cast(),
                pixels.stride as u32,
                0,
            );
        }
    }
}

/// The only kind of texture that the processor can read. Everything that has to
/// go to memory is put here first.
pub(super) struct Desk {
    gpu: Arc<Gpu>,
    texture: ID3D11Texture2D,
    /// Rows of pixels.
    pub(super) rows: usize,
    /// Rows in memory: there are more when the colours come after the brightness.
    all_rows: usize,
}

impl Desk {
    /// Room for a texture like this one.
    pub(super) fn new(gpu: &Arc<Gpu>, like: &ID3D11Texture2D) -> Result<Self, VideoError> {
        let mut description = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: The pointer leads to a variable that outlives the call.
        unsafe { like.GetDesc(&raw mut description) };
        let texture = gpu.texture_with(&D3D11_TEXTURE2D_DESC {
            ArraySize: 1,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..description
        })?;
        let rows = description.Height as usize;
        let has_colours_apart = description.Format == DXGI_FORMAT_NV12;
        Ok(Self {
            gpu: Arc::clone(gpu),
            texture,
            rows,
            all_rows: if has_colours_apart {
                rows + rows / 2
            } else {
                rows
            },
        })
    }

    /// Lets `read` have a look at a texture: all its bytes, and how many there are
    /// from one row to the next. Textures of decoders contain several pictures, so
    /// `index` says which one.
    pub(super) fn read<T>(
        &self,
        texture: &ID3D11Texture2D,
        index: u32,
        read: impl FnOnce(&[u8], usize) -> T,
    ) -> Result<T, VideoError> {
        let context = &self.gpu.context;
        let mut place = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: The memory is only read until it is given back, and only as much
        // of it as the texture has.
        unsafe {
            context.CopySubresourceRegion(&self.texture, 0, 0, 0, 0, texture, index, None);
            context.Map(&self.texture, 0, D3D11_MAP_READ, 0, Some(&raw mut place))?;
            let stride = place.RowPitch as usize;
            let data = std::slice::from_raw_parts(place.pData.cast(), stride * self.all_rows);
            let result = read(data, stride);
            context.Unmap(&self.texture, 0);
            Ok(result)
        }
    }
}
