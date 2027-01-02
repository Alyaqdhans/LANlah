//! Films that are damaged, by accident or on purpose.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{PATIENCE, busy, sample, samples, wish};
use crate::errand::Errand;
use crate::script::{News, Order};
use crate::{Booth, Source, Trouble, Way, cut};

/// How often every film is damaged. Whoever has more time sets `LANLAH_ROUNDS`.
const ROUNDS: u64 = 3;
/// No film may keep anybody busy for longer.
const MOST: Duration = Duration::from_secs(8);

/// A film in memory.
struct Memory(Vec<u8>);

impl Source for Memory {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read(
        &self,
        offset: u64,
        into: &mut [u8],
        _is_wanted: &dyn Fn() -> bool,
    ) -> io::Result<usize> {
        let rest = self.0.get(offset as usize..).unwrap_or_default();
        let count = rest.len().min(into.len());
        into[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

/// Numbers that look like chance, and are the same every time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }

    /// Damages something in one of the ways in which that happens.
    fn damage(&mut self, film: &mut Vec<u8>) {
        match self.below(4) {
            // Bits that have tipped over everywhere.
            0 => {
                for _ in 0..film.len() / 500 {
                    let place = self.below(film.len());
                    film[place] ^= 1 << self.below(8);
                }
            }
            // The head, where everything says how long it is.
            1 => {
                for _ in 0..12 {
                    let place = self.below(film.len().min(4000));
                    film[place] = self.below(256) as u8;
                }
            }
            // A piece of it never came.
            2 => {
                let (begin, length) = (self.below(film.len()), self.below(20_000));
                let end = film.len().min(begin + length);
                film[begin..end].fill(0);
            }
            // It stops in the middle.
            _ => film.truncate(self.below(film.len())),
        }
    }
}

/// Does everything with a film that can be done with it. Nobody has to like what comes of it, but it
/// has to come to an end.
fn watch(source: &Arc<dyn Source>) -> Result<(), Trouble> {
    let mut errand = Errand::begin(source, &Booth::Here, wish())?;
    errand.until = Some(Instant::now() + PATIENCE);
    errand.open()?;
    let mut missing = errand.playing.clone();
    for (turn, time, way) in [
        (1, 0, Way::Exact),
        (2, 2_000_000, Way::Key),
        (3, 1_500_000, Way::Exact),
    ] {
        errand.order(&Order::Go { turn, time, way }, &[])?;
    }
    let room = Order::Room {
        pictures: 100_000,
        samples: u32::MAX,
    };
    errand.order(&room, &[])?;
    while !missing.is_empty() {
        match errand.next()?.expect("there was enough time") {
            (News::Over { turn: 3, kind }, _) => missing.retain(|other| *other != kind),
            (News::Failed(trouble), _) => return Err(trouble),
            _ => {}
        }
    }
    errand.order(
        &Order::Stroll {
            times: vec![0, 1_000_000, 3_000_000],
        },
        &[],
    )?;
    while !matches!(
        errand.next()?.expect("there was enough time"),
        (News::Done, _)
    ) {}
    cut(source, &Booth::Here, (500_000, 2_500_000), |_, _| Ok(())).map(drop)
}

#[test]
fn a_damaged_film_harms_nobody() {
    let _guard = busy();
    let rounds = std::env::var("LANLAH_ROUNDS").ok();
    let rounds = rounds
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(ROUNDS);
    let mut fine = 0;
    for name in samples() {
        let whole = std::fs::read(sample(&name)).unwrap();
        for round in 0..rounds {
            println!("{name} {round}");
            let mut film = whole.clone();
            let mut chance = Chance(0x9e37_79b9_7f4a_7c15 ^ (round + 1).wrapping_mul(0x2545_f491));
            chance.below(7);
            chance.damage(&mut film);
            let source: Arc<dyn Source> = Arc::new(Memory(film));
            let begin = Instant::now();
            fine += u64::from(watch(&source).is_ok());
            assert!(begin.elapsed() < MOST, "{name}: {:?}", begin.elapsed());
        }
    }
    println!("{fine} of them could still be watched");
    assert!(fine > 0);
}

#[test]
fn what_is_no_film_is_told_apart() {
    let _guard = busy();
    let mut noise = vec![0; 100_000];
    let mut chance = Chance(7);
    noise.fill_with(|| chance.below(256) as u8);
    let text = "This is only a letter to somebody, and no film at all. ".repeat(500);
    for bytes in [
        noise,
        text.into_bytes(),
        vec![0; 50_000],
        Vec::new(),
        vec![0x1a, 0x45, 0xdf, 0xa3],
    ] {
        let length = bytes.len();
        let source: Arc<dyn Source> = Arc::new(Memory(bytes));
        let trouble = watch(&source).expect_err("there is nothing to see");
        assert!(
            matches!(trouble, Trouble::Unknown | Trouble::Damaged),
            "{length}: {trouble}"
        );
    }
}
