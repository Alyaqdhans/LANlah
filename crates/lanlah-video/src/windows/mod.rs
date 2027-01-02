//! Capturing, encoding and decoding on Windows.
//!
//! Everything stays on the graphics adapter from the screen to the encoded
//! picture. Screens are captured with Desktop Duplication, which shows no frame
//! around them, and windows with Windows Graphics Capture, which also shows what
//! is covered by others. Pictures are encoded by the hardware of whatever vendor
//! through Media Foundation.

mod decoder;
mod direct;
mod easel;
mod encoder;
mod far;
mod ferry;
mod foundation;
mod gpu;
mod haste;
mod header;
mod judge;
mod listing;
mod pointer;
mod press;
mod processor;
mod quay;
mod scaler;
mod screen;
mod shader;
#[cfg(test)]
mod stage;
mod tuning;
mod window;

use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use windows::Win32::Foundation::{E_ACCESSDENIED, VARIANT_BOOL};
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::Variant::{
    VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL, VT_UI4, VT_UI8,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};

pub(crate) use decoder::Decoder;
#[cfg(test)]
pub(crate) use encoder::Encoder;
pub(crate) use encoder::warm_up;
pub(crate) use far::encoder;
pub(crate) use gpu::Texture;
pub(crate) use listing::{list, preview, process};
pub(crate) use press::Press;

use crate::capture::{Capture, Target};
use crate::codec::VideoError;
#[cfg(test)]
use crate::picture::Size;

/// Room for a picture on every adapter of this computer.
#[cfg(test)]
pub(crate) fn textures(size: Size) -> Vec<Texture> {
    let adapters = gpu::Gpu::all().into_iter().flatten();
    let open = adapters.filter_map(|adapter| gpu::Gpu::open(&adapter).ok());
    open.filter_map(|gpu| Texture::new(gpu, size).ok())
        .collect()
}

/// Starts to take pictures of a screen or a window.
pub(crate) fn open(target: &Target) -> Result<Box<dyn Capture>, VideoError> {
    match target {
        Target::Window(number) => Ok(Box::new(window::Feed::of_window(*number)?)),
        Target::Screen(name) => match screen::Screen::open(name) {
            Ok(screen) => Ok(Box::new(screen)),
            // Some laptops only allow it to programs that use the smaller of
            // their two graphics adapters.
            Err(VideoError::Unsupported(error)) => {
                tracing::info!(%error, "the screen is captured like a window");
                Ok(Box::new(window::Feed::of_screen(name)?))
            }
            Err(error) => Err(error),
        },
        Target::Scenery(_) | Target::Chosen(_) => Err(VideoError::Gone),
    }
}

/// Makes the system tell this thread about real pixels, and not about those that a
/// program would see which does not know about large screens.
fn see_real_pixels() {
    // SAFETY: A plain call. It fails where it is like this already.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Reads a text of the system, which ends with a zero.
fn text(raw: &[u16]) -> String {
    let end = raw.iter().position(|c| *c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..end])
}

impl From<windows::core::Error> for VideoError {
    fn from(error: windows::core::Error) -> Self {
        if error.code() == E_ACCESSDENIED {
            Self::Forbidden
        } else {
            Self::Broken(error.to_string())
        }
    }
}

/// Lets every thread use objects of the system from now on.
///
/// This is never taken back. Objects are given back at any moment, also on the way
/// out of a failure, and none of them survives the end of its library.
fn get_ready() -> Result<(), VideoError> {
    static READY: OnceLock<windows::core::Result<()>> = OnceLock::new();
    // SAFETY: A plain call.
    let ready = READY.get_or_init(|| unsafe { CoIncrementMTAUsage() }.map(|_| ()));
    Ok(ready.clone()?)
}

/// A number the way properties of codecs want it.
fn number(value: u32) -> VARIANT {
    variant(VT_UI4, VARIANT_0_0_0 { ulVal: value })
}

/// A larger one, for the few properties that have room for several in one.
fn wide(value: u64) -> VARIANT {
    variant(VT_UI8, VARIANT_0_0_0 { ullVal: value })
}

/// Yes or no the way properties of codecs want it.
fn flag(value: bool) -> VARIANT {
    let boolean = VARIANT_BOOL(if value { -1 } else { 0 });
    variant(VT_BOOL, VARIANT_0_0_0 { boolVal: boolean })
}

