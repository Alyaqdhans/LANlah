//! A piece of the line that rings.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::time::Instant;
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, window};

use super::motion::{is_allowed, keep_swinging};
use super::wire::{Path, Pen, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// How far it swings to each side.
const SWAY: f32 = 7.0;
/// Height of the area it needs.
const HEIGHT: f32 = 2.0 * SWAY + WIDTH;

/// A line across the whole width that swings below somebody who is calling, in
/// time with the tune.
pub(crate) struct Bowstring {
    /// The part that swings, from the side where reading starts.
    from: f32,
    to: f32,
    rtl: bool,
    color: Color,
}

impl Bowstring {
    /// Where the line is while it rests, from the top.
    pub(crate) const MIDDLE: f32 = HEIGHT / 2.0;

    /// Swings between two distances from the side where reading starts.
    pub(crate) const fn new(ui: &Ui, from: f32, to: f32) -> Self {
        Self {
            from,
            to,
            rtl: ui.rtl(),
            color: ui.colors.line,
        }
    }
}

/// What a string plays while somebody has not answered yet. The times are those
/// of the sounds one hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tune {
    /// Somebody is calling.
    Ring,
    /// Somebody is being called.
    Wait,
}

impl Tune {
    /// When the string is plucked, how long that can be seen, and when
    /// everything begins again, in seconds.
    const fn score(self) -> (&'static [f32], f32, f32) {
        match self {
            Self::Ring => (&[0.0, 0.16, 0.32, 0.48, 0.64, 0.96, 1.12], 0.3, 3.2),
            Self::Wait => (&[0.0], 0.5, 2.6),
        }
    }

    /// How far the string swings some time after the tune began, from 0 to 1.
    pub(crate) fn strength(self, seconds: f32) -> f32 {
        if !is_allowed() {
            // It still differs from a line on which nothing happens.
            return 0.6;
        }
        let (plucks, fade, again) = self.score();
        let now = seconds % again;
        plucks
            .iter()
            .filter(|pluck| **pluck <= now)
            .map(|pluck| (-(now - pluck) / fade).exp())
            .fold(0.0, f32::max)
    }
}

#[derive(Default)]
struct State {
    began: Option<Instant>,
    strength: f32,
}

impl<Message> Widget<Message, Theme, Renderer> for Bowstring {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(HEIGHT))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Length::Fill, HEIGHT)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let began = *state.began.get_or_insert(*now);
            let seconds = now.saturating_duration_since(began).as_secs_f32();
            state.strength = Tune::Ring.strength(seconds);
            if is_allowed() {
                keep_swinging(shell, *now);
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let sway = tree.state.downcast_ref::<State>().strength * SWAY;
        let bounds = layout.bounds();
        let y = bounds.y + bounds.height / 2.0;
        let place = |x: f32| {
            let x = if self.rtl { bounds.width - x } else { x };
            Point::new(bounds.x + x, y)
        };
        let mut pen = Pen::new();
        let mut straight = |from: f32, to: f32| {
            let path = Path::through(&[place(from), place(to)], 0.0);
            pen.strip(&path, WIDTH, self.color);
        };
        straight(0.0, self.from);
        straight(self.to, bounds.width);
        pen.swing(place(self.from), place(self.to), sway, WIDTH, self.color);
        pen.finish(renderer, *viewport);
    }
}

impl<'a, Message: 'a> From<Bowstring> for Element<'a, Message> {
    fn from(string: Bowstring) -> Self {
        Self::new(string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_the_tune() {
        for tune in [Tune::Ring, Tune::Wait] {
            let (plucks, _, again) = tune.score();
            for pluck in plucks {
                assert!(tune.strength(pluck + 0.001) > 0.99, "{tune:?} {pluck}");
            }
            assert!(tune.strength(again - 0.05) < 0.02, "{tune:?} rests");
            assert!(tune.strength(again + 0.001) > 0.99, "{tune:?} begins again");
        }
    }
}
