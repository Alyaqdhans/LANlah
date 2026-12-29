//! The thread that looks after everybody.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::op::Timestamp;
use lanlah_engine::{Command, Crate, Settings};
use tokio::sync::mpsc::UnboundedSender;

use super::callers::Caller;
use super::fitting::Voices;
use super::lodgers::{
    GONE, HOME, Life, Lodger, PACKAGE, State, Then, clear, folder_name, open, read_code,
};
use super::{Candidate, Filter, Filters, News, Order, Resident, Source, Surroundings};
use crate::author::{self, Stamp};
use crate::guest::{self, Birth, Report};
use crate::manifest::Topic;
use crate::mirror::Mirror;
use crate::needs::{Extent, Grants, Need};
use crate::package::{Package, PackageError, write_whole};
use crate::programs::Programs;
use crate::sandbox::Sandbox;
use crate::types::{Happening, LogLevel};
use crate::visitor::Shared;

/// How often somebody looks whether a plugin has changed that its author is working on.
const GLANCE: Duration = Duration::from_millis(700);

pub(super) struct Worker {
    pub(super) shared: Arc<Shared>,
    pub(super) folder: PathBuf,
    pub(super) orders: Sender<Order>,
    pub(super) lodgers: BTreeMap<PluginId, Lodger>,
    pub(super) sandbox: Option<Arc<Sandbox>>,
    /// How often any plugin was started.
    pub(super) runs: u64,
    pub(super) is_awake: Arc<AtomicBool>,
    pub(super) filters: Filters,
    pub(super) settings: Settings,
    pub(super) voices: Voices,
    pub(super) programs: Programs,
    pub(super) callers: BTreeMap<u64, Caller>,
}

impl Worker {
    pub(super) fn new(
        surroundings: Surroundings,
        news: UnboundedSender<News>,
        orders: Sender<Order>,
        is_awake: Arc<AtomicBool>,
        filters: Filters,
    ) -> Self {
        let Surroundings {
            me,
            engine,
            paths,
            clock,
            settings,
            wording,
        } = surroundings;
        let mirror = Mirror::new(me, settings.clone());
        let folder = paths.data().join(HOME);
        Self {
            programs: Programs::load(&folder),
            callers: BTreeMap::new(),
            folder,
            shared: Arc::new(Shared::new(
                mirror,
                engine,
                paths,
                clock,
                news,
                orders.clone(),
                wording,
            )),
            orders,
            lodgers: BTreeMap::new(),
            sandbox: None,
            runs: 0,
            is_awake,
            filters,
            settings,
            voices: Voices::default(),
        }
    }

