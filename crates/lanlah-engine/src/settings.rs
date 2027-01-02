//! Everything the user can configure.
//!
//! The settings are stored as TOML, one table per page of the settings window.
//! Each table is read on its own: a value this version does not understand only
//! resets its own table.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

pub use lanlah_keys::{Chord, Key, Modifiers};
use lanlah_net::{CONNECTION_PORT, DISCOVERY_PORT};
use lanlah_store::{Keep, Wishes};
use lanlah_video::Fidelity;
use lanlah_wire::card::{BadPluginId, PluginId, is_plugin_name};
pub use lanlah_wire::control::Style;
use lanlah_wire::id::PeerId;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Everything the user can configure.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How the user presents themselves.
    pub profile: Profile,
    /// How the window looks.
    pub appearance: Appearance,
    /// How conversations behave.
    pub chat: Chat,
    /// What the user is told about while they do something else.
    pub notices: Notices,
    /// How voices are recorded and played.
    pub voice: Voice,
    /// Keys that work while something else is in front.
    pub keys: Keys,
    /// How good it is what others see of the own screen.
    pub show: Show,
    /// How files are sent and received.
    pub files: Files,
    /// How the window is drawn.
    pub graphics: Graphics,
    /// How other people are found.
    pub network: Network,
    /// What is kept on this computer.
    pub storage: Storage,
    /// How LANlah gets along with the rest of the desktop.
    pub desktop: Desktop,
    /// How the user learns about newer versions.
    pub versions: Versions,
    /// Where plugins come from.
    pub plugins: Plugins,
}

/// Something out of a plugin that takes the place of what LANlah brings along, such as a model
/// that removes noise.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Made {
    /// Where it comes from.
    pub plugin: PluginId,
    /// What the plugin calls it.
    pub name: String,
}

impl fmt::Display for Made {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.plugin, self.name)
    }
}

impl From<Made> for String {
    fn from(made: Made) -> Self {
        made.to_string()
    }
}

impl TryFrom<String> for Made {
    type Error = BadPluginId;

    fn try_from(text: String) -> Result<Self, BadPluginId> {
        let (plugin, name) = text.split_once('/').ok_or(BadPluginId)?;
        let plugin = plugin.parse()?;
        is_plugin_name(name)
            .then(|| Self {
                plugin,
                name: name.to_owned(),
            })
            .ok_or(BadPluginId)
    }
}

/// How the user presents themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Display name. Empty until the user has introduced themselves.
    pub name: String,
    /// Free text about the user.
    pub about: String,
}

/// Light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    /// Follow the operating system.
    #[default]
    System,
    /// Dark text on a light background.
    Light,
    /// Light text on a dark background.
    Dark,
}

/// What everything is written on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sheet {
    /// The green that copper turns with age.
    #[default]
    Verdigris,
    /// A trace of blue.
    Night,
    /// A trace of brown.
    Umber,
    /// No colour at all.
    Graphite,
    /// Black by night, so that the pixels of many screens are off, and white by day.
    Black,
}

impl Sheet {
    /// All sheets, in the order they are offered.
    pub const ALL: [Self; 5] = [
        Self::Verdigris,
        Self::Night,
        Self::Umber,
        Self::Graphite,
        Self::Black,
    ];
}

/// The colour of the line, which is the only one there is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wire {
    /// What the wires in a network cable are made of.
    #[default]
    Copper,
    /// The same colour as the text.
    Silver,
    /// Yellow.
    Brass,
    /// Blue.
    Cobalt,
    /// Green.
    Jade,
    /// Red, with some blue.
    Rose,
    /// Between green and blue.
    Turquoise,
    /// A light blue.
    Sky,
    /// Between yellow and green.
    Olive,
    /// Brown, with some red.
    Clay,
    /// Between blue and red.
    Purple,
    /// The one that belongs to [`Appearance::colours`].
    Added,
}

impl Wire {
    /// All of our own colours, in the order they are offered.
    pub const ALL: [Self; 11] = [
        Self::Copper,
        Self::Brass,
        Self::Olive,
        Self::Jade,
        Self::Turquoise,
        Self::Sky,
        Self::Cobalt,
        Self::Purple,
        Self::Rose,
        Self::Clay,
        Self::Silver,
    ];

    /// What others are told about it. Colours that somebody has made are only known to those who
    /// have them, so that counts as the usual one.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Copper | Self::Added => 0,
            Self::Silver => 1,
            Self::Brass => 2,
            Self::Cobalt => 3,
            Self::Jade => 4,
            Self::Rose => 5,
            Self::Turquoise => 6,
            Self::Sky => 7,
            Self::Olive => 8,
            Self::Clay => 9,
            Self::Purple => 10,
        }
    }

    /// The colour with a number, unless it comes from a later version.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|wire| wire.number() == number)
    }
}

