//! Brings pictures from a graphics adapter to memory, ready to be encoded by another one.
//!
//! A shader writes them into a buffer, which the processor can fetch. Most small adapters need far
//! longer to fetch the same picture from a texture: an Intel UHD needs 5.5 ms for 1080 lines, and
//! 0.4 ms like this.

use std::slice;
use std::sync::Arc;

use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_UNORDERED_ACCESS, D3D11_BUFFER_DESC, D3D11_BUFFER_UAV, D3D11_BUFFER_UAV_FLAG_RAW,
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS, D3D11_UAV_DIMENSION_BUFFER,
    D3D11_UNORDERED_ACCESS_VIEW_DESC, D3D11_UNORDERED_ACCESS_VIEW_DESC_0, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, ID3D11Buffer, ID3D11ComputeShader, ID3D11UnorderedAccessView,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_TYPELESS;

use super::gpu::{Gpu, Texture};
use super::scaler::{Tools, sizes};
use super::shader::{compile, missing};
use crate::codec::VideoError;
use crate::picture::Size;

const SOURCE: &str = concat!(include_str!("scaler.hlsl"), include_str!("quay.hlsl"));

/// Brings pictures of one size to memory, in another one.
pub(super) struct Quay {
    gpu: Arc<Gpu>,
    shader: ID3D11ComputeShader,
    sizes: ID3D11Buffer,
    /// Where the shader writes to, and where the processor reads from.
    buffer: ID3D11Buffer,
    view: ID3D11UnorderedAccessView,
    desk: ID3D11Buffer,
    /// Bytes from one row to the next, and rows of brightness.
    stride: u32,
    rows: u32,
}

impl Quay {
    /// Gets ready for pictures of a size that have another one afterwards. If there is more room
    /// than that, their edges fill it.
    pub(super) fn new(
        gpu: &Arc<Gpu>,
        from: Size,
        to: Size,
        room: Size,
    ) -> Result<Self, VideoError> {
        // Shaders can only write four bytes at once.
        let (stride, rows) = (room.width.next_multiple_of(4), room.height);
        let bytes = stride * rows / 2 * 3;
        let device = &gpu.device;
        let make = |description: D3D11_BUFFER_DESC| {
            let mut buffer = None;
            // SAFETY: Both pointers lead to variables that outlive the call.
            unsafe {
                device.CreateBuffer(&raw const description, None, Some(&raw mut buffer))?;
            }
            buffer.ok_or_else(missing)
        };
        let buffer = make(D3D11_BUFFER_DESC {
            ByteWidth: bytes,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0 as u32,
            ..D3D11_BUFFER_DESC::default()
        })?;
        let desk = make(D3D11_BUFFER_DESC {
            ByteWidth: bytes,
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..D3D11_BUFFER_DESC::default()
        })?;
        let everything = D3D11_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
            Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D11_BUFFER_UAV {
                    FirstElement: 0,
                    NumElements: bytes / 4,
                    Flags: D3D11_BUFFER_UAV_FLAG_RAW.0 as u32,
                },
            },
        };
        let code = compile((SOURCE, c"write"), c"cs_5_0")?;
        let (mut view, mut shader) = (None, None);
        // SAFETY: All pointers lead to variables that outlive the calls.
        unsafe {
            device.CreateUnorderedAccessView(
                &buffer,
                Some(&raw const everything),
                Some(&raw mut view),
            )?;
            device.CreateComputeShader(&code, None, Some(&raw mut shader))?;
        }
        Ok(Self {
            gpu: Arc::clone(gpu),
            shader: shader.ok_or_else(missing)?,
            sizes: sizes(device, from, to, (stride, rows))?,
            buffer,
            view: view.ok_or_else(missing)?,
            desk,
            stride,
            rows,
        })
    }

    /// Lets `land` have the rows of the brightness of a picture, and then those of its colours, each
    /// so many bytes after the last one.
    pub(super) fn carry<T>(
        &self,
        picture: &Texture,
        land: impl FnOnce(&[u8], usize) -> T,
    ) -> Result<T, VideoError> {
        let context = &self.gpu.context;
        let tools = Tools::of(&self.gpu).ok_or_else(missing)?;
        {
            let _alone = self.gpu.alone();
            let view = Some(self.view.clone());
            // SAFETY: Everything belongs to the same device, which keeps what it still needs.
            unsafe {
                context.ClearState();
                context.CSSetShader(&self.shader, None);
                context.CSSetConstantBuffers(0, Some(&[Some(self.sizes.clone())]));
                context.CSSetSamplers(0, Some(&[Some(tools.between.clone())]));
                context.CSSetShaderResources(0, Some(&[Some(picture.view.clone())]));
                context.CSSetUnorderedAccessViews(0, 1, Some(&raw const view), None);
                // Eight by eight blocks of four by two pixels.
                context.Dispatch(self.stride.div_ceil(32), self.rows.div_ceil(16), 1);
                context.ClearState();
                context.CopyResource(&self.desk, &self.buffer);
            }
        }
        let mut place = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: The memory is only read until it is given back, and only as much of it as there
        // is.
        unsafe {
            context.Map(&self.desk, 0, D3D11_MAP_READ, 0, Some(&raw mut place))?;
            let stride = self.stride as usize;
            let bytes = stride * self.rows as usize / 2 * 3;
            let data = slice::from_raw_parts(place.pData.cast(), bytes);
            let result = land(data, stride);
            context.Unmap(&self.desk, 0);
            Ok(result)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::scaler::tests::{PICTURE, SIZES, distance, pictures};
    use super::*;

    #[test]
    fn a_picture_arrives_as_it_should_be() {
        let (pictures, data) = pictures();
        for (source, sizes) in pictures
            .iter()
            .flat_map(|source| SIZES.map(|sizes| (source, sizes)))
        {
            let name = format!("{}, {sizes:?}", source.gpu.name);
            let quay = Quay::new(&source.gpu, PICTURE, sizes.0, sizes.1);
            let quay = match quay {
                Ok(quay) => quay,
                Err(error) => {
                    println!("{name}: {error}");
                    continue;
                }
            };
            let look = |result: &[u8], stride| distance(&data, sizes, (result, stride));
            let found = quay.carry(source, look).unwrap();
            let is_exact = found.iter().all(|distance| *distance < 1.5);
            assert!(is_exact, "{name}: {found:?}");
        }
    }
}
