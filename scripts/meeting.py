"""Holds meetings of real clients in networks that are as slow as those of real people.

    cargo build -p lanlah-engine --example meeting
    sudo python3 scripts/meeting.py target/debug/examples/meeting [part of a name ...]

Works on Linux only. Every participant is a program of its own in a network of its own,
and all of them are connected with lines that have a rate, a delay and a buffer. For
every meeting there is one line about voices, one about shows and one about files, each
number that of whoever has the most trouble. It fails when somebody would complain.
"""

import argparse
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

BRIDGE = "lanlah"
CGROUP = Path("/sys/fs/cgroup")
# Everything that people store stays in the memory, so it does not matter how slow the disk is.
MEMORY = Path("/dev/shm")
# Seconds until everybody has found each other, talks, and watches, and those that are
# measured.
PREPARE, MEASURE = 18, 20
# Seconds until everybody must have left after that.
PATIENCE = 20


@dataclass
class Line:
    """A line in one direction: megabits per second, milliseconds to the other end, and
    milliseconds that can wait in front of it."""

    rate: float
    delay: float = 8
    buffer: float = 200
    # Percentage of packets that get lost, and other things that netem can do.
    loss: float = 0
    more: str = ""
    # Bytes that every packet costs on top of its own.
    packet: int = 0

    def netem(self):
        limit = math.ceil((self.buffer + self.delay) * self.rate * 1000 / 8 / 1300) + 10
        loss = f"loss {self.loss}%" if self.loss else ""
        return (f"netem rate {self.rate}mbit {self.packet or ''} delay {self.delay}ms {loss} "
                f"{self.more} limit {limit}")


@dataclass
class Meeting:
    title: str
    # The lines up and down of everybody.
    homes: list
    shows: list
    # Who has a file for all others, and how many megabytes it has. That should be enough for
    # the whole meeting.
    files: dict = field(default_factory=dict)
    # What everybody shares instead, for instance the air of a wireless network.
    air: Line = None
    # Who has a slow computer: a percentage of a processor core, by their numbers.
    slow: dict = field(default_factory=dict)
    # Whether everybody keeps to themselves what they watch, and whose computer is switched off
    # in the middle of the meeting.
    alone: bool = False
    gone: int = None
    # Whether only the first one may speak, how many others get the word, how many seconds later the
    # second half of them comes, and how many seconds all of them have until everything is calm.
    school: bool = False
    word: int = 0
    late: float = 0
    calm: float = 0
    # What nobody should have to put up with: how late voices are, how much of them is
    # made up, how old pictures are, how long they stand still, and how few there are.
    voice: float = 150
    invented: float = 1.5
    age: float = 400
    gap: float = 700
    rate: float = 20
    # Megabits per second that everybody gets of a file, and of a show.
    file: float = 1
    show: float = 0


def home(up, down, **more):
    return Line(up, **more), Line(down, **more)


FAST = home(500, 500, delay=0.2, buffer=20)
HOME = home(20, 50)
CABLE = home(1000, 1000, delay=0.2, buffer=20)
# What everybody in a room shares. Every packet needs the air for a while, no matter how small it
# is: that counts as if it were so many bytes larger.
AIR = Line(200, delay=0.5, buffer=100, loss=0.3, more="slot 1ms 6ms", packet=1200)

