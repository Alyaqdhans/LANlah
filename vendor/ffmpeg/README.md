# FFmpeg, as far as LANlah needs it

LANlah plays films with [FFmpeg](https://ffmpeg.org). It's part of LANlah instead of a program that you'd have to install, and only the parts for common films are in here. It runs in a process of its own, and nobody else talks to it than [`lanlah-films`](../../crates/lanlah-films).

| Folder | What's in it |
|---|---|
| `src` | The files of FFmpeg that any system needs, exactly as they were published |
| `vulkan` | The headers of Vulkan, for decoding with the graphics card on Linux, also unchanged |
| `config` | For each system: what FFmpeg found out about it, and the list of files to compile |

`sources.toml` says where `src` and `vulkan` come from. `python scripts/vendor.py check` compares them with that, and GitHub does so on every change.

FFmpeg is licensed under the GNU Lesser General Public License, version 2.1 or later. The parts that need another licence are left out.

## Why it's built like this

FFmpeg is normally built by its own `configure` and `make`, which need a Unix shell. That would make LANlah hard to build on Windows, so `configure` has already run for every system that LANlah supports. `build.rs` in `lanlah-films` only compiles the listed files. Besides the C compiler, that needs [NASM](https://nasm.us), which LANlah needs anyway.

It takes one to two minutes, and only happens again when something in here changes.

## Taking a newer version, or other formats

1. Change the lists at the top of `configure.sh` if you want other formats.
2. Run `configure.sh SOURCE TARGET` once on each system, where `SOURCE` is the source of FFmpeg and `TARGET` is what Rust calls the system. On Windows, that needs the environment of Visual Studio and Git Bash.
3. Collect the five folders on one computer and run `python take.py SOURCE VULKAN FOLDER…`.
4. Change `sources.toml`, and run `cargo test -p lanlah-films`.
