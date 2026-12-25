//! Prints who can be reached on the attached networks.
//!
//! Run it twice on one computer, or on two computers, to check that a network
//! carries LANlah: `cargo run -p lanlah-net --example nearby`

use lanlah_net::{Config, Event, Mesh};
use lanlah_wire::identity::Identity;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let seconds = std::env::args()
        .nth(1)
        .map_or(Ok(30), |text| text.parse())?;
    let identity = Identity::generate()?;
    let (mesh, mut events) = Mesh::start(&identity, Config::default())?;
    println!("I am {} on port {}", identity.peer().short(), mesh.port());
    let show = async {
        while let Some(event) = events.recv().await {
            match event {
                Event::Up(link) => println!(
                    "+ {} at {} over {:?} in {:?}",
                    link.peer().short(),
                    link.address(),
                    link.kind(),
                    link.quality().round_trip
                ),
                Event::Down { peer, farewell } => println!("- {} {farewell:?}", peer.short()),
                Event::Networks(networks) => {
                    for network in networks {
                        println!("  {:?}: {}", network.kind, network.name);
                    }
                }
                _ => {}
            }
        }
    };
    // Running out of time is how this example ends.
    drop(tokio::time::timeout(std::time::Duration::from_secs(seconds), show).await);
    mesh.quit().await;
    Ok(())
}
