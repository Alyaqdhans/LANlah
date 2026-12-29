//! What a plugin says about itself, in its `plugin.toml`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use lanlah_engine::settings::Chord;
use lanlah_engine::wire::card::is_plugin_name;
use serde::{Deserialize, Serialize};

use crate::needs::Need;

/// The version of the interface that this LANlah offers. Older ones are still offered as well.
pub const INTERFACE: &str = "0.8";
/// Most buttons, commands and so on, each.
const MAX_ITEMS: usize = 32;
/// Longest label, in characters.
const MAX_LABEL: usize = 48;
/// Longest explanation.
const MAX_ABOUT: usize = 400;
/// What a plugin gets if it does not say anything, in MiB.
const USUAL_MEMORY: u32 = 64;
/// The most that it can ask for.
const MAX_MEMORY: u32 = 512;
/// Most pictures of one plugin.
const MAX_PICTURES: usize = 6;

/// The same words in several languages. English has to be among them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Words {
    /// Only in English.
    English(String),
    /// By the code of the language, such as `en` or `ar`.
    Several(BTreeMap<String, String>),
}

impl Words {
    /// In this language, or in English.
    #[must_use]
    pub fn say(&self, language: &str) -> &str {
        match self {
            Self::English(text) => text,
            Self::Several(all) => {
                let own = all.get(language).filter(|text| !text.trim().is_empty());
                own.or_else(|| all.get("en")).map_or("", String::as_str)
            }
        }
    }

    fn check(&self, what: &str, longest: usize) -> Result<(), String> {
        let is_fine = |text: &str| {
            !text.trim().is_empty()
                && text.chars().nth(longest).is_none()
                && !text.chars().any(char::is_control)
        };
        let is_sound = match self {
            Self::English(text) => is_fine(text),
            Self::Several(all) => {
                all.contains_key("en") && all.len() <= 64 && all.values().all(|text| is_fine(text))
            }
        };
        is_sound
            .then_some(())
            .ok_or_else(|| format!("{what} needs between 1 and {longest} characters in English"))
    }
}

/// Where a button is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Where {
    /// In the menu of a message.
    Message,
    /// In the menu of somebody.
    Person,
    /// In the menu of a conversation.
    Chat,
    /// Where one writes.
    Writing,
}

/// Something to press.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    /// Comes back in `act`.
    pub name: String,
    /// What it says.
    pub label: Words,
    /// Where it is.
    pub at: Where,
    /// One of the icons of LANlah, by its name.
    #[serde(default)]
    pub icon: Option<String>,
}

/// Something that begins with `/` where one writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// What stands behind the `/`, and comes back in `act`.
    pub name: String,
    /// What it does.
    pub about: Words,
    /// What can be written behind it, for example `2d6`.
    #[serde(default)]
    pub takes: Option<Words>,
}

/// Something that the plugin draws: a panel, or a page in the settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    /// Comes back in `draw`.
    pub name: String,
    /// Its title.
    pub label: Words,
    /// One of the icons of LANlah, by its name.
    #[serde(default)]
    pub icon: Option<String>,
}

/// A key that the plugin would like to have. The user chooses it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    /// Comes back in `act`.
    pub name: String,
    /// What it does.
    pub label: Words,
    /// What it suggests, for example `Control+Shift+KeyD`. Nothing listens to that until the
    /// user takes it, because it would hear of it no matter what they do.
    #[serde(default)]
    pub usual: Option<Chord>,
}

/// A new kind of messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardKind {
    /// Comes back in `draw`.
    pub name: String,
    /// What it is called.
    pub label: Words,
}

/// Something for voices: a model that removes noise, or an effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// Goes to the constructor.
    pub name: String,
    /// What it is called.
    pub label: Words,
    /// What is good about it.
    #[serde(default)]
    pub about: Option<Words>,
}

/// Something that is only a file: colours, sounds or a language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// How it is known in the settings.
    pub name: String,
    /// What it is called. A language is called what it calls itself.
    pub label: Words,
    /// Where it is in the package: a file, or a folder with all sounds.
    pub file: String,
}

/// Fonts that take the place of ours. Several files of the same kind are the weights of one font,
/// and whatever is not there stays as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fonts {
    /// How they are known in the settings.
    pub name: String,
    /// What they are called.
    pub label: Words,
    /// For everything that is read.
    #[serde(default)]
    pub text: Vec<String>,
    /// For names and titles.
    #[serde(default)]
    pub display: Vec<String>,
    /// For code, where all letters are equally wide.
    #[serde(default)]
    pub code: Vec<String>,
}

