//! What can be done with the messages that wait on the line.
//!
//! The line draws them and knows where they are. This lies on top of it: every message has
//! something invisible above it that can be pointed at and pressed. Where two of them are close to
//! each other, the closer one counts.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::motion::{PRESS, Pace, Spring};
use super::switchboard::Socket;
use super::wire::Pen;
use super::{Element, Ui};
use crate::render::Renderer;

/// The size of what lies above a message.
pub(crate) const REACH: f32 = 28.0;
/// How large a message is while the pointer is on it, with the gap around it.
const LARGE: f32 = 7.5;
const AROUND: f32 = 10.0;

/// Things above the messages on the line, beginning with the one closest to the loose end.
pub(crate) struct Beads<'a, Message> {
    beads: Vec<Element<'a, Message>>,
    socket: Socket,
    line: Color,
    sheet: Color,
}

impl<'a, Message> Beads<'a, Message> {
    /// Every element should be [`REACH`] wide and high.
    pub(crate) fn new(ui: &Ui, beads: Vec<Element<'a, Message>>, socket: Socket) -> Self {
        Self {
            beads,
            socket,
            line: ui.wire,
            sheet: ui.colors.sheet,
        }
    }
}

struct State {
    /// Where the messages are, as the line said last.
    places: Vec<Point>,
    /// Which one the pointer is on or was on last, and how large that one is, from 0 to 1.
    near: usize,
    grown: Spring,
    pace: Pace,
}

/// The message that is closest to a point, if one is close enough.
fn closest(places: &[Point], at: Point) -> Option<usize> {
    let far = places.iter().map(|place| place.distance(at)).enumerate();
    let near = far.filter(|(_, distance)| *distance <= REACH / 2.0);
    near.min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
}

/// How far something that was laid out in the corner is from the message it belongs to.
fn shift(place: Point, bounds: Rectangle) -> Vector {
    let corner = bounds.position() + Vector::new(REACH, REACH) * 0.5;
    place - corner
}

impl<Message> Widget<Message, Theme, Renderer> for Beads<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            places: Vec::new(),
            near: 0,
            grown: Spring::at(0.0, PRESS),
            pace: Pace::resting(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.beads.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.beads);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let one = Limits::new(Size::ZERO, Size::new(REACH, REACH));
        let beads = self.beads.iter_mut().zip(&mut tree.children);
        let nodes = beads.map(|(bead, tree)| bead.as_widget_mut().layout(tree, renderer, &one));
        Node::with_children(limits.max(), nodes.collect())
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        _layout: Layout<'_>,
        _renderer: &Renderer,
        _operation: &mut dyn Operation,
    ) {
        // All of them are in the conversation as well, where they can be reached with the keys.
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
        let picture = match event {
            Event::Window(window::Event::RedrawRequested(now)) => Some(*now),
            _ => None,
        };
        // The line is below, so it hears of everything later than this.
        if let Some(places) = self.socket.beads() {
            state.places = places;
        }
        state.places.truncate(self.beads.len());
        let near = cursor.position().and_then(|at| closest(&state.places, at));
        if let Some(now) = picture {
            if let Some(near) = near.filter(|near| *near != state.near) {
                state.near = near;
                state.grown.jump(0.0);
            }
            state.grown.aim(if near.is_some() { 1.0 } else { 0.0 });
            if state.grown.is_moving() {
                let seconds = state.pace.tick(now);
                state.grown.step(seconds);
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        } else if near.is_some() != state.grown.aims_at(1.0)
            || near.is_some_and(|near| near != state.near)
        {
            shell.request_redraw();
        }
        let bounds = layout.bounds();
        let beads = self.beads.iter_mut().zip(&mut tree.children);
        let beads = beads.zip(layout.children()).zip(&state.places);
        for (index, (((bead, tree), layout), place)) in beads.enumerate() {
            let shift = shift(*place, bounds);
            let cursor = if near == Some(index) {
                cursor - shift
            } else {
                mouse::Cursor::Unavailable
            };
            bead.as_widget_mut().update(
                tree,
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                &(*viewport - shift),
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        _layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let places = &tree.state.downcast_ref::<State>().places;
        let near = cursor.position().and_then(|at| closest(places, at));
        // Without one, whatever is below gets the pointer.
        near.map_or(mouse::Interaction::None, |_| mouse::Interaction::Pointer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let grown = state.grown.value();
        let Some(place) = state.places.get(state.near).filter(|_| grown > 0.01) else {
            return;
        };
        let mut pen = Pen::new();
        pen.dot(*place, AROUND * grown, self.sheet);
        pen.dot(*place, LARGE * grown, self.line);
        renderer.with_layer(*viewport, |renderer| pen.finish(renderer, *viewport));
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let places = &tree.state.downcast_ref::<State>().places;
        let bounds = layout.bounds();
        let beads = self.beads.iter_mut().zip(&mut tree.children);
        let beads = beads.zip(layout.children()).zip(places);
        let all: Vec<_> = beads
            .filter_map(|(((bead, tree), layout), place)| {
                let shift = shift(*place, bounds);
                bead.as_widget_mut().overlay(
                    tree,
                    layout,
                    renderer,
                    &(*viewport - shift),
                    translation + shift,
                )
            })
            .collect();
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }
}

impl<'a, Message: 'a> From<Beads<'a, Message>> for Element<'a, Message> {
    fn from(beads: Beads<'a, Message>) -> Self {
        Self::new(beads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closer_one_counts() {
        let places = [Point::new(312.0, 100.0), Point::new(312.0, 117.0)];
        let at = |x, y| closest(&places, Point::new(x, y));
        assert_eq!(at(312.0, 100.0), Some(0));
        assert_eq!(at(316.0, 107.0), Some(0));
        assert_eq!(at(308.0, 110.0), Some(1));
        assert_eq!(at(312.0, 130.0), Some(1));
        assert_eq!(at(312.0, 140.0), None);
        assert_eq!(at(330.0, 100.0), None);
    }
}
