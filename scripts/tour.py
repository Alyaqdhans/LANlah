"""Walks through LANlah like a person would and saves pictures of every screen.

    cargo build -p lanlah-app --features remote
    cargo build -p lanlah-engine --example company
    python scripts/tour.py <lanlah> <company> <folder for the pictures>

A company of simulated people joins in, so there is somebody to talk to. The walk
fails when the application does or warns about something, when it does not find
everybody, when the window is drawn although nothing happens, when a letter is not in
the fonts that come with LANlah, and when a picture is empty or shows the same as an
earlier one, which means that a click missed. It runs on every change, on Windows,
macOS and Linux.
`pictures.py` uses it for the pictures of the documentation.
"""

import argparse
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path

# Small enough for every screen the walk takes place on.
WIDTH, HEIGHT = 1000, 640
# The smallest window that LANlah allows.
SMALLEST = 420, 480
# Several orders are carried out for the same picture, which looks like a window that never
# comes to rest. And the screen of a test computer is not a real one.
EXPECTED = "consecutive RedrawRequested events|winit::platform_impl::linux::x11"
# Orders have to be drawn as well.
MOST_AT_REST = 8
# Without a driver for a graphics adapter, there is only one window on Windows.
MAKESHIFT = r"kind: Software, backends: \[Direct3D\]"
# Nothing there encodes pictures either, so the processor does.
HELPLESS = "the graphics adapter does not encode"
# The computers of GitHub are shared. Now and then they are too busy to remove every noise.
BUSY = "removing everything takes too long"
# Seconds after which the application must be stuck.
PATIENCE = 600
# Something to send that is there everywhere.
OWN = Path(__file__).resolve()
# A film that can be cut.
FILM = OWN.parents[1] / "crates/lanlah-engine/examples/harbour.mp4"
# The public list of plugins as it was once, so that nobody has to be asked for it.
LIST = OWN.with_name("plugins.json")
# What could be new in a version that nobody has written yet.
NEWER = OWN.with_name("newer.md")
# The pages of the settings and their phrases. One has the same word as the files that are sent.
PAGES = {"look": "PageAppearance", "chat": "PageChat", "notifications": "PageNotices",
         "files": "TrafficFiles", "voice": "PageVoice", "showing": "PageShow", "keys": "PageKeys",
         "graphics": "PageGraphics", "network": "PageNetwork", "storage": "PageStorage",
         "desktop": "PageDesktop", "plugins": "PagePlugins", "about": "PageAbout"}
TEXTS = {
    "english": {"name": "Rayan", "message": "See you all on **Friday**, I bring the `cables`",
                "group": "Weekend", "club": "Book club", "search": "friday", "emoji": "cat", "setting": "start",
                "year": "1 year"},
    "arabic": {"name": "ريان", "message": "أراكم يوم **الجمعة**، سأحضر الـ cables",
               "group": "ألعاب نهاية الأسبوع", "club": "نادي القراءة",
               "search": "friday", "emoji": "cat", "setting": "تشغيل",
               "year": "سنة واحدة"},
}


class Walk:
    """A list of orders for the application. Things are pressed by what they are called: `@Name`
    is a phrase of ours, whatever it is in the language of the window. Where that is not possible,
    a place is described for left to right and mirrored for Arabic. Negative numbers count from
    the far edge."""

    def __init__(self, is_mirrored, size):
        self.orders = []
        self.pictures = []
        self.is_mirrored = is_mirrored
        self.width, self.height = size

    def place(self, x, y):
        x = x if x >= 0 else self.width + x
        y = y if y >= 0 else self.height + y
        return f"{self.width - x if self.is_mirrored else x} {y}"

    def say(self, *orders):
        self.orders += orders

    def wait(self, milliseconds=450):
        self.say(f"wait {milliseconds}")

    def press(self, *names):
        """One after the other."""
        for name in names:
            self.say(f"press {name}")
            self.wait()

    def open(self, name):
        """Somebody or something in the list of conversations."""
        self.press(f"<{name}")

    def click(self, x, y):
        self.say(f"click {self.place(x, y)}")
        self.wait()

    def hover(self, x, y):
        self.say(f"move {self.place(x, y)}")
        self.wait()

    def menu(self, x, y):
        self.say(f"menu {self.place(x, y)}")
        self.wait()

    def scroll(self, x, y, lines):
        self.say(f"wheel {self.place(x, y)} {lines}")
        self.wait()

    def type(self, text):
        self.say("focus", f"type {text}")
        self.wait()

    def key(self, name):
        self.say(f"key {name}")
        self.wait(120)

    def size(self, width, height):
        self.say(f"size {width} {height}")
        self.width, self.height = width, height
        self.wait(700)

    def picture(self, name, of=None):
        """If it is one of a menu or a dialog, that has to be open."""
        if of:
            self.say(f"open {of}")
        self.pictures.append(name)
        self.say(f"shot {len(self.pictures):02}-{name}.ppm")


