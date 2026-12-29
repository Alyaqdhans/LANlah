"""Prints what CHANGELOG.md says about a version, for the notes of its release.

    python packaging/notes.py <version>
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


def main():
    version = sys.argv[1]
    text = (Path(__file__).resolve().parents[1] / "CHANGELOG.md").read_text("utf-8")
    section = re.search(rf"^## \[?{re.escape(version)}\]?[^\n]*\n(.*?)(?=^## |^\[|\Z)", text,
                        re.MULTILINE | re.DOTALL)
    if not section:
        sys.exit(f"CHANGELOG.md says nothing about {version}")
    sys.stdout.reconfigure(encoding="utf-8")
    base = f"{HOME}/releases/download/v{version}"
    print(section[1].strip())
    print(DOWNLOADS.format(v=version, base=base, home=HOME).rstrip())


if __name__ == "__main__":
    main()
