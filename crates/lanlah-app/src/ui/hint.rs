//! A few words about something, while the pointer rests on it.
//!
//! They stand in a bubble. The line runs along the side of it that is closer to the thing, and dips
//! down to point at it. It grows out of that place: first the line runs apart, then the bubble
//! rises from it. When the pointer leaves, all of that goes back faster than it came.

use std::cell::Cell;
use std::f32::consts::{FRAC_PI_2, PI};
use std::time::Duration;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::time::Instant;
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::motion::{Pace, Spring, gently};
use super::theme::Colors;
use super::wire::{Path, Pen, THIN};
use crate::render::Renderer;

/// How long the pointer has to rest there.
const DELAY: Duration = Duration::from_millis(350);
/// Whoever goes on to the next thing within this time does not have to wait again.
const LINGER: Duration = Duration::from_millis(300);
/// How long it takes to appear and to go, in seconds.
const APPEAR: f32 = 0.34;
const GO: f32 = 0.18;
/// Distance between the thing and what points at it.
const GAP: f32 = 2.0;
/// How far the line dips down, and half of how wide that is.
const DIP: f32 = 7.0;
const HALF: f32 = 9.0;
/// How round the corners are.
const ROUND: f32 = 8.0;
/// Distance from the edges of the window.
const MARGIN: f32 = 6.0;
/// Room around the words.
const ACROSS: f32 = 11.0;
const DOWN: f32 = 6.0;
/// Points on a round corner, and on the dip.
const CORNER_POINTS: usize = 6;
const DIP_POINTS: usize = 18;

