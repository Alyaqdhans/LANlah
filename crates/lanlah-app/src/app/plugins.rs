//! Plugins, as the window knows them: which ones there are, what they have drawn, and what they
//! want from it.
//!
//! The house looks after them, and answers with news, like the engine. What a plugin draws is
//! kept here until something about it is different, so nothing has to wait for a plugin.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use iced::Task;
use iced::widget::operation;
use iced::window::{self, UserAttention};
use lanlah_desktop::Hatch;
use lanlah_engine::settings::Made;
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::control::Availability;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::order::Right;
use lanlah_engine::{Command, Commander, Content, Dealt, Entry, Event, Paths, Ready, Settings};
use lanlah_plugins::manifest::{self, Where};
use lanlah_plugins::needs::{Extent, Grants, Need};
use lanlah_plugins::package::ENDING;
use lanlah_plugins::types::{Deed, NoteTone, Part, Spot, Table, View};
use lanlah_plugins::{
    Candidate, Checked, House, Mirror, Mood, News, Player, Program, Request, Resident, Source,
    Surroundings, Who, Wording,
};
use tokio::task::{AbortHandle, JoinSet};

use super::chat::Post;
use super::desktop::arrivals;
use super::dialog::Dialog;
use super::preferences::Page;
use super::{App, FieldName, Menu, Message, Talk, Tone, files, preferences, show};
use crate::ui::field::Draft;
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Lang, Phrase};
use crate::ui::markup::{self, Block};
use crate::ui::orders::Teller;

/// Longest text that somebody can write into something that a plugin has drawn.
const MAX_LINE: usize = 4000;
/// The largest picture that a plugin can draw, in bytes.
const MAX_PICTURE: usize = 1 << 20;
/// Commands that are offered at once.
const OFFERED: usize = 6;

/// Where a plugin draws something.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Stage {
    /// A panel of its own.
    Panel(PluginId, String),
    /// Its page in the settings.
    Page(PluginId, String),
    /// A message.
    Card(PluginId, OpId),
}

impl Stage {
    pub(crate) const fn plugin(&self) -> &PluginId {
        match self {
            Self::Panel(plugin, _) | Self::Page(plugin, _) | Self::Card(plugin, _) => plugin,
        }
    }
}

/// What a plugin has drawn somewhere.
#[derive(Debug, Default)]
pub(crate) struct Canvas {
    /// Nothing until it has done so for the first time.
    pub(crate) view: Option<Arc<View>>,
    /// Its Markdown and its tables, by the number of the part.
    pub(crate) texts: HashMap<usize, Vec<Block>>,
    /// Its pictures, as soon as somebody has looked at them.
    pub(crate) pictures: HashMap<usize, Shown>,
    /// It was asked to draw, and has not answered yet.
    is_asked: bool,
    /// Something is different since it was asked.
    is_stale: bool,
}

/// A picture that a plugin has drawn.
#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub(crate) path: PathBuf,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// What it roughly looks like.
    pub(crate) blur: Vec<u8>,
}

/// A line on which the user writes something for a plugin.
#[derive(Debug)]
struct Written {
    stage: Stage,
    name: String,
    draft: Draft,
    /// What the plugin knows about it.
    told: String,
}

/// What the house knows about the window.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Told {
    lang: Lang,
    is_dark: bool,
    open: Option<ConversationId>,
    availability: Availability,
}

/// What the window knows about plugins.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(super) house: Option<Arc<House>>,
    /// All of them, by name.
    pub(crate) residents: Vec<Resident>,
    /// Whether the house has said who is there.
    pub(super) is_met: bool,
    /// Other programs that the user has let in once.
    pub(crate) programs: Vec<Program>,
    canvases: HashMap<Stage, Canvas>,
    lines: HashMap<u32, Written>,
    next_line: u32,
    /// The one about which the settings say more.
    pub(crate) unfolded: Option<PluginId>,
    /// Whether they say everything about it.
    pub(crate) is_detailed: bool,
    /// The program about which they say more.
    pub(crate) unfolded_program: Option<String>,
    /// Programs that want to be let in, while the user is asked something else.
    asks: Vec<Request>,
    /// Where the menu was in which the user has pressed something of a plugin.
    place: Option<Place>,
    /// Why something of a plugin does not work on the voice of the user.
    pub(crate) faults: HashMap<Made, String>,
    /// Which one of the commands is marked that fit to what is being written.
    pub(crate) marked: usize,
    /// The list of commands does not appear again until something else is written.
    pub(crate) dismissed: Option<String>,
    /// What the house was told last.
    told: Option<Told>,
    /// Lets other programs in, as long as the user wants that.
    hatch: Option<AbortHandle>,
    /// What the user has opened LANlah with.
    opened: Option<PathBuf>,
}

/// Something about plugins.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    News(News),
    /// Looks for a file with a plugin, or for a folder in which the user writes one.
    Search {
        follows: bool,
    },
    Found(PathBuf, Source),
    /// Allows something in a dialog, or does not.
    Grant(Need),
    Switch(PluginId, bool),
    /// Says more about a plugin in the settings, or not any more.
    Unfold(PluginId),
    /// Says everything about it.
    Detail(bool),
    /// Says more about a program, or not any more.
    UnfoldProgram(String),
    Allow(PluginId, Need, Extent),
    /// The same for a program.
    AllowProgram(String, Need, bool),
    Dismiss(String),
    StartAgain(PluginId),
    Remove(PluginId),
    /// Something of a plugin was pressed in a menu.
    Act(PluginId, String, Spot),
    /// Something was pressed in what a plugin has drawn.
    Press(Stage, String, Option<String>),
    /// What plugins think of something that the user is about to send, by its number.
    Checked(ConversationId, u64, Checked),
    /// The same for the new text of a message.
    CheckedEdit(ConversationId, OpId, Checked),
    /// Marks another command.
    Mark(isize),
    /// Takes a command, and gives it at once if it is written out already.
    Take(usize, bool),
    Forget,
    /// Shows a panel.
    Open(PluginId, String, Place),
    /// Lets other programs in, or none.
    Door(bool),
    /// Somebody has looked at a picture that a plugin has drawn, by its number.
    Pictured(Stage, usize, Arc<View>, Option<Shown>),
}

