//! What plugins have drawn, in the look of everything else.
//!
//! A plugin only says what there is. How that looks is decided here, so it fits in everywhere:
//! in both directions, light and dark.

use iced::widget::{Column, Space, container};
use iced::{Center, Color, Fill, FillPortion, Shrink, Size, Top};
use lanlah_engine::wire::file::Held;
use lanlah_engine::wire::id::PeerId;
use lanlah_plugins::types::{
    Bar, Board, Button, Choice, Field as Entry, Part, Square, Switch, Tick, Tone, View,
};

use super::text::Hand;
use crate::app::plugins::{Action, Canvas, Stage};
use crate::app::{App, FieldName, Message};
use crate::ui::choices::Choices;
use crate::ui::controls::{Side, button, decision, lined, tip};
use crate::ui::flow::Flow;
use crate::ui::i18n;
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::parts::Parts;
use crate::ui::print::Print;
use crate::ui::theme::{DISPLAY, MEDIUM, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::toggle::Toggle;
use crate::ui::{Element, filled, icons};

/// Room between parts below each other, and next to each other.
const APART: f32 = 10.0;
const ASIDE: f32 = 18.0;
/// The largest square of a board, and how much room all of them have.
const SQUARE: f32 = 56.0;
const BOARD: f32 = 330.0;
/// Room between two of them.
const CRACK: f32 = 3.0;
/// The largest picture.
const PICTURE: Size = Size::new(420.0, 320.0);
/// Size of a box to tick.
const BOX: f32 = 16.0;
/// People whose letter is shown.
const PEOPLE: usize = 12;

/// Something that a plugin has drawn.
#[derive(Clone, Copy)]
pub(super) struct Drawn<'a> {
    pub(super) app: &'a App,
    pub(super) stage: &'a Stage,
    pub(super) canvas: &'a Canvas,
    /// Whether the user can do something with it.
    pub(super) is_open: bool,
}