def tour(walk, texts, packed):
    """Every screen once."""
    walk.wait(1200)
    walk.size(walk.width, walk.height)
    # The line draws the window now. A slow computer takes its time for that, but a key ends it.
    walk.key("Escape")
    walk.wait()
    walk.picture("welcome")
    walk.press(texts["year"])
    walk.picture("how-long", of="KeepAll")
    walk.key("Escape")
    walk.wait()
    # The suggested name is selected, so typing replaces it.
    walk.type(texts["name"])
    walk.key("Enter")
    # Until everybody has been found.
    walk.wait(4500)
    walk.key("Escape")
    walk.wait(700)
    walk.picture("home")

    walk.open("Friday gaming")
    walk.picture("new-messages")
    # One of the first messages was corrected.
    walk.menu(480, 365)
    walk.picture("message-menu", of="Message")
    walk.press("@EarlierVersions")
    walk.picture("versions", of="Versions")
    walk.key("Escape")
    walk.menu(480, 365)
    walk.press("@Details")
    walk.picture("origin", of="Origin")
    walk.key("Escape")
    walk.scroll(700, 300, -80)
    walk.wait()
    walk.hover(700, 300)
    walk.picture("group")
    walk.open("Friday gaming")
    walk.hover(-200, -20)
    walk.picture("details")
    # The rules of the group are below its members.
    walk.scroll(140, 400, -6)
    walk.wait()
    walk.picture("details-below")
    walk.press("@RightsTitle")
    walk.wait()
    walk.picture("rights")
    walk.key("Escape")
    walk.wait()
    walk.scroll(140, 400, 80)
    walk.wait()
    walk.press("@PinnedMessages")
    walk.picture("pinned", of="Pinned")
    walk.key("Escape")
    # What holds the group together, and how long it keeps messages.
    walk.scroll(140, 400, -6)
    walk.wait()
    walk.press("@Chain")
    # The thread is woven while somebody looks at it.
    walk.wait(900)
    walk.picture("chain", of="Chain")
    walk.key("Escape")
    walk.press("@KeepMessages")
    walk.picture("keep", of="Keep")
    walk.key("Escape")
    # The others are waiting for this vote.
    walk.press("@Agree")
    walk.wait(700)
    walk.picture("agreed")
    # Who has voted when.
    walk.press("@VotesTitle")
    walk.wait()
    walk.picture("voters", of="Votes")
    walk.key("Escape")
    walk.press("@KeepMessages")
    walk.press("@ProposeRule")
    walk.wait()
    walk.click(300, 441)
    walk.picture("propose", of="Propose")
    walk.key("Escape")
    walk.open("Friday gaming")
    walk.say("away 28")
    walk.wait(900)
    walk.picture("catching-up")
    walk.say("away 100")
    walk.wait()

    walk.press("@Emoji")
    walk.picture("emoji", of="Emoji")
    walk.type(texts["emoji"])
    walk.picture("emoji-search", of="Emoji")
    walk.key("Escape")
    walk.type(texts["message"])
    walk.key("shift+Enter")
    walk.type("🎮 👍🏽 🇴🇲")
    walk.picture("writing")
    # Controls unfold above the text, and it can have all the room there is.
    walk.press("@Formatting")
    walk.picture("controls")
    walk.press("@Table")
    walk.picture("table-size", of="Table")
    walk.key("Enter")
    walk.key("ctrl+shift+e")
    walk.wait(700)
    walk.picture("writing-large")
    walk.key("Escape")
    walk.wait(700)
    walk.press("@Formatting")
    walk.key("ctrl+a")
    walk.key("Backspace")

    walk.press("@Add")
    walk.picture("new", of="New")
    walk.press("@NewGroup")
    walk.type(texts["group"])
    walk.press("Maya", "Salim Al Harthy")
    walk.picture("new-group", of="NewGroup")
    walk.key("Escape")
    walk.press("@Add", "@AddByAddress")
    walk.picture("add-by-address", of="AddAddress")
    walk.key("Escape")
    walk.press(texts["name"])
    walk.picture("availability", of="Availability")
    walk.key("Escape")
    walk.key("ctrl+k")
    walk.type(texts["search"])
    walk.wait()
    walk.picture("search")
    walk.key("Escape")

    # Two of them cannot reach each other, but the user could connect them.
    walk.say("apart ask")
    walk.wait(700)
    walk.picture("others-apart")
    # If it is about more of them, it is still one question, and the answer can be the last one.
    walk.say("apart several")
    walk.wait(700)
    walk.press("@BridgeSettle")
    walk.wait()
    walk.picture("nobody-asks-again")
    walk.press("@BridgeSettle")
    walk.say("apart open")
    walk.wait()
    walk.picture("others-connected")
    walk.press("@BridgeStop")
    walk.say("apart none")
    walk.wait(700)
    walk.press("@HomeAgain")
    walk.wait()
    walk.open("Friday gaming")

    walk.press("@Settings")
    walk.wait(900)
    walk.picture("settings-you")
    # Something is found by what it is called, and marked where it is.
    walk.click(150, 104)
    walk.type(texts["setting"])
    walk.picture("settings-search")
    walk.key("Enter")
    walk.wait(700)
    walk.picture("setting-found")
    walk.click(150, 104)
    walk.key("ctrl+a")
    walk.key("Backspace")
    for page, name in PAGES.items():
        if page in ("storage", "look"):
            # There are more than fit into a small window.
            walk.scroll(100, 400, -80 if page == "storage" else 80)
        walk.press(f"@{name}")
        # Looking for graphics adapters takes a while.
        walk.wait(3000 if page == "graphics" else 300)
        walk.picture(f"settings-{page}")
        if page == "storage":
            # Nobody says yes to that here.
            walk.scroll(700, 400, -80)
            walk.wait(700)
            walk.press("@Delete #2")
            walk.wait()
            walk.picture("leaving-for-good", of="Confirm")
            walk.key("Escape")
            walk.wait()
        if page == "plugins":
            plugins(walk, packed)
        if page == "about":
            changes(walk)
    # Once the line has arrived, nothing happens here, so nothing may be drawn.
    walk.wait(1000)
    walk.say("count")
    walk.wait(1500)
    walk.say("count")
    walk.key("Escape")
    if "dice" in packed:
        roll(walk)

    walk.open("عمر البلوشي")
    walk.type(texts["message"])
    walk.key("Enter")
    walk.wait(1800)
    walk.picture("direct")
    # What was deleted by mistake comes back.
    walk.menu(450, 455)
    walk.press("@Delete")
    walk.wait()
    walk.picture("deleted")
    walk.press("@Undo")
    walk.wait()
    walk.picture("not-deleted")

    # Whoever gets a telephone calls, and in a group they gather in its voice.
    walk.type("📞")
    walk.key("Enter")
    walk.wait(1300)
    walk.picture("called")
    walk.press("@AnswerCall")
    walk.wait(2200)
    walk.picture("talking")
    walk.press("@HangUp")
    walk.wait(900)
    walk.picture("hung-up")
    walk.open("Friday gaming")
    # Two of the others answer with everything Markdown can do.
    walk.type("📝")
    walk.key("Enter")
    walk.wait(1500)
    walk.picture("plan")
    walk.scroll(700, 300, 11)
    walk.picture("plan-above")
    files(walk)
    inside(walk)
    walk.type("📞")
    walk.key("Enter")
    walk.wait(2000)
    walk.picture("voice")
    walk.press("@JoinVoice")
    walk.wait(2500)
    # Others hear the noise around the user, and then nothing at all.
    walk.press("@NoiseIsRemoved")
    walk.wait(700)
    walk.picture("noise-kept")
    walk.press("@NoiseIsKept")
    # Every button with more to choose from has a menu.
    for button, menu in [("MicrophoneIsOn", "Microphone"), ("NoiseIsRemoved", "Noise"),
                         ("ShowIsOff", "Sharing")]:
        walk.say(f"right @{button}")
        walk.wait(700)
        walk.picture(f"menu-{menu.lower()}", of=menu)
        walk.key("Escape")
        walk.wait(300)
    walk.press("@SoundIsOn")
    walk.wait(700)
    walk.picture("voice-muted")
    walk.click(368, 52)
    walk.wait(700)
    walk.picture("volume", of="Person")
    walk.key("Escape")
    # How the connections are doing. Here all of them are perfect, so better pretend.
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

    # Some of the others show something as soon as they are asked to.
    walk.type("📺")
    walk.key("Enter")
    walk.say("shows 2 60000")
    walk.wait(900)
    walk.picture("shows")
    walk.click(-90, 52)
    walk.say("watched 1 60000")
    walk.wait(1200)
    walk.picture("watching")
    walk.hover(650, 250)
    walk.wait()
    walk.picture("watching-tools")
    # It can have a window of its own, and comes back when that is closed.
    walk.say("windows")
    walk.press("@DetachShow")
    walk.wait(2000)
    walk.say("switch")
    walk.wait()
    walk.say("move 300 300")
    walk.wait(200)
    walk.say("move 320 300")
    walk.wait()
    walk.picture("own-window")
    walk.say("switch")
    walk.press("@AttachShow")
    walk.wait(1500)
    walk.say("end")
    walk.press("@ShowIsOff")
    walk.wait(1500)
    walk.picture("what-to-show", of="Show")
    walk.click(370, 175)
    walk.wait(1500)
    walk.picture("showing")
    # By now, those who watch hand it to each other.
    walk.wait(3000)
    walk.press("@You", "@ShowDetails")
    walk.wait(1500)
    walk.picture("handed-on", of="Show")
    walk.key("Escape")
    walk.wait()
    # The circle next to the own letter says who all of them are.
    walk.press("@WhoWatches")
    walk.wait(700)
    walk.picture("watchers", of="Watchers")
    walk.key("Escape")
    walk.wait()
    walk.press("@ShowIsOn")
    walk.wait(700)
    walk.press("@Settings", "@PageVoice")
    walk.wait(700)
    walk.scroll(700, 400, -80)
    walk.picture("numbers")
    walk.key("Escape")

    student(walk)
    teacher(walk, texts)
    slow(walk, texts)
    gone(walk, texts)

    walk.size(500, walk.height)
    walk.picture("small-window")
    walk.open(texts["group"])
    walk.picture("small-window-details")
    walk.press("@Back")
    walk.picture("small-window-list")
    smallest(walk)
    walk.say("quit")


