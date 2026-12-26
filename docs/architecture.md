# How LANlah works inside

LANlah is one program without a server. This page explains how it is put together. [The protocol](protocol.md) describes what goes over the network, [the design](design.md) why the window looks the way it does.

## Crates

| Crate | What it does | Knows about |
|---|---|---|
| [`lanlah-wire`](../crates/lanlah-wire) | Identifiers, keys, signed operations, control messages. No input or output at all | nothing |
| [`lanlah-store`](../crates/lanlah-store) | History, contacts and search in SQLite | wire |
| [`lanlah-net`](../crates/lanlah-net) | Finding people and one encrypted connection to each of them | wire |
| [`lanlah-audio`](../crates/lanlah-audio) | Records, cleans, encodes, repairs and plays voices, and the sound of what people show | shield |
| [`lanlah-video`](../crates/lanlah-video) | Captures, encodes and decodes what people show | shield |
| [`lanlah-shield`](../crates/lanlah-shield) | Ends the program when something is wrong with it, except where a decoder stumbles over what somebody else has sent | nothing |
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

**A chain.** Every operation also names the one before it by the same author and the newest ones by others, and its author signs that as well ([`log.rs`](../crates/lanlah-store/src/log.rs)). That fixes the past: whoever changes something in it breaks every operation that came later, and others have signed those. It is a blockchain without blocks and without mining, because nobody has to agree on a single order. [The protocol](protocol.md#the-chain) has the details. [`audit.rs`](../crates/lanlah-store/src/audit.rs) goes through a whole conversation and checks all of it again.

**Catching up.** Whoever connects says what they hold, and whoever lacks something asks for it. [`backlog.rs`](../crates/lanlah-engine/src/backlog.rs) decides whom to ask for what: everybody who has it, one portion at a time. It knows how much is still to come, which is what the line in the window shows.

**Forgetting.** Old messages go in small portions while nothing else happens ([`keep.rs`](../crates/lanlah-store/src/keep.rs)). What is left has to stay provable, so a gap is always followed by an operation that names the last one of it. The newest operation of everybody is therefore never removed, only hidden. The index for searching and the file are tidied up in small portions as well, because doing that at once would keep everything else waiting for seconds. And since what is forgotten is lost, the clock of the computer has to be believable first.

**Votes** are operations like all others. [`votes.rs`](../crates/lanlah-store/src/votes.rs) counts them whenever somebody wants to know, and everybody who has the same operations comes to the same result.

Messages take little room: people and conversations are numbers in the database, the header of an operation is spread over columns, and the index for searching does not contain the text. A short message takes about 360 bytes with everything around it.

## Voices that arrive on time

A voice is worth nothing when it comes late, and it has to share the network with pictures and files. Ordinary congestion control sends more and more until a queue somewhere on the way overflows. By then, everything behind it waits for a quarter of a second or more. LANlah avoids the queue instead:

- [`steady.rs`](../crates/lanlah-net/src/flow/steady.rs) measures how long packets wait on the way and keeps that at a few milliseconds. It finds out by itself what a connection can carry, notices when that changes, and holds its ground next to somebody who fills the queue.
- [`meter.rs`](../crates/lanlah-net/src/flow/meter.rs) hands everything large to the connection no faster than that, pictures before files. What has to wait waits in the computer, where a voice can overtake it.
- Several connections over the same uplink, or through the air of the same wireless network, see the same queue, so they share it without having to agree on anything.

That is proven in [a simulated network](../crates/lanlah-net/src/flow/sim.rs) in which the real QUIC code runs over lines with a rate, a buffer, delay, loss and pauses. A minute passes in a moment. `cargo test -p lanlah-net flow -- --show-output` prints how everything went. Real clients prove it as well: [`meeting.py`](../scripts/meeting.py) gives each of them a network of its own that is as slow as that of a real home, and measures how late voices and pictures arrive.

The sound itself is the work of one thread, in blocks of ten milliseconds:

```
microphone ─► echo, noise ─► is that a voice? ─► Opus ─► everybody else
                 ▲ hears what is played
speakers ◄─ limiter ◄─ sum ◄─ jitter buffer per person ◄─ everybody else
```

The parts are the ones browsers use, translated to Rust: [Sonora](https://github.com/dignifiedquire/sonora) for echo, noise and level, [NetEq](https://github.com/security-union/videocall-rs) as the jitter buffer, and [RNNoise](https://github.com/jneem/nnnoiseless) to tell voices from everything else. Another thread opens and closes devices, so switching the headset interrupts nobody. The functions the operating system calls only copy samples.

The sounds of LANlah are computed, not recorded: a plucked string, tuned to the maqam Hijaz ([`sounds.rs`](../crates/lanlah-audio/src/sounds.rs)).

## Showing something

Whoever shows a screen or a window sends its pictures straight to everybody who watches:

```
screen ─► capture ─► shrink ─► encoder ─┬─► viewer ─► order ─► decoder ─► window
                                ▲ bits  └─► viewer
                             director ◄─── how much room every connection has
```

Nothing is captured or encoded while nobody watches, and nobody gets a picture without asking for it.

Every system has its own way to do this:

| | Windows | macOS | Linux |
|---|---|---|---|
| Choosing | A list with small pictures | The window of the system, since macOS 14 | The dialog of the desktop on Wayland, a list on X11 |
| Capturing | Desktop Duplication for screens, Windows Graphics Capture for windows | ScreenCaptureKit | PipeWire on Wayland, memory shared with the server on X11 |
| Encoding games and films | Media Foundation, on the adapter that has the pictures | VideoToolbox | The processor |
| Sound | The loopback of WASAPI, for some processes | ScreenCaptureKit | The protocol of PulseAudio, which PipeWire knows as well |

On Windows and macOS, a picture stays on the graphics adapter from the screen to the encoder.

**Two kinds of pictures.** Letters and moving pictures need different things. AV1 on the processor has tools for repeating letters and few colours, and keeps the colour of every single pixel. For a game that would be far too much work, so the graphics adapter does it, in the newest format that everybody who watches can show: AV1, HEVC or H.264. [`mood.rs`](../crates/lanlah-video/src/mood.rs) notices what is shown and changes over.

**Who gets what.** Everybody gets the same pictures, because encoding is expensive. Ten times a second, [`director.rs`](../crates/lanlah-net/src/flow/director.rs) looks at what every connection has room for and tells the encoder how many bits there are. If somebody has far less room than the others, there is a second, lighter version, so that they do not spoil it for everybody. With few bits, letters stay sharp but move less often, and games stay fluent but get smaller ([`fidelity.rs`](../crates/lanlah-video/src/fidelity.rs)).

**Encoders are only trusted so far.** They get the bits for the time that has really passed ([`pace.rs`](../crates/lanlah-video/src/pace.rs)), because a film has fewer pictures than a game. One that sends more than it may for some seconds is replaced ([`audit.rs`](../crates/lanlah-video/src/audit.rs)), and when the graphics adapter fails, the processor takes over.

**As early as possible.** Pictures can overtake each other and get lost. The viewer puts them in order and shows the newest one at once, without holding anything back. When one is missing for more than a moment, it asks for a picture that does not build on it.

**Sound** is recorded while somebody hears it. For a window, that is the sound of its program. For a screen, it is everything except LANlah, so nobody hears their own voice come back.

**Mistakes of others.** Decoders work on data from other people. A panic in there ends the picture and not the program ([`lanlah-shield`](../crates/lanlah-shield)); everywhere else it does end the program, because nobody knows what is still true after one. The AV1 decoder is [rav1d](https://github.com/memorysafety/rav1d), dav1d in Rust.

**Several windows.** When a show has a new picture, only the windows in which something has changed are drawn ([`easel.rs`](../crates/lanlah-app/src/ui/easel.rs)), and all of them have their turn even if drawing one takes long ([`turns.rs`](../crates/lanlah-app/src/render/turns.rs)).

## The window

LANlah uses [iced](https://iced.rs), which redraws on the graphics adapter and only when something changes. What iced does not have is in [`ui`](../crates/lanlah-app/src/ui):

- text fields and selectable text in which Arabic and English can be mixed, with a caret that is where it should be ([`field.rs`](../crates/lanlah-app/src/ui/field.rs), [`shaped.rs`](../crates/lanlah-app/src/ui/shaped.rs))
- mirrored layouts ([`row.rs`](../crates/lanlah-app/src/ui/row.rs))
- a list that keeps its place while messages arrive above and below ([`list.rs`](../crates/lanlah-app/src/ui/list.rs))
- the line and everything that hangs on it ([`switchboard.rs`](../crates/lanlah-app/src/ui/switchboard.rs), [`wire.rs`](../crates/lanlah-app/src/ui/wire.rs))
- opening exactly the graphics adapter the user picked ([`render.rs`](../crates/lanlah-app/src/render.rs))

How loud somebody is changes twenty times a second. That does not go through the application. The thread that receives it writes it down, and whatever swings with the voice reads it when the next picture is drawn ([`loudness.rs`](../crates/lanlah-app/src/ui/loudness.rs)).

[`app`](../crates/lanlah-app/src/app) holds the state and is the only place that changes it. [`view`](../crates/lanlah-app/src/view) turns it into widgets and changes nothing.

Every phrase is declared once with its English and Arabic text in [`i18n.rs`](../crates/lanlah-app/src/ui/i18n.rs), so a missing translation does not compile.

## Tests

- Unit tests next to the code, property tests for whatever must hold for any input.
- Complete clients that talk to each other over the loopback interface. Their microphones only exist in memory: everybody hums a tone of their own, and the test listens who is heard. What they show are dunes that do not exist either, with a number in the corner that says which picture arrived.
- A simulated network for everything about congestion.
- [`meeting.py`](../scripts/meeting.py) holds meetings of real clients in slow networks, on Linux and by hand.
- [`tour.py`](../scripts/tour.py) starts the real application together with four simulated people, walks through every screen and takes pictures. It runs on Windows, macOS and Linux for every change.
