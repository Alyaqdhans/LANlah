//! Removes noise from recordings, to hear and to measure what the network does.
//!
//! ```sh
//! cargo run --release -p lanlah-hush --example hush -- <in.raw> <out.raw> ...
//! ```
//!
//! The files contain nothing but samples: one channel, 48 kHz, 32-bit floating point numbers.

use std::time::Instant;

use lanlah_hush::{BLOCK, Hush};

fn main() -> std::io::Result<()> {
    let mut names = std::env::args().skip(1);
    let mut times = Vec::new();
    let began = Instant::now();
    let _ = Hush::new();
    println!("ready after {:.1?}", began.elapsed());
    while let (Some(from), Some(to)) = (names.next(), names.next()) {
        let bytes = std::fs::read(from)?;
        let samples = bytes
            .as_chunks()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes));
        let samples: Vec<f32> = samples.collect();
        let mut hush = Hush::new();
        let mut out = Vec::with_capacity(bytes.len());
        for samples in samples.chunks(BLOCK) {
            let mut block = [0.0; BLOCK];
            block[..samples.len()].copy_from_slice(samples);
            let start = Instant::now();
            hush.run(&mut block);
            times.push(start.elapsed());
            out.extend(block.iter().flat_map(|sample| sample.to_le_bytes()));
        }
        std::fs::write(to, out)?;
    }
    times.sort_unstable();
    let middle = times.get(times.len() / 2).copied().unwrap_or_default();
    let last = times
        .get(times.len() * 99 / 100)
        .copied()
        .unwrap_or_default();
    println!("ten milliseconds take {middle:.0?}, and {last:.0?} at most in 99 % of the cases");
    Ok(())
}
