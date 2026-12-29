//! Tells the user something later.
//!
//! Timers do not survive the end of LANlah, so everything is kept as well, and timers are set
//! again at every start.

use lanlah_plugin::*;

const MINUTE: u64 = 60_000;
/// Most reminders.
const MOST: usize = 50;

struct Reminder {
    /// When, and of what, the earliest first.
    all: Vec<(u64, String)>,
}

/// Understands `20m tea`, `1h30m call her` and `2d`. Without a unit, it is minutes.
fn read(text: &str) -> Option<(u64, &str)> {
    let (time, rest) = text
        .trim()
        .split_once(char::is_whitespace)
        .unwrap_or((text.trim(), ""));
    let mut sum = 0;
    let mut number = String::new();
    for letter in time.chars() {
        // Some keyboards write other digits.
        if let Some(digit) = letter.to_digit(10).or_else(|| arabic(letter)) {
            number.push(char::from_digit(digit, 10)?);
            continue;
        }
        let unit = match letter {
            'm' | 'د' => MINUTE,
            'h' | 'س' => 60 * MINUTE,
            'd' | 'ي' => 24 * 60 * MINUTE,
            _ => return None,
        };
        sum += std::mem::take(&mut number)
            .parse::<u64>()
            .ok()?
            .checked_mul(unit)?;
    }
    if !number.is_empty() {
        sum += number.parse::<u64>().ok()?.checked_mul(MINUTE)?;
    }
    let is_fine = (1..=365 * 24 * 60 * MINUTE).contains(&sum);
    is_fine.then_some((sum, rest.trim()))
}

fn arabic(letter: char) -> Option<u32> {
    ('٠'..='٩')
        .contains(&letter)
        .then(|| letter as u32 - '٠' as u32)
}

/// How long it still takes, in the largest units that matter.
fn left(milliseconds: u64) -> String {
    let minutes = milliseconds.div_ceil(MINUTE);
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {minutes}m"),
        _ => format!("{days}d {hours}h"),
    }
}

impl Reminder {
    fn save(&mut self) {
        self.all.sort();
        let lines = self.all.iter().map(|(time, text)| format!("{time} {text}"));
        let text = lines.collect::<Vec<_>>().join("\n");
        complain(keep::set("all", text.as_bytes()));
        self.wait();
    }

    /// Waits for the next one.
    fn wait(&self) {
        if let Some((time, _)) = self.all.first() {
            complain(clock::after(time.saturating_sub(clock::now()), "next"));
        }
    }

    fn add(&mut self, wait: u64, text: &str) {
        if self.all.len() >= MOST {
            return;
        }
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = text.chars().take(200).collect();
        self.all.push((clock::now() + wait, text));
        self.save();
        let done = say(&[("en", "You will hear from me in"), ("ar", "سأذكّرك بعد")]);
        window::say(&format!("{done} {}", left(wait)), window::Tone::Good);
    }

    /// Tells everything whose time has come.
    fn tell(&mut self) {
        let now = clock::now();
        let due = self.all.iter().take_while(|(time, _)| *time <= now).count();
        for (_, text) in self.all.drain(..due) {
            let title = say(&[("en", "Reminder"), ("ar", "تذكير")]);
            if window::notify(title, &text).is_err() {
                window::say(&text, window::Tone::Good);
            }
        }
        self.save();
        window::redraw();
    }
}

impl Plugin for Reminder {
    fn start() -> Result<Self, String> {
        let kept = keep::get("all").map_err(|fault| fault.explain())?;
        let text = kept
            .and_then(|kept| String::from_utf8(kept).ok())
            .unwrap_or_default();
        let lines = text.lines().filter_map(|line| line.split_once(' '));
        let all = lines.filter_map(|(time, text)| Some((time.parse().ok()?, text.to_owned())));
        let reminder = Self { all: all.collect() };
        reminder.wait();
        Ok(reminder)
    }

    fn hear(&mut self, event: Event) {
        if let Event::Timer(_) = event {
            self.tell();
        }
    }

    fn act(&mut self, deed: Deed) {
        match deed.name.as_str() {
            "remind" if deed.value().is_empty() => {
                complain(window::open("list"));
            }
            "remind" => match read(deed.value()) {
                Some((wait, text)) => self.add(wait, text),
                None => {
                    let text = say(&[
                        ("en", "Write it like this: /remind 20m tea"),
                        ("ar", "اكتبها هكذا: ‎/remind 20m الشاي"),
                    ]);
                    window::say(text, window::Tone::Bad);
                }
            },
            "message" => {
                // It does not read messages, so it only knows that there is one.
                let text = say(&[
                    ("en", "A message that you wanted to come back to"),
                    ("ar", "رسالة أردت العودة إليها"),
                ]);
                self.add(60 * MINUTE, text);
            }
            name => {
                let number = name
                    .strip_prefix("remove-")
                    .and_then(|number| number.parse().ok());
                if let Some(number) = number.filter(|number: &usize| *number < self.all.len()) {
                    self.all.remove(number);
                    self.save();
                }
            }
        }
    }

    fn draw(&mut self, _: &str) -> Drawing {
        let now = clock::now();
        let remove = say(&[("en", "Remove"), ("ar", "إزالة")]);
        let nothing = say(&[
            ("en", "Nothing yet. Write /remind 20m tea"),
            ("ar", "لا شيء بعد. اكتب ‎/remind 20m الشاي"),
        ]);
        Drawing::new()
            .when(self.all.is_empty(), |drawing| drawing.quiet(nothing))
            .each(
                self.all.iter().enumerate(),
                |drawing, (number, (time, text))| {
                    drawing.row(|row| {
                        row.say(Tone::Loud, left(time.saturating_sub(now)))
                            .text(text)
                            .button(format!("remove-{number}"), remove)
                    })
                },
            )
    }
}

export!(Reminder);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read() {
        assert_eq!(read("20m tea"), Some((20 * MINUTE, "tea")));
        assert_eq!(read("1h30m  call her"), Some((90 * MINUTE, "call her")));
        assert_eq!(read("5"), Some((5 * MINUTE, "")));
        assert_eq!(read("٢س الشاي"), Some((120 * MINUTE, "الشاي")));
        for bad in ["", "tea", "0m", "m", "999999d", "5x tea", "-5m"] {
            assert_eq!(read(bad), None, "{bad}");
        }
        assert_eq!(left(90 * MINUTE), "1h 30m");
        assert_eq!(left(1), "1m");
        assert_eq!(left(50 * 60 * MINUTE), "2d 2h");
    }
}
