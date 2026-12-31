"""Builds the fonts LANlah ships with.

    python assets/fonts/build.py <folder with the downloaded fonts>

The folder needs these files:

    PlexSans.ttf              google/fonts, ofl/ibmplexsans/IBMPlexSans[wdth,wght].ttf
    PlexSansItalic.ttf        the same, IBMPlexSans-Italic[wdth,wght].ttf
    PlexArabic-<Weight>.ttf   google/fonts, ofl/ibmplexsansarabic, for Medium,
                              SemiBold and Bold
    PlexMono.ttf              google/fonts, ofl/ibmplexmono/IBMPlexMono-Regular.ttf
    Kufam.ttf                 google/fonts, ofl/kufam/Kufam[wght].ttf
    NotoEmoji.ttf             google/fonts, ofl/notoemoji/NotoEmoji[wght].ttf
    lucide.ttf                npm lucide-static, font/lucide.ttf
    lucide-codepoints.json    npm lucide-static, font/codepoints.json

Results next to this script: LANlahSans-<Weight>.ttf for reading,
LANlahDisplay-<Weight>.ttf for names and large letters, LANlahMono.ttf,
LANlahEmblem.ttf with emoji in one colour, and LANlahIcons.ttf together with the
list of icons in the application crate.

Latin and Arabic live in one family because font fallback differs between
operating systems. One file per weight looks the same everywhere. Arabic is a
step heavier than the Latin next to it, or its dots would get lost. It has no
italic, so the application slants it.
"""

import copy
import json
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import pathops
from fontTools import subset
from fontTools.merge import Merger
from fontTools.merge import Options as MergeOptions
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont
from fontTools.ttLib.scaleUpem import scale_upem
from fontTools.ttLib.tables._c_m_a_p import CmapSubtable
from fontTools.varLib import instancer

HERE = Path(__file__).resolve().parent
ICONS_RS = HERE.parents[1] / "crates/lanlah-app/src/ui/icons.rs"
# The weight of the Latin letters, and the file with the Arabic ones.
WEIGHTS = {"Regular": (400, "Medium"), "Medium": (500, "SemiBold"),
           "SemiBold": (600, "Bold"), "Bold": (700, "Bold")}
ITALICS = {"Italic": 400, "BoldItalic": 700}
DISPLAY = {"Regular": 400, "Medium": 500, "SemiBold": 600}

LATIN = [
    (0x20, 0x7E), (0xA0, 0x24F), (0x250, 0x2AF), (0x2B0, 0x2FF), (0x300, 0x36F),
    (0x370, 0x3FF), (0x400, 0x52F), (0x1E00, 0x1EFF), (0x2010, 0x2027),
    (0x2030, 0x205E), (0x2070, 0x209C), (0x20A0, 0x20C0), (0x2100, 0x214F),
    (0x2150, 0x218B), (0x2190, 0x21FF), (0x2200, 0x22FF), (0x2300, 0x23FF),
    (0x25A0, 0x25FF), (0xFB00, 0xFB06), (0xFFFD, 0xFFFD),
]
ARABIC = [
    (0x600, 0x6FF), (0x750, 0x77F), (0x8A0, 0x8FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFC),
]
# Invisible characters that steer line breaking, joining and text direction.
INVISIBLE = [0x200B, 0x200C, 0x200D, 0x200E, 0x200F, *range(0x202A, 0x202F),
             0x2060, *range(0x2066, 0x206A), 0xFEFF]

