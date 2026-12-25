//! A text field that gets Arabic, English and everything in between right.
//!
//! The text lives in a [`Draft`] that the application keeps, together with its
//! undo history. The [`Field`] shows and edits it. Selecting, moving by words
//! and the position of the caret follow the direction of each piece of text.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use iced::advanced::clipboard::{self, Clipboard};
use iced::advanced::graphics::text::cosmic_text::{
    self, Action, Attrs, Buffer, Change, Cursor, Edit, Editor, Metrics, Motion, Selection, Shaping,
    Wrap,
};
use iced::advanced::graphics::text::{Raw, Renderer as _, to_attributes};
use iced::advanced::input_method::{self, InputMethod};
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse::click;
use iced::advanced::text::Renderer as _;
use iced::advanced::widget::operation::{Focusable, Operation};
use iced::advanced::widget::{Id, Tree, Widget, tree};
use iced::advanced::{Renderer as _, Shell, Text, mouse, renderer, text};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key, Modifiers};
use iced::time::Instant;
use iced::{
    Color, Element, Event, Length, Padding, Pixels, Point, Rectangle, Size, Theme, Vector, border,
    window,
};

use super::motion::{PRESS, Pace, Spring};
use super::shaped::{self, Pointing, highlight, with_fonts};
use super::theme::{SANS, size};
use super::wire::{THIN, WIDTH};
use crate::render::Renderer;

/// Height of a line relative to the size of the text.
const LEADING: f32 = 1.45;
/// How long the caret stays visible or hidden.
const BLINK: u128 = 530;
/// Changes that can be undone.
const HISTORY: usize = 200;

/// Text being written.
pub(crate) struct Draft(RefCell<Inner>);

struct Inner {
    editor: Editor<'static>,
    undo: Vec<Change>,
    redo: Vec<Change>,
    /// Whether the last change typed a character that the next one can join.
    typing: bool,
    /// Longest text, in characters.
    limit: usize,
    /// How far from the left the caret tries to stay between lines.
    goal: Option<f32>,
    /// Where the caret stands in an empty line.
    blank: f32,
}

impl Default for Draft {
    fn default() -> Self {
        Self::new(usize::MAX)
    }
}

impl std::fmt::Debug for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Draft").field(&self.text()).finish()
    }
}

impl Draft {
    /// An empty text of at most `limit` characters.
    pub(crate) fn new(limit: usize) -> Self {
        let buffer = Buffer::new_empty(Metrics::new(size::BODY, size::BODY * LEADING));
        let this = Self(RefCell::new(Inner {
            editor: Editor::new(Arc::new(buffer)),
            undo: Vec::new(),
            redo: Vec::new(),
            typing: false,
            limit,
            goal: None,
            blank: 0.0,
        }));
        this.set("");
        this
    }

    /// Starts with some text.
    pub(crate) fn with(limit: usize, text: &str) -> Self {
        let this = Self::new(limit);
        this.set(text);
        this
    }

    /// The text.
    pub(crate) fn text(&self) -> String {
        self.0.borrow().text()
    }

    /// Whether there is nothing but white space.
    pub(crate) fn is_blank(&self) -> bool {
        self.0.borrow().editor.with_buffer(|buffer| {
            buffer
                .lines
                .iter()
                .all(|line| line.text().trim().is_empty())
        })
    }

    /// Replaces the text and forgets the history. The caret goes to the end.
    pub(crate) fn set(&self, text: &str) {
        let mut inner = self.0.borrow_mut();
        let limit = inner.limit;
        let text: String = text.chars().take(limit).collect();
        with_fonts(|fonts| {
            inner.editor.with_buffer_mut(|buffer| {
                buffer.set_text(fonts, &text, &attributes(), Shaping::Advanced, None);
            });
            inner.editor.set_selection(Selection::None);
            inner
                .editor
                .action(fonts, Action::Motion(Motion::BufferEnd));
        });
        inner.undo.clear();
        inner.redo.clear();
        inner.typing = false;
        inner.goal = None;
    }

    /// Inserts text at the caret, replacing the selection.
    pub(crate) fn insert(&self, text: &str) {
        self.0.borrow_mut().insert(text);
    }

    /// The selected text.
    pub(crate) fn selected(&self) -> Option<String> {
        self.0
            .borrow()
            .editor
            .copy_selection()
            .filter(|text| !text.is_empty())
    }

    /// Removes the selected text and returns it.
    pub(crate) fn cut(&self) -> Option<String> {
        let text = self.selected()?;
        self.0.borrow_mut().change(|editor, _| {
            editor.delete_selection();
        });
        Some(text)
    }

