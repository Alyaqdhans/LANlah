//! Helpers for text that mixes writing directions.
//!
//! In a line with Arabic and English, what follows in the text is not always
//! next to it on screen: a selection can be several rectangles, and the end of
//! the text can be in the middle of the line. The editor of `cosmic-text`
//! assumes otherwise, so everything about positions is worked out here.

use std::ops::Range;

use iced::Point;
use iced::advanced::graphics::text::{cosmic_text, font_system};
use iced::advanced::mouse::click;
use unicode_segmentation::UnicodeSegmentation;

use cosmic_text::{
    Action, Affinity, Align, Buffer, BufferLine, Cursor, Edit, Editor, FontSystem, LayoutRun,
    Motion, Selection,
};

use super::{format, markup};

/// Borrows the fonts, which all text in the application shares.
pub(super) fn with_fonts<T>(work: impl FnOnce(&mut FontSystem) -> T) -> T {
    // Tests begin somewhere in the middle.
    #[cfg(test)]
    super::fonts::install();
    with_raw_fonts(work)
}

/// The same before our own fonts are there.
pub(super) fn with_raw_fonts<T>(work: impl FnOnce(&mut FontSystem) -> T) -> T {
    let mut fonts = font_system()
        .write()
        .expect("no thread panics while shaping text");
    work(fonts.raw())
}

/// What the pointer does to a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pointing {
    /// Puts the caret somewhere.
    Caret,
    /// Selects a word.
    Word,
    /// Selects a line.
    Line,
    /// Selects everything up to here.
    Extend,
}

impl From<click::Kind> for Pointing {
    fn from(kind: click::Kind) -> Self {
        match kind {
            click::Kind::Single => Self::Caret,
            click::Kind::Double => Self::Word,
            click::Kind::Triple => Self::Line,
        }
    }
}

/// Moves the caret to a point relative to the text.
pub(super) fn point(editor: &mut Editor<'_>, pointing: Pointing, at: Point) {
    let Some(cursor) = editor.with_buffer(|buffer| hit(buffer, at)) else {
        return;
    };
    match pointing {
        Pointing::Caret => editor.set_selection(Selection::None),
        Pointing::Word => editor.set_selection(Selection::Word(cursor)),
        Pointing::Line => editor.set_selection(Selection::Line(cursor)),
        Pointing::Extend if editor.selection() == Selection::None => {
            editor.set_selection(Selection::Normal(editor.cursor()));
        }
        Pointing::Extend => {}
    }
    editor.set_cursor(cursor);
}

/// Moves the caret with the keyboard. `goal` is the distance from the left that
/// it tries to keep while it goes from line to line; `blank` is where it stands
/// in an empty line.
pub(super) fn travel(
    editor: &mut Editor<'_>,
    fonts: &mut FontSystem,
    motion: Motion,
    goal: &mut Option<f32>,
    blank: f32,
) {
    let cursor = editor.cursor();
    let goes_between_lines = matches!(motion, Motion::Up | Motion::Down);
    if !goes_between_lines {
        *goal = None;
    }
    let target = editor.with_buffer(|buffer| {
        let (run, x) = line_of(buffer, cursor, blank)?;
        match motion {
            Motion::Home => Some(first(&run)),
            Motion::End => Some(last(&run)),
            Motion::Up | Motion::Down => {
                let x = *goal.get_or_insert(x);
                let middle = run.line_height / 2.0;
                let step = if motion == Motion::Up {
                    -middle
                } else {
                    run.line_height + middle
                };
                let y = run.line_top + step;
                let bottom = buffer.layout_runs().last()?;
                if y < 0.0 {
                    Some(Cursor::new(0, 0))
                } else if y > bottom.line_top + bottom.line_height {
                    Some(last(&bottom))
                } else {
                    hit(buffer, Point::new(x, y))
                }
            }
            _ => None,
        }
    });
    match target {
        Some(target) => editor.set_cursor(target),
        None => editor.action(fonts, Action::Motion(motion)),
    }
}

