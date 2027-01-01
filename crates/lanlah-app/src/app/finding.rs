//! Finding a setting by what it is called or does.

use super::preferences::Page;
use crate::ui::i18n::{Lang, Phrase};

/// The most that is shown at once.
const MOST: usize = 12;

/// Something that can be found: the page it is on, what it is called, and what it does.
pub(crate) type Entry = (Page, Phrase, Option<Phrase>);

const fn plain(page: Page, title: Phrase) -> Entry {
    (page, title, None)
}

const fn known(page: Page, title: Phrase, hint: Phrase) -> Entry {
    (page, title, Some(hint))
}

/// Every setting, in the order of the pages. The names are those that the pages give them, so
/// each of them can be shown where it is.
const ALL: &[Entry] = &[
    plain(Page::Profile, Phrase::YourName),
    plain(Page::Profile, Phrase::AboutYou),
    known(Page::Profile, Phrase::YourId, Phrase::YourIdHint),
    known(
        Page::Profile,
        Phrase::AnotherComputer,
        Phrase::AnotherComputerHint,
    ),
    plain(Page::Appearance, Phrase::Language),
    plain(Page::Appearance, Phrase::Theme),
    plain(Page::Appearance, Phrase::SheetColor),
    known(Page::Appearance, Phrase::Size, Phrase::SizeHint),
    plain(Page::Appearance, Phrase::Density),
    plain(Page::Appearance, Phrase::ClockSetting),
    known(Page::Appearance, Phrase::Motion, Phrase::MotionHint),
    known(Page::Appearance, Phrase::Opening, Phrase::OpeningHint),
    #[cfg(windows)]
    known(Page::Appearance, Phrase::Splash, Phrase::SplashHint),
    known(Page::Appearance, Phrase::Everything, Phrase::EverythingHint),
    plain(Page::Appearance, Phrase::Fonts),
    plain(Page::Notices, Phrase::NoticeWording),
    known(
        Page::Notices,
        Phrase::NoticeTrialTitle,
        Phrase::NoticeTrialHint,
    ),
    known(Page::Chat, Phrase::EnterSends, Phrase::EnterSendsHint),
    known(Page::Chat, Phrase::ReadReceipts, Phrase::ReadReceiptsHint),
    known(Page::Chat, Phrase::TypingNotices, Phrase::TypingNoticesHint),
    known(Page::Chat, Phrase::Controls, Phrase::ControlsHint),
    plain(Page::Voice, Phrase::MicrophoneTitle),
    plain(Page::Voice, Phrase::WhenHeard),
    plain(Page::Voice, Phrase::SpeakersTitle),
    plain(Page::Voice, Phrase::SoundQuality),
    plain(Page::Voice, Phrase::HowLoudYouAre),
    known(
        Page::Voice,
        Phrase::TryMicrophone,
        Phrase::TryMicrophoneHint,
    ),
    known(Page::Voice, Phrase::RemoveEcho, Phrase::RemoveEchoHint),
    known(Page::Voice, Phrase::EvenVoice, Phrase::EvenVoiceHint),
    plain(Page::Voice, Phrase::NoiseTitle),
    plain(Page::Voice, Phrase::EffectTitle),
    plain(Page::Voice, Phrase::HowLoudOthersAre),
    plain(Page::Voice, Phrase::SoundsTitle),
    plain(Page::Voice, Phrase::ClicksTitle),
    known(Page::Voice, Phrase::AdaptVoice, Phrase::AdaptVoiceHint),
    known(Page::Voice, Phrase::PacketLength, Phrase::PacketLengthHint),
    known(
        Page::Voice,
        Phrase::AutomaticBuffer,
        Phrase::AutomaticBufferHint,
    ),
    plain(Page::Voice, Phrase::LeastBuffer),
    known(
        Page::Voice,
        Phrase::RecogniseVoice,
        Phrase::RecogniseVoiceHint,
    ),
    plain(Page::Voice, Phrase::LoudEnough),
    plain(Page::Voice, Phrase::HowTheyArrive),
    known(Page::Show, Phrase::ShowFocus, Phrase::ShowFocusHint),
    known(Page::Show, Phrase::ShowHeight, Phrase::ShowHeightHint),
    plain(Page::Show, Phrase::ShowRate),
    known(Page::Show, Phrase::ShowBitrate, Phrase::ShowBitrateHint),
    known(Page::Show, Phrase::ShowStyle, Phrase::ShowStyleHint),
    known(Page::Show, Phrase::ShowEncodedBy, Phrase::ShowEncodedByHint),
    plain(Page::Show, Phrase::ShowPointer),
    known(Page::Show, Phrase::ShowSound, Phrase::ShowSoundHint),
    plain(Page::Show, Phrase::ShowSoundBitrate),
    known(Page::Show, Phrase::PauseUnseen, Phrase::PauseUnseenHint),
    known(Page::Show, Phrase::HandOn, Phrase::HandOnHint),
    known(Page::Files, Phrase::SmallFiles, Phrase::SmallFilesHint),
    plain(Page::Files, Phrase::FetchTitle),
    known(Page::Files, Phrase::LargeFiles, Phrase::LargeFilesHint),
    known(Page::Files, Phrase::LargeFrom, Phrase::LargeFromHint),
    known(Page::Files, Phrase::FetchLarge, Phrase::FetchLargeHint),
    known(Page::Files, Phrase::GiveAgain, Phrase::GiveAgainHint),
    known(Page::Files, Phrase::Films, Phrase::FilmsHint),
    known(Page::Files, Phrase::FetchFilms, Phrase::FetchFilmsHint),
    plain(Page::Files, Phrase::Downloads),
    plain(Page::Files, Phrase::ChoosePlace),
    known(Page::Files, Phrase::Speed, Phrase::SpeedHint),
    plain(Page::Files, Phrase::UploadLimit),
    plain(Page::Files, Phrase::DownloadLimit),
    known(Page::Files, Phrase::DetailsTitle, Phrase::DetailsHint),
    plain(Page::Files, Phrase::DownloadFolder),
    known(
        Page::Keys,
        Phrase::KeysEverywhere,
        Phrase::KeysEverywhereHint,
    ),
    known(Page::Keys, Phrase::KeysInWindow, Phrase::KeysInWindowHint),
    known(
        Page::Graphics,
        Phrase::GraphicsAdapter,
        Phrase::GraphicsAdapterHint,
    ),
    known(
        Page::Graphics,
        Phrase::GraphicsBackend,
        Phrase::GraphicsBackendHint,
    ),
    known(Page::Graphics, Phrase::Vsync, Phrase::VsyncHint),
    known(Page::Graphics, Phrase::FilmsOnCard, Phrase::FilmsOnCardHint),
    known(Page::Network, Phrase::Visible, Phrase::VisibleHint),
    known(Page::Network, Phrase::Networks, Phrase::NetworksHint),
    known(
        Page::Network,
        Phrase::KnownAddresses,
        Phrase::KnownAddressesHint,
    ),
    plain(Page::Network, Phrase::Speed),
    known(Page::Network, Phrase::SendLimit, Phrase::SendLimitHint),
    plain(Page::Network, Phrase::Ports),
    plain(Page::Network, Phrase::Time),
    known(Page::Network, Phrase::CommonTime, Phrase::CommonTimeHint),
    known(Page::Network, Phrase::Bridging, Phrase::BridgingHint),
    known(Page::Network, Phrase::BridgeLimit, Phrase::BridgeLimitHint),
    plain(Page::Storage, Phrase::KeepMessages),
    plain(Page::Storage, Phrase::DataFolder),
    plain(Page::Storage, Phrase::EveryConversation),
    plain(Page::Storage, Phrase::RemoveAll),
    plain(Page::Desktop, Phrase::StartTitle),
    known(Page::Desktop, Phrase::Autostart, Phrase::AutostartHint),
    known(Page::Desktop, Phrase::StartHidden, Phrase::StartHiddenHint),
    plain(Page::Desktop, Phrase::WindowTitle),
    known(Page::Desktop, Phrase::WhenClosed, Phrase::WhenClosedHint),
    plain(Page::Plugins, Phrase::AddPlugin),
    known(Page::Plugins, Phrase::ForAuthors, Phrase::ForAuthorsHint),
    plain(Page::Plugins, Phrase::FollowFolder),
    known(
        Page::Plugins,
        Phrase::LetProgramsIn,
        Phrase::LetProgramsInHint,
    ),
    plain(Page::Plugins, Phrase::OtherPrograms),
    plain(Page::About, Phrase::NewVersions),
    known(
        Page::About,
        Phrase::VersionsNearby,
        Phrase::VersionsNearbyHint,
    ),
    known(
        Page::About,
        Phrase::VersionsOnline,
        Phrase::VersionsOnlineHint,
    ),
    known(Page::About, Phrase::Takes, Phrase::TakesHint),
    plain(Page::Storage, Phrase::ClearEverything),
];

