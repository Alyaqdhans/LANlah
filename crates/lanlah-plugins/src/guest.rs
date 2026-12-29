//! A plugin while it runs. Each one has a thread of its own, so none of them has to wait for
//! another one, and nobody has to wait for any of them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use lanlah_engine::Command;
use lanlah_engine::wire::card::{MAX_MOVE, PluginId};
use lanlah_engine::wire::id::{ConversationId, OpId};
use tokio::sync::oneshot;
use wasmtime::Store;
use wasmtime::component::{ComponentNamedList, Lift, Lower, TypedFunc};

use crate::keep::Keep;
use crate::manifest::Manifest;
use crate::needs::Grants;
use crate::own::Own;
use crate::sandbox::{HasRoom, Room, Running, Sandbox, SandboxError};
use crate::status::Status;
use crate::types::{Dealt, Deed, Draft, Happening, LogLevel, Shown, Verdict, View};
use crate::visitor::{Shared, Visitor, Who};

/// How long a plugin may take to get going. Some languages need a while.
const START: Duration = Duration::from_secs(10);
/// How long anything else may take.
const WORK: Duration = Duration::from_secs(2);
/// Things that can wait for a plugin. Whoever is slower than that does not hear of everything.
const WAITING: usize = 500;

/// What belongs to a plugin while it runs.
pub(crate) struct Guest {
    pub(crate) visitor: Visitor,
    room: Room,
}

impl HasRoom for Guest {
    fn room(&self) -> &Room {
        &self.room
    }

    fn room_mut(&mut self) -> &mut Room {
        &mut self.room
    }
}

impl Guest {
    /// Does something that the plugin has asked for.
    pub(crate) fn ask<T>(&self, call: &'static str, work: impl FnOnce(&Visitor) -> T) -> T {
        self.visitor.status.count(call);
        if call == "web.fetch" {
            // It cannot do anything about a slow server.
            self.room.watch.wait(|| work(&self.visitor))
        } else {
            work(&self.visitor)
        }
    }
}

/// Something for a plugin to do.
#[derive(Debug)]
pub(crate) enum Task {
    Hear(Box<Happening>),
    Act(Deed),
    /// Draw a panel or a page.
    Draw(String),
    DrawCard(OpId, Box<Dealt>),
    /// The user has pressed something on a card.
    Press(ConversationId, OpId, Box<Dealt>, String, Option<String>),
    /// Look at something before it is sent, or shown.
    Check(Draft, oneshot::Sender<Verdict>),
    Read(Vec<Shown>, oneshot::Sender<Vec<Option<String>>>),
    /// Only look at the clock, because it is another time all of a sudden.
    Wonder,
    /// Nobody wants it any more.
    End,
}

/// What a plugin can do, going by what it offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Talents {
    /// Draws panels or a page in the settings.
    pub draws: bool,
    /// Draws cards.
    pub deals: bool,
    /// Looks at messages before they are sent or shown.
    pub filters: bool,
}

/// What a plugin has to say to the house.
#[derive(Debug)]
pub(crate) enum Report {
    /// It is there.
    Started(Talents),
    /// It has drawn a panel or a page.
    Drawn(String, View),
    /// It has drawn a card.
    CardDrawn(OpId, View),
    /// It does not run any more, and why if nobody has asked for that.
    Ended(Option<String>),
}

/// Everything that a plugin needs to come to life.
pub(crate) struct Birth {
    pub(crate) id: PluginId,
    pub(crate) manifest: Arc<Manifest>,
    pub(crate) code: Vec<u8>,
    pub(crate) folder: PathBuf,
    pub(crate) grants: Arc<RwLock<Grants>>,
    pub(crate) shared: Arc<Shared>,
    pub(crate) status: Arc<Status>,
    pub(crate) sandbox: Arc<Sandbox>,
    pub(crate) report: Box<dyn Fn(Report) + Send>,
}

/// The way to a plugin that runs.
#[derive(Clone, Debug)]
pub(crate) struct Handle {
    tasks: Sender<Task>,
    waiting: Arc<AtomicUsize>,
    is_over: Arc<AtomicBool>,
}

impl Handle {
    /// Gives it something to do.
    pub(crate) fn give(&self, task: Task) {
        let is_event = matches!(task, Task::Hear(_));
        if is_event && self.waiting.load(Ordering::Relaxed) >= WAITING {
            return;
        }
        self.waiting.fetch_add(1, Ordering::Relaxed);
        // It may just have ended. The house hears of that anyway.
        drop(self.tasks.send(task));
    }

    /// Ends it, even if it is busy. It says so once it is over.
    pub(crate) fn stop(&self) {
        self.is_over.store(true, Ordering::Relaxed);
        self.give(Task::End);
    }
}

