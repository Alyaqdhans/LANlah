//! Ways that lead through somebody else.
//!
//! Two people who are in different networks cannot connect to each other. Somebody who is in both
//! of them can hand their packets on. The connection between the two is the same as always and
//! encrypted from one end to the other, so whoever is in the middle can neither read nor change
//! anything. Its packets only travel inside of the connections to the one in the middle: instead
//! of a socket, it uses [`Detours`], where everybody who is reached like that has an address of
//! their own, which exists nowhere else.
//!
//! A packet travels in a datagram that begins with
//!
//! - 3, which tells it apart from sounds,
//! - 0 for a whole packet, or 1 and 2 for its halves if there is not enough room for all of it,
//! - a number of two bytes, which both halves have in common,
//! - the beginning of an identity: that of whoever it goes to, and behind the one in the middle
//!   that of whoever it comes from.

use std::collections::{HashMap, VecDeque};
use std::io::{self, IoSliceMut};
use std::net::{Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use bytes::{Buf, BufMut, Bytes, BytesMut};
use lanlah_wire::id::{PeerId, Stub};
use quinn::udp::{RecvMeta, Transmit};
use quinn::{AsyncUdpSocket, UdpPoller};

use crate::line::Line;
use crate::link::{Link, WeakLink};
use crate::record::{Record, Way as Direction, passed};

/// First byte of a datagram with a packet that is handed on.
pub(crate) const PASSED: u8 = 3;
/// Bytes in front of the packet.
const HEAD: usize = 12;
/// The addresses begin with the letters of LANlah, in a range that nobody else can use.
const PREFIX: [u16; 4] = [0xfd4c, 0x414e, 0x6c61, 0x6800];
const PORT: u16 = 1;
/// Packets that may wait until the connection looks at them.
const SHELF: usize = 1024;

/// Whether an address only exists here.
pub(crate) fn is_detour(address: &SocketAddr) -> bool {
    matches!(address, SocketAddr::V6(address) if address.ip().segments()[..4] == PREFIX)
}

fn address(number: u32) -> SocketAddr {
    let [a, b, c, d] = PREFIX;
    let (high, low) = ((number >> 16) as u16, number as u16);
    SocketAddr::from((Ipv6Addr::new(a, b, c, d, 0, 0, high, low), PORT))
}

/// What stands in front of a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Head {
    part: u8,
    number: u16,
    who: Stub,
}

impl Head {
    fn read(data: &mut Bytes) -> Option<Self> {
        if data.len() <= HEAD || data.get_u8() != PASSED {
            return None;
        }
        let (part, number) = (data.get_u8(), data.get_u16_le());
        let who = Stub::from_slice(&data.split_to(8))?;
        (part <= 2).then_some(Self { part, number, who })
    }

    fn write(self, content: &[u8]) -> Bytes {
        let mut data = BytesMut::with_capacity(HEAD + content.len());
        data.put_u8(PASSED);
        data.put_u8(self.part);
        data.put_u16_le(self.number);
        data.put_slice(self.who.as_bytes());
        data.put_slice(content);
        data.freeze()
    }

    /// The datagrams for a packet, of which none may be larger than `room`.
    fn pack(self, content: &[u8], room: usize) -> impl Iterator<Item = Bytes> {
        let is_whole = self.part != 0 || HEAD + content.len() <= room;
        let middle = if is_whole {
            content.len()
        } else {
            content.len().div_ceil(2)
        };
        let (first, second) = content.split_at(middle);
        let part = if is_whole { self.part } else { 1 };
        let first = Self { part, ..self }.write(first);
        let second = (!is_whole).then(|| Self { part: 2, ..self }.write(second));
        [first].into_iter().chain(second)
    }
}

/// A way through somebody to somebody else.
#[derive(Debug)]
struct Way {
    address: SocketAddr,
    to: PeerId,
    through: PeerId,
    /// The number of the next packet.
    number: u16,
    /// Half of a packet that has arrived, with its head.
    half: Option<(Head, Bytes)>,
}

#[derive(Debug, Default)]
struct State {
    /// Everybody who is connected directly.
    links: HashMap<PeerId, WeakLink>,
    ways: Vec<Way>,
    /// How many ways there have been. An address is never used twice.
    count: u32,
    /// Pairs who reach each other through this computer, the lower identity first, and what has
    /// passed between them.
    bridges: HashMap<(PeerId, PeerId), Arc<Record>>,
    /// What has arrived for the user, and from which address.
    arrived: VecDeque<(SocketAddr, Bytes)>,
    /// Whoever waits for that.
    waker: Option<Waker>,
}

