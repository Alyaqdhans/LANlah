//! Brings pictures from one graphics card to another one, ready to be encoded there.
//!
//! The way leads through memory. Whichever card has the picture makes it smaller and changes its
//! colours first. Then there is less than half as much to carry, and the other one, which may be
//! busy with a game, has nothing to do with that.

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, ID3D11Texture2D, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;

use super::gpu::{Desk, Gpu, Texture};
use super::scaler::Scaler;
use crate::codec::VideoError;
use crate::picture::Size;

/// Carries pictures of one size from one card.
pub(super) struct Ferry {
    gpu: Arc<Gpu>,
    from: Size,
    to: Size,
    scaler: Scaler,
    texture: ID3D11Texture2D,
    view: ID3D11VideoProcessorOutputView,
    desk: Desk,
}

impl Ferry {
    /// Gets ready for pictures like this one, which have this size afterwards.
    pub(super) fn new(like: &Texture, to: Size) -> Result<Self, VideoError> {
        let (gpu, room) = (Arc::clone(&like.gpu), to.in_blocks());
        let texture = gpu.texture(room, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET.0)?;
        let scaler = Scaler::new(&gpu, like.size, to, room, DXGI_FORMAT_NV12)?;
        Ok(Self {
            from: like.size,
            to,
            view: scaler.target(&texture)?,
            desk: Desk::new(&gpu, &texture)?,
            gpu,
            scaler,
            texture,
        })
    }

    /// Whether it can take this one.
    pub(super) fn fits(&self, picture: &Texture) -> bool {
        Arc::ptr_eq(&self.gpu, &picture.gpu) && self.from == picture.size
    }

    /// Brings a picture to a texture of another card that has room for it in whole blocks.
    pub(super) fn carry(
        &self,
        picture: &Texture,
        other: &Gpu,
        target: &ID3D11Texture2D,
    ) -> Result<(), VideoError> {
        self.scaler.run(picture, &self.view)?;
        self.gpu.frame(&self.texture, self.to, self.to.in_blocks());
        self.desk.read(&self.texture, 0, |data, stride| {
            // SAFETY: Both textures have the same size and format, and this is all of the memory
            // that one of them has. The colours follow the brightness in both.
            unsafe {
                other.context.UpdateSubresource(
                    target,
                    0,
                    None,
                    data.as_ptr().cast(),
                    stride as u32,
                    0,
                );
            }
        })
    }
}
