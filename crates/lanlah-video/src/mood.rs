//! Notices what is shown.
//!
//! The processor encodes programs and documents better than any graphics adapter,
//! but only while it can keep up. So its own effort tells best when a game or a
//! film has begun. Whether it is over can be seen from how often something new
//! comes: programs rest most of the time.

use std::time::{Duration, Instant};

use crate::codec::Content;
use crate::fidelity::Focus;

/// Share of its time that the processor may spend on a show. Scrolling a page of
/// text needs about half of that.
const LIMIT: f32 = 0.8;
/// Pictures that are new, compared to all there could be, below which it is calm.
const CALM: f32 = 0.25;
/// How far back the averages look.
const EFFORT: Duration = Duration::from_millis(600);
const MOVEMENT: Duration = Duration::from_millis(1500);
/// Time between two changes of mind. Each one costs a whole picture.
const REST: Duration = Duration::from_secs(4);

/// Decides how something has to be encoded.
#[derive(Clone, Debug)]
pub(crate) struct Mood {
    content: Content,
    changed: Option<Instant>,
    seen: Option<Instant>,
    /// Share of the time that encoding every picture would take.
    effort: f32,
    /// Share of the pictures that are new.
    movement: f32,
}

impl Default for Mood {
    fn default() -> Self {
        Self {
            content: Content::Still,
            changed: None,
            seen: None,
            effort: 0.0,
            movement: 1.0,
        }
    }
}

impl Mood {
    /// What is shown at the moment, as far as nobody has decided otherwise.
    pub(crate) const fn content(&self, focus: Focus) -> Content {
        match focus {
            Focus::Automatic => self.content,
            Focus::Sharpness => Content::Still,
            Focus::Motion => Content::Lively,
        }
    }

    /// Learns from a moment at which a picture was due. `spent` is the time that
    /// the processor needed for it, or nothing if it was not new. `rate` is how
    /// many pictures per second are wished for.
    pub(crate) fn learn(&mut self, now: Instant, spent: Option<Duration>, rate: u32) {
        let passed = self.seen.map_or(Duration::ZERO, |seen| now - seen);
        self.seen = Some(now);
        let weight = |window: Duration| {
            let share = passed.as_secs_f32() / window.as_secs_f32();
            1.0 - (-share).exp()
        };
        let effort = spent.map_or(0.0, |spent| spent.as_secs_f32() * rate as f32);
        self.effort += (effort - self.effort) * weight(EFFORT);
        let movement = f32::from(u8::from(spent.is_some()));
        self.movement += (movement - self.movement) * weight(MOVEMENT);

        if self.changed.is_some_and(|changed| now - changed < REST) {
            return;
        }
        let content = match self.content {
            Content::Still if self.effort > LIMIT => Content::Lively,
            Content::Lively if self.movement < CALM => Content::Still,
            _ => return,
        };
        tracing::debug!(?content, effort = self.effort, "something else is shown");
        self.content = content;
        self.changed = Some(now);
        self.effort = 0.0;
        self.movement = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOT: Duration = Duration::from_micros(16_667);

    /// Lives through some seconds in which every `each`th picture is new and takes
    /// `milliseconds`.
    fn live(mood: &mut Mood, now: &mut Instant, seconds: f32, each: u32, milliseconds: u64) {
        for slot in 0..(seconds * 60.0) as u32 {
            *now += SLOT;
            let is_new = slot % each == 0;
            mood.learn(
                *now,
                is_new.then(|| Duration::from_millis(milliseconds)),
                60,
            );
        }
    }

    #[test]
    fn games_are_noticed_and_so_is_their_end() {
        let (mut mood, mut now) = (Mood::default(), Instant::now());
        // Writing, then scrolling for a while.
        live(&mut mood, &mut now, 5.0, 6, 5);
        live(&mut mood, &mut now, 5.0, 1, 9);
        assert_eq!(mood.content(Focus::Automatic), Content::Still);
        // A game is far too much for the processor.
        live(&mut mood, &mut now, 1.0, 1, 40);
        assert_eq!(mood.content(Focus::Automatic), Content::Lively);
        // The graphics adapter takes no time at all.
        live(&mut mood, &mut now, 10.0, 1, 0);
        assert_eq!(mood.content(Focus::Automatic), Content::Lively);
        // A film has fewer pictures, but it is not calm.
        live(&mut mood, &mut now, 10.0, 2, 0);
        assert_eq!(mood.content(Focus::Automatic), Content::Lively);
        live(&mut mood, &mut now, 4.0, 12, 0);
        assert_eq!(mood.content(Focus::Automatic), Content::Still);
    }

    #[test]
    fn it_does_not_change_its_mind_all_the_time() {
        let (mut mood, mut now) = (Mood::default(), Instant::now());
        live(&mut mood, &mut now, 1.0, 1, 40);
        assert_eq!(mood.content(Focus::Automatic), Content::Lively);
        live(&mut mood, &mut now, 2.5, 60, 0);
        assert_eq!(mood.content(Focus::Automatic), Content::Lively);
    }

    #[test]
    fn people_know_better() {
        let (mut mood, mut now) = (Mood::default(), Instant::now());
        live(&mut mood, &mut now, 2.0, 1, 40);
        assert_eq!(mood.content(Focus::Sharpness), Content::Still);
        assert_eq!(Mood::default().content(Focus::Motion), Content::Lively);
    }
}
