//! What works on the voice of the user, and how it gets there.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread;

use lanlah_engine::settings::{Made, Noise};
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::clock::Clock;
use lanlah_engine::{Machine, Machines};

use super::Order;
use super::lodgers::read_code;
use super::worker::Worker;
use crate::needs::Need;
use crate::sandbox::Sandbox;
use crate::status::Status;
use crate::voices::{self, Kind};

/// What works on the voice of the user, or is about to.
#[derive(Default)]
pub(super) struct Voices {
    pub(super) noise: Option<Made>,
    pub(super) effect: Option<Made>,
    /// How often something else was wanted.
    pub(super) number: u64,
}

impl Worker {
    /// What of this can be used: its plugin is here, on, and may do that.
    fn usable(&self, made: Option<&Made>, kind: Kind) -> Option<Made> {
        let made = made?;
        let lodger = self.lodgers.get(&made.plugin)?;
        let models = match kind {
            Kind::Noise => &lodger.manifest.noise,
            Kind::Effect => &lodger.manifest.effect,
        };
        let is_there = models.iter().any(|model| model.name == made.name);
        let may = lodger.state.is_on && lodger.state.grants.has(Need::OwnVoice);
        (is_there && may).then(|| made.clone())
    }

    /// Prepares what the user wants to work on their voice, if that is not there yet.
    pub(super) fn fit(&mut self) {
        let voice = &self.settings.voice;
        let model = voice.model.as_ref().filter(|_| voice.noise == Noise::Added);
        let noise = self.usable(model, Kind::Noise);
        let effect = self.usable(voice.effect.as_ref(), Kind::Effect);
        if noise != self.voices.noise || effect != self.voices.effect {
            (self.voices.noise, self.voices.effect) = (noise, effect);
            self.fit_again();
        }
    }

    /// Something about the models of a plugin is different.
    pub(super) fn renew(&mut self, id: &PluginId) {
        let voices = [&self.voices.noise, &self.voices.effect];
        if voices.into_iter().flatten().any(|made| made.plugin == *id) {
            self.fit_again();
        } else {
            self.fit();
        }
    }

    /// Prepares everything anew that works on the voice.
    fn fit_again(&mut self) {
        self.voices.number += 1;
        let number = self.voices.number;
        let mut wanted = Vec::new();
        for (kind, made) in [
            (Kind::Noise, &self.voices.noise),
            (Kind::Effect, &self.voices.effect),
        ] {
            let Some(made) = made else { continue };
            let Some(lodger) = self.lodgers.get(&made.plugin) else {
                continue;
            };
            wanted.push(Wanted {
                kind,
                made: made.clone(),
                code: read_code(lodger),
                folder: lodger.folder.clone(),
                memory: lodger.manifest.memory(),
                status: Arc::clone(&lodger.status),
            });
        }
        let orders = self.orders.clone();
        if wanted.is_empty() {
            drop(orders.send(Order::Fit(number, Machines::default(), Vec::new())));
            return;
        }
        let sandbox = self.sandbox();
        let clock = self.shared.clock.clone();
        // Models can be large.
        let started = thread::Builder::new()
            .name("plugin voices".to_owned())
            .spawn(move || {
                let mut machines = Machines::default();
                let mut results = Vec::new();
                for one in wanted {
                    let (kind, made) = (one.kind, one.made.clone());
                    let machine = build(&sandbox, one, clock.clone(), &orders);
                    let place = match kind {
                        Kind::Noise => &mut machines.noise,
                        Kind::Effect => &mut machines.effect,
                    };
                    let result = machine.map(|machine| *place = Some(machine));
                    results.push((made, result));
                }
                drop(orders.send(Order::Fit(number, machines, results)));
            });
        if let Err(error) = started {
            tracing::warn!(%error, "nothing can work on the voice");
        }
    }
}

/// Something that is about to work on the voice of the user.
struct Wanted {
    kind: Kind,
    made: Made,
    code: Result<Vec<u8>, String>,
    folder: PathBuf,
    memory: usize,
    status: Arc<Status>,
}

fn build(
    sandbox: &Result<Arc<Sandbox>, String>,
    wanted: Wanted,
    clock: Clock,
    orders: &Sender<Order>,
) -> Result<Box<dyn Machine>, String> {
    let sandbox = sandbox.as_ref().map_err(String::clone)?;
    let code = wanted.code?;
    let orders = orders.clone();
    let order = voices::Order {
        kind: wanted.kind,
        name: wanted.made.name,
        code: &code,
        folder: &wanted.folder,
        memory: wanted.memory,
        status: wanted.status,
        clock,
    };
    let scrap = move |scrap| drop(orders.send(Order::Scrap(scrap)));
    voices::build(sandbox, order, Box::new(scrap)).map_err(|error| error.to_string())
}
