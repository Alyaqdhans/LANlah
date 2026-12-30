//! The place to write at, which stands on the lower part of the line.
//!
//! Controls unfold above the text for whoever wants them. For something long, the whole
//! desk grows and pushes the conversation out of sight. What has been written is shown there
//! the way others are going to see it. Every other line makes it a little higher, and the
//! conversation glides out of its way.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::motion::{Pace, Spring, UNROLL};
use super::theme::Colors;
use super::{Element, gap};
use crate::render::Renderer;

/// From this width on, the result is next to the text instead of above it.
const WIDE: f32 = 860.0;
/// Room between the text and what is next to it.
const GAP: f32 = 8.0;
/// How far the controls reach out on both sides, so that their pictures begin and end where
/// everything else does.
const HANG: f32 = 8.0;
/// Room between the text and the result.
const APART: f32 = 28.0;
/// Room above the controls when nothing else is there.
const HEAD: f32 = 10.0;
/// How much of the desk the text gets if the result is above it.
const SHARE: f32 = 0.48;
/// How long it takes to become one line higher, in seconds.
const RISE: f32 = 0.16;

/// The parts of a desk, in the order in which they are drawn.
#[derive(Clone, Copy)]
enum Part {
    Note,
    Controls,
    Field,
    Buttons,
    Result,
}

/// A place to write at.
pub(crate) struct Desk<'a, Message> {
    parts: [Element<'a, Message>; 5],
    is_unfolded: bool,
    is_large: bool,
    /// Height that belongs to somebody below.
    below: f32,
    rtl: bool,
    sheet: Color,
    faint: Color,
    key: u64,
}

impl<'a, Message: 'a> Desk<'a, Message> {
    /// Puts `buttons` next to the end of `field`.
    pub(crate) fn new(
        field: impl Into<Element<'a, Message>>,
        buttons: impl Into<Element<'a, Message>>,
        rtl: bool,
        colors: &Colors,
    ) -> Self {
        Self {
            parts: [gap(), gap(), field.into(), buttons.into(), gap()],
            is_unfolded: false,
            is_large: false,
            below: 0.0,
            rtl,
            sheet: colors.sheet,
            faint: colors.faint,
            key: 0,
        }
    }

    /// Says what it belongs to. It has its height at once when that is something else.
    pub(crate) const fn key(mut self, key: u64) -> Self {
        self.key = key;
        self
    }

    /// Says something above everything else.
    pub(crate) fn note(mut self, note: impl Into<Element<'a, Message>>) -> Self {
        self.parts[Part::Note as usize] = note.into();
        self
    }

    /// Controls for the text, which are only there while they are unfolded.
    pub(crate) fn controls(
        mut self,
        controls: impl Into<Element<'a, Message>>,
        is_unfolded: bool,
    ) -> Self {
        self.parts[Part::Controls as usize] = controls.into();
        self.is_unfolded = is_unfolded;
        self
    }

    /// Takes all the room there is, except for some below, and shows what comes out of it.
    pub(crate) fn large(mut self, result: Option<Element<'a, Message>>, below: f32) -> Self {
        self.is_large = result.is_some();
        self.below = below;
        if let Some(result) = result {
            self.parts[Part::Result as usize] = result;
        }
        self
    }
}

struct State {
    /// How much of the controls is unfolded.
    unfolded: Spring,
    /// How large it is, from its usual size to all the room there is.
    grown: Spring,
    /// How high it is, for a width and whatever it belongs to.
    height: Spring,
    /// Whether the application has said something new about it since it was laid out.
    is_told: bool,
    width: f32,
    key: u64,
    pace: Pace,
    /// The usual height of the text, while it is larger.
    usual: f32,
    /// Where the text and the result meet.
    border: Option<Rectangle>,
}

