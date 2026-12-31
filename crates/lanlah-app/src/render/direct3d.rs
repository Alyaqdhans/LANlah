//! Leaves out what takes long with Direct3D.
//!
//! Cards that nobody wants to draw with are not woken up, and shaders were compiled before
//! LANlah was released. Our copy of `wgpu-hal` asks for both, see `vendor/README.md`.

use std::cell::Cell;

use iced_wgpu::wgpu::hal::dx12::hints::{self, Hints, Shader};
use lanlah_engine::settings::Adapter;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_GPU_PREFERENCE_MINIMUM_POWER, IDXGIAdapter1, IDXGIFactory6,
};

/// Every shader, one after another: the hash of what it was made from, the length of the
/// result in four bytes, and the result. The test below makes this file.
static SHADERS: &[u8] = include_bytes!("../../../../assets/shaders/direct3d.bin");
/// Length of a hash.
const HASH: usize = blake3::OUT_LEN;

thread_local! {
    /// The only adapter that this thread opens.
    static ONLY: Cell<Option<i64>> = const { Cell::new(None) };
}

/// Answers the questions of `wgpu-hal` from now on.
pub(super) fn help() {
    hints::give(Hints {
        is_wanted,
        compiled,
        missed,
    });
}

/// As long as this exists, its thread opens only one adapter.
pub(super) struct Alone(());

impl Alone {
    /// Leaves only the adapter somebody wants, or else the one that saves power. There is
    /// nothing if that one cannot be found.
    pub(super) fn with(wanted: Option<&Adapter>) -> Option<Self> {
        ONLY.set(Some(find(wanted)?));
        Some(Self(()))
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        ONLY.set(None);
    }
}

fn is_wanted(luid: i64) -> bool {
    ONLY.get().is_none_or(|only| only == luid)
}

/// Looks for an adapter without opening any.
fn find(wanted: Option<&Adapter>) -> Option<i64> {
    // SAFETY: The function only reads the identifier of the interface.
    let factory: IDXGIFactory6 = unsafe { CreateDXGIFactory1() }.ok()?;
    for index in 0.. {
        // SAFETY: The factory exists, and there is an error after the last adapter.
        let adapter: IDXGIAdapter1 =
            unsafe { factory.EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_MINIMUM_POWER) }
                .ok()?;
        // SAFETY: The adapter exists.
        let about = unsafe { adapter.GetDesc1() }.ok()?;
        let is_it =
            |wanted: &Adapter| (wanted.vendor, wanted.device) == (about.VendorId, about.DeviceId);
        if wanted.is_none_or(is_it) {
            let luid = about.AdapterLuid;
            return Some((i64::from(luid.HighPart) << 32) | i64::from(luid.LowPart));
        }
    }
    None
}

