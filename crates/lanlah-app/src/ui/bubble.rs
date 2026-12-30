//! Something that somebody has to say, below their letter.
//!
//! The line under the letter comes down and lies around it. If it only stays for a while, the end of
//! the line comes closer as the time passes, so one can see how much of it is left. As long as the
//! pointer is there, it waits.

use std::time::Duration;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::time::Instant;
use iced::{Color, Event, Length, Padding, Point, Rectangle, Size, Theme, Vector, window};

use super::wire::{BEND, Path, Pen, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// How often the end of the line comes a little closer. Nobody sees the steps, and nothing has to be
/// drawn in between.
const STEP: Duration = Duration::from_millis(50);

/// Something below the letter of somebody.
pub(crate) struct Bubble<'a, Message> {
    content: Element<'a, Message>,
    /// Distance of the line from the side where reading begins, of the content from the line, and
    /// of both from the other side.
    inset: f32,
    gap: f32,
    far: f32,
    rtl: bool,
    line: Color,
    /// For how long it stays, and what happens then.
    stays: Option<(Duration, Message)>,
}

impl<'a, Message> Bubble<'a, Message> {
    /// Puts something below a letter whose middle is so far from the side, and leaves room next
    /// to the line and on the other side.
    pub(crate) fn new(
        ui: &Ui,
        content: impl Into<Element<'a, Message>>,
        (inset, gap, far): (f32, f32, f32),
    ) -> Self {
        Self {
            content: content.into(),
            inset,
            gap,
            far,
            rtl: ui.rtl(),
            line: ui.colors.line,
            stays: None,
        }
    }

    /// Lets it go after a while. The message has to take it away.
    pub(crate) fn stays(mut self, time: Duration, then: Message) -> Self {
        self.stays = Some((time, then));
        self
    }

    fn padding(&self) -> Padding {
        let (near, far) = (self.inset + self.gap, self.far);
        let (left, right) = if self.rtl { (far, near) } else { (near, far) };
        Padding {
            top: 2.0,
            right,
            bottom: 12.0,
            left,
        }
    }
}

struct State {
    left: Duration,
    /// When that was looked at.
    last: Option<Instant>,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Bubble<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let left = self
            .stays
            .as_ref()
            .map_or(Duration::ZERO, |(time, _)| *time);
        tree::State::new(State { left, last: None })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let padding = self.padding();
        let width = limits.max().width;
        let room = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY)).shrink(padding);
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, &room);
        let size = Size::new(width, node.size().height + padding.top + padding.bottom);
        let place = Point::new(padding.left, padding.top);
        Node::with_children(size, vec![node.move_to(place)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout.child(0), renderer, operation);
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.child(0),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let Some((time, then)) = &self.stays else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let passed = state.last.map_or(Duration::ZERO, |last| *now - last);
        state.last = Some(*now);
        if state.left.is_zero() {
            return;
        }
        if cursor.is_over(layout.bounds()) {
            state.left = *time;
        } else {
            // A window that was behind another one for a while was not drawn, and nobody saw it.
            state.left = state.left.saturating_sub(passed.min(4 * STEP));
        }
        if state.left.is_zero() {
            shell.publish(then.clone());
        } else {
            shell.request_redraw_at(*now + STEP);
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
        self.content.as_widget().mouse_interaction(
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.child(0),
            cursor,
            viewport,
        );
        let state = tree.state.downcast_ref::<State>();
        let share = self.stays.as_ref().map_or(1.0, |(time, _)| {
            state.left.as_secs_f32() / time.as_secs_f32()
        });
        let bounds = layout.bounds();
        let half = WIDTH / 2.0;
        let bottom = bounds.y + bounds.height - half;
        // It never becomes shorter than its bend.
        let length = (bounds.width - self.inset - self.far - BEND) * share + BEND;
        let (near, far) = if self.rtl {
            let near = bounds.x + bounds.width - self.inset;
            (near, near - length)
        } else {
            let near = bounds.x + self.inset;
            (near, near + length)
        };
        let corners = [
            Point::new(near, bounds.y + half),
            Point::new(near, bottom),
            Point::new(far, bottom),
        ];
        let mut pen = Pen::new();
        pen.line(&Path::through(&corners, BEND), WIDTH, self.line);
        pen.finish(renderer, *viewport);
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

impl<'a, Message: Clone + 'a> From<Bubble<'a, Message>> for Element<'a, Message> {
    fn from(bubble: Bubble<'a, Message>) -> Self {
        Self::new(bubble)
    }
}
