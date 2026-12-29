//! A small table to point at, which says how large the real one is going to be.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Text, mouse, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::{Color, Event, Length, Pixels, Point, Rectangle, Size, Theme, alignment, border, touch};

use super::i18n::isolate;
use super::theme::{SANS, size};
use super::wire::THIN;
use super::{Element, Ui, meant};
use crate::render::Renderer;

/// Columns and rows, without the head, that can be picked.
const MOST: (u8, u8) = (6, 6);
/// What is picked until somebody points somewhere.
const USUAL: (u8, u8) = (3, 2);
/// Size of a cell, and the room between two of them.
const CELL: Size = Size::new(30.0, 20.0);
const GAP: f32 = 5.0;
/// Height of the numbers below.
const FOOT: f32 = 30.0;

/// Picks columns and rows.
pub(crate) struct Grid<'a, Message> {
    rtl: bool,
    ink: Color,
    faint: Color,
    line: Color,
    chosen: Color,
    on_pick: Box<dyn Fn(u8, u8) -> Message + 'a>,
}

impl<'a, Message> Grid<'a, Message> {
    /// `on_pick` gets the columns and the rows below the head.
    pub(crate) fn new(ui: &Ui, on_pick: impl Fn(u8, u8) -> Message + 'a) -> Self {
        let colors = &ui.colors;
        Self {
            rtl: ui.rtl(),
            ink: colors.ink,
            faint: colors.pressed,
            line: colors.line,
            chosen: colors.selection,
            on_pick: Box::new(on_pick),
        }
    }

    /// The cell below a point, as the number of columns and rows up to there.
    fn at(&self, bounds: Rectangle, point: Point) -> (u8, u8) {
        let x = if self.rtl {
            bounds.x + bounds.width - point.x
        } else {
            point.x - bounds.x
        };
        let count = |distance: f32, step: f32, most: u8| {
            let count = (distance / (step + GAP)).floor() + 1.0;
            count.clamp(1.0, f32::from(most)) as u8
        };
        let y = point.y - bounds.y;
        // The first row is the head, which every table has.
        let rows = count(y, CELL.height, MOST.1 + 1).saturating_sub(1).max(1);
        (count(x, CELL.width, MOST.0), rows)
    }
}

/// What is picked at the moment.
struct State((u8, u8));

fn length(count: u8, step: f32) -> f32 {
    f32::from(count) * (step + GAP) - GAP
}

impl<Message> Widget<Message, Theme, Renderer> for Grid<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State(USUAL))
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, _limits: &Limits) -> Node {
        let height = length(MOST.1 + 1, CELL.height) + FOOT;
        Node::new(Size::new(length(MOST.0, CELL.width), height))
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
        _viewport: &Rectangle,
    ) {
        let State(picked) = tree.state.downcast_mut::<State>();
        let pointed = cursor.position_over(layout.bounds());
        let pointed = pointed.map(|point| self.at(layout.bounds(), point));
        let before = *picked;
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => *picked = pointed.unwrap_or(before),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                if let Some((columns, rows)) = pointed {
                    shell.publish((self.on_pick)(columns, rows));
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key, modified_key, ..
            }) => {
                let (columns, rows) = picked;
                match meant(key, modified_key) {
                    Key::Named(Named::ArrowRight) if !self.rtl => *columns += 1,
                    Key::Named(Named::ArrowLeft) if self.rtl => *columns += 1,
                    Key::Named(Named::ArrowLeft | Named::ArrowRight) => *columns -= 1,
                    Key::Named(Named::ArrowDown) => *rows += 1,
                    Key::Named(Named::ArrowUp) => *rows -= 1,
                    Key::Named(Named::Enter) => shell.publish((self.on_pick)(*columns, *rows)),
                    _ => return,
                }
                *columns = (*columns).clamp(1, MOST.0);
                *rows = (*rows).clamp(1, MOST.1);
                shell.capture_event();
            }
            _ => {}
        }
        if *picked != before {
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let State((columns, rows)) = *tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let mut fill = |start: f32, y: f32, size: Size, color: Color| {
            let x = if self.rtl {
                bounds.x + bounds.width - start - size.width
            } else {
                bounds.x + start
            };
            let quad = renderer::Quad {
                bounds: Rectangle::new(Point::new(x, bounds.y + y), size),
                border: border::rounded(0.0),
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, color);
        };
        for row in 0..=MOST.1 {
            for column in 0..MOST.0 {
                let is_chosen = column < columns && row <= rows;
                let start = f32::from(column) * (CELL.width + GAP);
                let y = f32::from(row) * (CELL.height + GAP);
                let color = if is_chosen { self.chosen } else { self.faint };
                fill(start, y, CELL, color);
            }
        }
        // The head stands on the line, as it does in the table itself.
        let line = Size::new(length(columns, CELL.width), THIN);
        fill(0.0, CELL.height + (GAP - THIN) / 2.0, line, self.line);

        let numbers = Text {
            content: isolate(&format!("{columns} × {rows}")),
            bounds: Size::new(bounds.width, FOOT),
            size: Pixels(size::SMALL),
            line_height: text::LineHeight::default(),
            font: SANS,
            align_x: text::Alignment::Center,
            align_y: alignment::Vertical::Bottom,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        };
        let below = Point::new(bounds.center_x(), bounds.y + bounds.height);
        renderer.fill_text(numbers, below, self.ink, *viewport);
    }
}

impl<'a, Message: 'a> From<Grid<'a, Message>> for Element<'a, Message> {
    fn from(grid: Grid<'a, Message>) -> Self {
        Self::new(grid)
    }
}

#[cfg(test)]
mod tests {
    use lanlah_engine::settings::{Clock, Sheet, Wire};

    use super::*;
    use crate::ui::i18n::Lang;
    use crate::ui::theme::Colors;

    #[test]
    fn it_counts_from_where_reading_starts() {
        let bounds = Rectangle::new(Point::new(100.0, 50.0), Size::new(205.0, 200.0));
        for (lang, x) in [(Lang::En, 100.0 + 40.0), (Lang::Ar, 305.0 - 40.0)] {
            let ui = Ui {
                colors: Colors::new(true, Sheet::default(), Wire::default()),
                wire: Color::WHITE,
                lang,
                clock: Clock::default(),
                time: <_>::default(),
                compact: false,
            };
            let grid = Grid::new(&ui, |columns, rows| (columns, rows));
            // The head alone is no table.
            assert_eq!(grid.at(bounds, Point::new(x, 51.0)), (2, 1));
            assert_eq!(grid.at(bounds, Point::new(x, 50.0 + 25.0 * 3.5)), (2, 3));
            assert_eq!(grid.at(bounds, Point::new(x, 900.0)), (2, MOST.1));
        }
    }
}