    /// Selects everything.
    pub(crate) fn select_all(&self) {
        self.0.borrow_mut().select_all();
    }
}

fn attributes() -> Attrs<'static> {
    to_attributes(SANS)
}

impl Inner {
    fn text(&self) -> String {
        self.editor.with_buffer(|buffer| {
            let mut text = String::new();
            for (i, line) in buffer.lines.iter().enumerate() {
                if i > 0 {
                    text.push('\n');
                }
                text.push_str(line.text());
            }
            text
        })
    }

    fn is_empty(&self) -> bool {
        self.editor
            .with_buffer(|buffer| match buffer.lines.as_slice() {
                [] => true,
                [line] => line.text().is_empty(),
                _ => false,
            })
    }

    /// Makes one change that can be undone.
    fn change(
        &mut self,
        work: impl FnOnce(&mut Editor<'static>, &mut cosmic_text::FontSystem),
    ) -> bool {
        self.typing = false;
        self.goal = None;
        self.editor.start_change();
        with_fonts(|fonts| {
            work(&mut self.editor, fonts);
            self.editor.shape_as_needed(fonts, false);
        });
        let change = self
            .editor
            .finish_change()
            .filter(|change| !change.items.is_empty());
        let Some(change) = change else {
            return false;
        };
        self.redo.clear();
        self.undo.push(change);
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
        true
    }

    fn insert(&mut self, text: &str) -> bool {
        let selected = self
            .editor
            .copy_selection()
            .map_or(0, |text| text.chars().count());
        let used = self.text().chars().count() - selected;
        let text: String = text.chars().take(self.limit.saturating_sub(used)).collect();
        self.change(|editor, _| {
            editor.delete_selection();
            editor.insert_string(&text, None);
        })
    }

    /// Inserts typed characters. Those of one word are undone together.
    fn type_in(&mut self, text: &str) -> bool {
        let joins = self.typing
            && self.editor.selection() == Selection::None
            && !text.chars().any(char::is_whitespace);
        if !self.insert(text) {
            return false;
        }
        if joins && let Some(last) = self.undo.pop() {
            match self.undo.last_mut() {
                Some(previous) => previous.items.extend(last.items),
                None => self.undo.push(last),
            }
        }
        self.typing = true;
        true
    }

    fn step_back(&mut self) -> bool {
        let Some(change) = self.undo.pop() else {
            return false;
        };
        let mut reversed = change.clone();
        reversed.reverse();
        self.replay(&reversed);
        self.redo.push(change);
        true
    }

    fn step_forward(&mut self) -> bool {
        let Some(change) = self.redo.pop() else {
            return false;
        };
        self.replay(&change);
        self.undo.push(change);
        true
    }

    fn replay(&mut self, change: &Change) {
        self.typing = false;
        self.goal = None;
        self.editor.set_selection(Selection::None);
        self.editor.apply_change(change);
        with_fonts(|fonts| self.editor.shape_as_needed(fonts, false));
    }

    fn select_all(&mut self) {
        self.typing = false;
        with_fonts(|fonts| self.editor.action(fonts, Action::Motion(Motion::BufferEnd)));
        self.editor
            .set_selection(Selection::Normal(Cursor::new(0, 0)));
    }

    /// Moves the caret, extending the selection if asked to.
    fn go(&mut self, motion: Motion, extend: bool) {
        self.typing = false;
        if extend {
            if self.editor.selection() == Selection::None {
                self.editor
                    .set_selection(Selection::Normal(self.editor.cursor()));
            }
        } else if let Some((start, end)) = self.editor.selection_bounds() {
            self.editor.set_selection(Selection::None);
            // A plain step out of a selection lands on the edge it points to.
            let edge = match motion {
                Motion::Left if self.is_rtl(end.line) => Some(end),
                Motion::Left => Some(start),
                Motion::Right if self.is_rtl(start.line) => Some(start),
                Motion::Right => Some(end),
                _ => None,
            };
            if let Some(edge) = edge {
                self.editor.set_cursor(edge);
                return;
            }
        }
        with_fonts(|fonts| {
            shaped::travel(&mut self.editor, fonts, motion, &mut self.goal, self.blank);
        });
        if let Selection::Normal(anchor) = self.editor.selection()
            && anchor == self.editor.cursor()
        {
            self.editor.set_selection(Selection::None);
        }
    }

    fn is_rtl(&self, line: usize) -> bool {
        self.editor.with_buffer(|buffer| {
            buffer
                .layout_runs()
                .find(|run| run.line_i == line)
                .is_some_and(|run| run.rtl)
        })
    }

    /// Deletes the selection, or else everything `motion` passes over.
    fn erase(&mut self, motion: Motion) -> bool {
        self.change(|editor, fonts| {
            if editor.selection_bounds().is_none() {
                editor.set_selection(Selection::Normal(editor.cursor()));
                shaped::travel(editor, fonts, motion, &mut None, 0.0);
            }
            editor.delete_selection();
            editor.set_selection(Selection::None);
        })
    }

    /// Lays the text out and returns its size. `rtl` is the direction of the
    /// interface, which decides where an empty line begins.
    fn arrange(&mut self, width: Option<f32>, text_size: f32, rtl: bool) -> Size {
        self.blank = width.filter(|_| rtl).map_or(0.0, |width| width - 1.0);
        let wrap = if width.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        };
        let metrics = Metrics::new(text_size, (text_size * LEADING).round());
        // Changing the text makes a new copy of it, and what has been drawn so
        // far would point to the old one.
        let is_arranged = self.editor.with_buffer(|buffer| {
            buffer.wrap() == wrap
                && buffer.size() == (width, None)
                && buffer.metrics() == metrics
                && buffer.lines.iter().all(|line| line.layout_opt().is_some())
        });
        if !is_arranged {
            with_fonts(|fonts| {
                self.editor.with_buffer_mut(|buffer| {
                    buffer.set_wrap(fonts, wrap);
                    buffer.set_metrics_and_size(fonts, metrics, width, None);
                    buffer.shape_until_scroll(fonts, false);
                });
            });
        }
        self.editor.with_buffer(|buffer| {
            let (mut lines, mut widest) = (0, 0.0_f32);
            for run in buffer.layout_runs() {
                lines += 1;
                widest = widest.max(run.line_w);
            }
            Size::new(widest, metrics.line_height * lines.max(1) as f32)
        })
    }