def gone(walk, texts):
    """One of the others goes offline two seconds after somebody has wished for that. The line is cut
    where she has stood, and breaks for whoever opens her chat. It closes when she is back."""
    def wish(what):
        walk.open(texts["group"])
        walk.type(what)
        walk.key("Enter")
        walk.press("@HomeAgain")

    # The first news about anybody also brings the news about a newer version.
    wish("🌙")
    walk.wait(3500)
    walk.press("@UpdateLater")
    wish("🌞")
    walk.wait(900)
    wish("🌙")
    walk.wait(1600)
    walk.picture("gone")
    walk.wait(1200)
    walk.picture("without-her")
    # The first one of them is in the list.
    walk.say("right نورة #2")
    walk.wait()
    walk.picture("somebody-away", of="Person")
    walk.press("@RemovePerson")
    walk.picture("remove-somebody")
    walk.press("@Cancel")
    walk.open("نورة")
    walk.picture("line-breaks")
    walk.type("👋")
    walk.key("Enter")
    wish("🌞")
    walk.open("نورة")
    walk.wait(1300)
    walk.picture("line-is-whole")
    walk.open(texts["group"])


def smallest(walk):
    """All settings in the smallest window there can be. No button may lose its words there."""
    walk.size(*SMALLEST)
    walk.press("@Settings")
    walk.wait(700)
    for page, name in PAGES.items():
        if page in ("keys", "look"):
            walk.scroll(100, 300, -80 if page == "keys" else 80)
        walk.press(f"@{name}")
        for step in range(9):
            walk.say("words", f"wheel {walk.place(200, 300)} -4", "wait 60")
            if (page, step) == ("storage", 0):
                walk.wait()
                walk.picture("smallest-window")
        walk.press("@Back")