/// Says in the language of the user what a group votes on.
fn wording(me: PeerId) -> Wording {
    Arc::new(move |matter, name, charter, language| {
        let teller = Teller {
            lang: Lang::known(language),
            clock: lanlah_engine::settings::Clock::default(),
            now: i18n::local(lanlah_engine::wire::op::Timestamp::now()),
            me,
            name,
            charter,
        };
        teller.matter(matter)
    })
}

/// Opens the house in which all plugins live. The task passes on what it has to say.
pub(super) fn open(
    ready: &Ready,
    engine: Commander,
    paths: &Paths,
    settings: &Settings,
) -> (Option<Arc<House>>, Task<Message>) {
    let surroundings = Surroundings {
        me: ready.me,
        engine,
        paths: paths.clone(),
        clock: ready.clock.clone(),
        settings: settings.clone(),
        wording: wording(ready.me),
        is_trial: false,
    };
    match House::open(surroundings) {
        Ok((house, news)) => {
            let news = Task::run(arrivals(news), |news| Message::Plugins(Action::News(news)));
            (Some(Arc::new(house)), news)
        }
        Err(error) => {
            tracing::error!(%error, "there are no plugins");
            (None, Task::none())
        }
    }
}

/// Speaks with every program that comes in. Whoever is still here when this is over has to go.
async fn let_in(house: Arc<House>, folder: PathBuf) {
    let mut hatch = match Hatch::open(&folder) {
        Ok(hatch) => hatch,
        Err(error) => {
            tracing::warn!(%error, "no other program can come in");
            return;
        }
    };
    let mut talks = JoinSet::new();
    loop {
        tokio::select! {
            come = hatch.next() => match come {
                Ok((line, program)) => drop(talks.spawn(house.serve(line, program))),
                Err(error) => {
                    tracing::warn!(%error, "no other program can come in any more");
                    return;
                }
            },
            Some(_) = talks.join_next() => {}
        }
    }
}

/// Lets plugins change how messages of others look, before anybody sees them.
pub(super) async fn alter(house: &House, events: &[Event], me: PeerId) -> Vec<(OpId, String)> {
    let mut wanted: HashMap<ConversationId, Vec<(OpId, PeerId, String)>> = HashMap::new();
    for event in events {
        let entries: [&[Entry]; 2] = match event {
            Event::Entries { added, changed, .. } => [added, changed],
            Event::History { entries, .. } | Event::Pinned(_, entries) => [entries, &[]],
            _ => continue,
        };
        for entry in entries.into_iter().flatten() {
            if let Content::Message { text, .. } = &entry.content
                && entry.author != me
                && !text.is_empty()
                && house.filters(entry.conversation, Need::ChangeShown)
            {
                let messages = wanted.entry(entry.conversation).or_default();
                messages.push((entry.id, entry.author, text.clone()));
            }
        }
    }
    let mut altered = Vec::new();
    for (conversation, messages) in wanted {
        let ids: Vec<OpId> = messages.iter().map(|(id, ..)| *id).collect();
        let texts = house.read(conversation, messages).await;
        let texts = ids.into_iter().zip(texts);
        altered.extend(texts.filter_map(|(id, text)| Some((id, text?))));
    }
    altered
}

