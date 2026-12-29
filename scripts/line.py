"""Measures what the line between two computers can carry, without LANlah.

    python3 scripts/line.py serve            # on one computer
    python3 scripts/line.py 100.66.217.52    # on the other one, with the address of the first

First one large stream runs in each direction, like a download. Then small packets are sent in each
direction, more and more of them, like LANlah does it: how many arrive, and how much later than
usual. What is sent is random, and nothing else is read or kept.

If LANlah uses much less than this, LANlah is to blame. If it is about the same, the line is.
"""

import argparse
import json
import os
import socket
import struct
import sys
import threading
import time

PORT = 47150
SECONDS = 6
# Megabits per second.
STEPS = [0.5, 1, 2, 4, 8, 16, 32]
SIZE = 1150
HEAD = struct.Struct("!Id")


def stream_out(connection, seconds):
    block = os.urandom(1 << 16)
    end = time.monotonic() + seconds
    try:
        while time.monotonic() < end:
            connection.sendall(block)
        connection.shutdown(socket.SHUT_WR)
    except OSError:
        pass


def stream_in(connection):
    """Megabits per second, without the first second, in which every stream still gets faster."""
    amount, start, first = 0, time.monotonic(), None
    while block := connection.recv(1 << 16):
        now = time.monotonic()
        if now - start > 1:
            first = first or now
            amount += len(block)
    took = time.monotonic() - (first or start)
    return amount * 8e-6 / max(took, 0.1)


def packets_out(line, to, megabits, seconds):
    """Sends evenly, a few packets every five milliseconds."""
    filling = os.urandom(SIZE - HEAD.size)
    number, start = 0, time.monotonic()
    while (passed := time.monotonic() - start) < seconds:
        while number * SIZE * 8e-6 < megabits * passed:
            line.sendto(HEAD.pack(number, time.time()) + filling, to)
            number += 1
        time.sleep(0.005)
    return number


def packets_in(line, seconds, sent=None):
    """How many packets arrive, and how late they are compared with the quickest one."""
    line.settimeout(0.2)
    late, end = [], time.monotonic() + seconds + 1.5
    while time.monotonic() < end:
        try:
            packet = line.recv(2048)
        except (TimeoutError, ConnectionResetError):
            continue
        _, then = HEAD.unpack_from(packet)
        late.append(time.time() - then)
    if not late:
        return {"arrived": 0, "usual": None, "late": None}
    late.sort()
    quickest = late[0]
    share = lambda part: round((late[int(len(late) * part)] - quickest) * 1000)
    return {"arrived": len(late), "usual": share(0.5), "late": share(0.95)}


def say(connection, what):
    connection.sendall(json.dumps(what).encode() + b"\n")


def hear(file):
    line = file.readline()
    if not line:
        raise ConnectionError("the other computer has left")
    return json.loads(line)


def serve(options):
    door = socket.create_server(("0.0.0.0", options.port))
    print(f"Waiting on port {options.port}. Stop with Ctrl+C.", flush=True)
    while True:
        control, (host, _) = door.accept()
        print("Someone is here.", flush=True)
        try:
            attend(door, control, host, options.port)
            print("Done. Waiting for the next one.", flush=True)
        except (OSError, ValueError) as error:
            print(f"It ended early: {error}", flush=True)
        control.close()


def attend(door, control, host, port):
    orders = control.makefile("r", encoding="utf-8")
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as line:
        line.bind(("0.0.0.0", port))
        while True:
            order = hear(orders)
            if order["do"] == "end":
                return
            if order["do"] == "stream":
                data, _ = door.accept()
                with data:
                    if order["way"] == "down":
                        stream_out(data, SECONDS)
                        data.recv(1)
                    else:
                        say(control, stream_in(data))
            elif order["way"] == "up":
                say(control, "ready")
                say(control, packets_in(line, SECONDS / 2))
            else:
                # The other one has knocked, so the way back through its firewall is open.
                line.settimeout(5)
                _, there = line.recvfrom(2048)
                if there[0] != host:
                    raise ValueError("a packet came from somewhere else")
                say(control, packets_out(line, there, order["megabits"], SECONDS / 2))


def ask(options):
    to = (options.where, options.port)
    control = socket.create_connection(to, timeout=10)
    control.settimeout(60)
    answers = control.makefile("r", encoding="utf-8")
    result = {"streams": {}, "packets": []}
    for way in "down", "up":
        say(control, {"do": "stream", "way": way})
        with socket.create_connection(to, timeout=10) as data:
            data.settimeout(30)
            if way == "down":
                speed = stream_in(data)
            else:
                stream_out(data, SECONDS)
                speed = hear(answers)
        result["streams"][way] = round(speed, 2)
        print(f"one stream, {way:4}: {speed:6.1f} Mbit/s", flush=True)
    print("\npackets        sent   arrived   usually later   95 % within")
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as line:
        line.bind(("0.0.0.0", 0))
        for way in "down", "up":
            for megabits in STEPS:
                say(control, {"do": "packets", "way": way, "megabits": megabits})
                if way == "up":
                    hear(answers)
                    sent = packets_out(line, to, megabits, SECONDS / 2)
                    got = hear(answers)
                else:
                    line.sendto(b"knock", to)
                    # Both ends count at the same time.
                    box = {}
                    listener = threading.Thread(
                        target=lambda: box.update(packets_in(line, SECONDS / 2)))
                    listener.start()
                    sent = hear(answers)
                    listener.join()
                    got = box
                share = got["arrived"] / max(sent, 1)
                result["packets"].append({"way": way, "megabits": megabits, "sent": sent, **got})
                late = [f"{got[name]} ms" if got[name] is not None else "-" for name in
                        ("usual", "late")]
                print(f"{way:4} {megabits:5} Mbit/s {sent:6} {share:8.1%} {late[0]:>14} "
                      f"{late[1]:>13}", flush=True)
                if share < 0.7:
                    break
                time.sleep(0.5)
    say(control, {"do": "end"})
    if options.out:
        with open(options.out, "w", encoding="utf-8") as file:
            json.dump(result, file, indent=1)


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("where", help="the address of the other computer, or `serve`")
    parser.add_argument("--port", type=int, default=PORT)
    parser.add_argument("--out", help="also write the result into this file")
    options = parser.parse_args()
    try:
        serve(options) if options.where == "serve" else ask(options)
    except KeyboardInterrupt:
        sys.exit("\nStopped.")


if __name__ == "__main__":
    main()
