//! Brings pictures from a graphics adapter to memory, in the size they are wanted.

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, ID3D11Texture2D, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use super::gpu::{Desk, Gpu, Texture};
use super::scaler::Scaler;
use crate::codec::VideoError;
use crate::picture::{Pixels, Size};

/// Works for one pair of sizes.
pub(crate) struct Press {
    gpu: Arc<Gpu>,
    from: Size,
    to: Size,
    /// The adapter makes pictures smaller in no time.
    small: Option<Small>,
    desk: Desk,
}

struct Small {
    scaler: Scaler,
    texture: ID3D11Texture2D,
    view: ID3D11VideoProcessorOutputView,
}

impl Press {
    pub(crate) fn new(like: &Texture, to: Size) -> Result<Self, VideoError> {
        let (gpu, from) = (Arc::clone(&like.gpu), like.size);
        let small = || -> Result<Small, VideoError> {
            let format = DXGI_FORMAT_B8G8R8A8_UNORM;
            let texture = gpu.texture(to, format, D3D11_BIND_RENDER_TARGET.0)?;
            let scaler = Scaler::new(&gpu, from, to, to, format)?;
            Ok(Small {
                view: scaler.target(&texture)?,
                scaler,
                texture,
            })
        };
        // An adapter that cannot do it hands over the picture as it is.
        let small = if from == to { None } else { small().ok() };
        let model = small.as_ref().map_or(&like.inner, |small| &small.texture);
        Ok(Self {
            desk: Desk::new(&gpu, model)?,
            gpu,
            from,
            to,
            small,
        })
    }

    /// Whether it can be used for this picture and this size.
    pub(crate) fn fits(&self, picture: &Texture, to: Size) -> bool {
        Arc::ptr_eq(&self.gpu, &picture.gpu) && (self.from, self.to) == (picture.size, to)
    }

    /// Lets `read` have a look at the picture. It has the right size unless the
    /// adapter cannot change sizes.
    pub(crate) fn run<T>(
        &self,
        picture: &Texture,
        read: impl FnOnce(&Pixels<'_>) -> T,
    ) -> Result<T, VideoError> {
        let texture = match &self.small {
            Some(small) => {
                small.scaler.run(picture, &small.view)?;
                &small.texture
            }
            None => &picture.inner,
        };
        let size = if self.small.is_some() {
            self.to
        } else {
            self.from
        };
        self.desk.read(texture, 0, |data, stride| {
            read(&Pixels { size, stride, data })
        })
    }
}