/// Looks at a picture that a plugin has drawn. Whoever shows it wants to have it in a file.
fn look_at(view: &View, number: usize, folder: &Path) -> Option<Shown> {
    let Part::Picture(picture) = view.parts.get(number)? else {
        return None;
    };
    if picture.data.len() > MAX_PICTURE {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    picture.data.hash(&mut hasher);
    let path = folder.join(format!("{:016x}", hasher.finish()));
    if !path.exists() {
        std::fs::create_dir_all(folder).ok()?;
        std::fs::write(&path, &picture.data).ok()?;
    }
    let look = lanlah_engine::pictures::look(&path)?;
    Some(Shown {
        path,
        width: look.width,
        height: look.height,
        blur: look.blur,
    })
}

/// What stands behind the `/` that somebody has written, and what comes after it.
fn split(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('/')?;
    Some(text.split_once(char::is_whitespace).unwrap_or((text, "")))
}

impl State {
    pub(crate) fn resident(&self, plugin: &PluginId) -> Option<&Resident> {
        self.residents
            .iter()
            .find(|resident| resident.id == *plugin)
    }

    /// Those that run at the moment.
    fn awake(&self) -> impl Iterator<Item = &Resident> {
        self.residents
            .iter()
            .filter(|resident| matches!(resident.mood, Mood::Here(_)))
    }

    /// What a plugin has drawn somewhere.
    pub(crate) fn stage(&self, stage: &Stage) -> Option<(&Stage, &Canvas)> {
        self.canvases.get_key_value(stage)
    }

    /// The number of a line in something that a plugin has drawn.
    pub(crate) fn line(&self, stage: &Stage, name: &str) -> Option<u32> {
        let mut lines = self.lines.iter();
        lines
            .find(|(_, line)| line.stage == *stage && line.name == name)
            .map(|(number, _)| *number)
    }

    pub(crate) fn draft(&self, line: u32) -> Option<&Draft> {
        self.lines.get(&line).map(|line| &line.draft)
    }

    /// Everything of plugins that can have keys of its own.
    pub(crate) fn keys(&self) -> impl Iterator<Item = (Made, &manifest::Key)> {
        self.awake().flat_map(|resident| {
            let keys = resident.manifest.key.iter();
            keys.map(|key| {
                let made = Made {
                    plugin: resident.id.clone(),
                    name: key.name.clone(),
                };
                (made, key)
            })
        })
    }

    /// Models or effects of plugins that are switched on.
    pub(crate) fn voices(&self, is_noise: bool) -> Vec<(Made, &Resident, &manifest::Model)> {
        let residents = self.residents.iter();
        let residents = residents.filter(|resident| resident.mood != Mood::Off);
        let all = residents.flat_map(|resident| {
            let models = if is_noise {
                &resident.manifest.noise
            } else {
                &resident.manifest.effect
            };
            models.iter().map(move |model| {
                let made = Made {
                    plugin: resident.id.clone(),
                    name: model.name.clone(),
                };
                (made, resident, model)
            })
        });
        all.collect()
    }

    /// Buttons of plugins for a place.
    pub(crate) fn buttons(&self, at: Where) -> Vec<(&PluginId, &manifest::Button)> {
        let all = self.awake().flat_map(|resident| {
            let buttons = resident.manifest.button.iter();
            buttons.map(|button| (&resident.id, button))
        });
        all.filter(|(_, button)| button.at == at).collect()
    }

    /// Whether somebody can draw the cards of a plugin.
    pub(crate) fn can_draw(&self, plugin: &PluginId) -> bool {
        self.resident(plugin).is_some_and(|resident| {
            !resident.manifest.card.is_empty() && matches!(resident.mood, Mood::Here(_))
        })
    }

    /// Commands that begin like what somebody has written.
    fn matching<'a>(&'a self, typed: &str) -> Vec<(&'a Resident, &'a manifest::Command)> {
        let mut found: Vec<_> = self
            .awake()
            .flat_map(|resident| {
                let commands = resident.manifest.command.iter();
                commands.map(move |command| (resident, command))
            })
            .filter(|(_, command)| command.name.starts_with(typed))
            .collect();
        found.sort_by_key(|(_, command)| &command.name);
        found.truncate(OFFERED);
        found
    }

    fn stale(&mut self, is_wanted: impl Fn(&Stage) -> bool) {
        for (stage, canvas) in &mut self.canvases {
            canvas.is_stale |= is_wanted(stage);
        }
    }

    /// Keeps what a plugin has drawn.
    fn take(&mut self, stage: &Stage, view: Arc<View>) {
        let texts = view.parts.iter().enumerate();
        let texts = texts.filter_map(|(number, part)| match part {
            Part::Markdown(text) => Some((number, markup::parse(text))),
            Part::Table(table) => Some((number, markup::parse(&written(table)))),
            _ => None,
        });
        let texts = texts.collect();
        for part in &view.parts {
            let Part::Field(field) = part else { continue };
            let known = self.line(stage, &field.name);
            if let Some(line) = known.and_then(|known| self.lines.get_mut(&known)) {
                // What the user writes at the moment is newer than what the plugin knows.
                if line.told != field.value && line.draft.text() == line.told {
                    line.draft.set(&field.value);
                }
                line.told.clone_from(&field.value);
            } else {
                self.next_line += 1;
                let line = Written {
                    stage: stage.clone(),
                    name: field.name.clone(),
                    draft: Draft::with(MAX_LINE, &field.value),
                    told: field.value.clone(),
                };
                self.lines.insert(self.next_line, line);
            }
        }
        let canvas = self.canvases.entry(stage.clone()).or_default();
        // Pictures stay until somebody has looked at the new ones, so that nothing flickers.
        let is_picture = |number: &usize| matches!(view.parts.get(*number), Some(Part::Picture(_)));
        canvas.pictures.retain(|number, _| is_picture(number));
        canvas.view = Some(view);
        canvas.texts = texts;
        canvas.is_asked = false;
    }

    /// Forgets what nobody sees any more, so that it is drawn anew the next time.
    fn clear(&mut self, is_kept: impl Fn(&Stage) -> bool) {
        self.canvases.retain(|stage, _| is_kept(stage));
        self.lines.retain(|_, line| is_kept(&line.stage));
    }
}

impl State {
    pub(super) fn new(house: Option<Arc<House>>, opened: Option<PathBuf>) -> Self {
        Self {
            house,
            opened,
            ..Self::default()
        }
    }
}

impl App {
    // --- For the views --------------------------------------------------------------------------

    /// What a plugin or a program is called.
    pub(crate) fn who(&self, who: &Who) -> String {
        match who {
            Who::Plugin(plugin) => self.plugin_name(plugin),
            Who::Program(name) => name.clone(),
        }
    }

    pub(crate) fn plugin_name(&self, plugin: &PluginId) -> String {
        let resident = self.plugins.resident(plugin);
        resident.map_or_else(
            || plugin.name.clone(),
            |resident| resident.manifest.name.say(self.ui.lang.code()).to_owned(),
        )
    }

    /// What can be done with `/`, as far as it fits to what the user has written.
    pub(crate) fn offered_commands(&self) -> Vec<(&Resident, &manifest::Command)> {
        let Some(chat) = self.current() else {
            return Vec::new();
        };
        let text = chat.draft.text();
        let Some((name, rest)) = split(&text) else {
            return Vec::new();
        };
        // Whoever has written the whole name does not need the list any more.
        let is_done = !rest.is_empty() || text.contains(char::is_whitespace);
        if is_done || self.plugins.dismissed.as_ref() == Some(&text) {
            return Vec::new();
        }
        self.plugins.matching(name)
    }

    /// The command that the user is about to give, and what can stand behind it.
    pub(crate) fn begun_command(&self) -> Option<(&Resident, &manifest::Command)> {
        let text = self.current()?.draft.text();
        let (name, _) = split(&text)?;
        if !text.contains(char::is_whitespace) {
            return None;
        }
        let found = self.plugins.matching(name);
        found.into_iter().find(|(_, command)| command.name == name)
    }

    /// Who looks at a card, and whether they can do something with it.
    fn player(&self, group: ConversationId) -> Player {
        Player {
            me: self.me,
            is_open: self.may(group, self.me, Right::React)
                && self.chats.get(&group).is_some_and(|chat| chat.info.joined),
        }
    }

