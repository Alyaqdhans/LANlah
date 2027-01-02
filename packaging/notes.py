"""Prints what CHANGELOG.md says about a version, for the notes of its release, or only what the
release is called.

    python packaging/notes.py [--title] <version>
"""

import re
import sys
from pathlib import Path

DOWNLOADS = """
### Downloads

| System | File |
|---|---|
| Windows 10 and 11 | [Setup]({base}/LANlah-{v}-windows-x64-setup.exe), [MSI package]({base}/LANlah-{v}-windows-x64.msi) or [portable]({base}/LANlah-{v}-windows-x64-portable.zip) |
| macOS 11 and later | [Disk image]({base}/LANlah-{v}-macos-universal.dmg) for Apple and Intel processors |
| Linux, x86-64 | [AppImage]({base}/LANlah-{v}-linux-x86_64.AppImage), [Debian and Ubuntu]({base}/lanlah_{v}_amd64.deb), [Fedora, RHEL and openSUSE]({base}/lanlah-{v}-1.x86_64.rpm) or [archive]({base}/LANlah-{v}-linux-x86_64.tar.gz) |
| Linux, ARM | [AppImage]({base}/LANlah-{v}-linux-aarch64.AppImage), [Debian and Ubuntu]({base}/lanlah_{v}_arm64.deb), [Fedora, RHEL and openSUSE]({base}/lanlah-{v}-1.aarch64.rpm) or [archive]({base}/LANlah-{v}-linux-aarch64.tar.gz) |

LANlah isn't signed with a paid certificate, so Windows and macOS warn you the first time you open it. [How to install LANlah]({home}#install) shows what to click. To check that a file was really built from this code, run `gh attestation verify <file> --repo Alyaqdhans/LANlah`.
"""
HOME = "https://github.com/Alyaqdhans/LANlah"
CODE = re.compile(r"(```.*?```|`[^`\n]*`)", re.DOTALL)
MENTION = re.compile(r"(?<![\w@./-])@[A-Za-z0-9][\w-]*")


def quiet(text):
    """Outside of code, GitHub takes every word after an @ for an account. It tells whoever has it,
    and lists them below the release as somebody who has worked on it."""
    parts = CODE.split(text)
    return "".join(part if place % 2 else MENTION.sub(r"`\g<0>`", part)
                   for place, part in enumerate(parts))


def main():
    version = sys.argv[-1]
    text = (Path(__file__).resolve().parents[1] / "CHANGELOG.md").read_text("utf-8")
    section = re.search(rf"^## {re.escape(version)}(?: · ([^\n]+?))? \([^\n]*\n(.*?)(?=^## |\Z)",
                        text, re.MULTILINE | re.DOTALL)
    if not section:
        sys.exit(f"CHANGELOG.md says nothing about {version}")
    sys.stdout.reconfigure(encoding="utf-8")
    title, changes = section.groups()
    if "--title" in sys.argv:
        print(f"LANlah {version}: {title}" if title else f"LANlah {version}")
        return
    base = f"{HOME}/releases/download/v{version}"
    print(quiet(changes.strip()))
    print(DOWNLOADS.format(v=version, base=base, home=HOME).rstrip())


if __name__ == "__main__":
    main()