    fn line_height(&self) -> f32 {
        self.editor
            .with_buffer(|buffer| buffer.metrics().line_height)
    }

    /// Where the caret is, relative to the text.
    fn caret(&self) -> Point {
        let cursor = self.editor.cursor();
        let place = self
            .editor
            .with_buffer(|b| shaped::caret(b, cursor, self.blank));
        place.unwrap_or(Point::ORIGIN)
    }
}

/// What the enter key does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Enter {
    /// Submits. The field has a single line.
    #[default]
    Submits,
    /// Submits, unless shift is held.
    SubmitsAndShiftBreaks,
    /// Starts a new line. Submits when the command key is held.
    Breaks,
}

/// Shows a [`Draft`] and lets the user edit it.
pub(crate) struct Field<'a, Message> {
    draft: &'a Draft,
    id: Option<Id>,
    placeholder: String,
    enter: Enter,
    rtl: bool,
    max_lines: u16,
    text_size: f32,
    colors: FieldColors,
    frame: Option<Frame>,
    on_edit: Option<Message>,
    on_submit: Option<Message>,
    on_escape: Option<Message>,
    on_up: Option<Message>,
    on_menu: Option<Box<dyn Fn(Point) -> Message + 'a>>,
}

/// The line below a [`Field`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// Room around the text.
    pub(crate) padding: Padding,
    /// Its colour, if it is there all the time.
    pub(crate) resting: Option<Color>,
    /// Its colour while the field is being used, unless there is a line already.
    pub(crate) focused: Option<Color>,
}

/// Colours of a [`Field`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct FieldColors {
    pub(crate) text: Color,
    pub(crate) placeholder: Color,
    pub(crate) selection: Color,
    pub(crate) caret: Color,
}

impl<'a, Message> Field<'a, Message> {
    /// A field with a single line. `rtl` is the direction of the interface,
    /// which decides where an empty text begins.
    pub(crate) fn new(draft: &'a Draft, rtl: bool, colors: FieldColors) -> Self {
        Self {
            draft,
            id: None,
            placeholder: String::new(),
            enter: Enter::Submits,
            rtl,
            max_lines: 1,
            text_size: size::BODY,
            colors,
            frame: None,
            on_edit: None,
            on_submit: None,
            on_escape: None,
            on_up: None,
            on_menu: None,
        }
    }

    /// Names the field so that it can be focused.
    pub(crate) fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Shown while the field is empty.
    pub(crate) fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Lets the field grow up to a number of lines and scroll beyond that.
    pub(crate) fn lines(mut self, enter: Enter, max_lines: u16) -> Self {
        self.enter = enter;
        self.max_lines = max_lines;
        self
    }

    /// Changes the size of the text.
    pub(crate) fn size(mut self, text_size: f32) -> Self {
        self.text_size = text_size;
        self
    }

    /// Puts the field on a line.
    pub(crate) fn framed(mut self, frame: Frame) -> Self {
        self.frame = Some(frame);
        self
    }