    // --- What the house gets to know --------------------------------------------------------------

    /// Everything as it is at the moment.
    fn mirror(&self) -> Mirror {
        let mut mirror = Mirror::new(self.me, self.settings.clone());
        mirror.people.clone_from(&self.people);
        let chats = self.chats.iter();
        mirror.chats = chats.map(|(id, chat)| (*id, chat.info.clone())).collect();
        mirror.voices = self.voice.voices.clone();
        let shows = &self.show.shows;
        mirror.own_show.clone_from(&shows.own);
        mirror.shows.clone_from(&shows.others);
        mirror.watched = shows.watched.iter().map(|(peer, _)| *peer).collect();
        mirror.availability = self.availability;
        mirror.current = self.open;
        self.ui.lang.code().clone_into(&mut mirror.language);
        mirror.is_dark = self.ui.colors.is_dark();
        mirror.arriving = self.files.arriving().collect();
        mirror
    }

    /// Tells the house what is different, and lets plugins draw what is in sight.
    pub(super) fn follow_plugins(&mut self) -> Task<Message> {
        let Some(house) = self.plugins.house.clone() else {
            return Task::none();
        };
        let now = Told {
            lang: self.ui.lang,
            is_dark: self.ui.colors.is_dark(),
            open: self.open,
            availability: self.availability,
        };
        let before = self.plugins.told.replace(now.clone());
        let looks = |told: &Told| (told.lang, told.is_dark);
        if before
            .as_ref()
            .is_none_or(|before| looks(before) != looks(&now))
        {
            house.style(now.lang.code(), now.is_dark);
            self.plugins.stale(|_| true);
        }
        if before.as_ref().is_none_or(|before| before.open != now.open) {
            house.turn(now.open);
        }
        if before.is_none_or(|before| before.availability != now.availability) {
            house.set_availability(now.availability);
        }
        self.draw_stages(&house);
        self.ask_next();
        self.follow_hatch(&house);
        let is_new = self.is_new();
        let Some(what) = self.plugins.opened.take_if(|_| !is_new) else {
            return Task::none();
        };
        let link = what.to_str().and_then(|what| what.strip_prefix(LINK));
        if let Some(link) = link {
            return self.follow_plugin_link(link);
        }
        house.look_at(what, Source::File);
        Task::none()
    }

    /// Lets other programs in if the user wants that, and nobody otherwise.
    fn follow_hatch(&mut self, house: &Arc<House>) {
        let is_open = self.plugins.hatch.is_some();
        match self.settings.desktop.programs {
            wanted if wanted == is_open => {}
            false => {
                if let Some(hatch) = self.plugins.hatch.take() {
                    hatch.abort();
                }
            }
            true => {
                let (house, folder) = (Arc::clone(house), self.paths.data().to_owned());
                let task = tokio::spawn(let_in(house, folder));
                self.plugins.hatch = Some(task.abort_handle());
            }
        }
    }

    /// Whether the settings show all plugins at the moment.
    pub(super) fn is_about_plugins(&self) -> bool {
        let form = self.form.as_ref();
        form.is_some_and(|form| form.page == Page::Plugins)
    }

    /// Everything that plugins have to draw at the moment.
    fn stages(&self) -> Vec<Stage> {
        let mut stages = Vec::new();
        let is_here = |plugin: &PluginId| {
            let resident = self.plugins.resident(plugin);
            resident.is_some_and(|resident| matches!(resident.mood, Mood::Here(_)))
        };
        if let Some((Menu::Panel(plugin, name), _)) = &self.menu
            && is_here(plugin)
        {
            stages.push(Stage::Panel(plugin.clone(), name.clone()));
        }
        let is_open = self.is_about_plugins();
        if let Some(plugin) = self.plugins.unfolded.as_ref().filter(|_| is_open)
            && let Some(resident) = self.plugins.resident(plugin)
            && let Some(page) = resident.manifest.page.as_ref().filter(|_| is_here(plugin))
        {
            stages.push(Stage::Page(plugin.clone(), page.name.clone()));
        }
        if self
            .plugins
            .awake()
            .any(|resident| !resident.manifest.card.is_empty())
        {
            let posts = self.current().map_or(&[][..], |chat| &chat.posts);
            stages.extend(posts.iter().filter_map(|post| {
                let plugin = &post.card()?.card.plugin;
                let is_drawn = self.plugins.can_draw(plugin);
                is_drawn.then(|| Stage::Card(plugin.clone(), post.entry.id))
            }));
        }
        stages
    }

    fn draw_stages(&mut self, house: &House) {
        let stages = self.stages();
        // Cards of other conversations are drawn again when somebody goes back there.
        let wanted: HashSet<&Stage> = stages.iter().collect();
        if self.plugins.canvases.len() > stages.len() {
            self.plugins.clear(|stage| wanted.contains(stage));
        }
        for stage in stages {
            let canvas = self.plugins.canvases.entry(stage.clone()).or_default();
            if canvas.is_asked || (canvas.view.is_some() && !canvas.is_stale) {
                continue;
            }
            (canvas.is_asked, canvas.is_stale) = (true, false);
            match &stage {
                Stage::Panel(plugin, name) | Stage::Page(plugin, name) => {
                    house.draw(plugin.clone(), name.clone());
                }
                Stage::Card(_, message) => {
                    let Some(chat) = self.current() else { continue };
                    let post = chat.post(*message);
                    if let Some((post, dealt)) = post.and_then(|post| Some((post, post.card()?))) {
                        let player = self.player(chat.info.id);
                        house.draw_card(*message, dealt, post.entry.author, player);
                    }
                }
            }
        }
    }

    /// Something about these messages is different, so their cards are as well.
    pub(super) fn note_cards(&mut self, changed: &[Entry]) {
        let is_card =
            |entry: &&Entry| matches!(&entry.content, Content::Message { card: Some(_), .. });
        for entry in changed.iter().filter(is_card) {
            self.plugins
                .stale(|stage| matches!(stage, Stage::Card(_, message) if *message == entry.id));
        }
    }

