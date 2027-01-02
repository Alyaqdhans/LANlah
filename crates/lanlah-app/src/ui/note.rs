//! Short notes, which come out of a line and go back into it.
//!
//! What has happened stands on a line of its own, which is good or bad news. A word about
//! what can be done hangs below the large one.

use std::cell::RefCell;
use std::f32::consts::PI;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::gradient::Linear;
use iced::{Background, Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::motion::{GLIDE, Pace, Spring, UNROLL, gently};
use super::switchboard::Socket;
use super::wire::WIDTH;
use super::{Element, ghosts, opening};
use crate::render::{Afterimage, Renderer};

/// How much of the time belongs to the line, before the note comes out of it.
const FIRST: f32 = 0.3;
/// How far above a note what lies behind it begins to fade.
const VEIL: f32 = 64.0;

/// Content on a line of its own, or below another one.
pub(crate) struct Note<'a, Message> {
    content: Element<'a, Message>,
    /// What is behind it, and its line.
    own: Option<(Color, Color)>,
    /// The colour of the page, if there is something on it that one could read through the note.
    veil: Option<Color>,
    /// Knows whether the line is broken, if the note says something about that.
    socket: Option<Socket>,
    rtl: bool,
}

impl<'a, Message> Note<'a, Message> {
    /// `rtl` is the direction of the interface.
    pub(crate) fn new(
        content: impl Into<Element<'a, Message>>,
        fill: Color,
        line: Color,
        rtl: bool,
    ) -> Self {
        Self {
            content: content.into(),
            own: Some((fill, line)),
            veil: None,
            socket: None,
            rtl,
        }
    }

    /// Hangs below a line that is there already.
    pub(crate) fn hanging(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
            own: None,
            veil: None,
            socket: None,
            rtl: false,
        }
    }

    /// Lets whatever is behind it fade into the page, or nobody could read either of them.
    pub(crate) const fn veiled(mut self, sheet: Color, rtl: bool) -> Self {
        self.veil = Some(sheet);
        self.rtl = rtl;
        self
    }

    /// Only comes when the line that it hangs below breaks.
    pub(crate) fn about_gap(mut self, socket: Socket) -> Self {
        self.socket = Some(socket);
        self
    }

    /// How high its own line is.
    const fn line_height(&self) -> f32 {
        if self.own.is_some() { WIDTH } else { 0.0 }
    }
}

struct State {
    /// How much of it is there.
    share: Spring,
    /// Where it was the last time, and how far it still is from where it belongs.
    y: Option<f32>,
    lift: Spring,
    pace: Pace,
    /// Whether it belongs to a page, which takes it along when it goes.
    is_kept: bool,
    /// What it looked like the last time.
    seen: RefCell<Option<(Sheet, Afterimage)>>,
}

impl Drop for State {
    fn drop(&mut self) {
        if self.is_kept && opening::is_on() {
            return;
        }
        if let Some((sheet, image)) = self.seen.take() {
            ghosts::leave(self.share.value(), move |renderer, viewport, share| {
                sheet.draw(renderer, viewport, share, |renderer, clip| {
                    renderer.recall(&image, clip);
                });
            });
        }
    }
}

/// The note without what it says.
#[derive(Clone, Copy, Debug)]
struct Sheet {
    area: Rectangle,
    own: Option<(Color, Color)>,
    veil: Option<Color>,
    rtl: bool,
}