/// Language of the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    /// Follow the operating system.
    #[default]
    System,
    /// English, left to right.
    English,
    /// Arabic, right to left.
    Arabic,
}

/// How times of day are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Clock {
    /// 8:05 PM.
    #[default]
    TwelveHours,
    /// 20:05.
    TwentyFourHours,
}

/// How much space messages take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Density {
    /// Large letters and generous spacing.
    #[default]
    Comfortable,
    /// More messages on screen.
    Compact,
}

/// How the window looks.
#[expect(
    clippy::struct_excessive_bools,
    reason = "they do not depend on each other"
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// Light or dark.
    pub theme: Theme,
    /// What everything is written on.
    pub sheet: Sheet,
    /// The colour of the line.
    pub wire: Wire,
    /// Colours of a plugin, which take the place of `sheet`.
    pub colours: Option<Made>,
    /// Fonts of a plugin.
    pub fonts: Option<Made>,
    /// Language of the interface.
    pub language: Language,
    /// A language of a plugin, which takes the place of `language`.
    pub translation: Option<Made>,
    /// Size of everything, in percent.
    pub scale: u16,
    /// How much space messages take.
    pub density: Density,
    /// How times of day are written.
    pub clock: Clock,
    /// Let things glide instead of arriving at once.
    pub motion: bool,
    /// Let one line draw the window when LANlah starts. That needs `motion` as well.
    pub opening: bool,
    /// Show the logo until the window is there. Only Windows needs that.
    pub splash: bool,
    /// Show everything that is technical from the start, and not only when somebody asks.
    pub details: bool,
}

impl Appearance {
    /// Sizes that are offered, in percent.
    pub const SCALES: std::ops::RangeInclusive<u16> = 75..=175;
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            sheet: Sheet::default(),
            wire: Wire::default(),
            colours: None,
            fonts: None,
            language: Language::default(),
            translation: None,
            scale: 100,
            density: Density::default(),
            clock: Clock::default(),
            motion: true,
            opening: true,
            splash: true,
            details: false,
        }
    }
}

/// How conversations behave.
#[expect(
    clippy::struct_excessive_bools,
    reason = "they do not depend on each other"
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chat {
    /// Enter sends the message; otherwise it starts a new line and Ctrl+Enter
    /// sends.
    pub enter_sends: bool,
    /// Let others know when their messages have been read.
    pub read_receipts: bool,
    /// Let others know when the user is writing.
    pub typing_notices: bool,
    /// Controls for bold text, lists and so on are above the text being written.
    pub controls: bool,
    /// Groups are folded up in the list.
    pub groups_folded: bool,
    /// Private conversations are folded up in the list.
    pub people_folded: bool,
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            enter_sends: true,
            read_receipts: true,
            typing_notices: true,
            controls: false,
            groups_folded: false,
            people_folded: false,
        }
    }
}

/// How much a notification says about a message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wording {
    /// Who has written it, and what it says.
    #[default]
    Everything,
    /// Who has written it.
    Sender,
    /// That there is one.
    Nothing,
}

/// What the user is told about while they do something else.
#[expect(clippy::struct_excessive_bools, reason = "every one is a switch")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notices {
    /// Somebody has written something.
    pub messages: bool,
    /// Somebody calls, or has called in vain.
    pub calls: bool,
    /// Somebody is the first one in the voice of a group.
    pub voices: bool,
    /// Files were saved or asked for, a vote is over, or there is trouble.
    pub others: bool,
    /// How much they say about a message.
    pub wording: Wording,
    /// Whether they can be heard as well.
    pub sound: bool,
}

impl Default for Notices {
    fn default() -> Self {
        Self {
            messages: true,
            calls: true,
            voices: true,
            others: true,
            wording: Wording::default(),
            sound: true,
        }
    }
}

/// How LANlah gets along with the rest of the desktop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desktop {
    /// Whether everything goes on when the window is closed, or `None` to do that wherever
    /// there is an icon to come back with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stays: Option<bool>,
    /// Whether there is an icon next to the clock.
    pub icon: bool,
    /// Whether there is no window at first when LANlah starts together with the computer.
    pub hidden: bool,
    /// Whether other programs on this computer can ask for something.
    pub programs: bool,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            stays: None,
            icon: true,
            hidden: true,
            programs: false,
        }
    }
}