ICONS = """
a-large-small activity alarm-clock app-window arrow-down arrow-left arrow-right arrow-up
at-sign audio-lines award ban banknote battery bell bell-off bold book-open bookmark bot
brain briefcase brush-cleaning bug calculator calendar camera cast chart-column chart-line chart-pie
check chevron-down chevron-left chevron-right chevron-up circle circle-alert
circle-check circle-dot circle-minus circle-play circle-question-mark circle-stop
circle-x clipboard clock clock-fading cloud code coffee compass copy corner-down-left
cpu crown dice-5 dices download dumbbell ellipsis ellipsis-vertical ethernet-port
external-link eye eye-off file file-archive file-code file-headphone file-image
file-play file-plus file-text files film flag folder folder-open gamepad-2 gauge gift
globe gpu graduation-cap grid-2x2 grid-3x3 guitar hand hard-drive hash heading
headphone-off headphones heart history hourglass house image inbox info italic key-round
keyboard languages layout-grid leaf lightbulb link link-2 list list-checks list-ordered
list-todo lock log-out mail map map-pin maximize maximize-2 megaphone menu
message-circle message-square mic mic-off minimize minimize-2 minus monitor monitor-off
monitor-up moon mouse-pointer-2 network newspaper notebook-pen package palette
panel-left panel-right paperclip pause pen-tool pencil percent phone phone-call
phone-incoming phone-off piano picture-in-picture-2 pin pin-off play plug plug-zap plus
power puzzle quote radio radio-tower refresh-cw reply rocket rotate-ccw router ruler
save scale scan-text scissors screen-share screen-share-off search send-horizontal
settings shapes share-2 shield shield-alert shield-check shopping-cart shuffle signal
signal-high signal-low signal-medium signal-zero sliders-horizontal smile smile-plus
sparkles spell-check square square-code star star-off sticky-note store strikethrough
sun sun-moon swords table tag target telescope terminal thermometer timer trash-2
triangle-alert trophy type undo-2 upload user user-cog user-lock user-minus user-plus
user-x users video video-off volume-1 volume-2 volume-x vote wand-sparkles waypoints webhook wifi
wifi-off wind worm x zap
""".split()
# Icons with something in front of lines of text. In Arabic, that is on the right.
SIDED = ["list", "list-ordered", "list-todo"]
# Icons that are needed crossed out as well, which Lucide does not have.
CROSSED = ["wind"]
# Icons that also stand for several of them, one behind the other.
DOUBLED = ["phone"]
# Icons that are solid while something is on.
FILLED = ["pin", "star"]


def points(ranges):
    return [point for first, last in ranges for point in range(first, last + 1)]


def cut(font, unicodes, features):
    options = subset.Options()
    options.layout_features = features
    options.hinting = False
    options.notdef_outline = True
    options.name_IDs = ["*"]
    options.glyph_names = False
    options.drop_tables += ["STAT", "MVAR", "HVAR", "DSIG", "meta", "gasp"]
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=unicodes)
    cutter.subset(font)
    return font


def rename(font, family, style, notice):
    names = font["name"]
    names.names = []
    full = f"{family} {style}"
    values = {0: notice, 1: family, 2: style, 3: full, 4: full, 5: "Version 1.000",
              6: f"{family.replace(' ', '')}-{style}", 13: "SIL Open Font License 1.1",
              14: "https://openfontlicense.org", 16: family, 17: style}
    for name_id, text in values.items():
        names.setName(text, name_id, 3, 1, 0x409)


def add_invisible(font):
    pen = TTGlyphPen(None)
    font["glyf"]["invisible"] = pen.glyph()
    font["hmtx"]["invisible"] = (0, 0)
    order = font.getGlyphOrder()
    if "invisible" not in order:
        font.setGlyphOrder([*order, "invisible"])
    for table in font["cmap"].tables:
        if table.isUnicode():
            for point in INVISIBLE:
                table.cmap[point] = "invisible"


def finish(font, family, style, weight, notice):
    """Names a font and saves it next to this script."""
    is_bold, is_italic = weight == 700, "Italic" in style
    os2 = font["OS/2"]
    os2.usWeightClass = weight
    os2.fsSelection = 0x20 * is_bold + 0x01 * is_italic or 0x40
    font["head"].macStyle = 1 * is_bold + 2 * is_italic
    rename(font, family, style, notice)
    name = family.replace(" ", "") + (f"-{style}" if family in ("LANlah Sans", "LANlah Display") else "")
    font.save(HERE / f"{name}.ttf")


