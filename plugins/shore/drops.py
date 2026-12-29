"""Makes the sounds in sounds/drops. A drop is a tone that rises while it fades away, because the
bubble that sings under water gets smaller.

    python drops.py
"""

import math
import struct
import wave
from pathlib import Path

RATE = 24_000

# When a drop falls in seconds, how high it sounds, and how loud it is.
SOUNDS = {
    "join": ([(0.0, 620, 0.8), (0.11, 930, 1.0)], 0.42),
    "leave": ([(0.0, 930, 0.8), (0.12, 560, 1.0)], 0.45),
    "mute": ([(0.0, 300, 1.0)], 0.16),
    "unmute": ([(0.0, 640, 1.0)], 0.26),
    "deafen": ([(0.0, 330, 0.9), (0.09, 240, 1.0)], 0.28),
    "undeafen": ([(0.0, 480, 0.8), (0.09, 720, 1.0)], 0.34),
    "end": ([(0.0, 420, 0.9), (0.14, 260, 1.0)], 0.45),
    # These two start again when they are over.
    "wait": ([(0.0, 380, 0.7), (0.9, 430, 0.5)], 2.6),
    "ring": (
        [(0.0, 590, 0.9), (0.17, 740, 0.8), (0.34, 880, 1.0), (0.62, 740, 0.7),
         (0.79, 990, 1.0), (1.18, 590, 0.8), (1.35, 880, 0.9)],
        3.0,
    ),
}


def drop(time, height):
    """How far the water is from where it was, so long after a drop has fallen."""
    if time < 0 or time > 0.5:
        return 0.0
    fade = math.exp(-time / (0.055 + 18 / height))
    attack = min(time / 0.002, 1.0)
    # It rises by a third while it can be heard.
    turns = height * (time + 0.33 * (time + 0.09 * math.exp(-time / 0.09) - 0.09))
    ring = math.sin(math.tau * turns) + 0.18 * math.sin(math.tau * turns * 2.02)
    return attack * fade * ring


def main():
    folder = Path(__file__).parent / "sounds" / "drops"
    folder.mkdir(parents=True, exist_ok=True)
    for name, (drops, length) in SOUNDS.items():
        samples = [
            sum(loud * drop(n / RATE - start, height) for start, height, loud in drops)
            for n in range(int(length * RATE))
        ]
        peak = max(map(abs, samples))
        numbers = [round(sample / peak * 26_000) for sample in samples]
        with wave.open(str(folder / f"{name}.wav"), "wb") as file:
            file.setparams((1, 2, RATE, 0, "NONE", ""))
            file.writeframes(struct.pack(f"<{len(numbers)}h", *numbers))


main()
