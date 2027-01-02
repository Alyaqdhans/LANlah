//! Groups agree on their rules without anybody who counts for them.

use lanlah_wire::op::Rule;

use super::keep::{Writer, old_group};
use super::*;

const YEAR: Rule = Rule::Keep(Some(365));

fn outcome(person: &Person, chat: ConversationId) -> Outcome {
    let all = person.store.proposals(chat).unwrap();
    all.last().unwrap().outcome
}

fn vote(person: &mut Person, chat: ConversationId, target: OpId, agrees: bool) -> Op {
    person.write(chat, Body::Voted { target, agrees })
}

#[test]
fn more_than_half_have_to_agree() {
    let mut people: Vec<Person> = (0..4).map(|_| Person::new()).collect();
    let members: Vec<PeerId> = people.iter().skip(1).map(Person::id).collect();
    let chat = group(&mut people[0], &members);
    let [alice, bob, carol, dave] = people.as_mut_slice() else {
        unreachable!()
    };
    for other in [&mut *bob, carol, dave] {
        other.pull(alice, chat);
    }
    let proposal = alice.write(chat, Body::Proposed { rule: YEAR }).id();
    assert_eq!(outcome(alice, chat), Outcome::Open);
    bob.pull(alice, chat);
    // It wants an answer, so it is as important as a message.
    let usage = bob.store.usage().unwrap().remove(0);
    assert_eq!((usage.has_vote, usage.keep), (true, Keep::USUAL));
    assert_eq!(bob.store.usage_of(chat).unwrap(), Some(usage));
    let listed = bob.store.conversation(chat).unwrap().unwrap();
    assert_eq!(listed.unread, 1);
    assert_eq!(listed.preview.unwrap().matter, Some(Matter::Rule(YEAR)));
    vote(bob, chat, proposal, true);
    // Two of four are only half.
    alice.pull(bob, chat);
    assert_eq!(outcome(alice, chat), Outcome::Open);
    assert_eq!(alice.store.rules(chat).unwrap(), Rules::default());

    // Carol does not like it, but then she changes her mind.
    carol.pull(bob, chat);
    vote(carol, chat, proposal, false);
    let decisive = vote(carol, chat, proposal, true);
    alice.pull(carol, chat);
    assert_eq!(
        outcome(alice, chat),
        Outcome::Accepted(decisive.header().time)
    );
    assert_eq!(alice.store.rules(chat).unwrap().keep, Some(Keep::Days(365)));
    let entry = alice.store.entry(proposal).unwrap().unwrap();
    let Content::Proposal(shown) = entry.content else {
        panic!("{entry:?}");
    };
    assert_eq!(shown.undecided, [dave.id()]);
    assert_eq!(
        (shown.agree.len(), shown.needed(), shown.voters()),
        (3, 3, 4)
    );
    // Only the last word of everybody counts, and the time at which they have said it.
    let votes = shown.votes.iter().map(|vote| (vote.peer, vote.agrees));
    let votes: Vec<_> = votes.collect();
    let all = [alice.id(), bob.id(), carol.id()].map(|peer| (peer, true));
    assert_eq!(votes, all);
    assert_eq!(shown.votes[2].time, decisive.header().time);

    // Once it is decided, it is.
    vote(carol, chat, proposal, false);
    dave.pull(carol, chat);
    assert_eq!(
        outcome(dave, chat),
        Outcome::Accepted(decisive.header().time)
    );
}

#[test]
fn half_against_it_is_enough_to_reject() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    let proposal = alice.write(chat, Body::Proposed { rule: YEAR }).id();
    bob.pull(&alice, chat);
    vote(&mut bob, chat, proposal, false);
    assert_eq!(outcome(&bob, chat), Outcome::Rejected);
    // Alone, nobody has to be asked.
    let own = group(&mut alice, &[]);
    alice.write(own, Body::Proposed { rule: YEAR });
    assert!(matches!(outcome(&alice, own), Outcome::Accepted(_)));
}

#[test]
fn the_latest_rule_holds() {
    let mut alice = Person::new();
    let chat = group(&mut alice, &[]);
    for days in [Some(30), Some(90), None] {
        let rule = Rule::Keep(days);
        alice.write(chat, Body::Proposed { rule });
    }
    alice.write(
        chat,
        Body::Proposed {
            rule: Rule::Large(200),
        },
    );
    let rules = Rules {
        keep: Some(Keep::Forever),
        room: None,
        large: Some(200),
        last: None,
    };
    assert_eq!(alice.store.rules(chat).unwrap(), rules);
    assert_eq!(alice.store.keep(chat).unwrap(), Keep::Forever);
    // The own choice always wins, and the one for a single conversation most of all.
    alice.store.set_wishes(Wishes {
        keep: Some(Keep::Days(7)),
        ..STRICT
    });
    assert_eq!(alice.store.keep(chat).unwrap(), Keep::Days(7));
    alice.store.set_own_keep(chat, Some(Keep::Days(3))).unwrap();
    assert_eq!(alice.store.keep(chat).unwrap(), Keep::Days(3));
    assert_eq!(alice.store.own_keep(chat).unwrap(), Some(Keep::Days(3)));
}

#[test]
fn late_votes_and_votes_of_strangers_do_not_count() {
    let (mut alice, bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = old_group(&mut alice, &[bob.id()]);
    let mut writer = Writer::new(&bob, chat);
    let proposed = writer.write(9, Body::Proposed { rule: YEAR });
    alice.store.insert(&proposed, None).unwrap();
    assert_eq!(outcome(&alice, chat), Outcome::Expired);
    // Alice thinks about it for too long.
    vote(&mut alice, chat, proposed.id(), true);
    assert_eq!(outcome(&alice, chat), Outcome::Expired);

    let mut alice = Person::new();
    let chat = group(&mut alice, &[bob.id()]);
    let target = alice.write(chat, Body::Proposed { rule: YEAR });
    // Carol joins later and cannot decide about it.
    let peers = vec![carol.id()];
    alice.write(chat, Body::MembersAdded { peers });
    carol.pull(&alice, chat);
    vote(&mut carol, chat, target.id(), true);
    alice.pull(&carol, chat);
    let shown = alice.store.proposals(chat).unwrap().remove(0);
    assert_eq!(
        (shown.agree, shown.outcome),
        (vec![alice.id()], Outcome::Open)
    );
}
