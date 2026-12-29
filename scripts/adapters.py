"""Finds out what the graphics cards of a Linux computer can do with video.

    python3 scripts/adapters.py              # five to ten minutes, nobody has to do anything
    python3 scripts/adapters.py --sharing    # half a minute, while LANlah shares something

LANlah encodes with the processor on Linux, and this says what it takes to change that. Everything
goes into the folder `adapters`: what the drivers offer (VA-API and Vulkan), how fast each card
encodes and decodes, and what the desktop hands over when something is shared.

It needs no special rights, never looks at the screen, and leaves out the names of the computer and
of whoever uses it. What it uses if it is there: lspci, vainfo, vulkaninfo, wayland-info and pw-dump.
It also downloads ffmpeg (60 MB) into the cache, because the one of most distributions is too old
for some of this.
"""

import argparse
import getpass
import hashlib
import json
import os
import platform
import re
import shutil
import socket
import subprocess
import sys
import tarfile
import time
import urllib.request
from pathlib import Path

BUILDS = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest"
ARCHIVE = {"x86_64": "ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz",
           "aarch64": "ffmpeg-n9.1-latest-linuxarm64-gpl-9.1.tar.xz"}
CACHE = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "lanlah-adapters"
SIZES = [(1280, 720), (1920, 1080), (2560, 1440)]
CODECS = ["h264", "hevc", "av1"]
# Pictures for every measurement, and seconds after which one has failed.
COUNT, PATIENCE = 600, 90
# Older drivers only offer this when they are asked to.
HIDDEN = {"RADV_PERFTEST": "video_decode,video_encode", "RADV_EXPERIMENTAL": "video_decode,video_encode",
          "ANV_DEBUG": "video-decode,video-encode"}


def clean(text):
    """Leaves out whose computer it is."""
    for name, instead in [(str(Path.home()), "~"), (socket.gethostname(), "COMPUTER"),
                          (getpass.getuser(), "USER")]:
        if len(name) > 2:
            text = re.sub(rf"(?<![\w-]){re.escape(name)}(?![\w-])", instead, text)
    return text


def ask(*command, more=None, patience=60):
    """What a program says, or why it says nothing."""
    if not shutil.which(command[0]):
        return f"{command[0]} is not installed\n"
    try:
        done = subprocess.run(command, capture_output=True, text=True, errors="replace",
                              timeout=patience, env={**os.environ, **(more or {})}, check=False)
    except subprocess.TimeoutExpired:
        return f"{command[0]} did not answer within {patience} s\n"
    end = f"\n(ended with {done.returncode})\n" if done.returncode else ""
    return clean(done.stdout + done.stderr + end)


def read(path):
    try:
        return Path(path).read_text(errors="replace").strip()
    except OSError:
        return ""


def cards():
    """The graphics cards, by the files with which programs without a window reach them."""
    found = []
    for node in sorted(Path("/dev/dri").glob("renderD*")):
        device = Path("/sys/class/drm") / node.name / "device"
        driver = re.search(r"^DRIVER=(.+)$", read(device / "uevent"), re.MULTILINE)
        found.append({"node": str(node), "driver": driver[1] if driver else "?",
                      "vendor": read(device / "vendor"), "device": read(device / "device"),
                      "may": os.access(node, os.R_OK | os.W_OK)})
    return found


