//! What is chosen in a menu becomes larger, and what was chosen before becomes small again.
//!
//! A row can look in different ways, and each of them is laid out on its own. What all of them have
//! in common is the letter and the name. Those go from the place and the size that they had to the
//! ones that they get, so that one sees that it is still the same row. Whatever stands next to a
//! name comes out from behind it, and never lies on top of it.
//!
//! Everything is measured from the corner of the row, because that can glide and scroll meanwhile.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Transformation, Vector, window};

use super::letter::Letter;
use super::motion::{GLIDE, Pace, Spring};
use super::{Element, Ui};
use crate::render::Renderer;

/// Room between a name and what comes out from behind it.
const APART: f32 = 8.0;

/// How much attention a row wants. The more that is, the larger it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rank {
    /// It can wait.
    Quiet,
    /// There is something new.
    Loud,
    /// It is open.
    Open,
}

/// Where something stands in its row, and how large it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stand {
    /// A name starts here, and a letter stands on it.
    foot: Point,
    size: f32,
}

impl Stand {
    /// What is between this and another one, from 0 to 1.
    fn towards(self, other: Self, share: f32) -> Self {
        let between = |from: f32, to: f32| from + (to - from) * share;
        Self {
            foot: Point::new(
                between(self.foot.x, other.foot.x),
                between(self.foot.y, other.foot.y),
            ),
            size: between(self.size, other.size),
        }
    }
}

/// Something that changes its place and its size.
#[derive(Clone, Copy, Debug, Default)]
struct Way {
    /// Where it was when the row began to look different.
    from: Option<Stand>,
    /// Where it was seen the last time.
    seen: Option<Stand>,
}

/// What a row remembers, no matter what it looks like.
#[derive(Debug)]
struct Memory {
    /// Where the row is.
    corner: Cell<Point>,
    /// How far everything has come, from 0 to 1.
    share: Cell<f32>,
    /// The letter and the name.
    ways: Cell<[Way; 2]>,
    /// Where the name ends.
    end: Cell<f32>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            corner: Cell::new(Point::ORIGIN),
            share: Cell::new(1.0),
            ways: Cell::default(),
            end: Cell::new(0.0),
        }
    }
}

impl Memory {
    /// The row looks different from now on. Everything sets off from where it is at the moment.
    fn set_off(&self) {
        let ways = self.ways.get().map(|way| Way {
            from: way.seen,
            ..way
        });
        self.ways.set(ways);
    }

    /// Where something is that belongs somewhere.
    fn pass(&self, which: usize, place: Stand) -> Stand {
        let mut ways = self.ways.get();
        let share = self.share.get();
        let now = match ways[which].from {
            Some(from) if share < 1.0 => from.towards(place, share),
            _ => place,
        };
        ways[which].seen = Some(now);
        self.ways.set(ways);
        now
    }
}

/// Connects a row with everything in it that grows, while all of them are made. The row brings what
/// it remembers.
#[derive(Clone, Debug, Default)]
pub(crate) struct Growth(Rc<RefCell<Rc<Memory>>>);

impl Growth {
    /// The letter of a row.
    pub(crate) fn letter<'a, Message: 'a>(&self, letter: Letter) -> Element<'a, Message> {
        let role = Role::Letter {
            size: letter.drawn(),
            foot: letter.foot(),
        };
        self.with(role, letter.into())
    }

    /// The name of a row.
    pub(crate) fn name<'a, Message: 'a>(
        &self,
        ui: &Ui,
        name: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        self.with(Role::Name { rtl: ui.rtl() }, name.into())
    }

    /// Something next to the name.
    pub(crate) fn beside<'a, Message: 'a>(
        &self,
        ui: &Ui,
        content: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        self.with(Role::Beside { rtl: ui.rtl() }, content.into())
    }

    /// The row with all of it.
    pub(crate) fn row<'a, Message: 'a>(
        &self,
        rank: Rank,
        content: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        self.with(Role::Row(rank), content.into())
    }

    fn with<'a, Message: 'a>(
        &self,
        role: Role,
        content: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let growth = self.clone();
        Element::new(Part {
            content,
            growth,
            role,
        })
    }

    fn memory(&self) -> Rc<Memory> {
        Rc::clone(&self.0.borrow())
    }
}

/// What something does while a row grows.
#[derive(Clone, Copy, Debug)]
enum Role {
    Row(Rank),
    Letter { size: f32, foot: f32 },
    Name { rtl: bool },
    Beside { rtl: bool },
}

struct Part<'a, Message> {
    content: Element<'a, Message>,
    growth: Growth,
    role: Role,
}

struct State {
    memory: Rc<Memory>,
    rank: Rank,
    share: Spring,
    pace: Pace,
}

/// Draws something that is on its way, as large as it is at the moment. Returns how large that is,
/// compared to what it will be.
fn draw_on_the_way(
    memory: &Memory,
    which: usize,
    place: Stand,
    renderer: &mut Renderer,
    viewport: &Rectangle,
    draw: impl FnOnce(&mut Renderer, &Rectangle),
) -> f32 {
    let now = memory.pass(which, place);
    let scale = now.size / place.size;
    if now == place || !scale.is_finite() || scale <= 0.0 {
        draw(renderer, viewport);
        return 1.0;
    }
    let corner = memory.corner.get();
    // The foot of it comes to where it is now, and everything else keeps its distance.
    let shift = |corner: f32, place: f32, now: f32| corner + now - (corner + place) * scale;
    let x = shift(corner.x, place.foot.x, now.foot.x);
    let y = shift(corner.y, place.foot.y, now.foot.y);
    let change = Transformation::translate(x, y) * Transformation::scale(scale);
    let viewport = *viewport * change.inverse();
    renderer.with_transformation(change, |renderer| draw(renderer, &viewport));
    scale
}

