//! Hears what the user has chosen to show.
//!
//! `ScreenCaptureKit` passes on the sound of a window or of the whole screen, without
//! what LANlah plays itself. The pictures have a stream of their own, because not
//! everybody who watches wants to hear it.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMBlockBuffer, CMSampleBuffer, CMTime};
use objc2_foundation::{NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{
    SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType,
};

use super::{Origin, Sample};
use crate::RATE;

/// How long the system may take to start or to stop.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long to wait for sound before silence takes its place.
const SILENCE: Duration = Duration::from_millis(100);

/// Why nothing can be heard.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct Error(String);

type News = Result<Vec<Sample>, Error>;

define_class!(
    // SAFETY: Its parent allows everything, and it has no `Drop` of its own.
    #[unsafe(super(NSObject))]
    #[name = "LANlahSoundListener"]
    #[ivars = Mutex<Sender<News>>]
    struct Listener;

    // SAFETY: The parent has all of this.
    unsafe impl NSObjectProtocol for Listener {}

    // SAFETY: The names and the kinds of all values are those of the protocol.
    unsafe impl SCStreamOutput for Listener {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Audio
                && let Some(samples) = unpack(sample)
            {
                self.tell(Ok(samples));
            }
        }
    }

    // SAFETY: As above.
    unsafe impl SCStreamDelegate for Listener {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &SCStream, error: &NSError) {
            self.tell(Err(describe(error)));
        }
    }
);

impl Listener {
    fn new(sender: Sender<News>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Mutex::new(sender));
        // SAFETY: This is how every object of the parent begins.
        unsafe { msg_send![super(this), init] }
    }

    fn tell(&self, news: News) {
        let sender = self.ivars().lock().unwrap_or_else(PoisonError::into_inner);
        // Nobody listens any more once the tap is closed.
        drop(sender.send(news));
    }
}

fn describe(error: &NSError) -> Error {
    Error(error.localizedDescription().to_string())
}

/// Both sides of a piece of sound. The system keeps them apart.
fn unpack(sample: &CMSampleBuffer) -> Option<Vec<Sample>> {
    /// A list has room for a single buffer, unless somebody makes more.
    #[repr(C)]
    struct List {
        head: AudioBufferList,
        more: [AudioBuffer; 7],
    }

    // SAFETY: Zeros are a valid list without any buffers. The system fills it, never
    // beyond its size, and the block keeps the samples until it is released here.
    unsafe {
        let mut list: List = std::mem::zeroed();
        let mut block: *mut CMBlockBuffer = null_mut();
        let status = sample.audio_buffer_list_with_retained_block_buffer(
            null_mut(),
            (&raw mut list).cast(),
            size_of::<List>(),
            None,
            None,
            0,
            &raw mut block,
        );
        let _block = CFRetained::from_raw(std::ptr::NonNull::new(block)?);
        if status != 0 {
            tracing::debug!(status, "a piece of sound is unusable");
            return None;
        }
        let count = list.head.mNumberBuffers.min(8) as usize;
        let first = (&raw const list.head.mBuffers).cast::<AudioBuffer>();
        let buffers = std::slice::from_raw_parts(first, count);
        let samples = |buffer: &AudioBuffer| {
            let data: *mut c_void = buffer.mData;
            if data.is_null() {
                return &[][..];
            }
            let length = buffer.mDataByteSize as usize / size_of::<f32>();
            std::slice::from_raw_parts(data.cast::<f32>().cast_const(), length)
        };
        let result = match buffers {
            [both] if both.mNumberChannels >= 2 => {
                let channels = both.mNumberChannels as usize;
                let moments = samples(both).chunks_exact(channels);
                moments.map(|moment| [moment[0], moment[1]]).collect()
            }
            [only] => samples(only).iter().map(|sample| [*sample; 2]).collect(),
            [left, right, ..] => {
                let both = samples(left).iter().zip(samples(right));
                both.map(|(left, right)| [*left, *right]).collect()
            }
            [] => return None,
        };
        Some(result)
    }
}

/// Runs something that answers later, and waits for the answer.
fn wait(run: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>)) -> Result<(), Error> {
    let (sender, answer) = mpsc::channel();
    let done = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: There is an error or nothing.
        let error = unsafe { error.as_ref() }.map(describe);
        // Nobody waits any more if it took too long.
        drop(sender.send(error));
    });
    run(&done);
    match answer.recv_timeout(PATIENCE) {
        Ok(None) => Ok(()),
        Ok(Some(error)) => Err(error),
        Err(_) => Err(Error("the system does not answer".to_owned())),
    }
}

/// Hears what was chosen.
pub(crate) struct Tap {
    stream: Retained<SCStream>,
    news: Receiver<News>,
    /// The system does not say whether it keeps these.
    _listener: Retained<Listener>,
    _queue: DispatchRetained<DispatchQueue>,
}

impl Tap {
    pub(crate) fn open(origin: &Origin) -> Result<Self, Error> {
        let Origin::Chosen(filter) = origin else {
            return Err(Error("nothing was chosen".to_owned()));
        };
        let (sender, news) = mpsc::channel();
        let listener = Listener::new(sender);
        // SAFETY: Plain calls. All objects outlive them.
        unsafe {
            let configuration = SCStreamConfiguration::new();
            configuration.setCapturesAudio(true);
            configuration.setExcludesCurrentProcessAudio(true);
            configuration.setSampleRate(RATE as isize);
            configuration.setChannelCount(2);
            // There are always pictures as well, so they are made as small as possible.
            configuration.setWidth(2);
            configuration.setHeight(2);
            configuration.setMinimumFrameInterval(CMTime::new(1, 1));
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter.0,
                &configuration,
                Some(ProtocolObject::from_ref(&*listener)),
            );
            let queue = DispatchQueue::new("lanlah.sound", None);
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*listener),
                    SCStreamOutputType::Audio,
                    Some(&queue),
                )
                .map_err(|error| describe(&error))?;
            wait(|done| stream.startCaptureWithCompletionHandler(Some(done)))?;
            Ok(Self {
                stream,
                news,
                _listener: listener,
                _queue: queue,
            })
        }
    }

    pub(crate) fn listen(&mut self, hear: &mut dyn FnMut(&[Sample])) -> Result<(), Error> {
        match self.news.recv_timeout(SILENCE) {
            Ok(news) => hear(&news?),
            // Time goes on without any sound.
            Err(RecvTimeoutError::Timeout) => {
                let length = SILENCE.as_millis() as usize * RATE as usize / 1000;
                hear(&vec![Sample::default(); length]);
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Error("nobody listens any more".to_owned()));
            }
        }
        Ok(())
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: A plain call. After the answer, nothing comes any more.
        let result =
            wait(|done| unsafe { self.stream.stopCaptureWithCompletionHandler(Some(done)) });
        if let Err(error) = result {
            tracing::debug!(%error, "it had stopped before");
        }
    }
}
