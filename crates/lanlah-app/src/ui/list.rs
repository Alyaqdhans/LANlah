//! A scrolling column that keeps its place.
//!
//! A conversation does not remember a distance in pixels but the row at its top,
//! or that it is at its end. Nothing jumps when older messages appear above,
//! when a row changes its height or when the window becomes narrower.

use std::collections::HashMap;
use std::time::Duration;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::keyboard::{self, Key as Pressed, key::Named};
use iced::time::Instant;
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, border, window};

use super::{Element, Ui};
use crate::render::Renderer;

/// Identifies a row for as long as it exists.
pub(crate) type Key = u64;

/// A key made of the beginning of something random, such as an identifier.
pub(crate) fn key(id: &[u8]) -> Key {
    let mut key = [0; 8];
    key.copy_from_slice(&id[..8]);
    Key::from_le_bytes(key)
}

/// Width of the strip that reacts to the pointer as a scrollbar.
const BAR: f32 = 12.0;
/// Shortest length of the scrollbar's handle.
const HANDLE: f32 = 32.0;
/// How far one notch of a mouse wheel scrolls.
const NOTCH: f32 = 64.0;
/// How long a row is highlighted after jumping to it.
const FLASH: Duration = Duration::from_millis(1600);
/// How far the toolbar reaches out of the top of its row.
const REACH: f32 = 14.0;
/// Distance of the toolbar from the edge.
const TOOLBAR_MARGIN: f32 = 18.0;

/// Where to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// The end.
    End,
    /// A row, which can be highlighted for a moment.
    Row {
        /// Which one.
        key: Key,
        /// Whether to highlight it.
        flash: bool,
    },
}

/// Which part of a list is on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sight {
    /// Whether the last row is completely visible.
    pub(crate) at_end: bool,
    /// The first row, while it is close.
    pub(crate) near_start: Option<Key>,
    /// The last row, while it is close.
    pub(crate) near_end: Option<Key>,
}

/// The colours a list paints with.
#[derive(Clone, Copy, Debug)]
struct Shades {
    hovered: Color,
    flash: Color,
    bar: Color,
    used_bar: Color,
}

type Toolbar<'a, Message> = Box<dyn Fn(usize) -> Option<Element<'a, Message>> + 'a>;
type OnMenu<'a, Message> = Box<dyn Fn(usize, Point) -> Option<Message> + 'a>;

/// Rows below each other that can be scrolled.
pub(crate) struct List<'a, Message> {
    rows: Vec<(Key, Element<'a, Message>)>,
    rtl: bool,
    shades: Shades,
    height: Length,
    margin: f32,
    spacing: f32,
    /// Hangs from its end, like a conversation.
    is_history: bool,
    /// Whether the last row is really the last one, so that new rows after it
    /// are followed.
    is_complete: bool,
    scope: Key,
    target: Option<(u64, Target)>,
    toolbar: Option<Toolbar<'a, Message>>,
    shown_toolbar: Option<Element<'a, Message>>,
    held: Option<Key>,
    on_menu: Option<OnMenu<'a, Message>>,
    on_sight: Option<Box<dyn Fn(Sight) -> Message + 'a>>,
}

