"""Takes the pictures of the documentation.

    cargo build -p lanlah-app --features remote
    cargo build -p lanlah-engine --example company
    (cd plugins && cargo build --release --target wasm32-wasip2)
    python scripts/pictures.py <lanlah> <company> docs/pictures

English ones are dark and Arabic ones light. With `--language` and `--theme` it takes only one
kind, without the language in the names. `website/scripts/pictures.py` does that four times.

Needs a screen that is larger than the window. Look at the result before you commit it.
"""

import sys
import tempfile
from pathlib import Path

import tour

SIZE = 1100, 720
# A window for phones. Everything in it is larger, so that it is sharp on their screens.
SMALL = 400, 600
SCALE = 175
TEXTS = {
    "english": {
        "chat": ["Count me in", "I can host this time, no lag I promise 😄"],
        "send": "Send me something!",
        "pictures": "Show me pictures!",
        "festival": "How was the festival?",
        "talk": "Shall we talk?",
        "show": "Show us!",
        "away": ["I will send you the map tonight", "And the rules"],
        "class": "Physics",
        "lab": "Noise lab",
        "question": "Why does the moon not fall down?",
        "writing": ["## Friday", "Three rounds, **no excuses**. The rules are in `rules.md`.",
                    "- [x] Update the game", "Bring snacks", "", "",
                    "| Round | Map | Players |", "|---|:-:|--:|", "| 1 | Harbour | 4 |",
                    "| 2 | Old town | 8 |"],
    },
    "arabic": {
        "chat": ["احسبوني معكم", "سأستضيف اللعب هذه المرة 😄"],
        "send": "أرسلوا لي شيئًا!",
        "pictures": "أروني صورًا!",
        "festival": "كيف كان المهرجان؟",
        "talk": "هل نتحدث؟",
        "show": "اعرضوا لنا!",
        "away": ["سأرسل لك الخريطة الليلة", "والقواعد أيضًا"],
        "class": "الفيزياء",
        "lab": "مختبر الضجيج",
        "question": "من يعرف لماذا لا يسقط القمر؟",
        "writing": ["## الجمعة", "ثلاث جولات، **بلا أعذار**. القواعد في `rules.md`.",
                    "- [x] تحديث اللعبة", "إحضار القهوة", "", "",
                    "| الجولة | الخريطة | اللاعبون |", "|---|:-:|--:|", "| ١ | الميناء | ٤ |",
                    "| ٢ | البلدة القديمة | ٨ |"],
    },
}


def beginning(walk):
    walk.wait(5000)
    walk.size(*SIZE)
    walk.say("focus")


def group(walk):
    """Opens the group and goes to its newest message."""
    walk.open("Friday gaming")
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
    walk.open("Friday gaming")
    walk.wait(600)
    walk.scroll(140, 400, -4)
    # Rows may still be on their way, and a click would miss them.
    walk.wait(900)
    walk.press("@Chain")
    walk.wait(1200)
    walk.hover(-300, -10)
    walk.picture("chain", of="Chain")
    walk.key("Escape")
    walk.open("Friday gaming")
    walk.wait(600)


def origin(walk):
    """Everything there is to know about a message."""
    walk.menu(480, 426)
    walk.press("@Details")
    walk.wait(700)
    walk.hover(-300, -10)
    walk.picture("origin", of="Origin")
    walk.key("Escape")
    walk.wait(700)


def files(walk, texts):
    """A few files, one of them on its way, and pictures."""
    walk.type(texts["send"])
    walk.key("Enter")
    walk.wait(5000)
    walk.press("@Download")
    walk.wait(3600)
    walk.hover(-300, -10)
    walk.picture("files")
    walk.press("28.6 MB")
    walk.wait(3000)
    walk.hover(-300, -10)
    walk.picture("file-details")
    walk.press("28.6 MB")
    walk.say("here 60000 harbour trailer.mp4")
    walk.wait(900)
    walk.press("@PlayFilm")
    walk.wait(3500)
    # Its line is as far from the edge as that of every film in the last message.
    walk.hover(660, -150)
    walk.wait(700)
    walk.picture("video")
    walk.press("@PlayFilm")
    walk.say(f"choose {tour.FILM.as_posix()}")
    walk.press("@Attach", "@AttachPart")
    walk.wait(3000)
    height = walk.height - 120
    walk.say(f"drag 26 {height} 300 {height}", f"drag {walk.width - 27} {height} 760 {height}")
    walk.wait(900)
    walk.picture("cut")
    walk.key("Escape")
    walk.wait(700)
    walk.type(texts["pictures"])
    walk.key("Enter")
    # On a busy computer that takes a while.
    walk.say("pictures 5 60000")
    walk.wait(2500)
    walk.hover(-300, -10)
    walk.picture("pictures")
    walk.click(480, -260)
    walk.wait(1500)
    walk.picture("viewer")
    walk.key("Escape")
    walk.wait(700)
    walk.type(texts["festival"])
    walk.key("Enter")
    walk.say("file 60000 summer festival")
    walk.wait(1500)
    inside(walk)