/// Brings a plugin to life, on a thread of its own.
pub(crate) fn start(birth: Birth) -> std::io::Result<Handle> {
    let (tasks, inbox) = mpsc::channel();
    let handle = Handle {
        tasks,
        waiting: Arc::default(),
        is_over: Arc::default(),
    };
    let (waiting, is_over) = (Arc::clone(&handle.waiting), Arc::clone(&handle.is_over));
    thread::Builder::new()
        .name(format!("plugin {}", birth.id.name))
        .spawn(move || live(&birth, &inbox, &waiting, &is_over))?;
    Ok(handle)
}

fn live(birth: &Birth, inbox: &Receiver<Task>, waiting: &AtomicUsize, is_over: &Arc<AtomicBool>) {
    let (status, clock) = (Arc::clone(&birth.status), birth.shared.clock.clone());
    let end = match Life::begin(birth, Arc::clone(is_over)) {
        Ok(mut life) => {
            (birth.report)(Report::Started(life.talents()));
            life.go_on(inbox, waiting, &birth.report)
        }
        Err(error) => Err(error),
    };
    // Whatever happens because somebody has switched it off is no surprise.
    let reason = end.err().filter(|_| !is_over.load(Ordering::Relaxed));
    let reason = reason.map(|error| error.to_string());
    if let Some(reason) = &reason {
        tracing::warn!(plugin = %birth.id, reason, "a plugin has stopped");
        status.note(clock.now(), LogLevel::Error, reason);
    }
    (birth.report)(Report::Ended(reason));
}

type Call<Params, Results> = Option<TypedFunc<Params, Results>>;
/// A card, what was pressed on it, and what was chosen there.
type Pressed = (Dealt, String, Option<String>);

/// What a plugin offers.
struct Offers {
    start: Call<(), (Result<(), String>,)>,
    hear: Call<(Happening,), ()>,
    act: Call<(Deed,), ()>,
    draw: Call<(String,), (View,)>,
    draw_card: Call<(Dealt,), (View,)>,
    press: Call<Pressed, (Option<Vec<u8>>,)>,
    before_sending: Call<(Draft,), (Verdict,)>,
    before_showing: Call<(Vec<Shown>,), (Vec<Option<String>>,)>,
}

struct Life {
    running: Running<Guest>,
    offers: Offers,
}

impl Life {
    fn begin(birth: &Birth, is_over: Arc<AtomicBool>) -> Result<Self, SandboxError> {
        let component = birth.sandbox.prepare(&birth.code, &birth.folder)?;
        let keep = Keep::open(&birth.folder.join("keep.db"));
        let keep = keep.inspect_err(|error| {
            tracing::warn!(plugin = %birth.id, %error, "a plugin cannot keep anything");
        });
        let manifest = &birth.manifest;
        let panels = manifest.panel.iter().map(|panel| panel.name.clone());
        let own = Own::new(keep.ok(), panels.collect(), manifest.web.clone());
        let clock = birth.shared.clock.clone();
        let status = Arc::clone(&birth.status);
        let guest = Guest {
            room: birth
                .sandbox
                .room(manifest.memory(), Arc::clone(&status), clock, is_over),
            visitor: Visitor::new(
                Who::Plugin(birth.id.clone()),
                Arc::clone(&birth.grants),
                Arc::clone(&birth.shared),
                status,
                own,
                manifest.card.iter().map(|card| card.name.clone()).collect(),
                birth.folder.join("outbox"),
            ),
        };
        let mut running = birth.sandbox.plugin(&component, guest, START)?;
        let offers = Offers {
            start: running.find("guest", "start")?,
            hear: running.find("guest", "hear")?,
            act: running.find("guest", "act")?,
            draw: running.find("panels", "draw")?,
            draw_card: running.find("cards", "draw")?,
            press: running.find("cards", "press")?,
            before_sending: running.find("filters", "before-sending")?,
            before_showing: running.find("filters", "before-showing")?,
        };
        let mut life = Self { running, offers };
        if let Some(missing) = life.missing(manifest) {
            let why = format!("plugin.toml says more than the code can do: no {missing}");
            return Err(SandboxError::Code(why));
        }
        if let Some(start) = life.offers.start {
            let (answer,) = life.call(START, start, ())?;
            answer.map_err(SandboxError::Crashed)?;
        }
        Ok(life)
    }