/// Where plugins come from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plugins {
    /// Whether to ask the website of the project for the list of plugins, once a day and when the
    /// user looks at it.
    pub online: bool,
    /// Whether to take that list from people nearby, and to pass it on to them.
    pub nearby: bool,
}

impl Default for Plugins {
    fn default() -> Self {
        Self {
            // LANlah asks nobody on the internet for anything by itself.
            online: false,
            nearby: true,
        }
    }
}

/// How the user learns about newer versions of LANlah.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Versions {
    /// Whether to tell them that somebody else has one already.
    pub nearby: bool,
    /// Whether to ask the project on the internet at every start and once a day. Versions before
    /// 1.0.1 called this `online`, and did not do it unless somebody wanted that.
    pub checks: bool,
    /// The newest version that the user does not want to hear about, or nothing.
    pub skipped: String,
}

impl Default for Versions {
    fn default() -> Self {
        Self {
            nearby: true,
            checks: true,
            skipped: String::new(),
        }
    }
}

/// Which files are fetched as soon as somebody sends them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fetch {
    /// All of them.
    #[default]
    Everything,
    /// Pictures.
    Pictures,
    /// None.
    Nothing,
}

/// How files are sent and received.
#[expect(clippy::struct_excessive_bools, reason = "every one is a switch")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Files {
    /// Mebibytes that everything may take which LANlah keeps by itself.
    pub room: u32,
    /// From how many mebibytes on a file is only sent once, unless a group has agreed on
    /// something else.
    pub large: u32,
    /// Which files are fetched without asking. Large ones are not among them.
    pub fetch: Fetch,
    /// Whether films are among them. Otherwise, they come while they are watched.
    pub fetch_films: bool,
    /// Mebibytes that may be left of films that were only watched. Nothing of that stays for longer
    /// than a day.
    pub film_room: u32,
    /// Whether large files are fetched without asking as well.
    pub fetch_large: bool,
    /// Mebibytes that large files may take. Beyond that, LANlah asks.
    pub large_room: u32,
    /// The folder for downloads, or `None` for the usual one.
    pub folder: Option<PathBuf>,
    /// Whether to ask every time where something is saved.
    pub choose: bool,
    /// Whether whoever has missed a large file gets it as soon as they ask for it.
    pub give: bool,
    /// Megabits per second for sending at most. Zero is no limit.
    pub upload: u16,
    /// Megabits per second for receiving at most. Zero is no limit.
    pub download: u16,
    /// Whether the details of files are open as long as nobody closes them.
    pub details: bool,
}

impl Files {
    /// Limits that are offered for what LANlah keeps by itself, in mebibytes.
    pub const ROOMS: [u32; 6] = [1 << 10, 2 << 10, 5 << 10, 10 << 10, 20 << 10, 50 << 10];
    /// Limits that are offered for large files, in mebibytes.
    pub const LARGE_ROOMS: [u32; 6] = [10 << 10, 25 << 10, 50 << 10, 100 << 10, 250 << 10, 1 << 20];
    /// Limits that are offered for films that were only watched, in mebibytes.
    pub const FILM_ROOMS: [u32; 6] = [512, 1 << 10, 2 << 10, 5 << 10, 10 << 10, 25 << 10];
    /// Sizes that are offered from which on a file is large, in mebibytes.
    pub const LARGE: [u32; 6] = [10, 25, 50, 100, 250, 500];
    /// Speeds that are offered, in megabits per second.
    pub const SPEEDS: [u16; 8] = [0, 1, 2, 5, 10, 25, 50, 100];

    /// Puts values that make no sense back into their limits.
    fn restrain(&mut self) {
        self.large = self.large.max(1);
    }
}

impl Default for Files {
    fn default() -> Self {
        Self {
            room: 5 << 10,
            large: 100,
            fetch: Fetch::default(),
            fetch_films: false,
            film_room: 2 << 10,
            fetch_large: false,
            large_room: 50 << 10,
            folder: None,
            choose: false,
            give: false,
            upload: 0,
            download: 0,
            details: false,
        }
    }
}

/// What is kept on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Storage {
    /// For how long messages are kept, whatever others want. Without this, groups decide
    /// for themselves, and everything else is kept for a year.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep: Option<Keep>,
    /// Whether the [last messages](lanlah_store::LAST) of a conversation stay, however old they
    /// are. Groups can still decide that they do not.
    pub keep_last: bool,
}

impl Default for Storage {
    fn default() -> Self {
        let Wishes { keep, keep_last } = Wishes::default();
        Self { keep, keep_last }
    }
}

impl Storage {
    pub(crate) const fn to_wishes(self) -> Wishes {
        let Self { keep, keep_last } = self;
        Wishes { keep, keep_last }
    }
}