def inside(walk):
    """A folder of photos and a film, picked out of a larger folder."""
    walk.press("@LookInside")
    walk.wait(900)
    walk.press("Photos", "@PickFolder #3", "Videos", "opening.mp4")
    walk.hover(-300, -10)
    walk.picture("inside")
    walk.key("Escape")
    walk.wait(700)


def write(walk, lines, name="writing"):
    """Writes something long. Lists go on by themselves, so only what is new is typed."""
    walk.key("ctrl+shift+e")
    walk.wait(700)
    walk.say("focus")
    for line in lines:
        walk.say(f"type {line}")
        walk.key("shift+Enter")
    walk.wait(700)
    walk.hover(20, -10)
    walk.picture(name)
    walk.key("Escape")
    walk.key("ctrl+a")
    walk.key("Backspace")
    walk.wait(700)


def voices(walk, texts):
    """They talk to each other, and two of them show something."""
    walk.type(texts["talk"])
    walk.key("Enter")
    walk.wait(2200)
    walk.press("@JoinVoice")
    walk.wait(3600)
    walk.hover(-300, -10)
    walk.picture("voice")
    # In a real network, connections are not all the same.
    walk.say("weather")
    walk.wait()
    walk.press("@SeeConnections")
    walk.say("weather")
    walk.wait(700)
    walk.picture("connections", of="Connections")
    walk.press("Salim Al Harthy")
    walk.say("weather")
    walk.wait(700)
    walk.picture("connection", of="Connection")
    walk.key("Escape")
    # Both have a letter and a telly to press. The one who was asked last is large.
    walk.type(texts["show"])
    walk.key("Enter")
    walk.say("shows 2 60000")
    walk.wait(900)
    walk.press("@Watch #4")
    walk.wait(1800)
    walk.press("@Watch #2")
    walk.say("watched 2 60000")
    walk.wait(2000)
    walk.hover(480, 300)
    walk.picture("show")
    walk.press("@ShowIsOff")
    walk.wait(2000)
    walk.hover(-20, -10)
    walk.picture("choose", of="Show")
    walk.key("Escape")
    walk.press("@LeaveVoice")


def teach(walk, texts):
    """A class of one's own, in which somebody raises a hand."""
    walk.press("@Add", "@NewGroup")
    walk.type(texts["class"])
    walk.press("@AsClass", "Maya", "Salim Al Harthy", "عمر البلوشي", "نورة")
    # The telescope is what the first search for it finds.
    walk.press("@PickGroupPicture")
    walk.type("telescope")
    walk.key("Enter")
    walk.wait(300)
    walk.press("@Create")
    walk.wait(1200)
    walk.type(texts["talk"])
    walk.key("Enter")
    walk.wait(1500)
    walk.press("@JoinVoice")
    walk.wait(900)
    walk.type(texts["question"])
    walk.key("Enter")
    walk.wait(2500)
    walk.click(410, -18)
    walk.wait(700)
    walk.hover(-300, -10)
    walk.picture("class", of="Hands")
    walk.key("Escape")
    walk.press("@LeaveVoice")
    walk.wait(700)
    walk.open(texts["class"])
    walk.wait(700)
    # The rights are below the members.
    walk.scroll(140, 400, -6)
    walk.wait(700)
    walk.press("@RightsTitle")
    walk.wait(900)
    walk.hover(-20, -10)
    walk.picture("rights")
    walk.key("Escape")
    walk.wait(500)


def take_lessons(options, language, theme, before=""):
    """Those about who may do what."""
    walk = tour.Walk(language == "arabic", SIZE)
    beginning(walk)
    walk.key("Escape")
    teach(walk, TEXTS[language])
    walk.say("quit")
    tour.go(walk, options, language, theme)
    save(walk, options.pictures, before)


def take_plugins(options, language, theme, before=""):
    """What others have made for LANlah, and what comes of it in a conversation."""
    walk = tour.Walk(language == "arabic", SIZE)
    beginning(walk)
    walk.key("Escape")
    with tempfile.TemporaryDirectory(prefix="lanlah-plugins-") as folder:
        packed = tour.pack(options.lanlah.resolve(), Path(folder))
        if "dice" not in packed:
            sys.exit("the plugins have to be built first")
        walk.press("@Settings")
        walk.scroll(100, 400, -80)
        walk.press("@PagePlugins")
        walk.wait(500)
        walk.hover(100, 640)
        walk.say(f"drop {packed['dice'].as_posix()}")
        walk.wait(900)
        walk.hover(-200, -20)
        walk.picture("adding-a-plugin", of="AddPlugin")
        walk.press("@Add")
        walk.wait(1300)
        walk.press("@FindPlugins")
        walk.say(f"list {tour.LIST.as_posix()}")
        walk.wait(700)
        walk.press(TEXTS[language]["lab"])
        walk.wait(700)
        walk.hover(-200, -20)
        walk.picture("plugins")
        walk.key("Escape")
        walk.wait(500)
        group(walk)
        walk.type("/roll 3d6")
        walk.key("Enter")
        walk.wait(1500)
        walk.hover(-300, -10)
        walk.picture("dice")
        walk.say("quit")
        tour.go(walk, options, language, theme)
    save(walk, options.pictures, before)


