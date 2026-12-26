//! A picture as it is shown among other things.
//!
//! Until it has arrived, its colours are there already, so nothing jumps when it comes.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::{Color, Event, Length, Rectangle, Size, Theme, window};
use lanlah_engine::pictures::Picture;

use super::gallery::{self, Exhibit, Player};
use super::motion::{self, GLIDE, Pace, Spring};
use super::press::{self, Look};
use super::{Element, Ui};
use crate::render::Renderer;

/// Tells movies apart.
static MOVIES: AtomicU64 = AtomicU64::new(0);

/// A picture among other things.
pub(crate) struct Print {
    /// Where it is, once it is here.
    path: Option<PathBuf>,
    blur: Option<Arc<Picture>>,
    /// How large it is shown if there is enough room.
    size: Size,
    /// Pixels of the screen for every unit.
    density: f32,
    ground: Color,
}

impl Print {
    /// Shows the picture at `path`, and `blur` until it has arrived.
    pub(crate) fn new(
        ui: &Ui,
        path: Option<PathBuf>,
        blur: &[u8],
        size: Size,
        density: f32,
    ) -> Self {
        Self {
            path,
            blur: gallery::blurred(blur),
            size,
            density,
            ground: ui.colors.hover,
        }
    }

    fn room(&self, size: Size) -> (u32, u32) {
        let dots = |side: f32| (side * self.density).round().max(1.0) as u32;
        (dots(size.width), dots(size.height))
    }
}

struct State {
    path: Option<PathBuf>,
    /// How much of it can be seen. Nothing until it has been looked for.
    shown: Option<Spring>,
    pace: Pace,
    /// The number of a picture that moves, and what it does.
    movie: Option<(u64, Player)>,
}

impl State {
    /// It is somewhere else now, or not here any more.
    fn follow(&mut self, path: Option<&PathBuf>) {
        if self.path.as_ref() == path {
            return;
        }
        self.path = path.cloned();
        self.movie = None;
        if path.is_none() {
            // If it comes back, that can be seen.
            self.shown = None;
        }
    }

    /// How much can be seen of the picture itself. Whatever is not here cannot be seen, no
    /// matter how it was before.
    fn share(&self, is_here: bool) -> f32 {
        let shown = self.shown.filter(|_| is_here);
        shown.map_or(0.0, |shown| shown.value())
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Print {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            path: self.path.clone(),
            shown: None,
            pace: Pace::default(),
            movie: None,
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        tree.state
            .downcast_mut::<State>()
            .follow(self.path.as_ref());
        let room = limits.max();
        let scale = (room.width / self.size.width)
            .min(room.height / self.size.height)
            .min(1.0);
        Node::new(Size::new(
            (self.size.width * scale).max(1.0),
            (self.size.height * scale).max(1.0),
        ))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let Some(path) = self.path.as_ref().filter(|_| bounds.intersects(viewport)) else {
            state.movie = None;
            return;
        };
        let room = self.room(bounds.size());
        let exhibit = gallery::exhibit(path, room);
        let Exhibit::Here { is_moving, .. } = exhibit else {
            state.shown.get_or_insert(Spring::at(0.0, GLIDE));
            return;
        };
        // Whatever was opened before is simply there.
        let shown = state.shown.get_or_insert(Spring::at(1.0, GLIDE));
        shown.aim(1.0);
        if shown.is_moving() {
            shown.step(state.pace.tick(*now));
            shell.request_redraw();
        } else {
            state.pace.rest();
        }
        if !is_moving || !motion::is_allowed() {
            state.movie = None;
            return;
        }
        let (_, movie) = state.movie.get_or_insert_with(|| {
            let number = MOVIES.fetch_add(1, Ordering::Relaxed);
            (number, Player::new(path, room, *now))
        });
        // Whoever is busy with another window, for instance a game, needs the computer.
        if motion::is_aside() && movie.picture().is_some() {
            return;
        }
        if let Some(next) = movie.go_on(*now) {
            shell.request_redraw_at(next);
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
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let picture = self.path.as_ref().and_then(|path| {
            match gallery::exhibit(path, self.room(bounds.size())) {
                Exhibit::Here { picture, .. } => Some(picture),
                Exhibit::Coming | Exhibit::Broken => None,
            }
        });
        let shown = state.share(picture.is_some());
        if shown < 1.0 {
            let look = |opacity| Look {
                opacity,
                ..Look::WHOLE
            };
            if let Some(blur) = &self.blur {
                press::put(renderer, bounds, blur, None, look(1.0 - shown));
            } else {
                let quad = renderer::Quad {
                    bounds,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, self.ground.scale_alpha(1.0 - shown));
            }
        }
        let look = Look {
            opacity: shown,
            ..Look::WHOLE
        };
        let movie = state.movie.as_ref();
        let moving = movie.and_then(|(number, movie)| Some((*number, movie.picture()?)));
        match (moving, &picture) {
            (Some((number, picture)), _) => {
                press::put(renderer, bounds, picture, Some(number), look);
            }
            (None, Some(picture)) => press::put(renderer, bounds, picture, None, look),
            (None, None) => {}
        }
    }
}

impl<'a, Message: 'a> From<Print> for Element<'a, Message> {
    fn from(print: Print) -> Self {
        Self::new(print)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_colours_are_there_whenever_it_is_not() {
        let path = PathBuf::from("a.jxl");
        let mut state = State {
            path: Some(path.clone()),
            shown: Some(Spring::at(1.0, GLIDE)),
            pace: Pace::default(),
            movie: None,
        };
        assert!(state.share(true) >= 1.0);
        // It was forgotten because there were too many others, and is on its way again.
        assert!(state.share(false) <= 0.0);
        state.follow(Some(&path));
        assert!(state.share(true) >= 1.0);
        // The user has removed it, and gets it again later.
        state.follow(None);
        assert!(state.share(false) <= 0.0);
        state.follow(Some(&path));
        assert!(state.share(true) <= 0.0);
    }
}