/// Which noise is removed from the own voice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Noise {
    /// None.
    Kept,
    /// Steady noise such as fans.
    #[serde(rename = "hum")]
    Steady,
    /// Most of what is not a voice, with next to no work.
    Most,
    /// Everything that is not a voice.
    ///
    /// Before version 0.6.0, nobody had to choose [`Noise::Steady`] to get it, and this was
    /// not there yet.
    #[default]
    #[serde(alias = "steady")]
    Everything,
    /// Whatever the [model](Voice::model) of a plugin removes. If it does not get along,
    /// LANlah removes everything by itself.
    Added,
}

/// When others hear the microphone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Activation {
    /// While the user talks.
    #[default]
    Voice,
    /// While a key is held.
    Key,
    /// Always.
    Always,
}

/// How voices are recorded and played.
#[expect(clippy::struct_excessive_bools, reason = "every one is a switch")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    /// The microphone, or `None` for the one the system uses.
    pub microphone: Option<String>,
    /// The speakers, or `None` for the ones the system uses.
    pub speakers: Option<String>,
    /// Volume of the microphone, in percent.
    pub gain: u16,
    /// Volume of everybody else, in percent.
    pub volume: u16,
    /// When others hear the microphone.
    pub activation: Activation,
    /// How loud the user has to be to be heard, in decibels below the loudest
    /// possible sound. Without it, LANlah listens for a voice.
    pub threshold: Option<i8>,
    /// The keys that are held to talk.
    pub key: Chord,
    /// Remove what comes out of the speakers.
    pub echo: bool,
    /// Which noise is removed.
    pub noise: Noise,
    /// Which noise is removed once the user does not want to keep it any more.
    pub usual_noise: Noise,
    /// The model of a plugin that removes it for [`Noise::Added`].
    pub model: Option<Made>,
    /// What a plugin does to the voice of the user once the noise is gone.
    pub effect: Option<Made>,
    /// Sounds of a plugin, for calls and for whoever comes and goes.
    pub sounds: Option<Made>,
    /// Let the user hear that they have switched something on or off, such as the microphone.
    pub clicks: bool,
    /// Even out how loud the user is.
    pub level: bool,
    /// Kilobits per second of the own voice.
    pub bitrate: u16,
    /// Whether whoever has a weak connection gets a lighter voice.
    pub adapts: bool,
    /// Length of a packet, in milliseconds.
    pub packet: u8,
    /// Milliseconds for which voices are held back at least, or `None` for as
    /// few as possible.
    pub buffer: Option<u16>,
}

impl Voice {
    /// Volumes that are offered, in percent.
    pub const VOLUMES: std::ops::RangeInclusive<u16> = 0..=200;
    /// Thresholds that are offered, in decibels.
    pub const THRESHOLDS: std::ops::RangeInclusive<i8> = -70..=-10;
    /// Bitrates that are offered, in kilobits per second.
    pub const BITRATES: [u16; 6] = [16, 24, 32, 64, 96, 128];
    /// Lengths of packets that are offered, in milliseconds.
    pub const PACKETS: [u8; 4] = [10, 20, 40, 60];
    /// Buffers that are offered, in milliseconds.
    pub const BUFFERS: std::ops::RangeInclusive<u16> = 0..=300;

    /// Changes which noise is removed.
    pub fn set_noise(&mut self, noise: Noise) {
        if self.noise != Noise::Kept {
            self.usual_noise = self.noise;
        }
        self.noise = noise;
    }

    /// Keeps all noise, or removes as much of it again as before.
    pub fn keep_noise(&mut self, is_kept: bool) {
        self.set_noise(if is_kept {
            Noise::Kept
        } else {
            self.usual_noise
        });
    }

    /// Puts values that make no sense back into their limits.
    fn restrain(&mut self) {
        if self.usual_noise == Noise::Kept {
            self.usual_noise = Noise::default();
        }
        let volumes = Self::VOLUMES;
        self.gain = self.gain.clamp(*volumes.start(), *volumes.end());
        self.volume = self.volume.clamp(*volumes.start(), *volumes.end());
        self.bitrate = self.bitrate.clamp(8, 256);
        let (thresholds, buffers) = (Self::THRESHOLDS, Self::BUFFERS);
        self.threshold = self
            .threshold
            .map(|value| value.clamp(*thresholds.start(), *thresholds.end()));
        self.buffer = self
            .buffer
            .map(|value| value.clamp(*buffers.start(), *buffers.end()));
    }

