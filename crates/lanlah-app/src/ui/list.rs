//! A scrolling column that keeps its place.
//!
//! A conversation does not remember a distance in pixels but the row at its top,
//! or that it is at its end. Nothing jumps when older messages appear above,
//! when a row changes its height or when the window becomes narrower.
//!
//! In a list of people, rows glide to their new places, so that everybody can
//! see where something went. Rows that are folds unfold when they come and fold up
//! when they go.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::gradient::Linear;
use iced::keyboard::{self, Key as Pressed, key::Named};
use iced::time::Instant;
use iced::{
    Background, Color, Event, Length, Point, Rectangle, Size, Theme, Vector, border, window,
};

use super::motion::{self, GLIDE, Pace, SCROLL, Spring};
use super::pile;
use super::steer::{self, Kind};
use super::switchboard::Socket;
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

/// A key for something that has no identifier.
pub(crate) fn key_of(what: impl Hash) -> Key {
    let mut hasher = DefaultHasher::new();
    what.hash(&mut hasher);
    hasher.finish()
}

/// Width of the strip that reacts to the pointer as a scrollbar.
const BAR: f32 = 12.0;
/// Shortest length of the scrollbar's handle.
const HANDLE: f32 = 32.0;
/// Room that the handle leaves for the line, above and below it.
const PASSAGE: f32 = 6.0;
/// How far one notch of a mouse wheel scrolls.
const NOTCH: f32 = 64.0;
/// How long a row is highlighted after jumping to it.
const FLASH: Duration = Duration::from_millis(1600);
/// How far the toolbar reaches out of the top of its row.
const REACH: f32 = 14.0;
/// Distance of the toolbar from the edge.
const TOOLBAR_MARGIN: f32 = 26.0;
/// How far the list can be pulled beyond its ends.
const PULL: f32 = 18.0;
/// Room below a row that unfolds, for the way back to the end.
const BELOW: f32 = 56.0;
/// Rows that glide further than this pass in front of the others.
const LEAP: f32 = 60.0;
/// Where a list goes on, it fades within this distance of its edge.
pub(super) const FADE: f32 = 30.0;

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
    sheet: Color,
    hovered: Color,
    flash: Color,
    bar: Color,
    used_bar: Color,
}

/// The parts of the scrollbar's handle that are drawn. Nothing ever lies on the line, so there is a
/// gap where it passes.
fn around(handle: Rectangle, line: Option<f32>) -> impl Iterator<Item = Rectangle> {
    let end = handle.y + handle.height;
    let (above, below) = line.map_or((end, end), |line| (line - PASSAGE, line + PASSAGE));
    let parts = [(handle.y, end.min(above)), (handle.y.max(below), end)];
    let parts = parts.into_iter().map(move |(from, to)| Rectangle {
        y: from,
        height: to - from,
        ..handle
    });
    // Whatever is not even as long as it is wide looks like dirt.
    parts.filter(|part| part.height >= part.width)
}

type Toolbar<'a, Message> = Box<dyn Fn(usize) -> Option<Element<'a, Message>> + 'a>;
type OnMenu<'a, Message> = Box<dyn Fn(usize, Point) -> Option<Message> + 'a>;

