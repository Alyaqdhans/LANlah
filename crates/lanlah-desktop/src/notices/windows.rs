//! Notifications of Windows, also known as toasts.
//!
//! Windows only shows them for programs it knows, and keeps them only for those it can call
//! back. Both are written down in the registry, so it does not matter how LANlah was
//! installed.

use std::fmt::Write;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoInitializeEx, CoRegisterClassObject,
    CoRevokeClassObject, IClassFactory, REGCLS_MULTIPLEUSE,
};
use windows_core::{GUID, HSTRING};

use self::callback::Factory;
use super::{Answer, Answered, Notice, Urgency};
use crate::{escaped, registry, traces};

/// How Windows knows LANlah.
const NAME: &str = "Alyaqdhans.LANlah";
/// What Windows calls when somebody does something with a notification.
static CALLBACK: GUID = GUID::from_u128(0x9fab0c48_1323_41c8_a691_bca26f2a4fb8);
/// All notifications belong together. Their tags only have to differ among these.
const GROUP: &str = "LANlah";
/// The field for an answer.
const FIELD: &str = "reply";
/// Between the parts of what comes back from a notification.
const GAP: char = '\u{1f}';

/// Where that is written down.
fn entry() -> String {
    format!(r"Software\Classes\AppUserModelId\{NAME}")
}

/// Writes down who LANlah is.
fn introduce(icon: &Path) -> io::Result<()> {
    let key = entry();
    let icon = icon.display().to_string();
    registry::set_text(&key, Some("DisplayName"), "LANlah")?;
    registry::set_text(&key, Some("IconUri"), &icon)?;
    registry::set_text(&key, Some("CustomActivator"), &format!("{{{CALLBACK:?}}}"))
}

/// Removes what is still shown, and what is written down, also by Windows itself.
pub(super) fn forget() -> io::Result<()> {
    let history = ToastNotificationManager::History();
    let cleared = history.and_then(|history| history.ClearWithId(&HSTRING::from(NAME)));
    if let Err(error) = cleared {
        // Windows does not know anything about LANlah, or there is nobody to show anything to.
        tracing::debug!(%error, "there are no notices to remove");
    }
    registry::remove_all(&entry())?;
    traces::remove(&std::env::current_exe()?, NAME)
}

/// What comes back when somebody presses something. It cannot contain control characters,
/// so everything is written as numbers.
fn argument(parts: &[&str]) -> String {
    let gap = GAP.to_string();
    let bytes = parts.join(&gap).into_bytes();
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        // Writing to a string cannot fail.
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// The parts of an [`argument`].
fn parts(argument: &str) -> Option<Vec<String>> {
    let (pairs, rest) = argument.as_bytes().as_chunks::<2>();
    let bytes = pairs.iter().map(|pair| {
        let pair = std::str::from_utf8(pair).ok()?;
        u8::from_str_radix(pair, 16).ok()
    });
    let text = String::from_utf8(bytes.collect::<Option<_>>()?).ok()?;
    let is_whole = rest.is_empty() && !text.is_empty();
    is_whole.then(|| text.split(GAP).map(str::to_owned).collect())
}

/// What a notification looks like.
fn describe(notice: &Notice) -> String {
    let mut xml = String::from("<toast");
    let mut add = |text: std::fmt::Arguments<'_>| {
        // Writing to a string cannot fail.
        let _ = xml.write_fmt(text);
    };
    add(format_args!(
        " launch=\"{}\"",
        argument(&["open", &notice.tag])
    ));
    if notice.urgency == Urgency::Call {
        add(format_args!(" scenario=\"incomingCall\""));
    }
    add(format_args!("><visual><binding template=\"ToastGeneric\">"));
    add(format_args!(
        "<text hint-maxLines=\"1\">{}</text>",
        escaped(&notice.title)
    ));
    if !notice.text.is_empty() {
        add(format_args!("<text>{}</text>", escaped(&notice.text)));
    }
    if let Some(picture) = &notice.picture {
        let picture = escaped(&picture.display().to_string());
        add(format_args!(
            "<image placement=\"appLogoOverride\" src=\"{picture}\"/>"
        ));
    }
    add(format_args!("</binding></visual><actions>"));
    if let Some(reply) = &notice.reply {
        add(format_args!(
            "<input id=\"{FIELD}\" type=\"text\" placeHolderContent=\"{}\"/>",
            escaped(&reply.hint)
        ));
        add(format_args!(
            "<action activationType=\"background\" hint-inputId=\"{FIELD}\" content=\"{}\" \
             arguments=\"{}\"/>",
            escaped(&reply.send),
            argument(&["reply", &notice.tag])
        ));
    }
    for button in &notice.buttons {
        add(format_args!(
            "<action content=\"{}\" arguments=\"{}\"/>",
            escaped(&button.text),
            argument(&["button", &notice.tag, &button.id])
        ));
    }
    add(format_args!("</actions>"));
    if notice.has_sound {
        add(format_args!(
            "<audio src=\"ms-winsoundevent:Notification.IM\"/>"
        ));
    } else {
        add(format_args!("<audio silent=\"true\"/>"));
    }
    add(format_args!("</toast>"));
    xml
}

