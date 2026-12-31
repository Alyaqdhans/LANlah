//! Things next to each other in reading order, on as many lines as they need.
//!
//! If they have names, see [`named`](super::fold::named), they glide to their new places when one
//! of them comes or goes.

use std::collections::HashMap;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::list::{Key, key_of};
use super::motion::{GLIDE, Pace, Spring};
use super::{Element, Ui, fold};
use crate::render::Renderer;

/// Things that stand on as many lines as they need.
pub(crate) struct Flow<'a, Message> {
    items: Vec<Element<'a, Message>>,
    /// Room between two things on a line, and between two lines.
    spacing: Size,
    /// Whether the first one is at the right.
    is_right: bool,
    /// How far down things are that are lower than others on the same line: 1 for the ground.
    down: f32,
    /// How many of the last ones stand at the far end of their line.
    far: usize,
}

impl<'a, Message> Flow<'a, Message> {
    pub(crate) fn new(ui: &Ui, items: Vec<Element<'a, Message>>, spacing: Size) -> Self {
        Self {
            items,
            spacing,
            is_right: ui.rtl(),
            down: 1.0,
            far: 0,
        }
    }

    /// Puts things that are lower than others in the middle of their line, instead of letting
    /// all of them stand on the same ground.
    pub(crate) fn middle(mut self) -> Self {
        self.down = 0.5;
        self
    }

    /// Lets so many of the last ones stand at the far end of their line, where one looks for what
    /// comes next. Then it takes all the width there is.
    pub(crate) fn far(mut self, count: usize) -> Self {
        self.far = count;
        self
    }
}

/// Finds a place for things of these sizes, and says how much room all of them take. `down` says
/// where on their line those are that are lower than others, and `far` how many of the last ones
/// stand at the far end.
fn arrange(
    sizes: &[Size],
    room: f32,
    spacing: Size,
    is_right: bool,
    down: f32,
    far: usize,
) -> (Vec<Point>, Size) {
    // Where every line begins, and how wide and high it is.
    let mut lines: Vec<(usize, Size)> = Vec::new();
    for (index, size) in sizes.iter().enumerate() {
        match lines.last_mut() {
            Some((_, line)) if line.width + spacing.width + size.width <= room + 0.5 => {
                line.width += spacing.width + size.width;
                line.height = line.height.max(size.height);
            }
            _ => lines.push((index, *size)),
        }
    }
    let widest = lines.iter().map(|(_, line)| line.width).fold(0.0, f32::max);
    let width = if far > 0 && room.is_finite() {
        room.max(widest)
    } else {
        widest
    };
    let far = sizes.len().saturating_sub(far);
    let mut places = Vec::with_capacity(sizes.len());
    let mut top = 0.0;
    for (number, (first, line)) in lines.iter().enumerate() {
        let end = lines.get(number + 1).map_or(sizes.len(), |(next, _)| *next);
        let mut x = 0.0;
        for (index, size) in sizes.iter().enumerate().take(end).skip(*first) {
            if index == far.max(*first) {
                x += width - line.width;
            }
            let left = if is_right { width - x - size.width } else { x };
            let below = ((line.height - size.height) * down).round();
            places.push(Point::new(left, top + below));
            x += size.width + spacing.width;
        }
        top += line.height + spacing.height;
    }
    let height = if lines.is_empty() {
        0.0
    } else {
        top - spacing.height
    };
    (places, Size::new(width, height))
}

/// What is known about the things, so that they can glide.
#[derive(Default)]
struct State {
    keys: Vec<Key>,
    /// Where each of them belongs, counted from the side where reading begins.
    places: Vec<Point>,
    room: f32,
    /// How far they still are from there.
    shifts: HashMap<Key, [Spring; 2]>,
    /// Where they were, between a change and the next layout.
    before: HashMap<Key, Point>,
    pace: Pace,
}

impl State {
    fn shift(&self, key: Key) -> Vector {
        let shift = self.shifts.get(&key);
        shift.map_or(Vector::ZERO, |[x, y]| Vector::new(x.value(), y.value()))
    }

    /// Lets everything glide from where it was to where it belongs now.
    fn glide(&mut self) {
        let before = std::mem::take(&mut self.before);
        for (key, to) in self.keys.iter().zip(&self.places) {
            let Some(way) = before.get(key).map(|from| *from - *to) else {
                continue;
            };
            let [x, y] = self
                .shifts
                .entry(*key)
                .or_insert([Spring::at(0.0, GLIDE); 2]);
            x.displace(way.x - x.value());
            y.displace(way.y - y.value());
        }
        self.shifts
            .retain(|_, shift| shift.iter().any(Spring::is_moving));
    }
}

