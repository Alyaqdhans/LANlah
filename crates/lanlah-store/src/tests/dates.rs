//! A wrong clock is a problem of its owner and of nobody else.

use lanlah_wire::op::Rule;

use super::*;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
const YEAR: i64 = 365 * DAY;

/// Somebody whose clock is so many milliseconds ahead, and whether they know what time it is.
fn person(ahead: i64, is_sure: bool) -> (Person, Clock) {
    let mut person = Person::new();
    let clock = Clock::default();
    clock.imagine(ahead);
    clock.set(0, is_sure);
    person.store.set_clock(clock.clone());
    (person, clock)
}

fn timeline(person: &Person, chat: ConversationId) -> Vec<Entry> {
    let mut all = person.store.timeline(chat, None, 100).unwrap();
    all.retain(|entry| matches!(entry.content, Content::Message { .. }));
    all
}

/// How long ago every message of a conversation was written, in days.
fn ages(person: &Person, chat: ConversationId) -> Vec<i64> {
    let now = Timestamp::now().as_millis() as i64;
    let age = |entry: &Entry| now - entry.time.as_millis() as i64;
    let entries = timeline(person, chat);
    let days = |age: i64| (age + DAY / 2).div_euclid(DAY);
    entries.iter().map(|entry| days(age(entry))).collect()
}

/// A group with everybody, who all know that they are in it.
fn meeting(people: &mut [&mut Person]) -> ConversationId {
    let members: Vec<PeerId> = people.iter().map(|person| person.id()).collect();
    let [owner, others @ ..] = people else {
        unreachable!()
    };
    let chat = group(owner, &members[1..]);
    for other in others {
        other.pull(owner, chat);
    }
    chat
}

#[test]
fn a_clock_that_is_ahead_takes_nobody_along() {
    let (mut bob, _) = person(0, true);
    let (mut carol, _) = person(0, true);
    let (mut alice, clock) = person(YEAR, false);
    let chat = meeting(&mut [&mut bob, &mut carol, &mut alice]);
    alice.say(chat, "from the future");
    bob.pull(&alice, chat);
    let answer = bob.write(chat, posted("from now"));
    let now = Timestamp::now();
    // It stands behind what it answers, but it says when it was written.
    let ahead = answer.header().time.since(now);
    assert!(ahead > Duration::from_hours(364 * 24), "{ahead:?}");
    assert!(now.since(answer.date()) < Duration::from_secs(5));
    carol.pull(&bob, chat);
    carol.say(chat, "me too");
    bob.pull(&carol, chat);
    for person in [&bob, &carol] {
        assert_eq!(ages(person, chat), [0, 0, 0]);
        assert_eq!(
            person.texts(chat),
            ["from the future", "from now", "me too"]
        );
        let listed = person.store.conversation(chat).unwrap().unwrap();
        assert!(listed.latest.since(now) < Duration::from_mins(1));
        assert_eq!(listed.preview.unwrap().time, timeline(person, chat)[2].time);
        assert_eq!(person.chain(chat).flaws, []);
        assert!(person.store.audit(chat).unwrap().is_whole());
    }
    assert_eq!(bob.chain(chat).code, carol.chain(chat).code);

    // Alice learns that her clock is wrong, and everything is fine for her as well.
    alice.pull(&bob, chat);
    assert_eq!(ages(&alice, chat), [-365, 0, 0]);
    assert_eq!(alice.store.correct_dates().unwrap(), []);
    clock.set(-YEAR, true);
    assert_eq!(alice.store.correct_dates().unwrap(), [chat]);
    assert_eq!(alice.store.correct_dates().unwrap(), []);
    assert_eq!(ages(&alice, chat), [0, 0, 0]);
    alice.say(chat, "oh");
    carol.pull(&alice, chat);
    for person in [&alice, &carol] {
        assert_eq!(person.texts(chat)[3], "oh");
        assert_eq!(ages(person, chat), [0; 4]);
        let times: Vec<_> = timeline(person, chat).iter().map(|own| own.time).collect();
        assert!(times.is_sorted(), "{times:?}");
        assert_eq!(person.chain(chat).flaws, []);
    }
}

