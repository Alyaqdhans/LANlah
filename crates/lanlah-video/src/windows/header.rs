//! Makes sure that a picture that stands alone says how it has to be decoded.
//!
//! Encoders describe their pictures once in the beginning, and some never repeat
//! it. Whoever begins to watch later would not understand anything.

use std::ops::Range;

use crate::format::Format;

/// What a part of an encoded picture is good for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// Marks the beginning.
    Mark,
    /// Describes the pictures.
    Description,
    /// Can be left out.
    Extra,
    /// Belongs to the picture itself.
    Picture,
}

/// Remembers the description.
pub(super) struct Header {
    format: Format,
    known: Vec<u8>,
}

impl Header {
    /// `known` is what the encoder says about itself, if it does.
    pub(super) const fn new(format: Format, known: Vec<u8>) -> Self {
        Self { format, known }
    }

    /// The encoder has something new to say about itself.
    pub(super) fn learn(&mut self, known: Vec<u8>) {
        // For AV1, this is something else than what belongs into a picture.
        if self.format != Format::Av1 && !known.is_empty() {
            self.known = known;
        }
    }

    /// Returns a picture that stands alone, together with its description.
    pub(super) fn complete(&mut self, data: &[u8]) -> Vec<u8> {
        let mut mark = 0;
        let mut found = Vec::new();
        for (part, place) in parts(self.format, data) {
            match part {
                Part::Mark => mark = place.end,
                Part::Description => found.extend_from_slice(&data[place]),
                Part::Extra => {}
                Part::Picture => break,
            }
        }
        if found.is_empty() {
            return [&data[..mark], &self.known, &data[mark..]].concat();
        }
        self.known = found;
        data.to_vec()
    }
}

/// Everything that a picture consists of.
fn parts(format: Format, data: &[u8]) -> Vec<(Part, Range<usize>)> {
    match format {
        Format::Av1 => numbered_parts(data),
        Format::Hevc => marked_parts(data, |first| match first >> 1 & 0x3f {
            35 => Part::Mark,
            32..=34 => Part::Description,
            39 | 40 => Part::Extra,
            _ => Part::Picture,
        }),
        Format::H264 => marked_parts(data, |first| match first & 0x1f {
            9 => Part::Mark,
            7 | 8 => Part::Description,
            6 => Part::Extra,
            _ => Part::Picture,
        }),
    }
}

/// In H.264 and HEVC, every part begins with 0, 0, 1, often with one more zero.
fn marked_parts(data: &[u8], kind: fn(u8) -> Part) -> Vec<(Part, Range<usize>)> {
    let mut parts: Vec<(Part, Range<usize>)> = Vec::new();
    let mut place = 0;
    while let Some(distance) = data[place..].windows(3).position(|b| b == [0, 0, 1]) {
        let (mark, first) = (place + distance, place + distance + 3);
        let start = if mark > 0 && data[mark - 1] == 0 {
            mark - 1
        } else {
            mark
        };
        if let Some((_, last)) = parts.last_mut() {
            last.end = start;
        }
        let Some(kind) = data.get(first).map(|first| kind(*first)) else {
            break;
        };
        parts.push((kind, start..data.len()));
        if kind == Part::Picture {
            // Nothing that matters comes after that, and it can be long.
            break;
        }
        place = first;
    }
    parts
}

/// In AV1, every part says how long it is.
fn numbered_parts(data: &[u8]) -> Vec<(Part, Range<usize>)> {
    let mut parts = Vec::new();
    let mut start = 0;
    while let Some(first) = data.get(start) {
        let (has_extension, has_length) = (first & 4 != 0, first & 2 != 0);
        let mut place = start + 1 + usize::from(has_extension);
        let mut length = 0;
        let mut shift = 0;
        while has_length && shift < 56 {
            let Some(byte) = data.get(place) else {
                return parts;
            };
            length |= usize::from(byte & 0x7f) << shift;
            shift += 7;
            place += 1;
            if byte & 0x80 == 0 {
                break;
            }
        }
        let end = if has_length {
            place.saturating_add(length)
        } else {
            data.len()
        };
        if end > data.len() {
            return parts;
        }
        let kind = match first >> 3 & 0xf {
            2 => Part::Mark,
            1 => Part::Description,
            5 | 15 => Part::Extra,
            _ => Part::Picture,
        };
        parts.push((kind, start..end));
        start = end;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_are_added_where_they_are_missing() {
        // A mark, two descriptions, and the picture.
        let whole = [
            &[0, 0, 0, 1, 9, 16][..],
            &[0, 0, 0, 1, 0x67, 100, 1],
            &[0, 0, 1, 0x68, 5],
            &[0, 0, 1, 0x65, 1, 2, 3],
        ]
        .concat();
        let mut header = Header::new(Format::H264, Vec::new());
        assert_eq!(header.complete(&whole), whole);
        let short = [&[0, 0, 0, 1, 9, 16][..], &[0, 0, 1, 0x65, 9]].concat();
        let complete = [
            &[0, 0, 0, 1, 9, 16][..],
            &[0, 0, 0, 1, 0x67, 100, 1],
            &[0, 0, 1, 0x68, 5],
            &[0, 0, 1, 0x65, 9],
        ]
        .concat();
        assert_eq!(header.complete(&short), complete);
        // Without a mark, the description comes first.
        let mut header = Header::new(Format::Hevc, Vec::new());
        header.learn(vec![0, 0, 1, 0x42, 7]);
        let picture = [0, 0, 1, 0x26, 9];
        assert_eq!(
            header.complete(&picture),
            [0, 0, 1, 0x42, 7, 0, 0, 1, 0x26, 9]
        );
    }

    #[test]
    fn av1_is_understood_as_well() {
        let (mark, description, picture) = ([0x12, 0], [0x0a, 2, 8, 8], [0x32, 3, 1, 2, 3]);
        let whole = [&mark[..], &description, &picture].concat();
        let mut header = Header::new(Format::Av1, Vec::new());
        header.learn(vec![1, 2, 3]);
        assert_eq!(header.complete(&whole), whole);
        let short = [&mark[..], &picture].concat();
        assert_eq!(header.complete(&short), whole);
    }

    #[test]
    fn nonsense_is_left_alone() {
        for format in Format::ALL {
            let mut header = Header::new(format, Vec::new());
            for data in [&[][..], &[0], &[0, 0, 1], &[0x0a, 0xff, 0xff], &[0xff; 20]] {
                assert_eq!(header.complete(data), data);
            }
        }
    }
}
