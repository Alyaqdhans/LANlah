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
//! a 📎 or "Send me something!", they send files and a folder at once, with a 🎨 or "Show me
//! pictures!", pictures, and with a 📁 or "How was the festival?", a folder with more in it than
//! most people want to have. A 🎓 or "Teach us something!" makes one of them hold a class, in
//! which nobody else may write, speak or show anything. Whoever is a student and wants to do that
//! raises a hand, and the teacher allows it. With a 🌙 or "Good night!", one of them goes offline
//! two seconds later, and comes back the same way with a 🌞 or "Good morning!". They understand
//! the same in Arabic, see [`Wish`]. Everything they know is kept in the folder. With the name of
//! a network, they stay away from all others; the first line they print does the same for the
//! settings of the application. With `LANLAH_DISCOVERY`, the number of a port, only those find them
//! who use the same one, and nobody's real LANlah meets them. With `LANLAH_VERSION` they say that they are another version
//! than they are. With `LANLAH_CROWD`, a number, so many students are there as well, who say nothing
//! by themselves. A 🎓 makes the newcomer their teacher then, and some of them raise a hand.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lanlah_engine::babble;
use lanlah_engine::settings::{Activation, Noise, Settings, Wire};
use lanlah_engine::wire::control::{Availability, Hand, Presence};
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::{Rule, Timestamp};
use lanlah_engine::wire::order::{GroupKind, Limit, Order, Right, Rights, RoleId, Until};
use lanlah_engine::{Charter, Command, Content, Draft, Engine, Entry, Event, Hardware, Kind};
use lanlah_engine::{Moment, Notice, Outcome, Paths, Scene, Shows, Size, Surroundings, Target};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::sleep;

struct Character {
    name: &'static str,
    about: &'static str,
    /// The colour of their line, which is that of their letter for everybody else.
    wire: Wire,
    greeting: &'static str,
    answers: [&'static str; 3],
}

const CAST: [Character; 4] = [
    Character {
        name: "Salim Al Harthy",
        about: "Building things that spin",
        wire: Wire::Cobalt,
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
        wire: Wire::Rose,
        greeting: "أهلًا وسهلًا! كيف حالك اليوم؟",
        answers: ["تمام، اتفقنا", "فكرة جميلة 😍", "سأجرب ذلك الليلة"],
    },
    Character {
        name: "Maya",
        about: "",
        wire: Wire::Copper,
        greeting: "hiii",
        answers: ["ok!", "lol same", "on it 🔥"],
    },
    Character {
        name: "عمر البلوشي",
        about: "Backend in the morning, football in the evening",
        wire: Wire::Turquoise,
        greeting: "السلام عليكم، جربت النسخة الجديدة؟",
        answers: ["صحيح، حتى أنا لاحظت", "good point", "دقيقة وأرجع لك"],
    },
];

/// What students are called. Some of them have the same name, as in every school.
const STUDENTS: [&str; 36] = [
    "أحمد",
    "Sara",
    "محمد",
    "Fatma",
    "مريم",
    "Ali",
    "سالم",
    "Aisha",
    "أحمد",
    "Said",
    "خالد",
    "Layla",
    "يوسف",
    "Hamed",
    "Ahmed",
    "زينب",
    "Khalid",
    "Noor",
    "هدى",
    "Ahmed",
    "ناصر",
    "Huda",
    "Saif",
    "عائشة",
    "Zahra",
    "حمد",
    "Salma",
    "Mazin",
    "رحمة",
    "Nasser",
    "Yaqoob",
    "أمل",
    "Rashid",
    "Shamsa",
    "Tariq",
    "Wafa",
];
/// How many of them raise a hand.
const HANDS: usize = 3;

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
    /// What has happened while they were waiting for something else.
    missed: VecDeque<Event>,
    /// What holds in their groups.
    charters: HashMap<ConversationId, Arc<Charter>>,
    /// What they have done with cards, by how often that was before. They hear of a card again
    /// before their last step is there.
    played: HashSet<(OpId, usize)>,
}

impl Actor {
    /// Whether they may always do something in a conversation.
    fn may(&self, conversation: ConversationId, right: Right) -> bool {
        let now = Moment::at(Timestamp::now());
        let charter = self.charters.get(&conversation);
        charter.is_none_or(|charter| charter.may(self.me, right, now))
    }

