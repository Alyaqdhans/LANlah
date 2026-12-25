//! Leads the line from a person to the place where the user writes.
//!
//! On one side is a list, on the other what was picked there. The line starts
//! below what was picked, runs down between the two sides and curls under the
//! page: an L, and in Arabic a ل. Where there is no connection it is cut, and
//! what has been written meanwhile waits on it.

use std::cell::RefCell;
use std::rc::Rc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::motion::{GLIDE, Pace, Spring};
use super::wire::{BEND, Path, Pen, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// Width of the list.
pub(crate) const LIST: f32 = 312.0;
/// Distance of the lower part of the line from the bottom of the window.
pub(crate) const FOOT: f32 = 36.0;
/// Distance between the edge of the window and the ends of the line.
pub(crate) const EDGE: f32 = 28.0;
/// Distance between the edge of the window and the line in a small one.
pub(crate) const NARROW: f32 = 16.0;

/// Where the line begins, from the side of the window.
const START: f32 = 22.0;
/// How long a message takes to run along the line, in seconds.
const RUN: f32 = 0.6;
/// Messages on the line that are drawn. More would not be counted anyway.
const WAITING: usize = 6;
/// Distance between them.
const APART: f32 = 17.0;

/// What the line is plugged into.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Contact {
    /// Nothing.
    #[default]
    Nowhere,
    /// It begins below a row of the list, at this height.
    Row(f32),
    /// It begins below the title of the only side there is.
    Title(f32),
    /// It begins with the user and leads past everybody else, at these heights.
    Everybody(Vec<f32>),
}

/// Tells the line where it is plugged in. Whoever draws that place sets it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Socket(Rc<RefCell<Contact>>);

impl Socket {
    /// Plugs the line in.
    pub(crate) fn set(&self, contact: Contact) {
        *self.0.borrow_mut() = contact;
    }

    fn contact(&self) -> Contact {
        self.0.borrow().clone()
    }
}

/// What the line says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Connection {
    /// Whether nobody can be reached.
    pub(crate) is_cut: bool,
    /// Messages that wait for somebody to come back.
    pub(crate) waiting: usize,
    /// Messages the user has sent since the start.
    pub(crate) sent: u64,
}

/// A list, a page, and the line that connects them.
pub(crate) struct Switchboard<'a, Message> {
    /// The list, unless there is only room for the page, and the page.
    sides: Vec<Element<'a, Message>>,
    socket: Socket,
    connection: Connection,
    rtl: bool,
    line: Color,
    ink: Color,
    sheet: Color,
}

impl<'a, Message> Switchboard<'a, Message> {
    /// Puts the list where reading starts.
    pub(crate) fn new(
        ui: &Ui,
        list: Option<Element<'a, Message>>,
        page: Element<'a, Message>,
        socket: Socket,
    ) -> Self {
        Self {
            sides: list.into_iter().chain([page]).collect(),
            socket,
            connection: Connection::default(),
            rtl: ui.rtl(),
            line: ui.colors.line,
            ink: ui.colors.ink,
            sheet: ui.colors.sheet,
        }
    }

    /// Says how the connection is.
    pub(crate) fn connection(mut self, connection: Connection) -> Self {
        self.connection = connection;
        self
    }
}

struct State {
    contact: Contact,
    /// How much of the line has been laid.
    laid: Spring,
    /// How far the line is cut open.
    cut: Spring,
    /// Messages on their way, from 0 to 1.
    running: Vec<Spring>,
    sent: u64,
    pace: Pace,
}

