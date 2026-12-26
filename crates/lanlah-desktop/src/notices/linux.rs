//! Notifications as desktops on Linux show them, see the Desktop Notifications
//! Specification.
//!
//! What they can do besides that differs a lot. KDE lets the user answer right there, and
//! GNOME wants to know which application it was.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use zbus::{Connection, Message, Proxy, Variant};

use super::{Answer, Answered, Notice, Urgency};
use crate::escaped;

const NAME: &str = "org.freedesktop.Notifications";
const PLACE: &str = "/org/freedesktop/Notifications";
/// The file that describes LANlah to the desktop, without its ending.
const ENTRY: &str = "lanlah";
/// What is told when the notice itself was pressed.
const DEFAULT: &str = "default";
/// What is told when somebody has answered. Only desktops that can do that know it.
const REPLY: &str = "inline-reply";

enum Order {
    Tell(Box<Notice>),
    Withdraw(String),
}

/// What a desktop can do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Skills {
    /// Text may be bold and so on, so whatever looks like that has to be escaped.
    has_markup: bool,
    /// There is a place for an answer.
    has_reply: bool,
}

impl Skills {
    fn new(names: &[String]) -> Self {
        let has = |name: &str| names.iter().any(|known| known == name);
        Self {
            has_markup: has("body-markup"),
            has_reply: has("inline-reply"),
        }
    }
}

/// A notice as it is passed to the desktop: what can be pressed, and what else there is to
/// say about it.
type Description<'a> = (Vec<&'a str>, HashMap<&'static str, Variant<'a>>);

fn describe(notice: &Notice, skills: Skills) -> Description<'_> {
    // Every action is followed by what it says. Nobody sees that of the first one.
    let mut actions = vec![DEFAULT, "LANlah"];
    let mut hints = HashMap::from([("desktop-entry", Variant::from(ENTRY))]);
    if let Some(reply) = notice.reply.as_ref().filter(|_| skills.has_reply) {
        actions.extend([REPLY, reply.send.as_str()]);
        hints.insert("x-kde-reply-placeholder-text", reply.hint.as_str().into());
        hints.insert("x-kde-reply-submit-button-text", reply.send.as_str().into());
    }
    for button in &notice.buttons {
        actions.extend([button.id.as_str(), button.text.as_str()]);
    }
    let (urgency, category) = match notice.urgency {
        Urgency::Quiet => (0_u8, "im.received"),
        Urgency::Usual => (1, "im.received"),
        Urgency::Call => (2, "call.incoming"),
    };
    hints.insert("urgency", urgency.into());
    hints.insert("category", category.into());
    if notice.has_sound {
        hints.insert("sound-name", "message-new-instant".into());
    } else {
        hints.insert("suppress-sound", true.into());
    }
    if let Some(picture) = &notice.picture {
        let picture = picture.to_string_lossy().into_owned();
        hints.insert("image-path", picture.into());
    }
    (actions, hints)
}

/// Shows and removes notices until nobody wants any more.
struct Teller {
    desktop: Proxy<'static>,
    icon: PathBuf,
    skills: Skills,
    /// The numbers by which the desktop knows what is there.
    shown: HashMap<String, u32>,
    /// What allows a window to come to the front. It arrives right before the user has
    /// pressed something.
    tokens: HashMap<u32, String>,
    answered: Answered,
}

impl Teller {
    async fn new(icon: &Path, answered: Answered) -> zbus::Result<Self> {
        let connection = Connection::session().await?;
        let desktop = Proxy::new(&connection, NAME, PLACE, NAME).await?;
        let skills: Vec<String> = desktop.call("GetCapabilities", &()).await?;
        Ok(Self {
            desktop,
            icon: icon.to_owned(),
            skills: Skills::new(&skills),
            shown: HashMap::new(),
            tokens: HashMap::new(),
            answered,
        })
    }

    async fn tell(&mut self, notice: &Notice) -> zbus::Result<()> {
        let before = self.shown.get(&notice.tag).copied().unwrap_or_default();
        let (actions, hints) = describe(notice, self.skills);
        let text = if self.skills.has_markup {
            escaped(&notice.text)
        } else {
            notice.text.clone()
        };
        // As long as the desktop thinks is right, or for ever.
        let time = if notice.urgency == Urgency::Call {
            0
        } else {
            -1
        };
        let icon = self.icon.to_string_lossy();
        let title = notice.title.as_str();
        let call = (
            "LANlah",
            before,
            &*icon,
            title,
            text.as_str(),
            actions,
            hints,
            time,
        );
        let number: u32 = self.desktop.call("Notify", &call).await?;
        self.shown.insert(notice.tag.clone(), number);
        Ok(())
    }

