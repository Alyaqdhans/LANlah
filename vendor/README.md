# Copies of other people's code

LANlah needs a small change in three crates, and none of them has an option for it. `Cargo.toml` replaces them with the copies in this folder. Everything else comes from crates.io as usual.

Each copy is exactly what was published, plus the changes in the patch next to it. GitHub compares them on every change, so you only have to read the patches.

| Crate | Patch | What it changes | Why |
|---|---|---|---|
| [cosmic-text](https://github.com/pop-os/cosmic-text) | [cosmic-text.patch](cosmic-text.patch) | A line ends before the first word of a span that doesn't fit into it anymore | A new span begins wherever the direction of the text changes. Without the change, an English word at the end of a line in an Arabic text is put there even if there's no room for it, and gets cut off |
| [fontdb](https://github.com/RazrFalcon/fontdb) | [fontdb.patch](fontdb.patch) | `load_system_fonts` does nothing, `load_system_fonts_now` does what it did | iced loads the system's fonts before it shows the first letter. Reading hundreds of files takes a second or more on a computer that has just started, and LANlah only needs them for scripts that its own fonts don't have |
| [wgpu-hal](https://github.com/gfx-rs/wgpu/tree/trunk/wgpu-hal) | [wgpu-hal.patch](wgpu-hal.patch) | `dx12::hints` asks whether an adapter should be opened, and whether a shader was compiled before | With Direct3D, wgpu opens every graphics card to choose one. In a laptop, that wakes the card that isn't going to be used. And the shader compiler that comes with Windows needs a fifth of a second at every start |

[FFmpeg](ffmpeg/README.md) and the interfaces of the encoders of [NVIDIA](nvenc/README.md) and [AMD](amf/README.md) are in here as well, without any change, because they aren't crates.

The crates have `+lanlah` after their version, so that nobody mistakes them for the original. [The architecture](../docs/architecture.md#startup) explains what LANlah does with the last two.

## Working with them

```sh
python scripts/vendor.py check                  # is every copy what was published, plus the patch?
python scripts/vendor.py patch                  # after changing a copy: write the patch
python scripts/vendor.py renew fontdb 0.23.1    # take a newer version and apply the patch to it
```

`crates.toml` lists which version was copied, the checksum of its archive on crates.io, and which of its files are needed.

After an update of `wgpu-hal`, the shaders have to be compiled again on Windows, because their source may have changed:

```sh
LANLAH_SHADERS=1 cargo test -p lanlah-app every_shader
```

The licences of all crates are in their folders. The changes are available under the same licences.