/// Blends two lengths.
fn between(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

impl<Message> Widget<Message, Theme, Renderer> for Desk<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let at = |is_so: bool| Spring::at(if is_so { 1.0 } else { 0.0 }, UNROLL);
        tree::State::new(State {
            unfolded: at(self.is_unfolded),
            grown: at(self.is_large),
            height: Spring::at(0.0, RISE),
            is_told: false,
            width: 0.0,
            key: self.key,
            pace: Pace::default(),
            usual: 0.0,
            border: None,
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.state.downcast_mut::<State>().is_told = true;
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let state = tree.state.downcast_mut::<State>();
        let (unfolded, grown) = (state.unfolded.value(), state.grown.value());
        let width = limits.max().width;
        let room = (limits.max().height - self.below).max(0.0);
        let trees = &mut tree.children;
        let mut arrange = |part: Part, least: Size, most: Size| {
            let limits = Limits::new(least, most.max(Size::ZERO));
            let widget = self.parts[part as usize].as_widget_mut();
            widget.layout(&mut trees[part as usize], renderer, &limits)
        };
        let within = |width: f32| Size::new(width, f32::INFINITY);

        let is_beside = width >= WIDE;
        let half = (width - APART) / 2.0;
        // The text makes room for the result while that comes in.
        let column = if is_beside {
            between(width, half, grown)
        } else {
            width
        };
        let buttons = arrange(Part::Buttons, Size::ZERO, within(width));
        let note = arrange(Part::Note, Size::ZERO, within(column));
        let controls = arrange(Part::Controls, Size::ZERO, within(column + 2.0 * HANG));
        let head = if is_beside { HEAD * grown } else { 0.0 };
        let above = head + note.size().height + controls.size().height * unfolded;

        let usual_line = width - buttons.size().width - GAP;
        if !self.is_large {
            let most = Size::new(usual_line, room - above);
            let field = arrange(Part::Field, Size::ZERO, most);
            state.usual = field.size().height.max(buttons.size().height);
        }
        let line = if is_beside {
            between(usual_line, half, grown)
        } else {
            usual_line
        };
        let full = (room - above).max(state.usual);
        let largest = if is_beside { full } else { full * SHARE };
        let field_height = between(state.usual, largest.max(state.usual), grown);
        let whole = between(state.usual, full, grown);
        let size = Size::new(line, field_height);
        let field = arrange(Part::Field, size, size);

        let height = above + whole;
        let is_same = state.key == self.key && (state.width - width).abs() < 0.5;
        // What unfolds has a movement of its own, also in what is said above the text.
        let is_told = std::mem::take(&mut state.is_told) || state.height.is_moving();
        if is_same && is_told && !state.unfolded.is_moving() && !state.grown.is_moving() {
            state.height.aim(height);
        } else {
            state.height.jump(height);
        }
        (state.key, state.width) = (self.key, width);
        // Everything stands on its lower end, so its upper one is covered for a moment.
        let shown = state.height.value().round();
        let lift = shown - height;
        // Whatever is not taken by the text is there for the result.
        let result_size = if is_beside {
            Size::new(half, height - buttons.size().height)
        } else {
            Size::new(width, whole - field_height)
        };
        let result = arrange(Part::Result, Size::ZERO, result_size);
        let top = if is_beside { 0.0 } else { result_size.height };

        let place = |node: Node, start: f32, y: f32| {
            let x = if self.rtl {
                width - start - node.size().width
            } else {
                start
            };
            node.move_to(Point::new(x, y + lift))
        };
        let field_top = height - field_height;
        let rule = if is_beside {
            Rectangle::new(
                Point::new((width / 2.0).round(), lift),
                Size::new(1.0, height - buttons.size().height),
            )
        } else {
            Rectangle::new(Point::new(0.0, top.round() + lift), Size::new(width, 1.0))
        };
        state.border = (grown > 0.0).then_some(rule);
        let end = width - buttons.size().width;
        let result_start = if is_beside { half + APART } else { 0.0 };
        let folded = controls.size().height;
        let nodes = vec![
            place(note, 0.0, top + head),
            // They are uncovered from below, next to the text they are for.
            place(controls, -HANG, field_top - folded),
            place(field, 0.0, field_top),
            place(buttons.clone(), end, height - buttons.size().height),
            place(result, result_start, 0.0),
        ];
        Node::with_children(Size::new(width, shown), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let is_unfolded = tree.state.downcast_ref::<State>().unfolded.value() > 0.5;
        let children = tree.children.iter_mut().zip(layout.children());
        for (index, (part, (tree, layout))) in self.parts.iter_mut().zip(children).enumerate() {
            // Nobody can reach what is still covered.
            if index != Part::Controls as usize || is_unfolded {
                part.as_widget_mut()
                    .operate(tree, layout, renderer, operation);
            }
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
        let state = tree.state.downcast_mut::<State>();
        let wanted = |is_so: bool| if is_so { 1.0 } else { 0.0 };
        // For something long, the controls are always there.
        let unfolded = wanted(self.is_unfolded || self.is_large);
        for (spring, wanted) in [
            (&mut state.unfolded, unfolded),
            (&mut state.grown, wanted(self.is_large)),
        ] {
            if !spring.aims_at(wanted) {
                spring.aim(wanted);
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let all = [&mut state.unfolded, &mut state.grown, &mut state.height];
            if all.iter().any(|spring| spring.is_moving()) {
                let seconds = state.pace.tick(*now);
                // The same picture is prepared once more after that, and has nothing new then.
                if seconds > 0.0 {
                    for spring in all {
                        spring.step(seconds);
                    }
                    shell.invalidate_layout();
                }
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
        let is_unfolded = state.unfolded.value() > 0.5;
        let children = tree.children.iter_mut().zip(layout.children());
        for (index, (part, (tree, layout))) in self.parts.iter_mut().zip(children).enumerate() {
            // Nobody can press what is still covered.
            let is_covered = index == Part::Controls as usize && !is_unfolded;
            let cursor = if is_covered {
                mouse::Cursor::Unavailable
            } else {
                cursor
            };
            part.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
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
        if !cursor.is_over(layout.bounds()) {
            return mouse::Interaction::None;
        }
        let children = tree.children.iter().zip(layout.children());
        let interactions = self.parts.iter().zip(children);
        interactions
            .map(|(part, (tree, layout))| {
                part.as_widget()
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
        let bounds = layout.bounds();
        let draw = |renderer: &mut Renderer| {
            let children = tree.children.iter().zip(layout.children());
            for (index, (part, (tree, layout))) in self.parts.iter().zip(children).enumerate() {
                let is_controls = index == Part::Controls as usize;
                let is_result = index == Part::Result as usize;
                let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
                    part.as_widget()
                        .draw(tree, renderer, theme, style, layout, cursor, viewport);
                };
                if is_controls && state.unfolded.value() < 1.0 {
                    // Only the part that is out already.
                    let area = layout.bounds();
                    let height = area.height * state.unfolded.value();
                    let shown = Rectangle {
                        y: area.y + area.height - height,
                        height,
                        ..area
                    };
                    if let Some(shown) = shown.intersection(viewport).filter(|_| height > 0.5) {
                        renderer.with_layer(shown, |renderer| draw(renderer, &shown));
                    }
                } else if is_result && state.grown.value() < 1.0 {
                    if let Some(shown) = layout.bounds().intersection(viewport) {
                        renderer.with_layer(shown, |renderer| draw(renderer, &shown));
                    }
                } else {
                    draw(renderer, viewport);
                }
            }
        };
        let fill = |renderer: &mut Renderer, bounds: Rectangle, color: Color| {
            let quad = renderer::Quad {
                bounds,
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, color);
        };
        let Some(border) = state.border else {
            if !state.height.is_moving() {
                return draw(renderer);
            }
            // Only what is above it can be covered. What sends the text reaches out of it.
            let clip = Rectangle {
                y: bounds.y,
                height: (viewport.y + viewport.height - bounds.y).max(0.0),
                ..*viewport
            };
            return renderer.with_layer(clip, draw);
        };
        // Whatever is above gets out of the way, but not at once.
        renderer.with_layer(bounds, |renderer| {
            fill(renderer, bounds, self.sheet);
            let border = border + (bounds.position() - Point::ORIGIN);
            fill(
                renderer,
                border,
                self.faint.scale_alpha(0.6 * state.grown.value()),
            );
            draw(renderer);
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
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Desk<'a, Message>> for Element<'a, Message> {
    fn from(desk: Desk<'a, Message>) -> Self {
        Self::new(desk)
    }
}
