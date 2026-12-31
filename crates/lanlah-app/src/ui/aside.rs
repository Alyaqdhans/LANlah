//! Something with a small tool in its upper corner, which stays in sight.
//!
//! The tool gets its place first, so nothing can push it out. If the top of the thing is
//! scrolled away, the tool comes along down to the last line of it. After it was used, a sign
//! stands there for a moment.

use std::time::{Duration, Instant};

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::list::FADE;
use crate::render::Renderer;

/// How long the sign stands there.
const MOMENT: Duration = Duration::from_millis(1600);

/// Something with a tool.
pub(crate) struct Aside<'a, Message> {
    /// The thing, the tool, and what stands there instead once it was used.
    parts: [Element<'a, Message>; 3],
}

impl<'a, Message> Aside<'a, Message> {
    pub(crate) fn new(
        content: impl Into<Element<'a, Message>>,
        tool: impl Into<Element<'a, Message>>,
        done: impl Into<Element<'a, Message>>,
    ) -> Self {
        Self {
            parts: [content.into(), tool.into(), done.into()],
        }
    }
}

#[derive(Default)]
struct State {
    /// When the tool was used.
    used: Option<Instant>,
}

/// How far the tool has to come down to be in sight.
fn shift(layout: Layout<'_>, viewport: &Rectangle) -> Vector {
    let bounds = layout.bounds();
    let tool = layout.children().nth(1);
    let height = tool.map_or(0.0, |tool| tool.bounds().height);
    let most = (bounds.height - height).max(0.0);
    // Below the place where a list fades, or it would be hard to see.
    let top = viewport.y + FADE;
    Vector::new(0.0, (top - bounds.y).clamp(0.0, most).round())
}

impl<Message> Widget<Message, Theme, Renderer> for Aside<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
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
        let limits = limits.loose();
        let [content, tool, done] = &mut self.parts;
        let [below, beside, instead] = &mut tree.children[..] else {
            return Node::default();
        };
        let tool = tool.as_widget_mut().layout(beside, renderer, &limits);
        let done = done.as_widget_mut().layout(instead, renderer, &limits);
        let corner = tool.size();
        let left = limits.shrink(Size::new(corner.width, 0.0));
        let content = content.as_widget_mut().layout(below, renderer, &left);
        let size = Size::new(
            content.size().width + corner.width,
            content.size().height.max(corner.height),
        );
        let middle = |of: Size| {
            Point::new(
                size.width - corner.width + (corner.width - of.width) / 2.0,
                (corner.height - of.height) / 2.0,
            )
        };
        let (at, instead) = (middle(corner), middle(done.size()));
        Node::with_children(size, vec![content, tool.move_to(at), done.move_to(instead)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()).take(2) {
            part.as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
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
        let shift = shift(layout, viewport);
        let state = tree.state.downcast_mut::<State>();
        if let (Event::Window(window::Event::RedrawRequested(now)), Some(used)) =
            (event, state.used)
        {
            if now.duration_since(used) >= MOMENT {
                state.used = None;
            } else {
                shell.request_redraw_at(used + MOMENT);
            }
        }
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        let mut parts = parts.zip(layout.children());
        let content = parts.next();
        if let Some(((tool, tree), layout)) = parts.next() {
            let mut said = Vec::new();
            let mut own = Shell::new(&mut said);
            tool.as_widget_mut().update(
                tree,
                event,
                layout,
                cursor - shift,
                renderer,
                clipboard,
                &mut own,
                &(*viewport - shift),
            );
            if !own.is_empty() {
                state.used = Some(Instant::now());
                own.request_redraw();
            }
            shell.merge(own, |message| message);
        }
        if shell.is_event_captured() {
            return;
        }
        if let Some(((content, tree), layout)) = content {
            content.as_widget_mut().update(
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
        let shift = shift(layout, viewport);
        let ask = |index: usize, cursor, viewport: &Rectangle| {
            let (part, tree) = (self.parts.get(index)?, tree.children.get(index)?);
            let layout = layout.children().nth(index)?;
            let part = part.as_widget();
            Some(part.mouse_interaction(tree, layout, cursor, viewport, renderer))
        };
        let tool = ask(1, cursor - shift, &(*viewport - shift)).unwrap_or_default();
        if tool == mouse::Interaction::None {
            ask(0, cursor, viewport).unwrap_or_default()
        } else {
            tool
        }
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
        let shift = shift(layout, viewport);
        let is_used = tree.state.downcast_ref::<State>().used.is_some();
        let draw = |index: usize, renderer: &mut Renderer, cursor, viewport: &Rectangle| {
            let (Some(part), Some(tree)) = (self.parts.get(index), tree.children.get(index)) else {
                return;
            };
            if let Some(layout) = layout.children().nth(index) {
                let part = part.as_widget();
                part.draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        };
        draw(0, renderer, cursor, viewport);
        let index = if is_used { 2 } else { 1 };
        renderer.with_translation(shift, |renderer| {
            draw(index, renderer, cursor - shift, &(*viewport - shift));
        });
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        let shift = shift(layout, viewport);
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        let all = parts.zip(layout.children()).take(2).enumerate();
        let mut found = all.filter_map(|(index, ((part, tree), layout))| {
            let shift = if index == 1 { shift } else { Vector::ZERO };
            part.as_widget_mut().overlay(
                tree,
                layout,
                renderer,
                &(*viewport - shift),
                translation + shift,
            )
        });
        found.next()
    }
}

impl<'a, Message: 'a> From<Aside<'a, Message>> for Element<'a, Message> {
    fn from(aside: Aside<'a, Message>) -> Self {
        Self::new(aside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_comes_along_but_never_leaves() {
        let node = Node::with_children(
            Size::new(300.0, 200.0),
            vec![
                Node::new(Size::new(260.0, 200.0)),
                Node::new(Size::new(40.0, 40.0)),
            ],
        );
        let layout = Layout::new(&node);
        let seen = |y| {
            shift(
                layout,
                &Rectangle::new(Point::new(0.0, y), Size::new(300.0, 90.0)),
            )
            .y
        };
        assert_eq!(seen(-50.0), 0.0);
        assert_eq!(seen(70.0), 70.0 + FADE);
        assert_eq!(seen(190.0), 160.0);
    }
}
