"""Paints the film that the company sends: harbour.py FFMPEG harbour.mp4

A harbour from dawn to night, with a boat on its way. Nobody has filmed it, so nobody has to be
asked. This needs NumPy.
"""
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

WIDTH, HEIGHT, RATE, SECONDS = 640, 360, 30, 24
# When it is which time of the day: the sky above and at the horizon, the water, and how high the
# sun is.
HOURS = [
    (0.00, (38, 44, 78), (214, 132, 110), (46, 60, 84), -0.02),
    (0.20, (78, 124, 176), (240, 206, 160), (70, 116, 140), 0.16),
    (0.45, (92, 158, 208), (196, 222, 230), (62, 132, 158), 0.40),
    (0.68, (88, 74, 120), (240, 148, 84), (80, 84, 110), 0.10),
    (0.84, (26, 28, 58), (98, 70, 104), (26, 34, 60), -0.10),
    (1.00, (10, 14, 34), (30, 38, 66), (10, 18, 38), -0.25),
]


def between(share):
    for (at, *one), (end, *other) in zip(HOURS, HOURS[1:]):
        if share <= end:
            part = (share - at) / (end - at)
            part = part * part * (3 - 2 * part)
            return [np.add(np.multiply(a, 1 - part), np.multiply(b, part)) for a, b in zip(one, other)]
    return HOURS[-1][1:]


def paint(number, stars):
    seconds = number / RATE
    share = seconds / SECONDS
    high, low, sea, sun = between(share)
    horizon = 0.58 + 0.006 * np.sin(seconds * 0.7)
    y, x = np.mgrid[0:HEIGHT, 0:WIDTH]
    y, x = y / HEIGHT, x / HEIGHT
    sky = np.clip(y / horizon, 0, 1)[..., None] ** 1.6
    picture = high * (1 - sky) + low * sky
    # The sun, or the moon at night.
    place = (1.28 - 0.35 * share, horizon - sun) if sun > -0.09 else (0.42, 0.2)
    far = np.hypot(x - place[0], y - place[1])
    radius, light = (0.05, (255, 226, 170)) if sun > -0.09 else (0.032, (232, 236, 240))
    glow = np.exp(-(far / 0.24) ** 2)[..., None] * (0.5 if sun > -0.09 else 0.16)
    disc = np.clip((radius - far) * HEIGHT + 0.5, 0, 1)[..., None]
    picture = picture * (1 - glow) + np.array(light) * glow
    picture = picture * (1 - disc) + np.array(light) * disc
    dark = np.clip((-sun - 0.03) / 0.2, 0, 1)
    for left, top, strength in stars:
        flicker = 0.6 + 0.4 * np.sin(seconds * 3 + left)
        picture[int(top), int(left)] += 200 * dark * strength * flicker
    # Hills behind the harbour, the far ones paler.
    for depth, (size, shift, speed) in enumerate([(0.07, 0.0, 0.004), (0.05, 2.0, 0.010)]):
        ridge = horizon - size * (0.55 + 0.45 * np.sin(x[0] * 3.1 + shift + seconds * speed * 6)
                                  * np.cos(x[0] * 1.3 + shift)) - 0.01
        mask = np.clip((y - ridge[None]) * HEIGHT + 0.5, 0, 1)[..., None]
        colour = np.array(low) * (0.55 - 0.2 * depth) + np.array(high) * 0.25
        picture = picture * (1 - mask) + colour * mask
    # Houses with lights at the far shore.
    for house in range(26):
        left = 0.08 + house * 0.064 + 0.02 * np.sin(house * 7)
        tall = 0.022 + 0.02 * abs(np.sin(house * 3.7))
        area = (x > left) & (x < left + 0.038) & (y > horizon - tall) & (y < horizon)
        picture[area] = np.array(low) * 0.34 + np.array(high) * 0.2
        if dark > 0.15:
            lamp = (abs(x - left - 0.019) < 0.004) & (abs(y - horizon + tall * 0.5) < 0.004)
            picture[lamp] = np.array((255, 206, 120)) * min(1, dark * 1.6)
    # The water, and the way of light on it.
    water = y > horizon
    depth = (y - horizon) / (1 - horizon)
    waves = np.sin(x * 46 / (0.25 + depth) + seconds * 2.2 + np.sin(y * 210 - seconds * 3) * 1.4)
    shade = np.array(sea)[None, None] * (0.78 + 0.1 * waves[..., None]) + np.array(low) * 0.16
    path = np.exp(-((x - place[0]) / (0.05 + 0.22 * np.clip(depth, 0, 1))) ** 2)
    shade = shade + np.array(light) * (path * np.clip(waves - 0.35, 0, 1) * 0.55)[..., None]
    picture = np.where(water[..., None], shade, picture)
    # A boat crosses the harbour.
    left, base = -0.1 + 2.0 * share, horizon + 0.11 + 0.006 * np.sin(seconds * 1.6)
    lean = 0.03 * np.sin(seconds * 1.1)
    across = x - left - (base - y) * lean
    hull = (y > base - 0.022) & (y < base + 0.012) & (abs(across) < 0.085 - (y - base + 0.022) * 0.9)
    big = (y < base - 0.03) & (y > base - 0.26) & (across > 0.004) & (across < (y - base + 0.26) * 0.36)
    small = (y < base - 0.03) & (y > base - 0.21) & (across < -0.004) & (across > -(y - base + 0.21) * 0.27)
    picture[hull] = np.array((54, 38, 34)) * (1 - 0.5 * dark)
    cloth = np.array((216, 140, 98)) * (1 - 0.62 * dark)
    picture[big], picture[small] = cloth, cloth * 0.86
    return np.clip(picture, 0, 255).astype(np.uint8)


