//! How the parts of the network belong together.
//!
//! The frequencies of a moment are looked at twice: all of them roughly, as they matter for
//! the ear, and the lowest ones exactly. What both ways have found out comes together, and
//! then there are two results. The first one says for every frequency how much of it belongs
//! to a voice. The second one is a filter that puts the lowest ones together again out of
//! five moments, because that is where a voice has most of its strength.

use std::array;

use realfft::num_complex::Complex32;

use crate::kernel::{Inputs, Kernel, Row, WIDTH, flat, flat_mut, relu, sigmoid, tanh};
use crate::layers::{Down, Dual, Groups, Gru, Linear, Path, Up};
use crate::weights::Reader;
use crate::{BINS, BLOCK, Spectrum, WINDOW};

/// The lowest frequencies, which are looked at exactly: everything up to 4.8 kHz.
const LOW: usize = 96;
/// What is left of them in the middle of the network, and of all frequencies.
const LOW_CORE: usize = 48;
const ALL_CORE: usize = 40;
/// Moments that the filter puts together.
const TAPS: usize = 5;
/// Moments between a spectrum and the first and the second thing that is done to it.
const AHEAD: usize = 2;
/// Numbers that stand for everything that is known about a moment.
const CORE: usize = 256;
const WIDE_CORE: usize = 512;
/// How much of an average is new with every moment.
const NEW: f32 = 0.02;

/// The memory of a large part.
type Memory = [Row; CORE / WIDTH];

struct Weights {
    /// What the averages of all frequencies are divided by.
    scale: Box<[f32]>,
    /// What they are in the beginning, and those of the lowest frequencies.
    all_average: Box<[f32]>,
    low_average: Box<[f32]>,

    all_first: Box<[Row]>,
    all_bias: Row,
    all_down: [Down; 3],
    all_dual: [Dual; 2],

    low_first: Box<[Row]>,
    low_point: Linear,
    low_down: Down,
    low_dual: [Dual; 2],

    low_core: Groups,
    all_core: Groups,
    core: Groups,
    core_gru: Gru<4>,
    core_out: Groups,

    gain_in: Groups,
    gain_grus: [Gru<4>; 2],
    gain_out: Groups,
    gain_wide: Groups,
    gain_up: [Up; 3],
    gain_path: Path,
    gain_last: [Row; 3],
    gain_bias: f32,

    filter_in: Groups,
    filter_grus: [Gru<4>; 2],
    filter_skip: Groups,
    /// By output, value and moment. Every output only knows one half of the values.
    filter_first: Box<[[f32; TAPS]]>,
    filter_point: Box<[[f32; 2 * TAPS]]>,
    filter_bias: [f32; 2 * TAPS],
    filter_out: Groups,
}

/// Everything that is remembered from one moment to the next.
struct State {
    /// How loud every frequency usually is, in decibels, and the lowest ones as they are.
    all_average: Box<[f32]>,
    low_average: Box<[f32]>,
    /// The last three moments, the newest one last.
    all_input: [[f32; BLOCK]; 3],
    low_input: [[[f32; 2]; LOW]; 3],
    all_dual: [Box<[Row]>; 2],
    low_dual: [Box<[Row]>; 2],
    core: Memory,
    gain: [Memory; 2],
    filter: [Memory; 2],
    /// What the filter looks at: 64 values for every moment, frequencies next to each other.
    /// The newest moment takes the place of the oldest one, which is this one.
    low: Box<[[f32; LOW]]>,
    oldest: usize,
    spectra: [Spectrum; AHEAD + 1],
    taps: [[[[f32; LOW]; 2]; TAPS]; AHEAD + 1],
    masked: Box<[Spectrum]>,
}

/// Room for what is only needed for a moment.
struct Room {
    all: [Box<[Row]>; 2],
    third: [Box<[Row]>; 2],
    sixth: [Box<[Row]>; 2],
    core: [Row; ALL_CORE],
    low: Box<[Row]>,
    low_core: [Row; LOW_CORE],
    both: Box<[[Row; 2]]>,
}

/// A network that removes noise.
pub(crate) struct Network {
    weights: Weights,
    state: State,
    room: Room,
    /// How a processor is told to do all this.
    how: fn(&mut Self, &mut Spectrum),
}

