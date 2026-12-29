"""Measures LANlah between two real computers.

    cargo build --profile fast -p lanlah-engine --example meeting
    python3 scripts/pair.py first       # on one computer
    python3 scripts/pair.py second      # on the other one, within the same two minutes

Both begin together at the next even minute of the clock and take six minutes. Nobody has to talk
or to press anything, and nothing is recorded: the voices are ticks above a hum, which LANlah takes
for talking, the screens are painted landscapes, and nothing comes out of the speakers. Each side
writes down what has arrived. Put both files next to each other afterwards:

    python3 scripts/pair.py compare pair-first.json pair-second.json

Two clocks never say quite the same. Every voice is measured in both directions, so that cancels
out. If they are more than 0.2 seconds apart, set them first.

A firewall may ask whether the program is allowed to use the network. It is.
"""

import argparse
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ENDING = ".exe" if os.name == "nt" else ""
# Seconds until both have found each other, and those that are measured. Then somebody else begins.
PREPARE, MEASURE, REST = 20, 20, 12
# Both wait for the next full number of these, so that they begin together.
APPOINTMENT = 120
# What happens, who shows something, and who sends a file. The first one has the number 0.
MEETINGS = [
    ("talk", [], []),
    ("the first one shares a screen", [0], []),
    ("the second one shares a screen", [1], []),
    ("both share a screen", [0, 1], []),
    ("both send a file", [], [0, 1]),
    ("the first one shares a screen, and both send a file", [0], [0, 1]),
]
# A tick comes every 500 ms, so a voice that seems to be later than this is early instead,
# because of the clocks.
EARLY = 400


def work(process):
    """Seconds that the processor has spent for a program."""
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes

        times = [wintypes.FILETIME() for _ in range(4)]
        pointers = [ctypes.byref(one) for one in times]
        # The handle belongs to this script, and stays open until the process object goes.
        handle = wintypes.HANDLE(int(process._handle))
        if not ctypes.windll.kernel32.GetProcessTimes(handle, *pointers):
            return 0
        return sum((one.dwHighDateTime << 32 | one.dwLowDateTime) / 1e7 for one in times[2:])
    if sys.platform == "linux":
        try:
            fields = Path(f"/proc/{process.pid}/stat").read_text().rpartition(")")[2].split()
        except FileNotFoundError:
            return 0
        return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
    return 0


def processor():
    """What the processor is called, without anything about whose computer it is."""
    if sys.platform == "linux":
        found = re.search(r"model name\s*: (.+)", Path("/proc/cpuinfo").read_text())
        return found[1] if found else platform.machine()
    return os.environ.get("PROCESSOR_IDENTIFIER") or platform.processor() or platform.machine()


def wait(until):
    time.sleep(max(until - time.time(), 0))


def attend(options, number, title, shows, sends, begin):
    """Takes part in one meeting. Returns what has arrived here."""
    folder = Path(tempfile.mkdtemp(prefix="lanlah-pair-", dir=options.folder))
    files = ",".join(f"{sender}:{options.megabytes}" for sender in sends)
    command = [options.program, folder, number, 2, ",".join(map(str, shows)) or "-", files or "-",
               f"{begin + PREPARE:.3f}", MEASURE, *filter(None, [options.network])]
    surroundings = {**os.environ, "LANLAH_HEIGHT": str(options.height),
                    "LANLAH_MEGABITS": str(options.megabits)}
    # Shared screens take their time when nobody has anything to say.
    if not options.silent:
        surroundings["LANLAH_HUM"] = "1"
    if options.to:
        surroundings["LANLAH_ADDRESS"] = options.to
    try:
        with open(folder / "notes", "w+") as notes, open(folder / "trouble", "w+") as trouble:
            person = subprocess.Popen(list(map(str, command)), cwd=folder, stdout=notes,
                                      stderr=trouble, env=surroundings)
            wait(begin + PREPARE)
            before = work(person)
            wait(begin + PREPARE + MEASURE)
            effort = (work(person) - before) / MEASURE
            try:
                person.wait(REST - 2)
            except subprocess.TimeoutExpired:
                person.kill()
                person.wait()
            for file in notes, trouble:
                file.seek(0)
            lines, problem = notes.read().splitlines(), trouble.read().strip()[-600:]
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    return {"title": title, "lines": lines, "effort": round(effort, 3),
            "ended": person.returncode, "trouble": problem}


