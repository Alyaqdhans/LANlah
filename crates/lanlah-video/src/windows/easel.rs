//! Paints on textures with Direct2D.

use std::sync::Arc;

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED,
    D2D1_COMPOSITE_MODE, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1CreateDevice, ID2D1Bitmap1, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use super::gpu::Gpu;
use crate::codec::VideoError;
use crate::picture::Size;

/// Paints on textures of one adapter.
pub(super) struct Easel {
    gpu: Arc<Gpu>,
    context: ID2D1DeviceContext,
}

/// Something to paint, or to paint on.
pub(super) struct Sheet(ID2D1Bitmap1);

fn properties(opacity: D2D1_ALPHA_MODE, options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: opacity,
        },
        // One unit is one pixel.
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: options,
        ..D2D1_BITMAP_PROPERTIES1::default()
    }
}

impl Easel {
    pub(super) fn new(gpu: &Arc<Gpu>) -> Result<Self, VideoError> {
        // SAFETY: Plain calls.
        let context = unsafe {
            D2D1CreateDevice(&gpu.device.cast::<IDXGIDevice>()?, None)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?
        };
        Ok(Self {
            gpu: Arc::clone(gpu),
            context,
        })
    }

    /// A picture from memory, multiplied by its opacity already.
    pub(super) fn sheet(&self, size: Size, data: &[u8]) -> Result<Sheet, VideoError> {
        let stride = size.width * 4;
        assert_eq!(data.len(), (stride * size.height) as usize);
        let properties = properties(D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BITMAP_OPTIONS_NONE);
        let size = D2D_SIZE_U {
            width: size.width,
            height: size.height,
        };
        // SAFETY: There is as much data as the size asks for, and it is copied.
        let bitmap = unsafe {
            let data = Some(data.as_ptr().cast());
            self.context
                .CreateBitmap(size, data, stride, &raw const properties)?
        };
        Ok(Sheet(bitmap))
    }

    fn wrap(
        &self,
        texture: &ID3D11Texture2D,
        options: D2D1_BITMAP_OPTIONS,
    ) -> Result<Sheet, VideoError> {
        let properties = properties(D2D1_ALPHA_MODE_IGNORE, options);
        // SAFETY: The properties outlive the call, and the sheet keeps the
        // texture alive.
        let bitmap = unsafe {
            let surface: IDXGISurface = texture.cast()?;
            self.context
                .CreateBitmapFromDxgiSurface(&surface, Some(&raw const properties))?
        };
        Ok(Sheet(bitmap))
    }

    /// A texture to paint on.
    pub(super) fn canvas(&self, texture: &ID3D11Texture2D) -> Result<Sheet, VideoError> {
        let options = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        self.wrap(texture, options)
    }

    /// A texture to paint with.
    pub(super) fn source(&self, texture: &ID3D11Texture2D) -> Result<Sheet, VideoError> {
        self.wrap(texture, D2D1_BITMAP_OPTIONS_NONE)
    }

    /// Paints all `sheets` on a canvas, each in its own way.
    pub(super) fn paint(
        &self,
        canvas: &Sheet,
        place: &Matrix3x2,
        sheets: &[(&Sheet, D2D1_COMPOSITE_MODE)],
    ) -> Result<(), VideoError> {
        let _alone = self.gpu.alone();
        let context = &self.context;
        // SAFETY: Everything outlives the calls.
        unsafe {
            context.SetTarget(&canvas.0);
            context.BeginDraw();
            context.SetTransform(place);
            for (sheet, mode) in sheets {
                let quality = D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
                context.DrawImage(&sheet.0, None, None, quality, *mode);
            }
            let result = context.EndDraw(None, None);
            context.SetTarget(None);
            Ok(result?)
        }
    }
}
