"""Takes the pictures of the plugins in `plugins`, which are on their pages on the website.

    cargo build -p lanlah-app --features remote
    cargo build -p lanlah-engine --example company
    (cd plugins && cargo build --release --target wasm32-wasip2)
    python scripts/plugin_pictures.py <lanlah> <company> [dice list ...]

Raise `version` in the `plugin.toml` of whatever has a new picture. The list then gets it by
itself, see https://github.com/Alyaqdhans/LANlah-plugins. Look at the result before you commit it.
"""

import argparse
import shutil
import sys
import tempfile
import types
from pathlib import Path

import tour

PLUGINS = tour.OWN.parents[1] / "plugins"
SIZE = 1000, 640


def add(walk, plugin):
    """Adds a plugin in the settings and stays there."""
    walk.wait(5000)
    walk.size(*SIZE)
    walk.say("focus")
    walk.key("Escape")
    walk.press("@Settings")
    walk.wait(700)
    page(walk, "@PagePlugins")
    walk.say(f"drop {plugin.as_posix()}")
    walk.wait(1500)
    walk.press("@Add")
    walk.wait(1800)


def page(walk, name):
    """Opens a page of the settings, wherever the list of them is."""
    walk.scroll(100, 400, 80 if name != "@PagePlugins" else -80)
    walk.press(name)
    walk.wait(700)


def group(walk):
    walk.key("Escape")
    walk.wait(900)
    walk.open("Friday gaming")
    walk.scroll(700, 300, -80)
    walk.wait(700)


def say(walk, *texts):
    for text in texts:
        walk.type(text)
        walk.key("Enter")
        walk.wait(1600)


def rest(walk, name):
    """Takes the picture while the pointer is nowhere."""
    walk.hover(-300, -10)
    walk.wait(600)
    walk.picture(name)


def dice(walk):
    group(walk)
    say(walk, "/roll 3d6")
    walk.wait(2500)
    rest(walk, "roll")


def four(walk):
    group(walk)
    say(walk, "/four")
    walk.wait(3000)
    rest(walk, "game")


def lists(walk):
    group(walk)
    say(walk, "/list Shopping: bread, milk, dates, coffee")
    walk.wait(3000)
    rest(walk, "list")


def reminder(walk):
    group(walk)
    say(walk, "/remind 20m tea", "/remind 2h call Maya", "/remind")
    rest(walk, "reminders")


def shortcuts(walk):
    # Whatever was just added is unfolded already.
    walk.scroll(700, 400, -2)
    rest(walk, "words")


def voices(walk):
    page(walk, "@PageVoice")
    walk.scroll(700, 400, -6)
    walk.press("Robot")
    walk.wait(700)
    rest(walk, "effects")


def noise(walk):
    page(walk, "@PageVoice")
    walk.scroll(700, 400, -6)
    walk.press("RNNoise")
    walk.wait(700)
    rest(walk, "voice")


def looks(name, label):
    def take(walk):
        page(walk, "@PageAppearance")
        walk.press(label)
        walk.wait(1500)
        group(walk)
        rest(walk, name)
    return take


# What is done, in which theme, and which plugin that is about.
ALL = [
    ("clear", "light", looks("day", "Strong contrast")),
    ("clear", "dark", looks("night", "Strong contrast")),
    ("dice", "dark", dice),
    ("four", "dark", four),
    ("list", "dark", lists),
    ("noise-lab", "dark", noise),
    ("reminder", "dark", reminder),
    ("shore", "light", looks("sand", "Sand")),
    ("shore", "dark", looks("sea", "Sea")),
    ("shortcuts", "dark", shortcuts),
    ("voices", "dark", voices),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("lanlah", type=Path)
    parser.add_argument("company", type=Path)
    parser.add_argument("only", nargs="*", help="only those of these plugins")
    parser.add_argument("--out", type=Path, help="put them there instead of next to the plugins")
    options = parser.parse_args()
    for plugin, theme, take in ALL:
        if options.only and plugin not in options.only:
            continue
        with tempfile.TemporaryDirectory(prefix="lanlah-plugins-") as folder:
            folder = Path(folder)
            packed = tour.pack(options.lanlah.resolve(), folder, [plugin])
            if plugin not in packed:
                sys.exit(f"{plugin} has to be built first")
            walk = tour.Walk(False, SIZE)
            add(walk, packed[plugin])
            take(walk)
            walk.say("quit")
            where = types.SimpleNamespace(lanlah=options.lanlah, company=options.company,
                                          pictures=folder / "pictures", network=None, settings="")
            tour.go(walk, where, "english", theme)
            for number, name in enumerate(walk.pictures, start=1):
                source = folder / "pictures" / f"{number:02}-{name}.ppm"
                target = options.out or PLUGINS / plugin / "pictures"
                target.mkdir(parents=True, exist_ok=True)
                made = source.with_suffix(".png")
                tour.write_png(made, *tour.read_ppm(source))
                shutil.copyfile(made, target / f"{name}.png")
                print(f"{plugin}: {name}.png")


if __name__ == "__main__":
    main()
