//! Using everything without a mouse.
//!
//! The keyboard has a pointer of its own. Tab takes it to the next thing that can be pressed,
//! the arrow keys to the next one in their direction, and Enter presses it. The one it is on
//! does not know the difference: it lights up, explains itself and opens its menu as it would
//! for a mouse. All it has to do is to [say](stop) that it is there.

use std::any::Any;
use std::cell::Cell;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::operation::{Focusable, Outcome};
use iced::advanced::widget::{Id, Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key, Modifiers};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::motion::{PRESS, Pace, Spring};
use super::wire::{Path, Pen, THIN};
use super::{Element, Ui};
use crate::render::Renderer;

/// Distance between the mark and what it is around.
const GAP: f32 = 4.0;
/// Radius of its bend.
const BEND: f32 = 7.0;
/// How far a mouse has to move to be taken seriously.
const NUDGE: f32 = 3.0;
/// Room that is left above and below something in a list.
const MARGIN: f32 = 14.0;

thread_local! {
    /// Whether an event comes from the keyboard's own pointer.
    static LEADS: Cell<bool> = const { Cell::new(false) };
}

/// Whether the pointer is that of the keyboard right now.
pub(crate) fn leads() -> bool {
    LEADS.get()
}

// --- What widgets say -------------------------------------------------------------

/// What can be done with something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// It can be pressed.
    Press,
    /// It has a menu, but nothing happens when it is pressed.
    Menu,
    /// Its value changes with the arrow keys that point to its ends.
    Slide,
    /// It can be written in.
    Write,
}

/// Something is here.
struct Stop(Kind);

/// This lies above everything that was there before.
struct Layer;

/// Whatever comes next can only be seen in here.
struct View {
    /// How far somebody would like it to be scrolled.
    wish: Option<f32>,
}

/// That was all of it.
struct ViewEnd;

/// Whatever comes next is in a row of a list that only has those in sight, until there is
/// nothing.
struct InRow(Option<u64>);

/// Something with a name is here.
struct Label {
    name: u64,
    /// Whether somebody was looking for it.
    is_found: bool,
}

/// Says what something is called, so that it can be [found](reveal). Returns whether somebody has
/// just looked for it.
pub(crate) fn name(operation: &mut dyn Operation, bounds: Rectangle, name: u64) -> bool {
    let is_found = false;
    let mut named = Label { name, is_found };
    operation.custom(None, bounds, &mut named);
    named.is_found
}

/// Brings something with a name into sight, wherever the list is that it is in.
pub(crate) fn reveal<Message: Send + 'static>(name: u64) -> iced::Task<Message> {
    iced::advanced::widget::operate(Search {
        name,
        survey: Survey::default(),
        scroll: None,
    })
}

struct Search {
    name: u64,
    survey: Survey,
    /// Which list has to be scrolled, and how far.
    scroll: Option<(usize, f32)>,
}

impl<T: 'static> Operation<T> for Search {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn custom(&mut self, id: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(named) = state.downcast_mut::<Label>()
            && named.name == self.name
            && self.scroll.is_none()
            && let Some((view, frame)) = self.survey.open.last().copied()
        {
            named.is_found = true;
            // A third from the top, where people look first.
            self.scroll = Some((view, bounds.y - frame.y - frame.height / 3.0));
        } else {
            Operation::<()>::custom(&mut self.survey, id, bounds, state);
        }
    }

    fn finish(&self) -> Outcome<T> {
        let Some(scroll) = self.scroll else {
            return Outcome::None;
        };
        let order = Order {
            scroll: Some(scroll),
            keeps_fields: true,
            ..Order::default()
        };
        Outcome::Chain(Box::new(order))
    }
}

/// Says that there is something the keyboard should reach.
pub(crate) fn stop(operation: &mut dyn Operation, bounds: Rectangle, kind: Kind) {
    operation.custom(None, bounds, &mut Stop(kind));
}

/// Says that nothing below can be reached while this is there.
pub(crate) fn layer(operation: &mut dyn Operation, bounds: Rectangle) {
    operation.custom(None, bounds, &mut Layer);
}

/// What was said with [`layer`] or [`view`].
#[cfg(feature = "remote")]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Sight {
    /// Nothing below can be reached.
    Covered,
    /// Whatever comes next can only be seen in here.
    Framed,
    /// That was all of it.
    Free,
}

