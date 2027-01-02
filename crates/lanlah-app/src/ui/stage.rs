//! People who talk to each other, next to each other on the line. Whoever joins steps onto it,
//! and whoever leaves steps down.

use std::collections::HashMap;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::bowstring::Tune;
use super::loudness::Loudness;
use super::ripple::Ripple;
use super::steps::{self, Floor, Steps};
use super::switchboard::{Footing, Socket, Track};
use super::telly::Stir;
use super::wire::WIDTH;
use super::{Element, Ui};
use crate::render::Renderer;

/// How much wider than a letter the part of the line is that swings below it.
const ROOM: f32 = 9.0;
/// The narrowest place for a person next to whatever stands at the end.
const NARROW: f32 = 58.0;
/// The narrowest one of all, for a crowd.
const NARROWEST: f32 = 30.0;
/// The widest one.
const WIDEST: f32 = 150.0;
/// Room between two rows.
const APART: f32 = 4.0;

/// Somebody on the line.
pub(crate) struct Speaker<'a, Message> {
    pub(crate) content: Element<'a, Message>,
    /// Tells people apart.
    pub(crate) key: u64,
    /// Width of the letter, which stands where reading starts.
    pub(crate) width: f32,
    /// How loud they are while they talk.
    pub(crate) loudness: Loudness,
    /// What the line plays below them while nobody has answered.
    pub(crate) tune: Option<Tune>,
    /// What a telly next to them does to the line.
    pub(crate) stir: Stir,
}

/// What the line has to know about somebody who stands on it.
struct Stand {
    key: u64,
    width: f32,
    loudness: Loudness,
    tune: Option<Tune>,
    stir: Stir,
}

impl Stand {
    /// The side of the letter where reading begins, if they are there.
    fn edge(place: Rectangle, rtl: bool) -> f32 {
        if rtl { place.x + place.width } else { place.x }
    }

    /// The middle of the letter.
    fn middle(&self, place: Rectangle, rtl: bool) -> f32 {
        let half = self.width / 2.0;
        Self::edge(place, rtl) + if rtl { -half } else { half }
    }
}

/// How much room everybody has, and whether there is any left next to them for something of
/// this width.
fn share(count: usize, end: f32, width: f32) -> (f32, bool) {
    let count = count.max(1) as f32;
    let is_beside = count * NARROW + end <= width;
    let room = if is_beside { width - end } else { width };
    ((room / count).clamp(NARROWEST, WIDEST), is_beside)
}

/// A row of people, and something at the end of it. If there is no room for that next to
/// them, it gets a row of its own.
pub(crate) struct Stage<'a, Message> {
    /// Everybody, and last what stands at the end.
    items: Vec<Element<'a, Message>>,
    stands: Vec<Stand>,
    /// Where the line passes.
    floor: Floor,
    rtl: bool,
    socket: Socket,
}

impl<'a, Message> Stage<'a, Message> {
    /// Tells `socket` where the line has to pass and swing.
    pub(crate) fn new(
        people: Vec<Speaker<'a, Message>>,
        end: Element<'a, Message>,
        ui: &Ui,
        stand: f32,
        socket: Socket,
    ) -> Self {
        let mut items = Vec::with_capacity(people.len() + 1);
        let mut stands = Vec::with_capacity(people.len());
        for speaker in people {
            stands.push(Stand {
                key: speaker.key,
                width: speaker.width,
                loudness: speaker.loudness,
                tune: speaker.tune,
                stir: speaker.stir,
            });
            items.push(speaker.content);
        }
        items.push(end);
        Self {
            items,
            stands,
            floor: Floor::new(ui, stand),
            rtl: ui.rtl(),
            socket,
        }
    }
}

/// Where something has to be so that it is `start` away from the side where
/// reading begins.
fn place(start: f32, own: f32, width: f32, rtl: bool) -> f32 {
    if rtl { width - start - own } else { start }
}

