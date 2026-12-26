//! The parts that the network consists of.

use crate::kernel::{Inputs, Kernel, Row, Table, WIDTH, flat, relu, sigmoid, tanh};
use crate::weights::Reader;

/// Every output depends on every input.
pub(crate) struct Linear {
    weights: Table,
    bias: Row,
}

impl Linear {
    pub(crate) fn read(reader: &mut Reader, inputs: usize) -> Self {
        Self {
            weights: reader.table(inputs),
            bias: reader.row(),
        }
    }

    #[inline(always)]
    pub(crate) fn run<K: Kernel>(&self, input: &[f32], room: &mut Inputs) -> Row {
        let mut sums = self.bias;
        K::prepare(input, room);
        K::add(&self.weights, room, &mut sums);
        sums
    }

    /// The same for every frequency, without anything below zero.
    #[inline(always)]
    pub(crate) fn rectify<K: Kernel>(&self, bins: &mut [Row]) {
        let mut room = Inputs::EMPTY;
        for bin in bins {
            *bin = self.run::<K>(&bin.0, &mut room);
            relu(&mut bin.0);
        }
    }
}

/// Every output depends on the inputs of its own group. There are fewer of them than fit into
/// a [`Row`].
pub(crate) struct Groups {
    inputs: usize,
    outputs: usize,
    /// First by group, then by input.
    weights: Box<[f32]>,
    bias: Box<[f32]>,
}

impl Groups {
    pub(crate) fn read(reader: &mut Reader, groups: usize, inputs: usize, outputs: usize) -> Self {
        Self {
            inputs,
            outputs,
            weights: (0..groups)
                .flat_map(|_| reader.small(inputs, outputs))
                .collect(),
            bias: reader.numbers(groups * outputs),
        }
    }

    #[inline(always)]
    pub(crate) fn run<K: Kernel>(&self, input: &[f32], output: &mut [f32]) {
        output.copy_from_slice(&self.bias);
        let groups = input.chunks_exact(self.inputs);
        let weights = self.weights.chunks_exact(self.inputs * self.outputs);
        let outputs = output.chunks_exact_mut(self.outputs);
        for ((input, weights), output) in groups.zip(weights).zip(outputs) {
            for (input, weights) in input.iter().zip(weights.chunks_exact(self.outputs)) {
                for (sum, weight) in output.iter_mut().zip(weights) {
                    *sum = K::fuse(*weight, *input, *sum);
                }
            }
        }
    }

    #[inline(always)]
    pub(crate) fn rectify<K: Kernel>(&self, input: &[f32], output: &mut [f32]) {
        self.run::<K>(input, output);
        relu(output);
    }
}

/// Brings the numbers of a frequency to a common scale.
pub(crate) struct Norm {
    scale: Row,
    bias: Row,
}

impl Norm {
    pub(crate) fn read(reader: &mut Reader) -> Self {
        Self {
            scale: reader.row(),
            bias: reader.row(),
        }
    }

    #[inline(always)]
    pub(crate) fn run<K: Kernel>(&self, row: &mut Row) {
        let mean = sum::<K>(row, |value| value) / WIDTH as f32;
        for value in &mut row.0 {
            *value -= mean;
        }
        let variance = sum::<K>(row, |value| value * value) / WIDTH as f32;
        let factor = 1.0 / (variance + 1e-5).sqrt();
        for (value, (scale, bias)) in row.iter_mut().zip(self.scale.iter().zip(&self.bias.0)) {
            *value = K::fuse(*value * factor, *scale, *bias);
        }
    }
}

/// The sum of a row, in eight parts that do not have to wait for each other.
#[inline(always)]
fn sum<K: Kernel>(row: &Row, change: impl Fn(f32) -> f32) -> f32 {
    let mut parts = [0.0; 8];
    for numbers in row.as_chunks::<8>().0 {
        for (part, number) in parts.iter_mut().zip(numbers) {
            *part += change(*number);
        }
    }
    parts.iter().sum()
}