#[cfg(feature = "remote")]
impl Sight {
    pub(crate) fn of(said: &dyn Any) -> Option<Self> {
        if said.is::<Layer>() {
            Some(Self::Covered)
        } else if said.is::<View>() {
            Some(Self::Framed)
        } else {
            said.is::<ViewEnd>().then_some(Self::Free)
        }
    }
}

/// Visits everything in something that can be scrolled. Returns how far somebody would like it
/// to be.
pub(crate) fn view(
    operation: &mut dyn Operation,
    bounds: Rectangle,
    visit: impl FnOnce(&mut dyn Operation),
) -> Option<f32> {
    let mut view = View { wish: None };
    operation.custom(None, bounds, &mut view);
    visit(operation);
    operation.custom(None, bounds, &mut ViewEnd);
    view.wish
}

/// Visits everything in a row of a list that only has those in sight. The next time, the same
/// row may be the first one or the last one.
pub(crate) fn row(
    operation: &mut dyn Operation,
    bounds: Rectangle,
    key: u64,
    visit: impl FnOnce(&mut dyn Operation),
) {
    operation.custom(None, bounds, &mut InRow(Some(key)));
    visit(operation);
    operation.custom(None, bounds, &mut InRow(None));
}

// --- What the keyboard sees -------------------------------------------------------

/// Something that can be reached.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Found {
    area: Rectangle,
    kind: Kind,
    /// The number of the list it is in, and where that is.
    view: Option<(usize, Rectangle)>,
    /// The number of the field, if it is one, and whether somebody writes there.
    field: Option<(usize, bool)>,
    /// The row it is in, if the list only has those in sight, and its number there.
    row: Option<(u64, usize)>,
}

impl Found {
    const fn new(area: Rectangle, kind: Kind) -> Self {
        Self {
            area,
            kind,
            view: None,
            field: None,
            row: None,
        }
    }
}

/// Looks for everything there is.
#[derive(Debug, Default)]
struct Survey {
    found: Vec<Found>,
    layers: usize,
    fields: usize,
    views: usize,
    /// The lists that everything is in at the moment.
    open: Vec<(usize, Rectangle)>,
    /// The row that everything is in, and the number of what comes next there.
    row: Option<(u64, usize)>,
}

impl Survey {
    fn add(&mut self, area: Rectangle, kind: Kind, field: Option<(usize, bool)>) {
        if area.width >= 1.0 && area.height >= 1.0 {
            self.found.push(Found {
                view: self.open.last().copied(),
                field,
                row: self.row,
                ..Found::new(area, kind)
            });
            if let Some((_, number)) = &mut self.row {
                *number += 1;
            }
        }
    }

    /// Where somebody writes.
    fn field(&self) -> Option<usize> {
        let is_focused = |found: &Found| found.field.is_some_and(|(_, is_focused)| is_focused);
        self.found.iter().position(is_focused)
    }
}

impl<T: 'static> Operation<T> for Survey {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn focusable(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        let number = self.fields;
        self.fields += 1;
        self.add(bounds, Kind::Write, Some((number, state.is_focused())));
    }

    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(Stop(kind)) = state.downcast_ref() {
            self.add(bounds, *kind, None);
        } else if state.is::<Layer>() {
            self.found.clear();
            self.open.clear();
            self.layers += 1;
        } else if state.is::<View>() {
            self.open.push((self.views, bounds));
            self.views += 1;
        } else if state.is::<ViewEnd>() {
            self.open.pop();
        } else if let Some(InRow(key)) = state.downcast_ref() {
            self.row = key.map(|key| (key, 0));
        }
    }
}

/// Changes something in the same widgets that a [`Survey`] has seen.
#[derive(Debug, Default)]
struct Order {
    /// Which field somebody writes in from now on, or none.
    field: Option<usize>,
    /// Which list is scrolled, and how far.
    scroll: Option<(usize, f32)>,
    /// Whether whoever writes somewhere goes on with that.
    keeps_fields: bool,
    fields: usize,
    views: usize,
}

impl<T: 'static> Operation<T> for Order {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.keeps_fields {
            return;
        }
        if self.field == Some(self.fields) {
            state.focus();
        } else if state.is_focused() {
            state.unfocus();
        }
        self.fields += 1;
    }

    fn custom(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Any) {
        if let Some(view) = state.downcast_mut::<View>() {
            let scroll = self.scroll.filter(|(number, _)| *number == self.views);
            view.wish = scroll.map(|(_, step)| step);
            self.views += 1;
        }
    }
}

