//! Catching up, chains and votes between complete clients.

use lanlah_wire::op::Rule;

use super::*;
use crate::{Insight, Keep, Outcome, Progress};

impl Client {
    fn inspect(&mut self, conversation: ConversationId) -> Insight {
        self.send(Command::Inspect(conversation));
        self.wait("an insight", |event| match event {
            Event::Insight(insight) if insight.conversation == conversation => Some(*insight),
            _ => None,
        })
    }

    /// Everything that was told about catching up, until it was complete.
    fn catches_up(&mut self) -> Vec<Progress> {
        let mut all = Vec::new();
        self.wait("catching up", |event| match event {
            Event::CatchingUp(_, Some(progress)) => {
                all.push(progress);
                None
            }
            Event::CatchingUp(_, None) => Some(()),
            _ => None,
        });
        all
    }

    /// Waits until both have the same history.
    fn agrees_with(&mut self, other: &mut Self, conversation: ConversationId) -> Insight {
        let start = Instant::now();
        loop {
            let (own, theirs) = (self.inspect(conversation), other.inspect(conversation));
            if own.chain.code == theirs.chain.code {
                return own;
            }
            assert!(start.elapsed() < PATIENCE, "{own:?}\n{theirs:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn group(owner: &mut Client, members: &[PeerId]) -> ConversationId {
    owner.send(Command::CreateGroup {
        name: "Friends".to_owned(),
        emblem: String::new(),
        members: members.to_vec(),
    });
    owner.opened()
}

#[test]
fn it_shows_how_far_it_has_caught_up() {
    const COUNT: usize = 1800;
    let (mut alice, mut bob, mut carol) = (
        Client::new("Alice"),
        Client::new("Bob"),
        Client::new("Carol"),
    );
    let chat = group(&mut alice, &[bob.me, carol.me]);
    bob.meet(&alice);
    bob.conversation(|c| c.id == chat);
    for number in 0..COUNT / 2 {
        alice.post(chat, &format!("from alice, {number}"));
        bob.post(chat, &format!("from bob, {number}"));
    }
    alice.agrees_with(&mut bob, chat);

    // Carol comes home.
    carol.meet(&alice);
    carol.meet(&bob);
    let told = carol.catches_up();
    let last = told.last().unwrap();
    assert!(last.total as usize > COUNT, "{last:?}");
    assert!(last.done < last.total, "{last:?}");
    // A fast computer is done before there is anything else to tell.
    assert!(last.done > 0 || told.len() == 1, "{told:?}");
    assert!(told.is_sorted_by_key(|progress| progress.done), "{told:?}");
    // Whoever is there first may have handed over everything already.
    let from: HashSet<PeerId> = told.iter().flat_map(|told| &told.from).copied().collect();
    assert!(!from.is_empty() && from.is_subset(&HashSet::from([alice.me, bob.me])));
    assert_eq!(texts(&carol.history(chat)).len(), COUNT);
    let insight = carol.agrees_with(&mut alice, chat);
    assert_eq!(insight.chain.length as usize, COUNT + 1);
    assert_eq!(insight.chain.flaws, []);
    assert_eq!(insight.usage.unwrap().messages as usize, COUNT);

    carol.send(Command::Audit(chat));
    let audit = carol.wait("an audit", |event| match event {
        Event::Audited(_, audit) => Some(audit),
        _ => None,
    });
    assert!(audit.is_whole());
    assert_eq!(audit.checked as usize, COUNT + 1);
}

#[test]
fn a_lost_history_comes_back_from_others() {
    let (mut alice, mut bob) = (Client::new("Alice"), Client::new("Bob"));
    alice.send(Command::OpenDirect(bob.me));
    let chat = alice.opened();
    alice.meet(&bob);
    alice.post(chat, "keep this for me");
    bob.hears("keep this for me");
    bob.post(chat, "I will");
    alice.hears("I will");

    // A new computer, but the same person. Only Bob still has everything.
    let mut again = alice.reborn();
    alice.engine.take().unwrap().quit();
    again.meet(&bob);
    let seen = again.conversation(|c| c.id == chat && c.preview.is_some());
    assert_eq!(seen.kind, Kind::Direct(bob.me));
    again.agrees_with(&mut bob, chat);
    assert_eq!(texts(&again.history(chat)), ["keep this for me", "I will"]);
    // And it goes on from there.
    again.post(chat, "thanks");
    bob.hears("thanks");
    assert_eq!(again.agrees_with(&mut bob, chat).chain.flaws, []);
}

#[test]
fn a_group_votes_on_its_rules() {
    let (mut alice, mut bob) = (Client::new("Alice"), Client::new("Bob"));
    let chat = group(&mut alice, &[bob.me]);
    alice.meet(&bob);
    bob.conversation(|c| c.id == chat);
    assert_eq!(alice.inspect(chat).keep, Keep::USUAL);

    alice.send(Command::Propose(chat, Rule::Keep(Some(30))));
    let shown = |outcome: fn(Outcome) -> bool| {
        move |event| {
            let entries = match event {
                Event::Entries { added, changed, .. } => added.into_iter().chain(changed),
                _ => return None,
            };
            entries
                .filter_map(|entry| match entry.content {
                    Content::Proposal(proposal) => Some(proposal),
                    _ => None,
                })
                .find(|proposal| outcome(proposal.outcome))
        }
    };
    let proposal = bob.wait("a proposal", shown(|outcome| outcome == Outcome::Open));
    assert_eq!((proposal.author, proposal.needed()), (alice.me, 2));
    assert_eq!(bob.inspect(chat).open, std::slice::from_ref(&proposal));
    bob.send(Command::Vote {
        conversation: chat,
        proposal: proposal.id,
        agrees: true,
    });
    let is_accepted = |outcome| matches!(outcome, Outcome::Accepted(_));
    alice.wait("the result", shown(is_accepted));
    for client in [&mut alice, &mut bob] {
        let insight = client.inspect(chat);
        assert_eq!(insight.rules.keep, Some(Keep::Days(30)));
        assert_eq!((insight.keep, insight.own_keep), (Keep::Days(30), None));
        assert_eq!(insight.open, []);
    }
    // What somebody wants for themselves counts more.
    alice.send(Command::SetKeep(chat, Some(Keep::Forever)));
    let insight = alice.inspect(chat);
    assert_eq!(
        (insight.keep, insight.own_keep),
        (Keep::Forever, Some(Keep::Forever))
    );
    let mut settings = bob.settings.clone();
    settings.storage.keep = Some(Keep::Days(7));
    bob.send(Command::Configure(Box::new(settings)));
    assert_eq!(bob.inspect(chat).keep, Keep::Days(7));
}

#[test]
fn everybody_can_see_what_was_changed() {
    let (mut alice, mut bob) = (Client::new("Alice"), Client::new("Bob"));
    alice.meet(&bob);
    alice.send(Command::OpenDirect(bob.me));
    let chat = alice.opened();
    alice.post(chat, "at eight");
    let message = bob.hears("at eight").id;
    alice.send(Command::Edit(chat, message, "at nine".to_owned()));
    bob.wait("the change", |event| match event {
        Event::Entries { changed, .. } => (!changed.is_empty()).then_some(()),
        _ => None,
    });
    bob.send(Command::LoadVersions(message));
    let versions = bob.wait("all versions", |event| match event {
        Event::Versions(id, versions) if id == message => Some(versions),
        _ => None,
    });
    let texts: Vec<&str> = versions.iter().map(|version| &*version.text).collect();
    assert_eq!(texts, ["at eight", "at nine"]);
    bob.send(Command::Measure);
    let stored = bob.wait("the size of everything", |event| match event {
        Event::Stored(stored) => Some(stored),
        _ => None,
    });
    assert!(stored.size > 0);
    assert_eq!((stored.usage.len(), stored.usage[0].messages), (1, 1));
}