#[test]
fn as_long_as_nobody_knows_better_everybody_follows() {
    // That is what all versions before 0.5.0 did.
    let (mut alice, _) = person(3 * 60 * MINUTE, false);
    let (mut bob, _) = person(0, false);
    let chat = meeting(&mut [&mut alice, &mut bob]);
    alice.say(chat, "three o'clock");
    bob.pull(&alice, chat);
    let answer = bob.write(chat, posted("noon"));
    assert_eq!(answer.date(), answer.header().time);
    let times: Vec<_> = timeline(&bob, chat).iter().map(|own| own.time).collect();
    assert!(times[0] < times[1]);
    assert!(times[0].since(Timestamp::now()) > Duration::from_hours(2));
}

#[test]
fn small_differences_do_not_matter() {
    let (mut alice, _) = person(MINUTE / 2, true);
    let (mut bob, _) = person(0, true);
    let chat = meeting(&mut [&mut alice, &mut bob]);
    alice.say(chat, "half a minute ahead");
    bob.pull(&alice, chat);
    let answer = bob.write(chat, posted("never mind"));
    assert_eq!(answer.date(), answer.header().time);
    let entries = timeline(&bob, chat);
    assert!(entries.iter().all(|entry| entry.time == entry.place));
}

#[test]
fn whoever_comes_later_sees_when_it_was_at_the_latest() {
    let (mut bob, clock) = person(-3 * DAY, true);
    let (mut alice, _) = person(YEAR, false);
    let mut late: Vec<Person> = (0..2).map(|_| person(0, true).0).collect();
    let [carol, dave] = late.as_mut_slice() else {
        unreachable!()
    };
    let chat = meeting(&mut [&mut bob, &mut alice, carol, dave]);
    let before = bob.write(chat, posted("three days ago"));
    alice.pull(&bob, chat);
    let ahead = alice.write(chat, posted("in a year"));
    bob.pull(&alice, chat);
    clock.imagine(-2 * DAY);
    let after = bob.write(chat, posted("two days ago"));
    let orders = [
        [(&before, false), (&ahead, false), (&after, true)],
        [(&before, false), (&after, false), (&ahead, false)],
    ];
    for (person, order) in late.iter_mut().zip(orders) {
        for (op, says_more) in order {
            let outcome = person.store.insert(op, None).unwrap();
            let Inserted::Applied(change) = outcome else {
                panic!("{outcome:?}");
            };
            assert_eq!(change.has_new_dates, says_more);
        }
        let texts = ["three days ago", "in a year", "two days ago"];
        assert_eq!(person.texts(chat), texts);
        assert_eq!(ages(person, chat), [3, 2, 2]);
    }
}

#[test]
fn nobody_can_make_something_older_than_what_comes_before_it() {
    let (mut bob, _) = person(0, true);
    let (mut alice, _) = person(YEAR, false);
    // This one is very sure of something wrong.
    let (mut mallory, _) = person(-40 * YEAR, true);
    let chat = meeting(&mut [&mut bob, &mut alice, &mut mallory]);
    bob.say(chat, "today");
    alice.pull(&bob, chat);
    alice.say(chat, "in a year");
    bob.pull(&alice, chat);
    mallory.pull(&bob, chat);
    mallory.say(chat, "when I was young");
    bob.pull(&mallory, chat);
    assert_eq!(ages(&bob, chat), [0, 0, 40 * 365]);
    bob.store.prune(Timestamp::now(), 100).unwrap();
    // The last one of everybody is only hidden.
    assert_eq!(bob.texts(chat), ["today", "in a year"]);
}

