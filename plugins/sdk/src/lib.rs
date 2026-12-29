//! Write plugins for [LANlah](https://alyaqdhans.github.io/LANlah/) in Rust.
//!
//! Implement [`Plugin`] for a type of your own, and pass it to [`export!`]:
//!
//! ```no_run
//! use lanlah_plugin::*;
//!
//! struct Dice;
//!
//! impl Plugin for Dice {
//!     fn start() -> Result<Self, String> {
//!         Ok(Self)
//!     }
//!
//!     fn act(&mut self, deed: Deed) {
//!         if let (Some(chat), "roll") = (deed.chat(), deed.name.as_str()) {
//!             let number = random(6) + 1;
//!             complain(messages::send(chat, &format!("🎲 {number}"), None));
//!         }
//!     }
//! }
//!
//! export!(Dice);
//! ```
//!
//! Everything you can call is in a module, such as [`messages`] and [`window`]. Nearly all of it
//! needs a permission, which has to be listed in `plugin.toml` and allowed by the user. Without it,
//! calls return [`Fault::NotAllowed`], and a good plugin keeps working anyway.
//!
//! Plugins are built for `wasm32-wasip2`:
//!
//! ```sh
//! rustup target add wasm32-wasip2
//! cargo build --release --target wasm32-wasip2
//! ```

mod bridge;
mod drawing;

use std::hash::{BuildHasher, RandomState};

/// The interface exactly as it's described in WIT. The rest of this crate makes it easier to use.
#[allow(missing_docs, reason = "the description in WIT is the documentation")]
pub mod bindings {
    wit_bindgen::generate!({
        path: "../../crates/lanlah-plugins/wit",
        world: "everything",
        pub_export_macro: true,
    });
}

pub use bindings::exports::lanlah::plugin::cards::Dealt;
pub use bindings::exports::lanlah::plugin::filters::{Draft, Shown, Verdict};
pub use bindings::exports::lanlah::plugin::guest::{Deed, Event, Spot};
pub use bindings::lanlah::plugin::messages::{Card, Note, Step};
pub use bindings::lanlah::plugin::parts::{Square, Tone};
pub use bindings::lanlah::plugin::types::Fault;
pub use bindings::lanlah::plugin::{
    chats, clock, files, keep, log, messages, people, settings, shows, voice, votes, web, window,
};
pub use drawing::Drawing;

#[doc(hidden)]
pub use bridge::{Bridge, Place};

/// A plugin. Only [`start`](Self::start) is required, everything else has a default.
///
/// LANlah makes one call at a time. It stops the plugin if a call takes longer than two seconds, or
/// if the start takes longer than ten.
pub trait Plugin: Sized + 'static {
    /// Runs first, when the user adds the plugin and every time LANlah starts.
    ///
    /// # Errors
    ///
    /// If this fails, the plugin doesn't run, and the user sees why.
    fn start() -> Result<Self, String>;

    /// Something has happened. You get the events listed in `hears` in `plugin.toml`.
    fn hear(&mut self, event: Event) {
        let _ = event;
    }

    /// The user has pressed a button or a shortcut, or used a command.
    fn act(&mut self, deed: Deed) {
        let _ = deed;
    }

    /// Draws a panel or the page in the settings.
    fn draw(&mut self, name: &str) -> Drawing {
        let _ = name;
        Drawing::new()
    }

    /// Draws a card.
    fn draw_card(&mut self, card: &Dealt) -> Drawing {
        let _ = card;
        Drawing::new()
    }

    /// The user has pressed something on a card. Returns a step, which LANlah sends to everyone, or
    /// `None` if it would make no sense.
    fn press(&mut self, card: &Dealt, name: &str, value: Option<&str>) -> Option<Vec<u8>> {
        let _ = (card, name, value);
        None
    }

    /// The user is about to send something.
    fn before_sending(&mut self, draft: &Draft) -> Verdict {
        let _ = draft;
        Verdict::Pass
    }

    /// A message is about to be shown for the first time. Returns the text to show instead.
    fn before_showing(&mut self, message: &Shown) -> Option<String> {
        let _ = message;
        None
    }

    /// Creates a noise removal model, or returns `None` if there's none with this name.
    fn noise(model: &str) -> Option<Box<dyn Sound>> {
        let _ = model;
        None
    }

    /// Creates a voice effect, or returns `None` if there's none with this name.
    fn effect(name: &str) -> Option<Box<dyn Sound>> {
        let _ = name;
        None
    }
}