thread_local! {
    /// When the last one went.
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Which side of something its explanation appears at. If there is no room, it takes the other one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    const fn is_upright(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    const fn other(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Something with an explanation.
pub(crate) struct Hint<'a, Message> {
    /// The thing, and the words.
    parts: [Element<'a, Message>; 2],
    /// Whether there is anything to say about it at the moment.
    is_on: bool,
    side: Side,
    paint: Paint,
}

/// The colours of a bubble.
#[derive(Clone, Copy)]
pub(crate) struct Paint {
    fill: Color,
    edge: Color,
    line: Color,
    pub(crate) ink: Color,
}

impl Paint {
    pub(crate) const fn of(colors: &Colors) -> Self {
        Self {
            fill: colors.raised,
            edge: colors.faint,
            line: colors.line,
            ink: colors.ink,
        }
    }
}

impl<'a, Message> Hint<'a, Message> {
    /// The words should inherit their colour.
    pub(crate) fn new(
        colors: &Colors,
        content: impl Into<Element<'a, Message>>,
        words: impl Into<Element<'a, Message>>,
        side: Side,
    ) -> Self {
        Self {
            parts: [content.into(), words.into()],
            is_on: true,
            side,
            paint: Paint::of(colors),
        }
    }

    /// Says something about it, or nothing at the moment.
    pub(crate) const fn when(mut self, is_on: bool) -> Self {
        self.is_on = is_on;
        self
    }
}

struct State {
    /// How much of it is there.
    share: Spring,
    pace: Pace,
    /// From when on it is shown, if the pointer stays.
    due: Option<Instant>,
    /// Whoever pressed the thing knows what it does.
    is_quiet: bool,
}

impl State {
    fn is_shown(&self) -> bool {
        self.share.is_moving() || self.share.value() > 0.0
    }

    /// Looks at where the pointer is.
    fn look(&mut self, is_over: bool, is_pressed: bool, now: Instant) {
        if is_over {
            self.is_quiet |= is_pressed;
            self.due.get_or_insert_with(|| {
                let last = LAST.get();
                let goes_on = last.is_some_and(|last| now.duration_since(last) < LINGER);
                if goes_on { now } else { now + DELAY }
            });
        } else {
            self.is_quiet = false;
            self.due = None;
        }
        let is_wanted = !self.is_quiet && self.due.is_some_and(|due| now >= due);
        if is_wanted != self.share.aims_at(1.0) {
            if !is_wanted {
                LAST.set(Some(now));
            }
            self.share.take(if is_wanted { APPEAR } else { GO });
            self.share.aim(if is_wanted { 1.0 } else { 0.0 });
            self.pace.rest();
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Hint<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            share: Spring::at(0.0, APPEAR),
            pace: Pace::resting(),
            due: None,
            is_quiet: false,
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.parts[0].as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.parts[0].as_widget_mut();
        content.layout(&mut tree.children[0], renderer, limits)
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
            let content = self.parts[0].as_widget_mut();
            content.operate(&mut tree.children[0], layout, renderer, operation);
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
        let picture = match event {
            Event::Window(window::Event::RedrawRequested(now)) => Some(*now),
            _ => None,
        };
        if picture.is_some() || matches!(event, Event::Mouse(_)) {
            let state = tree.state.downcast_mut::<State>();
            let now = picture.unwrap_or_else(Instant::now);
            let was_shown = state.is_shown();
            let is_over = self.is_on && cursor.is_over(layout.bounds());
            let is_pressed = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)));
            state.look(is_over, is_pressed, now);
            if picture.is_some() && state.share.is_moving() {
                let seconds = state.pace.tick(now);
                state.share.step(seconds);
            }
            if state.share.is_moving() {
                shell.request_redraw();
            } else if let Some(due) = state.due.filter(|due| *due > now && !state.is_quiet) {
                shell.request_redraw_at(due);
            }
            if was_shown != state.is_shown() {
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
        self.parts[0].as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let content = self.parts[0].as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        let content = self.parts[0].as_widget();
        let tree = &tree.children[0];
        content.draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let state = tree.state.downcast_ref::<State>();
        let (is_shown, share) = (state.is_shown(), state.share.value());
        let [content, words] = &mut self.parts;
        let [below, above] = &mut tree.children[..] else {
            return None;
        };
        let content =
            content
                .as_widget_mut()
                .overlay(below, layout, renderer, viewport, translation);
        let bubble = is_shown.then(|| {
            overlay::Element::new(Box::new(Bubble {
                words,
                tree: above,
                target: layout.bounds() + translation,
                side: self.side,
                paint: self.paint,
                share,
            }))
        });
        let all: Vec<_> = content.into_iter().chain(bubble).collect();
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }
}

impl<'a, Message: 'a> From<Hint<'a, Message>> for Element<'a, Message> {
    fn from(hint: Hint<'a, Message>) -> Self {
        Self::new(hint)
    }
}

/// The bubble with the words.
struct Bubble<'a, 'b, Message> {
    words: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    target: Rectangle,
    side: Side,
    paint: Paint,
    share: f32,
}

/// Where a bubble is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub(crate) body: Rectangle,
    side: Side,
    /// Where it points at the thing, along its side.
    tip: f32,
}

impl Place {
    /// Above a point of a line, for whoever draws on their own what is in it. It stays within the
    /// width of `row`.
    pub(crate) fn above(at: Point, extent: Size, row: Rectangle) -> Self {
        let most = (row.x + row.width - extent.width).max(row.x);
        let x = (at.x - extent.width / 2.0).clamp(row.x, most).round();
        let y = at.y - GAP - DIP - extent.height;
        let body = Rectangle::new(Point::new(x, y), extent);
        Self {
            body,
            side: Side::Top,
            tip: Self::tip(at.x, x, extent.width),
        }
    }

    /// Where it can point at something, if it goes on from here for so long.
    fn tip(at: f32, from: f32, length: f32) -> f32 {
        let least = (ROUND + HALF).min(length / 2.0);
        at.clamp(from + least, from + length - least)
    }

    /// Draws as much of the bubble as is there. Returns where something in it can be seen, and how
    /// much there is to see of that.
    pub(crate) fn draw(
        &self,
        renderer: &mut Renderer,
        paint: &Paint,
        share: f32,
        viewport: Rectangle,
    ) -> Option<(Rectangle, f32)> {
        let [near, far] = self.outline(share);
        renderer.with_layer(viewport, |renderer| {
            let mut pen = Pen::new();
            // Everything lies around the middle, so that a fan covers all of it.
            let outline: Vec<Point> = near.iter().chain(far.iter().rev()).copied().collect();
            let middle = vec![self.point(self.tip, 0.0); outline.len()];
            pen.haze(&middle, &outline, paint.fill);
            pen.strip(&Path::through(&far, 0.0), 1.0, paint.edge);
            let line = paint.line.scale_alpha((share * 4.0).min(1.0));
            pen.line(&Path::through(&near, 0.0), THIN, line);
            pen.finish(renderer, viewport);
        });
        // What is in it follows last, and never stands outside of it.
        let seen = gently((share - 0.45) / 0.5);
        let clip = clip(&far, &near).and_then(|clip| clip.intersection(&viewport));
        clip.filter(|_| seen > 0.0).map(|clip| (clip, seen))
    }

    fn find(target: Rectangle, extent: Size, window: Size, side: Side) -> Self {
        let away = GAP + DIP;
        let room = |side| match side {
            Side::Top => target.y - away - extent.height,
            Side::Bottom => window.height - target.y - target.height - away - extent.height,
            Side::Left => target.x - away - extent.width,
            Side::Right => window.width - target.x - target.width - away - extent.width,
        };
        let other = side.other();
        let side = if room(side) < MARGIN && room(other) > room(side) {
            other
        } else {
            side
        };
        let within = |at: f32, length: f32, all: f32| {
            at.min(all - MARGIN - length).max(MARGIN.min(all)).round()
        };
        let middle = target.center();
        let (x, y) = match side {
            Side::Top => (
                middle.x - extent.width / 2.0,
                target.y - away - extent.height,
            ),
            Side::Bottom => (
                middle.x - extent.width / 2.0,
                target.y + target.height + away,
            ),
            Side::Left => (
                target.x - away - extent.width,
                middle.y - extent.height / 2.0,
            ),
            Side::Right => (
                target.x + target.width + away,
                middle.y - extent.height / 2.0,
            ),
        };
        let at = Point::new(
            within(x, extent.width, window.width),
            within(y, extent.height, window.height),
        );
        let body = Rectangle::new(at, extent);
        let (from, length, middle) = if side.is_upright() {
            (body.x, body.width, middle.x)
        } else {
            (body.y, body.height, middle.y)
        };
        let tip = Self::tip(middle, from, length);
        Self { body, side, tip }
    }

    /// A point so far along the side that is close to the thing, and so far away from the thing.
    fn point(&self, along: f32, out: f32) -> Point {
        let body = self.body;
        match self.side {
            Side::Top => Point::new(along, body.y + body.height - out),
            Side::Bottom => Point::new(along, body.y + out),
            Side::Left => Point::new(body.x + body.width - out, along),
            Side::Right => Point::new(body.x + out, along),
        }
    }

    /// The outline while only a part of it is there: the side with the dip, and the rest. Both
    /// begin and end at the same places.
    fn outline(&self, share: f32) -> [Vec<Point>; 2] {
        let body = self.body;
        let (from, length, height) = if self.side.is_upright() {
            (body.x, body.width, body.height)
        } else {
            (body.y, body.height, body.width)
        };
        // The line runs ahead, the bubble follows.
        let apart = gently(share / 0.7);
        let height = height * gently((share - 0.2) / 0.8);
        let first = self.tip + (from - self.tip) * apart;
        let last = self.tip + (from + length - self.tip) * apart;
        let round = ROUND.min(height / 2.0).min((last - first) / 2.0);
        let half = HALF.min((last - first) / 2.0 - round).max(0.0);
        let dip = DIP * gently(share / 0.5);

        let corner = |middle: f32, out: f32, start: f32, points: &mut Vec<Point>| {
            for step in 0..=CORNER_POINTS {
                let turn = start + step as f32 / CORNER_POINTS as f32 * FRAC_PI_2;
                let along = middle - round * turn.cos();
                points.push(self.point(along, out - round * turn.sin()));
            }
        };
        let mut near = Vec::with_capacity(2 * CORNER_POINTS + DIP_POINTS + 3);
        corner(first + round, round, 0.0, &mut near);
        for step in 0..=DIP_POINTS {
            let place = step as f32 / DIP_POINTS as f32 * 2.0 - 1.0;
            let depth = (0.5 + 0.5 * (place * PI).cos()).powf(1.3);
            near.push(self.point(self.tip + place * half, -dip * depth));
        }
        corner(last - round, round, FRAC_PI_2, &mut near);

        let mut far = Vec::with_capacity(2 * CORNER_POINTS + 4);
        far.push(self.point(first, round));
        corner(first + round, height - round, 0.0, &mut far);
        for point in &mut far[1..] {
            // The same corner, seen from the other side.
            *point = self.mirrored(*point, height - round);
        }
        let begins = far.len();
        corner(last - round, height - round, FRAC_PI_2, &mut far);
        for point in &mut far[begins..] {
            *point = self.mirrored(*point, height - round);
        }
        far.push(self.point(last, round));
        [near, far]
    }

    /// A point on the other side of a line that is so far away from the thing.
    fn mirrored(&self, point: Point, out: f32) -> Point {
        let axis = self.point(0.0, out);
        if self.side.is_upright() {
            Point::new(point.x, 2.0 * axis.y - point.y)
        } else {
            Point::new(2.0 * axis.x - point.x, point.y)
        }
    }
}

impl<Message> overlay::Overlay<Message, Theme, Renderer> for Bubble<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> Node {
        let around = Size::new(ACROSS * 2.0, DOWN * 2.0);
        let most = Limits::new(Size::ZERO, bounds)
            .shrink(around)
            .shrink(Size::new(MARGIN * 2.0, MARGIN * 2.0));
        let words = self.words.as_widget_mut();
        let words = words.layout(self.tree, renderer, &most);
        let size = words.size() + around;
        let size = Size::new(
            size.width.max((ROUND + HALF) * 2.0).ceil(),
            size.height.ceil(),
        );
        let body = Place::find(self.target, size, bounds, self.side).body;
        let middle = Vector::new(
            (body.width - words.size().width) / 2.0,
            (body.height - words.size().height) / 2.0,
        );
        let words = words.move_to(Point::ORIGIN + middle);
        let body = Node::with_children(size, vec![words]).move_to(body.position());
        Node::with_children(bounds, vec![body])
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let window = layout.bounds();
        let body = layout.child(0);
        let place = Place::find(self.target, body.bounds().size(), window.size(), self.side);
        let Some((clip, seen)) = place.draw(renderer, &self.paint, self.share, window) else {
            return;
        };
        let style = renderer::Style {
            text_color: self.paint.ink.scale_alpha(seen),
        };
        renderer.with_layer(clip, |renderer| {
            let words = self.words.as_widget();
            let layout = body.child(0);
            words.draw(self.tree, renderer, theme, &style, layout, cursor, &clip);
        });
    }
}

/// The room that some points take.
fn clip(one: &[Point], other: &[Point]) -> Option<Rectangle> {
    let mut points = one.iter().chain(other);
    let first = *points.next()?;
    let (least, most) = points.fold((first, first), |(least, most), point| {
        (
            Point::new(least.x.min(point.x), least.y.min(point.y)),
            Point::new(most.x.max(point.x), most.y.max(point.y)),
        )
    });
    let size = Size::new(most.x - least.x, most.y - least.y);
    (size.width >= 1.0 && size.height >= 1.0).then(|| Rectangle::new(least, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(400.0, 300.0);
    const WORDS: Size = Size::new(120.0, 30.0);

    fn button(x: f32, y: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(34.0, 34.0))
    }

    #[test]
    fn it_stands_next_to_the_thing_and_points_at_it() {
        let place = Place::find(button(200.0, 150.0), WORDS, WINDOW, Side::Top);
        assert_eq!(place.side, Side::Top);
        assert_eq!(place.body.y + place.body.height, 150.0 - GAP - DIP);
        assert_eq!(place.tip, 217.0);
        let [near, _] = place.outline(1.0);
        let lowest = near.iter().map(|point| point.y).fold(0.0, f32::max);
        assert!((lowest - (150.0 - GAP)).abs() < 0.01, "{lowest}");
    }

    #[test]
    fn it_points_at_every_place_of_a_line() {
        let row = Rectangle::new(Point::new(40.0, 0.0), Size::new(300.0, 200.0));
        for x in [40.0, 60.0, 190.0, 340.0] {
            let place = Place::above(Point::new(x, 180.0), WORDS, row);
            assert!(place.body.x >= 40.0 && place.body.x + place.body.width <= 340.0);
            assert!((place.tip - x).abs() <= ROUND + HALF);
            assert_eq!(place.body.y + place.body.height, 180.0 - GAP - DIP);
        }
    }

    #[test]
    fn it_takes_the_other_side_where_there_is_no_room() {
        let above = Place::find(button(200.0, 10.0), WORDS, WINDOW, Side::Top);
        assert_eq!(above.side, Side::Bottom);
        let below = Place::find(button(200.0, 260.0), WORDS, WINDOW, Side::Bottom);
        assert_eq!(below.side, Side::Top);
        let beside = Place::find(button(4.0, 100.0), WORDS, WINDOW, Side::Left);
        assert_eq!(beside.side, Side::Right);
    }

    #[test]
    fn it_stays_in_the_window_at_every_size() {
        for x in [0.0, 5.0, 180.0, 366.0] {
            for side in [Side::Top, Side::Bottom] {
                let target = button(x, 120.0);
                let place = Place::find(target, WORDS, WINDOW, side);
                assert!(place.body.x >= MARGIN);
                assert!(place.body.x + place.body.width <= WINDOW.width - MARGIN);
                for share in [0.01, 0.1, 0.3, 0.6, 1.0] {
                    let [near, far] = place.outline(share);
                    let (first, last) = (near.first(), near.last());
                    let same = |a: Option<&Point>, b: Option<&Point>| {
                        a.zip(b).is_some_and(|(a, b)| a.distance(*b) < 0.01)
                    };
                    assert!(same(first, far.first()) && same(last, far.last()));
                    for point in near.iter().chain(&far) {
                        assert!(point.x >= place.body.x - 0.01, "{share} {point:?}");
                        assert!(point.x <= place.body.x + place.body.width + 0.01);
                    }
                }
            }
        }
    }

    #[test]
    fn it_waits_at_first_but_not_for_the_next_one() {
        let new = || State {
            share: Spring::at(0.0, APPEAR),
            pace: Pace::resting(),
            due: None,
            is_quiet: false,
        };
        LAST.set(None);
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut one = new();
        one.look(true, false, start);
        assert!(!one.is_shown());
        one.look(true, false, after(360));
        assert!(one.is_shown());
        one.look(false, false, after(900));
        assert!(one.share.aims_at(0.0));
        let mut next = new();
        next.look(true, false, after(950));
        assert!(next.share.aims_at(1.0));
        // Whoever presses it does not need it anymore, until they come back.
        next.look(true, true, after(1000));
        next.look(true, false, after(3000));
        assert!(next.share.aims_at(0.0));
    }
}