    /// What has happened next, if anything has.
    fn hear(&mut self) -> Option<Event> {
        let missed = self.missed.pop_front();
        missed.or_else(|| self.events.try_recv().ok())
    }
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
    let discovery = std::env::var("LANLAH_DISCOVERY").ok();
    let discovery: Option<u16> = discovery.map(|port| port.parse()).transpose()?;
    let mut company = Vec::new();
    let crowd = std::env::var("LANLAH_CROWD").ok();
    let crowd = crowd.map_or(Ok(0), |count| count.parse::<usize>())?;
    let students = STUDENTS.iter().cycle().take(crowd);
    let wires = Wire::ALL.into_iter().cycle();
    let students = students.zip(wires).map(|(name, wire)| Character {
        name,
        about: "",
        wire,
        greeting: "",
        answers: [""; 3],
    });
    let students: Vec<_> = students.collect();
    for (index, character) in CAST.iter().chain(&*students.leak()).enumerate() {
        let paths = Paths::within(&folder.join(index.to_string()));
        paths.create()?;
        let mut settings = Settings::default();
        character.name.clone_into(&mut settings.profile.name);
        character.about.clone_into(&mut settings.profile.about);
        settings.appearance.wire = character.wire;
        settings.network.ignored.clone_from(&ignored);
        if let Some(port) = discovery {
            settings.network.discovery_port = port;
        }
        settings.voice.activation = Activation::Always;
        // They speak clearly, and all of them share one processor.
        settings.voice.noise = Noise::Kept;
        // They have no eyes, but whoever shows them something wants to know how it arrives.
        settings.show.pause_unseen = false;
        // Everybody wants everything, slowly enough to see how it gets around. What is
        // large elsewhere would only keep the disk busy here.
        settings.files.fetch_large = true;
        settings.files.large = 20;
        settings.files.upload = 12;
        // Nobody can send as much as a cable could, so they hand a show to each other.
        settings.network.upload = if is_curious() {
            10
        } else {
            [50, 20, 20, 10][index % 4]
        };
        // They babble and hear nothing, whatever this computer has.
        let version = std::env::var("LANLAH_VERSION").ok();
        let surroundings = Surroundings {
            hardware: Hardware::Imagined {
                microphone: babble(index as u32 + 1),
                speakers: Arc::new(|_| {}),
            },
            version: version.map(|version| &*version.leak()),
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
            missed: VecDeque::new(),
            charters: HashMap::new(),
            played: HashSet::new(),
        });
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?;
    let students = company.split_off(CAST.len());
    let class = students.iter().map(|student| student.me).collect();
    runtime.block_on(async { tokio::join!(perform(company, class), attend(students)) });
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
    /// A folder to pick something out of.
    Browse,
    /// Pictures.
    See,
    /// A class.
    Learn,
    /// Slow mode, or an end to it.
    Pause,
    /// To be left alone by one of them, or not any more.
    Sleep,
    Wake,
}

impl Wish {
    fn of(text: &str) -> Self {
        let says =
            |emoji: char, sentences: [&str; 2]| text.contains(emoji) || sentences.contains(&text);
        if says('📚', ["Keep writing!", "واصلوا الكتابة!"]) {
            Self::Miss(text.matches('📚').count().max(1) * MEANWHILE)
        } else if says('📎', ["Send me something!", "أرسلوا لي شيئًا!"]) {
            Self::Get
        } else if says('📁', ["How was the festival?", "كيف كان المهرجان؟"]) {
            Self::Browse
        } else if says('🎨', ["Show me pictures!", "أروني صورًا!"]) {
            Self::See
        } else if says('🎓', ["Teach us something!", "علّمونا شيئًا!"]) {
            Self::Learn
        } else if says('⏳', ["Slow down!", "تمهّلوا!"]) {
            Self::Pause
        } else if says('🌙', ["Good night!", "تصبحون على خير!"]) {
            Self::Sleep
        } else if says('🌞', ["Good morning!", "صباح الخير!"]) {
            Self::Wake
        } else if says('📞', ["Shall we talk?", "هل نتحدث؟"]) {
            Self::Talk
        } else if says('📺', ["Show us!", "اعرضوا لنا!"]) {
            Self::Watch
        } else if says('📝', ["What is the plan?", "ما الخطة؟"]) {
            Self::Know
        } else {
            Self::Hear
        }
    }
}

