//! The list of plugins that people share, which they also pass on to each other. So whoever has no
//! internet gets it as well, and hears of plugins that do harm.
//!
//! The engine does not know what is in it. Whoever keeps the list has signed it, and the window
//! only believes it because of that.

use std::sync::Arc;
use std::time::Duration;

use lanlah_net::Link;
use lanlah_wire::control::{Catalogue, Control, MAX_CATALOGUE};
use lanlah_wire::id::PeerId;
use tokio::time::Instant;

use super::{Actor, Session};
use crate::command::Packed;
use crate::event::Event;

/// Lists that somebody can offer before nobody listens to them any more. There is hardly ever a
/// second one.
const OFFERS: u8 = 8;
/// How long somebody has to wait before they get the list again.
const PAUSE: Duration = Duration::from_secs(20);

/// What somebody and the user have said about it.
#[derive(Debug, Default)]
pub(super) struct Talk {
    /// Whether they were asked for theirs, and have not sent it yet.
    is_asked: bool,
    offers: u8,
    /// When they got the one of the user.
    given: Option<Instant>,
}

impl Session {
    /// Whether they know what to do with the list.
    fn knows_lists(&self) -> bool {
        self.version >= Some((0, 8))
    }
}

impl Actor {
    /// The window has another list, which others may want to have as well.
    pub(super) fn keep_catalogue(&mut self, list: Option<Packed>) {
        self.catalogue = list.filter(|list| list.content.len() <= MAX_CATALOGUE);
        for session in self.sessions.values() {
            self.offer_catalogue(session);
        }
    }

    /// Tells somebody who has just come which one the user has.
    pub(super) fn greet_with_catalogue(&self, peer: PeerId) {
        if let Some(session) = self.sessions.get(&peer) {
            self.offer_catalogue(session);
        }
    }

    fn offer_catalogue(&self, session: &Session) {
        let list = self.catalogue.as_ref();
        if let Some(list) = list.filter(|_| self.settings.plugins.nearby && session.knows_lists()) {
            let offer = Catalogue::Have(list.made);
            session.link.send(&Control::Catalogue(offer));
        }
    }

    pub(super) fn hear_catalogue(&mut self, link: &Link, said: Catalogue) {
        if !self.settings.plugins.nearby {
            return;
        }
        let own = self.catalogue.as_ref();
        let Some(session) = self.sessions.get_mut(&link.peer()) else {
            return;
        };
        let talk = &mut session.catalogue;
        match said {
            Catalogue::Have(made) => {
                let is_newer = own.is_none_or(|own| own.made < made);
                if is_newer && !talk.is_asked && talk.offers < OFFERS {
                    talk.offers += 1;
                    talk.is_asked = true;
                    link.send(&Control::Catalogue(Catalogue::Want));
                }
            }
            Catalogue::Want => {
                let is_soon = talk.given.is_some_and(|given| given.elapsed() < PAUSE);
                if let Some(own) = own.filter(|_| !is_soon) {
                    talk.given = Some(Instant::now());
                    let content = Arc::clone(&own.content);
                    link.send(&Control::Catalogue(Catalogue::Here(content.to_vec())));
                }
            }
            Catalogue::Here(content) => {
                // Nobody gets to send something that nobody has asked for.
                let is_asked = std::mem::take(&mut talk.is_asked);
                if is_asked && content.len() <= MAX_CATALOGUE {
                    self.emit(Event::Catalogue(link.peer(), content));
                }
            }
        }
    }
}
