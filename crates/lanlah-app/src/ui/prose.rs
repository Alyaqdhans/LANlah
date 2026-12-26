//! Message text: styled, selectable, with links, in any mix of directions.

use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use iced::advanced::clipboard::{self, Clipboard};
use iced::advanced::graphics::text::cosmic_text::{
    Attrs, Buffer, BufferRef, CacheKeyFlags, Edit, Editor, Family, Metrics, Selection, Shaping,
    Style, Wrap,
};
use iced::advanced::graphics::text::{Raw, Renderer as _, to_attributes, to_color};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Renderer as _, Shell, mouse, renderer};
use iced::{Color, Element, Event, Font, Length, Point, Rectangle, Size, Theme, border, keyboard};

use super::fonts::{EMOJI, has_italic};
use super::markup::{self, Shade, Span};
use super::shaped::{self, Pointing, highlight, with_fonts};
use super::theme::{BOLD, Colors, MONO, SANS, mix, size};
use crate::render::Renderer;

/// Height of a line relative to the size of the text.
const LEADING: f32 = 1.5;
/// Stands between two styles within a word, or all of it would be drawn like its
/// beginning. It cannot be seen, and no line ends there.
const JOINER: &str = "\u{2060}";

/// The colours besides that of the text.
#[derive(Clone, Copy, Debug)]
struct Shades {
    link: Color,
    suffix: Color,
    code: Color,
    selection: Color,
    /// Texts and numbers in code.
    value: Color,
    good: Color,
    bad: Color,
}

/// Styled text that can be selected and copied.
pub(crate) struct Prose<'a, Message> {
    spans: Cow<'a, [Span]>,
    /// A remark after the text that is not part of it.
    suffix: Option<&'static str>,
    text_size: f32,
    color: Color,
    font: Font,
    shades: Shades,
    on_link: Option<Box<dyn Fn(String) -> Message + 'a>>,
    on_link_menu: Option<Box<dyn Fn(String, Point) -> Message + 'a>>,
}

impl<'a, Message> Prose<'a, Message> {
    /// Shows `spans`.
    pub(crate) fn new(spans: &'a [Span], text_size: f32, colors: &Colors) -> Self {
        Self {
            spans: Cow::Borrowed(spans),
            suffix: None,
            text_size,
            color: colors.ink,
            font: SANS,
            shades: Shades {
                link: colors.line,
                suffix: colors.muted,
                code: colors.pressed,
                selection: colors.selection,
                value: mix(colors.ink, colors.line, 0.5),
                good: colors.good,
                bad: colors.bad,
            },
            on_link: None,
            on_link_menu: None,
        }
    }

    /// Changes the font of ordinary text.
    pub(crate) const fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    /// Adds a small remark after the text. It is never copied.
    pub(crate) fn suffix(mut self, remark: Option<&'static str>) -> Self {
        self.suffix = remark;
        self
    }

    /// Changes the colour of ordinary text.
    pub(crate) fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Sent with the address when a link is clicked.
    pub(crate) fn on_link(mut self, message: impl Fn(String) -> Message + 'a) -> Self {
        self.on_link = Some(Box::new(message));
        self
    }

    /// Sent with the address and position when a menu is asked for at a link.
    pub(crate) fn on_link_menu(mut self, message: impl Fn(String, Point) -> Message + 'a) -> Self {
        self.on_link_menu = Some(Box::new(message));
        self
    }

    fn address(&self, index: Option<usize>) -> Option<String> {
        self.spans.get(index?)?.link.clone()
    }

