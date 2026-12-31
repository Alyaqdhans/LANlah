//! Something small in front of a row, which is only there while the pointer is on that row.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector};

use super::Element;
use crate::render::Renderer;

/// A row with a word in front of it.
pub(crate) struct Whisper<'a, Message> {
    /// The row, and the word.
    parts: [Element<'a, Message>; 2],
    /// Where the word ends, from the side where reading begins, and how far down it stands.
    end: f32,
    down: f32,
    rtl: bool,
}

impl<'a, Message> Whisper<'a, Message> {
    pub(crate) fn new(
        row: impl Into<Element<'a, Message>>,
        word: impl Into<Element<'a, Message>>,
        end: f32,
        down: f32,
        rtl: bool,
    ) -> Self {
        Self {
            parts: [row.into(), word.into()],
            end,
            down,
            rtl,
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Whisper<'_, Message> {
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
        let [row, word] = &mut self.parts;
        let row = row
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let room = Limits::new(Size::ZERO, Size::new(self.end, f32::INFINITY));
        let word = word
            .as_widget_mut()
            .layout(&mut tree.children[1], renderer, &room);
        let size = row.size();
        let x = if self.rtl {
            size.width - self.end
        } else {
            self.end - word.size().width
        };
        let word = word.move_to(Point::new(x, self.down));
        Node::with_children(size, vec![row, word])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let row = self.parts[0].as_widget_mut();
        row.operate(&mut tree.children[0], layout.child(0), renderer, operation);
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
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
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
        let row = self.parts[0].as_widget();
        let layout = layout.child(0);
        row.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        // The list draws everything anew as soon as the pointer is on another row.
        let count = if cursor.is_over(layout.bounds()) {
            2
        } else {
            1
        };
        let parts = self.parts.iter().zip(&tree.children).zip(layout.children());
        for ((part, tree), layout) in parts.take(count) {
            let part = part.as_widget();
            part.draw(tree, renderer, theme, style, layout, cursor, viewport);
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

impl<'a, Message: 'a> From<Whisper<'a, Message>> for Element<'a, Message> {
    fn from(whisper: Whisper<'a, Message>) -> Self {
        Self::new(whisper)
    }
}