/// What somebody is built from, from the outside to the letter in the middle.
fn parts(tree: &Tree) -> Vec<tree::Tag> {
    let parts = std::iter::successors(Some(tree), |tree| tree.children.first());
    parts.map(|tree| tree.tag).collect()
}

/// Who is there, and how they have got there.
struct State {
    keys: Vec<u64>,
    steps: Steps,
}

impl<Message> Stage<'_, Message> {
    fn keys(&self) -> Vec<u64> {
        self.stands.iter().map(|stand| stand.key).collect()
    }

    /// Everybody, and where they are right now.
    fn places(&self, steps: &Steps, layout: Layout<'_>) -> Vec<(&Stand, Rectangle)> {
        let stands = self.stands.iter().zip(layout.children());
        stands
            .map(|(stand, layout)| {
                let shift = Vector::new(steps.shift(stand.key), 0.0);
                (stand, layout.bounds() + shift)
            })
            .collect()
    }

    /// Finds out what runs along the line, and lifts whoever it passes.
    fn ripple(&self, places: &[(&Stand, Rectangle)]) -> Vec<Ripple> {
        let rtl = self.rtl;
        let all = places.iter().flat_map(|(stand, place)| {
            let edge = Stand::edge(*place, rtl);
            stand.stir.ripples(edge, rtl)
        });
        let all: Vec<_> = all.collect();
        let rise = |x: f32| -> f32 {
            let way = |to: f32| if rtl { to - x } else { x - to };
            all.iter().map(|ripple| ripple.rise(way(ripple.to))).sum()
        };
        for (stand, place) in places {
            let telly = stand.stir.stands(Stand::edge(*place, rtl), rtl);
            stand
                .stir
                .lift(rise(stand.middle(*place, rtl)), rise(telly));
        }
        all
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Stage<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            keys: self.keys(),
            steps: Steps::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let keys = std::mem::replace(&mut state.keys, self.keys());
        let mut end = tree.children.pop();
        let mut known: HashMap<u64, Tree> = keys.into_iter().zip(tree.children.drain(..)).collect();
        for (position, item) in self.items.iter().enumerate() {
            let child = match state.keys.get(position) {
                Some(key) => known.remove(key),
                None => end.take(),
            };
            let child = child.map(|mut child| {
                // With other parts, they would be somebody else, and nothing about them could
                // change slowly. What stands at the end may be anything.
                debug_assert!(
                    position == state.keys.len() || parts(&child) == parts(&Tree::new(item)),
                    "somebody on the line is built in another way now"
                );
                child.diff(item);
                child
            });
            tree.children.push(child.unwrap_or_else(|| Tree::new(item)));
        }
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
        let width = limits.max().width;
        let Some((end, people)) = self.items.split_last_mut() else {
            return layout::Node::new(Size::new(width, 0.0));
        };
        let Some((end_tree, trees)) = tree.children.split_last_mut() else {
            return layout::Node::new(Size::new(width, 0.0));
        };
        let loose = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let end = end.as_widget_mut().layout(end_tree, renderer, &loose);
        let end_size = end.size();
        let (cell, is_beside) = share(people.len(), end_size.width, width);
        let mut height = self.floor.stand + WIDTH;
        let mut nodes = Vec::with_capacity(people.len() + 1);
        let mut places = Vec::with_capacity(people.len());
        for (position, (person, tree)) in people.iter_mut().zip(trees).enumerate() {
            let limits = layout::Limits::new(Size::ZERO, Size::new(cell, f32::INFINITY));
            let node = person.as_widget_mut().layout(tree, renderer, &limits);
            height = height.max(node.size().height);
            let x = place(position as f32 * cell, node.size().width, width, self.rtl);
            places.push(x);
            nodes.push(node.move_to(Point::new(x, 0.0)));
        }
        let state = tree.state.downcast_mut::<State>();
        let keys: Vec<_> = state.keys.iter().map(|key| (*key, false)).collect();
        state.steps.meet(&keys, places);
        // What stands at the end stands on the line as well, if it can.
        let x = place(width - end_size.width, end_size.width, width, self.rtl);
        let y = if is_beside {
            self.floor.stand + WIDTH / 2.0 - end_size.height
        } else {
            height + APART
        };
        if !is_beside {
            height = y + end_size.height;
        }
        nodes.push(end.move_to(Point::new(x, y)));
        layout::Node::with_children(Size::new(width, height), nodes)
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
            for ((item, tree), layout) in self
                .items
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                item.as_widget_mut()
                    .operate(tree, layout, renderer, operation);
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
        for ((item, tree), layout) in self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            item.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && state.steps.advance(*now)
        {
            shell.request_redraw();
        }
        let places = self.places(&state.steps, layout);
        let ripples = self.ripple(&places);
        let people = places.iter().map(|(stand, place)| {
            let (middle, half) = (stand.middle(*place, self.rtl), stand.width / 2.0);
            Footing {
                key: stand.key,
                from: middle - half - ROOM,
                to: middle + half + ROOM,
                loudness: stand.loudness.get(),
                tune: stand.tune,
            }
        });
        self.socket.lay(Track {
            y: layout.bounds().y + self.floor.stand + WIDTH / 2.0,
            people: people.collect(),
            ripples,
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.items
            .iter()
            .zip(&tree.children)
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
        let state = tree.state.downcast_ref::<State>();
        let (steps, origin) = (&state.steps, layout.position());
        steps.draw_gone(renderer, viewport, origin, self.floor, &self.socket);
        let items = self.items.iter().zip(&tree.children);
        for (position, ((item, tree), layout)) in items.zip(layout.children()).enumerate() {
            let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
                item.as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            };
            // Last comes what stands at the end.
            let Some(key) = state.keys.get(position) else {
                draw(renderer, viewport);
                continue;
            };
            let lift = Vector::new(steps.shift(*key).round(), 0.0);
            let whole = layout.bounds() + lift;
            let Some(step) = steps.step(*key) else {
                steps.remember(renderer, *key, origin, whole, |renderer| {
                    if lift == Vector::ZERO {
                        draw(renderer, viewport);
                    } else {
                        renderer.with_translation(lift, |renderer| {
                            draw(renderer, &(*viewport - lift));
                        });
                    }
                });
                continue;
            };
            for (clip, way) in steps::sides(whole, self.floor.stand, *viewport) {
                let shift = lift + Vector::new(0.0, (way * (1.0 - step)).round());
                if let Some(clip) = clip.intersection(viewport) {
                    renderer.with_layer(clip, |renderer| {
                        renderer.with_translation(shift, |renderer| {
                            draw(renderer, &(clip - shift));
                        });
                    });
                }
            }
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

impl<'a, Message: 'a> From<Stage<'a, Message>> for Element<'a, Message> {
    fn from(stage: Stage<'a, Message>) -> Self {
        Self::new(stage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_covers_anybody() {
        for width in [330.0, 460.0, 700.0] {
            for end in [0.0, 90.0, 190.0] {
                for count in 1..=11 {
                    let (cell, is_beside) = share(count, end, width);
                    let all = cell * count as f32 + if is_beside { end } else { 0.0 };
                    assert!(
                        all <= width + 0.01,
                        "{count} in {width} next to {end}: {all}"
                    );
                }
            }
        }
        // There is no need for a second row if everybody has room in the first one.
        assert_eq!(share(3, 90.0, 700.0), (150.0, true));
        assert!(!share(4, 190.0, 330.0).1);
    }

    #[test]
    fn people_stand_equally_far_apart_in_both_directions() {
        // Whoever has a long name takes more room, but does not push anybody away.
        for (position, own) in [103.0, 27.0, 34.0].into_iter().enumerate() {
            let start = position as f32 * WIDEST;
            let left = place(start, own, 720.0, false);
            let right = place(start, own, 720.0, true);
            assert!((left - (720.0 - (right + own))).abs() < f32::EPSILON);
        }
    }
}
