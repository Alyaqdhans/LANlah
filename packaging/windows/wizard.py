"""Writes the pages of the MSI package, in English and in Arabic.

    python packaging/windows/wizard.py <wizard.wxs>

They look like those of every other setup, because Windows draws them itself. It knows neither
mirrored windows nor more than one language in a package. So every page is written twice, the
first one has a button for the other language, and what is said here for left to right is turned
around for Arabic. Positions are in the units of Windows Installer: about a pixel and a third.
"""

import sys
import xml.etree.ElementTree as xml
from pathlib import Path

HOME = "https://github.com/Alyaqdhans/LANlah"
WIDTH, HEIGHT = 370, 270
# How high the head of a page is, where the buttons begin, and how large they are.
HEAD, FOOT, BUTTON = 44, 234, (56, 17)
# Where a page begins, and how wide it is. The first and the last one have a picture next to them.
INNER, OUTER = (25, 320), (135, 220)
LANGUAGES = "en", "ar"
IS_ARABIC = {"en": "NOT ARABIC", "ar": "ARABIC"}
# What can be switched on and off: features, and what their boxes say.
CHOICES = {
    "StartMenu": ("In the &start menu", "في قائمة ا&بدأ"),
    "Desktop": ("On the &desktop", "على &سطح المكتب"),
    "Firewall": ("Let people on your network reach you (allows LANlah in Windows &Firewall)",
                 "السماح للموجودين على شبكتك بالوصول إليك (في &جدار حماية Windows)"),
    "Terminal": ("Make the lanlah command available in &terminals (adds its folder to PATH)",
                 "إتاحة الأمر lanlah في سطر الأ&وامر (يضيف مجلده إلى PATH)"),
}
NEXT, BACK = ("&Next", "ال&تالي"), ("&Back", "ال&سابق")
CANCEL, CLOSE = ("Cancel", "إلغاء"), ("Close", "إغلاق")


def element(parent, tag, text=None, **attributes):
    one = xml.SubElement(parent, tag, {name: str(value) for name, value in attributes.items()
                                       if value is not None})
    one.text = text
    return one


def styled(style, texts):
    return tuple(f"{{\\{style}}}{text}" for text in texts)


