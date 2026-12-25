//! Lets the user choose in the window that macOS has for that.
//!
//! Whoever chooses there does not have to allow LANlah to see everything, so there is no
//! permission to ask for. It exists since macOS 14.

use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, PoisonError};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{
    SCContentFilter, SCContentSharingPicker, SCContentSharingPickerConfiguration,
    SCContentSharingPickerMode, SCContentSharingPickerObserver, SCShareableContentStyle, SCStream,
};

use crate::codec::VideoError;

type Answer = Result<Option<Choice>, VideoError>;

/// Something that the user has chosen.
pub(crate) struct Choice {
    filter: Retained<SCContentFilter>,
    is_window: bool,
}

// SAFETY: Nobody changes a filter once it is made, so any thread may use it.
unsafe impl Send for Choice {}
// SAFETY: As above.
unsafe impl Sync for Choice {}

impl std::fmt::Debug for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Choice")
            .field("is_window", &self.is_window)
            .finish_non_exhaustive()
    }
}

impl Choice {
    /// Whether it is a window and not a screen.
    pub(crate) const fn is_window(&self) -> bool {
        self.is_window
    }

    pub(crate) fn filter(&self) -> &Retained<SCContentFilter> {
        &self.filter
    }
}

impl Drop for Choice {
    fn drop(&mut self) {
        // The system says in the menu bar that something can be seen, until nothing can.
        DispatchQueue::main().exec_async(|| {
            // SAFETY: A plain call on the main thread.
            unsafe { SCContentSharingPicker::sharedPicker().setActive(false) };
        });
    }
}

define_class!(
    // SAFETY: Its parent allows everything, and it has no `Drop` of its own.
    #[unsafe(super(NSObject))]
    #[name = "LANlahPickerListener"]
    #[ivars = Mutex<Option<Sender<Answer>>>]
    struct Listener;

    // SAFETY: The parent has all of this.
    unsafe impl NSObjectProtocol for Listener {}

    // SAFETY: The names and the kinds of all values are those of the protocol.
    unsafe impl SCContentSharingPickerObserver for Listener {
        #[unsafe(method(contentSharingPicker:didCancelForStream:))]
        fn cancelled(&self, _picker: &SCContentSharingPicker, _stream: Option<&SCStream>) {
            self.answer(Ok(None));
        }

        #[unsafe(method(contentSharingPicker:didUpdateWithFilter:forStream:))]
        fn chosen(
            &self,
            _picker: &SCContentSharingPicker,
            filter: &SCContentFilter,
            _stream: Option<&SCStream>,
        ) {
            // SAFETY: A plain call.
            let style = unsafe { filter.style() };
            self.answer(Ok(Some(Choice {
                filter: objc2::Message::retain(filter),
                is_window: style != SCShareableContentStyle::Display,
            })));
        }

        #[unsafe(method(contentSharingPickerStartDidFailWithError:))]
        fn failed(&self, error: &NSError) {
            self.answer(Err(super::error(error)));
        }
    }
);

impl Listener {
    fn new(sender: Sender<Answer>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Mutex::new(Some(sender)));
        // SAFETY: This is how every object of the parent begins.
        unsafe { msg_send![super(this), init] }
    }

    /// Only the first answer counts.
    fn answer(&self, answer: Answer) {
        let mut sender = self.ivars().lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(sender) = sender.take() {
            // Nobody waits any more while quitting.
            drop(sender.send(answer));
        }
    }
}

/// Whether this version of macOS has such a window.
pub(crate) fn is_there() -> bool {
    AnyClass::get(c"SCContentSharingPicker").is_some()
}

/// Lets something be used by another thread.
struct Free<T>(T);

// SAFETY: Only the main thread uses what is inside.
unsafe impl<T> Send for Free<T> {}

/// Shows the window and waits for the user. Returns nothing if they changed their mind.
///
/// The pointer can be shown or hidden at any moment later.
pub(crate) fn choose(_has_pointer: bool) -> Answer {
    /// The system does not keep whoever listens.
    static LISTENER: Mutex<Option<Free<Retained<Listener>>>> = Mutex::new(None);

    if !is_there() {
        let reason = "showing something needs macOS 14".to_owned();
        return Err(VideoError::Unsupported(reason));
    }
    let (sender, answer) = mpsc::channel();
    let main = DispatchQueue::main();
    main.exec_async(move || {
        let listener = Listener::new(sender);
        // SAFETY: Plain calls on the main thread.
        unsafe {
            let picker = SCContentSharingPicker::sharedPicker();
            let configuration = SCContentSharingPickerConfiguration::new();
            configuration.setAllowedPickerModes(
                SCContentSharingPickerMode::SingleWindow
                    | SCContentSharingPickerMode::SingleApplication
                    | SCContentSharingPickerMode::SingleDisplay,
            );
            configuration.setAllowsChangingSelectedContent(false);
            picker.setDefaultConfiguration(&configuration);
            picker.addObserver(ProtocolObject::from_ref(&*listener));
            picker.setActive(true);
            picker.present();
        }
        let mut place = LISTENER.lock().unwrap_or_else(PoisonError::into_inner);
        *place = Some(Free(listener));
    });
    let gone = || VideoError::Broken("the system does not answer".to_owned());
    let answer = answer.recv().map_err(|_gone| gone())?;
    let is_chosen = matches!(answer, Ok(Some(_)));
    main.exec_async(move || {
        let mut place = LISTENER.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Free(listener)) = place.take() {
            // SAFETY: Plain calls on the main thread.
            unsafe {
                let picker = SCContentSharingPicker::sharedPicker();
                picker.removeObserver(ProtocolObject::from_ref(&*listener));
                if !is_chosen {
                    picker.setActive(false);
                }
            }
        }
    });
    answer
}