/// Everything that fits to what somebody looks for. What is called like that comes first, and
/// after it what only does something like that.
pub(crate) fn find(query: &str, lang: Lang) -> Vec<Entry> {
    let words: Vec<String> = query.split_whitespace().map(plainly).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let has = |phrase: Phrase| {
        // Whoever knows LANlah in another language may look for the English word.
        [lang, Lang::En].into_iter().any(|lang| {
            let text = plainly(phrase.get(lang));
            words.iter().all(|word| text.contains(word.as_str()))
        })
    };
    let rank = |(page, title, hint): &Entry| match () {
        () if has(*title) => Some(0),
        () if has(page.title()) => Some(1),
        () if hint.is_some_and(has) => Some(2),
        () => None,
    };
    let mut found: Vec<(u8, Entry)> = ALL
        .iter()
        .filter_map(|entry| Some((rank(entry)?, *entry)))
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.truncate(MOST);
    found.into_iter().map(|(_, entry)| entry).collect()
}

/// Letters as people type them when they look for something. In Arabic, nobody minds the marks,
/// and which kind of alef it is.
fn plainly(text: &str) -> String {
    let letters = text.chars().flat_map(char::to_lowercase);
    let letters = letters.filter(|letter| !('\u{64b}'..='\u{652}').contains(letter));
    letters
        .map(|letter| match letter {
            'أ' | 'إ' | 'آ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(query: &str, lang: Lang) -> Option<(Page, Phrase)> {
        find(query, lang)
            .first()
            .map(|(page, title, _)| (*page, *title))
    }

    #[test]
    fn settings_are_found_in_both_languages() {
        let start = Some((Page::Desktop, Phrase::Autostart));
        assert_eq!(first("start with", Lang::En), start);
        let arabic = Phrase::Autostart.get(Lang::Ar);
        assert_eq!(first(arabic, Lang::Ar), start);
        assert_eq!(first("START WITH", Lang::Ar), start);
        assert_eq!(first("  ", Lang::En), None);
        assert_eq!(first("no such thing", Lang::En), None);
    }

    #[test]
    fn everything_can_be_found_by_its_name() {
        for (_, title, _) in ALL {
            for lang in [Lang::En, Lang::Ar] {
                let found = find(title.get(lang), lang);
                assert!(
                    found.iter().any(|(_, known, _)| known == title),
                    "{title:?}"
                );
            }
        }
    }

    #[test]
    fn arabic_is_found_however_it_is_typed() {
        assert_eq!(plainly("الإشعارات"), plainly("الاشعارات"));
        assert_eq!(plainly("مُشاركة"), plainly("مشاركه"));
    }
}