    /// Asks the user about the next program, unless they are busy with something else.
    fn ask_next(&mut self) {
        if self.dialog.is_none() && !self.is_new() && !self.plugins.asks.is_empty() {
            let request = self.plugins.asks.remove(0);
            self.menu = None;
            self.dialog = Some(Dialog::let_in(request));
        }
    }

    /// Somebody has opened a file or a link that belongs to LANlah. The user gets to see it as
    /// soon as they have a name.
    pub(super) fn open_from_outside(&mut self, what: PathBuf) {
        tracing::info!(?what, "somebody has opened this");
        self.plugins.opened = Some(what);
    }

    /// Looks at a file that could be a plugin, and asks the user about it.
    pub(super) fn look_at_plugin(&mut self, path: PathBuf) -> Task<Message> {
        self.handle_plugins(Action::Found(path, Source::File))
    }

    /// Everybody goes home before LANlah quits.
    pub(super) fn close_house(&mut self) {
        if let Some(hatch) = self.plugins.hatch.take() {
            hatch.abort();
        }
        if let Some(house) = self.plugins.house.take() {
            house.close();
        }
    }

    pub(super) fn add_plugin(&mut self, candidate: Box<Candidate>, grants: Grants) {
        if let Some(house) = &self.plugins.house {
            house.add(candidate, grants);
        }
    }

    pub(super) fn answer_program(&mut self, request: &Request, grants: Option<Grants>) {
        if let Some(house) = &self.plugins.house {
            house.answer(request.number, grants);
        }
    }

    // --- News ------------------------------------------------------------------------------------

    fn hear_house(&mut self, news: News) -> Task<Message> {
        match news {
            News::Wanted => {
                if let Some(house) = &self.plugins.house {
                    house.wake(self.mirror());
                }
            }
            News::Residents(residents) => return self.meet_residents(residents),
            News::Candidate(candidate) => {
                self.menu = None;
                if candidate.source == Source::List {
                    // The house has all of it now.
                    let coming = self.paths.data().join("plugins").join("coming");
                    drop(std::fs::remove_dir_all(coming));
                }
                self.dialog = Some(Dialog::add_plugin(*candidate));
                return self.refocus();
            }
            News::NoCandidate(path, why) => {
                tracing::warn!(?path, why, "this is not a plugin");
                let name = path.file_name().unwrap_or(path.as_os_str());
                let name = i18n::embed(&name.to_string_lossy());
                let text = i18n::tell(self.ui.lang, Phrase::NoPlugin, &name, &i18n::isolate(&why));
                return self.toast(Tone::Bad, text);
            }
            News::Added(plugin) => {
                self.plugins.unfolded = Some(plugin.clone());
                if self.is_about_plugins() {
                    // It has just unfolded where the user is looking.
                    return Task::none();
                }
                let name = self.plugin_name(&plugin);
                let text = i18n::tell(self.ui.lang, Phrase::PluginAdded, &name, "");
                return self.toast(Tone::Good, text);
            }
            News::Drawn(plugin, name, view) => {
                // Nobody knows any more which one of them has asked for it, and both can have it.
                let stages = [
                    Stage::Panel(plugin.clone(), name.clone()),
                    Stage::Page(plugin, name),
                ];
                let tasks = stages.map(|stage| self.hang(&stage, &view));
                return Task::batch(tasks);
            }
            News::CardDrawn(plugin, message, view) => {
                return self.hang(&Stage::Card(plugin, message), &view);
            }
            News::Fitted(made, result) => match result {
                Ok(()) => drop(self.plugins.faults.remove(&made)),
                Err(why) => drop(self.plugins.faults.insert(made, why)),
            },
            News::Programs(programs) => self.plugins.programs = programs,
            News::Asks(request) => {
                let name = i18n::embed(&request.name);
                self.plugins.asks.push(request);
                let text = i18n::tell(self.ui.lang, Phrase::ProgramAsks, &name, "");
                self.tell_aside(text, None);
                let attention = Some(UserAttention::Informational);
                return window::request_user_attention(self.window, attention);
            }
            News::AsksNoMore(number) => {
                self.plugins.asks.retain(|request| request.number != number);
                if matches!(&self.dialog, Some(Dialog::LetIn { request, .. }) if request.number == number)
                {
                    self.dialog = None;
                    return self.refocus();
                }
            }
            other => return self.obey(other),
        }
        Task::none()
    }

    /// Shows what a plugin has drawn, if anybody is still there who wants to see it.
    fn hang(&mut self, stage: &Stage, view: &Arc<View>) -> Task<Message> {
        if !self.plugins.canvases.contains_key(stage) {
            return Task::none();
        }
        self.plugins.take(stage, Arc::clone(view));
        let folder = self.paths.data().join("plugins").join("pictures");
        let pictures = view.parts.iter().enumerate();
        let pictures = pictures.filter(|(_, part)| matches!(part, Part::Picture(_)));
        let tasks = pictures.map(|(number, _)| {
            let (stage, view, folder) = (stage.clone(), Arc::clone(view), folder.clone());
            let look = {
                let view = Arc::clone(&view);
                tokio::task::spawn_blocking(move || look_at(&view, number, &folder))
            };
            Task::perform(look, move |shown| {
                let shown = shown.ok().flatten();
                let (stage, view) = (stage.clone(), Arc::clone(&view));
                Message::Plugins(Action::Pictured(stage, number, view, shown))
            })
        });
        Task::batch(tasks.collect::<Vec<_>>())
    }

