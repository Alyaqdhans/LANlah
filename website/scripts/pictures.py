"""Takes the pictures of the landing page: in both languages, by day and by night, and of a
narrow window for phones.

    cargo build -p lanlah-app --features remote
    cargo build -p lanlah-engine --example company
    python website/scripts/pictures.py <lanlah> <company>        needs Pillow

With `--from` it takes them out of a folder with `english-dark` and so on instead, where
`scripts/pictures.py` has put them before.
"""

import argparse
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parents[1]
TARGET = HERE / "src/pictures"
# Those of the documentation come from `docs/pictures`.
NAMES = ["chat", "show", "writing", "file-details", "chain"]
NAMES += [f"{name}-small" for name in NAMES]


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("lanlah", type=Path, nargs="?")
    parser.add_argument("company", type=Path, nargs="?")
    parser.add_argument("--from", dest="source", type=Path)
    options = parser.parse_args()
    source = options.source or Path(tempfile.mkdtemp(prefix="lanlah-pictures-"))
    TARGET.mkdir(parents=True, exist_ok=True)
    total = 0
    for language, short in (("english", "en"), ("arabic", "ar")):
        for theme in ("dark", "light"):
            folder = source / f"{language}-{theme}"
            for kind in [] if options.source else [[], ["--small"]]:
                subprocess.run([sys.executable, HERE.parent / "scripts/pictures.py", options.lanlah,
                                options.company, folder, "--language", language, "--theme", theme,
                                *kind], check=True)
            for name in NAMES:
                target = TARGET / f"{name}-{short}-{theme}.webp"
                picture = Image.open(folder / f"{name}.png").convert("RGB")
                picture.save(target, lossless=True, quality=100, method=6)
                total += target.stat().st_size
    print(f"{len(NAMES) * 4} pictures, {total / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
