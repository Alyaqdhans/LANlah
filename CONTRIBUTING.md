# Contributing

Thanks for wanting to help! Bug reports, ideas, translations and code are all welcome, in English or Arabic.

## Before you start

- **Something is broken or missing?** [Open an issue](https://github.com/Alyaqdhans/LANlah/issues/new/choose), but check first whether there already is one.
- **You want to build something bigger?** Open an issue before you begin, so that nobody does the work twice. The [roadmap](https://github.com/Alyaqdhans/LANlah/issues/33) shows what's planned, and `good first issue` marks what's easy to start with.
- **You found a security problem?** Please don't open an issue. [SECURITY.md](SECURITY.md) explains how to report it.

## Setting up

You need [Rust](https://rustup.rs), which picks the right version by itself, [CMake](https://cmake.org), [NASM](https://nasm.us), Perl, and a C compiler:

- **Windows:** the Visual Studio Build Tools. Perl comes with Git, but `C:\Program Files\Git\usr\bin` has to be in your `PATH`.
- **macOS:** the Command Line Tools, and `brew install cmake nasm`.
- **Debian and Ubuntu:** `sudo apt install build-essential cmake nasm libasound2-dev`.

The first build takes a few minutes, because it also builds the video encoder.

```sh
cargo run                                                    # start LANlah
cargo run --package lanlah-engine --example company friends  # four simulated people to talk to
cargo run -- --data second                                   # a second copy next to the first one
```

To find your way around the code, read [how LANlah works inside](docs/architecture.md).

## Before you open a pull request

```sh
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

If you changed something on screen, look at it in English and Arabic, light and dark, and in a small window. [`scripts/tour.py`](scripts/tour.py) goes through every screen and takes pictures. [The design document](docs/design.md) has the rules for how things look.

If you changed something about the network, voice or screen sharing, [`scripts/meeting.py`](scripts/meeting.py) runs calls between real clients in slow networks, and tells you who would complain. It needs Linux and root, so a virtual machine is a good place for it.

The [website](website) is built from [`docs`](docs) and the README, so nothing has to be written twice. [Its own README](website/README.md) explains how to preview it.

GitHub runs all of this again on Windows, macOS and Linux, except for the calls. You can also use its machines to try something on a system you don't have: [Trying things on GitHub's machines](docs/testing-on-github.md) shows how.

## Conventions

- One pull request does one thing. Its title is a plain sentence that says what changes for users or developers, for example "Keep the place in a conversation while older messages load".
- Comments explain why, not what. Names and comments are in English.
- Every text on screen exists in English and Arabic. If you don't speak one of them, just say so and you'll get help. The guide and the README exist in both languages too, with the same sections in the same order.
- New dependencies need a good reason, and a licence that [`deny.toml`](deny.toml) allows.
- Errors in libraries have types, and nothing outside of tests calls `unwrap`.

## Releases

Every version is developed on its own branch, for example `release/0.2.0`. When its milestone is complete, the branch is merged into `main` and tagged `v0.2.0`. The tag builds all packages and publishes them. The branch stays.

By contributing, you agree that your work is published under the [GNU General Public License](LICENSE), version 3 or any later version, and that you follow the [code of conduct](CODE_OF_CONDUCT.md).
