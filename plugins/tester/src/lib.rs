//! Does everything that a plugin can do, and everything that it should not do. The tests of
//! LANlah tell it what by the name of a deed, and read what came of it in its notes.

use lanlah_plugin::*;

#[derive(Default)]
struct Tester {
    presses: u32,
}

/// Notes what LANlah has answered.
macro_rules! note {
    ($what:expr) => {
        info!("{:?}", $what)
    };
}

/// The words behind a deed, separated by `|`.
fn words<const N: usize>(deed: &Deed) -> [&str; N] {
    let mut words = deed.value().split('|');
    std::array::from_fn(|_| words.next().unwrap_or_default())
}

impl Plugin for Tester {
    fn start() -> Result<Self, String> {
        match keep::get("start").ok().flatten().as_deref() {
            Some(b"fail") => Err("it does not want to".to_owned()),
            Some(b"crash") => panic!("it does not get far"),
            Some(b"hang") => hang(),
            _ => Ok(Self::default()),
        }
    }

    fn hear(&mut self, event: Event) {
        info!("heard {event:?}");
        if let Event::Said(note) = event
            && note.text == "roll please"
        {
            note!(messages::send(&note.chat, "4", Some(&note.id)));
        }
    }

    fn act(&mut self, deed: Deed) {
        let chat = deed.chat().unwrap_or_default();
        match deed.name.as_str() {
            "people" => note!((people::me(), people::all())),
            "person" => note!(people::get(deed.value())),
            "busy" => note!(people::set_presence(people::Presence::Busy)),
            "chats" => note!((chats::all(), chats::current())),
            "with" => note!(chats::with_person(deed.value())),
            "show" => note!(chats::show(chat)),
            "create" => {
                let [name, member] = words(&deed);
                let members = [member.to_owned()];
                note!(chats::create(name, "🎲", chats::Kind::Class, &members));
            }
            "change" => {
                let [name, member] = words(&deed);
                note!(chats::rename(chat, name));
                note!(chats::add(chat, &[member.to_owned()]));
                note!(chats::remove(chat, member));
                note!(chats::mute(chat, true));
                note!(chats::leave(chat));
            }
            "read" => {
                note!(messages::before(chat, None, 10));
                note!(messages::find("one", None, 10));
            }
            "after" => {
                let all = messages::before(chat, None, 10).unwrap_or_default();
                let first = all.first().map_or(0, |note| note.place);
                note!(messages::after(chat, first, 10).map(|notes| notes.len()));
                note!(all.last().map(|note| messages::get(&note.id)));
            }
            "send" => note!(messages::send(chat, deed.value(), None)),
            "flood" => {
                let sent = (0..30).filter(|_| messages::send(chat, "again", None).is_ok());
                note!(sent.count());
            }
            "deal" => {
                let card = Card {
                    kind: "counter".to_owned(),
                    data: vec![7],
                };
                note!(messages::deal(chat, "A counter", &card));
            }
            "touch" => {
                let message = deed.value();
                note!(messages::edit(chat, message, "changed"));
                note!(messages::react(chat, message, "👍", true));
                note!(messages::pin(chat, message, true));
                note!(messages::add_step(chat, message, &[1]));
                note!(messages::delete(chat, message));
            }
            "votes" => note!((votes::open(chat), votes::vote(chat, deed.value(), true))),
            "voice" => {
                note!((voice::now(), voice::talkers()));
                note!(voice::join(chat));
                note!(voice::set_volume(deed.value(), 70));
                note!((voice::mute(true), voice::deafen(true), voice::leave()));
            }
            "renew" => note!(voice::renew()),
            "shows" => {
                note!((shows::all(), shows::choose(), shows::end()));
                note!((shows::watch(deed.value()), shows::leave(deed.value())));
            }
            "files" => {
                let [message, name] = words(&deed);
                note!((files::find(message, 0), files::fetch(message, 0)));
                note!(files::read(message, 0, 1, 3));
                note!(files::send(chat, name, b"hello", "a file"));
            }
            "window" => {
                window::say("well done", window::Tone::Good);
                note!(window::notify("Tester", "something"));
                note!(window::open("panel"));
                note!(window::copy("copied"));
                note!(window::visit("https://example.org/"));
                note!(window::visit("file:///etc/passwd"));
                window::insert("inserted");
                window::redraw();
                window::close();
                note!((window::language(), window::is_dark()));
            }
            "settings" => {
                note!(settings::names().map(|names| names.len() > 50));
                note!(settings::get("appearance.scale"));
                note!(settings::set("appearance.scale", "125"));
                note!(settings::set("appearance.scale", "\"large\""));
                note!(settings::get("nothing"));
            }
            "keep" => {
                let [key, value] = words(&deed);
                note!(keep::set(key, value.as_bytes()));
                note!((keep::get(key), keep::keys("")));
            }
            "forget" => note!(keep::remove(deed.value())),
            "timer" => note!(clock::after(20, deed.value())),
            "time" => note!((clock::now() > 1_700_000_000_000, clock::offset() % 15)),
            "fetch" => {
                let request = web::Request {
                    method: "GET".to_owned(),
                    address: deed.value().to_owned(),
                    headers: Vec::new(),
                    body: Vec::new(),
                };
                note!(web::fetch(&request).map(|answer| answer.status));
            }
            "system" => {
                let random = std::collections::hash_map::RandomState::new();
                let hash = std::hash::BuildHasher::hash_one(&random, 1);
                println!("printed {}", hash != 0);
                eprint!("without an end");
                note!(std::env::vars().count());
                note!(std::fs::read("/etc/passwd").is_err());
                let begin = std::time::Instant::now();
                std::thread::sleep(std::time::Duration::from_millis(30));
                note!((25..500).contains(&begin.elapsed().as_millis()));
            }
            "hang" => hang(),
            "crash" => panic!("on purpose"),
            "hoard" => {
                let mut all = Vec::new();
                loop {
                    all.push(vec![1_u8; 1 << 20]);
                    std::hint::black_box(&all);
                }
            }
            "press" => {
                self.presses += 1;
                window::redraw();
            }
            other => info!("{other}: {} at {:?}", deed.value(), deed.spot),
        }
    }