/// Rows below each other that can be scrolled.
#[expect(
    clippy::struct_excessive_bools,
    reason = "they do not depend on each other"
)]
pub(crate) struct List<'a, Message> {
    rows: Vec<(Key, Element<'a, Message>)>,
    rtl: bool,
    shades: Shades,
    height: Length,
    margin: f32,
    /// Hangs from its end, like a conversation.
    is_history: bool,
    /// Whether the last row is really the last one, so that new rows after it
    /// are followed.
    is_complete: bool,
    /// Rows glide to new places.
    glides: bool,
    /// Reacts to the keys that turn pages.
    has_pages: bool,
    /// The row that never leaves the screen.
    kept: Option<Key>,
    /// The row the line begins below, and who has to know where that is.
    plug: Option<(Key, Socket)>,
    scope: Key,
    target: Option<(u64, Target)>,
    /// A row that the user has just opened or closed something in.
    steady: Option<(u64, Key)>,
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
                sheet: ui.colors.sheet,
                hovered: ui.colors.hover,
                flash: ui.colors.selection.scale_alpha(0.6),
                bar: ui.colors.line.scale_alpha(0.3),
                used_bar: ui.colors.line.scale_alpha(0.65),
            },
            height: Length::Fill,
            margin: 0.0,
            is_history: false,
            is_complete: true,
            glides: false,
            has_pages: false,
            kept: None,
            plug: None,
            scope: 0,
            target: None,
            steady: None,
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
        self.has_pages = true;
        self.is_complete = complete;
        self
    }

    /// Lets the keys that turn pages do so.
    pub(crate) fn pages(mut self) -> Self {
        self.has_pages = true;
        self
    }

    /// Lets rows glide when their order or height changes.
    pub(crate) fn glides(mut self) -> Self {
        self.glides = true;
        self
    }

    /// Keeps a row at the edge instead of letting it leave the screen.
    pub(crate) fn keep(mut self, row: Option<Key>) -> Self {
        self.kept = row;
        self
    }

    /// Lets the line begin below a row.
    pub(crate) fn plug(mut self, row: Option<Key>, socket: Socket) -> Self {
        self.plug = row.map(|row| (row, socket));
        self
    }

    /// Says what is behind it, unless that is the sheet of the window.
    pub(crate) fn on(mut self, color: Color) -> Self {
        self.shades.sheet = color;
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

    /// Keeps a row where it is while something unfolds in it, once for every new `serial`.
    /// It only gives way as far as that is needed to see all of it.
    pub(crate) fn steady(mut self, serial: u64, row: Key) -> Self {
        self.steady = Some((serial, row));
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

    /// Whether a row is drawn in front of the others: because it passes them,
    /// because it stays in sight while they scroll, or because it has grown and
    /// the next ones come out from under it.
    fn leaps(&self, state: &State, key: Key) -> bool {
        let is_held = || {
            !state.shifts.is_empty()
                || state.row(key).is_some_and(|row| {
                    let bottom = state.offset + state.viewport;
                    row.y < state.offset || row.y + row.height > bottom
                })
        };
        state.shift(key).abs() > LEAP || (self.kept == Some(key) && is_held())
    }

    #[expect(clippy::too_many_arguments, reason = "the arguments of drawing")]
    fn draw_rows(
        &self,
        state: &State,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        cursor: mouse::Cursor,
        bounds: Rectangle,
        clip: Rectangle,
    ) {
        let kept = self.kept;
        let origin = state.origin(bounds);
        let shade = |renderer: &mut Renderer, key: Key, color| {
            if let Some(row) = state.row(key) {
                let area = Rectangle {
                    width: bounds.width,
                    ..row + origin
                };
                let quad = renderer::Quad {
                    bounds: area,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, color);
            }
        };
        let draw_row = |renderer: &mut Renderer, index: usize, clip: Rectangle| {
            let origin = origin + state.lift(index, kept);
            self.rows[index].1.as_widget().draw(
                &tree.children[index],
                renderer,
                theme,
                style,
                Layout::with_offset(origin, &state.nodes[index]),
                cursor,
                &clip,
            );
        };
        // Rows that are being unrolled end at the line, and whatever passes the
        // others does so in front of them.
        let (mut unrolled, mut leaping) = (Vec::new(), Vec::new());
        renderer.with_layer(clip, |renderer| {
            if let Some((key, _)) = state.flash {
                shade(renderer, key, self.shades.flash);
            } else if let Some(toolbar) = &state.toolbar {
                shade(renderer, toolbar.key, self.shades.hovered);
            }
            for (index, key) in state.keys.iter().enumerate() {
                if !state.is_visible(index, kept) {
                } else if state.unrolled.contains(key) {
                    unrolled.push(index);
                } else if self.leaps(state, *key) {
                    leaping.push(index);
                } else {
                    draw_row(renderer, index, clip);
                }
            }
        });
        let above = Rectangle {
            height: state.plug_height(kept).unwrap_or(bounds.height),
            ..bounds
        };
        if let Some(clip) = above.intersection(&clip).filter(|_| !unrolled.is_empty()) {
            renderer.with_layer(clip, |renderer| {
                for index in unrolled {
                    draw_row(renderer, index, clip);
                }
            });
        }
        self.draw_fades(state, renderer, bounds, clip);
        // Nothing passes in front of the conversation that is open.
        leaping.sort_by_key(|index| kept == Some(state.keys[*index]));
        for index in leaping {
            renderer.with_layer(clip, |renderer| {
                let area = renderer::Quad {
                    bounds: state.place(index, kept) + origin,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(area, self.shades.sheet);
                draw_row(renderer, index, clip);
            });
        }
    }

    /// Where rows are cut off, they fade, so that nobody takes that for the end.
    fn draw_fades(
        &self,
        state: &State,
        renderer: &mut Renderer,
        bounds: Rectangle,
        clip: Rectangle,
    ) {
        // The row that never leaves the screen is an edge itself.
        let kept = self.kept.and_then(|key| state.row(key));
        let kept = kept.map_or([0.0; 2], |row| {
            let is_above = row.y < state.offset;
            let is_below = row.y + row.height > state.offset + state.viewport;
            [is_above, is_below].map(|is_held| if is_held { row.height } else { 0.0 })
        });
        let height = FADE.min(bounds.height / 3.0);
        let top = bounds.y + kept[0];
        let bottom = bounds.y + bounds.height - kept[1] - height;
        // The closer the end is, the less there is of it.
        let hidden = [state.offset, state.hidden() - state.offset];
        for (hidden, y, angle) in [
            (hidden[0], top, 0.0),
            (hidden[1], bottom, std::f32::consts::PI),
        ] {
            let share = (hidden / FADE).min(1.0);
            if share <= 0.0 {
                continue;
            }
            let color = self.shades.sheet;
            let fade = Linear::new(angle)
                .add_stop(0.0, color.scale_alpha(0.0))
                .add_stop(1.0, color.scale_alpha(share));
            let quad = renderer::Quad {
                bounds: Rectangle {
                    y,
                    height,
                    ..bounds
                },
                ..renderer::Quad::default()
            };
            // Texts are in front of everything else that is in the same layer.
            renderer.with_layer(clip, |renderer| {
                renderer.fill_quad(quad, Background::Gradient(fade.into()));
            });
        }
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
    /// A row in which something has unfolded, and how far below the top edge it began.
    Steady(Key, f32),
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
    /// The last row that was kept where it was.
    steadied: u64,
    flash: Option<(Key, Option<Instant>)>,
    hovered: Option<Key>,
    toolbar: Option<ShownToolbar>,
    /// Where the handle of the scrollbar was grabbed.
    grabbed: Option<f32>,
    is_near_bar: bool,
    reported: Option<Sight>,
    /// How far rows still are from their places.
    shifts: HashMap<Key, Spring>,
    /// The row the line begins below, and how far it still is from there.
    plugged: Option<(Key, Spring)>,
    /// Rows that are being unrolled above the line.
    unrolled: HashSet<Key>,
    /// How far there still is to scroll.
    rest: Spring,
    /// How far everything is from where it belongs, because the list was pulled
    /// beyond its end or has made room for something new.
    pull: Spring,
    pace: Pace,
    /// The previous places, between a change and the next layout.
    before: Option<Before>,
}

/// What is known about the rows before they are laid out again.
struct Before {
    /// Where they were on screen.
    places: HashMap<Key, f32>,
    /// Where the line began on screen.
    plug: Option<f32>,
    last: Option<Key>,
    is_at_end: bool,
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
            steadied: 0,
            flash: None,
            hovered: None,
            toolbar: None,
            grabbed: None,
            is_near_bar: false,
            reported: None,
            shifts: HashMap::new(),
            plugged: None,
            unrolled: HashSet::new(),
            rest: Spring::at(0.0, SCROLL),
            pull: Spring::at(0.0, GLIDE),
            pace: Pace::default(),
            before: None,
        }
    }

    /// Remembers where everything is on screen, before the rows change.
    fn remember(&self, is_history: bool) -> Option<Before> {
        if self.nodes.is_empty() || self.nodes.len() != self.keys.len() {
            return None;
        }
        let places = self.keys.iter().zip(&self.nodes).filter(|_| !is_history);
        Some(Before {
            places: places
                .map(|(key, node)| (*key, node.bounds().y + self.shift(*key) - self.offset))
                .collect(),
            plug: self.plugged.as_ref().and_then(|(key, spring)| {
                let row = self.row(*key)?;
                Some(row.y + row.height + spring.value() - self.offset)
            }),
            last: self.keys.last().copied(),
            is_at_end: self.anchor == Anchor::End,
        })
    }

    /// Lets every row glide from where it was to where it is now.
    fn glide(&mut self, before: &Before, plug: Option<Key>) {
        if plug != self.plugged.as_ref().map(|(key, _)| *key) {
            let is_new = |key: &Key| !before.places.contains_key(key);
            self.unrolled = self.keys.iter().copied().filter(is_new).collect();
        }
        let known = self.plugged.take().map(|(_, spring)| spring);
        self.plugged = plug.and_then(|key| {
            let row = self.row(key)?;
            let to = row.y + row.height - self.offset;
            let mut spring = known.unwrap_or(Spring::at(0.0, GLIDE));
            spring.displace(before.plug.map_or(0.0, |from| from - to) - spring.value());
            Some((key, spring))
        });
        let mut known = std::mem::take(&mut self.shifts);
        for (key, node) in self.keys.iter().zip(&self.nodes) {
            let to = node.bounds().y - self.offset;
            let Some(from) = before.places.get(key) else {
                continue;
            };
            let spring = known.remove(key);
            if spring.is_some() || (from - to).abs() > 0.5 {
                // It keeps its speed.
                let mut spring = spring.unwrap_or(Spring::at(0.0, GLIDE));
                spring.displace(from - to - spring.value());
                self.shifts.insert(*key, spring);
            }
        }
    }

    /// Makes room at the end of a conversation instead of jumping there.
    fn make_room(&mut self, before: &Before) {
        let added = before
            .last
            .and_then(|key| self.row(key))
            .map(|row| self.end_of_rows() - row.y - row.height);
        if let Some(added) = added
            && before.is_at_end
            && self.anchor == Anchor::End
            && added > 0.5
            && added < self.viewport * 0.6
        {
            self.pull.displace(added);
        }
    }

    fn end_of_rows(&self) -> f32 {
        self.nodes.last().map_or(0.0, |node| {
            let row = node.bounds();
            row.y + row.height
        })
    }

    /// How far a row still is from its place.
    fn shift(&self, key: Key) -> f32 {
        self.shifts.get(&key).map_or(0.0, Spring::value)
    }

    /// Where a row is drawn, relative to the start of the content.
    fn place(&self, index: usize, kept: Option<Key>) -> Rectangle {
        let row = self.nodes[index].bounds();
        let key = self.keys[index];
        let y = row.y + self.shift(key);
        let y = if kept == Some(key) {
            let lowest = self.offset + self.viewport - row.height;
            y.min(lowest).max(self.offset)
        } else {
            y
        };
        Rectangle { y, ..row }
    }

    /// How far a row is drawn from where it was laid out.
    fn lift(&self, index: usize, kept: Option<Key>) -> Vector {
        let row = self.nodes[index].bounds();
        Vector::new(0.0, (self.place(index, kept).y - row.y).round())
    }

    /// Where the line begins, from the top of the list.
    fn plug_height(&self, kept: Option<Key>) -> Option<f32> {
        let (key, spring) = self.plugged.as_ref()?;
        let row = self.row(*key)?;
        let lowest = self.viewport - row.height;
        let mut y = row.y - self.offset;
        if kept == Some(*key) {
            y = y.min(lowest).max(0.0);
        }
        // It stays below the row that never leaves the screen.
        let top = kept
            .and_then(|key| self.row(key))
            .map_or(0.0, |row| row.height);
        let height = y + row.height + spring.value() + self.pull.value();
        Some(height.min(self.viewport).max(top))
    }

    /// Whether another picture is needed.
    fn is_moving(&self) -> bool {
        self.rest.is_moving()
            || self.pull.is_moving()
            || !self.shifts.is_empty()
            || self
                .plugged
                .as_ref()
                .is_some_and(|(_, spring)| spring.is_moving())
    }

    /// Moves everything on.
    fn advance(&mut self, seconds: f32, is_history: bool, is_complete: bool) {
        let before = self.rest.value();
        self.rest.step(seconds);
        let step = before - self.rest.value();
        if step != 0.0 {
            let wanted = self.offset + step;
            self.scroll_to(wanted, is_history, is_complete);
            let beyond = wanted - self.offset;
            if beyond.abs() > 0.5 {
                // There is no more. What is left of the movement pulls at the
                // end, which gives way a little.
                self.rest.jump(0.0);
                let room = 1.0 - (self.pull.value().abs() / PULL).min(1.0);
                self.pull
                    .displace(-(beyond * 0.5).clamp(-PULL, PULL) * room);
            }
        }
        self.pull.step(seconds);
        self.shifts.retain(|_, spring| {
            spring.step(seconds);
            spring.is_moving()
        });
        if let Some((_, spring)) = &mut self.plugged {
            spring.step(seconds);
            if !spring.is_moving() {
                self.unrolled.clear();
            }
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
            Anchor::Steady(key, below) => {
                if let Some(row) = self.row(key) {
                    // Below the last row, there is only the margin.
                    let room = (self.content - row.y - row.height).min(BELOW);
                    let lowest = (self.viewport - row.height - room).max(0.0);
                    self.offset = (row.y - below.min(lowest)).clamp(0.0, hidden);
                    // It goes on to unfold.
                    return;
                }
                self.offset
            }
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
        let y = bounds.y - self.offset.round() + self.pull.value().round();
        Vector::new(bounds.x, y)
    }

    fn is_visible(&self, index: usize, kept: Option<Key>) -> bool {
        let row = self.place(index, kept);
        let top = self.offset - self.pull.value();
        row.y + row.height >= top && row.y <= top + self.viewport
    }

    /// The row at a position in the window.
    fn row_at(&self, position: Point, bounds: Rectangle, kept: Option<Key>) -> Option<usize> {
        let y = position.y - self.origin(bounds).y;
        let is_hit = |row: Rectangle| row.y <= y && y < row.y + row.height;
        // The one that never leaves the screen lies above the others.
        let kept_index = kept.and_then(|key| self.keys.iter().position(|known| *known == key));
        if let Some(index) = kept_index.filter(|index| is_hit(self.place(*index, kept))) {
            return Some(index);
        }
        if !self.shifts.is_empty() {
            return (0..self.nodes.len()).find(|index| is_hit(self.place(*index, None)));
        }
        let index = self.nodes.partition_point(|node| {
            let row = node.bounds();
            row.y + row.height <= y
        });
        let row = self.nodes.get(index)?.bounds();
        (row.y <= y).then_some(index)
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

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for List<'a, Message> {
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
        state.before = state.remember(self.is_history);
        if self.glides && state.scope == self.scope {
            pile::compare(&mut state.keys, &mut tree.children, &self.rows);
            return;
        }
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
        pile::fill(&state.keys, &mut self.rows);
        let room = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let before = state.before.take();
        if let Some((serial, key)) = self.steady
            && state.steadied != serial
        {
            state.steadied = serial;
            if let Some(row) = state.row(key) {
                state.anchor = Anchor::Steady(key, row.y - state.offset);
            }
        }
        let mut y = self.margin;
        state.nodes.clear();
        for ((_, row), child) in self.rows.iter_mut().zip(&mut tree.children) {
            let node = row.as_widget_mut().layout(child, renderer, &room);
            let height = node.size().height;
            state.nodes.push(node.move_to(Point::new(0.0, y)));
            y += height;
        }
        state.content = y + self.margin;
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
            // Whoever sent the list there wants to know where it is now.
            state.reported = None;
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
        let plug = self.plug.as_ref().map(|(key, _)| *key);
        match &before {
            Some(before) if self.is_history => state.make_room(before),
            Some(before) if self.glides => state.glide(before, plug),
            None if state.plugged.is_none() => {
                state.plugged = plug.map(|key| (key, Spring::at(0.0, GLIDE)));
            }
            _ => {}
        }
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
        let state = state.downcast_mut::<State>();
        let origin = state.origin(bounds);
        let kept = self.kept;
        operation.container(None, bounds);
        let wish = steer::view(operation, bounds, |operation| {
            operation.traverse(&mut |operation| {
                let rows = self.rows.iter_mut().zip(&mut *children).enumerate();
                for (index, ((_, row), child)) in rows {
                    let offset = origin + state.lift(index, kept);
                    let layout = Layout::with_offset(offset, &state.nodes[index]);
                    let area = layout.bounds();
                    let has_menu = self.on_menu.as_ref();
                    if has_menu.is_some_and(|menu| menu(index, area.center()).is_some()) {
                        steer::stop(operation, area, Kind::Menu);
                    }
                    row.as_widget_mut()
                        .operate(child, layout, renderer, operation);
                }
                if let Some(origin) = state.toolbar_origin(bounds, self.rtl)
                    && let Some(toolbar) = &mut state.toolbar
                    && let Some(element) = &mut self.shown_toolbar
                {
                    let layout = Layout::with_offset(origin, &toolbar.node);
                    let element = element.as_widget_mut();
                    element.operate(&mut toolbar.tree, layout, renderer, operation);
                }
            });
        });
        match wish {
            Some(step) if motion::is_allowed() => state.rest.displace(step),
            Some(step) => {
                state.scroll_to(state.offset + step, self.is_history, self.is_complete);
            }
            None => {}
        }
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
        let kept = self.kept;
        // What lies above the others has the pointer to itself.
        let hit = pointer
            .position()
            .and_then(|position| state.row_at(position, bounds, kept));
        for (index, ((_, row), child)) in self.rows.iter_mut().zip(children).enumerate() {
            if only_visible && !state.is_visible(index, kept) {
                continue;
            }
            let pointer = if hit.is_none_or(|hit| hit == index) {
                pointer
            } else {
                pointer.levitate()
            };
            row.as_widget_mut().update(
                child,
                event,
                Layout::with_offset(origin + state.lift(index, kept), &state.nodes[index]),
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
                match delta {
                    // A finger on a trackpad moves the list directly, a wheel
                    // pushes it.
                    mouse::ScrollDelta::Lines { y, .. } if motion::is_allowed() => {
                        state.rest.displace(-y * NOTCH);
                        shell.request_redraw();
                    }
                    mouse::ScrollDelta::Lines { y, .. } => {
                        let wanted = state.offset - y * NOTCH;
                        state.scroll_to(wanted, self.is_history, self.is_complete);
                    }
                    mouse::ScrollDelta::Pixels { y, .. } => {
                        state.rest.jump(0.0);
                        let wanted = state.offset - y;
                        state.scroll_to(wanted, self.is_history, self.is_complete);
                    }
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
                if !shell.is_event_captured() =>
            {
                if let Some(on_menu) = &self.on_menu
                    && let Some(position) = pointer.position()
                    && let Some(index) = hit
                    && let Some(message) = on_menu(index, position)
                {
                    shell.publish(message);
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Pressed::Named(key @ (Named::PageUp | Named::PageDown)),
                modified_key: Pressed::Named(_),
                ..
            }) if self.has_pages && !shell.is_event_captured() => {
                let page = state.viewport * 0.85;
                let step = if *key == Named::PageUp { -page } else { page };
                if motion::is_allowed() {
                    state.rest.displace(step);
                    shell.request_redraw();
                } else {
                    state.scroll_to(state.offset + step, self.is_history, self.is_complete);
                }
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if state.is_moving() {
                    let seconds = state.pace.tick(*now);
                    state.advance(seconds, self.is_history, self.is_complete);
                    shell.request_redraw();
                } else {
                    state.pace.rest();
                }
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
        if let Some((_, socket)) = &self.plug
            && let Some(height) = state.plug_height(kept)
        {
            let rest = state.plugged.as_ref().map_or(0.0, |(_, way)| way.value());
            socket.set_row(bounds.y + height, rest);
        }
        if self.toolbar.is_some() {
            let hovered = if is_over_toolbar {
                state.toolbar.as_ref().map(|toolbar| toolbar.key)
            } else {
                hit.map(|index| state.keys[index])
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
        let hit = state.row_at(position, bounds, self.kept);
        hit.map_or(mouse::Interaction::None, |index| {
            let origin = state.origin(bounds) + state.lift(index, self.kept);
            self.rows[index].1.as_widget().mouse_interaction(
                &tree.children[index],
                Layout::with_offset(origin, &state.nodes[index]),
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
        self.draw_rows(state, tree, renderer, theme, style, cursor, bounds, clip);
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
            let line = self
                .plug
                .as_ref()
                .and_then(|_| state.plug_height(self.kept));
            let line = line.map(|height| bounds.y + height);
            renderer.with_layer(clip, |renderer| {
                for part in around(area, line) {
                    let quad = renderer::Quad {
                        bounds: part,
                        border: border::rounded(width / 2.0),
                        ..renderer::Quad::default()
                    };
                    renderer.fill_quad(quad, color);
                }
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
        let lifts: Vec<Option<Vector>> = (0..state.nodes.len())
            .map(|index| {
                let is_visible = state.is_visible(index, self.kept);
                is_visible.then(|| state.lift(index, self.kept))
            })
            .collect();
        let State { nodes, toolbar, .. } = state;

        let mut overlays = Vec::new();
        for ((((_, row), child), node), lift) in
            self.rows.iter_mut().zip(children).zip(&*nodes).zip(lifts)
        {
            if let Some(lift) = lift {
                overlays.extend(row.as_widget_mut().overlay(
                    child,
                    Layout::with_offset(origin + lift, node),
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
    fn the_scrollbar_leaves_room_for_the_line() {
        let handle = Rectangle::new(Point::new(5.0, 10.0), Size::new(4.0, 100.0));
        let drawn = |line| -> Vec<(f32, f32)> {
            let parts = around(handle, line);
            parts.map(|part| (part.y, part.y + part.height)).collect()
        };
        assert_eq!(drawn(None), [(10.0, 110.0)]);
        assert_eq!(drawn(Some(50.0)), [(10.0, 44.0), (56.0, 110.0)]);
        // It passes somewhere else, or right at an end.
        assert_eq!(drawn(Some(0.0)), [(10.0, 110.0)]);
        assert_eq!(drawn(Some(200.0)), [(10.0, 110.0)]);
        assert_eq!(drawn(Some(12.0)), [(18.0, 110.0)]);
        assert_eq!(drawn(Some(114.0)), [(10.0, 108.0)]);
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
    fn what_unfolds_stays_in_sight() {
        let mut state = State::new(0, true);
        rows(&mut state, &[(1, 80.0), (2, 20.0), (3, 30.0)]);
        state.settle(true, true);
        assert_eq!(state.offset, 30.0);
        // The second one begins 50 below the edge, and there is room for it to grow, apart
        // from what the way back to the end needs.
        state.anchor = Anchor::Steady(2, 50.0);
        rows(&mut state, &[(1, 80.0), (2, 45.0)]);
        state.settle(true, true);
        assert_eq!(state.offset, 25.0);
        rows(&mut state, &[(1, 80.0), (2, 34.0), (3, 130.0)]);
        state.settle(true, true);
        assert_eq!(state.offset, 70.0);
        rows(&mut state, &[(1, 80.0), (2, 60.0)]);
        state.content += 14.0;
        state.settle(true, true);
        assert_eq!(state.offset, state.hidden());
        // Now it has to move up to be seen completely, but never beyond the edge.
        rows(&mut state, &[(1, 80.0), (2, 70.0)]);
        state.settle(true, true);
        assert_eq!(state.offset, 50.0);
        rows(&mut state, &[(1, 80.0), (2, 170.0), (3, 30.0)]);
        state.settle(true, true);
        assert_eq!(state.offset, 80.0);
        // Whoever scrolls decides again.
        state.scroll_to(180.0, true, true);
        assert_eq!(state.anchor, Anchor::End);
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
        let row_at = |y, kept| state.row_at(Point::new(20.0, y), bounds, kept);
        assert_eq!(row_at(21.0, None), Some(0));
        assert_eq!(row_at(51.0, None), Some(1));
        assert_eq!(row_at(500.0, None), None);
        // The one that is kept lies above the others.
        assert_eq!(row_at(115.0, Some(3)), Some(2));
        assert_eq!(row_at(21.0, Some(1)), Some(0));
        assert_eq!(state.anchor, Anchor::Offset(50.0));
    }

    #[test]
    fn rows_glide_from_where_they_were() {
        let mut state = State::new(0, false);
        rows(&mut state, &[(1, 40.0), (2, 40.0), (3, 40.0)]);
        state.plugged = Some((1, Spring::at(0.0, GLIDE)));
        let before = state.remember(false).unwrap();
        // The third one comes first, and the line belongs to it now.
        rows(&mut state, &[(3, 60.0), (1, 40.0), (2, 40.0)]);
        state.glide(&before, Some(3));
        assert_eq!(state.shift(3), 80.0);
        assert_eq!(state.shift(1), -60.0);
        assert_eq!(state.plug_height(None), Some(40.0));
        for _ in 0..90 {
            state.advance(1.0 / 60.0, false, true);
        }
        assert!(!state.is_moving());
        assert_eq!(state.plug_height(None), Some(60.0));
    }

    #[test]
    fn a_row_in_motion_keeps_its_speed() {
        let mut state = State::new(0, false);
        rows(&mut state, &[(1, 40.0), (2, 40.0)]);
        let before = state.remember(false).unwrap();
        rows(&mut state, &[(2, 40.0), (1, 40.0)]);
        state.glide(&before, None);
        state.advance(0.08, false, true);
        let place = state.shift(1);
        // Nothing changes, but everything is laid out again.
        let before = state.remember(false).unwrap();
        state.glide(&before, None);
        assert_eq!(state.shift(1), place);
        state.advance(1.0 / 60.0, false, true);
        assert!((state.shift(1) - place).abs() > 1.0);
    }

    #[test]
    fn a_conversation_makes_room_for_new_messages() {
        let mut state = State::new(0, true);
        rows(&mut state, &[(1, 80.0), (2, 80.0)]);
        state.settle(true, true);
        let before = state.remember(true).unwrap();
        rows(&mut state, &[(1, 80.0), (2, 80.0), (3, 40.0)]);
        state.settle(true, true);
        state.make_room(&before);
        // At first everything is where it was.
        assert_eq!(state.offset - state.pull.value(), 60.0);
        // Older messages do not push anything.
        let before = state.remember(true).unwrap();
        state.pull.jump(0.0);
        rows(&mut state, &[(9, 50.0), (1, 80.0), (2, 80.0), (3, 40.0)]);
        state.settle(true, true);
        state.make_room(&before);
        assert_eq!(state.pull.value(), 0.0);
    }

    #[test]
    fn the_wheel_pushes_and_the_end_gives_way() {
        let mut state = State::new(0, false);
        rows(&mut state, &[(1, 80.0), (2, 80.0)]);
        state.rest.displace(300.0);
        let mut furthest = 0.0_f32;
        for _ in 0..90 {
            state.advance(1.0 / 60.0, false, true);
            furthest = furthest.min(state.pull.value());
        }
        assert_eq!(state.offset, 60.0);
        assert!((-PULL..-3.0).contains(&furthest), "{furthest}");
        assert!(!state.is_moving());
    }

    #[test]
    fn the_open_conversation_stays_in_sight() {
        let mut state = State::new(0, false);
        rows(&mut state, &[(1, 80.0), (2, 80.0), (3, 80.0)]);
        state.plugged = Some((1, Spring::at(0.0, GLIDE)));
        state.scroll_to(140.0, false, true);
        assert_eq!(state.place(0, Some(1)).y, 140.0);
        assert_eq!(state.plug_height(Some(1)), Some(80.0));
        state.plugged = Some((3, Spring::at(0.0, GLIDE)));
        state.scroll_to(0.0, false, true);
        assert_eq!(state.place(2, Some(3)).y, 20.0);
        assert_eq!(state.plug_height(Some(3)), Some(100.0));
    }
}
