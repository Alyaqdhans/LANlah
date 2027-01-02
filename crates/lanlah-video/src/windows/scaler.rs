//! Makes pictures smaller and changes their colours on the graphics adapter.
//!
//! A shader does both, and the adapter gets that together with whatever was asked of it just
//! before. So while a game keeps it busy, a picture waits for the game only once. The video
//! processor that most adapters have as well is always a step of its own. Then only half of the
//! pictures get through, and it only helps out where a shader cannot write them.

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BUFFER_DESC,
    D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT, D3D11_RENDER_TARGET_VIEW_DESC,
    D3D11_RTV_DIMENSION_TEXTURE2D, D3D11_SAMPLER_DESC, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device,
    ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11Texture2D,
    ID3D11VertexShader, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM,
};

use super::gpu::{Gpu, Texture};
use super::processor::Processor;
use super::shader::{compile, missing};
use crate::codec::VideoError;
use crate::picture::Size;

const SOURCE: &str = include_str!("scaler.hlsl");

/// What an adapter needs for it, whatever the sizes are.
pub(super) struct Tools {
    cover: ID3D11VertexShader,
    brightness: ID3D11PixelShader,
    colours: ID3D11PixelShader,
    whole: ID3D11PixelShader,
    pub(super) between: ID3D11SamplerState,
}

impl Tools {
    fn new(device: &ID3D11Device) -> Result<Self, VideoError> {
        let (mut cover, mut between) = (None, None);
        let pixels = |name| -> Result<ID3D11PixelShader, VideoError> {
            let (code, mut shader) = (compile((SOURCE, name), c"ps_4_0")?, None);
            // SAFETY: Both outlive the call.
            unsafe { device.CreatePixelShader(&code, None, Some(&raw mut shader))? };
            shader.ok_or_else(missing)
        };
        let code = compile((SOURCE, c"cover"), c"vs_4_0")?;
        let look = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxLOD: f32::MAX,
            ..D3D11_SAMPLER_DESC::default()
        };
        // SAFETY: All pointers lead to variables that outlive the calls.
        unsafe {
            device.CreateVertexShader(&code, None, Some(&raw mut cover))?;
            device.CreateSamplerState(&raw const look, Some(&raw mut between))?;
        }
        Ok(Self {
            cover: cover.ok_or_else(missing)?,
            brightness: pixels(c"brightness")?,
            colours: pixels(c"colours")?,
            whole: pixels(c"whole")?,
            between: between.ok_or_else(missing)?,
        })
    }

    /// Those of an adapter, if its shaders can write pictures for encoders.
    pub(super) fn of(gpu: &Gpu) -> Option<&Self> {
        let get_ready = || {
            let small = Size::new(16, 16);
            let binding = D3D11_BIND_RENDER_TARGET.0;
            let texture = gpu.texture(small, DXGI_FORMAT_NV12, binding)?;
            planes(&gpu.device, &texture, DXGI_FORMAT_NV12)?;
            Self::new(&gpu.device)
        };
        let tools = gpu.tools.get_or_init(|| {
            let tools = get_ready();
            if let Err(error) = &tools {
                let adapter = &gpu.name;
                tracing::info!(%adapter, %error, "shaders cannot make pictures smaller");
            }
            tools.ok()
        });
        tools.as_ref()
    }
}

/// Views of everything that a texture of this format consists of.
fn planes(
    device: &ID3D11Device,
    texture: &ID3D11Texture2D,
    format: DXGI_FORMAT,
) -> Result<Vec<ID3D11RenderTargetView>, VideoError> {
    let view = |format| {
        let description = D3D11_RENDER_TARGET_VIEW_DESC {
            Format: format,
            ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
            ..D3D11_RENDER_TARGET_VIEW_DESC::default()
        };
        let mut view = None;
        // SAFETY: Both pointers lead to variables that outlive the call.
        unsafe {
            device.CreateRenderTargetView(
                texture,
                Some(&raw const description),
                Some(&raw mut view),
            )?;
        }
        view.ok_or_else(missing)
    };
    if format == DXGI_FORMAT_NV12 {
        Ok(vec![
            view(DXGI_FORMAT_R8_UNORM)?,
            view(DXGI_FORMAT_R8G8_UNORM)?,
        ])
    } else {
        Ok(vec![view(format)?])
    }
}

