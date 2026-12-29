//! The list of plugins that others have shared.
//!
//! LANlah only asks for it if the user allows that: when they look at it, and once a day, so that
//! they hear of newer versions and of plugins that do harm. It believes nothing that whoever keeps
//! the list has not signed.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::Task;
use iced::window::UserAttention;
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::{Command, Packed, Paths};
use lanlah_plugins::market::{self, Harm, Market, Offer, Signed};
use lanlah_plugins::{Mood, Resident, Source};
use tokio::sync::oneshot;

use super::preferences::Page;
use super::{App, Message, Tone, plugins};
use crate::ui::field::Draft;
use crate::ui::i18n::{self, Phrase};

/// How often somebody asks for a newer list.
const PAUSE: Duration = Duration::from_hours(24);
/// When they ask again if nobody has answered.
const RETRY: Duration = Duration::from_hours(1);
/// A list that is older than this is asked for again as soon as somebody looks at it.
const STALE: Duration = Duration::from_mins(10);
/// Longest text that somebody can look for, in characters.
const MAX_QUERY: usize = 80;

/// Kinds of plugins that one can look through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    /// They do something: commands, buttons, cards and so on.
    Things,
    /// They work on the voice.
    Voice,
    /// Colours, fonts, sounds and languages.
    Looks,
}

impl Group {
    pub(crate) const ALL: [Self; 3] = [Self::Things, Self::Voice, Self::Looks];

    pub(crate) fn has(self, offer: &Offer) -> bool {
        let is_any = |names: &[&str]| offer.kinds.iter().any(|kind| names.contains(&&**kind));
        let is_look = is_any(&["colours", "fonts", "sounds", "language"]);
        let is_voice = is_any(&["noise", "effect"]);
        match self {
            Self::Looks => is_look,
            Self::Voice => is_voice,
            Self::Things => !is_look && !is_voice,
        }
    }
}

/// How the last question has ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Nobody has asked, or there is an answer.
    #[default]
    None,
    /// It is on its way.
    Asking,
    /// Nobody has answered, and this is why.
    Silence(String),
}

/// The list, and how the user looks at it.
pub(crate) struct State {
    signed: Option<Arc<Signed>>,
    pub(crate) market: Option<Arc<Market>>,
    /// Whether the user looks at the list, and not at the plugins that they have.
    pub(crate) is_open: bool,
    pub(crate) query: Draft,
    pub(crate) group: Option<Group>,
    pub(crate) answer: Answer,
    asked: Option<Instant>,
    /// Counts the questions, so that nobody asks twice.
    round: u64,
    /// The one about which the list says everything.
    pub(crate) unfolded: Option<String>,
    /// Plugins that are on their way.
    pub(crate) coming: BTreeSet<String>,
    /// Newer versions that the user has heard of, and those that do harm.
    told: BTreeSet<(PluginId, String)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            signed: None,
            market: None,
            is_open: false,
            query: Draft::new(MAX_QUERY),
            group: None,
            answer: Answer::None,
            asked: None,
            round: 0,
            unfolded: None,
            coming: BTreeSet::new(),
            told: BTreeSet::new(),
        }
    }
}

/// A list that somebody has read and believes.
type Read = (Arc<Signed>, Arc<Market>);

/// Something about the list.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Look at the list, or at the own plugins.
    Turn(bool),
    /// Whether LANlah may ask for the list.
    Allow(bool),
    /// Whether people nearby may pass it on.
    Pass(bool),
    /// Ask now.
    Ask,
    /// There is an answer. Nothing if there is no newer list.
    Answered(u64, Result<Option<Read>, String>),
    /// Somebody nearby has passed on this one, which is a real one.
    Passed(Read),
    /// It is time to ask again, unless somebody has done that already.
    Again(u64),
    /// Only look through this kind.
    Choose(Option<Group>),
    /// Say everything about one of them, or not any more.
    Unfold(String),
    /// Get one of them.
    Get(String),
    /// It is here, or this is why it is not.
    Got(String, Result<PathBuf, String>),
}

fn act(action: Action) -> Message {
    Message::Market(action)
}