impl Weights {
    fn read(reader: &mut Reader) -> Self {
        let grus = |reader: &mut Reader| [Gru::read(reader), Gru::read(reader)];
        let duals = |reader: &mut Reader| [Dual::read(reader), Dual::read(reader)];
        Self {
            scale: reader.numbers(BINS),
            all_average: reader.numbers(BINS),
            low_average: reader.numbers(LOW),
            all_first: reader.rows(9),
            all_bias: reader.row(),
            all_down: array::from_fn(|_| Down::read(reader)),
            all_dual: duals(reader),
            low_first: reader.rows(9),
            low_point: Linear::read(reader, WIDTH),
            low_down: Down::read(reader),
            low_dual: duals(reader),
            low_core: Groups::read(reader, 32, 96, 16),
            all_core: Groups::read(reader, 32, 80, 16),
            core: Groups::read(reader, 16, 64, 16),
            core_gru: Gru::read(reader),
            core_out: Groups::read(reader, 16, 16, 32),
            gain_in: Groups::read(reader, 16, 32, 16),
            gain_grus: grus(reader),
            gain_out: Groups::read(reader, 16, 16, 32),
            gain_wide: Groups::read(reader, 32, 16, 80),
            gain_up: [2, 2, 3].map(|times| Up::read(reader, times)),
            gain_path: Path::read(reader),
            gain_last: array::from_fn(|_| reader.row()),
            gain_bias: reader.array::<1>()[0],
            filter_in: Groups::read(reader, 8, 64, 32),
            filter_grus: grus(reader),
            filter_skip: Groups::read(reader, 16, 32, 16),
            filter_first: reader.arrays(2 * TAPS * WIDTH / 2),
            filter_point: reader.arrays(2 * TAPS),
            filter_bias: reader.array(),
            filter_out: Groups::read(reader, 16, 16, 60),
        }
    }
}

/// Two times this many rows.
fn rows(count: usize) -> [Box<[Row]>; 2] {
    array::from_fn(|_| vec![Row::ZERO; count].into())
}

/// Moves everything one moment into the past and puts the newest one at the end.
fn shift<T: Copy>(moments: &mut [T], newest: T) {
    moments.copy_within(1.., 0);
    if let Some(last) = moments.last_mut() {
        *last = newest;
    }
}

impl State {
    /// What is known in the beginning.
    fn new(weights: &Weights) -> Self {
        const NONE: Row = Row::ZERO;
        const MEMORY: Memory = [NONE; CORE / WIDTH];
        const SILENCE: Spectrum = [Complex32::ZERO; BINS];
        Self {
            all_average: weights.all_average.clone(),
            low_average: weights.low_average.clone(),
            all_input: [[0.0; BLOCK]; 3],
            low_input: [[[0.0; 2]; LOW]; 3],
            all_dual: rows(ALL_CORE),
            low_dual: rows(LOW_CORE),
            core: MEMORY,
            gain: [MEMORY; 2],
            filter: [MEMORY; 2],
            low: vec![[0.0; LOW]; WIDTH * TAPS].into(),
            oldest: 0,
            spectra: [SILENCE; AHEAD + 1],
            taps: [[[[0.0; LOW]; 2]; TAPS]; AHEAD + 1],
            masked: vec![SILENCE; TAPS].into(),
        }
    }
}

impl Network {
    pub(crate) fn new() -> Box<Self> {
        const NONE: Row = Row::ZERO;
        let mut reader = Reader::new();
        let weights = Weights::read(&mut reader);
        debug_assert!(reader.is_empty());
        Box::new(Self {
            state: State::new(&weights),
            weights,
            room: Room {
                all: rows(BLOCK),
                third: rows(BLOCK / 3),
                sixth: rows(BLOCK / 6),
                core: [NONE; ALL_CORE],
                low: vec![NONE; LOW].into(),
                low_core: [NONE; LOW_CORE],
                both: vec![[NONE; 2]; LOW_CORE].into(),
            },
            how: how(),
        })
    }

    /// One that does not use anything that only newer processors have.
    #[cfg(all(test, target_arch = "x86_64"))]
    pub(crate) fn narrow() -> Box<Self> {
        let mut network = Self::new();
        network.how = Self::work::<crate::kernel::Narrow>;
        network
    }

    /// Forgets everything that was heard.
    pub(crate) fn restart(&mut self) {
        self.state = State::new(&self.weights);
    }

