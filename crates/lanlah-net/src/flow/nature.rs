//! What a network does to packets by itself.
//!
//! On some networks, every packet takes another time: 30 ms, then 48, then 35. That looks like a
//! queue, but sending less does not make it shorter. [`Nature`] tells both apart. It has to be
//! sure in two ways:
//!
//! 1. Packets already arrive unevenly while there are only voices. Somebody else's files can do
//!    that to any network for a while, so its quietest time counts.
//! 2. While a lot is sent, they do not wait longer when it is more, and not shorter when it is
//!    less.
//!
//! Whatever is left then is usual there, and no reason to slow down.

use super::ACK_DELAY;
use super::steady::TARGET;

/// How much a round counts compared to the next one, in what is found out while a lot is sent.
const FADING: f64 = 0.95;
/// Before so many rounds, nothing is known.
const FEW: f64 = 4.0;
/// So many standard errors are left for doubt.
const DOUBT: f64 = 1.0;
/// Within so many standard deviations, everything is usual.
const DEVIATIONS: f64 = 1.5;
/// This share of what was learned is forgotten in every round.
const FORGETTING: f64 = 0.02;

/// The first rounds of a connection are not usual.
const SKIPPED: u32 = 8;
/// It takes so many rounds to know how a network behaves while next to nothing is sent.
const EXPERIENCE: u32 = 16;
/// How much a new round counts in that.
const LEARNING: f64 = 0.1;
/// So many average deviations are possible.
const SPAN: f64 = 4.0;
/// If it is less than this many seconds, the network is quiet.
const LITTLE: f64 = 0.005;
/// For [`Nature::at_rest`], which allows less.
const SOME: f64 = 0.004;
/// The same while somebody shows something. Pictures make every network a little restless.
const LITTLE_BUSY: f64 = 0.012;
/// Less than this many seconds are not worth it. They would change nothing for a picture, but every
/// change of the pace has to settle again.
const WORTH: f64 = 0.0015;
/// Even a quiet network can become a restless one. By this share, the quietest time is forgotten
/// in every round.
const DRIFT: f64 = 0.001;

/// How long packets wait on a network without anybody being to blame for it, in seconds.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Nature {
    calm: Calm,
    influence: Influence,
    learned: f64,
}

impl Nature {
    /// How long they usually wait, no matter how much is sent.
    pub(super) const fn usual(&self) -> f64 {
        self.learned
    }

    /// How long most of them waited when next to nothing was sent, or nothing on a quiet network.
    /// Unlike what is [usual](Self::usual), it doesn't have to be proven while a lot is sent.
    pub(super) fn at_rest(&self) -> f64 {
        self.calm.most()
    }

    /// Next to nothing was sent in a round, and packets have waited so long. `is_busy` says whether
    /// somebody shows something meanwhile, no matter to whom.
    pub(super) fn rest(&mut self, wait: f64, is_busy: bool) {
        self.calm.note(wait, is_busy);
    }

    /// More was there to be sent in a round than `sent`, and packets have waited so long. Nothing
    /// above `most` is ever usual.
    pub(super) fn work(&mut self, sent: f64, wait: f64, most: f64) {
        self.influence.note(sent, wait);
        // They always may wait a little.
        let left = self.influence.left_without() - TARGET;
        let usual = left.min(self.calm.quietest).min(most);
        if usual > WORTH {
            self.learned = self.learned.max(usual);
        }
    }

    /// Lets go of what was learned, a little in every round.
    pub(super) fn forget(&mut self) {
        self.learned *= 1.0 - FORGETTING;
    }

    /// Times are measured in another way from now on.
    pub(super) fn begin_anew(&mut self) {
        self.influence = Influence::default();
    }
}

/// How unevenly packets arrive while next to nothing is sent.
#[derive(Clone, Copy, Debug, Default)]
struct Calm {
    rounds: u32,
    average: f64,
    deviation: f64,
    /// By how much they were usually late when that was least lately. It is not more than nothing
    /// if the network is quiet.
    quietest: f64,
}

impl Calm {
    /// How long most packets wait.
    fn most(&self) -> f64 {
        if self.rounds < SKIPPED + EXPERIENCE {
            return 0.0;
        }
        // With so few packets, the other side always takes its time to say that they are there.
        let late = (self.average - ACK_DELAY.as_secs_f64()).max(0.0);
        let most = late + DEVIATIONS * self.deviation;
        if most < SOME { 0.0 } else { most }
    }

    fn note(&mut self, wait: f64, is_busy: bool) {
        self.rounds = self.rounds.saturating_add(1);
        let rounds = self.rounds.saturating_sub(SKIPPED);
        if rounds == 0 {
            return;
        }
        let pace = LEARNING.max(1.0 / f64::from(rounds));
        let off = wait - self.average;
        self.average += pace * off;
        self.deviation += pace * (off.abs() - self.deviation);
        if rounds < EXPERIENCE {
            return;
        }
        // With so few packets, the other side always takes its time to say that they are there.
        let late = (self.average - ACK_DELAY.as_secs_f64()).max(0.0);
        let little = if is_busy { LITTLE_BUSY } else { LITTLE };
        let uneven = SPAN * self.deviation + late - little;
        if rounds == EXPERIENCE || uneven < self.quietest {
            self.quietest = uneven;
        } else {
            self.quietest += DRIFT * (uneven - self.quietest);
        }
    }
}

