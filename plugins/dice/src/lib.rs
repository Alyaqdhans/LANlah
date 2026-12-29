//! Rolls dice for everybody to see.
//!
//! What somebody has rolled is a card. Whoever rolls along adds a step to it with their own
//! numbers, so all of them stand together.

use lanlah_plugin::*;

/// Kinds of dice, by how many sides they have.
const SIDES: [u8; 7] = [4, 6, 8, 10, 12, 20, 100];
/// Most dice at once.
const MOST: u8 = 20;

/// Some dice of the same kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cup {
    count: u8,
    sides: u8,
}

impl Cup {
    /// Understands `2d6`, `d20` and `3`.
    fn read(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        let (count, sides) = match text.split_once('d') {
            Some(("", sides)) => ("1", sides),
            Some(both) => both,
            None => (&*text, "6"),
        };
        let (count, sides) = (count.parse().ok()?, sides.parse().ok()?);
        let is_fine = (1..=MOST).contains(&count) && sides >= 2;
        is_fine.then_some(Self { count, sides })
    }

    fn roll(self) -> Vec<u8> {
        let rolls = 0..self.count;
        rolls.map(|_| random(self.sides.into()) as u8 + 1).collect()
    }

    fn name(self) -> String {
        format!("{}d{}", self.count, self.sides)
    }
}

fn sum(numbers: &[u8]) -> u32 {
    numbers.iter().map(|number| u32::from(*number)).sum()
}

struct Dice {
    cup: Cup,
}

impl Dice {
    /// Rolls in a conversation.
    fn show(cup: Cup, chat: &str) {
        let numbers = cup.roll();
        let list: Vec<_> = numbers.iter().map(ToString::to_string).collect();
        let mut text = format!("🎲 {}: {}", cup.name(), list.join(" + "));
        if numbers.len() > 1 {
            text.push_str(&format!(" = {}", sum(&numbers)));
        }
        let card = Card {
            kind: "roll".to_owned(),
            data: [vec![cup.sides], numbers].concat(),
        };
        complain(messages::deal(chat, &text, &card));
    }
}

impl Plugin for Dice {
    fn start() -> Result<Self, String> {
        let kept = keep::get("cup").ok().flatten();
        let kept = kept.and_then(|kept| Cup::read(&String::from_utf8(kept).ok()?));
        let cup = kept.unwrap_or(Cup { count: 2, sides: 6 });
        Ok(Self { cup })
    }

    fn act(&mut self, deed: Deed) {
        match (deed.name.as_str(), &deed.spot) {
            // From the menu, there is still something to choose.
            ("roll", Spot::Chat(_)) if deed.value().is_empty() => {
                complain(window::open("cup"));
            }
            ("roll", Spot::Chat(chat)) => match Cup::read(deed.value()) {
                Some(cup) => Self::show(cup, chat),
                None => {
                    let text = say(&[
                        ("en", "Write it like this: /roll 2d6"),
                        ("ar", "اكتبها هكذا: ‎/roll 2d6"),
                    ]);
                    window::say(text, window::Tone::Bad);
                }
            },
            ("sides", _) => self.cup.sides = deed.value().parse().unwrap_or(6),
            ("fewer", _) => self.cup.count = (self.cup.count - 1).max(1),
            ("more", _) => self.cup.count = (self.cup.count + 1).min(MOST),
            ("go", _) => {
                // Whoever has allowed this only for some conversations gets to hear that.
                if let Some(Some(chat)) = complain(chats::current()) {
                    Self::show(self.cup, &chat);
                    window::close();
                }
            }
            _ => {}
        }
        // It is no great loss if that does not work.
        let _ = keep::set("cup", self.cup.name().as_bytes());
    }

    fn draw(&mut self, _: &str) -> Drawing {
        let sides = SIDES.map(|sides| (sides.to_string(), format!("d{sides}")));
        let chosen = self.cup.sides.to_string();
        let what = say(&[("en", "Which dice"), ("ar", "أي نرد")]);
        let roll = say(&[("en", "Roll"), ("ar", "ارمِ")]);
        Drawing::new()
            .choice("sides", what, sides, Some(&chosen))
            .row(|row| {
                row.button("fewer", "−")
                    .heading(self.cup.name())
                    .button("more", "+")
            })
            .main_button("go", roll)
    }