    async fn withdraw(&mut self, tag: &str) -> zbus::Result<()> {
        match self.shown.remove(tag) {
            Some(number) => self.desktop.call("CloseNotification", &(number,)).await,
            None => Ok(()),
        }
    }

    /// The desktop says what the user has done. It says that to everybody, so most of it is
    /// about others.
    fn hear(&mut self, signal: &Message) -> zbus::Result<()> {
        let header = signal.header();
        let Some(what) = header.member() else {
            return Ok(());
        };
        let body = signal.body();
        let tag = |shown: &HashMap<String, u32>, number| {
            let mut shown = shown.iter();
            shown.find_map(|(tag, known)| (*known == number).then(|| tag.clone()))
        };
        match what.as_str() {
            "ActivationToken" => {
                let (number, token): (u32, String) = body.deserialize()?;
                if tag(&self.shown, number).is_some() {
                    self.tokens.insert(number, token);
                }
            }
            "ActionInvoked" => {
                let (number, id): (u32, String) = body.deserialize()?;
                let token = self.tokens.remove(&number);
                if let Some(tag) = tag(&self.shown, number) {
                    (self.answered)(if id == DEFAULT {
                        Answer::Open { tag, token }
                    } else {
                        Answer::Button { tag, id, token }
                    });
                }
            }
            "NotificationReplied" => {
                let (number, text): (u32, String) = body.deserialize()?;
                if let Some(tag) = tag(&self.shown, number).filter(|_| !text.trim().is_empty()) {
                    (self.answered)(Answer::Reply { tag, text });
                }
            }
            "NotificationClosed" => {
                let (number, _reason): (u32, u32) = body.deserialize()?;
                self.tokens.remove(&number);
                self.shown.retain(|_, known| *known != number);
            }
            _ => {}
        }
        Ok(())
    }

    async fn work(&mut self, mut orders: UnboundedReceiver<Order>) -> zbus::Result<()> {
        let mut signals = self.desktop.receive_all_signals().await?;
        loop {
            let done = tokio::select! {
                order = orders.recv() => match order {
                    Some(Order::Tell(notice)) => self.tell(&notice).await,
                    Some(Order::Withdraw(tag)) => self.withdraw(&tag).await,
                    None => break,
                },
                Some(signal) = signals.next() => self.hear(&signal),
            };
            if let Err(error) = done {
                tracing::debug!(%error, "the desktop does not understand a notice");
            }
        }
        let tags: Vec<_> = self.shown.keys().cloned().collect();
        for tag in tags {
            self.withdraw(&tag).await?;
        }
        Ok(())
    }
}

pub(super) struct Herald {
    orders: UnboundedSender<Order>,
}

impl Herald {
    pub(super) fn new(icon: PathBuf, answered: Answered) -> io::Result<Self> {
        let runtime = Handle::try_current().map_err(io::Error::other)?;
        let (orders, list) = mpsc::unbounded_channel();
        runtime.spawn(async move {
            let worked = match Teller::new(&icon, answered).await {
                Ok(mut teller) => teller.work(list).await,
                Err(error) => Err(error),
            };
            if let Err(error) = worked {
                tracing::warn!(%error, "there are no notices");
            }
        });
        Ok(Self { orders })
    }

    fn order(&self, order: Order) {
        // Nobody listens if the desktop does not show anything.
        drop(self.orders.send(order));
    }

    pub(super) fn tell(&self, notice: Notice) {
        self.order(Order::Tell(Box::new(notice)));
    }

    pub(super) fn withdraw(&self, tag: &str) {
        self.order(Order::Withdraw(tag.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Button, Reply};
    use super::*;

    #[test]
    fn every_action_has_a_name() {
        let notice = Notice {
            buttons: vec![Button {
                id: "decline".to_owned(),
                text: "رفض".to_owned(),
            }],
            reply: Some(Reply {
                hint: "Write…".to_owned(),
                send: "Send".to_owned(),
            }),
            urgency: Urgency::Call,
            ..Notice::default()
        };
        let (actions, hints) = describe(&notice, Skills::default());
        assert_eq!(actions, [DEFAULT, "LANlah", "decline", "رفض"]);
        assert_eq!(hints["urgency"], Variant::from(2_u8));
        assert!(hints.contains_key("suppress-sound"));
        let skills = Skills::new(&["body-markup".to_owned(), "inline-reply".to_owned()]);
        assert!(skills.has_markup && skills.has_reply);
        let (actions, hints) = describe(&notice, skills);
        assert_eq!(actions[2..4], [REPLY, "Send"]);
        assert!(hints.contains_key("x-kde-reply-placeholder-text"));
    }
}
