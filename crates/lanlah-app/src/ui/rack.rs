//! Everything that could be shown, as small projection screens.
//!
//! They hang from one line that winds from row to row. Each of them is let down as
//! soon as its picture is there, and a little further when somebody reaches for it.

use std::collections::HashMap;
use std::sync::Arc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};
use lanlah_engine::{Planes, Size as Pixels};

use super::line::Line;
use super::motion::{PRESS, Pace, Spring, UNROLL};
use super::steer::{self, Kind};
use super::theme::size;
use super::wire::{Path, Pen, WIDTH};
use super::{Element, Ui, film};
use crate::render::Renderer;

/// Height of a picture.
const HEIGHT: f32 = 112.0;
/// The narrowest and the widest picture.
const WIDTHS: (f32, f32) = (56.0, 232.0);
/// Distance between pictures.
const GAP: f32 = 26.0;
/// Distance from one row to the next.
const PITCH: f32 = HEIGHT + 62.0;
/// Room at the sides, in which the line turns.
const SIDE: f32 = 28.0;
/// Distance of the turning line from the edge.
const TURN: f32 = 11.0;
/// Radius of its corners.
const BEND: f32 = 14.0;
/// Room above the line.
const TOP: f32 = 4.0;
/// Thickness of a rod, and how far it is longer than the picture on each side.
const ROD: f32 = 3.0;
const ENDS: f32 = 5.0;
/// How much further a picture is let down when somebody reaches for it.
const DROP: f32 = 7.0;
/// Distance of the name from where the picture ends.
const BELOW: f32 = 15.0;
/// Names are at least this wide, however narrow the picture is.
const NAME: f32 = 84.0;

/// Something that hangs from the line.
pub(crate) struct Piece<Message> {
    /// Tells pieces apart.
    pub(crate) key: u64,
    pub(crate) name: String,
    pub(crate) size: Pixels,
    pub(crate) picture: Option<Arc<Planes>>,
    /// Whether others can see it at the moment.
    pub(crate) is_shown: bool,
    /// What happens when it is chosen.
    pub(crate) message: Message,
}

/// All pieces and the line.
pub(crate) struct Rack<'a, Message> {
    pieces: Vec<Piece<Message>>,
    names: Vec<Element<'a, Message>>,
    rtl: bool,
    line: Color,
    rod: Color,
    cloth: Color,
}

impl<'a, Message: 'a> Rack<'a, Message> {
    pub(crate) fn new(ui: &Ui, pieces: Vec<Piece<Message>>) -> Self {
        let name = |piece: &Piece<Message>| {
            let color = if piece.is_shown {
                ui.colors.line
            } else {
                ui.colors.ink
            };
            Line::new(piece.name.clone())
                .size(size::SMALL)
                .color(color)
                .into()
        };
        Self {
            names: pieces.iter().map(name).collect(),
            pieces,
            rtl: ui.rtl(),
            line: ui.colors.line,
            rod: ui.colors.muted,
            cloth: ui.colors.hover,
        }
    }

    fn shapes(&self) -> impl Iterator<Item = f32> {
        self.pieces.iter().map(|piece| {
            let Pixels { width, height } = piece.size;
            width.max(1) as f32 / height.max(1) as f32
        })
    }
}

/// Where everything hangs, counted from the side where reading starts, and how
/// many rows there are.
fn arrange(width: f32, shapes: impl Iterator<Item = f32>) -> (Vec<Rectangle>, usize) {
    let mut places: Vec<Rectangle> = Vec::new();
    let (mut x, mut row) = (SIDE, 0);
    for shape in shapes {
        let own = (HEIGHT * shape).clamp(WIDTHS.0, WIDTHS.1);
        if x > SIDE && x + own > width - SIDE {
            row += 1;
            x = SIDE;
        }
        let y = TOP + row as f32 * PITCH;
        places.push(Rectangle::new(Point::new(x, y), Size::new(own, HEIGHT)));
        x += own.max(NAME) + GAP;
    }
    (places, row + 1)
}

/// The corners of the line. It comes in from the side where reading starts, turns
/// at the end of every row, and stops after the last picture.
fn winding(width: f32, places: &[Rectangle], rows: usize) -> Vec<Point> {
    let Some(last) = places.last() else {
        return Vec::new();
    };
    let mut corners = vec![Point::new(0.0, TOP)];
    for row in 0..rows {
        let y = TOP + row as f32 * PITCH;
        let runs_to_end = row % 2 == 0;
        let turn = if runs_to_end { width - TURN } else { TURN };
        let stop = match (row + 1 == rows, runs_to_end) {
            (true, true) => last.x + last.width + 2.0 * ENDS,
            (true, false) => SIDE - 2.0 * ENDS,
            (false, _) => turn,
        };
        corners.push(Point::new(stop, y));
        if row + 1 < rows {
            corners.push(Point::new(turn, y + PITCH));
        }
    }
    corners
}

