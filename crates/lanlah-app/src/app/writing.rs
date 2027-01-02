//! Saves a conversation as a file.

use std::collections::HashMap;
use std::path::PathBuf;

use iced::Task;
use lanlah_engine::wire::id::ConversationId;
use lanlah_engine::{Event, Notice, clean_name};

use super::{App, Message, Tone};
use crate::transcript::Transcript;
use crate::ui::i18n::Phrase;

impl App {
    /// Writes a conversation into a file. Without a place, the user is asked for one.
    pub(super) fn write_down(
        &mut self,
        conversation: ConversationId,
        place: Option<PathBuf>,
    ) -> Task<Message> {
        self.menu = None;
        let Some(chat) = self.chats.get(&conversation) else {
            return Task::none();
        };
        let name = self.conversation_name(&chat.info);
        let Some(place) = place else {
            let look = self.look_for_place(&name);
            return look.map(move |place| Message::WriteDown(conversation, Some(place)));
        };
        let look = &self.settings.appearance;
        // Whoever reads it later still has to know who of two with the same name has said what.
        let everybody = self.people.keys().copied().chain([self.me]);
        let names: HashMap<_, _> = everybody
            .map(|peer| (peer, self.name_in(conversation, peer)))
            .collect();
        let transcript = Transcript {
            paths: self.paths.clone(),
            me: self.me,
            conversation,
            name,
            members: chat.info.members.clone(),
            charter: chat.info.kind.charter().cloned(),
            names,
            lang: self.ui.lang,
            clock: look.clock,
            colors: [false, true].map(|dark| self.worn.colors(dark, look)),
        };
        let work = tokio::task::spawn_blocking(move || {
            let written = transcript.write(&place);
            written.map(|()| place)
        });
        let written = async {
            match work.await {
                Ok(Ok(place)) => Some(place),
                Ok(Err(error)) => {
                    tracing::warn!(%error, "a conversation could not be written down");
                    None
                }
                Err(_cancelled) => None,
            }
        };
        let failure = self.ui.say(Phrase::NotWritten).to_owned();
        Task::perform(written, move |place| match place {
            Some(place) => {
                let saved = Event::Notice(Notice::FileSaved(place));
                Message::Engine(vec![saved], Vec::new())
            }
            None => Message::Say(Tone::Bad, failure.clone()),
        })
    }

    /// Asks where a conversation should go, and as what.
    fn look_for_place(&self, name: &str) -> Task<PathBuf> {
        #[cfg(feature = "remote")]
        if let Some(path) = crate::remote::chosen() {
            return Task::done(path);
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_file_name(format!("{}.html", clean_name(name)))
            .add_filter(self.ui.say(Phrase::WebPage), &["html"])
            .add_filter("Markdown", &["md"])
            .add_filter(self.ui.say(Phrase::ForPrograms), &["json"]);
        let chosen = async { dialog.save_file().await };
        Task::future(chosen).and_then(|found| Task::done(found.path().to_owned()))
    }
}
