//! A film on a plain wall, with as much room as there is and nothing on it.

use std::sync::Arc;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::{Event, Length, Point, Rectangle, Size, Theme};
use lanlah_engine::{FilmPreview, Screening};

use super::steer::{self, Kind};
use super::{Element, film};
use crate::render::Renderer;

/// A film with as much room as there is. A press or the space bar lets it go on or stand still.
pub(crate) struct Wall<Message> {
    key: u64,
    screening: Option<Arc<Screening>>,
    /// What is seen until it is open.
    preview: Option<Arc<FilmPreview>>,
    density: f32,
    on_press: Message,
}

impl<Message> Wall<Message> {
    pub(crate) const fn new(
        key: u64,
        screening: Option<Arc<Screening>>,
        preview: Option<Arc<FilmPreview>>,
        density: f32,
        on_press: Message,
    ) -> Self {
        Self {
            key,
            screening,
            preview,
            density,
            on_press,
        }
    }

    /// What is seen, and where.
    fn sheet(&self, bounds: Rectangle) -> Option<(film::Sheet, Rectangle)> {
        let own = self.screening.as_ref();
        let own = own.and_then(|screening| {
            let shown = screening.state().contents?.shown()?;
            Some((film::Sheet::from(screening.picture()?), shown))
        });
        let (sheet, (width, height)) = own.or_else(|| {
            let tile = self.preview.as_ref()?.tile(0)?;
            let size = tile.size();
            // It is a lot smaller than the film.
            Some((tile.into(), (size.width * 64, size.height * 64)))
        })?;
        let shape = lanlah_engine::Size::new(width, height);
        let size = film::fit(shape, bounds.size(), self.density);
        let corner = Point::new(
            bounds.x + (bounds.width - size.width) / 2.0,
            bounds.y + (bounds.height - size.height) / 2.0,
        );
        let place = film::snap(Rectangle::new(corner, size), self.density);
        Some((sheet, place))
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Wall<Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        Node::new(limits.max())
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        steer::stop(operation, layout.bounds(), Kind::Press);
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let is_pressed = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let place = self.sheet(layout.bounds()).map(|(_, place)| place);
                place.is_some_and(|place| cursor.is_over(place))
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Space),
                ..
            }) => !shell.is_event_captured(),
            _ => false,
        };
        if is_pressed {
            shell.publish(self.on_press.clone());
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let place = self.sheet(layout.bounds()).map(|(_, place)| place);
        if place.is_some_and(|place| cursor.is_over(place)) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        if let Some((sheet, place)) = self.sheet(layout.bounds()) {
            // The small picture has other textures than the film.
            let key = match sheet {
                film::Sheet::Canvas(_) => self.key,
                film::Sheet::Planes(_) => !self.key,
            };
            film::project(renderer, place, key, sheet);
        }
    }
}

impl<'a, Message: Clone + 'a> From<Wall<Message>> for Element<'a, Message> {
    fn from(wall: Wall<Message>) -> Self {
        Self::new(wall)
    }
}
