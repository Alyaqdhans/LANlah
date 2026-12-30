//! The settings window and everything it changes.

use std::path::PathBuf;

use lanlah_engine::settings::{
    Activation, Adapter, Appearance, Backend, Bridging, Chord, Clock, Density, EncodedBy, Fetch,
    Focus, Language, Made, Noise, Settings, Sheet, Style, Theme, Wire, Wording,
};
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::control::MAX_ABOUT;
use lanlah_engine::wire::op::MAX_NAME;

use super::dialog::is_address;
use super::keys::Act;
use crate::render::Gpu;
use crate::ui::field::Draft;
use crate::ui::i18n::Phrase;

/// The pages of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Profile,
    Appearance,
    Chat,
    Notices,
    Files,
    Voice,
    Show,
    Keys,
    Graphics,
    Network,
    Storage,
    Desktop,
    Plugins,
    About,
}

impl Page {
    pub(crate) const ALL: [Self; 14] = [
        Self::Profile,
        Self::Appearance,
        Self::Chat,
        Self::Notices,
        Self::Files,
        Self::Voice,
        Self::Show,
        Self::Keys,
        Self::Graphics,
        Self::Network,
        Self::Storage,
        Self::Desktop,
        Self::Plugins,
        Self::About,
    ];

    pub(crate) const fn title(self) -> Phrase {
        match self {
            Self::Profile => Phrase::PageProfile,
            Self::Appearance => Phrase::PageAppearance,
            Self::Chat => Phrase::PageChat,
            Self::Notices => Phrase::PageNotices,
            Self::Files => Phrase::TrafficFiles,
            Self::Voice => Phrase::PageVoice,
            Self::Show => Phrase::PageShow,
            Self::Keys => Phrase::PageKeys,
            Self::Graphics => Phrase::PageGraphics,
            Self::Network => Phrase::PageNetwork,
            Self::Storage => Phrase::PageStorage,
            Self::Desktop => Phrase::PageDesktop,
            Self::Plugins => Phrase::PagePlugins,
            Self::About => Phrase::PageAbout,
        }
    }
}

/// The settings window while it is open.
#[derive(Debug)]
pub(crate) struct Form {
    pub(crate) page: Page,
    /// In a small window, whether the page is shown and not the list of pages.
    pub(crate) is_inside: bool,
    pub(crate) name: Draft,
    pub(crate) about: Draft,
    pub(crate) address: Draft,
    pub(crate) port: Draft,
    pub(crate) discovery_port: Draft,
}

/// Something the user does in the settings.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    Open(Page),
    /// Shows everything about a plugin.
    About(PluginId),
    /// Goes back to the list of pages, where there is no room for both.
    Leave,
    Close,
    SaveProfile,
    Change(Change),
    AdaptersFound(Vec<Gpu>),
    AddAddress,
    SavePorts,
    /// Shows what a notice looks like.
    TryNotice,
}