class Page:
    """A page in one language, or in both if Windows allows only one for this moment."""

    # The properties of all boxes so far. Only the first box of each may bring it along.
    boxes = set()

    def __init__(self, parent, name, language=None, width=WIDTH, height=HEIGHT, **attributes):
        self.languages = [language] if language else LANGUAGES
        self.width = width
        self.left, self.room = INNER
        title = {"en": "LANlah [ProductVersion] Setup", "ar": "إعداد LANlah [ProductVersion]"}
        self.dialog = element(parent, "Dialog", Id=f"{name}_{language}" if language else name,
                              Width=width, Height=height,
                              Title=title.get(language, "LANlah [ProductVersion]"), **attributes)

    def add(self, kind, name, place, texts=None, events=(), only=None, is_default=False,
            is_text=True, **attributes):
        """Something at a place: `x, y, width, height`. What it says is given in both languages,
        and it can be there `only` under a condition. Returns what was added."""
        x, y, width, height = place
        added = []
        for number, language in enumerate(LANGUAGES):
            if language not in self.languages:
                continue
            is_shared, is_mirrored = len(self.languages) > 1, language == "ar"
            conditions = [IS_ARABIC[language]] if is_shared else []
            conditions += [only] if only else []
            if is_mirrored and is_text:
                attributes["RightToLeft"] = "yes"
                # What is on a button is always in its middle.
                attributes["RightAligned"] = "yes" if kind != "PushButton" else None
            if kind == "CheckBox" and attributes.get("Property") in self.boxes:
                attributes["CheckBoxPropertyRef"] = attributes.pop("Property")
                attributes.pop("CheckBoxValue", None)
            elif kind == "CheckBox":
                self.boxes.add(attributes.get("Property"))
                # What the property is while the box is on. Without it, the box never changes.
                attributes["CheckBoxValue"] = "1"
            control = element(
                self.dialog, "Control", Type=kind, Id=f"{name}_{language}" if is_shared else name,
                X=self.width - x - width if is_mirrored else x, Y=y, Width=width, Height=height,
                Text=texts[number] if isinstance(texts, tuple) else texts,
                Hidden="yes" if conditions else None,
                Default="yes" if is_default and language == self.languages[0] else None,
                **attributes)
            for event, value, condition in events:
                what = {"Property": event[1:-1]} if event.startswith("[") else {"Event": event}
                element(control, "Publish", condition or "1", Value=value, **what)
            if conditions:
                self.show(control, " AND ".join(f"({one})" for one in conditions), is_default)
            added.append(control)
        return added

    @staticmethod
    def show(control, condition, is_default):
        element(control, "Condition", condition, Action="show")
        element(control, "Condition", f"NOT ({condition})", Action="hide")
        if control.get("Type") in ("PushButton", "CheckBox", "PathEdit"):
            # What is only hidden can still be reached with the keyboard.
            element(control, "Condition", condition, Action="enable")
            element(control, "Condition", f"NOT ({condition})", Action="disable")
        if is_default:
            element(control, "Condition", condition, Action="default")

    def text(self, name, y, texts, height=24, only=None, **attributes):
        self.add("Text", name, (self.left, y, self.room, height), texts, only=only, NoPrefix="yes",
                 **attributes)

    def inner(self):
        """A page with a head."""
        self.add("Bitmap", "Head", (0, 0, WIDTH, HEAD), ("Head_en", "Head_ar"), is_text=False)
        self.add("Line", "HeadLine", (0, HEAD, WIDTH, 0), is_text=False)
        self.add("Line", "FootLine", (0, FOOT, WIDTH, 0), is_text=False)
        return self

    def head(self, title, about, only=None, name=""):
        """What the head of a page says."""
        behind = dict(only=only, Transparent="yes", NoPrefix="yes")
        self.add("Text", f"Title{name}", (15, 7, 290, 15), styled("Heading", title), **behind)
        self.add("Text", f"About{name}", (25, 22, 280, 18), about, **behind)

    def outer(self):
        """A page with a picture next to it, for the beginning and the end."""
        self.left, self.room = OUTER
        self.add("Bitmap", "Picture", (0, 0, WIDTH, FOOT), ("Page_en", "Page_ar"), is_text=False)
        self.add("Line", "FootLine", (0, FOOT, WIDTH, 0), is_text=False)
        return self

    def title(self, texts, only=None, name="Title"):
        self.text(name, 20, styled("Title", texts), 40, only, Transparent="yes")

    def heading(self, name, y, texts):
        self.text(name, y, styled("Heading", texts), 12)

    def box(self, name, y, prop, texts, only=None):
        """Something to switch on or off."""
        self.add("CheckBox", name, (self.left + 4, y, self.room - 4, 14), texts, only=only,
                 Property=prop)

    def button(self, name, place, texts, *events, **more):
        """A button at the foot. Next to each other from the far edge: 0, 1 and 2."""
        x = (304, 236, 180)[place]
        added = self.add("PushButton", name, (x, 243, *BUTTON), texts, events, **more)
        # The keyboard begins with what most people press.
        if more.get("is_default"):
            for control in reversed(added):
                self.dialog.remove(control)
                self.dialog.insert(0, control)

    def cancel(self, texts=CANCEL, **more):
        self.button("Cancel", 0, texts, ("EndDialog", "Exit", None), Cancel="yes", **more)


def begin(task):
    """What every button does that lets something begin."""
    return ("[Task]", task, None), ("[HasBegun]", "1", None), ("EndDialog", "Return", None)


def welcome(ui, language):
    page = Page(ui, "Welcome", language).outer()
    page.title(("Welcome to the LANlah setup", "مرحبًا بك في إعداد LANlah"))
    page.text("Lead", 66, (
        "This installs LANlah [ProductVersion] on your computer.",
        "سيُثبَّت LANlah [ProductVersion] على جهازك."), 12, Transparent="yes")
    page.text("What", 86, (
        "LANlah connects you to everyone on your network: voice calls, screen sharing, files and "
        "chat. No server, no account.",
        "يصلك LANlah بكل من على شبكتك: مكالمات صوتية ومشاركة شاشة وملفات ودردشة، بلا خادم وبلا "
        "حساب."), 40, Transparent="yes")
    page.text("Go", 134, ("Press Next to continue.", "اضغط «التالي» للمتابعة."), 12,
              Transparent="yes")
    page.text("Licence", 212, ("Free software under the GNU GPL 3", "برنامج حر برخصة GNU GPL 3"), 12,
              Transparent="yes")
    other = LANGUAGES[1 - LANGUAGES.index(language)]
    # The name of a language is always written in that language.
    page.add("PushButton", "Language", (15, 243, *BUTTON), ("العربية", "English"),
             [("[ARABIC]", "1" if other == "ar" else "{}", None),
              ("NewDialog", f"Welcome_{other}", None)], is_text=False)
    page.button("Next", 1, NEXT, ("NewDialog", f"Folder_{language}", None), is_default=True)
    page.cancel()