def build_sans(source, work, style, weight, arabic_style):
    latin = TTFont(source / "PlexSans.ttf")
    latin = instancer.instantiateVariableFont(latin, {"wght": weight, "wdth": 100})
    cut(latin, points(LATIN), ["kern", "mark", "mkmk", "ccmp", "locl", "liga", "tnum", "case"])
    arabic = TTFont(source / f"PlexArabic-{arabic_style}.ttf")
    cut(arabic, points(ARABIC), ["*"])
    scale_upem(arabic, latin["head"].unitsPerEm)
    parts = [work / f"latin-{style}.ttf", work / f"arabic-{style}.ttf"]
    latin.save(parts[0])
    arabic.save(parts[1])

    metrics = latin["hhea"].ascent, latin["hhea"].descent
    merged = Merger(options=MergeOptions(drop_tables=["DSIG"])).merge([str(p) for p in parts])
    add_invisible(merged)
    merged["hhea"].ascent, merged["hhea"].descent = metrics
    merged["hhea"].lineGap = 0
    os2 = merged["OS/2"]
    os2.sTypoAscender, os2.sTypoDescender, os2.sTypoLineGap = *metrics, 0
    finish(merged, "LANlah Sans", style, weight, "Copyright 2017 IBM Corp.")


def build_italic(source, style, weight):
    font = TTFont(source / "PlexSansItalic.ttf")
    font = instancer.instantiateVariableFont(font, {"wght": weight, "wdth": 100})
    cut(font, points(LATIN), ["kern", "mark", "mkmk", "ccmp", "locl", "liga", "tnum", "case"])
    add_invisible(font)
    finish(font, "LANlah Sans", style, weight, "Copyright 2017 IBM Corp.")


def build_display(source, style, weight):
    font = TTFont(source / "Kufam.ttf")
    font = instancer.instantiateVariableFont(font, {"wght": weight})
    cut(font, points(LATIN) + points(ARABIC), ["*"])
    add_invisible(font)
    finish(font, "LANlah Display", style, weight, "Copyright 2019 The Kufam Project Authors")


def build_mono(source):
    font = TTFont(source / "PlexMono.ttf")
    cut(font, points(LATIN) + points([(0x2500, 0x259F)]), ["mark", "mkmk", "ccmp", "locl"])
    finish(font, "LANlah Mono", "Regular", 400, "Copyright 2017 IBM Corp.")


def build_emblem(source):
    font = TTFont(source / "NotoEmoji.ttf")
    font = instancer.instantiateVariableFont(font, {"wght": 400})
    cut(font, font.getBestCmap(), ["*"])
    finish(font, "LANlah Emblem", "Regular", 400, "Copyright 2013 Google LLC")


def swap_sides(font, name, codepoint):
    """Adds an icon whose left and right parts have changed places. Mirroring it would turn
    the digits and ticks around as well."""
    outlines, (width, _) = font["glyf"], font["hmtx"][name]
    points, ends, flags = outlines[name].getCoordinates(outlines)
    contours = [range(first, last + 1) for first, last in zip([0, *(e + 1 for e in ends)], ends)]
    sides = {True: [], False: []}
    for contour in contours:
        middle = sum(points[i][0] for i in contour) / len(contour)
        sides[middle < width * 0.38].extend(contour)
    glyph = copy.deepcopy(outlines[name])
    for side in sides.values():
        shift = width - min(points[i][0] for i in side) - max(points[i][0] for i in side)
        for i in side:
            glyph.coordinates[i] = points[i][0] + shift, points[i][1]
    add_icon(font, f"{name}.right", glyph, width, codepoint)


