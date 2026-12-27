//! What the network has learned.

use crate::kernel::{Row, Table, WIDTH};

/// What the network has learned. `scripts/hush.py` makes this file from the one that Ceva has
/// published.
static BYTES: &[u8] = include_bytes!("dpdfnet2.bin");

/// Reads the numbers one after another.
pub(crate) struct Reader(&'static [u8]);

impl Reader {
    pub(crate) fn new() -> Self {
        Self(BYTES)
    }

    fn bytes(&mut self, count: usize) -> &'static [u8] {
        let (bytes, rest) = self.0.split_at(count);
        self.0 = rest;
        bytes
    }

    /// Weights in steps of 8 bits.
    fn steps(&mut self, count: usize) -> impl Iterator<Item = i8> + use<> {
        self.bytes(count).iter().map(|byte| byte.cast_signed())
    }

    /// Numbers with 16 bits.
    pub(crate) fn numbers(&mut self, count: usize) -> Box<[f32]> {
        let (numbers, _) = self.bytes(2 * count).as_chunks();
        numbers.iter().map(|bytes| widen(*bytes)).collect()
    }

    pub(crate) fn array<const N: usize>(&mut self) -> [f32; N] {
        let numbers = self.numbers(N);
        std::array::from_fn(|place| numbers[place])
    }

    /// Several arrays of the same length.
    pub(crate) fn arrays<const N: usize>(&mut self, count: usize) -> Box<[[f32; N]]> {
        (0..count).map(|_| self.array()).collect()
    }

    pub(crate) fn row(&mut self) -> Row {
        Row(self.array())
    }

    pub(crate) fn rows(&mut self, count: usize) -> Box<[Row]> {
        (0..count).map(|_| self.row()).collect()
    }

    /// Weights from so many inputs to 64 outputs.
    pub(crate) fn table(&mut self, inputs: usize) -> Table {
        let largest = self.row();
        let steps: Vec<i8> = self.steps(inputs * WIDTH).collect();
        Table::new(&largest, steps.as_chunks().0)
    }

    /// Weights from so many inputs to so many outputs, for a small table.
    pub(crate) fn small(&mut self, inputs: usize, outputs: usize) -> Vec<f32> {
        let largest = self.numbers(outputs);
        let largest = largest.iter().cycle();
        let steps = self.steps(inputs * outputs).zip(largest);
        steps
            .map(|(step, largest)| f32::from(step) * largest / 127.0)
            .collect()
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Turns a number of 16 bits into one of 32. There is nothing infinite among them.
fn widen(bytes: [u8; 2]) -> f32 {
    let bits = u32::from(u16::from_le_bytes(bytes));
    // Everything moves to its new place, and then the exponent is corrected. That also takes
    // care of the smallest numbers.
    let size = f32::from_bits((bits & 0x7fff) << 13) * f32::from_bits((127 + 112) << 23);
    if bits & 0x8000 == 0 { size } else { -size }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_their_value() {
        for (bits, value) in [
            (0x0000_u16, 0.0_f32),
            (0x3c00, 1.0),
            (0xc000, -2.0),
            (0x7bff, 65504.0),
            (0x3555, 0.333_251_95),
            // The smallest ones.
            (0x0400, 6.103_515_6e-5),
            (0x0001, 5.960_464_5e-8),
            (0x83ff, -6.097_555e-5),
        ] {
            assert_eq!(
                widen(bits.to_le_bytes()).to_bits(),
                value.to_bits(),
                "{bits:x}"
            );
        }
    }
}
