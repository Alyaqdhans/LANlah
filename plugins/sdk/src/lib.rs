//! Write plugins for [LANlah](https://alyaqdhans.github.io/LANlah/) in Rust.
//!
//! A plugin is something that implements [`Plugin`], and [`export!`] hands it over:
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
//! What it can ask for is in modules of their own, such as [`messages`] and [`window`]. Nearly
//! all of it needs something that stands in `plugin.toml` and that the user has to allow. If they
//! have not, the answer is [`Fault::NotAllowed`], and a plugin should go on without it.
//!
//! It is built for `wasm32-wasip2`:
//!
//! ```sh
//! rustup target add wasm32-wasip2
//! cargo build --release --target wasm32-wasip2
//! ```

mod bridge;
mod drawing;

use std::hash::{BuildHasher, RandomState};

/// What the interface consists of, exactly as it is described in WIT. The rest of this crate
/// makes it easier to use.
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

/// Something that adds to LANlah. Only [`start`](Self::start) is needed, everything else has an
/// answer already.
///
/// All of it happens one after the other. Whatever takes longer than two seconds is ended by
/// LANlah, and a start may take ten.
pub trait Plugin: Sized + 'static {
    /// Everything begins with this: when the user adds the plugin, and at every start of LANlah.
    ///
    /// # Errors
    ///
    /// The plugin does not run then, and the user sees why.
    fn start() -> Result<Self, String>;

    /// Something has happened. Which events there are stands behind `hears` in `plugin.toml`.
    fn hear(&mut self, event: Event) {
        let _ = event;
    }

    /// The user has pressed a button or a key, or has written a command.
    fn act(&mut self, deed: Deed) {
        let _ = deed;
    }

    /// Draws a panel, or the page in the settings.
    fn draw(&mut self, name: &str) -> Drawing {
        let _ = name;
        Drawing::new()
    }

    /// Draws a card.
    fn draw_card(&mut self, card: &Dealt) -> Drawing {
        let _ = card;
        Drawing::new()
    }

    /// The user has pressed something on a card. What comes back is a step, which everybody gets
    /// to know. Nothing, if that would make no sense.
    fn press(&mut self, card: &Dealt, name: &str, value: Option<&str>) -> Option<Vec<u8>> {
        let _ = (card, name, value);
        None
    }

    /// The user is about to send something.
    fn before_sending(&mut self, draft: &Draft) -> Verdict {
        let _ = draft;
        Verdict::Pass
    }

    /// Something is about to be shown for the first time. What comes back is shown instead.
    fn before_showing(&mut self, message: &Shown) -> Option<String> {
        let _ = message;
        None
    }

    /// Prepares a model that removes noise. Nothing if there is none with this name.
    fn noise(model: &str) -> Option<Box<dyn Sound>> {
        let _ = model;
        None
    }

    /// Prepares an effect for the voice of the user. Nothing if there is none with this name.
    fn effect(name: &str) -> Option<Box<dyn Sound>> {
        let _ = name;
        None
    }
}

/// Something that works on a voice.
///
/// This has nothing to do with the plugin that runs next to it, except that it can read what that
/// one has put into [`keep`] while it is made. See [`voice::renew`].
pub trait Sound {
    /// Works on 480 samples, which are 10 ms. This happens a hundred times a second while
    /// somebody talks, so it has to be done in less than 4 ms.
    fn run(&mut self, block: &mut [f32]);
}

/// Says something in the language of the user, or in English if nobody has translated it.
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

/// Shows a short note if something did not work.
pub fn complain<T>(result: Result<T, Fault>) -> Option<T> {
    result
        .inspect_err(|fault| window::say(&fault.explain(), window::Tone::Bad))
        .ok()
}

/// Hands a [`Plugin`] over to LANlah.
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

/// Writes something down that only helps while the plugin is made.
#[macro_export]
macro_rules! debug {
    ($($words:tt)+) => {
        $crate::log::write($crate::log::Level::Debug, &::std::format!($($words)+))
    };
}

/// Writes something down that the user can read in the details of the plugin.
#[macro_export]
macro_rules! info {
    ($($words:tt)+) => {
        $crate::log::write($crate::log::Level::Info, &::std::format!($($words)+))
    };
}

/// Writes down that something is not as it should be.
#[macro_export]
macro_rules! warning {
    ($($words:tt)+) => {
        $crate::log::write($crate::log::Level::Warning, &::std::format!($($words)+))
    };
}

/// Writes down that something did not work.
#[macro_export]
macro_rules! error {
    ($($words:tt)+) => {
        $crate::log::write($crate::log::Level::Error, &::std::format!($($words)+))
    };
}

impl Deed {
    /// The conversation in which the user has pressed something, or which was open then.
    #[must_use]
    pub fn chat(&self) -> Option<&str> {
        match &self.spot {
            Spot::Chat(chat) | Spot::Message((chat, _)) => Some(chat),
            Spot::Person((_, chat)) => chat.as_deref(),
            Spot::Window | Spot::Panel(_) => None,
        }
    }

    /// The message on which the user has pressed something.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        match &self.spot {
            Spot::Message((_, message)) => Some(message),
            _ => None,
        }
    }

    /// What was written behind a command, or chosen or written in a part.
    #[must_use]
    pub fn value(&self) -> &str {
        self.value.as_deref().unwrap_or_default().trim()
    }
}

impl Fault {
    /// Says it in a way that can be shown to the user.
    #[must_use]
    pub fn explain(&self) -> String {
        match self {
            Self::NotAllowed(need) => format!("This plugin is not allowed to do that: {need}"),
            Self::Unknown => "There is nothing like that".to_owned(),
            Self::Wrong(why) | Self::Failed(why) => why.clone(),
        }
    }
}
