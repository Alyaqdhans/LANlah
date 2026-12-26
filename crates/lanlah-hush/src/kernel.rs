//! The arithmetic behind everything.
//!
//! Nearly all of the time is spent on one thing: every input of a layer is multiplied with 64
//! weights, one for every output, and then the products of every output are added up. The
//! weights have only 8 bits each. That is precise enough, and it is what makes this fast,
//! because all of them are needed a hundred times a second and most of the time would be spent
//! waiting for them otherwise.

use std::ops::{Deref, DerefMut};

/// Outputs that are worked on at once.
pub(crate) const WIDTH: usize = 64;
/// The most inputs that anything has.
const INPUTS: usize = 256;

/// A number for every output. It begins where a processor begins to read, so that nothing has
/// to be read twice.
#[derive(Clone, Copy)]
#[repr(C, align(64))]
pub(crate) struct Row(pub(crate) [f32; WIDTH]);

const _: () = assert!(size_of::<Row>() == size_of::<[f32; WIDTH]>());

impl Row {
    pub(crate) const ZERO: Self = Self([0.0; WIDTH]);

    #[inline(always)]
    pub(crate) fn add(&mut self, other: &Self) {
        for (value, other) in self.0.iter_mut().zip(&other.0) {
            *value += other;
        }
    }

    /// Adds another row, of which every number has a weight.
    #[inline(always)]
    pub(crate) fn weigh<K: Kernel>(&mut self, weights: &Self, other: &Self) {
        let others = weights.0.iter().zip(&other.0);
        for (value, (weight, other)) in self.0.iter_mut().zip(others) {
            *value = K::fuse(*weight, *other, *value);
        }
    }

    /// Adds a number as often as the weights say.
    #[inline(always)]
    pub(crate) fn spread<K: Kernel>(&mut self, weights: &Self, number: f32) {
        for (value, weight) in self.0.iter_mut().zip(&weights.0) {
            *value = K::fuse(*weight, number, *value);
        }
    }
}

