# How LANlah works inside

LANlah is one program without a server. This page explains how it is put together. [The protocol](protocol.md) describes what goes over the network, [the design](design.md) why the window looks the way it does.

## Crates

| Crate | What it does | Knows about |
|---|---|---|
| [`lanlah-wire`](../crates/lanlah-wire) | Identifiers, keys, signed operations, control messages. No input or output at all | nothing |
| [`lanlah-store`](../crates/lanlah-store) | History, contacts and search in SQLite | wire |
| [`lanlah-net`](../crates/lanlah-net) | Finding people and one encrypted connection to each of them | wire, punctual |
| [`lanlah-hush`](../crates/lanlah-hush) | Removes everything from a recording that is not a voice | nothing |
| [`lanlah-keys`](../crates/lanlah-keys) | Keys that work whatever is in front | nothing |
| [`lanlah-audio`](../crates/lanlah-audio) | Records, cleans, encodes, repairs and plays voices, and the sound of what people show | shield, hush, keys, punctual |
| [`lanlah-video`](../crates/lanlah-video) | Captures, encodes and decodes what people show | shield, punctual |
| [`lanlah-files`](../crates/lanlah-files) | Cuts files into parts, checks them, and puts them together again | wire, punctual |
| [`lanlah-pictures`](../crates/lanlah-pictures) | Opens pictures of all kinds, and writes those that are pasted | shield |
| [`lanlah-seal`](../crates/lanlah-seal) | Files that only open with a password | nothing |
| [`lanlah-shield`](../crates/lanlah-shield) | Ends the program when something is wrong with it, except where a decoder stumbles over what somebody else has sent | nothing |
| [`lanlah-punctual`](../crates/lanlah-punctual) | Threads that have their turn in time, and timers that go off when they should | nothing |
| [`lanlah-engine`](../crates/lanlah-engine) | Everything LANlah does, without a window | all of the above |
| [`lanlah-plugins`](../crates/lanlah-plugins) | Runs what people add to LANlah, lets it do only what the user allows, and knows the public list | engine |
| [`lanlah-desktop`](../crates/lanlah-desktop) | What a desktop offers besides a window: the icon next to the clock, notifications, starting with the computer | nothing |
| [`lanlah-app`](../crates/lanlah-app) | The window | engine, plugins, desktop, keys |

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

**Who goes first.** A game or a compiler can keep every core busy, and then everybody has to wait for a turn. But whatever has to be on time takes next to no time, so nobody notices when it goes first. [`lanlah-punctual`](../crates/lanlah-punctual) asks the system for that:

| Turn | Who |
|---|---|
| First | Sound, which is needed every 10 ms: the devices, and the thread that cleans, encodes and plays it |
| Early | The network and the actor, while somebody talks, shows or watches something. Capturing and encoding with a graphics adapter, and watching |
| Usual | Everything else, for instance the window, large files, and encoding with the processor |
| Late | Reading a large file before it is sent |