#[test]
fn what_is_ahead_is_not_kept_for_longer() {
    let (mut bob, clock) = person(-40 * DAY, true);
    let (mut alice, _) = person(YEAR, false);
    let chat = meeting(&mut [&mut bob, &mut alice]);
    alice.say(chat, "in a year");
    bob.pull(&alice, chat);
    for text in ["long ago", "as well"] {
        bob.say(chat, text);
    }
    clock.imagine(0);
    bob.say(chat, "today");
    bob.store.set_own_keep(chat, Some(Keep::Days(30))).unwrap();
    assert_eq!(bob.store.usage().unwrap()[0].messages, 4);
    // One after the other, like the application does.
    for _ in 0..4 {
        bob.store.prune(Timestamp::now(), 1).unwrap();
    }
    assert_eq!(bob.texts(chat), ["today"]);
    let usage = bob.store.usage().unwrap().remove(0);
    let since = Timestamp::now().since(usage.since.unwrap());
    assert!(since < Duration::from_hours(1), "{since:?}");
    assert!(bob.store.audit(chat).unwrap().is_whole());
    assert!(alice.store.audit(chat).unwrap().is_whole());

    // Clearing goes by the place, or it would leave something behind.
    bob.store.clear(chat).unwrap();
    assert_eq!(timeline(&bob, chat), []);
}

#[test]
fn votes_end_when_the_time_is_over() {
    let (mut bob, clock) = person(-4 * DAY, true);
    let (mut alice, _) = person(YEAR, false);
    let (mut carol, _) = person(0, true);
    let chat = meeting(&mut [&mut bob, &mut alice, &mut carol]);
    alice.say(chat, "in a year");
    bob.pull(&alice, chat);
    let rule = Rule::Keep(Some(90));
    let proposal = bob.write(chat, Body::Proposed { rule });
    assert_eq!(bob.store.open_proposals(chat).unwrap().len(), 1);
    clock.imagine(0);
    let outcome = |person: &Person| person.store.proposals(chat).unwrap()[0].outcome;
    assert_eq!(outcome(&bob), Outcome::Expired);
    // In the order of the conversation, this comes right behind it.
    carol.pull(&bob, chat);
    let (target, agrees) = (proposal.id(), true);
    carol.write(chat, Body::Voted { target, agrees });
    bob.pull(&carol, chat);
    for person in [&bob, &carol] {
        let shown = person.store.proposals(chat).unwrap().remove(0);
        assert_eq!(
            (shown.outcome, shown.undecided.len()),
            (Outcome::Expired, 2)
        );
        assert_eq!(shown.place, proposal.header().time);
        assert_eq!(shown.time, proposal.date());
    }
}

#[test]
fn what_is_ahead_does_not_stay_at_the_top() {
    let (mut bob, clock) = person(-DAY, true);
    let (mut alice, _) = person(YEAR, false);
    let (mut carol, _) = person(0, true);
    let ahead = meeting(&mut [&mut bob, &mut alice]);
    alice.say(ahead, "coffee in a year?");
    bob.pull(&alice, ahead);
    bob.say(ahead, "coffee yesterday!");
    clock.imagine(0);
    let usual = meeting(&mut [&mut bob, &mut carol]);
    bob.say(usual, "coffee now");
    let listed = bob.store.conversations().unwrap();
    let ids: Vec<_> = listed.iter().map(|conversation| conversation.id).collect();
    assert_eq!(ids, [usual, ahead]);
    let found = bob.store.search("coffee", None, 10).unwrap();
    assert_eq!(found[0].conversation, usual);

    // Somebody else starts a group a year ahead.
    let early = group(&mut alice, &[bob.id()]);
    bob.pull(&alice, early);
    clock.imagine(1);
    bob.say(usual, "and again");
    assert_eq!(bob.store.conversations().unwrap()[0].id, usual);
}

#[test]
fn it_remembers_what_was_wrong_with_the_clock() {
    let mut alice = Person::new();
    assert_eq!(alice.store.clock_note().unwrap(), None);
    for shift in [-YEAR, 0] {
        let note = ClockNote {
            time: Timestamp::now(),
            shift,
            is_proven: shift == 0,
        };
        alice.store.note_clock(Some(note)).unwrap();
        assert_eq!(alice.store.clock_note().unwrap(), Some(note));
    }
    alice.store.note_clock(None).unwrap();
    assert_eq!(alice.store.clock_note().unwrap(), None);
}
