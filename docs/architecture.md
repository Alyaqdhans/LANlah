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
| [`lanlah-files`](../crates/lanlah-files) | Cuts files into parts, checks them, and puts them together again | wire |
| [`lanlah-pictures`](../crates/lanlah-pictures) | Opens pictures of all kinds, and writes those that are pasted | shield |
| [`lanlah-seal`](../crates/lanlah-seal) | Files that only open with a password | nothing |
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

**Wrong clocks.** If one clock is a year ahead, everything after it has to stand behind that, and would be dated a year ahead as well. So everything has a place, which decides about the order, and a date, which says when it was written ([`dates.rs`](../crates/lanlah-store/src/dates.rs)). Clients tell each other what their clocks say, and [`clocks.rs`](../crates/lanlah-engine/src/clocks.rs) finds out which of them are right. A second clock that nobody can set ([`steady.rs`](../crates/lanlah-engine/src/steady.rs)) notices at once when somebody changes the first one, even if nobody else is there. [The protocol](protocol.md#times) has the rules.

**A chain.** Every operation also names the one before it by the same author and the newest ones by others, and its author signs that as well ([`log.rs`](../crates/lanlah-store/src/log.rs)). That fixes the past: whoever changes something in it breaks every operation that came later, and others have signed those. It is a blockchain without blocks and without mining, because nobody has to agree on a single order. [The protocol](protocol.md#the-chain) has the details. [`audit.rs`](../crates/lanlah-store/src/audit.rs) goes through a whole conversation and checks all of it again.

**Catching up.** Whoever connects says what they hold, and whoever lacks something asks for it. [`backlog.rs`](../crates/lanlah-engine/src/backlog.rs) decides whom to ask for what: everybody who has it, one portion at a time. It knows how much is still to come, which is what the line in the window shows.

**One person, two computers.** An identity can move to another computer, in a file that only opens with a password ([`luggage.rs`](../crates/lanlah-engine/src/luggage.rs)). It has the format of [age](https://c2sp.org/age), and in there is an ordinary archive, so nobody depends on LANlah to get their messages back. `lanlah-seal` reads and writes that format as far as it is about passwords, and is tested with the samples that all programs for it share. On the other computer, everything takes its place at the next start, before anything else is read, and an interruption does no harm. From then on, each of both computers may lack what was written on the other one. Two operations with the same number would look like a lie and one of them would get lost, so whoever is not sure yet [leaves numbers out](protocol.md#catching-up) ([`copy.rs`](../crates/lanlah-store/src/copy.rs)).

**Forgetting.** Old messages go in small portions while nothing else happens ([`keep.rs`](../crates/lanlah-store/src/keep.rs)). What is left has to stay provable, so a gap is always followed by an operation that names the last one of it. The newest operation of everybody is therefore never removed, only hidden. The index for searching and the file are tidied up in small portions as well, because doing that at once would keep everything else waiting for seconds. And since what is forgotten is lost, the clock of the computer has to be believable first, and whatever is about to be forgotten has to be too old by every clock that anybody knows of.

**Votes** are operations like all others. [`votes.rs`](../crates/lanlah-store/src/votes.rs) counts them whenever somebody wants to know, and everybody who has the same operations comes to the same result.

Messages take little room: people and conversations are numbers in the database, the header of an operation is spread over columns, and the index for searching does not contain the text. A short message takes about 360 bytes with everything around it.

## Voices that arrive on time

A voice is worth nothing when it comes late, and it has to share the network with pictures and files. Ordinary congestion control sends more and more until a queue somewhere on the way overflows. By then, everything behind it waits for a quarter of a second or more. LANlah avoids the queue instead:

- [`steady.rs`](../crates/lanlah-net/src/flow/steady.rs) measures how long packets wait on the way and keeps that at a few milliseconds. It finds out by itself what a connection can carry, notices when that changes, and holds its ground next to somebody who fills the queue.
- [`meter.rs`](../crates/lanlah-net/src/flow/meter.rs) hands everything large to the connection no faster than that, pictures before files. What has to wait waits in the computer, where a voice can overtake it.
- Several connections over the same uplink, or through the air of the same wireless network, see the same queue, so they share it without having to agree on anything.
- Files get a share that grows until even the quickest packets find a queue, because then it is there all the time. Behind a picture there is one for a moment, and files do not have to make way for that. While somebody shows something, a quarter of the usual queue is enough to make them slower. That way, they use most of what is free, a show keeps nearly everything that it had before, and voices come up to ten milliseconds later.

That is proven in [a simulated network](../crates/lanlah-net/src/flow/sim.rs) in which the real QUIC code runs over lines with a rate, a buffer, delay, loss and pauses. A minute passes in a moment. `cargo test -p lanlah-net flow -- --show-output` prints how everything went. Real clients prove it as well: [`meeting.py`](../scripts/meeting.py) gives each of them a network of its own that is as slow as that of a real home, and measures how late voices and pictures arrive, also while people send each other large files.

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

**Only what can be seen.** When nobody has looked at new pictures for three seconds ([`viewer.rs`](../crates/lanlah-video/src/viewer.rs)), only the sound still comes. The window may be closed, on another page, or completely behind another one, and every system knows that in its own way ([`sight.rs`](../crates/lanlah-desktop/src/sight.rs)). From then on, the windows are asked four times a second whether anybody is back.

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

## Files

```
 hash ─► listing ─► plan ─┬─► ask Maya for parts 0 to 15 ──┐
                    ▲     └─► ask Omar for parts 40 to 55 ─┼─► right? ─► where they belong
                    └───────── who has what ◄──────────────┘
```

A file is known by its content, not by its name. [`pack.rs`](../crates/lanlah-files/src/pack.rs) reads it with several threads at once and notes the hash of every part. Whoever receives it checks each part as soon as it is there, writes it to where it belongs, and can hand it on right away ([`stock.rs`](../crates/lanlah-files/src/stock.rs)). A file has another name until all of it is there, so nobody opens half of one.

- **Who is asked for what** is decided by [`plan.rs`](../crates/lanlah-engine/src/depot/plan.rs). Whoever has all of it is asked for what nobody else has yet, everybody begins somewhere else, and when an answer takes too long, somebody else helps out.
- **What moves between whom** is noted in a [ledger](../crates/lanlah-engine/src/depot/ledger.rs) for every file. As long as somebody looks at its details, the engine reads it four times a second and asks the others how much they have.
- **Going on after a restart** needs a note about which parts have arrived. It is written every 15 seconds, after making sure that they really are on the disk.
- **Who may have what** is decided anew for every single question, by the one that knows the history: only members, only what was sent while they were there, and large files only if their sender allows it ([`actor/files.rs`](../crates/lanlah-engine/src/actor/files.rs)).
- **What LANlah keeps by itself** lies in numbered folders under its real name, so it can be found without LANlah as well ([`rack.rs`](../crates/lanlah-engine/src/depot/rack.rs)). What a user has saved somewhere stays there until they remove it themselves.
- **Names from other systems** are made to fit: `aux.txt`, `a:b`, two names that only differ in capital letters, or one that is far too long ([`names.rs`](../crates/lanlah-files/src/names.rs)).
- What arrives is marked as coming from somebody else, so the system asks before it starts a program.

Files never get in the way of voices, because they go through the same [queue](#voices-that-arrive-on-time) and come last there.

**Pictures** are opened by a thread of their own, no larger than they are shown and with the right side up ([`open.rs`](../crates/lanlah-pictures/src/open.rs)). They come from other people, so none of the decoders is written in C, the memory they may use is limited, and one that stumbles does not take LANlah along. JPEG, PNG, GIF, WebP, BMP, TIFF, ICO and QOI come from [image](https://github.com/image-rs/image), AVIF from [rav1d](https://github.com/memorysafety/rav1d) and JPEG XL from [jxl-rs](https://github.com/libjxl/jxl-rs), the decoder that browsers use as well.

## The window

LANlah uses [iced](https://iced.rs), which redraws on the graphics adapter and only when something changes. What iced does not have is in [`ui`](../crates/lanlah-app/src/ui):

- text fields and selectable text in which Arabic and English can be mixed, with a caret that is where it should be ([`field.rs`](../crates/lanlah-app/src/ui/field.rs), [`shaped.rs`](../crates/lanlah-app/src/ui/shaped.rs))
- mirrored layouts ([`row.rs`](../crates/lanlah-app/src/ui/row.rs))
- a list that keeps its place while messages arrive above and below ([`list.rs`](../crates/lanlah-app/src/ui/list.rs))
- pictures that open in the background, fade in where their colours were before, and are forgotten when nobody looks at them any more ([`print.rs`](../crates/lanlah-app/src/ui/print.rs), [`gallery.rs`](../crates/lanlah-app/src/ui/gallery.rs))
- the line and everything that hangs on it ([`switchboard.rs`](../crates/lanlah-app/src/ui/switchboard.rs), [`wire.rs`](../crates/lanlah-app/src/ui/wire.rs))
- opening exactly the graphics adapter the user picked ([`render.rs`](../crates/lanlah-app/src/render.rs))

How loud somebody is changes twenty times a second. That does not go through the application. The thread that receives it writes it down, and whatever swings with the voice reads it when the next picture is drawn ([`loudness.rs`](../crates/lanlah-app/src/ui/loudness.rs)).

[`app`](../crates/lanlah-app/src/app) holds the state and is the only place that changes it. [`view`](../crates/lanlah-app/src/view) turns it into widgets and changes nothing.

A conversation can be saved as a web page, Markdown or JSON ([`transcript.rs`](../crates/lanlah-app/src/transcript.rs)). It is read in small pieces with a connection of its own to the database, so neither the window nor the engine waits, and the memory it takes does not depend on how long the conversation is. What is in it comes from other people. So the page has no scripts and forbids them as well, and links only lead to the web or to an e-mail. No web browser shows JPEG XL everywhere, so these pictures become PNG.

Every phrase is declared once with its English and Arabic text in [`i18n.rs`](../crates/lanlah-app/src/ui/i18n.rs), so a missing translation does not compile.

## Tests

- Unit tests next to the code, property tests for whatever must hold for any input.
- Complete clients that talk to each other over the loopback interface. Their microphones only exist in memory: everybody hums a tone of their own, and the test listens who is heard. What they show are dunes that do not exist either, with a number in the corner that says which picture arrived.
- A simulated network for everything about congestion.
- [`meeting.py`](../scripts/meeting.py) holds meetings of real clients in slow networks, on Linux and by hand. They talk, show something and send files at the same time.
- [`tour.py`](../scripts/tour.py) starts the real application together with four simulated people, walks through every screen and takes pictures. It runs on Windows, macOS and Linux for every change.
