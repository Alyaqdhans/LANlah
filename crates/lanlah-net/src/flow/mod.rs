//! Shares a connection between voices, streams and files.
//!
//! A voice has to be on time no matter what else is being sent. Three things
//! make sure of that:
//!
//! 1. [`Steady`](steady) keeps the queues of the network short, so there is
//!    little in front of a voice once it has left the computer. Ordinary
//!    congestion control does the opposite: it fills them until they overflow.
//! 2. [`Meter`] hands everything that is large to the connection at the pace
//!    the network can take. What has to wait waits here, where a voice can
//!    overtake it, instead of in a queue somewhere on the way.
//! 3. Voices go out as datagrams, for which the connection always has room.

use std::sync::Arc;
use std::time::Duration;

use quinn::{AckFrequencyConfig, IdleTimeout, TransportConfig, VarInt};

mod conductor;
mod courier;
mod crew;
mod director;
mod meter;
mod nature;
mod pacer;
mod pilot;
mod place;
mod probe;
#[cfg(test)]
mod sim;
mod steady;
#[cfg(test)]
mod tests;
mod upload;

pub use conductor::{Ear, Hearing, LOOK, STEPS, conduct};
pub use courier::{Backlog, Parcel};
pub(crate) use courier::{Counter, Courier, LABEL, LARGEST, Load, Order, PARCEL, Passing, Turn};
pub use crew::{Deal, Reach, Stuck};
pub use director::{Cut, Director, LAYERS, Part, Seat};
pub(crate) use meter::Meter;
pub(crate) use pacer::{LEAN, Pacer};
pub(crate) use pilot::Pilot;
pub use pilot::View;
pub use place::{Fresh, Place, REMAINS, Waste};
pub use probe::Probe;
pub(crate) use steady::{Gauge, SteadyConfig, Urgency};
pub use upload::Upload;

/// Bytes around a packet of a sound: what IP, UDP, QUIC and LANlah need to place it.
const AROUND: f64 = 68.0;
/// Voice packets that wait for a connection. Older ones are of no use.
const VOICES: usize = 16 * 1024;
/// How long a packet is supposed to take there and back until that is known.
const UNKNOWN_TRIP: Duration = Duration::from_millis(50);
/// How long somebody may take to say that a packet has arrived. That looks like a queue.
const ACK_DELAY: Duration = Duration::from_millis(5);

/// Bits per second that a connection has to carry for a sound with so many of them, in
/// packets of this length.
#[must_use]
pub fn need(bits: u32, packet: Duration) -> f64 {
    f64::from(bits) + 8.0 * AROUND / packet.as_secs_f64()
}

/// The settings of one connection, which reports to its own gauge.
pub(crate) fn transport(gauge: &Arc<Gauge>) -> TransportConfig {
    let mut acknowledgements = AckFrequencyConfig::default();
    acknowledgements.max_ack_delay(Some(ACK_DELAY));
    let controller = SteadyConfig {
        gauge: Arc::clone(gauge),
    };
    let mut transport = TransportConfig::default();
    transport
        .keep_alive_interval(Some(Duration::from_secs(2)))
        .max_idle_timeout(Some(IdleTimeout::from(VarInt::from_u32(10_000))))
        .initial_rtt(UNKNOWN_TRIP)
        .ack_frequency_config(Some(acknowledgements))
        .congestion_controller_factory(Arc::new(controller))
        .max_concurrent_uni_streams(VarInt::from_u32(256))
        .max_concurrent_bidi_streams(VarInt::from_u32(64))
        .stream_receive_window(VarInt::from_u32(8 * 1024 * 1024))
        .receive_window(VarInt::from_u32(32 * 1024 * 1024))
        .send_window(16 * 1024 * 1024)
        .datagram_receive_buffer_size(Some(256 * 1024))
        .datagram_send_buffer_size(VOICES);
    transport
}

/// The same for a connection that leads through somebody else. Its packets are as large as they
/// can be everywhere, and small ones overtake large ones on the way, which does not mean that
/// those are lost.
pub(crate) fn detour(gauge: &Arc<Gauge>) -> TransportConfig {
    let mut transport = transport(gauge);
    transport
        .packet_threshold(200)
        .time_threshold(2.0)
        .mtu_discovery_config(None)
        .initial_rtt(2 * UNKNOWN_TRIP);
    transport
}