/// Remembers something for as long as it matters: `BLOCKS` times 64 numbers.
pub(crate) struct Gru<const BLOCKS: usize> {
    /// From the input to what is forgotten, what is kept, and what is new.
    input: Box<[Table]>,
    /// The same from what is remembered.
    memory: Box<[Table]>,
    input_bias: Box<[Row]>,
    memory_bias: Box<[Row]>,
}

impl<const BLOCKS: usize> Gru<BLOCKS> {
    pub(crate) fn read(reader: &mut Reader) -> Self {
        let tables = |reader: &mut Reader| {
            let tables = (0..3 * BLOCKS).map(|_| reader.table(BLOCKS * WIDTH));
            tables.collect()
        };
        Self {
            input: tables(reader),
            memory: tables(reader),
            input_bias: reader.rows(3 * BLOCKS),
            memory_bias: reader.rows(3 * BLOCKS),
        }
    }

    /// Takes the next input.
    #[inline(always)]
    pub(crate) fn step<K: Kernel>(
        &self,
        input: &[Row; BLOCKS],
        memory: &mut [Row; BLOCKS],
        room: &mut [Inputs; 2],
    ) {
        let [new, old] = room;
        K::prepare(flat(input), new);
        K::prepare(flat(memory), old);
        for (block, memory) in memory.iter_mut().enumerate() {
            let sums = |part: usize| {
                let place = part * BLOCKS + block;
                let (mut a, mut b) = (self.input_bias[place], self.memory_bias[place]);
                K::add(&self.input[place], new, &mut a);
                K::add(&self.memory[place], old, &mut b);
                (a, b)
            };
            let (forget, keep, fresh) = (sums(0), sums(1), sums(2));
            settle::<K>(&forget, &keep, &fresh, memory);
        }
    }
}

/// Decides what is remembered from now on.
#[inline(always)]
fn settle<K: Kernel>(forget: &(Row, Row), keep: &(Row, Row), fresh: &(Row, Row), memory: &mut Row) {
    for (place, memory) in memory.iter_mut().enumerate() {
        let forget = sigmoid::<K>(forget.0[place] + forget.1[place]);
        let keep = sigmoid::<K>(keep.0[place] + keep.1[place]);
        let fresh = tanh::<K>(K::fuse(forget, fresh.1[place], fresh.0[place]));
        *memory = K::fuse(*memory - fresh, keep, fresh);
    }
}

/// Looks at all frequencies of a moment, and at what every one of them was like before.
pub(crate) struct Dual {
    upwards: Gru<1>,
    downwards: Gru<1>,
    both: Linear,
    both_norm: Norm,
    onwards: Gru<1>,
    after: Linear,
    after_norm: Norm,
}

impl Dual {
    pub(crate) fn read(reader: &mut Reader) -> Self {
        Self {
            upwards: Gru::read(reader),
            downwards: Gru::read(reader),
            both: Linear::read(reader, 2 * WIDTH),
            both_norm: Norm::read(reader),
            onwards: Gru::read(reader),
            after: Linear::read(reader, WIDTH),
            after_norm: Norm::read(reader),
        }
    }

