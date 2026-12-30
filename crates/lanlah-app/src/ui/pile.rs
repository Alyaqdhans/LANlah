//! Things below each other that come and go.
//!
//! What is new unfolds where it belongs, and what is gone folds up there. So one sees what a
//! switch has changed, and whatever lies below gives way instead of jumping. What only changes its
//! place glides there.
//!
//! For that, everything has a name, see [`named`](super::fold::named). The building blocks of the
//! settings and menus use their phrases. Whatever has no name of its own belongs to the last one
//! above it that has.

use std::collections::{HashMap, HashSet};

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::alignment::Horizontal;
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::fold::{self, Fold};
use super::list::{Key, key_of};
use super::motion::{GLIDE, Pace, Spring};
use crate::render::Renderer;

/// Rows that glide further than this pass in front of the others.
const LEAP: f32 = 60.0;

/// Rows below each other. It looks like a column, but nothing in it appears or disappears at once.
pub(crate) struct Pile<'a, Message> {
    /// All of them are folds. As soon as it has been laid out, those that are gone are among them
    /// until nothing can be seen of them any more.
    rows: Vec<(Key, Element<'a, Message>)>,
    /// The last name, and how many rows without one have come after it.
    last: (Key, u32),
    spacing: f32,
    width: Length,
    most: f32,
    align: Horizontal,
    sheet: Option<Color>,
}

impl<'a, Message: 'a> Pile<'a, Message> {
    pub(crate) const fn new() -> Self {
        Self {
            rows: Vec::new(),
            last: (0, 0),
            spacing: 0.0,
            width: Length::Shrink,
            most: f32::INFINITY,
            align: Horizontal::Left,
            sheet: None,
        }
    }

    pub(crate) fn push(mut self, row: impl Into<Element<'a, Message>>) -> Self {
        let row = row.into();
        let size = row.as_widget().size_hint();
        let name = fold::name_of(&row);
        let mut key = name.unwrap_or_else(|| {
            self.last.1 += 1;
            key_of(self.last)
        });
        // Something that may be there is not, but it still counts, so that what comes after it
        // does not take its place.
        if size.is_void() {
            return self;
        }
        if name.is_some() {
            self.last = (key, 0);
        }
        // Nobody has the same name as somebody else.
        while self.rows.iter().any(|(known, _)| *known == key) {
            key = key_of(key);
        }
        let row = if fold::can_fold(&row) {
            row
        } else {
            Fold::new(Some(row)).into()
        };
        self.width = self.width.enclose(size.width);
        self.rows.push((key, row));
        self
    }

    pub(crate) fn extend(
        self,
        rows: impl IntoIterator<Item = impl Into<Element<'a, Message>>>,
    ) -> Self {
        rows.into_iter().fold(self, Self::push)
    }

    pub(crate) fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub(crate) fn max_width(mut self, most: f32) -> Self {
        self.most = most;
        self
    }

    pub(crate) fn align_x(mut self, align: Horizontal) -> Self {
        self.align = align;
        self
    }

    /// Says what is behind it, for rows that pass others.
    pub(crate) fn on(mut self, sheet: Color) -> Self {
        self.sheet = Some(sheet);
        self
    }
}

/// Finds the order of everything that is there now and of what is still folding up. That stays
/// behind whatever it stood behind. Returns the names together with their trees, if they have
/// been there before.
fn merge(
    keys: Vec<Key>,
    trees: Vec<Tree>,
    wanted: &[Key],
    is_seen: impl Fn(&Tree) -> bool,
) -> Vec<(Key, Option<Tree>)> {
    let is_there: HashSet<Key> = wanted.iter().copied().collect();
    let mut known = HashMap::new();
    let mut gone: HashMap<Option<Key>, Vec<(Key, Option<Tree>)>> = HashMap::new();
    let mut last = None;
    for (key, tree) in keys.into_iter().zip(trees) {
        if is_there.contains(&key) {
            known.insert(key, tree);
            last = Some(key);
        } else if is_seen(&tree) {
            gone.entry(last).or_default().push((key, Some(tree)));
        }
    }
    let mut rows = gone.remove(&None).unwrap_or_default();
    for key in wanted {
        rows.push((*key, known.remove(key)));
        rows.extend(gone.remove(&Some(*key)).into_iter().flatten());
    }
    rows
}

