# How LANlah works inside

LANlah is a single program without a server. This page explains how it's built. [The protocol](protocol.md) describes what goes over the network, and [the design document](design.md) explains why the window looks the way it does.

## Crates

| Crate | What it does | Depends on |
|---|---|---|
| [`lanlah-wire`](../crates/lanlah-wire) | IDs, keys, signed operations, control messages. No input or output at all | nothing |
| [`lanlah-store`](../crates/lanlah-store) | History, contacts and search in SQLite | wire |
| [`lanlah-net`](../crates/lanlah-net) | Finds people and keeps one encrypted connection to each of them | wire, punctual |
| [`lanlah-hush`](../crates/lanlah-hush) | Removes everything from a recording that isn't a voice | nothing |
| [`lanlah-keys`](../crates/lanlah-keys) | Shortcuts that work in any program | nothing |
| [`lanlah-audio`](../crates/lanlah-audio) | Records, cleans, encodes, repairs and plays voice, and the sound of shared screens | shield, hush, keys, punctual |
| [`lanlah-video`](../crates/lanlah-video) | Captures, encodes and decodes shared screens | shield, punctual |
| [`lanlah-files`](../crates/lanlah-files) | Splits files into parts, checks them, and puts them back together | wire, punctual |
| [`lanlah-pictures`](../crates/lanlah-pictures) | Opens pictures in many formats, and encodes the ones people paste | shield |
| [`lanlah-films`](../crates/lanlah-films) | Plays videos in many formats while they arrive, and cuts parts out of them | punctual |
| [`lanlah-seal`](../crates/lanlah-seal) | Files that only open with a password | nothing |
| [`lanlah-shield`](../crates/lanlah-shield) | Ends the program after a panic, unless a decoder panicked on data from someone else | nothing |
| [`lanlah-punctual`](../crates/lanlah-punctual) | Threads that run on time, and timers that fire when they should | nothing |
| [`lanlah-engine`](../crates/lanlah-engine) | Everything LANlah does, without a window | all of the above |
| [`lanlah-plugins`](../crates/lanlah-plugins) | Runs plugins, enforces their permissions, and knows the public list | engine |
| [`lanlah-desktop`](../crates/lanlah-desktop) | What a desktop offers besides windows: the tray icon, notifications, starting with the computer | nothing |
| [`lanlah-app`](../crates/lanlah-app) | The window | engine, plugins, desktop, keys |

Dependencies only go one way. The engine runs without a window, which is what the tests and the simulated people in [`company.rs`](../crates/lanlah-engine/examples/company.rs) use.

## Threads

```
 window                      engine                         network
┌──────────────┐  Command   ┌──────────────┐   messages   ┌──────────────┐
│ iced         │ ─────────► │ actor        │ ───────────► │ mesh         │──► others
│ main thread  │ ◄───────── │ one task     │ ◄─────────── │ tokio tasks  │◄──
└──────────────┘   Event    │ owns SQLite  │    events    └──────────────┘
                            └──────────────┘
```

The window sends commands and shows what the events tell it. Neither side ever waits for the other, so a slow network or a slow disk can't make the window stutter.

All state of the engine belongs to a single actor that handles one thing at a time. There are no locks, and you can follow every change in one place: [`actor.rs`](../crates/lanlah-engine/src/actor.rs).

**Priorities.** A game or a compiler can keep every core busy, and then every thread has to wait for its turn. But the work that has to be on time takes very little time, so letting it go first doesn't hurt anything else. [`lanlah-punctual`](../crates/lanlah-punctual) asks the system for that:

| Priority | What |
|---|---|
| Highest | Sound, which is needed every 10 ms: the audio devices, and the thread that cleans, encodes and plays it |
| High | The network and the actor during calls and screen sharing. Capturing and encoding with a graphics card, and watching |
| Normal | Everything else, such as the window, large files, and encoding with the processor |
| Low | Reading a large file before it's sent |

This doesn't need any special rights. On Linux, it comes from [RealtimeKit](https://github.com/heftig/rtkit), which nearly every desktop has. Here's a call between three people with a shared screen, on a computer with 12 threads:

| Busy threads | Voice before | Voice now | Frames before | Frames now |
|---|---|---|---|---|
| none | 59 ms late | 59 ms | 30 per second | 30 |
| 12 | 0.2 to 0.3 s late, 90 % of it heard | 61 ms, all of it | 28 | 30 |
| 24 | 0.3 s late, 5 to 10 % heard | 57 ms, all of it | 9 | 30 |

