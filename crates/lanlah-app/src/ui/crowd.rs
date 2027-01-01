//! Everybody who is around, standing on the line. How they come and go is up to [`Steps`].

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::list::Key;
use super::opening::{self, Place, Way};
use super::steps::{Floor, Steps};
use super::switchboard::{Contact, Socket};
use super::wire::WIDTH;
use super::{Element, Ui};
use crate::render::Renderer;

/// Room between two rows of people.
const SPACING: f32 = 28.0;

/// Tiles of the same size that fill as many rows as they need. The line passes
/// through every row at the same height.
pub(crate) struct Crowd<'a, Message> {
    /// Who they are, and whether they have only just come.
    keys: Vec<(Key, bool)>,
    people: Vec<Element<'a, Message>>,
    cell: f32,
    /// Where the line passes.
    floor: Floor,
    rtl: bool,
    socket: Socket,
}

impl<'a, Message> Crowd<'a, Message> {
    /// Tells `socket` where the line has to pass.
    pub(crate) fn new(
        ui: &Ui,
        people: impl Iterator<Item = (Key, bool, Element<'a, Message>)>,
        cell: f32,
        stand: f32,
        socket: Socket,
    ) -> Self {
        let (keys, people) = people
            .map(|(key, is_new, person)| ((key, is_new), person))
            .unzip();
        Self {
            keys,
            people,
            cell,
            floor: Floor::new(ui, stand),
            rtl: ui.rtl(),
            socket,
        }
    }
}

#[derive(Default)]
struct State {
    /// Top of each row.
    rows: Vec<f32>,
    /// How many people stand next to each other.
    columns: usize,
    steps: Steps,
}

impl<Message> Widget<Message, Theme, Renderer> for Crowd<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.people.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.people);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let columns = ((width / self.cell) as usize).max(1);
        let state = tree.state.downcast_mut::<State>();
        state.rows.clear();
        state.columns = columns;
        let mut places = Vec::with_capacity(self.people.len());
        let mut nodes = Vec::with_capacity(self.people.len());
        let mut y = 0.0;
        for (row, (people, trees)) in self
            .people
            .chunks_mut(columns)
            .zip(tree.children.chunks_mut(columns))
            .enumerate()
        {
            state.rows.push(y);
            let mut height = 0.0_f32;
            for (column, (person, tree)) in people.iter_mut().zip(trees).enumerate() {
                let limits = layout::Limits::new(Size::ZERO, Size::new(self.cell, f32::INFINITY));
                let node = person.as_widget_mut().layout(tree, renderer, &limits);
                height = height.max(node.size().height);
                // The line turns at the end of a row, and people follow it.
                let column = if row % 2 == 0 {
                    column
                } else {
                    columns - 1 - column
                };
                let x = column as f32 * self.cell;
                let x = if self.rtl { width - x - self.cell } else { x };
                places.push(x);
                nodes.push(node.move_to(Point::new(x, y)));
            }
            y += height + SPACING;
        }
        state.steps.meet(&self.keys, places);
        layout::Node::with_children(Size::new(width, (y - SPACING).max(0.0)), nodes)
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
            for ((person, tree), layout) in self
                .people
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                person
                    .as_widget_mut()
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
        for ((person, tree), layout) in self
            .people
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            person.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && state.steps.advance(*now)
        {
            shell.request_redraw();
        }
        let top = layout.bounds().y + self.floor.stand + WIDTH / 2.0;
        let rows = state.rows.iter().map(|row| top + row).collect();
        let count = self.people.len();
        self.socket.set(Contact::Everybody { rows, count });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.people
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((person, tree), layout)| {
                person
                    .as_widget()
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
        let state = tree.state.downcast_ref::<State>();
        let steps = &state.steps;
        let origin = layout.position();
        steps.draw_gone(renderer, viewport, origin, self.floor, &self.socket);
        let people = self.people.iter().zip(&self.keys);
        let people = people.zip(&tree.children).zip(layout.children());
        for (index, (((person, (key, _)), tree), layout)) in people.enumerate() {
            let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
                person
                    .as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            };
            // They stand on the line, wherever it is on its way.
            let lift = Vector::new(
                steps.shift(*key),
                self.socket.lift(index / state.columns.max(1)),
            );
            let step = steps.step(*key);
            if !opening::is_on() && step.is_none() {
                let is_there = lift == Vector::ZERO;
                let place = (!is_there).then_some(Place {
                    shift: lift,
                    clip: *viewport,
                });
                steps.remember(renderer, *key, origin, layout.bounds() + lift, |renderer| {
                    opening::draw_at(place, renderer, viewport, draw);
                });
                continue;
            }
            // The letter rises out of the line, and the name comes down from it.
            let whole = layout.bounds() + lift;
            let line = whole.y + self.floor.stand;
            let above = Rectangle {
                y: line - viewport.height,
                height: viewport.height,
                ..whole
            };
            let below = Rectangle {
                y: line + WIDTH,
                height: viewport.height,
                ..whole
            };
            let letter = Rectangle {
                height: self.floor.stand,
                ..whole
            };
            let name = Rectangle {
                height: whole.height - self.floor.stand - WIDTH,
                ..below
            };
            for (side, part, way) in [(above, letter, Way::Stands), (below, name, Way::Hangs)] {
                let missing = 1.0 - step.unwrap_or(1.0);
                let far = if way == Way::Stands {
                    self.floor.stand
                } else {
                    -self.floor.stand
                };
                let stepping = Place {
                    shift: Vector::new(0.0, far * missing),
                    clip: side,
                };
                // While the window opens, nobody is on the line before it is there.
                let place = opening::place(part, way)
                    .filter(|place| {
                        place.clip.height <= 0.0 || place.shift.y.abs() >= stepping.shift.y.abs()
                    })
                    .unwrap_or(stepping);
                // A wide name may reach over the edge of its place.
                let clip = Rectangle {
                    x: viewport.x,
                    width: viewport.width,
                    ..place
                        .clip
                        .intersection(&side.expand([0.0, 9e4]))
                        .unwrap_or_default()
                };
                let place = Place {
                    shift: place.shift + lift,
                    clip,
                };
                opening::draw_at(Some(place), renderer, viewport, draw);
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
        overlay::from_children(
            &mut self.people,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Crowd<'a, Message>> for Element<'a, Message> {
    fn from(crowd: Crowd<'a, Message>) -> Self {
        Self::new(crowd)
    }
}
