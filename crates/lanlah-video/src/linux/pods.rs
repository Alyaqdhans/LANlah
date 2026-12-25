//! The way `PipeWire` writes down values, which it calls pods.
//!
//! Every value begins with its length and its kind, and is filled up to a multiple
//! of eight bytes. An object has properties with numbers instead of names. All of
//! them come from the headers of `PipeWire`, where they never change.

use crate::picture::Size;

/// A description of pictures.
pub(super) const FORMAT: u32 = 0x4_0003;
/// A description of the memory for them.
pub(super) const BUFFERS: u32 = 0x4_0004;
/// Something else that comes with every picture.
pub(super) const META: u32 = 0x4_0005;

const ID: u32 = 3;
const INT: u32 = 4;
const RECTANGLE: u32 = 10;
const FRACTION: u32 = 11;
const OBJECT: u32 = 15;
const CHOICE: u32 = 19;

/// Whatever a property can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Value {
    Id(u32),
    Int(i32),
    Rectangle(Size),
    Fraction(u32, u32),
}

/// What somebody can agree to.
#[derive(Clone, Debug)]
pub(super) enum Wish {
    /// Exactly this.
    Only(Value),
    /// The first one, or anything between the other two.
    Between([Value; 3]),
    /// One of these. The first one is preferred.
    Among(Vec<Value>),
    /// Any of these bits.
    Bits(i32),
}

/// A value the way `PipeWire` wants it, at an address that it can work with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pod(Vec<u64>);

impl Pod {
    /// Describes something. Every property has a number.
    pub(super) fn object(kind: u32, id: u32, properties: &[(u32, Wish)]) -> Self {
        let mut body = numbers([kind, id]);
        for (key, wish) in properties {
            body.extend(numbers([*key, 0]));
            write(&mut body, wish);
        }
        let mut data = numbers([body.len() as u32, OBJECT]);
        data.extend(body);
        let (words, _) = data.as_chunks::<8>();
        Self(words.iter().map(|word| u64::from_le_bytes(*word)).collect())
    }

    pub(super) fn as_ptr(&self) -> *const std::ffi::c_void {
        self.0.as_ptr().cast()
    }

    #[cfg(test)]
    fn bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|word| word.to_le_bytes()).collect()
    }
}

fn numbers<const COUNT: usize>(numbers: [u32; COUNT]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

impl Value {
    const fn kind(self) -> u32 {
        match self {
            Self::Id(_) => ID,
            Self::Int(_) => INT,
            Self::Rectangle(_) => RECTANGLE,
            Self::Fraction(..) => FRACTION,
        }
    }

    fn body(self) -> Vec<u8> {
        match self {
            Self::Id(number) => numbers([number]),
            Self::Int(number) => numbers([number.cast_unsigned()]),
            Self::Rectangle(size) => numbers([size.width, size.height]),
            Self::Fraction(above, below) => numbers([above, below]),
        }
    }

    fn read(kind: u32, body: &[u8]) -> Option<Self> {
        Some(match kind {
            ID => Self::Id(number(body, 0)?),
            INT => Self::Int(number(body, 0)?.cast_signed()),
            RECTANGLE => Self::Rectangle(Size::new(number(body, 0)?, number(body, 4)?)),
            FRACTION => Self::Fraction(number(body, 0)?, number(body, 4)?),
            _ => return None,
        })
    }
}

fn write(data: &mut Vec<u8>, wish: &Wish) {
    let (way, values) = match wish {
        Wish::Only(value) => {
            let body = value.body();
            data.extend(numbers([body.len() as u32, value.kind()]));
            data.extend(body);
            data.resize(data.len().next_multiple_of(8), 0);
            return;
        }
        Wish::Between(values) => (1, values.to_vec()),
        // The preferred one is not one of the choices by itself.
        Wish::Among(values) => (3, values.iter().take(1).chain(values).copied().collect()),
        Wish::Bits(bits) => (4, vec![Value::Int(*bits)]),
    };
    let kind = values.first().map_or(INT, |value| value.kind());
    let bodies: Vec<_> = values.into_iter().map(Value::body).collect();
    let own = bodies.first().map_or(4, Vec::len);
    data.extend(numbers([(16 + own * bodies.len()) as u32, CHOICE]));
    data.extend(numbers([way, 0, own as u32, kind]));
    data.extend(bodies.concat());
    data.resize(data.len().next_multiple_of(8), 0);
}

fn number(data: &[u8], place: usize) -> Option<u32> {
    let bytes = data.get(place..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes))
}

/// The properties of an object that was agreed on. Whatever is not known here is
/// left out.
pub(super) fn properties(pod: &[u8]) -> Vec<(u32, Value)> {
    let mut found = Vec::new();
    if number(pod, 4) != Some(OBJECT) {
        return found;
    }
    // The length, the kind, and then the kind and the number of the object.
    let mut rest = pod.get(16..).unwrap_or_default();
    while let (Some(key), Some(length), Some(kind)) =
        (number(rest, 0), number(rest, 8), number(rest, 12))
    {
        let Some(body) = rest.get(16..).and_then(|rest| rest.get(..length as usize)) else {
            break;
        };
        let value = if kind == CHOICE {
            // Where there is nothing left to choose, the first value counts.
            let kind = number(body, 12);
            kind.and_then(|kind| Value::read(kind, body.get(16..)?))
        } else {
            Value::read(kind, body)
        };
        found.extend(value.map(|value| (key, value)));
        let next = 16 + (length as usize).next_multiple_of(8);
        rest = rest.get(next..).unwrap_or_default();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_looks_like_in_the_headers() {
        let pod = Pod::object(
            FORMAT,
            3,
            &[
                (1, Wish::Only(Value::Id(2))),
                (7, Wish::Among(vec![Value::Id(8), Value::Id(12)])),
            ],
        );
        let expected = numbers([
            // The object, and its first property.
            80, 15, FORMAT, 3, 1, 0, 4, 3, 2, 0,
            // One of two, with the preferred one in front.
            7, 0, 28, 19, 3, 0, 4, 3, 8, 8, 12, 0,
        ]);
        assert_eq!(pod.bytes(), expected);
        assert_eq!(expected.len(), 88);
    }

    #[test]
    fn what_was_agreed_on_can_be_read() {
        let size = Size::new(1920, 1080);
        let rate = [(0, 1), (0, 1), (60, 1)].map(|(a, b)| Value::Fraction(a, b));
        let pod = Pod::object(
            FORMAT,
            4,
            &[
                (1, Wish::Only(Value::Id(2))),
                (3, Wish::Only(Value::Rectangle(size))),
                (4, Wish::Between(rate)),
                (5, Wish::Bits(6)),
            ],
        );
        let expected = [
            (1, Value::Id(2)),
            (3, Value::Rectangle(size)),
            (4, Value::Fraction(0, 1)),
            (5, Value::Int(6)),
        ];
        assert_eq!(properties(&pod.bytes()), expected);
        // Damage does no harm.
        let bytes = pod.bytes();
        for length in 0..bytes.len() {
            properties(&bytes[..length]);
            let mut damaged = bytes.clone();
            damaged[length] ^= 0xff;
            properties(&damaged);
        }
    }
}
