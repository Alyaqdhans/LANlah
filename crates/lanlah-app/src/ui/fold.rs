//! Something that unfolds below what it belongs to, and folds up again.
//!
//! Whatever lies below gives way step by step, and one sees where it comes from and where it
//! has gone. The application only says whether it is there: once it is not, its last picture is
//! folded up. If it becomes higher or lower while it is there, that does not jump either.

use std::cell::RefCell;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::motion::{Pace, Spring, UNROLL};
use crate::render::{Afterimage, Renderer};

/// Something that is there or not.
pub(crate) struct Fold<'a, Message> {
    content: Option<Element<'a, Message>>,
}

impl<'a, Message> Fold<'a, Message> {
    /// Keep it where it is while there is nothing in it. Otherwise nothing can fold up.
    pub(crate) fn new(content: Option<impl Into<Element<'a, Message>>>) -> Self {
        Self {
            content: content.map(Into::into),
        }
    }
}

struct State {
    /// How much of it can be seen, from its upper end.
    height: Spring,
    /// The size of all of it, the last time it was there.
    size: Size,
    /// Whether it has ever been laid out.
    is_known: bool,
    pace: Pace,
    /// What it looked like the last time, and where that was.
    seen: RefCell<Option<(Point, Afterimage)>>,
}

impl State {
    /// How high it is after a change from `self.size` to `size`, or without anything in it.
    fn aim(&mut self, size: Option<Size>) -> Size {
        let height = size.map_or(0.0, |size| size.height);
        if self.is_known {
            if !self.height.aims_at(height) {
                self.height.aim(height);
            }
        } else {
            // Whatever comes into sight is the way it is.
            self.is_known = true;
            self.height.jump(height);
        }
        let shown = self.height.value().max(0.0).round();
        if let Some(size) = size {
            self.size = size;
        } else if shown < 1.0 {
            self.size = Size::ZERO;
        }
        Size::new(self.size.width, shown)
    }

    fn is_whole(&self) -> bool {
        !self.height.is_moving()
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Fold<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            height: Spring::at(0.0, UNROLL),
            size: Size::ZERO,
            is_known: false,
            pace: Pace::default(),
            seen: RefCell::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.content.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(self.content.as_slice());
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_mut().zip(tree.children.first_mut());
        let node = content.map(|(content, tree)| {
            let limits = Limits::new(Size::ZERO, Size::new(limits.max().width, f32::INFINITY));
            content.as_widget_mut().layout(tree, renderer, &limits)
        });
        let state = tree.state.downcast_mut::<State>();
        let size = state.aim(node.as_ref().map(Node::size));
        Node::with_children(size, node.into_iter().collect())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_mut().zip(tree.children.first_mut());
        if let Some((content, tree)) = content {
            content
                .as_widget_mut()
                .operate(tree, layout.child(0), renderer, operation);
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
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if state.height.is_moving() {
                let seconds = state.pace.tick(*now);
                // The same picture is prepared once more after that, and has nothing new then.
                if seconds > 0.0 {
                    state.height.step(seconds);
                    shell.invalidate_layout();
                }
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
        let content = self.content.as_mut().zip(tree.children.first_mut());
        if let Some((content, tree)) = content {
            // Nobody can press what is still covered.
            let cursor = if cursor.is_over(layout.bounds()) || state.is_whole() {
                cursor
            } else {
                mouse::Cursor::Unavailable
            };
            content.as_widget_mut().update(
                tree,
                event,
                layout.child(0),
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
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
        let content = self.content.as_ref().zip(tree.children.first());
        let content = content.filter(|_| cursor.is_over(layout.bounds()));
        content.map_or(mouse::Interaction::None, |(content, tree)| {
            let content = content.as_widget();
            content.mouse_interaction(tree, layout.child(0), cursor, viewport, renderer)
        })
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
        let bounds = layout.bounds();
        let clip = bounds.intersection(viewport);
        let clip = clip.filter(|clip| clip.height >= 1.0);
        let Some((content, tree)) = self.content.as_ref().zip(tree.children.first()) else {
            // It is gone, so only its picture folds up.
            if let Some((place, image)) = &*state.seen.borrow()
                && let Some(clip) = clip
            {
                let shift = bounds.position() - *place;
                renderer.with_layer(clip, |renderer| {
                    renderer.with_translation(shift, |renderer| {
                        renderer.recall(image, &(clip - shift));
                    });
                });
            }
            if state.is_whole() {
                state.seen.take();
            }
            return;
        };
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            let layout = layout.child(0);
            let content = content.as_widget();
            let image = renderer.remember(|renderer| {
                content.draw(tree, renderer, theme, style, layout, cursor, viewport);
            });
            state.seen.replace(Some((bounds.position(), image)));
        };
        if state.is_whole() {
            draw(renderer, viewport);
        } else if let Some(clip) = clip {
            renderer.with_layer(clip, |renderer| draw(renderer, &clip));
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
        let (content, tree) = self.content.as_mut().zip(tree.children.first_mut())?;
        content
            .as_widget_mut()
            .overlay(tree, layout.child(0), renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Fold<'a, Message>> for Element<'a, Message> {
    fn from(fold: Fold<'a, Message>) -> Self {
        Self::new(fold)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            height: Spring::at(0.0, UNROLL),
            size: Size::ZERO,
            is_known: false,
            pace: Pace::default(),
            seen: RefCell::default(),
        }
    }

    #[test]
    fn what_was_there_before_does_not_move() {
        let mut state = state();
        assert_eq!(state.aim(None), Size::ZERO);
        let mut state = self::state();
        let size = Size::new(200.0, 80.0);
        assert_eq!(state.aim(Some(size)), size);
        assert!(state.is_whole());
    }

    #[test]
    fn it_unfolds_and_folds_up_again() {
        let mut state = state();
        state.aim(None);
        let size = Size::new(200.0, 80.0);
        assert_eq!(state.aim(Some(size)), Size::new(200.0, 0.0));
        let mut before = 0.0;
        for _ in 0..60 {
            state.height.step(1.0 / 60.0);
            let shown = state.aim(Some(size));
            assert!(shown.height >= before && shown.height <= 80.0);
            before = shown.height;
        }
        assert!(state.is_whole() && (before - 80.0).abs() < 0.01);
        // While it folds up, it is as wide as it was.
        let shown = state.aim(None);
        assert_eq!(shown, size);
        state.height.step(0.05);
        let shown = state.aim(None);
        assert!(shown.width > 199.0 && shown.height > 1.0 && shown.height < 80.0);
        for _ in 0..60 {
            state.height.step(1.0 / 60.0);
            state.aim(None);
        }
        assert_eq!(state.aim(None), Size::ZERO);
    }
}
