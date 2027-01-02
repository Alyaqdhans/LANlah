# Protocol

This is version 1 of the protocol that LANlah clients use to talk to each other. The code is in [`lanlah-wire`](../crates/lanlah-wire) and [`lanlah-net`](../crates/lanlah-net). Values are encoded with [postcard](https://postcard.jamesmunns.com/wire-format) unless this page says otherwise.

## Identity

A person is an Ed25519 key pair. The public key is their ID, displayed in Base32. There's no registration and no authority: whoever can sign with the key is that person.

The ID of a private conversation is derived from both IDs, so both sides know it without having to agree on it. The ID of a group is derived from its owner's ID and a random value, so nobody else can claim the group.

## Discovery

Beacons are UDP datagrams of 42 bytes on port 47101:

| Bytes | Content |
|---|---|
| 7 | `LANlah` and the number 1 |
| 1 | 0 for a call, 1 for an answer |
| 2 | Port for connections, little-endian |
| 32 | ID |

A client sends calls on every network it's connected to: to the broadcast address, to the multicast group 239.255.76.65, and directly to addresses from Tailscale and NetBird and to addresses the user has entered. After a change, it calls after 1, 2 and 4 seconds, and then every 10. A client that receives a call answers the sender directly, so it's enough if one of two people can receive broadcasts.

A beacon is only a hint. Forging one just leads to a handshake that fails.

## Connecting

Connections use QUIC with TLS 1.3 and the application protocol `lanlah/1`, on the first free UDP port from 47110 to 47119, or on any other port if all of them are taken. There are no certificates. Both sides present their raw public key ([RFC 7250](https://www.rfc-editor.org/rfc/rfc7250)) and prove that they own it. The side that dials states who it expects and hangs up on anyone else. The key exchange is X25519MLKEM768, which is designed to resist quantum computers as well.

There's one connection per pair. The side with the lower ID dials first, and the other one follows 1.5 seconds later in case a firewall only lets its own calls through. If both succeed, one connection is closed.

### Through someone else

Two people who have no network in common can't connect. Someone who is connected to both can pass their packets on. The connection between the two is the same QUIC connection as always, encrypted from end to end, so the one in the middle can't read or change anything.

They agree on it with `Bridge`, which always names the third person:

1. Whoever is connected to two people from the same group, and hasn't introduced them to each other with `Contacts`, sends `Possible` to the one with the lower ID. It says whether their user has already agreed.
2. That person waits a few seconds, in case the two find each other after all, and then sends `Wanted` to one of those who could help: someone who has agreed rather than someone who has to be asked, and among those the closest one. If nobody answers for a minute, they ask the next one as well. If introducing them hasn't helped after 15 seconds, that counts as an offer too.
3. The one in the middle asks their user, unless they've already decided, and sends `Open` to both. `Closed` means that they don't pass anything on, or have stopped.
4. `Unwanted` ends it from the other side, for example as soon as the two have found a direct way.
5. If the direct way breaks, the one with the lower ID gives it three seconds to come back, and then sends `Wanted` again to someone who could help. That's why offers are remembered next to a direct way as well.

From then on, each of the two dials the other as usual. Their packets travel as datagrams in the connections to the one in the middle, behind a header of 12 bytes:

| Bytes | Content |
|---|---|
| 1 | 3, which tells it apart from [sound](#voice) |
| 1 | 0 for a whole packet, or 1 and 2 for its halves if it doesn't fit |
| 2 | Number of the packet, little-endian, the same for both halves |
| 8 | Beginning of an ID: on the way to the middle that of the receiver, and after it that of the sender |

These connections use packets of 1200 bytes and don't look for larger ones. Nothing is passed on twice: a connection that leads through someone can't carry others.

## Control messages

Each side opens one stream for control messages and sends its number, 0. After that come frames: the length as a little-endian `u32`, at most 4 MiB, and then a message.

| Message | Meaning |
|---|---|
| `Hello` | Version, profile and presence. The first message in both directions |
| `Profile`, `Presence` | Something about the sender has changed |
| `Ops` | Operations that were just written |
| `States` | What the sender has of the conversations both share, see [catching up](#catching-up) |
| `Fetch` | The sender is missing some ranges of a conversation and asks for them |
| `Pieces` | The answer to that, and whether it's the last part of it |
| `Sync` | What versions before 0.4.0 send instead of `States`: the highest number per author. They get what they're missing as `Ops` without having to ask |
| `Typing` | The sender is typing in a conversation |
| `Seen` | The sender has read a conversation up to a point |
| `Contacts` | People the sender is connected to, and where they can be reached |
| `Voice` | Which call the sender is in, since when, and whether they're muted or deafened. Empty when they've left |
| `Decline` | The sender doesn't want to answer a call |
| `Show` | What the sender is sharing, since when, whether it's a screen or a window, and whether it has sound. Empty when it's over |
| `Watch` | The sender wants to watch what the receiver is sharing: how large they see it, in which formats, and whether with sound. The size is 0 × 0 while they can't see it, up to 480 × 480 for a small picture next to a large one, and anything above that asks for the full size, and the message is empty when they stop watching |
| `Refresh` | The sender has missed frames and needs a keyframe |
| `Repair` | The sender has missed frames but still has some older ones that were kept. A frame that builds on any of those is enough. Since version 0.7.0 |
| `Style` | How the sender would like others to see what they're sharing: right away, about a second later so that it's clear, or whatever fits. In the end, every viewer decides. Without this message, it's up to them. Since version 0.7.0 |
| `Patience` | By how many milliseconds the sender delays what the receiver is sharing. Frames can arrive that much later without anyone noticing. Zero as soon as there's no delay anymore. Since version 0.7.0 |
| `Seek` | The [files](#files) that the sender still needs something from |
| `Holds` | What the sender has of a file that the receiver is looking for |
| `Ask` | The sender has missed a [large file](#large-files) of the receiver and would like to have it |
| `Allow` | Who can get a large file at the moment. Sent by the person who sent the file |
| `Time` | What the clock of the sender's computer says, and whether it has proven right. See [times](#times) |
| `Hand`, `Lower` | Someone would like to do something they aren't allowed to, and someone else says "not now". See [roles and rights](#roles-and-rights). Since version 0.8.0 |
| `Catalogue` | Which list of [plugins](#plugins) the sender has, a request for a newer one, or the list itself. Since version 0.8.0 |
| `Known` | Everyone in the groups that both are in, and when each of them wrote the [name](#names) that the sender knows. Since version 1.0.0 |
| `Names` | Names, signed by the people they belong to. Since version 1.0.0 |
| `Bridge` | Something about a way to a third person, through [someone in the middle](#through-someone-else). Since version 1.0.0 |
| `Watchers` | Who's watching what the sender is sharing, up to 128 people. It follows `Show`, empty at first, and comes again when someone starts or stops watching, at most once a second. Since version 1.1.0 |
| `Tint` | The colour of the sender's line, as a number. Others give it to the sender's letter. It follows `Hello`, and comes again when the sender chooses another one: 0 copper, 1 silver, 2 brass, 3 cobalt, 4 jade, 5 rose, 6 turquoise, 7 sky, 8 olive, 9 clay, and since version 1.1.1 also 10 purple. Whoever doesn't know a number shows the letter in the colour of the text. Since version 1.1.0 |

`Contacts` turns a network without broadcasts into a full mesh: it's enough to know one person. Only people who have agreed to be found are introduced.

New kinds of messages are only ever added at the end. A client skips messages it doesn't understand, so different versions work together.

## Names

In a group, not everyone is connected to everyone else, for example when some use Radmin VPN and others NetBird. Messages still get around because others pass them on, and so do names. Everyone signs their own, so it doesn't matter who passes it on.

The signature covers a BLAKE3 hash with the context `lanlah 2026 nameplate`: the ID, the time as a little-endian `u64`, the name and the line about yourself, each after its length in bytes as a `u64`, and the hash of the picture if there is one.

When two people connect, and whenever someone joins a group that both are in, each of them sends `Known`. If the other one has newer names, they answer with `Names`. A name that has just changed goes to everyone right away, and they pass it on to the others in the same groups. The newest name counts, and a new one is always later than the one before, even if a clock was wrong. Nobody hears the names of people they don't share a group with.

## Voice

Every conversation can have one call. When someone joins, leaves or changes something, they tell all members with `Voice`, and nobody else. In a private conversation, being in the call alone means calling the other person.

Everyone sends their own voice to everyone else in the call, as QUIC datagrams ([RFC 9221](https://www.rfc-editor.org/rfc/rfc9221)). Numbers are little-endian:

| Bytes | Content |
|---|---|
| 1 | 1, for a voice packet |
| 1 | Session. Changes with every call the sender joins |
| 2 | Number of the packet |
| 4 | Time of its first sample, counted at 48 kHz. Keeps counting during silence |
| 2 | Length of the previous packet, or 0 |
| 2 | Only with a previous packet: samples between its start and the start of this one |
| … | The previous packet, if there is one |
| … | This packet: [Opus](https://www.rfc-editor.org/rfc/rfc6716), one channel, 10 to 60 ms |

The previous packet is included while more than 1 % of the packets get lost. A packet of a single byte marks the beginning of a pause. Datagrams that start with a number the client doesn't know are ignored.

## Screen sharing

Anyone in a call can share something with everyone else in it, and announces it with `Show`. Nothing is sent until someone asks for it with `Watch`. That message is sent again when something about it changes, for example when a small picture becomes the large one, and after a new connection. Up to version 1.0.2, it had the exact size of the place on screen, and was sent again with every change of it.

A viewer who can't see it at the moment, because their window is minimised or behind another one, says that it's 0 × 0 pixels large. They still get the sound, but no frames until they send another size. Versions before 0.6.0 don't know this, so clients don't send it to them.

Every frame has its own stream, so one that gets stuck doesn't hold up the others. Numbers are little-endian here too:

| Bytes | Content |
|---|---|
| 1 | 1, for something with a label |
| 1 | Length of the label |
| 28 | The label of a frame, see below |
| … | The frame, at most 16 MiB, until the stream ends |

| Bytes of the label | Content |
|---|---|
| 1 | 1, for a frame |
| 1 | Format: 1 is H.264, 2 is HEVC, both with start codes. 3 is AV1 as a sequence of open bitstream units |
| 1 | Layer |
| 1 | 1 if it's a keyframe, plus 2 if it's kept, plus 4 if it's droppable |
| 4 | Number of the show |
| 4 | Number of the frame in its layer |
| 8 | Microseconds since the show started |
| 2 + 2 | Width and height |
| 4 | Number of the frame it builds on, or its own number if there is none. Versions before 0.7.0 leave this out and always build on the frame with the number before |

The sender decides which layer each viewer gets, and switching to another one starts with a keyframe. A keyframe makes everything before it pointless, so streams that are still on their way are reset.

A frame usually builds on the last one before it in the same layer that isn't droppable. No other frame builds on a droppable one, so a viewer without room for it doesn't get it, and has no trouble with the next one. Versions before 0.7.0 always get all of them, because they expect every number.

Some frames are kept, which means that the encoder remembers them for a while, at most three at a time. A client that has missed something uses `Repair` to list the ones it still has, at most eight. The video then continues with a frame that builds on one of these. Everyone who has that one can use it, no matter what's missing in between, and no later frame builds on anything else from before. If a client has none of them, it sends `Refresh` and gets a keyframe. The same goes for clients with a version before 0.7.0.

The sound of a shared screen is sent in datagrams like those for voice, with two channels and 20 ms each:

| Bytes | Content |
|---|---|
| 1 | 2, for a packet of a show's sound |
| 4 | Number of the show |
| … | From the number of the packet on, everything is the same as for voice |

Versions before 0.3.0 skip all of this. They can still talk to people who are sharing something.

### Pieces

A home connection can send video to two or three people at once. When more are watching, they pass it on to each other, since version 0.7.0. How that's decided is explained in [the architecture](architecture.md#when-one-upload-isnt-enough). Each frame is then split up:

| Part | Where it goes |
|---|---|
| Its beginning, if the others can't pass on everything | Straight to everyone |
| The rest, in up to 31 pieces | Each piece to a different viewer, who passes it on to all the others |
| A spare piece: all of these combined with XOR, as if the shorter ones ended with zeros | The same. It can replace any other piece, so one of them can get lost |

Every part has its own stream, like a whole frame. Numbers in the label are little-endian:

| Bytes of the label | Content |
|---|---|
| 1 | 2, for a part of a frame |
| 1 | 1 if the receiver passes it on, otherwise 0 |
| 8 | The beginning of the ID of the person sharing |
| 4 | Bytes of the whole frame |
| 4 | Bytes at its beginning that go straight to everyone |
| 1 | Number of pieces, without the spare one |
| 1 | Which piece it is, starting at 0. The number after the last one is the spare piece, and 255 is the beginning |
| 4 | Where it starts within the frame, 0 for the spare piece |
| 28 | The label of the frame |
| 64 | The signature of the person sharing, for everything that's passed on |

The signature is over a BLAKE3 hash with the context `lanlah 2026 piece of a picture`. It covers the ID of the conversation, the time since when the show has been running (8 bytes), the label from the third byte up to the signature, and the content. So nobody can change what they pass on, and nothing can be reused for another show.

**Who passes on what.** This takes just three messages:

| Message | Meaning |
|---|---|
| `Circle` | The person sharing tells the viewers who can put pieces together about each other: the beginnings of their IDs, how many of them get pieces, and whether more would help. The ones at the beginning of the list get pieces. The others get whole frames, because someone has no connection to them. An empty list means that no help is needed anymore |
| `Help` | Everyone on the list answers with how much they can send, and how each of their connections to the others is doing: what it can carry, and how much has been waiting for how long. They send this about twenty times a second while pieces arrive. Anyone who doesn't answer gets none, for example because the user doesn't want to help |
| `Miss` | A frame is still incomplete although eight later ones are complete. The message lists the missing pieces, and they take another route |

Only data from the person sharing is passed on, and only to people in the same call.

**What a connection can carry** is measured before anything depends on it. To find out, a client sends a little data to several people at the same moment, in streams with a label that's a single 0. The receivers read it and discard it. The time until all of it has been acknowledged shows how fast it was sent.

## Files

A message only describes what was sent with it: the BLAKE3 hash of the content, the name, the size, and what kind of thing it is. Clients that want the content ask for it.

**Parts.** BLAKE3 is a tree, so the hash of a file also follows from the hashes of its parts. A client that knows those can check every part on its own, no matter who sent it and in which order they arrive. A part has 256 KiB. Files over 64 GiB are split into larger parts, up to 16 MiB, so that there are never too many.

**Folders** are identified by the hash of their listing. It contains everything inside, with sizes and the hashes of all parts, and parts are numbered across all files.

**Who has what.** A client that needs something tells everyone in the conversation with `Seek`, which lists messages and positions. A client that only wants to see how a file spreads does the same, even if it has all of it. Clients that have some of it answer with `Holds`: everything, or ranges of parts. Those that are still downloading repeat this whenever they have more, up to twice a second. A client that only wants some files of a folder keeps ranges like that for as long as it likes.

**Requests.** Every request has its own QUIC stream, and the answer comes back in the same one:

| Request | Answer |
|---|---|
| `Listing` of a file | The hashes of its parts, 32 bytes each. A file with a single part doesn't need this, because both hashes are the same |
| `Listing` of a folder | Its listing |
| `Parts`: the first one, how many, and whether to send them gently | Their content |

An answer starts with a 1, or it's a single 0 if there's nothing to send. It's only sent while no message, voice or video is waiting, so files take what's left. A client asks for `gently` while someone is sharing a screen with it or it's sharing one itself. The answer then makes way as soon as there is the [shortest queue](architecture.md#voice), because the video may come over the same connection.

Everyone is asked for 1 MiB at first, and for up to 16 MiB at a time if the answers come quickly. Clients that have the whole file are asked for the parts nobody else has yet, and the ones that are still downloading exchange the rest among themselves. That way the sender often only has to send one copy, no matter how many people want the file.

**Pictures** come with their width and height and a [ThumbHash](https://evanw.github.io/thumbhash/), at most 25 bytes that show their colours until they've arrived.

### Large files

From 100 MiB, or whatever a group has [agreed on](#votes), a file is only sent once. The sender decides who can have it, which is everyone who's connected at that moment. `Allow` tells them who else is included, so that they can exchange parts, and they don't give anything to anyone else. People who come later ask the sender with `Ask`, and the answer is another `Allow`, with or without them.

The note that a file is only sent once is between the body of a message and its [links](#the-chain), so versions before 0.5.0 can still read the message. They don't show files.

### Videos

Since version 1.1.0, a message also says what a video is like: how long it is in milliseconds, its width and height, a ThumbHash, and the hash and size of its trailer. That stands behind the card of the message, after 37 bytes that older versions can't read as a card, so they skip all of it and show a file.

The **trailer** is a small file that the sender makes: 16 bytes (`LANlah trailer 1`), one large picture, and up to 400 small ones in rows, with the time of each of them. Both pictures are a single AV1 frame without a container. It's passed around like every other file, as the attachment whose position is that of the video plus 128.

Watching needs nothing new. The player asks for the [parts](#files) it needs next, so videos from older versions can be watched too, just without a trailer. Everyone in the conversation can watch a large video, also people who weren't there when it was sent: a sender since version 1.1.0 answers them as well. A copy of their own is something they still have to ask for.

## Operations

An operation has a header (conversation, author, number, [time](#times)), a body and [links](#the-chain), and is signed as a whole. Authors number their operations in a conversation starting at 1, without gaps. The ID of an operation is a BLAKE3 hash of everything that was signed.

| Body | Who can do it |
|---|---|
| `GroupCreated` | The person who starts the group and becomes its owner |
| `GroupChanged`, `MembersAdded`, `Pinned` | Any member |
| `MemberRemoved` | The owner, or members themselves when they leave |
| `Posted`, `Reacted` | Any member |
| `Called` | The person who called, in a private conversation, once the call is over. In a group, whoever was the last one in the call. It says for how long at least two people were there. Before version 1.0.1, it did not count in groups |
| `Edited` | The author |
| `Deleted` | The author, or the owner of the group |
| `Proposed`, `Voted` | Any member of a group, see [votes](#votes) |
| `Ordered`, `Suggested` | See [roles and rights](#roles-and-rights), since version 0.8.0 |
| `Moved` | Any member, see [plugins](#plugins), since version 0.8.0 |

These are the defaults for a group in which nobody has decided anything else. Since version 0.8.0, every group can decide [who can do what](#roles-and-rights).

Every client applies these rules on its own. An operation that breaks them has no effect, no matter who delivers it.

If two changes conflict, the later one wins. A change to a message that hasn't arrived yet waits for it.

## Times

The time in the header of an operation is its place in the conversation. It's the current time, or just after the latest operation its author knows, whichever is later. So a reply always comes after the message it replies to, and everyone sees the same order.

If one person's clock is ahead, everyone else has to go behind that. Since version 0.5.0, an operation therefore also says when it was written, in milliseconds since 1970, if that's more than a minute before its place. This is between the body and the links too. The order depends on the place. The time shown, how long something is kept, and when a vote ends depend on the time it was written.

**Whose clock is right.** Both sides send `Time` right after `Hello`, and again whenever there's something new about their clock. There's no server for this, so every client works out the time on its own:

- Clocks that are less than a minute apart say the same.
- A clock counts 2. It counts 4 if it has agreed with others before and has run evenly since, which is checked against a second clock that nobody can set.
- The time with the highest count wins, as long as it has at least 3 and nothing else has as many. So two people who know nothing about each other and disagree can't settle it, but a third one can.
- Only people you share a conversation with count.

A client whose own clock turns out to be wrong uses the others' time. An operation that claims to have been written later than now comes from a clock that's ahead. It's shown with the time of what follows it, or with the time it arrived.

## The chain

Every operation names others by their ID:

| Link | What it names |
|---|---|
| `previous` | The operation by the same author with the number before |
| `seen` | The latest operations by others that the author had seen, at most 12. Operations that are already named by another one in the list are left out |

The author signs these links together with everything else. So an operation fixes everything that was there when it was written, no matter who wrote it. To change something in the past, leave it out or slip something in, you'd have to replace every operation that builds on it, and those are signed by others. This is what holds a blockchain together. There's no proof of work and no race for the next block, because nobody has to agree on a single order: several operations can name the same one, and a later one names them all.

The links are at the end of an operation, after the body: `Links` in postcard, followed by one byte with their length. Versions before 0.4.0 read the header and the body and ignore the rest, so different versions work together. What they write themselves has no links. It's still numbered and signed, and it's fixed as soon as someone with a newer version replies.

Two things show that someone isn't honest, or that something went wrong. Both are recorded and shown to the user, and the operation is kept, so that nothing gets lost:

| What | How it's noticed |
|---|---|
| An author has signed two different operations with the same number | Their IDs differ, in an operation, in a link, or in what two people tell each other they have |
| An operation claims to be older than one it names | Their times contradict each other |

**The code** of a conversation is the beginning of a BLAKE3 hash over the latest operation of every author (ID of the author, number, ID of the operation), in the order of the authors. That fixes everything before as well. Two people who see the same code have the same history.

## Catching up

Right after `Hello`, both sides send `States`: for every conversation they share, the number and ID of the latest operation of every author. A client that's missing something asks for it with `Fetch`, in ranges of one author's numbers and about 500 operations at a time. If several people have what's missing, each of them is asked for a different part, and anyone who doesn't answer within 20 seconds is replaced by someone else.

`Pieces` contains two kinds of things:

| Piece | Meaning |
|---|---|
| `Op` | An operation, signed by its author |
| `Gone` | The sender no longer has these operations: which numbers, and the ID and time of the last one |

A gap has to be proven. Right after `Gone` comes the next operation by the same author, and it names the last one of the gap. Its number shows how many there were, and only the author can sign it. That's why the latest operation of each author is never deleted. A client that learns about a gap asks other people for the same operations, once each, and fills the gap if someone still has them.

Members who have left a group get everything that was written until then.

**Skipped numbers.** Someone who uses their identity on a second computer may have written something there that hasn't arrived here. So after every start, a client can't know which number is free until someone else has said how far they know them. An operation written before that skips at least 10,000 numbers, plus a random amount of up to 16.8 million, because the other computer may do the same. It names `lanlah: left out` as the previous one, which are the 16 bytes of an ID, and lists the latest one that is here among those its author has seen. To everyone else that's an ordinary gap, delivered with `Gone`. If something was written with one of these numbers after all, it takes its place later. Since version 0.6.0, skipped numbers don't count as deleted operations.

## Votes

A group agrees on rules by voting, without anyone who counts the votes. `Proposed` contains a rule, and `Voted` the ID of a proposal and whether its author agrees:

| Rule | What it's about |
|---|---|
| `Keep` | For how many days messages are kept, or forever |
| `Room` | How much space every member gives to files, in MiB |
| `Large` | From which size a file is only sent once, in MiB |
| `Last` | Whether the newest 200 messages stay, however old they are. Since version 1.1.0 |

- Everyone who was a member when something was proposed has a vote, and the person who proposes it agrees automatically. A later vote by the same person replaces the one before.
- A proposal is accepted as soon as more than half of all of them agree, rejected as soon as that's no longer possible, and over after 72 hours. Votes cast after that don't count, whenever they arrive.
- The rule that was accepted last applies. All of this follows from the operations alone, so everyone gets the same result.

A rule is what members' clients do unless they choose something else on their own computer. Until there is one, messages are kept for 365 days, and the newest 200 of a conversation always stay.

Since version 0.8.0, `Suggested` lets a group vote on [orders](#roles-and-rights) in the same way. They take effect at the place of the vote that decides it.

## Roles and rights

Everyone in a group has exactly one role, and a role has rights. There's no authority that enforces them: `Ordered` contains orders, signed like everything else, and every client goes through all of them in the order of their places and gets the same result.

**Rights** are sent as 64 bits, with these numbers. A client leaves bits it doesn't know as they are.

| Bit | Right | Bit | Right |
|--:|---|--:|---|
| 0 | Write messages, and change your own | 11 | Make proposals |
| 1 | Send files | 12 | Vote |
| 2 | React | 13 | Join the call |
| 3 | Notify everyone at once | 14 | Speak there |
| 4 | Pin messages | 15 | Hear the others |
| 5 | Delete other people's messages | 16 | Decide who can speak |
| 6 | Add people | 17 | Decide who can hear the others |
| 7 | Remove people | 18 | Watch shared screens |
| 8 | Keep someone out, or from writing | 19 | Share a screen |
| 9 | Change the name and the picture | 20 | Decide who can share a screen |
| 10 | Change roles and rights | 21 | Use plugins that write in the group |

**Roles.** Every group has three from the start: the owner (0) can do everything, admins (1) too unless decided otherwise, and members (2) have 0 to 4, 6, 9, 11 to 15, 18, 19 and 21. Additional roles have numbers from 16 on, chosen at random. Every role has a rank, and a higher one is above the others. Among owners, whoever has been one for longer is above the others.

**Orders.** Either all orders in an operation take effect, or none of them if its author isn't allowed to give one.

| Order | What it does | What it takes |
|---|---|---|
| `Kind` | Says what kind of group it is, which only changes what the roles are called | 10 |
| `Name`, `Rank`, `Allow`, `Limit`, `End` | Name a role or create a new one, set its rank, its rights, the seconds between two messages and the largest file size, or remove it | 10, for a role below your own |
| `Give` | Gives someone a role | 10, for someone below you, with a role below yours. Only owners can make someone an owner. Everyone can step down |
| `Except` | Allows someone to do something regardless of their role, or forbids it, for good, until a time, or until the call ends | For someone below you: 8 for bits 0 to 3, 16 for 13 and 14, 17 for 15, 20 for 18 and 19, and 10 for all others |
| `KeepOut` | Removes someone, and nobody can add them again until a given time | 8, for someone below you |
| `ByVote` | Adding, removing, keeping out, changing the look or changing roles needs a vote, or no longer does. Nobody can do it alone then, not even an owner | Only an owner, or a vote |
| `Hold` | Something that was undone counts after all, see below | |
| `Add`, `Remove`, `Look`, `Elect` | The same as the older operations, and making someone an owner | Only a vote |

Nobody can give away a right they don't have. The result of a vote is above everyone. A vote can only decide about things that need one, except for `Elect`: if there's no owner, or no owner has written anything for 30 days, more than half of those who can vote make someone an owner. If nobody has the right to vote, everyone can. An owner who comes back is still above the new one.

**When two people decide at the same time.** What someone *says* is judged by its place: if they could write at that point, it counts. A *power* is different, because someone who loses one could claim to have used it earlier. So every operation about a group ends with how much its author had seen of everyone (`Known`: the first 8 bytes of an ID and the number of the latest operation, for at most 256 people). When someone loses a power, anything they did with it that the other person hadn't seen yet has no effect. If two people take something away from each other, the higher one wins. The person who made the decision can see afterwards what it has undone, and `Hold` says that it counts after all.

**Keeping someone out** is meant for people who do harm, so nothing they've done counts unless it was seen before. People who were only removed or were away may still have written something in the meantime.

**Calls and shared screens** leave no operations behind. Clients only send their voice if they're allowed to speak, and only to people who are allowed to hear it. Clients that receive a voice only play it if the sender is allowed to speak. The same goes for shared screens. So nobody has to trust anyone else for this. An exception that lasts until the call ends is over when everyone has left who could decide about it and was there when it was made.

**Raised hands** aren't operations either. `Hand` says what someone would like to do and since when, and `Lower` from someone who could allow it means "not now". Permission is an ordinary `Except`.

**The time between two messages** is only enforced by each person's own LANlah. Others couldn't tell for certain, because the previous message may have been deleted by the time they hear of the next one. File sizes are checked by everyone.

**Versions before 0.8.0** skip all of this. They still show messages from people who aren't allowed to write, and they let everyone speak. Nobody else sees or hears that. `KeepOut` is followed by `MemberRemoved`, so that they know too that someone has left.

## Plugins

Which plugins someone has is nobody else's business, and nothing on the network depends on it. Only two things are sent.

**Cards.** A message can have a `Card`, which a plugin draws instead of the text: the name of the plugin, the key of its author, which of its kinds it is, and up to 16 KiB that only the plugin understands. It comes after everything else in `Posted`, where older versions no longer look. They show the text, and so do clients without the plugin. Sending a card takes the right to write and the right to use plugins.

`Moved` does something with a card, in up to 1 KiB. It's signed, linked and passed on like every operation, and every client goes through all moves of a card in the order of their places. LANlah doesn't know what they mean, so the plugin skips the ones that make no sense. In a group, a move takes the same right as a reaction.

**The list.** There's [a public list of plugins](https://github.com/Alyaqdhans/LANlah-plugins), which is published on a website. So that people without internet access have it too, and hear about harmful plugins, clients pass it on to each other:

1. `Have` says when the sender's list was made. Everyone sends this at the beginning, and whenever they get a new one.
2. A client with an older list answers with `Want`.
3. `Here` is the list, with up to 1 MiB: packed with gzip, one line with the signature in hexadecimal, and then the list as JSON.

Its maintainer signs it with Ed25519, over `LANlah list of plugins, version 1`, a line break and the JSON, and LANlah knows the key for that. So it doesn't matter who passes it on, and a newer list always replaces an older one. Nobody can send a list that wasn't asked for. The same person can offer eight in one connection, and gets one every 20 seconds.

What a plugin can do on a computer, what its file looks like and how other programs talk to LANlah isn't part of this protocol. It's described in [plugins for LANlah](plugins.md).

## Deletion

Every client deletes what's too old from its own computer. Everything that says who is in a group, who can do what, and what its rules are stays, and so do pinned messages. An exception that was only made for one call can go. When a message is deleted, its content is removed everywhere, and so are its other versions, whatever arrives first. Only the latest operation of its author keeps it until the next one, because nothing else proves yet that it existed. If it turns out that someone wasn't allowed to delete a message, everyone who has removed it asks the others for it, even if nothing by the same author follows. A client that never had the message itself, and only knows that it was deleted, removes changes to it just the same. Others learn about all of this through `Gone`. A file is deleted together with the last message it belongs to.

## Limits

| What | At most |
|---|---|
| Text of a message | 8000 characters |
| Name | 48 characters |
| Line about yourself | 190 characters |
| Names in a message | 512 |
| Members of a group | 100 |
| Roles in a group, and orders in an operation | 32, and 64 |
| People whose latest operation is listed in an operation | 256 |
| Operations that one operation names | 13 |
| Card of a message, and one move | 16 KiB, and 1 KiB |
| Name of a plugin, and of a kind of card | 40 letters, digits and hyphens |
| List of plugins | 1 MiB packed, 4 MiB unpacked |
| Files in a message | 10 |
| Name of a file | 255 characters |
| Trailer of a video, and small pictures in it | 4 MiB, and 400 |
| Files in a folder, and levels of folders | 1000000, and 100 |
| Listing of a folder | 256 MiB |
| Days that messages are kept | 36500, or forever |
| Control message | 4 MiB |
| Video frame | 16 MiB |
| Frames from one person that haven't arrived completely | 48 MiB |

A client truncates or ignores anything that exceeds these.