/// Students go to every class that they are in, listen, and some of them raise a hand.
async fn attend(mut students: Vec<Actor>) {
    let mut joined = HashSet::new();
    loop {
        for index in 0..students.len() {
            while let Some(event) = students[index].hear() {
                let Event::Conversation(info) = event else {
                    continue;
                };
                let charter = info.kind.charter();
                let is_class = charter.is_some_and(|charter| charter.kind == GroupKind::Class);
                if !is_class || !joined.insert((index, info.id)) {
                    continue;
                }
                let engine = &students[index].engine;
                engine.send(Command::JoinVoice(info.id));
                if index % (students.len() / HANDS).max(1) == 1 {
                    engine.send(Command::RaiseHand(info.id, Right::Speak.into()));
                }
            }
        }
        sleep(Duration::from_millis(50)).await;
    }
}

async fn perform(mut company: Vec<Actor>, class: Vec<PeerId>) {
    let friends = company.iter().map(|actor| actor.me);
    let everybody: HashSet<PeerId> = friends.chain(class.iter().copied()).collect();
    let mut greeted = HashSet::new();
    let mut turn = 0;
    // Where a lot has to be written, how much, and who has to be gone first.
    let mut meanwhile: Option<(ConversationId, usize, PeerId)> = None;
    loop {
        for index in 0..company.len() {
            while let Some(event) = company[index].hear() {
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
                        changed,
                    } => {
                        agree(&company[index], index, &everybody, &added);
                        for entry in added.iter().chain(&changed) {
                            play_along(&mut company[index], index, entry).await;
                        }
                        let wish = added.iter().find_map(|entry| wish(&everybody, entry));
                        turn += 1;
                        let Some((wish, reader)) = wish else {
                            continue;
                        };
                        if let Wish::Miss(count) = wish {
                            meanwhile = Some((conversation, count, reader));
                        }
                        if give(&mut company[index], index, conversation, wish).await {
                            continue;
                        }
                        let actor = &company[index];
                        let is_direct = conversation == ConversationId::direct(actor.me, reader);
                        let has_turn = is_direct || turn % company.len() == index;
                        // One of them prefers to listen from afar.
                        let is_shy = index == company.len() - 1 && !is_direct;
                        if matches!(wish, Wish::Learn) {
                            if index == 0 {
                                teach(&mut company, &class, reader).await;
                            }
                            continue;
                        }
                        let turn = (has_turn, turn);
                        fulfil(actor, index, conversation, wish, turn, is_shy).await;
                    }
                    Event::Notice(Notice::FileWanted(peer, note)) => {
                        sleep(Duration::from_millis(1500)).await;
                        company[index].engine.send(Command::Give {
                            of: note.of,
                            peer,
                            agrees: true,
                        });
                    }
                    Event::Conversation(info) => {
                        let charter = info.kind.charter().map(Arc::clone);
                        let known = charter.map(|charter| (info.id, charter));
                        company[index].charters.extend(known);
                    }
                    // The teacher lets everybody do what they would like to.
                    Event::Hands(hands) => {
                        allow(&company[index], hands).await;
                    }
                    Event::Notice(Notice::Rights { gained, .. }) if gained.has(Right::Show) => {
                        show(&company[index], index as u32);
                    }
                    Event::Voices(voices) => {
                        if let Some(caller) = voices.calls.first() {
                            let conversation = ConversationId::direct(company[index].me, *caller);
                            sleep(Duration::from_millis(1500)).await;
                            let answer = Command::JoinVoice(conversation);
                            company[index].engine.send(answer);
                        }
                    }
                    // Whoever is not shy wants to see what somebody else shows.
                    Event::Shows(shows) if index < 3 => {
                        watch(&company[index], &everybody, &shows);
                    }
                    _ => {}
                }
            }
        }
        sleep(Duration::from_millis(50)).await;
    }
}

