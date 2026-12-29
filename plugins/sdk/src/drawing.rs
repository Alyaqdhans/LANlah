//! Describes what a plugin shows.

use crate::bindings::lanlah::plugin::parts::{
    Bar, Board, Button, Choice, Field, Part, Picture, Square, Switch, Table, Text, Tick, Tone, View,
};

/// What a plugin shows, part by part. LANlah draws it, so it looks like everything else, in both
/// directions, light and dark.
///
/// ```
/// use lanlah_plugin::Drawing;
///
/// let score = 3;
/// let panel = Drawing::new()
///     .heading("Dice")
///     .text(format!("You have rolled {score} times"))
///     .row(|row| row.main_button("roll", "Roll").button("clear", "Start again"));
/// ```
#[derive(Debug, Default)]
pub struct Drawing {
    parts: Vec<Part>,
    /// What stands below each other at the moment, by the number of the part.
    places: Vec<u32>,
}

impl Drawing {
    /// Nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Any part, if there is no shorter way for it.
    #[must_use]
    pub fn part(mut self, part: Part) -> Self {
        self.places.push(self.parts.len() as u32);
        self.parts.push(part);
        self
    }

    /// A title.
    #[must_use]
    pub fn heading(self, text: impl Into<String>) -> Self {
        self.part(Part::Heading(text.into()))
    }

    /// Words, said in a certain way.
    #[must_use]
    pub fn say(self, tone: Tone, text: impl Into<String>) -> Self {
        let text = text.into();
        self.part(Part::Text(Text { text, tone }))
    }

    /// Words.
    #[must_use]
    pub fn text(self, text: impl Into<String>) -> Self {
        self.say(Tone::Plain, text)
    }

    /// Words in passing, for instance an explanation.
    #[must_use]
    pub fn quiet(self, text: impl Into<String>) -> Self {
        self.say(Tone::Quiet, text)
    }

    /// Words with the same Markdown as in messages.
    #[must_use]
    pub fn markdown(self, text: impl Into<String>) -> Self {
        self.part(Part::Markdown(text.into()))
    }

    /// Something to press. Its name comes back in [`act`](crate::Plugin::act), or in
    /// [`press`](crate::Plugin::press) if it stands on a card.
    #[must_use]
    pub fn button(self, name: impl Into<String>, label: impl Into<String>) -> Self {
        self.any_button(name.into(), label.into(), false, true)
    }

    /// The one thing to do next. There is only one of them.
    #[must_use]
    pub fn main_button(self, name: impl Into<String>, label: impl Into<String>) -> Self {
        self.any_button(name.into(), label.into(), true, true)
    }

    /// Something that could be pressed, but not now.
    #[must_use]
    pub fn idle_button(self, label: impl Into<String>) -> Self {
        self.any_button("idle".to_owned(), label.into(), false, false)
    }

    fn any_button(self, name: String, label: String, is_main: bool, is_possible: bool) -> Self {
        self.part(Part::Button(Button {
            name,
            label,
            is_main,
            is_possible,
        }))
    }

    /// A line to write on. What was written comes back once the user is done.
    #[must_use]
    pub fn field(
        self,
        name: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        self.part(Part::Field(Field {
            name: name.into(),
            label: label.into(),
            value: value.into(),
            is_secret: false,
        }))
    }

    /// A line for something that nobody else should be able to read, such as a key.
    #[must_use]
    pub fn secret(self, name: impl Into<String>, label: impl Into<String>) -> Self {
        self.part(Part::Field(Field {
            name: name.into(),
            label: label.into(),
            value: String::new(),
            is_secret: true,
        }))
    }

    /// Something that is on or off. What comes back is `true` or `false`.
    #[must_use]
    pub fn switch(
        self,
        name: impl Into<String>,
        label: impl Into<String>,
        about: impl Into<String>,
        is_on: bool,
    ) -> Self {
        self.part(Part::Switch(Switch {
            name: name.into(),
            label: label.into(),
            about: about.into(),
            is_on,
        }))
    }

