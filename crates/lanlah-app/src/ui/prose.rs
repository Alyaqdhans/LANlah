//! Message text: styled, selectable, with links, in any mix of directions.

use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use iced::advanced::clipboard::{self, Clipboard};
use iced::advanced::graphics::text::cosmic_text::{
    Buffer, BufferRef, Edit, Editor, Family, Metrics, Selection, Shaping, Style, Wrap,
};
use iced::advanced::graphics::text::{Raw, Renderer as _, to_attributes, to_color};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Renderer as _, Shell, mouse, renderer};
use iced::{Color, Element, Event, Length, Point, Rectangle, Size, Theme, border, keyboard};

use super::fonts::EMOJI;
use super::markup::{self, Span};
use super::shaped::{self, Pointing, highlight, with_fonts};
use super::theme::{BOLD, Colors, MONO, SANS, size};
use crate::render::Renderer;

/// Height of a line relative to the size of the text.
const LEADING: f32 = 1.5;

/// The colours besides that of the text.
#[derive(Clone, Copy, Debug)]
struct Shades {
    link: Color,
    suffix: Color,
    code: Color,
    selection: Color,
}

/// Styled text that can be selected and copied.
pub(crate) struct Prose<'a, Message> {
    spans: Cow<'a, [Span]>,
    /// A remark after the text that is not part of it.
    suffix: Option<&'static str>,
    text_size: f32,
    color: Color,
    mono: bool,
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
            color: colors.text,
            mono: false,
            shades: Shades {
                link: colors.accent_text,
                suffix: colors.faint,
                code: colors.active,
                selection: colors.accent_soft,
            },
            on_link: None,
            on_link_menu: None,
        }
    }

    /// Shows text exactly as written, in a fixed-width font.
    pub(crate) fn code(text: &str, text_size: f32, colors: &Colors) -> Self {
        let span = Span {
            text: text.to_owned(),
            ..Span::default()
        };
        Self {
            spans: Cow::Owned(vec![span]),
            mono: true,
            ..Self::new(&[], text_size, colors)
        }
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
        self.mono.hash(&mut hasher);
        self.shades.link.into_rgba8().hash(&mut hasher);
        hasher.finish()
    }

    fn shape(&self) -> Editor<'static> {
        with_fonts(|fonts| {
            let metrics = Metrics::new(self.text_size, (self.text_size * LEADING).round());
            let mut buffer = Buffer::new(fonts, metrics);
            buffer.set_wrap(fonts, Wrap::WordOrGlyph);
            let base = to_attributes(if self.mono { MONO } else { SANS });
            let spans = self.spans.iter().enumerate().flat_map(|(index, span)| {
                let mut attrs = if span.code {
                    let small = self.text_size * 0.92;
                    to_attributes(MONO).metrics(Metrics::new(small, metrics.line_height))
                } else if span.bold {
                    to_attributes(BOLD)
                } else {
                    base.clone()
                };
                if span.italic {
                    attrs = attrs.style(Style::Italic);
                }
                if span.link.is_some() {
                    attrs = attrs.color(to_color(self.shades.link));
                }
                attrs = attrs.metadata(index);
                markup::pieces(&span.text).map(move |(is_emoji, text)| {
                    let mut attrs = attrs.clone();
                    if is_emoji && !span.code {
                        attrs.family = Family::Name(EMOJI);
                    }
                    (text, attrs)
                })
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
    fn without_suffix(&self, mut text: String) -> String {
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
                        Some((index, _, right)) if matches && *index == glyph.metadata => {
                            *right = glyph.x + glyph.w;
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
                let text = text.map(|text| self.without_suffix(text));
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
                x: area.x - 2.0,
                y: area.y + 2.0,
                width: area.width + 4.0,
                height: area.height - 4.0,
            };
            paint(padded, self.shades.code, 4.0);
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