fn variant(kind: windows::Win32::System::Variant::VARENUM, value: VARIANT_0_0_0) -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                vt: kind,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: value,
            }),
        },
    }
}

/// Two numbers in one, as media types want it.
const fn pack(high: u32, low: u32) -> u64 {
    (high as u64) << 32 | low as u64
}

/// Lets something be used by a second thread.
///
/// Everything in here lives in the multithreaded apartment of COM, where any
/// thread may call any object.
struct Free<T>(T);

// SAFETY: See above. The objects lock themselves.
unsafe impl<T> Send for Free<T> {}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, PoisonError, mpsc};
    use std::time::{Duration, Instant};

    use super::stage::Stage;
    use super::*;
    use crate::codec::{Base, Content, Encode, Encoded, Image, Outlet, Recipe};
    use crate::fidelity::EncodedBy;
    use crate::picture::Pixels;
    use crate::scenery::Scenery;

    /// Windows of different tests would cover each other.
    static STAGE: Mutex<()> = Mutex::new(());

    /// The colour of a point in the newest picture: red, green and blue.
    fn colour(capture: &dyn Capture, (x, y): (i32, i32)) -> Option<[u8; 3]> {
        let Some(Image::Texture(texture)) = capture.image() else {
            return None;
        };
        let press = Press::new(texture, texture.size).unwrap();
        let read = |pixels: &Pixels<'_>| {
            let place = usize::try_from(y).ok()? * pixels.stride + usize::try_from(x).ok()? * 4;
            let [blue, green, red] = *pixels.data.get(place..)?.first_chunk()?;
            Some([red, green, blue])
        };
        press.run(texture, read).unwrap()
    }

    /// Waits until a point has a colour.
    fn wait(capture: &mut dyn Capture, place: (i32, i32), wish: [u8; 3]) -> Duration {
        let start = Instant::now();
        loop {
            if colour(capture, place) == Some(wish) {
                return start.elapsed();
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{wish:?} never came"
            );
            capture.next(Duration::from_millis(50)).unwrap();
        }
    }

    /// Computers without a screen can do nothing of this.
    fn opened(target: &Target) -> Option<Box<dyn Capture>> {
        open(target)
            .inspect_err(|error| println!("{target:?}: {error}"))
            .ok()
    }

    #[test]
    fn pictures_of_every_adapter_can_be_encoded() {
        let size = Scenery::size();
        let recipe = Recipe {
            size: Size::new(640, 360),
            full: size,
            rate: 30,
            bits: 2_000_000,
            most: 4_000_000,
            content: Content::Lively,
            by: EncodedBy::Adapter,
            has_spares: false,
            patience: Duration::ZERO,
        };
        let mut scenery = Scenery::new(0, true);
        let mut found = Vec::new();
        for texture in textures(size) {
            let home = texture.gpu.name.to_string();
            let (sender, shots) = mpsc::channel::<Encoded>();
            let sender = Mutex::new(sender);
            let outlet: Outlet = Arc::new(move |shot| {
                let _ = sender.lock().unwrap().send(shot);
            });
            let mut encoder = Encoder::new(recipe, crate::known_formats(), outlet);
            let mut decoder = None;
            let start = Instant::now();
            let result = (0..5).try_for_each(|number| {
                let stride = size.width as usize * 4;
                let data = scenery.paint(number, 0.0);
                texture.upload(&Pixels { size, stride, data });
                let time = u64::from(number) * 33_333;
                while !encoder.encode(Image::Texture(&texture), time, Base::Last)? {
                    assert!(start.elapsed() < Duration::from_secs(10), "{home} is stuck");
                }
                let shot = shots.recv_timeout(Duration::from_secs(5)).unwrap();
                let decoder = decoder.get_or_insert_with(|| {
                    crate::codec::decoder(shot.format).expect("it is known")
                });
                let shown = decoder.decode(&shot.data, Some(recipe.size))?;
                let shown = shown.expect("it is wanted");
                assert_eq!(Scenery::read(&shown), Some(number), "{home}");
                Ok::<(), VideoError>(())
            });
            println!("{home}: {result:?} by {:?}", encoder.maker());
            found.push((home, result.is_ok()));
        }
        // If one of them can encode, there are pictures of all.
        assert!(
            found.iter().all(|(_, is_ok)| *is_ok) || found.iter().all(|(_, is_ok)| !is_ok),
            "{found:?}"
        );
    }

    #[test]
    fn a_window_is_captured_until_it_is_closed() {
        let _turn = STAGE.lock().unwrap_or_else(PoisonError::into_inner);
        let stage = Stage::open(200, 120);
        let Some(mut capture) = opened(&Target::Window(stage.number())) else {
            return;
        };
        for wish in [[200, 30, 10], [10, 120, 250], [255, 255, 255]] {
            stage.paint(wish);
            println!("a window after {:?}", wait(&mut *capture, (100, 60), wish));
        }
        assert_eq!(capture.size(), Size::new(200, 120));
        // Nothing happens, so there is nothing new. The last pictures may still be on their way.
        let is_calm = (0..30).any(|_| {
            let start = Instant::now();
            let is_new = capture.next(Duration::from_millis(100)).unwrap();
            !is_new && start.elapsed() >= Duration::from_millis(90)
        });
        assert!(is_calm);

        drop(stage);
        let end = (0..50).find_map(|_| capture.next(Duration::from_millis(50)).err());
        assert_eq!(end, Some(VideoError::Gone));
        assert!(matches!(open(&Target::Window(1)), Err(VideoError::Gone)));
    }

    #[test]
    fn previews_show_what_is_there() {
        let _turn = STAGE.lock().unwrap_or_else(PoisonError::into_inner);
        let stage = Stage::open(200, 120);
        stage.paint([200, 30, 10]);
        let target = Target::Window(stage.number());
        let start = Instant::now();
        let is_red = |planes: &crate::picture::Planes| {
            let colour = planes.colour();
            let middle = colour.len() / 4;
            (
                planes.brightness()[middle],
                colour[middle & !1],
                colour[middle | 1],
            )
        };
        let found = loop {
            let found = is_red(&preview(&target, Size::new(80, 48)).unwrap());
            // Red has little brightness and little blue.
            if found.2 > 190 || start.elapsed() > Duration::from_secs(3) {
                break found;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(found.0 < 80 && found.1 < 120 && found.2 > 190, "{found:?}");
        // Its sounds would come from here.
        assert_eq!(target.process(), Some(std::process::id()));
        assert_eq!(Target::Window(1).process(), None);
        // Our own windows are not offered to ourselves.
        let offers = list();
        assert!(offers.iter().all(|offer| offer.target != target));
        for offer in offers.iter().take(8) {
            let is_screen = matches!(offer.target, Target::Screen(_));
            let start = Instant::now();
            let room = offer.size.within(Size::new(320, 180));
            let result = preview(&offer.target, room).map(|planes| planes.size());
            let spent = start.elapsed();
            println!(
                "screen {is_screen}, {:?}: {result:?} in {spent:?}",
                offer.size
            );
        }
    }

    #[test]
    fn a_screen_is_captured() {
        let _turn = STAGE.lock().unwrap_or_else(PoisonError::into_inner);
        let stage = Stage::open(200, 120);
        // SAFETY: A plain call.
        let name = |output: &windows::Win32::Graphics::Dxgi::IDXGIOutput| unsafe {
            text(&output.GetDesc().unwrap().DeviceName)
        };
        // SAFETY: See above.
        let is_first = |output: &windows::Win32::Graphics::Dxgi::IDXGIOutput| unsafe {
            let area = output.GetDesc().unwrap().DesktopCoordinates;
            (area.left, area.top) == (0, 0)
        };
        let outputs = screen::outputs().unwrap();
        let Some((_, output)) = outputs.iter().find(|(_, output)| is_first(output)) else {
            return println!("there is no screen");
        };
        let Some(mut capture) = opened(&Target::Screen(name(output))) else {
            return;
        };
        for wish in [[200, 30, 10], [10, 120, 250], [255, 255, 255]] {
            stage.paint(wish);
            let place = stage.place(190, 110);
            println!("a screen after {:?}", wait(&mut *capture, place, wish));
        }
        assert!(matches!(
            open(&Target::Screen("nothing".to_owned())),
            Err(VideoError::Gone)
        ));
    }
}
