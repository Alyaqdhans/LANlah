"""Makes the fonts of the website from those of the application.

    python website/scripts/fonts.py        needs fonttools and brotli

Each font is cut into the letters that most pages need, the Arabic ones, and the rest,
so that a browser only loads what a page really has. `src/styles/fonts.css` is made as
well, because it has to list the same letters. The icons that a plugin can have become
`src/plugins/icons.json`, and a page only gets those that it shows.
"""

import json
import re
from pathlib import Path

from fontTools import subset
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

HERE = Path(__file__).resolve().parents[1]
FONTS = HERE.parent / "assets/fonts"
FACES = [
    ("LANlah Sans", "LANlahSans-Regular", 400, "normal"),
    ("LANlah Sans", "LANlahSans-Medium", 500, "normal"),
    ("LANlah Sans", "LANlahSans-Bold", 700, "normal"),
    ("LANlah Sans", "LANlahSans-Italic", 400, "italic"),
    ("LANlah Display", "LANlahDisplay-Regular", 400, "normal"),
    ("LANlah Display", "LANlahDisplay-Medium", 500, "normal"),
    ("LANlah Display", "LANlahDisplay-SemiBold", 600, "normal"),
    ("LANlah Mono", "LANlahMono", 400, "normal"),
]
PARTS = {
    "latin": [(0x20, 0x7E), (0xA0, 0xFF), (0x131, 0x131), (0x152, 0x153), (0x2013, 0x2014),
              (0x2018, 0x201E), (0x2022, 0x2022), (0x2026, 0x2026), (0x2190, 0x2193), (0x2212, 0x2212)],
    "arabic": [(0x600, 0x6FF), (0x750, 0x77F), (0x8A0, 0x8FF), (0x200C, 0x200F), (0x2066, 0x2069),
               (0xFB50, 0xFDFF), (0xFE70, 0xFEFC)],
}
REST = [(0x100, 0x130), (0x132, 0x151), (0x154, 0x5FF), (0x1E00, 0x1FFF), (0x2000, 0x200B),
        (0x2010, 0x2012), (0x2015, 0x2017), (0x201F, 0x2021), (0x2023, 0x2025), (0x2027, 0x2065),
        (0x206A, 0x218F), (0x2194, 0x2211), (0x2213, 0x2BFF)]


def cut(source, ranges, target):
    font = TTFont(source)
    wanted = {point for first, last in ranges for point in range(first, last + 1)}
    if not wanted & set(font.getBestCmap()):
        return False
    options = subset.Options()
    options.flavor = "woff2"
    options.layout_features = ["*"]
    options.hinting = False
    options.notdef_outline = True
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=wanted)
    cutter.subset(font)
    subset.save_font(font, target, options)
    return True


def heights(file):
    """How high the letters of a font are. It says something else to Windows than to macOS, and
    lines of text would be at another height there."""
    font = TTFont(file)
    unit = font["head"].unitsPerEm / 100
    lines = font["hhea"]
    return {"ascent-override": lines.ascent / unit, "descent-override": -lines.descent / unit,
            "line-gap-override": lines.lineGap / unit}


def draw_icons():
    """The outline of every icon by the name that Lucide has for it, in a square of 1000."""
    font = TTFont(FONTS / "LANlahIcons.ttf")
    glyphs, letters = font.getGlyphSet(), font.getBestCmap()
    source = (HERE.parent / "crates/lanlah-app/src/ui/icons.rs").read_text("utf-8")
    places = dict(re.findall(r"const (\w+): Icon = Icon\('\\u\{(\w+)\}'\)", source))
    icons = {}
    for name, constant in re.findall(r'\("([a-z0-9-]+)", (\w+)\)', source):
        pen = SVGPathPen(glyphs, ntos=lambda number: str(round(number)))
        glyphs[letters[int(places[constant], 16)]].draw(TransformPen(pen, (1, 0, 0, -1, 0, 1000)))
        icons[name] = pen.getCommands()
    (HERE / "src/plugins").mkdir(exist_ok=True)
    lines = ",\n".join(f"  {json.dumps(name)}: {json.dumps(path)}" for name, path in icons.items())
    (HERE / "src/plugins/icons.json").write_text(f"{{\n{lines}\n}}\n", "utf-8", newline="\n")
    print(f"{len(icons)} icons")


def main():
    draw_icons()
    rules = ["/* Made by scripts/fonts.py. */"]
    folder = HERE / "src/fonts"
    for old in folder.glob("*.woff2"):
        old.unlink()
    total = 0
    for family, file, weight, style in FACES:
        same = "".join(f"  {name}: {value:g}%;\n" for name, value in heights(FONTS / f"{file}.ttf").items())
        for part, ranges in [*PARTS.items(), ("rest", REST)]:
            # Arabic has no italic letters, so it stays upright.
            target = folder / f"{file.replace('Italic', 'Regular') if part == 'arabic' else file}-{part}.woff2"
            if not target.exists():
                if not cut(FONTS / f"{file}.ttf", ranges, target):
                    continue
                total += target.stat().st_size
                print(f"{target.name}: {target.stat().st_size / 1000:.0f} kB")
            letters = ", ".join(f"U+{a:X}" if a == b else f"U+{a:X}-{b:X}" for a, b in ranges)
            rules.append(f"""@font-face {{
  font-family: '{family}';
  font-style: {style};
  font-weight: {weight};
  font-display: swap;
{same}  src: url('../fonts/{target.name}') format('woff2');
  unicode-range: {letters};
}}""")
    (HERE / "src/styles").mkdir(exist_ok=True)
    (HERE / "src/styles/fonts.css").write_text("\n\n".join(rules) + "\n", "utf-8", newline="\n")
    print(f"{total / 1000:.0f} kB together")


if __name__ == "__main__":
    main()