def system():
    """Everything around the cards that makes a difference."""
    release = dict(line.split("=", 1) for line in read("/etc/os-release").splitlines() if "=" in line)
    model = re.search(r"model name\s*: (.+)", read("/proc/cpuinfo"))
    memory = re.search(r"MemTotal:\s*(\d+)", read("/proc/meminfo"))
    lines = [
        f"system     {release.get('PRETTY_NAME', '?').strip(chr(34))}, Linux {platform.release()}, "
        f"{platform.machine()}",
        f"processor  {model[1] if model else '?'}, {os.cpu_count()} threads",
        f"memory     {int(memory[1]) / 1e6:.0f} GB" if memory else "memory     ?",
        *(f"{name:10} {os.environ.get(name, '')}" for name in
          ("XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP", "WAYLAND_DISPLAY", "DISPLAY",
           "LIBVA_DRIVER_NAME", "VK_ICD_FILENAMES", "VK_DRIVER_FILES")),
    ]
    text = "\n".join(lines) + "\n\n"
    for card in cards():
        text += (f"card       {card['node']} {card['driver']} {card['vendor']}:{card['device']} "
                 f"{'' if card['may'] else 'NOT ALLOWED'}\n")
    text += "\n" + ask("lspci", "-nnk", "-d", "::0300") + ask("lspci", "-nnk", "-d", "::0302")
    text += ask("lspci", "-nnk", "-d", "::0380") + "\n"
    text += ask("ls", "-l", "/dev/dri", "/dev/dri/by-path") + "\n"
    versions = [("gnome-shell", "--version"), ("plasmashell", "--version"), ("kwin_wayland", "--version"),
                ("sway", "--version"), ("Hyprland", "--version"), ("pipewire", "--version"),
                ("wireplumber", "--version"), ("nvidia-smi", "-L"), ("ffmpeg", "-version")]
    for command in versions:
        if shutil.which(command[0]):
            text += f"--- {command[0]}\n" + "\n".join(ask(*command).splitlines()[:3]) + "\n"
    portals = sorted(Path("/usr/share/xdg-desktop-portal/portals").glob("*.portal"))
    text += "--- portals\n" + "\n".join(path.stem for path in portals) + "\n"
    names = "mesa|libva|vulkan|intel-media|nvidia|pipewire|portal|gstreamer1.0-pipewire|libdrm"
    for lister in (["dpkg-query", "-W"], ["rpm", "-qa"], ["pacman", "-Q"]):
        if shutil.which(lister[0]):
            found = sorted(line for line in ask(*lister).splitlines() if re.search(names, line))
            if found:
                text += f"--- {lister[0]}\n" + "\n".join(found) + "\n"
    return clean(text)


def fetch_ffmpeg():
    """The same ffmpeg for everybody. Returns where it is, or why it is not there."""
    name = ARCHIVE.get(platform.machine())
    if not name:
        return None, f"there is no ffmpeg for {platform.machine()}"
    folder = CACHE / name.removesuffix(".tar.xz")
    program = folder / "bin" / "ffmpeg"
    if program.is_file():
        return program, ""
    CACHE.mkdir(parents=True, exist_ok=True)
    archive = CACHE / name
    try:
        print("Downloads ffmpeg, about 60 MB", flush=True)
        with urllib.request.urlopen(f"{BUILDS}/checksums.sha256", timeout=60) as answer:
            sums = dict(reversed(line.split()) for line in answer.read().decode().splitlines() if line)
        with urllib.request.urlopen(f"{BUILDS}/{name}", timeout=60) as answer, open(archive, "wb") as file:
            shutil.copyfileobj(answer, file)
        if hashlib.sha256(archive.read_bytes()).hexdigest() != sums.get(name):
            return None, "ffmpeg did not arrive as it was published"
        with tarfile.open(archive) as whole:
            whole.extractall(CACHE, filter="data")
    except (OSError, tarfile.TarError, ValueError) as error:
        return None, f"ffmpeg cannot be downloaded: {error}"
    finally:
        archive.unlink(missing_ok=True)
    return program, ""