// --- Where it goes ----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    const fn of(key: Named) -> Option<Self> {
        match key {
            Named::ArrowUp => Some(Self::Up),
            Named::ArrowDown => Some(Self::Down),
            Named::ArrowLeft => Some(Self::Left),
            Named::ArrowRight => Some(Self::Right),
            _ => None,
        }
    }

    const fn is_vertical(self) -> bool {
        matches!(self, Self::Up | Self::Down)
    }

    /// Turns an area so that this direction leads down.
    const fn turned(self, area: Rectangle) -> Rectangle {
        let Rectangle {
            x,
            y,
            width,
            height,
        } = area;
        let (x, y, width, height) = match self {
            Self::Down => (x, y, width, height),
            Self::Up => (x, -y - height, width, height),
            Self::Right => (y, x, height, width),
            Self::Left => (y, -x - width, height, width),
        };
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }
}

/// Whether one area is inside of another one, and not the same.
fn is_within(inner: Rectangle, outer: Rectangle) -> bool {
    inner != outer
        && inner.x >= outer.x - 1.0
        && inner.y >= outer.y - 1.0
        && inner.x + inner.width <= outer.x + outer.width + 1.0
        && inner.y + inner.height <= outer.y + outer.height + 1.0
        && inner.width * inner.height < outer.width * outer.height
}

/// The closest one that lies in a direction, among some of them.
fn beyond(
    found: &[Found],
    from: Rectangle,
    direction: Direction,
    counts: impl Fn(Rectangle) -> bool,
) -> Option<usize> {
    let start = direction.turned(from);
    let ranked = found.iter().enumerate().filter_map(|(index, found)| {
        let area = direction.turned(found.area);
        // Things may overlap a little.
        let along = area.y - (start.y + start.height);
        let is_beyond = along > -start.height.min(area.height) * 0.4
            && area.center_y() > start.center_y() + 1.0
            && !is_within(found.area, from);
        if !is_beyond || !counts(found.area) {
            return None;
        }
        // How far it is to the side.
        let aside = (area.x - (start.x + start.width)).max(start.x - (area.x + area.width));
        let across = (area.center_x() - start.center_x()).abs();
        let cost = along.max(0.0) + 4.0 * aside.max(0.0) + 0.15 * across;
        Some((index, cost))
    });
    let best = ranked.min_by(|(_, a), (_, b)| a.total_cmp(b));
    best.map(|(index, _)| index)
}

/// The next one in a direction. Things can have others in them: to the side where reading goes
/// on leads into them, and back leads out again.
fn towards(found: &[Found], from: Rectangle, direction: Direction, rtl: bool) -> Option<usize> {
    let into = if rtl {
        Direction::Left
    } else {
        Direction::Right
    };
    let room = |found: &Found| found.area.width * found.area.height;
    let around = found.iter().enumerate();
    let around = around.filter(|(_, found)| is_within(from, found.area));
    let around = around.min_by(|(_, a), (_, b)| room(a).total_cmp(&room(b)));
    if direction == into
        && let Some(inside) = found.iter().position(|found| is_within(found.area, from))
    {
        return Some(inside);
    }
    if let Some((index, outer)) = around.filter(|_| !direction.is_vertical()) {
        let beside = beyond(found, from, direction, |area| is_within(area, outer.area));
        if beside.is_some() || direction != into {
            return beside.or(Some(index));
        }
    }
    beyond(found, from, direction, |_| true)
}

/// A place on something where nothing else is in the way.
fn point_on(found: &[Found], stop: &Found, visible: Rectangle, rtl: bool) -> Point {
    let edge = 6.0 / visible.width.max(12.0);
    let (near, far) = if rtl {
        (1.0 - edge, edge)
    } else {
        (edge, 1.0 - edge)
    };
    let mut places = vec![
        (0.5, 0.5),
        (0.3, 0.5),
        (0.7, 0.5),
        (near, 0.5),
        (far, 0.5),
        (0.5, 0.1),
        (0.5, 0.9),
        (near, 0.1),
        (near, 0.9),
    ];
    if stop.kind == Kind::Menu {
        // Texts and pictures have ideas of their own about being pressed.
        places.rotate_left(3);
    }
    let points = places.into_iter().map(|(x, y)| {
        let (x, y) = (visible.width * x, visible.height * y);
        Point::new(visible.x + x, visible.y + y)
    });
    let is_free = |point: &Point| {
        !found
            .iter()
            .any(|other| is_within(other.area, stop.area) && other.area.contains(*point))
    };
    let mut points = points;
    points.find(is_free).unwrap_or_else(|| visible.center())
}

