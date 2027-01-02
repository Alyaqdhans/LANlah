//! Makes pictures smaller and changes their colours with the video processor of the adapter.
//!
//! That is always a step of its own, see [`super::scaler`]. So it only helps out where shaders
//! cannot do it.

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D, ID3D11Texture2D, ID3D11VideoContext1, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_RATIONAL,
};
use windows::core::Interface;

use super::gpu::{Gpu, Texture};
use crate::codec::VideoError;
use crate::picture::Size;

/// Does it for one pair of sizes.
pub(super) struct Processor {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    list: ID3D11VideoProcessorEnumerator,
    inner: ID3D11VideoProcessor,
}

impl Processor {
    /// Gets ready for pictures that have to be in this `format` afterwards. They
    /// are put into the first corner of textures that may be larger.
    pub(super) fn new(
        gpu: &Gpu,
        from: Size,
        to: Size,
        room: Size,
        format: DXGI_FORMAT,
    ) -> Result<Self, VideoError> {
        let rate = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        let description = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.width,
            InputHeight: from.height,
            OutputFrameRate: rate,
            OutputWidth: room.width,
            OutputHeight: room.height,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        // SAFETY: The description outlives the call, and everything else is made
        // for the same device.
        unsafe {
            let device: ID3D11VideoDevice = gpu.device.cast()?;
            let context: ID3D11VideoContext1 = gpu.context.cast()?;
            let list = device.CreateVideoProcessorEnumerator(&raw const description)?;
            let processor = device.CreateVideoProcessor(&list, 0)?;
            let screen = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
            let result = if format == DXGI_FORMAT_NV12 {
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
            } else {
                screen
            };
            context.VideoProcessorSetStreamColorSpace1(&processor, 0, screen);
            context.VideoProcessorSetOutputColorSpace1(&processor, result);
            let place = RECT {
                left: 0,
                top: 0,
                right: to.width as i32,
                bottom: to.height as i32,
            };
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&raw const place));
            // Drivers like to improve videos, which ruins text.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            Ok(Self {
                device,
                context,
                list,
                inner: processor,
            })
        }
    }

    /// Gets a texture ready to receive pictures.
    pub(super) fn target(
        &self,
        texture: &ID3D11Texture2D,
    ) -> Result<ID3D11VideoProcessorOutputView, VideoError> {
        let description = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut view = None;
        // SAFETY: Both pointers lead to variables that outlive the call.
        unsafe {
            self.device.CreateVideoProcessorOutputView(
                texture,
                &self.list,
                &raw const description,
                Some(&raw mut view),
            )?;
        }
        view.ok_or_else(|| VideoError::Broken("there is no view".to_owned()))
    }

    pub(super) fn run(
        &self,
        from: &Texture,
        to: &ID3D11VideoProcessorOutputView,
    ) -> Result<(), VideoError> {
        let description = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: 0,
                },
            },
        };
        let mut view = None;
        // SAFETY: All pointers lead to variables that outlive the calls. The view
        // is released exactly once, below.
        unsafe {
            self.device.CreateVideoProcessorInputView(
                &from.inner,
                &self.list,
                &raw const description,
                Some(&raw mut view),
            )?;
            let mut stream = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(view),
                ..D3D11_VIDEO_PROCESSOR_STREAM::default()
            }];
            let result = self.context.VideoProcessorBlt(&self.inner, to, 0, &stream);
            ManuallyDrop::drop(&mut stream[0].pInputSurface);
            result?;
        }
        Ok(())
    }
}
