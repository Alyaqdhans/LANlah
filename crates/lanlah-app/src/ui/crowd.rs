//! Everybody who is around, standing on the line.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector};

use super::Element;
use super::switchboard::{Contact, Socket};
use super::wire::WIDTH;
use crate::render::Renderer;

/// Room between two rows of people.
const SPACING: f32 = 28.0;

/// Tiles of the same size that fill as many rows as they need. The line passes
/// through every row at the same height.
pub(crate) struct Crowd<'a, Message> {
    people: Vec<Element<'a, Message>>,
    cell: f32,
    /// Where the line passes, from the top of a tile.
    stand: f32,
    rtl: bool,
    socket: Socket,
}

impl<'a, Message> Crowd<'a, Message> {
    /// Tells `socket` where the line has to pass.
    pub(crate) const fn new(
        people: Vec<Element<'a, Message>>,
        cell: f32,
        stand: f32,
        rtl: bool,
        socket: Socket,
    ) -> Self {
        Self {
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
                nodes.push(node.move_to(Point::new(x, y)));
            }
            y += height + SPACING;
        }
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
        let state = tree.state.downcast_ref::<State>();
        let top = layout.bounds().y + self.stand + WIDTH / 2.0;
        let heights = state.rows.iter().map(|row| top + row);
        self.socket.set(Contact::Everybody(heights.collect()));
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
        for ((person, tree), layout) in self
            .people
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            person
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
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
