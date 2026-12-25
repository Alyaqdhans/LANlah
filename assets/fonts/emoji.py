"""Builds the emoji font LANlah ships with, so that emoji look the same everywhere.

    pip install picosvg fonttools
    python assets/fonts/emoji.py <folder with the SVG files of Twemoji>

The files are in `assets/svg` of https://github.com/jdecked/twemoji.

Result: LANlahEmoji.ttf next to this script. Every emoji is a stack of shapes with
one colour each (COLR version 0), which every text renderer can draw. Shapes that
occur more than once are stored once.

The artwork was made for white pages, and whatever is almost black disappears on a
dark one. Such emoji get a thin light rim, which nobody notices on a light page.
"""

import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from fontTools.colorLib.builder import buildCOLR, buildCPAL
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont
from pathops import LineCap, LineJoin, PathOpsError, union
from pathops import Path as Shape
from picosvg.svg import SVG

HERE = Path(__file__).resolve().parent
FAMILY = "LANlah Emoji"
UNITS = 1000
# Emoji are a little larger than capital letters and centred on them.
WIDTH = 1170
GAP = 40
MIDDLE = 360
# Largest deviation of a curve, in font units.
TOLERANCE = 1.0

# White, a little see-through.
RIM = (1.0, 1.0, 1.0, 0.72)
# Its width, where an emoji is 36 wide.
RIM_WIDTH = 1.0
# Whatever is not twice as bright as a dark page counts as dark.
DARK = 0.077
# An emoji gets a rim when at least this share of its edge is dark.
SHARE = 0.18

JOINER = 0x200D
STYLE = 0xFE0F


def color_of(shape):
    """The colour of a shape as red, green, blue and opacity from 0 to 1."""
    fill = shape.fill
    if fill == "none":
        return None
    named = {"black": "#000000", "red": "#ff0000", "green": "#008000", "navy": "#000080"}
    fill = named.get(fill, fill).lstrip("#")
    if len(fill) == 3:
        fill = "".join(digit * 2 for digit in fill)
    channels = tuple(int(fill[i:i + 2], 16) / 255 for i in (0, 2, 4))
    return *channels, round(float(shape.opacity) * float(shape.fill_opacity), 3)


def merge(outlines):
    """Turns overlapping shapes of one colour into one shape."""
    merged = Shape()
    try:
        union(outlines, merged.getPen(glyphSet=None))
    except PathOpsError:
        # Two drawings are too intricate. Theirs do not overlap.
        merged = Shape()
        for outline in outlines:
            outline.draw(merged.getPen(glyphSet=None))
    return merged


def brightness(color):
    """How much light a colour reflects, from 0 to 1."""
    red, green, blue = (c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
                        for c in color[:3])
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue


def along(outline):
    """Points along an outline, with their distance to the next one and a direction
    that leads inside or outside."""
    for contour in outline.contours:
        spots = [spot for _, spots in contour.segments for spot in spots]
        for (ax, ay), (bx, by) in zip(spots, spots[1:] + spots[:1]):
            length = ((bx - ax) ** 2 + (by - ay) ** 2) ** 0.5
            steps = int(length / 0.8) + 1
            for step in range(steps if length > 0.01 else 0):
                share = (step + 0.5) / steps
                yield (ax + (bx - ax) * share, ay + (by - ay) * share, length / steps,
                       (by - ay) / length, (ax - bx) / length)


def is_dark(silhouette, layers):
    """Whether a good part of the edge would not be seen on a dark page."""
    dark = total = 0.0
    for x, y, length, dx, dy in along(silhouette):
        inside = next(((x + dx * side, y + dy * side) for side in (0.6, -0.6)
                       if silhouette.contains((x + dx * side, y + dy * side))), None)
        if inside is None:
            continue
        color = next((color for color, shape in reversed(layers)
                      if color[3] > 0.5 and shape.contains(inside)), None)
        if color is None:
            continue
        total += length
        dark += length if brightness(color) < DARK else 0
    return total > 0 and dark / total >= SHARE


def rim(silhouette):
    """The silhouette with a little more all around it."""
    edge = Shape(silhouette)
    edge.stroke(2 * RIM_WIDTH, LineCap.ROUND_CAP, LineJoin.ROUND_JOIN, 4)
    edge.convertConicsToQuads(0.05)
    return merge([silhouette, edge])


def trace(path):
    """Reads one file: its code points, and its layers from back to front."""
    picture = SVG.parse(str(path)).topicosvg()
    scale = WIDTH / picture.view_box().w
    layers = []
    for shape in picture.shapes():
        color = color_of(shape)
        if color is None or color[3] == 0:
            continue
        outline = Shape()
        parse_path(shape.as_path().d, outline.getPen(glyphSet=None))
        if layers and layers[-1][0] == color and color[3] == 1:
            layers[-1][1].append(outline)
        else:
            layers.append((color, [outline]))

    layers = [(color, merge(outlines)) for color, outlines in layers]
    silhouette = merge([shape for color, shape in layers if color[3] > 0.5])
    if is_dark(silhouette, layers):
        layers.insert(0, (RIM, rim(silhouette)))

    results = []
    for color, merged in layers:
        pen = TTGlyphPen(None)
        place = (scale, 0, 0, -scale, GAP, MIDDLE + WIDTH / 2)
        merged.draw(TransformPen(Cu2QuPen(pen, TOLERANCE, reverse_direction=True), place))
        glyph = pen.glyph()
        if glyph.numberOfContours > 0:
            results.append((color, glyph))
    points = tuple(int(point, 16) for point in path.stem.split("-"))
    return points, results