/// How far a list has to be scrolled so that something can be seen.
fn missing(area: Rectangle, view: Rectangle) -> f32 {
    let margin = MARGIN.min((view.height - area.height).max(0.0) / 2.0);
    let above = area.y - margin - view.y;
    let below = area.y + area.height + margin - (view.y + view.height);
    if above < 0.0 {
        above
    } else if below > 0.0 {
        // The beginning matters more than the end.
        below.min(above)
    } else {
        0.0
    }
}

// --- The widget ---------------------------------------------------------------------

/// Everything in a window. It can be used with the keyboard.
pub(crate) struct Steer<'a, Message> {
    content: Element<'a, Message>,
    rtl: bool,
    line: Color,
    rests: bool,
}

impl<'a, Message> Steer<'a, Message> {
    pub(crate) fn new(ui: &Ui, content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
            rtl: ui.rtl(),
            line: ui.colors.line,
            rests: false,
        }
    }

    /// Leaves all keys to somebody else for a while.
    pub(crate) const fn rests(mut self, rests: bool) -> Self {
        self.rests = rests;
        self
    }
}

/// What the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct At {
    stop: Found,
    /// Its place among all others.
    index: usize,
    count: usize,
    point: Point,
}

struct State {
    at: Option<At>,
    /// What it was on before something was laid above that.
    before: Vec<Rectangle>,
    layers: usize,
    /// Whether it goes back there because somebody has changed their mind.
    returns: bool,
    mouse: Option<Point>,
    /// How far the mark still is from where it belongs: its corner and its size.
    delay: [Spring; 4],
    pace: Pace,
}

impl Default for State {
    fn default() -> Self {
        Self {
            at: None,
            before: Vec::new(),
            layers: 0,
            returns: false,
            mouse: None,
            delay: [Spring::at(0.0, PRESS); 4],
            pace: Pace::default(),
        }
    }
}

const fn parts(area: Rectangle) -> [f32; 4] {
    [area.x, area.y, area.width, area.height]
}

impl State {
    fn cursor(&self, real: mouse::Cursor) -> mouse::Cursor {
        self.at
            .map_or(real, |at| mouse::Cursor::Available(at.point))
    }

    /// Where the mark is at the moment.
    fn mark(&self) -> Option<Rectangle> {
        let area = parts(self.at?.stop.area);
        let [x, y, width, height] =
            std::array::from_fn(|index| area[index] + self.delay[index].value());
        Some(Rectangle {
            x,
            y,
            width: width.max(1.0),
            height: height.max(1.0),
        })
    }

    /// Goes to something. The mark follows from wherever it was.
    fn go(&mut self, survey: &Survey, index: usize, bounds: Rectangle, rtl: bool) {
        let stop = survey.found[index];
        let mark = self.mark();
        let view = stop.view.map_or(bounds, |(_, view)| view);
        let visible = stop.area.intersection(&view).unwrap_or(stop.area);
        self.at = Some(At {
            stop,
            index,
            count: survey.found.len(),
            point: point_on(&survey.found, &stop, visible, rtl),
        });
        if let Some(mark) = mark {
            let (from, to) = (parts(mark), parts(stop.area));
            for (index, delay) in self.delay.iter_mut().enumerate() {
                delay.jump(from[index] - to[index]);
                delay.aim(0.0);
            }
        } else {
            self.delay.iter_mut().for_each(|delay| delay.jump(0.0));
        }
    }

    /// Leaves everything to the mouse again.
    fn stop(&mut self) {
        self.at = None;
        self.before.clear();
        self.returns = false;
    }
}

/// The one that is closest to where something was.
fn closest(found: &[Found], to: Rectangle) -> Option<usize> {
    let distance = |found: &Found| {
        let [a, b] = [parts(found.area), parts(to)];
        a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>()
    };
    let ranked = found
        .iter()
        .enumerate()
        .map(|(i, found)| (i, distance(found)));
    ranked
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(index, _)| index)
}

/// What every call to the content needs.
struct Reach<'a, 'b, 'c, Message> {
    tree: &'a mut Tree,
    layout: Layout<'a>,
    renderer: &'a Renderer,
    clipboard: &'a mut dyn Clipboard,
    shell: &'a mut Shell<'b, Message>,
    viewport: &'c Rectangle,
}

