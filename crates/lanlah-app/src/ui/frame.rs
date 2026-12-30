//! The letter of somebody who shares a screen stands in one: thin sides and a top, and the line
//! they talk on is the bottom.
//!
//! Under the pointer it lights up, and a small sign in its corner says what happens when it is
//! pressed. The sign can also stay, for instance to say how many people are watching.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, border, window};

use super::Element;
use super::motion::{GLIDE, PRESS, Pace, Spring};
use super::wire::{Path, Pen, THIN};
use crate::render::Renderer;

/// Room between a letter and the sides.
const ASIDE: f32 = 9.0;
/// Room above it.
const ABOVE: f32 = 9.0;
/// How round the corners are.
const CORNER: f32 = 9.0;
/// Size of the sign.
pub(crate) const SIGN: f32 = 22.0;

/// Somebody's letter, perhaps in a screen.
pub(crate) struct Frame<'a, Message> {
    /// The letter, and the sign.
    parts: [Element<'a, Message>; 2],
    color: Color,
    is_on: bool,
    /// Whether the sign is there without the pointer.
    stays: bool,
    rtl: bool,
}

impl<'a, Message> Frame<'a, Message> {
    /// It takes no more room than the letter. What is around it reaches over that.
    pub(crate) fn new(
        letter: impl Into<Element<'a, Message>>,
        sign: impl Into<Element<'a, Message>>,
        color: Color,
        is_on: bool,
        rtl: bool,
    ) -> Self {
        Self {
            parts: [letter.into(), sign.into()],
            color,
            is_on,
            stays: false,
            rtl,
        }
    }

    /// Shows the sign all the time, or only under the pointer.
    pub(crate) const fn stays(mut self, stays: bool) -> Self {
        self.stays = stays;
        self
    }

    const fn goal(&self) -> f32 {
        if self.is_on { 1.0 } else { 0.0 }
    }
}

struct State {
    /// How much of the sides and the top is there.
    drawn: Spring,
    /// How much light there is inside.
    light: Spring,
    pace: Pace,
}

/// Everything within the sides.
fn inside(letter: Rectangle) -> Rectangle {
    Rectangle {
        x: letter.x - ASIDE,
        y: letter.y - ABOVE,
        width: letter.width + 2.0 * ASIDE,
        height: letter.height + ABOVE,
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Frame<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            // Whoever comes later finds it the way it is.
            drawn: Spring::at(self.goal(), GLIDE),
            light: Spring::at(0.0, PRESS),
            pace: Pace::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let [letter, sign] = &mut self.parts;
        let letter = letter
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let small = Limits::new(Size::ZERO, Size::new(SIGN, SIGN));
        let sign = sign
            .as_widget_mut()
            .layout(&mut tree.children[1], renderer, &small);
        let size = letter.size();
        let around = inside(Rectangle::with_size(size));
        // The middle of it is where the top meets the side at which reading ends.
        let x = if self.rtl {
            around.x
        } else {
            around.x + around.width
        };
        let own = sign.size();
        let at = Point::new(x - own.width / 2.0, around.y - own.height / 2.0 + 3.0);
        Node::with_children(size, vec![letter, sign.move_to(at)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let letter = self.parts[0].as_widget_mut();
        letter.operate(&mut tree.children[0], layout.child(0), renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let is_over = self.is_on && cursor.is_over(layout.bounds());
        let state = tree.state.downcast_mut::<State>();
        let light = if is_over { 1.0 } else { 0.0 };
        if !state.light.aims_at(light) {
            state.light.aim(light);
            shell.request_redraw();
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            state.drawn.aim(self.goal());
            if state.drawn.is_moving() || state.light.is_moving() {
                let seconds = state.pace.tick(*now);
                state.drawn.step(seconds);
                state.light.step(seconds);
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
        self.parts[0].as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.child(0),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let letter = self.parts[0].as_widget();
        let layout = layout.child(0);
        letter.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let drawn = state.drawn.value().clamp(0.0, 1.0);
        let light = state.light.value().clamp(0.0, 1.0);
        let around = inside(layout.bounds());
        if drawn > 0.01 && light > 0.01 {
            let glow = renderer::Quad {
                bounds: around,
                border: border::rounded(border::Radius::default().top(CORNER)),
                ..renderer::Quad::default()
            };
            renderer.fill_quad(glow, self.color.scale_alpha(0.24 * light * drawn));
        }
        let draw = |index: usize, renderer: &mut Renderer| {
            self.parts[index].as_widget().draw(
                &tree.children[index],
                renderer,
                theme,
                style,
                layout.child(index),
                cursor,
                viewport,
            );
        };
        draw(0, renderer);
        if drawn <= 0.01 {
            return;
        }
        let half = THIN / 2.0;
        let (left, right) = (around.x + half, around.x + around.width - half);
        let (top, bottom) = (around.y + half, around.y + around.height);
        let corners = [
            Point::new(left, bottom),
            Point::new(left, top),
            Point::new(right, top),
            Point::new(right, bottom),
        ];
        // It grows out of the line at both sides and closes at the top.
        let path = Path::through(&corners, CORNER);
        let (length, reach) = (path.length(), path.length() * drawn / 2.0);
        renderer.with_layer(*viewport, |renderer| {
            let mut pen = Pen::new();
            if drawn > 0.99 {
                pen.strip(&path, THIN, self.color);
            } else {
                pen.strip(&path.part(0.0, reach), THIN, self.color);
                pen.strip(&path.part(length - reach, length), THIN, self.color);
            }
            pen.finish(renderer, *viewport);
        });
        if (self.stays || light > 0.5) && drawn > 0.9 {
            renderer.with_layer(*viewport, |renderer| draw(1, renderer));
        }
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        let letter = self.parts[0].as_widget_mut();
        let layout = layout.child(0);
        letter.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Frame<'a, Message>> for Element<'a, Message> {
    fn from(frame: Frame<'a, Message>) -> Self {
        Self::new(frame)
    }
}
