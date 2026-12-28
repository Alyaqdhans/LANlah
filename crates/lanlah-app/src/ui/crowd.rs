//! Everybody who is around, standing on the line.
//!
//! Whoever comes steps onto it: their letter rises out of the line, and their name comes down
//! from it. The others move together to make room.

use std::collections::HashMap;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::list::Key;
use super::motion::{self, GLIDE, Pace, Spring};
use super::opening::{self, Place, Way};
use super::switchboard::{Contact, Socket};
use super::wire::WIDTH;
use crate::render::Renderer;

/// Room between two rows of people.
const SPACING: f32 = 28.0;
/// How long somebody takes to step onto the line.
const STEP: f32 = 0.45;

/// Tiles of the same size that fill as many rows as they need. The line passes
/// through every row at the same height.
pub(crate) struct Crowd<'a, Message> {
    /// Who they are, and whether they have only just come.
    keys: Vec<(Key, bool)>,
    people: Vec<Element<'a, Message>>,
    cell: f32,
    /// Where the line passes, from the top of a tile.
    stand: f32,
    rtl: bool,
    socket: Socket,
}

impl<'a, Message> Crowd<'a, Message> {
    /// Tells `socket` where the line has to pass.
    pub(crate) fn new(
        people: impl Iterator<Item = (Key, bool, Element<'a, Message>)>,
        cell: f32,
        stand: f32,
        rtl: bool,
        socket: Socket,
    ) -> Self {
        let (keys, people) = people
            .map(|(key, is_new, person)| ((key, is_new), person))
            .unzip();
        Self {
            keys,
            people,
            cell,
            stand,
            rtl,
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
    /// Where everybody belongs, from the left side.
    places: HashMap<Key, f32>,
    /// How far they still are from there.
    shifts: HashMap<Key, Spring>,
    /// How far those have come who are stepping onto the line, from 0 to 1.
    steps: HashMap<Key, Spring>,
    pace: Pace,
}

impl State {
    /// Takes note of who is there now, and where.
    fn meet(&mut self, keys: &[(Key, bool)], places: Vec<f32>) {
        let before = std::mem::take(&mut self.places);
        let is_first = before.is_empty();
        self.places = keys.iter().map(|(key, _)| *key).zip(places).collect();
        self.shifts.retain(|key, _| self.places.contains_key(key));
        self.steps.retain(|key, _| self.places.contains_key(key));
        for (key, is_new) in keys {
            match before.get(key) {
                Some(from) => {
                    let way = from - self.places[key];
                    if way.abs() > 0.5 {
                        let shift = self.shifts.entry(*key);
                        shift.or_insert(Spring::at(0.0, GLIDE)).displace(way);
                    }
                }
                None if (*is_new || !is_first) && motion::is_allowed() => {
                    let mut step = Spring::at(0.0, STEP);
                    step.aim(1.0);
                    self.steps.insert(*key, step);
                }
                None => {}
            }
        }
    }

    fn is_moving(&self) -> bool {
        !self.shifts.is_empty() || !self.steps.is_empty()
    }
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
        state.meet(&self.keys, places);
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if state.is_moving() {
                let seconds = state.pace.tick(*now);
                for springs in [&mut state.shifts, &mut state.steps] {
                    springs.retain(|_, spring| {
                        spring.step(seconds);
                        spring.is_moving()
                    });
                }
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
        let top = layout.bounds().y + self.stand + WIDTH / 2.0;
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
                state.shifts.get(key).map_or(0.0, Spring::value),
                self.socket.lift(index / state.columns.max(1)),
            );
            let step = state.steps.get(key).map(Spring::value);
            if !opening::is_on() && step.is_none() {
                let is_there = lift == Vector::ZERO;
                let place = (!is_there).then_some(Place {
                    shift: lift,
                    clip: *viewport,
                });
                opening::draw_at(place, renderer, viewport, draw);
                continue;
            }
            // The letter rises out of the line, and the name comes down from it.
            let whole = layout.bounds() + lift;
            let line = whole.y + self.stand;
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
                height: self.stand,
                ..whole
            };
            let name = Rectangle {
                height: whole.height - self.stand - WIDTH,
                ..below
            };
            for (side, part, way) in [(above, letter, Way::Stands), (below, name, Way::Hangs)] {
                let missing = 1.0 - step.unwrap_or(1.0);
                let far = if way == Way::Stands {
                    self.stand
                } else {
                    -self.stand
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