impl<Message> Widget<Message, Theme, Renderer> for Part<'_, Message> {
    fn tag(&self) -> tree::Tag {
        match self.role {
            Role::Row(_) => tree::Tag::of::<State>(),
            _ => tree::Tag::stateless(),
        }
    }

    fn state(&self) -> tree::State {
        match self.role {
            Role::Row(rank) => tree::State::new(State {
                memory: self.growth.memory(),
                rank,
                share: Spring::at(1.0, GLIDE),
                pace: Pace::default(),
            }),
            _ => tree::State::None,
        }
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        if let Role::Row(rank) = self.role {
            let state = tree.state.downcast_mut::<State>();
            // Everything in this row goes by what was seen before.
            self.growth.0.replace(Rc::clone(&state.memory));
            if state.rank != rank {
                state.rank = rank;
                state.memory.set_off();
                state.share.jump(0.0);
                state.share.aim(1.0);
                state.memory.share.set(state.share.value());
            }
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, limits);
        Node::with_children(node.size(), vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let (tree, layout) = (&mut tree.children[0], layout.child(0));
        let content = self.content.as_widget_mut();
        content.operate(tree, layout, renderer, operation);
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
        if let Role::Row(_) = self.role
            && let Event::Window(window::Event::RedrawRequested(now)) = event
        {
            let state = tree.state.downcast_mut::<State>();
            if state.share.is_moving() {
                state.share.step(state.pace.tick(*now));
                state.memory.share.set(state.share.value().clamp(0.0, 1.0));
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
        let (tree, layout) = (&mut tree.children[0], layout.child(0));
        let content = self.content.as_widget_mut();
        content.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        let content = self.content.as_widget();
        content.mouse_interaction(
            &tree.children[0],
            layout.child(0),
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
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            let (tree, layout) = (&tree.children[0], layout.child(0));
            let content = self.content.as_widget();
            content.draw(tree, renderer, theme, style, layout, cursor, viewport);
        };
        let memory = self.growth.memory();
        let corner = memory.corner.get();
        let bounds = layout.bounds();
        // Within the row.
        let place = bounds - Vector::new(corner.x, corner.y);
        match self.role {
            Role::Row(_) => {
                memory.corner.set(bounds.position());
                draw(renderer, viewport);
            }
            Role::Letter { size, foot } => {
                let foot = Point::new(place.center_x(), place.y + place.height - foot);
                let place = Stand { foot, size };
                draw_on_the_way(&memory, 0, place, renderer, viewport, draw);
            }
            Role::Name { rtl } => {
                let (start, way) = if rtl {
                    (place.x + place.width, -1.0)
                } else {
                    (place.x, 1.0)
                };
                // The height of a line is always in the same relation to the size of its letters.
                let stand = Stand {
                    foot: Point::new(start, place.center_y()),
                    size: place.height,
                };
                let scale = draw_on_the_way(&memory, 1, stand, renderer, viewport, draw);
                let start = memory.ways.get()[1].seen.map_or(start, |seen| seen.foot.x);
                memory.end.set(start + way * place.width * scale);
            }
            Role::Beside { rtl } => {
                if memory.share.get() >= 1.0 {
                    draw(renderer, viewport);
                    return;
                }
                let end = corner.x + memory.end.get();
                let clip = if rtl {
                    Rectangle {
                        width: (end - APART - bounds.x).min(bounds.width),
                        ..bounds
                    }
                } else {
                    let left = bounds.x.max(end + APART);
                    Rectangle {
                        x: left,
                        width: bounds.x + bounds.width - left,
                        ..bounds
                    }
                };
                let clip = Some(clip).filter(|clip| clip.width >= 1.0);
                if let Some(clip) = clip.and_then(|clip| clip.intersection(viewport)) {
                    renderer.with_layer(clip, |renderer| draw(renderer, &clip));
                }
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn stand(x: f32, y: f32, size: f32) -> Stand {
        Stand {
            foot: Point::new(x, y),
            size,
        }
    }

    #[test]
    fn everything_sets_off_from_where_it_is() {
        let memory = Memory::default();
        let (small, large) = (stand(10.0, 20.0, 20.0), stand(30.0, 40.0, 40.0));
        // Nobody has seen it before, so it is where it belongs.
        assert_eq!(memory.pass(0, small), small);
        memory.set_off();
        memory.share.set(0.0);
        assert_eq!(memory.pass(0, large), small);
        memory.share.set(0.5);
        let halfway = stand(20.0, 30.0, 30.0);
        assert_eq!(memory.pass(0, large), halfway);
        // Somebody presses something else in the meantime.
        memory.set_off();
        memory.share.set(0.0);
        assert_eq!(memory.pass(0, small), halfway);
        memory.share.set(1.0);
        assert_eq!(memory.pass(0, small), small);
        // The name has a way of its own.
        assert_eq!(memory.pass(1, large), large);
    }
}
