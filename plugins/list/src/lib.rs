//! A list that everybody in a conversation can tick and add to.
//!
//! The card has the title and what stood on the list at first, one below the other. A step is
//! either `+` and something new, `x` and the number of something that is done, or `o` and the
//! number of something that is not done after all.

use lanlah_plugin::*;

/// Most things on a list, and the longest one, in characters.
const MOST: usize = 60;
const LONGEST: usize = 120;

/// Cuts something down to a single short line.
fn short(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(LONGEST).collect()
}

/// Understands `Shopping: milk, bread`, also with the comma of Arabic, and one thing per line.
fn read(text: &str) -> (String, Vec<String>) {
    let (title, rest) = text.split_once(':').unwrap_or(("", text));
    let things = rest.split([',', '،', '\n']).map(short);
    let things = things.filter(|thing| !thing.is_empty());
    (short(title), things.take(MOST).collect())
}

/// Something on the list.
#[derive(Debug, PartialEq, Eq)]
struct Thing<'a> {
    text: &'a str,
    /// Who has done it.
    by: Option<&'a str>,
}

/// What stands on a card now.
fn things(card: &Dealt) -> (&str, Vec<Thing<'_>>) {
    let text = std::str::from_utf8(&card.card.data).unwrap_or_default();
    let mut lines = text.lines();
    let title = lines.next().unwrap_or_default();
    let mut things: Vec<_> = lines.map(|text| Thing { text, by: None }).collect();
    for step in &card.steps {
        let Ok(text) = std::str::from_utf8(&step.data) else {
            continue;
        };
        let Some((what, about)) = text.split_at_checked(1) else {
            continue;
        };
        if what == "+" {
            let is_fine = !about.is_empty() && !about.contains('\n') && things.len() < MOST;
            if is_fine && about.chars().count() <= LONGEST {
                things.push(Thing {
                    text: about,
                    by: None,
                });
            }
        } else if let Some(thing) = about.parse().ok().and_then(|n: usize| things.get_mut(n)) {
            match what {
                // Whoever was first has done it.
                "x" if thing.by.is_none() => thing.by = Some(&step.by),
                "o" => thing.by = None,
                _ => {}
            }
        }
    }
    (title, things)
}

#[derive(Default)]
struct Lists {
    /// What the user is about to write.
    title: String,
    text: String,
}

impl Lists {
    fn send(&mut self, chat: &str) {
        let (title, things) = (short(&self.title), read(&format!(":{}", self.text)).1);
        let title = if title.is_empty() {
            say(&[("en", "To do"), ("ar", "للإنجاز")]).to_owned()
        } else {
            title
        };
        let mut lines = vec![title.clone()];
        lines.extend(things.iter().cloned());
        let tasks = things.iter().map(|thing| format!("\n- [ ] {thing}"));
        let text = format!("**{title}**\n{}", tasks.collect::<String>());
        let card = Card {
            kind: "list".to_owned(),
            data: lines.join("\n").into_bytes(),
        };
        if complain(messages::deal(chat, &text, &card)).is_some() {
            *self = Self::default();
            window::close();
        }
    }
}

impl Plugin for Lists {
    fn start() -> Result<Self, String> {
        Ok(Self::default())
    }

    fn act(&mut self, deed: Deed) {
        match (deed.name.as_str(), &deed.spot) {
            ("list", Spot::Chat(chat)) if !deed.value().is_empty() => {
                let (title, things) = read(deed.value());
                (self.title, self.text) = (title, things.join("\n"));
                self.send(chat);
            }
            ("list" | "new", _) => {
                complain(window::open("new"));
            }
            ("title", _) => self.title = deed.value().to_owned(),
            ("text", _) => self.text = deed.value().to_owned(),
            ("send", _) => {
                if let Some(Some(chat)) = complain(chats::current()) {
                    self.send(&chat);
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self, _: &str) -> Drawing {
        Drawing::new()
            .field(
                "title",
                say(&[("en", "Title"), ("ar", "العنوان")]),
                &*self.title,
            )
            .field(
                "text",
                say(&[
                    ("en", "What is on it, with commas in between"),
                    ("ar", "ما فيها، تفصل بينه فواصل"),
                ]),
                &*self.text,
            )
            .quiet(say(&[
                ("en", "Everybody can add something later."),
                ("ar", "يمكن للجميع إضافة شيء لاحقًا."),
            ]))
            .main_button(
                "send",
                say(&[("en", "Send the list"), ("ar", "إرسال القائمة")]),
            )
    }

    fn draw_card(&mut self, card: &Dealt) -> Drawing {
        let (title, things) = things(card);
        let done = things.iter().filter(|thing| thing.by.is_some()).count();
        let share = done as f32 / things.len().max(1) as f32;
        let left = format!("{done} / {}", things.len());
        Drawing::new()
            .heading(title)
            .when(!things.is_empty(), |drawing| drawing.bar(left, share))
            .each(things.iter().enumerate(), |drawing, (number, thing)| {
                let by = thing.by.map(str::to_owned).into_iter().collect();
                drawing.tick(number.to_string(), thing.text, thing.by.is_some(), by)
            })
            .when(card.is_open && things.len() < MOST, |drawing| {
                drawing.field(
                    "add",
                    say(&[("en", "Add something"), ("ar", "أضف شيئًا")]),
                    "",
                )
            })
    }

    fn press(&mut self, card: &Dealt, name: &str, value: Option<&str>) -> Option<Vec<u8>> {
        if name == "add" {
            let text = short(value?);
            return (!text.is_empty()).then(|| format!("+{text}").into_bytes());
        }
        let number: usize = name.parse().ok()?;
        let is_done = things(card).1.get(number)?.by.is_some();
        let what = if is_done { 'o' } else { 'x' };
        Some(format!("{what}{number}").into_bytes())
    }
}

export!(Lists);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read() {
        let list = |title: &str, things: &[&str]| {
            let things = things.iter().map(ToString::to_string);
            (title.to_owned(), things.collect::<Vec<_>>())
        };
        assert_eq!(
            read("Shopping: milk,  bread ,"),
            list("Shopping", &["milk", "bread"])
        );
        assert_eq!(read("التسوق: حليب، خبز"), list("التسوق", &["حليب", "خبز"]));
        assert_eq!(read("milk"), list("", &["milk"]));
    }

    #[test]
    fn everybody_can_change_it() {
        let step = |by: &str, data: &str| Step {
            by: by.to_owned(),
            at: 0,
            data: data.as_bytes().to_vec(),
        };
        let card = Dealt {
            id: String::new(),
            author: "a".to_owned(),
            me: "b".to_owned(),
            is_open: true,
            card: Card {
                kind: "list".to_owned(),
                data: b"Shopping\nmilk\nbread".to_vec(),
            },
            steps: vec![
                step("b", "x0"),
                step("c", "x0"),
                step("c", "+eggs"),
                step("a", "x2"),
                step("a", "o2"),
                step("a", "x9"),
                step("a", "+"),
                step("a", ""),
                step("a", "؟"),
            ],
        };
        let (title, things) = things(&card);
        assert_eq!(title, "Shopping");
        let things: Vec<_> = things.iter().map(|thing| (thing.text, thing.by)).collect();
        assert_eq!(
            things,
            [("milk", Some("b")), ("bread", None), ("eggs", None)]
        );
    }
}
