//! Describes what a plugin shows.

use crate::bindings::lanlah::plugin::parts::{
    Bar, Board, Button, Choice, Field, Part, Picture, Square, Switch, Table, Text, Tick, Tone, View,
};

/// What a plugin shows, part by part. LANlah draws it, so that it looks like everything else in both
/// text directions, light and dark.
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
    /// The parts that are below each other right now, by their number.
    places: Vec<u32>,
}

impl Drawing {
    /// An empty drawing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds any part, for the ones without a shorter method.
    #[must_use]
    pub fn part(mut self, part: Part) -> Self {
        self.places.push(self.parts.len() as u32);
        self.parts.push(part);
        self
    }

    /// A heading.
    #[must_use]
    pub fn heading(self, text: impl Into<String>) -> Self {
        self.part(Part::Heading(text.into()))
    }

    /// A text with a certain tone.
    #[must_use]
    pub fn say(self, tone: Tone, text: impl Into<String>) -> Self {
        let text = text.into();
        self.part(Part::Text(Text { text, tone }))
    }

    /// A text.
    #[must_use]
    pub fn text(self, text: impl Into<String>) -> Self {
        self.say(Tone::Plain, text)
    }

    /// A less important text, for example an explanation.
    #[must_use]
    pub fn quiet(self, text: impl Into<String>) -> Self {
        self.say(Tone::Quiet, text)
    }

    /// A text with the same Markdown as in messages.
    #[must_use]
    pub fn markdown(self, text: impl Into<String>) -> Self {
        self.part(Part::Markdown(text.into()))
    }

    /// A button. [`act`](crate::Plugin::act) gets its name, or [`press`](crate::Plugin::press) if
    /// it's on a card.
    #[must_use]
    pub fn button(self, name: impl Into<String>, label: impl Into<String>) -> Self {
        self.any_button(name.into(), label.into(), false, true)
    }

    /// The main button, for the next step. There can only be one.
    #[must_use]
    pub fn main_button(self, name: impl Into<String>, label: impl Into<String>) -> Self {
        self.any_button(name.into(), label.into(), true, true)
    }

    /// A button that can't be pressed right now.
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

    /// A text field. `act` gets the text once the user is done.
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

    /// A text field that hides its content, for example for a password.
    #[must_use]
    pub fn secret(self, name: impl Into<String>, label: impl Into<String>) -> Self {
        self.part(Part::Field(Field {
            name: name.into(),
            label: label.into(),
            value: String::new(),
            is_secret: true,
        }))
    }

    /// A switch. `act` gets `true` or `false`.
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

    /// One of several options. Each has the word that `act` gets, and its label.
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

    /// A checkbox, and the people who have ticked it.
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

    /// A progress bar, from 0 to 1.
    #[must_use]
    pub fn bar(self, label: impl Into<String>, share: f32) -> Self {
        let label = label.into();
        self.part(Part::Bar(Bar { label, share }))
    }

    /// Squares next to each other. `press` gets the number of the square, starting at 0.
    #[must_use]
    pub fn board(self, name: impl Into<String>, columns: u32, squares: Vec<Square>) -> Self {
        let name = name.into();
        self.part(Part::Board(Board {
            name,
            columns,
            squares,
        }))
    }

    /// Rows of text with a header.
    #[must_use]
    pub fn table(self, head: Vec<String>, rows: Vec<Vec<String>>) -> Self {
        self.part(Part::Table(Table { head, rows }))
    }

    /// A picture as PNG, JPEG, WebP, AVIF or JPEG XL, with a description.
    #[must_use]
    pub fn picture(self, data: Vec<u8>, about: impl Into<String>) -> Self {
        let about = about.into();
        self.part(Part::Picture(Picture { data, about }))
    }

    /// A person, under the name the user knows them by.
    #[must_use]
    pub fn person(self, id: impl Into<String>) -> Self {
        self.part(Part::Person(id.into()))
    }

    /// Several people.
    #[must_use]
    pub fn people(self, ids: Vec<String>) -> Self {
        self.part(Part::People(ids))
    }

    /// Some extra space.
    #[must_use]
    pub fn gap(self) -> Self {
        self.part(Part::Gap)
    }

    /// Parts next to each other.
    #[must_use]
    pub fn row(self, inside: impl FnOnce(Self) -> Self) -> Self {
        self.group(inside, Part::Row)
    }

    /// Parts below each other, for example as one side of a row.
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

    /// Draws something for each item.
    #[must_use]
    pub fn each<T>(
        self,
        all: impl IntoIterator<Item = T>,
        draw: impl FnMut(Self, T) -> Self,
    ) -> Self {
        all.into_iter().fold(self, draw)
    }

    /// Only draws something if a condition is true.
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