/// What a plugin looks like, for its page in the public list. The package does without it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    /// Where it is, seen from the folder of the plugin.
    pub file: String,
    /// What it shows, for whoever cannot see it.
    pub about: Words,
}

impl Picture {
    fn is_sound(&self) -> bool {
        let path = Path::new(&self.file);
        let is_known = path.extension().is_some_and(|ending| {
            ["png", "jpg", "jpeg", "webp", "avif"]
                .iter()
                .any(|known| ending.eq_ignore_ascii_case(known))
        });
        is_known
            && path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
    }
}

/// How the code of a plugin is made. Only whoever writes it needs that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// Where the result is, seen from the folder of the plugin.
    pub code: String,
    /// What to run in there for that.
    #[serde(default)]
    pub run: Option<String>,
}

/// What a plugin says about itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Manifest {
    /// How it is called everywhere: small letters, digits and hyphens.
    pub id: String,
    /// Three numbers.
    pub version: String,
    /// The version of the interface that it was made for, see [`INTERFACE`].
    pub interface: String,
    /// What people call it.
    pub name: Words,
    /// What it is good for, in one or two sentences.
    pub about: Words,
    /// One of the icons of LANlah, by its name.
    #[serde(default)]
    pub icon: Option<String>,
    /// Who has made it, as they want to be called.
    pub author: String,
    /// The licence, as an SPDX expression.
    pub license: String,
    /// Where its source is.
    #[serde(default)]
    pub source: Option<String>,
    /// What it looks like.
    #[serde(default)]
    pub picture: Vec<Picture>,
    /// How its code is made, if it is not `plugin.wasm` in the same folder.
    #[serde(default)]
    pub build: Option<Build>,
    /// How much memory it may have, in MiB.
    #[serde(default)]
    pub memory: Option<u32>,
    /// What it wants to hear of: `messages`, `people`, `chats`, `voice`, `shows`, `files` and
    /// `settings`.
    #[serde(default)]
    pub hears: BTreeSet<Topic>,
    /// The servers that it talks to, for example `api.example.org`.
    #[serde(default)]
    pub web: BTreeSet<String>,
    /// What it needs, each with the reason for it.
    #[serde(default)]
    pub needs: BTreeMap<Need, Words>,
    /// Buttons in menus.
    #[serde(default)]
    pub button: Vec<Button>,
    /// Commands that begin with `/`.
    #[serde(default)]
    pub command: Vec<Command>,
    /// Panels that it can open.
    #[serde(default)]
    pub panel: Vec<Panel>,
    /// Its page in the settings, if it has one.
    #[serde(default)]
    pub page: Option<Panel>,
    /// Keys.
    #[serde(default)]
    pub key: Vec<Key>,
    /// New kinds of messages.
    #[serde(default)]
    pub card: Vec<CardKind>,
    /// Models that remove noise.
    #[serde(default)]
    pub noise: Vec<Model>,
    /// Effects for the voice of the user.
    #[serde(default)]
    pub effect: Vec<Model>,
    /// Colours.
    #[serde(default)]
    pub colours: Vec<Look>,
    /// Fonts.
    #[serde(default)]
    pub fonts: Vec<Fonts>,
    /// Sounds.
    #[serde(default)]
    pub sounds: Vec<Look>,
    /// Languages.
    #[serde(default)]
    pub language: Vec<Look>,
}

/// Something that a plugin or a program can hear of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Topic {
    /// Needs [`Need::Read`].
    Messages,
    /// Needs [`Need::People`].
    People,
    /// Needs [`Need::Chats`].
    Chats,
    /// Needs [`Need::Voice`].
    Voice,
    /// Needs [`Need::Shows`].
    Shows,
    /// Needs [`Need::Files`].
    Files,
    /// Needs [`Need::Settings`].
    Settings,
}

impl Topic {
    /// What the user has to allow for that.
    #[must_use]
    pub const fn needs(self) -> Need {
        match self {
            Self::Messages => Need::Read,
            Self::People => Need::People,
            Self::Chats => Need::Chats,
            Self::Voice => Need::Voice,
            Self::Shows => Need::Shows,
            Self::Files => Need::Files,
            Self::Settings => Need::Settings,
        }
    }
}

/// Three numbers, the first one being the most important.
#[must_use]
pub fn version(text: &str) -> Option<[u32; 3]> {
    let mut numbers = text.split('.').map(|part| {
        let is_plain = (1..=6).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
        is_plain.then(|| part.parse().ok())?
    });
    let version = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(version)
}