def take_part(options):
    number = ["first", "second"].index(options.what)
    options.program = options.program.resolve()
    if not options.program.is_file():
        sys.exit(f"{options.program} is not there. Build it first, see the beginning of this file.")
    # Leaves enough time to start the other one as well.
    begin = (int(time.time() + 10) // APPOINTMENT + 1) * APPOINTMENT
    length = PREPARE + MEASURE + REST
    chosen = [MEETINGS[number - 1] for number in options.only or range(1, len(MEETINGS) + 1)]
    print(f"Begins at {time.strftime('%H:%M:%S', time.localtime(begin))} and takes "
          f"{len(chosen) * length / 60:.0f} minutes. The other computer has to say the same time.",
          flush=True)
    results = []
    for place, (title, shows, sends) in enumerate(chosen):
        start = begin + place * length
        wait(start)
        result = attend(options, number, title, shows, sends, start)
        results.append(result)
        print(f"\n{title}: {result['effort'] * 100:.0f} % of a processor core")
        for line in result["lines"]:
            print(f"  {line}")
        if result["ended"]:
            print(f"  ended with {result['ended']}: {result['trouble']}")
        sys.stdout.flush()
    whole = {"side": options.what, "system": platform.platform(), "processor": processor(),
             "cores": os.cpu_count(), "network": options.network, "height": options.height,
             "megabits": options.megabits, "silent": options.silent, "begin": begin,
             "meetings": results}
    target = Path(options.out or f"pair-{options.what}.json")
    target.write_text(json.dumps(whole, indent=1) + "\n", encoding="utf-8")
    print(f"\nWrote {target.resolve()}")


def number_after(line, name):
    found = re.search(rf"\b{name} (-?[\d.]+|nan)", line, re.IGNORECASE)
    return float(found[1]) if found else float("nan")


def ages(line):
    """How late something usually is, for all but 5 %, and for all but 1 %."""
    found = re.search(r"\bms (\S+) (\S+) (\S+)", line)
    return [float(age) for age in found.groups()] if found else [float("nan")] * 3


def compare(options):
    sides = [json.loads(path.read_text(encoding="utf-8")) for path in options.files]
    sides.sort(key=lambda side: side["side"])
    if [side["side"] for side in sides] != ["first", "second"]:
        sys.exit("one file of the first computer and one of the second are needed")
    for side in sides:
        print(f"{side['side']}: {side['system']}, {side['processor']}, {side['cores']} threads")
    if sides[0]["begin"] != sides[1]["begin"]:
        sys.exit("they did not begin at the same time, so they never met")
    names = "first", "second"
    for first, second in zip(sides[0]["meetings"], sides[1]["meetings"]):
        print(f"\n{first['title']}")
        both = first, second
        for name, side in zip(names, both):
            if side["ended"]:
                print(f"  {name} ended with {side['ended']}: {side['trouble']}")
        voices = [next((line for line in side["lines"] if line.startswith("voice")), None)
                  for side in both]
        links = [line for side in both for line in side["lines"] if line.startswith("link")]
        for name, line in zip(names, links):
            print(f"  {name}: {line.split(' over ', 1)[1]} (ms there and back, % lost)")
        ahead = 0
        if all(voices):
            late = [[age - 500 if age > EARLY else age for age in ages(line)] for line in voices]
            # What the clock of the second one adds here, it takes away there.
            ahead = (late[0][0] - late[1][0]) / 2
            print(f"  voice: {(late[0][0] + late[1][0]) / 2:.0f} ms late, "
                  f"95 % within {(late[0][1] + late[1][1]) / 2:.0f} ms. "
                  f"The clocks are {abs(ahead):.0f} ms apart")
            for name, line in zip(names, voices):
                heard = number_after(line, "heard") / number_after(line, "of")
                print(f"    {name} hears {heard * 100:.0f} %, {number_after(line, 'buffer'):.0f} ms "
                      f"held back, {number_after(line, 'invented'):.1f} % made up")
        for name, side, shift in zip(names, both, (ahead, -ahead)):
            for line in side["lines"]:
                if line.startswith("show"):
                    usual, late, _ = ages(line)
                    form = line.rpartition(" format ")[2]
                    size = re.search(r"size (\d+) (\d+)", line)
                    print(f"  screen, seen by the {name}: {usual - shift:.0f} ms old, 95 % within "
                          f"{late - shift:.0f} ms, {number_after(line, 'rate'):.0f} per second, "
                          f"{number_after(line, 'gap'):.0f} ms at most without a new one, "
                          f"{number_after(line, 'megabits'):.1f} Mbit/s, "
                          f"{size[1]} x {size[2]}, {form}")
                elif line.startswith("whole"):
                    size, took = number_after(line, "whole"), number_after(line, "in")
                    print(f"  file, received by the {name}: {size:.0f} MB in {took:.1f} s, "
                          f"{size * 8 / max(took, 0.01):.0f} Mbit/s")
        effort = ", ".join(f"{name} {side['effort'] * 100:.0f} %" for name, side in zip(names, both))
        print(f"  processor (100 % is one core): {effort}")


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=["first", "second", "compare"])
    parser.add_argument("files", nargs="*", type=Path, help="the two results to compare")
    parser.add_argument("--network", help="use only this network, by the name of its adapter")
    parser.add_argument("--to", help="the address of the other computer, for networks in which "
                                     "nobody can be found, such as NetBird and WireGuard")
    parser.add_argument("--only", type=int, nargs="+", choices=range(1, len(MEETINGS) + 1),
                        help="only some of the six parts, the same ones on both computers")
    parser.add_argument("--height", type=int, default=720, help="lines of the screens")
    parser.add_argument("--megabits", type=int, default=25, help="per second and screen, at most")
    parser.add_argument("--megabytes", type=int, default=800, help="size of the files")
    parser.add_argument("--silent", action="store_true", help="measure how it is if nobody talks")
    parser.add_argument("--program", type=Path,
                        default=ROOT / f"target/fast/examples/meeting{ENDING}")
    parser.add_argument("--folder", type=Path, help="where files go in the meantime, 2 GB of them")
    parser.add_argument("--out", type=Path, help="where the result goes")
    options = parser.parse_args()
    if options.what == "compare":
        if len(options.files) != 2:
            parser.error("two files are needed")
        compare(options)
    else:
        take_part(options)


if __name__ == "__main__":
    main()