/// Makes pictures smaller and changes their colours, for one pair of sizes.
pub(super) struct Scaler {
    gpu: Arc<Gpu>,
    pub(super) from: Size,
    to: Size,
    room: Size,
    format: DXGI_FORMAT,
    way: Way,
}

enum Way {
    /// With the sizes for the shaders.
    Shader(ID3D11Buffer),
    Processor(Processor),
}

/// A texture that can receive pictures.
pub(super) enum Target {
    /// Its brightness and its colours, or both at once.
    Shader(Vec<ID3D11RenderTargetView>),
    Processor(ID3D11Texture2D, ID3D11VideoProcessorOutputView),
}

impl Scaler {
    /// Gets ready for pictures that have to be in this `format` afterwards. They
    /// are put into the first corner of textures that may be larger. What is left of those looks
    /// like the edges of the picture.
    pub(super) fn new(
        gpu: &Arc<Gpu>,
        from: Size,
        to: Size,
        room: Size,
        format: DXGI_FORMAT,
    ) -> Result<Self, VideoError> {
        let way = if Tools::of(gpu).is_some() {
            Way::Shader(sizes(&gpu.device, from, to, (0, 0))?)
        } else {
            Way::Processor(Processor::new(gpu, from, to, room, format)?)
        };
        Ok(Self {
            gpu: Arc::clone(gpu),
            from,
            to,
            room,
            format,
            way,
        })
    }

    /// Gets a texture ready to receive pictures.
    pub(super) fn target(&self, texture: &ID3D11Texture2D) -> Result<Target, VideoError> {
        match &self.way {
            Way::Shader(_) => planes(&self.gpu.device, texture, self.format).map(Target::Shader),
            Way::Processor(processor) => {
                let view = processor.target(texture)?;
                Ok(Target::Processor(texture.clone(), view))
            }
        }
    }

    pub(super) fn run(&self, from: &Texture, to: &Target) -> Result<(), VideoError> {
        match (&self.way, to, Tools::of(&self.gpu)) {
            (Way::Shader(sizes), Target::Shader(planes), Some(tools)) => {
                self.paint(from, planes, sizes, tools);
                Ok(())
            }
            (Way::Processor(processor), Target::Processor(texture, view), _) => {
                processor.run(from, view)?;
                self.gpu.frame(texture, self.to, self.room);
                Ok(())
            }
            _ => Err(VideoError::Broken("this is for another way".to_owned())),
        }
    }

    fn paint(
        &self,
        from: &Texture,
        planes: &[ID3D11RenderTargetView],
        sizes: &ID3D11Buffer,
        tools: &Tools,
    ) {
        let half = Size::new(self.room.width / 2, self.room.height / 2);
        let shaders = if self.format == DXGI_FORMAT_NV12 {
            &[(&tools.brightness, self.room), (&tools.colours, half)][..]
        } else {
            &[(&tools.whole, self.room)][..]
        };
        let _alone = self.gpu.alone();
        let context = &self.gpu.context;
        // SAFETY: Everything belongs to the same device, which keeps what it still needs.
        unsafe {
            context.ClearState();
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&tools.cover, None);
            context.PSSetConstantBuffers(0, Some(&[Some(sizes.clone())]));
            context.PSSetSamplers(0, Some(&[Some(tools.between.clone())]));
            context.PSSetShaderResources(0, Some(&[Some(from.view.clone())]));
            for (plane, (shader, size)) in planes.iter().zip(shaders) {
                let everything = D3D11_VIEWPORT {
                    Width: size.width as f32,
                    Height: size.height as f32,
                    MaxDepth: 1.0,
                    ..D3D11_VIEWPORT::default()
                };
                context.OMSetRenderTargets(Some(&[Some(plane.clone())]), None);
                context.RSSetViewports(Some(&[everything]));
                context.PSSetShader(*shader, None);
                context.Draw(3, 0);
            }
            context.ClearState();
        }
    }
}