def changes(walk):
    """What is new in every version, and in one that is newer than this."""
    walk.press("@WhatsNew")
    walk.wait()
    walk.picture("changes", of="Changes")
    walk.scroll(500, 300, -12)
    walk.picture("older-changes", of="Changes")
    walk.key("Escape")
    walk.wait()
    walk.say(f"release {NEWER.as_posix()}")
    walk.wait()
    walk.picture("newer-version")
    walk.press("@WhatsNew")
    walk.wait()
    walk.picture("newer-changes", of="Changes")
    walk.press("@UpdateNow")
    walk.wait()
    walk.picture("update-comes", of="Changes")
    walk.key("Escape")
    walk.wait()


def plugins(walk, packed):
    """What others have made for LANlah, and what comes of adding it."""
    walk.press("@FindPlugins")
    walk.picture("plugins-question")
    walk.say(f"list {LIST.as_posix()}")
    walk.wait(700)
    walk.picture("plugins-list")
    walk.click(500, 345)
    walk.wait()
    walk.picture("plugin-offered")
    walk.press("@PluginsYours")
    for name, path in packed.items():
        # The question appears where the pointer is.
        walk.hover(100, 560)
        walk.say(f"drop {path.as_posix()}")
        walk.wait(900)
        walk.picture(f"adding-{name}", of="AddPlugin")
        walk.press("@Add")
        walk.wait(1300)
        walk.picture(f"added-{name}")