    /// Does what a plugin or a program wants from the window.
    fn obey(&mut self, news: News) -> Task<Message> {
        match news {
            News::Availability(availability) => self.availability = availability,
            News::Show(conversation) => return self.show(conversation),
            News::ChooseShow => return self.handle_show(show::Action::Choose),
            News::Say(who, text, tone) => {
                let tone = match tone {
                    NoteTone::Good => Tone::Good,
                    NoteTone::Bad => Tone::Bad,
                };
                return self.toast(tone, i18n::attribute(self.ui.lang, &self.who(&who), &text));
            }
            News::Notify(who, title, text) => {
                let name = self.who(&who);
                let title = if title.is_empty() {
                    name
                } else {
                    format!("{} · {name}", i18n::embed(&title))
                };
                self.tell_from(title, text);
            }
            News::Insert(text) => {
                if let Some(chat) = self.current_mut() {
                    chat.draft.insert(&text);
                }
                let edited = self.edited(FieldName::Composer);
                return Task::batch([edited, self.refocus()]);
            }
            News::Copy(text) => return iced::clipboard::write(text),
            News::Visit(address) => return files::open_outside(address),
            News::Configure(settings) => {
                self.settings = *settings;
                self.configure(|_| {});
            }
            News::Open(plugin, name) => {
                let place = match &self.menu {
                    // One panel can lead to another one.
                    Some((Menu::Panel(..), place)) => *place,
                    _ => self.plugins.place.take().unwrap_or(Place::Pointer),
                };
                self.menu = Some((Menu::Panel(plugin, name), place));
            }
            News::Close(plugin) => {
                if matches!(&self.menu, Some((Menu::Panel(open, _), _)) if *open == plugin) {
                    self.menu = None;
                    return self.refocus();
                }
            }
            News::Redraw(plugin) => self.plugins.stale(|stage| *stage.plugin() == plugin),
            _ => {}
        }
        Task::none()
    }

    /// Something about one of the plugins is different.
    fn meet_residents(&mut self, mut residents: Vec<Resident>) -> Task<Message> {
        let lang = self.ui.lang.code();
        residents.sort_by_cached_key(|resident| {
            (
                resident.manifest.name.say(lang).to_lowercase(),
                resident.id.clone(),
            )
        });
        let before = std::mem::replace(&mut self.plugins.residents, residents);
        self.plugins.is_met = true;
        self.wear();
        self.dress(true);
        let was_broken = |plugin: &PluginId| {
            let mut before = before.iter();
            before.any(|old| old.id == *plugin && matches!(old.mood, Mood::Broken(_)))
        };
        let broken = self.plugins.residents.iter();
        let broken = broken
            .filter(|now| matches!(now.mood, Mood::Broken(_)) && !was_broken(&now.id))
            .map(|now| now.id.clone());
        let broken: Vec<_> = broken.collect();
        // Another version may draw something else, and one that is gone nothing any more.
        let same: BTreeSet<_> = self
            .plugins
            .awake()
            .filter(|now| {
                let mut before = before.iter();
                before.any(|old| old.id == now.id && old.hash == now.hash && old.mood == now.mood)
            })
            .map(|now| now.id.clone())
            .collect();
        self.plugins.clear(|stage| same.contains(stage.plugin()));
        if let Some((Menu::Panel(plugin, _), _)) = &self.menu
            && !self.plugins.awake().any(|resident| resident.id == *plugin)
        {
            self.menu = None;
        }
        let toasts = broken.into_iter().map(|plugin| {
            let name = self.plugin_name(&plugin);
            let text = i18n::tell(self.ui.lang, Phrase::PluginStopped, &name, "");
            self.toast_about(Tone::Bad, text, Some(about(plugin)))
        });
        let toasts = Task::batch(toasts.collect::<Vec<_>>());
        Task::batch([toasts, self.follow_market()])
    }

    // --- What the user does -------------------------------------------------------------------------

    pub(super) fn handle_plugins(&mut self, action: Action) -> Task<Message> {
        let Some(house) = self.plugins.house.clone() else {
            return Task::none();
        };
        match action {
            Action::News(news) => return self.hear_house(news),
            Action::Search { follows } => {
                self.menu = None;
                return search(follows);
            }
            Action::Found(path, source) => house.look_at(path, source),
            Action::Grant(need) => {
                let Some(Dialog::AddPlugin { grants, .. } | Dialog::LetIn { grants, .. }) =
                    &mut self.dialog
                else {
                    return Task::none();
                };
                let extent = Extent::Everywhere(!grants.has(need));
                grants.set(need, extent);
            }
            Action::Switch(plugin, is_on) => house.switch(plugin, is_on),
            Action::Unfold(plugin) => {
                self.menu = None;
                let is_open = self.plugins.unfolded.as_ref() == Some(&plugin);
                self.plugins.unfolded = (!is_open).then_some(plugin);
                self.plugins.is_detailed = false;
            }
            Action::Detail(is_detailed) => self.plugins.is_detailed = is_detailed,
            Action::UnfoldProgram(name) => {
                let is_open = self.plugins.unfolded_program.as_ref() == Some(&name);
                self.plugins.unfolded_program = (!is_open).then_some(name);
            }
            Action::Allow(plugin, need, extent) => house.allow(plugin, need, extent),
            Action::AllowProgram(name, need, is_allowed) => {
                house.allow_program(name, need, Extent::Everywhere(is_allowed));
            }
            Action::Dismiss(name) => house.dismiss(name),
            Action::StartAgain(plugin) => house.start_again(plugin),
            Action::Remove(plugin) => house.remove(plugin),
            Action::Act(plugin, name, spot) => {
                // A panel that it opens now takes the place of the menu.
                self.plugins.place = self.menu.take().map(|(_, place)| place);
                house.act(
                    plugin,
                    Deed {
                        name,
                        spot,
                        value: None,
                    },
                );
                return self.refocus();
            }
            Action::Press(stage, name, value) => {
                self.finish_lines(&house, &stage, &name);
                self.press(&house, &stage, name, value);
            }
            Action::Checked(conversation, number, checked) => {
                return self.go_on_sending(conversation, number, checked);
            }
            Action::CheckedEdit(conversation, message, checked) => match checked {
                Checked::Fine(text) => self.send(Command::Edit(conversation, message, text)),
                Checked::Stopped(why) => return self.not_sent(&why),
            },
            Action::Mark(step) => {
                let count = self.offered_commands().len() as isize;
                if count > 0 {
                    let next = self.plugins.marked as isize + step;
                    self.plugins.marked = next.rem_euclid(count) as usize;
                }
            }
            Action::Take(place, gives) => return self.take_command(place, gives),
            Action::Forget => {
                let text = self.current().map(|chat| chat.draft.text());
                self.plugins.dismissed = text;
            }
            Action::Open(plugin, name, place) => {
                self.menu = Some((Menu::Panel(plugin, name), place));
            }
            Action::Pictured(stage, number, view, shown) => {
                let canvas = self.plugins.canvases.get_mut(&stage);
                // By now, there may be something else there.
                let canvas = canvas.filter(|canvas| {
                    let now = canvas.view.as_ref();
                    now.is_some_and(|now| Arc::ptr_eq(now, &view))
                });
                if let Some(canvas) = canvas {
                    match shown {
                        Some(shown) => drop(canvas.pictures.insert(number, shown)),
                        None => drop(canvas.pictures.remove(&number)),
                    }
                }
            }
            Action::Door(is_open) => {
                self.configure(|settings| settings.desktop.programs = is_open);
            }
        }
        Task::none()
    }