/// What somebody has done, from what Windows says about it.
fn understand(arguments: &str, text: Option<String>) -> Option<Answer> {
    let mut parts = parts(arguments)?.into_iter();
    let (what, tag) = (parts.next()?, parts.next()?);
    match (what.as_str(), parts.next(), text) {
        ("open", None, _) => Some(Answer::Open { tag, token: None }),
        ("button", Some(id), _) => Some(Answer::Button {
            tag,
            id,
            token: None,
        }),
        ("reply", None, Some(text)) if !text.trim().is_empty() => Some(Answer::Reply { tag, text }),
        _ => None,
    }
}

/// What Windows calls. A macro completes both classes.
mod callback {
    #![expect(clippy::inline_always, reason = "written by the macro")]

    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::Arc;

    use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_INVALIDARG};
    use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
    use windows::Win32::UI::Notifications::{
        INotificationActivationCallback, INotificationActivationCallback_Impl,
        NOTIFICATION_USER_INPUT_DATA,
    };
    use windows_core::{BOOL, GUID, IUnknown, Interface, PCWSTR, Ref, implement};

    use super::{Answered, FIELD, understand};

    /// Windows calls this when somebody does something with a notification.
    #[implement(INotificationActivationCallback)]
    pub(super) struct Callback(pub(super) Answered);

    impl INotificationActivationCallback_Impl for Callback_Impl {
        fn Activate(
            &self,
            _name: &PCWSTR,
            invokedargs: &PCWSTR,
            data: *const NOTIFICATION_USER_INPUT_DATA,
            count: u32,
        ) -> windows_core::Result<()> {
            // SAFETY: Windows passes texts that end with a zero.
            let read = |text: PCWSTR| unsafe { text.to_string() }.unwrap_or_default();
            let fields = if data.is_null() {
                &[]
            } else {
                // SAFETY: Windows says how many there are.
                unsafe { std::slice::from_raw_parts(data, count as usize) }
            };
            let field = fields.iter().find(|field| read(field.Key) == FIELD);
            let answer = understand(&read(*invokedargs), field.map(|field| read(field.Value)));
            if let Some(answer) = answer {
                (self.0)(answer);
            }
            Ok(())
        }
    }

    /// Makes a [`Callback`] whenever Windows wants one.
    #[implement(IClassFactory)]
    pub(super) struct Factory(pub(super) Answered);

    impl IClassFactory_Impl for Factory_Impl {
        fn CreateInstance(
            &self,
            punkouter: Ref<IUnknown>,
            riid: *const GUID,
            ppvobject: *mut *mut c_void,
        ) -> windows_core::Result<()> {
            if ppvobject.is_null() || riid.is_null() {
                return Err(E_INVALIDARG.into());
            }
            // SAFETY: Windows wants the result there, and it is nothing as long as this fails.
            unsafe { *ppvobject = null_mut() };
            if !punkouter.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let callback: INotificationActivationCallback = Callback(Arc::clone(&self.0)).into();
            // SAFETY: Both pointers are valid, see above.
            unsafe { callback.query(riid, ppvobject) }.ok()
        }

        fn LockServer(&self, _flock: BOOL) -> windows_core::Result<()> {
            Ok(())
        }
    }
}

