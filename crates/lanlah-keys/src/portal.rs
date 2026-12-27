//! Keys on Wayland, where nobody but the desktop may listen to them.
//!
//! The desktop asks the user which keys they want to use, and tells LANlah when they are
//! pressed. It decides about all of that, also about which keys can be used at all. See the
//! description of `org.freedesktop.portal.GlobalShortcuts`.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use serde::Serialize;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use zbus::{Connection, DynamicType, Message, OwnedObjectPath, OwnedVariant, Proxy, Variant};

use crate::{Chord, Key, Modifiers};

const NAME: &str = "org.freedesktop.portal.Desktop";
const PLACE: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
/// Tells the desktop which application this is. Older desktops have to guess.
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
/// The name of the file that describes LANlah to the desktop. Also the name of the session:
/// some desktops know whose keys they are by that, so it has to be the same every time.
const APPLICATION: &str = "lanlah";

/// How long the desktop gets to begin anew.
const BREATH: Duration = Duration::from_secs(1);

type Options<'a> = HashMap<&'a str, Variant<'a>>;
type Results = HashMap<String, OwnedVariant>;

/// Something that the user may want to do with a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wish {
    /// What to tell when it is pressed.
    pub id: String,
    /// What the desktop tells the user about it.
    pub text: String,
    /// The keys that would be good for it.
    pub chord: Option<Chord>,
}

/// What the desktop says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// The keys that do something from now on.
    Known {
        /// What they are for, and what the desktop calls them.
        keys: Vec<(String, String)>,
        /// Whether [`Portal::choose`] shows a dialog in which others are chosen.
        can_choose: bool,
    },
    /// Somebody holds the keys for this.
    Pressed(String),
    /// They do not hold them any more.
    Released(String),
    /// The user does not want it.
    Declined,
    /// This desktop has no such thing.
    Missing,
}

/// Why nobody listens any more.
enum End {
    /// LANlah does not want it any more.
    Unwanted,
    /// Whoever listened has begun anew, and does not remember this session.
    Forgotten,
    Declined,
}

/// Lets the desktop listen to some keys until this is dropped.
#[derive(Clone, Debug)]
pub struct Portal {
    /// Asks for the dialog in which keys are chosen.
    choices: UnboundedSender<()>,
}

impl Portal {
    /// Asks the desktop to listen to some keys. If it has not done that for LANlah before, it
    /// asks the user. Has to be called within a Tokio runtime. `heard` is called there.
    ///
    /// # Errors
    ///
    /// Fails when there is no such runtime.
    pub fn open(
        wishes: Vec<Wish>,
        heard: impl Fn(News) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let runtime = Handle::try_current().map_err(io::Error::other)?;
        let (choices, mut wanted) = mpsc::unbounded_channel();
        runtime.spawn(async move {
            loop {
                match live(&wishes, &mut wanted, &heard).await {
                    Ok(End::Forgotten) => {
                        tokio::time::sleep(BREATH).await;
                        continue;
                    }
                    Ok(End::Unwanted) => {}
                    Ok(End::Declined) => heard(News::Declined),
                    Err(error) => {
                        tracing::info!(%error, "the desktop does not listen to keys");
                        heard(News::Missing);
                    }
                }
                break;
            }
        });
        Ok(Self { choices })
    }

    /// Shows the dialog in which the user chooses other keys, if the desktop has one.
    pub fn choose(&self) {
        // Nobody listens if the desktop has no such thing.
        let _ = self.choices.send(());
    }
}

/// A number that nobody has used before.
fn number() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// What X11 calls a key. Desktops still use these names, see the Shortcuts XDG Specification.
/// Buttons of the mouse have none.
fn symbol(key: Key) -> Option<String> {
    let name = format!("{key:?}");
    let symbol = match key {
        Key::MouseMiddle | Key::MouseBack | Key::MouseForward => return None,
        Key::ControlLeft => "Control_L",
        Key::ControlRight => "Control_R",
        Key::ShiftLeft => "Shift_L",
        Key::ShiftRight => "Shift_R",
        Key::AltLeft => "Alt_L",
        Key::AltRight => "Alt_R",
        Key::CapsLock => "Caps_Lock",
        Key::PageUp => "Page_Up",
        Key::PageDown => "Page_Down",
        Key::Backquote => "grave",
        Key::IntlBackslash => "less",
        Key::Quote => "apostrophe",
        Key::Space
        | Key::Minus
        | Key::Equal
        | Key::BracketLeft
        | Key::BracketRight
        | Key::Backslash
        | Key::Semicolon
        | Key::Comma
        | Key::Period
        | Key::Slash => return Some(name.to_lowercase()),
        _ => {
            return Some(if let Some(letter) = name.strip_prefix("Key") {
                letter.to_lowercase()
            } else if let Some(what) = name.strip_prefix("Numpad") {
                format!("KP_{what}")
            } else {
                let what = name.strip_prefix("Digit");
                let what = what.or_else(|| name.strip_prefix("Arrow"));
                what.unwrap_or(&name).to_owned()
            });
        }
    };
    Some(symbol.to_owned())
}