/// What a shader is made from.
fn hash(shader: &Shader<'_>) -> [u8; HASH] {
    let mut hasher = blake3::Hasher::new();
    for part in [shader.profile, shader.entry_point, shader.source] {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    hasher.finalize().into()
}

fn compiled(shader: &Shader<'_>) -> Option<Vec<u8>> {
    #[cfg(test)]
    if tests::begins_anew() {
        return None;
    }
    let wanted = hash(shader);
    let mut rest = SHADERS;
    loop {
        let (hash, after) = rest.split_first_chunk::<HASH>()?;
        let (length, after) = after.split_first_chunk::<4>()?;
        let (code, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        if *hash == wanted {
            return Some(code.to_vec());
        }
        rest = after;
    }
}

fn missed(shader: &Shader<'_>, code: &[u8]) {
    let (entry, profile) = (shader.entry_point, shader.profile);
    let length = code.len();
    tracing::warn!(entry, profile, length, "a shader had to be compiled");
    #[cfg(test)]
    tests::note(shader, code);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::Mutex;

    use iced::advanced::Text;
    use iced::advanced::graphics::Viewport;
    use iced::advanced::text::{Alignment, LineHeight, Renderer as _, Shaping, Wrapping};
    use iced::alignment::Vertical;
    use iced::futures::FutureExt;
    use iced::{Color, Pixels, Point, Rectangle, Size};
    use iced_wgpu::primitive::Pipeline as _;
    use iced_wgpu::wgpu;

    use super::*;
    use crate::render::stage::Stage;
    use crate::render::{instance, my_turn};
    use crate::ui::film::Projector;
    use crate::ui::fonts;
    use crate::ui::press::Press;
    use crate::ui::theme::SANS;

    /// The bytes of the file for every shader that was missing, by its hash.
    static MISSING: Mutex<BTreeMap<[u8; HASH], Vec<u8>>> = Mutex::new(BTreeMap::new());

    /// Whether the file is made once more.
    pub(super) fn begins_anew() -> bool {
        std::env::var_os("LANLAH_SHADERS").is_some()
    }

    pub(super) fn note(shader: &Shader<'_>, code: &[u8]) {
        let length = u32::try_from(code.len()).unwrap().to_le_bytes();
        let hash = hash(shader);
        let entry = [&hash[..], &length, code].concat();
        MISSING.lock().unwrap().insert(hash, entry);
    }

    /// After a change to a shader, or to the version of iced or wgpu, this makes them anew:
    ///
    /// ```sh
    /// LANLAH_SHADERS=1 cargo test -p lanlah-app every_shader
    /// ```
    #[test]
    fn every_shader_is_compiled_before_a_release() {
        let _turn = my_turn();
        // Other tests need some that LANlah does not.
        MISSING.lock().unwrap().clear();
        help();
        fonts::install();
        let (backends, wish) = (wgpu::Backends::DX12, <_>::default());
        let stage = Stage::open(instance(backends), backends, &wish, None);
        // Those of iced are needed right away, except for the ones for letters and for
        // pictures of the window.
        let stage = stage.now_or_never().unwrap().unwrap();
        println!("{}", stage.adapter.get_info().name);
        let mut renderer = iced_wgpu::Renderer::new(stage.engine.clone(), SANS, Pixels(16.0));
        let size = Size::new(32.0, 32.0);
        let letter = Text {
            content: "A".to_owned(),
            bounds: size,
            size: Pixels(16.0),
            line_height: LineHeight::default(),
            font: SANS,
            align_x: Alignment::Default,
            align_y: Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::None,
        };
        let area = Rectangle::with_size(size);
        renderer.fill_text(letter, Point::ORIGIN, Color::WHITE, area);
        let viewport = Viewport::with_physical_size(Size::new(32, 32), 1.0);
        let picture = renderer.screenshot(&viewport, Color::BLACK);
        assert!(
            picture.iter().step_by(4).any(|red| *red > 0),
            "an empty picture"
        );
        // Pictures are drawn in a simpler way where there is no graphics card.
        for is_plain in [false, true] {
            drop(Projector::open(&stage.device, stage.format, is_plain));
        }
        drop(Press::new(&stage.device, &stage.queue, stage.format));
        let missing = MISSING.lock().unwrap();
        if begins_anew() {
            let file = missing.values().flatten().copied().collect::<Vec<u8>>();
            let path = Path::new(env!("CARGO_MANIFEST_DIR"));
            std::fs::write(path.join("../../assets/shaders/direct3d.bin"), file).unwrap();
        } else {
            assert_eq!(missing.len(), 0, "make the file anew, as it says above");
        }
    }

    #[test]
    fn one_adapter_can_be_opened_alone() {
        let _turn = my_turn();
        help();
        let instance = instance(wgpu::Backends::DX12);
        let count = || instance.enumerate_adapters(wgpu::Backends::DX12).len();
        let all = count();
        // There may be none that Direct3D 12 can use.
        if let Some(alone) = Alone::with(None).filter(|_| all > 0) {
            assert!(count() <= 1);
            drop(alone);
        }
        assert_eq!(count(), all);
        let nobody = Adapter {
            name: "a card from the future".to_owned(),
            vendor: 1,
            device: 2,
        };
        assert!(Alone::with(Some(&nobody)).is_none());
    }
}