def roll(walk):
    """Dice in a conversation, which others roll along with."""
    walk.wait()
    walk.type("/ro")
    walk.picture("commands")
    walk.key("Enter")
    walk.type("3d6")
    walk.key("Enter")
    walk.wait(1200)
    walk.picture("card")
    walk.click(-168, -63)
    walk.click(700, 520)
    walk.wait(700)
    walk.picture("panel", of="Panel")
    walk.key("Escape")
    walk.wait()


def student(walk):
    """A class that somebody else holds."""
    walk.type("🎓")
    walk.key("Enter")
    walk.wait(3500)
    walk.open("Physics")
    walk.wait(900)
    walk.picture("class")
    walk.press("@JoinAndWatch")
    walk.wait(900)
    walk.press("@HandToWrite")
    walk.wait()
    walk.picture("raise-a-hand", of="Wish")
    walk.press("@HandToSpeak")
    walk.wait(700)
    walk.picture("hand-raised")
    # The teacher sees it, and says yes.
    walk.wait(2000)
    walk.picture("may-speak")
    walk.press("@LeaveVoice")
    walk.wait(700)


def teacher(walk, texts):
    """A class of one's own."""
    walk.press("@Add", "@NewGroup")
    walk.type(texts["group"])
    walk.press("@AsClass", "Maya", "Salim Al Harthy", "نورة")
    walk.picture("new-class", of="NewGroup")
    walk.press("@Create")
    walk.wait(1200)
    walk.type("🌍")
    walk.key("Enter")
    walk.wait(1500)
    walk.click(410, 622)
    walk.wait()
    walk.picture("raised-hands", of="Hands")
    walk.key("Escape")
    walk.open(texts["group"])
    walk.wait()
    walk.open("Maya")
    walk.wait()
    walk.picture("student", of="Person")
    walk.press("@Role")
    walk.wait()
    walk.picture("roles", of="Role")
    walk.key("Escape")
    walk.scroll(140, 400, -5)
    walk.wait()
    walk.press("@RightsTitle")
    walk.wait()
    walk.press("@RightPin")
    walk.wait()
    walk.picture("rights-changed")
    walk.press("@Save")
    walk.wait(900)
    walk.scroll(450, 400, -80)
    walk.wait()
    walk.picture("limits")
    walk.key("Escape")
    walk.wait()
    walk.open(texts["group"])
    walk.wait()


