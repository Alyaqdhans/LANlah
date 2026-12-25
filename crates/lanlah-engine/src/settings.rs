//! Everything the user can configure.
//!
//! The settings are stored as TOML, one table per page of the settings window.
//! Each table is read on its own: a value this version does not understand only
//! resets its own table.

use std::collections::BTreeSet;

use lanlah_net::{CONNECTION_PORT, DISCOVERY_PORT};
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
    /// How the window is drawn.
    pub graphics: Graphics,
    /// How other people are found.
    pub network: Network,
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
}

impl Sheet {
    /// All sheets, in the order they are offered.
    pub const ALL: [Self; 4] = [Self::Verdigris, Self::Night, Self::Umber, Self::Graphite];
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
}

impl Wire {
    /// All colours, in the order they are offered.
    pub const ALL: [Self; 6] = [
        Self::Copper,
        Self::Silver,
        Self::Brass,
        Self::Cobalt,
        Self::Jade,
        Self::Rose,
    ];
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// Light or dark.
    pub theme: Theme,
    /// What everything is written on.
    pub sheet: Sheet,
    /// The colour of the line.
    pub wire: Wire,
    /// Language of the interface.
    pub language: Language,
    /// Size of everything, in percent.
    pub scale: u16,
    /// How much space messages take.
    pub density: Density,
    /// How times of day are written.
    pub clock: Clock,
    /// Let things glide instead of arriving at once.
    pub motion: bool,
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
            language: Language::default(),
            scale: 100,
            density: Density::default(),
            clock: Clock::default(),
            motion: true,
        }
    }
}

/// How conversations behave.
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
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            enter_sends: true,
            read_receipts: true,
            typing_notices: true,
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
}

impl Default for Graphics {
    fn default() -> Self {
        Self {
            adapter: None,
            backend: Backend::default(),
            vsync: true,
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
}

impl Default for Network {
    fn default() -> Self {
        Self {
            visible: true,
            port: CONNECTION_PORT,
            discovery_port: DISCOVERY_PORT,
            ignored: BTreeSet::new(),
            manual: Vec::new(),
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
            graphics: table(&mut root, "graphics", &mut is_damaged),
            network: table(&mut root, "network", &mut is_damaged),
        };
        let scales = Appearance::SCALES;
        settings.appearance.scale = settings
            .appearance
            .scale
            .clamp(*scales.start(), *scales.end());
        (settings, is_damaged)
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
        settings.network.ignored.insert("VMware".to_owned());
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
    fn the_scale_stays_within_its_limits() {
        let (settings, is_damaged) = Settings::from_toml("appearance.scale = 9");
        assert_eq!(settings.appearance.scale, 75);
        assert!(!is_damaged);
    }
}