/// The corners of the line from left to right, for a window of a given size.
fn corners(contact: &Contact, size: Size) -> Vec<Point> {
    let foot = size.height - FOOT;
    let end = Point::new(size.width - EDGE, foot);
    match contact {
        Contact::Nowhere => Vec::new(),
        Contact::Row(y) => vec![
            Point::new(START, *y),
            Point::new(LIST, *y),
            Point::new(LIST, foot),
            end,
        ],
        Contact::Title(y) => vec![
            Point::new(size.width - START, *y),
            Point::new(NARROW, *y),
            Point::new(NARROW, foot),
            end,
        ],
        Contact::Everybody(rows) if rows.is_empty() => Vec::new(),
        Contact::Everybody(rows) => {
            // From the user, up between the sides and along the first row. It
            // turns at the edge and comes back below the next one.
            let (below, turn) = (size.height - 14.0, size.width - NARROW);
            let between = LIST + BEND;
            let mut points = vec![Point::new(START + 56.0, below), Point::new(between, below)];
            for (index, y) in rows.iter().enumerate() {
                let is_last = index + 1 == rows.len();
                let (from, to) = if index % 2 == 0 {
                    (between, if is_last { size.width + 8.0 } else { turn })
                } else {
                    (turn, between + BEND)
                };
                points.extend([Point::new(from, *y), Point::new(to, *y)]);
            }
            points
        }
    }
}

/// How far from its beginning the line can be cut, and how much of it is
/// missing then.
fn opening(contact: &Contact, line: &Path) -> Option<(f32, f32)> {
    let first = match contact {
        Contact::Row(_) => LIST - START,
        // Next to the title there is no room for a gap further on.
        Contact::Title(_) | Contact::Nowhere | Contact::Everybody(_) => return None,
    };
    let from = first - BEND - 8.0;
    let to = (first + BEND + 22.0).min(line.length() - 60.0);
    (to > from).then_some((from, to))
}

