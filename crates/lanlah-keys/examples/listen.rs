//! Tells which of a few keys are held, to try it out on a desktop:
//!
//! ```text
//! cargo run -p lanlah-keys --example listen -- 30 Control+Shift+F8 F9 MouseBack
//! ```
//!
//! The number is how many seconds it listens.

use std::error::Error;
use std::time::Duration;

use lanlah_keys::{Chord, Reach, Watch};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let seconds = arguments.next().ok_or("how many seconds?")?.parse()?;
    let chords: Vec<Chord> = arguments
        .map(|text| text.parse())
        .collect::<Result<_, _>>()?;
    let reach = lanlah_keys::reach();
    println!("{reach:?}");
    let names = chords.clone();
    let watch = Watch::new(chords.clone(), move |index, is_held| {
        println!("{}: {is_held}", names[index]);
    })?;
    #[cfg(target_os = "linux")]
    let portal = if reach == Reach::Asking {
        let wishes = chords.iter().map(|chord| lanlah_keys::Wish {
            id: chord.to_string(),
            text: format!("Something for {}", chord.label()),
            chord: Some(*chord),
        });
        let portal = lanlah_keys::Portal::open(wishes.collect(), |news| println!("{news:?}"))?;
        Some(portal)
    } else {
        None
    };
    #[cfg(not(target_os = "linux"))]
    assert_ne!(reach, Reach::Asking);
    tokio::time::sleep(Duration::from_secs(seconds)).await;
    drop(watch);
    #[cfg(target_os = "linux")]
    {
        drop(portal);
        // It says goodbye.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(())
}