def cross_out(font, name, codepoint):
    """Adds an icon with a line through it, drawn like those that Lucide has."""
    glyphs, unit = font.getGlyphSet(), font["head"].unitsPerEm / 24
    height = font["hhea"].ascent

    def line(width):
        path = pathops.Path()
        pen = path.getPen()
        pen.moveTo((2 * unit, height - 2 * unit))
        pen.lineTo((22 * unit, height - 22 * unit))
        pen.endPath()
        path.stroke(width * unit, pathops.LineCap.ROUND_CAP, pathops.LineJoin.ROUND_JOIN, 4)
        path.convertConicsToQuads()
        return path

    before = pathops.Path()
    glyphs[name].draw(before.getPen(glyphSet=glyphs))
    # The other lines end before they touch it.
    rest = pathops.op(before, line(6), pathops.PathOp.DIFFERENCE)
    crossed = pathops.op(rest, line(2), pathops.PathOp.UNION)
    pen = TTGlyphPen(glyphs)
    crossed.draw(Cu2QuPen(pen, max_err=unit / 50, reverse_direction=False))
    add_icon(font, f"{name}.off", pen.glyph(), font["hmtx"][name][0], codepoint)


def double(font, name, codepoint):
    """Adds an icon with another one of the same kind behind it."""
    glyphs, unit = font.getGlyphSet(), font["head"].unitsPerEm / 24
    bottom = font["hhea"].ascent - 24 * unit
    size = 0.82

    def copy_at(x, y):
        path = pathops.Path()
        place = (size, 0, 0, size, x * unit, bottom * (1 - size) + y * unit)
        glyphs[name].draw(TransformPen(path.getPen(glyphSet=glyphs), place))
        return path

    def grown(path, width):
        edge = pathops.Path(path)
        edge.stroke(width * unit, pathops.LineCap.ROUND_CAP, pathops.LineJoin.ROUND_JOIN, 4)
        edge.convertConicsToQuads()
        return pathops.op(path, edge, pathops.PathOp.UNION)

    # Smaller ones would have thinner lines than all other icons.
    thicker = 2 * (1 - size)
    front, behind = (grown(copy_at(place, place), thicker) for place in (0, 4.3))
    # What is behind the one in front cannot be seen, not even through the gaps in it.
    contours = max(front.contours, key=lambda contour: abs(contour.area))
    filled = pathops.Path()
    contours.draw(filled.getPen(glyphSet=glyphs))
    behind = pathops.op(behind, grown(filled, 2.2), pathops.PathOp.DIFFERENCE)
    both = pathops.op(front, behind, pathops.PathOp.UNION)
    pen = TTGlyphPen(glyphs)
    both.draw(Cu2QuPen(pen, max_err=unit / 50, reverse_direction=False))
    add_icon(font, f"{name}.two", pen.glyph(), font["hmtx"][name][0], codepoint)


def fill(font, name, codepoint):
    """Adds an icon without the holes in it."""
    glyphs, unit = font.getGlyphSet(), font["head"].unitsPerEm / 24
    path = pathops.Path()
    glyphs[name].draw(path.getPen(glyphSet=glyphs))
    outside = max(path.contours, key=lambda contour: abs(contour.area)).clockwise
    solid = pathops.Path()
    for contour in path.contours:
        if contour.clockwise == outside:
            contour.draw(solid.getPen(glyphSet=glyphs))
    pen = TTGlyphPen(glyphs)
    solid.draw(Cu2QuPen(pen, max_err=unit / 50, reverse_direction=False))
    add_icon(font, f"{name}.filled", pen.glyph(), font["hmtx"][name][0], codepoint)


def add_icon(font, name, glyph, width, codepoint):
    font["glyf"][name] = glyph
    font["hmtx"][name] = width, 0
    known = dict(font.getBestCmap())
    font["cmap"].tables = [table for table in font["cmap"].tables if table.format != 12]
    if not hasattr(font, "wide"):
        font.wide = CmapSubtable.newSubtable(12)
        font.wide.platformID, font.wide.platEncID, font.wide.language = 3, 10, 0
        font.wide.cmap = known
    font.wide.cmap[codepoint] = name
    font["cmap"].tables.append(font.wide)