impl<'a, Message> List<'a, Message> {
    /// A list that starts at its first row.
    pub(crate) fn new(ui: &Ui, rows: Vec<(Key, Element<'a, Message>)>) -> Self {
        Self {
            rows,
            rtl: ui.rtl(),
            shades: Shades {
                hovered: ui.colors.hover,
                flash: ui.colors.accent_soft,
                bar: ui.colors.active,
                used_bar: ui.colors.faint,
            },
            height: Length::Fill,
            margin: 0.0,
            spacing: 0.0,
            is_history: false,
            is_complete: true,
            scope: 0,
            target: None,
            toolbar: None,
            shown_toolbar: None,
            held: None,
            on_menu: None,
            on_sight: None,
        }
    }

    /// Shows a single piece of content that may be taller than the window.
    pub(crate) fn page(ui: &Ui, scope: Key, content: impl Into<Element<'a, Message>>) -> Self {
        Self::new(ui, vec![(scope, content.into())]).scope(scope)
    }

    /// Makes it hang from its end. Rows added there are followed while the end
    /// is in sight, but only if `complete` says that nothing is missing there.
    pub(crate) fn history(mut self, complete: bool) -> Self {
        self.is_history = true;
        self.is_complete = complete;
        self
    }

    /// Only takes as much height as the rows need.
    pub(crate) fn shrink(mut self) -> Self {
        self.height = Length::Shrink;
        self
    }

    /// Space above the first and below the last row.
    pub(crate) fn margin(mut self, margin: f32) -> Self {
        self.margin = margin;
        self
    }

    /// Space between rows.
    pub(crate) fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    /// Says what is being listed. The place is forgotten when it changes.
    pub(crate) fn scope(mut self, scope: Key) -> Self {
        self.scope = scope;
        self
    }

    /// Goes somewhere, once for every new `serial`.
    pub(crate) fn go(mut self, serial: u64, target: Target) -> Self {
        self.target = Some((serial, target));
        self
    }

    /// Shows a toolbar at the row under the pointer, made on demand. Rows
    /// without a toolbar are not highlighted either.
    pub(crate) fn toolbar(
        mut self,
        toolbar: impl Fn(usize) -> Option<Element<'a, Message>> + 'a,
    ) -> Self {
        self.toolbar = Some(Box::new(toolbar));
        self
    }

    /// Keeps the toolbar at a row, for instance while its menu is open.
    pub(crate) fn hold(mut self, row: Option<Key>) -> Self {
        self.held = row;
        self
    }

    /// Asked when a context menu is wanted for a row.
    pub(crate) fn on_menu(
        mut self,
        message: impl Fn(usize, Point) -> Option<Message> + 'a,
    ) -> Self {
        self.on_menu = Some(Box::new(message));
        self
    }

    /// Sent when another part of the list comes into sight.
    pub(crate) fn on_sight(mut self, message: impl Fn(Sight) -> Message + 'a) -> Self {
        self.on_sight = Some(Box::new(message));
        self
    }

    /// Builds the toolbar of the row that should have one.
    fn arrange_toolbar(&mut self, state: &mut State, renderer: &Renderer, width: f32) {
        let made = self.held.or(state.hovered).and_then(|key| {
            let index = state.keys.iter().position(|known| *known == key)?;
            Some((key, self.toolbar.as_ref()?(index)?))
        });
        let Some((key, mut element)) = made else {
            state.toolbar = None;
            self.shown_toolbar = None;
            return;
        };
        let mut tree = match state.toolbar.take() {
            Some(mut known) if known.key == key => {
                known.tree.diff(&element);
                known.tree
            }
            _ => Tree::new(&element),
        };
        let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let node = element.as_widget_mut().layout(&mut tree, renderer, &limits);
        state.toolbar = Some(ShownToolbar { key, tree, node });
        self.shown_toolbar = Some(element);
    }

    fn sight(state: &State) -> Sight {
        let hidden = state.hidden();
        let close = state.viewport * 1.5;
        Sight {
            at_end: state.offset >= hidden - 2.0,
            near_start: state.keys.first().copied().filter(|_| state.offset < close),
            near_end: state
                .keys
                .last()
                .copied()
                .filter(|_| hidden - state.offset < close),
        }
    }
}

/// What the place in the list is tied to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Anchor {
    /// A distance from the start.
    Offset(f32),
    /// The end.
    End,
    /// A row, and how much of it is hidden above the top edge.
    Row(Key, f32),
}

struct ShownToolbar {
    key: Key,
    tree: Tree,
    node: Node,
}

struct State {
    scope: Key,
    keys: Vec<Key>,
    /// Where the rows are, relative to the start of the content.
    nodes: Vec<Node>,
    /// Height of all rows together.
    content: f32,
    viewport: f32,
    anchor: Anchor,
    /// How much of the content is hidden above the top edge.
    offset: f32,
    /// The last target that was obeyed.
    steered: u64,
    flash: Option<(Key, Option<Instant>)>,
    hovered: Option<Key>,
    toolbar: Option<ShownToolbar>,
    /// Where the handle of the scrollbar was grabbed.
    grabbed: Option<f32>,
    is_near_bar: bool,
    reported: Option<Sight>,
}

