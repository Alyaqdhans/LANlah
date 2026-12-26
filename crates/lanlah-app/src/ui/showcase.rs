//! A single picture with as much room as there is.
//!
//! The wheel brings it closer, right where the pointer is, and it can be moved around then.

use std::path::PathBuf;
use std::sync::Arc;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::mouse::click;
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::gallery::{self, Exhibit, LONGEST, Player};
use super::motion::{self, GLIDE, Pace, SCROLL, Spring};
use super::press::{self, Look};
use crate::render::Renderer;

/// How much closer a picture comes with every step of the wheel.
const STEP: f32 = 1.25;
/// Dots on the screen for a dot of the picture when it cannot come any closer.
const CLOSEST: f32 = 8.0;
/// How much closer a double click brings something that is at its full size already.
const CLOSER: f32 = 2.5;

/// A picture with as much room as there is.
pub(crate) struct Showcase<Message> {
    path: PathBuf,
    /// Its full size.
    size: (u32, u32),
    density: f32,
    /// What happens when somebody presses next to it.
    on_leave: Message,
}

impl<Message> Showcase<Message> {
    pub(crate) const fn new(
        path: PathBuf,
        size: (u32, u32),
        density: f32,
        on_leave: Message,
    ) -> Self {
        Self {
            path,
            size,
            density,
            on_leave,
        }
    }

    /// Its size in units if all of it can be seen. Nothing is made larger for that.
    fn fitted(&self, room: Size) -> Size {
        let width = self.size.0.max(1) as f32 / self.density;
        let height = self.size.1.max(1) as f32 / self.density;
        let scale = (room.width / width).min(room.height / height).min(1.0);
        Size::new(width * scale, height * scale)
    }

    /// How close it can come, compared with that.
    fn closest(&self, room: Size) -> f32 {
        let natural = self.size.0.max(1) as f32 / self.density / self.fitted(room).width;
        natural * CLOSEST
    }
}

struct State {
    path: PathBuf,
    /// How close it is. At 1, all of it can be seen.
    scale: Spring,
    /// How far its middle is from the middle of the room.
    x: Spring,
    y: Spring,
    shown: Spring,
    pace: Pace,
    /// Where the pointer has taken hold of it.
    hold: Option<Point>,
    /// Whether it was moved since then.
    has_moved: bool,
    last_click: Option<mouse::Click>,
    movie: Option<Player>,
}

impl State {
    const fn new(path: PathBuf) -> Self {
        Self {
            path,
            scale: Spring::at(1.0, SCROLL),
            x: Spring::at(0.0, SCROLL),
            y: Spring::at(0.0, SCROLL),
            shown: Spring::at(0.0, GLIDE),
            pace: Pace::resting(),
            hold: None,
            has_moved: false,
            last_click: None,
            movie: None,
        }
    }

    /// Where it is.
    fn place(&self, bounds: Rectangle, fitted: Size) -> Rectangle {
        let scale = self.scale.value();
        let size = Size::new(fitted.width * scale, fitted.height * scale);
        let middle = bounds.center() + Vector::new(self.x.value(), self.y.value());
        let corner = middle - Vector::new(size.width / 2.0, size.height / 2.0);
        Rectangle::new(corner, size)
    }

    /// Goes closer or further away, without moving what is at `at`, which is counted from
    /// the middle of the room.
    fn approach(&mut self, times: f32, at: Vector, room: Size, fitted: Size, closest: f32) {
        let before = self.scale.target();
        let after = (before * times).clamp(1.0, closest.max(1.0));
        let share = after / before;
        let x = at.x - (at.x - self.x.target()) * share;
        let y = at.y - (at.y - self.y.target()) * share;
        self.scale.aim(after);
        let (x, y) = held(Vector::new(x, y), after, room, fitted);
        self.x.aim(x);
        self.y.aim(y);
    }
}