def build_icons(source):
    codepoints = json.loads((source / "lucide-codepoints.json").read_text("utf-8"))
    missing = [name for name in ICONS if name not in codepoints]
    if missing:
        sys.exit(f"unknown icons: {' '.join(missing)}")
    font = TTFont(source / "lucide.ttf")
    # Icons are addressed by code point, and the ligature table is malformed.
    del font["GSUB"]
    cut(font, [codepoints[name] for name in ICONS], [])
    names = font.getBestCmap()
    for icon in SIDED:
        # A place for private use that nobody else needs.
        codepoints[f"{icon}-rtl"] = codepoints[icon] - 0xE000 + 0xF0000
        swap_sides(font, names[codepoints[icon]], codepoints[f"{icon}-rtl"])
    for icon in CROSSED:
        codepoints[f"{icon}-off"] = codepoints[icon] - 0xE000 + 0xF0000
        cross_out(font, names[codepoints[icon]], codepoints[f"{icon}-off"])
    for icon in DOUBLED:
        codepoints[f"{icon}-two"] = codepoints[icon] - 0xE000 + 0xF0000
        double(font, names[codepoints[icon]], codepoints[f"{icon}-two"])
    for icon in FILLED:
        codepoints[f"{icon}-filled"] = codepoints[icon] - 0xE000 + 0xF0000
        fill(font, names[codepoints[icon]], codepoints[f"{icon}-filled"])
    # It claims that every icon begins at 0, and renderers would move them there.
    outlines = font["glyf"]
    for name in font.getGlyphOrder():
        width, _ = font["hmtx"][name]
        glyph = outlines[name]
        glyph.recalcBounds(outlines)
        font["hmtx"][name] = width, getattr(glyph, "xMin", 0)
    rename(font, "LANlah Icons", "Regular", "Copyright Lucide Contributors, ISC License")
    font.save(HERE / "LANlahIcons.ttf")

    lines = [
        "//! The icons of the interface.",
        "//!",
        "//! Generated by `assets/fonts/build.py`; add new names there.",
        "",
        "use super::icon::Icon;",
        "",
    ]
    more = [*(f"{icon}-rtl" for icon in SIDED), *(f"{icon}-off" for icon in CROSSED),
            *(f"{icon}-two" for icon in DOUBLED), *(f"{icon}-filled" for icon in FILLED)]
    for name in sorted([*ICONS, *more]):
        constant = name.replace("-", "_").upper()
        lines.append(f"pub(crate) const {constant}: Icon = Icon('\\u{{{codepoints[name]:x}}}');")
    lines += [
        "",
        "/// The icon that Lucide knows by this name, for plugins. Those that are needed twice are",
        "/// left out.",
        "pub(crate) fn named(name: &str) -> Option<Icon> {",
        "    let place = NAMES.binary_search_by_key(&name, |(name, _)| name).ok()?;",
        "    Some(NAMES[place].1)",
        "}",
        "",
        f"const NAMES: [(&str, Icon); {len(ICONS)}] = [",
        *(f'    ("{name}", {name.replace("-", "_").upper()}),' for name in sorted(ICONS)),
        "];",
    ]
    ICONS_RS.parent.mkdir(parents=True, exist_ok=True)
    ICONS_RS.write_text("\n".join(lines) + "\n", "utf-8", newline="\n")


def main():
    source = Path(sys.argv[1]).resolve()
    work = source / "work"
    work.mkdir(exist_ok=True)
    with ProcessPoolExecutor() as pool:
        jobs = [pool.submit(build_sans, source, work, style, *how) for style, how in WEIGHTS.items()]
        jobs += [pool.submit(build_italic, source, *item) for item in ITALICS.items()]
        jobs += [pool.submit(build_display, source, *item) for item in DISPLAY.items()]
        jobs += [pool.submit(job, source) for job in (build_mono, build_emblem, build_icons)]
        for job in jobs:
            job.result()
    for file in sorted(HERE.glob("*.ttf")):
        print(f"{file.name}: {file.stat().st_size // 1024} KiB")


if __name__ == "__main__":
    main()