def name_of(points):
    return "u" + "_".join(f"{point:X}" for point in points)


def main():
    files = sorted(Path(sys.argv[1]).glob("*.svg"))
    if not files:
        sys.exit("no SVG files there")
    with ProcessPoolExecutor() as pool:
        emoji = dict(pool.map(trace, files, chunksize=40))

    glyphs = {".notdef": TTGlyphPen(None).glyph(), "empty": TTGlyphPen(None).glyph()}
    shapes, palette, layers = {}, {}, {}
    singles = {points[0] for points in emoji if len(points) == 1}
    parts = {point for points in emoji for point in points} - singles
    for points in emoji:
        glyphs[name_of(points)] = TTGlyphPen(None).glyph()
    for point in sorted(parts):
        glyphs[name_of((point,))] = TTGlyphPen(None).glyph()
    for points, stack in emoji.items():
        drawn = []
        for color, glyph in stack:
            key = glyph.compile(None, recalcBBoxes=True)
            if key not in shapes:
                shapes[key] = f"s{len(shapes)}"
                glyphs[shapes[key]] = glyph
            drawn.append((shapes[key], palette.setdefault(color, len(palette))))
        layers[name_of(points)] = drawn

    like = TTFont(HERE / "LANlahSans-Regular.ttf")
    share = UNITS / like["head"].unitsPerEm
    ascent, descent = (round(value * share) for value in (like["hhea"].ascent, like["hhea"].descent))

    font = FontBuilder(UNITS, isTTF=True)
    font.setupGlyphOrder(list(glyphs))
    wide = {name_of(points) for points in emoji}
    cmap = {point: name_of((point,)) for point in singles | parts} | {STYLE: "empty"}
    font.setupCharacterMap(cmap)
    font.setupGlyf(glyphs)
    # A shape is moved until it begins at the left edge given here.
    font.setupHorizontalMetrics({
        name: (WIDTH + 2 * GAP if name in wide or name == ".notdef" else 0, getattr(glyph, "xMin", 0))
        for name, glyph in glyphs.items()})
    # The same as the font for text, or lines with emoji would sit lower.
    font.setupHorizontalHeader(ascent=ascent, descent=descent)
    font.setupOS2(sTypoAscender=ascent, sTypoDescender=descent, sTypoLineGap=0,
                  usWinAscent=ascent, usWinDescent=-descent, fsSelection=0x40)
    font.setupNameTable({
        "copyright": "Emoji artwork: Copyright Twitter, Inc and other contributors (CC-BY 4.0)",
        "familyName": FAMILY, "styleName": "Regular", "fullName": FAMILY,
        "uniqueFontIdentifier": f"{FAMILY} Regular", "version": "Version 17.000",
        "psName": "LANlahEmoji-Regular",
        "licenseDescription": "Creative Commons Attribution 4.0 International",
        "licenseInfoURL": "https://creativecommons.org/licenses/by/4.0/",
    })
    font.setupPost(keepGlyphNames=False)
    font.font["COLR"] = buildCOLR(layers, version=0, glyphMap=font.font.getReverseGlyphMap())
    font.font["CPAL"] = buildCPAL([list(palette)])

    # First the mark that asks for the coloured style goes away, then the parts of
    # a sequence become one emoji. Longer sequences come first.
    plain = [f"sub {name_of((point,))} empty by {name_of((point,))};" for point in sorted(singles | parts)]
    sequences = {tuple(p for p in points if p != STYLE): points for points in emoji if len(points) > 1}
    joined = [
        f"sub {' '.join(name_of((p,)) for p in short)} by {name_of(points)};"
        for short, points in sorted(sequences.items(), key=lambda item: -len(item[0]))
    ]
    addOpenTypeFeaturesFromString(font.font, "\n".join([
        "languagesystem DFLT dflt;", "languagesystem latn dflt;", "languagesystem arab dflt;",
        "feature ccmp {",
        "lookup style {", *plain, "} style;",
        "lookup sequences {", *joined, "} sequences;",
        "} ccmp;",
    ]))
    target = HERE / "LANlahEmoji.ttf"
    font.save(target)
    rims = sum(1 for stack in emoji.values() if stack and stack[0][0] == RIM)
    print(f"{len(emoji)} emoji, {rims} with a rim, {len(shapes)} shapes, {len(palette)} colours, "
          f"{target.stat().st_size // 1024} KiB")


if __name__ == "__main__":
    main()
