"""Renders the icon files from lanlah.svg.

    python assets/icon/build.py [path to resvg]

Needs Pillow and resvg (`cargo install resvg`).
"""

import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]


def main():
    resvg = sys.argv[1] if len(sys.argv) > 1 else "resvg"
    with tempfile.TemporaryDirectory() as folder:
        images = {}
        for size in SIZES:
            target = Path(folder) / f"{size}.png"
            subprocess.run(
                [resvg, "-w", str(size), "-h", str(size), HERE / "lanlah.svg", target], check=True
            )
            images[size] = Image.open(target).convert("RGBA")
            images[size].load()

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
