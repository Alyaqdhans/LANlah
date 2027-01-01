//! The way home from a chat, and from there into one.
//!
//! It is the entrance of LANlah once more, for everything next to the list and a lot quicker: what
//! was there goes back into its line, and the next page comes out of its own. Nobody has to wait
//! for any of that. The new page works from the first moment, and whoever goes on in the middle of
//! it sees everything go on from where it is.

use std::cell::RefCell;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Rectangle, Size, Theme, Vector};

use super::switchboard::Socket;
use super::wire::WIDTH;
use super::{Element, ghosts, opening};
use crate::render::{Afterimage, Renderer};

/// How long the last page takes to go, in seconds.
const SINK: f32 = 0.2;

/// What is next to the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Home,
    Chat,
}

/// A page that stands on its line.
pub(crate) struct Scene<'a, Message> {
    content: Element<'a, Message>,
    act: Act,
    socket: Socket,
}

impl<'a, Message> Scene<'a, Message> {
    /// `socket` knows where the line of the page is.
    pub(crate) fn new(act: Act, content: impl Into<Element<'a, Message>>, socket: Socket) -> Self {
        Self {
            content: content.into(),
            act,
            socket,
        }
    }
}

struct State {
    act: Act,
    /// What the page looked like the last time.
    seen: RefCell<Option<Seen>>,
}

struct Seen {
    area: Rectangle,
    /// The heights of its lines, the highest one first.
    floors: Vec<f32>,
    image: Afterimage,
}

/// A part of a page that goes into a line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sheet {
    /// Where it can be seen, which is on its side of the line.
    clip: Rectangle,
    /// How far it goes until nothing is left of it. Below zero, that is up.
    way: f32,
}

/// Divides a page at its lines. Whatever stands on one goes down, and what hangs below the last one
/// goes up.
fn sheets(area: Rectangle, floors: &[f32]) -> Vec<Sheet> {
    let end = area.y + area.height;
    let mut top = area.y;
    let mut sheets = Vec::with_capacity(floors.len() + 1);
    for floor in floors.iter().filter(|floor| (area.y..end).contains(floor)) {
        let height = (floor - WIDTH / 2.0 - top).max(0.0);
        let clip = Rectangle {
            y: top,
            height,
            ..area
        };
        sheets.push(Sheet { clip, way: height });
        top = floor + WIDTH / 2.0;
    }
    let height = (end - top).max(0.0);
    let clip = Rectangle {
        y: top,
        height,
        ..area
    };
    sheets.push(Sheet { clip, way: -height });
    sheets
}

impl Seen {
    /// Lets all of it go back into its lines.
    fn leave(self) {
        let sheets = sheets(self.area, &self.floors);
        ghosts::leave_within(SINK, 1.0, move |renderer, viewport, share| {
            for sheet in &sheets {
                let Some(clip) = sheet.clip.intersection(viewport) else {
                    continue;
                };
                let shift = Vector::new(0.0, (sheet.way * (1.0 - share)).round());
                renderer.with_layer(clip, |renderer| {
                    renderer.with_translation(shift, |renderer| {
                        renderer.recall(&self.image, &(clip - shift));
                    });
                });
            }
        });
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Scene<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            act: self.act,
            seen: RefCell::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if std::mem::replace(&mut state.act, self.act) == self.act {
            tree.diff_children(std::slice::from_ref(&self.content));
            return;
        }
        if let Some(seen) = state.seen.take()
            && opening::turn()
        {
            seen.leave();
        }
        // Nothing in it is the same as in the last one, even if it looks like that.
        tree.children = self.children();
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, limits);
        Node::with_children(node.size(), vec![node])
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
        let image = renderer.remember(|renderer| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout.child(0),
                cursor,
                viewport,
            );
        });
        let area = layout.bounds();
        let seen = Seen {
            area,
            floors: self.socket.floors(area),
            image,
        };
        let state = tree.state.downcast_ref::<State>();
        state.seen.replace(Some(seen));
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

impl<'a, Message: 'a> From<Scene<'a, Message>> for Element<'a, Message> {
    fn from(scene: Scene<'a, Message>) -> Self {
        Self::new(scene)
    }
}

#[cfg(test)]
mod tests {
    use iced::Point;

    use super::*;

    #[test]
    fn everything_goes_into_the_line_it_belongs_to() {
        let area = Rectangle::new(Point::new(300.0, 0.0), Size::new(700.0, 700.0));
        // A chat stands on the line on which one writes.
        let [above, below] = sheets(area, &[660.0])[..] else {
            panic!("there is one line");
        };
        assert!((above.way - 658.5).abs() < 2.0 && (above.way - above.clip.height).abs() < 0.01);
        assert!(below.way < 0.0 && below.clip.y > 660.0);
        assert!((below.clip.y + below.clip.height - 700.0).abs() < 0.01);
        // At home, every row of people has one. Nothing is seen twice, and nothing is left out.
        let rows = sheets(area, &[200.0, 400.0]);
        assert_eq!(rows.len(), 3);
        for pair in rows.windows(2) {
            let end = pair[0].clip.y + pair[0].clip.height;
            assert!((pair[1].clip.y - end - WIDTH).abs() < 0.01);
        }
        // A row that is out of sight does not matter.
        assert_eq!(sheets(area, &[200.0, 900.0]).len(), 2);
        assert_eq!(sheets(area, &[])[0].way, -700.0);
    }
}
