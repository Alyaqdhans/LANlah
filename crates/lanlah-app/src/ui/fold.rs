//! Something that unfolds below what it belongs to, and folds up again.
//!
//! Whatever lies below gives way step by step, and one sees where it comes from and where it
//! has gone. The application only says whether it is there: once it is not, its last picture is
//! folded up. If it becomes higher or lower while it is there, that does not jump either.
//!
//! A single one has to stay where it is while there is nothing in it. Among many things that come
//! and go, a [`Pile`](super::pile::Pile) takes care of that.

use std::cell::RefCell;
use std::hash::Hash;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::list::{Key, key_of};
use super::motion::{Pace, Spring, UNROLL};
use crate::render::{Afterimage, Renderer};

/// Something that is there or not.
pub(crate) struct Fold<'a, Message> {
    content: Option<Element<'a, Message>>,
    name: Option<Key>,
    hangs: bool,
}

impl<'a, Message> Fold<'a, Message> {
    /// Keep it where it is while there is nothing in it. Otherwise nothing can fold up.
    pub(crate) fn new(content: Option<impl Into<Element<'a, Message>>>) -> Self {
        Self {
            content: content.map(Into::into),
            name: None,
            hangs: false,
        }
    }

    /// What is left of something that is gone.
    pub(super) const fn empty() -> Self {
        Self {
            content: None,
            name: None,
            hangs: false,
        }
    }

    /// It hangs from above and is rolled up, instead of being covered from below. It also has to
    /// get along with the room there is.
    pub(crate) const fn hanging(mut self) -> Self {
        self.hangs = true;
        self
    }
}

/// Something that a [`Pile`](super::pile::Pile) finds again among everything else by its name.
pub(crate) fn named<'a, Message: 'a>(
    name: impl Hash,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let fold = Fold {
        content: Some(content.into()),
        name: Some(key_of(name)),
        hangs: false,
    };
    fold.into()
}

pub(super) fn is_fold(tree: &Tree) -> bool {
    tree.tag == tree::Tag::of::<State>()
}

/// Whether something can fold by itself.
pub(super) fn can_fold<Message>(element: &Element<'_, Message>) -> bool {
    element.as_widget().tag() == tree::Tag::of::<State>()
}

/// What something is called, if it is a fold with a name.
pub(super) fn name_of<Message>(element: &Element<'_, Message>) -> Option<Key> {
    let state = can_fold(element).then(|| element.as_widget().state());
    state.and_then(|state| state.downcast_ref::<State>().name)
}

/// Something has come to others that were there already, so it unfolds.
pub(super) fn arrive(tree: &mut Tree) {
    let state = tree.state.downcast_mut::<State>();
    (state.last, state.is_told) = (Last::Empty, true);
}

/// Whether there is still something to see of it.
pub(super) fn is_seen(tree: &Tree) -> bool {
    tree.state.downcast_ref::<State>().height.value() >= 1.0
}