class Bench:
    """Runs ffmpeg, and writes down how fast it was."""

    def __init__(self, program, out):
        self.program, self.out = program, out
        self.rows = []

    def run(self, *arguments, count=COUNT, output=("-f", "null", "-")):
        """Pictures per second, or why there are none, and how many seconds all of it took."""
        command = [self.program, "-hide_banner", "-nostdin", "-loglevel", "error", "-stats", "-y",
                   *arguments, "-frames:v", count, *output]
        begin = time.monotonic()
        try:
            done = subprocess.run(list(map(str, command)), capture_output=True, text=True,
                                  errors="replace", timeout=PATIENCE, check=False)
        except subprocess.TimeoutExpired:
            return None, f"nothing within {PATIENCE} s", PATIENCE
        took = time.monotonic() - begin
        lines = [line for line in re.split(r"[\r\n]+", done.stderr) if line.strip()]
        rates = re.findall(r"fps=\s*([\d.]+)", done.stderr)
        frames = re.findall(r"frame=\s*(\d+)", done.stderr)
        if done.returncode or not frames or not int(frames[-1]):
            # The first line says what went wrong, and all others what came of it.
            problems = [re.sub(r"^\[[^]]*\] ", "", line) for line in lines if not line.startswith("frame=")]
            return None, clean((problems or ["no reason given"])[0])[:200], took
        # Very few pictures have no rate of their own.
        rate = float(rates[-1]) if rates and float(rates[-1]) > 0 else int(frames[-1]) / took
        return rate, "", took

    def note(self, card, way, what, codec, size, result):
        rate, problem, _ = result
        row = [card, way, what, codec, size, f"{rate:.0f}" if rate else "", f"{1000 / rate:.1f}" if rate else "",
               problem]
        self.rows.append(row)
        said = f"{rate:5.0f} per second, {1000 / rate:5.1f} ms each" if rate else problem[:90]
        print(f"  {way:7} {what:22} {codec:5} {size:10} {said}", flush=True)
        head = ["card", "way", "what", "codec", "size", "per second", "ms each", "problem"]
        table = "\n".join("\t".join(row) for row in [head, *self.rows]) + "\n"
        (self.out / "speeds.tsv").write_text(table, encoding="utf-8")
        return rate


def picture(size, form):
    """Thirty pictures on the card, over and over, so that only the card has something to do."""
    source = ["-f", "lavfi", "-i", f"testsrc2=size={size[0]}x{size[1]}:rate=60"]
    return source, f"format={form},hwupload=extra_hw_frames=40,loop=loop=-1:size=30:start=0"


def encode(bench, card, way, device):
    """All codecs in all sizes, one picture after the other as LANlah does it."""
    options = {
        "vaapi": ["-rc_mode", "CQP", "-bf", 0, "-g", 9999, "-async_depth", 1],
        "vulkan": ["-rc_mode", "cqp", "-qp", 28, "-tune", "ull", "-bf", 0, "-g", 9999, "-async_depth", 1],
    }[way]
    for codec in CODECS:
        coder = ["-c:v", f"{codec}_{way}", *options]
        if way == "vaapi":
            coder += ["-global_quality", 100 if codec == "av1" else 28]
        works = False
        for size in SIZES:
            source, chain = picture(size, "nv12")
            name = f"{size[0]}x{size[1]}"
            result = bench.run(*device, *source, "-vf", chain, *coder)
            works = bench.note(card, way, "encode", codec, name, result) or works
            if not works and size == SIZES[0]:
                # In case that the card can encode, but cannot show the same pictures again.
                result = bench.run(*device, *source, "-vf", chain.partition(",loop")[0], *coder)
                bench.note(card, way, "upload and encode", codec, name, result)
            if not works:
                break
        if not works:
            # Some Intel cards only have the other way in, which takes less power.
            if way != "vaapi":
                continue
            source, chain = picture(SIZES[1], "nv12")
            result = bench.run(*device, *source, "-vf", chain, *coder, "-low_power", 1)
            bench.note(card, way, "encode, low power", codec, "1920x1080", result)
            continue
        source, chain = picture(SIZES[1], "nv12")
        if way == "vaapi":
            result = bench.run(*device, *source, "-vf", chain, *coder, "-low_power", 1)
            bench.note(card, way, "encode, low power", codec, "1920x1080", result)
            # A screen comes as red, green and blue, and the card has to convert it.
            source, screen = picture(SIZES[1], "bgr0")
            screen += ",scale_vaapi=w=1920:h=1080:format=nv12"
            result = bench.run(*device, *source, "-vf", screen, *coder)
            bench.note(card, way, "convert and encode", codec, "1920x1080", result)
        # How long it takes until an encoder is there: with one picture, and without an encoder.
        _, problem, whole = bench.run(*device, *source, "-vf", chain, *coder, count=1)
        _, _, rest = bench.run(*device, *source, "-vf", chain, count=1, output=("-c:v", "wrapped_avframe",
                                                                                "-f", "null", "-"))
        print(f"  {way:7} {'start':22} {codec:5} {'1920x1080':10} {problem or f'{(whole - rest) * 1000:.0f} ms'}")
        bench.rows.append([card, way, "start", codec, "1920x1080", "", f"{(whole - rest) * 1000:.0f}", problem])