/// Does something that takes a while without anybody waiting for it, not even when LANlah quits.
fn aside<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    then: impl Fn(Option<T>) -> Action + Send + 'static,
) -> Task<Message> {
    let (tell, told) = oneshot::channel();
    std::thread::spawn(move || {
        // Nobody may want to know any more.
        drop(tell.send(work()));
    });
    Task::perform(told, move |result| act(then(result.ok())))
}

/// The list that was here the last time.
fn remember(paths: &Paths) -> Option<Read> {
    let signed = Signed::load(paths)?;
    match signed.open() {
        Ok(market) => Some((Arc::new(signed), Arc::new(market))),
        Err(error) => {
            tracing::debug!(%error, "the last list of plugins is of no use any more");
            None
        }
    }
}

/// Asks for a newer list and keeps it.
fn ask(paths: &Paths, known: Option<&Signed>) -> Result<Option<Read>, String> {
    let work = || -> Result<Option<Read>, market::MarketError> {
        let Some(signed) = Signed::fetch(known)? else {
            return Ok(None);
        };
        let market = signed.open()?;
        signed.store(paths)?;
        Ok(Some((Arc::new(signed), Arc::new(market))))
    };
    work().map_err(|error| error.to_string())
}

impl App {
    /// Reads the list that was here before, and asks for a newer one if the user allows that.
    pub(super) fn open_market(&self) -> Task<Message> {
        let paths = self.paths.clone();
        let read = aside(
            move || remember(&paths),
            // The first round is this one.
            |found| Action::Answered(0, Ok(found.flatten())),
        );
        read.chain(Task::done(act(Action::Again(0))))
    }

    pub(super) fn handle_market(&mut self, action: Action) -> Task<Message> {
        self.menu = None;
        let market = &mut self.market;
        match action {
            Action::Turn(is_open) => {
                market.is_open = is_open;
                let is_old = market.asked.is_none_or(|asked| asked.elapsed() > STALE);
                if is_open && self.settings.plugins.online && is_old {
                    return self.ask_for_market();
                }
            }
            Action::Allow(is_allowed) => {
                self.configure(|settings| settings.plugins.online = is_allowed);
                if is_allowed {
                    return self.ask_for_market();
                }
                self.market.answer = Answer::None;
                self.market.round += 1;
            }
            Action::Ask => return self.ask_for_market(),
            Action::Again(round) => {
                if round == market.round && self.settings.plugins.online {
                    return self.ask_for_market();
                }
            }
            Action::Answered(round, answer) => return self.hear_market(round, answer),
            Action::Passed(read) => return self.hear_market(0, Ok(Some(read))),
            Action::Pass(is_allowed) => {
                self.configure(|settings| settings.plugins.nearby = is_allowed);
                self.pass_market_on();
            }
            Action::Choose(group) => market.group = group,
            Action::Unfold(id) => {
                let is_open = market.unfolded.as_ref() == Some(&id);
                market.unfolded = (!is_open).then_some(id);
            }
            Action::Get(id) => return self.get_plugin(id),
            Action::Got(id, result) => {
                market.coming.remove(&id);
                match result {
                    Ok(path) => {
                        return self.handle_plugins(plugins::Action::Found(path, Source::List));
                    }
                    Err(why) => {
                        tracing::warn!(id, why, "a plugin did not come");
                        let why = i18n::isolate(&why);
                        let text = i18n::tell(self.ui.lang, Phrase::PluginDidNotCome, &why, "");
                        return self.toast(Tone::Bad, text);
                    }
                }
            }
        }
        Task::none()
    }

    fn ask_for_market(&mut self) -> Task<Message> {
        let market = &mut self.market;
        market.round += 1;
        market.asked = Some(Instant::now());
        market.answer = Answer::Asking;
        let (round, known, paths) = (market.round, market.signed.clone(), self.paths.clone());
        aside(
            move || ask(&paths, known.as_deref()),
            move |answer| {
                let nothing = || Err("nobody has asked".to_owned());
                Action::Answered(round, answer.unwrap_or_else(nothing))
            },
        )
    }