/// How much of it can be seen, from nothing to 1.
pub(super) fn share(tree: &Tree) -> f32 {
    let state = tree.state.downcast_ref::<State>();
    if state.size.height > 0.0 {
        (state.height.value() / state.size.height).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// How long something is marked that somebody has looked for, in seconds.
const FOUND: f32 = 2.4;

/// What it was like the last time it was laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// That never happened, or only in another width.
    Unknown,
    /// There was nothing in it.
    Empty,
    /// There was something in it.
    Full,
}

struct State {
    name: Option<Key>,
    /// For how long it is still marked, because somebody has looked for it.
    found: Option<f32>,
    /// How much of it can be seen, from its upper end.
    height: Spring,
    /// The size of all of it, the last time it was there.
    size: Size,
    /// How wide it could be then.
    room: Option<f32>,
    /// Whether the application has said something new about it since then.
    is_told: bool,
    last: Last,
    /// Whether it hangs, so that somebody can pull at it.
    hangs: bool,
    pace: Pace,
    /// What it looked like the last time, and where that was.
    seen: RefCell<Option<(Point, Afterimage)>>,
}

impl State {
    fn new(name: Option<Key>) -> Self {
        Self {
            name,
            found: None,
            height: Spring::at(0.0, UNROLL),
            size: Size::ZERO,
            room: None,
            is_told: false,
            last: Last::Unknown,
            hangs: false,
            pace: Pace::default(),
            seen: RefCell::default(),
        }
    }

    /// In another width, everything has another height. That is nothing to look at.
    fn fit(&mut self, room: f32) {
        let before = self.room.replace(room);
        if before.is_some_and(|before| (before - room).abs() > 0.5) {
            self.last = Last::Unknown;
        }
    }

    /// How high it is after a change from `self.size` to `size`, or without anything in it.
    fn aim(&mut self, size: Option<Size>) -> Size {
        let height = size.map_or(0.0, |size| size.height);
        let is_told = std::mem::take(&mut self.is_told);
        let now = if size.is_some() {
            Last::Full
        } else {
            Last::Empty
        };
        let last = std::mem::replace(&mut self.last, now);
        // Whoever pulls at it has it in their hand, and it has to stay there.
        let is_pulled = self.hangs && (last, now) == (Last::Full, Last::Full);
        let is_news = is_told || self.height.is_moving();
        if last == Last::Unknown || is_pulled || !is_news {
            // Whatever comes into sight is the way it is. And if something in it moves already,
            // that is movement enough.
            self.height.jump(height);
        } else if !self.height.aims_at(height) {
            self.height.aim(height);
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
        tree::State::new(State::new(self.name))
    }

    fn children(&self) -> Vec<Tree> {
        self.content.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.state.downcast_mut::<State>().is_told = true;
        tree.diff_children(self.content.as_slice());
    }

    fn size(&self) -> Size<Length> {
        let width = self.content.as_ref();
        let width = width.map(|content| content.as_widget().size().width);
        Size::new(width.unwrap_or(Length::Shrink), Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let room = limits.max().width;
        let content = self.content.as_mut().zip(tree.children.first_mut());
        let height = if self.hangs {
            limits.max().height
        } else {
            f32::INFINITY
        };
        let node = content.map(|(content, tree)| {
            let limits = Limits::new(Size::ZERO, Size::new(room, height));
            content.as_widget_mut().layout(tree, renderer, &limits)
        });
        let state = tree.state.downcast_mut::<State>();
        state.fit(room);
        state.hangs = self.hangs;
        let size = state.aim(node.as_ref().map(Node::size));
        let node = node.map(|node| {
            let up = size.height - node.size().height;
            node.move_to(Point::new(0.0, if self.hangs { up } else { 0.0 }))
        });
        Node::with_children(size, node.into_iter().collect())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(name) = self.name
            && super::steer::name(operation, layout.bounds(), name)
        {
            tree.state.downcast_mut::<State>().found = Some(FOUND);
        }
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(left) = state.found
        {
            let left = left - state.pace.tick(*now);
            state.found = (left > 0.0).then_some(left);
            shell.request_redraw();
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
                let up = if self.hangs {
                    bounds.height - state.size.height
                } else {
                    0.0
                };
                let shift = bounds.position() - *place + Vector::new(0.0, up);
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
        if let Some(left) = state.found {
            let mark = renderer::Quad {
                bounds: bounds.expand([0.0, 10.0]),
                ..renderer::Quad::default()
            };
            let color = theme.palette().primary;
            renderer.fill_quad(mark, color.scale_alpha(0.2 * (left / FOUND).min(1.0)));
        }
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            let layout = layout.child(0);
            let content = content.as_widget();
            let image = renderer.remember(|renderer| {
                content.draw(tree, renderer, theme, style, layout, cursor, viewport);
            });
            state.seen.replace(Some((layout.position(), image)));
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

    #[test]
    fn what_was_there_before_does_not_move() {
        let mut state = State::new(None);
        assert_eq!(state.aim(None), Size::ZERO);
        let mut state = State::new(None);
        let size = Size::new(200.0, 80.0);
        assert_eq!(state.aim(Some(size)), size);
        assert!(state.is_whole());
    }

    #[test]
    fn whoever_comes_to_others_unfolds() {
        let row = named::<()>("row", iced::widget::Space::new());
        let mut tree = Tree::new(&row);
        arrive(&mut tree);
        let state = tree.state.downcast_mut::<State>();
        state.fit(400.0);
        let size = Size::new(200.0, 80.0);
        assert_eq!(state.aim(Some(size)), Size::new(200.0, 0.0));
        assert!(!state.is_whole());
    }

    #[test]
    fn a_narrower_window_is_nothing_to_look_at() {
        let mut state = State::new(None);
        state.fit(400.0);
        state.aim(Some(Size::new(200.0, 80.0)));
        // The same width again, but more text.
        state.fit(400.0);
        state.is_told = true;
        assert_eq!(
            state.aim(Some(Size::new(200.0, 100.0))),
            Size::new(200.0, 80.0)
        );
        // And now there is less room for it.
        state.fit(300.0);
        let size = Size::new(150.0, 120.0);
        assert_eq!(state.aim(Some(size)), size);
        assert!(state.is_whole());
    }

    #[test]
    fn what_unfolds_in_it_is_followed() {
        let mut state = State::new(None);
        state.aim(Some(Size::new(200.0, 80.0)));
        for height in [84.0, 97.0, 110.0] {
            let size = Size::new(200.0, height);
            assert_eq!(state.aim(Some(size)), size);
        }
        assert!(state.is_whole());
    }

    #[test]
    fn what_hangs_stays_in_the_hand_that_pulls_at_it() {
        let mut state = State::new(None);
        state.hangs = true;
        state.aim(None);
        // It comes down by itself.
        state.is_told = true;
        assert_eq!(state.aim(Some(Size::new(200.0, 80.0))).height, 0.0);
        // Every step of the hand is told by the application, and nothing may be behind it.
        for height in [81.0, 140.0, 60.0, 300.0] {
            let size = Size::new(200.0, height);
            state.is_told = true;
            assert_eq!(state.aim(Some(size)), size);
            assert!(state.is_whole());
        }
        // Without anything in it, it is rolled up as before.
        state.is_told = true;
        assert_eq!(state.aim(None).height, 300.0);
        state.height.step(0.05);
        let left = state.aim(None).height;
        assert!(left > 1.0 && left < 300.0, "{left}");
    }

    #[test]
    fn it_unfolds_and_folds_up_again() {
        let mut state = State::new(None);
        state.aim(None);
        let size = Size::new(200.0, 80.0);
        state.is_told = true;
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
        state.is_told = true;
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
