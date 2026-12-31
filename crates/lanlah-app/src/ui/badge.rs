//! A small round sign next to a letter on the line.
//!
//! It stands on the line like the letter itself, and rises out of it when it is needed: under the
//! pointer, or for as long as there is something that one should know. It can be pressed by itself.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::motion::{GLIDE, Pace, Spring};
use crate::render::Renderer;

/// Size of the sign.
pub(crate) const SIGN: f32 = 22.0;
/// Room between the letter and the sign.
const APART: f32 = 4.0;

/// A letter, perhaps with a sign.
pub(crate) struct Badge<'a, Message> {
    /// The letter, and the sign.
    parts: [Element<'a, Message>; 2],
    /// Whether there is a sign at all.
    is_on: bool,
    /// Whether it is there without the pointer.
    stays: bool,
    rtl: bool,
}

impl<'a, Message> Badge<'a, Message> {
    pub(crate) fn new(
        letter: impl Into<Element<'a, Message>>,
        sign: impl Into<Element<'a, Message>>,
        is_on: bool,
        rtl: bool,
    ) -> Self {
        Self {
            parts: [letter.into(), sign.into()],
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
}

struct State {
    /// How far the sign has risen out of the line.
    risen: Spring,
    pace: Pace,
}

impl State {
    /// Whether enough of it is there to be pressed.
    fn is_there(&self) -> bool {
        self.risen.value() > 0.5
    }
}

/// How wide both are together, and where each of them begins. If there is no room for the sign, it
/// stands in front of the letter.
fn arrange(letter: f32, sign: Option<f32>, room: f32, rtl: bool) -> (f32, [f32; 2]) {
    let Some(sign) = sign else {
        return (letter, [0.0, letter]);
    };
    let width = (letter + APART + sign).min(room).max(letter);
    let starts = if rtl {
        [width - letter, 0.0]
    } else {
        [0.0, width - sign]
    };
    (width, starts)
}

impl<Message> Widget<Message, Theme, Renderer> for Badge<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        // Whoever comes later finds it the way it is.
        let is_there = self.is_on && self.stays;
        tree::State::new(State {
            risen: Spring::at(if is_there { 1.0 } else { 0.0 }, GLIDE),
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
        Size::new(Length::Shrink, Length::Shrink)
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
        let (large, small) = (letter.size(), sign.size());
        let own = self.is_on.then_some(small.width);
        let (width, [first, second]) = arrange(large.width, own, limits.max().width, self.rtl);
        let sign = sign.move_to(Point::new(second, large.height - small.height));
        let letter = letter.move_to(Point::new(first, 0.0));
        Node::with_children(Size::new(width, large.height), vec![letter, sign])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let is_there = tree.state.downcast_ref::<State>().is_there();
        // Nobody can go to what they do not see.
        let count = if self.is_on && is_there { 2 } else { 1 };
        operation.traverse(&mut |operation| {
            let parts = self.parts.iter_mut().zip(&mut tree.children);
            for ((part, tree), layout) in parts.zip(layout.children()).take(count) {
                part.as_widget_mut()
                    .operate(tree, layout, renderer, operation);
            }
        });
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
        let state = tree.state.downcast_mut::<State>();
        let is_wanted = self.is_on && (self.stays || cursor.is_over(layout.bounds()));
        let goal = if is_wanted { 1.0 } else { 0.0 };
        if !state.risen.aims_at(goal) {
            state.risen.aim(goal);
            shell.request_redraw();
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if state.risen.is_moving() {
                let seconds = state.pace.tick(*now);
                state.risen.step(seconds);
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
        // Only one of them is below the pointer, even if the sign stands in front of the letter.
        let is_there = self.is_on && state.is_there();
        let is_on_sign = is_there && cursor.is_over(layout.child(1).bounds());
        let cursors = if is_on_sign {
            [mouse::Cursor::Unavailable, cursor]
        } else {
            [cursor, mouse::Cursor::Unavailable]
        };
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for (((part, tree), layout), cursor) in parts.zip(layout.children()).zip(cursors) {
            part.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let is_there = self.is_on && tree.state.downcast_ref::<State>().is_there();
        let is_on_sign = is_there && cursor.is_over(layout.child(1).bounds());
        let index = usize::from(is_on_sign);
        self.parts[index].as_widget().mouse_interaction(
            &tree.children[index],
            layout.child(index),
            cursor,
            viewport,
            renderer,
        )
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
        let draw = |index: usize, renderer: &mut Renderer, viewport: &Rectangle| {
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
        draw(0, renderer, viewport);
        let risen = tree.state.downcast_ref::<State>().risen.value();
        let risen = risen.clamp(0.0, 1.0);
        let place = layout.child(1).bounds();
        // Whatever has not risen yet is below the line, where nobody sees it.
        let Some(clip) = place.intersection(viewport).filter(|_| risen > 0.01) else {
            return;
        };
        let below = Vector::new(0.0, place.height * (1.0 - risen));
        renderer.with_layer(clip, |renderer| {
            renderer.with_translation(below, |renderer| draw(1, renderer, &(clip - below)));
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Badge<'a, Message>> for Element<'a, Message> {
    fn from(badge: Badge<'a, Message>) -> Self {
        Self::new(badge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_stands_where_the_letter_ends() {
        assert_eq!(arrange(40.0, None, 100.0, false), (40.0, [0.0, 40.0]));
        assert_eq!(arrange(40.0, Some(22.0), 100.0, false), (66.0, [0.0, 44.0]));
        assert_eq!(arrange(40.0, Some(22.0), 100.0, true), (66.0, [26.0, 0.0]));
        // In a crowd, it stands in front of the letter, and nothing gets wider than its place.
        assert_eq!(arrange(40.0, Some(22.0), 50.0, false), (50.0, [0.0, 28.0]));
        assert_eq!(arrange(40.0, Some(22.0), 30.0, true), (40.0, [0.0, 0.0]));
    }
}