/// Where the caret stands: its distance from the left and the top of its line.
pub(super) fn caret(buffer: &Buffer, cursor: Cursor, blank: f32) -> Option<Point> {
    line_of(buffer, cursor, blank).map(|(run, x)| Point::new(x, run.line_top))
}

/// The displayed line with the caret, and the distance of the caret from its
/// left side.
///
/// Where the direction changes and where a line is wrapped, a place in the text
/// has two places on screen: behind what precedes it and ahead of what follows.
fn line_of(buffer: &Buffer, cursor: Cursor, blank: f32) -> Option<(LayoutRun<'_>, f32)> {
    let mut second_choice = None;
    for run in buffer.layout_runs().filter(|run| run.line_i == cursor.line) {
        if run.glyphs.is_empty() {
            return Some((run, blank));
        }
        let (mut behind, mut ahead) = (None, None);
        for glyph in run.glyphs {
            let letters = glyph.start..glyph.end;
            if letters.start == cursor.index {
                ahead = Some(sides(&run, &letters, glyph.level.is_rtl()).0);
            }
            if letters.end == cursor.index {
                behind = Some(sides(&run, &letters, glyph.level.is_rtl()).1);
            }
            if letters.start < cursor.index && cursor.index < letters.end {
                let (from, to) = sides(&run, &letters, glyph.level.is_rtl());
                behind = Some(from + (to - from) * share(run.text, &letters, cursor.index));
            }
        }
        let (first, second) = match cursor.affinity {
            Affinity::Before => (behind, ahead),
            Affinity::After => (ahead, behind),
        };
        if let Some(x) = first {
            return Some((run, x));
        }
        if second_choice.is_none() {
            second_choice = second.map(|x| (run, x));
        }
    }
    second_choice
}

/// Where reading the letters of a glyph starts and ends. Marks are glyphs of
/// their own, but belong to the same letters.
fn sides(run: &LayoutRun<'_>, letters: &Range<usize>, is_rtl: bool) -> (f32, f32) {
    let same = run
        .glyphs
        .iter()
        .filter(|g| g.start == letters.start && g.end == letters.end);
    let (left, right) = same.fold((f32::MAX, f32::MIN), |(left, right), glyph| {
        (left.min(glyph.x), right.max(glyph.x + glyph.w))
    });
    if is_rtl { (right, left) } else { (left, right) }
}

/// How much of a glyph lies before an index. Ligatures stand for several letters.
fn share(text: &str, letters: &Range<usize>, index: usize) -> f32 {
    let cluster = text.get(letters.clone()).unwrap_or_default();
    let total = cluster.graphemes(true).count().max(1);
    let before = cluster
        .grapheme_indices(true)
        .filter(|(i, _)| letters.start + i < index)
        .count();
    before as f32 / total as f32
}

/// The place in the text where a displayed line begins.
fn first(run: &LayoutRun<'_>) -> Cursor {
    let index = run
        .glyphs
        .iter()
        .map(|glyph| glyph.start)
        .min()
        .unwrap_or(0);
    Cursor::new_with_affinity(run.line_i, index, Affinity::After)
}

/// The place in the text where a displayed line ends.
fn last(run: &LayoutRun<'_>) -> Cursor {
    let index = run.glyphs.iter().map(|glyph| glyph.end).max().unwrap_or(0);
    Cursor::new_with_affinity(run.line_i, index, Affinity::Before)
}

