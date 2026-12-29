"""Renders the pictures of the wizard: the one next to the first and the last page, and the one
behind the titles of the others. Both are mirrored for Arabic.

    python packaging/windows/wizard/build.py

Needs Pillow and resvg-py. Windows Installer knows no other formats than BMP and JPEG, and stretches
pictures itself, so these have twice as many pixels as they need on most screens.
"""

import io
from pathlib import Path

import resvg_py
from PIL import Image, ImageOps

HERE = Path(__file__).resolve().parent
# In pixels, if nothing is enlarged: the picture, its dark part, and the head of a page.
PAGE, SIDE, HEAD = (493, 312), 164, (493, 58)
SCALE = 2
# The line and whoever stands on it, like in assets/icon/lanlah.svg.
SIGN = """
<path fill="none" stroke="#e98b55" stroke-width="66" d="M346 {top}V598a150 150 0 0 0 150 150H{end}"/>
<circle cx="664" cy="609" r="106" fill="#e8e9e9"/>"""


def draw(size, inside):
    width, height = size
    picture = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">
<path fill="#fff" d="M0 0h{width}v{height}H0z"/>{inside}</svg>"""
    drawn = resvg_py.svg_to_bytes(svg_string=picture, width=width * SCALE, height=height * SCALE)
    return Image.open(io.BytesIO(bytes(drawn))).convert("RGB")


def main():
    # The line comes from above, and goes on behind the page.
    scale = SIDE / 760
    sign = SIGN.format(top=-2000, end=1400)
    page = draw(PAGE, f"""
<clipPath id="side"><path d="M0 0h{SIDE}v{PAGE[1]}H0z"/></clipPath>
<g clip-path="url(#side)"><path fill="#182120" d="M0 0h{SIDE}v{PAGE[1]}H0z"/>
<g transform="translate(-14 52) scale({scale})">{sign}</g></g>""")
    # The icon, at the end of the head.
    side = 36
    left, top = HEAD[0] - side - 14, (HEAD[1] - side) / 2
    head = draw(HEAD, f"""
<g transform="translate({left} {top}) scale({side / 1024})">
<clipPath id="plate"><rect x="40" y="40" width="944" height="944" rx="212"/></clipPath>
<g clip-path="url(#plate)"><path fill="#182120" d="M0 0h1024v1024H0z"/>{SIGN.format(top=0, end=1024)}</g></g>""")
    for name, picture in [("page", page), ("head", head)]:
        for language, one in [("en", picture), ("ar", ImageOps.mirror(picture))]:
            one.save(HERE / f"{name}-{language}.jpg", quality=95, subsampling=0, optimize=True)


if __name__ == "__main__":
    main()