    fn hear_market(&mut self, round: u64, answer: Result<Option<Read>, String>) -> Task<Message> {
        let is_first = round == 0;
        if !is_first && round != self.market.round {
            return Task::none();
        }
        let pause = if answer.is_ok() { PAUSE } else { RETRY };
        let market = &mut self.market;
        match answer {
            Ok(found) => {
                market.answer = Answer::None;
                if let Some((signed, read)) = found {
                    // Nobody can go back to a list in which something was still harmless.
                    let is_newer = market
                        .market
                        .as_ref()
                        .is_none_or(|old| old.made <= read.made);
                    if is_newer {
                        (market.signed, market.market) = (Some(signed), Some(read));
                        self.pass_market_on();
                    }
                }
            }
            Err(why) => {
                tracing::debug!(why, "nobody has the list of plugins");
                market.answer = Answer::Silence(why);
            }
        }
        let told = self.follow_market();
        if is_first {
            return told;
        }
        let again = Task::perform(tokio::time::sleep(pause), move |()| {
            act(Action::Again(round))
        });
        Task::batch([told, again])
    }

    /// Lets people nearby know which list is here.
    fn pass_market_on(&self) {
        let (Some(signed), Some(market)) = (&self.market.signed, &self.market.market) else {
            return;
        };
        self.send(Command::Catalogue(Some(Packed {
            made: market.made,
            content: signed.pack().into(),
        })));
    }

    /// Somebody nearby has passed on a list. It is only of use if its keeper has signed it.
    pub(super) fn take_market(&self, content: Vec<u8>) -> Task<Message> {
        let (paths, known) = (self.paths.clone(), self.market.market.clone());
        let look = move || -> Result<Option<Read>, market::MarketError> {
            let signed = Signed::unpack(&content)?;
            let market = signed.open()?;
            if known.is_some_and(|known| known.made >= market.made) {
                return Ok(None);
            }
            signed.store(&paths)?;
            Ok(Some((Arc::new(signed), Arc::new(market))))
        };
        let work = move || {
            look().unwrap_or_else(|error| {
                tracing::warn!(%error, "somebody has passed on a list that is none");
                None
            })
        };
        let (tell, told) = oneshot::channel();
        std::thread::spawn(move || drop(tell.send(work())));
        Task::future(told).then(|found| match found {
            Ok(Some(read)) => Task::done(act(Action::Passed(read))),
            _ => Task::none(),
        })
    }

    /// Stops what does harm, and says once what there is a newer version of.
    pub(super) fn follow_market(&mut self) -> Task<Message> {
        let (Some(house), true) = (self.plugins.house.clone(), self.market.market.is_some()) else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        let residents = self.plugins.residents.iter();
        let mut stops = Vec::new();
        let mut news = Vec::new();
        for resident in residents {
            let name = resident.manifest.name.say(self.ui.lang.code()).to_owned();
            let version = resident.manifest.version.clone();
            if let Some(harm) = self.harm(resident) {
                if resident.mood != Mood::Off {
                    house.switch(resident.id.clone(), false);
                    let why = harm.why.say(self.ui.lang.code()).to_owned();
                    stops.push((resident.id.clone(), version, name, why));
                }
            } else if let Some(offer) = self.update_for(resident) {
                news.push((resident.id.clone(), name, offer.version.clone()));
            }
        }
        for (plugin, version, name, why) in stops {
            // It takes a moment until it is off.
            if !self.market.told.insert((plugin.clone(), version)) {
                continue;
            }
            tracing::warn!(%plugin, "this plugin does harm");
            let text = i18n::tell(self.ui.lang, Phrase::PluginHarmful, &name, &why);
            let about = plugins::about(plugin);
            tasks.push(self.toast_about(Tone::Bad, text, Some(about)));
            let attention = Some(UserAttention::Critical);
            tasks.push(iced::window::request_user_attention(self.window, attention));
        }
        for (plugin, name, version) in news {
            let is_new = self.market.told.insert((plugin.clone(), version.clone()));
            // Whoever looks at their plugins sees it there.
            if is_new && !self.is_about_plugins() {
                let version = i18n::isolate(&version);
                let text = i18n::tell(self.ui.lang, Phrase::PluginIsNewer, &name, &version);
                let about = plugins::about(plugin);
                tasks.push(self.toast_about(Tone::Good, text, Some(about)));
            }
        }
        Task::batch(tasks)
    }