def update(ui, language):
    page = Page(ui, "Update", language).outer()
    page.title(("Update LANlah", "تحديث LANlah"))
    page.text("Lead", 66, (
        "This updates LANlah to version [ProductVersion]. Your messages, settings and shortcuts "
        "stay as they are.",
        "سيُحدَّث LANlah إلى الإصدار [ProductVersion]. وتبقى رسائلك وإعداداتك واختصاراتك كما هي."), 40,
              Transparent="yes")
    page.text("Closing", 110, (
        "If LANlah is running, it closes for the update and opens again afterwards.",
        "إن كان LANlah يعمل فسيُغلق أثناء التحديث ثم يُفتح من جديد."), 40, Transparent="yes")
    page.button("Options", 2, ("&Options", "&خيارات"), ("NewDialog", f"Folder_{language}", None))
    page.button("Update", 1, ("&Update", "&تحديث"), *begin("update"), is_default=True,
                ElevationShield="yes")
    page.cancel()


def folder(ui, language):
    page = Page(ui, "Folder", language).inner()
    page.head(("Choose a folder", "اختيار المجلد"),
              ("Where should LANlah be installed?", "أين تريد تثبيت LANlah؟"))
    page.text("Lead", 58, (
        "LANlah will be installed in the folder below. To choose another one, press Change.",
        "سيُثبَّت LANlah في المجلد أدناه. لاختيار مجلد آخر اضغط «تغيير»."))
    # Paths are read from left to right everywhere.
    page.add("PathEdit", "Path", (25, 90, 256, 17), is_text=False, Property="INSTALLFOLDER")
    page.add("PushButton", "Change", (289, 90, *BUTTON), ("&Change…", "ت&غيير…"),
             [("SpawnDialog", f"Browse_{language}", None)])
    page.text("Space", 214, ("It needs about $(var.Megabytes) MB of space.",
                             "يحتاج إلى نحو $(var.Megabytes) ميغابايت من المساحة."), 12)
    page.button("Back", 2, BACK,
                ("NewDialog", f"Welcome_{language}", "NOT WIX_UPGRADE_DETECTED"),
                ("NewDialog", f"Update_{language}", "WIX_UPGRADE_DETECTED"))
    page.button("Next", 1, NEXT, ("SetTargetPath", "INSTALLFOLDER", None),
                ("NewDialog", f"Options_{language}", None), is_default=True)
    page.cancel()


def browse(ui, language):
    page = Page(ui, "Browse", language).inner()
    page.head(("Choose a folder", "اختيار المجلد"),
              ("Open the folder that LANlah should go into.", "افتح المجلد الذي تريد تثبيت LANlah فيه."))
    lists = dict(Property="INSTALLFOLDER", is_text=False)
    page.add("DirectoryCombo", "Drives", (25, 56, 196, 80), Fixed="yes", Remote="yes", **lists)
    page.add("PushButton", "Up", (227, 55, *BUTTON), ("&Up", "أ&على"),
             [("DirectoryListUp", "0", None)])
    page.add("PushButton", "New", (289, 55, *BUTTON), ("&New folder", "مجلد &جديد"),
             [("DirectoryListNew", "0", None)])
    page.add("DirectoryList", "Folders", (25, 78, 320, 118), Sunken="yes", **lists)
    page.add("Text", "Name", (25, 207, 40, 12), ("Folder:", "المجلد:"), NoPrefix="yes")
    page.add("PathEdit", "Path", (69, 204, 276, 17), **lists)
    page.button("OK", 1, ("OK", "موافق"), ("SetTargetPath", "INSTALLFOLDER", None),
                ("EndDialog", "Return", None), is_default=True)
    page.button("Cancel", 0, CANCEL, ("Reset", "0", None), ("EndDialog", "Return", None),
                Cancel="yes")


