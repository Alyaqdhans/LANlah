//! What others show hangs from the line like a projection screen.
//!
//! The line comes back below the people who talk, and pictures are let down from
//! it. The first one is large. Its rod can be pulled to give it more or less
//! room, and pushed all the way up to roll it up. The others hang next to it,
//! where reading ends.

use std::collections::HashMap;
use std::sync::Arc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};
use lanlah_engine::{Size as Pixels, Viewer};

use super::film;
use super::motion::{Pace, Spring, UNROLL};
use super::steer::{self, Kind};
use super::switchboard::{Hang, Socket};
use super::wire::{Path, Pen, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// Thickness of a rod. It is a little heavier than the line it hangs from.
const ROD: f32 = 5.0;
/// How far a rod is longer than the picture, on each side.
const ENDS: f32 = 8.0;
/// Room below a picture for the rod, the handle and the caption.
const BELOW: f32 = 40.0;
/// Distance between pictures.
const GAP: f32 = 34.0;
/// Distance of the handle from where the picture ends.
const HANDLE: f32 = 46.0;
/// How far from the rod it can still be grabbed.
const REACH: f32 = 9.0;
/// Whatever is lower than this when the rod is let go of is rolled up.
const LOWEST: f32 = 90.0;
/// Distance of the tools from the corner of a picture.
const MARGIN: f32 = 10.0;

/// A picture that hangs from the line.
pub(crate) struct Hung<'a, Message> {
    /// Tells pictures apart.
    pub(crate) key: u64,
    pub(crate) viewer: Arc<Viewer>,
    /// Stands below the rod.
    pub(crate) caption: Element<'a, Message>,
    /// Appears while the pointer is on the picture.
    pub(crate) tools: Element<'a, Message>,
}

/// What somebody does with a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Touch {
    /// The rod of the large one is pulled, which makes it this high.
    Pull(f32),
    /// The rod was pushed all the way up.
    RollUp(u64),
    /// This one should be the large one.
    Enlarge(u64),
    /// This one should fill the screen.
    Fill(u64),
    /// Nobody did anything, but it is seen now, as the large one or as a small one next to it.
    Look { key: u64, is_large: bool },
}

/// All pictures that hang from the line.
pub(crate) struct Screens<'a, Message> {
    pictures: Vec<(u64, Arc<Viewer>)>,
    /// Caption and tools of every picture in turns.
    items: Vec<Element<'a, Message>>,
    /// How high the large one should be.
    wish: Option<f32>,
    /// What has to be left for everything below.
    rest: f32,
    /// Pixels of the screen for every unit of the interface.
    density: f32,
    /// Whether something else is in front of all of them.
    is_covered: bool,
    socket: Socket,
    on_touch: Box<dyn Fn(Touch) -> Message + 'a>,
    rtl: bool,
    line: Color,
    blank: Color,
}

impl<'a, Message> Screens<'a, Message> {
    /// Hangs pictures below each other's names. `rest` is left for whatever is
    /// below.
    pub(crate) fn new(
        ui: &Ui,
        hung: Vec<Hung<'a, Message>>,
        rest: f32,
        socket: Socket,
        on_touch: impl Fn(Touch) -> Message + 'a,
    ) -> Self {
        let mut pictures = Vec::with_capacity(hung.len());
        let mut items = Vec::with_capacity(2 * hung.len());
        for one in hung {
            pictures.push((one.key, one.viewer));
            items.extend([one.caption, one.tools]);
        }
        Self {
            pictures,
            items,
            wish: None,
            rest,
            density: 1.0,
            is_covered: false,
            socket,
            on_touch: Box::new(on_touch),
            rtl: ui.rtl(),
            line: ui.colors.line,
            blank: ui.colors.raised,
        }
    }

    /// How high the large one should be, if somebody has pulled its rod.
    pub(crate) fn wish(mut self, height: Option<f32>) -> Self {
        self.wish = height;
        self
    }

    /// How many pixels of the screen a unit of the interface has.
    pub(crate) fn density(mut self, density: f32) -> Self {
        self.density = density;
        self
    }

    /// Whether something is in front of them, so that nobody can see them.
    pub(crate) fn covered(mut self, is_covered: bool) -> Self {
        self.is_covered = is_covered;
        self
    }

    fn shapes(&self) -> Vec<Pixels> {
        let viewers = self.pictures.iter().map(|(_, viewer)| viewer);
        viewers.map(|viewer| film::shape(viewer)).collect()
    }
}