    /// Why nobody should have this plugin, if that is so.
    pub(crate) fn harm(&self, resident: &Resident) -> Option<&Harm> {
        let market = self.market.market.as_ref()?;
        market.harm(&resident.id, &resident.manifest.version)
    }

    /// The newer version of a plugin, if the list has one.
    pub(crate) fn update_for(&self, resident: &Resident) -> Option<&Offer> {
        let offer = self.market.market.as_ref()?.origin(&resident.id)?;
        let is_newer = offer.is_newer_than(&resident.manifest.version);
        (is_newer && offer.rests.is_none()).then_some(offer)
    }

    /// The version of an offer that is here.
    pub(crate) fn has_offer(&self, offer: &Offer) -> Option<&Resident> {
        self.plugins.resident(&offer.plugin())
    }

    /// Everything in the list that fits to what the user looks for, the safest first.
    pub(crate) fn offers(&self) -> Vec<&Offer> {
        let Some(market) = &self.market.market else {
            return Vec::new();
        };
        let words = self.market.query.text().to_lowercase();
        let words: Vec<&str> = words.split_whitespace().collect();
        let lang = self.ui.lang.code();
        let fits = |offer: &&Offer| {
            let is_kind = self.market.group.is_none_or(|group| group.has(offer));
            let texts = [
                offer.name.say(lang),
                offer.name.say("en"),
                offer.about.say(lang),
                offer.about.say("en"),
                &offer.author,
                &offer.id,
            ];
            let texts = texts.join("\n").to_lowercase();
            is_kind && words.iter().all(|word| texts.contains(word))
        };
        let mut offers: Vec<_> = market.plugins.iter().filter(fits).collect();
        offers.sort_by_cached_key(|offer| {
            let points = std::cmp::Reverse((offer.rating.points, offer.stars));
            (points, offer.name.say(lang).to_lowercase())
        });
        offers
    }

    fn get_plugin(&mut self, id: String) -> Task<Message> {
        let offer = self
            .market
            .market
            .as_ref()
            .and_then(|market| market.offer(&id));
        let Some(offer) = offer.filter(|offer| offer.rests.is_none()).cloned() else {
            return Task::none();
        };
        if !self.market.coming.insert(id.clone()) {
            return Task::none();
        }
        let folder = self.paths.data().join("plugins").join("coming");
        let work = move || market::get(&offer, &folder).map_err(|error| error.to_string());
        aside(work, move |result| {
            let nothing = || Err("nobody has asked".to_owned());
            Action::Got(id.clone(), result.unwrap_or_else(nothing))
        })
    }

    /// Pretends that this is the list, whoever has made it, and that the user has asked for it.
    #[cfg(feature = "remote")]
    pub(super) fn imagine_market(&mut self, file: &std::path::Path) -> Task<Message> {
        let content = std::fs::read(file).unwrap_or_default();
        let market = match Market::read(&content) {
            Ok(market) => Arc::new(market),
            Err(error) => {
                tracing::error!(%error, "this is no list");
                return Task::none();
            }
        };
        self.settings.plugins.online = true;
        self.market.asked = Some(Instant::now());
        let signature = "imagined".to_owned();
        let signed = Arc::new(Signed { content, signature });
        self.hear_market(0, Ok(Some((signed, market))))
    }

    /// Somebody has opened a link to a plugin in the list.
    pub(super) fn follow_plugin_link(&mut self, link: &str) -> Task<Message> {
        let id = link.strip_prefix("plugin/").unwrap_or_default();
        self.market.query.set("");
        self.market.group = None;
        self.market.unfolded = Some(id.trim_matches('/').to_owned());
        let page = self.open_page(Page::Plugins);
        Task::batch([page, self.handle_market(Action::Turn(true))])
    }
}