/// How far a piece has been let down.
#[derive(Clone, Debug)]
struct Drop {
    out: Spring,
    reach: Spring,
}

impl Default for Drop {
    fn default() -> Self {
        Self {
            out: Spring::at(0.0, UNROLL),
            reach: Spring::at(0.0, PRESS),
        }
    }
}

#[derive(Default)]
struct State {
    places: Vec<Rectangle>,
    rows: usize,
    drops: HashMap<u64, Drop>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    pace: Pace,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Rack<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.names.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.names);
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
        let (mut places, rows) = arrange(width, self.shapes());
        if self.rtl {
            for place in &mut places {
                place.x = width - place.x - place.width;
            }
        }
        let trees = self.names.iter_mut().zip(&mut tree.children);
        let nodes = trees
            .zip(&places)
            .map(|((name, tree), place)| {
                let room = Size::new(place.width.max(NAME), 24.0);
                let limits = layout::Limits::new(Size::ZERO, room);
                let node = name.as_widget_mut().layout(tree, renderer, &limits);
                let x = if self.rtl {
                    place.x + place.width - node.size().width
                } else {
                    place.x
                };
                node.move_to(Point::new(x, place.y + HEIGHT + BELOW))
            })
            .collect();
        let state = tree.state.downcast_mut::<State>();
        state.places = places;
        state.rows = rows;
        let height = TOP + rows as f32 * PITCH - 10.0;
        layout::Node::with_children(Size::new(width, height), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let bounds = layout.bounds();
        operation.container(None, bounds);
        for place in &tree.state.downcast_ref::<State>().places {
            let area = *place + Vector::new(bounds.x, bounds.y);
            steer::stop(operation, area, Kind::Press);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let over = bounds
            .intersection(viewport)
            .and_then(|visible| cursor.position_over(visible));
        let hovered = over.and_then(|at| {
            let at = at - Vector::new(bounds.x, bounds.y);
            let area = |place: &Rectangle| Rectangle {
                height: HEIGHT + BELOW + 20.0,
                ..*place
            };
            state
                .places
                .iter()
                .position(|place| area(place).contains(at))
        });
        if hovered != state.hovered {
            state.hovered = hovered;
            shell.request_redraw();
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.pressed = hovered;
                if hovered.is_some() {
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let pressed = state.pressed.take().filter(|index| hovered == Some(*index));
                if let Some(piece) = pressed.and_then(|index| self.pieces.get(index)) {
                    shell.publish(piece.message.clone());
                    shell.capture_event();
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                let mut is_moving = false;
                state
                    .drops
                    .retain(|key, _| self.pieces.iter().any(|piece| piece.key == *key));
                let passed = state.pace.tick(*now);
                for (index, piece) in self.pieces.iter().enumerate() {
                    let drop = state.drops.entry(piece.key).or_default();
                    drop.out.aim(f32::from(u8::from(piece.picture.is_some())));
                    let is_reached = hovered == Some(index);
                    drop.reach.aim(f32::from(u8::from(is_reached)));
                    for spring in [&mut drop.out, &mut drop.reach] {
                        if spring.is_moving() {
                            spring.step(passed);
                            is_moving = true;
                        }
                    }
                }
                if is_moving {
                    shell.request_redraw();
                } else {
                    state.pace.rest();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<State>().hovered.is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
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
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<State>();
        let origin = Vector::new(bounds.x, bounds.y);
        let drop =
            |piece: &Piece<Message>| state.drops.get(&piece.key).cloned().unwrap_or_default();
        // How far a rod is below the line.
        let depth = |drop: &Drop| drop.out.value() * HEIGHT + drop.reach.value() * DROP;

        for row in 0..state.rows {
            // Whatever is still rolled up is behind the line.
            let y = TOP + row as f32 * PITCH;
            let area = Rectangle {
                y: bounds.y + y,
                height: PITCH,
                ..bounds
            };
            let Some(area) = area.intersection(&clip) else {
                continue;
            };
            renderer.with_layer(area, |renderer| {
                let hanging = self.pieces.iter().zip(&state.places);
                for (piece, place) in hanging.filter(|(_, place)| (place.y - y).abs() < 1.0) {
                    let drop = drop(piece);
                    let bottom = place.y + depth(&drop);
                    let cloth = Rectangle {
                        height: (bottom - place.y).max(0.0),
                        ..*place
                    };
                    let quad = renderer::Quad {
                        bounds: cloth + origin,
                        ..renderer::Quad::default()
                    };
                    renderer.fill_quad(quad, self.cloth);
                    if let Some(planes) = &piece.picture {
                        let picture = Rectangle {
                            y: bottom - HEIGHT,
                            ..*place
                        };
                        film::project(renderer, picture + origin, piece.key, Arc::clone(planes));
                    }
                }
            });
        }

        renderer.with_layer(clip, |renderer| {
            let mut pen = Pen::new();
            let mirrored = |point: Point| {
                let x = if self.rtl {
                    bounds.width - point.x
                } else {
                    point.x
                };
                Point::new(bounds.x + x, bounds.y + point.y)
            };
            // The line does not know about mirrors, so it gets what it would see.
            let seen: Vec<_> = state
                .places
                .iter()
                .map(|place| Rectangle {
                    x: if self.rtl {
                        bounds.width - place.x - place.width
                    } else {
                        place.x
                    },
                    ..*place
                })
                .collect();
            let corners: Vec<_> = winding(bounds.width, &seen, state.rows)
                .into_iter()
                .map(mirrored)
                .collect();
            if corners.len() > 1 {
                pen.line(&Path::through(&corners, BEND), WIDTH, self.line);
            }
            for (index, (piece, place)) in self.pieces.iter().zip(&state.places).enumerate() {
                let y = bounds.y + place.y + depth(&drop(piece)) + ROD / 2.0;
                let ends = [
                    Point::new(bounds.x + place.x - ENDS, y),
                    Point::new(bounds.x + place.x + place.width + ENDS, y),
                ];
                let is_marked = piece.is_shown || state.hovered == Some(index);
                let color = if is_marked { self.line } else { self.rod };
                pen.line(&Path::through(&ends, 0.0), ROD, color);
            }
            pen.finish(renderer, clip);
            let names = self.names.iter().zip(&tree.children);
            for ((name, tree), layout) in names.zip(layout.children()) {
                name.as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, &clip);
            }
        });
    }

    fn overlay<'b>(
        &'b mut self,
        _tree: &'b mut Tree,
        _layout: Layout<'b>,
        _renderer: &Renderer,
        _viewport: &Rectangle,
        _translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        None
    }
}

impl<'a, Message: Clone + 'a> From<Rack<'a, Message>> for Element<'a, Message> {
    fn from(rack: Rack<'a, Message>) -> Self {
        Self::new(rack)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPES: [f32; 5] = [1.78, 0.56, 1.78, 1.1, 1.4];

    #[test]
    fn nothing_sticks_out_and_nothing_overlaps() {
        for width in [360.0, 480.0, 660.0] {
            let (places, rows) = arrange(width, SHAPES.into_iter());
            assert_eq!(places.len(), SHAPES.len());
            assert!(rows > 1);
            for place in &places {
                assert!(place.x >= SIDE && place.x + place.width <= width - SIDE + 0.5);
            }
            for pair in places.windows(2) {
                let is_next = pair[1].x >= pair[0].x + pair[0].width + GAP - 0.5;
                assert!(is_next || pair[1].y > pair[0].y, "{pair:?}");
            }
        }
    }

    #[test]
    fn the_line_passes_every_picture() {
        for width in [360.0, 660.0] {
            let (places, rows) = arrange(width, SHAPES.into_iter());
            let corners = winding(width, &places, rows);
            for place in &places {
                let is_above = corners.windows(2).any(|ends| {
                    let (from, to) = (ends[0].x.min(ends[1].x), ends[0].x.max(ends[1].x));
                    let is_level = (ends[0].y - place.y).abs() < 0.1;
                    is_level
                        && (ends[1].y - place.y).abs() < 0.1
                        && from <= place.x
                        && to >= place.x
                });
                assert!(is_above, "{place:?} {corners:?}");
            }
            // It only ever runs straight across or straight down.
            assert!(corners.windows(2).all(|ends| {
                (ends[0].x - ends[1].x).abs() < 0.1 || (ends[0].y - ends[1].y).abs() < 0.1
            }));
        }
        assert_eq!(winding(500.0, &[], 1), []);
    }
}