def samples(bench, folder):
    """A short film in every format, made by the processor."""
    makers = {"h264": ["libx264", "-preset", "veryfast"], "hevc": ["libx265", "-preset", "ultrafast"],
              "av1": ["libsvtav1", "-preset", 12]}
    made = {}
    for codec, maker in makers.items():
        path = folder / f"{codec}.mkv"
        source = ["-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60"]
        extra = ["-x265-params", "log-level=none"] if codec == "hevc" else []
        rate, problem, _ = bench.run(*source, "-pix_fmt", "yuv420p", "-c:v", *maker, "-bf", 0, "-b:v", "12M",
                                     *extra, count=300, output=(path,))
        if rate:
            made[codec] = path
        else:
            print(f"  there is no sample in {codec}: {problem}")
    return made


def decode(bench, card, way, device, films):
    for codec, path in films.items():
        source = [*device, "-hwaccel", way, "-hwaccel_device", "card", "-hwaccel_output_format", way,
                  "-extra_hw_frames", 8, "-stream_loop", 1, "-i", path]
        # Whatever is not decoded on the card has another kind of pictures, and fails here.
        result = bench.run(*source)
        rate = bench.note(card, way, "decode", codec, "1920x1080", result)
        if rate and way == "vaapi":
            # The window of LANlah is drawn with Vulkan, so pictures have to get there.
            result = bench.run(*source, "-vf", "hwmap=derive_device=vulkan")
            bench.note(card, way, "decode, on to Vulkan", codec, "1920x1080", result)


def vulkan_name(program, number):
    """What the card with this number is called, or nothing if there is none."""
    said = ask(str(program), "-hide_banner", "-loglevel", "verbose", "-init_hw_device", f"vulkan=card:{number}")
    found = re.search(r"Device \d+ selected: (.+?) \(", said) or re.search(rf"^.*\s{number}: (.+?) \(", said,
                                                                         re.MULTILINE)
    is_there = "Device creation failed" not in said and "Failed to set value" not in said
    return found[1].strip() if found and is_there else None