/// The place in the text that is closest to a point.
fn hit(buffer: &Buffer, at: Point) -> Option<Cursor> {
    let mut found = None;
    for run in buffer.layout_runs() {
        if found.is_some() && at.y < run.line_top {
            break;
        }
        found = Some(run);
    }
    let run = found?;
    let left = run
        .glyphs
        .iter()
        .map(|glyph| glyph.x)
        .fold(f32::MAX, f32::min);
    let right = run
        .glyphs
        .iter()
        .map(|glyph| glyph.x + glyph.w)
        .fold(f32::MIN, f32::max);
    // Next to the text is before or after all of it.
    if at.x <= left {
        return Some(if run.rtl { last(&run) } else { first(&run) });
    }
    if at.x >= right {
        return Some(if run.rtl { first(&run) } else { last(&run) });
    }
    let glyph = run
        .glyphs
        .iter()
        .find(|g| g.w > 0.0 && (g.x..=g.x + g.w).contains(&at.x))?;
    let share = (at.x - glyph.x) / glyph.w;
    let share = if glyph.level.is_rtl() {
        1.0 - share
    } else {
        share
    };
    let cluster = run.text.get(glyph.start..glyph.end)?;
    let letters = cluster.graphemes(true).count().max(1);
    let passed = (share * letters as f32).round() as usize;
    let (index, affinity) = match cluster.grapheme_indices(true).nth(passed) {
        Some((index, _)) => (glyph.start + index, Affinity::After),
        None => (glyph.end, Affinity::Before),
    };
    Some(Cursor::new_with_affinity(run.line_i, index, affinity))
}

/// Lines in which nothing says which way they are read, such as a few emoji or a list that
/// has just begun, start where the ones above them do. `rtl` is for the first one. The mark
/// of a task that is done is a Latin letter, which says nothing about the words behind it.
pub(super) fn align(editor: &mut Editor<'_>, rtl: bool) {
    let mut before = rtl;
    let wanted: Vec<Option<Align>> = editor.with_buffer(|buffer| {
        let lines = buffer.lines.iter().map(BufferLine::text);
        let aligns = lines.map(|line| {
            let laid_out = markup::direction(line);
            before = markup::direction(format::content(line)).unwrap_or(before);
            let is_misplaced = laid_out != Some(true) && !line.is_empty();
            (before && is_misplaced).then_some(Align::Right)
        });
        aligns.collect()
    });
    let is_so = editor.with_buffer(|buffer| {
        let mut lines = buffer.lines.iter().zip(&wanted);
        lines.all(|(line, align)| line.align() == *align)
    });
    // Changing anything makes a new copy, and what has been drawn points to the old one.
    if !is_so {
        editor.with_buffer_mut(|buffer| {
            for (line, align) in buffer.lines.iter_mut().zip(wanted) {
                line.set_align(align);
            }
        });
    }
}

/// Reports from where to where letters are marked in a line, by what their style carries.
pub(super) fn stretches(
    run: &LayoutRun<'_>,
    is_wanted: impl Fn(usize) -> bool,
    mut report: impl FnMut(f32, f32),
) {
    let mut open: Option<(f32, f32)> = None;
    for glyph in run.glyphs {
        let (left, right) = (glyph.x, glyph.x + glyph.w);
        match &mut open {
            Some((from, to)) if is_wanted(glyph.metadata) => {
                *from = from.min(left);
                *to = to.max(right);
            }
            None if is_wanted(glyph.metadata) => open = Some((left, right)),
            _ => {
                if let Some((from, to)) = open.take() {
                    report(from, to - from);
                }
            }
        }
    }
    if let Some((from, to)) = open {
        report(from, to - from);
    }
}

