# The interface of AMD's encoder

LANlah encodes shared games with the chip on the graphics card. Windows can do that for every card, but it doesn't pass on all settings. On cards from AMD, LANlah talks to the driver directly, as it does [on those from NVIDIA](../nvenc/README.md).

`include` describes how that works. It only contains names, numbers and a few small functions, and it's part of AMD's [Advanced Media Framework](https://github.com/GPUOpen-LibrariesAndSDKs/AMF) under the MIT licence, which is at the top of every file. Only the files that encoding needs are here, and nothing in them was changed. `python scripts/vendor.py check` compares them with the original.

The driver itself comes with the card, and LANlah speaks the older one of both versions with it. Every card has to show once with a few pictures that everything works as it should. If anything looks wrong, LANlah encodes through Windows as before.

## Taking a newer version

Only take one if LANlah needs something in it. Change the version in `sources.toml`, replace the files, and run `cargo test -p lanlah-video` on a computer with a card from AMD.
