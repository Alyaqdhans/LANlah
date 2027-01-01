"""Makes the films that the tests watch: make.py FFMPEG

All of them show the same four seconds, 25 pictures in each. On top, eight fields say as a number in
black and white which picture it is. Below are a red, a green, a blue and a grey field. At the
beginning of the second, third and fourth second, something beeps: left, right, and then on both
sides. So whoever watches can tell exactly what should be there at any time.

FFMPEG needs more than LANlah has: it encodes. The films are as small as possible, and there is one
for everything that is different in a file, a picture or a sound.
"""
import math
import os
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).parent
WIDTH, HEIGHT, RATE, COUNT, TOP = 128, 96, 25, 100, 32
FIELDS = [(200, 40, 40), (40, 160, 60), (50, 60, 200), (128, 128, 128)]
SAMPLES = 48_000


def picture(number, width=WIDTH, height=HEIGHT):
    bits = [(number >> (7 - place)) & 1 for place in range(8)]
    top = b"".join(bytes([235 if bit else 16] * 3) * (width // 8) for bit in bits)
    below = b"".join(bytes(field) * (width // 4) for field in FIELDS)
    return top * TOP + below * (height - TOP)


def sound():
    samples = bytearray()
    for place in range(SAMPLES * COUNT // RATE):
        second, rest = divmod(place, SAMPLES)
        value = 0
        if second and rest < SAMPLES * 8 // 100:
            value = int(16_000 * math.sin(2 * math.pi * 1000 * rest / SAMPLES))
        samples += struct.pack("<hh", value if second != 2 else 0, value if second != 1 else 0)
    return bytes(samples)


BT709 = ["-vf", "scale=out_color_matrix=bt709:out_range=tv,format={0}", "-colorspace", "bt709",
         "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]


def modern(format="yuv420p"):
    return [word.format(format) for word in BT709]


X264 = ["-c:v", "libx264", "-preset", "veryslow", "-crf", "30", "-g", "25", "-bf", "2"]
X265 = ["-c:v", "libx265", "-preset", "slow", "-crf", "32", "-x265-params",
        "keyint=25:min-keyint=25:bframes=3:open-gop=1:log-level=none:info=0"]
VPX = ["-g", "25", "-crf", "40", "-b:v", "60k", "-deadline", "good", "-cpu-used", "2",
       "-auto-alt-ref", "1", "-lag-in-frames", "16"]
OLD = ["-g", "25", "-q:v", "6"]
QUIET = {"aac": "32k", "libopus": "24k", "libmp3lame": "32k", "ac3": "64k", "mp2": "48k",
         "libvorbis": "48k", "wmav2": "48k"}


def heard(codec, rate=SAMPLES):
    words = ["-c:a", codec, "-ar", str(rate)]
    return words + (["-b:a", QUIET[codec]] if codec in QUIET else [])


QUIETLY = {**os.environ, "SVT_LOG": "1"}

# What everybody has: telephones, screens that were recorded, films from the internet, and whatever
# still lies around from old cameras and programs.
FILMS = {
    "h264-aac.mp4": X264 + modern() + heard("aac"),
    "h264-opus-fragments.mp4": X264 + modern() + heard("libopus")
        + ["-movflags", "frag_keyframe+empty_moov+default_base_moof"],
    "h264-aac-late.ts": X264 + modern() + heard("aac", 44_100) + ["-output_ts_offset", "36000"],
    "h264-wide-pixels.mkv": X264 + modern() + ["-aspect", "16:9"] + heard("libvorbis"),
    "h264-two-languages.mkv": X264 + modern() + heard("aac") + ["-map", "1:a",
        "-metadata:s:a:0", "language=eng", "-metadata:s:a:1", "language=ara"],
    "h264-full-range.mov": X264 + ["-vf", "scale=out_range=pc,format=yuvj420p"]
        + ["-c:a", "pcm_mulaw", "-ar", "8000", "-ac", "1"],
    "h264-all-colours-mute.mkv": X264 + modern("yuv444p") + ["-an"],
    "hevc-aac-turned.mov": X265 + ["-tag:v", "hvc1"] + modern() + heard("aac"),
    "hevc-bright-flac.mkv": X265 + ["-vf", "format=yuv420p10le", "-colorspace", "bt2020nc",
        "-color_primaries", "bt2020", "-color_trc", "smpte2084", "-color_range", "tv"]
        + heard("flac", 16_000),
    "vp9-opus.webm": ["-c:v", "libvpx-vp9"] + VPX + modern() + heard("libopus"),
    "vp8-vorbis.webm": ["-c:v", "libvpx"] + VPX + heard("libvorbis"),
    "av1-opus.mp4": ["-c:v", "libsvtav1", "-preset", "4", "-crf", "45", "-g", "25",
        "-svtav1-params", "enable-stat-report=0"]
        + modern() + heard("libopus"),
    "av1-ten-bits-opus.webm": ["-c:v", "libaom-av1", "-cpu-used", "4", "-crf", "45", "-g", "25"]
        + modern("yuv420p10le") + heard("libopus"),
    "mpeg4-mp3.avi": ["-c:v", "mpeg4", "-tag:v", "XVID", "-bf", "2"] + OLD + heard("libmp3lame"),
    "msmpeg4-mp3.avi": ["-c:v", "msmpeg4", "-tag:v", "DIV3"] + OLD + heard("libmp3lame", 22_050),
    "mpeg2-woven-ac3.ts": ["-c:v", "mpeg2video", "-bf", "2", "-flags", "+ildct+ilme",
        "-vf", "setfield=tff"] + OLD + heard("ac3"),
    "mpeg1-mp2.mpg": ["-c:v", "mpeg1video", "-bf", "2"] + OLD + heard("mp2", 44_100),
    "wmv2-wmav2.wmv": ["-c:v", "wmv2"] + OLD + heard("wmav2", 44_100),
    "flv1-mp3.flv": ["-c:v", "flv"] + OLD + heard("libmp3lame", 44_100),
    "h263-aac.3gp": ["-c:v", "h263"] + OLD + heard("aac", 16_000),
    "theora-vorbis.ogv": ["-c:v", "libtheora", "-g", "25", "-q:v", "4"] + heard("libvorbis"),
}


def main():
    ffmpeg = sys.argv[1]
    with tempfile.TemporaryDirectory() as folder:
        pictures, samples = Path(folder, "pictures"), Path(folder, "samples")
        pictures.write_bytes(b"".join(picture(number) for number in range(COUNT)))
        samples.write_bytes(sound())
        start = [ffmpeg, "-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt",
                 "rgb24", "-s", f"{WIDTH}x{HEIGHT}", "-r", str(RATE), "-i", pictures, "-f", "s16le",
                 "-ar", str(SAMPLES), "-ac", "2", "-i", samples, "-map", "0:v", "-map", "1:a"]
        end = ["-map_metadata", "-1", "-fflags", "+bitexact", "-flags:v", "+bitexact",
               "-flags:a", "+bitexact"]
        for name, words in FILMS.items():
            target = HERE / name
            subprocess.run(start + words + end + [target], check=True, env=QUIETLY)
            if "turned" in name:
                # Only the head says so, as with every telephone.
                flat = target.with_name("flat-" + name)
                target.replace(flat)
                subprocess.run([ffmpeg, "-hide_banner", "-loglevel", "error", "-y",
                                "-display_rotation", "-90", "-i", flat, "-c", "copy", "-tag:v",
                                "hvc1", "-fflags", "+bitexact", target], check=True)
                flat.unlink()
            print(f"{target.stat().st_size:8} {name}")


main()