    /// One out of several: what comes back, and what it is called.
    #[must_use]
    pub fn choice<A: Into<String>, B: Into<String>>(
        self,
        name: impl Into<String>,
        label: impl Into<String>,
        options: impl IntoIterator<Item = (A, B)>,
        chosen: Option<&str>,
    ) -> Self {
        let options = options.into_iter().map(|(a, b)| (a.into(), b.into()));
        self.part(Part::Choice(Choice {
            name: name.into(),
            label: label.into(),
            options: options.collect(),
            chosen: chosen.map(str::to_owned),
        }))
    }

    /// Something to tick, and who has done so.
    #[must_use]
    pub fn tick(
        self,
        name: impl Into<String>,
        label: impl Into<String>,
        is_done: bool,
        by: Vec<String>,
    ) -> Self {
        self.part(Part::Tick(Tick {
            name: name.into(),
            label: label.into(),
            is_done,
            by,
        }))
    }

    /// How far something is, from 0 to 1.
    #[must_use]
    pub fn bar(self, label: impl Into<String>, share: f32) -> Self {
        let label = label.into();
        self.part(Part::Bar(Bar { label, share }))
    }

    /// Squares next to each other. What comes back is the number of a square.
    #[must_use]
    pub fn board(self, name: impl Into<String>, columns: u32, squares: Vec<Square>) -> Self {
        let name = name.into();
        self.part(Part::Board(Board {
            name,
            columns,
            squares,
        }))
    }

    /// Rows of words below a head.
    #[must_use]
    pub fn table(self, head: Vec<String>, rows: Vec<Vec<String>>) -> Self {
        self.part(Part::Table(Table { head, rows }))
    }

    /// A picture as PNG, JPEG, WebP, AVIF or JPEG XL, and what it shows.
    #[must_use]
    pub fn picture(self, data: Vec<u8>, about: impl Into<String>) -> Self {
        let about = about.into();
        self.part(Part::Picture(Picture { data, about }))
    }

    /// Somebody, with what the user calls them.
    #[must_use]
    pub fn person(self, id: impl Into<String>) -> Self {
        self.part(Part::Person(id.into()))
    }

    /// Several of them.
    #[must_use]
    pub fn people(self, ids: Vec<String>) -> Self {
        self.part(Part::People(ids))
    }

    /// Some more room.
    #[must_use]
    pub fn gap(self) -> Self {
        self.part(Part::Gap)
    }

    /// Parts next to each other.
    #[must_use]
    pub fn row(self, inside: impl FnOnce(Self) -> Self) -> Self {
        self.group(inside, Part::Row)
    }

    /// Parts below each other, for instance as one side of a row.
    #[must_use]
    pub fn column(self, inside: impl FnOnce(Self) -> Self) -> Self {
        self.group(inside, Part::Column)
    }

    fn group(mut self, inside: impl FnOnce(Self) -> Self, kind: fn(Vec<u32>) -> Part) -> Self {
        let before = std::mem::take(&mut self.places);
        let mut drawing = inside(self);
        let inside = std::mem::replace(&mut drawing.places, before);
        drawing.part(kind(inside))
    }

    /// Draws something for each of these.
    #[must_use]
    pub fn each<T>(
        self,
        all: impl IntoIterator<Item = T>,
        mut draw: impl FnMut(Self, T) -> Self,
    ) -> Self {
        all.into_iter().fold(self, |drawing, one| draw(drawing, one))
    }

    /// Draws something only if that is so.
    #[must_use]
    pub fn when(self, is_so: bool, draw: impl FnOnce(Self) -> Self) -> Self {
        if is_so { draw(self) } else { self }
    }
}

impl From<Drawing> for View {
    fn from(drawing: Drawing) -> Self {
        Self {
            parts: drawing.parts,
            top: drawing.places,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_know_what_stands_in_them() {
        let drawing = Drawing::new()
            .heading("a")
            .row(|row| {
                row.text("b")
                    .column(|column| column.each(["c", "d"], Drawing::text))
            })
            .when(false, |drawing| drawing.text("never"))
            .gap();
        let view = View::from(drawing);
        assert_eq!(view.top, [0, 5, 6]);
        assert!(matches!(&view.parts[5], Part::Row(inside) if inside[..] == [1, 4]));
        assert!(matches!(&view.parts[4], Part::Column(inside) if inside[..] == [2, 3]));
    }
}