/// Some keys in the words of the same specification. There are none for a key that only changes
/// others: some desktops never say that it was let go, and others mean the one on the other
/// side of the keyboard as well.
fn trigger(chord: Chord) -> Option<String> {
    if chord.modifiers == Modifiers::NONE && chord.key.modifier().is_some() {
        return None;
    }
    let names = [
        (Modifiers::CONTROL, "CTRL"),
        (Modifiers::ALT, "ALT"),
        (Modifiers::SHIFT, "SHIFT"),
        (Modifiers::SYSTEM, "LOGO"),
    ];
    let held = names.into_iter();
    let held = held.filter(|(modifier, _)| chord.modifiers.contains(*modifier));
    let held = held.map(|(_, name)| name.to_owned());
    let parts: Vec<_> = held.chain([symbol(chord.key)?]).collect();
    Some(parts.join("+"))
}

/// Makes something out of what GNOME says, for instance `Press <Shift><Control>m`. All others
/// use the names that are printed on the keys.
fn tidied(text: String) -> String {
    let Some(mut rest) = text.strip_prefix("Press ") else {
        return text;
    };
    let mut names = Vec::new();
    while let Some((held, more)) = rest.strip_prefix('<').and_then(|all| all.split_once('>')) {
        names.push(match held {
            "Control" | "Primary" => "Ctrl",
            held => held,
        });
        rest = more;
    }
    let mut keys = Key::ALL.iter();
    let key = keys.find(|key| symbol(**key).as_deref() == Some(rest));
    names.push(key.map_or(rest, |key| key.label()));
    names.join(" + ")
}

/// Calls something that takes its time, because the user may have to decide about it. Returns
/// nothing if they do not want it.
async fn request<'a, B: Serialize + DynamicType>(
    portal: &Proxy<'_>,
    method: &str,
    mut options: Options<'a>,
    body: impl FnOnce(Options<'a>) -> B,
) -> zbus::Result<Option<Results>> {
    let connection = portal.connection();
    let token = format!("lanlah{}", number());
    let own = connection.unique_name().map(ToString::to_string);
    let own = own.unwrap_or_default().replace('.', "_");
    let own = own.trim_start_matches(':');
    let place = format!("{PLACE}/request/{own}/{token}");
    // The answer may be faster than the call.
    let waiting = Proxy::new(connection, NAME, place, REQUEST).await?;
    let mut answers = waiting.receive_signal("Response").await?;
    options.insert("handle_token", token.into());
    portal.call_method(method, &body(options)).await?;
    let Some(answer) = answers.next().await else {
        return Ok(None);
    };
    let (code, results): (u32, Results) = answer.body().deserialize()?;
    Ok((code == 0).then_some(results))
}

/// The keys in an answer or a signal.
fn known(shortcuts: Vec<(String, Results)>) -> Vec<(String, String)> {
    let shortcuts = shortcuts.into_iter().map(|(id, mut about)| {
        let trigger = about.remove("trigger_description");
        let trigger = trigger.and_then(|trigger| String::try_from(trigger).ok());
        (id, tidied(trigger.unwrap_or_default()))
    });
    shortcuts.collect()
}

