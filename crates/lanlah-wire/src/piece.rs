//! Pictures of a show that are cut into pieces.
//!
//! The line of a home is not enough to send a picture to many people. So whoever shows something
//! sends another piece of it to everybody, and they hand it to each other. Any of them could
//! change what they hand on, so every piece is signed by whoever shows it.
//!
//! One piece more than necessary may go around: all others laid over each other. Whoever lacks
//! one of them gets it out of that, no matter which one it is.

use bytes::{Buf, BufMut, Bytes, BytesMut};

use crate::control::Show;
use crate::id::{PeerId, Stub};
use crate::identity::{Identity, Signature};
use crate::show::{Caption, LENGTH as CAPTION};

/// First byte of a slip. A caption begins with another one.
const PIECE: u8 = 2;
/// Marks a piece that goes on to everybody else.
const GOES_ON: u8 = 1;
/// Length of what is always there, and where the part begins that is signed.
const HEAD: usize = 24 + CAPTION;
const SIGNED: usize = 2;
const SIGNATURE: usize = 64;
/// The place of the beginning that goes straight to everybody.
const STRAIGHT: u8 = u8::MAX;
/// The largest picture.
const LARGEST: usize = 16 * 1024 * 1024;

/// The most pieces of a picture, without the spare one.
pub const PIECES: usize = 31;

/// How a picture is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cutting {
    /// What is written on the picture.
    pub caption: Caption,
    /// Bytes of all of it.
    pub size: u32,
    /// Bytes at its beginning that go straight to everybody.
    pub straight: u32,
    /// How many pieces the rest has.
    pub pieces: u8,
}

impl Cutting {
    /// Whether a picture can be cut like that.
    fn is_possible(&self) -> bool {
        let (size, straight) = (self.size as usize, self.straight as usize);
        size <= LARGEST && straight < size && (1..=PIECES).contains(&self.pieces.into())
    }
}

/// Which part of a picture something is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Its beginning, which goes straight to everybody.
    Straight,
    /// One of the pieces of the rest. The one after the last one is the spare.
    Piece(u8),
}

/// What is written on a piece of a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slip {
    /// Whoever shows it. Somebody else may hand it on.
    pub owner: Stub,
    /// How the picture is cut.
    pub cutting: Cutting,
    /// Which part of it this is.
    pub place: Place,
    /// Where it begins in the picture. The spare piece has no such place.
    pub begin: u32,
    /// Whether whoever gets it hands it on to everybody else.
    pub goes_on: bool,
    /// Proves that it comes from whoever shows it. What does not go on needs no proof, because
    /// the connection is one.
    pub signature: Option<Signature>,
}

impl Slip {
    /// Writes the slip.
    #[must_use]
    pub fn encode(&self) -> Bytes {
        let mut data = BytesMut::with_capacity(HEAD + SIGNATURE);
        data.put_u8(PIECE);
        data.put_u8(if self.goes_on { GOES_ON } else { 0 });
        data.put_slice(self.owner.as_bytes());
        data.put_u32_le(self.cutting.size);
        data.put_u32_le(self.cutting.straight);
        data.put_u8(self.cutting.pieces);
        data.put_u8(match self.place {
            Place::Straight => STRAIGHT,
            Place::Piece(place) => place,
        });
        data.put_u32_le(self.begin);
        data.put_slice(&self.cutting.caption.encode());
        if let Some(signature) = &self.signature {
            data.put_slice(signature.as_bytes());
        }
        data.freeze()
    }

    /// Reads a slip, or returns `None` when it is damaged or something else.
    #[must_use]
    pub fn decode(mut data: Bytes) -> Option<Self> {
        if data.len() < HEAD || data.get_u8() != PIECE {
            return None;
        }
        let goes_on = data.get_u8() & GOES_ON != 0;
        let owner = Stub::from_bytes(data.get_u64_ne().to_ne_bytes());
        let (size, straight) = (data.get_u32_le(), data.get_u32_le());
        let (pieces, place) = (data.get_u8(), data.get_u8());
        let begin = data.get_u32_le();
        let caption = Caption::decode(data.split_to(CAPTION))?;
        let cutting = Cutting {
            caption,
            size,
            straight,
            pieces,
        };
        let place = match place {
            STRAIGHT => Place::Straight,
            place if place <= pieces => Place::Piece(place),
            _ => return None,
        };
        cutting.is_possible().then_some(Self {
            owner,
            cutting,
            place,
            begin,
            goes_on,
            signature: data.get(..SIGNATURE).and_then(Signature::from_slice),
        })
    }

