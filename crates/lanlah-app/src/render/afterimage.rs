//! Remembers how something was drawn, so that it can be seen a little longer than it is there.
//!
//! A menu that closes is gone for the application at once. What it looked like is kept here,
//! and rolled up, see [`crate::ui::ghosts`].

use std::sync::Arc;

use iced::advanced::graphics::text::cosmic_text::Buffer;
use iced::advanced::graphics::{Mesh, mesh, text as raw};
use iced::advanced::{renderer, text};
use iced::{Background, Color, Point, Rectangle, Transformation};

use super::Renderer;

type Paragraph = <Renderer as text::Renderer>::Paragraph;

/// One thing that was drawn.
#[derive(Clone)]
pub(super) enum Stroke {
    Layer(Rectangle),
    LayerEnd,
    Transformation(Transformation),
    TransformationEnd,
    Quad(renderer::Quad, Background),
    Paragraph(Paragraph, Point, Color, Rectangle),
    Text(Box<text::Text>, Point, Color, Rectangle),
    /// The letters belong to a widget that is gone when they are drawn again.
    Raw(raw::Raw, Arc<Buffer>),
    Mesh(Mesh),
    Meshes(mesh::Cache),
}

/// How something was drawn the last time. Pictures and films are left out.
#[derive(Clone, Default)]
pub(crate) struct Afterimage(Vec<Stroke>);

impl Renderer {
    /// Draws something and remembers how.
    pub(crate) fn remember(&mut self, draw: impl FnOnce(&mut Self)) -> Afterimage {
        let outside = self.strokes.replace(Vec::new());
        draw(self);
        let strokes = std::mem::replace(&mut self.strokes, outside).unwrap_or_default();
        if let Some(outside) = &mut self.strokes {
            outside.extend(strokes.iter().cloned());
        }
        Afterimage(strokes)
    }

    /// Notes down what is being drawn, if somebody wants to know.
    pub(super) fn note(&mut self, stroke: impl FnOnce() -> Option<Stroke>) {
        if let Some(strokes) = &mut self.strokes {
            strokes.extend(stroke());
        }
    }

    /// Draws something once more, as far as it lies within `clip`.
    pub(crate) fn recall(&mut self, image: &Afterimage, clip: &Rectangle) {
        use iced::advanced::Renderer as _;
        use iced::advanced::graphics::mesh::Renderer as _;
        use iced::advanced::graphics::text::Renderer as _;
        use iced::advanced::text::Renderer as _;

        // A layer knows nothing about the one it is in, and everything can be somewhere else.
        let mut clips = vec![*clip];
        for stroke in &image.0 {
            let clip = clips.last().copied().unwrap_or_default();
            match stroke.clone() {
                Stroke::Layer(bounds) => {
                    self.start_layer(bounds.intersection(&clip).unwrap_or_default());
                }
                Stroke::LayerEnd => self.end_layer(),
                Stroke::Transformation(transformation) => {
                    clips.push(clip * transformation.inverse());
                    self.start_transformation(transformation);
                }
                Stroke::TransformationEnd => {
                    clips.pop();
                    self.end_transformation();
                }
                Stroke::Quad(quad, background) => self.fill_quad(quad, background),
                Stroke::Paragraph(paragraph, position, color, clip) => {
                    self.fill_paragraph(&paragraph, position, color, clip);
                }
                Stroke::Text(text, position, color, clip) => {
                    self.fill_text(*text, position, color, clip);
                }
                Stroke::Raw(raw, _letters) => self.fill_raw(raw),
                Stroke::Mesh(mesh) => self.draw_mesh(mesh),
                Stroke::Meshes(cache) => self.draw_mesh_cache(cache),
            }
        }
    }
}

impl Stroke {
    /// Text whose letters somebody else keeps, if they still do.
    pub(super) fn raw(raw: &raw::Raw) -> Option<Self> {
        let letters = raw.buffer.upgrade()?;
        Some(Self::Raw(raw.clone(), letters))
    }
}

#[cfg(test)]
mod tests {
    use iced::advanced::Renderer as _;
    use iced::advanced::renderer::{Headless, Quad};
    use iced::{Font, Pixels, Size, Vector};

    use super::*;

    #[test]
    fn nothing_reaches_out_of_what_is_left() {
        let _turn = super::super::my_turn();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let opened = <Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), None);
        let Some(mut renderer) = runtime.block_on(opened) else {
            println!("nothing here can draw");
            return;
        };
        let all = Rectangle::with_size(Size::new(8.0, 8.0));
        let list = Rectangle {
            y: 2.0,
            height: 6.0,
            ..all
        };
        // A list cuts itself off, and it has been scrolled.
        let image = renderer.remember(|renderer| {
            renderer.with_translation(Vector::new(0.0, -20.0), |renderer| {
                let bounds = list + Vector::new(0.0, 20.0);
                renderer.with_layer(bounds, |renderer| {
                    let row = Quad {
                        bounds,
                        ..Quad::default()
                    };
                    renderer.fill_quad(row, Color::WHITE);
                });
            });
        });
        let upper = Rectangle { height: 4.0, ..all };
        for (clip, last) in [(all, 8), (upper, 4)] {
            renderer.reset(all);
            renderer.with_layer(clip, |renderer| renderer.recall(&image, &clip));
            let size = Size::new(8, 8);
            let pixels = Headless::screenshot(&mut renderer, size, 1.0, Color::BLACK);
            let is_white = |y: usize| pixels[(y * 8 + 4) * 4] > 200;
            let rows: Vec<bool> = (0..8).map(is_white).collect();
            let expected: Vec<bool> = (0..8).map(|y| (2..last).contains(&y)).collect();
            assert_eq!(rows, expected);
        }
    }
}