def sound():
    rate, chance = 48_000, np.random.default_rng(7)
    time = np.arange(rate * SECONDS) / rate
    noise = np.cumsum(chance.normal(0, 1, (time.size, 2)), axis=0)
    # Only what is louder than a slow drift, and quieter than a hiss.
    slow = np.stack([np.convolve(noise[:, ear], np.ones(900) / 900, "same") for ear in (0, 1)], 1)
    waves = (noise - slow) * (0.5 + 0.5 * np.sin(time * 0.9))[:, None] ** 2 / 160
    chord = sum(np.sin(2 * np.pi * tone * time + tone) for tone in (110, 164.8, 220, 277.2)) * 0.02
    swell = np.clip(np.minimum(time, SECONDS - time) / 2, 0, 1)
    return np.clip((waves * 0.3 + chord[:, None]) * swell[:, None], -0.7, 0.7)


def main():
    ffmpeg, target = sys.argv[1:3]
    chance = np.random.default_rng(3)
    stars = [(chance.uniform(0, WIDTH), chance.uniform(0, HEIGHT * 0.45), chance.uniform(0.3, 1))
             for _ in range(160)]
    with tempfile.TemporaryDirectory() as folder:
        samples = Path(folder, "samples")
        samples.write_bytes((sound() * 32767).astype("<i2").tobytes())
        encode = subprocess.Popen(
            [ffmpeg, "-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24",
             "-s", f"{WIDTH}x{HEIGHT}", "-r", str(RATE), "-i", "-", "-f", "s16le", "-ar", "48000",
             "-ac", "2", "-i", samples, "-vf", "scale=out_color_matrix=bt709,format=yuv420p",
             "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
             "-c:v", "libx264", "-preset", "veryslow", "-crf", "31", "-g", "90", "-c:a", "aac",
             "-b:a", "40k", "-movflags", "+faststart", "-map_metadata", "-1", "-fflags", "+bitexact",
             target], stdin=subprocess.PIPE)
        for number in range(RATE * SECONDS):
            encode.stdin.write(paint(number, stars).tobytes())
        encode.stdin.close()
        sys.exit(encode.wait())


main()