impl<'a> Drawn<'a> {
    /// Everything in it, or nothing until the plugin has drawn something.
    pub(super) fn show(self) -> Option<Element<'a, Message>> {
        let view = self.canvas.view.as_deref()?;
        Some(self.below(view, &view.top).into())
    }

    fn below(
        self,
        view: &'a View,
        places: &'a [u32],
    ) -> Column<'a, Message, iced::Theme, crate::render::Renderer> {
        let parts = places.iter();
        let parts = parts.filter_map(|place| self.part(view, *place, false));
        Column::with_children(parts)
            .spacing(APART)
            .align_x(self.app.ui.start())
    }

    /// Draws a part. Words next to something else only take as much room as they need.
    fn part(self, view: &'a View, place: u32, is_beside: bool) -> Option<Element<'a, Message>> {
        let number = place as usize;
        let ui = &self.app.ui;
        let colors = &ui.colors;
        Some(match view.parts.get(number)? {
            Part::Heading(text) if is_beside => {
                let line = Line::new(&**text).size(size::TITLE - 2.0);
                line.font(DISPLAY).into()
            }
            Part::Heading(text) => ui
                .paragraph(text, size::TITLE - 2.0, colors.ink)
                .font(DISPLAY)
                .into(),
            Part::Text(text) if is_beside => {
                let line = Line::new(&*text.text).color(self.color(text.tone));
                line.into()
            }
            Part::Text(text) => {
                let small = if text.tone == Tone::Quiet {
                    size::SMALL + 0.5
                } else {
                    size::BODY
                };
                ui.paragraph(&*text.text, small, self.color(text.tone))
                    .into()
            }
            // A table was made into one as soon as it had arrived.
            Part::Markdown(_) | Part::Table(_) => {
                let blocks = self.canvas.texts.get(&number)?;
                Hand::new(ui).write(blocks)
            }
            Part::Button(button) => self.button(button),
            Part::Field(field) => self.field(field)?,
            Part::Switch(switch) => self.switch(switch),
            Part::Choice(choice) => self.choice(choice),
            Part::Tick(tick) => self.tick(tick),
            Part::Bar(bar) => self.bar(bar),
            Part::Board(board) => self.board(board),
            Part::Picture(picture) => {
                let shown = self.canvas.pictures.get(&number)?;
                let (width, height) = (shown.width as f32, shown.height as f32);
                let share = (PICTURE.width / width)
                    .min(PICTURE.height / height)
                    .min(1.0);
                let room = Size::new(width * share, height * share);
                let path = Some(shown.path.clone());
                let print = Print::new(ui, path, &shown.blur, room, self.app.density());
                if picture.about.is_empty() {
                    print.into()
                } else {
                    tip(ui, print, picture.about.clone(), Side::Top)
                }
            }
            Part::Person(id) => {
                let letter = self.letter(id, 26.0);
                let name = Line::new(self.name(id)).font(MEDIUM);
                ui.row([letter.into(), name.into()]).spacing(APART).into()
            }
            Part::People(ids) => self.people(ids)?,
            Part::Row(inside) => self.beside(view, inside),
            Part::Column(inside) => self.below(view, inside).into(),
            Part::Gap => Space::new().width(APART).height(APART).into(),
        })
    }

    fn color(self, tone: Tone) -> Color {
        let colors = &self.app.ui.colors;
        match tone {
            Tone::Plain => colors.ink,
            Tone::Quiet => colors.muted,
            Tone::Loud => colors.line,
            Tone::Good => colors.good,
            Tone::Bad => colors.bad,
        }
    }

    /// What to call somebody, by what a plugin knows about them.
    fn name(self, id: &str) -> String {
        let peer = id.parse::<PeerId>();
        // A card belongs to a conversation, and that is the one on the page.
        let name = |peer| self.app.name_in(self.app.open, peer);
        peer.map_or_else(|_| "?".to_owned(), name)
    }

    /// The letter that goes with it.
    fn letter(self, id: &str, size: f32) -> Letter {
        let letter = match id.parse::<PeerId>() {
            Ok(peer) => super::letter_of(self.app, self.app.open, peer, size),
            Err(_) => Letter::person(&self.app.ui, "?", size),
        };
        letter.grounded()
    }

    /// What happens when something is pressed. Nothing where the user cannot do anything.
    fn press(self, name: &str, value: Option<String>) -> Option<Message> {
        let press = || Action::Press(self.stage.clone(), name.to_owned(), value);
        self.is_open.then(|| Message::Plugins(press()))
    }

    /// Small parts stand on as many lines as they need. Large ones share the room.
    fn beside(self, view: &'a View, places: &'a [u32]) -> Element<'a, Message> {
        let ui = &self.app.ui;
        let is_large = |place: &u32| {
            matches!(
                view.parts.get(*place as usize),
                Some(
                    Part::Column(_)
                        | Part::Field(_)
                        | Part::Choice(_)
                        | Part::Switch(_)
                        | Part::Bar(_)
                )
            )
        };
        let parts = places.iter();
        if !places.iter().any(is_large) {
            let parts = parts.filter_map(|place| self.part(view, *place, true));
            let flow = Flow::new(ui, parts.collect(), Size::new(ASIDE, APART / 2.0));
            return flow.middle().into();
        }
        let parts = parts.filter_map(|place| {
            let part = container(self.part(view, *place, true)?).align_x(ui.start());
            Some(if is_large(place) {
                part.width(FillPortion(1)).into()
            } else {
                part.width(Shrink).into()
            })
        });
        ui.row(parts).spacing(ASIDE).align_y(Top).into()
    }

    fn button(self, one: &'a Button) -> Element<'a, Message> {
        let ui = &self.app.ui;
        let press = self.press(&one.name, None).filter(|_| one.is_possible);
        if one.is_main {
            button(ui, &*one.label, press).into()
        } else {
            decision(ui, None, &*one.label, false, press).into()
        }
    }

    fn label(self, text: &'a str) -> Element<'a, Message> {
        let ui = &self.app.ui;
        let label = Line::new(text).size(size::SMALL).color(ui.colors.muted);
        label.fill(ui.start()).into()
    }

    fn field(self, field: &'a Entry) -> Option<Element<'a, Message>> {
        let ui = &self.app.ui;
        let line = self.app.plugins.line(self.stage, &field.name)?;
        let input = super::field(self.app, FieldName::Line(line))?;
        let input = input.masked(field.is_secret);
        let input = lined(ui, input.on_leave(Message::Left(FieldName::Line(line))));
        let content = Column::new().push(self.label(&field.label)).push(input);
        Some(content.width(Fill).into())
    }

    fn switch(self, switch: &'a Switch) -> Element<'a, Message> {
        let ui = &self.app.ui;
        let about = Some(&*switch.about).filter(|about| !about.is_empty());
        let texts = super::settings::texts(ui, &switch.label, about);
        let value = Some((!switch.is_on).to_string());
        let Some(press) = self.press(&switch.name, value) else {
            return texts;
        };
        let toggle = Toggle::new(ui, switch.is_on, press);
        toggle.beside(texts).room(0.0).into()
    }

    fn choice(self, choice: &'a Choice) -> Element<'a, Message> {
        let ui = &self.app.ui;
        let mut at = None;
        let words = choice.options.iter().enumerate();
        let words = words.map(|(number, (value, label))| {
            let is_chosen = choice.chosen.as_ref() == Some(value);
            if is_chosen {
                at = Some(number);
            }
            Tile::new(Line::new(&**label).font(MEDIUM), Look::word(&ui.colors))
                .height(34.0)
                .centered()
                .selected(is_chosen)
                .on_press_maybe(self.press(&choice.name, Some(value.clone())))
                .into()
        });
        let words = words.collect();
        let words = Flow::new(ui, words, Size::new(ASIDE, 0.0));
        Column::new()
            .push(self.label(&choice.label))
            .push(Choices::new(words, at, ui.colors.line))
            .align_x(ui.start())
            .into()
    }

    fn tick(self, tick: &'a Tick) -> Element<'a, Message> {
        let ui = &self.app.ui;
        let colors = ui.colors;
        let edge = if tick.is_done {
            colors.line
        } else {
            colors.muted
        };
        let is_done = tick.is_done;
        let mark: Element<'a, Message> = if is_done {
            icons::CHECK.view(BOX - 3.0, colors.sheet).into()
        } else {
            Space::new().into()
        };
        let square = container(mark)
            .center(BOX)
            .style(move |_| container::Style {
                background: is_done.then(|| edge.into()),
                border: iced::border::width(1.5).color(edge),
                ..container::Style::default()
            });
        let color = if is_done { colors.muted } else { colors.ink };
        let label = ui.paragraph(&*tick.label, size::BODY, color);
        let label = container(label).width(Fill).align_x(ui.start());
        // The box belongs to the first line.
        let square = container(square).padding(iced::Padding::ZERO.top(3.0));
        let parts = [square.into(), label.into()].into_iter();
        let content = ui.row(parts.chain(self.people(&tick.by)));
        let content = content.spacing(APART + 2.0).align_y(Top).height(Shrink);
        let value = Some((!is_done).to_string());
        Tile::new(content, Look::row(&colors))
            .width(Fill)
            .padding([5.0, 6.0])
            .on_press_maybe(self.press(&tick.name, value))
            .into()
    }

    fn bar(self, bar: &'a Bar) -> Element<'a, Message> {
        const WHOLE: u64 = 1000;
        let ui = &self.app.ui;
        let share = if bar.share.is_finite() {
            bar.share
        } else {
            0.0
        };
        let share = share.clamp(0.0, 1.0);
        let held = Held::Rows(vec![(0, (share * WHOLE as f32) as u64)]);
        let line = Parts::new(ui, &held, &[], Some(WHOLE)).own();
        let percent = i18n::isolate(&format!("{:.0} %", share * 100.0));
        let percent = Line::new(percent).size(size::SMALL).color(ui.colors.muted);
        let label = ui.row([self.label(&bar.label), percent.into()]);
        Column::new()
            .push(label)
            .push(line)
            .spacing(4.0)
            .width(Fill)
            .into()
    }

    /// Squares lie next to each other like tiles. What tells them apart is the room in between.
    fn board(self, board: &'a Board) -> Element<'a, Message> {
        let columns = (board.columns.max(1) as usize).min(32);
        let side = ((BOARD + CRACK) / columns as f32 - CRACK).clamp(12.0, SQUARE);
        let rows = board
            .squares
            .chunks(columns)
            .enumerate()
            .map(|(row, squares)| {
                let squares = squares.iter().enumerate().map(|(column, square)| {
                    let number = row * columns + column;
                    self.square(&board.name, number, square, side)
                });
                // A board looks the same in both directions, like one made of wood.
                iced::widget::Row::with_children(squares)
                    .spacing(CRACK)
                    .into()
            });
        Column::with_children(rows).spacing(CRACK).into()
    }

    fn square(
        self,
        name: &'a str,
        number: usize,
        square: &'a Square,
        side: f32,
    ) -> Element<'a, Message> {
        let ui = &self.app.ui;
        let text = Line::new(&*square.text)
            .size((side * 0.5).round())
            .font(DISPLAY)
            .color(self.color(square.tone));
        let press = self
            .press(name, Some(number.to_string()))
            .filter(|_| square.is_free);
        let tile = Tile::new(text, Look::row(&ui.colors))
            .width(side)
            .height(side)
            .centered()
            .on_press_maybe(press);
        // Something that is raised itself has holes in it, and everything else has steps.
        let ground = if matches!(self.stage, Stage::Page(..)) {
            ui.colors.raised
        } else {
            ui.colors.sheet
        };
        container(tile).style(filled(ground)).into()
    }

    /// The letters of several people, and their names for whoever wants to know.
    fn people(self, ids: &'a [String]) -> Option<Element<'a, Message>> {
        if ids.is_empty() {
            return None;
        }
        let ui = &self.app.ui;
        let names: Vec<String> = ids.iter().map(|id| self.name(id)).collect();
        let letters = ids.iter().take(PEOPLE);
        let letters = letters.map(|id| self.letter(id, 15.0).into());
        let more = names.len().saturating_sub(PEOPLE);
        let more = (more > 0).then(|| {
            let more = Line::new(i18n::isolate(&format!("+{more}")));
            more.size(size::TINY).color(ui.colors.muted).into()
        });
        let letters = ui.row(letters.chain(more)).spacing(5.0).align_y(Center);
        Some(tip(ui, letters, i18n::list(ui.lang, &names), Side::Top))
    }
}