    /// Sent whenever the text changes.
    pub(crate) fn on_edit(mut self, message: Message) -> Self {
        self.on_edit = Some(message);
        self
    }

    /// Sent when the user confirms the text.
    pub(crate) fn on_submit(mut self, message: Message) -> Self {
        self.on_submit = Some(message);
        self
    }

    /// Sent when the user presses escape.
    pub(crate) fn on_escape(mut self, message: Message) -> Self {
        self.on_escape = Some(message);
        self
    }

    /// Sent when the user presses the up key in an empty field.
    pub(crate) fn on_up(mut self, message: Message) -> Self {
        self.on_up = Some(message);
        self
    }

    /// Sent with the pointer position when the user asks for a context menu.
    pub(crate) fn on_menu(mut self, message: impl Fn(Point) -> Message + 'a) -> Self {
        self.on_menu = Some(Box::new(message));
        self
    }

    /// The part of the field that shows text.
    fn inside(&self, bounds: Rectangle) -> Rectangle {
        self.frame
            .map_or(bounds, |frame| bounds.shrink(frame.padding))
    }

    fn is_single_line(&self) -> bool {
        self.enter == Enter::Submits
    }

    /// Where the text begins, relative to the field. Text that does not fill a
    /// single line sits where reading starts, next to whatever the field is about.
    fn origin(&self, inner: &Inner, state: &State, bounds: Rectangle) -> Vector {
        let slack = if self.is_single_line() && self.rtl {
            let first = |buffer: &Buffer| buffer.layout_runs().next().map(|run| run.line_w);
            bounds.width - inner.editor.with_buffer(first).unwrap_or(0.0)
        } else {
            0.0
        };
        Vector::new(slack, 0.0) - state.scroll
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per key reads best in one place"
    )]
    fn press(
        &self,
        key: &Key,
        physical: keyboard::key::Physical,
        modifiers: Modifiers,
        typed: Option<&str>,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) -> Reaction
    where
        Message: Clone,
    {
        let mut inner = self.draft.0.borrow_mut();
        let extend = modifiers.shift();
        let by_word = modifiers.jump();
        // On a Mac, command and an arrow go to the end of the line or text.
        let far = modifiers.macos_command();

        if modifiers.command() && !modifiers.alt() {
            let done = match key.to_latin(physical).map(|c| c.to_ascii_lowercase()) {
                Some('a') => {
                    inner.select_all();
                    Some(Reaction::Moved)
                }
                Some(c @ ('c' | 'x')) => {
                    let selected = inner
                        .editor
                        .copy_selection()
                        .filter(|text| !text.is_empty());
                    let Some(text) = selected else {
                        return Reaction::Ignored;
                    };
                    clipboard.write(clipboard::Kind::Standard, text);
                    if c == 'x' {
                        inner.change(|editor, _| {
                            editor.delete_selection();
                        });
                        Some(Reaction::Edited)
                    } else {
                        Some(Reaction::Moved)
                    }
                }
                Some('v') => clipboard.read(clipboard::Kind::Standard).map(|text| {
                    if inner.insert(&self.fitting(&text)) {
                        Reaction::Edited
                    } else {
                        Reaction::Moved
                    }
                }),
                Some('z') if extend => Some(Reaction::edited(inner.step_forward())),
                Some('z') => Some(Reaction::edited(inner.step_back())),
                Some('y') => Some(Reaction::edited(inner.step_forward())),
                _ => None,
            };
            if let Some(done) = done {
                return done;
            }
        }

        let motion = match key.as_ref() {
            Key::Named(Named::ArrowLeft) if far => Motion::Home,
            Key::Named(Named::ArrowRight) if far => Motion::End,
            Key::Named(Named::ArrowUp) if far => Motion::BufferStart,
            Key::Named(Named::ArrowDown) if far => Motion::BufferEnd,
            Key::Named(Named::ArrowLeft) if by_word => Motion::LeftWord,
            Key::Named(Named::ArrowRight) if by_word => Motion::RightWord,
            Key::Named(Named::ArrowLeft) => Motion::Left,
            Key::Named(Named::ArrowRight) => Motion::Right,
            Key::Named(Named::ArrowUp) => {
                if inner.is_empty()
                    && let Some(message) = &self.on_up
                {
                    shell.publish(message.clone());
                    return Reaction::Moved;
                }
                Motion::Up
            }
            Key::Named(Named::ArrowDown) => Motion::Down,
            Key::Named(Named::Home) if modifiers.command() => Motion::BufferStart,
            Key::Named(Named::End) if modifiers.command() => Motion::BufferEnd,
            Key::Named(Named::Home) => Motion::Home,
            Key::Named(Named::End) => Motion::End,
            Key::Named(Named::Backspace) => {
                let motion = if far {
                    Motion::Home
                } else if by_word {
                    Motion::PreviousWord
                } else {
                    Motion::Previous
                };
                return Reaction::edited(inner.erase(motion));
            }
            Key::Named(Named::Delete) => {
                let motion = if by_word {
                    Motion::NextWord
                } else {
                    Motion::Next
                };
                return Reaction::edited(inner.erase(motion));
            }
            Key::Named(Named::Enter) => {
                let submits = match self.enter {
                    Enter::Submits => true,
                    Enter::SubmitsAndShiftBreaks => !extend,
                    Enter::Breaks => modifiers.command(),
                };
                if !submits {
                    return Reaction::edited(inner.insert("\n"));
                }
                if let Some(message) = &self.on_submit {
                    shell.publish(message.clone());
                }
                return Reaction::Moved;
            }
            Key::Named(Named::Escape) => {
                let Some(message) = &self.on_escape else {
                    return Reaction::Ignored;
                };
                shell.publish(message.clone());
                return Reaction::Moved;
            }
            _ => {
                // Right Alt arrives as Control and Alt and does produce text.
                let writes = !modifiers.command() || modifiers.alt();
                let text: String = typed
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control())
                    .collect();
                if writes && !text.is_empty() {
                    return Reaction::edited(inner.type_in(&text));
                }
                return Reaction::Ignored;
            }
        };
        inner.go(motion, extend);
        Reaction::Moved
    }

    fn scroll(
        &self,
        state: &mut State,
        delta: mouse::ScrollDelta,
        bounds: Rectangle,
        shell: &mut Shell<'_, Message>,
    ) {
        let content = self.draft.0.borrow().editor.with_buffer(|buffer| {
            buffer.layout_runs().count() as f32 * buffer.metrics().line_height
        });
        let hidden = content - bounds.height;
        if hidden > 0.5 {
            let step = match delta {
                mouse::ScrollDelta::Lines { y, .. } => y * 40.0,
                mouse::ScrollDelta::Pixels { y, .. } => y,
            };
            state.scroll.y = (state.scroll.y - step).clamp(0.0, hidden);
            shell.request_redraw();
            shell.capture_event();
        }
    }

    fn click(
        &self,
        state: &mut State,
        button: mouse::Button,
        position: Point,
        bounds: Rectangle,
        shell: &mut Shell<'_, Message>,
    ) {
        state.focus();
        let mut inner = self.draft.0.borrow_mut();
        inner.typing = false;
        inner.goal = None;
        let origin = self.origin(&inner, state, bounds);
        let at = Point::ORIGIN + (position - (bounds.position() + origin));
        match button {
            mouse::Button::Left => {
                let click = mouse::Click::new(position, button, state.click);
                state.click = Some(click);
                state.dragging = true;
                let pointing = match click.kind() {
                    click::Kind::Single if state.modifiers.shift() => Pointing::Extend,
                    kind => kind.into(),
                };
                shaped::point(&mut inner.editor, pointing, at);
            }
            mouse::Button::Right => {
                if inner.editor.selection_bounds().is_none() {
                    shaped::point(&mut inner.editor, Pointing::Caret, at);
                }
                if let Some(on_menu) = &self.on_menu {
                    shell.publish(on_menu(position));
                }
            }
            _ => {}
        }
    }

    /// Text as it may be pasted into this field.
    fn fitting(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n");
        text.chars()
            .map(|c| {
                if c == '\n' && self.is_single_line() {
                    ' '
                } else {
                    c
                }
            })
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect()
    }
}