    pub(crate) fn to_audio(&self) -> lanlah_audio::Settings {
        let millis = |value: u16| Duration::from_millis(value.into());
        lanlah_audio::Settings {
            microphone: self.microphone.clone(),
            speakers: self.speakers.clone(),
            gain: f32::from(self.gain) / 100.0,
            volume: f32::from(self.volume) / 100.0,
            cleaning: lanlah_audio::Cleaning {
                echo: self.echo,
                noise: match self.noise {
                    Noise::Kept => lanlah_audio::Noise::Kept,
                    Noise::Steady => lanlah_audio::Noise::Steady,
                    Noise::Most => lanlah_audio::Noise::Most,
                    Noise::Everything => lanlah_audio::Noise::Everything,
                    Noise::Added => lanlah_audio::Noise::Added,
                },
                level: self.level,
            },
            activation: match self.activation {
                Activation::Voice => lanlah_audio::Activation::Voice {
                    threshold: self.threshold.map(f32::from),
                },
                Activation::Key => lanlah_audio::Activation::Key,
                Activation::Always => lanlah_audio::Activation::Always,
            },
            key: self.key,
            shape: lanlah_audio::Shape {
                bitrate: u32::from(self.bitrate) * 1000,
                packet: millis(self.packet.into()),
            },
            buffer: self.buffer.map(millis),
        }
    }
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            microphone: None,
            speakers: None,
            gain: 100,
            volume: 100,
            activation: Activation::default(),
            threshold: None,
            key: Chord::default(),
            echo: true,
            noise: Noise::default(),
            usual_noise: Noise::default(),
            model: None,
            effect: None,
            sounds: None,
            clicks: true,
            level: true,
            bitrate: 64,
            adapts: true,
            packet: 20,
            buffer: None,
        }
    }
}

/// Keys that work while something else is in front, for instance a game. The one to talk is
/// [`Voice::key`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    /// Switches the microphone off and on.
    pub mute: Option<Chord>,
    /// Stops hearing the others, and hears them again.
    pub deafen: Option<Chord>,
    /// Answers whoever is calling.
    pub answer: Option<Chord>,
    /// Declines a call, or leaves the voice.
    pub leave: Option<Chord>,
    /// Keeps the noise around the user, and removes it again.
    pub noise: Option<Chord>,
    /// Whether a desktop that listens to keys by itself is asked to do so.
    pub asks: bool,
    /// What the user has chosen for something of a plugin, by what [`Made`] is written like.
    pub added: BTreeMap<String, Chord>,
}

/// What a show has to be good at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Focus {
    /// Whatever suits what is shown at the moment.
    #[default]
    Automatic,
    /// Everything can be read.
    Text,
    /// Everything moves smoothly.
    Motion,
}

/// Who encodes a show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EncodedBy {
    /// The processor for text, and the graphics adapter for whatever moves.
    #[default]
    Automatic,
    /// The processor.
    Processor,
    /// The graphics adapter if it can.
    Adapter,
}

/// How good it is what others see of the own screen, and how the user sees theirs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they do not depend on each other"
)]
pub struct Show {
    /// What it has to be good at.
    pub focus: Focus,
    /// Height of the pictures at most. Zero leaves it as it is.
    pub height: u16,
    /// Pictures per second at most.
    pub rate: u16,
    /// Megabits per second at most. Zero finds a good value.
    pub bitrate: u16,
    /// Who encodes it.
    pub encoded_by: EncodedBy,
    /// How soon others see it, as long as they do not choose anything themselves.
    pub style: Style,
    /// Whether others see the mouse pointer.
    pub pointer: bool,
    /// Whether others hear it as well.
    pub sound: bool,
    /// Kilobits per second of the sound.
    pub sound_bitrate: u16,
    /// Whether windows with what others show stay in front of all others.
    pub on_top: bool,
    /// Whether the pictures of others stay away while nobody can see them.
    pub pause_unseen: bool,
    /// Whether the user hands on what they watch to others who watch the same, when the
    /// connection of whoever shows it is not enough for everybody.
    pub hand_on: bool,
}

impl Show {
    /// Heights that are offered.
    pub const HEIGHTS: [u16; 4] = [720, 1080, 1440, 0];
    /// Rates that are offered, in pictures per second.
    pub const RATES: [u16; 4] = [15, 30, 60, 120];
    /// Limits that are offered, in megabits per second.
    pub const BITRATES: [u16; 6] = [0, 3, 6, 12, 25, 50];
    /// Bitrates that are offered for the sound, in kilobits per second.
    pub const SOUND_BITRATES: [u16; 5] = [64, 96, 128, 192, 256];

