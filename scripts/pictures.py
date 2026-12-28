"""Takes the pictures of the documentation.

    cargo build -p lanlah-app --features remote
    cargo build -p lanlah-engine --example company
    python scripts/pictures.py <lanlah> <company> docs/pictures

Needs a screen that is larger than the window. Look at the result before you
commit it.
"""

import tour

SIZE = 1100, 720


def beginning(walk):
    walk.wait(5000)
    walk.size(*SIZE)
    walk.say("focus")


def group(walk):
    """Opens the group and goes to its newest message."""
    walk.click(140, 110)
    walk.scroll(700, 300, -80)
    walk.wait()
    walk.hover(-300, -10)


def chat(walk, *messages):
    """Says something."""
    for message in messages:
        walk.type(message)
        walk.key("Enter")
        walk.wait(900)
    # Where the pointer is does not matter there.
    walk.hover(-300, -10)


def chain(walk):
    """What holds the group together, in its details."""
    walk.click(140, 118)
    walk.wait(600)
    walk.click(140, 558)
    walk.wait(1200)
    walk.hover(-300, -10)
    walk.picture("arabic-chain" if walk.is_mirrored else "chain")
    walk.key("Escape")
    walk.click(140, 118)
    walk.wait(600)


def origin(walk):
    """Everything there is to know about a message."""
    before = "arabic-" if walk.is_mirrored else ""
    walk.menu(480, 426)
    walk.wait()
    walk.click(560, 615)
    walk.wait(700)
    walk.hover(-300, -10)
    walk.picture(f"{before}origin")
    walk.key("Escape")


def files(walk):
    """A few files, one of them on its way, and pictures."""
    before = "arabic-" if walk.is_mirrored else ""
    walk.type("Send me something!")
    walk.key("Enter")
    walk.wait(5000)
    walk.click(420, -118)
    walk.wait(3600)
    walk.hover(-300, -10)
    walk.picture(f"{before}files")
    walk.click(660, -180)
    walk.wait(3000)
    walk.hover(-300, -10)
    walk.picture(f"{before}file-details")
    walk.type("Show me pictures!")
    walk.key("Enter")
    walk.wait(9000)
    walk.hover(-300, -10)
    walk.picture(f"{before}pictures")
    walk.click(500, -400)
    walk.wait(1500)
    walk.picture(f"{before}viewer")
    walk.key("Escape")
    walk.wait(700)
    walk.type("How was the festival?")
    walk.key("Enter")
    walk.say("file 60000 summer festival")
    walk.wait(1500)
    inside(walk, before)


def inside(walk, before):
    """A folder of photos and a film, picked out of a larger folder."""
    walk.click(527, -118)
    walk.wait(900)
    walk.click(590, 284)
    walk.click(1050, 318)
    walk.click(600, 386)
    walk.click(620, 454)
    walk.hover(-300, -10)
    walk.picture(f"{before}inside")
    walk.key("Escape")
    walk.wait(700)


def write(walk, lines):
    """Writes something long. Lists go on by themselves, so only what is new is typed."""
    walk.key("ctrl+shift+e")
    walk.wait(700)
    walk.say("focus")
    for line in lines:
        walk.say(f"type {line}")
        walk.key("shift+Enter")
    walk.wait(700)
    walk.hover(-300, -10)
    walk.picture("arabic-writing" if walk.is_mirrored else "writing")
    walk.key("Escape")
    walk.key("ctrl+a")
    walk.key("Backspace")
    walk.wait(700)


def main():
    options = tour.arguments(__doc__.splitlines()[0]).parse_args()

    walk = tour.Walk(False, SIZE)
    beginning(walk)
    walk.picture("home")
    group(walk)
    walk.picture("vote")
    chat(walk, "Count me in", "I can host this time, no lag I promise 😄")
    walk.picture("chat")
    origin(walk)
    chain(walk)
    # That takes less than a second if somebody really comes back.
    walk.say("away 0")
    walk.wait(900)
    walk.say("away 52")
    walk.wait(900)
    walk.say("away 66")
    walk.wait(200)
    walk.picture("catching-up")
    walk.say("away 100")
    walk.wait(900)
    write(walk, ["## Friday", "Three rounds, **no excuses**. The rules are in `rules.md`.",
                 "- [x] Update the game", "Bring snacks", "", "",
                 "| Round | Map | Players |", "|---|:-:|--:|", "| 1 | Harbour | 4 |",
                 "| 2 | Old town | 8 |"])
    files(walk)
    walk.type("Shall we talk?")
    walk.key("Enter")
    walk.wait(2200)
    walk.click(-67, 52)
    walk.wait(3600)
    walk.hover(-300, -10)
    walk.picture("voice")
    # In a real network, connections are not all the same.
    walk.say("weather")
    walk.wait()
    walk.click(90, -88)
    walk.say("weather")
    walk.wait(700)
    walk.picture("connections")
    walk.click(200, -313)
    walk.say("weather")
    walk.wait(700)
    walk.picture("connection")
    walk.key("Escape")
    # Two of them have something to show. The one who was asked last is large.
    walk.type("Show us!")
    walk.key("Enter")
    walk.wait(2600)
    walk.click(521, 122)
    walk.wait(1800)
    walk.click(372, 106)
    walk.wait(3000)
    walk.hover(480, 300)
    walk.picture("show")
    walk.click(252, -102)
    walk.wait(2000)
    walk.hover(-20, -10)
    walk.picture("choose")
    walk.key("Escape")
    walk.click(278, -100)
    walk.click(278, -42)
    walk.click(100, 177 + 7 * 46)
    walk.wait(3500)
    walk.hover(-200, -20)
    walk.picture("graphics")
    walk.key("Escape")
    # Now the others leave, and after a while that is noticed.
    farewell = walk.seconds()
    walk.click(140, 197)
    walk.wait(26000)
    walk.type("I will send you the map tonight")
    walk.key("Enter")
    walk.wait(1200)
    walk.type("And the rules")
    walk.key("Enter")
    walk.wait(1500)
    walk.hover(-300, -10)
    walk.picture("away")
    walk.say("quit")
    tour.go(walk, options, "english", "dark", leaves_after=farewell)
    save(walk, options.pictures)

    walk = tour.Walk(True, SIZE)
    beginning(walk)
    walk.picture("arabic")
    group(walk)
    chat(walk, "احسبوني معكم", "سأستضيف اللعب هذه المرة 😄")
    walk.picture("arabic-chat")
    origin(walk)
    chain(walk)
    write(walk, ["## الجمعة", "ثلاث جولات، **بلا أعذار**. القواعد في `rules.md`.",
                 "- [x] تحديث اللعبة", "إحضار القهوة", "", "",
                 "| الجولة | الخريطة | اللاعبون |", "|---|:-:|--:|", "| ١ | الميناء | ٤ |",
                 "| ٢ | البلدة القديمة | ٨ |"])
    files(walk)
    walk.say("quit")
    tour.go(walk, options, "arabic", "light")
    save(walk, options.pictures)


def save(walk, folder):
    """Turns what the application saved into files for the documentation."""
    for number, name in enumerate(walk.pictures, start=1):
        source = folder / f"{number:02}-{name}.ppm"
        width, height, pixels = tour.read_ppm(source)
        tour.write_png(folder / f"{name}.png", width, height, pixels)
        source.unlink()
        print(f"{name}.png, {width} x {height}")


if __name__ == "__main__":
    main()
