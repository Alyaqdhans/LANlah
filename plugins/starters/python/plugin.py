from wit.exports.lanlah.plugin_v0_8 import guest, panels
from wit.imports.lanlah.plugin_v0_8 import keep, log, window
from wit.imports.lanlah.plugin_v0_8.parts import (
    Button,
    Part_Button,
    Part_Heading,
    Part_Text,
    Text,
    Tone,
    View,
)

TEXTS = {
    "en": {"hello": "Hello", "counted": "Pressed so far", "press": "Press"},
    "ar": {"hello": "أهلًا", "counted": "عدد الضغطات", "press": "اضغط"},
}


def say(name):
    """A text in the language of the user."""
    return TEXTS.get(window.language(), TEXTS["en"])[name]


def count():
    kept = keep.get("count")
    return int(kept) if kept else 0


@guest.guest
class Hello:
    """What the plugin does by itself."""

    def start(self):
        """Everything begins with this. Whoever raises an error here is not started."""
        log.write(log.Level.INFO, "it runs")

    def hear(self, event):
        """Something has happened that stands in `hears` in plugin.toml."""

    def act(self, deed):
        """The user has pressed something, or has written a command."""
        if deed.name == "hello":
            window.say(f"{say('hello')} {deed.value or ''}".strip(), window.Tone.GOOD)
        elif deed.name == "open":
            window.open("counter")
        elif deed.name == "press":
            keep.set("count", str(count() + 1).encode())


@panels.guest
class Panels:
    """What it shows. LANlah draws all of that in its own look."""

    def draw(self, name):
        press = Button("press", say("press"), is_main=True, is_possible=True)
        parts = [
            Part_Heading(str(count())),
            Part_Text(Text(say("counted"), Tone.QUIET)),
            Part_Button(press),
        ]
        # Their numbers, from top to bottom.
        return View(parts, top=[0, 1, 2])