impl Deref for Row {
    type Target = [f32; WIDTH];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Row {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// All numbers of several rows.
pub(crate) const fn flat(rows: &[Row]) -> &[f32] {
    // SAFETY: a row consists of its numbers and nothing else.
    unsafe { std::slice::from_raw_parts(rows.as_ptr().cast(), rows.len() * WIDTH) }
}

pub(crate) const fn flat_mut(rows: &mut [Row]) -> &mut [f32] {
    // SAFETY: as above, and nobody else has these rows.
    unsafe { std::slice::from_raw_parts_mut(rows.as_mut_ptr().cast(), rows.len() * WIDTH) }
}

/// How a processor does arithmetic.
///
/// Everything that uses this is inlined into functions that are compiled for that processor,
/// so ordinary loops become fast as well.
pub(crate) trait Kernel {
    /// Returns `a * b + c`.
    fn fuse(a: f32, b: f32, c: f32) -> f32;

    /// Prepares the inputs of a layer. There may not be more than [`INPUTS`] of them, and
    /// their number has to be a multiple of 16.
    fn prepare(inputs: &[f32], room: &mut Inputs);

    /// Adds the products of all inputs with their weights to the sums.
    fn add(table: &Table, inputs: &Inputs, sums: &mut Row);
}

pub(crate) use own::{Inputs, Table};

/// Processors by Intel and AMD. They multiply numbers of 16 bits in pairs and add up both
/// products at once.
#[cfg(target_arch = "x86_64")]
mod own {
    use super::{INPUTS, Kernel, Row, WIDTH};

    /// Weights that lead from every input to 64 outputs.
    pub(crate) struct Table {
        pairs: Box<[Pair]>,
        /// What one step of a weight means, for every output.
        steps: Row,
    }

    /// The weights of two inputs, in turns.
    #[derive(Clone, Copy)]
    #[repr(C, align(64))]
    struct Pair([[i8; 2]; WIDTH]);

    impl Table {
        /// `steps` are those of all outputs for the first input, then for the second one, and
        /// so on.
        pub(crate) fn new(largest: &Row, steps: &[[i8; WIDTH]]) -> Self {
            let pairs = steps.as_chunks::<2>().0.iter();
            let pairs = pairs.map(|[a, b]| Pair(std::array::from_fn(|place| [a[place], b[place]])));
            Self {
                pairs: pairs.collect(),
                steps: Row(largest.map(|largest| largest / 127.0)),
            }
        }
    }

    /// Inputs in steps, the largest one with as many as possible.
    pub(crate) struct Inputs {
        pairs: Aligned,
        /// What one step means.
        step: f32,
    }

    impl Inputs {
        pub(crate) const EMPTY: Self = Self {
            pairs: Aligned([[0; 2]; INPUTS / 2]),
            step: 0.0,
        };
    }

    #[repr(C, align(32))]
    struct Aligned([[i16; 2]; INPUTS / 2]);

    /// The largest number of steps. All sums of this many products fit into 32 bits.
    const MOST: f32 = 32_767.0;
    const _: () = assert!(INPUTS as u64 * 32_767 * 127 < i32::MAX as u64);

    /// Processors that are older than that, and some cheap ones.
    pub(crate) struct Narrow;

    impl Kernel for Narrow {
        #[inline(always)]
        fn fuse(a: f32, b: f32, c: f32) -> f32 {
            a * b + c
        }

        #[inline(always)]
        fn prepare(inputs: &[f32], room: &mut Inputs) {
            // SAFETY: every processor with 64 bits has what it takes.
            unsafe { prepare_narrow(inputs, room) }
        }

        #[inline(always)]
        fn add(table: &Table, inputs: &Inputs, sums: &mut Row) {
            // SAFETY: as above.
            unsafe { add_narrow(table, inputs, sums) }
        }
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    fn prepare_narrow(inputs: &[f32], room: &mut Inputs) {
        use std::arch::x86_64::{
            _mm_cvtps_epi32, _mm_loadu_ps, _mm_mul_ps, _mm_packs_epi32, _mm_set1_ps,
            _mm_store_si128,
        };
        const LANES: usize = 8;
        let (inputs, _) = inputs.as_chunks::<LANES>();
        let largest = largest(inputs);
        let factor = _mm_set1_ps(MOST / largest);
        room.step = largest / MOST;
        let (pairs, _) = room.pairs.0.as_chunks_mut::<{ LANES / 2 }>();
        for (pairs, inputs) in pairs.iter_mut().zip(inputs) {
            let half = |first: usize| {
                // SAFETY: there are eight numbers, and four of them are read.
                let numbers = unsafe { _mm_loadu_ps(inputs[first..].as_ptr()) };
                _mm_cvtps_epi32(_mm_mul_ps(numbers, factor))
            };
            let both = _mm_packs_epi32(half(0), half(LANES / 2));
            // SAFETY: there is room for exactly this, in the right place.
            unsafe { _mm_store_si128(pairs.as_mut_ptr().cast(), both) };
        }
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    fn add_narrow(table: &Table, inputs: &Inputs, sums: &mut Row) {
        use std::arch::x86_64::{
            _mm_add_epi32, _mm_add_ps, _mm_cvtepi32_ps, _mm_load_ps, _mm_load_si128,
            _mm_madd_epi16, _mm_mul_ps, _mm_set1_epi32, _mm_set1_ps, _mm_setzero_si128,
            _mm_srai_epi16, _mm_store_ps, _mm_unpackhi_epi8, _mm_unpacklo_epi8,
        };
        const LANES: usize = 4;
        // No more than this fits into the registers.
        const PART: usize = 32;
        let step = _mm_set1_ps(inputs.step);
        let (rows, _) = sums.as_chunks_mut::<PART>();
        let (steps, _) = table.steps.as_chunks::<PART>();
        for (part, (row, steps)) in rows.iter_mut().zip(steps).enumerate() {
            let mut all = [_mm_setzero_si128(); PART / LANES];
            for (pair, [x, y]) in table.pairs.iter().zip(&inputs.pairs.0) {
                let both = _mm_set1_epi32(i32::from(*y) << 16 | (i32::from(*x) & 0xffff));
                let (weights, _) = pair.0.as_chunks::<PART>();
                let (weights, _) = weights[part].as_chunks::<{ 2 * LANES }>();
                for (sums, weights) in all.as_chunks_mut::<2>().0.iter_mut().zip(weights) {
                    // SAFETY: these are sixteen bytes that begin in the right place.
                    let weights = unsafe { _mm_load_si128(weights.as_ptr().cast()) };
                    // Every byte goes to the upper half of a number, and then down again.
                    let zero = _mm_setzero_si128();
                    let low = _mm_srai_epi16::<8>(_mm_unpacklo_epi8(zero, weights));
                    let high = _mm_srai_epi16::<8>(_mm_unpackhi_epi8(zero, weights));
                    sums[0] = _mm_add_epi32(sums[0], _mm_madd_epi16(low, both));
                    sums[1] = _mm_add_epi32(sums[1], _mm_madd_epi16(high, both));
                }
            }
            let (row, _) = row.as_chunks_mut::<LANES>();
            let (steps, _) = steps.as_chunks::<LANES>();
            for (row, (all, steps)) in row.iter_mut().zip(all.into_iter().zip(steps)) {
                // SAFETY: all of these are four numbers that begin in the right place.
                unsafe {
                    let steps = _mm_mul_ps(_mm_load_ps(steps.as_ptr()), step);
                    let more = _mm_mul_ps(_mm_cvtepi32_ps(all), steps);
                    _mm_store_ps(
                        row.as_mut_ptr(),
                        _mm_add_ps(_mm_load_ps(row.as_ptr()), more),
                    );
                }
            }
        }
    }

    /// The largest of all numbers, without their signs. It is never quite zero.
    #[inline(always)]
    fn largest<const LANES: usize>(numbers: &[[f32; LANES]]) -> f32 {
        let mut most = [0.0_f32; LANES];
        for numbers in numbers {
            for (most, number) in most.iter_mut().zip(numbers) {
                *most = most.max(number.abs());
            }
        }
        most.iter().fold(1e-20, |a: f32, b| a.max(*b))
    }

    /// Most processors since 2013.
    pub(crate) struct Wide;

    impl Kernel for Wide {
        #[inline(always)]
        fn fuse(a: f32, b: f32, c: f32) -> f32 {
            a.mul_add(b, c)
        }

        #[inline(always)]
        fn prepare(inputs: &[f32], room: &mut Inputs) {
            // SAFETY: this is only used where the processor is known to have what it takes.
            unsafe { prepare_wide(inputs, room) }
        }

        #[inline(always)]
        fn add(table: &Table, inputs: &Inputs, sums: &mut Row) {
            // SAFETY: as above.
            unsafe { add_wide(table, inputs, sums) }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    #[inline]
    fn prepare_wide(inputs: &[f32], room: &mut Inputs) {
        use std::arch::x86_64::{
            _mm256_cvtps_epi32, _mm256_loadu_ps, _mm256_mul_ps, _mm256_packs_epi32,
            _mm256_permute4x64_epi64, _mm256_set1_ps, _mm256_store_si256,
        };
        const LANES: usize = 16;
        let (inputs, _) = inputs.as_chunks::<LANES>();
        let largest = largest(inputs);
        let factor = _mm256_set1_ps(MOST / largest);
        room.step = largest / MOST;
        let (pairs, _) = room.pairs.0.as_chunks_mut::<{ LANES / 2 }>();
        for (pairs, inputs) in pairs.iter_mut().zip(inputs) {
            let half = |first: usize| {
                // SAFETY: there are sixteen numbers, and eight of them are read.
                let numbers = unsafe { _mm256_loadu_ps(inputs[first..].as_ptr()) };
                _mm256_cvtps_epi32(_mm256_mul_ps(numbers, factor))
            };
            let both = _mm256_packs_epi32(half(0), half(LANES / 2));
            // Both halves of a register are packed on their own.
            let both = _mm256_permute4x64_epi64::<0b11_01_10_00>(both);
            // SAFETY: there is room for exactly this, in the right place.
            unsafe { _mm256_store_si256(pairs.as_mut_ptr().cast(), both) };
        }
    }

    #[target_feature(enable = "avx2,fma")]
    #[inline]
    fn add_wide(table: &Table, inputs: &Inputs, sums: &mut Row) {
        use std::arch::x86_64::{
            _mm_load_si128, _mm256_add_epi32, _mm256_cvtepi8_epi16, _mm256_cvtepi32_ps,
            _mm256_fmadd_ps, _mm256_load_ps, _mm256_madd_epi16, _mm256_mul_ps, _mm256_set1_epi32,
            _mm256_set1_ps, _mm256_setzero_si256, _mm256_store_ps,
        };
        const LANES: usize = 8;
        let mut all = [_mm256_setzero_si256(); WIDTH / LANES];
        for (pair, [x, y]) in table.pairs.iter().zip(&inputs.pairs.0) {
            let both = i32::from(*y) << 16 | (i32::from(*x) & 0xffff);
            let both = _mm256_set1_epi32(both);
            let (weights, _) = pair.0.as_chunks::<LANES>();
            for (sum, weights) in all.iter_mut().zip(weights) {
                // SAFETY: these are sixteen bytes that begin in the right place.
                let weights = unsafe { _mm_load_si128(weights.as_ptr().cast()) };
                let products = _mm256_madd_epi16(_mm256_cvtepi8_epi16(weights), both);
                *sum = _mm256_add_epi32(*sum, products);
            }
        }
        let step = _mm256_set1_ps(inputs.step);
        let (rows, _) = sums.as_chunks_mut::<LANES>();
        let (steps, _) = table.steps.as_chunks::<LANES>();
        for (row, (all, steps)) in rows.iter_mut().zip(all.into_iter().zip(steps)) {
            // SAFETY: all of these are eight numbers that begin in the right place.
            unsafe {
                let steps = _mm256_mul_ps(_mm256_load_ps(steps.as_ptr()), step);
                let before = _mm256_load_ps(row.as_ptr());
                let after = _mm256_fmadd_ps(_mm256_cvtepi32_ps(all), steps, before);
                _mm256_store_ps(row.as_mut_ptr(), after);
            }
        }
    }
}

/// Processors by Apple, Qualcomm and others. They are fastest with ordinary numbers, and they
/// have a lot of room for them.
#[cfg(target_arch = "aarch64")]
mod own {
    use super::{INPUTS, Kernel, Row, WIDTH};

    /// Weights that lead from every input to 64 outputs.
    pub(crate) struct Table(Box<[Row]>);

    impl Table {
        /// `steps` are those of all outputs for the first input, then for the second one, and
        /// so on.
        pub(crate) fn new(largest: &Row, steps: &[[i8; WIDTH]]) -> Self {
            let weight = |place: usize, step: i8| f32::from(step) * largest[place] / 127.0;
            let rows = steps
                .iter()
                .map(|steps| Row(std::array::from_fn(|place| weight(place, steps[place]))));
            Self(rows.collect())
        }
    }

    /// The inputs as they are.
    pub(crate) struct Inputs([f32; INPUTS]);

    impl Inputs {
        pub(crate) const EMPTY: Self = Self([0.0; INPUTS]);
    }

    pub(crate) struct Neon;

    impl Kernel for Neon {
        #[inline(always)]
        fn fuse(a: f32, b: f32, c: f32) -> f32 {
            a.mul_add(b, c)
        }

        #[inline(always)]
        fn prepare(inputs: &[f32], room: &mut Inputs) {
            room.0[..inputs.len()].copy_from_slice(inputs);
        }

        #[inline(always)]
        fn add(table: &Table, inputs: &Inputs, sums: &mut Row) {
            use std::arch::aarch64::{vfmaq_n_f32, vld1q_f32, vst1q_f32};

            const LANES: usize = 4;
            let (parts, _) = sums.as_chunks_mut::<LANES>();
            // SAFETY: all of these processors know this, and every part has as many numbers as
            // are read and written.
            unsafe {
                let mut all: [_; WIDTH / LANES] =
                    std::array::from_fn(|part| vld1q_f32(parts[part].as_ptr()));
                for (row, input) in table.0.iter().zip(&inputs.0) {
                    let (row, _) = row.as_chunks::<LANES>();
                    for (sum, weights) in all.iter_mut().zip(row) {
                        *sum = vfmaq_n_f32(*sum, vld1q_f32(weights.as_ptr()), *input);
                    }
                }
                for (part, sum) in parts.iter_mut().zip(all) {
                    vst1q_f32(part.as_mut_ptr(), sum);
                }
            }
        }
    }
}

#[cfg(target_arch = "aarch64")]
pub(crate) use own::Neon;
#[cfg(target_arch = "x86_64")]
pub(crate) use own::{Narrow, Wide};

/// The hyperbolic tangent, as a fraction of two polynomials. The error is about as large as
/// that of the numbers themselves.
#[inline(always)]
pub(crate) fn tanh<K: Kernel>(x: f32) -> f32 {
    const MOST: f32 = 7.905_311;
    const ABOVE: [f32; 7] = [
        -2.760_768_5e-16,
        2.000_188e-13,
        -8.604_672e-11,
        5.122_297e-8,
        1.485_722_4e-5,
        6.372_619e-4,
        4.893_524_6e-3,
    ];
    const BELOW: [f32; 4] = [1.198_258_4e-6, 1.185_347_1e-4, 2.268_434_6e-3, 4.893_525e-3];

    let x = x.clamp(-MOST, MOST);
    let square = x * x;
    let above = ABOVE
        .iter()
        .fold(0.0, |sum, factor| K::fuse(sum, square, *factor));
    let below = BELOW
        .iter()
        .fold(0.0, |sum, factor| K::fuse(sum, square, *factor));
    x * above / below
}

/// Everything between 0 and 1.
#[inline(always)]
pub(crate) fn sigmoid<K: Kernel>(x: f32) -> f32 {
    K::fuse(tanh::<K>(0.5 * x), 0.5, 0.5)
}

#[inline(always)]
pub(crate) fn relu(numbers: &mut [f32]) {
    for number in numbers {
        *number = number.max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "x86_64")]
    type Own = Narrow;
    #[cfg(target_arch = "aarch64")]
    type Own = Neon;

    #[test]
    fn curves_have_the_right_shape() {
        for step in -4000..=4000 {
            let x = step as f32 * 0.005;
            assert!((tanh::<Own>(x) - x.tanh()).abs() < 1e-6, "{x}");
            let right = 1.0 / (1.0 + (-x).exp());
            assert!((sigmoid::<Own>(x) - right).abs() < 1e-6, "{x}");
        }
    }

    /// Adds products in the simplest way and in that of a processor.
    fn compare<K: Kernel>() {
        let number = |seed: usize| (seed * 7919 % 1009) as f32 / 504.5 - 1.0;
        for count in [16, 64, 128, 256] {
            let steps: Vec<[i8; WIDTH]> = (0..count)
                .map(|row| std::array::from_fn(|place| (number(row * 64 + place) * 127.0) as i8))
                .collect();
            let largest = Row(std::array::from_fn(|place| 0.1 + place as f32 * 0.01));
            let table = Table::new(&largest, &steps);
            for loudness in [0.0, 1e-3, 1.0, 40.0] {
                let inputs: Vec<f32> = (0..count).map(|x| number(x * 31) * loudness).collect();
                let start = Row(std::array::from_fn(|place| number(place + 5)));
                let mut sums = start;
                let mut room = Inputs::EMPTY;
                K::prepare(&inputs, &mut room);
                K::add(&table, &room, &mut sums);
                for (place, sum) in sums.iter().enumerate() {
                    let products = steps.iter().zip(&inputs).map(|(steps, input)| {
                        f64::from(steps[place]) * f64::from(largest[place]) / 127.0
                            * f64::from(*input)
                    });
                    let expected = f64::from(start[place]) + products.sum::<f64>();
                    let error = (f64::from(*sum) - expected).abs();
                    assert!(
                        error < 1e-5 + 2e-3 * f64::from(loudness),
                        "{count}: {sum} {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_processor_adds_correctly() {
        compare::<Own>();
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            #[target_feature(enable = "avx2,fma")]
            fn wide() {
                compare::<Wide>();
            }
            // SAFETY: the processor has just said that it can do that.
            unsafe { wide() };
        }
    }
}