/// Where pictures hang in a room, counted from the side where reading starts.
/// The first one is large, and the others share its height next to it.
fn hang(room: Size, wish: Option<f32>, shapes: &[Pixels]) -> Vec<Rectangle> {
    let shapes = shapes.iter();
    let shapes = shapes.map(|shape| shape.width as f32 / shape.height as f32);
    let shapes: Vec<f32> = shapes.collect();
    let Some((first, others)) = shapes.split_first() else {
        return Vec::new();
    };
    let narrow = (room.width * 0.25).clamp(100.0, 240.0);
    let width = if others.is_empty() {
        room.width
    } else {
        room.width - narrow - GAP
    };
    let most = (width / first).min(room.height).max(40.0);
    let height = wish.unwrap_or(most).clamp(LOWEST.min(most), most);
    let mut places = vec![Rectangle::new(
        Point::ORIGIN,
        Size::new(height * first, height),
    )];
    let count = others.len().max(1) as f32;
    let share = ((height + BELOW) / count - BELOW).max(30.0);
    let (x, mut y) = (height * first + GAP, 0.0);
    for shape in others {
        let height = (narrow / shape).min(share);
        places.push(Rectangle::new(
            Point::new(x, y),
            Size::new(height * shape, height),
        ));
        y += height + BELOW;
    }
    places
}

struct State {
    /// How far everything has been let down.
    down: Spring,
    pace: Pace,
    /// The shapes everything was laid out for.
    shapes: Vec<Pixels>,
    /// Where the pictures are when they are all the way down.
    places: Vec<Rectangle>,
    /// Pixels of the screen for every unit of the interface.
    density: f32,
    /// While the rod is held: where the pointer would be if the picture had no height at all.
    held: Option<f32>,
    /// The picture below the pointer.
    hovered: Option<usize>,
    /// Whether others know every picture as the large one.
    told: HashMap<u64, bool>,
    last_click: Option<mouse::Click>,
}

impl State {
    /// How high the area is right now.
    fn height(&self) -> f32 {
        let bottom = |place: &Rectangle| place.y + place.height + BELOW;
        self.places.iter().map(bottom).fold(0.0, f32::max)
    }

    /// Where a picture is in the window, and how far it is still up.
    fn place(&self, index: usize, bounds: Rectangle) -> Option<Rectangle> {
        let up = (1.0 - self.down.value()) * self.height();
        let place = *self.places.get(index)? + Vector::new(bounds.x, bounds.y - up);
        Some(if self.down.is_moving() {
            place
        } else {
            film::snap(place, self.density)
        })
    }