    fn draw(&mut self, name: &str) -> Drawing {
        Drawing::new()
            .heading(name)
            .text(format!("pressed {} times", self.presses))
            .row(|row| row.main_button("press", "Press").idle_button("Not yet"))
    }

    fn draw_card(&mut self, card: &Dealt) -> Drawing {
        let sum: u32 = card.steps.iter().map(|step| u32::from(step.data[0])).sum();
        Drawing::new()
            .text(format!("{} and {sum}", card.card.data[0]))
            .when(card.is_open, |drawing| {
                drawing.main_button("more", "One more")
            })
    }

    fn press(&mut self, card: &Dealt, name: &str, value: Option<&str>) -> Option<Vec<u8>> {
        info!("pressed {name} {value:?} on {}", card.id);
        (name == "more").then(|| vec![1])
    }

    fn before_sending(&mut self, draft: &Draft) -> Verdict {
        if draft.text.contains("secret") {
            Verdict::Stop("this is a secret".to_owned())
        } else if draft.text.contains("teh") {
            Verdict::Change(draft.text.replace("teh", "the"))
        } else if draft.text == "wait" {
            hang()
        } else {
            Verdict::Pass
        }
    }

    fn before_showing(&mut self, message: &Shown) -> Option<String> {
        message
            .text
            .starts_with("shout ")
            .then(|| message.text.to_uppercase())
    }

    fn noise(model: &str) -> Option<Box<dyn Sound>> {
        let gain = keep::get("gain").ok().flatten();
        let gain = gain.and_then(|gain| String::from_utf8(gain).ok()?.parse().ok());
        match model {
            "half" => Some(Box::new(Gain(gain.unwrap_or(0.5)))),
            "late" => Some(Box::new(Trouble(3, hang))),
            "bad" => Some(Box::new(Trouble(3, || panic!("the model is gone")))),
            _ => None,
        }
    }

    fn effect(name: &str) -> Option<Box<dyn Sound>> {
        (name == "upside-down").then(|| Box::new(Gain(-1.0)) as Box<dyn Sound>)
    }
}

/// Never comes back.
fn hang() -> ! {
    loop {
        std::hint::spin_loop();
    }
}

struct Gain(f32);

impl Sound for Gain {
    fn run(&mut self, block: &mut [f32]) {
        for sample in block {
            *sample *= self.0;
        }
    }
}

/// Works for some blocks.
struct Trouble(u32, fn() -> !);

impl Sound for Trouble {
    fn run(&mut self, _: &mut [f32]) {
        if self.0 == 0 {
            (self.1)();
        }
        self.0 -= 1;
    }
}

export!(Tester);
