//! What somebody has written, with everything that Markdown can do.

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, container};
use iced::{Center, Color, Fill, Shrink, Top};
use lanlah_engine::wire::id::OpId;

use crate::app::{Menu, Message, Talk};
use crate::ui::aside::Aside;
use crate::ui::controls::{SMALL, Side, icon_button, raised, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::Phrase;
use crate::ui::line::Line;
use crate::ui::markup::{Align, Block, Code, Item, List, Span, Task};
use crate::ui::prose::Prose;
use crate::ui::table::Table;
use crate::ui::theme::{BOLD, DISPLAY, MONO, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::wire::THIN;
use crate::ui::{Element, Ui, filled, icons};

/// Height of a line of ordinary text.
const LINE: f32 = 23.0;
/// Size of a box to tick.
const BOX: f32 = 15.0;

/// How something is written.
#[derive(Clone, Copy)]
pub(super) struct Hand<'a> {
    pub(super) ui: &'a Ui,
    pub(super) text_size: f32,
    pub(super) color: Color,
    /// A remark behind the end.
    pub(super) remark: Option<&'static str>,
    /// The message in which the user can tick tasks.
    pub(super) ticks: Option<OpId>,
}

impl<'a> Hand<'a> {
    pub(super) const fn new(ui: &'a Ui) -> Self {
        Self {
            ui,
            text_size: size::BODY,
            color: ui.colors.ink,
            remark: None,
            ticks: None,
        }
    }

    /// Writes everything, one below the other.
    pub(super) fn write(self, blocks: &[Block]) -> Element<'_, Message> {
        let is_rtl = blocks.iter().find_map(Block::is_rtl);
        let is_rtl = is_rtl.unwrap_or_else(|| self.ui.rtl());
        self.blocks(blocks, is_rtl, 0).into()
    }

    fn blocks(
        self,
        blocks: &[Block],
        is_rtl: bool,
        depth: usize,
    ) -> Column<'_, Message, iced::Theme, crate::render::Renderer> {
        let side = if is_rtl { iced::Right } else { iced::Left };
        let mut content = Column::new().align_x(side);
        let last = blocks.len().saturating_sub(1);
        for (index, block) in blocks.iter().enumerate() {
            let hand = Self {
                remark: self.remark.filter(|_| index == last),
                ..self
            };
            if let Some(before) = index.checked_sub(1) {
                content = content.push(Space::new().height(room(&blocks[before], block)));
            }
            content = content.push(hand.block(block, is_rtl, depth));
        }
        content
    }

    fn block(self, block: &Block, is_rtl: bool, depth: usize) -> Element<'_, Message> {
        let ui = self.ui;
        let colors = &ui.colors;
        match block {
            Block::Text(spans) => self.prose(spans).into(),
            Block::Heading(level, spans) => {
                // Large letters are light, small ones are strong.
                let (text_size, font) = match level {
                    1 => (25.0, DISPLAY),
                    2 => (20.5, DISPLAY),
                    3 => (17.5, NAME),
                    _ => (size::BODY, BOLD),
                };
                Self { text_size, ..self }.prose(spans).font(font).into()
            }
            Block::Quote(blocks) => {
                let hand = Self {
                    color: colors.muted,
                    ..self
                };
                let is_rtl = block.is_rtl().unwrap_or(is_rtl);
                let bar = container(Space::new().width(THIN).height(Fill));
                let bar = bar.style(filled(colors.faint));
                let words = hand.blocks(blocks, is_rtl, depth);
                Ui::row_of(is_rtl, [bar.into(), words.into()])
                    .spacing(12.0)
                    .height(Shrink)
                    .into()
            }
            Block::Code(code) => self.remarked(code_block(ui, code), is_rtl),
            Block::List(list) => self.list(list, list.is_rtl().unwrap_or(is_rtl), depth),
            Block::Table(table) => {
                let is_rtl = table.is_rtl().unwrap_or(is_rtl);
                let hand = Self {
                    remark: None,
                    ..self
                };
                let head = table
                    .head
                    .iter()
                    .map(|cell| hand.prose(cell).font(BOLD).into());
                let cells = table.rows.iter().flatten();
                let cells = cells.map(|cell| hand.prose(cell).into());
                let aligns: Vec<Align> = table.aligns.clone();
                let table = Table::new(ui, head.chain(cells).collect(), aligns, is_rtl);
                self.remarked(table, is_rtl)
            }
            Block::Rule => {
                let rule = container(Space::new().width(220.0).height(1.0));
                self.remarked(rule.style(filled(colors.faint)), is_rtl)
            }
        }
    }

    fn prose(self, spans: &[Span]) -> Prose<'_, Message> {
        Prose::new(spans, self.text_size, &self.ui.colors)
            .color(self.color)
            .suffix(self.remark)
            .on_link(Message::OpenLink)
            .on_link_menu(|link, at| Message::OpenMenu(Menu::Link(link), Place::At(at)))
    }

    /// Puts the remark below something that cannot have it in its last line.
    fn remarked<'b>(
        self,
        content: impl Into<Element<'b, Message>>,
        is_rtl: bool,
    ) -> Element<'b, Message> {
        let Some(remark) = self.remark else {
            return content.into();
        };
        let remark = Line::new(remark)
            .size(size::TINY)
            .color(self.ui.colors.muted);
        let side = if is_rtl { iced::Right } else { iced::Left };
        Column::new()
            .push(content)
            .push(remark)
            .spacing(2.0)
            .align_x(side)
            .into()
    }

    fn list(self, list: &List, is_rtl: bool, depth: usize) -> Element<'_, Message> {
        let end = list.items.len().saturating_sub(1);
        let highest = list.first.unwrap_or_default() + end as u64;
        // Numbers end below each other.
        let room = match list.first {
            Some(_) => 12.0 + 9.0 * highest.to_string().len() as f32,
            None => 16.0,
        };
        let items = list.items.iter().enumerate().map(|(index, item)| {
            let mark = match (item.task, list.first) {
                (Some(task), _) => self.tick(task),
                (None, Some(first)) => {
                    // The dot follows the direction of the list.
                    let start = if is_rtl { "\u{200f}" } else { "" };
                    let number = list.digits.write(first + index as u64);
                    let number = Line::new(format!("{start}{number}."))
                        .size(self.text_size)
                        .color(self.ui.colors.muted);
                    number.into()
                }
                (None, None) => bullet(self.ui, depth),
            };
            let edge = if is_rtl {
                Horizontal::Left
            } else {
                Horizontal::Right
            };
            let is_number = item.task.is_none() && list.first.is_some();
            let mark = container(mark)
                .width(if item.task.is_some() { BOX } else { room })
                .height(LINE * self.text_size / size::BODY)
                .align_y(Center)
                .align_x(if is_number { edge } else { Horizontal::Center });
            let hand = Self {
                remark: self.remark.filter(|_| index == end),
                ..self
            };
            let words = hand.item(item, is_rtl, depth + 1);
            Ui::row_of(is_rtl, [mark.into(), words])
                .spacing(if item.task.is_some() { 11.0 } else { 9.0 })
                .align_y(Top)
                .into()
        });
        let side = if is_rtl { iced::Right } else { iced::Left };
        Column::with_children(items)
            .spacing(3.0)
            .align_x(side)
            .into()
    }

    fn item(self, item: &Item, is_rtl: bool, depth: usize) -> Element<'_, Message> {
        let is_done = item.task.is_some_and(|task| task.is_done);
        let color = if is_done {
            self.ui.colors.muted
        } else {
            self.color
        };
        let hand = Self { color, ..self };
        if item.blocks.is_empty() {
            // Somebody has only begun to write it.
            return hand.remarked(Space::new().height(LINE), is_rtl);
        }
        hand.blocks(&item.blocks, is_rtl, depth).into()
    }

    /// A box to tick, which only works in messages of the user.
    fn tick<'b>(self, task: Task) -> Element<'b, Message> {
        let colors = self.ui.colors;
        let edge = if task.is_done {
            colors.line
        } else {
            colors.muted
        };
        let mark = task
            .is_done
            .then(|| icons::CHECK.view(BOX - 3.0, colors.sheet));
        let square = container(mark.map_or_else(|| Space::new().into(), Element::from))
            .center(BOX)
            .style(move |_| container::Style {
                background: task.is_done.then(|| edge.into()),
                border: iced::border::width(1.5).color(edge),
                ..container::Style::default()
            });
        let Some(id) = self.ticks else {
            return square.into();
        };
        Tile::new(square, Look::default())
            .on_press(Message::Talk(Talk::Tick(id, task.at, !task.is_done)))
            .into()
    }
}

