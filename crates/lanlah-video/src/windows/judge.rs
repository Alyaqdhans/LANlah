//! Finds out whether anything has changed.
//!
//! Windows 10 hands over pictures of a window with every refresh of the screen,
//! even when nothing happens in it. The graphics adapter compares two of them in
//! a fraction of a millisecond, and nothing has to be copied for that.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_QUERY_DESC, D3D11_QUERY_OCCLUSION, D3D11_VIEWPORT,
    ID3D11PixelShader, ID3D11Query, ID3D11RenderTargetView, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8_UNORM;
use windows::core::{PCSTR, s};

use super::gpu::Gpu;
use crate::codec::VideoError;
use crate::picture::Size;

const SOURCE: &str = include_str!("judge.hlsl");
/// How long the graphics adapter may think. After that, something has changed.
const PATIENCE: Duration = Duration::from_millis(20);
/// Stands for an answer that is not there yet.
const PENDING: u64 = u64::MAX;

/// Compares pictures of one size.
pub(super) struct Judge {
    gpu: Arc<Gpu>,
    pub(super) size: Size,
    cover: ID3D11VertexShader,
    compare: ID3D11PixelShader,
    query: ID3D11Query,
    /// Where the differences are drawn, because they have to be drawn somewhere.
    paper: ID3D11RenderTargetView,
}

/// Turns the function with this name into something for the graphics adapter.
fn compile(name: PCSTR, kind: PCSTR) -> Result<Vec<u8>, VideoError> {
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: All pointers lead to values that outlive the calls, and what comes
    // back says how long it is.
    unsafe {
        D3DCompile(
            SOURCE.as_ptr().cast(),
            SOURCE.len(),
            s!("judge.hlsl"),
            None,
            None,
            name,
            kind,
            0,
            0,
            &raw mut code,
            None,
        )?;
        let code = code.ok_or_else(missing)?;
        let start = code.GetBufferPointer().cast::<u8>();
        Ok(std::slice::from_raw_parts(start, code.GetBufferSize()).to_vec())
    }
}

fn missing() -> VideoError {
    VideoError::Broken("the graphics adapter has given nothing".to_owned())
}

impl Judge {
    pub(super) fn new(gpu: &Arc<Gpu>, size: Size) -> Result<Self, VideoError> {
        let (mut cover, mut compare, mut query, mut paper) = (None, None, None, None);
        let count = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_OCCLUSION,
            MiscFlags: 0,
        };
        let binding = D3D11_BIND_RENDER_TARGET.0;
        let texture = gpu.texture(size, DXGI_FORMAT_R8_UNORM, binding)?;
        let device = &gpu.device;
        // SAFETY: All pointers lead to variables that outlive the calls.
        unsafe {
            let code = compile(s!("cover"), s!("vs_4_0"))?;
            device.CreateVertexShader(&code, None, Some(&raw mut cover))?;
            let code = compile(s!("compare"), s!("ps_4_0"))?;
            device.CreatePixelShader(&code, None, Some(&raw mut compare))?;
            device.CreateQuery(&raw const count, Some(&raw mut query))?;
            device.CreateRenderTargetView(&texture, None, Some(&raw mut paper))?;
        }
        Ok(Self {
            gpu: Arc::clone(gpu),
            size,
            cover: cover.ok_or_else(missing)?,
            compare: compare.ok_or_else(missing)?,
            query: query.ok_or_else(missing)?,
            paper: paper.ok_or_else(missing)?,
        })
    }

    /// Lets the judge look at a texture.
    pub(super) fn view(
        &self,
        texture: &ID3D11Texture2D,
    ) -> Result<ID3D11ShaderResourceView, VideoError> {
        let mut view = None;
        // SAFETY: The pointer leads to a variable that outlives the call.
        unsafe {
            self.gpu
                .device
                .CreateShaderResourceView(texture, None, Some(&raw mut view))?;
        }
        view.ok_or_else(missing)
    }

    /// Counts the pixels that differ.
    pub(super) fn count(
        &self,
        before: &ID3D11ShaderResourceView,
        now: &ID3D11ShaderResourceView,
    ) -> Result<u64, VideoError> {
        let context = &self.gpu.context;
        let everything = D3D11_VIEWPORT {
            Width: self.size.width as f32,
            Height: self.size.height as f32,
            MaxDepth: 1.0,
            ..D3D11_VIEWPORT::default()
        };
        let mut count = PENDING;
        // SAFETY: Everything belongs to the same device. The answer is as long as
        // this kind of question asks for.
        unsafe {
            context.ClearState();
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.cover, None);
            context.PSSetShader(&self.compare, None);
            context.PSSetShaderResources(0, Some(&[Some(before.clone()), Some(now.clone())]));
            context.RSSetViewports(Some(&[everything]));
            context.OMSetRenderTargets(Some(&[Some(self.paper.clone())]), None);
            context.Begin(&self.query);
            context.Draw(3, 0);
            context.End(&self.query);
            context.ClearState();
            let start = Instant::now();
            while count == PENDING && start.elapsed() < PATIENCE {
                let answer = Some((&raw mut count).cast());
                context.GetData(&self.query, answer, size_of::<u64>() as u32, 0)?;
                if count == PENDING {
                    thread::sleep(Duration::from_micros(200));
                }
            }
        }
        Ok(count)
    }
}