MEETINGS = [
    Meeting("local network: four people, two shows",
            [FAST] * 4, [0, 1], voice=110, age=150, gap=300),
    Meeting("homes with 20 up and 50 down: four people, two shows",
            [home(20, 50)] * 4, [0, 1]),
    Meeting("homes with 20 up and 50 down: five people, all of them show something",
            [home(20, 50)] * 5, [0, 1, 2, 3, 4], rate=15),
    Meeting("one wireless network for five people with three shows",
            [None] * 5, [0, 1, 2],
            air=Line(75, delay=0.5, buffer=100, loss=0.3, more="slot 1ms 6ms")),
    Meeting("three shows for somebody with 12 down",
            [home(10, 12)] + [home(200, 200, delay=4, buffer=50)] * 3, [1, 2, 3], rate=15),
    Meeting("one of three viewers has 4 down",
            [home(200, 100, delay=4, buffer=50)] * 3 + [home(10, 4)], [0], rate=12),
    Meeting("homes with 20 up and 50 down: four people talk, one of them sends a file",
            [home(20, 50)] * 4, [], files={0: 120}, file=12),
    Meeting("homes with 20 up and 50 down: somebody shows something and sends a file",
            [home(20, 50)] * 4, [0], files={0: 120}),
    Meeting("a fast network: a show, and two people send a file",
            [home(200, 200, delay=0.2, buffer=20)] * 4, [0], files={0: 250, 1: 250},
            voice=110, age=150, gap=300, file=30),
    Meeting("one wireless network for four people with a show and a file",
            [None] * 4, [0], files={1: 120},
            air=Line(75, delay=0.5, buffer=100, loss=0.3, more="slot 1ms 6ms")),
    # Six people watch, which is too much for one of these homes.
    Meeting("one show for six homes, and everybody is on their own",
            [HOME] * 7, [0], alone=True, rate=15),
    Meeting("one show for six homes, and they help each other",
            [HOME] * 7, [0], show=6),
    Meeting("they help each other, and one of them is switched off",
            [HOME] * 7, [0], show=5, gone=3),
    Meeting("they help each other, and everybody has another connection",
            [HOME, home(15, 50), home(30, 100), home(8, 40), home(12, 50), home(25, 50),
             home(6, 30)], [0], show=5),
    Meeting("one of three viewers has a very slow computer",
            [FAST] * 4, [0], slow={3: 24}, voice=400, age=800, rate=10),
    # Forty people need a large computer, so these are only held when somebody asks for them.
    Meeting("a class of 40 in a network with cables", [CABLE] * 40, [0], school=True),
    Meeting("a class of 40, and half of it comes later", [CABLE] * 40, [0], school=True, late=8),
    Meeting("a class of 40 in one wireless network", [None] * 40, [0], school=True, air=AIR, calm=25),
    Meeting("a class of 40 in one wireless network, and a student answers", [None] * 40, [0],
            school=True, air=AIR, word=1, calm=25),
    Meeting("a class of 40 in one wireless network, without a show", [None] * 40, [],
            school=True, air=AIR),
]


def run(command, **more):
    return subprocess.run(command.split(), check=True, **more)


def tidy_up():
    """Removes whatever is left of an earlier meeting."""
    names = json.loads(subprocess.run(["ip", "-j", "netns"], capture_output=True, text=True,
                                      check=True).stdout or "[]")
    for name in (entry["name"] for entry in names):
        if name.startswith(BRIDGE):
            run(f"ip netns delete {name}")
    links = json.loads(subprocess.run(["ip", "-j", "link"], capture_output=True, text=True,
                                      check=True).stdout)
    for name in (link["ifname"] for link in links):
        if name.startswith(BRIDGE):
            subprocess.run(["ip", "link", "delete", name], capture_output=True, check=False)
    for group in CGROUP.glob(f"{BRIDGE}-*"):
        group.rmdir()


def build(meeting):
    """Makes the networks of a meeting."""
    # All of them share the list of neighbours of this computer. With more than 32 people, who all
    # know each other, it would be full, which no computer of its own would ever notice.
    for number in (1, 2, 3):
        run(f"sysctl -qw net.ipv4.neigh.default.gc_thresh{number}={4096 * number}")
    run(f"ip link add {BRIDGE} type bridge")
    run(f"ip link set {BRIDGE} up")
    if meeting.air:
        run(f"ip link add {BRIDGE}-air type ifb")
        run(f"ip link set {BRIDGE}-air up")
        run(f"tc qdisc add dev {BRIDGE}-air root {meeting.air.netem()}")
    for number, lines in enumerate(meeting.homes):
        name = f"{BRIDGE}{number}"
        inside = f"ip netns exec {name}"
        run(f"ip netns add {name}")
        run(f"ip link add {name} type veth peer name eth0 netns {name}")
        run(f"ip link set {name} master {BRIDGE} up")
        run(f"ip -n {name} address add 10.77.0.{number + 1}/24 broadcast + dev eth0")
        run(f"ip -n {name} link set lo up")
        run(f"ip -n {name} link set eth0 up")
        # Packets go over a real line one by one.
        for where, device in [(inside, "eth0"), ("", name)]:
            run(f"{where} ethtool -K {device} gso off tso off gro off", stdout=subprocess.DEVNULL)
        if lines:
            up, down = lines
            run(f"{inside} tc qdisc add dev eth0 root {up.netem()}")
            run(f"tc qdisc add dev {name} root {down.netem()}")
        else:
            run(f"tc qdisc add dev {name} handle ffff: ingress")
            run(f"tc filter add dev {name} parent ffff: matchall "
                f"action mirred egress redirect dev {BRIDGE}-air")