    /// Puts values that make no sense back into their limits.
    fn restrain(&mut self) {
        if self.height != 0 {
            self.height = self.height.clamp(180, 4320);
        }
        self.rate = self.rate.clamp(1, 240);
        self.bitrate = self.bitrate.min(500);
        self.sound_bitrate = self.sound_bitrate.clamp(24, 320);
    }

    pub(crate) fn to_video(&self) -> Fidelity {
        Fidelity {
            height: (self.height != 0).then(|| self.height.into()),
            rate: self.rate.into(),
            bits: (self.bitrate != 0).then(|| u32::from(self.bitrate) * 1_000_000),
            focus: match self.focus {
                Focus::Automatic => lanlah_video::Focus::Automatic,
                Focus::Text => lanlah_video::Focus::Sharpness,
                Focus::Motion => lanlah_video::Focus::Motion,
            },
            encoded_by: match self.encoded_by {
                EncodedBy::Automatic => lanlah_video::EncodedBy::Automatic,
                EncodedBy::Processor => lanlah_video::EncodedBy::Processor,
                EncodedBy::Adapter => lanlah_video::EncodedBy::Adapter,
            },
            has_pointer: self.pointer,
        }
    }

    /// Bits per second of the sound, if there should be any.
    pub(crate) fn to_sound(&self) -> Option<u32> {
        self.sound.then(|| u32::from(self.sound_bitrate) * 1000)
    }
}

impl Default for Show {
    fn default() -> Self {
        Self {
            focus: Focus::default(),
            height: 1080,
            // That is enough for everything but fast games.
            rate: 30,
            bitrate: 0,
            encoded_by: EncodedBy::default(),
            style: Style::default(),
            pointer: true,
            sound: true,
            sound_bitrate: 128,
            on_top: false,
            pause_unseen: true,
            hand_on: true,
        }
    }
}

/// A graphics adapter as the user picked it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adapter {
    /// Its marketing name.
    pub name: String,
    /// PCI vendor.
    pub vendor: u32,
    /// PCI device.
    pub device: u32,
}

/// The interface used to talk to the graphics adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backend {
    /// The best one that works.
    #[default]
    Automatic,
    /// Vulkan, on Windows and Linux.
    Vulkan,
    /// Direct3D 12, on Windows.
    Direct3D,
    /// Metal, on macOS.
    Metal,
    /// OpenGL, for old adapters.
    OpenGl,
}

/// How the window is drawn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Graphics {
    /// The adapter to use, or `None` for the one that suits a chat best.
    pub adapter: Option<Adapter>,
    /// The interface used to talk to it.
    pub backend: Backend,
    /// Wait for the screen before showing a new picture.
    pub vsync: bool,
    /// Whether a graphics card decodes films, if it can.
    pub films: bool,
}

impl Default for Graphics {
    fn default() -> Self {
        Self {
            adapter: None,
            backend: Backend::default(),
            vsync: true,
            // Nobody has tried that with enough drivers for Linux yet.
            films: !cfg!(target_os = "linux"),
        }
    }
}

/// How other people are found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    /// Let strangers on the same networks find the user.
    pub visible: bool,
    /// First port to try for connections.
    pub port: u16,
    /// Port that is used to find people. Must be the same for everybody.
    pub discovery_port: u16,
    /// Names of networks that must not be used.
    pub ignored: BTreeSet<String>,
    /// Addresses that are called directly.
    pub manual: Vec<String>,
    /// Go by the clocks of the others if that of this computer is wrong.
    pub common_time: bool,
    /// Megabits per second that pictures and files may take at most when they leave this
    /// computer. Zero finds a good value.
    pub upload: u16,
    /// Whether people who are not in the same network can reach each other through this computer.
    pub bridging: Bridging,
    /// Whether the user has ever been asked for that. The next question offers to be the last one.
    pub bridging_asked: bool,
    /// Megabits per second that this may take at most. Zero sets no limit.
    pub bridge_limit: u16,
    /// What the user has decided about pairs of people, by both of their identities.
    pub bridges: BTreeMap<String, bool>,
}

/// Whether people who are not in the same network can reach each other through this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Bridging {
    /// The user is asked for every pair.
    #[default]
    Ask,
    /// Everybody from the groups of the user.
    Always,
    /// Nobody, and nobody asks.
    Never,
}

impl Network {
    /// Limits that are offered, in megabits per second.
    pub const UPLOADS: [u16; 7] = [0, 2, 5, 10, 20, 50, 100];

    /// The same in bytes per second, if there should be a limit.
    pub(crate) fn to_limit(&self) -> Option<f64> {
        (self.upload != 0).then(|| f64::from(self.upload) * 1e6 / 8.0)
    }