impl<Message> Flow<'_, Message> {
    /// What everything is called. Whatever has no name is what stands at its place.
    fn keys(&self) -> Vec<Key> {
        let items = self.items.iter().enumerate();
        let name = |(place, item)| fold::name_of(item).unwrap_or(key_of(place));
        items.map(name).collect()
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Flow<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            keys: self.keys(),
            ..State::default()
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let keys = std::mem::replace(&mut state.keys, self.keys());
        if keys == state.keys {
            tree.diff_children(&self.items);
            return;
        }
        let places = keys.iter().zip(&state.places);
        let places = places.map(|(key, place)| (*key, *place + state.shift(*key)));
        state.before = places.collect();
        let mut known: HashMap<Key, Tree> = keys.into_iter().zip(tree.children.drain(..)).collect();
        let items = self.items.iter().zip(&state.keys);
        tree.children = items
            .map(|(item, key)| match known.remove(key) {
                Some(mut child) => {
                    child.diff(item);
                    child
                }
                None => Tree::new(item),
            })
            .collect();
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let limits = limits.loose();
        let items = self.items.iter_mut().zip(&mut tree.children);
        let nodes = items.map(|(item, tree)| item.as_widget_mut().layout(tree, renderer, &limits));
        let nodes: Vec<Node> = nodes.collect();
        let sizes: Vec<Size> = nodes.iter().map(Node::size).collect();
        let room = limits.max().width;
        let (spacing, is_right) = (self.spacing, self.is_right);
        let (places, size) = arrange(&sizes, room, spacing, is_right, self.down, self.far);
        let state = tree.state.downcast_mut::<State>();
        let starts = places.iter().zip(&sizes).map(|(place, own)| {
            let x = if self.is_right {
                size.width - place.x - own.width
            } else {
                place.x
            };
            Point::new(x, place.y)
        });
        state.places = starts.collect();
        // In another width, everything is somewhere else. That is nothing to look at.
        if (state.room - room).abs() > 0.5 {
            state.room = room;
            state.before.clear();
        }
        if !state.before.is_empty() {
            state.glide();
        }
        let nodes = nodes.into_iter().zip(places).zip(&state.keys);
        let nodes = nodes.map(|((node, place), key)| {
            let Vector { x, y } = state.shift(*key);
            let x = if self.is_right { -x } else { x };
            node.move_to(place + Vector::new(x.round(), y.round()))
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
        let items = self.items.iter_mut().zip(&mut tree.children);
        for ((item, tree), layout) in items.zip(layout.children()) {
            item.as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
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
                    state.shifts.retain(|_, shift| {
                        for spring in shift.iter_mut() {
                            spring.step(seconds);
                        }
                        shift.iter().any(Spring::is_moving)
                    });
                    shell.invalidate_layout();
                }
                shell.request_redraw();
            }
        }
        let items = self.items.iter_mut().zip(&mut tree.children);
        for ((item, tree), layout) in items.zip(layout.children()) {
            item.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        let items = self.items.iter().zip(&tree.children);
        items
            .zip(layout.children())
            .map(|((item, tree), layout)| {
                item.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        let items = self.items.iter().zip(&tree.children);
        for ((item, tree), layout) in items.zip(layout.children()) {
            item.as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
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
        overlay::from_children(
            &mut self.items,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Flow<'a, Message>> for Element<'a, Message> {
    fn from(flow: Flow<'a, Message>) -> Self {
        Self::new(flow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_does_not_fit_goes_to_the_next_line() {
        let sizes = [(40.0, 10.0), (50.0, 20.0), (30.0, 10.0), (200.0, 10.0)];
        let sizes = sizes.map(|(width, height)| Size::new(width, height));
        let spacing = Size::new(10.0, 5.0);
        let (places, all) = arrange(&sizes, 100.0, spacing, false, 1.0, 0);
        let places: Vec<_> = places.iter().map(|place| (place.x, place.y)).collect();
        // The first two stand on the same ground.
        assert_eq!(places, [(0.0, 10.0), (50.0, 0.0), (0.0, 25.0), (0.0, 40.0)]);
        assert_eq!(all, Size::new(200.0, 50.0));

        let (places, _) = arrange(&sizes[..2], 100.0, spacing, true, 0.5, 0);
        let places: Vec<_> = places.iter().map(|place| (place.x, place.y)).collect();
        assert_eq!(places, [(60.0, 5.0), (0.0, 0.0)]);
        let nothing = arrange(&[], 100.0, spacing, true, 1.0, 0);
        assert_eq!(nothing, (Vec::new(), Size::ZERO));
    }

    #[test]
    fn what_comes_next_stands_at_the_far_end() {
        let sizes = [30.0, 40.0, 50.0].map(|width| Size::new(width, 10.0));
        let spacing = Size::new(10.0, 5.0);
        let places = |room, is_right, far| {
            let (places, all) = arrange(&sizes, room, spacing, is_right, 1.0, far);
            let places = places.iter().map(|place| (place.x, place.y));
            (places.collect::<Vec<_>>(), all)
        };
        // All of them fit, and the last two stand together.
        let one = [(0.0, 0.0), (100.0, 0.0), (150.0, 0.0)];
        assert_eq!(
            places(200.0, false, 2),
            (one.to_vec(), Size::new(200.0, 10.0))
        );
        let mirrored = [(170.0, 0.0), (60.0, 0.0), (0.0, 0.0)];
        assert_eq!(places(200.0, true, 2).0, mirrored);
        // The last one needs a line of its own, and stands at the end of it.
        let two = [(0.0, 0.0), (40.0, 0.0), (50.0, 15.0)];
        assert_eq!(
            places(100.0, false, 1),
            (two.to_vec(), Size::new(100.0, 25.0))
        );
        assert_eq!(places(100.0, false, 2).0, [(0.0, 0.0), (60.0, 0.0), two[2]]);
        // Nobody knows where the end is.
        assert_eq!(places(f32::INFINITY, false, 1).1, Size::new(140.0, 10.0));
    }

    #[test]
    fn the_others_close_the_gap() {
        let mut state = State {
            keys: vec![2, 3],
            places: vec![Point::new(0.0, 0.0), Point::new(60.0, 0.0)],
            before: HashMap::from([
                (1, Point::new(0.0, 0.0)),
                (2, Point::new(50.0, 0.0)),
                (3, Point::new(0.0, 25.0)),
            ]),
            ..State::default()
        };
        state.glide();
        assert_eq!(state.shift(2), Vector::new(50.0, 0.0));
        assert_eq!(state.shift(3), Vector::new(-60.0, 25.0));
        assert_eq!(state.shift(1), Vector::ZERO);
    }
}