    /// Tells a plugin what was written on the other lines, before something else happens.
    fn finish_lines(&mut self, house: &House, stage: &Stage, except: &str) {
        let lines = self.plugins.lines.values_mut();
        let mut finished = Vec::new();
        for line in lines.filter(|line| line.stage == *stage && line.name != except) {
            let text = line.draft.text();
            if text != line.told {
                line.told.clone_from(&text);
                finished.push((line.name.clone(), text));
            }
        }
        for (name, text) in finished {
            self.press(house, stage, name, Some(text));
        }
    }

    fn press(&mut self, house: &House, stage: &Stage, name: String, value: Option<String>) {
        match stage {
            Stage::Panel(plugin, panel) | Stage::Page(plugin, panel) => {
                let spot = Spot::Panel((panel.clone(), self.open.map(|chat| chat.to_string())));
                house.act(plugin.clone(), Deed { name, spot, value });
                // Whatever that has changed is drawn after it.
                self.plugins.stale(|other| other == stage);
            }
            Stage::Card(_, message) => {
                let Some(chat) = self.current() else { return };
                let post = chat.post(*message);
                let Some((post, dealt)) = post.and_then(|post| Some((post, post.card()?))) else {
                    return;
                };
                let conversation = chat.info.id;
                let player = self.player(conversation);
                if player.is_open {
                    let by = post.entry.author;
                    house.press(conversation, *message, dealt, by, player, (name, value));
                }
            }
        }
    }

    /// The user goes on somewhere else. If they have changed something, the plugin gets to know.
    pub(super) fn leave_line(&mut self, number: u32) -> Task<Message> {
        let line = self.plugins.lines.get(&number);
        if line.is_some_and(|line| line.draft.text() != line.told) {
            return self.submit_line(number);
        }
        Task::none()
    }

    /// The user is done with a line in something that a plugin has drawn.
    pub(super) fn submit_line(&mut self, number: u32) -> Task<Message> {
        let Some(house) = self.plugins.house.clone() else {
            return Task::none();
        };
        let Some(line) = self.plugins.lines.get_mut(&number) else {
            return Task::none();
        };
        let text = line.draft.text();
        line.told.clone_from(&text);
        let (stage, name) = (line.stage.clone(), line.name.clone());
        self.press(&house, &stage, name, Some(text));
        Task::none()
    }

    /// The user has pressed the keys for something of a plugin, wherever they are.
    pub(super) fn press_key(&mut self, made: Made) -> Task<Message> {
        let spot = Spot::Key(self.open.map(|chat| chat.to_string()));
        self.handle_plugins(Action::Act(made.plugin, made.name, spot))
    }

    // --- Commands -----------------------------------------------------------------------------------

    /// Does what stands behind a `/`, if a plugin knows it. Everything else is a message.
    pub(super) fn give_command(&mut self, conversation: ConversationId, text: &str) -> bool {
        let Some((name, rest)) = split(text) else {
            return false;
        };
        let found = self.plugins.matching(name);
        let found = found.into_iter().find(|(_, command)| command.name == name);
        let Some((resident, _)) = found else {
            return false;
        };
        let Some(house) = &self.plugins.house else {
            return false;
        };
        let rest = rest.trim();
        house.act(
            resident.id.clone(),
            Deed {
                name: name.to_owned(),
                spot: Spot::Chat(conversation.to_string()),
                value: (!rest.is_empty()).then(|| rest.to_owned()),
            },
        );
        self.plugins.place = None;
        true
    }

    /// Writes the rest of a command that was chosen from the list.
    fn take_command(&mut self, place: usize, gives: bool) -> Task<Message> {
        let found = self.offered_commands();
        let name = found.get(place).map(|(_, command)| command.name.clone());
        if let (Some(name), Some(chat)) = (name, self.current_mut()) {
            if gives && chat.draft.text() == format!("/{name}") {
                return self.talk(Talk::Send);
            }
            chat.draft.set(&format!("/{name} "));
        }
        self.plugins.marked = 0;
        let edited = self.edited(FieldName::Composer);
        let focus = operation::focus(FieldName::Composer.id());
        Task::batch([edited, focus])
    }

    // --- Before something is sent or shown ------------------------------------------------------------

    /// Lets plugins look at a message that is about to be sent. Nothing if none of them wants to.
    pub(super) fn check(
        &self,
        conversation: ConversationId,
        text: &str,
        then: impl Fn(Checked) -> Action + Send + 'static,
    ) -> Option<Task<Message>> {
        let house = self.plugins.house.as_ref()?;
        if text.is_empty() || !house.filters(conversation, Need::ChangeSent) {
            return None;
        }
        let check = house.check(conversation, text.to_owned());
        Some(Task::perform(check, move |checked| {
            Message::Plugins(then(checked))
        }))
    }

