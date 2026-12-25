"""Renders the icon files from lanlah.svg.

    python assets/icon/build.py

Needs Pillow and resvg-py.
"""

import io
from pathlib import Path

import resvg_py
from PIL import Image

HERE = Path(__file__).resolve().parent
SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]


def draw(size):
    picture = resvg_py.svg_to_bytes(svg_path=str(HERE / "lanlah.svg"), width=size, height=size)
    return Image.open(io.BytesIO(bytes(picture))).convert("RGBA")


def main():
    images = {size: draw(size) for size in SIZES}
    for size in (256, 512):
        images[size].save(HERE / f"lanlah-{size}.png", optimize=True)
    # What the application shows is embedded as raw pixels, which needs no decoder.
    (HERE / "window-64.rgba").write_bytes(images[64].tobytes())
    (HERE / "logo-128.rgba").write_bytes(images[128].tobytes())
    small = [images[size] for size in (16, 24, 32, 48, 64, 128)]
    images[256].save(HERE / "lanlah.ico", append_images=small,
                     sizes=[image.size for image in [*small, images[256]]])
    images[1024].save(HERE / "lanlah.icns",
                      append_images=[images[size] for size in (32, 64, 128, 256, 512)])


if __name__ == "__main__":
    main()
