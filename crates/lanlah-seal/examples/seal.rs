//! Locks a file with a password, or opens one.
//!
//! ```text
//! PASSWORD=... cargo run -p lanlah-seal --example seal -- lock <file> <locked file>
//! PASSWORD=... cargo run -p lanlah-seal --example seal -- open <locked file> <file>
//! ```

use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write, copy};
use std::time::Instant;

use lanlah_seal::{Opener, Password, Sealer};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [action, from, to] = &arguments[..] else {
        return Err("usage: seal lock|open <from> <to>".into());
    };
    let password = Password::new(std::env::var("PASSWORD")?);
    let start = Instant::now();
    let (mut from, mut to) = (File::open(from)?, BufWriter::new(File::create(to)?));
    let bytes = if action == "lock" {
        let mut sealer = Sealer::new(to, &password)?;
        println!("ready after {:.2?}", start.elapsed());
        let bytes = copy(&mut from, &mut sealer)?;
        sealer.finish()?.flush()?;
        bytes
    } else {
        let mut opener = Opener::new(from, &password)?;
        println!("ready after {:.2?}", start.elapsed());
        let bytes = copy(&mut opener, &mut to)?;
        to.flush()?;
        bytes
    };
    println!("{bytes} bytes after {:.2?}", start.elapsed());
    Ok(())
}
