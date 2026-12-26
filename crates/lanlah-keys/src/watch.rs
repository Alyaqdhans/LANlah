//! Waits for keys.

use std::io;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use crate::{Chord, is_held};

/// Time between two looks. Nobody can press a key so shortly that it falls in between.
const PAUSE: Duration = Duration::from_millis(15);

/// Looks at some keys until it is dropped.
#[derive(Debug)]
pub struct Watch {
    /// The thread ends as soon as this is gone.
    _alive: Sender<()>,
}

/// What was held the last time somebody looked.
struct Before(Vec<(Chord, bool)>);

impl Before {
    /// Looks at everything and says what has changed: which one, and whether it is held now.
    fn look(&mut self, is_held: impl Fn(Chord) -> bool) -> Vec<(usize, bool)> {
        let held: Vec<bool> = self.0.iter().map(|(chord, _)| is_held(*chord)).collect();
        let means_other = |chord: Chord| {
            let mut others = self.0.iter().zip(&held);
            others.any(|((other, _), is_held)| *is_held && chord.is_part_of(*other))
        };
        let now = self.0.iter().zip(&held);
        let now = now.map(|((chord, _), is_held)| *is_held && !means_other(*chord));
        let now: Vec<bool> = now.collect();
        let mut changes = Vec::new();
        for (index, ((_, before), now)) in self.0.iter_mut().zip(now).enumerate() {
            if *before != now {
                *before = now;
                changes.push((index, now));
            }
        }
        changes
    }
}

impl Watch {
    /// Begins to look at some keys. `heard` is told which of them is held or not any more, on
    /// another thread. Whatever is held already does not count.
    ///
    /// # Errors
    ///
    /// Fails when the system has no thread for it.
    pub fn new(
        chords: Vec<Chord>,
        heard: impl Fn(usize, bool) + Send + 'static,
    ) -> io::Result<Self> {
        let (alive, life) = mpsc::channel();
        std::thread::Builder::new()
            .name("keys".to_owned())
            .spawn(move || {
                let known = chords.into_iter().map(|chord| (chord, is_held(chord)));
                let mut before = Before(known.collect());
                while life.recv_timeout(PAUSE) == Err(RecvTimeoutError::Timeout) {
                    for (index, is_down) in before.look(is_held) {
                        heard(index, is_down);
                    }
                }
            })?;
        Ok(Self { _alive: alive })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Key, Modifiers};

    #[test]
    fn only_changes_are_told() {
        let (mute, deafen) = (Chord::from(Key::F8), Chord::from(Key::F9));
        let mut before = Before(vec![(mute, false), (deafen, false)]);
        assert_eq!(before.look(|_| false), []);
        assert_eq!(before.look(|chord| chord == deafen), [(1, true)]);
        assert_eq!(before.look(|chord| chord == deafen), []);
        assert_eq!(before.look(|chord| chord == mute), [(0, true), (1, false)]);
    }

    #[test]
    fn the_longest_one_is_meant() {
        let few = Chord::from(Key::KeyM);
        let many = Chord {
            modifiers: Modifiers::CONTROL,
            ..few
        };
        let mut before = Before(vec![(few, false), (many, false)]);
        // Whoever holds both holds the first one as well.
        assert_eq!(before.look(|_| true), [(1, true)]);
        assert_eq!(before.look(|chord| chord == few), [(0, true), (1, false)]);
    }

    #[test]
    fn it_ends_when_nobody_wants_it_any_more() {
        let (tell, told) = mpsc::channel::<()>();
        let watch = Watch::new(vec![Chord::from(Key::F20)], move |_, _| {
            let _ = tell.send(());
        });
        drop(watch.unwrap());
        // The thread is gone together with whatever it would have told.
        let end = told.recv_timeout(Duration::from_secs(5));
        assert_eq!(end, Err(RecvTimeoutError::Disconnected));
    }
}
