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
| `Sync` | What the sender holds of the conversations both share: the highest number per author |
| `Ops` | Operations the receiver lacks, and whether there are more |
| `Typing` | The sender is writing in a conversation |
| `Seen` | The sender has read a conversation up to a point |
| `Contacts` | People the sender is connected to and where they can be reached |
| `Voice` | Where the sender takes part in a voice, since when, and whether they are muted or hear nobody. Nothing when they left |
| `Decline` | The sender does not want to answer a call |
| `Show` | What the sender shows, since when, whether it is a screen or a window, and whether it can be heard. Nothing when it is over |
| `Watch` | The sender wants to watch what the receiver shows: how large, in which formats, and whether with the sound. Nothing when they do not any more |
| `Refresh` | The sender has missed pictures and needs one that does not build on any other |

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

Every picture has a stream of its own, so one that got stuck does not hold up the others. Numbers are little-endian here as well:

| Bytes | Content |
|---|---|
| 1 | 1, for something that comes with a label |
| 1 | Length of the label |
| 24 | The label of a picture, see below |
| … | The picture, at most 16 MiB, until the stream ends |

| Bytes of the label | Content |
|---|---|
| 1 | 1, for a picture |
| 1 | Format: 1 is H.264, 2 is HEVC, both with start codes. 3 is AV1 as a row of open bitstream units |
| 1 | Layer |
| 1 | 1 if it does not build on any other picture, otherwise 0 |
| 4 | Number of the show |
| 4 | Number of the picture in its layer |
| 8 | Microseconds since the show began |
| 2 + 2 | Width and height |

A picture builds on the one with the number before in the same layer. The sender decides which layer somebody gets, and going to another one begins with a picture that stands alone. When there is one, everything before it is pointless: streams that are still on their way are reset. A client that has missed something and cannot go on sends `Refresh`.

The sound of a show consists of datagrams like those of a voice, in two channels and with 20 ms each:

| Bytes | Content |
|---|---|
| 1 | 2, for a piece of the sound of a show |
| 4 | Number of the show |
| … | From the number of the packet on, everything is the same as in a voice |

Versions before 0.3.0 skip all of this. They can still talk to people who show something.

## Operations

An operation has a header (conversation, author, number, time) and a body, and is signed as a whole:

| Body | Who may do it |
|---|---|
| `GroupCreated` | Whoever starts the group and becomes its owner |
| `GroupChanged`, `MembersAdded`, `Pinned` | Any member |
| `MemberRemoved` | The owner, or members themselves when they leave |
| `Posted`, `Reacted` | Any member |
| `Called` | Whoever called, in a private conversation, once the call is over |
| `Edited` | The author |
| `Deleted` | The author, or the owner of the group |

Everybody applies these rules on their own. An operation that breaks them has no effect, no matter who hands it over.

When two changes compete, the later one wins. A change to a message that has not arrived yet waits for it.

## Limits

| What | At most |
|---|---|
| Text of a message | 8000 characters |
| Name | 48 characters |
| Line about oneself | 190 characters |
| Members of a group | 100 |
| Control message | 4 MiB |
| Picture of a show | 16 MiB |
| Pictures of one person that have not arrived completely | 48 MiB |

A client cuts or ignores whatever exceeds them.