    /// What is handed on for others at most, in bytes per second.
    pub(crate) fn to_bridge_limit(&self) -> Option<f64> {
        (self.bridge_limit != 0).then(|| f64::from(self.bridge_limit) * 1e6 / 8.0)
    }

    fn key(a: PeerId, b: PeerId) -> String {
        format!("{} {}", a.min(b), a.max(b))
    }

    /// What the user has decided about two people who can only reach each other through this
    /// computer.
    #[must_use]
    pub fn bridge(&self, a: PeerId, b: PeerId) -> Option<bool> {
        self.bridges.get(&Self::key(a, b)).copied()
    }

    /// Remembers or forgets what the user has decided about two people.
    pub fn set_bridge(&mut self, a: PeerId, b: PeerId, allows: Option<bool>) {
        let key = Self::key(a, b);
        match allows {
            Some(allows) => self.bridges.insert(key, allows),
            None => self.bridges.remove(&key),
        };
    }

    /// Everybody about whom the user has decided, in pairs.
    pub fn decided_bridges(&self) -> impl Iterator<Item = ((PeerId, PeerId), bool)> {
        self.bridges.iter().filter_map(|(key, allows)| {
            let (a, b) = key.split_once(' ')?;
            Some(((a.parse().ok()?, b.parse().ok()?), *allows))
        })
    }
}