/// Processes a voice.
///
/// This runs separately from the rest of the plugin. It can only read what's in [`keep`], and only
/// while it's being created. See [`voice::renew`].
pub trait Sound {
    /// Processes 480 samples, which is 10 ms of sound. This happens a hundred times a second while
    /// the user is talking, so it has to take less than 4 ms.
    fn run(&mut self, block: &mut [f32]);
}

/// A text in the user's language, or in English if there's no translation.
///
/// ```no_run
/// let title = lanlah_plugin::say(&[("en", "Dice"), ("ar", "نرد")]);
/// ```
#[must_use]
pub fn say<'a>(words: &[(&str, &'a str)]) -> &'a str {
    let language = window::language();
    let of = |wanted: &str| {
        let mut words = words.iter();
        words
            .find(|(language, _)| *language == wanted)
            .map(|(_, text)| *text)
    };
    of(&language).or_else(|| of("en")).unwrap_or_default()
}

/// A random number from 0 up to, but not including, `below`.
#[must_use]
pub fn random(below: u32) -> u32 {
    // Every one of them gets another key, and the first one is really random.
    let number = RandomState::new().hash_one(clock::now());
    (number % u64::from(below.max(1))) as u32
}

/// Shows the user a short note if something didn't work.
pub fn complain<T>(result: Result<T, Fault>) -> Option<T> {
    result
        .inspect_err(|fault| window::say(&fault.explain(), window::Tone::Bad))
        .ok()
}

/// Makes a [`Plugin`] available to LANlah.
#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        const _: () = {
            ::std::thread_local! {
                static PLUGIN: ::std::cell::RefCell<::std::option::Option<$plugin>> =
                    const { ::std::cell::RefCell::new(::std::option::Option::None) };
            }

            struct Here;

            impl $crate::Place for Here {
                type Plugin = $plugin;

                fn with<T>(
                    work: impl ::std::ops::FnOnce(&mut ::std::option::Option<$plugin>) -> T,
                ) -> T {
                    PLUGIN.with_borrow_mut(work)
                }
            }

            type Component = $crate::Bridge<Here>;

    $crate::bindings::export!(Component with_types_in $crate::bindings);
        };
    };
}

/// Writes a debug message to the log.
#[macro_export]
macro_rules! debug {
    ($($words:tt)+) => {
        $crate::log::write($crate::log::Level::Debug, &::std::format!($($words)+))
    };
}

/// Writes something to the log, which the user can read in the details of the plugin.
#[macro_export]
macro_rules! info {
    ($($words:tt)+) => {
        $crate::log::write($crate::log::Level::Info, &::std::format!($($words)+))
    };
}

/// Writes a warning to the log.
#[macro_export]
macro_rules! warning {
    ($($words:tt)+) => {
        $crate::log::write($crate::log::Level::Warning, &::std::format!($($words)+))
    };
}

/// Writes an error to the log.
#[macro_export]
macro_rules! error {
    ($($words:tt)+) => {
        $crate::log::write($crate::log::Level::Error, &::std::format!($($words)+))
    };
}

impl Deed {
    /// The conversation this happened in, or the one that was open.
    #[must_use]
    pub fn chat(&self) -> Option<&str> {
        match &self.spot {
            Spot::Chat(chat) | Spot::Message((chat, _)) => Some(chat),
            Spot::Person((_, chat)) | Spot::Panel((_, chat)) | Spot::Key(chat) => chat.as_deref(),
        }
    }

    /// The message whose menu the user has used.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        match &self.spot {
            Spot::Message((_, message)) => Some(message),
            _ => None,
        }
    }

    /// What was typed after a command, or typed or chosen in a part.
    #[must_use]
    pub fn value(&self) -> &str {
        self.value.as_deref().unwrap_or_default().trim()
    }
}

impl Fault {
    /// Explains the problem in a way you can show to the user.
    #[must_use]
    pub fn explain(&self) -> String {
        match self {
            Self::NotAllowed(need) => format!("This plugin is not allowed to do that: {need}"),
            Self::Unknown => "There is nothing like that".to_owned(),
            Self::Wrong(why) | Self::Failed(why) => why.clone(),
        }
    }
}
