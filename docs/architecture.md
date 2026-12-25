# How LANlah works inside

LANlah is one program without a server. This page explains how it is put together. [The protocol](protocol.md) describes what goes over the network, [the design](design.md) why the window looks the way it does.

## Crates

| Crate | What it does | Knows about |
|---|---|---|
| [`lanlah-wire`](../crates/lanlah-wire) | Identifiers, keys, signed operations, control messages. No input or output at all | nothing |
| [`lanlah-store`](../crates/lanlah-store) | History, contacts and search in SQLite | wire |
| [`lanlah-net`](../crates/lanlah-net) | Finding people and one encrypted connection to each of them | wire |
| [`lanlah-audio`](../crates/lanlah-audio) | Records, cleans, encodes, repairs and plays voices | nothing |
| [`lanlah-engine`](../crates/lanlah-engine) | Everything LANlah does, without a window | all of the above |
| [`lanlah-app`](../crates/lanlah-app) | The window | engine |

The arrows only point one way. The engine can run without a window, which is what the tests and the simulated people in [`company.rs`](../crates/lanlah-engine/examples/company.rs) do.

## Threads

```
 window                      engine                         network
┌──────────────┐  Command   ┌──────────────┐   messages   ┌──────────────┐
│ iced         │ ─────────► │ actor        │ ───────────► │ mesh         │──► others
│ main thread  │ ◄───────── │ one task     │ ◄─────────── │ tokio tasks  │◄──
└──────────────┘   Event    │ owns SQLite  │    events    └──────────────┘
                            └──────────────┘
```

The window sends commands and shows what the events say. Neither side ever waits for the other, so a slow network or a slow disk cannot make the window stutter.

All state of the engine belongs to a single actor that handles one thing after the other. There are no locks, and every change can be followed in one place: [`actor.rs`](../crates/lanlah-engine/src/actor.rs).

## History that can come from anybody

A conversation is not a list of messages but a log of operations: *posted*, *edited*, *reacted*, *member added*. Every author numbers and signs their own operations. That has three consequences:

- Two computers find out what the other one lacks by comparing the highest number per author.
- An operation can be fetched from any member, because its signature proves who wrote it. Someone who was away gets everything even if the author has left in the meantime.
- Applying the same operations in any order leads to the same result. [`apply.rs`](../crates/lanlah-store/src/apply.rs) holds the rules, and tests apply random logs in random order to make sure.

Times are hybrid logical clocks. They look like normal time but never run backwards in a conversation, so an answer always comes after what it answers, even if a computer's clock is wrong.

## Voices that arrive on time

A voice is worth nothing when it comes late, and it has to share the network with pictures and files. Ordinary congestion control sends more and more until a queue somewhere on the way overflows. By then, everything behind it waits for a quarter of a second or more. LANlah avoids the queue instead:

- [`steady.rs`](../crates/lanlah-net/src/flow/steady.rs) measures how long packets wait on the way and keeps that at a few milliseconds. It finds out by itself what a connection can carry, notices when that changes, and holds its ground next to somebody who fills the queue.
- [`meter.rs`](../crates/lanlah-net/src/flow/meter.rs) hands everything large to the connection no faster than that, pictures before files. What has to wait waits in the computer, where a voice can overtake it.
- Several connections over the same uplink see the same queue, so they share it without having to agree on anything.

That is proven in [a simulated network](../crates/lanlah-net/src/flow/sim.rs) in which the real QUIC code runs over lines with a rate, a buffer, delay, loss and pauses. A minute passes in a moment. `cargo test -p lanlah-net flow -- --show-output` prints how everything went.

The sound itself is the work of one thread, in blocks of ten milliseconds:

```
microphone ─► echo, noise ─► is that a voice? ─► Opus ─► everybody else
                 ▲ hears what is played
speakers ◄─ limiter ◄─ sum ◄─ jitter buffer per person ◄─ everybody else
```

The parts are the ones browsers use, translated to Rust: [Sonora](https://github.com/dignifiedquire/sonora) for echo, noise and level, [NetEq](https://github.com/security-union/videocall-rs) as the jitter buffer, and [RNNoise](https://github.com/jneem/nnnoiseless) to tell voices from everything else. Another thread opens and closes devices, so switching the headset interrupts nobody. The functions the operating system calls only copy samples.

The sounds of LANlah are computed, not recorded: a plucked string, tuned to the maqam Hijaz ([`sounds.rs`](../crates/lanlah-audio/src/sounds.rs)).

## The window

LANlah uses [iced](https://iced.rs), which redraws on the graphics adapter and only when something changes. What iced does not have is in [`ui`](../crates/lanlah-app/src/ui):

- text fields and selectable text in which Arabic and English can be mixed, with a caret that is where it should be ([`field.rs`](../crates/lanlah-app/src/ui/field.rs), [`shaped.rs`](../crates/lanlah-app/src/ui/shaped.rs))
- mirrored layouts ([`row.rs`](../crates/lanlah-app/src/ui/row.rs))
- a list that keeps its place while messages arrive above and below ([`list.rs`](../crates/lanlah-app/src/ui/list.rs))
- the line and everything that hangs on it ([`switchboard.rs`](../crates/lanlah-app/src/ui/switchboard.rs), [`wire.rs`](../crates/lanlah-app/src/ui/wire.rs))
- opening exactly the graphics adapter the user picked ([`render`](../crates/lanlah-app/src/render/mod.rs))
- drawing all icons and lines of a picture in one go instead of interrupting the graphics adapter for every layer, which takes up to a fifth less work ([`shapes.rs`](../crates/lanlah-app/src/render/shapes.rs))

How loud somebody is changes twenty times a second. That does not go through the application. The thread that receives it writes it down, and whatever swings with the voice reads it when the next picture is drawn ([`loudness.rs`](../crates/lanlah-app/src/ui/loudness.rs)).

[`app`](../crates/lanlah-app/src/app) holds the state and is the only place that changes it. [`view`](../crates/lanlah-app/src/view) turns it into widgets and changes nothing.

Every phrase is declared once with its English and Arabic text in [`i18n.rs`](../crates/lanlah-app/src/ui/i18n.rs), so a missing translation does not compile.

## Tests

- Unit tests next to the code, property tests for whatever must hold for any input.
- Complete clients that talk to each other over the loopback interface. Their microphones only exist in memory: everybody hums a tone of their own, and the test listens who is heard.
- A simulated network for everything about congestion.
- [`tour.py`](../scripts/tour.py) starts the real application together with four simulated people, walks through every screen and takes pictures. It runs on Windows, macOS and Linux for every change.