    fn draw_card(&mut self, card: &Dealt) -> Drawing {
        let Some((sides, numbers)) = card.card.data.split_first() else {
            return Drawing::new();
        };
        let cup = Cup {
            count: numbers.len() as u8,
            sides: *sides,
        };
        let rolls = rolls(card);
        let best = rolls.iter().map(|(_, numbers)| sum(numbers)).max();
        let is_contest = rolls.len() > 1;
        let has_rolled = rolls.iter().any(|(who, _)| *who == card.me);
        let along = say(&[("en", "Roll as well"), ("ar", "ارمِ أنت أيضًا")]);
        Drawing::new()
            .quiet(cup.name())
            .each(&rolls, |drawing, (who, numbers)| {
                let sum = sum(numbers);
                let is_best = is_contest && Some(sum) == best;
                drawing.row(|row| {
                    row.when(is_contest, |row| row.person(*who))
                        .board("dice", numbers.len().min(10) as u32, faces(numbers))
                        .when(numbers.len() > 1 || is_contest, |row| {
                            let tone = if is_best { Tone::Loud } else { Tone::Plain };
                            row.say(tone, sum.to_string())
                        })
                })
            })
            .when(card.is_open && !has_rolled, |drawing| {
                drawing.button("along", along)
            })
    }

    fn press(&mut self, card: &Dealt, name: &str, _: Option<&str>) -> Option<Vec<u8>> {
        let (sides, numbers) = card.card.data.split_first()?;
        let has_rolled = rolls(card).iter().any(|(who, _)| *who == card.me);
        let cup = Cup {
            count: numbers.len() as u8,
            sides: *sides,
        };
        (name == "along" && !has_rolled).then(|| cup.roll())
    }
}

/// Who has rolled what, everybody only once. Whatever makes no sense is left out, so that
/// everybody sees the same.
fn rolls(card: &Dealt) -> Vec<(&str, &[u8])> {
    let Some((sides, numbers)) = card.card.data.split_first() else {
        return Vec::new();
    };
    let mut all: Vec<(&str, &[u8])> = vec![(&card.author, numbers)];
    for step in &card.steps {
        let is_new = all.iter().all(|(who, _)| *who != step.by);
        let is_fine = step.data.len() == numbers.len()
            && step.data.iter().all(|number| (1..=*sides).contains(number));
        if is_new && is_fine {
            all.push((&step.by, &step.data));
        }
    }
    all
}

fn faces(numbers: &[u8]) -> Vec<Square> {
    let faces = numbers.iter().map(|number| Square {
        text: number.to_string(),
        tone: Tone::Plain,
        is_free: false,
    });
    faces.collect()
}

export!(Dice);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_are_read() {
        let cup = |count, sides| Some(Cup { count, sides });
        assert_eq!(Cup::read("2d6"), cup(2, 6));
        assert_eq!(Cup::read(" D20 "), cup(1, 20));
        assert_eq!(Cup::read("3"), cup(3, 6));
        for bad in ["", "0d6", "21d6", "2d1", "2d300", "x", "-1d6"] {
            assert_eq!(Cup::read(bad), None, "{bad}");
        }
    }

    #[test]
    fn nobody_rolls_twice() {
        let step = |by: &str, data: &[u8]| Step {
            by: by.to_owned(),
            at: 0,
            data: data.to_vec(),
        };
        let card = Dealt {
            id: String::new(),
            author: "a".to_owned(),
            me: "b".to_owned(),
            is_open: true,
            card: Card {
                kind: "roll".to_owned(),
                data: vec![6, 3, 4],
            },
            steps: vec![
                step("a", &[6, 6]),
                step("b", &[7, 1]),
                step("b", &[1, 2]),
                step("b", &[6, 6]),
                step("c", &[1]),
            ],
        };
        assert_eq!(rolls(&card), [("a", &[3, 4][..]), ("b", &[1, 2])]);
    }
}
