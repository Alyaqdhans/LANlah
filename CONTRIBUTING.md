# Contributing

Thank you for wanting to help. Bug reports, ideas, translations and code are all welcome, in English or Arabic.

## Before you start

- **Something is broken or missing:** [open an issue](https://github.com/Alyaqdhans/LANlah/issues/new/choose). Look through the existing ones first.
- **You want to build something larger:** say so in an issue before you begin. The [roadmap](https://github.com/Alyaqdhans/LANlah/issues/33) shows what is planned, and `good first issue` marks what is easy to begin with.
- **You found a security problem:** please do not open an issue, see [SECURITY.md](SECURITY.md).

## Setting up

You need [Rust](https://rustup.rs), which picks the right version by itself, [CMake](https://cmake.org), [NASM](https://nasm.us), Perl, and a C compiler:

- **Windows:** the Visual Studio Build Tools. Perl comes with Git; `C:\Program Files\Git\usr\bin` has to be in the `PATH`
- **macOS:** the Command Line Tools, and `brew install cmake nasm`
- **Debian and Ubuntu:** `sudo apt install build-essential cmake nasm libasound2-dev`

The first build takes a few minutes, because it builds the video encoder as well.

```sh
cargo run                                                    # start LANlah
cargo run --package lanlah-engine --example company friends  # four simulated people to talk to
cargo run -- --data second                                   # another client next to the first one
```

[How LANlah works inside](docs/architecture.md) explains where things are.

## Before you send a pull request

```sh
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

If you changed something on screen, look at it in English and Arabic, light and dark, and in a small window. [`scripts/tour.py`](scripts/tour.py) walks through all screens and takes pictures. [The design](docs/design.md) explains the rules everything on screen follows.

If you changed something about the network, voices or shows, [`scripts/meeting.py`](scripts/meeting.py) holds meetings of real clients in slow networks and says who would complain. It needs Linux and the rights of an administrator, so a virtual machine is a good place for it.

The [website](website) takes the documentation from [`docs`](docs) and the readme, so nothing has to be written twice. [Its own readme](website/README.md) says how to look at it before it is published.

GitHub runs everything except for the meetings again on Windows, macOS and Linux. You can also use its machines for anything else you want to know about a system you do not have: [Trying things on GitHub's machines](docs/testing-on-github.md) shows how.

## Conventions

- One pull request does one thing. Its title is a plain sentence that says what changes for whoever uses or reads the code, for example "Keep the place in a conversation while older messages load".
- Comments explain why, not what. Names and comments are in English.
- Every phrase on screen exists in English and Arabic. If you do not speak one of them, say so and somebody will help. The guide and the readme exist in both languages as well, with the same parts in the same order.
- New dependencies need a reason and a license that [`deny.toml`](deny.toml) allows.
- Errors in libraries have types, and nothing outside of tests calls `unwrap`.

## Releases

Work on a version happens on its branch, `release/0.2.0` for example. When its milestone is complete, the branch is merged into `main` and tagged `v0.2.0`. The tag builds all packages and publishes them. The branch stays.

By contributing you agree that your work is published under the [GNU General Public License](LICENSE), version 3 or any later version, and to treat others as described in the [code of conduct](CODE_OF_CONDUCT.md).
