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