def options(ui, language):
    page = Page(ui, "Options", language, TrackDiskSpace="yes").inner()
    page.head(("Shortcuts and options", "الاختصارات والخيارات"),
              ("What else should be set up?", "ماذا تريد أن يُعَدّ أيضًا؟"))
    page.heading("Shortcuts", 58, ("Shortcuts:", "الاختصارات:"))
    page.heading("Network", 108, ("Network:", "الشبكة:"))
    page.heading("Terminals", 144, ("Command line:", "سطر الأوامر:"))
    for feature, y in zip(CHOICES, (71, 86, 121, 157)):
        page.box(feature, y, f"Wants{feature}", CHOICES[feature])
    page.text("Go", 212, ("Press Install to begin.", "اضغط «تثبيت» للبدء."), 12, "NOT Installed")
    page.button("Back", 2, BACK, ("NewDialog", f"Folder_{language}", "NOT Installed"),
                ("NewDialog", f"Installed_{language}", "Installed"))
    before = []
    for feature in CHOICES:
        before += [("AddLocal", feature, f"Wants{feature}"),
                   ("Remove", feature, f"NOT Wants{feature}")]
    before.append(("SpawnWaitDialog", f"Wait_{language}", "CostingComplete = 1"))
    for name, texts, task, when in [
            ("Install", ("&Install", "ت&ثبيت"), "install",
             "NOT Installed AND NOT WIX_UPGRADE_DETECTED"),
            ("Update", ("&Update", "&تحديث"), "update",
             "NOT Installed AND WIX_UPGRADE_DETECTED"),
            ("Apply", ("&Apply", "ت&طبيق"), "change", "Installed")]:
        page.button(name, 1, texts, *before, *begin(task), only=when, is_default=True,
                    ElevationShield="yes")
    page.cancel()


def installed(ui, language):
    page = Page(ui, "Installed", language).inner()
    page.head(("LANlah is already installed", "LANlah مثبّت على هذا الجهاز"),
              ("What would you like to do?", "ماذا تريد أن تفعل؟"))
    for place, (name, texts, about, events, more) in enumerate([
            ("Change", ("&Change", "ت&غيير"),
             ("Add or remove shortcuts, the firewall rule and the lanlah command.",
              "إضافة الاختصارات وقاعدة جدار الحماية والأمر lanlah أو إزالتها."),
             [("NewDialog", f"Options_{language}", None)], {}),
            ("Repair", ("&Repair", "إ&صلاح"),
             ("Put back files that are missing or damaged.", "استعادة الملفات المفقودة أو التالفة."),
             [("ReinstallMode", "ecmus", None), ("Reinstall", "ALL", None), *begin("repair")],
             {"ElevationShield": "yes"}),
            ("Remove", ("Re&move", "إ&زالة"),
             ("Remove LANlah from this computer.", "إزالة LANlah من هذا الجهاز."),
             [("NewDialog", f"Remove_{language}", None)], {})]):
        y = 64 + place * 44
        page.add("PushButton", name, (25, y, 72, 17), texts, events, **more)
        page.add("Text", f"About{name}", (109, y + 3, 236, 24), about, NoPrefix="yes")
    page.cancel(CLOSE, is_default=True)


def remove(ui, language):
    page = Page(ui, "Remove", language).inner()
    page.head(("Remove LANlah", "إزالة LANlah"),
              ("LANlah will be removed from this computer.", "سيُزال LANlah من هذا الجهاز."))
    page.text("Question", 58, ("Do you want to delete your data as well?",
                               "هل تريد حذف بياناتك أيضًا؟"), 12)
    page.box("Data", 74, "REMOVEDATA", (
        "Yes, &delete everything: my ID, messages, settings and small files",
        "نعم، ا&حذف كل شيء: معرّفي ورسائلي وإعداداتي والملفات الصغيرة"))
    page.text("Kept", 100, (
        "If you leave this unchecked, everything will still be there when you install LANlah again.",
        "إن لم تحدد هذا الخيار فستجد كل شيء كما تركته عندما تثبّت LANlah من جديد."),
              only="NOT REMOVEDATA")
    page.text("Warning", 100, (
        "This can't be undone. If you come back, others will see you as a new person.",
        "لا يمكن التراجع عن ذلك. وإن عدت فستظهر للآخرين كشخص جديد."), only="REMOVEDATA")
    page.text("Downloads", 130, ("Files you've downloaded stay in any case.",
                                 "وتبقى الملفات التي نزّلتها في كل الأحوال."), 12)
    page.button("Back", 2, BACK, ("NewDialog", f"Installed_{language}", None))
    page.button("Remove", 1, ("&Remove", "إ&زالة"), ("Remove", "ALL", None), *begin("remove"),
                ElevationShield="yes")
    page.cancel(is_default=True)


