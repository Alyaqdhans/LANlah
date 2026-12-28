//! Decides when an encoder hears of another number of bits.
//!
//! The network says ten times a second how many there are. The encoder on the processor deals with
//! that. But those of graphics adapters forget every time how large their pictures usually are,
//! and begin with some that are far too large. With ten changes in a second, they use two or
//! three times as much as they have, and everything backs up. So they only hear of what there
//! usually is, and seldom.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Whoever deals with every change hears of it when there are this much more or less bits.
const NOTICEABLE: f32 = 0.06;
/// For everybody else, it has to be worth it.
const WORTH_IT: f32 = 0.15;
/// They hear of what there was half of the time lately. Now and then, there is next to nothing for
/// a moment, and that does not mean anything.
const LOOK_BACK: Duration = Duration::from_millis(1200);
/// They hear sooner of a change to less, or to so many times more.
const SOON: u32 = 2;
const MUCH_MORE: f32 = 2.0;
/// With less than this share of what they know of, they hear of it after this time, but only of
/// half of it at a time. Often, it is over a moment later.
const FAR_LESS: f32 = 0.4;
const EMERGENCY: Duration = Duration::from_millis(500);
const AT_ONCE: f32 = 0.5;

/// What an encoder knows about the bits for every picture.
#[derive(Clone, Debug)]
pub(crate) struct Purse {
    /// What it was told, and when.
    known: f32,
    told: Instant,
    /// How many there were lately, and when.
    last: VecDeque<(Instant, f32)>,
    /// Since when there are far fewer.
    short: Option<Instant>,
}

impl Purse {
    /// A new encoder begins with so many bits for every picture.
    pub(crate) const fn new(now: Instant, share: f32) -> Self {
        Self {
            known: share,
            told: now,
            last: VecDeque::new(),
            short: None,
        }
    }

    /// There are so many bits for every picture at the moment. An encoder needs some time until
    /// it is used to another number. Returns how many it should hear of, if it is time for that.
    pub(crate) fn look(&mut self, now: Instant, share: f32, settles: Duration) -> Option<f32> {
        let passed = |since: Instant| now.saturating_duration_since(since);
        self.last.push_back((now, share));
        while self
            .last
            .front()
            .is_some_and(|(time, _)| passed(*time) > LOOK_BACK)
        {
            self.last.pop_front();
        }
        let is_short = share < FAR_LESS * self.known;
        self.short = is_short.then(|| self.short.unwrap_or(now));
        let is_urgent = self.short.is_some_and(|since| passed(since) >= EMERGENCY);
        let time = passed(self.told);

        let next = if settles.is_zero() {
            let is_noticeable = (share / self.known - 1.0).abs() > NOTICEABLE;
            is_noticeable.then_some(share)
        } else if is_urgent && time >= EMERGENCY {
            Some(share.max(AT_ONCE * self.known))
        } else {
            let usual = self.usual();
            let more = usual / self.known;
            let is_soon = more < 1.0 || more >= MUCH_MORE;
            let pause = if is_soon { settles / SOON } else { settles };
            ((more - 1.0).abs() > WORTH_IT && time >= pause).then_some(usual)
        };
        if let Some(next) = next {
            (self.known, self.told, self.short) = (next, now, None);
        }
        next
    }

    /// How many bits there were for every picture at least, half of the time.
    fn usual(&self) -> f32 {
        let mut shares: Vec<f32> = self.last.iter().map(|(_, share)| *share).collect();
        let middle = shares.len() / 2;
        *shares.select_nth_unstable_by(middle, f32::total_cmp).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTLES: Duration = Duration::from_millis(1500);

    /// Looks ten times a second for so many seconds. Returns every number that the encoder hears.
    fn run(
        purse: &mut Purse,
        now: &mut Instant,
        seconds: u32,
        settles: Duration,
        share: impl Fn(u32) -> f32,
    ) -> Vec<f32> {
        let looks = 0..seconds * 10;
        let news = looks.filter_map(|look| {
            *now += Duration::from_millis(100);
            purse.look(*now, share(look), settles)
        });
        news.collect()
    }

    #[test]
    fn whoever_deals_with_it_hears_of_everything() {
        let mut now = Instant::now();
        let mut purse = Purse::new(now, 100.0);
        let shares = |look| if look % 2 == 0 { 100.0 } else { 90.0 };
        let news = run(&mut purse, &mut now, 1, Duration::ZERO, shares);
        assert_eq!(news[..2], [90.0, 100.0]);
        assert_eq!(news.len(), 9);
        let news = run(&mut purse, &mut now, 2, Duration::ZERO, |_| 93.0);
        assert_eq!(news.len(), 0, "{news:?}");
    }

    #[test]
    fn all_others_only_hear_of_what_usually_is() {
        let mut now = Instant::now();
        let mut purse = Purse::new(now, 100.0);
        // On the way up, there is a little more every time.
        let news = run(&mut purse, &mut now, 6, SETTLES, |look| {
            (100.0 * 1.3_f32.powi(look as i32)).min(1200.0)
        });
        assert!((2..=5).contains(&news.len()), "{news:?}");
        assert!(news.last().is_some_and(|last| *last > 1000.0), "{news:?}");
        // Now and then, there is next to nothing for a moment.
        let news = run(&mut purse, &mut now, 20, SETTLES, |look| {
            if look % 40 < 3 { 50.0 } else { 1200.0 }
        });
        assert!(news.len() < 2, "{news:?}");
        assert!(news.iter().all(|news| *news > 1100.0), "{news:?}");
        // If it stays like that, the encoder hears of it soon.
        let news = run(&mut purse, &mut now, 2, SETTLES, |_| 100.0);
        assert!(news[0] < 700.0 && news.len() > 2, "{news:?}");
        assert!(news.last().is_some_and(|last| *last < 200.0), "{news:?}");
    }
}