Nobody needs special rights for that. On Linux, [RealtimeKit](https://github.com/heftig/rtkit) hands it out, which nearly every desktop has. This is what a meeting of three people with a show is like on a computer with 12 threads:

| Busy threads | Voices before | Voices now | Pictures before | Pictures now |
|---|---|---|---|---|
| none | 59 ms late | 59 ms | 30 a second | 30 |
| 12 | 0.2 to 0.3 s late, 90 % of them heard | 61 ms, all of them | 28 | 30 |
| 24 | 0.3 s late, 5 to 10 % heard | 57 ms, all of them | 9 | 30 |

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

**Votes** are operations like all others. [`votes.rs`](../crates/lanlah-store/src/votes.rs) counts them, and everybody who has the same operations comes to the same result.

**Who may do what.** A group can have roles, exceptions and things that need a vote, and there is nobody who watches over that. So everybody goes through all decisions in the same order and applies the same rules. [`charter.rs`](../crates/lanlah-store/src/charter.rs) knows what holds at some moment and who may decide what, and nothing about a database. [`govern.rs`](../crates/lanlah-store/src/govern.rs) goes through all decisions, one after the other, and [`judge.rs`](../crates/lanlah-store/src/judge.rs) says of everything else whether it counts. The difficult part is what several people do at the same moment without knowing about each other:

- Somebody who loses a power could pretend to have used it before. So every decision also says how much of everybody its author had seen, and what was done with that power and not seen does not count. If two people take something away from each other, the one who stands higher counts. That is found out from the top down: first what the highest decision undoes, then what the next one does without all of that, until nothing is in doubt any more.
- A decision can arrive late and stand before others that are here already. Then what comes after it is judged again, which can hide messages that were shown or bring back some that were hidden. What does not count is kept, marked as such, because the chain needs it and because it may count tomorrow.
- [Random groups](../crates/lanlah-store/src/tests/roles.rs) decide random things, their members hear of it in a random order, and everybody has to come to the same result in the end. Most of them hardly ever reach the cases that matter, so three of these tests begin right there: with somebody who loses a power, with votes, and with everything together.

Reading 600 decisions of a group takes 8 ms, once per start. After that, each new one is added to what is known.

Voices and shows leave nothing behind that could be judged later. There, the engine decides at the moment itself ([`rights.rs`](../crates/lanlah-engine/src/actor/rights.rs)): the way to somebody who may not hear is closed, and whatever comes from somebody who may not speak is thrown away. It looks again after every event that could change something, and at the moment at which something ends that was only allowed until then.

Messages take little room: people and conversations are numbers in the database, the header of an operation is spread over columns, and the index for searching does not contain the text. A short message takes about 360 bytes with everything around it.

## Voices that arrive on time

A voice is worth nothing when it comes late, and it has to share the network with pictures and files. Ordinary congestion control sends more and more until a queue somewhere on the way overflows. By then, everything behind it waits for a quarter of a second or more. LANlah avoids the queue instead:

- [`steady.rs`](../crates/lanlah-net/src/flow/steady.rs) measures how long packets wait on the way and keeps that at a few milliseconds. It finds out by itself what a connection can carry, notices when that changes, and holds its ground next to somebody who fills the queue.
- [`meter.rs`](../crates/lanlah-net/src/flow/meter.rs) hands everything large to the connection no faster than that, pictures before files. What has to wait waits in the computer, where a voice can overtake it.
- Several connections over the same uplink, or through the air of the same wireless network, see the same queue, so they share it without having to agree on anything.
- Files get a share that grows until even the quickest packets find a queue, because then it is there all the time. Behind a picture there is one for a moment, and files do not have to make way for that. While somebody shows something, a quarter of the usual queue is enough to make them slower. That way, they use most of what is free, a show keeps nearly everything that it had before, and voices come up to ten milliseconds later.

That is proven in [a simulated network](../crates/lanlah-net/src/flow/sim.rs) in which the real QUIC code runs over lines with a rate, a buffer, delay, loss and pauses. A minute passes in a moment. `cargo test -p lanlah-net flow -- --show-output` prints how everything went. Real clients prove it as well: [`meeting.py`](../scripts/meeting.py) gives each of them a network of its own that is as slow as that of a real home, and measures how late voices and pictures arrive, also while people send each other large files.

**When even a voice is too much.** Some connections cannot take 91 kbit/s. Whoever has one gets lighter sounds, and everybody else still gets good ones ([`conductor.rs`](../crates/lanlah-net/src/flow/conductor.rs)). There are four steps, from a full voice down to one of 12 kbit/s, and the sound of a show gives way before the voice does. Ten times a second, the conductor looks how long packets wait on the way to every listener and how many get lost. It does not matter on which side a connection is weak: a queue in front of somebody looks the same as one behind oneself. Whether something better fits again can only be found out by sending it. So one listener at a time gets the next better step, with every packet twice after a moment. If the queue grows, that ends at once, and every failure doubles the time until the next try, from 15 seconds up to eight minutes. If nothing helps, the trouble comes from somewhere else, and everybody gets the full voice back.

The sound itself is the work of one thread, in blocks of ten milliseconds:

```
microphone ─► echo, noise ─► is that a voice? ─► Opus ─► everybody else
                 ▲ hears what is played
speakers ◄─ limiter ◄─ sum ◄─ jitter buffer per person ◄─ everybody else
```

The parts are the ones browsers use, translated to Rust: [Sonora](https://github.com/dignifiedquire/sonora) for echo, noise and level, [NetEq](https://github.com/security-union/videocall-rs) as the jitter buffer, and [RNNoise](https://github.com/jneem/nnnoiseless) to tell voices from everything else. Another thread opens and closes devices, so switching the headset interrupts nobody. The functions the operating system calls only copy samples.

**Noise.** Whatever is not a voice is removed by [DPDFNet-2](https://github.com/ceva-ip/DPDFNet), a neural network by Ceva for 48 kHz. Engines for networks in general need more than 20 % of a processor core for it, because most of its parts are tiny and there are thousands of them in a second. [`lanlah-hush`](../crates/lanlah-hush) knows this one network and nothing else. It keeps every frequency together in memory, always works on 64 numbers at once with whatever the processor offers, and has 8 bits for each of the large weights ([`kernel.rs`](../crates/lanlah-hush/src/kernel.rs)), which nobody can hear or measure. That takes 0.8 ms for every 10 ms of sound on a Core i7-10750H. The network wants to know what comes next before it decides what belongs to a voice, which costs 50 ms. When a computer turns out to be too slow for it, RNNoise takes over. [`hush.py`](../scripts/hush.py) makes the file with the weights out of what Ceva publishes.

The sounds of LANlah are computed, not recorded: a plucked string, tuned to the maqam Hijaz ([`sounds.rs`](../crates/lanlah-audio/src/sounds.rs)).

## Showing something

Whoever shows a screen or a window sends its pictures straight to everybody who watches, as long as their line [is enough for that](#when-one-line-is-not-enough):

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
| Encoding games and films | Media Foundation, on the adapter that has the pictures if that can do it | VideoToolbox | The processor |
| Sound | The loopback of WASAPI, for some processes | ScreenCaptureKit | The protocol of PulseAudio, which PipeWire knows as well |

On Windows and macOS, a picture stays on the graphics adapter from the screen to the encoder. Some laptops have a second adapter whose encoder refuses to work, although a screen is connected to it. Then the pictures go to the other adapter, already in the size in which they are shown. That takes 3 to 5 ms, a lot less than the processor would need to encode them.

**Two kinds of pictures.** Letters and moving pictures need different things. AV1 on the processor has tools for repeating letters and few colours, and keeps the colour of every single pixel. For a game that would be far too much work, so the graphics adapter does it, in the newest format that everybody who watches can show: AV1, HEVC or H.264. [`mood.rs`](../crates/lanlah-video/src/mood.rs) notices what is shown and changes over. Whoever knows better decides in the settings that only one of both encodes.

**Who gets what.** Everybody gets the same pictures, because encoding is expensive. Ten times a second, [`director.rs`](../crates/lanlah-net/src/flow/director.rs) looks at what every connection has room for and tells the encoder how many bits there are. Whoever has a little less room than the others does without some pictures, and if somebody has far less, there is a second, lighter version, so that they do not spoil it for everybody. With few bits, letters stay sharp but move less often, and games stay fluent but get smaller ([`fidelity.rs`](../crates/lanlah-video/src/fidelity.rs)).

**How few is too few** depends on what is shown. In a storm of sand, the size makes no difference at all: 720 lines at 1 Mbit/s are within 0.1 dB of 360. But a film loses 1.7 dB when it gets a quarter smaller for no reason, and a calm scene needs a fraction of all that. So whoever encodes says how many bits a pixel needs before movement falls apart, and a show only gets smaller when there are fewer than that.

**Spare pictures.** Nothing builds on every second picture, so anybody can do without it. The encoders of graphics adapters always work like that, which costs them less than 0.2 dB, and AV1 on the processor does as soon as somebody needs it. If a spare picture would have to wait for somebody, they do not get it. The others neither wait nor get less because of that, and what they get themselves stays just as sharp. This is what two viewers get when one of them has a slow way down, in the simulated network:

| Line of the second viewer | Before, both | With spare pictures, the first | The second |
|---|---|---|---|
| 6 Mbit/s | 4.7 Mbit/s | 6.1 Mbit/s | 5.3 Mbit/s, 47 of 60 pictures |
| 10 Mbit/s | 7.2 Mbit/s | 9.8 Mbit/s | 8.8 Mbit/s, 50 of 60 pictures |
| 13 Mbit/s | 8.8 Mbit/s | 12.3 Mbit/s | 11.0 Mbit/s, 50 of 60 pictures |

Whoever hands a show on does the same for the next one, and a computer that does not decode fast enough leaves out spare ones as well.

**A slow line needs its time.** A page of text has 60 kB, which takes a second at 0.5 Mbit/s. So a show for somebody far away begins with few bits, until it is known how many there are. What somebody needs before anything else is never given up because it is late: whatever took its place would be late as well, and nothing would ever arrive. If too much piles up behind it, they do not get anything else until it is there ([`place.rs`](../crates/lanlah-net/src/flow/place.rs)). Only what was made for a much better line is made once more, because it is a lot smaller then. So there is a picture every three seconds even at 0.15 Mbit/s next to a voice, and nearly six a second at 0.4. As long as somebody is stuck, the others do not wait for them.

**Nobody goes back and forth.** Every large picture leaves less room for the ones after it, so a shortage of half a second means nothing. Only when there is too little on average for a while, or far too little for a moment, do pictures get smaller. What did not last is tried again later and later. AV1 on the processor can build on pictures of another size, so it does not even begin anew for that: the first picture in another size takes 0.3 to 4 kB.

**Nothing stands still while it changes.** Another size or another kind of picture needs another encoder. On a graphics adapter, that takes a fifth of a second to get ready, and seconds while other programs use the whole computer. So a thread of its own makes it and shows it a first picture, and the last one goes on until then ([`studio.rs`](../crates/lanlah-video/src/studio.rs)). The very first one also has to load a driver, which begins as soon as somebody opens the list of what can be shown. A change takes 70 ms now, where a show stood still for 260. With all 12 threads of a computer busy, that used to be 1.5 to 1.9 seconds, and now nobody notices anything.

**A new page is sharp at once.** When something entirely new is shown, an encoder has nothing to build on and far too few bits. It makes a very coarse picture and improves it bit by bit, which takes a while and more bits altogether. So [`novelty.rs`](../crates/lanlah-video/src/av1/novelty.rs) looks whether something new comes after a calm moment, and limits how coarse that may be. While somebody scrolls or plays, there is something new all the time, and nothing changes. This is what new slides, pages of text and code look like over a line with 1 Mbit/s:

| | The first picture | After 0.7 seconds |
|---|---|---|
| Before | 33 dB after 0.20 s, 25 kB | 39 dB |
| Now | 43 dB after 0.32 s, 41 kB | 45 dB |

At 33 dB, small letters can hardly be read, and from 45 dB on, nobody sees a difference. In films, the first picture after a cut is 2 dB better, or 6 dB if there is time for it.

**Good enough is enough.** When little happens, an encoder spends all bits it may have to come closer and closer to the original, far beyond what anybody can see. So there is a finest step it may use. A landscape that moves takes a tenth of the bits then, somebody who types a third, and nobody can tell the difference. What is saved is there for more people, for files, and for weak connections. Scenes that need more than there is stay as they are.

**Every picture is as large as it may be.** The encoder of a graphics adapter can take care of that itself, as long as it hears how many bits there are per second. That is fine for a line that stays the way it is. But the network says something else ten times a second, and an encoder needs seconds to get used to that. So on Windows, LANlah decides for every single picture how coarse it is ([`ration.rs`](../crates/lanlah-video/src/ration.rs)), from step 20, where nobody sees a difference any more, to 49. How large the last ones were says how large the next one will be:

- The coarser a picture is already, the more every further step takes away. That is the same for letters, films and sand in a storm, only more or less so, which is learned from what comes out
- Whatever was too much is made up for within a quarter of a second
- Spare pictures are a little coarser, because nothing builds on them. What does not move gets finer for as long as there is room
- When everything changes at once, a picture can be ten times as large as expected. Nobody gets that one. The same picture is made again at once, as a new start that fits

This is what two real clients see of a wild scene with 720 lines, on lines that take 15 ms in each direction:

| Line | The encoder decides | LANlah decides |
|---|---|---|
| 1 Mbit/s | 23 pictures a second with 212 lines, 8 starts in 20 seconds | 27 with 360 lines, 1 start |
| 3 Mbit/s | 26 with 275 lines, 10 starts | 30 with 720 lines, 2 starts |
| 5 Mbit/s | 27 with 299 lines, up to 680 ms late | 30 with 720 lines, up to 40 ms late |

With the same bits, the pictures are as good as before, and a calm scene needs a fifth to a twentieth of them.

**Encoders are only trusted so far.** They get the bits for the time that has really passed ([`pace.rs`](../crates/lanlah-video/src/pace.rs)), because a film has fewer pictures than a game. One that sends more than it may for some seconds is replaced ([`audit.rs`](../crates/lanlah-video/src/audit.rs)), and when the graphics adapter fails, the processor takes over. Two pictures that nobody sees show whether an encoder does what it is told. If not, it decides itself how large pictures are, and so does every one for AV1, which nobody could try yet. Such encoders use two or three times as much as they have when they hear something else too often. So they only hear of what there usually is, and seldom ([`purse.rs`](../crates/lanlah-video/src/purse.rs)). Some begin anew when there are more bits than in the beginning, so they first hear of the most that there can ever be. And some begin anew one picture too late if that one would be spare. Then there is another one before it, which nobody sees.

**A picture is there soon.** Windows only looks at its timers every 16 ms unless somebody asks for more, and there are encoders that look at them all the time. So LANlah asks for exact ones while something is shown or watched ([`timers.rs`](../crates/lanlah-punctual/src/timers.rs)), and lets encoders work as fast as they can, which costs 0.1 to 0.3 dB. An Intel adapter needs 13 ms for a picture with 1080 lines in HEVC since then, instead of 25 to 44, and 8 for one with 720 lines, instead of 18 to 43.

**Quick or clear.** Pictures can overtake each other and get lost, and what got lost is sent again by itself. While people talk to each other, the viewer puts them in order and shows the newest one at once, even if that is not quite even on a bad line. If nobody says anything, nobody notices when everything comes a moment later. Then it is held back for as long as some of the last pictures were late, up to two seconds ([`calm.rs`](../crates/lanlah-engine/src/shows/calm.rs)). Whoever shows something hears of that, so large pictures may take their time and less of the line has to stay free. This is what becomes of a minute in the simulated network:

| Line | At once | A second later |
|---|---|---|
| 2 Mbit/s, 2 % get lost | 1.5 Mbit/s, stands still 166 times for 12.8 s | 1.6 Mbit/s, never |
| 5 Mbit/s, 2 % get lost | 3.8 Mbit/s, stands still 213 times for 15.5 s | 4.2 Mbit/s, never |
| 5 Mbit/s, a restless wireless network | 2.7 Mbit/s, stands still 100 times for 10.0 s | 3.6 Mbit/s, once for 0.1 s |

A good line does not wait at all. The time changes by a tenth of a second in every second, so nobody notices, and twice as fast as soon as somebody has something to say. The sound of the show and the voice of whoever shows it wait as well. The jitter buffer makes them a little slower or faster for that. Rain and applause cannot be stretched, so pauses get longer, and if that is not enough, there is one soft gap ([`rests.rs`](../crates/lanlah-audio/src/rests.rs)). Whoever shows something can recommend that it is quick or clear, and everybody who watches decides.

An encoder could use that time to look ahead. With 16 pictures, that brings about half a decibel, but the mode for it takes five to eight times as long: up to 180 ms for a picture with 720 lines, where there are 33. So LANlah does not do that.

When a picture is missing for longer than sending it again takes, the viewer asks for one that does not build on it.

**Missing something costs little.** A picture that stands alone is large, and everybody gets it, even if only one of them has missed something. So the encoder remembers some pictures of the last three seconds ([`references.rs`](../crates/lanlah-video/src/av1/references.rs)). Whoever has missed something says which of them they still have, and [`director.rs`](../crates/lanlah-net/src/flow/director.rs) picks one that everybody has who needs something. The next picture builds on that one:

| | A picture that stands alone | One that builds on an older one |
|---|---|---|
| Somebody types | 67 kB | 0.2 kB |
| A landscape that moves | 10 kB | 0.3 to 0.7 kB |
| A storm with 1 Mbit/s | 12 kB | 4 kB |
| A storm with 8 Mbit/s | 137 kB | 24 kB |

Only letters that have moved in the meantime begin anew, because that is just as small then, and sharper. As long as nothing gets to somebody at all, nothing is made for them. So a laptop that falls asleep in the middle of a show does not cost the others anything.

The processor does all of that. Graphics adapters still begin anew: on Windows, few of their encoders can go back to an older picture, and on a Mac, only a mode can that leaves out pictures as soon as there are few bits.

**Sound** is recorded while somebody hears it. For a window, that is the sound of its program. For a screen, it is everything except LANlah, so nobody hears their own voice come back.

**Mistakes of others.** Decoders work on data from other people. A panic in there ends the picture and not the program ([`lanlah-shield`](../crates/lanlah-shield)); everywhere else it does end the program, because nobody knows what is still true after one. The AV1 decoder is [rav1d](https://github.com/memorysafety/rav1d), dav1d in Rust.

**Several windows.** When a show has a new picture, only the windows in which something has changed are drawn ([`easel.rs`](../crates/lanlah-app/src/ui/easel.rs)), and all of them have their turn even if drawing one takes long ([`turns.rs`](../crates/lanlah-app/src/render/turns.rs)).

### When one line is not enough

The connection of a home can send good pictures to two or three people. If there are more, those who watch help, and it works like a torrent: every picture is cut into pieces, everybody gets another one and hands it to all others.

```
             ┌─► piece 1 ─► Bob ───► Carol, Dan
Anna ─► cut ─┼─► piece 2 ─► Carol ─► Bob, Dan
             └─► piece 3 ─► Dan ───► Bob, Carol
```

So a picture leaves the home of whoever shows it about once, no matter how many people watch, and nothing ever has more than one person in between. As long as what people can send is the narrow place, [no other way is faster](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/tr-2008-47.pdf).

A torrent can wait, and a show cannot. So nothing is tried out with pictures:

1. **Measure first.** A small block of data goes to several people at the same moment ([`probe.rs`](../crates/lanlah-net/src/flow/probe.rs)). How much longer than a single packet all of it takes says what the line can carry. That is known after a sixth of a second, and voices next to it hardly notice. It is done again now and then, and soon when things begin to wait although they should fit ([`upload.rs`](../crates/lanlah-net/src/flow/upload.rs)). If the result is suddenly a lot smaller, something may have been in the way, so nobody believes it before it was measured twice.
2. **One pace.** Every connection finds out on its own how much it may send. If several of them have something large in the same moment, they make a queue together anyway. Once it is known what the line can carry, all of them share a pace that is a little slower, and whatever has waited longest goes first ([`pacer.rs`](../crates/lanlah-net/src/flow/pacer.rs)). Then there is no queue, and voices need the same 20 ms no matter what else is sent.
3. **Everybody does what they can.** A piece is as large as somebody's line allows, so all of them are done at the same time ([`crew.rs`](../crates/lanlah-net/src/flow/crew.rs)). Whoever can do a lot less than the others is left alone. If all together cannot hand on everything, the rest goes straight to everybody.
4. **One piece too many.** A spare piece goes around among the strongest: all others laid over each other. It can take the place of any of them, so nobody notices when somebody leaves in the middle of it.
5. **Whoever cannot keep up rests**, and what got stuck there takes another way.

People in the same building always get whole pictures, because they do not need the line. So does whoever has a version before 0.7.0, or no connection to somebody else who watches. Nobody can change what they hand on, because every piece [is signed](protocol.md#pieces). What the user shows goes before what they hand on, and whoever does not want to help switches it off and still gets everything.

In the simulated network, this is what a show gets that could use 12.5 Mbit/s, in homes that can send 20 Mbit/s and receive 50:

| Who watches | Straight to everybody | Handed on |
|---|---|---|
| 2 people | 7.2 Mbit/s | 12.5 Mbit/s |
| 4 people | 3.9 Mbit/s | 10.7 Mbit/s |
| 6 people | 3.1 Mbit/s | 9.9 Mbit/s |
| 10 people | 1.6 Mbit/s | 11.0 Mbit/s |
| 20 people | 0.8 Mbit/s | 10.3 Mbit/s |

Half of the pictures are at most 50 to 100 ms late then, instead of 30 to 70. `cargo test -p lanlah-net flow::tests::crew -- --show-output` prints this, and what happens with weak, distant and wireless lines, or when somebody is switched off.

Real clients prove it as well. In [a meeting](../scripts/meeting.py) with six viewers in such homes, everybody gets 2.0 Mbit/s when they are on their own, and 8.4 when they help each other. Voices arrive just as early in both cases, and when the computer of one of them is switched off in the middle, the pictures of the others never stand still for more than 170 ms.

## Files

```
 hash ─► listing ─► plan ─┬─► ask Maya for parts 0 to 15 ──┐
                    ▲     └─► ask Omar for parts 40 to 55 ─┼─► right? ─► where they belong
                    └───────── who has what ◄──────────────┘
```

A file is known by its content, not by its name. [`pack.rs`](../crates/lanlah-files/src/pack.rs) reads it with several threads at once and notes the hash of every part. Whoever receives it checks each part as soon as it is there, writes it to where it belongs, and can hand it on right away ([`stock.rs`](../crates/lanlah-files/src/stock.rs)). A file has another name until all of it is there, so nobody opens half of one.

- **Who is asked for what** is decided by [`plan.rs`](../crates/lanlah-engine/src/depot/plan.rs). Whoever has all of it is asked for what nobody else has yet, everybody begins somewhere else, and when an answer takes too long, somebody else helps out.
- **What moves between whom** is noted in a [ledger](../crates/lanlah-engine/src/depot/ledger.rs) for every file. As long as somebody looks at its details, the engine reads it four times a second and asks the others how much they have.
- **Some files of a folder** are enough. To look inside, only the listing is fetched ([`actor/inside.rs`](../crates/lanlah-engine/src/actor/inside.rs)). Whatever is not wanted counts like something that is here already, so nobody is ever asked for it. The choice can change while everything is on its way: all that is being written comes to its end, whatever nobody wants any more is removed, and it goes on. Others see parts like any others and can fetch them, so this works with older versions as well.
- **Nothing of the user gets lost.** When a file is complete and something else has its name, that gets another one, unless the new file has everything that is in it. After a power cut, there can be files that are too short or full of zeros, and nobody needs those.
- **Going on after a restart** needs a note about which parts have arrived. It is written every 15 seconds, after making sure that they really are on the disk.
- **Who may have what** is decided anew for every single question, by the one that knows the history: only members, only what was sent while they were there, and large files only if their sender allows it ([`actor/files.rs`](../crates/lanlah-engine/src/actor/files.rs)).
- **What LANlah keeps by itself** lies in numbered folders under its real name, so it can be found without LANlah as well ([`rack.rs`](../crates/lanlah-engine/src/depot/rack.rs)). What a user has saved somewhere stays there until they remove it themselves.
- **Names from other systems** are made to fit: `aux.txt`, `a:b`, two names that only differ in capital letters, or one that is far too long ([`names.rs`](../crates/lanlah-files/src/names.rs)).
- What arrives is marked as coming from somebody else, so the system asks before it starts a program.

Files never get in the way of voices, because they go through the same [queue](#voices-that-arrive-on-time) and come last there.

**Pictures** are opened by a thread of their own, no larger than they are shown and with the right side up ([`open.rs`](../crates/lanlah-pictures/src/open.rs)). They come from other people, so none of the decoders is written in C, the memory they may use is limited, and one that stumbles does not take LANlah along. JPEG, PNG, GIF, WebP, BMP, TIFF, ICO and QOI come from [image](https://github.com/image-rs/image), AVIF from [rav1d](https://github.com/memorysafety/rav1d) and JPEG XL from [jxl-rs](https://github.com/libjxl/jxl-rs), the decoder that browsers use as well.

## The start

Many people let LANlah start together with their computer, when nothing of it is in memory yet. So whatever takes time happens next to everything else, or later, or not at all:

- **The graphics adapter** is opened in the background as soon as the settings are known, while the engine starts and the window is being made ([`stage.rs`](../crates/lanlah-app/src/render/stage.rs)). If the window does not suit it, it is opened once more.
- **Other adapters sleep on.** With Direct3D, wgpu opens all of them to choose one. In a laptop that wakes the large card, only for LANlah to draw with the small one, and takes between 0.3 and 0.9 seconds. LANlah asks Windows which one saves power, which works without opening any, and lets wgpu see only that one ([`direct3d.rs`](../crates/lanlah-app/src/render/direct3d.rs)).
- **Shaders are compiled before a release.** The compiler that comes with Windows took 0.2 seconds for them at every start. [`direct3d.bin`](../assets/shaders/direct3d.bin) has all results, by the hash of what they were made from. If one is missing, it is compiled as before, but a test and the walk through all screens notice it.
- **The fonts of the system** are read when a text has a letter that none of LANlah's own fonts has, in the background ([`fonts.rs`](../crates/lanlah-app/src/ui/fonts.rs)). Such a text is not shown for up to half a second, because its letters are about to come. After that, it is shown without them. When the fonts are there, everything is shaped once more. The interface itself never needs them, and the walk notices if it does.

There is no switch in iced or wgpu for the last three, so two of the crates below them are copies with a small change. [`vendor`](../vendor/README.md) says what they are, and GitHub compares them with the originals.

All of that also holds when the last window was closed and is opened again with the icon next to the clock, because iced lets go of the adapter with it.

| Seconds until the first picture | 0.6.0 | 0.7.0 |
|---|---|---|
| Laptop with an Intel and an NVIDIA adapter, everything in memory | 0.69 | 0.10 |
| The same, a program that has never run there before | 1.2 to 1.5 | 0.14 to 0.29 |
| The same, only the window, with the icon next to the clock | 0.89 | 0.03 |
| Windows on GitHub, everything in memory | 0.19 to 0.32 | 0.09 to 0.11 |
| Windows on GitHub, nothing in memory | 2.6 to 4.4 | 2.1 to 3.8 |
| macOS on GitHub, nothing in memory | 3.3 to 3.9 | 2.7 |
| Linux on GitHub, nothing in memory | 0.57 to 0.65 | 0.46 to 0.51 |

When nothing is in memory, the disk decides, and the disks of these computers are somewhere else in their network. What is left then is the system that reads its own libraries, and our program. Two more things were tried and left out, because they were as often slower as faster: reading the whole program ahead, and loading libraries only when they are needed.

The record says how long each step took, counted from the first line of `main`: `the engine runs`, `everything is open`, `drawing the window`, and `the first picture is there`.

## The window

LANlah uses [iced](https://iced.rs), which redraws on the graphics adapter and only when something changes. What iced does not have is in [`ui`](../crates/lanlah-app/src/ui):

- text fields and selectable text in which Arabic and English can be mixed, with a caret that is where it should be ([`field.rs`](../crates/lanlah-app/src/ui/field.rs), [`shaped.rs`](../crates/lanlah-app/src/ui/shaped.rs))
- mirrored layouts ([`row.rs`](../crates/lanlah-app/src/ui/row.rs))
- a list that keeps its place while messages arrive above and below ([`list.rs`](../crates/lanlah-app/src/ui/list.rs))
- pictures that open in the background, fade in where their colours were before, and are forgotten when nobody looks at them any more ([`print.rs`](../crates/lanlah-app/src/ui/print.rs), [`gallery.rs`](../crates/lanlah-app/src/ui/gallery.rs))
- the line and everything that hangs on it ([`switchboard.rs`](../crates/lanlah-app/src/ui/switchboard.rs), [`wire.rs`](../crates/lanlah-app/src/ui/wire.rs))
- opening exactly the graphics adapter the user picked ([`render.rs`](../crates/lanlah-app/src/render.rs))

How loud somebody is changes twenty times a second. That does not go through the application. The thread that receives it writes it down, and whatever swings with the voice reads it when the next picture is drawn ([`loudness.rs`](../crates/lanlah-app/src/ui/loudness.rs)).

**When LANlah starts,** its window is empty, and one line draws everything else ([`opening.rs`](../crates/lanlah-app/src/ui/opening.rs)). Nothing waits for that. All of the window is laid out, can be pressed and hears the keyboard from the first picture on, it is only drawn somewhere else for a while. Where that is depends on how long ago the pen has passed it, so the state is a single number: the time. If there is no line in a window that could draw it, everything is there at once.

**Whatever closes** leaves its last picture behind. The renderer of LANlah wraps the one of iced, so it can remember how a menu was drawn and draw it once more after it is gone ([`afterimage.rs`](../crates/lanlah-app/src/render/afterimage.rs)). Nothing in the state of the application has to know about it.

**Empty layers** never reach iced. Version 0.14 can put something into an empty layer below it that is cut off somewhere else, and then half of it is missing. It has been repaired there, but not released yet. So a layer only begins with the first thing that is drawn in it ([`render.rs`](../crates/lanlah-app/src/render.rs)).

**Colours** are mixed anew for every picture while they change ([`theme.rs`](../crates/lanlah-app/src/ui/theme.rs)). The line keeps its old colour for a moment and then remembers how far each new one has climbed, so whoever tries all of them sees one follow the other.

[`app`](../crates/lanlah-app/src/app) holds the state and is the only place that changes it. [`view`](../crates/lanlah-app/src/view) turns it into widgets and changes nothing.

A conversation can be saved as a web page, Markdown or JSON ([`transcript.rs`](../crates/lanlah-app/src/transcript.rs)). It is read in small pieces with a connection of its own to the database, so neither the window nor the engine waits, and the memory it takes does not depend on how long the conversation is. What is in it comes from other people. So the page has no scripts and forbids them as well, and links only lead to the web or to an e-mail. No web browser shows JPEG XL everywhere, so these pictures become PNG.

LANlah asks nobody on the internet for anything by itself. Which version is the newest one, it learns from what others say when they greet it. If the user allows it, it also asks for the address of the newest release on GitHub once a day ([`releases.rs`](../crates/lanlah-app/src/releases.rs)). That is a single request without any content, the certificate is checked by whatever the system trusts, and only three numbers of the answer are read.

Every phrase is declared once with its English and Arabic text in [`i18n.rs`](../crates/lanlah-app/src/ui/i18n.rs), so a missing translation does not compile.

**A list of a million files** is ordered once in the background, which takes about a second, and searched there as well in 0.2 seconds. A choice is one bit for each file, so choosing all of them takes a tenth of a millisecond. The window only makes the rows in sight ([`rows.rs`](../crates/lanlah-app/src/ui/rows.rs)).

## Plugins

[Plugins for LANlah](plugins.md) says what they can do. This is how it is done.

**One file for every computer.** A plugin is a [WebAssembly component](https://component-model.bytecodealliance.org). It cannot reach anything outside of its own memory, so there is nothing to forbid. It only has what LANlah hands to it, call by call. [Wasmtime](https://wasmtime.dev) compiles it for the processor when it starts for the first time. The result is kept next to the plugin with its hash, so that happens only once. [`sandbox.rs`](../crates/lanlah-plugins/src/sandbox.rs) looks after the two things that are left:

- **Time.** Every function that is called has some, and [a small thread](../crates/lanlah-plugins/src/sandbox.rs) looks every 10 ms whether it is over. What a plugin waits for does not count. While nothing runs, that thread sleeps.
- **Memory.** The limit stands in `plugin.toml`, and the user sees it. Whoever asks for more does not get it.

LANlah brings its own part of WASI ([`wasi.rs`](../crates/lanlah-plugins/src/wasi.rs)): the time, random numbers and somewhere to write to, because the libraries of many languages do not start without that. Everything else is missing on purpose, and there are no files.

**A house of its own.** All plugins live in a [`House`](../crates/lanlah-plugins/src/house.rs), which has a thread and a mirror of what the engine knows. Every plugin has a thread as well. So the window and the engine never wait for one of them, with one exception: a plugin that looks at messages before they are sent or shown has 200 ms for it. As long as nobody has a plugin, that is one thread that sleeps, and nothing of the sandbox is there.

**What it costs.** Without any plugin, LANlah opens as quickly as the version before that knew none, and needs as much memory. Only its packages are 4 to 6 MB larger. Dice is compiled in 27 ms, once, and then needs 6 MB. All nine plugins of LANlah together need 32 MB. Nobody waits for them when LANlah starts, and they take no time of the processor while nothing happens.

**Two doors, one list.** Plugins call functions, and other programs send JSON. [`calls.rs`](../crates/lanlah-plugins/src/calls.rs) says once for both what there is, and a [`Visitor`](../crates/lanlah-plugins/src/visitor.rs) does it, after a look at what the user has allowed. A test compares that list with the interface in [`wit`](../crates/lanlah-plugins/wit) and with the document about it.

**Voices** have a hundred turns a second and must never be late. So a model for noise has an instance of its own in the thread that all voices depend on, without a way to anything else, and nobody waits for it: whoever takes too long is replaced by the model of LANlah in the middle of the sentence. RNNoise as a plugin takes 0.14 ms for every 10 ms.

**Cards** have to look the same for everybody, although nobody can say who is right. The engine only stores them and puts what people have done with them into one order. See [the protocol](protocol.md#plugins).

**Colours, fonts, sounds and languages** are only files, and are checked before anybody can add them. A font is opened in a place of its own first, because everything would be gone if it was a bad one.

**Trying one** ([`trial.rs`](../crates/lanlah-plugins/src/trial.rs)) needs no window and no people. The same house stands next to an engine that is only imagined and that writes down what it is asked for. Then everything is pressed once, and a day passes in a second.

**The public list** is a repository of [its own](https://github.com/Alyaqdhans/LANlah-plugins). GitHub builds every plugin in it from its source, in a place without any secrets, tries it in a second one, and signs it in a third. LANlah only believes what has this signature, so it does not matter where a list comes from. Its points are worked out by [a short script](https://github.com/Alyaqdhans/LANlah-plugins/blob/main/tools/rate.py) that everybody can run again.

## The desktop

The window can be closed while everything else goes on, so the application does not depend on it: iced runs as a daemon, and [`desktop.rs`](../crates/lanlah-app/src/app/desktop.rs) opens and closes windows as they are needed. Everything a desktop offers besides is in [`lanlah-desktop`](../crates/lanlah-desktop), which knows nothing about conversations or voices:

| | Windows | macOS | Linux |
|---|---|---|---|
| Icon | The notification area, with a window of its own that nobody sees | `NSStatusItem` | StatusNotifierItem over D-Bus |
| Notifications | Toasts, for a program that is written down in the registry | `UNUserNotificationCenter` | The Desktop Notifications Specification |
| Starting with the computer | The key `Run`, and what the task manager says about it | A list in `LaunchAgents` | An entry in `autostart` |
| A second start | Knocks at a named pipe | Knocks at a socket | Knocks at a socket, with the token that Wayland wants |
| Light or dark | The window knows | The window knows | The portal for settings |
| When it is time to go | `WM_ENDSESSION` | The question of the Dock, or a signal | A signal |

**Time to go.** The user signs out, or an installer needs the files. Windows gives a program a few seconds then, and LANlah uses them to say goodbye to everybody and to write everything down ([`curfew.rs`](../crates/lanlah-desktop/src/curfew.rs)). It also says how it wants to be started again. So the setup and the MSI package can replace a LANlah that runs, and it comes back as it was, without anybody having to restart the computer. That is what the [Restart Manager](https://learn.microsoft.com/windows/win32/rstmgr/guidelines-for-applications) of Windows is for. An uninstaller lets `lanlah --unregister` take back what the system was told, or `lanlah --remove-data` if everything should go.

**Leaving for good.** Nothing can remove files that it still uses, so LANlah starts itself once more for that, and the second one waits until the first one is gone ([`farewell.rs`](../crates/lanlah-engine/src/farewell.rs)). Everything goes by its name, because the data can lie in a folder that somebody has chosen, with other things in it. Who the user is goes last. If something gets in the way, they are still themselves, and can try again.

**Files that somebody drops.** On Windows, macOS and X11, the library for windows says when files are carried over the window. On Wayland it does not yet. So LANlah listens for itself there, on the connection of the window but in a thread of its own ([`carrying.rs`](../crates/lanlah-desktop/src/carrying.rs)). It only reads the names, and only after somebody has let go.

**Keys.** A key has to work while a game is in front, and the game has to notice it as well. So LANlah does not ask for messages about pressed keys, but asks the system every 15 ms whether those that the user has chosen are held ([`watch.rs`](../crates/lanlah-keys/src/watch.rs)). No other key is ever looked at. On Wayland nobody may do that. There, the desktop listens to them after the user has agreed ([`portal.rs`](../crates/lanlah-keys/src/portal.rs)).

## Tests

- Unit tests next to the code, property tests for whatever must hold for any input.
- Complete clients that talk to each other over the loopback interface. Their microphones only exist in memory: everybody hums a tone of their own, and the test listens who is heard. What they show are dunes that do not exist either, with a number in the corner that says which picture arrived.
- A simulated network for everything about congestion.
- [`meeting.py`](../scripts/meeting.py) holds meetings of real clients in slow networks, on Linux and by hand. They talk, show something and send files at the same time.
- [`tour.py`](../scripts/tour.py) starts the real application together with four simulated people, walks through every screen and takes pictures. It runs on Windows, macOS and Linux for every change.
