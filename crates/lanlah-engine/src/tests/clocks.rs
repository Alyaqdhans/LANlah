//! Clients whose clocks are wrong.

use super::*;

const HOUR: i64 = 60 * 60 * 1000;
const YEAR: i64 = 365 * 24 * HOUR;

fn clock(ahead: i64) -> Clock {
    let clock = Clock::default();
    clock.imagine(ahead);
    clock
}

/// How many hours that is, rounded.
const fn hours(millis: i64) -> i64 {
    (millis + HOUR / 2).div_euclid(HOUR)
}

/// How many hours something is off that should be from right now.
fn off(time: Timestamp) -> i64 {
    hours(time.as_millis() as i64 - Timestamp::now().as_millis() as i64)
}

impl Client {
    fn at(name: &str, clock: Clock) -> Self {
        let settings = Self::settings(name);
        Self::open_at(tempfile::tempdir().unwrap(), settings, clock)
    }

    /// Waits until the user is told something about a clock.
    fn warned(&mut self) -> Notice {
        self.wait("a warning", |event| match event {
            Event::Notice(notice @ (Notice::ClockWrong(_) | Notice::ClocksDiffer(..))) => {
                Some(notice)
            }
            _ => None,
        })
    }

    /// Waits until the client knows how many hours somebody's clock is ahead.
    fn sees(&mut self, peer: PeerId, ahead: i64) {
        self.wait("what a clock says", |event| match event {
            Event::Person(person) if person.id == peer => {
                (person.ahead.map(hours) == Some(ahead)).then_some(())
            }
            _ => None,
        });
    }