/// Reports the horizontal extents of a selection within one laid out line.
pub(super) fn highlight(
    run: &LayoutRun<'_>,
    start: Cursor,
    end: Cursor,
    mut report: impl FnMut(f32, f32),
) {
    let from = match run.line_i {
        line if line < start.line => return,
        line if line == start.line => start.index,
        _ => 0,
    };
    let to = match run.line_i {
        line if line > end.line => return,
        line if line == end.line => end.index,
        _ => usize::MAX,
    };
    if run.glyphs.is_empty() {
        // Shows that an empty line is part of the selection.
        if run.line_i < end.line {
            report(0.0, 5.0);
        }
        return;
    }
    let mut open: Option<(f32, f32)> = None;
    for glyph in run.glyphs {
        let Some((left, right)) = covered(run.text, glyph, from, to) else {
            if let Some((left, right)) = open.take() {
                report(left, right - left);
            }
            continue;
        };
        open = match open {
            Some((first, last)) if (left - last).abs() < 0.5 => Some((first, right)),
            // Glyphs of right-to-left text come from right to left.
            Some((first, last)) if (right - first).abs() < 0.5 => Some((left, last)),
            Some((first, last)) => {
                report(first, last - first);
                Some((left, right))
            }
            None => Some((left, right)),
        };
    }
    if let Some((left, right)) = open {
        report(left, right - left);
    }
}

/// The part of a glyph that lies in a range of the text. Ligatures stand for
/// several characters and can be covered in part.
fn covered(
    text: &str,
    glyph: &cosmic_text::LayoutGlyph,
    from: usize,
    to: usize,
) -> Option<(f32, f32)> {
    if glyph.end <= from || glyph.start >= to {
        return None;
    }
    if from <= glyph.start && glyph.end <= to {
        return Some((glyph.x, glyph.x + glyph.w));
    }
    let letters = glyph.start..glyph.end;
    let (first, last) = (share(text, &letters, from), share(text, &letters, to));
    Some(if glyph.level.is_rtl() {
        (
            glyph.x + glyph.w * (1.0 - last),
            glyph.x + glyph.w * (1.0 - first),
        )
    } else {
        (glyph.x + glyph.w * first, glyph.x + glyph.w * last)
    })
}

#[cfg(test)]
mod tests {
    use cosmic_text::{Attrs, Metrics, Shaping};

    use super::*;