    /// `memory` is that of every frequency, and `room` is as large.
    #[inline(always)]
    pub(crate) fn run<K: Kernel>(
        &self,
        bins: &mut [Row],
        memory: &mut [Row],
        room: &mut [[Row; 2]],
    ) {
        let mut inputs = [Inputs::EMPTY; 2];
        let mut last = [Row::ZERO];
        for (bin, room) in bins.iter().zip(&mut *room) {
            let bin = std::array::from_ref(bin);
            self.upwards.step::<K>(bin, &mut last, &mut inputs);
            room[0] = last[0];
        }
        last = [Row::ZERO];
        for (bin, room) in bins.iter().zip(&mut *room).rev() {
            let bin = std::array::from_ref(bin);
            self.downwards.step::<K>(bin, &mut last, &mut inputs);
            room[1] = last[0];
        }
        for (bin, room) in bins.iter_mut().zip(&*room) {
            let mut both = self.both.run::<K>(flat(room), &mut inputs[0]);
            self.both_norm.run::<K>(&mut both);
            bin.add(&both);
        }
        for (bin, memory) in bins.iter_mut().zip(memory) {
            let memory = std::array::from_mut(memory);
            let input = std::array::from_ref(bin);
            self.onwards.step::<K>(input, memory, &mut inputs);
            let mut after = self.after.run::<K>(&memory[0].0, &mut inputs[0]);
            self.after_norm.run::<K>(&mut after);
            bin.add(&after);
        }
    }
}

/// Every output depends on its own input at a frequency and next to it.
pub(crate) struct Across([Row; 3]);

impl Across {
    pub(crate) fn read(reader: &mut Reader) -> Self {
        Self(std::array::from_fn(|_| reader.row()))
    }

    #[inline(always)]
    fn at<K: Kernel>(&self, bins: &[Row], place: usize) -> Row {
        let below = place
            .checked_sub(1)
            .map_or(&Row::ZERO, |place| &bins[place]);
        let above = bins.get(place + 1).unwrap_or(&Row::ZERO);
        let here = &bins[place];
        let mut row = Row::ZERO;
        for (weights, bin) in self.0.iter().zip([below, here, above]) {
            row.weigh::<K>(weights, bin);
        }
        row
    }
}

/// Makes one frequency out of several.
pub(crate) struct Down {
    across: Across,
    point: Linear,
}

impl Down {
    pub(crate) fn read(reader: &mut Reader) -> Self {
        Self {
            across: Across::read(reader),
            point: Linear::read(reader, WIDTH),
        }
    }

    #[inline(always)]
    pub(crate) fn run<K: Kernel>(&self, bins: &[Row], fewer: &mut [Row]) {
        let step = bins.len() / fewer.len();
        for (place, bin) in fewer.iter_mut().enumerate() {
            *bin = self.across.at::<K>(bins, place * step);
        }
        self.point.rectify::<K>(fewer);
    }
}

/// Makes several frequencies out of one, and looks at what there was on the way down.
pub(crate) struct Up {
    path: Path,
    across: Box<[Across]>,
    point: Linear,
}

impl Up {
    pub(crate) fn read(reader: &mut Reader, times: usize) -> Self {
        Self {
            path: Path::read(reader),
            across: (0..times).map(|_| Across::read(reader)).collect(),
            point: Linear::read(reader, WIDTH),
        }
    }

    #[inline(always)]
    pub(crate) fn run<K: Kernel>(&self, bins: &mut [Row], before: &[Row], more: &mut [Row]) {
        self.path.run::<K>(bins, before);
        for (place, more) in more.chunks_exact_mut(self.across.len()).enumerate() {
            for (across, bin) in self.across.iter().zip(more) {
                *bin = across.at::<K>(bins, place);
            }
        }
        self.point.rectify::<K>(more);
    }
}

/// Adds what there was on the way down.
pub(crate) struct Path {
    scale: Row,
    bias: Row,
}

impl Path {
    pub(crate) fn read(reader: &mut Reader) -> Self {
        Self {
            scale: reader.row(),
            bias: reader.row(),
        }
    }

    #[inline(always)]
    pub(crate) fn run<K: Kernel>(&self, bins: &mut [Row], before: &[Row]) {
        for (bin, before) in bins.iter_mut().zip(before) {
            let factors = self.scale.iter().zip(&self.bias.0);
            for ((value, before), (scale, bias)) in bin.iter_mut().zip(&before.0).zip(factors) {
                *value += K::fuse(*before, *scale, *bias).max(0.0);
            }
        }
    }
}
