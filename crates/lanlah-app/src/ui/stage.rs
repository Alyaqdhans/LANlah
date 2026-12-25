//! People who talk to each other, next to each other on the line.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector};

use super::Element;
use super::bowstring::Tune;
use super::loudness::Loudness;
use super::switchboard::{Footing, Socket, Track};
use super::wire::WIDTH;
use crate::render::Renderer;

/// How much wider than a letter the part of the line is that swings below it.
const ROOM: f32 = 9.0;
/// The narrowest place for a person.
const NARROWEST: f32 = 58.0;
/// The widest one.
const WIDEST: f32 = 150.0;

/// Somebody on the line.
pub(crate) struct Speaker<'a, Message> {
    pub(crate) content: Element<'a, Message>,
    /// Tells people apart.
    pub(crate) key: u64,
    /// Width of the letter, which stands where reading starts.
    pub(crate) width: f32,
    /// How loud they are while they talk.
    pub(crate) loudness: Loudness,
    /// What the line plays below them while nobody has answered.
    pub(crate) tune: Option<Tune>,
}

/// A row of people, and something at the end of it.
pub(crate) struct Stage<'a, Message> {
    /// Everybody, and last what stands at the end.
    items: Vec<Element<'a, Message>>,
    footings: Vec<(u64, f32, Loudness, Option<Tune>)>,
    /// Where the line passes, from the top.
    stand: f32,
    rtl: bool,
    socket: Socket,
}

impl<'a, Message> Stage<'a, Message> {
    /// Tells `socket` where the line has to pass and swing.
    pub(crate) fn new(
        people: Vec<Speaker<'a, Message>>,
        end: Element<'a, Message>,
        stand: f32,
        rtl: bool,
        socket: Socket,
    ) -> Self {
        let mut items = Vec::with_capacity(people.len() + 1);
        let mut footings = Vec::with_capacity(people.len());
        for speaker in people {
            footings.push((speaker.key, speaker.width, speaker.loudness, speaker.tune));
            items.push(speaker.content);
        }
        items.push(end);
        Self {
            items,
            footings,
            stand,
            rtl,
            socket,
        }
    }
}

/// Where something has to be so that it is `start` away from the side where
/// reading begins.
fn place(start: f32, own: f32, width: f32, rtl: bool) -> f32 {
    if rtl { width - start - own } else { start }
}

impl<Message> Widget<Message, Theme, Renderer> for Stage<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.items);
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
        let Some((end, people)) = self.items.split_last_mut() else {
            return layout::Node::new(Size::new(width, 0.0));
        };
        let Some((end_tree, trees)) = tree.children.split_last_mut() else {
            return layout::Node::new(Size::new(width, 0.0));
        };
        let loose = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let end = end.as_widget_mut().layout(end_tree, renderer, &loose);
        let end_size = end.size();
        let room = (width - end_size.width) / people.len().max(1) as f32;
        let cell = room.clamp(NARROWEST, WIDEST);
        let mut height = self.stand + WIDTH;
        let mut nodes = Vec::with_capacity(people.len() + 1);
        for (position, (person, tree)) in people.iter_mut().zip(trees).enumerate() {
            let limits = layout::Limits::new(Size::ZERO, Size::new(cell, f32::INFINITY));
            let node = person.as_widget_mut().layout(tree, renderer, &limits);
            height = height.max(node.size().height);
            let x = place(position as f32 * cell, node.size().width, width, self.rtl);
            nodes.push(node.move_to(Point::new(x, 0.0)));
        }
        // What stands at the end stands on the line as well.
        let x = place(width - end_size.width, end_size.width, width, self.rtl);
        let y = self.stand + WIDTH / 2.0 - end_size.height;
        nodes.push(end.move_to(Point::new(x, y)));
        layout::Node::with_children(Size::new(width, height), nodes)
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
            for ((item, tree), layout) in self
                .items
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                item.as_widget_mut()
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
        for ((item, tree), layout) in self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            item.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        let people = self
            .footings
            .iter()
            .zip(layout.children())
            .map(|((key, width, loudness, tune), layout)| {
                let place = layout.bounds();
                let start = if self.rtl {
                    place.x + place.width - width
                } else {
                    place.x
                };
                Footing {
                    key: *key,
                    from: start - ROOM,
                    to: start + width + ROOM,
                    loudness: loudness.get(),
                    tune: *tune,
                }
            })
            .collect();
        self.socket.lay(Track {
            y: layout.bounds().y + self.stand + WIDTH / 2.0,
            people,
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((item, tree), layout)| {
                item.as_widget()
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
        for ((item, tree), layout) in self.items.iter().zip(&tree.children).zip(layout.children()) {
            item.as_widget()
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
            &mut self.items,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Stage<'a, Message>> for Element<'a, Message> {
    fn from(stage: Stage<'a, Message>) -> Self {
        Self::new(stage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_stand_equally_far_apart_in_both_directions() {
        // Whoever has a long name takes more room, but does not push anybody away.
        for (position, own) in [103.0, 27.0, 34.0].into_iter().enumerate() {
            let start = position as f32 * WIDEST;
            let left = place(start, own, 720.0, false);
            let right = place(start, own, 720.0, true);
            assert!((left - (720.0 - (right + own))).abs() < f32::EPSILON);
        }
    }
}