    /// Identifies everything that influences the shape of the text.
    fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.spans.hash(&mut hasher);
        self.suffix.hash(&mut hasher);
        self.shades.suffix.into_rgba8().hash(&mut hasher);
        self.text_size.to_bits().hash(&mut hasher);
        self.font.hash(&mut hasher);
        self.shades.link.into_rgba8().hash(&mut hasher);
        hasher.finish()
    }

    fn shape(&self) -> Editor<'static> {
        with_fonts(|fonts| {
            let metrics = Metrics::new(self.text_size, (self.text_size * LEADING).round());
            let mut buffer = Buffer::new(fonts, metrics);
            buffer.set_wrap(fonts, Wrap::WordOrGlyph);
            let base = to_attributes(self.font);
            let joiner = base.clone().metadata(usize::MAX);
            let spans = self.spans.iter().enumerate().flat_map(|(index, span)| {
                let before = index
                    .checked_sub(1)
                    .and_then(|before| self.spans.get(before));
                let is_joined = before.is_some_and(|before| is_one_word(before, span));
                let joiner = is_joined.then(|| (JOINER, joiner.clone()));
                let mut attrs = if span.code {
                    let small = self.text_size * 0.92;
                    to_attributes(MONO).metrics(Metrics::new(small, metrics.line_height))
                } else if span.bold && self.font == SANS {
                    to_attributes(BOLD)
                } else {
                    base.clone()
                };
                let color = match span.shade {
                    _ if span.link.is_some() => Some(self.shades.link),
                    Shade::Plain => None,
                    Shade::Comment => Some(self.shades.suffix),
                    Shade::Keyword => Some(self.shades.link),
                    Shade::Value => Some(self.shades.value),
                    Shade::Added => Some(self.shades.good),
                    Shade::Removed => Some(self.shades.bad),
                };
                if let Some(color) = color {
                    attrs = attrs.color(to_color(color));
                }
                attrs = attrs.metadata(index);
                let has_own = !span.code && self.font.family == SANS.family;
                let pieces = markup::pieces(&span.text).flat_map(move |(is_emoji, text)| {
                    let mut attrs = attrs.clone();
                    if is_emoji && !span.code {
                        attrs.family = Family::Name(EMOJI);
                    }
                    // Emoji stay upright.
                    let is_italic = span.italic && !is_emoji;
                    let whole = (!is_italic).then_some((text, attrs.clone()));
                    let words = is_italic.then(|| text.split_inclusive(' '));
                    let words = words.into_iter().flatten();
                    whole
                        .into_iter()
                        .chain(words.map(move |word| (word, slanted(attrs.clone(), word, has_own))))
                });
                joiner.into_iter().chain(pieces)
            });
            let small = Metrics::new(size::TINY, metrics.line_height);
            let faint = base
                .clone()
                .color(to_color(self.shades.suffix))
                .metrics(small);
            let remark = self.suffix.iter().flat_map(|remark| ["  ", remark]);
            let spans = spans.chain(remark.map(|text| (text, faint.clone().metadata(usize::MAX))));
            buffer.set_rich_text(fonts, spans, &base, Shaping::Advanced, None);
            Editor::new(Arc::new(buffer))
        })
    }

    /// Copied text as its author wrote it.
    fn without_suffix(&self, text: &str) -> String {
        let mut text = text.replace(JOINER, "");
        if let Some(remark) = self.suffix
            && let Some(own) = text.strip_suffix(remark)
        {
            text.truncate(own.trim_end().len());
        }
        text
    }

    /// The link under a point relative to the text.
    fn link_at(&self, state: &State, point: Point) -> Option<usize> {
        let editor = state.editor.as_ref()?;
        editor.with_buffer(|buffer| {
            let run = buffer
                .layout_runs()
                .find(|run| (run.line_top..run.line_top + run.line_height).contains(&point.y))?;
            let glyph = run
                .glyphs
                .iter()
                .find(|g| (g.x..g.x + g.w).contains(&point.x))?;
            let span = self.spans.get(glyph.metadata)?;
            span.link.is_some().then_some(glyph.metadata)
        })
    }

    /// Reports the rectangles of all glyphs that belong to matching spans.
    fn decorate(
        &self,
        editor: &Editor<'static>,
        wanted: impl Fn(&Span) -> bool,
        mut report: impl FnMut(Rectangle, &Span),
    ) {
        editor.with_buffer(|buffer| {
            for run in buffer.layout_runs() {
                let mut open: Option<(usize, f32, f32)> = None;
                let mut close = |open: &mut Option<(usize, f32, f32)>| {
                    if let Some((index, left, right)) = open.take()
                        && let Some(span) = self.spans.get(index)
                    {
                        let area = Rectangle::new(
                            Point::new(left, run.line_top),
                            Size::new(right - left, run.line_height),
                        );
                        report(area, span);
                    }
                };
                for glyph in run.glyphs {
                    let matches = self.spans.get(glyph.metadata).is_some_and(&wanted);
                    match &mut open {
                        // From right to left, every letter is on the other side.
                        Some((index, left, right)) if matches && *index == glyph.metadata => {
                            *left = left.min(glyph.x);
                            *right = right.max(glyph.x + glyph.w);
                        }
                        _ => {
                            close(&mut open);
                            if matches {
                                open = Some((glyph.metadata, glyph.x, glyph.x + glyph.w));
                            }
                        }
                    }
                }
                close(&mut open);
            }
        });
    }
}

/// Whether the style changes in the middle of a word.
fn is_one_word(before: &Span, span: &Span) -> bool {
    let style = |span: &Span| (span.bold, span.italic, span.code);
    style(before) != style(span)
        && before.text.ends_with(|c: char| c.is_ascii_graphic())
        && span.text.starts_with(|c: char| c.is_ascii_graphic())
}

/// Leans letters to the side. Those that have no italic of their own are slanted.
fn slanted<'a>(attrs: Attrs<'a>, word: &str, has_own: bool) -> Attrs<'a> {
    if has_own && has_italic(word) {
        attrs.style(Style::Italic)
    } else {
        attrs.cache_key_flags(CacheKeyFlags::FAKE_ITALIC)
    }
}

