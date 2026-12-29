use lanlah_plugin::*;

struct Hello {
    /// How often somebody has pressed.
    count: u32,
}

impl Plugin for Hello {
    /// Everything begins with this. Whoever returns an error is not started.
    fn start() -> Result<Self, String> {
        info!("it runs");
        let kept = keep::get("count").ok().flatten();
        let kept = kept.and_then(|kept| String::from_utf8(kept).ok()?.parse().ok());
        Ok(Self {
            count: kept.unwrap_or(0),
        })
    }

    /// The user has pressed something, or has written a command.
    fn act(&mut self, deed: Deed) {
        match deed.name.as_str() {
            "hello" => {
                let hello = say(&[("en", "Hello"), ("ar", "أهلًا")]);
                let text = format!("{hello} {}", deed.value());
                window::say(text.trim(), window::Tone::Good);
            }
            "open" => {
                // Says it to the user if that does not work.
                complain(window::open("counter"));
            }
            "press" => {
                self.count += 1;
                complain(keep::set("count", self.count.to_string().as_bytes()));
            }
            _ => {}
        }
    }

    /// What the panel shows. LANlah draws all of that in its own look.
    fn draw(&mut self, _name: &str) -> Drawing {
        Drawing::new()
            .heading(self.count.to_string())
            .quiet(say(&[("en", "Pressed so far"), ("ar", "عدد الضغطات")]))
            .main_button("press", say(&[("en", "Press"), ("ar", "اضغط")]))
    }
}

export!(Hello);