/// One of them does what the newcomer wants, or raises a hand if they may not do that.
async fn fulfil(
    actor: &Actor,
    index: usize,
    conversation: ConversationId,
    wish: Wish,
    (has_turn, turn): (bool, usize),
    is_shy: bool,
) {
    let may = |right| actor.may(conversation, right);
    let raise = |right: Right| {
        let raise = Command::RaiseHand(conversation, right.into());
        actor.engine.send(raise);
    };
    match wish {
        Wish::Hear if !may(Right::Write) => {
            if index == 1 {
                raise(Right::Write);
            }
        }
        Wish::Hear if has_turn => answer(actor, conversation, turn).await,
        Wish::Talk if !is_shy => {
            sleep(Duration::from_millis(250)).await;
            actor.engine.send(Command::JoinVoice(conversation));
            if !may(Right::Speak) && index == 2 {
                sleep(Duration::from_millis(400)).await;
                raise(Right::Speak);
            }
        }
        // Two of them have something to show.
        Wish::Watch if index < 2 && !may(Right::Show) => raise(Right::Show),
        Wish::Watch if index < 2 => show(actor, index as u32),
        // Only the owner can do that. The others find out by themselves.
        Wish::Pause if index == 0 => {
            let charter = actor.charters.get(&conversation);
            let is_slow = charter
                .and_then(|charter| charter.role(RoleId::MEMBER))
                .is_some_and(|role| role.pause > 0);
            let limit = Order::Limit {
                role: RoleId::MEMBER,
                limit: Limit::Pause(if is_slow { 0 } else { 30 }),
            };
            let order = Command::Order(conversation, vec![limit]);
            actor.engine.send(order);
        }
        Wish::Sleep | Wish::Wake if index == 1 => {
            // There is time to look somewhere else.
            sleep(Duration::from_secs(2)).await;
            let availability = if matches!(wish, Wish::Sleep) {
                actor.engine.send(Command::LeaveVoice);
                Availability::Hidden
            } else {
                Availability::Online
            };
            actor.engine.send(Command::SetPresence(Presence {
                availability,
                note: String::new(),
            }));
        }
        Wish::Know => {
            if let Some(plan) = PLANS.get(index) {
                sleep(Duration::from_millis(150)).await;
                actor.engine.send(post(conversation, plan, None));
            }
        }
        _ => {}
    }
}

/// What somebody else wants with a message, and who that is.
fn wish(everybody: &HashSet<PeerId>, entry: &Entry) -> Option<(Wish, PeerId)> {
    let Content::Message {
        text, card: None, ..
    } = &entry.content
    else {
        return None;
    };
    let is_theirs = everybody.contains(&entry.author);
    (!is_theirs).then(|| (Wish::of(text), entry.author))
}

/// Two of them agree with whatever the newcomer proposes.
fn agree(actor: &Actor, index: usize, everybody: &HashSet<PeerId>, added: &[Entry]) {
    for entry in added {
        if let Content::Proposal(proposal) = &entry.content
            && !everybody.contains(&entry.author)
            && proposal.outcome == Outcome::Open
            && matches!(index, 0 | 2)
        {
            actor.engine.send(Command::Vote {
                conversation: entry.conversation,
                proposal: proposal.id,
                agrees: true,
            });
        }
    }
}

/// Some of them do something with the card of a plugin. None of them has any plugins, so they
/// only know by heart what `dice`, `four` and `list` understand.
async fn play_along(actor: &mut Actor, index: usize, entry: &Entry) {
    let Content::Message {
        card: Some(dealt), ..
    } = &entry.content
    else {
        return;
    };
    let is_direct = entry.conversation == ConversationId::direct(actor.me, entry.author);
    let own = dealt.moves.iter().filter(|step| step.author == actor.me);
    let own = own.count();
    let has_moved = dealt
        .moves
        .last()
        .is_some_and(|step| step.author == actor.me);
    let who = if is_direct { 1 } else { index };
    let step: Vec<u8> = match (dealt.card.plugin.name.as_str(), who, own) {
        ("dice", 1, 0) => vec![5; dealt.card.data.len() - 1],
        ("dice", 2, 0) => vec![2; dealt.card.data.len() - 1],
        ("four", 1, _) if !has_moved => vec![[3, 3, 2, 4, 5, 1, 0][own % 7]],
        ("list", 1, 0) => b"x0".to_vec(),
        ("list", 2, 0) => "+🍉".into(),
        _ => return,
    };
    if !actor.played.insert((entry.id, own)) {
        return;
    }
    sleep(Duration::from_millis(500)).await;
    actor.engine.send(Command::Move {
        conversation: entry.conversation,
        message: entry.id,
        data: step,
    });
}