/// Whether this can be the name of a server: no address, no path, no star.
fn is_server(name: &str) -> bool {
    let is_part = |part: &str| {
        (1..=63).contains(&part.len())
            && !part.starts_with('-')
            && !part.ends_with('-')
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(is_part)
        // The last part of a name is never a number, but that of an address is.
        && name.rsplit('.').next().is_some_and(|last| !last.bytes().all(|b| b.is_ascii_digit()))
}

impl Manifest {
    /// Reads and checks it.
    ///
    /// # Errors
    ///
    /// Says in English what is wrong. The author of a plugin reads that.
    pub fn read(text: &str) -> Result<Self, String> {
        let manifest: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        manifest.check()?;
        Ok(manifest)
    }

    /// How much memory it gets, in bytes.
    #[must_use]
    pub fn memory(&self) -> usize {
        (self.memory.unwrap_or(USUAL_MEMORY) as usize) << 20
    }

    fn check(&self) -> Result<(), String> {
        let ensure = |is_fine: bool, why: &str| is_fine.then_some(()).ok_or(why.to_owned());
        ensure(
            is_plugin_name(&self.id),
            "id: small letters, digits and hyphens, up to 40",
        )?;
        ensure(
            version(&self.version).is_some(),
            "version: three numbers, such as 1.0.0",
        )?;
        ensure(
            self.interface == INTERFACE,
            "interface: this LANlah only knows 0.8",
        )?;
        self.name.check("name", MAX_LABEL)?;
        self.about.check("about", MAX_ABOUT)?;
        let is_short =
            |text: &str| !text.trim().is_empty() && text.chars().nth(MAX_LABEL).is_none();
        ensure(is_short(&self.author), "author: up to 48 characters")?;
        ensure(is_short(&self.license), "license: an SPDX expression")?;
        let is_page = |page: &String| page.starts_with("https://") && page.len() <= 300;
        ensure(
            self.source.as_ref().is_none_or(is_page),
            "source: begins with https://",
        )?;
        ensure(
            self.memory
                .is_none_or(|memory| (1..=MAX_MEMORY).contains(&memory)),
            "memory: between 1 and 512",
        )?;
        let is_near = |build: &Build| {
            let path = Path::new(&build.code);
            !build.code.is_empty() && path.is_relative()
        };
        ensure(
            self.build.as_ref().is_none_or(is_near),
            "build.code: a path from the folder of the plugin",
        )?;
        ensure(
            self.picture.len() <= MAX_PICTURES,
            "picture: at most 6 of them",
        )?;
        for picture in &self.picture {
            ensure(
                picture.is_sound(),
                "picture.file: a PNG, JPEG, WebP or AVIF in the folder of the plugin",
            )?;
            picture.about.check("picture.about", MAX_ABOUT)?;
        }
        for (need, why) in &self.needs {
            why.check(&format!("needs.{need}"), MAX_ABOUT)?;
        }
        for topic in &self.hears {
            let need = topic.needs();
            if !self.needs.contains_key(&need) {
                return Err(format!("hears: {topic:?} needs `{need}`"));
            }
        }
        ensure(
            self.web.len() <= MAX_ITEMS && self.web.iter().all(|name| is_server(name)),
            "web: names of servers, such as api.example.org",
        )?;
        ensure(
            self.web.is_empty() != self.needs.contains_key(&Need::Web),
            "web: whoever names servers needs `web`, and the other way round",
        )?;
        let works_on_voices = !self.noise.is_empty() || !self.effect.is_empty();
        ensure(
            !works_on_voices || self.needs.contains_key(&Need::OwnVoice),
            "noise and effect: they need `own-voice`",
        )?;
        self.check_items()
    }

    fn check_items(&self) -> Result<(), String> {
        let all: [(&str, Vec<(&str, &Words)>); 12] = [
            (
                "button",
                self.button.iter().map(|b| (&*b.name, &b.label)).collect(),
            ),
            (
                "command",
                self.command.iter().map(|c| (&*c.name, &c.about)).collect(),
            ),
            (
                "panel",
                self.panel.iter().map(|p| (&*p.name, &p.label)).collect(),
            ),
            (
                "page",
                self.page.iter().map(|p| (&*p.name, &p.label)).collect(),
            ),
            (
                "key",
                self.key.iter().map(|k| (&*k.name, &k.label)).collect(),
            ),
            (
                "card",
                self.card.iter().map(|c| (&*c.name, &c.label)).collect(),
            ),
            (
                "noise",
                self.noise.iter().map(|m| (&*m.name, &m.label)).collect(),
            ),
            (
                "effect",
                self.effect.iter().map(|m| (&*m.name, &m.label)).collect(),
            ),
            (
                "colours",
                self.colours.iter().map(|l| (&*l.name, &l.label)).collect(),
            ),
            (
                "fonts",
                self.fonts.iter().map(|f| (&*f.name, &f.label)).collect(),
            ),
            (
                "sounds",
                self.sounds.iter().map(|l| (&*l.name, &l.label)).collect(),
            ),
            (
                "language",
                self.language.iter().map(|l| (&*l.name, &l.label)).collect(),
            ),
        ];
        for (what, items) in all {
            if items.len() > MAX_ITEMS {
                return Err(format!("{what}: at most {MAX_ITEMS}"));
            }
            let mut seen = BTreeSet::new();
            for (name, label) in items {
                if !is_plugin_name(name) || !seen.insert(name) {
                    return Err(format!(
                        "{what}: `{name}` is not a name, or there are two of it"
                    ));
                }
                label.check(&format!("{what}.{name}"), MAX_ABOUT)?;
            }
        }
        Ok(())
    }

    /// Whether it consists of files only, so that nothing of it ever runs.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.needs.is_empty()
            && self.hears.is_empty()
            && self.button.is_empty()
            && self.command.is_empty()
            && self.panel.is_empty()
            && self.page.is_none()
            && self.key.is_empty()
            && self.card.is_empty()
            && self.noise.is_empty()
            && self.effect.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DICE: &str = r#"
id = "dice"
version = "1.2.0"
interface = "0.8"
name = { en = "Dice", ar = "نرد" }
about = "Rolls dice for everybody to see"
author = "Rayan"
license = "GPL-3.0-or-later"
hears = ["messages"]

[needs]
read = "To see who asks for a roll"
write = { en = "To answer" }

[[command]]
name = "roll"
about = "Rolls dice"
takes = "2d6"

[[button]]
name = "again"
label = "Roll again"
at = "message"
"#;

    #[test]
    fn a_manifest_says_everything_about_a_plugin() {
        let dice = Manifest::read(DICE).unwrap();
        assert_eq!((dice.name.say("ar"), dice.name.say("fr")), ("نرد", "Dice"));
        assert_eq!(dice.needs[&Need::Write].say("ar"), "To answer");
        assert_eq!(dice.memory(), 64 << 20);
        assert!(!dice.is_plain());
        assert_eq!(dice.button[0].at, Where::Message);
    }

    #[test]
    fn mistakes_are_explained() {
        for (from, to, why) in [
            ("id = \"dice\"", "id = \"Dice!\"", "id"),
            ("1.2.0", "1.2", "version"),
            ("interface = \"0.8\"", "interface = \"9.0\"", "interface"),
            ("read = \"To see who asks for a roll\"", "", "hears"),
            ("en = \"Dice\", ", "", "name"),
            ("name = \"roll\"", "name = \"two words\"", "command"),
            ("[needs]", "colour = 1\n[needs]", "colour"),
            ("hears", "memory = 5000\nhears", "memory"),
            ("hears", "web = [\"example.org\"]\nhears", "web"),
            (
                "[needs]",
                "[[picture]]\nfile = \"../dice.png\"\nabout = \"Dice\"\n[needs]",
                "picture.file",
            ),
            (
                "[needs]",
                "[[picture]]\nfile = \"dice.exe\"\nabout = \"Dice\"\n[needs]",
                "picture.file",
            ),
            (
                "[needs]",
                "[[picture]]\nfile = \"a/dice.png\"\nabout = \" \"\n[needs]",
                "picture.about",
            ),
        ] {
            let text = DICE.replacen(from, to, 1);
            let error = Manifest::read(&text).unwrap_err();
            assert!(error.contains(why), "{why}: {error}");
        }
    }

    #[test]
    fn only_names_are_servers() {
        for good in [
            "example.org",
            "api.v2.example-1.com",
            "xn--mgbh0fb.xn--kgbechtv",
        ] {
            assert!(is_server(good), "{good}");
        }
        for bad in [
            "",
            "localhost",
            "192.168.1.1",
            "https://example.org",
            "example.org/x",
            "*.example.org",
            "Example.org",
            "example.org:8080",
            "-a.org",
            "a..org",
        ] {
            assert!(!is_server(bad), "{bad}");
        }
    }

    #[test]
    fn versions_have_three_numbers() {
        assert_eq!(version("1.20.3"), Some([1, 20, 3]));
        for bad in ["1.2", "1.2.3.4", "1.2.x", "1..2", "", "1.2.-3", "1.2.3 "] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert!(version("1.10.0") > version("1.9.9"));
    }
}