def slow(walk, texts):
    """Groups in which everybody waits between two messages."""
    walk.press("@Add", "@NewGroup")
    walk.type(texts["club"])
    walk.press("Maya", "Salim Al Harthy", "@Create")
    walk.wait(1200)
    walk.open(texts["club"])
    walk.wait()
    walk.scroll(140, 400, -5)
    walk.wait()
    walk.press("@SlowMode")
    walk.picture("slow-mode", of="Slow")
    walk.key("Escape")
    # The details make room for the list again.
    walk.open(texts["club"])
    walk.wait()
    # Whoever has left a group can do without it, and is not in there any more then.
    walk.say(f"right <{texts['club']}")
    walk.wait()
    walk.press("@LeaveGroup", "@LeaveGroup")
    walk.wait()
    walk.say(f"right <{texts['club']}")
    walk.wait()
    walk.picture("left-group", of="Conversation")
    walk.press("@RemoveGroup", "@Remove")
    walk.wait()
    walk.picture("removed-group")
    # Whoever looks after the other group slows it down as soon as somebody asks for that.
    walk.open("Friday gaming")
    walk.type("⏳")
    walk.key("Enter")
    walk.wait(1500)
    walk.type(texts["message"])
    walk.key("Enter")
    walk.wait(700)
    walk.picture("slowed-down")
    walk.open(texts["group"])
    walk.wait()


def files(walk):
    """Everything about sending something."""
    walk.press("@Attach")
    walk.picture("attach", of="Attach")
    walk.key("Escape")
    # The others send a few files, a folder and a film.
    walk.type("📎")
    walk.key("Enter")
    # Some systems look into every new file, which can take a while for a film.
    walk.say("file 60000 harbour trailer.mp4")
    walk.wait(2500)
    walk.hover(-5, 200)
    walk.picture("files")
    # The film is only fetched if somebody wants it.
    walk.press("@Download")
    walk.wait(1200)
    walk.hover(-5, 200)
    walk.picture("downloading")
    # Who has which parts of it.
    walk.press("28.6 MB")
    walk.wait(1200)
    walk.hover(-5, 200)
    walk.picture("file-details")
    walk.press("28.6 MB")
    walk.wait()
    # It plays right here.
    walk.press("@PlayFilm")
    walk.wait(2500)
    walk.hover(-5, 200)
    walk.picture("film")
    walk.say("right @PlayFilm")
    walk.wait()
    walk.picture("film-menu", of="File")
    walk.key("Escape")
    walk.press("@FillScreen")
    walk.wait(900)
    walk.hover(500, 300)
    walk.picture("film-large")
    walk.key("Escape")
    walk.wait(700)
    walk.press("@PlayFilm")
    walk.say(f"hold {OWN.as_posix()}")
    walk.wait()
    walk.picture("holding")
    walk.say(f"drop {OWN.as_posix()}", f"drop {OWN.parent.as_posix()}", f"drop {FILM.as_posix()}")
    walk.wait(2500)
    walk.picture("about-to-send")
    # Only a part of the film.
    walk.press("@CutFilm")
    walk.wait(2500)
    walk.picture("cutting")
    walk.say(f"drag 26 {walk.height - 120} 300 {walk.height - 120}",
             f"drag {walk.width - 27} {walk.height - 120} 700 {walk.height - 120}")
    walk.wait(900)
    walk.picture("cut")
    walk.press("@TakePart")
    walk.wait(1500)
    walk.hover(-5, 200)
    walk.picture("part-of-a-film")
    walk.key("Enter")
    walk.wait(1500)
    walk.picture("sent")
    walk.type("🎨")
    walk.key("Enter")
    # A slow computer needs a while to paint them.
    walk.say("pictures 5 60000")
    walk.wait(1500)
    walk.hover(-5, 200)
    walk.picture("pictures")
    walk.click(480, -260)
    walk.wait(900)
    walk.picture("viewer")
    walk.key("Right" if walk.is_mirrored else "Left")
    walk.wait(700)
    walk.scroll(500, 250, 5)
    walk.wait(700)
    walk.picture("closer")
    walk.key("Escape")
    walk.wait(500)


