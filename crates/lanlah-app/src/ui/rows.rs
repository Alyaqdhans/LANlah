//! A great many rows, of which only those in sight exist.
//!
//! All of them have the same height, so everybody knows where each of them would be. This is
//! the content of a [`List`](super::list::List), which scrolls it. When some of them come or go,
//! as those in a folder do, the others make room for them or close the gap.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::list::Key;
use super::motion::{Pace, Spring, UNROLL};
use super::steer;
use crate::render::{Afterimage, Renderer};

/// Rows beyond both ends of what is in sight. The keyboard can go there.
const MARGIN: usize = 4;
/// Nobody can see more of a gap than this at once.
const MOST: f32 = 700.0;

/// A row that exists at the moment.
struct Made<'a, Message> {
    index: usize,
    key: Key,
    element: Element<'a, Message>,
    node: Node,
}

/// Rows below each other.
pub(crate) struct Rows<'a, Message> {
    count: usize,
    height: f32,
    make: Box<dyn Fn(usize) -> (Key, Element<'a, Message>) + 'a>,
    made: Vec<Made<'a, Message>>,
}

impl<'a, Message> Rows<'a, Message> {
    /// `make` is asked for a row as soon as it comes into sight, and says how to recognise it
    /// later.
    pub(crate) fn new(
        count: usize,
        height: f32,
        make: impl Fn(usize) -> (Key, Element<'a, Message>) + 'a,
    ) -> Self {
        Self {
            count,
            height,
            make: Box::new(make),
            made: Vec::new(),
        }
    }

    /// The rows that can be seen, and some more: those before a gap and in it, and those after it.
    fn in_sight(
        &self,
        gap: Option<&Gap>,
        bounds: Rectangle,
        viewport: &Rectangle,
    ) -> [Range<usize>; 2] {
        let Some(seen) = bounds.intersection(viewport) else {
            return [0..0, 0..0];
        };
        let border = gap.map_or(self.count, |gap| gap.end().min(self.count));
        let shift = gap.map_or(0.0, |gap| gap.shift(self.height));
        [(0..border, 0.0), (border..self.count, shift)].map(|(all, shift)| {
            let from = seen.y - bounds.y - shift;
            let first = (from / self.height).max(0.0) as usize;
            let last = ((from + seen.height) / self.height).max(0.0) as usize;
            let first = first.saturating_sub(MARGIN).clamp(all.start, all.end);
            first..(last + 1 + MARGIN).clamp(first, all.end)
        })
    }

    /// Finds out where rows have come or gone, if that is in sight.
    fn compare(&self, state: &mut State) {
        let before = std::mem::replace(&mut state.count, self.count);
        if before == self.count || before == 0 {
            return;
        }
        let is_other =
            |(index, key): &&(usize, Key)| *index >= self.count || (self.make)(*index).0 != *key;
        let first = state.known.iter().find(is_other);
        state.gap = first.and_then(|(at, _)| {
            let mut left = Spring::at(1.0, UNROLL);
            left.aim(0.0);
            left.is_moving().then_some(Gap {
                at: *at,
                count: self.count.abs_diff(before),
                is_new: self.count > before,
                left,
            })
        });
        state.gone = state.seen.take();
    }

    /// How high all of them are at the moment.
    fn whole(&self, gap: Option<&Gap>) -> f32 {
        self.count as f32 * self.height + gap.map_or(0.0, |gap| gap.shift(self.height))
    }

    /// Makes the rows that are in sight, as far as they do not exist yet.
    fn arrange(&mut self, state: &mut State, renderer: &Renderer) {
        let count = self.count;
        let sight = state.sight.clone();
        let sight = sight.map(|part| part.start.min(count)..part.end.min(count));
        let mut known = std::mem::take(&mut state.trees);
        let mut before = std::mem::take(&mut self.made).into_iter().peekable();
        let limits = Limits::new(Size::ZERO, Size::new(state.width, self.height));
        for index in sight.into_iter().flatten() {
            while before.next_if(|made| made.index < index).is_some() {}
            if let Some(made) = before.next_if(|made| made.index == index)
                && let Some(tree) = known.remove(&made.key)
            {
                state.trees.insert(made.key, tree);
                self.made.push(made);
                continue;
            }
            let (key, mut element) = (self.make)(index);
            let mut tree = known.remove(&key).map_or_else(
                || Tree::new(&element),
                |mut tree| {
                    tree.diff(&element);
                    tree
                },
            );
            let node = element.as_widget_mut().layout(&mut tree, renderer, &limits);
            state.trees.insert(key, tree);
            self.made.push(Made {
                index,
                key,
                element,
                node,
            });
        }
        let made = self.made.iter().map(|made| (made.index, made.key));
        state.known = made.collect();
    }
}

/// A place where rows have come or gone.
#[derive(Debug)]
struct Gap {
    /// Which one is the first of them.
    at: usize,
    count: usize,
    /// Whether they have come. Otherwise, they are gone.
    is_new: bool,
    /// How much of the way there is left, from 1 to 0.
    left: Spring,
}

impl Gap {
    /// The first one after it.
    const fn end(&self) -> usize {
        if self.is_new {
            self.at + self.count
        } else {
            self.at
        }
    }

