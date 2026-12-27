//! How a show is being made, for whoever wants to know.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::codec::Base;
use crate::format::Format;
use crate::picture::Size;
use crate::studio::LAYERS;

/// How long the numbers look back.
pub(crate) const WINDOW: Duration = Duration::from_secs(1);

/// Who encodes or decodes pictures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Maker {
    /// The processor, with this library.
    Processor(&'static str),
    /// A graphics adapter with this name, or whatever stands for it.
    Adapter(Arc<str>),
}

/// How the pictures for some of those who watch are made at the moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Making {
    /// Which layer it is. The first one is the good one.
    pub layer: usize,
    /// Size of the pictures.
    pub size: Size,
    /// How they are encoded.
    pub format: Format,
    /// Who does that.
    pub maker: Maker,
    /// Pictures per second.
    pub rate: f32,
    /// Bits per second.
    pub bits: u32,
    /// How many there may be.
    pub most: u32,
    /// How long encoding a picture takes.
    pub encoding: Duration,
    /// How often the pictures had to begin anew.
    pub starts: u32,
    /// How often they went on from an older one instead, because somebody had missed something.
    pub repairs: u32,
}

/// Everything about a layer.
#[derive(Debug)]
struct Bench {
    size: Size,
    format: Format,
    maker: Maker,
    most: u32,
    starts: u32,
    repairs: u32,
    /// The pictures of the last moments: when they were done, how large they are and how long
    /// they have taken.
    done: VecDeque<(Instant, usize, Duration)>,
}

impl Bench {
    fn forget(&mut self, now: Instant) {
        let is_old =
            |(time, ..): &(Instant, usize, Duration)| now.saturating_duration_since(*time) > WINDOW;
        while self.done.front().is_some_and(is_old) {
            self.done.pop_front();
        }
    }
}

/// Knows at any time how a show is made. All copies know the same.
#[derive(Clone, Debug, Default)]
pub struct Makings(Arc<Mutex<[Option<Bench>; LAYERS]>>);

impl Makings {
    fn benches(&self) -> MutexGuard<'_, [Option<Bench>; LAYERS]> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How every layer is made that somebody watches.
    #[must_use]
    pub fn read(&self) -> Vec<Making> {
        let now = Instant::now();
        let mut benches = self.benches();
        let making = |(layer, bench): (usize, &mut Option<Bench>)| {
            let bench = bench.as_mut()?;
            bench.forget(now);
            let bytes: usize = bench.done.iter().map(|(_, bytes, _)| bytes).sum();
            let time: Duration = bench.done.iter().map(|(.., time)| *time).sum();
            Some(Making {
                layer,
                size: bench.size,
                format: bench.format,
                maker: bench.maker.clone(),
                rate: bench.done.len() as f32 / WINDOW.as_secs_f32(),
                bits: (bytes * 8) as u32,
                most: bench.most,
                encoding: time / bench.done.len().max(1) as u32,
                // The first one was no surprise.
                starts: bench.starts.saturating_sub(1),
                repairs: bench.repairs,
            })
        };
        benches.iter_mut().enumerate().filter_map(making).collect()
    }

    /// Nobody watches a layer any more.
    pub(crate) fn clear(&self, layer: usize) {
        if let Some(bench) = self.benches().get_mut(layer) {
            *bench = None;
        }
    }

    /// A picture is done that builds on another one, or on nothing.
    pub(crate) fn note(
        &self,
        layer: usize,
        size: Size,
        (format, base): (Format, Base),
        bytes: usize,
        time: Duration,
    ) {
        let now = Instant::now();
        let mut benches = self.benches();
        let Some(place) = benches.get_mut(layer) else {
            return;
        };
        let bench = place.get_or_insert_with(|| Bench {
            size,
            format,
            maker: Maker::Processor(""),
            most: 0,
            starts: 0,
            repairs: 0,
            done: VecDeque::new(),
        });
        (bench.size, bench.format) = (size, format);
        bench.starts += u32::from(base == Base::Nothing);
        bench.repairs += u32::from(matches!(base, Base::Kept(_)));
        bench.done.push_back((now, bytes, time));
        bench.forget(now);
    }

    /// Somebody makes the pictures of a layer, with that many bits per second at most.
    pub(crate) fn employ(&self, layer: usize, maker: Maker, most: u32) {
        if let Some(Some(bench)) = self.benches().get_mut(layer) {
            bench.maker = maker;
            bench.most = most;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_is_going_on() {
        let makings = Makings::default();
        assert_eq!(makings.read(), []);
        let size = Size::new(640, 360);
        let bases = [Base::Nothing, Base::Last, Base::Kept(7), Base::Nothing];
        for base in bases {
            makings.note(1, size, (Format::Av1, base), 1000, Duration::from_millis(3));
        }
        makings.employ(1, Maker::Processor("libaom"), 90_000);
        // Nobody works on the other layer.
        makings.employ(0, Maker::Processor("libaom"), 1);
        let now = makings.clone().read();
        assert_eq!(now.len(), 1);
        assert_eq!((now[0].layer, now[0].size, now[0].rate), (1, size, 4.0));
        assert_eq!((now[0].bits, now[0].most), (32_000, 90_000));
        assert_eq!(now[0].encoding, Duration::from_millis(3));
        assert_eq!((now[0].starts, now[0].repairs), (1, 1));
        assert_eq!(now[0].maker, Maker::Processor("libaom"));
        makings.clear(1);
        assert_eq!(makings.read(), []);
    }
}