    /// Lays text out at a width of 400.
    fn laid_out(text: &str) -> Buffer {
        crate::ui::fonts::install();
        with_fonts(|fonts| {
            let mut buffer = Buffer::new(fonts, Metrics::new(14.0, 20.0));
            let attrs = Attrs::new().family(cosmic_text::Family::Name("LANlah Sans"));
            buffer.set_size(fonts, Some(400.0), None);
            buffer.set_text(fonts, text, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            buffer
        })
    }

    fn rectangles(text: &str, from: usize, to: usize) -> Vec<(f32, f32)> {
        let mut found = Vec::new();
        for run in laid_out(text).layout_runs() {
            highlight(&run, Cursor::new(0, from), Cursor::new(0, to), |x, w| {
                found.push((x, w));
            });
        }
        found
    }

    fn at(text: &str, index: usize, affinity: Affinity) -> Point {
        let cursor = Cursor::new_with_affinity(0, index, affinity);
        caret(&laid_out(text), cursor, 0.0).expect("every index has a place")
    }

    #[test]
    fn no_word_is_cut_off_where_the_direction_changes() {
        // Whatever comes last on a line, it has to fit into it.
        let texts = [
            "اكتب إضافتك بلغة Rust أو JavaScript أو Python أو Go أو أي لغة تُترجم إلى WebAssembly.",
            "We wrote السلام عليكم and مرحبًا to everybody عبر الشبكة المحلية without any server.",
            "LANlah يعمل دون خادم (peer-to-peer) على Windows 10 وmacOS وLinux.",
        ];
        for text in texts {
            let mut buffer = laid_out(text);
            for width in (90..700).step_by(3).map(|width| width as f32) {
                with_fonts(|fonts| {
                    buffer.set_size(fonts, Some(width), None);
                    buffer.shape_until_scroll(fonts, false);
                });
                let mut shown = 0;
                for run in buffer.layout_runs() {
                    shown += run.glyphs.len();
                    // A space may hang over the edge, because nobody sees it.
                    let is_seen = |glyph: &&cosmic_text::LayoutGlyph| {
                        !text[glyph.start..glyph.end].trim().is_empty()
                    };
                    for glyph in run.glyphs.iter().filter(is_seen) {
                        let is_inside = glyph.x > -0.1 && glyph.x + glyph.w < width + 0.1;
                        let letter = &text[glyph.start..glyph.end];
                        assert!(is_inside, "{letter:?} at {} of {width}: {text}", glyph.x);
                    }
                }
                assert!(shown > 40, "{shown} at {width}");
            }
        }
    }

    #[test]
    fn the_caret_stays_with_what_was_typed() {
        // English at the end of an Arabic line is on its left, but the caret
        // belongs behind the last letter, which is on the right of the word.
        let text = "السلام مع English";
        let word = rectangles(text, text.len() - "English".len(), text.len())[0];
        let end = at(text, text.len(), Affinity::Before).x;
        assert!(
            (end - (word.0 + word.1)).abs() < 0.5,
            "{end} is not behind {word:?}"
        );
        assert!(end < at(text, 0, Affinity::After).x);

        // The same place in the text, reached from either side.
        let border = text.len() - "English".len();
        let behind_the_space = at(text, border, Affinity::Before).x;
        let ahead_of_the_word = at(text, border, Affinity::After).x;
        assert!((ahead_of_the_word - word.0).abs() < 0.5);
        assert!((behind_the_space - (word.0 + word.1)).abs() < 0.5);
    }

    #[test]
    fn clicking_at_the_caret_leaves_it_there() {
        let texts = [
            "hello world",
            "مرحبًا بالعالم",
            "ملف report جاهز",
            "say مرحبا to all",
            "لا ok 👍🏽 لا",
        ];
        for text in texts {
            let buffer = laid_out(text);
            let ends = text
                .grapheme_indices(true)
                .map(|(i, _)| i)
                .chain([text.len()]);
            for index in ends {
                for affinity in [Affinity::Before, Affinity::After] {
                    let there = at(text, index, affinity);
                    let clicked = hit(&buffer, there + iced::Vector::new(0.0, 10.0)).unwrap();
                    let again = caret(&buffer, clicked, 0.0).unwrap();
                    assert!(
                        (there.x - again.x).abs() < 0.6,
                        "{text:?} at {index}: {there:?} became {again:?} ({clicked:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn clicking_next_to_the_text_goes_to_its_ends() {
        let arabic = "تعال إلى server";
        let buffer = laid_out(arabic);
        let index = |x| hit(&buffer, Point::new(x, 5.0)).unwrap().index;
        assert_eq!(index(0.0), arabic.len());
        assert_eq!(index(399.9), 0);
        let buffer = laid_out("hello");
        assert_eq!(hit(&buffer, Point::new(300.0, 500.0)).unwrap().index, 5);
        assert_eq!(hit(&buffer, Point::new(-5.0, -5.0)).unwrap().index, 0);
    }

    #[test]
    fn one_direction_is_one_rectangle() {
        assert_eq!(rectangles("hello world", 0, 11).len(), 1);
        assert_eq!(
            rectangles("مرحبا بالعالم", 0, "مرحبا بالعالم".len()).len(),
            1
        );
    }

    #[test]
    fn a_selection_across_directions_is_split() {
        // Logically one stretch, but visually on both sides of the English word.
        let text = "ملف report جاهز";
        let from = "مل".len();
        let to = "ملف rep".len();
        assert_eq!(rectangles(text, from, to).len(), 2);
        assert_eq!(rectangles(text, 0, text.len()).len(), 1);
    }

    #[test]
    fn half_a_ligature_is_half_as_wide() {
        // Lam and alef merge into one glyph.
        let whole = rectangles("لا", 0, "لا".len())[0];
        let half = rectangles("لا", 0, "ل".len())[0];
        assert!(
            (half.1 - whole.1 / 2.0).abs() < 0.6,
            "{half:?} of {whole:?}"
        );
        // The first letter is the right half.
        assert!(half.0 > whole.0);
    }
}