    /// How high it is at the moment.
    fn height(&self, row: f32) -> f32 {
        let all = (self.count as f32 * row).min(MOST);
        let left = self.left.value().clamp(0.0, 1.0);
        all * if self.is_new { 1.0 - left } else { left }
    }

    /// How far those after it are from where they belong.
    fn shift(&self, row: f32) -> f32 {
        if self.is_new {
            self.height(row) - self.count as f32 * row
        } else {
            self.height(row)
        }
    }
}

/// Where a row is in the window.
fn place(origin: Rectangle, height: f32, index: usize, gap: Option<&Gap>) -> Vector {
    let shift = gap.filter(|gap| index >= gap.end());
    let shift = shift.map_or(0.0, |gap| gap.shift(height).round());
    Vector::new(origin.x, origin.y + index as f32 * height + shift)
}

/// The part of the window that a gap takes.
fn part(origin: Rectangle, height: f32, gap: &Gap) -> Rectangle {
    Rectangle {
        y: origin.y + gap.at as f32 * height,
        height: gap.height(height),
        ..origin
    }
}

#[derive(Default)]
struct State {
    /// The rows that were made at last.
    sight: [Range<usize>; 2],
    /// Which ones those are.
    known: Vec<(usize, Key)>,
    count: usize,
    width: f32,
    trees: HashMap<Key, Tree>,
    gap: Option<Gap>,
    pace: Pace,
    /// What everything looked like the last time, and before rows have gone.
    seen: RefCell<Option<(Point, Afterimage)>>,
    gone: Option<(Point, Afterimage)>,
}

impl<Message> Widget<Message, Theme, Renderer> for Rows<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let state = tree.state.downcast_mut::<State>();
        state.width = limits.max().width;
        self.compare(state);
        // Whatever was made for another width is of no use.
        self.made.clear();
        self.arrange(state, renderer);
        Node::new(Size::new(state.width, self.whole(state.gap.as_ref())))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        operation.traverse(&mut |operation| {
            for made in &mut self.made {
                let Some(tree) = state.trees.get_mut(&made.key) else {
                    continue;
                };
                let place = place(bounds, self.height, made.index, state.gap.as_ref());
                let layout = Layout::with_offset(place, &made.node);
                steer::row(operation, layout.bounds(), made.key, |operation| {
                    let element = made.element.as_widget_mut();
                    element.operate(tree, layout, renderer, operation);
                });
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
        let bounds = layout.bounds();
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if let Some(gap) = &mut state.gap {
                let seconds = state.pace.tick(*now);
                // The same picture is prepared once more after that, and has nothing new then.
                if seconds > 0.0 {
                    gap.left.step(seconds);
                    if !gap.left.is_moving() {
                        (state.gap, state.gone) = (None, None);
                    }
                    shell.invalidate_layout();
                }
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
        let sight = self.in_sight(state.gap.as_ref(), bounds, viewport);
        if sight != state.sight {
            state.sight = sight;
            self.arrange(state, renderer);
            shell.request_redraw();
        }
        for made in &mut self.made {
            if let Some(tree) = state.trees.get_mut(&made.key) {
                let gap = state.gap.as_ref();
                // Nobody can press what is still covered.
                let covered = gap.is_some_and(|gap| {
                    let is_in = gap.is_new && (gap.at..gap.end()).contains(&made.index);
                    is_in && !cursor.is_over(part(bounds, self.height, gap))
                });
                let cursor = if covered { cursor.levitate() } else { cursor };
                let place = place(bounds, self.height, made.index, gap);
                made.element.as_widget_mut().update(
                    tree,
                    event,
                    Layout::with_offset(place, &made.node),
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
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
        let rows = self.made.iter().filter_map(|made| {
            let place = place(bounds, self.height, made.index, state.gap.as_ref());
            let layout = Layout::with_offset(place, &made.node);
            let tree = state.trees.get(&made.key)?;
            let element = made.element.as_widget();
            cursor
                .is_over(layout.bounds())
                .then(|| element.mouse_interaction(tree, layout, cursor, viewport, renderer))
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
        let bounds = layout.bounds();
        let gap = state.gap.as_ref();
        let clip = gap.and_then(|gap| part(bounds, self.height, gap).intersection(viewport));
        let image = renderer.remember(|renderer| {
            for made in &self.made {
                let place = place(bounds, self.height, made.index, gap);
                let layout = Layout::with_offset(place, &made.node);
                let Some(tree) = state.trees.get(&made.key) else {
                    continue;
                };
                let element = made.element.as_widget();
                let is_in = gap.is_some_and(|gap| (gap.at..gap.end()).contains(&made.index));
                if !layout.bounds().intersects(viewport) {
                } else if !is_in {
                    element.draw(tree, renderer, theme, style, layout, cursor, viewport);
                } else if let Some(clip) = clip {
                    // They are uncovered from above, as far as the others have made room.
                    renderer.with_layer(clip, |renderer| {
                        element.draw(tree, renderer, theme, style, layout, cursor, &clip);
                    });
                }
            }
        });
        state.seen.replace(Some((bounds.position(), image)));
        // What is gone is covered by those that close the gap.
        if let Some((place, image)) = &state.gone
            && gap.is_some_and(|gap| !gap.is_new)
            && let Some(clip) = clip
        {
            let shift = bounds.position() - *place;
            renderer.with_layer(clip, |renderer| {
                renderer.with_translation(shift, |renderer| {
                    renderer.recall(image, &(clip - shift));
                });
            });
        }
    }
}

impl<'a, Message: 'a> From<Rows<'a, Message>> for Element<'a, Message> {
    fn from(rows: Rows<'a, Message>) -> Self {
        Self::new(rows)
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::Space;

    use super::*;

    fn rows(count: usize) -> Rows<'static, ()> {
        Rows::new(count, 30.0, |index| (index as Key, Space::new().into()))
    }

    #[test]
    fn only_what_is_in_sight_exists() {
        let window = Rectangle {
            x: 0.0,
            y: 100.0,
            width: 300.0,
            height: 200.0,
        };
        let sight = |count, scrolled: f32| {
            let rows = rows(count);
            let bounds = Rectangle {
                y: window.y - scrolled,
                height: count as f32 * 30.0,
                ..window
            };
            let [all, after] = rows.in_sight(None, bounds, &window);
            assert!(after.is_empty());
            all
        };
        assert_eq!(sight(3, 0.0), 0..3);
        assert_eq!(sight(1000, 0.0), 0..11);
        assert_eq!(sight(1000, 3000.0), 96..111);
        assert_eq!(sight(1000, 29_800.0), 989..1000);
        assert_eq!(sight(0, 0.0), 0..0);
        // Somewhere else in a list that is scrolled itself.
        assert_eq!(sight(10, 900.0), 0..0);
    }

    #[test]
    fn the_others_make_room_and_close_the_gap() {
        let origin = Rectangle::with_size(Size::new(300.0, 0.0));
        let tops = |gap: &Gap, count: usize| -> Vec<f32> {
            let tops = (0..count).map(|index| place(origin, 30.0, index, Some(gap)).y);
            tops.collect()
        };
        let gap = |is_new, left| Gap {
            at: 1,
            count: 2,
            is_new,
            left: Spring::at(left, UNROLL),
        };
        // Two rows have come after the first one of three. At first, everybody is where they were.
        assert_eq!(tops(&gap(true, 1.0), 5), [0.0, 30.0, 60.0, 30.0, 60.0]);
        assert_eq!(part(origin, 30.0, &gap(true, 1.0)).height, 0.0);
        assert_eq!(rows(5).whole(Some(&gap(true, 1.0))), 90.0);
        assert_eq!(tops(&gap(true, 0.5), 5), [0.0, 30.0, 60.0, 60.0, 90.0]);
        assert_eq!(tops(&gap(true, 0.0), 5), [0.0, 30.0, 60.0, 90.0, 120.0]);
        // Now they are gone again.
        assert_eq!(tops(&gap(false, 1.0), 3), [0.0, 90.0, 120.0]);
        assert_eq!(part(origin, 30.0, &gap(false, 1.0)).height, 60.0);
        assert_eq!(rows(3).whole(Some(&gap(false, 1.0))), 150.0);
        assert_eq!(tops(&gap(false, 0.0), 3), [0.0, 30.0, 60.0]);
    }

    #[test]
    fn a_large_folder_does_not_make_everything_at_once() {
        let mut state = State {
            count: 10,
            known: (0..10).map(|index| (index, index as Key)).collect(),
            ..State::default()
        };
        let keyed = |count| {
            // The fourth one is a folder with thousands of files.
            Rows::<()>::new(count, 30.0, move |index| {
                let key = match index {
                    0..=3 => index,
                    _ if index < count - 6 => 10_000 + index,
                    _ => index + 10 - count,
                };
                (key as Key, Space::new().into())
            })
        };
        let all = keyed(5010);
        all.compare(&mut state);
        let gap = state.gap.as_mut().unwrap();
        assert_eq!((gap.at, gap.count, gap.is_new), (4, 5000, true));
        gap.left = Spring::at(0.5, UNROLL);
        let window = Rectangle::with_size(Size::new(300.0, 400.0));
        let bounds = Rectangle::with_size(Size::new(300.0, all.whole(Some(gap))));
        let [before, after] = all.in_sight(Some(gap), bounds, &window);
        assert!(before.len() + after.len() < 40, "{before:?} {after:?}");
        assert_eq!((before.start, after.start), (0, 5004));
        // Something that has only been chosen changes nothing.
        state.gap = None;
        all.compare(&mut state);
        assert!(state.gap.is_none());
    }
}