    /// Whether the rod of the large picture can be grabbed at a point.
    fn is_rod(&self, bounds: Rectangle, at: Point) -> bool {
        self.place(0, bounds).is_some_and(|place| {
            let rod = Rectangle {
                x: place.x - ENDS,
                y: place.y + place.height - 1.0,
                width: place.width + 2.0 * ENDS,
                height: ROD + 2.0 * REACH,
            };
            rod.contains(at)
        })
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Screens<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let mut down = Spring::at(0.0, UNROLL);
        down.aim(1.0);
        tree::State::new(State {
            down,
            pace: Pace::default(),
            shapes: Vec::new(),
            places: Vec::new(),
            density: self.density,
            held: None,
            hovered: None,
            told: HashMap::new(),
            last_click: None,
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.items);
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
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let width = limits.max().width;
        let room = Size::new(width, (limits.max().height - self.rest).max(LOWEST));
        state.shapes = self.shapes();
        state.density = self.density;
        state.places = hang(room, self.wish, &state.shapes);
        for (place, shape) in state.places.iter_mut().zip(&state.shapes) {
            *place = Rectangle::new(
                place.position(),
                film::fit(*shape, place.size(), self.density),
            );
        }
        if self.rtl {
            for place in &mut state.places {
                place.x = width - place.x - place.width;
            }
        }
        let up = (1.0 - state.down.value()) * state.height();
        let mut nodes = Vec::with_capacity(self.items.len());
        let (items, _) = self.items.as_chunks_mut::<2>();
        let (trees, _) = children.as_chunks_mut::<2>();
        for ((items, trees), place) in items.iter_mut().zip(trees).zip(&state.places) {
            let [caption, tools] = items;
            let [caption_tree, tools_tree] = trees;
            let loose = layout::Limits::new(Size::ZERO, Size::new(place.width, f32::INFINITY));
            // The handle needs its place next to the caption.
            let caption_room = Size::new((place.width - 60.0).max(40.0), BELOW);
            let caption_room = layout::Limits::new(Size::ZERO, caption_room);
            let node = caption
                .as_widget_mut()
                .layout(caption_tree, renderer, &caption_room);
            let x = if self.rtl {
                place.x + place.width - node.size().width
            } else {
                place.x
            };
            let y = place.y + place.height + ROD + 6.0 - up;
            nodes.push(node.move_to(Point::new(x, y)));
            let node = tools.as_widget_mut().layout(tools_tree, renderer, &loose);
            let size = node.size();
            let x = if self.rtl {
                place.x + MARGIN
            } else {
                place.x + place.width - size.width - MARGIN
            };
            let y = place.y + place.height - size.height - MARGIN - up;
            nodes.push(node.move_to(Point::new(x, y)));
        }
        let height = state.height() * state.down.value();
        layout::Node::with_children(Size::new(width, height), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let bounds = layout.bounds();
        operation.container(None, bounds);
        // Pressing the large one once does nothing.
        let places = &tree.state.downcast_ref::<State>().places;
        for place in places.iter().skip(1) {
            let area = *place + Vector::new(bounds.x, bounds.y);
            steer::stop(operation, area, Kind::Press);
        }
        operation.traverse(&mut |operation| {
            let trees = self.items.iter_mut().zip(&mut tree.children);
            for ((item, tree), layout) in trees.zip(layout.children()) {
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
        let bounds = layout.bounds();
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let over = cursor.position_over(bounds);
        let hovered = over.and_then(|at| {
            (0..self.pictures.len()).find(|index| {
                let place = state.place(*index, bounds);
                place.is_some_and(|place| place.contains(at))
            })
        });
        if state.held.is_none() && hovered != state.hovered {
            state.hovered = hovered;
            shell.request_redraw();
        }
        let trees = self.items.iter_mut().zip(children);
        for (index, ((item, tree), layout)) in trees.zip(layout.children()).enumerate() {
            // Tools that nobody can see cannot be pressed either.
            let is_visible = index % 2 == 0 || state.hovered == Some(index / 2);
            let cursor = if is_visible {
                cursor
            } else {
                mouse::Cursor::Unavailable
            };
            item.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        self.touch(state, event, bounds, cursor, shell);

        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        if state.down.is_moving() {
            let seconds = state.pace.tick(*now);
            // The same picture is prepared once more after that, and has nothing new then.
            if seconds > 0.0 {
                state.down.step(seconds);
                shell.invalidate_layout();
            }
            shell.request_redraw();
        } else {
            state.pace.rest();
        }
        if self.shapes() != state.shapes {
            shell.invalidate_layout();
        }
        if let Some(first) = state.places.first() {
            let until = if self.rtl {
                bounds.x + first.x + first.width + ENDS
            } else {
                bounds.x + first.x - ENDS
            };
            self.socket.hang(Hang {
                y: bounds.y - WIDTH / 2.0,
                until,
            });
        }
        self.tell(state, shell);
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
        if state.held.is_some() {
            return mouse::Interaction::ResizingVertically;
        }
        let trees = self.items.iter().zip(&tree.children);
        let inner = trees
            .zip(layout.children())
            .enumerate()
            .filter(|(index, _)| index % 2 == 0 || state.hovered == Some(index / 2))
            .map(|(_, ((item, tree), layout))| {
                item.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default();
        let bounds = layout.bounds();
        let is_rod = cursor
            .position_over(bounds)
            .is_some_and(|at| state.is_rod(bounds, at));
        if inner == mouse::Interaction::None && is_rod {
            mouse::Interaction::ResizingVertically
        } else if inner == mouse::Interaction::None && state.hovered.is_some_and(|index| index > 0)
        {
            mouse::Interaction::Pointer
        } else {
            inner
        }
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
        let bounds = layout.bounds();
        // Rods reach out to both sides.
        let area = bounds.expand(iced::Padding::ZERO.horizontal(2.0 * ENDS));
        let Some(clip) = area.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<State>();
        renderer.with_layer(clip, |renderer| {
            for (index, (key, viewer)) in self.pictures.iter().enumerate() {
                let Some(place) = state.place(index, bounds) else {
                    continue;
                };
                if !film::show(renderer, place, *key, viewer, self.is_covered) {
                    let quad = renderer::Quad {
                        bounds: place,
                        ..renderer::Quad::default()
                    };
                    renderer.fill_quad(quad, self.blank);
                }
            }
        });
        renderer.with_layer(clip, |renderer| {
            let mut pen = Pen::new();
            for index in 0..self.pictures.len() {
                if let Some(place) = state.place(index, bounds) {
                    self.draw_rod(&mut pen, place, index == 0);
                }
            }
            pen.finish(renderer, clip);
            let items = self.items.iter().zip(&tree.children);
            for (index, ((item, tree), layout)) in items.zip(layout.children()).enumerate() {
                if index % 2 == 0 || (state.hovered == Some(index / 2) && state.held.is_none()) {
                    item.as_widget()
                        .draw(tree, renderer, theme, style, layout, cursor, &clip);
                }
            }
        });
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

impl<Message> Screens<'_, Message> {
    /// Everything that can be done with a pointer.
    fn touch(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) {
        if shell.is_event_captured() {
            return;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                if state.is_rod(bounds, at) {
                    state.held = Some(at.y - state.places[0].height);
                    state.last_click = None;
                    shell.capture_event();
                    return;
                }
                let Some((key, _)) = state.hovered.and_then(|index| self.pictures.get(index))
                else {
                    return;
                };
                let click = mouse::Click::new(at, mouse::Button::Left, state.last_click);
                state.last_click = Some(click);
                if click.kind() == mouse::click::Kind::Double {
                    shell.publish((self.on_touch)(Touch::Fill(*key)));
                } else if state.hovered != Some(0) {
                    shell.publish((self.on_touch)(Touch::Enlarge(*key)));
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let (Some(start), Some(at)) = (state.held, cursor.land().position()) {
                    let height = (at.y - start).max(0.0);
                    shell.publish((self.on_touch)(Touch::Pull(height)));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let (Some(start), Some((key, _))) = (state.held.take(), self.pictures.first()) {
                    let height = cursor.land().position().map_or(0.0, |at| at.y - start);
                    if height < LOWEST * 0.6 {
                        shell.publish((self.on_touch)(Touch::RollUp(*key)));
                    }
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }

    /// Says which one is the large one. How large it is at the moment is up to the user, and
    /// nothing that anybody else has to know.
    fn tell(&self, state: &mut State, shell: &mut Shell<'_, Message>) {
        let keys = || self.pictures.iter().map(|(key, _)| *key);
        state.told.retain(|told, _| keys().any(|key| key == *told));
        for (index, key) in keys().enumerate() {
            let is_large = index == 0;
            if state.told.insert(key, is_large) != Some(is_large) {
                shell.publish((self.on_touch)(Touch::Look { key, is_large }));
            }
        }
    }

    fn draw_rod(&self, pen: &mut Pen, place: Rectangle, has_handle: bool) {
        let y = place.y + place.height + ROD / 2.0;
        let rod = [
            Point::new(place.x - ENDS, y),
            Point::new(place.x + place.width + ENDS, y),
        ];
        pen.line(&Path::through(&rod, 0.0), ROD, self.line);
        if has_handle {
            let x = if self.rtl {
                place.x + HANDLE
            } else {
                place.x + place.width - HANDLE
            };
            let strap = [Point::new(x, y), Point::new(x, y + 13.0)];
            pen.strip(&Path::through(&strap, 0.0), WIDTH, self.line);
            let grip = [Point::new(x - 8.0, y + 13.0), Point::new(x + 8.0, y + 13.0)];
            pen.line(&Path::through(&grip, 0.0), WIDTH, self.line);
        }
    }
}

impl<'a, Message: 'a> From<Screens<'a, Message>> for Element<'a, Message> {
    fn from(screens: Screens<'a, Message>) -> Self {
        Self::new(screens)
    }
}

#[cfg(test)]
mod tests {
    use super::film::USUAL;
    use super::*;

    const ROOM: Size = Size::new(720.0, 360.0);

    #[test]
    fn a_single_picture_takes_the_room_there_is() {
        let place = hang(ROOM, None, &[USUAL])[0];
        assert!((place.height - 360.0).abs() < 0.1, "{place:?}");
        assert!((place.width - 640.0).abs() < 0.1, "{place:?}");
        // Pulling cannot make it wider than the page.
        let high = Size::new(720.0, 900.0);
        let place = hang(high, Some(9999.0), &[USUAL])[0];
        assert!((place.width - 720.0).abs() < 0.1, "{place:?}");
        let place = hang(ROOM, Some(1.0), &[USUAL])[0];
        assert!((place.height - LOWEST).abs() < 0.1, "{place:?}");
    }

    #[test]
    fn others_hang_next_to_the_large_one() {
        let [upright, wide, square] = [(6, 10), (24, 10), (10, 10)].map(|(w, h)| Pixels::new(w, h));
        for shapes in [&[USUAL, USUAL][..], &[USUAL, upright, wide, square]] {
            let places = hang(ROOM, Some(300.0), shapes);
            assert_eq!(places.len(), shapes.len());
            let large = places[0];
            for (index, place) in places.iter().enumerate().skip(1) {
                assert!(place.x >= large.width + GAP - 0.1);
                assert!(place.x + place.width <= ROOM.width + 0.1, "{place:?}");
                assert!(place.height < large.height);
                let above = places[1..index].last();
                let is_free = above.is_none_or(|a| place.y >= a.y + a.height + BELOW - 0.1);
                assert!(is_free, "{places:?}");
            }
        }
        assert_eq!(hang(ROOM, None, &[]), []);
    }
}