def everything(out):
    print("The system and what its drivers offer", flush=True)
    (out / "system.txt").write_text(system(), encoding="utf-8")
    for card in cards():
        node = card["node"]
        said = ask("vainfo", "--display", "drm", "--device", node, "-a")
        (out / f"vainfo-{Path(node).name}.txt").write_text(said, encoding="utf-8")
    (out / "vulkan-summary.txt").write_text(ask("vulkaninfo", "--summary"), encoding="utf-8")
    (out / "vulkan-video.txt").write_text(ask("vulkaninfo", "--show-video-props"), encoding="utf-8")
    hidden = ask("vulkaninfo", "--show-video-props", more=HIDDEN)
    (out / "vulkan-video-hidden.txt").write_text(hidden, encoding="utf-8")
    (out / "vulkan-all.txt").write_text(ask("vulkaninfo"), encoding="utf-8")
    if os.environ.get("WAYLAND_DISPLAY"):
        shared = ask("wayland-info", "-i", "zwp_linux_dmabuf_v1")
        (out / "wayland-dmabuf.txt").write_text(shared, encoding="utf-8")
    program, problem = fetch_ffmpeg()
    if not program:
        print(problem)
        (out / "speeds.tsv").write_text(problem + "\n", encoding="utf-8")
        return
    bench = Bench(program, out)
    folder = out / "films"
    folder.mkdir(exist_ok=True)
    try:
        print("\nFilms to decode")
        films = samples(bench, folder)
        for card in cards():
            print(f"\n{card['node']}, {card['driver']}", flush=True)
            if card["driver"] == "nvidia":
                print("  VA-API does not encode with the driver of NVIDIA, so only Vulkan counts")
            device = ["-init_hw_device", f"vaapi=card:{card['node']}", "-filter_hw_device", "card"]
            name = f"{card['node']} {card['driver']}"
            encode(bench, name, "vaapi", device)
            decode(bench, name, "vaapi", device, films)
        os.environ.update(HIDDEN)
        names = [vulkan_name(program, number) for number in range(6)]
        is_real = [bool(name) and not name.startswith("llvmpipe") for name in names]
        for number, name in enumerate(names):
            # The processor only pretends to be a card if there is no other one.
            if not name or (any(is_real) and not is_real[number]):
                continue
            print(f"\nVulkan {number}, {name}", flush=True)
            device = ["-init_hw_device", f"vulkan=card:{number}", "-filter_hw_device", "card"]
            encode(bench, name, "vulkan", device)
            decode(bench, name, "vulkan", device, films)
    finally:
        shutil.rmtree(folder, ignore_errors=True)


def spent():
    """Seconds that every thread of LANlah has had of the processor."""
    found = {}
    for process in Path("/proc").glob("[0-9]*"):
        if read(process / "comm") != "lanlah":
            continue
        for thread in (process / "task").glob("*"):
            fields = read(thread / "stat").rpartition(")")[2].split()
            if len(fields) > 12:
                time_ = (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
                found[process.name, thread.name, read(thread / "comm")] = time_
    return found


def sharing(out):
    """What the desktop hands over, and what it costs to share it."""
    before = spent()
    if not before:
        sys.exit("LANlah is not running. Start it, share something and let somebody watch.")
    seconds = 10
    time.sleep(seconds)
    after = spent()
    shares = {key: (after[key] - before[key]) / seconds * 100 for key in after.keys() & before.keys()}
    lines = [f"{sum(shares.values()):6.1f} % of a core in all"]
    lines += [f"{share:6.1f} % {key[2]}" for key, share in sorted(shares.items(), key=lambda one: -one[1])[:20]]
    text = "\n".join(lines) + "\n"
    print(text)
    (out / "sharing-processor.txt").write_text(text, encoding="utf-8")
    streams = []
    try:
        whole = json.loads(ask("pw-dump"))
    except ValueError:
        whole = []
    for one in whole:
        info = one.get("info") or {}
        props = info.get("props") or {}
        if "Video" in str(props.get("media.class")):
            keep = "media.class", "node.name", "media.name", "object.serial"
            streams.append({"id": one.get("id"), "props": {name: props.get(name) for name in keep},
                            "state": info.get("state"), "params": info.get("params")})
    (out / "sharing-pipewire.json").write_text(clean(json.dumps(streams, indent=1)) + "\n", encoding="utf-8")
    print(f"{len(streams)} streams with pictures. There should be one of the desktop and one of LANlah, "
          "unless this is X11.")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--sharing", action="store_true", help="look at LANlah while it shares something")
    parser.add_argument("--out", type=Path, default=Path("adapters"), help="the folder for all of it")
    options = parser.parse_args()
    if sys.platform != "linux":
        sys.exit("this is only for Linux")
    options.out.mkdir(parents=True, exist_ok=True)
    if options.sharing:
        sharing(options.out)
    else:
        everything(options.out)
    print(f"\nEverything is in {options.out.resolve()}")


if __name__ == "__main__":
    main()
