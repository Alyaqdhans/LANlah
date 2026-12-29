//! Other programs that are here at the moment, and those that want to come in.

use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};

use super::News;
use super::lodgers::Life;
use super::worker::{Worker, set};
use crate::needs::{Extent, Grants, Need};
use crate::programs::{self, Ear, Hello, Newcomer, Request, Visit, Welcome};
use crate::status::Status;
use crate::types::Fault;

/// Most programs that can be here at the same time.
const CALLERS: usize = 32;

/// A program that is here at the moment.
pub(super) struct Caller {
    /// Nothing until it was let in.
    pub(super) name: Option<String>,
    pub(super) grants: Arc<RwLock<Grants>>,
    pub(super) status: Arc<Status>,
    pub(super) ear: Option<Ear>,
    /// What it has said, while the user decides.
    pub(super) hello: Option<Hello>,
    /// It was let in, but nobody knows yet what holds. With its key, if that is a new one.
    pub(super) pass: Option<Pass>,
}

/// Lets a program in.
pub(super) struct Pass(Option<String>);

impl Worker {
    pub(super) fn visit(&mut self, visit: Visit) {
        match visit {
            Visit::Meet(newcomer) => self.meet(newcomer),
            Visit::Hello(number, hello) => self.hello(number, hello),
            Visit::Answer(number, grants) => self.answer(number, grants),
            Visit::Listen(number, ear) => {
                if let Some(caller) = self.callers.get_mut(&number) {
                    caller.ear = Some(ear);
                }
            }
            Visit::Leave(number) => {
                let caller = self.callers.remove(&number);
                if caller.is_some_and(|caller| caller.hello.is_some()) {
                    self.shared.tell(News::AsksNoMore(number));
                }
                self.rest();
            }
            Visit::Allow(name, need, extent) => self.allow_program(&name, need, extent),
            Visit::Dismiss(name) => {
                self.programs.program.retain(|program| program.name != name);
                self.programs.save(&self.folder);
                // Whatever it may do from now on is nothing.
                for caller in self.callers.values_mut() {
                    if caller.name.as_ref() == Some(&name) {
                        set(&caller.grants, Grants::default());
                        caller.ear = None;
                    }
                }
                self.publish_programs();
            }
        }
    }

    pub(super) fn publish_programs(&self) {
        let all = self.programs.program.clone();
        self.shared.tell(News::Programs(all));
    }

    fn meet(&mut self, newcomer: Newcomer) {
        let number = newcomer.number;
        if self.callers.len() >= CALLERS {
            tracing::warn!("too many programs want something at the same time");
            return;
        }
        let shared = Arc::clone(&self.shared);
        let outbox = self.folder.join("outbox");
        if let Err(error) = programs::listen(newcomer, shared, outbox) {
            tracing::warn!(%error, "nobody can listen to a program");
            return;
        }
        let caller = Caller {
            name: None,
            grants: Arc::default(),
            status: Arc::default(),
            ear: None,
            hello: None,
            pass: None,
        };
        self.callers.insert(number, caller);
    }

    fn hello(&mut self, number: u64, hello: Hello) {
        let now = self.shared.clock.now().as_millis();
        let known = hello.key.as_ref();
        let known = known.and_then(|key| self.programs.with_key(&hello.name, key));
        let mut before = None;
        if let Some(program) = known {
            before = Some(program.grants.clone());
            // Whoever needs more than before has to ask for that.
            if hello
                .needs
                .keys()
                .all(|need| program.needs.contains_key(need))
            {
                program.used = now;
                let grants = program.grants.clone();
                self.programs.save(&self.folder);
                self.publish_programs();
                self.admit(number, hello, grants, None);
                return;
            }
        }
        let is_asking = self.callers.values().any(|caller| caller.hello.is_some());
        let Some(caller) = self.callers.get_mut(&number) else {
            return;
        };
        if is_asking {
            let fault = Fault::failed("the user is asked by another program at the moment");
            drop(hello.answer.send(Err(fault)));
            return;
        }
        let request = Request {
            number,
            name: hello.name.clone(),
            path: hello.path.clone(),
            needs: hello.needs.clone(),
            before,
        };
        caller.hello = Some(hello);
        self.shared.tell(News::Asks(request));
    }

    fn answer(&mut self, number: u64, grants: Option<Grants>) {
        let Some(caller) = self.callers.get_mut(&number) else {
            return;
        };
        let Some(hello) = caller.hello.take() else {
            return;
        };
        let Some(mut grants) = grants else {
            let fault = Fault::NotAllowed("hello".to_owned());
            drop(hello.answer.send(Err(fault)));
            return;
        };
        grants.keep_only(&hello.needs.keys().copied().collect());
        let request = Request {
            number,
            name: hello.name.clone(),
            path: hello.path.clone(),
            needs: hello.needs.clone(),
            before: None,
        };
        let now = self.shared.clock.now().as_millis();
        match self.programs.admit(request, grants.clone(), now) {
            Ok(key) => {
                self.programs.save(&self.folder);
                self.publish_programs();
                self.admit(number, hello, grants, Some(key));
            }
            Err(fault) => drop(hello.answer.send(Err(fault))),
        }
    }

    /// Lets a program in, once somebody knows what holds.
    fn admit(&mut self, number: u64, hello: Hello, grants: Grants, key: Option<String>) {
        let Some(caller) = self.callers.get_mut(&number) else {
            return;
        };
        caller.name = Some(hello.name.clone());
        caller.hello = Some(hello);
        caller.pass = Some(Pass(key));
        set(&caller.grants, grants);
        if self.is_awake.load(Ordering::Relaxed) {
            self.welcome();
        } else {
            self.shared.tell(News::Wanted);
        }
    }

    /// Answers everybody who was let in and still waits.
    pub(super) fn welcome(&mut self) {
        for caller in self.callers.values_mut() {
            if let Some(Pass(key)) = caller.pass.take()
                && let Some(hello) = caller.hello.take()
            {
                let welcome = Welcome {
                    name: hello.name,
                    key,
                    grants: Arc::clone(&caller.grants),
                    status: Arc::clone(&caller.status),
                };
                // It may have left in the meantime.
                drop(hello.answer.send(Ok(welcome)));
            }
        }
    }

    fn allow_program(&mut self, name: &str, need: Need, extent: Extent) {
        let mut all = self.programs.program.iter_mut();
        let Some(program) = all.find(|program| program.name == name) else {
            return;
        };
        if !program.needs.contains_key(&need) {
            return;
        }
        program.grants.set(need, extent);
        let grants = program.grants.clone();
        self.programs.save(&self.folder);
        for caller in self.callers.values() {
            if caller.name.as_deref() == Some(name) {
                set(&caller.grants, grants.clone());
            }
        }
        self.publish_programs();
    }

    /// Does not listen to what happens any more if nobody wants to know.
    pub(super) fn rest(&self) {
        let is_wanted = !self.callers.is_empty()
            || self.lodgers.values().any(|lodger| {
                matches!(
                    lodger.life,
                    Life::Runs { .. } | Life::Waiting | Life::Ends { .. }
                )
            });
        if !is_wanted {
            self.is_awake.store(false, Ordering::Relaxed);
        }
    }
}