# What is being done, what has been done, and what that means.
TASKS = {
    "install": (("Installing LANlah", "جارٍ تثبيت LANlah"), ("LANlah is installed", "تم تثبيت LANlah"),
                ("Everyone on your network who has LANlah shows up by themselves. You don't have to "
                 "set up anything else.",
                 "كل من لديه LANlah على شبكتك سيظهر تلقائيًا، ولا تحتاج إلى إعداد أي شيء آخر.")),
    "update": (("Updating LANlah", "جارٍ تحديث LANlah"),
               ("LANlah is up to date", "تم تحديث LANlah"),
               ("You have version [ProductVersion] now.", "لديك الآن الإصدار [ProductVersion].")),
    "change": (("Changing LANlah", "جارٍ تغيير LANlah"), ("All done", "تم التغيير"),
               ("Your choices have been applied.", "طُبِّقت اختياراتك.")),
    "repair": (("Repairing LANlah", "جارٍ إصلاح LANlah"), ("LANlah is repaired", "تم إصلاح LANlah"),
               ("All files are as they should be.", "كل الملفات الآن كما ينبغي.")),
    "remove": (("Removing LANlah", "جارٍ إزالة LANlah"),
               ("LANlah has been removed", "أُزيل LANlah"),
               ("Thank you for trying it.", "شكرًا لتجربتك له.")),
}
# An administrator can start all of this without the first pages.
UNKNOWN = "NOT Task"


def progress(ui, language):
    page = Page(ui, "Progress", language, Modeless="yes").inner()
    wait = "This usually takes less than a minute.", "يستغرق هذا عادةً أقل من دقيقة."
    for task, (doing, _, _) in TASKS.items():
        page.head(doing, wait, f'Task = "{task}"', f"_{task}")
    page.head(("One moment", "لحظة من فضلك"), wait, UNKNOWN, "_unknown")
    page.text("Status", 74, ("Status:", "الحالة:"), 12)
    [bar] = page.add("ProgressBar", "Bar", (25, 88, 320, 11), is_text=False,
                     RightToLeft="yes" if language == "ar" else None)
    element(bar, "Subscribe", Event="SetProgress", Attribute="Progress")
    page.button("Cancel", 0, CANCEL, ("SpawnDialog", f"Sure_{language}", None), is_default=True,
                Cancel="yes")


def questions(ui, language):
    """Small windows in front of a page."""
    for name, text, buttons in [
            ("Sure", ("Do you want to stop? Everything that has been changed so far is put back.",
                      "هل تريد التوقف؟ سيعود كل ما تغيّر إلى ما كان عليه."),
             [("No", ("&No", "&لا"), "Return", True), ("Yes", ("&Yes", "&نعم"), "Exit", False)]),
            ("Wait", ("Windows is still looking at how much space there is. One moment…",
                      "ما زال Windows يحسب المساحة المتوفرة. لحظة من فضلك…"),
             [("Cancel", CANCEL, "Exit", True)])]:
        page = Page(ui, name, language, width=260, height=85)
        page.add("Text", "Text", (20, 15, 220, 36), text, NoPrefix="yes")
        for place, (key, texts, value, is_default) in enumerate(buttons):
            page.add("PushButton", key, (184 - place * 62, 57, *BUTTON), texts,
                     [("EndDialog", value, None)], is_default=is_default,
                     Cancel="yes" if is_default else None)