    pub(super) fn run(mut self, inbox: &Receiver<Order>) {
        self.move_in();
        if !self.programs.program.is_empty() {
            self.publish_programs();
        }
        loop {
            let is_watching = self.lodgers.values().any(|lodger| {
                matches!(lodger.state.source, Source::Folder(_)) && lodger.state.is_on
            });
            let order = if is_watching {
                inbox.recv_timeout(GLANCE)
            } else {
                inbox.recv().map_err(RecvTimeoutError::from)
            };
            match order {
                Ok(Order::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(order) => self.handle(order),
                Err(RecvTimeoutError::Timeout) => self.glance(),
            }
        }
        self.move_out(inbox);
    }

    // --- Coming and going ------------------------------------------------------------------------

    /// Finds everybody who was here before.
    fn move_in(&mut self) {
        let Ok(folders) = fs::read_dir(&self.folder) else {
            // Nobody has ever added one.
            return;
        };
        let folders = folders.flatten().map(|entry| entry.path());
        for folder in folders.filter(|folder| folder.is_dir()) {
            if folder.join(GONE).exists() {
                drop(fs::remove_dir_all(&folder));
                continue;
            }
            match open(&folder) {
                Ok((id, lodger)) => {
                    self.lodgers.insert(id, lodger);
                }
                Err(error) => tracing::warn!(?folder, error, "a plugin cannot be read"),
            }
        }
        if self.lodgers.is_empty() {
            return;
        }
        let all: Vec<_> = self.lodgers.keys().cloned().collect();
        for id in &all {
            if self.lodgers[id].state.is_on {
                self.start(id);
            }
        }
        self.publish();
        self.fit();
    }

    /// Gives everybody a moment to end.
    fn move_out(&mut self, inbox: &Receiver<Order>) {
        if self.voices.number > 0 {
            self.shared.engine.send(Command::Fit(Crate::default()));
        }
        let mut waiting = 0;
        for lodger in self.lodgers.values() {
            if let Life::Runs { handle, .. } = &lodger.life {
                handle.stop();
                waiting += 1;
            }
        }
        while waiting > 0 {
            match inbox.recv_timeout(Duration::from_millis(500)) {
                Ok(Order::Report(_, _, Report::Ended(_))) => waiting -= 1,
                Ok(_) => {}
                // Whoever waits for a server now is ended together with everything else.
                Err(_) => break,
            }
        }
    }

    /// Tells the window about all of them, and updates who looks at messages.
    pub(super) fn publish(&self) {
        let filters = self
            .lodgers
            .values()
            .filter_map(|lodger| match &lodger.life {
                Life::Runs {
                    handle,
                    talents: Some(talents),
                    ..
                } if talents.filters => Some(Filter {
                    grants: Arc::clone(&lodger.grants),
                    handle: handle.clone(),
                }),
                _ => None,
            });
        let filters = filters.collect();
        *self.filters.write().unwrap_or_else(PoisonError::into_inner) = filters;
        self.rest();
        let residents = self.lodgers.iter().map(|(id, lodger)| Resident {
            id: id.clone(),
            manifest: Arc::clone(&lodger.manifest),
            files: Arc::clone(&lodger.files),
            hash: lodger.hash,
            size: lodger.size,
            source: lodger.state.source.clone(),
            added: Timestamp::from_millis(lodger.state.added),
            grants: lodger.state.grants.clone(),
            mood: lodger.mood(),
            status: Arc::clone(&lodger.status),
            folder: lodger.folder.clone(),
        });
        self.shared.tell(News::Residents(residents.collect()));
    }

    pub(super) fn sandbox(&mut self) -> Result<Arc<Sandbox>, String> {
        if let Some(sandbox) = &self.sandbox {
            return Ok(Arc::clone(sandbox));
        }
        let sandbox = Sandbox::new().map_err(|error| error.to_string())?;
        Ok(Arc::clone(self.sandbox.insert(Arc::new(sandbox))))
    }

    /// Starts a plugin that is there and does not run.
    fn start(&mut self, id: &PluginId) {
        let life = self.begin(id).unwrap_or_else(Life::Broken);
        if let Some(lodger) = self.lodgers.get_mut(id) {
            lodger.life = life;
        }
    }

    fn begin(&mut self, id: &PluginId) -> Result<Life, String> {
        let lodger = self.lodgers.get(id).ok_or("it is not there")?;
        if !lodger.has_life() {
            return Ok(Life::Quiet);
        }
        if !self.is_awake.load(Ordering::Relaxed) {
            self.shared.tell(News::Wanted);
            return Ok(Life::Waiting);
        }
        let sandbox = self.sandbox()?;
        self.runs += 1;
        let number = self.runs;
        let lodger = self.lodgers.get_mut(id).ok_or("it is not there")?;
        let code = match lodger.code.take() {
            Some(code) => code,
            None => read_code(lodger)?,
        };
        let report = {
            let (orders, id) = (self.orders.clone(), id.clone());
            move |report| drop(orders.send(Order::Report(id.clone(), number, report)))
        };
        let handle = guest::start(Birth {
            id: id.clone(),
            manifest: Arc::clone(&lodger.manifest),
            code,
            folder: lodger.folder.clone(),
            grants: Arc::clone(&lodger.grants),
            shared: Arc::clone(&self.shared),
            status: Arc::clone(&lodger.status),
            sandbox,
            report: Box::new(report),
        });
        let handle = handle.map_err(|error| error.to_string())?;
        Ok(Life::Runs {
            number,
            handle,
            talents: None,
        })
    }

    /// Ends a plugin if it runs, and goes on with something else after that.
    fn end(&mut self, id: &PluginId, then: Then) {
        let Some(lodger) = self.lodgers.get_mut(id) else {
            return;
        };
        match &mut lodger.life {
            Life::Runs { number, handle, .. } => {
                handle.stop();
                let number = *number;
                lodger.life = Life::Ends { number, then };
            }
            // Whatever was wanted last counts.
            Life::Ends { then: before, .. } => *before = then,
            _ => self.go_on(id, then),
        }
    }

    fn go_on(&mut self, id: &PluginId, then: Then) {
        match then {
            Then::Rest => {
                if let Some(lodger) = self.lodgers.get_mut(id) {
                    lodger.life = Life::Off;
                }
            }
            Then::Again => self.start(id),
            Then::Replace(candidate, grants) => self.settle(&candidate, grants),
            Then::Leave => {
                if let Some(lodger) = self.lodgers.remove(id) {
                    clear(&lodger.folder);
                }
            }
        }
    }

    /// Writes down a plugin and starts it. If there was another version of it, that one does
    /// not run any more.
    fn settle(&mut self, candidate: &Candidate, grants: Grants) {
        let id = candidate.id.clone();
        let before = self.lodgers.remove(&id);
        let folder = self.folder.join(folder_name(&id));
        let state = State {
            // Whoever adds something wants to have it.
            is_on: true,
            added: before.as_ref().map_or_else(
                || self.shared.clock.now().as_millis(),
                |before| before.state.added,
            ),
            source: candidate.source.clone(),
            grants,
        };
        let written = fs::create_dir_all(&folder)
            .and_then(|()| write_whole(&folder.join(PACKAGE), &candidate.package))
            .map_err(PackageError::File)
            .and_then(|()| Package::read(&candidate.package));
        match written {
            Ok(package) => {
                // It may be here again although it could not be removed before.
                drop(fs::remove_file(folder.join(GONE)));
                let mut lodger = Lodger::new(package, folder, state);
                if let Source::Folder(folder) = &lodger.state.source {
                    lodger.stamps = [Stamp::of(folder); 2];
                }
                lodger.write();
                self.lodgers.insert(id.clone(), lodger);
                self.start(&id);
                self.renew(&id);
                self.publish();
                self.shared.tell(News::Added(id));
            }
            Err(error) => {
                let place = PathBuf::from(&id.name);
                self.shared
                    .tell(News::NoCandidate(place, error.to_string()));
                if let Some(before) = before {
                    self.lodgers.insert(id.clone(), before);
                    self.start(&id);
                }
            }
        }
        self.publish();
    }

    // --- What somebody wants ------------------------------------------------------------------------

    fn handle(&mut self, order: Order) {
        match order {
            Order::Wake(mirror) => {
                *self.shared.change() = *mirror;
                let all = self.lodgers.iter();
                let all = all.filter(|(_, lodger)| matches!(lodger.life, Life::Waiting));
                let all: Vec<_> = all.map(|(id, _)| id.clone()).collect();
                for id in &all {
                    self.start(id);
                }
                self.publish();
                self.welcome();
            }
            Order::Hear(event) => self.hear(&event),
            Order::Turn(current) => {
                self.shared.change().current = current;
                let current = current.map(|chat| chat.to_string());
                self.tell(Topic::Chats, None, || Happening::Turned(current.clone()));
            }
            Order::Configure(settings) => {
                self.settings = Settings::clone(&settings);
                self.shared.change().settings = *settings;
                self.tell(Topic::Settings, None, || Happening::Settings);
                self.fit();
            }
            Order::Style(language, is_dark) => {
                let mut mirror = self.shared.change();
                mirror.language = language;
                mirror.is_dark = is_dark;
            }
            Order::SetAvailability(availability) => {
                self.shared.change().availability = availability;
            }
            Order::LookAt(path, source) => {
                let news = match self.candidate(&path, source) {
                    Ok(candidate) => News::Candidate(Box::new(candidate)),
                    Err(error) => News::NoCandidate(path, error.to_string()),
                };
                self.shared.tell(news);
            }
            Order::Add(candidate, mut grants) => {
                grants.keep_only(&candidate.manifest.needs.keys().copied().collect());
                let id = candidate.id.clone();
                if self.lodgers.contains_key(&id) {
                    self.end(&id, Then::Replace(candidate, grants));
                    self.publish();
                } else {
                    self.settle(&candidate, grants);
                }
            }
            Order::Remove(id) => {
                self.end(&id, Then::Leave);
                self.fit();
                self.publish();
            }
            Order::Switch(id, is_on) => self.switch(&id, is_on),
            Order::Again(id) => {
                self.end(&id, Then::Again);
                self.publish();
            }
            Order::Allow(id, need, extent) => self.allow(&id, need, extent),
            Order::Give(id, task) => {
                if let Some(Lodger {
                    life: Life::Runs { handle, .. },
                    ..
                }) = self.lodgers.get(&id)
                {
                    handle.give(task);
                }
            }
            Order::Report(id, number, report) => self.report(&id, number, report),
            Order::Renew(id) => self.renew(&id),
            Order::Fit(number, machines, results) => {
                // The user may have chosen something else while that was prepared.
                if number == self.voices.number {
                    self.shared.engine.send(Command::Fit(Crate::new(machines)));
                    for (made, result) in results {
                        self.shared.tell(News::Fitted(made, result));
                    }
                }
            }
            Order::Scrap(scrap) => {
                drop(scrap);
                self.sweep();
            }
            Order::Visit(visit) => self.visit(visit),
            Order::Quit => {}
        }
    }

    // --- What the user changes ---------------------------------------------------------------------

    fn switch(&mut self, id: &PluginId, is_on: bool) {
        let Some(lodger) = self.lodgers.get_mut(id) else {
            return;
        };
        if lodger.state.is_on != is_on {
            lodger.state.is_on = is_on;
            lodger.write();
            self.end(id, if is_on { Then::Again } else { Then::Rest });
            self.fit();
        }
        self.publish();
    }

    fn allow(&mut self, id: &PluginId, need: Need, extent: Extent) {
        let Some(lodger) = self.lodgers.get_mut(id) else {
            return;
        };
        if !lodger.manifest.needs.contains_key(&need) {
            return;
        }
        lodger.state.grants.set(need, extent);
        set(&lodger.grants, lodger.state.grants.clone());
        lodger.write();
        if need == Need::OwnVoice {
            self.fit();
        }
        self.publish();
    }

    /// Looks at a file, or at a folder in which somebody writes a plugin.
    fn candidate(&self, path: &Path, source: Source) -> Result<Candidate, PackageError> {
        let bytes = if let Source::Folder(folder) = &source {
            let key = author::key(&self.shared.paths)?;
            Package::pack(folder, &key)?
        } else {
            Package::load(path)?
        };
        let package = Package::read(&bytes)?;
        let before = self.lodgers.get(&package.id);
        let contents = package.files();
        Ok(Candidate {
            contents: contents
                .map(|(name, size)| (name.to_owned(), size))
                .collect(),
            before: before
                .map(|lodger| (lodger.manifest.version.clone(), lodger.state.grants.clone())),
            hash: package.hash,
            size: package.size,
            id: package.id,
            manifest: Arc::new(package.manifest),
            source,
            package: Arc::new(bytes),
        })
    }

    /// Takes over what somebody has changed who works on a plugin, once they are done.
    fn glance(&mut self) {
        let mut changed = Vec::new();
        for (id, lodger) in &mut self.lodgers {
            let Source::Folder(folder) = &lodger.state.source else {
                continue;
            };
            if !lodger.state.is_on {
                continue;
            }
            let (now, [taken, seen]) = (Stamp::of(folder), lodger.stamps);
            lodger.stamps[1] = now;
            // Compilers write for a while.
            if now != taken && now == seen {
                lodger.stamps[0] = now;
                changed.push((id.clone(), folder.clone()));
            }
        }
        for (id, folder) in changed {
            let now = self.shared.clock.now();
            match self.candidate(&folder, Source::Folder(folder.clone())) {
                Ok(candidate) if candidate.id == id => {
                    let grants = self
                        .lodgers
                        .get(&id)
                        .map(|lodger| lodger.state.grants.clone());
                    self.handle(Order::Add(Box::new(candidate), grants.unwrap_or_default()));
                }
                Ok(_) => {}
                Err(error) => {
                    if let Some(lodger) = self.lodgers.get(&id) {
                        let text = format!("the new version cannot be used: {error}");
                        lodger.status.note(now, LogLevel::Error, &text);
                    }
                }
            }
        }
    }

    /// Removes what could not be removed before, because it was still in use.
    fn sweep(&self) {
        let Ok(folders) = fs::read_dir(&self.folder) else {
            return;
        };
        for folder in folders.flatten().map(|entry| entry.path()) {
            if folder.join(GONE).exists() {
                drop(fs::remove_dir_all(folder));
            }
        }
    }

    // --- What plugins say --------------------------------------------------------------------------

    fn report(&mut self, id: &PluginId, number: u64, report: Report) {
        let Some(lodger) = self.lodgers.get_mut(id) else {
            return;
        };
        let (current, is_ending) = match &lodger.life {
            Life::Runs { number, .. } => (*number, false),
            Life::Ends { number, .. } => (*number, true),
            _ => return,
        };
        if current != number {
            return;
        }
        match report {
            Report::Started(found) => {
                if let Life::Runs { talents, .. } = &mut lodger.life {
                    *talents = Some(found);
                    self.publish();
                }
            }
            Report::Drawn(name, view) if !is_ending => {
                let news = News::Drawn(id.clone(), name, Arc::new(view));
                self.shared.tell(news);
            }
            Report::CardDrawn(message, view) if !is_ending => {
                let news = News::CardDrawn(id.clone(), message, Arc::new(view));
                self.shared.tell(news);
            }
            Report::Drawn(..) | Report::CardDrawn(..) => {}
            Report::Ended(reason) => {
                let before = std::mem::replace(&mut lodger.life, Life::Off);
                if let Life::Ends { then, .. } = before {
                    self.go_on(id, then);
                } else if let Some(reason) = reason {
                    lodger.life = Life::Broken(reason);
                }
                self.publish();
            }
        }
    }
}

pub(super) fn set(shared: &RwLock<Grants>, grants: Grants) {
    *shared.write().unwrap_or_else(PoisonError::into_inner) = grants;
}