    /// Waits until exactly this was said in a conversation, all of it right now. Not everybody
    /// hears of everything in the same order.
    fn knows(&mut self, conversation: ConversationId, said: &[&str]) {
        let start = Instant::now();
        loop {
            let history = self.history(conversation);
            if texts(&history) == said && history.iter().all(|entry| off(entry.time) == 0) {
                return;
            }
            assert!(start.elapsed() < PATIENCE, "{history:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until the client knows about a conversation.
    fn joins(&mut self, conversation: ConversationId) {
        let start = Instant::now();
        while self.history(conversation).is_empty() {
            assert!(start.elapsed() < PATIENCE, "nobody has told them");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until the client knows what time it is.
    fn is_sure(&self) {
        let start = Instant::now();
        while !self.clock.is_sure() {
            assert!(start.elapsed() < PATIENCE, "it never knows");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn group_of(owner: &mut Client, members: &[PeerId]) -> ConversationId {
    owner.send(Command::CreateGroup {
        name: "Friends".to_owned(),
        emblem: String::new(),
        members: members.to_vec(),
        kind: GroupKind::Friends,
    });
    owner.opened()
}

#[test]
fn whoever_has_a_wrong_clock_goes_by_the_others() {
    let (mut alice, mut bob, mut carol) = (
        Client::at("Alice", clock(YEAR)),
        Client::new("Bob"),
        Client::new("Carol"),
    );
    // Nobody is there yet who could tell her.
    let chat = group_of(&mut alice, &[bob.me, carol.me]);
    alice.post(chat, "is anybody there?");
    let early = alice.hears("is anybody there?");
    assert_eq!(off(early.time), YEAR / HOUR);
    alice.meet(&bob);
    let seen = bob.hears("is anybody there?");
    assert_eq!(seen.place, early.place);
    bob.meet(&carol);
    alice.meet(&carol);

    // Two others agree, so it must be hers.
    alice.wait("the correction", |event| {
        matches!(event, Event::Reload(id) if id == chat).then_some(())
    });
    let warning = alice.warned();
    let Notice::ClockWrong(ahead) = warning else {
        panic!("{warning:?}");
    };
    assert!((ahead - YEAR).abs() < 60_000, "{ahead}");
    assert_eq!(off(alice.clock.now()), 0);
    alice.post(chat, "oh");
    bob.is_sure();
    let answer = bob.hears("oh");
    assert_eq!(off(answer.time), 0);
    assert!(answer.place > early.place);
    bob.post(chat, "never mind");
    carol.hears("never mind");
    alice.hears("never mind");
    for client in [&mut alice, &mut bob, &mut carol] {
        client.knows(chat, &["is anybody there?", "oh", "never mind"]);
    }
    // She has not set it right, but LANlah still knows.
    let mut alice = alice.restart();
    alice.post(chat, "good morning");
    assert_eq!(off(alice.hears("good morning").time), 0);
    alice.meet(&bob);
    alice.online(bob.me);
    assert_eq!(off(bob.hears("good morning").time), 0);
}

#[test]
fn two_who_disagree_are_both_told() {
    let (mut alice, mut bob) = (Client::at("Alice", clock(3 * HOUR)), Client::new("Bob"));
    alice.send(Command::OpenDirect(bob.me));
    let chat = alice.opened();
    alice.meet(&bob);
    alice.post(chat, "who is right?");
    bob.hears("who is right?");
    let warnings = [alice.warned(), bob.warned()];
    let ahead = |warning: &Notice, peer: PeerId| match warning {
        Notice::ClocksDiffer(who, ahead) if *who == peer => hours(*ahead),
        _ => panic!("{warning:?}"),
    };
    assert_eq!(ahead(&warnings[0], bob.me), -3);
    assert_eq!(ahead(&warnings[1], alice.me), 3);
    assert!(!alice.clock.is_sure() && !bob.clock.is_sure());

    // As long as nobody knows, the conversation goes by the clock that is ahead.
    bob.post(chat, "nobody can say");
    assert_eq!(off(alice.hears("nobody can say").time), 3);
    // A third one can.
    let mut carol = Client::new("Carol");
    let friends = group_of(&mut carol, &[alice.me, bob.me]);
    carol.meet(&bob);
    carol.meet(&alice);
    assert!(matches!(alice.warned(), Notice::ClockWrong(_)));
    bob.is_sure();
    bob.post(chat, "now I know");
    let answer = alice.hears("now I know");
    assert_eq!(off(answer.time), 0);
    alice.knows(chat, &["who is right?", "nobody can say", "now I know"]);
    // She may have heard of the time before she has heard of the group.
    alice.joins(friends);
    alice.post(friends, "hello");
    assert_eq!(off(carol.hears("hello").time), 0);
}

#[test]
fn a_clock_can_be_set_while_everything_is_running() {
    let (mut alice, mut bob) = (Client::new("Alice"), Client::new("Bob"));
    alice.send(Command::OpenDirect(bob.me));
    let chat = alice.opened();
    alice.meet(&bob);
    alice.post(chat, "all is well");
    bob.hears("all is well");
    alice.is_sure();
    bob.is_sure();

    // Even before anybody else can say something about it.
    alice.clock.imagine(YEAR);
    alice.post(chat, "I am from the future");
    bob.sees(alice.me, YEAR / HOUR);
    assert_eq!(off(bob.hears("I am from the future").time), 0);
    assert!(matches!(alice.warned(), Notice::ClockWrong(_)));
    assert_eq!(off(alice.clock.now()), 0);
    alice.clock.imagine(0);
    alice.post(chat, "back again");
    bob.sees(alice.me, 0);
    assert_eq!(off(bob.hears("back again").time), 0);
    assert_eq!((alice.clock.shift(), alice.clock.is_sure()), (0, true));

    // Whoever insists on their own clock gets it.
    let mut settings = alice.settings.clone();
    settings.network.common_time = false;
    alice.send(Command::Configure(Box::new(settings)));
    alice.clock.imagine(-YEAR);
    alice.post(chat, "I was here first");
    for client in [&mut alice, &mut bob] {
        let seen = client.hears("I was here first");
        assert_eq!(off(seen.time), -YEAR / HOUR);
        // That changes nothing about the order.
        let history = client.history(chat);
        assert_eq!(texts(&history).last(), Some(&"I was here first"));
    }
}
