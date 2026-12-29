//! Leads the calls of LANlah to a plugin.

use std::cell::RefCell;
use std::marker::PhantomData;

use crate::bindings::exports::lanlah::plugin::{cards, effects, filters, guest, noise, panels};
use crate::bindings::lanlah::plugin::parts::View;
use crate::{Dealt, Deed, Draft, Event, Plugin, Shown, Sound, Verdict};

/// Where a plugin is while it runs.
pub trait Place: 'static {
    type Plugin: Plugin;

    fn with<T>(work: impl FnOnce(&mut Option<Self::Plugin>) -> T) -> T;
}

/// What LANlah calls.
pub struct Bridge<P>(PhantomData<P>);

/// Lets a plugin do something. LANlah calls nothing before the start.
fn run<P: Place, T>(work: impl FnOnce(&mut P::Plugin) -> T) -> T {
    P::with(|plugin| work(plugin.as_mut().expect("the plugin has not been started")))
}

impl<P: Place> guest::Guest for Bridge<P> {
    fn start() -> Result<(), String> {
        let plugin = P::Plugin::start()?;
        P::with(|place| *place = Some(plugin));
        Ok(())
    }

    fn hear(event: Event) {
        run::<P, _>(|plugin| plugin.hear(event));
    }

    fn act(deed: Deed) {
        run::<P, _>(|plugin| plugin.act(deed));
    }
}

impl<P: Place> panels::Guest for Bridge<P> {
    fn draw(name: String) -> View {
        run::<P, _>(|plugin| plugin.draw(&name).into())
    }
}

impl<P: Place> cards::Guest for Bridge<P> {
    fn draw(card: Dealt) -> View {
        run::<P, _>(|plugin| plugin.draw_card(&card).into())
    }

    fn press(card: Dealt, name: String, value: Option<String>) -> Option<Vec<u8>> {
        run::<P, _>(|plugin| plugin.press(&card, &name, value.as_deref()))
    }
}

impl<P: Place> filters::Guest for Bridge<P> {
    fn before_sending(draft: Draft) -> Verdict {
        run::<P, _>(|plugin| plugin.before_sending(&draft))
    }

    fn before_showing(messages: Vec<Shown>) -> Vec<Option<String>> {
        run::<P, _>(|plugin| {
            let messages = messages.iter();
            messages.map(|one| plugin.before_showing(one)).collect()
        })
    }
}

/// Something that works on voices, as LANlah sees it.
pub struct Machine(RefCell<Box<dyn Sound>>);

impl Machine {
    fn new(name: &str, made: Option<Box<dyn Sound>>) -> Self {
        let sound = made.unwrap_or_else(|| panic!("the code does not know `{name}`"));
        Self(RefCell::new(sound))
    }

    fn run(&self, mut sound: Vec<f32>) -> Vec<f32> {
        self.0.borrow_mut().run(&mut sound);
        sound
    }
}

/// The same, together with where it comes from.
pub struct Cleaner<P>(Machine, PhantomData<P>);

/// The same, together with where it comes from.
pub struct Effect<P>(Machine, PhantomData<P>);

impl<P: Place> noise::Guest for Bridge<P> {
    type Cleaner = Cleaner<P>;
}

impl<P: Place> noise::GuestCleaner for Cleaner<P> {
    fn new(model: String) -> Self {
        Self(Machine::new(&model, P::Plugin::noise(&model)), PhantomData)
    }

    fn clean(&self, sound: Vec<f32>) -> Vec<f32> {
        self.0.run(sound)
    }
}

impl<P: Place> effects::Guest for Bridge<P> {
    type Effect = Effect<P>;
}

impl<P: Place> effects::GuestEffect for Effect<P> {
    fn new(name: String) -> Self {
        Self(Machine::new(&name, P::Plugin::effect(&name)), PhantomData)
    }

    fn change(&self, sound: Vec<f32>) -> Vec<f32> {
        self.0.run(sound)
    }
}