#[derive(Default)]
struct State {
    key: u64,
    editor: Option<Editor<'static>>,
    /// The width the text was last wrapped at.
    wrapped_at: f32,
    size: Size,
    dragging: bool,
    click: Option<mouse::Click>,
    /// The link the pointer was pressed on.
    pressed: Option<usize>,
    hovered: Option<usize>,
}

impl State {
    fn forget_selection(&mut self) -> bool {
        self.editor.as_mut().is_some_and(|editor| {
            let had = editor.selection() != Selection::None;
            editor.set_selection(Selection::None);
            had
        })
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Prose<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let key = self.key();
        let width = limits.max().width.max(1.0);
        let fresh = state.key != key || state.editor.is_none();
        if fresh {
            state.editor = Some(self.shape());
            state.key = key;
        }
        if (fresh || (state.wrapped_at - width).abs() > 0.1)
            && let Some(editor) = &mut state.editor
        {
            state.wrapped_at = width;
            state.size = with_fonts(|fonts| {
                editor.with_buffer_mut(|buffer| {
                    buffer.set_size(fonts, Some(width), None);
                    buffer.shape_until_scroll(fonts, false);
                    let (mut widest, mut height, mut rtl) = (0.0_f32, 0.0, false);
                    for run in buffer.layout_runs() {
                        widest = widest.max(run.line_w);
                        height += run.line_height;
                        rtl |= run.rtl;
                    }
                    let widest = widest.ceil().min(width);
                    // Right-to-left lines hug the right edge. Wrapping again at
                    // the natural width brings that edge next to the text.
                    if rtl {
                        buffer.set_size(fonts, Some(widest), None);
                        buffer.shape_until_scroll(fonts, false);
                    }
                    Size::new(widest, height)
                })
            });
        }
        layout::Node::new(limits.resolve(Length::Shrink, Length::Shrink, state.size))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(position) = cursor.position_over(bounds) else {
                    if state.forget_selection() {
                        shell.request_redraw();
                    }
                    return;
                };
                let at = Point::ORIGIN + (position - bounds.position());
                state.pressed = self.link_at(state, at);
                let click = mouse::Click::new(position, mouse::Button::Left, state.click);
                state.click = Some(click);
                state.dragging = true;
                if let Some(editor) = &mut state.editor {
                    shaped::point(editor, click.kind().into(), at);
                }
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if state.dragging
                    && let Some(position) = cursor.land().position()
                    && let Some(editor) = &mut state.editor
                {
                    let at = Point::ORIGIN + (position - bounds.position());
                    shaped::point(editor, Pointing::Extend, at);
                    if editor
                        .selection_bounds()
                        .is_some_and(|(start, end)| start != end)
                    {
                        state.pressed = None;
                    }
                    shell.request_redraw();
                }
                let hovered = cursor.position_over(bounds).and_then(|position| {
                    self.link_at(state, Point::ORIGIN + (position - bounds.position()))
                });
                if hovered != state.hovered {
                    state.hovered = hovered;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.dragging => {
                state.dragging = false;
                if let Some(on_link) = &self.on_link
                    && let Some(link) = self.address(state.pressed.take())
                {
                    shell.publish(on_link(link));
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(on_link_menu) = &self.on_link_menu
                    && let Some(position) = cursor.position_over(bounds)
                    && let Some(link) = self.address(state.hovered)
                {
                    shell.publish(on_link_menu(link, position));
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) if modifiers.command()
                && key.to_latin(*physical_key) == Some('c')
                && !shell.is_event_captured() =>
            {
                let text = state.editor.as_ref().and_then(Edit::copy_selection);
                let text = text.map(|text| self.without_suffix(&text));
                if let Some(text) = text.filter(|text| !text.is_empty()) {
                    clipboard.write(clipboard::Kind::Standard, text);
                    shell.capture_event();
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
        if !cursor.is_over(layout.bounds()) {
            mouse::Interaction::None
        } else if state.hovered.is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::Text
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
        let (Some(editor), Some(clip)) = (&state.editor, bounds.expand(2.0).intersection(viewport))
        else {
            return;
        };
        let origin = bounds.position() - Point::ORIGIN;
        let mut paint = |area: Rectangle, color: Color, radius: f32| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: area + origin,
                    border: border::rounded(radius),
                    ..renderer::Quad::default()
                },
                color,
            );
        };

        let is_code = |span: &Span| span.code;
        self.decorate(editor, is_code, |area, _| {
            let padded = Rectangle {
                x: area.x - 1.0,
                y: area.y + 2.0,
                width: area.width + 2.0,
                height: area.height - 4.0,
            };
            paint(padded, self.shades.code, 0.0);
        });
        if let Some((start, end)) = editor
            .selection_bounds()
            .filter(|(start, end)| start != end)
        {
            editor.with_buffer(|buffer| {
                for run in buffer.layout_runs() {
                    highlight(&run, start, end, |x, width| {
                        let area = Rectangle::new(
                            Point::new(x, run.line_top),
                            Size::new(width, run.line_height),
                        );
                        paint(area, self.shades.selection, 0.0);
                    });
                }
            });
        }
        let hovered = state.hovered.and_then(|index| self.spans.get(index));
        let has_line = |span: &Span| {
            span.struck || (span.link.is_some() && hovered.is_some_and(|h| h.link == span.link))
        };
        self.decorate(editor, has_line, |area, span| {
            let color = if span.link.is_some() {
                self.shades.link
            } else {
                self.color
            };
            let y = if span.struck { 0.54 } else { 0.8 };
            let line = Rectangle {
                y: (area.y + area.height * y).round(),
                height: 1.0,
                ..area
            };
            paint(line, color, 0.0);
        });
        if let BufferRef::Arc(buffer) = editor.buffer_ref() {
            renderer.fill_raw(Raw {
                buffer: Arc::downgrade(buffer),
                position: bounds.position(),
                color: self.color,
                clip_bounds: clip,
            });
        }
    }
}

impl<'a, Message: 'a> From<Prose<'a, Message>> for Element<'a, Message, Theme, Renderer> {
    fn from(prose: Prose<'a, Message>) -> Self {
        Self::new(prose)
    }
}

#[cfg(test)]
mod tests {
    use iced::advanced::graphics::text::cosmic_text::Cursor;
    use lanlah_engine::settings::{Sheet, Wire};

    use super::*;
    use crate::ui::fonts;

    /// Works with a single paragraph as it is drawn.
    fn with(text: &str, work: impl FnOnce(&Prose<'_, ()>, &mut Editor<'static>)) {
        fonts::install();
        let blocks = markup::parse(text);
        let [markup::Block::Text(spans)] = blocks.as_slice() else {
            panic!("{blocks:?}");
        };
        let colors = Colors::new(true, Sheet::default(), Wire::default());
        let prose = Prose::new(spans, 15.0, &colors);
        let mut editor = prose.shape();
        with_fonts(|fonts| {
            editor.with_buffer_mut(|buffer| {
                buffer.set_size(fonts, Some(400.0), None);
                buffer.shape_until_scroll(fonts, false);
            });
        });
        work(&prose, &mut editor);
    }

    #[test]
    fn a_style_ends_where_it_was_ended() {
        with("**bold**, `code`: a***b***c", |prose, editor| {
            let faces: Vec<_> = editor.with_buffer(|buffer| {
                let glyphs = buffer.layout_runs().flat_map(|run| run.glyphs);
                let seen = glyphs.filter(|glyph| glyph.w > 0.0);
                seen.map(|glyph| glyph.font_id).collect()
            });
            let faces: Vec<(String, u16)> = with_fonts(|fonts| {
                let faces = faces.into_iter().filter_map(|id| fonts.db().face(id));
                faces
                    .map(|face| (face.post_script_name.clone(), face.weight.0))
                    .collect()
            });
            let names = |range: std::ops::Range<usize>| -> Vec<&str> {
                faces[range].iter().map(|(name, _)| name.as_str()).collect()
            };
            // The letters of "bold", and what follows.
            assert_eq!(names(3..5), ["LANlahSans-Bold", "LANlahSans-Regular"]);
            assert_eq!(names(9..11), ["LANlahMono-Regular", "LANlahSans-Regular"]);
            let last = [
                "LANlahSans-Regular",
                "LANlahSans-BoldItalic",
                "LANlahSans-Regular",
            ];
            assert_eq!(names(12..15), last);

            editor.set_cursor(Cursor::new(0, 0));
            editor.set_selection(Selection::Line(Cursor::new(0, 0)));
            let copied = editor.copy_selection().unwrap();
            assert!(copied.contains(JOINER));
            assert_eq!(prose.without_suffix(&copied).trim_end(), "bold, code: abc");
        });
    }

    #[test]
    fn code_is_marked_in_every_direction() {
        let texts = [
            "see `rules.md` first",
            "الباقي في `rules.md` كله",
            "شغّل `الخادم` now",
        ];
        for text in texts {
            let mut areas = Vec::new();
            with(text, |prose, editor| {
                prose.decorate(editor, |span| span.code, |area, _| areas.push(area));
            });
            assert_eq!(areas.len(), 1, "{text}");
            assert!((30.0..120.0).contains(&areas[0].width), "{text}: {areas:?}");
        }
    }
}
