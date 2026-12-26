//! The units that a picture in H.264 or HEVC consists of.
//!
//! On the way to others, every unit begins with a mark: 0, 0, 1. macOS writes down how
//! long it is instead.

/// Stands before every unit.
const MARK: [u8; 4] = [0, 0, 0, 1];

/// All units of a picture, without the marks between them.
pub(crate) fn units(data: &[u8]) -> Vec<&[u8]> {
    let mut found = Vec::new();
    let mut start = None;
    let mut place = 0;
    while let Some(distance) = data[place..].windows(3).position(|b| b == [0, 0, 1]) {
        let mark = place + distance;
        if let Some(start) = start {
            found.push(without_zeros(&data[start..mark]));
        }
        start = Some(mark + 3);
        place = mark + 3;
    }
    found.extend(start.map(|start| &data[start..]));
    found.retain(|unit| !unit.is_empty());
    found
}

/// No unit ends with a zero, so those belong to the next mark.
fn without_zeros(data: &[u8]) -> &[u8] {
    let last = data.iter().rposition(|byte| *byte != 0);
    &data[..last.map_or(0, |last| last + 1)]
}

/// Adds a unit with a mark.
pub(crate) fn add_marked(picture: &mut Vec<u8>, unit: &[u8]) {
    picture.extend(MARK);
    picture.extend(unit);
}

/// Adds a unit with its length.
pub(crate) fn add_measured(picture: &mut Vec<u8>, unit: &[u8]) {
    picture.extend((unit.len() as u32).to_be_bytes());
    picture.extend(unit);
}

/// All units of a picture in which each of them begins with its length, in as many
/// bytes as `head` says.
pub(crate) fn measured_units(mut data: &[u8], head: usize) -> Vec<&[u8]> {
    let mut found = Vec::new();
    while data.len() > head {
        let (length, rest) = data.split_at(head);
        let length = length
            .iter()
            .fold(0, |sum, byte| sum << 8 | usize::from(*byte));
        let (unit, rest) = rest.split_at(length.min(rest.len()));
        found.push(unit);
        data = rest;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_can_be_taken_apart_and_put_together() {
        let parts: [&[u8]; 3] = [&[0x67, 1, 2], &[0x68, 0, 3], &[0x65, 0, 0, 3, 1, 255]];
        let (mut marked, mut measured) = (Vec::new(), Vec::new());
        for unit in parts {
            add_marked(&mut marked, unit);
            add_measured(&mut measured, unit);
        }
        assert_eq!(units(&marked), parts);
        assert_eq!(measured_units(&measured, 4), parts);
        // Short marks are fine as well.
        let short = [&[0, 0, 1, 9, 16][..], &[0, 0, 1, 0x65, 7]].concat();
        assert_eq!(units(&short), [&[9, 16][..], &[0x65, 7]]);
    }

    #[test]
    fn nonsense_does_no_harm() {
        for data in [&[][..], &[0], &[0, 0, 1], &[0, 0, 1, 0, 0, 1], &[5; 9]] {
            assert_eq!(units(data).len(), 0, "{data:?}");
        }
        assert_eq!(measured_units(&[0, 0, 0, 9, 1, 2], 4), [&[1, 2]]);
        assert_eq!(measured_units(&[0, 0, 0], 4).len(), 0);
    }
}