/// How much longer packets wait when more is sent.
///
/// That is the slope of a line through the last rounds: how much was sent, as a logarithm, and how
/// long packets have waited.
#[derive(Clone, Copy, Debug, Default)]
struct Influence {
    /// So many rounds count, the older ones less than the others.
    rounds: f64,
    /// Averages of both.
    sent: f64,
    wait: f64,
    /// How much both vary, each of them and together.
    sent_varies: f64,
    wait_varies: f64,
    both_vary: f64,
}

impl Influence {
    fn note(&mut self, sent: f64, wait: f64) {
        let sent = sent.max(1.0).ln();
        self.rounds = FADING * self.rounds + 1.0;
        let (more_sent, more_wait) = (sent - self.sent, wait - self.wait);
        self.sent += more_sent / self.rounds;
        self.wait += more_wait / self.rounds;
        let (left_sent, left_wait) = (sent - self.sent, wait - self.wait);
        self.sent_varies = FADING * self.sent_varies + more_sent * left_sent;
        self.wait_varies = FADING * self.wait_varies + more_wait * left_wait;
        self.both_vary = FADING * self.both_vary + more_sent * left_wait;
    }

    /// How long packets would usually still wait if a lot less were sent. Nothing as long as that is
    /// not clear.
    fn left_without(&self) -> f64 {
        if self.rounds < FEW || self.sent_varies < 1e-6 {
            return 0.0;
        }
        let slope = self.both_vary / self.sent_varies;
        let unexplained = (self.wait_varies - slope * self.both_vary).max(0.0);
        let unexplained = unexplained / (self.rounds - 2.0);
        let error = (unexplained / self.sent_varies).sqrt();
        let ours = (slope + DOUBT * error).max(0.0);
        (self.wait + DEVIATIONS * unexplained.sqrt() - ours).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers between 0 and 1 that are the same every time.
    fn random() -> impl Iterator<Item = f64> {
        let mut state = 1_u64;
        std::iter::repeat_with(move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) as f64 / (1_u64 << 31) as f64
        })
    }

    /// A network on which packets take up to so many seconds longer, and how much is sent in every
    /// round.
    fn uneven(most: f64) -> (Nature, Vec<(f64, f64)>) {
        let mut nature = Nature::default();
        let mut random = random();
        let mut next = || random.next().unwrap();
        for _ in 0..60 {
            nature.rest(ACK_DELAY.as_secs_f64() + most * next().powi(2), false);
        }
        let rounds = (0..60).map(|_| (20_000.0 * (1.0 + 2.0 * next()), most * next().powi(2)));
        let rounds = rounds.collect();
        (nature, rounds)
    }

    #[test]
    fn what_a_network_does_by_itself_is_usual() {
        let (mut nature, rounds) = uneven(0.03);
        for (sent, wait) in rounds {
            nature.work(sent, wait, 1.0);
        }
        // On average they wait 10 ms.
        assert!(
            nature.usual() > 0.008 && nature.usual() < 0.035,
            "{nature:?}"
        );
        let before = nature.usual();
        for _ in 0..100 {
            nature.forget();
        }
        assert!(nature.usual() < 0.2 * before);
    }

    #[test]
    fn nothing_above_the_most_is_usual() {
        let (mut nature, rounds) = uneven(0.03);
        for (sent, wait) in rounds {
            nature.work(sent, wait, 0.004);
        }
        assert!((nature.usual() - 0.004).abs() < 1e-9, "{nature:?}");
    }

    #[test]
    fn a_queue_of_our_own_is_never_usual() {
        let (mut nature, rounds) = uneven(0.03);
        // A line that carries 1 MB per second, and 20 ms there and back.
        for (sent, _) in rounds {
            nature.work(sent, (sent / 1e6 - 0.02).max(0.0), 1.0);
        }
        assert!(nature.usual() < 1e-3, "{nature:?}");
    }

    /// Others make a queue as well, so packets wait without it being our doing. But the network
    /// was quiet before.
    #[test]
    fn a_quiet_network_does_not_become_restless_because_of_others() {
        let mut nature = Nature::default();
        for _ in 0..60 {
            nature.rest(ACK_DELAY.as_secs_f64(), false);
        }
        for (number, wait) in random().take(100).enumerate() {
            nature.rest(0.02 * wait, false);
            nature.work(20_000.0 + 400.0 * number as f64, 0.02 * wait, 1.0);
        }
        assert!(nature.usual() < 1e-3, "{nature:?}");
    }

    #[test]
    fn one_round_says_nothing() {
        let (mut nature, _) = uneven(0.03);
        nature.work(20_000.0, 0.02, 1.0);
        nature.work(30_000.0, 0.02, 1.0);
        assert!(nature.usual() <= 0.0, "{nature:?}");
    }
}