async fn bind(
    portal: &Proxy<'_>,
    session: &OwnedObjectPath,
    wishes: &[Wish],
) -> zbus::Result<Option<Vec<(String, String)>>> {
    let shortcuts: Vec<(&str, Options<'_>)> = wishes
        .iter()
        .map(|wish| {
            let mut about = Options::from([("description", wish.text.as_str().into())]);
            if let Some(trigger) = wish.chord.and_then(trigger) {
                about.insert("preferred_trigger", trigger.into());
            }
            (wish.id.as_str(), about)
        })
        .collect();
    let done = request(portal, "BindShortcuts", Options::new(), |options| {
        (session, shortcuts, "", options)
    });
    let Some(mut results) = done.await? else {
        return Ok(None);
    };
    let bound = results.remove("shortcuts");
    let bound = bound.and_then(|bound| Vec::<(String, Results)>::try_from(bound).ok());
    Ok(Some(known(bound.unwrap_or_default())))
}

/// What a signal of the desktop says about this session.
fn hear(
    signal: &Message,
    session: &OwnedObjectPath,
    can_choose: bool,
) -> zbus::Result<Option<News>> {
    let header = signal.header();
    let body = signal.body();
    let what = header.member().map(|member| member.as_str().to_owned());
    let news = match what.as_deref() {
        Some(what @ ("Activated" | "Deactivated")) => {
            let (from, id, _time, _more): (OwnedObjectPath, String, u64, Results) =
                body.deserialize()?;
            (from == *session).then_some(if what == "Activated" {
                News::Pressed(id)
            } else {
                News::Released(id)
            })
        }
        Some("ShortcutsChanged") => {
            let (from, shortcuts): (OwnedObjectPath, Vec<(String, Results)>) =
                body.deserialize()?;
            let keys = known(shortcuts);
            (from == *session).then_some(News::Known { keys, can_choose })
        }
        _ => None,
    };
    Ok(news)
}

async fn live(
    wishes: &[Wish],
    choices: &mut UnboundedReceiver<()>,
    heard: &(impl Fn(News) + Send + Sync),
) -> zbus::Result<End> {
    // One of its own, because it can only be said once, and first of all, who asks.
    let connection = Connection::session().await?;
    let registry = Proxy::new(&connection, NAME, PLACE, REGISTRY).await?;
    let body = (APPLICATION, Options::new());
    if let Err(error) = registry.call_method("Register", &body).await {
        tracing::debug!(%error, "the desktop has to guess who asks");
    }
    let portal = Proxy::new(&connection, NAME, PLACE, SHORTCUTS).await?;
    let version: u32 = portal.get_property("version").await?;
    let can_choose = version >= 2;
    let mut signals = portal.receive_all_signals().await?;
    let mut owners = portal.receive_owner_changed().await?;
    let options = Options::from([("session_handle_token", APPLICATION.into())]);
    let made = request(&portal, "CreateSession", options, |options| (options,));
    let session = made.await?.and_then(|mut made| {
        let session = String::try_from(made.remove("session_handle")?).ok()?;
        OwnedObjectPath::try_from(session).ok()
    });
    let session = session.ok_or(zbus::Error::InvalidReply)?;
    let keys = bind(&portal, &session, wishes).await?;
    // Some desktops answer with an empty list if the user does not want it.
    let Some(keys) = keys.filter(|keys| !keys.is_empty()) else {
        return Ok(End::Declined);
    };
    heard(News::Known { keys, can_choose });
    loop {
        tokio::select! {
            wanted = choices.recv() => {
                if wanted.is_none() {
                    // The keys are free at once, in case somebody asks for them again.
                    let close = connection.call_method(Some(NAME), &session, Some(SESSION), "Close", &());
                    close.await?;
                    return Ok(End::Unwanted);
                }
                if can_choose {
                    let body = (&session, "", Options::new());
                    portal.call_method("ConfigureShortcuts", &body).await?;
                }
            }
            Some(signal) = signals.next() => {
                if let Some(news) = hear(&signal, &session, can_choose)? {
                    heard(news);
                }
            }
            Some(_) = owners.next() => return Ok(End::Forgotten),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_names_that_desktops_know() {
        let name = |text: &str| trigger(text.parse().unwrap());
        assert_eq!(name("Control+Shift+KeyM").as_deref(), Some("CTRL+SHIFT+m"));
        assert_eq!(name("System+Digit4").as_deref(), Some("LOGO+4"));
        assert_eq!(name("Alt+ArrowUp").as_deref(), Some("ALT+Up"));
        assert_eq!(name("F8").as_deref(), Some("F8"));
        assert_eq!(name("BracketLeft").as_deref(), Some("bracketleft"));
        assert_eq!(name("NumpadAdd").as_deref(), Some("KP_Add"));
        assert_eq!(name("Shift+AltRight").as_deref(), Some("SHIFT+Alt_R"));
        for impossible in ["ControlRight", "ShiftLeft", "MouseBack"] {
            assert_eq!(name(impossible), None);
        }
    }

    #[test]
    fn what_desktops_say_is_readable() {
        let read = |text: &str| tidied(text.to_owned());
        assert_eq!(read("Press <Shift><Control>m"), "Shift + Ctrl + M");
        assert_eq!(read("Press F9"), "F9");
        assert_eq!(read("Press <Super>Page_Up"), "Super + Page Up");
        assert_eq!(read("Press XF86AudioMute"), "XF86AudioMute");
        assert_eq!(read("Ctrl+Shift+M"), "Ctrl+Shift+M");
        assert_eq!(read(""), "");
    }
}