def endings(ui):
    """The last pages. Windows allows only one of each kind, so both languages are in it."""
    page = Page(ui, "Done").outer()
    page.title(TASKS["change"][1], UNKNOWN, "Title_unknown")
    for task, (_, done, about) in TASKS.items():
        page.title(done, f'Task = "{task}"', f"Title_{task}")
        page.text(f"About_{task}", 66, about, 40, f'Task = "{task}"', Transparent="yes")
    page.text("Kept", 90, (
        "Your messages and settings are still on this computer. To delete them later, install "
        "LANlah again, and choose to delete everything when you remove it.",
        "ما زالت رسائلك وإعداداتك على هذا الجهاز. ولحذفها لاحقًا ثبّت LANlah من جديد، ثم اختر حذف "
        "كل شيء عند إزالته."), 50, 'Task = "remove" AND NOT REMOVEDATA', Transparent="yes")
    page.text("Gone", 90, ("Your data has been deleted, too.", "وحُذفت بياناتك أيضًا."), 24,
              'Task = "remove" AND REMOVEDATA', Transparent="yes")
    is_there = 'Task = "install" OR Task = "update"'
    page.add("CheckBox", "Open", (15, 244, 200, 15), ("&Open LANlah now", "&فتح LANlah الآن"),
             only=is_there, Property="OpensLanlah")
    page.button("Finish", 0, ("&Finish", "إ&نهاء"),
                ("DoAction", "OpenLanlah", f"OpensLanlah AND ({is_there})"),
                ("EndDialog", "Return", None), is_default=True)

    page = Page(ui, "Stopped").outer()
    page.title(("Nothing has changed", "لم يتغيّر شيء"))
    page.text("Lead", 66, ("You stopped the setup. You can start it again whenever you like.",
                           "أوقفت الإعداد. يمكنك أن تبدأه من جديد متى شئت."), Transparent="yes")
    page.button("Close", 0, CLOSE, ("EndDialog", "Exit", None), is_default=True)

    page = Page(ui, "Failed").outer()
    page.title(("That didn't work", "لم ينجح ذلك"))
    page.text("Lead", 66, (
        "Something went wrong, and everything is as it was before. Please try again. If it still "
        "doesn't work, tell us what happened:",
        "حدث خطأ، وعاد كل شيء كما كان. حاول مرة أخرى، وإن تكرر الخطأ فأخبرنا بما حدث:"), 40,
              Transparent="yes")
    page.add("Hyperlink", "Report", (135, 110, 132, 14), f'<a href="{HOME}/issues">{HOME[8:]}</a>',
             is_text=False, Transparent="yes")
    page.button("Close", 0, CLOSE, ("EndDialog", "Exit", None), is_default=True)


def running(ui):
    """What Windows asks when LANlah is running. It looks for these two names."""
    for name, title, about, lead in [
            ("MsiRMFilesInUse", ("LANlah is running", "LANlah يعمل الآن"),
             ("It has to close for a moment.", "يجب إغلاقه للحظة."),
             ("These programs close now, and open again afterwards. If you're in a call, finish it "
              "first.", "ستُغلق هذه البرامج الآن ثم تُفتح من جديد. وإن كنت في مكالمة فأنهها أولًا.")),
            ("FilesInUse", ("Something is still open", "ما زال هناك برنامج مفتوح"),
             ("It uses files that have to be changed.", "يستخدم ملفات يجب تغييرها."),
             ("Please close these programs, and then press Try again.",
              "أغلق هذه البرامج من فضلك، ثم اضغط «إعادة»."))]:
        page = Page(ui, name, KeepModeless="yes").inner()
        page.head(title, about)
        page.text("Lead", 58, lead)
        # There can only be one of these, so both languages share it.
        element(page.dialog, "Control", Id="Programs", Type="ListBox", X=25, Y=90, Width=320,
                Height=100, Property="FileInUseProcess", Sunken="yes", TabSkip="yes")
        if name == "MsiRMFilesInUse":
            page.button("Continue", 1, ("&Continue", "&متابعة"),
                        ("RMShutdownAndRestart", "0", None), ("EndDialog", "Return", None),
                        is_default=True)
        else:
            page.button("Ignore", 2, ("&Ignore", "ت&جاهل"), ("EndDialog", "Ignore", None))
            page.button("Retry", 1, ("&Try again", "إ&عادة"), ("EndDialog", "Retry", None),
                        is_default=True)
        page.button("Exit", 0, CANCEL, ("EndDialog", "Exit", None))