impl State {
    fn link(&self, peer: PeerId) -> Option<Link> {
        self.links.get(&peer)?.upgrade()
    }
}

/// The ways that lead through somebody else, and those that lead through this computer.
#[derive(Debug, Default)]
pub(crate) struct Detours {
    state: Mutex<State>,
    /// Holds back what is handed on for others, if the user has set a limit for that.
    pub(crate) limit: Line,
}

fn pair(a: PeerId, b: PeerId) -> (PeerId, PeerId) {
    if a <= b { (a, b) } else { (b, a) }
}

impl Detours {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Somebody is connected directly, so ways can lead through them.
    pub(crate) fn meet(&self, link: &Link) {
        self.state().links.insert(link.peer(), link.downgrade());
    }

    /// Somebody is not connected directly any more.
    pub(crate) fn part(&self, peer: PeerId) {
        self.state().links.remove(&peer);
    }

    /// The address under which somebody is reached through somebody else.
    pub(crate) fn find(&self, to: PeerId, through: PeerId) -> SocketAddr {
        let mut state = self.state();
        let known = state
            .ways
            .iter()
            .find(|way| (way.to, way.through) == (to, through));
        if let Some(way) = known {
            return way.address;
        }
        state.count += 1;
        let address = address(state.count);
        state.ways.push(Way {
            address,
            to,
            through,
            number: 0,
            half: None,
        });
        address
    }

    /// Forgets the way to somebody that leads through somebody else.
    pub(crate) fn forget(&self, to: PeerId, through: PeerId) {
        let mut state = self.state();
        state
            .ways
            .retain(|way| (way.to, way.through) != (to, through));
    }

    /// Through whom an address leads.
    pub(crate) fn through(&self, address: SocketAddr) -> Option<PeerId> {
        let state = self.state();
        let way = state.ways.iter().find(|way| way.address == address);
        way.map(|way| way.through)
    }

    /// Lets two people reach each other through this computer. Returns what passes between them.
    pub(crate) fn bridge(&self, a: PeerId, b: PeerId) -> Arc<Record> {
        Arc::clone(self.state().bridges.entry(pair(a, b)).or_default())
    }

    /// Does not hand anything on between two people any more.
    pub(crate) fn unbridge(&self, a: PeerId, b: PeerId) {
        self.state().bridges.remove(&pair(a, b));
    }

    /// Sends a packet of the user to an address that leads through somebody. Like in any other
    /// network, it is lost if that does not work.
    fn send(&self, to: SocketAddr, packet: &[u8]) {
        let mut state = self.state();
        let Some(way) = state.ways.iter_mut().find(|way| way.address == to) else {
            return;
        };
        way.number = way.number.wrapping_add(1);
        let head = Head {
            part: 0,
            number: way.number,
            who: way.to.stub(),
        };
        let through = way.through;
        let link = state.link(through);
        drop(state);
        if let Some(link) = link {
            for data in head.pack(packet, link.room()) {
                link.hand_on(data, head.part, true);
            }
        }
    }

    /// Somebody has sent a packet that goes to somebody else, or that comes from there.
    pub(crate) fn arrive(&self, from: PeerId, mut data: Bytes) {
        let Some(head) = Head::read(&mut data) else {
            return;
        };
        let mut state = self.state();
        let bridge = state.bridges.iter().find_map(|((a, b), record)| {
            let to = match from {
                from if from == *a => *b,
                from if from == *b => *a,
                _ => return None,
            };
            (to.stub() == head.who).then(|| (to, Arc::clone(record)))
        });
        if let Some((to, record)) = bridge {
            let link = state.link(to);
            drop(state);
            if let Some(link) = link {
                let direction = if from < to {
                    Direction::Up
                } else {
                    Direction::Down
                };
                record.pass(direction, passed(data.len()));
                let head = Head {
                    who: from.stub(),
                    ..head
                };
                for data in head.pack(&data, link.room()) {
                    link.hand_on(data, head.part, false);
                }
            }
            return;
        }
        let ways = &mut state.ways;
        let way = ways
            .iter_mut()
            .find(|way| way.through == from && way.to.stub() == head.who);
        let Some(way) = way else {
            return;
        };
        let packet = if head.part == 0 {
            data
        } else {
            match way.half.take() {
                Some((other, half)) if other.number == head.number && other.part != head.part => {
                    let (first, second) = if head.part == 1 {
                        (data, half)
                    } else {
                        (half, data)
                    };
                    [first, second].concat().into()
                }
                // The rest of an older one has been lost.
                _ => {
                    way.half = Some((head, data));
                    return;
                }
            }
        };
        let address = way.address;
        if state.arrived.len() < SHELF {
            state.arrived.push_back((address, packet));
        }
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }
}

