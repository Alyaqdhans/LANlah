//! A bead on a wire that can be moved to any place.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, window};

use super::loudness::Loudness;
use super::motion::{PRESS, Pace, Spring, keep_swinging};
use super::steer::{self, Kind};
use super::switchboard::sway;
use super::wire::{Path, Pen, THIN, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// Height of the area that can be pressed.
const HEIGHT: f32 = 32.0;
/// Radius of the bead.
const BEAD: f32 = 8.0;
/// How far the wire swings to each side at most.
const SWAY: f32 = 5.0;

/// A bead on a wire. Everything before the bead has the colour of the line. The
/// wire can swing with a sound, or show how close something comes to the bead.
pub(crate) struct Slider<'a, Message> {
    least: f32,
    most: f32,
    step: f32,
    value: f32,
    width: Length,
    /// Loudness of what the value is about.
    sound: Loudness,
    /// How far a sound comes that is compared to the value, from 0 to 1.
    meter: Option<Box<dyn Fn(f32) -> f32 + 'a>>,
    /// A value that is easy to find again.
    usual: Option<f32>,
    on_change: Box<dyn Fn(f32) -> Message + 'a>,
    rtl: bool,
    line: Color,
    faint: Color,
}

impl<'a, Message> Slider<'a, Message> {
    /// Sends the new value while the bead moves.
    pub(crate) fn new(
        ui: &Ui,
        range: std::ops::RangeInclusive<f32>,
        step: f32,
        value: f32,
        on_change: impl Fn(f32) -> Message + 'a,
    ) -> Self {
        Self {
            least: *range.start(),
            most: *range.end(),
            step,
            value,
            width: Length::Fixed(220.0),
            sound: Loudness::default(),
            meter: None,
            usual: None,
            on_change: Box::new(on_change),
            rtl: ui.rtl(),
            line: ui.colors.line,
            faint: ui.colors.faint,
        }
    }

    /// Changes the width.
    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// Lets the wire swing with a sound.
    pub(crate) fn sound(mut self, loudness: Loudness) -> Self {
        self.sound = loudness;
        self
    }

    /// Fills the wire up to where a sound comes at the moment, instead of up to
    /// the bead. `share` translates its loudness to a place on the wire.
    pub(crate) fn meter(mut self, loudness: Loudness, share: impl Fn(f32) -> f32 + 'a) -> Self {
        self.sound = loudness;
        self.meter = Some(Box::new(share));
        self
    }

    /// Holds the bead for a moment when it passes this value.
    pub(crate) fn usual(mut self, value: f32) -> Self {
        self.usual = Some(value);
        self
    }

    fn share(&self) -> f32 {
        ((self.value - self.least) / (self.most - self.least)).clamp(0.0, 1.0)
    }

    /// The value at a place, from the side where reading starts.
    fn value_at(&self, x: f32, width: f32) -> f32 {
        let room = (width - 2.0 * BEAD).max(1.0);
        let share = ((x - BEAD) / room).clamp(0.0, 1.0);
        let value = self.least + share * (self.most - self.least);
        let close = (self.most - self.least) * 6.0 / room;
        if let Some(usual) = self.usual.filter(|usual| (value - usual).abs() < close) {
            return usual;
        }
        ((value / self.step).round() * self.step).clamp(self.least, self.most)
    }
}

