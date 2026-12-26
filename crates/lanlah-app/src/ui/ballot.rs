//! A vote as a line. Whoever agrees stands on it, whoever does not hangs below it.
//!
//! The line has room for everybody who can vote. It becomes solid as far as people agree,
//! and once that reaches the mark, they have decided.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::motion::{GLIDE, Pace, Spring};
use super::wire::{Path, Pen, THIN, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// Size of the letters.
pub(crate) const LETTER: f32 = 22.0;
/// Room for somebody if there is enough of it.
const WIDEST: f32 = 40.0;
/// With less room than this, there are no letters.
const NARROWEST: f32 = 19.0;
/// Distance of the middle of the line from the top: a letter, and a little air.
const STAND: f32 = 22.5;
/// Distance between the middle of the line and whoever hangs below it.
const BELOW: f32 = 5.5;
/// How far the mark reaches out on both sides of the line.
const MARK: f32 = 6.0;
/// Room between two parts of the line.
const GAP: f32 = 2.0;

/// What somebody thinks of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stand {
    Agrees,
    Undecided,
    Disagrees,
}

/// Room for everybody on a line of at most this width.
fn cell(width: f32, voters: usize) -> f32 {
    (width / voters.max(1) as f32).min(WIDEST)
}

/// How a vote is going.
pub(crate) struct Ballot<'a, Message> {
    /// Everybody who can vote: first those who agree, then the undecided ones, and those
    /// who disagree.
    voters: Vec<(Stand, Element<'a, Message>)>,
    /// How many have to agree. Nothing once it is decided.
    needed: Option<usize>,
    rtl: bool,
    line: Color,
    ink: Color,
    muted: Color,
    faint: Color,
}

impl<'a, Message> Ballot<'a, Message> {
    pub(crate) fn new(
        ui: &Ui,
        voters: Vec<(Stand, Element<'a, Message>)>,
        needed: Option<usize>,
    ) -> Self {
        Self {
            voters,
            needed,
            rtl: ui.rtl(),
            line: ui.colors.line,
            ink: ui.colors.ink,
            muted: ui.colors.muted,
            faint: ui.colors.faint,
        }
    }

    fn count(&self, stand: Stand) -> f32 {
        let same = self.voters.iter().filter(|(own, _)| *own == stand);
        same.count() as f32
    }
}

struct State {
    /// How many people the solid part has room for, and the one from the other end.
    agree: Spring,
    disagree: Spring,
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Ballot<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            agree: Spring::at(self.count(Stand::Agrees), GLIDE),
            disagree: Spring::at(self.count(Stand::Disagrees), GLIDE),
            pace: Pace::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.voters.iter().map(|(_, who)| Tree::new(who)).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let voters: Vec<&Element<'_, Message>> = self.voters.iter().map(|(_, who)| who).collect();
        tree.diff_children(&voters);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let count = self.voters.len();
        let cell = cell(limits.max().width, count);
        let width = cell * count as f32;
        let mut height = STAND + MARK;
        let room = if cell < NARROWEST {
            Size::ZERO
        } else {
            Size::new(cell, f32::INFINITY)
        };
        let voters = self.voters.iter_mut().zip(&mut tree.children);
        let nodes = voters.zip(0..).map(|(((stand, who), tree), index)| {
            let limits = Limits::new(Size::ZERO, room);
            let node = who.as_widget_mut().layout(tree, renderer, &limits);
            let size = node.size();
            let x = index as f32 * cell + (cell - size.width) / 2.0;
            let x = if self.rtl { width - x - size.width } else { x };
            let y = if *stand == Stand::Disagrees {
                height = height.max(STAND + BELOW + size.height);
                STAND + BELOW
            } else {
                STAND - WIDTH - 1.5 - size.height
            };
            node.move_to(Point::new(x, y))
        });
        let nodes = nodes.collect();
        Node::with_children(Size::new(width, height), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let voters = self.voters.iter_mut().zip(&mut tree.children);
        for (((_, who), tree), layout) in voters.zip(layout.children()) {
            who.as_widget_mut()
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
        let voters = self.voters.iter_mut().zip(&mut tree.children);
        for (((_, who), tree), layout) in voters.zip(layout.children()) {
            who.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let (agree, disagree) = (self.count(Stand::Agrees), self.count(Stand::Disagrees));
            let state = tree.state.downcast_mut::<State>();
            state.agree.aim(agree);
            state.disagree.aim(disagree);
            if state.agree.is_moving() || state.disagree.is_moving() {
                let seconds = state.pace.tick(*now);
                state.agree.step(seconds);
                state.disagree.step(seconds);
                shell.request_redraw();
            } else {
                state.pace.rest();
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
        let voters = self.voters.iter().zip(&tree.children);
        voters
            .zip(layout.children())
            .map(|(((_, who), tree), layout)| {
                who.as_widget()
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
        let bounds = layout.bounds();
        let cell = bounds.width / self.voters.len().max(1) as f32;
        let y = bounds.y + STAND;
        let place = |x: f32, y: f32| {
            let x = if self.rtl { bounds.width - x } else { x };
            Point::new(bounds.x + x, y)
        };
        let mut pen = Pen::new();
        let mut line = |from: f32, to: f32, width: f32, color| {
            let (from, to) = (from + width / 2.0, to - width / 2.0);
            if to > from {
                let path = Path::through(&[place(from, y), place(to, y)], 0.0);
                pen.line(&path, width, color);
            }
        };
        let state = tree.state.downcast_ref::<State>();
        let agree = state.agree.value() * cell;
        let disagree = bounds.width - state.disagree.value() * cell;
        line(0.0, agree - GAP, WIDTH, self.line);
        line(agree + GAP, disagree - GAP, THIN, self.faint);
        line(disagree + GAP, bounds.width, THIN, self.muted);
        if let Some(needed) = self.needed {
            let x = needed as f32 * cell;
            let mark = Path::through(&[place(x, y - MARK), place(x, y + MARK)], 0.0);
            pen.line(&mark, THIN, self.ink);
        }
        pen.finish(renderer, *viewport);
        if cell < NARROWEST {
            return;
        }
        let voters = self.voters.iter().zip(&tree.children);
        for (((_, who), tree), layout) in voters.zip(layout.children()) {
            who.as_widget()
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
        let voters = self.voters.iter_mut().zip(&mut tree.children);
        let overlays = voters.zip(layout.children());
        let overlays = overlays.filter_map(|(((_, who), tree), layout)| {
            who.as_widget_mut()
                .overlay(tree, layout, renderer, viewport, translation)
        });
        let overlays: Vec<_> = overlays.collect();
        (!overlays.is_empty()).then(|| overlay::Group::with_children(overlays).overlay())
    }
}

impl<'a, Message: 'a> From<Ballot<'a, Message>> for Element<'a, Message> {
    fn from(ballot: Ballot<'a, Message>) -> Self {
        Self::new(ballot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_groups_still_fit() {
        assert!((cell(600.0, 5) - WIDEST).abs() < f32::EPSILON);
        assert!(cell(600.0, 100) * 100.0 <= 600.0);
        assert!(cell(300.0, 100) < NARROWEST);
    }
}