/// What came of a key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reaction {
    Ignored,
    Moved,
    Edited,
}

impl Reaction {
    const fn edited(changed: bool) -> Self {
        if changed { Self::Edited } else { Self::Moved }
    }
}

#[derive(Default)]
struct State {
    /// When the caret last did something, while the field has the focus.
    focus: Option<Instant>,
    now: Option<Instant>,
    window_is_unfocused: bool,
    click: Option<mouse::Click>,
    dragging: bool,
    modifiers: Modifiers,
    preedit: Option<input_method::Preedit>,
    scroll: Vector,
    /// Bring the caret into view with the next picture.
    reveal: bool,
    /// How strong the line below is, from 0 to 1.
    strength: Option<Spring>,
    pace: Pace,
    placeholder: text::paragraph::Plain<<Renderer as text::Renderer>::Paragraph>,
}

impl State {
    fn caret_is_visible(&self) -> bool {
        match (self.focus, self.now) {
            (Some(focus), Some(now)) if !self.window_is_unfocused => {
                now.saturating_duration_since(focus).as_millis() / BLINK % 2 == 0
            }
            _ => false,
        }
    }
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focus.is_some()
    }

    fn focus(&mut self) {
        let now = Instant::now();
        self.focus = Some(now);
        self.now = Some(now);
        self.reveal = true;
    }

    fn unfocus(&mut self) {
        self.focus = None;
        self.preedit = None;
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Field<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let padding = self.frame.map_or(Padding::ZERO, |frame| frame.padding);
        let width = (limits.max().width - padding.x()).max(1.0);
        let mut inner = self.draft.0.borrow_mut();
        let wrap_at = (!self.is_single_line()).then_some(width);
        let content = inner.arrange(wrap_at, self.text_size, self.rtl);
        let line_height = inner.line_height();

        let state = tree.state.downcast_mut::<State>();
        state.placeholder.update(Text {
            content: &self.placeholder,
            bounds: Size::INFINITE,
            size: Pixels(self.text_size),
            line_height: text::LineHeight::Absolute(Pixels(line_height)),
            font: renderer.default_font(),
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        });

        let tallest = line_height * f32::from(self.max_lines);
        layout::Node::new(Size::new(width, content.height.min(tallest)).expand(padding))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        operation.focusable(self.id.as_ref(), layout.bounds(), state);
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
        let bounds = self.inside(layout.bounds());
        let mut reaction = Reaction::Ignored;

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let Some(position) = cursor.position_over(layout.bounds()) else {
                    if state.focus.take().is_some() {
                        shell.request_redraw();
                    }
                    return;
                };
                self.click(state, *button, position, bounds, shell);
                reaction = Reaction::Moved;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.dragging = false;
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging => {
                if let Some(position) = cursor.land().position() {
                    let mut inner = self.draft.0.borrow_mut();
                    let origin = self.origin(&inner, state, bounds);
                    let at = Point::ORIGIN + (position - (bounds.position() + origin));
                    shaped::point(&mut inner.editor, Pointing::Extend, at);
                    reaction = Reaction::Moved;
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                self.scroll(state, *delta, bounds, shell);
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                text,
                ..
            }) if state.focus.is_some() && !shell.is_event_captured() => {
                reaction = self.press(
                    key,
                    *physical_key,
                    *modifiers,
                    text.as_deref(),
                    clipboard,
                    shell,
                );
            }
            Event::InputMethod(event) if state.focus.is_some() => match event {
                input_method::Event::Opened | input_method::Event::Closed => {
                    state.preedit = None;
                    shell.request_redraw();
                }
                input_method::Event::Preedit(content, selection) => {
                    state.preedit = Some(input_method::Preedit {
                        content: content.clone(),
                        selection: selection.clone(),
                        text_size: Some(Pixels(self.text_size)),
                    });
                    shell.request_redraw();
                }
                input_method::Event::Commit(text) => {
                    state.preedit = None;
                    reaction = Reaction::edited(self.draft.0.borrow_mut().insert(text));
                }
            },
            Event::Window(window::Event::Unfocused) => state.window_is_unfocused = true,
            Event::Window(window::Event::Focused) => {
                state.window_is_unfocused = false;
                state.modifiers = Modifiers::default();
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                self.redrawn(state, *now, bounds, shell);
            }
            _ => {}
        }

        if reaction != Reaction::Ignored {
            if state.focus.is_some() {
                state.focus = Some(Instant::now());
            }
            state.reveal = true;
            shell.capture_event();
            shell.request_redraw();
        }
        if reaction == Reaction::Edited {
            shell.invalidate_layout();
            if let Some(message) = &self.on_edit {
                shell.publish(message.clone());
            }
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
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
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
        if let Some(frame) = &self.frame {
            let area = layout.bounds();
            let strength = state.strength.map_or(0.0, |strength| strength.value());
            let is_used = state.focus.is_some();
            let color = if is_used {
                frame.focused
            } else {
                frame.resting
            };
            // Without a line at rest, it grows from nothing.
            let least = if frame.resting.is_some() { THIN } else { 0.0 };
            let height = least + (WIDTH - least) * strength;
            if let Some(color) = color.filter(|_| height > 0.1) {
                let line = Rectangle {
                    y: area.y + area.height - height,
                    height,
                    ..area
                };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: line,
                        border: border::rounded(height / 2.0),
                        ..renderer::Quad::default()
                    },
                    color,
                );
            }
        }
        let bounds = self.inside(layout.bounds());
        // Leaves room for the caret and for letters that reach out of the line.
        let Some(clip) = bounds.expand(2.0).intersection(viewport) else {
            return;
        };
        let inner = self.draft.0.borrow();
        let origin = bounds.position() + self.origin(&inner, state, bounds);
        let line_height = inner.line_height();

        renderer.with_layer(clip, |renderer| {
            if inner.is_empty() {
                let slack = bounds.width - state.placeholder.min_width();
                let start = if self.rtl { bounds.x + slack } else { bounds.x };
                renderer.fill_paragraph(
                    state.placeholder.raw(),
                    Point::new(start, bounds.y),
                    self.colors.placeholder,
                    clip,
                );
            }
            let mut paint = |x: f32, y: f32, width: f32, height: f32, color: Color| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle::new(
                            Point::new(origin.x + x, origin.y + y),
                            Size::new(width, height),
                        ),
                        ..renderer::Quad::default()
                    },
                    color,
                );
            };
            if let Some((start, end)) = inner.editor.selection_bounds() {
                inner.editor.with_buffer(|buffer| {
                    for run in buffer.layout_runs() {
                        highlight(&run, start, end, |x, width| {
                            paint(
                                x,
                                run.line_top,
                                width,
                                run.line_height,
                                self.colors.selection,
                            );
                        });
                    }
                });
            }
            if state.caret_is_visible() {
                let caret = inner.caret();
                let height = (self.text_size * 1.25).round();
                let y = caret.y + (line_height - height) / 2.0;
                paint(caret.x.max(0.0), y, THIN, height, self.colors.caret);
            }
            if let cosmic_text::BufferRef::Arc(buffer) = inner.editor.buffer_ref() {
                renderer.fill_raw(Raw {
                    buffer: Arc::downgrade(buffer),
                    position: origin,
                    color: self.colors.text,
                    clip_bounds: clip,
                });
            }
        });
    }
}