def slow_down(pid, percentage):
    """Gives a program no more than a part of a processor core."""
    group = CGROUP / f"{BRIDGE}-{pid}"
    group.mkdir()
    (group / "cpu.max").write_text(f"{percentage * 200} 20000")
    (group / "cgroup.procs").write_text(str(pid))


def work(pid):
    """Seconds that the processor has spent for a program."""
    try:
        fields = Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()
    except FileNotFoundError:
        return 0
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def traffic(number):
    """Bytes that somebody has sent."""
    return int(Path(f"/sys/class/net/{BRIDGE}{number}/statistics/rx_bytes").read_text())


def room(pid):
    """Megabytes of memory that a program has for itself."""
    try:
        rollup = Path(f"/proc/{pid}/smaps_rollup").read_text()
    except (FileNotFoundError, ProcessLookupError):
        return 0
    return sum(int(size) for size in re.findall(r"Private_\w+: +(\d+)", rollup)) / 1000


def hold(program, meeting, folder, is_talking):
    """Lets everybody meet. Returns what they wrote down, which share of a processor core each of them
    needed, how many megabits per second they have sent, and how much memory they had."""
    begin = time.time() + PREPARE + meeting.late + meeting.calm
    shows = ",".join(map(str, meeting.shows))
    files = ",".join(f"{number}:{size}" for number, size in meeting.files.items())
    people = []
    for number in range(len(meeting.homes)):
        if meeting.late and number == len(meeting.homes) // 2:
            time.sleep(meeting.late)
        own = folder / str(number)
        own.mkdir()
        command = [*f"ip netns exec {BRIDGE}{number}".split(), program, own, number,
                   len(meeting.homes), shows or "-", files or "-", f"{begin:.3f}", MEASURE]
        surroundings = {**os.environ, **({"LANLAH_ALONE": "1"} if meeting.alone else {}),
                        **({"LANLAH_HUM": "1"} if is_talking else {}),
                        **({"LANLAH_CLASS": str(meeting.word)} if meeting.school else {})}
        with open(own / "notes", "w") as notes, open(own / "trouble", "w") as trouble:
            people.append(subprocess.Popen(list(map(str, command)), cwd=own, stdout=notes,
                                           stderr=trouble, env=surroundings))
        if number in meeting.slow:
            slow_down(people[-1].pid, meeting.slow[number])
    spent, sent = [], []
    for moment in (begin, begin + MEASURE):
        if spent and meeting.gone is not None:
            time.sleep(MEASURE / 2)
            # Nobody has time to say goodbye.
            people[meeting.gone].kill()
        time.sleep(max(moment - time.time(), 0))
        spent.append([work(person.pid) for person in people])
        sent.append([traffic(number) for number in range(len(people))])
    memory = [room(person.pid) for person in people]
    efforts = [(after - before) / MEASURE for before, after in zip(*spent)]
    lines_up = [(after - before) * 8e-6 / MEASURE for before, after in zip(*sent)]
    problems, lines = [], []
    for number, person in enumerate(people):
        try:
            person.wait(PATIENCE)
        except subprocess.TimeoutExpired:
            person.kill()
            person.wait()
        own = folder / str(number)
        lines += [(number, line) for line in (own / "notes").read_text().splitlines()
                  if not line.startswith(f"voice {meeting.gone} ")]
        if person.returncode != 0 and number != meeting.gone:
            trouble = (own / "trouble").read_text().strip()
            problems.append(f"{number} ended with {person.returncode}: {trouble}")
    return lines, (efforts, lines_up, memory), problems


def numbers(line, *names):
    """The number after each of the names in a line."""
    return [float(re.search(rf"\b{name} (-?[\d.]+|nan)", line, re.IGNORECASE)[1])
            for name in names]


