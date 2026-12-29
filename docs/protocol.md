# Protocol

This is version 1 of what LANlah clients say to each other. The code is in [`lanlah-wire`](../crates/lanlah-wire) and [`lanlah-net`](../crates/lanlah-net). Values are encoded with [postcard](https://postcard.jamesmunns.com/wire-format) unless this page says otherwise.

## Who is who

A person is an Ed25519 key pair. The public key is their ID, shown in Base32. There is no registration and nobody to ask: whoever can sign with the key is that person.

The ID of a private conversation is derived from both IDs, so both sides know it without agreeing on it. The ID of a group is derived from its owner's ID and a random value, so nobody else can claim the group.

## Finding each other

Beacons are UDP datagrams of 42 bytes on port 47101:

| Bytes | Content |
|---|---|
| 7 | `LANlah` and the number 1 |
| 1 | 0 for a call, 1 for an answer |
| 2 | Port for connections, little-endian |
| 32 | ID |

A client calls on every network it is attached to: to the broadcast address, to the multicast group 239.255.76.65, and directly to addresses from Tailscale and addresses that were entered. After a change it calls after 1, 2 and 4 seconds, then every 10. Whoever hears a call answers the sender directly, so it is enough if one of two people can receive broadcasts.

A beacon is only a hint. Somebody who forges one gets a handshake that fails.

## Connecting

Connections use QUIC with TLS 1.3 and the application protocol `lanlah/1`, on the first free UDP port from 47110 to 47119, or on any other if all of them are taken. There are no certificates. Both sides present their raw public key ([RFC 7250](https://www.rfc-editor.org/rfc/rfc7250)) and prove that they own it. Whoever dials states whom they expect and hangs up on anybody else. The key exchange is X25519MLKEM768, which is meant to resist quantum computers as well.

There is one connection per pair. The side with the lower ID dials first, the other one follows 1.5 seconds later in case a firewall only lets its own calls through. If both succeed, one connection is closed.

## Talking

Each side opens one stream for control messages and sends its number, 0. After that come frames: the length as a little-endian `u32`, at most 4 MiB, then a message.

| Message | Meaning |
|---|---|
| `Hello` | Version, profile and presence. The first message in both directions |
| `Profile`, `Presence` | Something about the sender has changed |
| `Ops` | Operations that were written just now |
| `States` | What the sender holds of the conversations both share, see [catching up](#catching-up) |
| `Fetch` | The sender lacks some stretches of a conversation and asks for them |
| `Pieces` | The answer to that, and whether it is the last part of it |
| `Sync` | What versions before 0.4.0 send instead of `States`: the highest number per author. They get what they lack as `Ops` without having to ask |
| `Typing` | The sender is writing in a conversation |
| `Seen` | The sender has read a conversation up to a point |
| `Contacts` | People the sender is connected to and where they can be reached |
| `Voice` | Where the sender takes part in a voice, since when, and whether they are muted or hear nobody. Nothing when they left |
| `Decline` | The sender does not want to answer a call |
| `Show` | What the sender shows, since when, whether it is a screen or a window, and whether it can be heard. Nothing when it is over |
| `Watch` | The sender wants to watch what the receiver shows: how large, in which formats, and whether with the sound. A size of 0 × 0 while they cannot see it, and nothing when they do not watch any more |
| `Refresh` | The sender has missed pictures and needs one that does not build on any other |
| `Repair` | The sender has missed pictures, but still has some older ones that were kept. One that builds on any of those is enough. Since version 0.7.0 |
| `Style` | How the sender would like others to see what they show: at once, about a second later so that it is clear, or whatever fits. Everybody who watches decides in the end. Without this message, it is up to them. Since version 0.7.0 |
| `Patience` | For how many milliseconds the sender holds back what the receiver shows. So much later may something arrive without anybody noticing. Zero as soon as everything is seen at once again. Since version 0.7.0 |
| `Seek` | The [files](#files) that the sender still needs something of |
| `Holds` | What the sender has of a file that the receiver looks for |
| `Ask` | The sender has missed a [large file](#large-files) of the receiver and would like to have it |
| `Allow` | Who may have a large file at the moment. It comes from whoever has sent the file |
| `Time` | What the clock of the sender's computer says, and whether it has proven right. See [times](#times) |
| `Hand`, `Lower` | Somebody would like to do something that they may not do, and somebody else says that this is not the moment. See [roles and rights](#roles-and-rights). Since version 0.8.0 |
| `Catalogue` | Which list of [plugins](#plugins) the sender has, that they would like to have another one, or that list. Since version 0.8.0 |

`Contacts` is how a network without broadcasts becomes a full mesh: it is enough to know one person. Only people who agreed to be found are introduced.

New kinds of messages are only ever added at the end. A client skips what it does not understand, so versions can be mixed.

## Voices

Every conversation has one voice. Whoever joins, leaves, or switches something tells all members with `Voice`, and nobody else. In a private conversation, being there alone is a call.

Everybody sends their own voice to everybody else who is in the same one, as QUIC datagrams ([RFC 9221](https://www.rfc-editor.org/rfc/rfc9221)). Numbers are little-endian:

| Bytes | Content |
|---|---|
| 1 | 1, for a piece of a voice |
| 1 | Session. Changes with every voice the sender joins |
| 2 | Number of the packet |
| 4 | Time of its first sample, counted at 48 kHz. Goes on while nothing is said |
| 2 | Length of the packet before, or 0 |
| 2 | Only with a packet before: samples between its beginning and this one's |
| … | The packet before, if there is one |
| … | This packet: [Opus](https://www.rfc-editor.org/rfc/rfc6716), one channel, 10 to 60 ms |

The packet before is sent along while more than 1 % of the packets get lost. A packet of a single byte marks the beginning of a pause. Datagrams that begin with a number that a client does not know are ignored.

## Shows

Whoever takes part in a voice can show something to everybody else in it, and tells them with `Show`. Nothing is sent before somebody asks for it with `Watch`. The message is sent again when something about it changes, for instance the size, and after a new connection.

Whoever cannot see it at the moment, because their window is minimised or behind another one, says that it is 0 × 0 pixels large. They still hear it, but get no pictures until they send another size. Versions before 0.6.0 do not know that, so nobody tells them.

Every picture has a stream of its own, so one that got stuck does not hold up the others. Numbers are little-endian here as well:

| Bytes | Content |
|---|---|
| 1 | 1, for something that comes with a label |
| 1 | Length of the label |
| 28 | The label of a picture, see below |
| … | The picture, at most 16 MiB, until the stream ends |

| Bytes of the label | Content |
|---|---|
| 1 | 1, for a picture |
| 1 | Format: 1 is H.264, 2 is HEVC, both with start codes. 3 is AV1 as a row of open bitstream units |
| 1 | Layer |
| 1 | 1 if it does not build on any other picture, plus 2 if it is kept, plus 4 if it is spare |
| 4 | Number of the show |
| 4 | Number of the picture in its layer |
| 8 | Microseconds since the show began |
| 2 + 2 | Width and height |
| 4 | Number of the picture on which it builds, or its own if there is none. Versions before 0.7.0 leave this out and always build on the one with the number before |

The sender decides which layer somebody gets, and going to another one begins with a picture that stands alone. When there is one, everything before it is pointless: streams that are still on their way are reset.

A picture usually builds on the last one before it in the same layer that is not spare. No other picture builds on a spare one, so whoever has no room for it does not get it, and has no trouble with the next one. Versions before 0.7.0 always get all of them, because they expect every number.

Some are kept, which means that the encoder remembers them for a while, at most three at a time. A client that has missed something names those of them that it still has, at most eight, with `Repair`. The show then goes on with a picture that builds on one of these. Everybody who has that one can use it, no matter what is missing in between, and nothing that comes later builds on anything else from before. If a client has none of them, it sends `Refresh` and gets a picture that stands alone. So does everybody else with a version before 0.7.0.

The sound of a show consists of datagrams like those of a voice, in two channels and with 20 ms each:

| Bytes | Content |
|---|---|
| 1 | 2, for a piece of the sound of a show |
| 4 | Number of the show |
| … | From the number of the packet on, everything is the same as in a voice |

Versions before 0.3.0 skip all of this. They can still talk to people who show something.

### Pieces

The line of a home can send a show to two or three people at once. When more of them watch it, they have handed it to each other since version 0.7.0. [The architecture](architecture.md#when-one-line-is-not-enough) says how that is decided. Every picture is cut then:

| Part | Where it goes |
|---|---|
| Its beginning, if the others cannot hand on everything | Straight to everybody |
| The rest, in up to 31 pieces | Every piece to somebody else, who hands it to all others |
| A spare piece: all of these laid over each other with XOR, as if the shorter ones ended with zeros | The same. It can take the place of any other piece, so one of them may get lost |

Every part has a stream of its own like a whole picture. Numbers in the label are little-endian:

| Bytes of the label | Content |
|---|---|
| 1 | 2, for a part of a picture |
| 1 | 1 if whoever gets it hands it on, otherwise 0 |
| 8 | The beginning of the ID of whoever shows it |
| 4 | Bytes of the whole picture |
| 4 | Bytes at its beginning that go straight to everybody |
| 1 | Number of pieces, without the spare one |
| 1 | Which piece it is, counted from 0. The number after the last one is the spare piece, and 255 is the beginning |
| 4 | Where it begins in the picture, 0 for the spare piece |
| 28 | The label of the picture |
| 64 | The signature of whoever shows it, for everything that is handed on |

The signature belongs to a BLAKE3 hash with the context `lanlah 2026 piece of a picture`. It covers the ID of the conversation, the time since when the show goes on (8 bytes), the label from the third byte up to the signature, and the content. So nobody can change what they hand on, and nothing can be used for another show.

**Who hands on what.** Three messages are enough for that:

| Message | Meaning |
|---|---|
| `Circle` | Whoever shows something tells those who can put pieces together about each other: the beginnings of their IDs, how many of them get pieces, and whether more would be of use. Those at the beginning of the list get pieces. The others get whole pictures, because somebody has no connection to them. An empty list means that nobody needs help any more |
| `Help` | Everybody on the list answers how much they can send, and how every way to the others is doing: what it can carry, and how much has been waiting for how long. They say that about twenty times a second while pieces arrive. Whoever does not say anything gets none, for instance because the user does not want to help |
| `Miss` | A picture is still not complete although eight later ones are. It names the pieces, and they take another way |

Only what comes from whoever shows it is handed on, and only to people in the same voice.

**How much a line can carry** is measured before anything depends on it. Whoever wants to know sends a little to several people at the same moment, in streams with a label that is a single 0. Whoever gets that reads it and forgets it. How long it takes until all of it was acknowledged says how fast it has left.

## Files

A message only names what was sent with it: the BLAKE3 hash of the content, name, size, and what kind of thing it is. Whoever wants to have it asks for it.

**Parts.** BLAKE3 is a tree, so the hash of a file also follows from the hashes of its parts. Whoever knows those can check every part on its own, no matter who has sent it and in which order they arrive. A part has 256 KiB. Files of more than 64 GiB are cut into larger ones, up to 16 MiB, so that there are never too many.

**Folders** are known by the hash of their listing. It names everything inside, with sizes and the hashes of all parts, and the parts are counted through all files.

**Who has what.** Whoever needs something tells everybody in the conversation with `Seek`, which names messages and positions. So does whoever only wants to see how it gets around, even if they have all of it. Whoever has some of it answers with `Holds`: everything, or rows of parts. Those who are still getting it themselves say so again whenever they have more, up to twice a second. Whoever only wants some files of a folder has rows of parts like that for as long as they like.

**Asking.** Every question has a QUIC stream of its own. The answer comes back in the same one:

| Question | Answer |
|---|---|
| `Listing` of a file | The hashes of its parts, 32 bytes each. A file with a single part does not need that, because both hashes are the same |
| `Listing` of a folder | Its listing |
| `Parts`: the first one, how many, and whether to send them gently | Their content |

An answer begins with a 1, or it is a single 0 if there is nothing to hand over. It only leaves while no message, voice or picture waits, so files take what is left. Whoever asks says `gently` while somebody shows something, to them or to others. Then the answer makes way as soon as there is the [shortest queue](architecture.md#voices-that-arrive-on-time), because the show may come over the same line.

Everybody is asked for 1 MiB at first, and for up to 16 MiB at a time if the answers come quickly. Whoever has the whole file is asked for what nobody else has yet, and those who are only getting it hand the rest to each other. That way, its sender often has to send no more than one copy, no matter how many people want to have it.

**Pictures** come with their width and height and a [ThumbHash](https://evanw.github.io/thumbhash/), at most 25 bytes that show their colours until they have arrived.

### Large files

From 100 MiB on, or whatever a group has [agreed on](#votes), a file is only sent once. Its sender decides who may have it, which is everybody who is connected in that moment. `Allow` tells them who else is among them, so that they can hand parts to each other, and nobody hands anything to anybody else. Whoever comes later asks the sender with `Ask`, and the answer is another `Allow`, with or without them.

What says that a file is only sent once stands between the body of a message and its [links](#the-chain), so versions before 0.5.0 can still read the message. They do not show files.

## Operations

An operation has a header (conversation, author, number, [time](#times)), a body and [links](#the-chain), and is signed as a whole. Authors number their operations in a conversation from 1 on, without a gap. The ID of an operation is a BLAKE3 hash of all that has been signed.

| Body | Who may do it |
|---|---|
| `GroupCreated` | Whoever starts the group and becomes its owner |
| `GroupChanged`, `MembersAdded`, `Pinned` | Any member |
| `MemberRemoved` | The owner, or members themselves when they leave |
| `Posted`, `Reacted` | Any member |
| `Called` | Whoever called, in a private conversation, once the call is over |
| `Edited` | The author |
| `Deleted` | The author, or the owner of the group |
| `Proposed`, `Voted` | Any member of a group, see [votes](#votes) |
| `Ordered`, `Suggested` | See [roles and rights](#roles-and-rights), since version 0.8.0 |
| `Moved` | Any member, see [plugins](#plugins), since version 0.8.0 |

This is how it is in a group in which nobody has decided anything else. Since version 0.8.0, every group can decide [who may do what](#roles-and-rights).

Everybody applies these rules on their own. An operation that breaks them has no effect, no matter who hands it over.

When two changes compete, the later one wins. A change to a message that has not arrived yet waits for it.

## Times

The time in the header of an operation is its place in the conversation. It is the current time, or just after the newest operation that its author knows, whichever is later. So an answer always comes after what it answers, and everybody sees the same order.

If the clock of one person is ahead, everybody else has to go behind that. Since version 0.5.0, an operation says in addition when it was written, in milliseconds since 1970, if that is more than a minute before its place. This stands between the body and the links as well. The order goes by the place. What is shown, for how long something is kept, and when a vote is over go by the time at which it was written.

**Whose clock is right.** Both sides send `Time` right after `Hello`, and again whenever there is something new about their clock. There is no server for that, so everybody finds out what time it is on their own:

- Clocks that are less than a minute apart say the same.
- A clock counts 2. It counts 4 if it has agreed with others before and has gone on evenly since, which a second clock shows that nobody can set.
- What counts most is the time, provided that it counts at least 3 and nothing else counts as much. So two people who know nothing about each other and disagree cannot decide it, and a third one can.
- Only those count with whom one shares a conversation.

Whoever finds out that their own clock is wrong goes by the others. Whatever claims to have been written later than now comes from a clock that is ahead. It is shown with the time of what follows it, or with the one at which it has arrived.

## The chain

Every operation names others by their ID:

| Link | What it names |
|---|---|
| `previous` | The operation by the same author with the number before |
| `seen` | The newest operations by others that the author had seen, at most 12. Those that another named one names already are left out |

The author signs these links together with everything else. So an operation fixes everything that was there when it was written, no matter who wrote that. Whoever wants to change something in the past, leave it out or slip something in would have to replace every operation that builds on it, and those are signed by others. This is what holds a blockchain together. There is no proof of work and no race for the next block, because nobody has to agree on a single order: several operations can name the same one, and a later one names them all.

The links stand at the end of an operation, behind the body: `Links` in postcard, followed by one byte with their length. Versions before 0.4.0 read the header and the body and ignore the rest, so versions can be mixed. What they write themselves has no links. It is still numbered and signed, and it is held as soon as somebody with a newer version answers.

Two things show that somebody is not honest, or that something went wrong. Both are noted and shown to the user, and the operation is kept, so that nothing gets lost:

| What | How it is noticed |
|---|---|
| An author has signed two different operations with the same number | Their IDs differ, in an operation, in a link or in what two people tell each other they hold |
| An operation claims to be older than one that it names | Their times contradict each other |

**The code** of a conversation is the beginning of a BLAKE3 hash over the newest operation of every author (ID of the author, number, ID of the operation), in the order of the authors. It fixes everything before as well. Two people who see the same code have the same history.

## Catching up

Right after `Hello`, both sides send `States`: for every conversation they share, the number and ID of the newest operation of every author. Whoever lacks something asks for it with `Fetch`, in stretches of one author's numbers and about 500 operations at a time. If several people have what is missing, each of them is asked for another part, and whoever does not answer within 20 seconds is replaced by somebody else.

`Pieces` contains two kinds of things:

| Piece | Meaning |
|---|---|
| `Op` | An operation, signed by its author |
| `Gone` | The sender does not have these operations any more: which numbers, and the ID and time of the last one |

A gap has to be proven. Right after `Gone` comes the next operation by the same author, and it names the last one of the gap. Its number says how many there were, and nobody but the author can sign it. That is why the newest operation of everybody is never forgotten. Whoever learns of a gap asks other people for the same operations, once each, and fills it if somebody still has them.

Members who have left a group get what was written until then.

**Numbers that are left out.** Somebody who has their identity on a second computer may have written something there that has not arrived here. After every start, nobody can say which number is free until somebody else has said how far they know them. Whoever writes something before that leaves out at least 10,000 numbers, and up to 16.8 million more by chance, because the other computer may do the same. The operation names `lanlah: left out` as the one before it, which are the 16 bytes of an ID, and the newest one that is here among those its author has seen. To everybody else that is an ordinary gap, handed over with `Gone`. If something was written with one of these numbers after all, it takes its place later. Since version 0.6.0, numbers that were left out do not count as operations that are gone.

## Votes

A group agrees on rules by voting, without anybody who counts. `Proposed` contains a rule, and `Voted` the ID of a proposal and whether its author agrees:

| Rule | What it is about |
|---|---|
| `Keep` | For how many days messages are kept, or for ever |
| `Room` | How much room files may take that every member keeps, in MiB |
| `Large` | From which size on a file is only sent once, in MiB |

- Everybody who was a member when something was proposed has a vote, and whoever proposes it agrees. A later vote by the same person replaces the one before.
- It is accepted as soon as more than half of all of them agree, rejected as soon as that is not possible any more, and over after 72 hours. Votes that were cast later do not count, whenever they arrive.
- The rule that was accepted last holds. All of this follows from the operations alone, so everybody comes to the same result.

A rule says what members do unless they decide otherwise on their own computer. Until there is one, messages are kept for 365 days.

Since version 0.8.0, `Suggested` lets a group vote on [orders](#roles-and-rights) in the same way. They are followed at the place of the vote that decides it.

## Roles and rights

Everybody in a group has exactly one role, and a role has rights. There is nobody who watches over that: `Ordered` contains orders, signed like everything else, and everybody goes through all of them in the order of their places and comes to the same result.

**Rights.** They travel as 64 bits, and these are their numbers. Whoever does not know one of them leaves it as it is.

| Bit | Right | Bit | Right |
|--:|---|--:|---|
| 0 | Write messages, and change the own ones | 11 | Propose something |
| 1 | Send files | 12 | Vote |
| 2 | React | 13 | Join the voice |
| 3 | Call everybody at once | 14 | Be heard there |
| 4 | Pin messages | 15 | Hear the others |
| 5 | Delete what others have written | 16 | Decide who is heard |
| 6 | Add people | 17 | Decide who hears the others |
| 7 | Remove people | 18 | Watch what others show |
| 8 | Keep somebody out, or from writing | 19 | Show something |
| 9 | Change the name and the picture | 20 | Decide who shows something |
| 10 | Change roles and rights | 21 | Bring plugins that write in the group |

**Roles.** Every group has three from the start: the owner (0) may do everything, admins (1) as well unless somebody decides otherwise, and members (2) may do 0 to 4, 6, 9, 11 to 15, 18, 19 and 21. More of them have numbers from 16 on, picked at random. A role has a rank. Whoever has a higher one stands above the others, and among owners it is whoever has been one for longer.

**Orders.** All orders of an operation are followed, or none of them if its author may not give one.

| Order | What it does | What it takes |
|---|---|---|
| `Kind` | Says what kind of group it is, which only changes what roles are called | 10 |
| `Name`, `Rank`, `Allow`, `Limit`, `End` | Name a role or make a new one, say where it stands, what it may do, how many seconds have to pass between two messages and how large a file may be, or remove it | 10, for a role below the own one |
| `Give` | Gives somebody a role | 10, for somebody below, with a role below. Only owners can make somebody an owner. Everybody can step down |
| `Except` | Lets somebody do something no matter what their role says, or not, for good, until a time, or as long as the voice goes on | For somebody below: 8 for bits 0 to 3, 16 for 13 and 14, 17 for 15, 20 for 18 and 19, and 10 for all others |
| `KeepOut` | Somebody has to leave, and nobody can add them again until then | 8, for somebody below |
| `ByVote` | Adding, removing, keeping out, changing the look or changing roles needs a vote, or not any more. Then nobody can do that alone, not even an owner | Only an owner, or a vote |
| `Hold` | What somebody has done holds after all, see below | |
| `Add`, `Remove`, `Look`, `Elect` | The same as the older operations, and somebody who becomes an owner | Only a vote |

Nobody can hand out a right that they do not have. What a vote has decided stands above everybody. A vote can only decide about what needs one, except for `Elect`: if there is no owner, or no owner has said anything for 30 days, more than half of those who can vote make somebody an owner. If nobody has the right to vote, everybody can. An owner who comes back still stands above the new one.

**When two people decide at the same time.** What somebody *says* is judged by its place: whoever could write at that point has written it. A *power* is something else, because whoever loses one could pretend to have used it before. So every operation about a group says at its end how much its author had seen of everybody (`Known`: the first 8 bytes of an ID and the number of the newest operation, for at most 256 people). When somebody loses a power, whatever they have done with it and the other one had not seen yet has no effect. If two people take something away from each other, the one who stands higher counts. Whoever has decided that sees afterwards what does not hold because of it, and `Hold` says that it does after all.

**Being kept out** is meant for people who do harm, so nothing by them counts that was not seen before. Whoever was only removed or was away can still have written something in the meantime.

**Voices and shows** leave no operations behind. Whoever sends their voice does so only if they may be heard, and only to those who may hear it. Whoever receives one plays it only if the other one may be heard. It is the same with shows. So nobody has to trust anybody else for that. An exception for as long as the voice goes on ends when everybody has left who could decide about it and was there when it was made.

**Raised hands** are not operations either. `Hand` says what somebody would like to do and since when, and `Lower` by somebody who could allow it says that this is not the moment. Being allowed to do it is an ordinary `Except`.

**The time between two messages** is only kept by everybody's own LANlah. Others could not tell for certain, because the message before may have been deleted by the time they hear of the next one. The size of files is checked by everybody.

**Versions before 0.8.0** skip all of this. They still show what was written by somebody who may not write, and they let everybody speak. Nobody else sees or hears that. `KeepOut` is followed by `MemberRemoved`, so that they also know that somebody has left.

## Plugins

Whether somebody has a plugin is nobody else's business, and nothing on the network depends on it. Only two things travel.

**Cards.** A message can have a `Card`, which a plugin draws instead of the text: the name of the plugin, the key of its author, which of its kinds it is, and up to 16 KiB that nobody but the plugin understands. It stands behind everything else in `Posted`, where older versions do not look any more. They show the text, and so does everybody who does not have the plugin. Whoever sends one needs the right to write and the right to bring plugins.

`Moved` does something with a card, in up to 1 KiB. It is signed, linked and handed on like every operation, and everybody goes through all moves of a card in the order of their places. LANlah does not know what they mean, so the plugin leaves out those that make no sense. In a group, a move takes the same right as a reaction.

**The list.** There is [a public list of plugins](https://github.com/Alyaqdhans/LANlah-plugins), which is on a website. So that people without internet have it as well, and hear of plugins that do harm, they pass it on to each other:

1. `Have` says when the own list was made. Everybody says that at the beginning, and whenever they get another one.
2. Whoever has an older one answers with `Want`.
3. `Here` is the list, with up to 1 MiB: packed with gzip, a line with the signature in hexadecimal digits, and then the list as JSON.

Its keeper signs it with Ed25519, over `LANlah list of plugins, version 1`, a line break and the JSON, and LANlah knows the key for that. So it does not matter who passes it on, and a newer list always takes the place of an older one. Nobody can send one that was not asked for. The same person can offer eight in one connection, and gets one every 20 seconds.

What a plugin can do on a computer, how its file looks and how other programs talk to LANlah is no part of this protocol. It is described in [plugins for LANlah](plugins.md).

## What is forgotten

Everybody removes what is too old from their own computer. What says who is in a group, who may do what, and what its rules are stays, and so do pinned messages. An exception that was only made for a voice can go. When a message is deleted, its content is removed everywhere, as are its other versions, whatever arrives first. Whoever never had the message itself, and only knows that it was deleted, removes what was changed about it just the same. Others learn of all of that with `Gone`. A file goes together with the last message it belongs to.

## Limits

| What | At most |
|---|---|
| Text of a message | 8000 characters |
| Name | 48 characters |
| Line about oneself | 190 characters |
| Members of a group | 100 |
| Roles in a group, and orders in an operation | 32, and 64 |
| People of whom an operation says how far they are known | 256 |
| Operations that one names | 13 |
| Card of a message, and one move | 16 KiB, and 1 KiB |
| Name of a plugin, and of a kind of cards | 40 letters, digits and hyphens |
| List of plugins | 1 MiB packed, 4 MiB unpacked |
| Files of a message | 10 |
| Name of a file | 255 characters |
| Files in a folder, and folders inside of each other | 1000000, and 100 |
| Listing of a folder | 256 MiB |
| Days that messages are kept | 36500, or for ever |
| Control message | 4 MiB |
| Picture of a show | 16 MiB |
| Pictures of one person that have not arrived completely | 48 MiB |

A client cuts or ignores whatever exceeds them.
