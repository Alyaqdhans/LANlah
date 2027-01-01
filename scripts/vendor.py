"""Keeps the copies of other people's crates in `vendor/` honest, and those of everything else.

    python scripts/vendor.py check                   is every copy what was published, plus our patch?
    python scripts/vendor.py patch                   writes the patches after a copy was changed
    python scripts/vendor.py renew fontdb 0.23.1     takes a newer version and applies our patch to it

`vendor/README.md` says why there are copies at all.
"""

import argparse
import difflib
import hashlib
import io
import shutil
import subprocess
import sys
import tarfile
import tomllib
import urllib.request
from pathlib import Path

VENDOR = Path(__file__).resolve().parent.parent / "vendor"
LIST = VENDOR / "crates.toml"
SOURCE = "https://static.crates.io/crates/{name}/{name}-{version}.crate"
# Not crates, and nothing in them was changed.
OTHERS = [VENDOR / "ffmpeg", VENDOR / "nvenc", VENDOR / "amf"]


def download(address):
    request = urllib.request.Request(address, headers={"User-Agent": "lanlah-dev"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read()


def check_other(copy):
    """What is wrong with a copy of something that is not a crate."""
    wrong = []
    for name, source in tomllib.loads((copy / "sources.toml").read_text("utf-8")).items():
        published, prefix = {}, source["folder"] + "/"
        with tarfile.open(fileobj=io.BytesIO(download(source["archive"]))) as archive:
            own = {file.relative_to(copy / name).as_posix(): file
                   for file in (copy / name).rglob("*") if file.is_file()}
            for entry in archive:
                path = entry.name.removeprefix(prefix)
                if entry.isfile() and path in own:
                    published[path] = tidy(archive.extractfile(entry).read())
        for path, file in own.items():
            if tidy(file.read_bytes()) != published.get(path):
                wrong.append(f"vendor/{copy.name}/{name}/{path} is not what was published")
        print(f"{copy.name}/{name}: {len(own)} files")
    return wrong


def fetch(name, version):
    """Everything in a published crate, by its path, and the checksum of the archive."""
    archive = download(SOURCE.format(name=name, version=version))
    files = {}
    with tarfile.open(fileobj=io.BytesIO(archive)) as crate:
        for entry in crate:
            if entry.isfile():
                path = entry.name.removeprefix(f"{name}-{version}/")
                files[path] = tidy(crate.extractfile(entry).read())
    return files, hashlib.sha256(archive).hexdigest()


def tidy(content):
    """Git keeps lines the way they end on Linux."""
    return content.replace(b"\r\n", b"\n")


def belongs(path, kept):
    return any(path == part or path.startswith(f"{part}/") for part in kept)


def copied(name):
    folder = VENDOR / name
    return {file.relative_to(folder).as_posix(): tidy(file.read_bytes())
            for file in folder.rglob("*") if file.is_file()}


def difference(before, after):
    """What was changed, in a form that `git apply` understands."""
    text = []
    for path in sorted(before.keys() | after.keys()):
        old, new = (files.get(path) for files in (before, after))
        if old == new:
            continue
        text += difflib.unified_diff(
            (old or b"").decode().splitlines(keepends=True),
            (new or b"").decode().splitlines(keepends=True),
            "/dev/null" if old is None else f"a/{path}",
            "/dev/null" if new is None else f"b/{path}")
    return "".join(text)


def compare(name, entry):
    """The patch as it is and as it should be."""
    files, checksum = fetch(name, entry["version"])
    if checksum != entry["sha256"]:
        sys.exit(f"{name} {entry['version']} is not what it was: {checksum}")
    published = {path: content for path, content in files.items() if belongs(path, entry["files"])}
    patch = VENDOR / f"{name}.patch"
    written = tidy(patch.read_bytes()).decode() if patch.exists() else ""
    return patch, written, difference(published, copied(name))


def renew(crates, name, version):
    entry = crates[name]
    files, checksum = fetch(name, version)
    folder = VENDOR / name
    shutil.rmtree(folder, ignore_errors=True)
    for path, content in files.items():
        if belongs(path, entry["files"]):
            (folder / path).parent.mkdir(parents=True, exist_ok=True)
            (folder / path).write_bytes(content)
    text = LIST.read_text("utf-8")
    for old, new in ((entry["version"], version), (entry["sha256"], checksum)):
        text = text.replace(f'"{old}"', f'"{new}"')
    LIST.write_text(text, "utf-8", newline="\n")
    patch = VENDOR / f"{name}.patch"
    if patch.exists():
        # Whatever does not fit any more ends up in files that end in `.rej`.
        subprocess.run(["git", "apply", "--reject", f"--directory=vendor/{name}", patch],
                       cwd=VENDOR.parent, check=False)
    print(f"{name} is {version} now. Look at the differences, then run `patch`.")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    orders = parser.add_subparsers(dest="order", required=True)
    orders.add_parser("check")
    orders.add_parser("patch")
    newer = orders.add_parser("renew")
    newer.add_argument("name")
    newer.add_argument("version")
    options = parser.parse_args()
    crates = tomllib.loads(LIST.read_text("utf-8"))
    if options.order == "renew":
        return renew(crates, options.name, options.version)
    wrong = []
    if options.order == "check":
        wrong = [problem for copy in OTHERS for problem in check_other(copy)]
    for name, entry in crates.items():
        patch, written, needed = compare(name, entry)
        if options.order == "patch":
            patch.write_text(needed, "utf-8", newline="\n")
        elif written != needed:
            wrong.append(f"{patch.name} does not say everything that was changed in vendor/{name}")
        lines = [line for line in needed.splitlines() if line[:1] in "+-" and line[:3] not in ("+++", "---")]
        print(f"{name} {entry['version']}: {len(lines)} changed lines")
    if wrong:
        sys.exit("\n".join(wrong))


if __name__ == "__main__":
    main()
