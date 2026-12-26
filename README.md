<div align="center">

<img src="assets/icon/lanlah-256.png" width="120" alt="The icon of LANlah">

# LANlah

**One line between you and everyone on your network.**

Voice, screen sharing, files and chat that go straight from one computer to the other.<br>
No server, no account, no internet needed. Written in Rust for Windows, macOS and Linux.

[![Checks](https://img.shields.io/github/actions/workflow/status/Alyaqdhans/LANlah/checks.yml?branch=main&style=flat-square&label=checks&labelColor=182120&logo=githubactions&logoColor=white)](https://github.com/Alyaqdhans/LANlah/actions/workflows/checks.yml)
[![Release](https://img.shields.io/github/v/release/Alyaqdhans/LANlah?style=flat-square&label=release&labelColor=182120&color=9f4417&logo=github&logoColor=white)](https://github.com/Alyaqdhans/LANlah/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Alyaqdhans/LANlah/total?style=flat-square&label=downloads&labelColor=182120&color=9f4417)](https://github.com/Alyaqdhans/LANlah/releases)
[![Last change](https://img.shields.io/github/last-commit/Alyaqdhans/LANlah?style=flat-square&label=last%20change&labelColor=182120&color=9f4417)](https://github.com/Alyaqdhans/LANlah/commits/main)
[![License](https://img.shields.io/github/license/Alyaqdhans/LANlah?style=flat-square&labelColor=182120&color=9f4417&logo=gnu&logoColor=white)](LICENSE)

[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-9f4417?style=flat-square&labelColor=182120&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZiI%2BPHBhdGggZD0iTTMgM2g4LjV2OC41SDN6TTEyLjUgM0gyMXY4LjVoLTguNXpNMyAxMi41aDguNVYyMUgzek0xMi41IDEyLjVIMjFWMjFoLTguNXoiLz48L3N2Zz4%3D)](#install)
[![macOS](https://img.shields.io/badge/macOS-11%20and%20later-9f4417?style=flat-square&labelColor=182120&logo=apple&logoColor=white)](#install)
[![Linux](https://img.shields.io/badge/Linux-x86--64%20%7C%20ARM64-9f4417?style=flat-square&labelColor=182120&logo=linux&logoColor=white)](#install)
[![Languages](https://img.shields.io/badge/speaks-English%20%7C%20Arabic-9f4417?style=flat-square&labelColor=182120)](README.ar.md)

[![Rust](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FAlyaqdhans%2FLANlah%2Fmain%2Frust-toolchain.toml&query=%24.toolchain.channel&label=Rust&style=flat-square&labelColor=182120&color=9f4417&logo=rust&logoColor=white)](rust-toolchain.toml)
[![iced and wgpu](https://img.shields.io/badge/window-iced%20%2B%20wgpu-9f4417?style=flat-square&labelColor=182120&logo=webgpu&logoColor=white)](#the-window)
[![QUIC](https://img.shields.io/badge/network-QUIC-9f4417?style=flat-square&labelColor=182120)](#formats-and-standards)
[![Encryption](https://img.shields.io/badge/encryption-TLS%201.3%20%2B%20ML--KEM-9f4417?style=flat-square&labelColor=182120)](#security-and-privacy)
[![Video](https://img.shields.io/badge/video-AV1%20%7C%20HEVC%20%7C%20H.264-9f4417?style=flat-square&labelColor=182120)](#formats-and-standards)
[![Voice](https://img.shields.io/badge/voice-Opus-9f4417?style=flat-square&labelColor=182120)](#formats-and-standards)

[**Download**](https://github.com/Alyaqdhans/LANlah/releases/latest) ·
[User guide](docs/guide.md) ·
[How it works](#how-it-works) ·
[Formats](#formats-and-standards) ·
[Roadmap](#roadmap) ·
[Questions](#questions) ·
[Discussions](https://github.com/Alyaqdhans/LANlah/discussions) ·
[العربية](README.ar.md)

</div>

![A group conversation in LANlah](docs/pictures/chat.png)

LANlah finds the people on your network and connects you to them directly. That can be the network at home, at a LAN party or in the office, and just as well a virtual one such as Radmin VPN, Tailscale or ZeroTier. What you say, write and show is encrypted on the way, and it is kept nowhere but on the computers of the people you talk to.

<details>
<summary><b>Contents</b></summary>

- [Why another chat program](#why-another-chat-program)
- [What it does](#what-it-does)
- [What it looks like](#what-it-looks-like)
- [Install](#install)
- [First steps](#first-steps)
- [Virtual networks](#virtual-networks)
- [How it works](#how-it-works)
  - [Finding each other](#finding-each-other)
  - [Voices that arrive on time](#voices-that-arrive-on-time)
  - [Screens](#screens)
  - [Files and pictures](#files-and-pictures)
  - [Messages without a server](#messages-without-a-server)
  - [The window](#the-window)
- [Formats and standards](#formats-and-standards)
- [What every system does in its own way](#what-every-system-does-in-its-own-way)
- [In numbers](#in-numbers)
- [Security and privacy](#security-and-privacy)
- [Settings](#settings)
- [Build it yourself](#build-it-yourself)
- [Where things are](#where-things-are)
- [How it is tested](#how-it-is-tested)
- [Roadmap](#roadmap)
- [Questions](#questions)
- [Help and contributing](#help-and-contributing)
- [Thanks](#thanks)
- [License](#license)

</details>

## Why another chat program

People who sit in the same house, or in the same virtual network, usually talk through a computer on another continent. Their voices make the trip twice, their messages stay there, and when the internet is gone, so is the conversation.

LANlah takes the short way.

| | LANlah | Chat services in the cloud | A voice server of your own |
|---|---|---|---|
| **Account** | None | Needed | Often a password |
| **Server** | None | Theirs | Yours, and it has to be on |
| **Without the internet** | Works | Does not work | Works in the local network |
| **Where messages are** | With the people who wrote and received them | On their servers | On your server |
| **Changing what was written** | Everybody would notice | You have to trust them | You have to trust whoever runs it |
| **Quality of a shown screen** | What your network can carry | Often depends on what you pay | Depends on the program |
| **How large a file can be** | As large as you like | Often depends on what you pay | Depends on whoever runs it |
| **When somebody is away** | Messages wait, and any member can pass them on | The server keeps them | The server keeps them |
| **Everybody has to be** | On one network, real or virtual | Online | Able to reach the server |
| **On a phone** | Not possible | Yes | Usually |

## What it does

### Talk

- Every group has a voice to join and leave whenever you like, and a single person can be called.
- Echo and noise are removed, everybody is about equally loud, and nothing is sent while nobody speaks.
- **Voices go first.** They stay clear while others show their screens over the same connection.
- Talk when you speak, while you hold a key, or always. The key also works while a game is in front, on Windows and macOS.
- Set how loud every single person is, from nothing to twice as loud.
- **See live how every connection is doing:** how long packets take, how much that varies, what gets lost, and what all of it means.

### Show your screen

- A whole screen or a single window, with its sound, and several people at the same time.
- Letters stay sharp and games stay fluent, because LANlah notices what is shown and encodes each in its own way.
- Everybody gets as much as their connection can carry. Somebody with a slow one does not spoil it for the others.
- Watch several shows next to each other, on the whole screen, or in a window of its own that stays in front of your game.

### Write

- Groups of up to 100 people, and private chats.
- **All of Markdown:** titles, lists, tasks to tick, tables, quotes, links, and code in the colours of its language. The text looks right while you write it, and there is a control for everything, so nobody has to know the signs.
- Replies, reactions, editing, deleting, pinned messages and read receipts.
- Search that finds any part of a word, in Arabic and English.
- Write to people who are away. The message arrives as soon as both of you are online, or another member of the group passes it on.

### Send files

- **Files and folders of any size,** as fast as your network is. Drop them into the window, or paste a picture.
- **From several people at once.** Whoever has a part of a file already hands it on, so the one who sends it to a whole group often has to send it only once.
- Every part is checked, and after an interruption or a restart it goes on from there.
- **See exactly what happens,** if you like. A small arrow opens the details of a file: who has which parts, what moves between whom at this moment, and how fast.
- **Pictures stand in the conversation,** also those that move, and open with all the room there is.
- **No disk is ever full.** Small files get 5 GB and make room for new ones by themselves. Large ones are sent once, to those who are there, and everybody else can ask for them.
- Voices and screens go first. A file takes what is left.

### Rely on it

- **Nobody can change the past.** Everybody signs what they write, and names what was there before it. So a conversation holds together like a chain, and whoever changes, removes or slips in something breaks it for all to see. No server, no coins, no mining.
- **Catch up with progress.** Whoever comes back gets what they have missed from several people at once, sees how far it is, and starts reading at the first new message.
- **Groups decide together.** Anybody can propose for how long a group keeps its messages, and more than half of the members have to agree.
- **It does not grow for ever.** Messages are kept for a year, unless you or your group decide otherwise. The settings say how much room each conversation takes.
- **A wrong clock is noticed.** LANlah compares the clocks of everybody who is connected, tells you if yours is wrong, and goes by the others.

### Find each other

- Open it, and whoever else has it open appears within seconds. No address, no invitation.
- Works on every network your computer is attached to, at the same time.
- Know one person, and you are introduced to everybody they know, even where a network carries no announcements.

### Make it yours

- English and Arabic, with a fully mirrored window and text that mixes both.
- Light and dark, four kinds of paper, six colours for the line, any size from 75 to 175 %.
- **Choose the graphics adapter from a list, as in a game.** On a laptop, the integrated one saves battery.

### Stay out of the way

- The installer has 16 MB. While nothing happens, LANlah uses no processor time.
- One program, no browser inside, no service in the background, nothing that reports home.

Next come [notifications, a tray icon and more](https://github.com/Alyaqdhans/LANlah/milestone/5).

## What it looks like

In Arabic, خط (*khatt*) means both line and lettering. The window is made of those two and nothing else: letters, and one line that runs from the person you talk to down to where you write. The line is whole while you are connected, it is cut when somebody leaves, and it swings below whoever is heard. [Why it looks like this](docs/design.md).

![Four people talk to each other, and the line swings below the one who is heard](docs/pictures/voice.png)

Whoever is in a voice stands on the line, and it swings below the one who is talking.

![Two people show something at the same time. Their pictures hang from the line](docs/pictures/show.png)

What they show is let down from the line. Pull the rod to make it larger, push it up when you have seen enough.

![Files stand on lines. The line below a film is as long as what has arrived of it](docs/pictures/files.png)

A file stands on a line as well, and that is as long as what has arrived.

![The details of a file. Everybody has a line for the whole of it, solid where they have parts, and the parts that move at the moment are coloured](docs/pictures/file-details.png)

If you want to know more, press the small arrow. Everybody has a line that stands for the whole file, solid where they have parts already. What moves at this moment is coloured. Here, four people hand the parts of a film to each other.

<table>
<tr>
<td width="50%"><img src="docs/pictures/home.png" alt="Everybody who is online stands on the line"></td>
<td width="50%"><img src="docs/pictures/arabic.png" alt="The same in Arabic, mirrored, in the light theme"></td>
</tr>
<tr>
<td>Whoever is online stands on the line.</td>
<td>In Arabic everything is mirrored.</td>
</tr>
<tr>
<td><img src="docs/pictures/pictures.png" alt="Pictures in a conversation, next to each other"></td>
<td><img src="docs/pictures/viewer.png" alt="One picture with all the room there is, and the others below it"></td>
</tr>
<tr>
<td>Pictures come by themselves and stand next to each other.</td>
<td>One of them, with all the room there is.</td>
</tr>
<tr>
<td><img src="docs/pictures/writing.png" alt="A list and a table being written, and above them what others are going to see"></td>
<td><img src="docs/pictures/connections.png" alt="Every connection has a line that shows how long packets take"></td>
</tr>
<tr>
<td>Something long gets all the room, and shows what others are going to see.</td>
<td>How every connection is doing at the moment.</td>
</tr>
<tr>
<td><img src="docs/pictures/chain.png" alt="Everybody has a row, and a thread leads from each entry to those before it"></td>
<td><img src="docs/pictures/catching-up.png" alt="The line below the conversation is as long as what has arrived"></td>
</tr>
<tr>
<td>What holds a group together: a thread, woven between its people.</td>
<td>After an absence, the line grows as far as messages have arrived.</td>
</tr>
<tr>
<td><img src="docs/pictures/away.png" alt="The line is cut, two messages wait on it"></td>
<td><img src="docs/pictures/graphics.png" alt="The list of graphics adapters"></td>
</tr>
<tr>
<td>Omar is away: the line is cut, and two messages wait on it.</td>
<td>Choose which graphics adapter is used.</td>
</tr>
</table>

## Install

Get the file for your system from the [latest release](https://github.com/Alyaqdhans/LANlah/releases/latest).

| System | Files | Needs |
|---|---|---|
| Windows 10 and 11 | `setup.exe`, `msi`, portable `zip` | x86-64 |
| macOS 11 and later | `dmg` | Apple or Intel. macOS 14 to show your own screen |
| Linux | `AppImage`, `deb`, `rpm`, `tar.gz` | x86-64 or ARM64, Wayland or X11, and a system that is not older than Ubuntu 22.04 |

The files are not signed with a paid certificate, which is why Windows and macOS ask once before they open them. You can [prove](#security-and-privacy) that a file was built from this code.

<details open>
<summary><b>Windows 10 and 11</b></summary>

1. Run `LANlah-…-windows-x64-setup.exe`. If Windows says that it protected your PC, choose **More info** and **Run anyway**.
2. When the Windows firewall asks, allow **private and public** networks. Windows counts most virtual networks as public.

Other ways:

- **For everybody on a computer, or for many computers:** the MSI package `LANlah-…-windows-x64.msi` needs an administrator, asks nothing and opens the firewall by itself. `msiexec /i LANlah-…-windows-x64.msi /qn` installs or updates it silently.
- **Without installing:** the portable version is a single program.

</details>

<details>
<summary><b>macOS 11 and later</b></summary>

1. Open `LANlah-…-macos-universal.dmg` and drag LANlah into Applications.
2. Open it. macOS refuses the first time. Go to **System Settings → Privacy & Security** and choose **Open Anyway**.
3. Allow it to find devices on local networks, and to use the microphone when you want to talk. Showing your screen needs macOS 14 or later, but no permission.

</details>

<details>
<summary><b>Linux</b></summary>

- **Any distribution:** make the AppImage executable and run it.
- **Debian and Ubuntu:** `sudo apt install ./lanlah_…_amd64.deb`
- **Fedora, RHEL 10 and relatives:** `sudo dnf install ./lanlah-….x86_64.rpm`
- **openSUSE:** `sudo zypper install --allow-unsigned-rpm ./lanlah-….x86_64.rpm`

If a firewall is active, allow UDP on the ports 47101 and 47110 to 47119. Showing your screen on Wayland uses PipeWire and the portal of your desktop, which nearly every distribution brings along.

</details>

## First steps

1. **Open LANlah** and enter your name. That is the whole registration.
2. **Look at the list.** Whoever has it open on the same network is there after a few seconds. Press a name to write, or the telephone to call.
3. **Press the plus sign** to start a group. Press the sound waves next to its name to open its voice, and the screen with the arrow to show something.

Nobody there? The [guide](docs/guide.md#when-something-does-not-work) goes through the reasons one by one. It is usually the firewall.

## Virtual networks

For friends who live somewhere else. A virtual network makes their computers look as if they were next to yours.

| Network | What to do |
|---|---|
| Radmin VPN, Hamachi, ZeroTier | Join the same network there and open LANlah. That is all |
| Tailscale | Nothing. LANlah asks Tailscale who is online |
| WireGuard, OpenVPN and others | Add your friend's address with the plus sign. One of you is enough |

Networks you do not want to use can be switched off one by one. More in the [user guide](docs/guide.md#virtual-networks).

## How it works

Every LANlah has one encrypted connection to every other one it can reach. Voices, screens, files and messages share it, and nothing else is involved.

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart LR
    you(["You"])
    you <--> rayan["Rayan, on the same Wi-Fi"]
    you <--> salim["Salim, through Tailscale"]
    you <--> omar["Omar, through Radmin VPN"]
```

What follows is the short version. The long one is in [the architecture](docs/architecture.md), and every byte on the network is described in [the protocol](docs/protocol.md).

### Finding each other

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
sequenceDiagram
    participant A as You
    participant B as Somebody new
    B->>A: Beacon to everybody: I am here (42 bytes, UDP)
    A->>B: Beacon back, only to them
    A->>B: QUIC connection. Both prove that they own their key
    B-->>A: Name, version, whether they want to be reached
    A-->>B: What I have of our conversations
    B-->>A: The messages you lack, signed by whoever wrote them
    A-->>B: Other people I know on this network
```

- Beacons go out as broadcast, as multicast, to every computer that Tailscale knows, and to addresses you have entered.
- A beacon is only a hint. Who somebody is, is decided by their key: your identity *is* an Ed25519 key pair, so nobody has to vouch for you, and nobody can give your name to someone else.
- There is exactly one connection per pair. If both sides dial at the same time, they agree on which one stays.

### Voices that arrive on time

A voice is worth nothing when it comes late. An ordinary download fills the queue in front of the slowest part of a connection, and everything behind it waits. LANlah avoids the queue instead of waiting in it.

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart TB
    subgraph yours["Your computer"]
        direction LR
        mic(["Microphone"]) --> clean["Echo and noise<br>are removed"] --> gate{"A voice?"}
        gate -->|"yes"| opus["Opus"]
        gate -->|"no"| rest["Nothing is sent"]
    end
    subgraph theirs["Everybody else's"]
        direction LR
        jitter["Jitter buffer<br>for every person"] --> mix["Mixed<br>and limited"] --> out(["Speakers"])
    end
    yours -->|"before everything else on the line"| theirs
```

- **Its own congestion control** measures how long packets wait on the way and keeps that at a few milliseconds. It finds out what a connection can carry, and holds its ground next to a program that fills the queue.
- **Order of importance:** voices, then messages and screens, and files at the very end. What has to wait waits in your computer, where a voice can still overtake it.
- **Lost packets:** when more than 1 % get lost, every packet carries the one before it as well. Whatever is still missing is filled in so that you hardly hear it.
- Sound has a thread of its own that works in steps of ten milliseconds, before everything else on the computer.

### Screens

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart TB
    subgraph yours["Your computer"]
        direction LR
        screen(["Screen or<br>window"]) --> kind{"What is<br>shown?"}
        kind -->|"text"| cpu["AV1 on the processor,<br>every pixel keeps its colour"]
        kind -->|"movement"| gpu["AV1, HEVC or H.264 on<br>the graphics adapter"]
        cpu --> director[["Director"]]
        gpu --> director
    end
    yours -->|"as much as fits"| fast(["Viewers"])
    yours -->|"a lighter version"| slow(["Viewer with a slow line"])
    fast -.->|"room left"| yours
    slow -.->|"room left"| yours
```

- **Two kinds of pictures.** Letters need every pixel, games need sixty pictures a second. LANlah watches what is shown and changes over by itself.
- **The newest format that everybody who watches can show.** AV1 comes with LANlah, so it always works. HEVC and H.264 are used where the graphics adapters of both sides are better at them.
- **Ten times a second,** the director looks at what every connection has room for and tells the encoder how many bits there are.
- **As early as possible.** Every picture travels in a stream of its own. A lost one does not hold up the others, and nothing is held back on purpose.
- Nothing is captured or encoded while nobody watches, and nobody gets a picture without asking for it.

### Files and pictures

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%

flowchart LR
    sender(["Salim sends<br>a film"]) -->|"parts 1, 4, 7 …"| maya(["Maya"])
    sender -->|"parts 2, 5, 8 …"| omar(["Omar"])
    sender -->|"parts 3, 6, 9 …"| you(["You"])
    maya <-->|"what the other<br>one lacks"| omar
    omar <-->|"what the other<br>one lacks"| you
```

- **A file is known by its content,** by the BLAKE3 hash that its sender has signed. That hash follows from those of its parts, so every part can be checked as soon as it is there, no matter who has sent it.
- **Everybody hands on what they have.** Whoever has all of it is asked for what nobody else has yet. So the film above leaves Salim's computer about once, and not three times.
- **Going on is easy,** because everybody knows which parts are missing. That works after a broken connection, after a restart, and with other people than before.
- **Pictures** come with a few bytes that describe their colours, so they have their place before they arrive. No decoder for them is written in C, and one that stumbles does not take LANlah along.

### Messages without a server

A conversation is not a list of messages but a log of operations: *posted*, *edited*, *reacted*, *member added*. Every author numbers and signs their own. That is why

- two computers find out what the other one lacks by comparing the newest one of every author,
- a message can come from any member, because its signature proves who wrote it,
- the same operations lead to the same conversation, no matter in which order they arrive.

Every operation also names those before it by their fingerprint: the last one by its author, and the newest ones by others. The signature covers that as well.

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart RL
    settled["Salim: Then it is settled"] -->|"names"| maya["Maya: I am in"]
    settled -->|"names"| omar["Omar: Me too"]
    maya -->|"names"| salim["Salim: Who is in for Friday?"]
    omar -->|"names"| salim
```

Whoever wanted to change Salim's question would have to change everything that came after it, and others have signed that. This is what holds a blockchain together. LANlah does it without blocks and without mining, because nobody has to agree on a single order: Maya and Omar may write at the same time, and the next message names both.

- **What is too old is forgotten,** a little at a time. The gap stays provable, because the entry behind it names the last one of it.
- **Votes** are operations too. Everybody counts them on their own and comes to the same result, so there is nobody who has to be trusted with counting.
- Clocks of computers are never quite right, so times are hybrid logical clocks. They look like normal time, but an answer always comes after what it answers. And because everybody tells everybody else what their clock says, one that is a year ahead is noticed at once and takes nobody along.

### The window

LANlah has no browser inside. It draws its window itself, on the graphics adapter you choose, and only when something changes: with [iced](https://iced.rs) and [wgpu](https://wgpu.rs), through Direct3D 12, Vulkan, Metal or OpenGL. Text fields that mix Arabic and English, mirrored layouts, the line, and lists that keep their place while messages arrive above and below are its own work.

The window never waits for the network or the disk, because everything else happens in an engine on threads of its own.

## Formats and standards

The newest that really works on both sides, and an older one only where it is still needed.

| For | What is used | Details |
|---|---|---|
| **Transport** | QUIC ([RFC 9000](https://www.rfc-editor.org/rfc/rfc9000)) over UDP | One connection per pair. Voices go as datagrams ([RFC 9221](https://www.rfc-editor.org/rfc/rfc9221)), everything else in streams |
| **Encryption** | TLS 1.3 ([RFC 8446](https://www.rfc-editor.org/rfc/rfc8446)) | Key exchange X25519MLKEM768, which is meant to resist quantum computers as well |
| **Identity** | Ed25519, raw public keys ([RFC 7250](https://www.rfc-editor.org/rfc/rfc7250)) | No certificates, nobody to ask |
| **Congestion control** | Its own, based on delay | Keeps queues at a few milliseconds |
| **Voice** | Opus ([RFC 6716](https://www.rfc-editor.org/rfc/rfc6716)) | 48 kHz, 16 to 128 kbit/s, packets of 10 to 60 ms. 64 kbit/s and 20 ms unless you choose otherwise |
| **Sound of a screen** | Opus, stereo | 64 to 256 kbit/s |
| **Echo, noise, level** | The audio processing of WebRTC, in Rust | RNNoise tells voices from everything else |
| **Late and lost sound** | NetEq, the jitter buffer of WebRTC | One for every person |
| **Text on a screen** | AV1, 4:4:4 | libaom, with its tools for screen content |
| **Movement on a screen** | AV1, HEVC or H.264, 4:2:0 | The encoder of the graphics adapter |
| **Showing pictures** | rav1d for AV1, the system for HEVC and H.264 | rav1d is dav1d in Rust |
| **Files** | BLAKE3, a tree of parts with 256 KiB each | Every part is checked on its own. Several people can send different ones at the same time |
| **Pictures in the chat** | JPEG XL, AVIF, WebP, PNG, JPEG, GIF, BMP, TIFF, ICO, QOI | Pasted ones become JPEG XL, which loses nothing. [ThumbHash](https://evanw.github.io/thumbhash/) shows their colours until they are there |
| **Messages** | [postcard](https://postcard.jamesmunns.com/wire-format), signed with Ed25519 | Each names those before it. Older versions skip what they do not know |
| **Hashes** | BLAKE3 | Every message, every file and every conversation is named by one, which is what the chain is made of |
| **History and search** | SQLite with FTS5 | Trigrams find any part of a word, which Arabic needs |
| **Settings** | TOML | Can be read and changed with any editor |
| **Finding people** | Its own beacon of 42 bytes | Broadcast, multicast, Tailscale, or an address |

**Why JPEG XL?** It keeps every pixel of a copied picture, is written in a few hundredths of a second, and [Chrome](https://developer.chrome.com/blog/jpeg-xl-in-chrome) and [Firefox](https://www.neowin.net/news/google-chrome-155-brings-support-for-jpeg-xl-jxl) have learned it as well, with the same decoder. For programs that have not, **Save as** makes a PNG of it.

**Why is H.264 in there, when it is that old?** Because the graphics adapters of many computers cannot encode anything newer fast enough for a game. As soon as everybody who watches can show HEVC or AV1, that is what they get.

## What every system does in its own way

| | Windows | macOS | Linux |
|---|---|---|---|
| **Choosing what to show** | A list with small pictures | The window of the system | The dialog of the desktop on Wayland, a list on X11 |
| **Capturing** | Desktop Duplication, Windows Graphics Capture | ScreenCaptureKit | PipeWire on Wayland, shared memory on X11 |
| **Encoding movement** | Media Foundation | VideoToolbox | The processor, [for now](https://github.com/Alyaqdhans/LANlah/issues/45) |
| **Sound of a screen** | WASAPI, for the programs concerned | ScreenCaptureKit | PipeWire or PulseAudio |
| **Microphone and speakers** | WASAPI | Core Audio | PipeWire, PulseAudio or ALSA |
| **Drawing the window** | Direct3D 12, Vulkan, OpenGL | Metal | Vulkan, OpenGL |
| **Key to talk while a game is in front** | Yes | Yes | [Not yet](https://github.com/Alyaqdhans/LANlah/issues/29) |

On Windows and macOS, a picture never leaves the graphics adapter between the screen and the encoder.

## In numbers

**How late things arrive.** Real clients, each in a network of its own that is as slow as that of a real home. Milliseconds from the microphone or screen of one person to the speakers or window of another, without the devices themselves. The first number is the usual one, the second holds for all but 5 %, and both are those of whoever had the most trouble:

| Meeting | Voices | Pictures | Pictures for each viewer | A file for everybody else |
|---|---|---|---|---|
| Local network, 4 people, 2 screens | 68, 85 ms | 42, 61 ms | 12 Mbit/s | |
| 20 Mbit/s up and 50 down, 4 people, 2 screens | 85, 86 ms | 66, 106 ms | 4.4 Mbit/s | |
| The same, 5 people who all show something | 118, 126 ms | 92, 208 ms | 2.1 to 2.6 Mbit/s | |
| The same, 4 people, one of them sends a file | 85, 86 ms | | | 16.6 Mbit/s each |
| The same, 4 people, one of them shows a screen and sends a file | 84, 89 ms | 69, 79 ms | 5.1 Mbit/s | 1.9 Mbit/s each |
| 200 Mbit/s, 4 people, one screen, two files | 68, 70 ms | 41, 47 ms | 12 Mbit/s | 44 to 73 Mbit/s each |
| One wireless network, 5 people, 3 screens | 72, 96 ms | 121, 163 ms | 3.3 Mbit/s | |
| One of 3 viewers has only 4 Mbit/s | 96, 97 ms | 90, 101 ms | 3.1 and 12 Mbit/s | |

No voice lost anything that could be heard. [`scripts/meeting.py`](scripts/meeting.py) repeats this on any Linux computer.

**A voice next to everything else.** The time that 99 % of its packets need at most, in a simulated network with the real QUIC code:

| Situation | The way alone | LANlah | Usual congestion control |
|---|---|---|---|
| 10 Mbit/s up, with a video and a file | 20 ms | 28 ms | 272 ms |
| 5 people, 2 videos, 3 files | 16 ms | 23 ms | up to 286 ms |
| 4 people hand a file to each other | 16 ms | 26 ms | 221 ms |
| 3 viewers who want more than the line can carry | 20 ms | 34 ms | 106 ms |

Files pay little for that: in the third situation, they arrive with 67 Mbit/s in all. Usual congestion control reaches 75.

**What it costs.** On a laptop with an Intel Core i7-10750H and its integrated graphics:

| What | How much |
|---|---|
| Installer | 16 MB |
| Processor while nothing happens | 0 % |
| Processor in a voice, or while watching a screen | 10 to 20 % of one core |
| Memory while watching a screen | 160 to 195 MB |
| A short message on the disk, with everything around it | 360 bytes |
| Catching up with 10,000 messages in the same network | about 1.2 seconds |

## Security and privacy

| Protected | How |
|---|---|
| Everything on the way | TLS 1.3, with new keys for every connection and a key exchange that is meant to resist quantum computers |
| Who you talk to | Everybody proves that they own the key that is their ID. It never leaves their computer |
| Messages that others pass on | Signed by their author. Nobody can change them |
| Files | Every part is checked against what the sender has signed. Only members of the conversation get them |
| The past of a conversation | Every message names those before it, so whatever is changed, left out or slipped in does not fit any more |
| Your computer | A damaged picture or sound from somebody else ends that picture or sound, not the program |
| The program itself | Built on GitHub from this code, with checksums and [attestations](https://docs.github.com/en/actions/concepts/security/artifact-attestations) |

- **There is nothing to collect.** No telemetry, no analytics, no crash reports, no server that could be asked.
- The history on your disk is not encrypted. Use the encryption of your system if you need that.
- On a public network, switch off **Visible to people nearby**, and only people you know can find you.

`gh attestation verify <file> --repo Alyaqdhans/LANlah` proves that a download was built from this code. [What is protected and what is not](SECURITY.md) says more, and how to report a problem.

## Settings

| Page | What is there |
|---|---|
| **You** | Name, a line about you, your ID |
| **Look** | Language, light or dark, paper, colour of the line, size, space between messages, clock, movement |
| **Chat** | What Enter does, read receipts, whether others see that you write, the controls for formatting |
| **Files** | What comes without asking, room for small and for large files, from which size on a file is large, folder for downloads, limits for the speed, whether details are open |
| **Voice** | Microphone, speakers, volumes, a test, when you are heard and from which volume on, key to talk, echo, noise, level, bitrate, length of packets, buffer |
| **Showing** | Text or movement, height, pictures per second, bitrate, pointer, sound and its bitrate, whether windows stay in front |
| **Graphics** | The list of adapters, the graphics interface, whether to wait for the screen |
| **Network** | Visibility, which networks are used, addresses, ports, whether to go by the clocks of the others |
| **Storage** | How much room messages and files take, for how long messages are kept, the same for every single conversation, folder with all data |
| **About** | Version, source code, licenses of everything inside |

Everything applies as soon as you change it, except for the graphics adapter, and is kept in one [TOML](https://toml.io) file.

<details>
<summary><b>On the command line</b></summary>

```
lanlah --data <folder>       Keep everything in this folder. Several copies can run
                             side by side with a folder each
lanlah --version             Print the version
lanlah --help                Print all options
```

</details>

<details>
<summary><b>Where your data is</b></summary>

| System | Data | Settings |
|---|---|---|
| Windows | `%LOCALAPPDATA%\LANlah\data` | `%APPDATA%\LANlah\config` |
| macOS | `~/Library/Application Support/LANlah` | the same |
| Linux | `~/.local/share/lanlah` | `~/.config/lanlah` |

`identity.key` is who you are. Copy it to a new computer to stay the same person, and do not give it to anybody.

</details>

## Build it yourself

You need [Rust](https://rustup.rs), [CMake](https://cmake.org), [NASM](https://nasm.us), Perl and a C compiler.

| System | What to install besides Rust |
|---|---|
| Windows | Visual Studio Build Tools, CMake, NASM. Perl comes with Git |
| macOS | Command Line Tools, `brew install cmake nasm` |
| Debian, Ubuntu | `sudo apt install build-essential cmake nasm libasound2-dev` |

```sh
git clone https://github.com/Alyaqdhans/LANlah
cd LANlah
cargo run --release
```

To try it alone, let four simulated people join you. They write, talk and show something:

```sh
cargo run --package lanlah-engine --example company friends
```

## Where things are

LANlah is a workspace of ten crates. The arrows between them only point one way, so each can be read and tested on its own.

| Crate | What it does |
|---|---|
| [`lanlah-app`](crates/lanlah-app) | The window |
| [`lanlah-engine`](crates/lanlah-engine) | Everything LANlah does, without a window |
| [`lanlah-net`](crates/lanlah-net) | Finding people, connections, congestion control, and who gets which pictures |
| [`lanlah-audio`](crates/lanlah-audio) | Records, cleans, encodes, repairs and plays sound |
| [`lanlah-video`](crates/lanlah-video) | Captures, encodes and decodes screens |
| [`lanlah-files`](crates/lanlah-files) | Cuts files into parts, checks them, and puts them together again |
| [`lanlah-pictures`](crates/lanlah-pictures) | Opens pictures of all kinds, and writes those that are pasted |
| [`lanlah-store`](crates/lanlah-store) | History, contacts and search |
| [`lanlah-shield`](crates/lanlah-shield) | Keeps the program alive when a decoder stumbles over what others send |
| [`lanlah-wire`](crates/lanlah-wire) | Identifiers, keys, signed operations and messages. No input or output at all |

| Folder | What is in it |
|---|---|
| [`docs`](docs) | The [guide](docs/guide.md), the [architecture](docs/architecture.md), the [protocol](docs/protocol.md) and the [design](docs/design.md) |
| [`packaging`](packaging) | Installers and packages for every system |
| [`scripts`](scripts) | Tests with real windows and real networks |
| [`assets`](assets) | Fonts, icons and their licenses |

## How it is tested

GitHub does this on Windows, macOS and Linux for every change:

- **More than 500 tests,** some of them with random input for whatever must hold for any input. For the chain, four people write, delete, vote, forget and meet, in an order that is new every time, and have to end up with the same.
- **Complete clients that talk to each other.** Their microphones exist only in memory. Everybody hums a tone of their own, and the test listens who is heard. What they show are dunes with a number in the corner that says which picture arrived.
- **33 simulated networks** with rates, buffers, delay, loss and pauses, in which a minute passes in a moment.
- **A walk through the real application** in both languages, together with four simulated people. It takes 65 pictures.
- Lints, formatting, and the licenses and known problems of all dependencies.

Before a version is published, every package is built, installed, started and removed again.

## Roadmap

| Version | What it brings | |
|---|---|---|
| [0.1.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.1.0) | Chat | Released |
| [0.2.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.2.0) | Voice | Released |
| [0.2.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.2.1) | RPM and MSI packages | Released |
| [0.3.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.3.0) | Screen sharing | Released |
| [0.3.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.3.1) | See live how connections are doing. Write with all of Markdown | Released |
| [0.4.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.4.0) | Groups whose messages form a chain that nobody can change. Catching up with progress, a history that does not grow for ever, votes on the rules of a group | Released |
| [0.5.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.5.0) | Files and folders of any size, from several people at once, with all details for whoever wants them. Pictures in the chat. Limits, so that no disk is ever full. Clocks that are wrong are noticed | **Released, the latest** |
| [0.6.0](https://github.com/Alyaqdhans/LANlah/milestone/5) | Notifications, tray icon, keys that work everywhere, news about new versions, taking your identity along, the details of everything for whoever wants them | Being built |

[Issue 33](https://github.com/Alyaqdhans/LANlah/issues/33) tracks every single step, and [the changes](CHANGELOG.md) list what is new in each version.

## Questions

<details>
<summary><b>Does it work over the internet?</b></summary>

Through a virtual network such as Radmin VPN, Tailscale or ZeroTier, yes. LANlah does not get through the routers of two homes on its own, because that would need a server in between.

</details>

<details>
<summary><b>How many people can talk, and how many can watch?</b></summary>

Everybody sends straight to everybody, so the upload of each person sets the limit. A voice takes about 90 kbit/s for each listener, so 5 Mbit/s are enough for dozens of them. A screen takes 2 to 12 Mbit/s for each viewer. On a local network that hardly matters, and over the connection of a home two to four viewers are realistic.

</details>

<details>
<summary><b>How large can a file be?</b></summary>

As large as the disks of both sides allow. It goes on after an interruption, so it does not matter if it takes all night. On one computer, LANlah has moved 200 MB per second from one client to another, so in most networks the network decides how fast it is.

</details>

<details>
<summary><b>Is a file for a group sent to one person after the other?</b></summary>

No, that would take longer. Everybody gets a different part from its sender at the same time, and they pass their parts on to each other. So its sender uploads about one copy, no matter how many people there are. With 20 Mbit/s up for everybody, three people have a file of 100 MB after about 50 seconds. One after the other, the last of them would wait for two minutes.

</details>

<details>
<summary><b>Why can I not download a file that somebody has sent?</b></summary>

Because it is a large one and you were not there when it was sent. Such files are only sent once, so that nobody has to keep the films of everybody else. Press **Ask for it**, and whoever has sent it decides.

</details>

<details>
<summary><b>Is there a version for phones?</b></summary>

No, and there is none planned. LANlah is a desktop program.

</details>

<details>
<summary><b>Do all of us need the same version?</b></summary>

No, versions can be mixed. An older one skips what it does not know: somebody with 0.2 can talk and chat with you, but does not see your screen, somebody with 0.3 does not see votes, and somebody with 0.4 does not see files.

</details>

<details>
<summary><b>What happens when somebody deletes a message?</b></summary>

It disappears for everybody whose LANlah hears of it, together with whatever it said before. The chain only keeps the fingerprint, which does not say what was there. As anywhere else, nobody can take back what somebody has already read or copied.

</details>

<details>
<summary><b>Is this a blockchain?</b></summary>

It has the part that is useful here: every entry contains the fingerprints of those before it and a signature, so nobody can change the past without everybody noticing. It does not have the rest. There are no coins, no mining, no fees, and no copy with strangers. Only the people in a conversation have it.

</details>

<details>
<summary><b>Does it fill my disk?</b></summary>

No. Messages are kept for a year, and older ones are forgotten little by little. A short one takes about 360 bytes, so ten thousand of them need less room than a single song.

Small files get 5 GB together. When that is used up, whatever nobody has looked at for the longest time makes room for new ones. Files from 100 MB on only come if you want them, and have a limit of their own.

You can change all of these numbers. In **Settings → Storage** you see what every conversation takes, and decide for how long it is kept, from a month to for ever.

</details>

<details>
<summary><b>Can I be the same person on two computers?</b></summary>

One after the other, by copying `identity.key`. Not at the same time.

</details>

<details>
<summary><b>Which graphics interface should I choose?</b></summary>

None. **Automatic** takes the best one that works. If the window flickers or stays black, try another one in **Settings → Graphics**.

</details>

## Help and contributing

- **Something does not work:** look into the [guide](docs/guide.md#when-something-does-not-work), then [open an issue](https://github.com/Alyaqdhans/LANlah/issues/new/choose).
- **A question or an idea:** [start a discussion](https://github.com/Alyaqdhans/LANlah/discussions), in English or Arabic.
- **You want to help:** [CONTRIBUTING.md](CONTRIBUTING.md) says how to begin.
- **You found a security problem:** please [report it in private](SECURITY.md).

A star helps others to find LANlah.

## Thanks

LANlah stands on the work of many people. Among them are those behind:

| For | Projects |
|---|---|
| The window | [iced](https://github.com/iced-rs/iced), [wgpu](https://github.com/gfx-rs/wgpu) |
| The network | [quinn](https://github.com/quinn-rs/quinn), [rustls](https://github.com/rustls/rustls), [AWS-LC](https://github.com/aws/aws-lc), [Tokio](https://tokio.rs) |
| The sound | [Opus](https://opus-codec.org), [Sonora](https://github.com/dignifiedquire/sonora), [NetEq](https://github.com/security-union/videocall-rs), [nnnoiseless](https://github.com/jneem/nnnoiseless), [cpal](https://github.com/RustAudio/cpal) |
| Screens and pictures | [libaom](https://aomedia.googlesource.com/aom), [rav1d](https://github.com/memorysafety/rav1d), [jxl-rs](https://github.com/libjxl/jxl-rs), [image](https://github.com/image-rs/image) |
| Files | [BLAKE3](https://github.com/BLAKE3-team/BLAKE3) |
| The history | [SQLite](https://sqlite.org), [rusqlite](https://github.com/rusqlite/rusqlite) |
| The letters | [Kufam](https://github.com/originaltype/kufam), [IBM Plex](https://github.com/IBM/plex), [Lucide](https://lucide.dev) for the icons, [Twemoji](https://github.com/jdecked/twemoji) for the emoji, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |

[The licenses of fonts and icons](assets/fonts/licenses) come along, and every package contains those of everything else inside.

## License

Copyright © 2026 Alyaqdhans. LANlah is free software: you may use it, share it and change it under the terms of the [GNU General Public License](LICENSE), version 3 or any later version. Whoever passes it on, changed or not, passes on the source code under the same terms, so LANlah stays open for good. It comes without any warranty. Versions before 0.3.0 are under the MIT license.