def inside(walk):
    """Some files out of a folder."""
    walk.type("📁")
    walk.key("Enter")
    walk.say("file 60000 summer festival")
    walk.wait(1500)
    walk.press("@LookInside")
    walk.wait(900)
    walk.hover(-5, 200)
    walk.picture("inside")
    # A folder in another one, and a single file.
    walk.press("Photos")
    walk.press("@PickFolder #3", "قائمة الضيوف.xlsx")
    walk.hover(-5, 200)
    walk.picture("picked")
    walk.type("fire")
    walk.wait()
    walk.picture("found-inside")
    walk.press("@Download")
    walk.say("here 60000 summer festival")
    walk.wait(900)
    walk.hover(-5, 200)
    walk.picture("some-of-it")
    # What is here can be opened, and there is more to choose.
    walk.press("@PickMore")
    walk.wait(900)
    walk.press("Photos", "Friday")
    walk.say("right IMG_0008.jpg")
    walk.wait()
    walk.picture("file-inside", of="Inside")
    walk.key("Escape")
    walk.key("Escape")
    walk.wait()


def pack(lanlah, folder, names=("shore", "dice")):
    """Packs some of the plugins next to this folder. Without the target for them nobody can build
    those that have code, and then the walk does without them."""
    packed = {}
    for name in names:
        target = folder / f"{name}.lanlah"
        command = [lanlah, "plugin", "pack", OWN.parents[1] / "plugins" / name, target]
        done = subprocess.run([*command, "--data", folder], capture_output=True, check=False)
        if done.returncode == 0:
            packed[name] = target
    return packed


def read_ppm(path):
    """Width, height and pixels of a picture."""
    data = path.read_bytes()
    header = re.match(rb"P6\s+(\d+)\s+(\d+)\s+255\s", data)
    if not header:
        sys.exit(f"{path.name} is not a picture")
    return int(header[1]), int(header[2]), data[header.end():]


def write_png(path, width, height, pixels):
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    stride = width * 3
    rows = b"".join(b"\0" + pixels[at:at + stride] for at in range(0, stride * height, stride))
    path.write_bytes(b"\x89PNG\r\n\x1a\n"
                     + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))


def is_empty(pixels):
    """Whether there are next to no different colours."""
    return len({pixels[at:at + 3] for at in range(0, len(pixels) - 2, 3 * 37)}) < 12


def start_company(program, folder, network):
    """Starts the others and returns them with the networks they stay away from."""
    command = [program, folder / "company"] + ([network] if network else [])
    # Whoever uses this computer may have LANlah open, and must not meet anybody of them. Neither may
    # another walk that takes place at the same time.
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as free:
        free.bind(("", 0))
        port = free.getsockname()[1]
    environment = os.environ | {"LANLAH_DISCOVERY": str(port)}
    company = subprocess.Popen(command, stdout=subprocess.PIPE, encoding="utf-8", env=environment)
    ignored = company.stdout.readline().strip() + f"\ndiscovery_port = {port}"
    # Nobody else reads what they print.
    threading.Thread(target=company.stdout.read, daemon=True).start()
    return company, ignored


def arguments(description):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("lanlah", type=Path)
    parser.add_argument("company", type=Path)
    parser.add_argument("pictures", type=Path)
    parser.add_argument("--network", help="stay on this network, by the name of its adapter")
    parser.add_argument("--settings", default="", help="more lines for the settings")
    return parser


