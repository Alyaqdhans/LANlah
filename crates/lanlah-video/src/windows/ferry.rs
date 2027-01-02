//! Gets pictures ready on one graphics card, so that another one can encode them.
//!
//! The way leads through memory. Whichever card has the picture makes it smaller and changes its
//! colours first. Then there is less than half as much to carry, and the other one, which may be
//! busy with a game, has nothing to do with that.

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D11::{D3D11_BIND_RENDER_TARGET, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;

use super::gpu::{Desk, Gpu, Texture};
use super::quay::Quay;
use super::scaler::{Scaler, Target};
use crate::codec::VideoError;
use crate::picture::Size;

/// Carries pictures of one size from one card.
pub(super) struct Ferry {
    gpu: Arc<Gpu>,
    from: Size,
    way: Way,
}

enum Way {
    Quay(Quay),
    /// Cards whose shaders cannot write to memory do it like this.
    Texture {
        scaler: Scaler,
        texture: ID3D11Texture2D,
        target: Target,
        desk: Desk,
    },
}

impl Ferry {
    /// Gets ready for pictures like this one, which have this size afterwards. If there is more room
    /// than that, their edges fill it.
    pub(super) fn new(like: &Texture, to: Size, room: Size) -> Result<Self, VideoError> {
        let (gpu, from) = (Arc::clone(&like.gpu), like.size);
        let way = match Quay::new(&gpu, from, to, room) {
            Ok(quay) => Way::Quay(quay),
            Err(error) => {
                tracing::debug!(%error, adapter = %gpu.name, "no shader writes to memory");
                let binding = D3D11_BIND_RENDER_TARGET.0;
                let texture = gpu.texture(room, DXGI_FORMAT_NV12, binding)?;
                let scaler = Scaler::new(&gpu, from, to, room, DXGI_FORMAT_NV12)?;
                Way::Texture {
                    target: scaler.target(&texture)?,
                    desk: Desk::new(&gpu, &texture)?,
                    scaler,
                    texture,
                }
            }
        };
        Ok(Self { gpu, from, way })
    }

    /// Whether it can take this one.
    pub(super) fn fits(&self, picture: &Texture) -> bool {
        Arc::ptr_eq(&self.gpu, &picture.gpu) && self.from == picture.size
    }

    /// Brings a picture to memory. There, `land` gets the rows of its brightness, and then those of
    /// its colours, each so many bytes after the last one.
    pub(super) fn carry<T>(
        &self,
        picture: &Texture,
        land: impl FnOnce(&[u8], usize) -> T,
    ) -> Result<T, VideoError> {
        match &self.way {
            Way::Quay(quay) => quay.carry(picture, land),
            Way::Texture {
                scaler,
                texture,
                target,
                desk,
            } => {
                scaler.run(picture, target)?;
                desk.read(texture, 0, land)
            }
        }
    }
}
