//! Notifications of macOS.
//!
//! The system only shows them for applications that it knows as such, which means those in a
//! bundle, and asks the user before the first one.

use std::cell::RefCell;
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, Bool, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, ClassType, DefinedClass, Message, define_class, msg_send, sel};
use objc2_foundation::{NSArray, NSBundle, NSError, NSObject, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationDefaultActionIdentifier, UNNotificationDismissActionIdentifier,
    UNNotificationInterruptionLevel, UNNotificationPresentationOptions, UNNotificationRequest,
    UNNotificationResponse, UNNotificationSound, UNTextInputNotificationAction,
    UNTextInputNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use super::{Answer, Answered, Notice, Urgency};

/// What is told when somebody has written an answer.
const REPLY: &str = "reply";

define_class!(
    // SAFETY: Its parent allows everything, and it has no `Drop` of its own.
    #[unsafe(super(NSObject))]
    #[name = "LANlahNoticeListener"]
    #[ivars = Answered]
    struct Listener;

    // SAFETY: The parent has all of this.
    unsafe impl NSObjectProtocol for Listener {}

    // SAFETY: The names and the kinds of all values are those of the protocol.
    unsafe impl UNUserNotificationCenterDelegate for Listener {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            // LANlah may be in front without having a window.
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            if let Some(answer) = understand(response) {
                (self.ivars())(answer);
            }
            done.call(());
        }
    }
);

impl Listener {
    fn new(answered: Answered) -> Retained<Self> {
        let this = Self::alloc().set_ivars(answered);
        // SAFETY: This is how every object of the parent begins.
        unsafe { msg_send![super(this), init] }
    }
}

/// What somebody has done, from what the system says about it.
fn understand(response: &UNNotificationResponse) -> Option<Answer> {
    let tag = response.notification().request().identifier().to_string();
    let id = response.actionIdentifier();
    // SAFETY: Both names belong to the system and never change.
    let (open, dismiss) = unsafe {
        (
            UNNotificationDefaultActionIdentifier,
            UNNotificationDismissActionIdentifier,
        )
    };
    let token = None;
    if *id == *open {
        return Some(Answer::Open { tag, token });
    }
    if *id == *dismiss {
        return None;
    }
    let id = id.to_string();
    if id == REPLY {
        let written = response.downcast_ref::<UNTextInputNotificationResponse>()?;
        let text = written.userText().to_string();
        return (!text.trim().is_empty()).then_some(Answer::Reply { tag, text });
    }
    Some(Answer::Button { tag, id, token })
}

/// What can be pressed below a notice. The system wants to know that beforehand.
fn category(name: &str, notice: &Notice) -> Retained<UNNotificationCategory> {
    let text = NSString::from_str;
    let mut actions: Vec<Retained<UNNotificationAction>> = Vec::new();
    if let Some(reply) = &notice.reply {
        let action = UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
            &text(REPLY),
            &text(&reply.send),
            UNNotificationActionOptions::empty(),
            &text(&reply.send),
            &text(&reply.hint),
        );
        actions.push(Retained::into_super(action));
    }
    // The first one is the largest here.
    for button in notice.buttons.iter().rev() {
        let (id, title) = (text(&button.id), text(&button.text));
        let options = UNNotificationActionOptions::empty();
        let action = UNNotificationAction::actionWithIdentifier_title_options(&id, &title, options);
        actions.push(action);
    }
    UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &text(name),
        &NSArray::from_retained_slice(&actions),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    )
}

pub(super) struct Herald {
    center: Retained<UNUserNotificationCenter>,
    /// The system does not keep whoever listens.
    _listener: Retained<Listener>,
    /// Everything that can be below a notice, by its name.
    categories: RefCell<Vec<(String, Retained<UNNotificationCategory>)>>,
    shown: RefCell<HashSet<String>>,
}

impl Herald {
    pub(super) fn new(_icon: PathBuf, answered: Answered) -> io::Result<Self> {
        // Without a bundle, the next line would end the whole process.
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "macOS only shows them for applications in a bundle",
            ));
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let listener = Listener::new(answered);
        center.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
        let answer = RcBlock::new(|is_allowed: Bool, error: *mut NSError| {
            // SAFETY: It is either nothing or an error that lives as long as this call.
            let error = unsafe { error.as_ref() }.map(ToString::to_string);
            tracing::info!(is_allowed = is_allowed.as_bool(), error, "about notices");
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &answer,
        );
        center.removeAllDeliveredNotifications();
        Ok(Self {
            center,
            _listener: listener,
            categories: RefCell::default(),
            shown: RefCell::default(),
        })
    }

    /// The name of what is below a notice, which the system learns before it is needed.
    fn category(&self, notice: &Notice) -> String {
        let buttons = notice.buttons.iter();
        let buttons = buttons.flat_map(|button| [button.id.as_str(), button.text.as_str()]);
        let reply = notice.reply.iter();
        let reply = reply.flat_map(|reply| [reply.send.as_str(), reply.hint.as_str()]);
        let name = buttons.chain(reply).collect::<Vec<_>>().join("\n");
        let mut known = self.categories.borrow_mut();
        if !name.is_empty() && known.iter().all(|(other, _)| *other != name) {
            // Names of conversations come and go.
            if known.len() >= 64 {
                known.remove(0);
            }
            known.push((name.clone(), category(&name, notice)));
            let all: Vec<_> = known
                .iter()
                .map(|(_, category)| category.retain())
                .collect();
            self.center
                .setNotificationCategories(&NSSet::from_retained_slice(&all));
        }
        name
    }

    pub(super) fn tell(&self, notice: Notice) {
        let text = NSString::from_str;
        let content = UNMutableNotificationContent::new();
        content.setTitle(&text(&notice.title));
        content.setBody(&text(&notice.text));
        content.setThreadIdentifier(&text(&notice.tag));
        content.setCategoryIdentifier(&text(&self.category(&notice)));
        if notice.has_sound {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        // Before macOS 12, there is only one level.
        let class: &AnyClass = UNMutableNotificationContent::class();
        if notice.urgency == Urgency::Quiet
            && class.instance_method(sel!(setInterruptionLevel:)).is_some()
        {
            content.setInterruptionLevel(UNNotificationInterruptionLevel::Passive);
        }
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &text(&notice.tag),
            &content,
            None,
        );
        let done = RcBlock::new(|error: *mut NSError| {
            // SAFETY: It is either nothing or an error that lives as long as this call.
            if let Some(error) = unsafe { error.as_ref() } {
                tracing::debug!(%error, "a notice was not shown");
            }
        });
        self.center
            .addNotificationRequest_withCompletionHandler(&request, Some(&done));
        self.shown.borrow_mut().insert(notice.tag);
    }

    pub(super) fn withdraw(&self, tag: &str) {
        if self.shown.borrow_mut().remove(tag) {
            let tags = NSArray::from_retained_slice(&[NSString::from_str(tag)]);
            self.center
                .removePendingNotificationRequestsWithIdentifiers(&tags);
            self.center
                .removeDeliveredNotificationsWithIdentifiers(&tags);
        }
    }
}

impl Drop for Herald {
    fn drop(&mut self) {
        // Nobody can answer them any more.
        self.center.setDelegate(None);
        self.center.removeAllDeliveredNotifications();
    }
}
