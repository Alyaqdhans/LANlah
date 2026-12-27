"""Writes down what people call emoji, so that they are found in both languages.

    python assets/emoji/build.py

The words come from the Common Locale Data Repository of the Unicode Consortium. Result:
words.txt next to this script, with a line for every emoji: the emoji itself, what it is
called in Arabic, and what it is called in English, with tabs in between. The first word of
both is its name.
"""

import json
from pathlib import Path
from urllib.request import Request, urlopen

HERE = Path(__file__).resolve().parent
VERSION = "49.0.0"
SOURCE = f"https://raw.githubusercontent.com/unicode-org/cldr-json/{VERSION}/cldr-json"
EMOJI = "https://unicode.org/Public/17.0.0/emoji/emoji-test.txt"
# These only say which form of an emoji is meant. LANlah finds the one without them.
STYLE = "\ufe0f"
SKINS = {chr(code) for code in range(0x1F3FB, 0x1F400)}


def fetch(address):
    request = Request(address, headers={"User-Agent": "lanlah-dev"})
    with urlopen(request, timeout=60) as answer:
        return answer.read().decode("utf-8")


def called(language):
    """What every emoji is called in a language: its name first, then everything else."""
    parts = [("cldr-annotations-full", "annotations"),
             ("cldr-annotations-derived-full", "annotationsDerived")]
    names = {}
    for package, kind in parts:
        text = fetch(f"{SOURCE}/{package}/{kind}/{language}/annotations.json")
        for emoji, words in json.loads(text)[kind]["annotations"].items():
            everything = words.get("tts", []) + words.get("default", [])
            names[emoji] = list(dict.fromkeys(word.replace("|", " ") for word in everything))
    return names


def main():
    known = []
    for line in fetch(EMOJI).splitlines():
        if "; fully-qualified" in line:
            codes = line.split(";")[0].split()
            emoji = "".join(chr(int(code, 16)) for code in codes)
            if not SKINS.intersection(emoji):
                known.append(emoji.replace(STYLE, ""))
    arabic, english = called("ar"), called("en")
    lines = [f"{emoji}\t{'|'.join(arabic.get(emoji, []))}\t{'|'.join(english.get(emoji, []))}\n"
             for emoji in known if emoji in arabic or emoji in english]
    (HERE / "words.txt").write_bytes("".join(lines).encode())
    print(f"{len(lines)} of {len(known)} emoji, {sum(map(len, lines)) // 1000} thousand letters")


if __name__ == "__main__":
    main()