impl Default for Network {
    fn default() -> Self {
        Self {
            visible: true,
            port: CONNECTION_PORT,
            discovery_port: DISCOVERY_PORT,
            ignored: BTreeSet::new(),
            manual: Vec::new(),
            common_time: true,
            upload: 0,
            bridging: Bridging::default(),
            bridging_asked: false,
            bridge_limit: 0,
            bridges: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Reads settings, falling back to defaults wherever they make no sense. Also
    /// returns whether that was necessary.
    #[must_use]
    pub fn from_toml(text: &str) -> (Self, bool) {
        fn table<T: DeserializeOwned + Default>(
            root: &mut toml::Table,
            name: &str,
            is_damaged: &mut bool,
        ) -> T {
            let Some(value) = root.remove(name) else {
                return T::default();
            };
            value.try_into().unwrap_or_else(|error| {
                tracing::warn!(%error, table = name, "some settings were reset");
                *is_damaged = true;
                T::default()
            })
        }

        let mut is_damaged = false;
        let mut root: toml::Table = text.parse().unwrap_or_else(|error| {
            tracing::warn!(%error, "the settings file is damaged and was reset");
            is_damaged = true;
            toml::Table::new()
        });
        let mut settings = Self {
            profile: table(&mut root, "profile", &mut is_damaged),
            appearance: table(&mut root, "appearance", &mut is_damaged),
            chat: table(&mut root, "chat", &mut is_damaged),
            notices: table(&mut root, "notices", &mut is_damaged),
            voice: table(&mut root, "voice", &mut is_damaged),
            keys: table(&mut root, "keys", &mut is_damaged),
            show: table(&mut root, "show", &mut is_damaged),
            files: table(&mut root, "files", &mut is_damaged),
            graphics: table(&mut root, "graphics", &mut is_damaged),
            network: table(&mut root, "network", &mut is_damaged),
            storage: table(&mut root, "storage", &mut is_damaged),
            desktop: table(&mut root, "desktop", &mut is_damaged),
            versions: table(&mut root, "versions", &mut is_damaged),
            plugins: table(&mut root, "plugins", &mut is_damaged),
        };
        let scales = Appearance::SCALES;
        settings.appearance.scale = settings
            .appearance
            .scale
            .clamp(*scales.start(), *scales.end());
        settings.voice.restrain();
        settings.show.restrain();
        settings.files.restrain();
        (settings, is_damaged)
    }

    /// The same settings on another computer. What is about the parts of a computer stays as it
    /// is `here`.
    #[must_use]
    pub fn moved_to(self, here: &Self) -> Self {
        Self {
            graphics: here.graphics.clone(),
            voice: Voice {
                microphone: here.voice.microphone.clone(),
                speakers: here.voice.speakers.clone(),
                ..self.voice
            },
            files: Files {
                folder: here.files.folder.clone(),
                ..self.files
            },
            network: Network {
                ignored: here.network.ignored.clone(),
                ..self.network
            },
            ..self
        }
    }

    /// Writes the settings as TOML.
    ///
    /// # Panics
    ///
    /// Never in practice: every setting has a TOML form.
    #[must_use]
    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("settings are plain values")
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let mut settings = Settings::default();
        settings.profile.name = "سالم".to_owned();
        settings.appearance.wire = Wire::Cobalt;
        settings.appearance.language = Language::Arabic;
        settings.graphics.adapter = Some(Adapter {
            name: "Intel(R) UHD Graphics".to_owned(),
            vendor: 0x8086,
            device: 0x9bc8,
        });
        settings.voice.microphone = Some("wasapi:{0.0.1}".to_owned());
        settings.voice.threshold = Some(-45);
        settings.voice.activation = Activation::Key;
        settings.voice.key = "Control+KeyT".parse().unwrap();
        settings.voice.noise = Noise::Added;
        settings.voice.model = Some(Made {
            plugin: PluginId {
                author: PeerId::from_bytes([3; 32]),
                name: "noise-lab".to_owned(),
            },
            name: "small".to_owned(),
        });
        settings.keys.mute = "Control+Shift+KeyM".parse().ok();
        settings.show.height = 0;
        settings.show.focus = Focus::Text;
        settings.network.ignored.insert("VMware".to_owned());
        settings.storage.keep = Some(Keep::Days(90));
        settings.storage.keep_last = false;
        settings.notices.wording = Wording::Sender;
        settings.desktop.stays = Some(false);
        settings.versions.checks = false;
        settings.versions.skipped = "1.2.3".to_owned();
        settings.files.folder = Some(PathBuf::from("D:/from friends"));
        settings.files.fetch = Fetch::Pictures;
        settings.network.manual.push("26.1.2.3".to_owned());
        assert_eq!(Settings::from_toml(&settings.to_toml()), (settings, false));
    }

    #[test]
    fn strange_values_only_reset_their_own_table() {
        let text = "
            [appearance]
            theme = \"sepia\"
            scale = 120
            [chat]
            enter_sends = false
            [holograms]
            enabled = true
        ";
        let (settings, is_damaged) = Settings::from_toml(text);
        assert!(is_damaged);
        assert_eq!(settings.appearance, Appearance::default());
        assert!(!settings.chat.enter_sends);
        assert!(settings.chat.read_receipts);
        assert_eq!(
            Settings::from_toml("not toml at all ["),
            (Settings::default(), true)
        );
    }

    #[test]
    fn whoever_has_chosen_how_many_pictures_keeps_that() {
        assert_eq!(Settings::from_toml("").0.show.rate, 30);
        // Before version 1.1.0, this was there from the beginning. Nobody knows whether it was
        // chosen.
        let (settings, is_damaged) = Settings::from_toml("show.rate = 60");
        assert!(!is_damaged);
        assert_eq!(settings.show.rate, 60);
    }

    #[test]
    fn a_single_key_from_an_older_version_is_understood() {
        let (settings, is_damaged) = Settings::from_toml("voice.key = \"ControlRight\"");
        assert!(!is_damaged);
        assert_eq!(settings.voice.key, Chord::from(Key::ControlRight));
        assert_eq!(settings.keys, Keys::default());
    }

    #[test]
    fn noise_is_kept_for_a_while() {
        let mut voice = Voice::default();
        assert_eq!(voice.noise, Noise::Everything);
        for noise in [Noise::Most, Noise::Steady, Noise::Everything] {
            voice.set_noise(noise);
            voice.keep_noise(true);
            assert_eq!(voice.noise, Noise::Kept);
            voice.keep_noise(true);
            voice.keep_noise(false);
            assert_eq!(voice.noise, noise);
        }
        // What nobody has chosen in an older version is what nobody has chosen now.
        for (old, new) in [
            ("steady", Noise::Everything),
            ("everything", Noise::Everything),
            ("kept", Noise::Kept),
            ("hum", Noise::Steady),
        ] {
            let (settings, is_damaged) = Settings::from_toml(&format!("voice.noise = \"{old}\""));
            assert!(!is_damaged);
            assert_eq!(settings.voice.noise, new);
        }
    }

    #[test]
    fn the_scale_stays_within_its_limits() {
        let (settings, is_damaged) = Settings::from_toml("appearance.scale = 9");
        assert_eq!(settings.appearance.scale, 75);
        assert!(!is_damaged);
    }

    #[test]
    fn shows_are_as_good_as_the_settings_say() {
        let usual = Show::default().to_video();
        assert_eq!(
            (usual.height, usual.rate, usual.bits),
            (Some(1080), 30, None)
        );
        let (settings, _) = Settings::from_toml("show = { height = 0, rate = 9999, bitrate = 3 }");
        let video = settings.show.to_video();
        assert_eq!((video.height, video.rate), (None, 240));
        assert_eq!(video.bits, Some(3_000_000));
        assert!(video.has_pointer);
    }
}