impl State {
    fn new(scope: Key, is_history: bool) -> Self {
        Self {
            scope,
            keys: Vec::new(),
            nodes: Vec::new(),
            content: 0.0,
            viewport: 0.0,
            anchor: if is_history {
                Anchor::End
            } else {
                Anchor::Offset(0.0)
            },
            offset: 0.0,
            steered: 0,
            flash: None,
            hovered: None,
            toolbar: None,
            grabbed: None,
            is_near_bar: false,
            reported: None,
        }
    }

    /// How far the list can be scrolled.
    fn hidden(&self) -> f32 {
        (self.content - self.viewport).max(0.0)
    }

    fn row(&self, key: Key) -> Option<Rectangle> {
        let index = self.keys.iter().position(|known| *known == key)?;
        self.nodes.get(index).map(Node::bounds)
    }

    /// Finds out where the anchor is now.
    fn settle(&mut self, is_history: bool, is_complete: bool) {
        let hidden = self.hidden();
        let wanted = match self.anchor {
            Anchor::Offset(offset) => offset,
            Anchor::End => hidden,
            Anchor::Row(key, above) => self.row(key).map_or(self.offset, |row| row.y + above),
        };
        self.scroll_to(wanted, is_history, is_complete);
    }

    fn scroll_to(&mut self, offset: f32, is_history: bool, is_complete: bool) {
        let hidden = self.hidden();
        self.offset = offset.clamp(0.0, hidden);
        self.anchor = if !is_history {
            Anchor::Offset(self.offset)
        } else if is_complete && self.offset >= hidden - 1.0 {
            Anchor::End
        } else {
            let top = self.keys.iter().zip(&self.nodes).find(|(_, node)| {
                let row = node.bounds();
                row.y + row.height > self.offset
            });
            top.map_or(Anchor::End, |(key, node)| {
                Anchor::Row(*key, self.offset - node.bounds().y)
            })
        };
    }

    /// Moves from the content to the window.
    fn origin(&self, bounds: Rectangle) -> Vector {
        Vector::new(bounds.x, bounds.y - self.offset.round())
    }

    fn is_visible(&self, node: &Node) -> bool {
        let row = node.bounds();
        row.y + row.height >= self.offset && row.y <= self.offset + self.viewport
    }

    /// The row at a position in the window.
    fn row_at(&self, position: Point, bounds: Rectangle) -> Option<Key> {
        let y = position.y - self.origin(bounds).y;
        let index = self.nodes.partition_point(|node| {
            let row = node.bounds();
            row.y + row.height <= y
        });
        let row = self.nodes.get(index)?.bounds();
        (row.y <= y).then(|| self.keys[index])
    }

    /// Where the toolbar is in the window, together with its layout offset.
    fn toolbar_origin(&self, bounds: Rectangle, rtl: bool) -> Option<Vector> {
        let toolbar = self.toolbar.as_ref()?;
        let row = self.row(toolbar.key)? + self.origin(bounds);
        let size = toolbar.node.size();
        let x = if rtl {
            bounds.x + TOOLBAR_MARGIN
        } else {
            bounds.x + bounds.width - size.width - TOOLBAR_MARGIN
        };
        let lowest = bounds.y + bounds.height - size.height - 2.0;
        // Stays in sight while a long message is scrolled through.
        let y = (row.y - REACH).max((bounds.y + 4.0).min(row.y + row.height - size.height));
        Some(Vector::new(x.round(), y.min(lowest).round()))
    }