def errors(ui):
    """What Windows has to say. That is in the language of Windows, and it chooses itself which of
    the buttons are there."""
    dialog = element(ui, "Dialog", Id="Problem", Width=270, Height=105,
                     Title="LANlah [ProductVersion]", ErrorDialog="yes")
    element(dialog, "Control", Id="ErrorText", Type="Text", X=48, Y=15, Width=205, Height=60,
            NoPrefix="yes", TabSkip="no", Text="LANlah")
    for name, event, text in [("A", "ErrorAbort", "Stop / إيقاف"),
                              ("C", "ErrorCancel", "Cancel / إلغاء"),
                              ("I", "ErrorIgnore", "Ignore / تجاهل"),
                              ("N", "ErrorNo", "No / لا"), ("O", "ErrorOk", "OK / موافق"),
                              ("R", "ErrorRetry", "Retry / إعادة"), ("Y", "ErrorYes", "Yes / نعم")]:
        button = element(dialog, "Control", Id=name, Type="PushButton", X=100, Y=80, Width=70,
                         Height=17, TabSkip="yes", Text=text)
        element(button, "Publish", "1", Event="EndDialog", Value=event)
    element(dialog, "Control", Id="ErrorIcon", Type="Icon", X=15, Y=15, Width=24, Height=24,
            FixedSize="yes", IconSize=32, Text="Logo")


def order(ui):
    """Which page comes first, and which one at the end."""
    sequence = element(ui, "InstallUISequence")
    after = "MigrateFeatureStates"
    for name, condition in [
            ("Welcome", "NOT Installed AND NOT WIX_UPGRADE_DETECTED"),
            ("Update", "NOT Installed AND WIX_UPGRADE_DETECTED"),
            ("Remove", 'Installed AND NOT Preselected AND PAGE = "remove"'),
            ("Installed", 'Installed AND NOT Preselected AND PAGE <> "remove"'),
            ("Progress", None)]:
        for language in LANGUAGES:
            conditions = [IS_ARABIC[language]] + ([condition] if condition else [])
            element(sequence, "Show", " AND ".join(conditions), Dialog=f"{name}_{language}",
                    After=after)
            after = f"{name}_{language}"
    for sequence in sequence, element(ui, "AdminUISequence"):
        element(sequence, "Show", Dialog="Done", OnExit="success")
        # Nobody has to be told that nothing happened if they have not even begun.
        element(sequence, "Show", "HasBegun", Dialog="Stopped", OnExit="cancel")
        element(sequence, "Show", Dialog="Failed", OnExit="error")


def main():
    wix = xml.Element("Wix", xmlns="http://schemas.microsoft.com/wix/2006/wi")
    fragment = element(wix, "Fragment")
    ui = element(fragment, "UI", Id="Wizard")
    for name, face, size in [("Normal", "Segoe UI", 9), ("Heading", "Segoe UI Semibold", 9),
                             ("Title", "Segoe UI", 15)]:
        element(ui, "TextStyle", Id=name, FaceName=face, Size=size)
    for name, value in [("DefaultUIFont", "Normal"), ("ErrorDialog", "Problem"),
                        ("OpensLanlah", "1")]:
        element(ui, "Property", Id=name, Value=value)
    element(ui, "UIText", "Folder|New folder", Id="NewFolder")
    for language in LANGUAGES:
        for page in (welcome, update, folder, browse, options, installed, remove, progress,
                     questions):
            page(ui, language)
    endings(ui)
    running(ui)
    errors(ui)
    order(ui)
    # The boxes begin with what is there, or with what an administrator has asked for.
    for feature in CHOICES:
        element(fragment, "SetProperty", f"&{feature} = 3 OR (!{feature} = 3 AND NOT &{feature} = 2)",
                Id=f"Wants{feature}", Value="1", After="MigrateFeatureStates", Sequence="ui")
    for name in "Page", "Head":
        for language in LANGUAGES:
            element(fragment, "Binary", Id=f"{name}_{language}",
                    SourceFile=f"wizard\\{name.lower()}-{language}.jpg")
    element(fragment, "Binary", Id="Logo", SourceFile="..\\..\\assets\\icon\\lanlah.ico")
    xml.indent(wix)
    Path(sys.argv[1]).write_bytes(xml.tostring(wix, encoding="utf-8", xml_declaration=True))


if __name__ == "__main__":
    main()