/// Room between two blocks.
fn room(before: &Block, block: &Block) -> f32 {
    let is_plain = |block: &Block| matches!(block, Block::Text(_));
    match (before, block) {
        (_, Block::Heading(1 | 2, _)) => 12.0,
        (Block::Rule, _) | (_, Block::Rule | Block::Heading(..)) => 9.0,
        (Block::Heading(..), _) => 3.0,
        (_, Block::List(_)) if is_plain(before) => 4.0,
        _ if is_plain(before) && is_plain(block) => 4.0,
        _ => 10.0,
    }
}

/// A short piece of the line. The further in, the shorter.
fn bullet<'a>(ui: &Ui, depth: usize) -> Element<'a, Message> {
    let width = match depth {
        0 => 9.0,
        1 => 6.0,
        _ => 3.0,
    };
    let piece = Space::new().width(width).height(THIN);
    container(piece).style(filled(ui.colors.line)).into()
}

/// Code with the name of its language and a way to copy it.
fn code_block<'a>(ui: &Ui, code: &'a Code) -> Element<'a, Message> {
    const COPY: f32 = SMALL;

    let words = Prose::new(&code.spans, size::SMALL + 0.5, &ui.colors).font(MONO);
    let mut content = Column::new();
    if !code.language.is_empty() {
        let language = Line::new(code.language.as_str())
            .size(size::TINY)
            .color(ui.colors.muted);
        content = content.push(language).spacing(4.0);
    }
    // Code is written from left to right in every language.
    let content = container(content.push(words)).padding([11.0, 16.0]);
    let copy = icon_button(ui, icons::COPY, COPY).on_press(Message::Copy(code.text()));
    let copy = container(tip(ui, copy, ui.say(Phrase::Copy), Side::Top)).padding([5.0, 6.0]);
    let done = container(icons::CHECK.view(COPY * 0.5, ui.colors.line)).center(COPY);
    raised(ui, Aside::new(content, copy, done)).into()
}

/// The markup of something that is still being written.
pub(super) fn preview<'a>(ui: &Ui, blocks: &'a [Block]) -> Element<'a, Message> {
    let content = Hand::new(ui).write(blocks);
    let is_rtl = blocks.iter().find_map(Block::is_rtl);
    let is_rtl = is_rtl.unwrap_or_else(|| ui.rtl());
    let side = if is_rtl { iced::Right } else { iced::Left };
    container(content).width(Fill).align_x(side).into()
}
