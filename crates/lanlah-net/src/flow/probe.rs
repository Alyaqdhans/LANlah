//! Finds out how much can leave a computer.
//!
//! A block of data goes to several others at once. How much longer than a single packet all of
//! it needs says how fast it could leave. The first block is so small that a voice next to it
//! hardly has to wait, even behind a slow line. The next ones are larger, until it takes long
//! enough to be measured. That is over in a sixth of a second.

use std::time::Duration;

/// Packets of the first block, and of the largest one. If it is known that a line is slow, there
/// are less.
const FIRST: usize = 16;
const LAST: usize = 384;
const LEAST: usize = 6;
/// A block that takes so much longer shows clearly how fast the line is. That is less if it is
/// known roughly.
const CLEAR: Duration = Duration::from_millis(18);
const CLEAR_AGAIN: Duration = Duration::from_millis(8);
/// What takes at least so much longer is measured well.
const VISIBLE: Duration = Duration::from_millis(8);
/// Two rates are alike if one has at least this share of the other one.
const ALIKE: f64 = 0.7;
/// If it is known roughly how fast a line is, a block takes so many seconds. That many bytes
/// are in a packet.
const AGAIN: f64 = 0.015;
const PACKET: f64 = 1500.0;
/// How exact the times are.
const NOISE: Duration = Duration::from_millis(3);

/// Finds out how much can leave a computer.
///
/// Give it to [`measure`](crate::measure).
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    packets: usize,
    /// A block is long enough if it takes so much longer than a single packet.
    clear: Duration,
    /// Nobody needs to know whether it is more than so many bytes per second.
    enough: f64,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            packets: FIRST,
            clear: CLEAR,
            enough: f64::INFINITY,
        }
    }
}

impl Probe {
    /// For a line that could take about so many bytes per second before. A single block is
    /// usually enough then, and it is as small as possible.
    pub(crate) fn again(rate: f64) -> Self {
        let packets = (AGAIN * rate / PACKET) as usize;
        Self {
            packets: packets.clamp(LEAST, LAST),
            clear: CLEAR_AGAIN,
            enough: f64::INFINITY,
        }
    }

    /// The same if nobody needs to know whether it is more than so many bytes per second.
    pub(crate) fn up_to(self, enough: f64) -> Self {
        Self {
            packets: self.packets.min(FIRST),
            enough,
            ..self
        }
    }

    /// Packets of the next block, all together.
    pub(crate) const fn packets(self) -> usize {
        self.packets
    }

    /// Takes in how the last block went: how many bytes every connection got of it, and how much
    /// longer than a single packet they needed. Returns how many bytes per second can leave,
    /// once that is known.
    pub(crate) fn note(&mut self, parts: &mut [(usize, Duration)]) -> Option<f64> {
        parts.sort_unstable_by_key(|(_, longer)| *longer);
        // So many bytes have left by then, or more. Whoever is slow at the other end does not
        // matter, because the others say more.
        let mut bytes = 0;
        let rates = parts.iter().map(|(part, longer)| {
            bytes += *part;
            let longer = (*longer).max(NOISE);
            (bytes as f64 / longer.as_secs_f64(), longer)
        });
        let rates: Vec<_> = rates.collect();
        let fastest = |limit| {
            let rates = rates.iter().filter(|rate| rate.1 >= limit);
            rates.map(|rate| rate.0).fold(0.0, f64::max)
        };
        let best = fastest(NOISE);
        let last = rates.iter().rev().find(|rate| rate.0 >= ALIKE * best);
        let longest = last.map_or(NOISE, |rate| rate.1);
        if longest >= self.clear || self.packets >= LAST || best >= self.enough {
            let visible = fastest(VISIBLE);
            return Some(if visible >= ALIKE * best {
                visible
            } else {
                best
            });
        }
        // The next one should be long enough, but not a lot longer.
        let factor = 1.3 * self.clear.as_secs_f64() / longest.as_secs_f64();
        self.packets = (self.packets as f64 * factor.clamp(2.0, 4.0)) as usize;
        self.packets = self.packets.min(LAST);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is found out about a line that can take so many megabits per second, and how many
    /// seconds the blocks took together.
    fn measure(megabits: f64) -> (f64, f64) {
        let (mut probe, mut time) = (Probe::default(), 0.0);
        loop {
            let bytes = probe.packets() * 1500;
            let longer = bytes as f64 * 8.0 / (megabits * 1e6);
            time += longer;
            let mut parts = [(bytes, Duration::from_secs_f64(longer))];
            if let Some(rate) = probe.note(&mut parts) {
                return (rate * 8e-6, time);
            }
        }
    }

    #[test]
    fn every_line_is_measured_quickly() {
        for megabits in [0.5, 2.0, 7.0, 20.0, 50.0, 90.0, 150.0] {
            let (rate, time) = measure(megabits);
            assert!((rate / megabits - 1.0).abs() < 0.01, "{megabits}: {rate}");
            // The first block already takes that long on the slowest ones.
            let first = FIRST as f64 * 0.012 / megabits;
            assert!(time < first.max(0.08) + 0.001, "{megabits}: {time} s");
        }
        // It does not matter how much faster it is than anybody needs.
        assert!(measure(10_000.0).0 > 150.0);
    }

    #[test]
    fn a_known_line_only_needs_a_small_block() {
        let rate = 20e6 / 8.0;
        let mut probe = Probe::again(rate);
        let bytes = probe.packets() * 1500;
        assert_eq!(bytes, 25 * 1500);
        let time = Duration::from_secs_f64(bytes as f64 / rate);
        let again = probe.note(&mut [(bytes, time)]);
        assert!(again.is_some_and(|again| (again / rate - 1.0).abs() < 0.01));
        // Nobody wants to know how much faster it is than allowed.
        let mut probe = Probe::again(100.0 * rate).up_to(rate);
        assert_eq!(probe.packets(), FIRST);
        let quick = &mut [(FIRST * 1500, Duration::from_millis(1))];
        assert!(probe.note(quick).is_some_and(|found| found > rate));
        // It is a lot faster now.
        let mut probe = Probe::again(rate);
        let quick = &mut [(bytes, Duration::from_millis(5))];
        assert_eq!(probe.note(quick), None);
        assert!(probe.packets() > 50);
    }

    #[test]
    fn somebody_with_a_slow_line_does_not_matter() {
        // One after the other gets their part, and the second one needs a lot longer for it.
        let times = [10, 90, 30, 40].map(Duration::from_millis);
        let mut parts = times.map(|time| (25_000, time));
        let rate = Probe::default()
            .note(&mut parts)
            .expect("that was long enough");
        assert!((rate / 2.5e6 - 1.0).abs() < 0.01, "{rate}");
        // Most of them are slow, and what is left is too quick to be measured yet.
        let times = [1, 2, 90, 80, 95].map(Duration::from_millis);
        let mut parts = times.map(|time| (5000, time));
        let mut probe = Probe::default();
        assert_eq!(probe.note(&mut parts), None);
        assert_eq!(probe.packets(), 4 * FIRST);
    }
}