    /// The strip and the handle of the scrollbar, if there is one.
    fn bar(&self, bounds: Rectangle, rtl: bool) -> Option<(Rectangle, Rectangle)> {
        let hidden = self.hidden();
        if hidden < 1.0 {
            return None;
        }
        let x = if rtl {
            bounds.x
        } else {
            bounds.x + bounds.width - BAR
        };
        let strip = Rectangle {
            x,
            width: BAR,
            ..bounds
        };
        let room = strip.height - 4.0;
        let length = (room * self.viewport / self.content).max(HANDLE).min(room);
        let y = strip.y + 2.0 + (room - length) * self.offset / hidden;
        let handle = Rectangle {
            y,
            height: length,
            ..strip
        };
        Some((strip, handle))
    }

    /// The offset that puts the handle where the pointer wants it.
    fn offset_for(&self, pointer: f32, grabbed: f32, bounds: Rectangle, handle: f32) -> f32 {
        let room = (bounds.height - 4.0 - handle).max(1.0);
        (pointer - grabbed - bounds.y - 2.0) / room * self.hidden()
    }
}

impl<Message> Widget<Message, Theme, Renderer> for List<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let mut state = State::new(self.scope, self.is_history);
        state.keys = self.rows.iter().map(|(key, _)| *key).collect();
        tree::State::new(state)
    }

    fn children(&self) -> Vec<Tree> {
        self.rows.iter().map(|(_, row)| Tree::new(row)).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let keys = std::mem::take(&mut state.keys);
        let mut known: HashMap<Key, Tree> = keys.into_iter().zip(tree.children.drain(..)).collect();
        if state.scope != self.scope {
            *state = State::new(self.scope, self.is_history);
        }
        for (key, row) in &self.rows {
            let child = match known.remove(key) {
                Some(mut child) => {
                    child.diff(row);
                    child
                }
                None => Tree::new(row),
            };
            tree.children.push(child);
            state.keys.push(*key);
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, self.height)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let width = limits.max().width;
        let state = tree.state.downcast_mut::<State>();
        let room = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let mut y = self.margin;
        state.nodes.clear();
        for ((_, row), child) in self.rows.iter_mut().zip(&mut tree.children) {
            let node = row.as_widget_mut().layout(child, renderer, &room);
            let height = node.size().height;
            state.nodes.push(node.move_to(Point::new(0.0, y)));
            y += height + self.spacing;
        }
        state.content = y - self.spacing.min(y) + self.margin;
        let size = limits.resolve(Length::Fill, self.height, Size::new(width, state.content));
        state.viewport = size.height;

        // A short conversation sits right above the field to write in.
        let slack = state.viewport - state.content;
        if self.is_history && slack > 0.0 {
            for node in &mut state.nodes {
                node.translate_mut(Vector::new(0.0, slack));
            }
            state.content = state.viewport;
        }

        if let Some((serial, target)) = self.target
            && state.steered != serial
        {
            state.steered = serial;
            match target {
                Target::End => state.anchor = Anchor::End,
                Target::Row { key, flash } => {
                    if let Some(row) = state.row(key) {
                        let above = (state.viewport - row.height).max(0.0) / 3.0;
                        state.anchor = Anchor::Row(key, -above);
                        state.flash = flash.then_some((key, None));
                    }
                }
            }
        }
        state.settle(self.is_history, self.is_complete);
        self.arrange_toolbar(state, renderer, width);
        Node::new(size)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let bounds = layout.bounds();
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_ref::<State>();
        let origin = state.origin(bounds);
        operation.container(None, bounds);
        operation.traverse(&mut |operation| {
            for (((_, row), child), node) in
                self.rows.iter_mut().zip(&mut *children).zip(&state.nodes)
            {
                let layout = Layout::with_offset(origin, node);
                row.as_widget_mut()
                    .operate(child, layout, renderer, operation);
            }
        });
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one event passes through all parts in order"
    )]
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let clip = bounds.intersection(viewport).unwrap_or_default();
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let before = state.offset;

        // The scrollbar comes first because it lies above the rows.
        let bar = state.bar(bounds, self.rtl);
        let is_near_bar = bar.is_some_and(|(strip, _)| cursor.is_over(strip));
        if is_near_bar != state.is_near_bar {
            state.is_near_bar = is_near_bar;
            shell.request_redraw();
        }
        if let Some((_, handle)) = bar {
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if is_near_bar => {
                    if let Some(position) = cursor.position() {
                        let within = (handle.y..handle.y + handle.height).contains(&position.y);
                        let grabbed = if within {
                            position.y - handle.y
                        } else {
                            handle.height / 2.0
                        };
                        state.grabbed = Some(grabbed);
                        let offset = state.offset_for(position.y, grabbed, bounds, handle.height);
                        state.scroll_to(offset, self.is_history, self.is_complete);
                    }
                    shell.capture_event();
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                    if let (Some(grabbed), Some(position)) =
                        (state.grabbed, cursor.land().position())
                    {
                        let offset = state.offset_for(position.y, grabbed, bounds, handle.height);
                        state.scroll_to(offset, self.is_history, self.is_complete);
                        shell.capture_event();
                    }
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    if state.grabbed.take().is_some() {
                        shell.request_redraw();
                    }
                }
                _ => {}
            }
        }

        // Then the toolbar, then the rows.
        let is_free = cursor.is_over(clip) && !is_near_bar && state.grabbed.is_none();
        let mut pointer = if is_free { cursor } else { cursor.levitate() };
        let mut is_over_toolbar = false;
        if let Some(origin) = state.toolbar_origin(bounds, self.rtl)
            && let Some(toolbar) = &mut state.toolbar
            && let Some(element) = &mut self.shown_toolbar
        {
            let layout = Layout::with_offset(origin, &toolbar.node);
            element.as_widget_mut().update(
                &mut toolbar.tree,
                event,
                layout,
                pointer,
                renderer,
                clipboard,
                shell,
                &clip,
            );
            if pointer.is_over(layout.bounds()) {
                is_over_toolbar = true;
                pointer = pointer.levitate();
            }
        }
        // Rows out of sight only matter for what is not about the pointer.
        let only_visible = matches!(
            event,
            Event::Mouse(mouse::Event::CursorMoved { .. })
                | Event::Window(window::Event::RedrawRequested(_))
        );
        let origin = state.origin(bounds);
        for (((_, row), child), node) in self.rows.iter_mut().zip(children).zip(&state.nodes) {
            if only_visible && !state.is_visible(node) {
                continue;
            }
            row.as_widget_mut().update(
                child,
                event,
                Layout::with_offset(origin, node),
                pointer,
                renderer,
                clipboard,
                shell,
                &clip,
            );
        }

        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if cursor.is_over(clip) && !shell.is_event_captured() && state.hidden() > 0.0 =>
            {
                let step = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * NOTCH,
                    mouse::ScrollDelta::Pixels { y, .. } => *y,
                };
                state.scroll_to(state.offset - step, self.is_history, self.is_complete);
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
                if !shell.is_event_captured() =>
            {
                if let Some(on_menu) = &self.on_menu
                    && let Some(position) = pointer.position()
                    && let Some(key) = state.row_at(position, bounds)
                    && let Some(index) = state.keys.iter().position(|known| *known == key)
                    && let Some(message) = on_menu(index, position)
                {
                    shell.publish(message);
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Pressed::Named(key @ (Named::PageUp | Named::PageDown)),
                ..
            }) if self.is_history && !shell.is_event_captured() => {
                let page = state.viewport * 0.85;
                let step = if *key == Named::PageUp { -page } else { page };
                state.scroll_to(state.offset + step, self.is_history, self.is_complete);
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some((key, until)) = state.flash {
                    let until = until.unwrap_or(*now + FLASH);
                    state.flash = (*now < until).then_some((key, Some(until)));
                    shell.request_redraw_at(until);
                }
                if let Some(on_sight) = &self.on_sight {
                    let sight = Self::sight(state);
                    if state.reported != Some(sight) {
                        state.reported = Some(sight);
                        shell.publish(on_sight(sight));
                    }
                }
            }
            _ => {}
        }

        if (state.offset - before).abs() > f32::EPSILON {
            shell.request_redraw();
        }
        if self.toolbar.is_some() {
            let hovered = if is_over_toolbar {
                state.toolbar.as_ref().map(|toolbar| toolbar.key)
            } else {
                pointer
                    .position()
                    .and_then(|position| state.row_at(position, bounds))
            };
            if hovered != state.hovered {
                state.hovered = hovered;
                self.arrange_toolbar(state, renderer, bounds.width);
                shell.request_redraw();
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        if state.grabbed.is_some() || state.is_near_bar {
            return mouse::Interaction::Idle;
        }
        let Some(position) = cursor.position_over(bounds) else {
            return mouse::Interaction::None;
        };
        if let Some(origin) = state.toolbar_origin(bounds, self.rtl)
            && let Some(toolbar) = &state.toolbar
            && let Some(element) = &self.shown_toolbar
        {
            let layout = Layout::with_offset(origin, &toolbar.node);
            if layout.bounds().contains(position) {
                let toolbar = element.as_widget().mouse_interaction(
                    &toolbar.tree,
                    layout,
                    cursor,
                    viewport,
                    renderer,
                );
                return toolbar.max(mouse::Interaction::Idle);
            }
        }
        let hit = state
            .row_at(position, bounds)
            .and_then(|key| state.keys.iter().position(|known| *known == key));
        hit.map_or(mouse::Interaction::None, |index| {
            self.rows[index].1.as_widget().mouse_interaction(
                &tree.children[index],
                Layout::with_offset(state.origin(bounds), &state.nodes[index]),
                cursor,
                viewport,
                renderer,
            )
        })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let origin = state.origin(bounds);
        let shade = |renderer: &mut Renderer, key: Key, color| {
            if let Some(row) = state.row(key) {
                let area = renderer::Quad {
                    bounds: Rectangle {
                        width: bounds.width,
                        ..row + origin
                    },
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(area, color);
            }
        };
        renderer.with_layer(clip, |renderer| {
            if let Some((key, _)) = state.flash {
                shade(renderer, key, self.shades.flash);
            } else if let Some(toolbar) = &state.toolbar {
                shade(renderer, toolbar.key, self.shades.hovered);
            }
            for (((_, row), child), node) in self.rows.iter().zip(&tree.children).zip(&state.nodes)
            {
                if state.is_visible(node) {
                    row.as_widget().draw(
                        child,
                        renderer,
                        theme,
                        style,
                        Layout::with_offset(origin, node),
                        cursor,
                        &clip,
                    );
                }
            }
        });
        if let Some(origin) = state.toolbar_origin(bounds, self.rtl)
            && let Some(toolbar) = &state.toolbar
            && let Some(element) = &self.shown_toolbar
        {
            renderer.with_layer(clip, |renderer| {
                element.as_widget().draw(
                    &toolbar.tree,
                    renderer,
                    theme,
                    style,
                    Layout::with_offset(origin, &toolbar.node),
                    cursor,
                    &clip,
                );
            });
        }
        if let Some((_, handle)) = state.bar(bounds, self.rtl) {
            let is_used = state.is_near_bar || state.grabbed.is_some();
            let width = if is_used { 7.0 } else { 4.0 };
            let area = Rectangle {
                x: handle.x + (handle.width - width) / 2.0,
                width,
                ..handle
            };
            let color = if is_used {
                self.shades.used_bar
            } else {
                self.shades.bar
            };
            renderer.with_layer(clip, |renderer| {
                let quad = renderer::Quad {
                    bounds: area,
                    border: border::rounded(width / 2.0),
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, color);
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let bounds = layout.bounds();
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let origin = state.origin(bounds);
        let toolbar_origin = state.toolbar_origin(bounds, self.rtl);
        let (top, bottom) = (state.offset, state.offset + state.viewport);
        let State { nodes, toolbar, .. } = state;

        let mut overlays = Vec::new();
        for (((_, row), child), node) in self.rows.iter_mut().zip(children).zip(&*nodes) {
            let area = node.bounds();
            if area.y + area.height >= top && area.y <= bottom {
                overlays.extend(row.as_widget_mut().overlay(
                    child,
                    Layout::with_offset(origin, node),
                    renderer,
                    viewport,
                    translation,
                ));
            }
        }
        if let (Some(origin), Some(toolbar), Some(element)) =
            (toolbar_origin, toolbar, &mut self.shown_toolbar)
        {
            overlays.extend(element.as_widget_mut().overlay(
                &mut toolbar.tree,
                Layout::with_offset(origin, &toolbar.node),
                renderer,
                viewport,
                translation,
            ));
        }
        (!overlays.is_empty()).then(|| overlay::Group::with_children(overlays).overlay())
    }
}

impl<'a, Message: 'a> From<List<'a, Message>> for Element<'a, Message> {
    fn from(list: List<'a, Message>) -> Self {
        Self::new(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conversation in a window 100 high with rows of the given heights.
    fn rows(state: &mut State, heights: &[(Key, f32)]) {
        let mut y = 0.0;
        state.keys = heights.iter().map(|(key, _)| *key).collect();
        state.nodes = heights
            .iter()
            .map(|(_, height)| {
                let node = Node::new(Size::new(50.0, *height)).move_to(Point::new(0.0, y));
                y += height;
                node
            })
            .collect();
        state.content = y;
        state.viewport = 100.0;
    }

    #[test]
    fn new_messages_are_followed_at_the_end() {
        let mut state = State::new(0, true);
        rows(&mut state, &[(1, 80.0), (2, 80.0)]);
        state.settle(true, true);
        assert_eq!(state.offset, 60.0);
        rows(&mut state, &[(1, 80.0), (2, 80.0), (3, 40.0)]);
        state.settle(true, true);
        assert_eq!(state.offset, 100.0);
    }

    #[test]
    fn older_messages_do_not_move_what_is_being_read() {
        let mut state = State::new(0, true);
        rows(&mut state, &[(5, 80.0), (6, 80.0), (7, 80.0)]);
        state.scroll_to(30.0, true, true);
        assert_eq!(state.anchor, Anchor::Row(5, 30.0));
        rows(
            &mut state,
            &[
                (3, 70.0),
                (4, 50.0),
                (5, 80.0),
                (6, 80.0),
                (7, 80.0),
                (8, 10.0),
            ],
        );
        state.settle(true, true);
        assert_eq!(state.offset, 150.0);
        // The row above becomes higher.
        rows(
            &mut state,
            &[
                (3, 70.0),
                (4, 90.0),
                (5, 80.0),
                (6, 80.0),
                (7, 80.0),
                (8, 10.0),
            ],
        );
        state.settle(true, true);
        assert_eq!(state.offset, 190.0);
    }

    #[test]
    fn an_incomplete_end_is_not_followed() {
        let mut state = State::new(0, true);
        rows(&mut state, &[(1, 80.0), (2, 80.0)]);
        state.scroll_to(60.0, true, false);
        rows(&mut state, &[(1, 80.0), (2, 80.0), (3, 80.0)]);
        state.settle(true, false);
        assert_eq!(state.offset, 60.0);
    }

    #[test]
    fn a_removed_anchor_keeps_the_offset() {
        let mut state = State::new(0, true);
        rows(&mut state, &[(1, 80.0), (2, 80.0), (3, 80.0), (4, 80.0)]);
        state.scroll_to(90.0, true, true);
        rows(&mut state, &[(1, 80.0), (3, 80.0), (4, 80.0)]);
        state.settle(true, true);
        assert_eq!(state.offset, 90.0);
    }

    #[test]
    fn rows_are_found_under_the_pointer() {
        let bounds = Rectangle::new(Point::new(10.0, 20.0), Size::new(50.0, 100.0));
        let mut state = State::new(0, false);
        rows(&mut state, &[(1, 80.0), (2, 80.0), (3, 80.0)]);
        state.scroll_to(50.0, false, true);
        assert_eq!(state.row_at(Point::new(20.0, 21.0), bounds), Some(1));
        assert_eq!(state.row_at(Point::new(20.0, 51.0), bounds), Some(2));
        assert_eq!(state.row_at(Point::new(20.0, 500.0), bounds), None);
        assert_eq!(state.anchor, Anchor::Offset(50.0));
    }
}
