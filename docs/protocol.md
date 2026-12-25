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

The packet before is sent along while more than 1 % of the packets get lost. A packet of a single byte marks the beginning of a pause. Datagrams that begin with another number are ignored.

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

A client cuts or ignores whatever exceeds them.
