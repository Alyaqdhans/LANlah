# Copies of other people's crates

LANlah needs a small change in two crates, and neither has a switch for it. `Cargo.toml` replaces them with the copies in this folder. Everything else comes from crates.io as usual.

Each copy is exactly what was published, plus the changes in the patch next to it. GitHub compares them on every change, so only the patches have to be read.

| Crate | Patch | What it changes | Why |
|---|---|---|---|
| [fontdb](https://github.com/RazrFalcon/fontdb) | [fontdb.patch](fontdb.patch) | `load_system_fonts` does nothing, `load_system_fonts_now` does what it did | iced asks for the fonts of the system before it shows the first letter. Reading hundreds of files takes a second or more when a computer was just started, and LANlah needs them only for scripts that its own fonts do not have |
| [wgpu-hal](https://github.com/gfx-rs/wgpu/tree/trunk/wgpu-hal) | [wgpu-hal.patch](wgpu-hal.patch) | `dx12::hints` asks whether an adapter should be opened, and whether a shader was compiled before | With Direct3D, wgpu opens every graphics adapter to choose one. In a laptop, that wakes the card that nobody wants to use. And the compiler for shaders that comes with Windows needs a fifth of a second at every start |

Both have `+lanlah` after their version, so that nobody mistakes them for the original. What LANlah does with the changes is in [the architecture](../docs/architecture.md#the-start).

## Working with them

```sh
python scripts/vendor.py check                  # is every copy what was published, plus the patch?
python scripts/vendor.py patch                  # after changing a copy: write the patch
python scripts/vendor.py renew fontdb 0.23.1    # take a newer version and apply the patch to it
```

`crates.toml` says which version was copied, with the checksum of the archive on crates.io, and which files of it are needed.

After a new version of `wgpu-hal`, the shaders have to be compiled once more on Windows, because the text they are made from may be another one:

```sh
LANLAH_SHADERS=1 cargo test -p lanlah-app every_shader
```

The licences of both crates are in their folders. The changes may be used under the same ones.