    /// Replaces the spectrum of a moment by what is left of one that was four moments
    /// earlier.
    pub(crate) fn run(&mut self, spectrum: &mut Spectrum) {
        (self.how)(self, spectrum);
    }

    #[inline(always)]
    fn work<K: Kernel>(&mut self, spectrum: &mut Spectrum) {
        for value in &mut *spectrum {
            *value *= 1.0 / WINDOW as f32;
        }
        self.look::<K>(spectrum);
        self.shrink_all::<K>();
        self.shrink_low::<K>();
        let core = self.think::<K>();
        let gains = self.gains::<K>(&core);
        self.taps::<K>(&core);
        self.apply::<K>(spectrum, &gains);
    }

    /// Turns a spectrum into what the network looks at.
    #[inline(always)]
    fn look<K: Kernel>(&mut self, spectrum: &Spectrum) {
        let state = &mut self.state;
        shift(&mut state.spectra, *spectrum);

        let mut loudness = [0.0; BINS];
        for (loudness, value) in loudness.iter_mut().zip(spectrum) {
            *loudness = value.re * value.re + value.im * value.im;
        }
        for loudness in &mut loudness {
            *loudness = loudness.sqrt() + 1e-10;
        }
        for loudness in &mut loudness {
            *loudness = 10.0 * loudness.log10();
        }
        let averages = state.all_average.iter_mut().zip(&self.weights.scale);
        for (loudness, (average, scale)) in loudness.iter_mut().zip(averages) {
            *average = K::fuse(*loudness, NEW, *average * (1.0 - NEW));
            *loudness = (*loudness - *average) / scale;
        }
        // The highest frequency does not count.
        shift(&mut state.all_input, array::from_fn(|bin| loudness[bin]));

        let mut low = [[0.0; 2]; LOW];
        for ((low, value), average) in low.iter_mut().zip(spectrum).zip(&mut state.low_average) {
            let strength = (value.re * value.re + value.im * value.im).sqrt();
            *average = K::fuse(strength, NEW, *average * (1.0 - NEW));
            let factor = 1.0 / (*average + 1e-12).sqrt();
            *low = [value.re * factor, value.im * factor];
        }
        shift(&mut state.low_input, low);
    }

    /// Looks at all frequencies, more and more roughly.
    #[inline(always)]
    fn shrink_all<K: Kernel>(&mut self) {
        let Self {
            weights,
            state,
            room,
            ..
        } = self;
        let first = &mut room.all[0];
        for (bin, sums) in first.iter_mut().enumerate() {
            *sums = weights.all_bias;
            for (moment, weights) in state
                .all_input
                .iter()
                .zip(weights.all_first.as_chunks::<3>().0)
            {
                let near = |place: Option<usize>| {
                    let value = place.and_then(|place| moment.get(place));
                    value.copied().unwrap_or_default()
                };
                let inputs = [near(bin.checked_sub(1)), moment[bin], near(Some(bin + 1))];
                for (weights, input) in weights.iter().zip(inputs) {
                    sums.spread::<K>(weights, input);
                }
            }
            relu(&mut sums.0);
        }
        let [second, third, fourth] = &weights.all_down;
        second.run::<K>(first, &mut room.third[0]);
        third.run::<K>(&room.third[0], &mut room.sixth[0]);
        fourth.run::<K>(&room.sixth[0], &mut room.core);
    }

    /// Looks at the lowest frequencies exactly.
    #[inline(always)]
    fn shrink_low<K: Kernel>(&mut self) {
        let Self {
            weights,
            state,
            room,
            ..
        } = self;
        for (bin, sums) in room.low.iter_mut().enumerate() {
            *sums = Row::ZERO;
            for (moment, weights) in state
                .low_input
                .iter()
                .zip(weights.low_first.as_chunks::<3>().0)
            {
                for (offset, weights) in weights.iter().enumerate() {
                    let place = (bin + offset).checked_sub(1);
                    let Some([re, im]) = place.and_then(|place| moment.get(place)) else {
                        continue;
                    };
                    // One half of the values knows one part of the number each.
                    let (left, right) = sums.split_at_mut(WIDTH / 2);
                    let (a, b) = weights.split_at(WIDTH / 2);
                    for (sum, weight) in left.iter_mut().zip(a) {
                        *sum = K::fuse(*weight, *re, *sum);
                    }
                    for (sum, weight) in right.iter_mut().zip(b) {
                        *sum = K::fuse(*weight, *im, *sum);
                    }
                }
            }
        }
        weights.low_point.rectify::<K>(&mut room.low);
        // The filter wants to see the frequencies next to each other.
        let newest = &mut state.low[state.oldest * WIDTH..][..WIDTH];
        state.oldest = (state.oldest + 1) % TAPS;
        for (value, bins) in newest.iter_mut().enumerate() {
            for (bin, row) in bins.iter_mut().zip(&room.low) {
                *bin = row[value];
            }
        }
        weights.low_down.run::<K>(&room.low, &mut room.low_core);
    }