impl<Message> Field<'_, Message> {
    /// Keeps the caret blinking and in view, and tells the system where text is
    /// being entered.
    fn redrawn(
        &self,
        state: &mut State,
        now: Instant,
        bounds: Rectangle,
        shell: &mut Shell<'_, Message>,
    ) {
        state.now = Some(now);
        let wanted = if state.focus.is_some() { 1.0 } else { 0.0 };
        let strength = state.strength.get_or_insert(Spring::at(wanted, PRESS));
        strength.aim(wanted);
        if strength.is_moving() {
            strength.step(state.pace.tick(now));
            shell.request_redraw();
        } else {
            state.pace.rest();
        }
        let Some(focus) = state.focus else {
            return;
        };
        let inner = self.draft.0.borrow();
        let line_height = inner.line_height();
        let caret = inner.caret();
        if std::mem::take(&mut state.reveal) {
            let base = self.origin(&inner, state, bounds) + state.scroll;
            let (x, y) = (caret.x + base.x, caret.y + base.y);
            if self.is_single_line() {
                let (low, high) = (x - bounds.width + 2.0, x);
                state.scroll.x = state.scroll.x.clamp(low, high.max(low));
                if (0.0..bounds.width).contains(&x) {
                    state.scroll.x = 0.0;
                }
            } else {
                let content = inner.editor.with_buffer(|b| b.layout_runs().count() as f32);
                let hidden = (content * line_height - bounds.height).max(0.0);
                let low = y + line_height - bounds.height;
                state.scroll.y = state.scroll.y.clamp(low.min(y), y).clamp(0.0, hidden);
            }
            shell.request_redraw();
        }

        let position =
            bounds.position() + self.origin(&inner, state, bounds) + (caret - Point::ORIGIN);
        shell.request_input_method(&InputMethod::Enabled {
            cursor: Rectangle::new(position, Size::new(1.0, line_height)),
            purpose: input_method::Purpose::Normal,
            preedit: state.preedit.as_ref().map(input_method::Preedit::as_ref),
        });
        if !state.window_is_unfocused {
            let shown = now.saturating_duration_since(focus).as_millis();
            let rest = BLINK - shown % BLINK;
            let next = now + Duration::from_millis(u64::try_from(rest).unwrap_or_default());
            shell.request_redraw_at(next);
        }
    }
}