impl<Message> Steer<'_, Message> {
    fn survey(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) -> Survey {
        let mut survey = Survey::default();
        let content = self.content.as_widget_mut();
        content.operate(tree, layout, renderer, &mut survey);
        survey
    }

    fn order(&mut self, reach: &mut Reach<'_, '_, '_, Message>, mut order: Order) {
        let content = self.content.as_widget_mut();
        content.operate(reach.tree, reach.layout, reach.renderer, &mut order);
        reach.shell.request_redraw();
    }

    /// Hands an event of the keyboard's own pointer over.
    fn play(&mut self, reach: &mut Reach<'_, '_, '_, Message>, point: Point, event: &Event) {
        LEADS.set(true);
        self.content.as_widget_mut().update(
            reach.tree,
            event,
            reach.layout,
            mouse::Cursor::Available(point),
            reach.renderer,
            reach.clipboard,
            reach.shell,
            reach.viewport,
        );
        LEADS.set(false);
    }

    /// Moves the pointer, and the list below it if that is necessary.
    fn go(
        &mut self,
        state: &mut State,
        reach: &mut Reach<'_, '_, '_, Message>,
        survey: &Survey,
        index: usize,
    ) {
        let stop = survey.found[index];
        let field = stop.field.map(|(number, _)| number);
        let scroll = stop.view.and_then(|(number, view)| {
            let by = missing(stop.area, view);
            (by != 0.0).then_some((number, by))
        });
        state.layers = survey.layers;
        if field.is_some() {
            // Fields show by themselves that they are being used.
            state.at = None;
        } else {
            state.go(survey, index, reach.layout.bounds(), self.rtl);
        }
        let order = Order {
            field,
            scroll,
            ..Order::default()
        };
        self.order(reach, order);
        if let Some(at) = state.at {
            let moved = mouse::Event::CursorMoved { position: at.point };
            self.play(reach, at.point, &Event::Mouse(moved));
        }
    }

    /// Does what a mouse button would do.
    fn press(&mut self, at: &At, reach: &mut Reach<'_, '_, '_, Message>, button: mouse::Button) {
        let position = at.point;
        for event in [
            mouse::Event::CursorMoved { position },
            mouse::Event::ButtonPressed(button),
            mouse::Event::ButtonReleased(button),
        ] {
            let mut messages = Vec::new();
            let mut inner = Shell::new(&mut messages);
            // Every event has to be heard, whatever became of the one before.
            let mut own = Reach {
                tree: &mut *reach.tree,
                layout: reach.layout,
                renderer: reach.renderer,
                clipboard: &mut *reach.clipboard,
                shell: &mut inner,
                viewport: reach.viewport,
            };
            self.play(&mut own, position, &Event::Mouse(event));
            reach.shell.merge(inner, |message| message);
        }
        reach.shell.request_redraw();
    }

    /// Something was pressed on the keyboard. Returns whether that was about the pointer.
    fn hear(
        &mut self,
        state: &mut State,
        reach: &mut Reach<'_, '_, '_, Message>,
        key: Named,
        modifiers: Modifiers,
    ) -> bool {
        let is_plain = modifiers.is_empty();
        let survey = self.survey(reach.tree, reach.layout, reach.renderer);
        let field = survey.field();
        let current = state.at.map(|at| at.index).or(field);
        let area = state.at.map(|at| at.stop.area);
        let area = area.or_else(|| field.map(|index| survey.found[index].area));
        let count = survey.found.len();
        let next = match key {
            _ if count == 0 => None,
            Named::Tab if modifiers.shift() => {
                Some(current.map_or(count - 1, |index| (index + count - 1) % count))
            }
            Named::Tab => Some(current.map_or(0, |index| (index + 1) % count)),
            Named::Home if is_plain && state.at.is_some() => Some(0),
            Named::End if is_plain && state.at.is_some() => Some(count - 1),
            Named::Enter | Named::Space if is_plain => {
                let Some(at) = state.at else {
                    return false;
                };
                let button = match at.stop.kind {
                    Kind::Menu => mouse::Button::Right,
                    _ => mouse::Button::Left,
                };
                self.press(&at, reach, button);
                return true;
            }
            Named::ContextMenu | Named::F10 if key != Named::F10 || modifiers.shift() => {
                let Some(at) = state.at else {
                    return false;
                };
                self.press(&at, reach, mouse::Button::Right);
                return true;
            }
            _ if is_plain => Direction::of(key).and_then(|direction| {
                let from_menu = || {
                    // The first or the last one of a menu that was opened with the mouse.
                    let is_menu = survey.layers > 0 && direction.is_vertical();
                    let end = if direction == Direction::Up {
                        count - 1
                    } else {
                        0
                    };
                    is_menu.then_some(end)
                };
                match area {
                    Some(area) if state.at.is_some() || direction.is_vertical() => {
                        towards(&survey.found, area, direction, self.rtl)
                    }
                    Some(_) => None,
                    None => from_menu(),
                }
            }),
            _ => None,
        };
        let Some(next) = next else {
            // An arrow key that leads nowhere is still not meant for anybody else.
            return state.at.is_some() && Direction::of(key).is_some();
        };
        self.go(state, reach, &survey, next);
        true
    }

    /// Keeps up with whatever has changed below the pointer.
    fn follow(&mut self, state: &mut State, reach: &mut Reach<'_, '_, '_, Message>) {
        if state.at.is_none() && state.before.is_empty() {
            return;
        }
        let survey = self.survey(reach.tree, reach.layout, reach.renderer);
        let bounds = reach.layout.bounds();
        let returns = std::mem::take(&mut state.returns);
        if survey.layers > state.layers {
            // A menu or dialog has opened. It begins with its first entry.
            state.before.extend(state.at.map(|at| at.stop.area));
            state.at = None;
            if survey.field().is_none() && !survey.found.is_empty() {
                self.go(state, reach, &survey, 0);
            }
            state.layers = survey.layers;
            return;
        }
        if survey.layers < state.layers {
            state.layers = survey.layers;
            let before = state.before.pop();
            state.at = None;
            let index = before.and_then(|area| closest(&survey.found, area));
            // Whoever has chosen something may be asked to write now.
            if let Some(index) = index.filter(|_| returns || survey.field().is_none()) {
                self.go(state, reach, &survey, index);
            }
            return;
        }
        if survey.field().is_some() {
            state.stop();
            reach.shell.request_redraw();
            return;
        }
        let Some(at) = state.at else {
            return;
        };
        let count = survey.found.len();
        let index = if at.stop.row.is_some() {
            // Rows come and go while such a list is scrolled.
            let same = survey
                .found
                .iter()
                .position(|found| found.row == at.stop.row);
            same.or_else(|| closest(&survey.found, at.stop.area))
        } else if count == at.count && survey.found[at.index].kind == at.stop.kind {
            Some(at.index)
        } else {
            closest(&survey.found, at.stop.area)
        };
        let Some(index) = index else {
            state.stop();
            return;
        };
        if survey.found[index] != at.stop || (index, count) != (at.index, at.count) {
            // It has moved, and the mark goes with it.
            let delay = state.delay;
            state.go(&survey, index, bounds, self.rtl);
            state.delay = delay;
            reach.shell.request_redraw();
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Steer<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_widget_mut();
        content.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, renderer, operation);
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
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let mut reach = Reach {
            tree: &mut children[0],
            layout,
            renderer,
            clipboard,
            shell,
            viewport,
        };
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                // Some systems report movement whenever something appears below the mouse.
                let before = state.mouse.replace(*position);
                if state.at.is_some() {
                    if before.is_none_or(|before| before.distance(*position) < NUDGE) {
                        state.mouse = before.or(state.mouse);
                        return;
                    }
                    state.stop();
                    reach.shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(_)) if state.at.is_some() => {
                state.stop();
                reach.shell.request_redraw();
            }
            // Whoever leads decides about these before anybody else hears of them.
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(key),
                modified_key: Key::Named(_),
                modifiers,
                ..
            }) if state.at.is_some() && !self.rests => {
                let slides = state.at.is_some_and(|at| at.stop.kind == Kind::Slide);
                let is_sideways = matches!(key, Named::ArrowLeft | Named::ArrowRight);
                if slides && is_sideways {
                    if let Some(at) = state.at {
                        self.play(&mut reach, at.point, event);
                    }
                    return;
                }
                state.returns = *key == Named::Escape && !state.before.is_empty();
                if self.hear(state, &mut reach, *key, *modifiers) {
                    reach.shell.capture_event();
                    return;
                }
                if *key == Named::Escape && state.before.is_empty() {
                    state.stop();
                    reach.shell.request_redraw();
                }
            }
            _ => {}
        }

        let pointer = state.cursor(cursor);
        LEADS.set(state.at.is_some());
        self.content.as_widget_mut().update(
            reach.tree,
            event,
            reach.layout,
            pointer,
            reach.renderer,
            reach.clipboard,
            reach.shell,
            reach.viewport,
        );
        LEADS.set(false);

        match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(key),
                modified_key: Key::Named(_),
                modifiers,
                ..
            }) if state.at.is_none() && !self.rests && !reach.shell.is_event_captured() => {
                let begins = *key == Named::Tab || Direction::of(*key).is_some();
                if begins
                    && !modifiers.command()
                    && !modifiers.alt()
                    && self.hear(state, &mut reach, *key, *modifiers)
                {
                    reach.shell.capture_event();
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                self.follow(state, &mut reach);
                if state.at.is_some() && state.delay.iter().any(Spring::is_moving) {
                    let seconds = state.pace.tick(*now);
                    state.delay.iter_mut().for_each(|delay| delay.step(seconds));
                    reach.shell.request_redraw();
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
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<State>().at.is_some() {
            return mouse::Interaction::Idle;
        }
        let content = self.content.as_widget();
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
        let state = tree.state.downcast_ref::<State>();
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            state.cursor(cursor),
            viewport,
        );
        let (Some(mark), Some(at)) = (state.mark(), state.at) else {
            return;
        };
        let bounds = layout.bounds();
        // It never leaves the window or the list it is in.
        let around = mark.expand(GAP).intersection(&bounds.shrink(THIN / 2.0));
        let clip = at.stop.view.map_or(bounds, |(_, view)| view.expand(GAP));
        let (Some(around), Some(clip)) = (around, clip.intersection(&bounds)) else {
            return;
        };
        let (near, far) = if self.rtl {
            (around.x + around.width, around.x)
        } else {
            (around.x, around.x + around.width)
        };
        let bottom = around.y + around.height;
        let corners = [
            Point::new(near, around.y),
            Point::new(near, bottom),
            Point::new(far, bottom),
        ];
        renderer.with_layer(clip, |renderer| {
            let mut pen = Pen::new();
            pen.line(&Path::through(&corners, BEND), THIN, self.line);
            pen.finish(renderer, clip);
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
        let content = self.content.as_widget_mut();
        content.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Steer<'a, Message>> for Element<'a, Message> {
    fn from(steer: Steer<'a, Message>) -> Self {
        Self::new(steer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    fn press(x: f32, y: f32, width: f32, height: f32) -> Found {
        Found::new(area(x, y, width, height), Kind::Press)
    }

    #[test]
    fn arrow_keys_lead_to_the_next_one_in_their_direction() {
        // Two rows of three.
        let grid: Vec<_> = (0..6)
            .map(|n| press((n % 3) as f32 * 50.0, (n / 3) as f32 * 50.0, 40.0, 40.0))
            .collect();
        let go = |from: usize, direction| towards(&grid, grid[from].area, direction, false);
        assert_eq!(go(1, Direction::Right), Some(2));
        assert_eq!(go(1, Direction::Left), Some(0));
        assert_eq!(go(1, Direction::Down), Some(4));
        assert_eq!(go(5, Direction::Up), Some(2));
        assert_eq!(go(5, Direction::Down), None);
        assert_eq!(go(0, Direction::Left), None);
    }

    #[test]
    fn things_can_have_others_in_them() {
        let row = press(0.0, 0.0, 300.0, 50.0);
        let inner = press(200.0, 10.0, 30.0, 30.0);
        let below = press(0.0, 50.0, 300.0, 50.0);
        let found = [row, inner, below];
        let go = |from: Rectangle, direction, rtl| towards(&found, from, direction, rtl);
        // Down leads past them, and to the side where reading goes on leads into them.
        assert_eq!(go(row.area, Direction::Down, false), Some(2));
        assert_eq!(go(row.area, Direction::Right, false), Some(1));
        assert_eq!(go(row.area, Direction::Left, false), None);
        assert_eq!(go(row.area, Direction::Left, true), Some(1));
        assert_eq!(go(inner.area, Direction::Down, false), Some(2));
        // The other way leads out of them again.
        assert_eq!(go(inner.area, Direction::Left, false), Some(0));
        assert_eq!(go(inner.area, Direction::Right, true), Some(0));
        let next = press(240.0, 10.0, 30.0, 30.0);
        let found = [row, inner, next, below, press(320.0, 0.0, 50.0, 50.0)];
        let go = |from: Rectangle, direction| towards(&found, from, direction, false);
        assert_eq!(go(inner.area, Direction::Right), Some(2));
        assert_eq!(go(next.area, Direction::Left), Some(1));
        assert_eq!(go(next.area, Direction::Right), Some(4));
    }

    #[test]
    fn a_menu_covers_everything_below() {
        let mut survey = Survey::default();
        let here = area(0.0, 0.0, 10.0, 10.0);
        let operation: &mut dyn Operation = &mut survey;
        stop(operation, here, Kind::Press);
        let wish = view(operation, here, |operation| {
            stop(operation, here, Kind::Menu);
        });
        assert_eq!(wish, None, "somebody only looks around");
        stop(operation, here, Kind::Slide);
        // Nobody can see this one.
        stop(operation, area(0.0, 0.0, 0.0, 10.0), Kind::Press);
        assert_eq!(survey.found.len(), 3);
        assert_eq!(survey.found[1].view, Some((0, here)));
        assert_eq!(survey.found[2].view, None);

        layer(&mut survey, here);
        stop(&mut survey, here, Kind::Press);
        assert_eq!((survey.found.len(), survey.layers), (1, 1));
    }

    #[test]
    fn a_row_is_the_same_wherever_it_is() {
        let look = |keys: &[u64]| {
            let mut survey = Survey::default();
            let place = area(0.0, 0.0, 10.0, 10.0);
            stop(&mut survey, place, Kind::Press);
            for key in keys {
                row(&mut survey, place, *key, |operation| {
                    stop(operation, place, Kind::Press);
                    stop(operation, place, Kind::Press);
                });
            }
            stop(&mut survey, place, Kind::Press);
            survey
                .found
                .into_iter()
                .map(|found| found.row)
                .collect::<Vec<_>>()
        };
        let (before, after) = (look(&[4, 5]), look(&[5, 6]));
        assert_eq!(before[4], Some((5, 1)));
        assert_eq!(after.iter().position(|row| *row == before[4]), Some(2));
        assert_eq!((before[0], before[5]), (None, None));
    }

    #[test]
    fn only_the_list_that_was_meant_scrolls() {
        let mut order = Order {
            scroll: Some((1, 30.0)),
            ..Order::default()
        };
        let here = area(0.0, 0.0, 10.0, 10.0);
        let wishes = [(); 3].map(|()| view(&mut order, here, |_| {}));
        assert_eq!(wishes, [None, Some(30.0), None]);
    }

    #[test]
    fn nothing_else_is_pressed_by_accident() {
        let row = press(0.0, 0.0, 300.0, 50.0);
        let inner = press(140.0, 10.0, 30.0, 30.0);
        let found = [row, inner];
        let point = point_on(&found, &row, row.area, false);
        assert!(row.area.contains(point) && !inner.area.contains(point));
        assert_eq!(
            point_on(&found, &inner, inner.area, false),
            inner.area.center()
        );
        // A message is asked for its menu where it has no text.
        let message = Found::new(row.area, Kind::Menu);
        assert!(point_on(&[message], &message, row.area, false).x < 20.0);
        assert!(point_on(&[message], &message, row.area, true).x > 280.0);
    }

    #[test]
    fn lists_scroll_as_far_as_they_have_to() {
        let view = area(0.0, 100.0, 300.0, 200.0);
        assert!(missing(area(0.0, 150.0, 300.0, 40.0), view).abs() < f32::EPSILON);
        assert_eq!(missing(area(0.0, 80.0, 300.0, 40.0), view), -20.0 - MARGIN);
        assert_eq!(missing(area(0.0, 290.0, 300.0, 40.0), view), 30.0 + MARGIN);
        // Something that is larger than the list begins at its beginning.
        assert_eq!(missing(area(0.0, 260.0, 300.0, 900.0), view), 160.0);
    }

    #[test]
    fn the_same_thing_is_found_again() {
        let found = [
            press(0.0, 0.0, 40.0, 40.0),
            press(0.0, 60.0, 40.0, 40.0),
            press(0.0, 60.0, 300.0, 40.0),
        ];
        assert_eq!(closest(&found, area(0.0, 66.0, 40.0, 40.0)), Some(1));
        assert_eq!(closest(&[], area(0.0, 0.0, 1.0, 1.0)), None);
    }
}