enum Order {
    Tell(Box<Notice>),
    Withdraw(String),
}

/// Shows and removes notifications until nobody wants any more.
struct Teller {
    notifier: ToastNotifier,
    name: HSTRING,
    group: HSTRING,
    /// The number under which Windows knows whom to call.
    registration: u32,
}

impl Teller {
    fn new(icon: &Path, answered: Answered) -> windows_core::Result<Self> {
        introduce(icon)?;
        // SAFETY: This is the first thing in this thread that has to do with COM.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        let factory: IClassFactory = Factory(answered).into();
        // SAFETY: Windows keeps a reference to the factory until that is taken back.
        let registration = unsafe {
            CoRegisterClassObject(
                &raw const CALLBACK,
                &factory,
                CLSCTX_LOCAL_SERVER,
                REGCLS_MULTIPLEUSE,
            )
        }?;
        let name = HSTRING::from(NAME);
        let this = Self {
            notifier: ToastNotificationManager::CreateToastNotifierWithId(&name)?,
            name,
            group: HSTRING::from(GROUP),
            registration,
        };
        // Nobody can answer what was told before the last end.
        this.withdraw_all();
        Ok(this)
    }

    fn tell(&self, notice: &Notice) -> windows_core::Result<()> {
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(describe(notice)))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        toast.SetTag(&HSTRING::from(&notice.tag))?;
        toast.SetGroup(&self.group)?;
        toast.SetSuppressPopup(notice.urgency == Urgency::Quiet)?;
        toast.SetExpiresOnReboot(true)?;
        self.notifier.Show(&toast)
    }

    fn withdraw(&self, tag: &str) -> windows_core::Result<()> {
        ToastNotificationManager::History()?.RemoveGroupedTagWithId(
            &HSTRING::from(tag),
            &self.group,
            &self.name,
        )
    }

    fn withdraw_all(&self) {
        let history = ToastNotificationManager::History();
        // There may be none, and then there is nothing to do.
        drop(history.and_then(|history| history.ClearWithId(&self.name)));
    }

    fn work(&self, orders: &Receiver<Order>) {
        match self.notifier.Setting() {
            Ok(NotificationSetting::Enabled) => {}
            setting => tracing::info!(?setting, "Windows does not show notifications"),
        }
        for order in orders {
            let done = match &order {
                Order::Tell(notice) => self.tell(notice),
                Order::Withdraw(tag) => self.withdraw(tag),
            };
            if let Err(error) = done {
                tracing::debug!(%error, "a notification could not be shown or removed");
            }
        }
        self.withdraw_all();
        // SAFETY: It was registered by this thread and is taken back only once.
        drop(unsafe { CoRevokeClassObject(self.registration) });
    }
}

pub(super) struct Herald {
    orders: Option<Sender<Order>>,
    thread: Option<JoinHandle<()>>,
}

impl Herald {
    pub(super) fn new(icon: PathBuf, answered: Answered) -> io::Result<Self> {
        let (orders, list) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("notices".to_owned())
            .spawn(move || match Teller::new(&icon, answered) {
                Ok(teller) => teller.work(&list),
                Err(error) => tracing::warn!(%error, "there are no notifications"),
            })?;
        Ok(Self {
            orders: Some(orders),
            thread: Some(thread),
        })
    }

    fn order(&self, order: Order) {
        if let Some(orders) = &self.orders {
            // Nobody listens if there are no notifications.
            drop(orders.send(order));
        }
    }

    pub(super) fn tell(&self, notice: Notice) {
        self.order(Order::Tell(Box::new(notice)));
    }

    pub(super) fn withdraw(&self, tag: &str) {
        self.order(Order::Withdraw(tag.to_owned()));
    }
}

