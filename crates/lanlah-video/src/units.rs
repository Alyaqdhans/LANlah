//! The units that a picture in H.264 or HEVC consists of.
//!
//! On the way to others, every unit begins with a mark: 0, 0, 1. macOS writes down how
//! long it is instead.

#[cfg(any(windows, target_os = "macos", test))]
use crate::format::Format;

/// Stands before every unit.
#[cfg(any(target_os = "macos", test))]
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
#[cfg(any(target_os = "macos", test))]
pub(crate) fn add_marked(picture: &mut Vec<u8>, unit: &[u8]) {
    picture.extend(MARK);
    picture.extend(unit);
}

/// Adds a unit with its length.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn add_measured(picture: &mut Vec<u8>, unit: &[u8]) {
    picture.extend((unit.len() as u32).to_be_bytes());
    picture.extend(unit);
}

/// All units of a picture in which each of them begins with its length, in as many
/// bytes as `head` says.
#[cfg(any(target_os = "macos", test))]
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

/// Whether no other picture builds on one that consists of these units, as far as they say so.
#[cfg(any(windows, target_os = "macos", test))]
pub(crate) fn is_spare<'a>(format: Format, units: impl IntoIterator<Item = &'a [u8]>) -> bool {
    let mut units = units.into_iter().filter_map(|unit| unit.first());
    units
        .find_map(|first| match format {
            // Those with a picture have the types 1 to 5, and two bits say how much depends on them.
            Format::H264 => (1..=5)
                .contains(&(first & 31))
                .then_some(matches!(first >> 5 & 3, 0)),
            // Those with a picture have the types 0 to 31. On the even ones up to 14, only pictures
            // of a higher layer could build, and there never is any.
            Format::Hevc => {
                let kind = first >> 1 & 63;
                (kind < 32).then_some(kind <= 14 && kind % 2 == 0)
            }
            Format::Av1 => None,
        })
        .unwrap_or(false)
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
    fn spare_pictures_say_so() {
        let is_spare = |format, unit: &[u8]| {
            // Something else stands before the picture.
            let mark = if format == Format::Hevc { 35 << 1 } else { 9 };
            is_spare(format, [&[mark, 1][..], unit])
        };
        // As the encoders of an Intel adapter make them.
        assert!(is_spare(Format::H264, &[0x01, 1]) && !is_spare(Format::H264, &[0x41, 1]));
        assert!(!is_spare(Format::H264, &[0x65, 1]));
        assert!(is_spare(Format::Hevc, &[2 << 1, 2]) && !is_spare(Format::Hevc, &[1 << 1, 1]));
        assert!(!is_spare(Format::Hevc, &[19 << 1, 1]) && !is_spare(Format::Hevc, &[]));
        assert!(!is_spare(Format::Av1, &[0x32, 1]));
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