def go(walk, options, language, theme, has_name=True, leaves_after=None, upload=0, scale=100,
       opening=False):
    """Takes a walk. The others leave after the picture with this name, and only so many megabits
    per second leave the application. Everything can be larger, in percent, and the line can
    draw the window at the start. Returns what it wrote, how it ended and how long it took."""
    pictures = options.pictures.resolve()
    pictures.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix="lanlah-tour-"))
    company, ignored = start_company(options.company.resolve(), folder, options.network)
    if leaves_after:
        picture = pictures / f"{walk.pictures.index(leaves_after) + 1:02}-{leaves_after}.ppm"
        picture.unlink(missing_ok=True)

        def leave():
            while company.poll() is None and not picture.exists():
                time.sleep(0.2)
            company.terminate()

        threading.Thread(target=leave, daemon=True).start()
    try:
        data = folder / "own"
        data.mkdir()
        (data / "settings.toml").write_text("\n".join([
            "[profile]", f'name = "{TEXTS[language]["name"] if has_name else ""}"',
            "[appearance]", f'language = "{language}"', f'theme = "{theme}"',
            f"opening = {str(opening).lower()}", f"scale = {scale}",
            "[network]", ignored, f"upload = {upload}", options.settings, ""]), "utf-8")
        started = time.monotonic()
        command = [options.lanlah.resolve(), "--data", data]
        try:
            application = subprocess.run(
                command, input="\n".join(walk.orders) + "\n", encoding="utf-8", cwd=pictures,
                timeout=PATIENCE, stderr=subprocess.PIPE, check=False)
        except subprocess.TimeoutExpired:
            application = subprocess.CompletedProcess(command, "nothing, it was stuck", stderr="")
        took = time.monotonic() - started
        log = "\n".join(file.read_text("utf-8") for file in sorted((data / "logs").glob("*.log")))
    finally:
        company.terminate()
        company.wait()
    shutil.rmtree(folder, ignore_errors=True)
    if missed := re.findall(r"(?:that is not open|nothing is called that|it has not come).*", log):
        sys.exit("a click missed: " + "\n".join(missed))
    return log, application, took


def main():
    parser = arguments(__doc__.splitlines()[0])
    parser.add_argument("--language", choices=TEXTS, default="english")
    parser.add_argument("--theme", choices=["dark", "light"], default="dark")
    parser.add_argument("--size", type=int, nargs=2, default=[WIDTH, HEIGHT],
                        help="width and height of the window")
    options = parser.parse_args()
    pictures = options.pictures.resolve()
    walk = Walk(options.language == "arabic", options.size)
    with tempfile.TemporaryDirectory(prefix="lanlah-plugins-") as folder:
        packed = pack(options.lanlah.resolve(), Path(folder))
        tour(walk, TEXTS[options.language], packed)
        # That is not enough to send a show to four people, so they have to help.
        log, application, took = go(walk, options, options.language, options.theme,
                                    has_name=False, upload=10, opening=True)

    problems = [] if "shore" in packed else ["a plugin could not be packed"]
    if application.returncode != 0:
        problems.append(f"the application ended with {application.returncode}\n{application.stderr}")
    met = len(set(re.findall(r"connected peer=(\S+)", log)))
    if met < 4:
        problems.append(f"only {met} of 4 people were found")
    expected = [EXPECTED]
    if re.search(MAKESHIFT, log):
        expected.append(HELPLESS)
    if "CI" in os.environ:
        expected.append(BUSY)
    problems += [line for line in log.splitlines() if re.search(r"^\S+ +(WARN|ERROR) ", line)
                 and not re.search("|".join(expected), line)]
    if "read the fonts of the system" in log:
        problems.append("something has letters that are not in our own fonts")
    drawn = [int(count) for count in re.findall(r"drawn since the last time pictures=(\d+)", log)]
    if not drawn or drawn[-1] > MOST_AT_REST:
        problems.append(f"the window was drawn {drawn[-1:]} times while nothing happened")
    seen = {}
    for number, name in enumerate(walk.pictures, start=1):
        source = pictures / f"{number:02}-{name}.ppm"
        if not source.exists():
            if name != "own-window" or not re.search(MAKESHIFT, log):
                problems.append(f"there is no picture of {name}")
            continue
        width, height, pixels = read_ppm(source)
        write_png(source.with_suffix(".png"), width, height, pixels)
        source.unlink()
        if is_empty(pixels):
            problems.append(f"the picture of {name} is empty")
        earlier = seen.setdefault(zlib.crc32(pixels), name)
        if earlier != name:
            problems.append(f"the picture of {name} shows the same as {earlier}")
    adapter = re.search(r"drawing the window.*", log)
    print(f"{len(walk.pictures)} pictures in {took:.0f} s, {met} people found, "
          f"drawn at rest: {drawn[-1:]}; {adapter[0] if adapter else 'nothing was drawn'}")
    if problems:
        print(log, file=sys.stderr)
        sys.exit("\n".join(problems))


if __name__ == "__main__":
    main()