/// Compares rows with what is known about them. Those that are new unfold, and those that are
/// gone stay until they have folded up. All of that is only for folds.
pub(super) fn compare<'a, Message: 'a>(
    keys: &mut Vec<Key>,
    trees: &mut Vec<Tree>,
    rows: &[(Key, Element<'a, Message>)],
) {
    let before = (std::mem::take(keys), std::mem::take(trees));
    let wanted: Vec<Key> = rows.iter().map(|(key, _)| *key).collect();
    let mut rows = rows.iter().peekable();
    let is_seen = |tree: &Tree| fold::is_fold(tree) && fold::is_seen(tree);
    for (key, known) in merge(before.0, before.1, &wanted, is_seen) {
        let row = rows.next_if(|(wanted, _)| *wanted == key);
        let child = match (row, known) {
            (Some((_, row)), Some(mut child)) => {
                child.diff(row);
                child
            }
            (Some((_, row)), None) => {
                let mut child = Tree::new(row);
                if fold::is_fold(&child) {
                    fold::arrive(&mut child);
                }
                child
            }
            (None, Some(mut child)) => {
                Fold::<Message>::empty().diff(&mut child);
                child
            }
            (None, None) => continue,
        };
        keys.push(key);
        trees.push(child);
    }
}

/// Gives everything that is folding up a place among the others again.
pub(super) fn fill<'a, Message: 'a>(keys: &[Key], rows: &mut Vec<(Key, Element<'a, Message>)>) {
    if keys.len() == rows.len() {
        return;
    }
    let mut there = std::mem::take(rows).into_iter().peekable();
    rows.extend(keys.iter().map(|key| {
        let row = there.next_if(|(known, _)| known == key);
        row.unwrap_or_else(|| (*key, Fold::empty().into()))
    }));
}

#[derive(Default)]
struct State {
    /// The names of all rows, also of those that are folding up.
    keys: Vec<Key>,
    /// Where each of them belongs.
    places: Vec<f32>,
    room: f32,
    /// How far they still are from there.
    shifts: HashMap<Key, Spring>,
    /// Where they were, between a change and the next layout.
    before: HashMap<Key, f32>,
    pace: Pace,
}

impl State {
    fn shift(&self, key: Key) -> f32 {
        self.shifts.get(&key).map_or(0.0, Spring::value)
    }

    /// Lets every row glide from where it was to where it belongs now. Rows that others have
    /// pushed aside are not among them, because those take their time.
    fn glide(&mut self) {
        let before = std::mem::take(&mut self.before);
        let mut known = std::mem::take(&mut self.shifts);
        for (key, to) in self.keys.iter().zip(&self.places) {
            let Some(from) = before.get(key) else {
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
        self.shifts.retain(|_, spring| spring.is_moving());
    }
}

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for Pile<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            keys: self.rows.iter().map(|(key, _)| *key).collect(),
            ..State::default()
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.rows.iter().map(|(_, row)| Tree::new(row)).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let drawn = state.keys.iter().zip(&state.places);
        let drawn = drawn.map(|(key, place)| (*key, place + state.shift(*key)));
        state.before = drawn.collect();
        compare(&mut state.keys, &mut tree.children, &self.rows);
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let state = tree.state.downcast_mut::<State>();
        fill(&state.keys, &mut self.rows);
        let limits = limits.max_width(self.most).width(self.width);
        let room = limits.max().width;
        let inside = Limits::new(Size::ZERO, Size::new(room, f32::INFINITY));
        let (mut y, mut above, mut widest) = (0.0, 0.0_f32, 0.0_f32);
        state.places.clear();
        let mut nodes = Vec::with_capacity(self.rows.len());
        for ((_, row), child) in self.rows.iter_mut().zip(&mut tree.children) {
            let node = row.as_widget_mut().layout(child, renderer, &inside);
            // The distance to the one above unfolds together with it.
            let share = fold::share(child);
            y += self.spacing * share.min(above);
            above = above.max(share);
            state.places.push(y);
            y += node.size().height;
            widest = widest.max(node.size().width);
            nodes.push(node);
        }
        // In another width, everything is somewhere else. That is nothing to look at.
        if (state.room - room).abs() > 0.5 {
            state.room = room;
            state.before.clear();
        }
        if !state.before.is_empty() {
            state.glide();
        }
        let size = limits.resolve(self.width, Length::Shrink, Size::new(widest, y));
        let rows = state.keys.iter().zip(&state.places).zip(nodes);
        let nodes = rows.map(|((key, place), node)| {
            let free = size.width - node.size().width;
            let x = match self.align {
                Horizontal::Left => 0.0,
                Horizontal::Center => free / 2.0,
                Horizontal::Right => free,
            };
            node.move_to(Point::new(x, place + state.shift(*key).round()))
        });
        Node::with_children(size, nodes.collect())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            let rows = self.rows.iter_mut().zip(&mut tree.children);
            for (((_, row), child), layout) in rows.zip(layout.children()) {
                row.as_widget_mut()
                    .operate(child, layout, renderer, operation);
            }
        });
    }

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
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if state.shifts.is_empty() {
                state.pace.rest();
            } else {
                let seconds = state.pace.tick(*now);
                // The same picture is prepared once more after that, and has nothing new then.
                if seconds > 0.0 {
                    state.shifts.retain(|_, spring| {
                        spring.step(seconds);
                        spring.is_moving()
                    });
                    shell.invalidate_layout();
                }
                shell.request_redraw();
            }
        }
        let rows = self.rows.iter_mut().zip(&mut tree.children);
        for (((_, row), child), layout) in rows.zip(layout.children()) {
            row.as_widget_mut().update(
                child, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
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
        let rows = self.rows.iter().zip(&tree.children);
        let rows = rows
            .zip(layout.children())
            .map(|(((_, row), child), layout)| {
                row.as_widget()
                    .mouse_interaction(child, layout, cursor, viewport, renderer)
            });
        rows.max().unwrap_or_default()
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
        let rows = self.rows.iter().zip(&tree.children).zip(layout.children());
        let seen = rows.filter(|(_, layout)| layout.bounds().intersects(viewport));
        let draw = |renderer: &mut Renderer, row: &Element<'_, Message>, child, layout| {
            row.as_widget()
                .draw(child, renderer, theme, style, layout, cursor, viewport);
        };
        let mut passing = Vec::new();
        for (((key, row), child), layout) in seen {
            if state.shift(*key).abs() > LEAP && self.sheet.is_some() {
                passing.push((row, child, layout));
            } else {
                draw(renderer, row, child, layout);
            }
        }
        for (row, child, layout) in passing {
            renderer.with_layer(*viewport, |renderer| {
                let sheet = renderer::Quad {
                    bounds: layout.bounds(),
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(sheet, self.sheet.unwrap_or(Color::TRANSPARENT));
                draw(renderer, row, child, layout);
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
        let rows = self.rows.iter_mut().zip(&mut tree.children);
        let rows = rows.zip(layout.children());
        let overlays = rows.filter_map(|(((_, row), child), layout)| {
            row.as_widget_mut()
                .overlay(child, layout, renderer, viewport, translation)
        });
        let overlays: Vec<_> = overlays.collect();
        (!overlays.is_empty()).then(|| overlay::Group::with_children(overlays).overlay())
    }
}

impl<'a, Message: 'a> From<Pile<'a, Message>> for Element<'a, Message> {
    fn from(pile: Pile<'a, Message>) -> Self {
        Self::new(pile)
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::Space;

    use super::super::fold::named;
    use super::*;

    type Row = Element<'static, ()>;

    fn row() -> Row {
        Space::new().height(20.0).into()
    }

    fn keys(rows: Vec<Row>) -> Vec<Key> {
        let pile = Pile::new().extend(rows);
        pile.rows.iter().map(|(key, _)| *key).collect()
    }

    #[test]
    fn everything_is_found_again() {
        let before = keys(vec![
            named("echo", row()),
            row(),
            row(),
            named("key", row()),
        ]);
        assert_eq!(before.len(), 4);
        // Something new between them does not change who the others are.
        let after = keys(vec![
            named("echo", row()),
            row(),
            row(),
            named("delay", row()),
            row(),
            named("key", row()),
        ]);
        assert_eq!(before[..3], after[..3]);
        assert_eq!(before[3], after[5]);
        // Something that may be there keeps its place while it is not.
        let nothing = || Row::from(None::<Row>);
        let with = keys(vec![named("echo", row()), row(), row()]);
        let without = keys(vec![named("echo", row()), nothing(), row()]);
        assert_eq!([with[0], with[2]], without[..]);
        // The same name twice is still two of them.
        let twice = keys(vec![named("echo", row()), named("echo", row()), row()]);
        assert_eq!(twice.iter().collect::<HashSet<_>>().len(), 3);
    }

    fn merged(before: &[Key], after: &[Key], is_seen: bool) -> Vec<(Key, bool)> {
        let trees = before.iter().map(|_| Tree::empty()).collect();
        let rows = merge(before.to_vec(), trees, after, |_| is_seen);
        let rows = rows.into_iter().map(|(key, tree)| (key, tree.is_some()));
        rows.collect()
    }

    #[test]
    fn what_is_gone_folds_up_where_it_was() {
        let rows = merged(&[1, 2, 3, 4], &[1, 4, 5], true);
        assert_eq!(
            rows,
            [(1, true), (2, true), (3, true), (4, true), (5, false)]
        );
        // The first one, and all of them.
        assert_eq!(merged(&[1, 2], &[2], true), [(1, true), (2, true)]);
        assert_eq!(
            merged(&[1, 2], &[3], true),
            [(1, true), (2, true), (3, false)]
        );
        // As soon as nothing is left of them, they are forgotten.
        assert_eq!(merged(&[1, 2, 3], &[3], false), [(3, true)]);
        // What moves takes along what has folded up behind it.
        assert_eq!(
            merged(&[1, 2, 3], &[3, 1], true),
            [(3, true), (1, true), (2, true)]
        );
    }

    #[test]
    fn whoever_changes_places_glides() {
        let mut state = State {
            keys: vec![2, 1, 3],
            places: vec![0.0, 40.0, 80.0],
            before: HashMap::from([(1, 0.0), (2, 40.0), (3, 80.0)]),
            ..State::default()
        };
        state.glide();
        assert_eq!([1, 2, 3].map(|key| state.shift(key)), [-40.0, 40.0, 0.0]);
        // Whoever changes them again on the way sets off from there.
        for spring in state.shifts.values_mut() {
            spring.step(0.05);
        }
        let on_the_way = state.shift(1);
        assert!((-40.0..-5.0).contains(&on_the_way), "{on_the_way}");
        state.before = HashMap::from([(1, 40.0 + on_the_way), (2, -on_the_way), (3, 80.0)]);
        (state.keys, state.places) = (vec![1, 2, 3], vec![0.0, 40.0, 80.0]);
        state.glide();
        assert!((state.shift(1) - 40.0 - on_the_way).abs() < 0.01);
    }
}