/// What the shaders have to know, as in `scaler.hlsl`. In memory, there are so many bytes from one
/// row to the next, and so many rows.
pub(super) fn sizes(
    device: &ID3D11Device,
    from: Size,
    to: Size,
    (stride, rows): (u32, u32),
) -> Result<ID3D11Buffer, VideoError> {
    let [wide, high] = [from.width, from.height].map(|side| side as f32);
    let [across, down] = [to.width, to.height].map(|side| side.max(1) as f32);
    let values = [
        wide,
        high,
        wide / across,
        high / down,
        across - 1.0,
        down - 1.0,
        stride as f32,
        rows as f32,
    ];
    let description = D3D11_BUFFER_DESC {
        ByteWidth: size_of_val(&values) as u32,
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        ..D3D11_BUFFER_DESC::default()
    };
    let content = D3D11_SUBRESOURCE_DATA {
        pSysMem: values.as_ptr().cast(),
        ..D3D11_SUBRESOURCE_DATA::default()
    };
    let mut buffer = None;
    // SAFETY: All pointers lead to values that outlive the call, and there are as many bytes as the
    // description says.
    unsafe {
        device.CreateBuffer(
            &raw const description,
            Some(&raw const content),
            Some(&raw mut buffer),
        )?;
    }
    buffer.ok_or_else(missing)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::gpu::Desk;
    use super::*;
    use crate::picture::Pixels;

    pub(in super::super) const PICTURE: Size = Size::new(192, 108);
    /// Sizes that it can become, and how much room there is for them.
    pub(in super::super) const SIZES: [(Size, Size); 6] = [
        (PICTURE, PICTURE),
        (PICTURE, Size::new(192, 112)),
        (Size::new(128, 72), Size::new(128, 72)),
        (Size::new(110, 62), Size::new(112, 64)),
        (Size::new(110, 62), Size::new(110, 62)),
        (Size::new(32, 18), Size::new(32, 18)),
    ];

    /// The same picture on every adapter: every pixel is different, and in half of it, neighbours
    /// are similar. Returns its bytes as well.
    pub(in super::super) fn pictures() -> (Vec<Texture>, Vec<u8>) {
        let pixels = 0..PICTURE.pixels() as u32;
        let values = pixels.flat_map(|pixel| {
            let (row, column) = (pixel / PICTURE.width, pixel % PICTURE.width);
            let value = if column < PICTURE.width / 2 {
                pixel.wrapping_mul(2_654_435_761) >> 8
            } else {
                row * 2 * 0x0001_0203 + column
            };
            (value | 0xff00_0000).to_le_bytes()
        });
        let data: Vec<u8> = values.collect();
        let adapters = Gpu::all().unwrap();
        let all = adapters.filter_map(|adapter| {
            let texture = Texture::new(Gpu::open(&adapter).ok()?, PICTURE).unwrap();
            texture.upload(&Pixels {
                size: PICTURE,
                stride: PICTURE.width as usize * 4,
                data: &data,
            });
            Some(texture)
        });
        (all.collect(), data)
    }

    /// The average of everything between two places: red, green and blue.
    fn average(data: &[u8], (left, right): (f64, f64), (top, bottom): (f64, f64)) -> [f64; 3] {
        let part = |pixel: usize, begin: f64, end: f64| {
            let pixel = pixel as f64;
            (end.min(pixel + 1.0) - begin.max(pixel)).max(0.0)
        };
        let mut sum = [0.0; 3];
        for y in top as usize..(bottom.ceil() as usize).min(PICTURE.height as usize) {
            for x in left as usize..(right.ceil() as usize).min(PICTURE.width as usize) {
                let weight = part(x, left, right) * part(y, top, bottom);
                let place = (y * PICTURE.width as usize + x) * 4;
                for (sum, channel) in sum.iter_mut().zip([2, 1, 0]) {
                    *sum += weight * f64::from(data[place + channel]);
                }
            }
        }
        sum.map(|sum| sum / ((right - left) * (bottom - top)) / 255.0)
    }

    /// How far the brightness and the colours of what has become of a picture are at most from what
    /// they should be.
    pub(in super::super) fn distance(
        picture: &[u8],
        (to, room): (Size, Size),
        (result, stride): (&[u8], usize),
    ) -> [f64; 2] {
        let [across, down] = [(PICTURE.width, to.width), (PICTURE.height, to.height)]
            .map(|(from, to)| f64::from(from) / f64::from(to));
        let area = |x: usize, y: usize, pixels: u32| {
            // Whatever is behind the edge looks like it.
            let x = f64::from((x as u32 * pixels).min(to.width - pixels));
            let y = f64::from((y as u32 * pixels).min(to.height - pixels));
            let end = f64::from(pixels);
            let columns = (x * across, (x + end) * across);
            average(picture, columns, (y * down, (y + end) * down))
        };
        let luma = |[red, green, blue]: [f64; 3]| 0.2126 * red + 0.7152 * green + 0.0722 * blue;
        let (mut most, width) = ([0.0_f64; 2], room.width as usize);
        let mut compare = |plane: usize, is: u8, should: f64| {
            most[plane] = most[plane].max((f64::from(is) - should).abs());
        };
        let (brightness, colours) = result.split_at(stride * room.height as usize);
        for (y, row) in brightness.chunks(stride).enumerate() {
            for (x, is) in row[..width].iter().enumerate() {
                compare(0, *is, 16.0 + 219.0 * luma(area(x, y, 1)));
            }
        }
        let rows = colours.chunks(stride).take(room.height as usize / 2);
        for (y, row) in rows.enumerate() {
            for (x, [blue, red]) in row[..width].as_chunks().0.iter().enumerate() {
                let light = area(x, y, 2);
                let brightness = luma(light);
                compare(1, *blue, 128.0 + 224.0 * (light[2] - brightness) / 1.8556);
                compare(1, *red, 128.0 + 224.0 * (light[0] - brightness) / 1.5748);
            }
        }
        most
    }

    /// Lets a scaler work, and says how far the result is from what it should be.
    fn judge(scaler: &Scaler, source: &Texture, data: &[u8]) -> [f64; 2] {
        let binding = D3D11_BIND_RENDER_TARGET.0;
        let texture = scaler.gpu.texture(scaler.room, DXGI_FORMAT_NV12, binding);
        let texture = texture.unwrap();
        let target = scaler.target(&texture).unwrap();
        scaler.run(source, &target).unwrap();
        let desk = Desk::new(&scaler.gpu, &texture).unwrap();
        let sizes = (scaler.to, scaler.room);
        let look = |result: &[u8], stride| distance(data, sizes, (result, stride));
        desk.read(&texture, 0, look).unwrap()
    }

    #[test]
    fn every_pixel_is_the_average_of_what_it_stands_for() {
        let (pictures, data) = pictures();
        for (source, (to, room)) in pictures
            .iter()
            .flat_map(|source| SIZES.map(|sizes| (source, sizes)))
        {
            let (gpu, format) = (&source.gpu, DXGI_FORMAT_NV12);
            let Ok(scaler) = Scaler::new(gpu, PICTURE, to, room, format) else {
                println!("{} cannot do it", gpu.name);
                continue;
            };
            let name = format!("{}, {to:?} in {room:?}", gpu.name);
            if matches!(scaler.way, Way::Shader(_)) {
                let found = judge(&scaler, source, &data);
                // Values are whole numbers, and adapters calculate with a few digits.
                let is_exact = found.iter().all(|distance| *distance < 1.5);
                assert!(is_exact, "{name}: {found:?}");
            }
            // Where there are no shaders, colours are not exactly between their pixels, and a
            // smaller picture is not quite the average. But it is the right one.
            let Ok(other) = Processor::new(gpu, PICTURE, to, room, format) else {
                continue;
            };
            let other = Scaler {
                way: Way::Processor(other),
                ..scaler
            };
            let found = judge(&other, source, &data);
            println!("{name}: the video processor is {found:?} away");
            assert!(room != PICTURE || found[0] < 2.0, "{name}: {found:?}");
        }
    }
}