def take_small(options, language, theme):
    """Those that are shown on phones, from a narrow window."""
    texts = TEXTS[language]
    walk = tour.Walk(language == "arabic", SMALL)
    walk.wait(5000)
    walk.size(*SMALL)
    walk.say("focus")
    walk.open("Friday gaming")
    walk.wait(700)
    walk.scroll(200, 300, -80)
    walk.wait(600)
    for message in texts["chat"]:
        walk.type(message)
        walk.key("Enter")
        walk.wait(900)
    walk.hover(20, -10)
    walk.wait(1500)
    walk.picture("chat-small")
    walk.open("Friday gaming")
    walk.wait(900)
    walk.scroll(200, 400, -80)
    walk.press("@Chain")
    walk.wait(1200)
    walk.hover(-20, -10)
    walk.picture("chain-small", of="Chain")
    walk.key("Escape")
    walk.open("Friday gaming")
    walk.wait(700)
    write(walk, texts["writing"], "writing-small")
    walk.type(texts["send"])
    walk.key("Enter")
    walk.wait(5000)
    walk.press("@Download")
    walk.wait(3600)
    walk.press("28.6 MB")
    walk.wait(1500)
    walk.hover(20, -10)
    walk.picture("file-details-small")
    walk.type(texts["talk"])
    walk.key("Enter")
    walk.wait(2200)
    walk.press("@JoinVoice")
    walk.wait(2600)
    walk.type(texts["show"])
    walk.key("Enter")
    walk.say("shows 2 60000")
    walk.wait(900)
    walk.press("@Watch #4")
    walk.wait(900)
    walk.press("@Watch #2")
    walk.say("watched 2 60000")
    walk.wait(2000)
    walk.hover(20, -10)
    walk.picture("show-small")
    walk.say("quit")
    tour.go(walk, options, language, theme, scale=SCALE)
    save(walk, options.pictures, "")


def take(options, language, theme, before=""):
    """Takes all pictures in one language."""
    texts = TEXTS[language]
    walk = tour.Walk(language == "arabic", SIZE)
    beginning(walk)
    walk.picture("home")
    group(walk)
    walk.picture("vote")
    chat(walk, *texts["chat"])
    # Until the last message is there.
    walk.wait(1500)
    walk.picture("chat")
    origin(walk)
    chain(walk)
    walk.hover(-300, -10)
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
    write(walk, texts["writing"])
    files(walk, texts)
    voices(walk, texts)
    walk.press("@Settings", "@PageGraphics")
    walk.wait(3500)
    walk.hover(-200, -20)
    walk.picture("graphics")
    walk.key("Escape")
    # Now the others leave, and after a while that is noticed.
    walk.open("عمر البلوشي")
    walk.wait(26000)
    for message in texts["away"]:
        walk.type(message)
        walk.key("Enter")
        walk.wait(1300)
    walk.hover(-300, -10)
    walk.picture("away")
    walk.say("quit")
    tour.go(walk, options, language, theme, leaves_after="graphics")
    save(walk, options.pictures, before)


def main():
    parser = tour.arguments(__doc__.splitlines()[0])
    parser.add_argument("--language", choices=TEXTS)
    parser.add_argument("--theme", choices=["dark", "light"], default="dark")
    parser.add_argument("--small", action="store_true", help="those for phones instead")
    options = parser.parse_args()
    if options.small:
        take_small(options, options.language or "english", options.theme)
    elif options.language:
        take(options, options.language, options.theme)
        take_lessons(options, options.language, options.theme)
        take_plugins(options, options.language, options.theme)
    else:
        for language, theme, before in [("english", "dark", ""), ("arabic", "light", "arabic-")]:
            take(options, language, theme, before)
            take_lessons(options, language, theme, before)
            take_plugins(options, language, theme, before)


def save(walk, folder, before):
    """Turns what the application saved into files for the documentation."""
    for number, name in enumerate(walk.pictures, start=1):
        source = folder / f"{number:02}-{name}.ppm"
        width, height, pixels = tour.read_ppm(source)
        tour.write_png(folder / f"{before}{name}.png", width, height, pixels)
        source.unlink()
        print(f"{before}{name}.png, {width} x {height}")


if __name__ == "__main__":
    main()
