//! A line that stands for all of a file, from its first part to its last one.
//!
//! It is solid where parts are there and faint where they are missing, so everybody's line
//! looks different until all of them have everything.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{mouse, renderer};
use iced::{Color, Length, Point, Rectangle, Size, Theme};
use lanlah_engine::wire::file::Held;

use super::wire::{Path, Pen, THIN, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// Nothing that is there is too small to be seen.
const LEAST: f32 = 1.5;

/// A stretch of a file, from 0 to 1.
type Stretch = (f32, f32);

/// The parts of a file as a line.
pub(crate) struct Parts {
    here: Vec<Stretch>,
    moving: Vec<Stretch>,
    rtl: bool,
    solid: Color,
    accent: Color,
    faint: Color,
}

/// Where rows of parts are in a file that has so many of them.
fn stretches(rows: &[(u64, u64)], parts: u64) -> Vec<Stretch> {
    let parts = parts.max(1) as f64;
    let share = |part: u64| (part as f64 / parts).min(1.0) as f32;
    let rows = rows.iter();
    rows.map(|(first, count)| (share(*first), share(first.saturating_add(*count))))
        .collect()
}

/// Which share of a file somebody has.
pub(crate) fn share(held: &Held, parts: Option<u64>) -> f32 {
    match (held, parts) {
        (Held::Everything, _) => 1.0,
        (Held::Rows(rows), Some(parts)) => {
            let count: u64 = rows.iter().map(|(_, count)| count).sum();
            (count as f64 / parts.max(1) as f64).min(1.0) as f32
        }
        // Nothing, or nobody knows of how many.
        _ => 0.0,
    }
}

impl Parts {
    /// What somebody has of a file with so many parts, and what is moving at the moment.
    pub(crate) fn new(ui: &Ui, held: &Held, moving: &[(u64, u64)], parts: Option<u64>) -> Self {
        let parts = parts.unwrap_or(0);
        let here = match held {
            Held::Nothing => Vec::new(),
            Held::Everything => vec![(0.0, 1.0)],
            Held::Rows(rows) => stretches(rows, parts),
        };
        Self {
            here,
            moving: stretches(moving, parts),
            rtl: ui.rtl(),
            solid: ui.colors.muted,
            accent: ui.colors.line,
            faint: ui.colors.faint,
        }
    }

    /// Draws what is there in the colour of the line, as below everything that is here.
    pub(crate) const fn own(mut self) -> Self {
        self.solid = self.accent;
        self
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Parts {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        Node::new(Size::new(limits.max().width, WIDTH))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let y = bounds.y + bounds.height / 2.0;
        let mut pen = Pen::new();
        let mut line = |(from, to): Stretch, width: f32, color| {
            let (from, to) = (from * bounds.width, to * bounds.width);
            let short = (LEAST - (to - from)).max(0.0) / 2.0;
            let (from, to) = (from - short, to + short);
            let place = |x: f32| {
                let x = x.clamp(0.0, bounds.width);
                let x = if self.rtl { bounds.width - x } else { x };
                Point::new(bounds.x + x, y)
            };
            let path = Path::through(&[place(from), place(to)], 0.0);
            pen.strip(&path, width, color);
        };
        line((0.0, 1.0), 1.0, self.faint);
        for stretch in &self.here {
            line(*stretch, WIDTH, self.solid);
        }
        for stretch in &self.moving {
            line(*stretch, THIN, self.accent);
        }
        pen.finish(renderer, *viewport);
    }
}

impl<'a, Message: 'a> From<Parts> for Element<'a, Message> {
    fn from(parts: Parts) -> Self {
        Self::new(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_has_its_place() {
        assert_eq!(
            stretches(&[(0, 5), (15, 5)], 20),
            [(0.0, 0.25), (0.75, 1.0)]
        );
        // Whoever says that they have more than there is has everything until the end.
        assert_eq!(stretches(&[(10, u64::MAX)], 20), [(0.5, 1.0)]);
        assert_eq!(stretches(&[(0, 0)], 0), [(0.0, 0.0)]);
    }

    #[test]
    fn everybody_has_a_share() {
        let rows = Held::Rows(vec![(0, 5), (15, 5)]);
        assert!((share(&rows, Some(20)) - 0.5).abs() < 1e-6);
        assert!(share(&rows, None) <= 0.0);
        assert!(share(&Held::Everything, None) >= 1.0);
        assert!(share(&Held::Nothing, Some(20)) <= 0.0);
    }
}
