"""Collects the licenses of everything that is part of the program.

    python packaging/licenses.py <file to write> <target> ...

LANlah is made of many free programs, and most of their licenses ask for one thing: to be
passed on. Cargo knows which crates a target needs and has their sources, so nothing has
to be downloaded. Licenses that several crates share are written down once.
"""

import itertools
import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Files that say what may be done with something, as almost everybody calls them.
TEXT = re.compile(r"(licen[sc]e|copying|copyright|notice|patents|unlicense)", re.IGNORECASE)
# These say nothing, belong to tests, or are not part of what is built.
IGNORED = re.compile(r"\.(rs|py|c|h|cc|go|html|toml|json|yml|yaml|hpp|sh|pl|cmake)$|"
                     r"[/\\](tests?|testing|fuzz|benches|examples|third_party[/\\]googletest|"
                     r"node_modules|\.git)[/\\]", re.IGNORECASE)
WIDTH = 78

# How the texts of licenses begin that somebody has forgotten to put next to a program.
# Others have not, so there is one to take it from.
OPENINGS = {
    "BSL-1.0": "boost software license - version 1.0",
    "CC0-1.0": "creative commons legal code cc0 1.0 universal",
    "Apache-2.0": "apache license version 2.0, january 2004",
}
# Some add this at the end of the last one, and it has a name of its own.
EXCEPTION = "llvm exceptions to the apache 2.0 license"
# Only this one begins with a name that somebody else would not fit.
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


# Not crates, but inside all the same.
FFMPEG = ("FFmpeg", (ROOT / "vendor/ffmpeg/src/RELEASE").read_text("utf-8").strip())


def copied(folder):
    """The version of something in `vendor` that is not a crate."""
    sources = (ROOT / "vendor" / folder / "sources.toml").read_text("utf-8")
    return re.search(r'^version = "(.+)"', sources, re.M)[1]


NVENC = ("Interface of NVIDIA's Video Codec SDK", copied("nvenc"))
AMF = ("Interface of AMD's Advanced Media Framework", copied("amf"))


def crates(target):
    """Everything that is linked into the application for a target."""
    command = ["cargo", "metadata", "--locked", "--format-version", "1",
               "--filter-platform", target, "--manifest-path", ROOT / "Cargo.toml"]
    data = json.loads(subprocess.run(command, check=True, capture_output=True,
                                     encoding="utf-8").stdout)
    packages = {package["id"]: package for package in data["packages"]}
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    own = set(data["workspace_members"])
    waiting = [id for id in own if packages[id]["name"] == "lanlah-app"]
    found = set(waiting)
    while waiting:
        for dependency in nodes[waiting.pop()]["deps"]:
            id = dependency["pkg"]
            is_linked = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            is_macro = any("proc-macro" in part["kind"] for part in packages[id]["targets"])
            if is_linked and not is_macro and id not in found:
                found.add(id)
                waiting.append(id)
    return {(packages[id]["name"], packages[id]["version"]): packages[id] for id in found - own}


def texts(package):
    """What comes with a crate about licenses, also about what it has inside."""
    folder = Path(package["manifest_path"]).parent
    files = [file for file in folder.rglob("*") if file.is_file() and TEXT.search(file.name)
             and not IGNORED.search(str(file.relative_to(folder)))
             and not IGNORED.search("/" + str(file.relative_to(folder)))]
    named = package.get("license_file")
    if named and (folder / named) not in files:
        files.append(folder / named)
    found = {}
    for file in sorted(files):
        text = file.read_bytes().decode("utf-8", "replace").replace("\r\n", "\n").strip("\n ")
        if len(text) > 60:
            found[text] = file.relative_to(folder)
    return list(found)


def plain(text):
    """The same for the same text, however it is broken into lines."""
    return re.sub(r"\s+", " ", text).strip().lower()


def substitute(package, known, families):
    """The text for a crate that comes without one."""
    license = package["license"] or ""
    # Parts of a larger program often leave it to one of them.
    if relatives := families.get((package["repository"], license)):
        return relatives
    if "MIT" in license:
        people = ", ".join(re.sub(r"\s*<.*?>", "", person) for person in package["authors"])
        return [f"Copyright (c) {people or 'the authors of ' + package['name']}\n\n{MIT}"]
    name, _, exception = license.partition(" WITH ")
    for text in known:
        words = plain(text)
        is_whole = (exception == "LLVM-exception") == (EXCEPTION in words)
        if is_whole and words.startswith(OPENINGS.get(name, "nothing")):
            return [text]
    sys.exit(f"{package['name']} does not come with its license, {license}")


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    everything = {}
    for target in sys.argv[2:]:
        everything.update(crates(target))
    own = {key: texts(package) for key, package in everything.items()}
    everything[FFMPEG] = {"repository": "https://ffmpeg.org", "license": "LGPL-2.1-or-later"}
    folder = ROOT / "vendor/ffmpeg/src"
    own[FFMPEG] = [(folder / name).read_text("utf-8").strip()
                   for name in ("COPYING.LGPLv2.1", "CREDITS")]
    everything[NVENC] = {"repository": "https://github.com/FFmpeg/nv-codec-headers",
                         "license": "MIT"}
    header = (ROOT / "vendor/nvenc/include/nvEncodeAPI.h").read_text("utf-8")
    header = header.partition("*/")[0].splitlines()
    own[NVENC] = ["\n".join(line.lstrip(" /*") for line in header).strip()]
    everything[AMF] = {"repository": "https://github.com/GPUOpen-LibrariesAndSDKs/AMF",
                       "license": "MIT"}
    header = (ROOT / "vendor/amf/include/core/Version.h").read_text("utf-8")
    header = itertools.takewhile(lambda line: line.startswith("//"), header.splitlines())
    own[AMF] = ["\n".join(line.lstrip(" /") for line in header).strip()]
    known = [text for found in own.values() for text in found]
    families = {(everything[key]["repository"], everything[key]["license"]): found
                for key, found in own.items() if found and everything[key]["repository"]}
    shared, wording = defaultdict(list), {}
    for (name, version), package in sorted(everything.items()):
        for text in own[name, version] or substitute(package, known, families):
            wording.setdefault(plain(text), text)
            shared[plain(text)].append(f"{name} {version}")
    others = [*ROOT.glob("assets/*/licenses/*.txt"), *ROOT.glob("crates/*/licenses/*.txt")]
    others.sort(key=lambda other: other.stem)

    parts = ["LANlah is made of many other free programs. This is what their authors want you to\n"
             "know. LANlah itself is licensed under the GNU General Public License, see LICENSE.\n",
             "Programs\n--------\n"]
    for (name, version), package in sorted(everything.items()):
        source = package["repository"] or package["homepage"] or "https://crates.io/crates/" + name
        parts.append(f"{name} {version}, {package['license'] or 'see below'}\n    {source}\n")
    parts.append("\nFonts, pictures, words and networks\n-----------------------------------\n")
    parts += [f"{other.stem}\n" for other in others]
    for key, users in sorted(shared.items(), key=lambda entry: (-len(entry[1]), entry[1])):
        names = ", ".join(users)
        parts.append(f"\n{'=' * WIDTH}\n{names}\n{'=' * WIDTH}\n\n{wording[key]}\n")
    for other in others:
        text = other.read_text("utf-8").strip()
        parts.append(f"\n{'=' * WIDTH}\n{other.stem}\n{'=' * WIDTH}\n\n{text}\n")
    output = Path(sys.argv[1])
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes("".join(parts).encode())
    print(f"{len(everything)} programs, {len(shared)} texts, {output.stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