/// A setting gets another value.
#[derive(Clone, Debug)]
pub(crate) enum Change {
    Theme(Theme),
    Sheet(Sheet),
    /// Colours of a plugin.
    Colours(Made),
    Wire(Wire),
    /// Fonts of a plugin, or ours.
    Fonts(Option<Made>),
    Language(Language),
    /// A language of a plugin.
    Translation(Made),
    Scale(u16),
    Density(Density),
    Clock(Clock),
    Motion(bool),
    Opening(bool),
    EnterSends(bool),
    ReadReceipts(bool),
    TypingNotices(bool),
    Controls(bool),
    NoticeMessages(bool),
    NoticeCalls(bool),
    NoticeVoices(bool),
    NoticeOthers(bool),
    NoticeSound(bool),
    Wording(Wording),
    /// Whether everything goes on when the window is closed.
    Stays(bool),
    Icon(bool),
    /// Whether LANlah starts together with the computer. Only the system remembers that.
    Autostart(bool),
    StartHidden(bool),
    /// Whether to tell the user that somebody has a newer version.
    Clicks(bool),
    VersionsNearby(bool),
    /// Whether to ask the project for the newest one.
    VersionsOnline(bool),
    Microphone(Option<String>),
    Speakers(Option<String>),
    /// In percent.
    Gain(u16),
    /// In percent.
    Volume(u16),
    Activation(Activation),
    /// In decibels, or `None` to recognise voices.
    Threshold(Option<i8>),
    /// The keys for something, or none.
    Keys(Act, Option<Chord>),
    Echo(bool),
    Noise(Noise),
    /// Lets the model of a plugin remove noise.
    Model(Made),
    /// Lets a plugin change the voice of the user, or nobody.
    Effect(Option<Made>),
    /// Sounds of a plugin, or ours.
    Sounds(Option<Made>),
    EvenVoice(bool),
    /// In kilobits per second.
    Bitrate(u16),
    AdaptVoice(bool),
    /// In milliseconds.
    Packet(u8),
    /// In milliseconds, or `None` for as little as possible.
    Buffer(Option<u16>),
    ShowFocus(Focus),
    /// In pixels, or zero for as it is.
    ShowHeight(u16),
    ShowRate(u16),
    /// In megabits per second, or zero for a good value.
    ShowBitrate(u16),
    ShowEncodedBy(EncodedBy),
    ShowStyle(Style),
    ShowPointer(bool),
    ShowSound(bool),
    ShowSoundBitrate(u16),
    PauseUnseen(bool),
    HandOn(bool),
    /// In mebibytes.
    FileRoom(u32),
    /// In mebibytes.
    Large(u32),
    /// In mebibytes.
    LargeRoom(u32),
    Fetch(Fetch),
    FetchLarge(bool),
    /// The folder for downloads, or `None` for the usual one.
    Downloads(Option<PathBuf>),
    /// Whether to ask every time.
    ChoosePlace(bool),
    /// Whether whoever asks for a large file gets it at once.
    Give(bool),
    /// In megabits per second, or zero for no limit.
    Upload(u16),
    /// In megabits per second, or zero for no limit.
    Download(u16),
    /// Whether the details of files are open from the start.
    Details(bool),
    /// Whether everything technical is open from the start.
    Everything(bool),
    Adapter(Option<Adapter>),
    Backend(Backend),
    Vsync(bool),
    Visible(bool),
    CommonTime(bool),
    SendLimit(u16),
    Bridging(Bridging),
    /// In megabits per second, or zero for no limit.
    BridgeLimit(u16),
    /// Whether a network is used.
    Network(String, bool),
    ForgetAddress(String),
}