    fn go_on_sending(
        &mut self,
        conversation: ConversationId,
        number: u64,
        checked: Checked,
    ) -> Task<Message> {
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return Task::none();
        };
        let Some(place) = chat.outgoing.iter().position(|one| one.number == number) else {
            return Task::none();
        };
        match checked {
            Checked::Fine(text) => {
                chat.outgoing[place].text = text;
                chat.outgoing[place].is_checked = true;
                self.dispatch(conversation);
                Task::none()
            }
            Checked::Stopped(why) => {
                // What was written is not lost.
                let message = chat.outgoing.remove(place);
                if chat.draft.is_blank() {
                    chat.draft.set(&message.text);
                }
                chat.files.extend(message.files);
                self.not_sent(&why)
            }
        }
    }

    fn not_sent(&mut self, why: &str) -> Task<Message> {
        let text = i18n::tell(self.ui.lang, Phrase::PluginRefuses, &i18n::embed(why), "");
        self.toast(Tone::Bad, text)
    }
}

/// A table as everybody can write one, so that it looks like those in messages.
fn written(table: &Table) -> String {
    let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
    let columns = columns.max(table.head.len()).clamp(1, 20);
    let row = |cells: &[String]| {
        let cells = (0..columns).map(|column| {
            let cell = cells.get(column).map_or("", String::as_str);
            cell.replace(['\n', '\r'], " ").replace('|', "\\|")
        });
        format!("| {} |\n", cells.collect::<Vec<_>>().join(" | "))
    };
    let mut text = row(&table.head);
    text.push('|');
    text.push_str(&" --- |".repeat(columns));
    text.push('\n');
    text.extend(table.rows.iter().map(|cells| row(cells)));
    text
}

/// Whether a file says that it is a plugin.
pub(crate) fn is_plugin(path: &Path) -> bool {
    let ending = path.extension();
    ending.is_some_and(|ending| ending.eq_ignore_ascii_case(ENDING))
}

/// How links begin that lead to LANlah.
const LINK: &str = "lanlah:";

/// What somebody has opened outside of LANlah, if it belongs there: a plugin as a file, or a link.
/// Some desktops write down the address of a file instead of its path.
pub(crate) fn opened(word: &OsStr) -> Option<PathBuf> {
    let text = word.to_str().unwrap_or_default();
    if text.starts_with(LINK) {
        return Some(word.into());
    }
    let path = match text.strip_prefix("file://") {
        Some(address) => PathBuf::from(unescape(address)?),
        None => PathBuf::from(word),
    };
    // The LANlah that is running already is in another folder.
    let path = std::path::absolute(path).ok()?;
    is_plugin(&path).then_some(path)
}

/// Puts letters back that were written as `%20` and the like. Nothing if that leads nowhere.
fn unescape(address: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(address.len());
    let mut rest = address.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let digits = [rest.next()?, rest.next()?];
            let digits = std::str::from_utf8(&digits).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// Leads to everything about a plugin.
pub(super) fn about(plugin: PluginId) -> Message {
    Message::Preferences(preferences::Action::About(plugin))
}

/// Lets the user look for a plugin, or for a folder in which they write one.
fn search(follows: bool) -> Task<Message> {
    let dialog = rfd::AsyncFileDialog::new();
    let chosen = async move {
        if follows {
            dialog.pick_folder().await
        } else {
            let dialog = dialog.add_filter("LANlah", &[ENDING]);
            dialog.pick_file().await
        }
    };
    Task::perform(chosen, move |found| {
        found.map_or(Message::CloseMenu, |found| {
            let path = found.path().to_owned();
            let source = if follows {
                Source::Folder(path.clone())
            } else {
                Source::File
            };
            Message::Plugins(Action::Found(path, source))
        })
    })
}

impl Dialog {
    /// Asks whether a plugin should be added. What it could do before, it can still do, and
    /// whatever it asks for the first time is part of the question.
    fn add_plugin(candidate: Candidate) -> Self {
        let needs = candidate.manifest.needs.keys().copied();
        let mut grants = Grants::of(needs.clone());
        if let Some((_, before)) = &candidate.before {
            for need in needs.filter(|need| before.is_known(*need)) {
                grants.set(need, before.extent(need).clone());
            }
        }
        Self::AddPlugin {
            candidate: Box::new(candidate),
            grants,
        }
    }

    fn let_in(request: Request) -> Self {
        let grants = Grants::of(request.needs.keys().copied());
        Self::LetIn { request, grants }
    }
}

impl Post {
    /// What a plugin draws instead of the text.
    pub(crate) fn card(&self) -> Option<&Dealt> {
        match &self.entry.content {
            Content::Message { card, .. } => card.as_ref(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_looks_like_one_in_a_message() {
        let words = |words: &[&str]| words.iter().map(ToString::to_string).collect();
        let table = Table {
            head: words(&["Name", "Points"]),
            rows: vec![words(&["a|b", "3"]), words(&["two\nlines"])],
        };
        let text = written(&table);
        assert_eq!(
            text,
            "| Name | Points |\n| --- | --- |\n| a\\|b | 3 |\n| two lines |  |\n"
        );
        let blocks = markup::parse(&text);
        assert!(matches!(&blocks[..], [Block::Table(table)] if table.rows.len() == 2));
    }

    #[test]
    fn a_command_has_a_name_and_a_rest() {
        assert_eq!(split("/roll 2d6 now"), Some(("roll", "2d6 now")));
        assert_eq!(split("/roll"), Some(("roll", "")));
        assert_eq!(split("/roll\n2d6"), Some(("roll", "2d6")));
        assert_eq!(split("roll"), None);
        assert_eq!(split(" /roll"), None);
        assert_eq!(split("/"), Some(("", "")));
    }
}