impl<'a, Message: Clone + 'a> From<Field<'a, Message>> for Element<'a, Message, Theme, Renderer> {
    fn from(field: Field<'a, Message>) -> Self {
        Self::new(field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(draft: &Draft, text: &str) {
        for c in text.chars() {
            draft.0.borrow_mut().type_in(&c.to_string());
        }
    }

    #[test]
    fn typing_inserts_at_the_caret() {
        let draft = Draft::default();
        typed(&draft, "helo");
        draft.0.borrow_mut().go(Motion::Previous, false);
        typed(&draft, "l");
        assert_eq!(draft.text(), "hello");
        assert!(!draft.is_blank());
    }

    #[test]
    fn words_are_undone_as_a_whole() {
        let draft = Draft::default();
        typed(&draft, "one two");
        assert!(draft.0.borrow_mut().step_back());
        assert_eq!(draft.text(), "one");
        assert!(draft.0.borrow_mut().step_back());
        assert_eq!(draft.text(), "");
        assert!(draft.0.borrow_mut().step_forward());
        assert!(draft.0.borrow_mut().step_forward());
        assert_eq!(draft.text(), "one two");
        assert!(!draft.0.borrow_mut().step_forward());
    }

    #[test]
    fn arrows_follow_the_direction_of_the_text() {
        let draft = Draft::with(100, "سلام");
        // The caret is at the end, which is on the left in Arabic.
        draft.0.borrow_mut().go(Motion::Right, false);
        typed(&draft, "X");
        assert_eq!(draft.text(), "سلاXم");
    }

    #[test]
    fn selections_are_replaced_and_erased() {
        let draft = Draft::with(100, "مرحبا يا صديقي");
        draft.0.borrow_mut().go(Motion::PreviousWord, true);
        assert_eq!(draft.selected().as_deref(), Some("صديقي"));
        draft.insert("أخي");
        assert_eq!(draft.text(), "مرحبا يا أخي");
        draft.0.borrow_mut().erase(Motion::PreviousWord);
        assert_eq!(draft.text(), "مرحبا يا ");
        draft.select_all();
        assert_eq!(draft.cut().as_deref(), Some("مرحبا يا "));
        assert!(draft.0.borrow().is_empty());
    }

    #[test]
    fn long_text_is_cut_off() {
        let draft = Draft::new(5);
        draft.insert("abcdefgh");
        assert_eq!(draft.text(), "abcde");
        draft.insert("x");
        assert_eq!(draft.text(), "abcde");
        draft.select_all();
        draft.insert("سلامات");
        assert_eq!(draft.text(), "سلاما");
        draft.set("1234567");
        assert_eq!(draft.text(), "12345");
    }

    #[test]
    fn several_lines_are_kept() {
        let draft = Draft::with(100, "one\nسطر\n\nfour");
        assert_eq!(draft.text(), "one\nسطر\n\nfour");
        assert_eq!(
            draft
                .0
                .borrow_mut()
                .arrange(Some(300.0), 14.0, false)
                .height,
            80.0
        );
    }

    #[test]
    fn arranging_again_leaves_the_text_alone() {
        let draft = Draft::with(100, "one سطر");
        let place = |draft: &Draft| match draft.0.borrow().editor.buffer_ref() {
            cosmic_text::BufferRef::Arc(buffer) => Arc::downgrade(buffer),
            _ => unreachable!("drafts share their text"),
        };
        let first = draft.0.borrow_mut().arrange(None, 14.0, false);
        let drawn = place(&draft);
        let second = draft.0.borrow_mut().arrange(None, 14.0, false);
        assert_eq!(first, second);
        assert!(drawn.upgrade().is_some());
        typed(&draft, "!");
        assert!(draft.0.borrow_mut().arrange(None, 14.0, false).width > first.width);
    }

    #[test]
    fn home_and_end_follow_the_text() {
        let draft = Draft::with(100, "تعال إلى server");
        draft.0.borrow_mut().go(Motion::Home, false);
        typed(&draft, "<");
        draft.0.borrow_mut().go(Motion::End, false);
        typed(&draft, ">");
        assert_eq!(draft.text(), "<تعال إلى server>");
    }

    #[test]
    fn going_down_and_up_keeps_the_column() {
        let draft = Draft::with(100, "a long first line\nshort\nanother long line");
        draft.0.borrow_mut().arrange(Some(300.0), 14.0, false);
        let go = |motion| draft.0.borrow_mut().go(motion, false);
        // From the end of the last line to the end of the short one, and further.
        go(Motion::Up);
        typed(&draft, "|");
        assert_eq!(draft.text(), "a long first line\nshort|\nanother long line");
        draft.0.borrow_mut().step_back();
        go(Motion::End);
        go(Motion::Down);
        go(Motion::End);
        go(Motion::Up);
        go(Motion::Up);
        typed(&draft, "|");
        let first = draft.text().lines().next().unwrap().to_owned();
        assert!(
            first.starts_with("a long first li") && first.contains('|'),
            "{first}"
        );
        go(Motion::Up);
        go(Motion::Up);
        typed(&draft, "^");
        assert!(draft.text().starts_with('^'));
    }
}