    /// What is signed: which show it is, what is written on the piece, and what is in it.
    fn digest(&self, show: &Show, content: &[u8]) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new_derive_key("lanlah 2026 piece of a picture");
        hasher.update(show.conversation.as_bytes());
        hasher.update(&show.since.as_raw().to_le_bytes());
        hasher.update(&self.encode()[SIGNED..HEAD]);
        hasher.update(content);
        *hasher.finalize().as_bytes()
    }

    /// Proves that a piece with this content comes from whoever shows something.
    #[must_use]
    pub fn sign(self, identity: &Identity, show: &Show, content: &[u8]) -> Self {
        let signature = Some(identity.sign(&self.digest(show, content)));
        Self { signature, ..self }
    }

    /// Whether a piece with this content comes from whoever shows something, no matter who has
    /// handed it on.
    #[must_use]
    pub fn is_genuine(&self, owner: &PeerId, show: &Show, content: &[u8]) -> bool {
        let digest = || self.digest(show, content);
        self.signature
            .is_some_and(|signature| signature.verify(owner, &digest()))
    }

    /// The same for those it is handed to.
    #[must_use]
    pub const fn handed_on(self) -> Self {
        Self {
            goes_on: false,
            ..self
        }
    }
}

/// Lays a piece over others.
fn lay_over(sum: &mut [u8], piece: &[u8]) {
    for (sum, byte) in sum.iter_mut().zip(piece) {
        *sum ^= byte;
    }
}

/// A picture that is cut into pieces.
#[derive(Clone, Debug)]
pub struct Cut {
    owner: Stub,
    cutting: Cutting,
    picture: Bytes,
    /// Where every piece begins, and where the last one ends.
    edges: Vec<usize>,
}

impl Cut {
    /// Cuts a picture into pieces with so many bytes, which are the end of it. The beginning
    /// goes straight to everybody. Returns nothing if that is not possible.
    #[must_use]
    pub fn new(
        owner: Stub,
        caption: Caption,
        picture: Bytes,
        pieces: impl IntoIterator<Item = usize>,
    ) -> Option<Self> {
        let pieces: Vec<usize> = pieces.into_iter().collect();
        let handed = pieces
            .iter()
            .try_fold(0_usize, |sum, piece| sum.checked_add(*piece))?;
        let straight = picture.len().checked_sub(handed)?;
        let mut edges = Vec::with_capacity(pieces.len() + 1);
        edges.push(straight);
        for piece in pieces {
            edges.push(edges[edges.len() - 1] + piece);
        }
        let cutting = Cutting {
            caption,
            size: u32::try_from(picture.len()).ok()?,
            straight: u32::try_from(straight).ok()?,
            pieces: u8::try_from(edges.len() - 1).ok()?,
        };
        cutting.is_possible().then_some(Self {
            owner,
            cutting,
            picture,
            edges,
        })
    }

    /// How it is cut.
    #[must_use]
    pub const fn cutting(&self) -> &Cutting {
        &self.cutting
    }

    fn slip(&self, place: Place, begin: usize, goes_on: bool) -> Slip {
        Slip {
            owner: self.owner,
            cutting: self.cutting,
            place,
            begin: begin as u32,
            goes_on,
            signature: None,
        }
    }

    /// The beginning that goes straight to everybody, if there is one.
    #[must_use]
    pub fn straight(&self) -> Option<(Slip, Bytes)> {
        let end = self.cutting.straight as usize;
        let slip = self.slip(Place::Straight, 0, false);
        (end > 0).then(|| (slip, self.picture.slice(..end)))
    }