impl Drop for Herald {
    fn drop(&mut self) {
        self.orders = None;
        if let Some(thread) = self.thread.take() {
            // Otherwise, there would be notifications that nobody can answer.
            drop(thread.join());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use windows::Win32::UI::Notifications::{
        INotificationActivationCallback, NOTIFICATION_USER_INPUT_DATA,
    };
    use windows_core::PCWSTR;

    use super::super::{Button, Reply};
    use super::*;

    fn notice() -> Notice {
        Notice {
            tag: "conversation 1".to_owned(),
            title: "Basma & <سالم>".to_owned(),
            text: "\"one\"\ntwo\u{7}".to_owned(),
            picture: Some(PathBuf::from(r"C:\a & b\letter.png")),
            buttons: vec![Button {
                id: "decline".to_owned(),
                text: "Decline".to_owned(),
            }],
            reply: Some(Reply {
                hint: "Write…".to_owned(),
                send: "Send".to_owned(),
            }),
            urgency: Urgency::Call,
            has_sound: false,
        }
    }

    #[test]
    fn windows_understands_every_notice() {
        // It says so if anything is wrong with the text.
        for notice in [notice(), Notice::default()] {
            let document = XmlDocument::new().unwrap();
            document.LoadXml(&HSTRING::from(describe(&notice))).unwrap();
        }
        let document = XmlDocument::new().unwrap();
        document
            .LoadXml(&HSTRING::from(describe(&notice())))
            .unwrap();
        let texts = document
            .GetElementsByTagName(&HSTRING::from("text"))
            .unwrap();
        let said = |place| {
            texts
                .Item(place)
                .unwrap()
                .InnerText()
                .unwrap()
                .to_string_lossy()
        };
        assert_eq!(said(0), "Basma & <سالم>");
        assert_eq!(said(1), "\"one\"\ntwo");
    }

    #[test]
    fn answers_name_what_they_are_about() {
        let tag = "a b\"<ش>".to_owned();
        let open = argument(&["open", &tag]);
        assert_eq!(
            understand(&open, None),
            Some(Answer::Open {
                tag: tag.clone(),
                token: None
            })
        );
        let button = argument(&["button", &tag, "answer"]);
        assert_eq!(
            understand(&button, None),
            Some(Answer::Button {
                tag: tag.clone(),
                id: "answer".to_owned(),
                token: None
            })
        );
        let reply = argument(&["reply", &tag]);
        let text = "على الطريق".to_owned();
        let answer = Answer::Reply {
            tag,
            text: text.clone(),
        };
        assert_eq!(understand(&reply, Some(text)), Some(answer));
        assert_eq!(understand(&reply, Some("  ".to_owned())), None);
        for nonsense in ["", "x", "zz", "ff", "action=1"] {
            assert_eq!(understand(nonsense, None), None, "{nonsense}");
        }
    }

    #[test]
    fn windows_calls_back() {
        let (tell, told) = mpsc::channel();
        let answered: Answered = Arc::new(move |answer| tell.send(answer).unwrap());
        let factory: IClassFactory = Factory(answered).into();
        // SAFETY: Nothing is passed that has to live longer than the call.
        let callback: INotificationActivationCallback =
            unsafe { factory.CreateInstance(None) }.unwrap();
        let (name, arguments) = (HSTRING::from(NAME), argument(&["reply", "7"]));
        let (key, value) = (HSTRING::from(FIELD), HSTRING::from("yes"));
        let field = NOTIFICATION_USER_INPUT_DATA {
            Key: PCWSTR(key.as_ptr()),
            Value: PCWSTR(value.as_ptr()),
        };
        // SAFETY: All texts live until the call has returned.
        unsafe { callback.Activate(&name, &HSTRING::from(arguments), &[field]) }.unwrap();
        let answer = Answer::Reply {
            tag: "7".to_owned(),
            text: "yes".to_owned(),
        };
        assert_eq!(told.recv().unwrap(), answer);
    }
}