/// Lets everybody do what they raise a hand for, if that is up to this one.
async fn allow(actor: &Actor, hands: Vec<(PeerId, Hand)>) {
    for (peer, hand) in hands {
        let charter = actor.charters.get(&hand.conversation);
        if charter.is_none_or(|charter| charter.role_of(actor.me) != RoleId::OWNER) {
            continue;
        }
        sleep(Duration::from_millis(1500)).await;
        let until = if Rights::LIVE.covers(hand.wants) {
            Until::Voice
        } else {
            Until::Changed
        };
        let except = Order::Except {
            peer,
            rights: hand.wants,
            is_allowed: Some(true),
            until,
        };
        let order = Command::Order(hand.conversation, vec![except]);
        actor.engine.send(order);
    }
}

/// One of them starts a class with the newcomer, speaks there and shows something. With a whole
/// class, the newcomer is the teacher, and everybody else joins them.
async fn teach(company: &mut [Actor], students: &[PeerId], newcomer: PeerId) {
    let others = company[1..].iter().map(|actor| actor.me);
    let members = others.chain([newcomer]).chain(students.iter().copied());
    let members: Vec<PeerId> = members.collect();
    let teacher = &mut company[0];
    teacher.engine.send(Command::CreateGroup {
        name: "Physics".to_owned(),
        emblem: "🔭".to_owned(),
        members,
        kind: GroupKind::Class,
    });
    let mut class = None;
    while class.is_none() {
        match teacher.events.recv().await {
            Some(Event::Conversation(info)) => {
                let charter = info.kind.charter();
                let is_class = charter.is_some_and(|charter| charter.kind == GroupKind::Class);
                class = is_class.then_some(info.id);
                teacher.missed.push_back(Event::Conversation(info));
            }
            Some(event) => teacher.missed.push_back(event),
            None => return,
        }
    }
    let Some(class) = class else {
        return;
    };
    if !students.is_empty() {
        let give = Order::Give {
            peer: newcomer,
            role: RoleId::OWNER,
        };
        teacher.engine.send(Command::Order(class, vec![give]));
        for actor in company {
            actor.engine.send(Command::JoinVoice(class));
        }
        return;
    }
    let text = "Good morning! Today we look at **why the moon does not fall down**.";
    teacher.engine.send(post(class, text, None));
    teacher.engine.send(Command::JoinVoice(class));
    sleep(Duration::from_millis(400)).await;
    show(teacher, 0);
    for student in &company[1..3] {
        student.engine.send(Command::JoinVoice(class));
    }
}

/// Sends files, if that is what somebody wants. Otherwise returns `false`.
async fn give(actor: &mut Actor, index: usize, conversation: ConversationId, wish: Wish) -> bool {
    match wish {
        Wish::Get => give_files(actor, index, conversation).await,
        Wish::See => give_pictures(actor, index, conversation).await,
        // One folder like that is enough.
        Wish::Browse if index == 2 => give_folder(actor, conversation).await,
        Wish::Browse => {}
        _ => return false,
    }
    true
}