    /// One of the pieces, for somebody who hands it on. The one after the last one is the spare,
    /// which can take the place of any other. Whoever sends it has to [sign](Slip::sign) it.
    #[must_use]
    pub fn piece(&self, place: usize) -> Option<(Slip, Bytes)> {
        let slip = |begin| self.slip(Place::Piece(place as u8), begin, true);
        let mut pieces = self.edges.windows(2).map(|edges| edges[0]..edges[1]);
        if place + 1 < self.edges.len() {
            let piece = pieces.nth(place)?;
            return Some((slip(piece.start), self.picture.slice(piece)));
        }
        if place + 1 > self.edges.len() {
            return None;
        }
        let longest = pieces.clone().map(|piece| piece.len()).max()?;
        let mut spare = BytesMut::zeroed(longest);
        pieces.for_each(|piece| lay_over(&mut spare, &self.picture[piece]));
        Some((slip(0), spare.freeze()))
    }
}

/// A picture that arrives in pieces, in any order.
#[derive(Clone, Debug)]
pub struct Puzzle {
    cutting: Cutting,
    straight: Option<Bytes>,
    /// Where every piece begins and what is in it, with the spare one at the end.
    pieces: Vec<Option<(usize, Bytes)>>,
}

impl Puzzle {
    /// Nothing of the picture is there yet.
    #[must_use]
    pub fn new(cutting: Cutting) -> Self {
        Self {
            cutting,
            straight: None,
            pieces: vec![None; usize::from(cutting.pieces) + 1],
        }
    }

    /// How the picture is cut.
    #[must_use]
    pub const fn cutting(&self) -> &Cutting {
        &self.cutting
    }

    /// Takes a part of it. Returns whether that is new and belongs to this picture.
    pub fn add(&mut self, slip: &Slip, content: Bytes) -> bool {
        if slip.cutting != self.cutting || content.len() > self.cutting.size as usize {
            return false;
        }
        match slip.place {
            Place::Straight => {
                let is_new = self.straight.is_none();
                let fits = content.len() == self.cutting.straight as usize;
                if is_new && fits {
                    self.straight = Some(content);
                }
                is_new && fits
            }
            Place::Piece(place) => {
                let place = self.pieces.get_mut(usize::from(place));
                let Some(place) = place.filter(|place| place.is_none()) else {
                    return false;
                };
                *place = Some((slip.begin as usize, content));
                true
            }
        }
    }

    /// Bytes that it takes.
    #[must_use]
    pub fn weight(&self) -> usize {
        let pieces = self.pieces.iter().flatten().map(|piece| piece.1.len());
        pieces.chain(self.straight.as_ref().map(Bytes::len)).sum()
    }

