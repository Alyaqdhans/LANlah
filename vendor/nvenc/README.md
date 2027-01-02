# The interface of NVIDIA's encoder

LANlah encodes shared games with the chip on the graphics card. Windows can do that for every card, but it doesn't pass on all settings. On cards from NVIDIA, LANlah talks to the driver directly, and a game then needs about a third fewer bits to look the same.

`include/nvEncodeAPI.h` describes how that works. It only contains names and numbers, no code, and it's part of NVIDIA's Video Codec SDK under the MIT licence, which is at its top. The copy comes from [nv-codec-headers](https://github.com/FFmpeg/nv-codec-headers), where FFmpeg keeps it, and nothing in it was changed. `python scripts/vendor.py check` compares it with the original.

The driver itself comes with the card. This version of the interface needs 531.61 or newer. With an older one, or if something looks wrong in a short test, LANlah encodes through Windows as before.

## Taking a newer version

A newer header needs a newer driver, so only take one if LANlah needs something in it. Change the version in `sources.toml`, replace the file, and run `cargo test -p lanlah-video` on a computer with a card from NVIDIA.
