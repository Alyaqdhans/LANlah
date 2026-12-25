//! Round pictures of people and groups.

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self, Alignment, LineHeight, Paragraph as _, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Renderer as _, Text, mouse, renderer};
use iced::alignment::Vertical;
use iced::{Border, Color, Length, Pixels, Point, Rectangle, Size, Theme, border};
use unicode_segmentation::UnicodeSegmentation;

use super::Element;
use super::theme::{Colors, EMOJI, SEMIBOLD};
use crate::render::Renderer;

/// The picture of a person or group.
pub(crate) struct Avatar {
    content: String,
    is_emoji: bool,
    fill: Color,
    text: Color,
    size: f32,
    radius: f32,
    /// Colour of the dot and of the ring that separates it from the picture.
    status: Option<(Color, Color)>,
    dot_on_the_left: bool,
}

impl Avatar {
    /// The initials of a person on their colour.
    pub(crate) fn person(colors: &Colors, name: &str, hue: u16, size: f32) -> Self {
        Self {
            content: initials(name),
            is_emoji: false,
            fill: colors.avatar(hue),
            text: Color::WHITE,
            size,
            radius: size / 2.0,
            status: None,
            dot_on_the_left: false,
        }
    }

    /// The emblem of a group, or its initials.
    pub(crate) fn group(colors: &Colors, name: &str, emblem: &str, hue: u16, size: f32) -> Self {
        let has_emblem = !emblem.is_empty();
        Self {
            content: if has_emblem {
                emblem.to_owned()
            } else {
                initials(name)
            },
            is_emoji: has_emblem,
            fill: if has_emblem {
                colors.active
            } else {
                colors.avatar(hue)
            },
            // Tells groups and people apart at a glance.
            radius: size * 0.32,
            ..Self::person(colors, name, hue, size)
        }
    }

    /// Adds a dot in the corner where reading ends.
    pub(crate) fn status(mut self, dot: Option<Color>, behind: Color, rtl: bool) -> Self {
        self.status = dot.map(|color| (color, behind));
        self.dot_on_the_left = rtl;
        self
    }
}

/// The first letters of the first two words. Arabic letters would join each
/// other, so there it is only one.
fn initials(name: &str) -> String {
    let mut letters = name.split_whitespace().filter_map(|word| {
        word.graphemes(true)
            .find(|letter| letter.chars().any(char::is_alphanumeric))
    });
    let Some(first) = letters.next() else {
        return name.graphemes(true).next().unwrap_or("?").to_owned();
    };
    let is_latin = |letter: &str| letter.chars().all(|c| c < '\u{590}');
    match letters.next_back() {
        Some(last) if is_latin(first) && is_latin(last) => {
            format!("{}{}", first.to_uppercase(), last.to_uppercase())
        }
        _ => first.to_uppercase(),
    }
}

#[derive(Default)]
struct State {
    /// What the paragraph shows and the bits of its size.
    shaped: Option<(String, u32)>,
    paragraph: <Renderer as text::Renderer>::Paragraph,
}

impl<Message> Widget<Message, Theme, Renderer> for Avatar {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size), Length::Fixed(self.size))
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let size = self.size.to_bits();
        let fits = |shaped: &(String, u32)| shaped.0 == self.content && shaped.1 == size;
        if !state.shaped.as_ref().is_some_and(fits) {
            let scale = match self.content.chars().count() {
                _ if self.is_emoji => 0.52,
                0 | 1 => 0.44,
                _ => 0.38,
            };
            state.paragraph = text::Paragraph::with_text(Text {
                content: &self.content,
                bounds: Size::INFINITE,
                size: Pixels(self.size * scale),
                line_height: LineHeight::Relative(1.2),
                font: if self.is_emoji { EMOJI } else { SEMIBOLD },
                align_x: Alignment::Default,
                align_y: Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::None,
            });
            state.shaped = Some((self.content.clone(), size));
        }
        layout::Node::new(Size::new(self.size, self.size))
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
        let bounds = layout.bounds();
        if bounds.intersection(viewport).is_none() {
            return;
        }
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: border::rounded(self.radius),
                ..renderer::Quad::default()
            },
            self.fill,
        );
        let paragraph = &tree.state.downcast_ref::<State>().paragraph;
        let text = paragraph.min_bounds();
        let corner = Point::new(
            bounds.x + (bounds.width - text.width) / 2.0,
            bounds.y + (bounds.height - text.height) / 2.0,
        );
        renderer.fill_paragraph(paragraph, corner, self.text, *viewport);

        if let Some((dot, ring)) = self.status {
            let width = (self.size * 0.07).clamp(1.5, 3.0);
            let size = (self.size * 0.3).clamp(8.0, 18.0) + 2.0 * width;
            let nudge = width * 0.6;
            let x = if self.dot_on_the_left {
                bounds.x - nudge
            } else {
                bounds.x + bounds.width - size + nudge
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x,
                        y: bounds.y + bounds.height - size + nudge,
                        width: size,
                        height: size,
                    },
                    border: Border {
                        color: ring,
                        width,
                        radius: (size / 2.0).into(),
                    },
                    ..renderer::Quad::default()
                },
                dot,
            );
        }
    }
}

impl<'a, Message: 'a> From<Avatar> for Element<'a, Message> {
    fn from(avatar: Avatar) -> Self {
        Self::new(avatar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_suit_the_script() {
        assert_eq!(initials("Salim"), "S");
        assert_eq!(initials("salim al harthy"), "SH");
        assert_eq!(initials("سالم الحارثي"), "س");
        assert_eq!(initials("(guest) 7"), "G7");
        assert_eq!(initials("🎮"), "🎮");
        assert_eq!(initials(""), "?");
    }
}
