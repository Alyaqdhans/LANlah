//! What is gone but can still be seen: it goes back to where it came from.
//!
//! Whatever is closed is gone for the application at once, and nobody has to wait for anything.
//! Its last picture stays here for a moment and is rolled up, so that one sees where it went.

use std::cell::RefCell;
use std::time::Duration;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::time::Instant;
use iced::{Event, Length, Rectangle, Size, Theme, window};

use super::Element;
use super::motion::{self, Pace, Spring};
use crate::render::Renderer;

/// How long something takes to go. It leaves faster than it came.
const LEAVE: f32 = 0.17;
/// Nobody misses what is left then.
pub(super) const GONE: f32 = 0.015;
/// After this time, it has gone together with its window, and nobody wants to see it in the next.
const FORGOTTEN: Duration = Duration::from_millis(300);

type Paint = Box<dyn Fn(&mut Renderer, &Rectangle, f32)>;

struct Ghost {
    /// How much of it is still there, from 0 to 1.
    share: Spring,
    since: Instant,
    /// Whether anybody has seen it going.
    is_seen: bool,
    paint: Paint,
}

thread_local! {
    static GHOSTS: RefCell<Vec<Ghost>> = const { RefCell::new(Vec::new()) };
}

/// Lets something go that was there to this share. `paint` draws what is left of it.
pub(crate) fn leave(share: f32, paint: impl Fn(&mut Renderer, &Rectangle, f32) + 'static) {
    leave_within(LEAVE, share, paint);
}

/// The same for something large, which takes its time.
pub(crate) fn leave_within(
    seconds: f32,
    share: f32,
    paint: impl Fn(&mut Renderer, &Rectangle, f32) + 'static,
) {
    if !motion::is_allowed() || share < 0.02 {
        return;
    }
    let mut spring = Spring::at(share, seconds);
    spring.aim(0.0);
    let ghost = Ghost {
        share: spring,
        since: Instant::now(),
        is_seen: false,
        paint: Box::new(paint),
    };
    // Whatever goes when the application ends does not need a farewell.
    let _ = GHOSTS.try_with(|ghosts| ghosts.borrow_mut().push(ghost));
}

/// Draws whatever is going, above everything it was above of.
pub(crate) struct Ghosts;

#[derive(Default)]
struct State {
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Ghosts {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        GHOSTS.with_borrow_mut(|ghosts| {
            if ghosts.is_empty() {
                state.pace.rest();
                return;
            }
            let seconds = state.pace.tick(*now);
            ghosts.retain_mut(|ghost| {
                let is_late = now.saturating_duration_since(ghost.since) > FORGOTTEN;
                if is_late && !std::mem::replace(&mut ghost.is_seen, true) {
                    return false;
                }
                ghost.is_seen = true;
                ghost.share.step(seconds);
                ghost.share.value() > GONE
            });
            shell.request_redraw();
        });
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        GHOSTS.with_borrow(|ghosts| {
            for ghost in ghosts {
                // Or the words of one would shine through the next.
                renderer.with_layer(*viewport, |renderer| {
                    (ghost.paint)(renderer, viewport, ghost.share.value());
                });
            }
        });
    }
}

impl<'a, Message: 'a> From<Ghosts> for Element<'a, Message> {
    fn from(ghosts: Ghosts) -> Self {
        Self::new(ghosts)
    }
}