/// Everybody has something else to send.
async fn give_files(actor: &mut Actor, index: usize, conversation: ConversationId) {
    match index {
        0 => {
            let files = [
                ("rules for friday.pdf", 240_000),
                ("maps/harbour.map", 1_300_000),
                ("maps/old town.map", 2_100_000),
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
            let name = "harbour trailer.mp4";
            if let Err(error) = write_film(&actor.desk.join(name), 30_000_000) {
                println!("{name} could not be written: {error}");
            }
            send_files(actor, conversation, "look at this 🔥", &[(name, 0)]).await;
        }
        _ => {}
    }
}

/// Everything that is left of a weekend, of which most people only want some.
async fn give_folder(actor: &mut Actor, conversation: ConversationId) {
    const FOLDER: &str = "summer festival";
    let songs = [
        "First light",
        "Salt and cedar",
        "على الخط",
        "Low tide",
        "Nine lanterns",
        "ليلة صيف",
        "Harbour street",
    ];
    let songs = songs.iter().zip(1..);
    let songs = songs.map(|(name, number)| (format!("Music/{number} {name}.ogg"), 900_000));
    let photos = |day: &'static str, first: usize, count: usize| {
        let numbers = first..first + count;
        let size = |number: usize| 240_000 + number * 7919 % 260_000;
        numbers.map(move |number| (format!("Photos/{day}/IMG_{number:04}.jpg"), size(number)))
    };
    let others = [
        ("Videos/fireworks.mp4", 8_400_000),
        ("Videos/opening.mp4", 5_100_000),
        ("programme.pdf", 640_000),
        ("قائمة الضيوف.xlsx", 48_000),
    ];
    let others = others.map(|(name, size)| (name.to_owned(), size));
    let photos = photos("Friday", 8, 14).chain(photos("Saturday", 22, 19));
    let all = songs.chain(photos).chain(others);
    let all: Vec<_> = all
        .map(|(name, size)| (format!("{FOLDER}/{name}"), size))
        .collect();
    let all: Vec<_> = all
        .iter()
        .map(|(name, size)| (name.as_str(), *size))
        .collect();
    send_files(actor, conversation, "Take what you like", &all).await;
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
        let path = actor.desk.join(name);
        // Pictures and films are there already.
        if *size > 0
            && let Err(error) = write_noise(&path, *size)
        {
            println!("{name} could not be written: {error}");
        }
        let first = Path::new(name).components().next();
        let path = first.map_or_default(|first| actor.desk.join(first));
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
        match event {
            Event::Draft(_, Draft::Ready(..)) => left -= 1,
            Event::Draft(_, Draft::Failed(trouble)) => {
                println!("a file could not be sent: {trouble:?}");
                left -= 1;
            }
            Event::Draft(..) => {}
            // That can take a while, and somebody may want something else by then.
            event => actor.missed.push_back(event),
        }
    }
    actor.engine.send(Command::Post {
        conversation,
        text: text.to_owned(),
        reply_to: None,
        files: (0..paths.len() as u64).collect(),
    });
}

/// Everybody has other pictures.
async fn give_pictures(actor: &mut Actor, index: usize, conversation: ConversationId) {
    let desk = actor.desk.clone();
    let (text, files) = match index {
        0 => ("caught it on the wadi trail", vec![("ball.gif", 0)]),
        1 => (
            "من رحلة الأمس 🌅",
            vec![("dunes.jxl", 0), ("coast.jxl", 0), ("night.jxl", 0)],
        ),
        2 => ("", vec![("panorama.jxl", 0)]),
        _ => return,
    };
    let painted = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&desk)?;
        match index {
            0 => bounce(&desk.join("ball.gif")),
            1 => {
                paint(&desk.join("dunes.jxl"), 1600, 1066, 0)?;
                paint(&desk.join("coast.jxl"), 900, 1200, 1)?;
                paint(&desk.join("night.jxl"), 1400, 900, 2)
            }
            _ => paint(&desk.join("panorama.jxl"), 2800, 1100, 3),
        }
    });
    if let Ok(Err(error)) = painted.await {
        println!("a picture could not be painted: {error}");
    }
    send_files(actor, conversation, text, &files).await;
}

/// Hills below a sky.
fn paint(path: &Path, width: u32, height: u32, kind: usize) -> std::io::Result<()> {
    type Colour = [f32; 3];
    let mix = |a: Colour, b: Colour, share: f32| {
        [0, 1, 2].map(|part| a[part] + (b[part] - a[part]) * share.clamp(0.0, 1.0))
    };
    let (top, bottom, sun, hills): (Colour, Colour, Colour, [Colour; 3]) = match kind {
        0 => (
            [86.0, 62.0, 110.0],
            [247.0, 171.0, 104.0],
            [255.0, 232.0, 180.0],
            [
                [196.0, 116.0, 82.0],
                [150.0, 78.0, 66.0],
                [86.0, 46.0, 52.0],
            ],
        ),
        1 => (
            [72.0, 148.0, 196.0],
            [214.0, 232.0, 226.0],
            [255.0, 250.0, 230.0],
            [
                [88.0, 168.0, 178.0],
                [40.0, 122.0, 142.0],
                [214.0, 190.0, 146.0],
            ],
        ),
        2 => (
            [14.0, 18.0, 40.0],
            [52.0, 58.0, 98.0],
            [236.0, 238.0, 246.0],
            [[34.0, 40.0, 70.0], [24.0, 28.0, 52.0], [12.0, 14.0, 28.0]],
        ),
        _ => (
            [98.0, 130.0, 158.0],
            [240.0, 214.0, 178.0],
            [255.0, 246.0, 214.0],
            [
                [146.0, 142.0, 136.0],
                [104.0, 108.0, 100.0],
                [58.0, 70.0, 60.0],
            ],
        ),
    };
    let shape = width as f32 / height as f32;
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let down = y as f32 / height as f32;
        for x in 0..width {
            let across = x as f32 / width as f32 * shape;
            let mut colour = mix(top, bottom, down * 1.5);
            let away = (across - shape * 0.68).hypot(down - 0.36);
            colour = mix(sun, colour, (away - 0.085) * 60.0);
            colour = mix(
                colour,
                sun,
                (0.32 - away) * 0.7 * f32::from(u8::from(away > 0.085)),
            );
            for (number, hill) in (0_u8..).zip(hills) {
                let own = f32::from(number);
                let wave = (across * (2.1 + own) + own * 2.4).sin() * 0.05
                    + (across * (5.3 - own) + own).sin() * 0.022;
                let ridge = 0.56 + own * 0.14 + wave;
                let light = 1.0 + ((across * 40.0 + down * 90.0).sin()) * 0.012;
                let hill = hill.map(|part| part * light * (1.12 - (down - ridge) * 0.6));
                colour = mix(colour, hill, (down - ridge) * height as f32 * 0.7);
            }
            pixels.extend(colour.map(|part| part.clamp(0.0, 255.0) as u8));
            pixels.push(255);
        }
    }
    let raw = lanlah_engine::pictures::Raw {
        width,
        height,
        pixels,
    };
    let packed = lanlah_engine::pictures::pack(&raw).map_err(std::io::Error::other)?;
    std::fs::write(path, packed)
}