impl<Message> Switchboard<'_, Message> {
    /// Draws the line in window coordinates.
    fn draw_line(&self, state: &State, bounds: Rectangle, pen: &mut Pen) {
        let place = |point: Point| {
            let x = if self.rtl {
                bounds.width - point.x
            } else {
                point.x
            };
            Point::new(bounds.x + x, bounds.y + point.y)
        };
        let corners: Vec<Point> = corners(&state.contact, bounds.size())
            .into_iter()
            .map(place)
            .collect();
        let whole = Path::through(&corners, BEND);
        let length = whole.length();
        if length < 1.0 {
            return;
        }
        let laid = length * state.laid.value();
        let cut = state.cut.value();
        // The far end, on which messages are written, waits and travels.
        let mut far = 0.0;
        let gap = opening(&state.contact, &whole).filter(|_| cut > 0.001);
        if let Some((from, to)) = gap {
            let sideways = if self.rtl { -1.0 } else { 1.0 };
            let near_end = whole.part(0.0, (from + (1.0 - cut) * (to - from) / 2.0).min(laid));
            pen.line(&near_end, WIDTH, self.line);
            far = to - (1.0 - cut) * (to - from) / 2.0;
            let loose = whole.part(far, laid).fine(5.0);
            let push = Vector::new(sideways * 11.0 * cut, 0.0);
            pen.line(&loose.slack(true, 34.0, push), WIDTH, self.line);
        } else {
            pen.line(&whole.part(0.0, laid), WIDTH, self.line);
        }

        // A cut line keeps what is sent; a whole one lets it through.
        let is_stuck = gap.is_some();
        let resting = self.connection.waiting.saturating_sub(state.running.len());
        let slot = |index: usize| far + 34.0 + index.min(WAITING) as f32 * APART;
        if is_stuck {
            for index in 0..resting.min(WAITING) {
                self.draw_message(pen, whole.at(slot(index)), 1.0);
            }
        }
        for (index, message) in state.running.iter().enumerate() {
            let goal = if is_stuck { slot(resting + index) } else { 0.0 };
            let at = length + (goal - length) * message.value();
            // It shrinks when it arrives, unless it has to wait.
            let size = if is_stuck {
                1.0
            } else {
                ((at - goal) / 40.0).clamp(0.0, 1.0)
            };
            self.draw_message(pen, whole.at(at), size);
        }
    }

    fn draw_message(&self, pen: &mut Pen, at: Point, size: f32) {
        if size > 0.05 {
            pen.dot(at, 8.0 * size, self.sheet);
            pen.dot(at, 5.5 * size, self.ink);
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Switchboard<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            contact: Contact::Nowhere,
            laid: Spring::at(0.0, GLIDE),
            cut: Spring::at(if self.connection.is_cut { 1.0 } else { 0.0 }, GLIDE),
            running: Vec::new(),
            sent: self.connection.sent,
            pace: Pace::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.sides.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        // The page stays what it is when the list appears next to it.
        if tree.children.len() == 2 && self.sides.len() == 1 {
            tree.children.remove(0);
        } else if tree.children.len() == 1 && self.sides.len() == 2 {
            tree.children.insert(0, Tree::new(&self.sides[0]));
        }
        tree.diff_children(&self.sides);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.max();
        let list = if self.sides.len() == 2 { LIST } else { 0.0 };
        let page = size.width - list;
        let widths = if self.sides.len() == 2 {
            vec![list, page]
        } else {
            vec![page]
        };
        let mut x = 0.0;
        let nodes = self
            .sides
            .iter_mut()
            .zip(&mut tree.children)
            .zip(widths)
            .map(|((side, tree), width)| {
                let limits = layout::Limits::new(Size::ZERO, Size::new(width, size.height));
                let node = side.as_widget_mut().layout(tree, renderer, &limits);
                let left = if self.rtl { size.width - x - width } else { x };
                x += width;
                node.move_to(Point::new(left, 0.0))
            })
            .collect();
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((side, tree), layout) in self
                .sides
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                side.as_widget_mut()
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
        for ((side, tree), layout) in self
            .sides
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            side.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }

        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        let contact = self.socket.contact();
        // Going from row to row, the list moves the line. Coming from somewhere
        // else, it is laid anew.
        if std::mem::discriminant(&contact) != std::mem::discriminant(&state.contact) {
            state.laid.jump(0.0);
            state.laid.aim(1.0);
        }
        state.contact = contact;
        state
            .cut
            .aim(if self.connection.is_cut { 1.0 } else { 0.0 });
        let new = self.connection.sent.saturating_sub(state.sent);
        state.sent = self.connection.sent;
        for _ in 0..new.min(3) {
            let mut message = Spring::at(0.0, RUN);
            message.aim(1.0);
            state.running.push(message);
        }

        let is_moving =
            state.laid.is_moving() || state.cut.is_moving() || !state.running.is_empty();
        if !is_moving {
            state.pace.rest();
            return;
        }
        let seconds = state.pace.tick(*now);
        state.laid.step(seconds);
        state.cut.step(seconds);
        for message in &mut state.running {
            message.step(seconds);
        }
        state.running.retain(Spring::is_moving);
        shell.request_redraw();
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.sides
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((side, tree), layout)| {
                side.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        for ((side, tree), layout) in self.sides.iter().zip(&tree.children).zip(layout.children()) {
            side.as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
        let state = tree.state.downcast_ref::<State>();
        let mut pen = Pen::new();
        self.draw_line(state, layout.bounds(), &mut pen);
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
        overlay::from_children(
            &mut self.sides,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Switchboard<'a, Message>> for Element<'a, Message> {
    fn from(switchboard: Switchboard<'a, Message>) -> Self {
        Self::new(switchboard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(1100.0, 720.0);

    #[test]
    fn the_line_leads_from_the_row_to_the_end_of_the_page() {
        let corners = corners(&Contact::Row(158.0), WINDOW);
        let line = Path::through(&corners, BEND);
        assert_eq!(line.at(0.0), Point::new(START, 158.0));
        let end = Point::new(1100.0 - EDGE, 720.0 - FOOT);
        assert!(line.at(line.length()).distance(end) < 0.01);
    }

    #[test]
    fn it_can_be_cut_wherever_the_row_is() {
        for y in [80.0, 300.0, 600.0, 650.0, 683.0] {
            let contact = Contact::Row(y);
            let line = Path::through(&corners(&contact, WINDOW), BEND);
            let (from, to) = opening(&contact, &line).unwrap();
            assert!(
                from > 100.0 && to > from && to < line.length() - 50.0,
                "{y}"
            );
        }
    }

    #[test]
    fn it_passes_everybody_and_comes_back() {
        let rows = Contact::Everybody(vec![300.0, 480.0, 660.0]);
        let corners = corners(&rows, WINDOW);
        assert_eq!(corners.len(), 8);
        let line = Path::through(&corners, BEND);
        assert!(line.length() > 3.0 * 700.0);
        let nobody = Contact::Everybody(Vec::new());
        assert_eq!(super::corners(&nobody, WINDOW), []);
    }
}
