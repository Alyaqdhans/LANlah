//! Receives the pictures of a screen or a window from `ScreenCaptureKit`.
//!
//! The graphics adapter makes them as large as they are needed, and nothing comes while
//! nothing changes.

use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_foundation::{CFDictionary, CGRect};
use objc2_core_graphics::{CGRectMakeWithDictionaryRepresentation, kCGColorSpaceSRGB};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString,
};
use objc2_screen_capture_kit::{
    SCContentFilter, SCFrameStatus, SCStream, SCStreamConfiguration, SCStreamDelegate,
    SCStreamFrameInfoContentRect, SCStreamFrameInfoContentScale, SCStreamFrameInfoStatus,
    SCStreamOutput, SCStreamOutputType,
};

use super::surface::Surface;
use crate::capture::Capture;
use crate::codec::{Image, VideoError};
use crate::fidelity::Fidelity;
use crate::picture::Size;

/// Pictures that the system may have ready at the same time.
const PICTURES: isize = 4;
/// How long the system may take to start or to stop.
const PATIENCE: Duration = Duration::from_secs(10);

/// A size in points, which are larger than pixels on good screens.
type Points = (f64, f64);

struct Frame {
    surface: Surface,
    /// How large it is where it comes from.
    points: Option<Points>,
}

#[derive(Default)]
struct State {
    frame: Option<Frame>,
    error: Option<VideoError>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    bell: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

define_class!(
    // SAFETY: Its parent allows everything, and it has no `Drop` of its own.
    #[unsafe(super(NSObject))]
    #[name = "LANlahScreenListener"]
    #[ivars = Arc<Shared>]
    struct Listener;

    // SAFETY: The parent has all of this.
    unsafe impl NSObjectProtocol for Listener {}

    // SAFETY: The names and the kinds of all values are those of the protocol.
    unsafe impl SCStreamOutput for Listener {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Screen
                && let Some(frame) = unpack(sample)
            {
                let shared = self.ivars();
                shared.state().frame = Some(frame);
                shared.bell.notify_all();
            }
        }
    }

    // SAFETY: As above.
    unsafe impl SCStreamDelegate for Listener {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &SCStream, error: &NSError) {
            tracing::info!(%error, "the system shows it no longer");
            let shared = self.ivars();
            shared.state().error.get_or_insert(VideoError::Gone);
            shared.bell.notify_all();
        }
    }
);

impl Listener {
    fn new(shared: Arc<Shared>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(shared);
        // SAFETY: This is how every object of the parent begins.
        unsafe { msg_send![super(this), init] }
    }
}

/// The picture of a sample, if there is a new one.
fn unpack(sample: &CMSampleBuffer) -> Option<Frame> {
    // SAFETY: The system lists a dictionary for every sample, with these names and kinds
    // of values. Lists and dictionaries of both worlds are the same.
    unsafe {
        let all = sample.sample_attachments_array(false)?;
        let all: &NSArray<NSDictionary<NSString>> = &*std::ptr::from_ref(&*all).cast();
        let about = all.firstObject()?;
        let number = |name| about.objectForKey(name)?.downcast::<NSNumber>().ok();
        if number(SCStreamFrameInfoStatus)?.integerValue() != SCFrameStatus::Complete.0 {
            return None;
        }
        let scale = number(SCStreamFrameInfoContentScale).map_or(1.0, |n| n.doubleValue());
        let area = about
            .objectForKey(SCStreamFrameInfoContentRect)
            .and_then(|area| {
                let area: &CFDictionary = &*Retained::as_ptr(&area).cast();
                let mut rectangle = CGRect::default();
                CGRectMakeWithDictionaryRepresentation(Some(area), &raw mut rectangle)
                    .then_some(rectangle.size)
            });
        let points = area
            .filter(|_| scale > 0.0)
            .map(|size| (size.width / scale, size.height / scale));
        Some(Frame {
            surface: Surface::new(sample.image_buffer()?),
            points,
        })
    }
}

/// What the system is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wish {
    points: Points,
    height: Option<u32>,
    rate: u32,
    has_pointer: bool,
}

impl Wish {
    /// How large the pictures should be. The graphics adapter shrinks them better than
    /// the processor could.
    fn size(&self, density: f64) -> Size {
        let pixels = |points: f64| (points * density).round().max(2.0) as u32;
        let full = Size::new(pixels(self.points.0), pixels(self.points.1));
        full.within(Size::new(u32::MAX, self.height.unwrap_or(u32::MAX)))
    }
}

