//! Fills the network with a few people who talk, for trying LANlah alone.
//!
//! ```text
//! cargo run -p lanlah-engine --example company -- <folder> [network]
//! ```
//!
//! They greet everybody they meet, start a group with them, and answer when they
//! are spoken to or called. Whoever sends them a 📞 or asks "Shall we talk?" is
//! called, or finds them in the voice of the group. With a 📺 or "Show us!", two of
//! them show something there. A 📝 or "What is the plan?" gets an answer that uses all
//! of Markdown. Everything they know is kept in the folder. With the name of a network,
//! they stay away from all others; the first line they print does the same for the
//! settings of the application.

use std::collections::{BTreeSet, HashSet};
use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use lanlah_engine::settings::{Activation, Settings};
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::{Command, Content, Engine, Event, Hardware, Kind, Paths};
use lanlah_engine::{Scene, Surroundings, Target, babble};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::sleep;

struct Character {
    name: &'static str,
    about: &'static str,
    greeting: &'static str,
    answers: [&'static str; 3],
}

const CAST: [Character; 4] = [
    Character {
        name: "Salim Al Harthy",
        about: "Building things that spin",
        greeting: "Hey! Good to see you here 👋",
        answers: [
            "Sounds good to me",
            "Haha, *exactly*",
            "Let me check and get back to you",
        ],
    },
    Character {
        name: "نورة",
        about: "قهوة ثم كل شيء آخر",
        greeting: "أهلًا وسهلًا! كيف حالك اليوم؟",
        answers: ["تمام، اتفقنا", "فكرة جميلة 😍", "سأجرب ذلك الليلة"],
    },
    Character {
        name: "Maya",
        about: "",
        greeting: "hiii",
        answers: ["ok!", "lol same", "on it 🔥"],
    },
    Character {
        name: "عمر البلوشي",
        about: "Backend in the morning, football in the evening",
        greeting: "السلام عليكم، جربت النسخة الجديدة؟",
        answers: ["صحيح، حتى أنا لاحظت", "good point", "دقيقة وأرجع لك"],
    },
];

/// Who says what in the group, and which line is an answer to which.
const TALK: [(usize, &str, Option<usize>); 12] = [
    (0, "Alright, who is in for Friday?", None),
    (2, "me obviously", None),
    (1, "أنا معكم، لكن بعد الساعة ٨", None),
    (
        3,
        "Works for me. I can host the server on my PC, **no lag this time**",
        Some(0),
    ),
    (2, "you said that last week 😂", Some(3)),
    (
        3,
        "It is all here: https://github.com/Alyaqdhans/LANlah\n> P2P, no server\nand it starts \
         with `lanlah --data friday`",
        None,
    ),
    (
        0,
        "```\nfn main() {\n    println!(\"see you at 8\");\n}\n```",
        None,
    ),
    (0, "Do not worry, the real one is *slightly* longer", None),
    (1, "ممتاز، سأحضر القهوة ☕ و snacks للجميع", None),
    (2, "🔥🔥", None),
    (
        0,
        "Then it is settled. I will send the details tonight, including the map we picked, the \
         rules, and who plays with whom. If somebody else wants to join, just add them to this \
         group, there is still room for two more.",
        None,
    ),
    (1, "رائع! نلتقي يوم الجمعة إن شاء الله", Some(10)),
];

/// What they answer when somebody wants to know the plan.
const PLANS: [&str; 2] = [
    "# The plan for Friday
Three rounds, **no excuses**. The rest is in `rules.md`.
1. Everybody is on the network by 19:30
2. We make teams
   - Salim and Maya
   - نورة and عمر
3. The first round starts at 20:00

| Round | Map | Players |
|---|:-:|--:|
| 1 | Harbour | 4 |
| 2 | Old town | 8 |
| 3 | *we vote* | 8 |

- [x] The server is ready
- [ ] Snacks
- [ ] Better excuses than ~~last week~~ ever
> Whoever loses brings the coffee.

```rust
fn main() {
    let players = 8; // for now
    println!(\"see you at {players}\");
}
```
All of it is [on GitHub](https://github.com/Alyaqdhans/LANlah) :coffee:",
    "## خطة يوم الجمعة
ثلاث جولات، **بلا أعذار**. الباقي في `rules.md`.
١. الجميع على الشبكة قبل الساعة ٧:٣٠
٢. نقسم الفرق
   - سالم ومايا
   - نورة و Omar
٣. تبدأ الجولة الأولى الساعة ٨

| الجولة | الخريطة | اللاعبون |
|---|:-:|--:|
| ١ | الميناء | ٤ |
| ٢ | البلدة القديمة | ٨ |
| ٣ | *نصوّت* | ٨ |

- [x] الخادم جاهز
- [ ] القهوة والتمر
> من يخسر يحضر القهوة.",
];

struct Actor {
    character: &'static Character,
    engine: Engine,
    me: PeerId,
    events: UnboundedReceiver<Event>,
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let folder = PathBuf::from(
        arguments
            .next()
            .ok_or("usage: company <folder> [network]")?,
    );
    let only = arguments.next();
    let ignored: BTreeSet<String> = lanlah_net::attached()?
        .into_iter()
        .map(|network| network.name)
        .filter(|name| only.as_ref().is_some_and(|only| only != name))
        .collect();
    println!("ignored = {:?}", ignored.iter().collect::<Vec<_>>());
    let mut company = Vec::new();
    for (index, character) in CAST.iter().enumerate() {
        let paths = Paths::within(&folder.join(index.to_string()));
        paths.create()?;
        let mut settings = Settings::default();
        character.name.clone_into(&mut settings.profile.name);
        character.about.clone_into(&mut settings.profile.about);
        settings.network.ignored.clone_from(&ignored);
        settings.voice.activation = Activation::Always;
        // They babble and hear nothing, whatever this computer has.
        let surroundings = Surroundings {
            hardware: Hardware::Imagined {
                microphone: babble(index as u32 + 1),
                speakers: Arc::new(|_| {}),
            },
            ..Surroundings::default()
        };
        let (engine, mut events) = Engine::start_in(paths, settings, surroundings)?;
        let Some(Event::Ready(ready)) = events.blocking_recv() else {
            return Err("the engine stopped right away".into());
        };
        println!("{} is {}", character.name, ready.me);
        company.push(Actor {
            character,
            engine,
            me: ready.me,
            events,
        });
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?;
    runtime.block_on(perform(company));
    Ok(())
}

async fn perform(mut company: Vec<Actor>) {
    let everybody: HashSet<PeerId> = company.iter().map(|actor| actor.me).collect();
    let mut greeted = HashSet::new();
    let mut turn = 0;
    loop {
        for index in 0..company.len() {
            while let Ok(event) = company[index].events.try_recv() {
                match event {
                    Event::Person(person)
                        if person.connection.is_some()
                            && !everybody.contains(&person.id)
                            && !person.profile.name.is_empty()
                            && greeted.insert((index, person.id)) =>
                    {
                        greet(&company[index], person.id).await;
                        if index == company.len() - 1 {
                            play(&mut company, person.id).await;
                        }
                    }
                    Event::Entries {
                        conversation,
                        added,
                        ..
                    } => {
                        let is_invited = added.iter().any(|entry| {
                            !everybody.contains(&entry.author)
                                && matches!(&entry.content, Content::Message { text, .. }
                                    if text.contains('📞') || text == "Shall we talk?")
                        });
                        let is_direct = greeted.iter().any(|(_, peer)| {
                            conversation == ConversationId::direct(company[index].me, *peer)
                        });
                        // One of them prefers to listen from afar.
                        if is_invited && (is_direct || index != company.len() - 1) {
                            let actor = &company[index];
                            sleep(Duration::from_millis(250)).await;
                            actor.engine.send(Command::JoinVoice(conversation));
                            continue;
                        }
                        // Two of them have something to show to whoever asks.
                        let is_curious = added.iter().any(|entry| {
                            !everybody.contains(&entry.author)
                                && matches!(&entry.content, Content::Message { text, .. }
                                    if text.contains('📺') || text == "Show us!")
                        });
                        if is_curious {
                            if index < 2 {
                                let target = Target::Scenery(Scene {
                                    seed: index as u32,
                                    ..Scene::default()
                                });
                                let show = Command::StartShow(target);
                                company[index].engine.send(show);
                            }
                            continue;
                        }
                        let wants_plan = added.iter().any(|entry| {
                            !everybody.contains(&entry.author)
                                && matches!(&entry.content, Content::Message { text, .. }
                                    if text.contains('📝') || text == "What is the plan?")
                        });
                        if wants_plan {
                            if let Some(plan) = PLANS.get(index) {
                                sleep(Duration::from_millis(150)).await;
                                company[index].engine.send(post(conversation, plan, None));
                            }
                            continue;
                        }
                        let is_question = added.iter().any(|entry| {
                            matches!(entry.content, Content::Message { .. })
                                && !everybody.contains(&entry.author)
                        });
                        turn += 1;
                        if is_question && (is_direct || turn % company.len() == index) {
                            answer(&company[index], conversation, turn).await;
                        }
                    }
                    Event::Voices(voices) => {
                        if let Some(caller) = voices.calls.first() {
                            let conversation = ConversationId::direct(company[index].me, *caller);
                            sleep(Duration::from_millis(1500)).await;
                            let answer = Command::JoinVoice(conversation);
                            company[index].engine.send(answer);
                        }
                    }
                    _ => {}
                }
            }
        }
        sleep(Duration::from_millis(50)).await;
    }
}

async fn greet(actor: &Actor, peer: PeerId) {
    actor.engine.send(Command::OpenDirect(peer));
    sleep(Duration::from_millis(150)).await;
    let conversation = ConversationId::direct(actor.me, peer);
    actor
        .engine
        .send(post(conversation, actor.character.greeting, None));
}

fn post(conversation: ConversationId, text: &str, reply_to: Option<OpId>) -> Command {
    Command::Post {
        conversation,
        text: text.to_owned(),
        reply_to,
    }
}

async fn answer(actor: &Actor, conversation: ConversationId, turn: usize) {
    actor.engine.send(Command::Typing(conversation));
    sleep(Duration::from_millis(900)).await;
    let answers = &actor.character.answers;
    actor
        .engine
        .send(post(conversation, answers[turn % answers.len()], None));
}

/// Starts a group with the newcomer and performs the conversation.
async fn play(company: &mut [Actor], newcomer: PeerId) {
    let members: Vec<PeerId> = company[1..]
        .iter()
        .map(|actor| actor.me)
        .chain([newcomer])
        .collect();
    company[0].engine.send(Command::CreateGroup {
        name: "Friday gaming".to_owned(),
        emblem: "🎮".to_owned(),
        members,
    });
    let mut group = None;
    while group.is_none() {
        if let Some(Event::Conversation(info)) = company[0].events.recv().await
            && matches!(info.kind, Kind::Group { .. })
            && info.preview.is_none()
        {
            group = Some(info.id);
        }
    }
    let Some(group) = group else {
        return;
    };
    sleep(Duration::from_millis(400)).await;
    let mut lines: Vec<OpId> = Vec::new();
    for (speaker, text, answered) in TALK {
        let reply_to = answered.and_then(|line| lines.get(line).copied());
        company[speaker].engine.send(post(group, text, reply_to));
        let actor = &mut company[speaker];
        while let Some(event) = actor.events.recv().await {
            let Event::Entries { added, .. } = event else {
                continue;
            };
            let said = added.iter().find(|entry| {
                let is_said =
                    matches!(&entry.content, Content::Message { text: t, .. } if t == text);
                is_said && entry.author == actor.me && entry.conversation == group
            });
            if let Some(said) = said {
                lines.push(said.id);
                break;
            }
        }
        sleep(Duration::from_millis(40)).await;
    }
    for (peer, line, emoji) in [
        (0, 1, "👍"),
        (1, 1, "👍"),
        (3, 4, "😂"),
        (0, 4, "😂"),
        (1, 10, "❤️"),
        (2, 8, "☕"),
    ] {
        company[peer].engine.send(Command::React {
            conversation: group,
            message: lines[line],
            emoji: emoji.to_owned(),
            on: true,
        });
    }
    company[0].engine.send(Command::Pin(group, lines[5], true));
}