    /// Something that the plugin would need for what stands in its `plugin.toml`.
    fn missing(&self, manifest: &Manifest) -> Option<&'static str> {
        let acts = !manifest.button.is_empty()
            || !manifest.command.is_empty()
            || !manifest.key.is_empty()
            || !manifest.hears.is_empty();
        if acts && self.offers.act.is_none() {
            Some("guest")
        } else if (!manifest.panel.is_empty() || manifest.page.is_some())
            && self.offers.draw.is_none()
        {
            Some("panels")
        } else if !manifest.card.is_empty() && self.offers.draw_card.is_none() {
            Some("cards")
        } else {
            None
        }
    }

    fn talents(&self) -> Talents {
        Talents {
            draws: self.offers.draw.is_some(),
            deals: self.offers.draw_card.is_some(),
            filters: self.offers.before_sending.is_some(),
        }
    }

    /// Calls something that the plugin offers.
    fn call<Params, Results>(
        &mut self,
        limit: Duration,
        what: TypedFunc<Params, Results>,
        with: Params,
    ) -> Result<Results, SandboxError>
    where
        Params: ComponentNamedList + Lower,
        Results: ComponentNamedList + Lift + 'static,
    {
        let result = self
            .running
            .run(limit, |store: &mut Store<Guest>, _| what.call(store, with));
        let guest = self.running.store.data();
        let (worked, memory) = (guest.room.watch.worked(), guest.room.limits.memory());
        guest.visitor.status.has_worked(worked, memory);
        result
    }

    fn visitor(&self) -> &Visitor {
        &self.running.store.data().visitor
    }

    /// Does one thing after the other, until nobody wants it any more.
    fn go_on(
        &mut self,
        inbox: &Receiver<Task>,
        waiting: &AtomicUsize,
        report: &dyn Fn(Report),
    ) -> Result<(), SandboxError> {
        loop {
            let now = self.visitor().instant();
            for name in self.visitor().own.due(now) {
                self.hear(Happening::Timer(name))?;
            }
            let task = match self.visitor().own.next_timer() {
                Some(time) => inbox.recv_timeout(time.saturating_duration_since(now)),
                None => inbox.recv().map_err(RecvTimeoutError::from),
            };
            match task {
                Ok(task) if !matches!(task, Task::End) => {
                    waiting.fetch_sub(1, Ordering::Relaxed);
                    self.work(task, report)?;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Ok(_) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }

    fn hear(&mut self, happening: Happening) -> Result<(), SandboxError> {
        match self.offers.hear {
            Some(hear) => self.call(WORK, hear, (happening,)),
            None => Ok(()),
        }
    }

    fn work(&mut self, task: Task, report: &dyn Fn(Report)) -> Result<(), SandboxError> {
        match task {
            Task::Hear(happening) => self.hear(*happening)?,
            Task::Act(deed) => {
                if let Some(act) = self.offers.act {
                    self.visitor().pressed.set(Some(Instant::now()));
                    self.call(WORK, act, (deed,))?;
                }
            }
            Task::Draw(name) => {
                if let Some(draw) = self.offers.draw {
                    let (view,) = self.call(WORK, draw, (name.clone(),))?;
                    report(Report::Drawn(name, sound(view)?));
                }
            }
            Task::DrawCard(message, card) => {
                if let Some(draw) = self.offers.draw_card {
                    let (view,) = self.call(WORK, draw, (*card,))?;
                    report(Report::CardDrawn(message, sound(view)?));
                }
            }
            Task::Press(chat, message, card, name, value) => {
                if let Some(press) = self.offers.press {
                    self.visitor().pressed.set(Some(Instant::now()));
                    let (step,) = self.call(WORK, press, (*card, name, value))?;
                    if let Some(step) = step {
                        self.step(chat, message, step);
                    }
                }
            }
            Task::Check(draft, answer) => {
                let verdict = match self.offers.before_sending {
                    Some(check) => self.call(WORK, check, (draft,))?.0,
                    None => Verdict::Pass,
                };
                // Whoever has asked may have lost patience.
                drop(answer.send(verdict));
            }
            Task::Read(messages, answer) => {
                let count = messages.len();
                let mut texts = match self.offers.before_showing {
                    Some(read) => self.call(WORK, read, (messages,))?.0,
                    None => Vec::new(),
                };
                texts.resize(count, None);
                drop(answer.send(texts));
            }
            Task::Wonder | Task::End => {}
        }
        Ok(())
    }

    /// Tells everybody what the user has done with a card. The user has pressed something for
    /// that, so the plugin does not need to be allowed to write.
    fn step(&self, conversation: ConversationId, message: OpId, data: Vec<u8>) {
        let visitor = self.visitor();
        if data.len() > MAX_MOVE {
            let text = "a step has up to 1 KiB";
            let now = visitor.shared.clock.now();
            visitor.status.note(now, LogLevel::Warning, text);
            return;
        }
        visitor.shared.engine.send(Command::Move {
            conversation,
            message,
            data,
        });
    }
}

/// Makes sure that something can be drawn.
fn sound(view: View) -> Result<View, SandboxError> {
    let error = || SandboxError::Crashed("it has drawn something that makes no sense".to_owned());
    view.is_sound().then_some(view).ok_or_else(error)
}