    /// Puts together what both ways have found out.
    #[inline(always)]
    fn think<K: Kernel>(&mut self) -> [f32; WIDE_CORE] {
        let Self {
            weights,
            state,
            room,
            ..
        } = self;
        let (mut all, low) = (room.core, &mut room.low_core);
        for (dual, memory) in weights.all_dual.iter().zip(&mut state.all_dual) {
            dual.run::<K>(&mut all, memory, &mut room.both[..ALL_CORE]);
        }
        for (dual, memory) in weights.low_dual.iter().zip(&mut state.low_dual) {
            dual.run::<K>(low, memory, &mut room.both);
        }
        let mut both = [0.0; 2 * WIDE_CORE];
        let (first, second) = both.split_at_mut(WIDE_CORE);
        weights.all_core.rectify::<K>(flat(&all), first);
        weights.low_core.rectify::<K>(flat(low), second);
        let mut core = [Row::ZERO; CORE / WIDTH];
        weights.core.rectify::<K>(&both, flat_mut(&mut core));
        let mut inputs = [Inputs::EMPTY; 2];
        weights
            .core_gru
            .step::<K>(&core, &mut state.core, &mut inputs);
        let mut wide = [0.0; WIDE_CORE];
        let out = &weights.core_out;
        out.rectify::<K>(flat(&state.core), &mut wide);
        wide
    }

    /// How much of every frequency belongs to a voice.
    #[inline(always)]
    fn gains<K: Kernel>(&mut self, core: &[f32; WIDE_CORE]) -> [f32; BINS] {
        let Self {
            weights,
            state,
            room,
            ..
        } = self;
        let mut inner = [Row::ZERO; CORE / WIDTH];
        weights.gain_in.rectify::<K>(core, flat_mut(&mut inner));
        let mut inputs = [Inputs::EMPTY; 2];
        for (gru, memory) in weights.gain_grus.iter().zip(&mut state.gain) {
            gru.step::<K>(&inner, memory, &mut inputs);
            inner = *memory;
        }
        let mut wide = [0.0; WIDE_CORE];
        weights.gain_out.rectify::<K>(flat(&inner), &mut wide);
        let mut bins = [Row::ZERO; ALL_CORE];
        weights.gain_wide.rectify::<K>(&wide, flat_mut(&mut bins));

        let [first, second, third] = &weights.gain_up;
        let [sixth, more] = &mut room.sixth;
        first.run::<K>(&mut bins, &room.core, more);
        let [thirds, most] = &mut room.third;
        second.run::<K>(more, sixth, most);
        let [all, last] = &mut room.all;
        third.run::<K>(most, thirds, last);
        weights.gain_path.run::<K>(last, all);

        let mut gains = [0.0; BINS];
        for (bin, gain) in gains[..BLOCK].iter_mut().enumerate() {
            let mut sum = weights.gain_bias;
            for (offset, weights) in weights.gain_last.iter().enumerate() {
                let place = (bin + offset).checked_sub(1);
                if let Some(row) = place.and_then(|place| last.get(place)) {
                    sum += product::<K>(weights, row);
                }
            }
            *gain = sum;
        }
        for gain in &mut gains[..BLOCK] {
            *gain = sigmoid::<K>(*gain);
        }
        // There is nothing above the highest frequency.
        gains[BLOCK] = gains[BLOCK - 2];
        gains
    }