impl Sheet {
    fn draw(
        &self,
        renderer: &mut Renderer,
        viewport: &Rectangle,
        share: f32,
        content: impl FnOnce(&mut Renderer, &Rectangle),
    ) {
        if let Some(color) = self.veil {
            self.draw_veil(renderer, viewport, color.scale_alpha(share.clamp(0.0, 1.0)));
        }
        let Some((fill, line_color)) = self.own else {
            // It comes down from above.
            let shift = Vector::new(0.0, (self.area.height * (share - 1.0)).round());
            if let Some(clip) = self.area.intersection(viewport) {
                renderer.with_layer(clip, |renderer| {
                    renderer.with_translation(shift, |renderer| {
                        content(renderer, &(clip - shift));
                    });
                });
            }
            return;
        };
        // First there is a line, and then something comes out of it.
        let width = self.area.width * (share / FIRST).clamp(0.0, 1.0);
        let out = ((share - FIRST) / (1.0 - FIRST)).clamp(0.0, 1.0);
        let bottom = self.area.y + self.area.height;
        let line = renderer::Quad {
            bounds: Rectangle {
                x: if self.rtl {
                    self.area.x
                } else {
                    self.area.x + self.area.width - width
                },
                y: bottom - WIDTH,
                width,
                height: WIDTH,
            },
            ..renderer::Quad::default()
        };
        renderer.fill_quad(line, line_color);
        let above = Rectangle {
            height: self.area.height - WIDTH,
            ..self.area
        };
        let shift = Vector::new(0.0, (above.height * (1.0 - out)).round());
        let Some(clip) = above.intersection(viewport).filter(|_| out > 0.0) else {
            return;
        };
        renderer.with_layer(clip, |renderer| {
            renderer.with_translation(shift, |renderer| {
                let sheet = renderer::Quad {
                    bounds: above,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(sheet, fill);
                content(renderer, &(clip - shift));
            });
        });
    }

    /// It begins above the note, and nothing is left where the words are. From there, it goes to
    /// the lower edge of the window and to the side where reading ends.
    fn draw_veil(&self, renderer: &mut Renderer, viewport: &Rectangle, color: Color) {
        let (left, right) = if self.rtl {
            (viewport.x, self.area.x + self.area.width)
        } else {
            (self.area.x, viewport.x + viewport.width)
        };
        let top = self.area.y - VEIL;
        let bounds = Rectangle {
            x: left,
            y: top,
            width: right - left,
            height: viewport.y + viewport.height - top,
        };
        let words = (VEIL / bounds.height.max(1.0)).min(1.0);
        // It sets off gently and arrives gently, or one would see where it begins.
        let steps = [0.0, 0.25, 0.5, 0.75, 1.0];
        let fade = steps.iter().fold(Linear::new(PI), |fade, step| {
            fade.add_stop(words * step, color.scale_alpha(gently(*step)))
        });
        let quad = renderer::Quad {
            bounds,
            ..renderer::Quad::default()
        };
        renderer.fill_quad(quad, Background::Gradient(fade.into()));
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Note<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let mut share = Spring::at(0.0, UNROLL);
        if self.socket.is_none() {
            share.aim(1.0);
        }
        tree::State::new(State {
            share,
            y: None,
            lift: Spring::at(0.0, GLIDE),
            pace: Pace::default(),
            is_kept: self.socket.is_some(),
            seen: RefCell::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, &limits.loose());
        let size = node.size() + Size::new(0.0, self.line_height());
        Node::with_children(size, vec![node.move_to(Point::ORIGIN)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout.child(0), renderer, operation);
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.child(0),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        // When another one comes or goes, it makes room.
        let y = layout.bounds().y;
        if let Some(before) = state.y.replace(y)
            && (before - y).abs() > 0.5
        {
            state.lift.displace(before - y);
        }
        if let Some(socket) = &self.socket {
            if let Some(is_open) = socket.is_open() {
                state.share.aim(if is_open { 1.0 } else { 0.0 });
            } else if state.share.value() <= 0.0 {
                // The line hears of everything later than this.
                shell.request_redraw();
            }
        }
        if state.share.is_moving() || state.lift.is_moving() {
            let seconds = state.pace.tick(*now);
            state.share.step(seconds);
            state.lift.step(seconds);
            shell.request_redraw();
        } else {
            state.pace.rest();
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
        let content = self.content.as_widget();
        let layout = layout.child(0);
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
        let sheet = Sheet {
            area: layout.bounds(),
            own: self.own,
            veil: self.veil,
            rtl: self.rtl,
        };
        let lift = Vector::new(0.0, state.lift.value().round());
        let viewport = *viewport - lift;
        let mut image = Afterimage::default();
        renderer.with_translation(lift, |renderer| {
            let share = state.share.value();
            sheet.draw(renderer, &viewport, share, |renderer, clip| {
                image = renderer.remember(|renderer| {
                    self.content.as_widget().draw(
                        &tree.children[0],
                        renderer,
                        theme,
                        style,
                        layout.child(0),
                        cursor,
                        clip,
                    );
                });
            });
        });
        state.seen.replace(Some((sheet, image)));
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Note<'a, Message>> for Element<'a, Message> {
    fn from(note: Note<'a, Message>) -> Self {
        Self::new(note)
    }
}