/// Keeps the edges of a picture from leaving the room further than necessary.
fn held(middle: Vector, scale: f32, room: Size, fitted: Size) -> (f32, f32) {
    let slack = |own: f32, room: f32| ((own * scale - room) / 2.0).max(0.0);
    let (x, y) = (
        slack(fitted.width, room.width),
        slack(fitted.height, room.height),
    );
    (middle.x.clamp(-x, x), middle.y.clamp(-y, y))
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Showcase<Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.path.clone()))
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.path != self.path {
            *state = State::new(self.path.clone());
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        Node::new(limits.max())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per event reads best in one place"
    )]
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let room = bounds.size();
        let fitted = self.fitted(room);
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 60.0,
                };
                let times = STEP.powf(lines.clamp(-4.0, 4.0));
                let at = at - bounds.center();
                state.approach(times, at, room, fitted, self.closest(room));
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                state.hold = Some(at);
                state.has_moved = false;
                let click = mouse::Click::new(at, mouse::Button::Left, state.last_click);
                state.last_click = Some(click);
                let is_on_it = state.place(bounds, fitted).contains(at);
                if click.kind() == click::Kind::Double && is_on_it {
                    let natural = self.closest(room) / CLOSEST;
                    let times = if state.scale.target() > 1.01 {
                        0.0
                    } else if natural > 1.1 {
                        natural
                    } else {
                        CLOSER
                    };
                    let at = at - bounds.center();
                    state.approach(times, at, room, fitted, self.closest(room));
                    state.has_moved = true;
                    shell.request_redraw();
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let Some(from) = state.hold else {
                    return;
                };
                let by = *position - from;
                if state.scale.target() > 1.01 && (state.has_moved || by.x.hypot(by.y) > 3.0) {
                    let middle = Vector::new(state.x.target() + by.x, state.y.target() + by.y);
                    let (x, y) = held(middle, state.scale.target(), room, fitted);
                    // It stays right below the finger.
                    state.x.jump(x);
                    state.y.jump(y);
                    state.hold = Some(*position);
                    state.has_moved = true;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(at) = state.hold.take()
                    && !state.has_moved
                    && !state.place(bounds, fitted).contains(at)
                {
                    shell.publish(self.on_leave.clone());
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                let wanted = self.wanted(state, fitted);
                let exhibit = gallery::exhibit(&self.path, wanted);
                if let Exhibit::Here { is_moving, .. } = exhibit {
                    state.shown.aim(1.0);
                    if is_moving && motion::is_allowed() && !motion::is_aside() {
                        let movie = state.movie.get_or_insert_with(|| {
                            let room = self.dots(fitted);
                            Player::new(&self.path, room, *now)
                        });
                        if let Some(next) = movie.go_on(*now) {
                            shell.request_redraw_at(next);
                        }
                    }
                }
                let State {
                    scale,
                    x,
                    y,
                    shown,
                    pace,
                    ..
                } = state;
                let springs = [scale, x, y, shown];
                if springs.iter().any(|spring| spring.is_moving()) {
                    let seconds = pace.tick(*now);
                    for spring in springs {
                        spring.step(seconds);
                    }
                    shell.request_redraw();
                } else {
                    pace.rest();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        if state.scale.target() <= 1.01 || !cursor.is_over(bounds) {
            mouse::Interaction::None
        } else if state.hold.is_some() {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::Grab
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let fitted = self.fitted(bounds.size());
        let place = state.place(bounds, fitted);
        let Some(seen) = place.intersection(&bounds) else {
            return;
        };
        let moving = state.movie.as_ref().and_then(Player::picture);
        let picture: Arc<_> = if let Some(picture) = moving {
            Arc::clone(picture)
        } else {
            match gallery::exhibit(&self.path, self.wanted(state, fitted)) {
                Exhibit::Here { picture, .. } => picture,
                Exhibit::Coming | Exhibit::Broken => return,
            }
        };
        let look = Look {
            part: Rectangle {
                x: (seen.x - place.x) / place.width,
                y: (seen.y - place.y) / place.height,
                width: seen.width / place.width,
                height: seen.height / place.height,
            },
            opacity: state.shown.value(),
        };
        // Nobody else shows a movie in here.
        let number = moving.map(|_| u64::MAX);
        renderer.with_layer(bounds, |renderer| {
            press::put(renderer, seen, &picture, number, look);
        });
    }
}

impl<Message> Showcase<Message> {
    fn dots(&self, size: Size) -> (u32, u32) {
        let dots = |side: f32| (side * self.density).round().max(1.0) as u32;
        (dots(size.width), dots(size.height))
    }

    /// How many dots of it are needed: as many as can be seen, and all of them as soon as
    /// somebody comes closer.
    fn wanted(&self, state: &State, fitted: Size) -> (u32, u32) {
        if state.scale.target() > 1.01 {
            (self.size.0.min(LONGEST), self.size.1.min(LONGEST))
        } else {
            self.dots(fitted)
        }
    }
}

impl<'a, Message: Clone + 'a> From<Showcase<Message>> for Element<'a, Message> {
    fn from(showcase: Showcase<Message>) -> Self {
        Self::new(showcase)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Size = Size::new(800.0, 600.0);

    #[test]
    fn what_is_below_the_pointer_stays_there() {
        let fitted = Size::new(800.0, 400.0);
        let bounds = Rectangle::new(Point::ORIGIN, ROOM);
        let mut state = State::new(PathBuf::new());
        let at = Vector::new(100.0, 50.0);
        let spot = |state: &State| {
            let place = state.place(bounds, fitted);
            let pointer = bounds.center() + at;
            (
                (pointer.x - place.x) / place.width,
                (pointer.y - place.y) / place.height,
            )
        };
        let settle = |state: &mut State, times| {
            state.approach(times, at, ROOM, fitted, 20.0);
            for spring in [&mut state.scale, &mut state.x, &mut state.y] {
                spring.jump(spring.target());
            }
        };
        settle(&mut state, 3.0);
        let before = spot(&state);
        settle(&mut state, 1.5);
        let after = spot(&state);
        assert!((before.0 - after.0).abs() < 0.001 && (before.1 - after.1).abs() < 0.001);
        // Far enough away, it is back in the middle.
        settle(&mut state, 0.01);
        assert_eq!(state.place(bounds, fitted).center(), bounds.center());
    }

    #[test]
    fn nothing_is_made_larger_to_fill_the_room() {
        let showcase = |size| Showcase::new(PathBuf::new(), size, 2.0, ());
        assert_eq!(showcase((400, 200)).fitted(ROOM), Size::new(200.0, 100.0));
        assert_eq!(showcase((3200, 800)).fitted(ROOM), Size::new(800.0, 200.0));
        assert!((showcase((3200, 800)).closest(ROOM) - 16.0).abs() < 0.01);
        assert_eq!(held(Vector::new(900.0, -9.0), 1.0, ROOM, ROOM), (0.0, 0.0));
        assert_eq!(
            held(Vector::new(900.0, -9.0), 2.0, ROOM, ROOM),
            (400.0, -9.0)
        );
    }
}