/// Receives pictures of a screen or a window.
pub(crate) struct Feed {
    stream: Retained<SCStream>,
    /// The system does not say whether it keeps these.
    listener: Retained<Listener>,
    _queue: DispatchRetained<DispatchQueue>,
    /// Pixels for every point.
    density: f64,
    wish: Wish,
    picture: Option<Surface>,
}

impl Feed {
    pub(crate) fn open(filter: &SCContentFilter, fidelity: &Fidelity) -> Result<Self, VideoError> {
        // SAFETY: Plain calls. All objects outlive them.
        unsafe {
            let (area, density) = (filter.contentRect(), f64::from(filter.pointPixelScale()));
            let density = if density > 0.0 { density } else { 1.0 };
            let wish = Wish {
                points: (area.size.width, area.size.height),
                height: fidelity.height,
                rate: fidelity.rate,
                has_pointer: fidelity.has_pointer,
            };
            let listener = Listener::new(Arc::default());
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                filter,
                &configuration(&wish, density),
                Some(ProtocolObject::from_ref(&*listener)),
            );
            let queue = DispatchQueue::new("lanlah.screen", None);
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*listener),
                    SCStreamOutputType::Screen,
                    Some(&queue),
                )
                .map_err(|error| super::error(&error))?;
            wait(|done| stream.startCaptureWithCompletionHandler(Some(done)))?;
            Ok(Self {
                stream,
                listener,
                _queue: queue,
                density,
                wish,
                picture: None,
            })
        }
    }

    /// Asks for something else while pictures are coming.
    fn change(&mut self, wish: Wish) {
        if wish == self.wish {
            return;
        }
        self.wish = wish;
        let answer = RcBlock::new(|error: *mut NSError| {
            // SAFETY: There is an error or nothing.
            if let Some(error) = unsafe { error.as_ref() } {
                tracing::warn!(%error, "the system does not change the pictures");
            }
        });
        // SAFETY: Plain calls.
        unsafe {
            let configuration = configuration(&wish, self.density);
            let stream = &self.stream;
            stream.updateConfiguration_completionHandler(&configuration, Some(&answer));
        }
    }
}

fn configuration(wish: &Wish, density: f64) -> Retained<SCStreamConfiguration> {
    let size = wish.size(density);
    // SAFETY: Plain calls. All of these exist since macOS 14, which is checked before.
    unsafe {
        let configuration = SCStreamConfiguration::new();
        configuration.setWidth(size.width as usize);
        configuration.setHeight(size.height as usize);
        let rate = wish.rate.max(1).cast_signed();
        configuration.setMinimumFrameInterval(CMTime::new(1, rate));
        configuration.setPixelFormat(kCVPixelFormatType_32BGRA);
        configuration.setColorSpaceName(kCGColorSpaceSRGB);
        configuration.setShowsCursor(wish.has_pointer);
        configuration.setQueueDepth(PICTURES);
        configuration.setScalesToFit(true);
        configuration.setIgnoreShadowsSingleWindow(true);
        configuration
    }
}

/// Runs something that answers later, and waits for the answer.
fn wait(run: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>)) -> Result<(), VideoError> {
    let (sender, answer) = mpsc::channel();
    let done = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: There is an error or nothing.
        let error = unsafe { error.as_ref() }.map(super::error);
        // Nobody waits any more if it took too long.
        drop(sender.send(error));
    });
    run(&done);
    match answer.recv_timeout(PATIENCE) {
        Ok(None) => Ok(()),
        Ok(Some(error)) => Err(error),
        Err(_) => Err(VideoError::Broken("the system does not answer".to_owned())),
    }
}

impl Capture for Feed {
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError> {
        let shared = Arc::clone(self.listener.ivars());
        let is_waiting = |state: &mut State| state.frame.is_none() && state.error.is_none();
        let waited = shared
            .bell
            .wait_timeout_while(shared.state(), patience, is_waiting);
        let (mut state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        if let Some(error) = &state.error {
            return Err(error.clone());
        }
        let Some(frame) = state.frame.take() else {
            return Ok(false);
        };
        drop(state);
        self.picture = Some(frame.surface);
        // Somebody may have changed the size of the window.
        let is_same = |(width, height): Points| {
            (width - self.wish.points.0).abs() < 1.0 && (height - self.wish.points.1).abs() < 1.0
        };
        if let Some(points) = frame.points.filter(|points| !is_same(*points)) {
            self.change(Wish {
                points,
                ..self.wish
            });
        }
        Ok(true)
    }

    fn adapt(&mut self, fidelity: &Fidelity) {
        self.change(Wish {
            height: fidelity.height,
            rate: fidelity.rate,
            has_pointer: fidelity.has_pointer,
            ..self.wish
        });
    }

    fn image(&self) -> Option<Image<'_>> {
        self.picture.as_ref().map(Image::Surface)
    }