impl Change {
    pub(crate) fn apply(self, settings: &mut Settings) {
        match self {
            Self::Theme(theme) => settings.appearance.theme = theme,
            Self::Sheet(sheet) => {
                settings.appearance.sheet = sheet;
                settings.appearance.colours = None;
                if settings.appearance.wire == Wire::Added {
                    settings.appearance.wire = Wire::default();
                }
            }
            Self::Colours(made) => {
                settings.appearance.colours = Some(made);
                settings.appearance.wire = Wire::Added;
            }
            Self::Wire(wire) => settings.appearance.wire = wire,
            Self::Fonts(made) => settings.appearance.fonts = made,
            Self::Language(language) => {
                settings.appearance.language = language;
                settings.appearance.translation = None;
            }
            Self::Translation(made) => settings.appearance.translation = Some(made),
            Self::Scale(scale) => settings.appearance.scale = scale,
            Self::Density(density) => settings.appearance.density = density,
            Self::Clock(clock) => settings.appearance.clock = clock,
            Self::Motion(on) => settings.appearance.motion = on,
            Self::Opening(on) => settings.appearance.opening = on,
            Self::EnterSends(on) => settings.chat.enter_sends = on,
            Self::ReadReceipts(on) => settings.chat.read_receipts = on,
            Self::TypingNotices(on) => settings.chat.typing_notices = on,
            Self::Controls(on) => settings.chat.controls = on,
            Self::NoticeMessages(on) => settings.notices.messages = on,
            Self::NoticeCalls(on) => settings.notices.calls = on,
            Self::NoticeVoices(on) => settings.notices.voices = on,
            Self::NoticeOthers(on) => settings.notices.others = on,
            Self::NoticeSound(on) => settings.notices.sound = on,
            Self::Wording(wording) => settings.notices.wording = wording,
            Self::Stays(stays) => settings.desktop.stays = Some(stays),
            Self::Icon(on) => settings.desktop.icon = on,
            Self::Autostart(_) => {}
            Self::StartHidden(on) => settings.desktop.hidden = on,
            Self::Clicks(on) => settings.voice.clicks = on,
            Self::VersionsNearby(on) => settings.versions.nearby = on,
            Self::VersionsOnline(on) => settings.versions.checks = on,
            Self::Microphone(device) => settings.voice.microphone = device,
            Self::Speakers(device) => settings.voice.speakers = device,
            Self::Gain(percent) => settings.voice.gain = percent,
            Self::Volume(percent) => settings.voice.volume = percent,
            Self::Activation(activation) => settings.voice.activation = activation,
            Self::Threshold(threshold) => settings.voice.threshold = threshold,
            Self::Keys(act, chord) => act.choose(settings, chord),
            Self::Echo(on) => settings.voice.echo = on,
            Self::Noise(noise) => settings.voice.set_noise(noise),
            Self::Model(made) => {
                settings.voice.model = Some(made);
                settings.voice.set_noise(Noise::Added);
            }
            Self::Effect(made) => settings.voice.effect = made,
            Self::Sounds(made) => settings.voice.sounds = made,
            Self::EvenVoice(on) => settings.voice.level = on,
            Self::Bitrate(kilobits) => settings.voice.bitrate = kilobits,
            Self::AdaptVoice(on) => settings.voice.adapts = on,
            Self::Packet(milliseconds) => settings.voice.packet = milliseconds,
            Self::Buffer(milliseconds) => settings.voice.buffer = milliseconds,
            Self::ShowFocus(focus) => settings.show.focus = focus,
            Self::ShowHeight(height) => settings.show.height = height,
            Self::ShowRate(rate) => settings.show.rate = rate,
            Self::ShowBitrate(megabits) => settings.show.bitrate = megabits,
            Self::ShowEncodedBy(maker) => settings.show.encoded_by = maker,
            Self::ShowStyle(style) => settings.show.style = style,
            Self::ShowPointer(on) => settings.show.pointer = on,
            Self::ShowSound(on) => settings.show.sound = on,
            Self::ShowSoundBitrate(kilobits) => settings.show.sound_bitrate = kilobits,
            Self::PauseUnseen(on) => settings.show.pause_unseen = on,
            Self::HandOn(on) => settings.show.hand_on = on,
            Self::FileRoom(mebibytes) => settings.files.room = mebibytes,
            Self::Large(mebibytes) => settings.files.large = mebibytes,
            Self::LargeRoom(mebibytes) => settings.files.large_room = mebibytes,
            Self::Fetch(fetch) => settings.files.fetch = fetch,
            Self::FetchLarge(on) => settings.files.fetch_large = on,
            Self::Downloads(folder) => settings.files.folder = folder,
            Self::ChoosePlace(on) => settings.files.choose = on,
            Self::Give(on) => settings.files.give = on,
            Self::Upload(megabits) => settings.files.upload = megabits,
            Self::Download(megabits) => settings.files.download = megabits,
            Self::Details(on) => settings.files.details = on,
            Self::Everything(on) => settings.appearance.details = on,
            Self::Adapter(adapter) => settings.graphics.adapter = adapter,
            Self::Backend(backend) => settings.graphics.backend = backend,
            Self::Vsync(on) => settings.graphics.vsync = on,
            Self::Visible(on) => settings.network.visible = on,
            Self::CommonTime(on) => settings.network.common_time = on,
            Self::SendLimit(megabits) => settings.network.upload = megabits,
            Self::Bridging(bridging) => settings.network.bridging = bridging,
            Self::BridgeLimit(megabits) => settings.network.bridge_limit = megabits,
            Self::Network(name, true) => drop(settings.network.ignored.remove(&name)),
            Self::Network(name, false) => drop(settings.network.ignored.insert(name)),
            Self::ForgetAddress(address) => settings.network.manual.retain(|a| *a != address),
        }
    }
}