    /// The filter for the lowest frequencies.
    #[inline(always)]
    fn taps<K: Kernel>(&mut self, core: &[f32; WIDE_CORE]) {
        let Self { weights, state, .. } = self;
        let mut inner = [Row::ZERO; CORE / WIDTH];
        let input = &weights.filter_in;
        input.rectify::<K>(core, flat_mut(&mut inner));
        let mut inputs = [Inputs::EMPTY; 2];
        for (gru, memory) in weights.filter_grus.iter().zip(&mut state.filter) {
            gru.step::<K>(&inner, memory, &mut inputs);
            inner = *memory;
        }
        let mut skip = [0.0; CORE];
        weights.filter_skip.run::<K>(core, &mut skip);
        for (value, skip) in flat_mut(&mut inner).iter_mut().zip(&skip) {
            *value += skip;
        }
        let mut taps = [0.0; LOW * 2 * TAPS];
        weights.filter_out.run::<K>(flat(&inner), &mut taps);

        // The same once more, straight from what was seen.
        let moments: [_; TAPS] =
            array::from_fn(|age| &state.low[(state.oldest + age) % TAPS * WIDTH..][..WIDTH]);
        let mut seen = [[0.0; LOW]; 2 * TAPS];
        for (output, sums) in seen.iter_mut().enumerate() {
            let half = output / TAPS * WIDTH / 2;
            for value in 0..WIDTH / 2 {
                let weights = &weights.filter_first[output * WIDTH / 2 + value];
                for (moment, weight) in moments.iter().zip(weights) {
                    for (sum, bin) in sums.iter_mut().zip(&moment[half + value]) {
                        *sum = K::fuse(*weight, *bin, *sum);
                    }
                }
            }
        }
        let mut newest = [[[0.0; LOW]; 2]; TAPS];
        let outputs = newest.as_flattened_mut().iter_mut().enumerate();
        for (output, sums) in outputs {
            *sums = [weights.filter_bias[output]; LOW];
            for (weight, bins) in weights.filter_point[output].iter().zip(&seen) {
                for (sum, bin) in sums.iter_mut().zip(bins) {
                    *sum = K::fuse(*weight, *bin, *sum);
                }
            }
            relu(sums);
            for (bin, sum) in sums.iter_mut().enumerate() {
                *sum += tanh::<K>(taps[bin * 2 * TAPS + output]);
            }
        }
        shift(&mut state.taps, newest);
    }

    /// Does what was decided.
    #[inline(always)]
    fn apply<K: Kernel>(&mut self, spectrum: &mut Spectrum, gains: &[f32; BINS]) {
        let state = &mut self.state;
        let mut masked = state.spectra[0];
        for (value, gain) in masked.iter_mut().zip(gains) {
            *value *= *gain;
        }
        shift(&mut state.masked, masked);
        *spectrum = state.masked[AHEAD];
        let (mut re, mut im) = ([0.0; LOW], [0.0; LOW]);
        for ([a, b], masked) in state.taps[0].iter().zip(&state.masked) {
            for (bin, value) in masked[..LOW].iter().enumerate() {
                re[bin] += value.re * a[bin] - value.im * b[bin];
                im[bin] += value.re * b[bin] + value.im * a[bin];
            }
        }
        for (value, (re, im)) in spectrum.iter_mut().zip(re.into_iter().zip(im)) {
            *value = Complex32::new(re, im);
        }
        for value in spectrum {
            *value *= WINDOW as f32;
        }
    }
}

/// The sum of all products of two rows.
#[inline(always)]
fn product<K: Kernel>(a: &Row, b: &Row) -> f32 {
    let mut parts = [0.0; 16];
    for (a, b) in a.as_chunks::<16>().0.iter().zip(b.as_chunks::<16>().0) {
        for (part, (a, b)) in parts.iter_mut().zip(a.iter().zip(b)) {
            *part = K::fuse(*a, *b, *part);
        }
    }
    parts.iter().sum()
}

/// Finds out what the processor can do.
fn how() -> fn(&mut Network, &mut Spectrum) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
        #[target_feature(enable = "avx2,fma")]
        fn wide(network: &mut Network, spectrum: &mut Spectrum) {
            network.work::<crate::kernel::Wide>(spectrum);
        }
        // SAFETY: the processor has just said that it can do that.
        return |network, spectrum| unsafe { wide(network, spectrum) };
    }
    #[cfg(target_arch = "x86_64")]
    return Network::work::<crate::kernel::Narrow>;
    #[cfg(target_arch = "aarch64")]
    return Network::work::<crate::kernel::Neon>;
}