    fn size(&self) -> Size {
        let picture = self.picture.as_ref();
        picture.map_or_else(|| self.wish.size(self.density), Surface::size)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        // SAFETY: A plain call. After the answer, nothing comes any more.
        let result =
            wait(|done| unsafe { self.stream.stopCaptureWithCompletionHandler(Some(done)) });
        if let Err(error) = result {
            tracing::debug!(%error, "it had stopped before");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use objc2_screen_capture_kit::SCShareableContent;

    use super::*;

    /// The first screen, if this computer has one and lets tests see it.
    fn screen() -> Option<Retained<SCContentFilter>> {
        let (sender, answer) = mpsc::channel();
        let done = RcBlock::new(
            move |content: *mut SCShareableContent, error: *mut NSError| {
                // SAFETY: There is one of both. Only its address goes to the other thread,
                // which waits for it, and the filter keeps what it needs.
                let result = unsafe {
                    match (content.as_ref(), error.as_ref()) {
                        (Some(content), _) => {
                            let screen = content.displays().firstObject();
                            let filter = screen.map(|screen| {
                                SCContentFilter::initWithDisplay_excludingWindows(
                                    SCContentFilter::alloc(),
                                    &screen,
                                    &NSArray::new(),
                                )
                            });
                            Ok(filter.map(|filter| Retained::into_raw(filter) as usize))
                        }
                        (None, Some(error)) => Err(error.localizedDescription().to_string()),
                        (None, None) => Err("nothing".to_owned()),
                    }
                };
                drop(sender.send(result));
            },
        );
        // SAFETY: A plain call.
        unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&done) };
        let filter = answer.recv_timeout(PATIENCE).unwrap_or(Ok(None));
        let filter = filter.inspect_err(|error| println!("no screen: {error}"));
        let filter = filter.ok().flatten()? as *mut SCContentFilter;
        // SAFETY: It was given away exactly once.
        unsafe { Retained::from_raw(filter) }
    }

    #[test]
    fn a_screen_is_captured() {
        let Some(filter) = screen() else {
            return println!("tests may not see anything here");
        };
        let fidelity = Fidelity {
            height: Some(360),
            ..Fidelity::default()
        };
        // Whoever watches can come and go.
        for _ in 0..2 {
            let start = Instant::now();
            let mut feed = Feed::open(&filter, &fidelity).unwrap();
            while !feed.next(Duration::from_millis(100)).unwrap() {
                assert!(start.elapsed() < Duration::from_secs(10), "no picture");
            }
            println!("{:?} after {:?}", feed.size(), start.elapsed());
            assert_eq!(feed.size().height, 360);
            let Some(Image::Surface(surface)) = feed.image() else {
                panic!("the picture is somewhere else");
            };
            let row = surface.read(|pixels| pixels.row(0).len()).unwrap();
            assert_eq!(row, feed.size().width as usize * 4);
            // It can be changed while pictures are coming.
            feed.adapt(&Fidelity {
                height: Some(180),
                ..fidelity
            });
            while feed.size().height != 180 {
                feed.next(Duration::from_millis(100)).unwrap();
                assert!(start.elapsed() < Duration::from_secs(20), "it stays large");
            }
        }
    }

    #[test]
    fn the_adapter_shrinks_what_is_too_large() {
        let wish = |points, height| Wish {
            points,
            height,
            rate: 60,
            has_pointer: true,
        };
        let size = wish((1512.0, 982.0), Some(1080)).size(2.0);
        assert_eq!(size, Size::new(1662, 1080));
        let size = wish((1512.0, 982.0), None).size(2.0);
        assert_eq!(size, Size::new(3024, 1964));
        let size = wish((400.0, 300.0), Some(1080)).size(1.0);
        assert_eq!(size, Size::new(400, 300));
        assert_eq!(wish((0.0, 0.0), None).size(2.0), Size::new(2, 2));
    }
}