**People in different networks** reach each other [through someone who is in both](protocol.md#through-someone-else). Nothing above the network has to know about that: [`detour.rs`](../crates/lanlah-net/src/detour.rs) looks like a socket to QUIC, where everyone who's reached that way has an address that exists nowhere else, and the connection on top of it is an ordinary one. Packets that are passed on for others wait for one's own calls, screens and files, and for a limit if there is one. As soon as there's a direct way, it takes over. When that breaks, LANlah goes back to someone in the middle, which takes about 15 seconds: ten until it's certain that nothing arrives anymore, three in case the direct way comes back, and the new connection. Who asks whom, and that nobody passes anything on without having agreed, is up to [`bridges.rs`](../crates/lanlah-engine/src/actor/bridges.rs).

## Message history

A conversation isn't stored as a list of messages but as a log of operations: *posted*, *edited*, *reacted*, *member added*. Every author numbers and signs their own operations. This has three consequences:

- Two computers find out what the other one is missing by comparing the highest number per author.
- An operation can come from any member, because its signature proves who wrote it. Someone who was away gets everything, even if the author has left in the meantime.
- Applying the same operations in any order gives the same result. The rules are in [`apply.rs`](../crates/lanlah-store/src/apply.rs), and tests apply random logs in random order to make sure.

Timestamps are hybrid logical clocks. They look like normal time but never run backwards within a conversation, so a reply always comes after the message it replies to, even if a computer's clock is wrong.

**Wrong clocks.** If one clock is a year ahead, everything after it has to be sorted behind it, and would be dated a year ahead too. That's why everything has a place, which decides the order, and a date, which says when it was written ([`dates.rs`](../crates/lanlah-store/src/dates.rs)). Clients tell each other what their clocks say, and [`clocks.rs`](../crates/lanlah-engine/src/clocks.rs) works out which ones are right. A second clock that nobody can set ([`steady.rs`](../crates/lanlah-engine/src/steady.rs)) notices immediately when someone changes the first one, even if nobody else is online. The rules are in [the protocol](protocol.md#times).

**The chain.** Every operation also names the previous one by the same author and the latest ones by the others, and the author signs that too ([`log.rs`](../crates/lanlah-store/src/log.rs)). This fixes the past: changing something in it breaks every operation that came later, and other people have signed those. It's a blockchain without blocks and without mining, because nobody has to agree on a single order. The details are in [the protocol](protocol.md#the-chain). [`audit.rs`](../crates/lanlah-store/src/audit.rs) goes through a whole conversation and checks all of it again.

**Catching up.** When clients connect, they tell each other what they have, and ask for what they're missing. [`backlog.rs`](../crates/lanlah-engine/src/backlog.rs) decides who to ask for what: everyone who has it, one portion at a time. It knows how much is still to come, and that's what the line in the window shows.

**Names** get around in the same way, because in a group not everyone is connected to everyone else. Everyone signs their own, and [`names.rs`](../crates/lanlah-engine/src/actor/names.rs) compares and passes on what's newer. The rules are in [the protocol](protocol.md#names).

**One person, two computers.** An identity can move to another computer in a file that only opens with a password ([`luggage.rs`](../crates/lanlah-engine/src/luggage.rs)). It uses the [age](https://c2sp.org/age) format with an ordinary archive inside, so nobody depends on LANlah to get their messages back. `lanlah-seal` implements the password part of that format, and is tested with the shared test vectors for age. On the other computer, everything is put in place at the next start, before anything else is read, and an interruption does no harm. From then on, either computer may be missing what was written on the other. Two operations with the same number would look like a forgery and one of them would be lost, so a computer that isn't sure yet [skips some numbers](protocol.md#catching-up) ([`copy.rs`](../crates/lanlah-store/src/copy.rs)).

**Deleting old messages** happens in small portions while nothing else is going on ([`keep.rs`](../crates/lanlah-store/src/keep.rs)). Something goes when it's older than the limit and stands before the 200th newest message that can be seen. Edits, reactions and votes always come after the message they belong to, so whatever was done with one of the last messages stays as well. What's left has to stay provable, so a gap is always followed by an operation that names the last one in it. That's why the latest operation of each author is never deleted, only hidden. The search index and the file are also cleaned up in small portions, because doing it all at once would block everything else for seconds. And since deleted messages can't be recovered, the computer's clock has to be plausible first, and a message has to be too old by every clock LANlah knows of.

**Removing someone** deletes everything about them, and an empty chat with them as well. If they've written something that's still here, or are in one of your groups, their name has to stay, so they're only left out of the lists until they're online again. Someone who appears offline but is still connected is treated the same way, and nothing in the window gives them away.

**Votes** are operations like all the others. [`votes.rs`](../crates/lanlah-store/src/votes.rs) counts them, and everyone with the same operations gets the same result.

**Roles and rights.** A group can have roles, exceptions and things that need a vote, but there's no server to enforce them. Instead, every client goes through all decisions in the same order and applies the same rules. [`charter.rs`](../crates/lanlah-store/src/charter.rs) knows what applies at a given moment and who can decide what, and nothing about databases. [`govern.rs`](../crates/lanlah-store/src/govern.rs) goes through the decisions one by one, and [`judge.rs`](../crates/lanlah-store/src/judge.rs) decides whether everything else counts. The hard part is what several people do at the same moment without knowing about each other:

- Someone who loses a right could claim to have used it earlier. So every decision also records how much of everyone's log its author had seen, and anything done with that right that they hadn't seen doesn't count. If two people take something away from each other, the higher one wins. This is worked out from the top down: first what the highest decision undoes, then what the next one does without all of that, until nothing is left open.
- A decision can arrive late and belong before others that are already here. Then everything after it is judged again, which can hide messages that were visible or bring back hidden ones. Operations that don't count are kept and marked, because the chain needs them and because they may count later.
- [Random groups](../crates/lanlah-store/src/tests/roles.rs) make random decisions, their members hear about them in random order, and in the end everyone has to have the same result. Most of these groups hardly ever reach the interesting cases, so three of the tests start right there: with someone losing a right, with votes, and with everything combined.

Reading 600 decisions of a group takes 8 ms, once per start. After that, each new one is simply added.

Calls and shared screens leave nothing behind that could be judged later, so the engine decides on the spot ([`rights.rs`](../crates/lanlah-engine/src/actor/rights.rs)): the stream to someone who isn't allowed to hear is closed, and anything from someone who isn't allowed to speak is discarded. It checks again after every event that could change something, and whenever a temporary permission ends.

Messages need little space: people and conversations are numbers in the database, the header of an operation is spread over columns, and the search index doesn't contain the text. A short message takes about 360 bytes with everything around it.

## Voice

Voice is worthless if it's late, and it has to share the network with video and files. Ordinary congestion control sends more and more until a queue somewhere along the way overflows. By then, everything behind that queue waits for a quarter of a second or more. LANlah avoids the queue instead:

- [`steady.rs`](../crates/lanlah-net/src/flow/steady.rs) measures how long packets wait along the way and keeps that at a few milliseconds. It finds out by itself what a connection can carry, notices when that changes, and holds its own next to other traffic that fills the queue.
- Wi-Fi holds everything up for a moment now and then. After that, all waiting packets arrive at once, late, but not because of a queue. The difference is easy to see: in a queue, the delay grows from packet to packet, while a pause is a silence followed by a jump. `steady.rs` ignores everything that was sent before the end of a pause.
- On some connections, every packet takes a different time: 30 ms, then 48, then 35. That looks like a queue too, but sending less doesn't make it shorter. [`nature.rs`](../crates/lanlah-net/src/flow/nature.rs) wants to see two things before it calls that normal. Packets already arrived unevenly when there was only voice, and in the last rounds they didn't wait longer when more was sent. Then the slow packets of a round don't count anymore. The fastest one still does, because in a real queue all of them wait. That way a shared screen gets several times as much on these connections, and voice arrives only a few milliseconds later.
- [`meter.rs`](../crates/lanlah-net/src/flow/meter.rs) passes everything large to the connection at that speed and no faster, with video before files. Anything that has to wait waits on your computer, where voice can overtake it.
- Several connections over the same uplink, or on the same Wi-Fi, see the same queue, so they share it without having to coordinate.
- Files get a share that grows until even the fastest packets run into a queue, because that means the queue is there all the time. A video frame only causes one for a moment, and files don't have to make way for that. While someone is sharing a screen, a quarter of the usual queue is enough to slow files down. That way files use most of the free capacity, a shared screen keeps nearly everything it had before, and voice arrives up to ten milliseconds later.

This is tested in [a simulated network](../crates/lanlah-net/src/flow/sim.rs), where the real QUIC code runs over links with a rate, a buffer, delay, loss, pauses and packets that take different times. A minute passes in an instant. `cargo test -p lanlah-net flow -- --show-output` prints the results. It's also tested with real clients: [`meeting.py`](../scripts/meeting.py) gives each of them its own network that's as slow as a real home connection, and measures how late voice and video arrive, even while people send each other large files.

**When even voice is too much.** Some connections can't handle 91 kbit/s. People with one of those get lighter sound, and everyone else still gets good quality ([`conductor.rs`](../crates/lanlah-net/src/flow/conductor.rs)). There are four levels, from full quality down to 12 kbit/s, and the sound of a shared screen is reduced before the voice is. Ten times a second, the conductor checks how long packets wait on the way to each listener and how many get lost. It doesn't matter which side has the weak connection: a queue in front of the listener looks the same as one behind the speaker. The only way to find out whether a better level fits again is to send it. So one listener at a time gets the next better level, after a moment with every packet sent twice. If the queue grows, this stops immediately, and every failure doubles the time until the next attempt, from 15 seconds to eight minutes. If nothing helps, the problem is somewhere else, and everyone gets full quality back.

The sound itself is processed by one thread, in blocks of ten milliseconds:

```
microphone ─► echo, noise ─► is that a voice? ─► Opus ─► everyone else
                 ▲ hears what is played
speakers ◄─ limiter ◄─ sum ◄─ jitter buffer per person ◄─ everyone else
```

The building blocks are the ones browsers use, translated to Rust: [Sonora](https://github.com/dignifiedquire/sonora) for echo, noise and volume, [NetEq](https://github.com/security-union/videocall-rs) as the jitter buffer, and [RNNoise](https://github.com/jneem/nnnoiseless) to tell voices apart from everything else. Another thread opens and closes devices, so switching to a headset doesn't interrupt anything. The callbacks from the operating system only copy samples.

**Nobody is heard without knowing it.** In a class, the teacher can let a student talk at any moment, and that moment may not be a good one. So the engine keeps the microphone off after that until the student turns it on ([`voice.rs`](../crates/lanlah-engine/src/voice.rs)). It's not the window that decides this, so nothing can be sent in between, and everyone else sees a muted person for as long as it lasts. Whoever holds a key while they talk has already decided.

**Noise.** Everything that isn't a voice is removed by [DPDFNet-2](https://github.com/ceva-ip/DPDFNet), a neural network by Ceva for 48 kHz audio. General-purpose inference engines need more than 20 % of a processor core for it, because most of its layers are tiny and there are thousands of them per second. [`lanlah-hush`](../crates/lanlah-hush) can run this one network and nothing else. It keeps the values of each frequency together in memory, always works on 64 numbers at once with whatever the processor offers, and stores the large weights in 8 bits ([`kernel.rs`](../crates/lanlah-hush/src/kernel.rs)), with no difference that anyone could hear or measure. That takes 0.8 ms for every 10 ms of sound on a Core i7-10750H. The network looks ahead before it decides what belongs to a voice, which costs 50 ms. If a computer turns out to be too slow for it, RNNoise takes over. [`hush.py`](../scripts/hush.py) creates the file with the weights from what Ceva publishes.

The sounds of LANlah are computed, not recorded: a plucked string, tuned to the maqam Hijaz ([`sounds.rs`](../crates/lanlah-audio/src/sounds.rs)).

## Screen sharing

A shared screen or window goes straight from the person sharing to every viewer, as long as their connection [can handle it](#when-one-upload-isnt-enough):

```
screen ─► capture ─► shrink ─► encoder ─┬─► viewer ─► order ─► decoder ─► window
                                ▲ bits  └─► viewer
                             director ◄─── how much room every connection has
```

Nothing is captured or encoded while nobody is watching, and nobody receives video without asking for it. Whoever shares tells everyone in the conversation who's watching, at most once a second.

**Only what can be seen.** If nobody has looked at new frames for three seconds ([`viewer.rs`](../crates/lanlah-video/src/viewer.rs)), only the sound still arrives. The window may be closed, on another page, or completely covered by another one, and every system reports that in its own way ([`sight.rs`](../crates/lanlah-desktop/src/sight.rs)). From then on, the windows are checked four times a second to see whether anyone is back.

Every system has its own way of doing this:

| | Windows | macOS | Linux |
|---|---|---|---|
| Choosing | A list with previews | The system's own window, since macOS 14 | The dialog of the desktop on Wayland, a list on X11 |
| Capturing | Desktop Duplication for screens, Windows Graphics Capture for windows | ScreenCaptureKit | PipeWire on Wayland, memory shared with the server on X11 |
| Encoding games and films | The interface of NVIDIA or AMD on their graphics cards, otherwise Media Foundation | VideoToolbox | Vulkan Video, on every graphics card whose driver can do it, otherwise the processor |
| Decoding HEVC and H.264 | Media Foundation | VideoToolbox | Vulkan Video. Without it, everyone who shares sends AV1 |
| Sound | WASAPI loopback, limited to certain processes | ScreenCaptureKit | The PulseAudio protocol, which PipeWire supports too |

On Windows and macOS, a frame stays on the graphics card from the screen to the encoder. In a laptop with two of them, the screen often hangs on the weaker one, while the other one encodes, because the user has chosen it or because it's the strongest and the computer is plugged in. Then the first card makes the frame as large as it's shown and changes its colours before it moves ([`ferry.rs`](../crates/lanlah-video/src/windows/ferry.rs)). That way there's less than half as much to carry.

**Talking to the card directly.** Windows knows the encoder of every card, but it only passes on a few settings, and NVIDIA's refuses to work at all if its card isn't the first one of the computer. So on cards from NVIDIA and AMD, LANlah uses the interface of their maker ([`direct.rs`](../crates/lanlah-video/src/windows/direct.rs), [`nvidia.c`](../crates/lanlah-video/native/nvidia.c), [`amd.c`](../crates/lanlah-video/native/amd.c)). The card then takes all the time there is for every frame, can predict from the last four instead of one, and keeps up to three older ones for viewers who missed something. A game needs about a third fewer bits to look the same. These are the averages of four games with 1080 lines at 60 frames per second on an RTX 2060, as VMAF, where 100 looks like the original:

| Mbit/s | Through Windows | Directly |
|---|---|---|
| 5 | 73 | 82 |
| 8 | 82 | 88 |
| 12 | 88 | 92 |
| 18 | 92 | 94 |

Up to 1440 lines at 60 frames per second, or 1080 at 144, the card does everything it can for the picture. With 4K at 60 it does less, and with more than that next to nothing, or it couldn't keep up. What other cards can do in time isn't known, so LANlah watches: if every frame has to wait for a whole second, the card does less from then on ([`haste.rs`](../crates/lanlah-video/src/windows/haste.rs)).

None of this is taken on trust. Before a card is used like this, it encodes 34 small frames that nobody sees. LANlah checks that they're as coarse as they should be, loses some of them on the way, and compares what arrives with the original. If anything is wrong, everything goes through Windows as before, or through Vulkan where Windows can't do it ([`far.rs`](../crates/lanlah-video/src/windows/far.rs)). That matters most for AMD, because nobody has tried it on one of their cards yet.

**Next to a game**, the hard part is to get a turn. The encoder is a part of its own in every card and always has time. But a game that needs the whole card fills the queue for everything else, and whatever LANlah asks for has to wait until the next frame of the game is drawn. So all that counts is how often it has to ask:

- *Once, if the screen hangs on the same card.* To copy the screen, to make it smaller, to change its colours and to fill up the blocks at its edge used to be four steps, and every one of them waited. Now a shader does all of that at once ([`scaler.hlsl`](../crates/lanlah-video/src/windows/scaler.hlsl)). Windows only gets its picture of the screen back after that, because giving it back sends off everything so far as a step of its own.
- *Never, if it hangs on another card.* That one writes the finished frame to memory ([`quay.hlsl`](../crates/lanlah-video/src/windows/quay.hlsl)), and the encoder fetches it from there by itself. To get a frame out of a texture takes an Intel UHD 5.5 ms, and out of a buffer 0.4 ms.

This is how many frames with 1080 lines an RTX 2060 got done, and after how long half of them were, next to something that keeps all of it busy:

| The screen hangs on | Next to it | Version 1.0.3 | Now |
|---|---|---|---|
| the same card | a game with 62 frames per second | 53 per second, after 28 ms | 60, after 11 ms |
| the same card | one with 31 | 26 per second, after 44 ms | 60, after 9 ms |
| an Intel UHD | a game with 62 on the other card | 60 per second, after 14 ms | 60, after 8 ms |
| an Intel UHD | nothing | 37 per second, after 26 ms | 60, after 17 ms |

With nothing else to do, a card saves power and is slower. Higher priorities for LANlah don't change anything, as long as they're ones that can't stop the whole computer.

On Linux, frames come through memory, and the processor only changes their colours. Everything after that happens on the graphics card, through Vulkan Video ([`vulkan`](../crates/lanlah-video/src/vulkan/mod.rs)), which is the same for NVIDIA, AMD and Intel. An RTX 2060 needs 6 ms for a frame with 720 lines in HEVC and 9 ms for one with 1080. The same code runs on Windows too, but only in the tests, because more people have such a graphics card there.

Watching works the same way in reverse. Vulkan leaves the reading to the program, so LANlah reads the headers of both formats itself ([`read_hevc.rs`](../crates/lanlah-video/src/vulkan/read_hevc.rs), [`read_avc.rs`](../crates/lanlah-video/src/vulkan/read_avc.rs)), keeps track of which older frames each one builds on, and tells the graphics card. The driver only hears numbers that were checked before. An RTX 2060 needs 2.5 ms for a frame with 1080 lines, including the way back to memory.

Drivers for Linux differ a lot, and one that shows something wrong without an error would be the worst of all. So before LANlah trusts a graphics card, it lets it decode four tiny frames that it knows ([`trial.rs`](../crates/lanlah-video/src/vulkan/trial.rs)). If one of them doesn't look as it should, LANlah says that it can only play AV1, as if there was no such card. What comes out is compared with the decoder of Windows, bit by bit, and with the official test streams of both formats: [download them](https://fate-suite.ffmpeg.org) with their [checksums](https://github.com/FFmpeg/FFmpeg/tree/master/tests/ref/fate) and run `it_understands_the_official_streams`, which says how.

**Two kinds of content.** Text and moving pictures need different things. AV1 on the processor has tools for repeating letters and few colours, and keeps the colour of every single pixel. For a game that would be far too much work, so the graphics card does it, in the newest format that all viewers support: AV1, HEVC or H.264. [`mood.rs`](../crates/lanlah-video/src/mood.rs) detects what's on screen and switches between the two. In the settings, you can choose to always use one of them.

**Who gets what.** Everyone gets the same video, because encoding is expensive. Ten times a second, [`director.rs`](../crates/lanlah-net/src/flow/director.rs) checks how much each connection can take and tells the encoder how many bits there are. A viewer with a little less capacity than the others gets fewer frames. If someone has far less, there's a second, lighter version, so that they don't spoil it for everyone else. When bits are scarce, text stays sharp but updates less often, and games stay smooth but get smaller ([`fidelity.rs`](../crates/lanlah-video/src/fidelity.rs)).

**The size doesn't depend on anyone's window.** Up to version 1.0.2, viewers said how large the picture was on their screen, and nobody got more pixels than that. It saved some bandwidth, but every time somebody resized their window, the encoder started again, for everyone. In a window of its own it could even go on for ever: the sides of a picture are rounded to even numbers, the window took its shape from them, its place changed by a pixel, and the other side was told about the new size. So now there are only two answers: all of it, or a small picture of at most 480 pixels next to a large one. Older viewers still send exact sizes, and they're treated the same way. The viewer keeps the shape of what's shown, not of the pictures (`shape` in [`viewer.rs`](../crates/lanlah-video/src/viewer.rs)), and puts it on whole pixels.

**Scaling moves nothing.** When the processor makes a picture smaller, each new pixel is the average of everything it stands for, including its share of the pixels at the edge ([`convert.rs`](../crates/lanlah-video/src/convert.rs)). With whole pixels only, which is easier, everything sits 0.3 to 0.9 pixels too far to one side, differently for every size, and that's visible when the size changes. On Windows, a shader on the graphics card does exactly the same with whatever it encodes ([`scaler.hlsl`](../crates/lanlah-video/src/windows/scaler.hlsl)). Every card also has a video processor for that, but it's not as careful: on an RTX 2060, colours in fine patterns were off by up to 100 of 255, and on an Intel UHD they sat half a pixel too far to the left. On screen, the graphics card does the same for a small window, and for a large one it uses a cubic filter that brings back some contrast and never gets brighter or darker than what's around it ([`film.wgsl`](../crates/lanlah-app/src/ui/film.wgsl)). Compared with simple smoothing, that's 2.5 dB closer to the original at three quarters of the size, and 1.3 dB at half of it. The small graphics card of a laptop, an Intel UHD, needs 1.5 ms for a picture in a small window and 1.8 ms to enlarge 540 lines to 1080, and an RTX 2060 a tenth of that. Where there's no graphics driver at all and the processor draws, LANlah keeps to simple smoothing. We've also tried dark gaps between the pixels, as on old game consoles. They take three quarters of the light, and small letters fall apart.

**How few is too few** depends on the content. In a sandstorm, the size makes no difference at all: 720 lines at 1 Mbit/s are within 0.1 dB of 360. But a film loses 1.7 dB if it's made a quarter smaller for no reason, and a calm scene needs only a fraction of all that. So the encoder reports how many bits a pixel needs before motion falls apart, and the video only gets smaller when there are fewer than that.

**Droppable frames.** Every second frame can be dropped, because no other frame depends on it. That costs everybody a few bits, on an Intel UHD about a tenth of them, so encoders only do it as soon as someone needs it, and then for at least ten seconds. Most of them change over from one frame to the next. Those that LANlah only reaches through Windows or macOS are replaced by another one in the background. If a droppable frame would have to wait on the way to a viewer, they don't get it. The others neither wait nor get less because of it, and what the viewer does get stays just as sharp. Here are two viewers in the simulated network, one of them with a slow download:

| Connection of the second viewer | Before, both | With droppable frames, the first | The second |
|---|---|---|---|
| 6 Mbit/s | 4.7 Mbit/s | 6.1 Mbit/s | 5.3 Mbit/s, 47 of 60 frames |
| 10 Mbit/s | 7.2 Mbit/s | 9.8 Mbit/s | 8.8 Mbit/s, 50 of 60 frames |
| 13 Mbit/s | 8.8 Mbit/s | 12.3 Mbit/s | 11.0 Mbit/s, 50 of 60 frames |

Viewers who pass the video on do the same for the next one, and a computer that can't decode fast enough skips droppable frames too.

**Slow connections need time.** A page of text is 60 kB, which takes a second at 0.5 Mbit/s. So video for someone far away starts with few bits, until it's clear how many there are. A frame that a viewer needs before anything else is never given up because it's late: its replacement would be late as well, and nothing would ever arrive. If too much piles up behind it, the viewer gets nothing else until it's there ([`place.rs`](../crates/lanlah-net/src/flow/place.rs)). Only a frame that was made for a much better connection is encoded again, because it's a lot smaller then. That way there's a frame every three seconds even at 0.15 Mbit/s next to a voice call, and nearly six per second at 0.4. While one viewer is stuck, the others don't have to wait.

**A whole class at once.** Nearby, video is good from the first frame. But when 39 students on the same Wi-Fi begin to watch at the same moment, good video for all of them is far more than it can carry. So everyone nearby starts with 40 Mbit/s together ([`pilot.rs`](../crates/lanlah-net/src/flow/pilot.rs)). Two or three people get the best quality at once, and a class gets it within a second, if there's room for it. In a simulated Wi-Fi with 40 people, about 30 % of the frames are skipped in the first second, instead of 50 to 80 %. After that, each student gets 1.2 Mbit/s, and the teacher's voice is never more than 20 ms late.

Real clients do well too. This is [a test call](../scripts/meeting.py) with 40 of them on one computer with four cores. Each has a network of its own, and a shared screen gets 2 Mbit/s for each at most:

| Network | Everyone has found everyone | Voices arrive after | Frames |
|---|---|---|---|
| Cables, 1 Gbit/s | 2.7 s | 94 ms | 30 per second, 33 ms old, 2.1 Mbit/s |
| Wi-Fi with 200 Mbit/s for all, and nobody shares | 8.4 s | 92 ms | |
| The same Wi-Fi, and a student answers the teacher, who shares | 8.7 s | 236 ms | 20 to 29 per second, up to 0.4 s old, 0.6 to 0.9 Mbit/s |

The teacher's client needs 33 % of a processor core and 31 MB, and sends 95 Mbit/s over cables. A student's needs 7 % and 12 MB. All of that together is nearly too much for one computer, so with a computer for everyone it can only get better.

The window hardly notices a class. On a Core i7-10750H, LANlah needs 28 % of one core while someone talks in a class of 41, and 19 % in a call with four people. On the start page, nothing is drawn while nothing moves, no matter how many people stand there.

**No going back and forth.** Every large frame leaves less room for the ones after it, so half a second of shortage means nothing. The video only gets smaller when there's too little on average for a while, or far too little for a moment. A size that didn't last is tried again later and later. AV1 on the processor can predict from frames of another size, so it doesn't even need a new keyframe for this: the first frame in a new size takes 0.3 to 4 kB.

**No freezing during changes.** Another size or another kind of content needs a new encoder. On a graphics card, that takes a fifth of a second to get ready, or several seconds while other programs are using the whole computer. So a separate thread creates it and warms it up with a first frame, while the old one keeps going ([`studio.rs`](../crates/lanlah-video/src/studio.rs)). The very first encoder also has to load a driver, which starts as soon as someone opens the list of things to share. A change now takes 70 ms, where the video used to freeze for 260. With all 12 threads of a computer busy, that was 1.5 to 1.9 seconds, and now you don't notice anything.

**New pages are sharp right away.** When something completely new appears, the encoder has nothing to predict from and far too few bits. It makes a very coarse frame and improves it step by step, which takes a while and costs more bits overall. So [`novelty.rs`](../crates/lanlah-video/src/av1/novelty.rs) checks whether something new appears after a calm moment, and limits how coarse that frame can be. While someone is scrolling or playing, there's something new all the time, and nothing changes. This is what new slides, pages of text and code look like over a 1 Mbit/s connection:

| | The first frame | After 0.7 seconds |
|---|---|---|
| Before | 33 dB after 0.20 s, 25 kB | 39 dB |
| Now | 43 dB after 0.32 s, 41 kB | 45 dB |

At 33 dB, small text is barely readable, and from 45 dB you can't see a difference. In films, the first frame after a cut is 2 dB better, or 6 dB if there's time for it.

**Good enough is enough.** When little is happening, an encoder spends all the bits it's allowed to on getting closer and closer to the original, far beyond what anyone can see. So there's a limit to how fine it can go. A slowly moving landscape then takes a tenth of the bits, and typing takes a third, with no visible difference. The savings are there for more viewers, for files, and for weak connections. Scenes that need more than there is stay as they are.

**The right size for every frame.** The encoder of a graphics card can manage the size of its frames itself, as long as it's told how many bits there are per second. That works well for a connection that never changes. But the network reports something new ten times a second, and an encoder needs seconds to adapt. So on Windows and Linux, LANlah decides how coarse each single frame is ([`ration.rs`](../crates/lanlah-video/src/ration.rs)), and goes from step 20, where you can't see a difference anymore, to 49. It predicts the size of the next frame from the last ones:

- The coarser a frame already is, the more every further step saves. That's true for text, films and sandstorms, just to a different degree, which it learns from the results.
- Anything that was too large is made up for within a quarter of a second.
- Droppable frames are a little coarser, because nothing depends on them. Things that don't move get finer for as long as there's room.
- When everything changes at once, a frame can be ten times as large as expected. That one is never sent. The same frame is encoded again right away, as a keyframe that fits.
- A keyframe may take the connection for a fifth of a second if it shows a page, because that stays. If everything moves, it gets less than half of that. Otherwise all the frames after it have to save: in four games at 5 Mbit/s, the next quarter of a second looked much worse (67 instead of 80 as VMAF), and the keyframe itself came later, too.

This is what two real clients see of a wild scene with 720 lines, over connections with 15 ms in each direction:

| Connection | The encoder decides | LANlah decides |
|---|---|---|
| 1 Mbit/s | 23 frames per second with 212 lines, 8 keyframes in 20 seconds | 27 with 360 lines, 1 keyframe |
| 3 Mbit/s | 26 with 275 lines, 10 keyframes | 30 with 720 lines, 2 keyframes |
| 5 Mbit/s | 27 with 299 lines, up to 680 ms late | 30 with 720 lines, up to 40 ms late |

With the same number of bits, the frames look as good as before, and a calm scene needs a fifth to a twentieth of them.

NVIDIA's cards can do this themselves, and look at every frame twice for it. That looks just as good, but not better. They always use everything there is, so whatever is late once stays late: between two real clients with a limit of 20 Mbit/s, frames took 109 ms instead of 22. And when the limit fell from 10 to 1 Mbit/s, the card sent next to nothing for two seconds. So LANlah decides there as well.

**Encoders are only trusted so far.** They get bits for the time that has really passed ([`pace.rs`](../crates/lanlah-video/src/pace.rs)), because a film has fewer frames than a game. One that sends too much for several seconds is replaced ([`audit.rs`](../crates/lanlah-video/src/audit.rs)), and if the graphics card fails, the processor takes over. Up to three frames that nobody sees show how large frames like this one get, and whether an encoder does what it's told. If it doesn't, it manages the size of its frames itself, and so does every AV1 encoder that LANlah only reaches through Windows, because none could be tested yet. Encoders like that use two or three times what they have if you change the number too often. So they only hear about the usual amount, and only rarely ([`purse.rs`](../crates/lanlah-video/src/purse.rs)). Some insert a keyframe when the number rises above the first one, so the first number they hear is the highest there can ever be. And some insert a keyframe one frame too late if that one would be droppable. They get another frame before it, which nobody sees.

**Low latency.** Windows only checks its timers every 16 ms unless a program asks for more, and some encoders check them all the time. So LANlah asks for precise timers while someone is sharing or watching ([`timers.rs`](../crates/lanlah-punctual/src/timers.rs)), and lets encoders run as fast as they can, which costs 0.1 to 0.3 dB. With this, an Intel graphics card needs 13 ms for a frame with 1080 lines in HEVC instead of 25 to 44, and 8 ms for one with 720 lines instead of 18 to 43.

**Quick or clear.** Frames can overtake each other and get lost, and lost ones are sent again automatically. While people are talking to each other, the viewer puts the frames in order and shows the latest one immediately, even if that isn't perfectly smooth on a bad connection. If nobody is talking, nobody notices if everything arrives a moment later. Then it's delayed by as much as some of the last frames were late, up to two seconds ([`calm.rs`](../crates/lanlah-engine/src/shows/calm.rs)). The person sharing is told about this, so large frames can take their time and less capacity has to stay free. This is one minute in the simulated network:

| Connection | Right away | A second later |
|---|---|---|
| 2 Mbit/s, 2 % loss | 1.5 Mbit/s, freezes 166 times for 12.8 s | 1.6 Mbit/s, never |
| 5 Mbit/s, 2 % loss | 3.8 Mbit/s, freezes 213 times for 15.5 s | 4.2 Mbit/s, never |
| 5 Mbit/s, unstable Wi-Fi | 2.7 Mbit/s, freezes 100 times for 10.0 s | 3.6 Mbit/s, once for 0.1 s |

A good connection doesn't add any delay. The delay changes by a tenth of a second per second, so nobody notices, and twice as fast as soon as someone starts talking. A raised hand counts as well: in a class, an answer comes next, and nobody should be late for that. The sound of the screen and the voice of the person sharing are delayed too. The jitter buffer makes them slightly slower or faster for that. Rain and applause can't be stretched, so pauses get longer, and if that isn't enough, there's one soft gap ([`rests.rs`](../crates/lanlah-audio/src/rests.rs)). The person sharing can recommend quick or clear, and every viewer decides for themselves.

An encoder could use that time to look ahead. With 16 frames, this gains about half a decibel, but the mode for it takes five to eight times as long: up to 180 ms for a frame with 720 lines, where only 33 are available. So LANlah doesn't do it.

When a frame has been missing for longer than it takes to send it again, the viewer asks for one that doesn't depend on it.

**Cheap recovery.** A keyframe is large, and everyone gets it, even if only one viewer missed something. So the encoder remembers some frames from the last three seconds ([`references.rs`](../crates/lanlah-video/src/av1/references.rs)). A viewer who missed something reports which of them they still have, and [`director.rs`](../crates/lanlah-net/src/flow/director.rs) picks one that all affected viewers have. The next frame is predicted from that one:

| | A keyframe | A frame based on an older one |
|---|---|---|
| Typing | 67 kB | 0.2 kB |
| A slowly moving landscape | 10 kB | 0.3 to 0.7 kB |
| A sandstorm at 1 Mbit/s | 12 kB | 4 kB |
| A sandstorm at 8 Mbit/s | 137 kB | 24 kB |

Only text that has moved in the meantime starts from scratch, because that's just as small then, and sharper. While nothing at all gets through to a viewer, nothing is encoded for them. So a laptop that goes to sleep while watching doesn't cost the others anything.

The processor does this, and so does the graphics card on Linux, because Vulkan lets LANlah choose which older frame the next one builds on ([`shelf.rs`](../crates/lanlah-video/src/vulkan/shelf.rs)). On Windows, cards from NVIDIA and AMD do it too. They say with every frame what they've really kept, and only that counts. All others still use keyframes: through Windows, few encoders can go back to an older frame, and on a Mac, only a mode that drops frames as soon as bits are scarce can do it.

**Sound** is only recorded while someone is listening to it. For a window, it's the sound of its program. For a screen, it's everything except LANlah, so nobody hears their own voice come back.

**Bad data from others.** Decoders work on data from other people. A panic inside one ends the video and not the program ([`lanlah-shield`](../crates/lanlah-shield)). Everywhere else, a panic does end the program, because after one nobody knows what's still true. The AV1 decoder is [rav1d](https://github.com/memorysafety/rav1d), which is dav1d in Rust.

**Several windows.** When a new frame arrives, only the windows that have changed are redrawn ([`easel.rs`](../crates/lanlah-app/src/ui/easel.rs)), and each of them gets its turn, even if drawing one takes long ([`turns.rs`](../crates/lanlah-app/src/render/turns.rs)).

### When one upload isn't enough

A home connection can send good video to two or three people. If there are more, the viewers help, and it works like a torrent: every frame is cut into pieces, each viewer gets a different one and passes it on to all the others.

```
             ┌─► piece 1 ─► Bob ───► Carol, Dan
Anna ─► cut ─┼─► piece 2 ─► Carol ─► Bob, Dan
             └─► piece 3 ─► Dan ───► Bob, Carol
```

So a frame is uploaded about once by the person sharing, no matter how many people are watching, and it never passes through more than one other person. As long as upload speed is the bottleneck, [no other scheme is faster](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/tr-2008-47.pdf).

A torrent can wait, but live video can't. So LANlah never experiments with frames:

1. **Measure first.** A small block of data goes to several people at the same moment ([`probe.rs`](../crates/lanlah-net/src/flow/probe.rs)). How much longer it takes than a single packet shows what the connection can carry. The answer is there after a sixth of a second, and a voice call next to it hardly notices. This is repeated now and then, and soon if things start waiting although they should fit ([`upload.rs`](../crates/lanlah-net/src/flow/upload.rs)). If the result is suddenly much smaller, something may have been in the way, so it only counts after a second measurement.
2. **One pace.** Every connection finds out for itself how much it can send. If several of them have something large at the same moment, together they create a queue anyway. Once it's clear what the uplink can carry, they all share a pace slightly below that, and whatever has waited longest goes first ([`pacer.rs`](../crates/lanlah-net/src/flow/pacer.rs)). Then there's no queue, and voice needs the same 20 ms no matter what else is being sent.
3. **Everyone does what they can.** The size of a piece depends on the viewer's upload, so that all pieces are done at the same time ([`crew.rs`](../crates/lanlah-net/src/flow/crew.rs)). Viewers who could contribute much less than the others don't have to. If all of them together can't pass on everything, the rest goes straight to everyone.
4. **One extra piece.** A spare piece goes to the viewers with the best connections: all the others XORed together. It can replace any of them, so nobody notices when someone leaves in the middle.
5. **Viewers who can't keep up get a break,** and whatever got stuck there takes another route.

People in the same building always get whole frames, because they don't need the upload. So do people with a version older than 0.7.0, or without a connection to another viewer. Nobody can change what they pass on, because every piece [is signed](protocol.md#pieces). What you share yourself goes before what you pass on, and anyone who doesn't want to help can turn it off and still gets everything.

This is how much of a 12.5 Mbit/s stream arrives in the simulated network, in homes that can upload 20 Mbit/s and download 50:

| Viewers | Straight to everyone | Passed on |
|---|---|---|
| 2 people | 6.8 Mbit/s | 11.0 Mbit/s |
| 4 people | 3.9 Mbit/s | 10.7 Mbit/s |
| 6 people | 3.5 Mbit/s | 11.2 Mbit/s |
| 10 people | 2.3 Mbit/s | 11.8 Mbit/s |
| 20 people | 0.8 Mbit/s | 9.5 Mbit/s |

Half of the frames are then at most 50 to 100 ms late, instead of 30 to 40. `cargo test -p lanlah-net flow::tests::crew -- --show-output` prints this, and what happens with weak, distant and wireless connections, or when someone disappears.

It works with real clients too. In [a test call](../scripts/meeting.py) with six viewers in homes like these, everyone gets 2.2 Mbit/s without help, and 10.8 when they help each other. Voice arrives equally early in both cases, and when one of their computers is switched off in the middle, nobody else's video ever freezes for more than 120 ms.

## Files

```
 hash ─► listing ─► plan ─┬─► ask Maya for parts 0 to 15 ──┐
                    ▲     └─► ask Omar for parts 40 to 55 ─┼─► correct? ─► write in place
                    └───────── who has what ◄──────────────┘
```

A file is identified by its content, not by its name. [`pack.rs`](../crates/lanlah-files/src/pack.rs) reads it with several threads at once and records the hash of every part. The receiver checks each part as soon as it arrives, writes it to its place, and can pass it on right away ([`stock.rs`](../crates/lanlah-files/src/stock.rs)). A file has a different name until it's complete, so nobody opens half of one.

- **Who to ask for what** is decided by [`plan.rs`](../crates/lanlah-engine/src/depot/plan.rs). People who have the whole file are asked for the parts nobody else has yet, everyone starts at a different place, and if an answer takes too long, someone else helps out.
- **What moves between whom** is recorded in a [ledger](../crates/lanlah-engine/src/depot/ledger.rs) for each file. While someone has its details open, the engine reads it four times a second and asks the others how much they have.
- **Single files from a folder.** To look inside a folder, only the listing is downloaded ([`actor/inside.rs`](../crates/lanlah-engine/src/actor/inside.rs)). Files that aren't wanted are treated as if they were already here, so nobody is ever asked for them. You can change the selection during the download: parts that are being written are finished, everything that's no longer wanted is deleted, and it continues. To others, these parts look like any others, so this works with older versions too.
- **Your own files are safe.** If a file is complete and something else already has its name, that one is renamed, unless the new file contains everything that's in it. After a power cut, files can be too short or full of zeros, and nobody needs those.
- **Resuming after a restart** needs a record of which parts have arrived. It's written every 15 seconds, after making sure that they really are on the disk. When LANlah quits, it's written at once, because a busy disk can take longer than there's time. If something turns out to be missing after all, that's noticed at the end, when the whole file is checked once more.
- **Who gets what** is decided again for every single request, by the part that knows the history: only members, only what was sent while they were in the group, and large files only if the sender allows it ([`actor/files.rs`](../crates/lanlah-engine/src/actor/files.rs)).
- **Files that LANlah stores by itself** are in numbered folders under their real names, so you can find them without LANlah too ([`rack.rs`](../crates/lanlah-engine/src/depot/rack.rs)). Files you've saved somewhere stay there until you delete them.
- **Names from other systems** are adjusted: `aux.txt`, `a:b`, two names that differ only in upper and lower case, or one that's far too long ([`names.rs`](../crates/lanlah-files/src/names.rs)).
- Received files are marked as coming from someone else, so the system asks before it starts a program.

Files never get in the way of voice, because they go through the same [queue](#voice) and come last there.

**Pictures** are opened on a separate thread, no larger than they're shown and the right way up ([`open.rs`](../crates/lanlah-pictures/src/open.rs)). They come from other people, so none of the decoders is written in C, their memory is limited, and one that panics doesn't take LANlah down with it. JPEG, PNG, GIF, WebP, BMP, TIFF, ICO and QOI use [image](https://github.com/image-rs/image), AVIF uses [rav1d](https://github.com/memorysafety/rav1d), and JPEG XL uses [jxl-rs](https://github.com/libjxl/jxl-rs), the same decoder that browsers use.

## Videos

```
 parts that arrive ─► demand ─► projector ─► pictures ─► window
        ▲                │      (a process   sound ────► speakers
        └── which parts ─┘       of its own)
            are needed
```

**A video is a file,** and its [parts](#files) can come in any order, from everyone who has them at the same time. So watching one only means asking for the right parts: first the ones the player is waiting for, then the next 30 seconds ([`demand.rs`](../crates/lanlah-engine/src/depot/demand.rs)). If you jump somewhere else, everything that's no longer needed is called off. Whatever has arrived is stored like a file of which you only want some parts, so **Download** gets the rest, and nothing comes twice.

**FFmpeg plays it.** Nothing else knows as many formats as [FFmpeg](https://ffmpeg.org), and it's fast: on one thread, it decodes 120 frames of H.264 in 1080p per second, while decoders written in Rust manage 32 to 36. LANlah contains the parts of it that it needs, under the LGPL and compiled from source ([`vendor/ffmpeg`](../vendor/ffmpeg/README.md)). Only AV1 is decoded by [rav1d](https://github.com/memorysafety/rav1d) if the graphics card can't do it.

**In a process of its own.** FFmpeg is written in C, and videos come from other people. So LANlah starts itself once more to open one ([`booth.rs`](../crates/lanlah-films/src/booth.rs)). That process gets bytes and returns pictures and sound ([`projector.rs`](../crates/lanlah-films/src/projector.rs)). If a damaged video or a driver crashes it, LANlah says so, and everything else goes on.

**Behind walls.** Two pipes are all that this process needs, so it gets nothing else: no files of the user, no network and no other programs ([`walls.rs`](../crates/lanlah-films/src/walls.rs)). If someone breaks into FFmpeg with a prepared video, that's where it ends.

| | Files | Network and other programs |
|---|---|---|
| Windows | An app container without a single permission, like those of apps from the store | The same one, in a job for one process |
| macOS | The sandbox of the system | The same one |
| Linux | Landlock, since kernel 5.13 | A seccomp filter |

On Linux and macOS, the process builds these walls around itself before it hears about the video. Windows can only do that for a process that is just being started. It also wants an entry in its list of containers then, with a folder. So LANlah creates both, starts the process, and deletes them again: nothing stays on the computer. The graphics card works behind all of them. If one isn't possible, for example with an old kernel or because a company doesn't allow it, videos play anyway, and the log says what's missing. In the tests, somebody sits behind the walls and tries to read, write, connect and start something.

**The graphics card helps where it can** ([`card.c`](../crates/lanlah-films/native/card.c)). For five seconds of video in 1080p with 60 frames per second, the processor works 2.6 to 3.2 seconds on its own, and 0.3 to 0.6 seconds with the help of an Intel UHD 630. Getting the frames back from the card is the slow part, so on Windows the card also scales them to the size in which they're seen. That doubles the speed with 4K. It's always the system's default card, because waking the large one of a laptop takes 0.7 seconds. If a card refuses a format or breaks, the processor goes on from the last keyframe. On Linux, this is off at first, because it has been tried with too few drivers. On Macs, VP9 stays with the processor, because VideoToolbox takes two seconds to begin with it. Wherever the tests run, they compare every graphics card with the processor, frame by frame, including the Macs at GitHub.

**HDR without the glare.** Many phones record in HDR. There, a sheet of paper is as bright as anywhere else, but the sun can be fifty times brighter, and an ordinary screen has nothing left for it. FFmpeg would show everything that's brighter than paper as white, so a bright sky loses its clouds. LANlah measures every frame, follows its brightness slowly as long as it's the same scene, and moves the bright parts closer together, with a formula that FFmpeg has from [libplacebo](https://libplacebo.org). What isn't brighter than paper stays as it is, unless there's something in the picture that needs the room. FFmpeg needs 12.6 ms to do that to a frame with 1080 lines, because it turns every pixel into red, green and blue and back. LANlah has a table for the brightness and the tints as they are in the video, and only makes those parts of it that a frame needs ([`glare.c`](../crates/lanlah-films/native/glare.c)). That takes 2.5 ms, including the measurement. A 4K video from a phone reaches 99 frames per second in full screen that way instead of 48.

**A gap behind every row.** FFmpeg changes colours and sizes in blocks. On ARM processors, a block at the end of a row can go a few pixels beyond it, and with several threads, that's the start of a row that somebody else has just finished. You'd see a few dots flicker on the left edge. So if the length of a row isn't a multiple of 64, the frame is painted somewhere with a gap behind every row first, and then copied (`make_room` in [`film.c`](../crates/lanlah-films/native/film.c)).

**Sound sets the pace.** You can hear it when sound is stretched, but nobody sees that a picture is a few milliseconds early. So the clock of a video follows what the speakers have played ([`clock.rs`](../crates/lanlah-films/src/clock.rs)), and every picture is shown when it's its turn ([`film.rs`](../crates/lanlah-films/src/film.rs)). If something is missing, both wait.

**Jumping around.** A video can only begin at a keyframe, and those are often many seconds apart. While you drag along the line, you see the closest one right away. When you let go, LANlah decodes from the keyframe before that place up to the exact picture. Some formats have no list of their keyframes. There, it goes a little back from that place, and further if that wasn't enough.

**Everyone gets a trailer.** While the sender's computer calculates the hashes of a video, it also looks at up to 100 places in it, for four seconds at most ([`films.rs`](../crates/lanlah-engine/src/films.rs)). That results in a small file with one large picture and many small ones, about 100 kB, which everyone gets along with the message. So you can look through a video before any of it has arrived.

**Cutting copies,** it doesn't encode. That takes seconds even for a long video, and nothing gets worse. But a part can only begin with a keyframe, and the index of many files says when that is decoded and not when it's shown, which can be several frames later. So LANlah goes by the picture it has really shown to you, and a test checks for every format that this is the first one of the part. The result is a file of its own, MP4 if possible and otherwise MKV, with its index at the front ([`cut.c`](../crates/lanlah-films/native/cut.c)).

## Startup

Many people let LANlah start with their computer, when none of it is in memory yet. So everything that takes time happens in parallel, or later, or not at all:

- **The graphics card** is opened in the background as soon as the settings are known, while the engine starts and the window is being created ([`stage.rs`](../crates/lanlah-app/src/render/stage.rs)). If it doesn't fit the window, it's opened again.
- **Other graphics cards stay asleep.** With Direct3D, wgpu opens all of them to choose one. In a laptop, that wakes the large card just so that LANlah can draw with the small one, and takes 0.3 to 0.9 seconds. LANlah asks Windows which one saves power, which works without opening any, and only lets wgpu see that one ([`direct3d.rs`](../crates/lanlah-app/src/render/direct3d.rs)).
- **Shaders are compiled before the release.** The compiler that comes with Windows needed 0.2 seconds for them at every start. [`direct3d.bin`](../assets/shaders/direct3d.bin) contains all the results, indexed by the hash of their source. If one is missing, it's compiled as before, but a test and the tour through all screens will notice.
- **System fonts** are loaded in the background when a text has a letter that none of LANlah's own fonts has ([`fonts.rs`](../crates/lanlah-app/src/ui/fonts.rs)). That text stays hidden for up to half a second, because its letters are about to arrive. After that, it's shown without them. Once the fonts are there, all text is laid out again. The interface itself never needs them, and the tour notices if it does.

iced and wgpu have no option for the last three, so two of the crates below them are copies with a small change. [`vendor`](../vendor/README.md) explains what they are, and GitHub compares them with the originals.

All of this also applies when the last window was closed and you open it again with the tray icon, because iced releases the graphics card along with the window.

| Seconds until the first frame | 0.6.0 | 0.7.0 |
|---|---|---|
| Laptop with an Intel and an NVIDIA graphics card, everything in memory | 0.69 | 0.10 |
| The same, a program that has never run there before | 1.2 to 1.5 | 0.14 to 0.29 |
| The same, only the window, opened with the tray icon | 0.89 | 0.03 |
| Windows on GitHub, everything in memory | 0.19 to 0.32 | 0.09 to 0.11 |
| Windows on GitHub, nothing in memory | 2.6 to 4.4 | 2.1 to 3.8 |
| macOS on GitHub, nothing in memory | 3.3 to 3.9 | 2.7 |
| Linux on GitHub, nothing in memory | 0.57 to 0.65 | 0.46 to 0.51 |

When nothing is in memory, the disk decides, and the disks of GitHub's computers are somewhere else on their network. What's left is the system loading its own libraries, and our program. Two more things were tried and dropped, because they were slower as often as they were faster: reading the whole program ahead of time, and loading libraries only when they're needed.

The log shows how long each step took, counted from the first line of `main`: `the engine runs`, `everything is open`, `drawing the window`, and `the first picture is there`.

## The window

LANlah uses [iced](https://iced.rs), which draws on the graphics card and only when something changes. What iced doesn't have is in [`ui`](../crates/lanlah-app/src/ui):

- text fields and selectable text that can mix Arabic and English, with the caret in the right place ([`field.rs`](../crates/lanlah-app/src/ui/field.rs), [`shaped.rs`](../crates/lanlah-app/src/ui/shaped.rs))
- mirrored layouts ([`row.rs`](../crates/lanlah-app/src/ui/row.rs))
- a list that keeps its place while messages arrive above and below ([`list.rs`](../crates/lanlah-app/src/ui/list.rs))
- pictures that open in the background, fade in over a preview of their colours, and are unloaded when nobody looks at them anymore ([`print.rs`](../crates/lanlah-app/src/ui/print.rs), [`gallery.rs`](../crates/lanlah-app/src/ui/gallery.rs))
- the line and everything attached to it ([`switchboard.rs`](../crates/lanlah-app/src/ui/switchboard.rs), [`wire.rs`](../crates/lanlah-app/src/ui/wire.rs)), when it breaks ([`bond.rs`](../crates/lanlah-app/src/ui/bond.rs)), what can be done with the dots on it ([`beads.rs`](../crates/lanlah-app/src/ui/beads.rs)), and the hints ([`hint.rs`](../crates/lanlah-app/src/ui/hint.rs))
- opening exactly the graphics card the user has chosen ([`render.rs`](../crates/lanlah-app/src/render.rs))

A speaker's volume changes twenty times a second. This doesn't go through the application. The thread that receives it stores it, and everything that swings with the voice reads it when the next frame is drawn ([`loudness.rs`](../crates/lanlah-app/src/ui/loudness.rs)).

**Before there's a window,** there's the logo, on Windows. A large graphics card can take up to a second and a half to wake up, and without it nothing can draw the window. So the first thing LANlah does is to start a thread that paints the logo with the processor ([`splash.rs`](../crates/lanlah-app/src/splash.rs)). It's on the screen 30 ms after the program was launched. All it needs are four shapes ([`paint.rs`](../crates/lanlah-app/src/splash/paint.rs)), and where they are depends only on the time ([`run.rs`](../crates/lanlah-app/src/splash/run.rs)), so a slow computer shows fewer pictures of the same movement. A picture takes less than 2 ms. The system shows it as a window that can't be pressed or focused and that no list of windows knows ([`float.rs`](../crates/lanlah-desktop/src/float.rs)).

Meanwhile, the real window opens under a veil: for Windows it's there and has the focus, but nobody sees it empty. As soon as the window has its first picture and the ball has drawn the logo once, which takes a second, the plate of the logo opens until it's exactly as large as the window, the veil is lifted, and the ball lands where the entrance below begins. The two threads only exchange a few facts behind a lock, and nobody touches a window while holding it. Windows asks the thread of the window about that, and both would wait for each other forever. Whatever goes wrong, the veil is gone when the thread ends. A window that comes back from the tray gets the logo only if it needs more than 0.2 seconds.

macOS lets the icon in the Dock jump until there's a window. Desktops on Linux show it with the pointer, and LANlah tells them when it's there ([`activation.rs`](../crates/lanlah-desktop/src/activation.rs)).

**When somebody closes the window,** it leaves the screen first, and everything else happens afterwards. With a large graphics card, cleaning up took 56 to 86 ms, and much longer on a busy computer. Now it's gone after 1 to 4 ms.

**When LANlah starts,** its window is empty, and one line draws everything else ([`opening.rs`](../crates/lanlah-app/src/ui/opening.rs)). Nothing waits for that. The whole window is laid out, clickable and listening to the keyboard from the first frame. It's just drawn somewhere else for a while. Where that is depends on how long ago the pen passed it, so the whole state is a single number: the time. If there's no line in a window that could draw it, everything appears at once.

**Anything that closes** leaves its last picture behind. LANlah's renderer wraps the one from iced, so it can remember how a menu was drawn, and draw it again after it's gone ([`afterimage.rs`](../crates/lanlah-app/src/render/afterimage.rs)). Nothing in the application's state has to know about it.

**Empty layers** never reach iced. Version 0.14 can put something into an empty layer below it that's clipped differently, and then half of it is missing. This has been fixed in iced but not released yet. So a layer only starts with the first thing that's drawn in it ([`render.rs`](../crates/lanlah-app/src/render.rs)).

**Colours** are mixed again for every frame while they change ([`theme.rs`](../crates/lanlah-app/src/ui/theme.rs)). The line keeps its old colour for a moment and then remembers how far each new one has climbed, so if you try them all, you see one follow the other.

[`app`](../crates/lanlah-app/src/app) holds the state and is the only place that changes it. [`view`](../crates/lanlah-app/src/view) turns it into widgets and changes nothing.

**People with the same letter or the same name** are told apart by something that everyone has to agree on without talking about it ([`twins.rs`](../crates/lanlah-app/src/app/twins.rs)). So it only depends on what's the same everywhere: the names, and the order in which people came. The chain of a group never forgets who was added when, so the store can list everyone who has ever been a member, in that order. Names are compared without upper and lower case and without Arabic vowel marks, like in a search. In the list of everyone this computer knows, the largest group comes first, so the numbers of a class are the same there.

**In a large call,** there isn't room for everyone on the line ([`front.rs`](../crates/lanlah-app/src/app/front.rs)). Once there's less than 70 pixels for each of them, only those who matter most stand there, in this order: the user, whoever shares a screen, whoever was heard in the last 20 seconds, raised hands, whoever may talk where not everyone does, whoever leads the group, and whoever has talked before. Someone new takes the place of a person who matters less, and all others stay where they are. How loud people are changes many times a second, and the window usually only draws it. So the thread that receives it knows who can't be seen, and only tells the application when one of them begins to talk.

**The telly** next to whoever shares a screen grows out of the line, and the line has to move for it ([`telly.rs`](../crates/lanlah-app/src/ui/telly.rs)). It only says how long it has been there. The row of people turns that into waves ([`ripple.rs`](../crates/lanlah-app/src/ui/ripple.rs)), lifts everyone they pass, and hands them on to whoever draws the line. Where the telly stands is worked out once for every letter, from a picture of its ink: as far inside as possible, but it may not hide more than a twentieth of it. Its reels turn 24 times a second while the window is in front, which takes about 3 % of a single processor core, and stand still otherwise.

A conversation can be exported as a web page, Markdown or JSON ([`transcript.rs`](../crates/lanlah-app/src/transcript.rs)). It's read in small pieces over its own database connection, so neither the window nor the engine has to wait, and the memory it needs doesn't depend on how long the conversation is. Its content comes from other people, so the page has no scripts and forbids them too, and links only lead to websites or email addresses. JPEG XL isn't supported by every browser, so those pictures become PNG.

LANlah learns about new versions from what others say when they connect. Unless the user switches that off, it also asks GitHub for the address of the latest release at every start and once a day. It contacts nothing else on the internet by itself ([`releases.rs`](../crates/lanlah-app/src/releases.rs)). That's a single request without any content, the certificate is checked against the system's trust store, and only three numbers of the answer are read. If there's a newer version, a popup shows what's new in it and offers to install it, but not during a call, in fullscreen or while something is being written. On Windows, LANlah then fetches the kind of package it was installed with, compares it with `SHA256SUMS.txt` of the release, and ends. A copy of the program has waited for that: it runs the installer without questions, or unpacks the portable archive, and starts LANlah again ([`update.rs`](../crates/lanlah-app/src/app/update.rs), [`replace.rs`](../crates/lanlah-app/src/replace.rs)). On Linux and macOS, a program can be replaced while it runs, so nobody has to leave a call: LANlah asks `rpm` or `dpkg` what it was installed with, lets `dnf`, `zypper` or `apt-get` install the new package through `pkexec`, or puts the new AppImage or app bundle in the place of the old one, and then only opens itself again ([`swap.rs`](../crates/lanlah-app/src/swap.rs)). On systems that are one whole, such as Bazzite and Silverblue, the package is a layer. LANlah starts itself once more through `pkexec`, so there's only one password to type, replaces the layer with `rpm-ostree install --uninstall=lanlah`, and puts it into the running system with `rpm-ostree apply-live`. Such systems also fetch their own updates in the background, and that command would take them along. So LANlah first looks at the list of everything that would change. If anything but itself is in it, the new version waits for the next start of the computer. A virtual machine with Fedora CoreOS goes through all of that before every release ([`try-layer.sh`](../packaging/linux/try-layer.sh)). If it was installed in any other way, it opens the page of the release.

Every text is declared once with its English and Arabic version in [`i18n.rs`](../crates/lanlah-app/src/ui/i18n.rs), so a missing translation doesn't compile.

**A list of a million files** is sorted once in the background, which takes about a second, and searched there too, in 0.2 seconds. A selection is one bit per file, so selecting all of them takes a tenth of a millisecond. The window only creates the rows you can see ([`rows.rs`](../crates/lanlah-app/src/ui/rows.rs)).

## Plugins

[Plugins for LANlah](plugins.md) explains what plugins can do. This is how they work.

**One file for every computer.** A plugin is a [WebAssembly component](https://component-model.bytecodealliance.org). It can't reach anything outside its own memory, so there's nothing to block. It only has what LANlah gives it, call by call. [Wasmtime](https://wasmtime.dev) compiles it for the processor when it starts for the first time. The result is stored next to the plugin with its hash, so this only happens once. [`sandbox.rs`](../crates/lanlah-plugins/src/sandbox.rs) takes care of the two things that are left:

- **Time.** Every call has a time limit, and a small thread checks it every 10 ms. Time spent waiting for something doesn't count. While no plugin is running, that thread sleeps.
- **Memory.** The limit is in `plugin.toml`, where the user can see it. A plugin that asks for more doesn't get it.

LANlah brings its own part of WASI ([`wasi.rs`](../crates/lanlah-plugins/src/wasi.rs)): the time, random numbers and somewhere to write output, because the standard libraries of many languages don't start without them. Everything else is missing on purpose, and there are no files.

**Separate threads.** All plugins live in a [`House`](../crates/lanlah-plugins/src/house.rs), which has its own thread and a copy of what the engine knows. Every plugin has a thread as well. So the window and the engine never wait for a plugin, with one exception: a plugin that filters messages before they're sent or shown has 200 ms to do it. Without any plugins, this is just one sleeping thread, and none of the sandbox is loaded.

**What it costs.** Without plugins, LANlah opens as fast as the version before, and needs as much memory. Only its packages are 4 to 6 MB larger. Dice is compiled once, in 27 ms, and then needs 6 MB. All nine plugins of the project together need 32 MB. Nothing waits for them when LANlah starts, and they don't use the processor while nothing is happening.

**Two ways in, one list.** Plugins call functions, and other programs send JSON. [`calls.rs`](../crates/lanlah-plugins/src/calls.rs) defines once for both what's available, and a [`Visitor`](../crates/lanlah-plugins/src/visitor.rs) carries it out, after checking what the user has allowed. A test compares that list with the interface in [`wit`](../crates/lanlah-plugins/wit) and with the documentation.

**Voice** is processed a hundred times a second and must never be late. So a noise model has its own instance in the thread that handles all voice, without access to anything else, and nobody waits for it: if it takes too long, LANlah's own model replaces it in the middle of the sentence. RNNoise as a plugin takes 0.14 ms for every 10 ms.

**Cards** have to look the same for everyone, although there's no authority that says who's right. The engine only stores them, and puts what people have done with them into one order. See [the protocol](protocol.md#plugins).

**Colours, fonts, sounds and languages** are just files, and they're checked before anyone can add them. A font is opened in isolation first, because a broken one would otherwise take everything down.

**Testing a plugin** ([`trial.rs`](../crates/lanlah-plugins/src/trial.rs)) needs no window and no people. The same `House` is connected to a simulated engine that records what it's asked for. Then everything is pressed once, and a whole day passes in a second.

**The public list** is a [separate repository](https://github.com/Alyaqdhans/LANlah-plugins). GitHub builds every plugin in it from source on a machine without any secrets, tests it on a second one, and signs it on a third. LANlah only trusts what has this signature, so it doesn't matter where a list comes from. The scores are worked out by [a short script](https://github.com/Alyaqdhans/LANlah-plugins/blob/main/tools/rate.py) that anyone can run again.

## The desktop

You can close the window while everything else keeps going, so the application doesn't depend on it: iced runs as a daemon, and [`desktop.rs`](../crates/lanlah-app/src/app/desktop.rs) opens and closes windows as they're needed. Everything else that a desktop offers is in [`lanlah-desktop`](../crates/lanlah-desktop), which knows nothing about conversations or calls:

| | Windows | macOS | Linux |
|---|---|---|---|
| Tray icon | The notification area, with a hidden window of its own | `NSStatusItem` | StatusNotifierItem over D-Bus |
| Notifications | Toasts, for a program registered in the registry | `UNUserNotificationCenter` | The Desktop Notifications Specification |
| Starting with the computer | The `Run` key, and what the task manager says about it | A list in `LaunchAgents` | An entry in `autostart` |
| A second start | Knocks on a named pipe | Knocks on a socket | Knocks on a socket, with the token that Wayland wants |
| Light or dark | The window knows | The window knows | The settings portal |
| Shutting down | `WM_ENDSESSION` | The question from the Dock, or a signal | A signal |

**Shutting down.** When the user signs out or an installer needs the files, Windows gives a program a few seconds. LANlah uses them to say goodbye to everyone and to save everything ([`curfew.rs`](../crates/lanlah-desktop/src/curfew.rs)). It also says how it wants to be started again. That way the setup and the MSI package can replace a running LANlah, and it comes back as it was, without a restart of the computer. This is what the [Restart Manager](https://learn.microsoft.com/windows/win32/rstmgr/guidelines-for-applications) of Windows is for. If a virus scanner has one of the files open at that moment, Windows would ask for a restart, or do it without asking when nobody sees the installation. Neither the setup nor the package allows that: the file is replaced with the next start of the computer. An uninstaller runs `lanlah --unregister` to undo what the system was told, or `lanlah --remove-data` to delete everything. Windows also writes things down about programs by itself, such as whether they may show notifications, and never deletes them. LANlah does that when it leaves ([`traces.rs`](../crates/lanlah-desktop/src/traces.rs)).

**The two installers.** The setup is made with Inno Setup. Everyone can use it without being an administrator. The MSI package is made with WiX. Windows Installer draws its wizard itself and knows neither mirrored windows nor two languages in one package, so [`wizard.py`](../packaging/windows/wizard.py) writes every page twice, once for each direction. What can be chosen are features, because Windows Installer remembers those when LANlah is updated. The entry in the list of installed programs isn't the usual one of an MSI package: that one would uninstall LANlah without showing the wizard, so nobody would be asked about their data. [`try.ps1`](../packaging/windows/try.ps1) installs, updates, changes and removes both on GitHub, and presses its way through the wizard like a person.

**Deleting all data.** A program can't delete files it's still using, so LANlah starts itself again for this, and the second copy waits until the first one is gone ([`farewell.rs`](../crates/lanlah-engine/src/farewell.rs)). It only deletes files it knows by name, because the data can be in a folder the user has chosen, with other things in it. The identity goes last. If something gets in the way, they still have it and can try again.

**Drag and drop.** On Windows, macOS and X11, the windowing library reports files that are dragged over the window. On Wayland it doesn't yet. So LANlah listens for them itself there, on the window's connection but in a separate thread ([`carrying.rs`](../crates/lanlah-desktop/src/carrying.rs)). It only reads the names, and only after they've been dropped.

**Shortcuts.** A shortcut has to work while a game is in the foreground, and the game has to receive the key too. So LANlah doesn't ask for messages about pressed keys. Instead, it asks the system every 15 ms whether the keys the user has chosen are held down ([`watch.rs`](../crates/lanlah-keys/src/watch.rs)). It never looks at any other key. On Wayland, no program is allowed to do that. There, the desktop listens for them once the user has agreed ([`portal.rs`](../crates/lanlah-keys/src/portal.rs)).

## Tests

- Unit tests next to the code, and property tests for everything that has to hold for any input.
- Complete clients that talk to each other over the loopback interface. Their microphones only exist in memory: each of them hums its own tone, and the test listens for who can be heard. The screens they share are simulated dunes, with a number in the corner that shows which frame has arrived.
- A simulated network for everything about congestion.
- [`meeting.py`](../scripts/meeting.py) runs calls between real clients on slow networks, on Linux and by hand. They talk, share a screen and send files at the same time. It can also hold a class of 40.
- [`tour.py`](../scripts/tour.py) starts the real application together with four simulated people, goes through every screen and takes pictures. It complains when a button has no room for its words, also in the smallest window. It runs on Windows, macOS and Linux for every change.