def judge(meeting, lines, problems):
    """Prints how it went, and says what somebody would complain about."""
    voices, presenters, shows, files = [], [], [], []
    for _, line in lines:
        if line == "file over":
            problems.append("a file was too small for the whole meeting")
        elif line.startswith("file"):
            files += numbers(line, "megabits")
        ages = re.search(r"ms (\S+) (\S+) (\S+)", line)
        if not ages:
            continue
        middle, late, last = (float(age) for age in ages.groups())
        if line.startswith("voice"):
            heard, of, buffer, invented = numbers(line, "heard", "of", "buffer", "invented")
            shown = int(line.split()[1]) in meeting.shows
            (presenters if shown else voices).append(
                (middle, late, last, heard / of, buffer, invented))
        else:
            rate, gap, megabits, handed = numbers(line, "rate", "gap", "megabits", "handed")
            shows.append((middle, late, last, rate, gap, megabits, handed))
    # Whoever shows something is heard together with their pictures, which wait for up to 150 ms
    # while people talk.
    for some, name, wait in [(voices, "voices: ", 0), (presenters, "with a show:", 150)]:
        if not some:
            continue
        middle, late, last, heard, buffer, invented = zip(*some)
        print(f"  {len(some):2} {name} {max(middle):4.0f} {max(late):4.0f} {max(last):4.0f} ms "
              f"late, {max(buffer):3.0f} ms held back, {max(invented):4.1f} % made up, "
              f"{min(heard) * 100:3.0f} % heard")
        if max(late) > meeting.voice + wait:
            problems.append(f"voices are up to {max(late):.0f} ms late")
        if max(invented) > meeting.invented:
            problems.append(f"up to {max(invented):.1f} % of a voice is made up")
        if min(heard) < 0.95:
            problems.append(f"only {min(heard) * 100:.0f} % of a voice is heard")
    if shows:
        middle, late, last, rate, gap, megabits, handed = zip(*shows)
        print(f"  {len(shows):2} shows:  {max(middle):4.0f} {max(late):4.0f} {max(last):4.0f} ms "
              f"old, {max(gap):4.0f} ms without a new picture, {min(rate):4.1f} to "
              f"{max(rate):4.1f} per second, {min(megabits):4.1f} to {max(megabits):4.1f} Mbit/s")
        if max(handed) > 0:
            print(f"             they hand on {min(handed):4.1f} to {max(handed):4.1f} Mbit/s")
        if max(late) > meeting.age:
            problems.append(f"pictures are up to {max(late):.0f} ms old")
        if max(gap) > meeting.gap:
            problems.append(f"a show stood still for {max(gap):.0f} ms")
        if min(rate) < meeting.rate:
            problems.append(f"a show has only {min(rate):.1f} pictures per second")
        if min(megabits) < meeting.show:
            problems.append(f"a show has only {min(megabits):.1f} Mbit/s")
    if files:
        print(f"  {len(files):2} files:  {min(files):4.1f} to {max(files):4.1f} Mbit/s")
        if min(files) < meeting.file:
            problems.append(f"a file has only {min(files):.1f} Mbit/s")
    if len(files) < len(meeting.files) * (len(meeting.homes) - 1):
        problems.append("not everybody gets every file")
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("program", type=Path)
    parser.add_argument("only", nargs="*", help="parts of the titles of some meetings")
    parser.add_argument("--details", action="store_true", help="print what everybody wrote down")
    parser.add_argument("--talking", action="store_true",
                        help="let everybody talk all the time. Without that, shows take their time")
    options = parser.parse_args()
    if os.geteuid() != 0:
        sys.exit("only root can make networks")
    program = options.program.resolve(strict=True)
    everything = []
    print("In milliseconds: usually, for all but 5 %, and for all but 1 %.")
    for meeting in MEETINGS:
        is_wanted = any(part in meeting.title for part in options.only)
        if not is_wanted and (options.only or len(meeting.homes) > 20):
            continue
        tidy_up()
        folder = Path(tempfile.mkdtemp(prefix="lanlah-meeting-",
                                       dir=MEMORY if MEMORY.is_dir() else None))
        try:
            build(meeting)
            lines, used, problems = hold(program, meeting, folder, options.talking)
        finally:
            tidy_up()
            shutil.rmtree(folder, ignore_errors=True)
        print(f"\n{meeting.title}")
        leads = meeting.shows or [0] * meeting.school
        for who, is_meant in (("who shows", True), ("who watches", False)):
            some = [each for number, each in enumerate(zip(*used)) if (number in leads) == is_meant]
            if some:
                effort, up, memory = zip(*some)
                print(f"  {max(effort) * 100:.0f} % of a processor core for {who}, "
                      f"{max(up):.1f} Mbit/s sent, {max(memory):.0f} MB")
        found = [float(line.split()[-1]) for _, line in lines if line.startswith("everybody")]
        if found:
            print(f"  everybody has found everybody after {max(found):.1f} s at the latest")
        if options.details:
            for number, line in lines:
                print(f"    {number}: {line}")
        problems = judge(meeting, lines, problems)
        # Many of them can have the same trouble.
        same = Counter(re.sub(r"^\d+ ended", "somebody ended", problem) for problem in problems)
        for problem, count in same.items():
            print(f"  ! {count} times: {problem}" if count > 1 else f"  ! {problem}")
        everything += problems
        sys.stdout.flush()
    sys.exit(1 if everything else 0)


if __name__ == "__main__":
    main()
