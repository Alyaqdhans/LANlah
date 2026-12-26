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
//! of Markdown. In their group, one of them proposes a rule, and the newcomer decides about
//! it. After a 📚 or "Keep writing!", they write a lot as soon as whoever asked for it is
//! gone, so that there is something to catch up with; every further 📚 means as much again.
//! One of them also sends a large file then, and sends it again to whoever asks for it. With
//! a 📎 or "Send me something!", they send files and a folder at once.
//! Everything they know is kept in the
//! folder. With the name of a network, they stay away from all others; the first line they
//! print does the same for the settings of the application.

use std::collections::{BTreeSet, HashSet};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lanlah_engine::settings::{Activation, Settings};
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::Rule;
use lanlah_engine::{Command, Content, Draft, Engine, Event, Hardware, Kind, Notice, Paths};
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
    (2, "me obviosly", None),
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

/// Messages they write for each 📚 while somebody is away.
const MEANWHILE: usize = 3000;

struct Actor {
    character: &'static Character,
    /// Where their files are.
    desk: PathBuf,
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
        // Slow enough to see something of it.
        settings.files.upload = 100;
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
            desk: folder.join(index.to_string()).join("desk"),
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

/// What somebody else wants from them.
#[derive(Clone, Copy)]
enum Wish {
    /// An answer.
    Hear,
    Talk,
    Watch,
    /// To know the plan.
    Know,
    /// Something to catch up with: so many messages.
    Miss(usize),
    /// Files.
    Get,
}

impl Wish {
    fn of(text: &str) -> Self {
        let says = |emoji: char, sentence: &str| text.contains(emoji) || text == sentence;
        if says('📚', "Keep writing!") {
            Self::Miss(text.matches('📚').count().max(1) * MEANWHILE)
        } else if says('📎', "Send me something!") {
            Self::Get
        } else if says('📞', "Shall we talk?") {
            Self::Talk
        } else if says('📺', "Show us!") {
            Self::Watch
        } else if says('📝', "What is the plan?") {
            Self::Know
        } else {
            Self::Hear
        }
    }
}

async fn perform(mut company: Vec<Actor>) {
    let everybody: HashSet<PeerId> = company.iter().map(|actor| actor.me).collect();
    let mut greeted = HashSet::new();
    let mut turn = 0;
    // Where a lot has to be written, how much, and who has to be gone first.
    let mut meanwhile: Option<(ConversationId, usize, PeerId)> = None;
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
                    Event::Person(person) if person.connection.is_none() => {
                        let gone = meanwhile.take_if(|(.., reader)| *reader == person.id);
                        if let Some((conversation, count, _)) = gone {
                            write_a_lot(&company, conversation, count).await;
                            let recording = [("last friday.mkv", 130_000_000)];
                            send_files(&mut company[3], conversation, "", &recording).await;
                        }
                    }
                    Event::Entries {
                        conversation,
                        added,
                        ..
                    } => {
                        let wish = added.iter().find_map(|entry| match &entry.content {
                            Content::Message { text, .. } if !everybody.contains(&entry.author) => {
                                Some((Wish::of(text), entry.author))
                            }
                            _ => None,
                        });
                        turn += 1;
                        let Some((wish, reader)) = wish else {
                            continue;
                        };
                        if let Wish::Miss(count) = wish {
                            meanwhile = Some((conversation, count, reader));
                        }
                        if let Wish::Get = wish {
                            give_files(&mut company[index], index, conversation).await;
                            continue;
                        }
                        let actor = &company[index];
                        let is_direct = conversation == ConversationId::direct(actor.me, reader);
                        let has_turn = is_direct || turn % company.len() == index;
                        // One of them prefers to listen from afar.
                        let is_shy = index == company.len() - 1 && !is_direct;
                        match wish {
                            Wish::Hear if has_turn => answer(actor, conversation, turn).await,
                            Wish::Talk if !is_shy => {
                                sleep(Duration::from_millis(250)).await;
                                actor.engine.send(Command::JoinVoice(conversation));
                            }
                            // Two of them have something to show.
                            Wish::Watch if index < 2 => show(actor, index as u32),
                            Wish::Know => {
                                if let Some(plan) = PLANS.get(index) {
                                    sleep(Duration::from_millis(150)).await;
                                    actor.engine.send(post(conversation, plan, None));
                                }
                            }
                            _ => {}
                        }
                    }
                    Event::Notice(Notice::FileWanted(peer, note)) => {
                        sleep(Duration::from_millis(1500)).await;
                        company[index].engine.send(Command::Give {
                            of: note.of,
                            peer,
                            agrees: true,
                        });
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

/// Everybody has something else to send.
async fn give_files(actor: &mut Actor, index: usize, conversation: ConversationId) {
    match index {
        0 => {
            let files = [
                ("rules for friday.pdf", 240_000),
                ("maps/harbour.map", 4_300_000),
                ("maps/old town.map", 6_100_000),
                ("maps/readme.txt", 900),
            ];
            let text = "The rules, and the maps we play on";
            send_files(actor, conversation, text, &files).await;
        }
        1 => {
            let files = [("قائمة القهوة.txt", 1_200)];
            send_files(actor, conversation, "", &files).await;
        }
        2 => {
            let files = [("harbour trailer.mp4", 160_000_000)];
            send_files(actor, conversation, "look at this 🔥", &files).await;
        }
        _ => {}
    }
}

/// Makes files that nobody can make smaller, and sends them. Those in a folder are sent as
/// that folder.
async fn send_files(
    actor: &mut Actor,
    conversation: ConversationId,
    text: &str,
    files: &[(&str, usize)],
) {
    let mut paths: Vec<PathBuf> = Vec::new();
    for (name, size) in files {
        if let Err(error) = write_noise(&actor.desk.join(name), *size) {
            println!("{name} could not be written: {error}");
        }
        let first = Path::new(name).components().next();
        let path = first
            .map(|first| actor.desk.join(first))
            .unwrap_or_default();
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    for (draft, path) in paths.iter().enumerate() {
        actor.engine.send(Command::Attach {
            draft: draft as u64,
            conversation,
            path: path.clone(),
        });
    }
    let mut left = paths.len();
    while left > 0
        && let Some(event) = actor.events.recv().await
    {
        left -= usize::from(matches!(event, Event::Draft(_, Draft::Ready(_))));
    }
    actor.engine.send(Command::Post {
        conversation,
        text: text.to_owned(),
        reply_to: None,
        files: (0..paths.len() as u64).collect(),
    });
}

fn write_noise(path: &Path, size: usize) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut state = size as u64 | 1;
    let words = std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    });
    let content: Vec<u8> = words.take(size.div_ceil(8)).flatten().take(size).collect();
    std::fs::write(path, content)
}

fn show(actor: &Actor, seed: u32) {
    let target = Target::Scenery(Scene {
        seed,
        ..Scene::default()
    });
    actor.engine.send(Command::StartShow(target));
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
        files: Vec::new(),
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

/// Goes on without the newcomer.
async fn write_a_lot(company: &[Actor], conversation: ConversationId, count: usize) {
    for number in 0..count {
        let actor = &company[number % company.len()];
        let line = TALK[number % TALK.len()].1;
        let text = format!("{line} ({number})");
        actor.engine.send(post(conversation, &text, None));
        if number % 100 == 0 {
            sleep(Duration::from_millis(5)).await;
        }
    }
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
    let corrected = Command::Edit(group, lines[1], "me obviously".to_owned());
    company[2].engine.send(corrected);
    vote(company, group).await;
}

/// One of them proposes a rule. Two agree, one does not, and one has not made up her mind.
async fn vote(company: &mut [Actor], conversation: ConversationId) {
    let rule = Rule::Keep(Some(180));
    let proposal = Command::Propose(conversation, rule);
    company[0].engine.send(proposal);
    for (index, agrees) in [(2, true), (3, false)] {
        let actor = &mut company[index];
        while let Some(event) = actor.events.recv().await {
            let Event::Entries { added, .. } = event else {
                continue;
            };
            let mut added = added.iter();
            let proposal = added.find(|entry| matches!(entry.content, Content::Proposal(_)));
            if let Some(proposal) = proposal {
                actor.engine.send(Command::Vote {
                    conversation,
                    proposal: proposal.id,
                    agrees,
                });
                break;
            }
        }
    }
}