/// Looks like a socket to a connection.
#[derive(Debug)]
pub(crate) struct Tunnel(pub(crate) Arc<Detours>);

/// There is always room in it. What is too much gets lost, as everywhere else.
#[derive(Debug)]
struct Open;

impl UdpPoller for Open {
    fn poll_writable(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

impl AsyncUdpSocket for Tunnel {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(Open)
    }

    fn try_send(&self, transmit: &Transmit<'_>) -> io::Result<()> {
        self.0.send(transmit.destination, transmit.contents);
        Ok(())
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let mut state = self.0.state();
        let mut count = 0;
        for (buffer, meta) in bufs.iter_mut().zip(meta) {
            let Some((addr, packet)) = state.arrived.pop_front() else {
                break;
            };
            let len = packet.len().min(buffer.len());
            buffer[..len].copy_from_slice(&packet[..len]);
            *meta = RecvMeta {
                addr,
                len,
                stride: len,
                ecn: None,
                dst_ip: None,
            };
            count += 1;
        }
        if count == 0 {
            state.waker = Some(cx.waker().clone());
            return Poll::Pending;
        }
        Poll::Ready(Ok(count))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(address(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(who: u8) -> Head {
        Head {
            part: 0,
            number: 700,
            who: PeerId::from_bytes([who; 32]).stub(),
        }
    }

    #[test]
    fn what_does_not_fit_travels_in_halves() {
        let packet: Vec<u8> = (0..1200_u32).map(|number| number as u8).collect();
        let whole: Vec<_> = head(1).pack(&packet, 1212).collect();
        assert_eq!(whole.len(), 1);
        assert_eq!(whole[0].len(), 1212);
        let halves: Vec<_> = head(1).pack(&packet, 1211).collect();
        assert_eq!(halves.len(), 2);
        assert!(halves.iter().all(|half| half.len() == HEAD + 600));
        let parts = halves.into_iter().map(|mut half| {
            let head = Head::read(&mut half).unwrap();
            assert_eq!(
                (head.number, head.who),
                (700, PeerId::from_bytes([1; 32]).stub())
            );
            (head.part, half)
        });
        let (parts, contents): (Vec<_>, Vec<_>) = parts.unzip();
        assert_eq!(parts, [1, 2]);
        assert_eq!(contents.concat(), packet);
        // Halves are never cut again.
        let half = Head { part: 2, ..head(1) };
        assert_eq!(half.pack(&packet, 100).count(), 1);
    }

    #[test]
    fn nonsense_is_not_a_packet() {
        for data in [&[][..], &[PASSED], &[PASSED; HEAD], &[1; 40]] {
            assert_eq!(
                Head::read(&mut Bytes::copy_from_slice(data)),
                None,
                "{data:?}"
            );
        }
        let odd = Head { part: 3, ..head(1) }.write(b"hello");
        assert_eq!(Head::read(&mut odd.clone()), None);
    }

    #[test]
    fn halves_are_put_together_in_any_order() {
        let detours = Arc::new(Detours::default());
        let (friend, middle) = (PeerId::from_bytes([1; 32]), PeerId::from_bytes([2; 32]));
        let address = detours.find(friend, middle);
        assert!(is_detour(&address));
        assert_eq!(detours.find(friend, middle), address);
        assert_eq!(detours.through(address), Some(middle));

        let packet = vec![7; 1000];
        let halves: Vec<_> = head(1).pack(&packet, 900).collect();
        let arrived = || detours.state().arrived.pop_front();
        detours.arrive(middle, halves[1].clone());
        assert_eq!(arrived(), None);
        detours.arrive(middle, halves[0].clone());
        assert_eq!(arrived(), Some((address, packet.into())));
        // The same half twice is not a packet.
        detours.arrive(middle, halves[0].clone());
        detours.arrive(middle, halves[0].clone());
        assert_eq!(arrived(), None);
        // Nobody else can say something in the name of the friend.
        let whole = head(1).write(b"hello");
        detours.arrive(PeerId::from_bytes([3; 32]), whole.clone());
        assert_eq!(arrived(), None);
        detours.arrive(middle, whole.clone());
        assert_eq!(arrived(), Some((address, Bytes::from_static(b"hello"))));
        detours.forget(friend, middle);
        detours.arrive(middle, whole);
        assert_eq!(arrived(), None);
        // Another way has another address.
        assert_ne!(detours.find(friend, middle), address);
    }
}
