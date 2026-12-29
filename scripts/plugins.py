"""Takes the pictures that the plugins of this repository have on their pages.

    cargo build -p lanlah-app --features remote
    cargo build -p lanlah-engine --example company
    (cd plugins && cargo build --release --target wasm32-wasip2)
    python scripts/plugins.py <lanlah> <company> [name ...]

They go into the folder `pictures` of every plugin, and its `plugin.toml` says what they show.
Look at the result before you commit it.
"""

import argparse
import tempfile
from pathlib import Path

import tour

PLUGINS = tour.OWN.parents[1] / "plugins"
SIZE = 1000, 640


def settings(walk):
    """The page about plugins. The one that was added last is open."""
    walk.click(278, -42)
    walk.wait(500)
    walk.scroll(100, 400, -80)
    walk.click(100, -76)
    walk.wait(500)


def group(walk):
    walk.key("Escape")
    walk.wait(400)
    walk.click(140, 110)
    walk.scroll(700, 300, -80)


def say(walk, text, wait=1500):
    walk.type(text)
    walk.key("Enter")
    walk.wait(wait)


def voice(walk):
    """What is removed from the voice, and what is done to it, in the settings."""
    walk.scroll(100, 400, 80)
    walk.click(100, 338)
    walk.wait(600)
    walk.scroll(700, 400, -10)
    walk.wait(300)


def dice(walk):
    group(walk)
    say(walk, "/roll 3d6", 2000)


def four(walk):
    group(walk)
    say(walk, "/four", 1700)
    # Maya begins, and answers half a second later.
    for column in 4, 3, 1, 5:
        walk.click(555 + 47.3 * column, 300)
        walk.wait(1200)


def shopping(walk):
    group(walk)
    say(walk, "/list Shopping: bread, milk, dates, coffee", 2200)


def reminder(walk):
    group(walk)
    say(walk, "/remind 20m tea", 300)
    say(walk, "/remind 2h call Maya", 300)
    say(walk, "/remind", 6500)


def shortcuts(walk):
    walk.scroll(700, 400, -5)


def noise_lab(walk):
    voice(walk)
    walk.click(840, 75)
    walk.wait(600)


def voices(walk):
    voice(walk)
    walk.click(543, 172)
    walk.wait(600)


def wear(*places):
    """Chooses something in the settings of the plugin, and looks at a conversation."""
    def steps(walk):
        for x, y in places:
            walk.click(x, y)
            walk.wait(900)
        group(walk)
    return steps


# The name of every picture, whether it is day or night, and how one gets there.
PICTURES = {
    "dice": [("roll", "dark", dice)],
    "four": [("game", "dark", four)],
    "list": [("list", "dark", shopping)],
    "reminder": [("reminders", "dark", reminder)],
    "shortcuts": [("words", "dark", shortcuts)],
    "noise-lab": [("voice", "dark", noise_lab)],
    "voices": [("effects", "dark", voices)],
    "shore": [("sea", "dark", wear((959, 379))), ("sand", "light", wear((904, 379)))],
    "clear": [("day", "light", wear((917, 379), (892, 441))),
              ("night", "dark", wear((917, 379), (892, 441)))],
}


def take(options, name):
    """Takes all pictures of a plugin."""
    target = PLUGINS / name / "pictures"
    target.mkdir(exist_ok=True)
    for picture, theme, steps in PICTURES[name]:
        with tempfile.TemporaryDirectory(prefix="lanlah-plugins-") as folder:
            options.pictures = Path(folder)
            packed = tour.pack(options.lanlah.resolve(), options.pictures, [name])
            walk = tour.Walk(False, SIZE)
            walk.wait(5000)
            walk.size(*SIZE)
            walk.key("Escape")
            settings(walk)
            walk.hover(100, 560)
            walk.say(f"drop {packed[name].as_posix()}")
            walk.wait(900)
            walk.click(501, 535)
            walk.wait(1300)
            steps(walk)
            walk.hover(-300, -10)
            walk.picture(picture)
            walk.say("quit")
            tour.go(walk, options, "english", theme)
            source = options.pictures / f"01-{picture}.ppm"
            tour.write_png(target / f"{picture}.png", *tour.read_ppm(source))
            print(f"{name}/pictures/{picture}.png")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("lanlah", type=Path)
    parser.add_argument("company", type=Path)
    parser.add_argument("names", nargs="*", default=list(PICTURES))
    parser.add_argument("--network", help="stay on this network, by the name of its adapter")
    options = parser.parse_args()
    options.settings = ""
    for name in options.names:
        take(options, name)


if __name__ == "__main__":
    main()