/// A ball that never comes to rest.
fn bounce(path: &Path) -> std::io::Result<()> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    let mut encoder = GifEncoder::new(std::fs::File::create(path)?);
    let result = encoder.set_repeat(Repeat::Infinite).and_then(|()| {
        encoder.encode_frames((0..20_u8).map(|step| {
            let time = f32::from(step) / 20.0;
            let height = 4.0 * time * (1.0 - time);
            let picture = RgbaImage::from_fn(320, 200, |x, y| {
                let ball = (x as f32 - 160.0).hypot(y as f32 - (165.0 - height * 120.0));
                if ball < 24.0 {
                    Rgba([233, 139, 85, 255])
                } else if y > 189 {
                    Rgba([110, 128, 124, 255])
                } else {
                    Rgba([32, 44, 43, 255])
                }
            });
            let delay = Delay::from_numer_denom_ms(40, 1);
            Frame::from_parts(picture, 0, 0, delay)
        }))
    });
    result.map_err(std::io::Error::other)
}

fn write_noise(path: &Path, size: usize) -> std::io::Result<()> {
    write(path, &noise(size))
}

fn write(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(path, content)
}

/// Writes a film that can really be watched. Like all large ones, it takes a while to fetch: a part
/// that every player skips makes it as large as it should be.
fn write_film(path: &Path, size: usize) -> std::io::Result<()> {
    let mut film = include_bytes!("harbour.mp4").to_vec();
    let rest = size.saturating_sub(film.len()).max(8);
    film.extend_from_slice(&(rest as u32).to_be_bytes());
    film.extend_from_slice(b"free");
    film.extend(noise(rest - 8));
    write(path, &film)
}

/// So many bytes that nobody can make fewer.
fn noise(size: usize) -> Vec<u8> {
    let mut state = size as u64 | 1;
    let words = std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    });
    words.take(size.div_ceil(8)).flatten().take(size).collect()
}

fn show(actor: &Actor, seed: u32) {
    let target = Target::Scenery(Scene {
        seed,
        ..Scene::default()
    });
    actor.engine.send(Command::StartShow(target));
}

/// Whether they also watch what one of them shows, which keeps the computer a lot busier.
fn is_curious() -> bool {
    std::env::var_os("LANLAH_WATCHES").is_some()
}

/// Watches whatever somebody else shows.
fn watch(actor: &Actor, friends: &HashSet<PeerId>, shows: &Shows) {
    let is_watched = |peer: &PeerId| shows.watched.iter().any(|(who, _)| who == peer);
    for (peer, _) in &shows.others {
        if (is_curious() || !friends.contains(peer)) && !is_watched(peer) {
            let watch = Command::WatchShow(*peer, Size::new(960, 540));
            actor.engine.send(watch);
        }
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
        kind: GroupKind::Friends,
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
