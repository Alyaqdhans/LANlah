//! People pass the list of plugins on to each other, and the engine does not look into it.

use super::*;
use crate::Packed;

impl Client {
    /// The user has this list from now on.
    fn has_list(&self, made: u64) {
        let content = vec![made as u8; 100 + made as usize];
        self.send(Command::Catalogue(Some(Packed {
            made,
            content: content.into(),
        })));
    }

    /// Waits for a list from somebody else, and keeps it like the window does.
    fn gets_list(&mut self) -> (PeerId, u64) {
        let (peer, content) = self.wait("a list", |event| match event {
            Event::Catalogue(peer, content) => Some((peer, content)),
            _ => None,
        });
        let made = content.len() as u64 - 100;
        assert!(content.iter().all(|byte| *byte == made as u8));
        self.has_list(made);
        (peer, made)
    }
}

#[test]
fn the_newest_list_reaches_everybody() {
    let without = |settings: &mut Settings| settings.plugins.nearby = false;
    let [mut anna, mut bob] = ["Anna", "Bob"].map(Client::new);
    let mut carol = Client::saying("Carol", "0.7.1", |_| {});
    let mut dana = Client::with("Dana", without);
    anna.has_list(7);
    for other in [&mut bob, &mut carol, &mut dana] {
        anna.meet(other);
        let peer = anna.me;
        other.wait("Anna", |event| match event {
            Event::Person(person) => {
                (person.id == peer && person.connection.is_some()).then_some(())
            }
            _ => None,
        });
    }
    assert_eq!(bob.gets_list(), (anna.me, 7));

    // An older one is not worth anything, and a newer one goes to everybody who takes one.
    bob.has_list(3);
    bob.has_list(9);
    assert_eq!(anna.gets_list(), (bob.me, 9));

    // Whoever does not want that, or knows nothing about it, hears nothing.
    let is_list = |event: Event| matches!(event, Event::Catalogue(..)).then_some(());
    std::thread::sleep(Duration::from_millis(300));
    for other in [&mut carol, &mut dana] {
        while let Ok(event) = other.event() {
            assert_eq!(is_list(event), None);
        }
    }
}
