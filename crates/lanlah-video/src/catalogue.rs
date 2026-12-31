//! Everything that could be shown, with a small picture of each.

use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::capture::Target;
use crate::codec::VideoError;
use crate::picture::{Colours, Pixels, Planes, Size};
use crate::scenery::{Scene, Scenery};

/// Time between two looks at everything.
const PAUSE: Duration = Duration::from_millis(2500);
/// Previews are not larger than this.
const ROOM: Size = Size::new(480, 270);

/// Something that could be shown.
#[derive(Clone, Debug)]
pub struct Offer {
    /// What it is.
    pub target: Target,
    /// The title of a window, or the number of a screen.
    pub name: String,
    /// Its size.
    pub size: Size,
    /// What it looks like at the moment.
    pub preview: Option<Arc<Planes>>,
}

/// Where the list comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// The computer.
    #[default]
    System,
    /// Nowhere: landscapes that do not exist, for tests.
    Imagination,
}

/// Keeps a list of everything that could be shown until it is dropped.
pub struct Catalogue {
    quit: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for Catalogue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Catalogue").finish_non_exhaustive()
    }
}

impl Catalogue {
    /// Hands over the list as soon as it is there, and again with every preview
    /// and every change.
    ///
    /// # Errors
    ///
    /// Fails when the system does not have a thread to spare.
    pub fn open(
        source: Source,
        report: impl Fn(Vec<Offer>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (quit, end) = mpsc::channel::<()>();
        // Whoever looks at the list shows something soon.
        #[cfg(windows)]
        if source == Source::System {
            crate::windows::warm_up();
        }
        let thread = thread::Builder::new()
            .name("catalogue".to_owned())
            .spawn(move || {
                let mut offers: Vec<Offer> = Vec::new();
                loop {
                    let mut listed = list(source);
                    // Old previews are better than none.
                    for offer in &mut listed {
                        let before = offers.iter().find(|old| old.target == offer.target);
                        offer.preview = before.and_then(|old| old.preview.clone());
                    }
                    offers = listed;
                    report(offers.clone());
                    for place in 0..offers.len() {
                        if let Err(mpsc::TryRecvError::Disconnected) = end.try_recv() {
                            return;
                        }
                        let room = offers[place].size.within(ROOM);
                        match preview(&offers[place].target, room) {
                            Ok(preview) => {
                                offers[place].preview = Some(Arc::new(preview));
                                report(offers.clone());
                            }
                            Err(error) => tracing::debug!(%error, "there is no preview"),
                        }
                    }
                    if end.recv_timeout(PAUSE) == Err(RecvTimeoutError::Disconnected) {
                        return;
                    }
                }
            })?;
        Ok(Self {
            quit: Some(quit),
            thread: Some(thread),
        })
    }
}

impl Drop for Catalogue {
    fn drop(&mut self) {
        // Nobody waits for the thread, because a window that does not answer can
        // keep it for a while.
        self.quit = None;
        self.thread = None;
    }
}

fn list(source: Source) -> Vec<Offer> {
    match source {
        Source::Imagination => imagined(),
        #[cfg(target_os = "linux")]
        Source::System => crate::linux::list(),
        #[cfg(windows)]
        Source::System => crate::windows::list(),
        #[cfg(not(any(windows, target_os = "linux")))]
        Source::System => Vec::new(),
    }
}

fn preview(target: &Target, room: Size) -> Result<Planes, VideoError> {
    match target {
        Target::Scenery(scene) => {
            let mut scenery = Scenery::of(*scene);
            let data = scenery.paint(0, 0.0);
            // The middle of the landscape, in the shape that is wanted.
            let all = Scenery::size();
            let part = room.around(all);
            let mut pixels = whole(all, data);
            let left = (all.width - part.width) as usize / 2;
            let top = (all.height - part.height) as usize / 2;
            pixels.data = &data[top * pixels.stride + left * 4..];
            pixels.size = part;
            let small = crate::convert::shrunk(&pixels, room)?;
            planes(&whole(room, &small))
        }
        #[cfg(target_os = "linux")]
        _ => crate::linux::preview(target, room),
        #[cfg(windows)]
        _ => crate::windows::preview(target, room),
        #[cfg(not(any(windows, target_os = "linux")))]
        _ => Err(VideoError::Gone),
    }
}

/// Landscapes of different shapes that pretend to be screens and windows.
fn imagined() -> Vec<Offer> {
    let names = [
        "1",
        "2",
        "Dunes",
        "A walk through the desert at night",
        "Sand",
    ];
    let shapes = [
        (1920, 1080),
        (1080, 1920),
        (1600, 900),
        (1100, 1000),
        (900, 640),
    ];
    let offers = names.iter().zip(shapes).zip(0..);
    offers
        .map(|((name, (width, height)), seed)| Offer {
            target: Target::Scenery(Scene {
                seed,
                ..Scene::default()
            }),
            name: (*name).to_owned(),
            size: Size::new(width, height),
            preview: None,
        })
        .collect()
}

/// A picture without anything between its rows.
fn whole(size: Size, data: &[u8]) -> Pixels<'_> {
    Pixels {
        size,
        stride: size.width as usize * 4,
        data,
    }
}

/// Brings a small picture into the form that the window wants.
pub(crate) fn planes(pixels: &Pixels<'_>) -> Result<Planes, VideoError> {
    use yuv::{BufferStoreMut, YuvBiPlanarImageMut, YuvConversionMode, YuvRange};

    let Size { width, height } = pixels.size;
    let mut planes = Planes::new(pixels.size, Colours::Shared);
    let (brightness, colour) = planes.split_mut();
    let mut target = YuvBiPlanarImageMut {
        y_plane: BufferStoreMut::Borrowed(brightness),
        y_stride: width,
        uv_plane: BufferStoreMut::Borrowed(colour),
        uv_stride: width,
        width,
        height,
    };
    yuv::bgra_to_yuv_nv12(
        &mut target,
        pixels.data,
        pixels.stride as u32,
        YuvRange::Limited,
        yuv::YuvStandardMatrix::Bt709,
        YuvConversionMode::Balanced,
    )
    .map_err(|error| VideoError::Broken(error.to_string()))?;
    Ok(planes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_comes_first_and_the_pictures_follow() {
        let (sender, lists) = mpsc::channel();
        let report = move |offers| drop(sender.send(offers));
        let catalogue = Catalogue::open(Source::Imagination, report).unwrap();
        let next = || lists.recv_timeout(Duration::from_secs(10)).unwrap();
        let first: Vec<Offer> = next();
        assert_eq!(first.len(), 5);
        assert!(first.iter().all(|offer| offer.preview.is_none()));
        for count in 1..=5 {
            let offers = next();
            let pictures = offers.iter().filter(|offer| offer.preview.is_some());
            assert_eq!(pictures.count(), count);
        }
        drop(catalogue);
        // Nobody keeps on looking.
        let silence = lists.recv_timeout(PAUSE * 2).map(|offers| offers.len());
        assert_eq!(silence, Err(RecvTimeoutError::Disconnected));
    }

    #[test]
    fn previews_have_the_right_colours() {
        let size = Size::new(4, 2);
        let red = [0, 0, 255, 0].repeat(8);
        let planes = planes(&whole(size, &red)).unwrap();
        assert!(planes.brightness().iter().all(|v| v.abs_diff(63) <= 1));
        assert!(planes.colour()[0].abs_diff(103) <= 1);
        assert!(planes.colour()[1].abs_diff(240) <= 1);
    }
}
