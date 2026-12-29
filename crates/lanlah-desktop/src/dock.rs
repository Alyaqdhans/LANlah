//! The icon in the Dock of macOS.
//!
//! It stays there while an application runs, with a window or without one. Whoever presses it
//! wants to see the window, and its menu, like that of the application, has a way to quit.
//! Whoever opens a file that belongs to the application drops it onto that icon, so to speak.
//! macOS tells the application about all of that, but the library that opens the windows does not
//! know the questions. So the answers are added to whatever that library has registered.

use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSArray, NSURL};

use crate::tray::Touch;

type Touched = Arc<dyn Fn(Touch) + Send + Sync>;
type Reopen = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, Bool) -> Bool;
type Terminate = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSApplicationTerminateReply;
type Open = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>);

static TOUCHED: OnceLock<Touched> = OnceLock::new();
/// The reason for quitting in an Apple event, `kAEQuitReason`. There is only one when the
/// user signs out or switches the computer off.
const REASON: u32 = u32::from_be_bytes(*b"why?");

fn tell(touch: Touch) {
    if let Some(touched) = TOUCHED.get() {
        touched(touch);
    }
}

/// `applicationShouldHandleReopen:hasVisibleWindows:`
extern "C-unwind" fn reopen(
    _delegate: &AnyObject,
    _selector: Sel,
    _application: &AnyObject,
    _has_windows: Bool,
) -> Bool {
    tell(Touch::Icon(None));
    // Everything else is up to us.
    Bool::NO
}

/// `applicationShouldTerminate:`
extern "C-unwind" fn terminate(
    _delegate: &AnyObject,
    _selector: Sel,
    _application: &AnyObject,
) -> NSApplicationTerminateReply {
    let event = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent();
    let reason = event.and_then(|event| -> Option<Retained<NSAppleEventDescriptor>> {
        // SAFETY: It takes a number with 32 bits and returns nothing or such an object.
        unsafe { msg_send![&event, attributeDescriptorForKeyword: REASON] }
    });
    if reason.is_some() {
        // Nobody wants to wait for a chat then.
        return NSApplicationTerminateReply::TerminateNow;
    }
    tell(Touch::Quit);
    NSApplicationTerminateReply::TerminateCancel
}

/// `application:openURLs:`
extern "C-unwind" fn open(
    _delegate: &AnyObject,
    _selector: Sel,
    _application: &AnyObject,
    addresses: &NSArray<NSURL>,
) {
    for address in addresses {
        let text = if address.isFileURL() {
            address.path()
        } else {
            address.absoluteString()
        };
        if let Some(text) = text {
            tell(Touch::Open(PathBuf::from(text.to_string())));
        }
    }
}

/// Tells what somebody does with the icon in the Dock. Only counts the first time, and only on
/// the main thread, once the library for windows is there. It has to be before anything happens,
/// because macOS says right at the start with which file the application was opened.
pub fn watch_dock(touched: impl Fn(Touch) + Send + Sync + 'static) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let application = NSApplication::sharedApplication(main);
    let Some(delegate) = application.delegate() else {
        tracing::warn!("nobody answers when somebody presses the icon in the Dock");
        return;
    };
    if TOUCHED.set(Arc::new(touched)).is_err() {
        return;
    }
    let object: &AnyObject = delegate.as_ref();
    let class = std::ptr::from_ref::<AnyClass>(object.class()).cast_mut();
    let add = |selector, answer: Imp, kinds: &CStr| {
        // SAFETY: The kinds of the values are those of the functions above, and nobody
        // has an answer of their own that would be replaced.
        let is_added = unsafe { class_addMethod(class, selector, answer, kinds.as_ptr()) };
        if !is_added.as_bool() {
            tracing::warn!(?selector, "somebody else answers");
        }
    };
    // SAFETY: The system calls them as what they are, because it goes by the selector.
    let (reopen, terminate, open) = unsafe {
        (
            std::mem::transmute::<Reopen, Imp>(reopen),
            std::mem::transmute::<Terminate, Imp>(terminate),
            std::mem::transmute::<Open, Imp>(open),
        )
    };
    let reopen_kinds = if cfg!(target_arch = "aarch64") {
        c"B@:@B"
    } else {
        c"c@:@c"
    };
    add(
        sel!(applicationShouldHandleReopen:hasVisibleWindows:),
        reopen,
        reopen_kinds,
    );
    add(sel!(applicationShouldTerminate:), terminate, c"Q@:@");
    add(sel!(application:openURLs:), open, c"v@:@@");
    // The system has asked before which questions the delegate answers, and asks again only
    // if there is another one.
    application.setDelegate(None);
    application.setDelegate(Some(&delegate));
}