struct State {
    is_held: bool,
    place: Spring,
    /// How far the wire is filled, if it is a meter.
    fill: Spring,
    swing: Spring,
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Slider<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            is_held: false,
            place: Spring::at(self.share(), PRESS),
            fill: Spring::at(0.0, PRESS),
            swing: Spring::at(0.0, PRESS),
            pace: Pace::default(),
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Fixed(HEIGHT))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.width, HEIGHT)
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        steer::stop(operation, layout.bounds(), Kind::Slide);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let mut follow = |shell: &mut Shell<'_, Message>| {
            let Some(at) = cursor.land().position() else {
                return;
            };
            let x = if self.rtl {
                bounds.x + bounds.width - at.x
            } else {
                at.x - bounds.x
            };
            let value = self.value_at(x, bounds.width);
            if (value - self.value).abs() > f32::EPSILON {
                self.value = value;
                shell.publish((self.on_change)(value));
            }
        };
        match event {
            // Only while the keyboard has its pointer here.
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(key @ (Named::ArrowLeft | Named::ArrowRight)),
                modified_key: Key::Named(_),
                ..
            }) if steer::leads() && cursor.is_over(bounds) => {
                let is_more = (*key == Named::ArrowRight) != self.rtl;
                let value = self.value + if is_more { self.step } else { -self.step };
                let value = value.clamp(self.least, self.most);
                if (value - self.value).abs() > f32::EPSILON {
                    self.value = value;
                    shell.publish((self.on_change)(value));
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                state.is_held = true;
                follow(shell);
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.is_held => {
                follow(shell);
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.is_held => {
                state.is_held = false;
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                // Under a finger there is no delay.
                if state.is_held {
                    state.place.jump(self.share());
                } else {
                    state.place.aim(self.share());
                }
                let loudness = self.sound.get();
                if let Some(share) = &self.meter {
                    state.fill.aim(share(loudness));
                } else {
                    state.swing.aim(sway(loudness, SWAY));
                }
                let springs = [&mut state.place, &mut state.fill, &mut state.swing];
                if springs.iter().any(|spring| spring.is_moving()) {
                    let seconds = state.pace.tick(*now);
                    for spring in springs {
                        spring.step(seconds);
                    }
                } else {
                    state.pace.rest();
                }
                if state.place.is_moving() {
                    shell.request_redraw();
                } else if loudness > 0.0 || state.fill.is_moving() || state.swing.is_moving() {
                    keep_swinging(shell, *now);
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        // Windows shows a hand that grabs something as arrows in all four directions.
        if tree.state.downcast_ref::<State>().is_held || cursor.is_over(layout.bounds()) {
            mouse::Interaction::ResizingHorizontally
        } else {
            mouse::Interaction::None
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
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let y = bounds.y + bounds.height / 2.0;
        let place = |x: f32| {
            let x = if self.rtl { bounds.width - x } else { x };
            Point::new(bounds.x + x, y)
        };
        let along = |share: f32| BEAD + (bounds.width - 2.0 * BEAD) * share;
        let bead = along(state.place.value());
        let end = bounds.width - 1.0;
        let mut pen = Pen::new();
        // Straight pieces leave out the bead.
        let mut wire = |from: f32, to: f32, width, color| {
            for (from, to) in [(from, to.min(bead - BEAD)), (from.max(bead + BEAD), to)] {
                if to - from > 1.0 {
                    let path = Path::through(&[place(from), place(to)], 0.0);
                    pen.line(&path, width, color);
                }
            }
        };
        let swing = state.swing.value();
        if self.meter.is_some() {
            wire(1.0, end, THIN, self.faint);
            wire(1.0, along(state.fill.value()), WIDTH, self.line);
            let is_beyond = state.fill.value() >= state.place.value();
            let hole = if is_beyond { 0.0 } else { BEAD - THIN };
            pen.ring(place(bead), hole, BEAD, self.line);
        } else {
            wire(bead, end, THIN, self.faint);
            if swing > 0.15 && bead - BEAD > 2.0 {
                pen.swing(place(1.0), place(bead - BEAD), swing, WIDTH, self.line);
            } else {
                wire(1.0, bead, WIDTH, self.line);
            }
            pen.dot(place(bead), BEAD, self.line);
        }
        pen.finish(renderer, *viewport);
    }
}

impl<'a, Message: 'a> From<Slider<'a, Message>> for Element<'a, Message> {
    fn from(slider: Slider<'a, Message>) -> Self {
        Self::new(slider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::i18n::Lang;
    use crate::ui::theme::Colors;

    fn slider() -> Slider<'static, f32> {
        let ui = Ui {
            colors: Colors::new(true, <_>::default(), <_>::default()),
            wire: Color::WHITE,
            lang: Lang::En,
            clock: <_>::default(),
            time: <_>::default(),
            compact: false,
        };
        Slider::new(&ui, 0.0..=200.0, 5.0, 100.0, |value| value).usual(100.0)
    }

    #[test]
    fn the_bead_follows_and_stops_at_the_ends() {
        let slider = slider();
        assert!((slider.share() - 0.5).abs() < 1e-6);
        assert!(slider.value_at(-50.0, 216.0).abs() < 1e-6);
        assert!((slider.value_at(500.0, 216.0) - 200.0).abs() < 1e-6);
        assert!((slider.value_at(BEAD + 60.0, 216.0) - 60.0).abs() < 1e-6);
    }

    #[test]
    fn the_usual_value_is_easy_to_find() {
        for x in [103.0, 108.0, 113.0] {
            assert!((slider().value_at(x, 216.0) - 100.0).abs() < 1e-6, "{x}");
        }
    }
}