    /// Whether there is enough of it. Any piece can take the place of another one.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        let has_straight = self.cutting.straight == 0 || self.straight.is_some();
        let pieces = self.pieces.iter().flatten().count();
        has_straight && pieces >= usize::from(self.cutting.pieces)
    }

    /// The pieces that have not arrived, one bit for each. The lowest one is the first piece.
    #[must_use]
    pub fn missing(&self) -> u32 {
        let pieces = self.pieces.iter().enumerate();
        let missing = pieces.filter(|(_, piece)| piece.is_none());
        missing.fold(0, |all, (place, _)| all | 1 << place)
    }

    /// Puts the picture together. Returns nothing if something is missing or does not fit.
    #[must_use]
    pub fn solve(&self) -> Option<Bytes> {
        let (size, straight) = (self.cutting.size as usize, self.cutting.straight as usize);
        if !self.is_complete() {
            return None;
        }
        let (spare, pieces) = self.pieces.split_last()?;
        if let ([Some((0, piece))], 0) = (pieces, straight)
            && piece.len() == size
        {
            return Some(piece.clone());
        }
        // Everything has to follow each other without a gap, except for the one that is missing.
        let mut ranges = Vec::with_capacity(pieces.len());
        let mut end = straight;
        for (place, piece) in pieces.iter().enumerate() {
            let range = if let Some((begin, content)) = piece {
                *begin..begin.checked_add(content.len())?
            } else {
                let next = pieces.get(place + 1);
                let until = next.map_or(Some(size), |next| Some(next.as_ref()?.0));
                end..until?
            };
            if range.start != end || range.end < end {
                return None;
            }
            end = range.end;
            ranges.push(range);
        }
        if end != size {
            return None;
        }
        let mut picture = BytesMut::with_capacity(size);
        picture.extend_from_slice(self.straight.as_deref().unwrap_or_default());
        for (piece, range) in pieces.iter().zip(ranges) {
            if let Some((_, content)) = piece {
                picture.extend_from_slice(content);
                continue;
            }
            // What is left of the spare one without all others is the one that is missing.
            let mut rest = BytesMut::from(&spare.as_ref()?.1[..]);
            let others = pieces.iter().flatten();
            others.for_each(|(_, other)| lay_over(&mut rest, other));
            picture.extend_from_slice(rest.get(..range.len())?);
        }
        Some(picture.freeze())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::control::Subject;
    use crate::id::ConversationId;
    use crate::op::Timestamp;
    use crate::show::Codec;

    const SHOW: Show = Show {
        id: 7,
        conversation: ConversationId::from_bytes([3; 16]),
        since: Timestamp::from_raw(77),
        subject: Subject::Screen,
        has_sound: false,
    };

    fn cut(picture: &Bytes, pieces: &[usize]) -> Option<Cut> {
        let caption = Caption {
            show: SHOW.id,
            number: 9,
            layer: 0,
            base: Some(8),
            is_kept: false,
            is_spare: false,
            time: 12_345,
            width: 1920,
            height: 1080,
            codec: Codec::Av1,
        };
        let owner = Stub::from_bytes([5; 8]);
        Cut::new(owner, caption, picture.clone(), pieces.iter().copied())
    }

    #[test]
    fn slips_survive_the_way() {
        let identity = Identity::generate().unwrap();
        let picture = Bytes::from(vec![1; 100]);
        let cut = cut(&picture, &[30, 50]).unwrap();
        let (straight, content) = cut.straight().unwrap();
        assert_eq!((content.len(), straight.encode().len()), (20, HEAD));
        assert_eq!(Slip::decode(straight.encode()), Some(straight));
        for (place, begin) in [(0, 20), (1, 50), (2, 0)] {
            let (slip, content) = cut.piece(place).unwrap();
            assert_eq!((slip.begin, slip.goes_on), (begin, true));
            let slip = slip.sign(&identity, &SHOW, &content);
            let data = slip.encode();
            assert_eq!(data.len(), HEAD + SIGNATURE);
            assert_eq!(Slip::decode(data), Some(slip));
        }
        assert!(cut.piece(3).is_none());
    }

    #[test]
    fn nobody_can_change_what_they_hand_on() {
        let identity = Identity::generate().unwrap();
        let picture = Bytes::from((0..200).collect::<Vec<u8>>());
        let cut = cut(&picture, &[100, 100]).unwrap();
        let (slip, content) = cut.piece(1).unwrap();
        let signed = slip.sign(&identity, &SHOW, &content);
        let owner = identity.peer();
        let handed = Slip::decode(signed.handed_on().encode()).unwrap();
        assert!(!handed.goes_on && handed.is_genuine(&owner, &SHOW, &content));
        assert!(!slip.is_genuine(&owner, &SHOW, &content));
        assert!(!handed.is_genuine(&owner, &SHOW, &content[1..]));
        let elsewhere = Show {
            since: Timestamp::from_raw(78),
            ..SHOW
        };
        assert!(!handed.is_genuine(&owner, &elsewhere, &content));
        let moved = Slip {
            begin: 0,
            place: Place::Piece(0),
            ..handed
        };
        assert!(!moved.is_genuine(&owner, &SHOW, &content));
        let mut later = handed;
        later.cutting.caption.number += 1;
        assert!(!later.is_genuine(&owner, &SHOW, &content));
        let somebody = Identity::generate().unwrap();
        assert!(!handed.is_genuine(&somebody.peer(), &SHOW, &content));
    }

    #[test]
    fn pieces_that_do_not_fit_are_no_picture() {
        let picture = Bytes::from(vec![1; 100]);
        assert!(cut(&picture, &[]).is_none());
        assert!(cut(&picture, &[60, 60]).is_none());
        assert!(cut(&picture, &[usize::MAX, 2]).is_none());
        assert!(cut(&picture, &[1; PIECES + 1]).is_none());
        let whole = cut(&picture, &[60, 40]).unwrap();
        let mut puzzle = Puzzle::new(*whole.cutting());
        let (slip, content) = whole.piece(0).unwrap();
        // Somebody claims that it begins elsewhere.
        assert!(puzzle.add(&Slip { begin: 10, ..slip }, content.clone()));
        assert!(!puzzle.add(&slip, content), "that place is taken");
        let (slip, content) = whole.piece(1).unwrap();
        assert!(puzzle.add(&slip, content));
        assert!(puzzle.is_complete());
        assert_eq!(puzzle.solve(), None);
        // A piece of another picture.
        let other = cut(&picture, &[50, 30, 20]).unwrap();
        let (slip, content) = other.piece(0).unwrap();
        assert!(!Puzzle::new(*whole.cutting()).add(&slip, content));
    }

    proptest! {
        #[test]
        fn any_piece_can_take_the_place_of_another_one(
            straight in 0_usize..50,
            pieces in prop::collection::vec(0_usize..80, 1..=PIECES),
            missing in any::<prop::sample::Index>(),
            order in any::<u64>(),
        ) {
            let size = straight + pieces.iter().sum::<usize>();
            let bytes = (0..size).map(|place| (place * 31 + order as usize % 251) as u8);
            let picture: Bytes = bytes.collect::<Vec<u8>>().into();
            let Some(cut) = cut(&picture, &pieces) else {
                prop_assert_eq!(straight, size);
                return Ok(());
            };
            let missing = missing.index(pieces.len() + 1);
            let mut puzzle = Puzzle::new(*cut.cutting());
            let mut places: Vec<_> = (0..=pieces.len()).collect();
            places.rotate_left(order as usize % (pieces.len() + 1));
            for place in places.into_iter().filter(|place| *place != missing) {
                prop_assert!(!puzzle.is_complete());
                prop_assert_eq!(puzzle.solve(), None);
                let (slip, content) = cut.piece(place).unwrap();
                prop_assert!(puzzle.add(&slip, content.clone()));
                prop_assert!(!puzzle.add(&slip, content));
            }
            prop_assert_eq!(puzzle.missing(), 1 << missing);
            if let Some((slip, content)) = cut.straight() {
                prop_assert!(!puzzle.is_complete());
                prop_assert!(puzzle.add(&slip, content));
            }
            prop_assert_eq!(puzzle.solve(), Some(picture));
        }

        #[test]
        fn damage_never_panics(
            data in prop::collection::vec(any::<u8>(), 0..130),
            content in prop::collection::vec(any::<u8>(), 0..40),
            changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..6),
        ) {
            let _ = Slip::decode(data.into());
            let picture = Bytes::from(vec![9; 90]);
            let cut = cut(&picture, &[30, 30, 20]).unwrap();
            let mut puzzle = Puzzle::new(*cut.cutting());
            for place in 0..4 {
                let (slip, mut piece) = cut.piece(place).unwrap();
                let mut label = slip.encode().to_vec();
                for (place, byte) in &changes {
                    let place = place.index(label.len());
                    label[place] = *byte;
                }
                if place == 2 {
                    piece = content.clone().into();
                }
                if let Some(slip) = Slip::decode(label.into()) {
                    puzzle.add(&slip, piece.clone());
                    let mut own = Puzzle::new(slip.cutting);
                    own.add(&slip, piece);
                    let _ = own.solve();
                }
                if let Some(picture) = puzzle.solve() {
                    prop_assert_eq!(picture.len(), 90);
                }
            }
        }
    }
}