/// The next larger or smaller size, or `None` at the limit.
pub(crate) fn next_scale(scale: u16, larger: bool) -> Option<u16> {
    const STEPS: [u16; 10] = [75, 80, 90, 100, 110, 120, 130, 140, 160, 175];
    let limits = Appearance::SCALES;
    let step = if larger {
        STEPS.into_iter().find(|step| *step > scale)
    } else {
        STEPS.into_iter().rev().find(|step| *step < scale)
    };
    step.filter(|step| limits.contains(step))
}

impl Form {
    pub(crate) fn new(page: Page, settings: &Settings) -> Self {
        Self {
            page,
            is_inside: false,
            name: Draft::with(MAX_NAME, &settings.profile.name),
            about: Draft::with(MAX_ABOUT, &settings.profile.about),
            address: Draft::new(253),
            port: Draft::with(5, &settings.network.port.to_string()),
            discovery_port: Draft::with(5, &settings.network.discovery_port.to_string()),
        }
    }

    /// Whether the name or the text about the user differ from the settings.
    pub(crate) fn has_new_profile(&self, settings: &Settings) -> bool {
        let name = self.name.text();
        !name.trim().is_empty()
            && (name.trim() != settings.profile.name
                || self.about.text().trim() != settings.profile.about)
    }

    /// The ports, if they make sense and differ from the settings.
    pub(crate) fn new_ports(&self, settings: &Settings) -> Option<(u16, u16)> {
        let port = |draft: &Draft| {
            draft
                .text()
                .trim()
                .parse()
                .ok()
                .filter(|port| *port >= 1024)
        };
        let ports: (u16, u16) = (port(&self.port)?, port(&self.discovery_port)?);
        let current = (settings.network.port, settings.network.discovery_port);
        (ports != current && ports.0 != ports.1).then_some(ports)
    }

    /// The address, if it makes sense.
    pub(crate) fn new_address(&self) -> Option<String> {
        let address = self.address.text();
        is_address(&address).then(|| address.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_go_up_and_down_within_limits() {
        assert_eq!(next_scale(100, true), Some(110));
        assert_eq!(next_scale(100, false), Some(90));
        assert_eq!(next_scale(104, false), Some(100));
        assert_eq!(next_scale(175, true), None);
        assert_eq!(next_scale(75, false), None);
    }

    #[test]
    fn only_sensible_ports_are_accepted() {
        let settings = Settings::default();
        let form = Form::new(Page::Network, &settings);
        assert_eq!(form.new_ports(&settings), None, "nothing has changed");
        form.port.set("50000");
        assert_eq!(
            form.new_ports(&settings),
            Some((50000, settings.network.discovery_port))
        );
        for wrong in [
            "",
            "80",
            "70000",
            "abc",
            &settings.network.discovery_port.to_string(),
        ] {
            form.port.set(wrong);
            assert_eq!(form.new_ports(&settings), None, "{wrong}");
        }
    }

    #[test]
    fn networks_are_switched_by_name() {
        let mut settings = Settings::default();
        Change::Network("VMware".to_owned(), false).apply(&mut settings);
        assert!(settings.network.ignored.contains("VMware"));
        Change::Network("VMware".to_owned(), true).apply(&mut settings);
        assert!(settings.network.ignored.is_empty());
    }
}
