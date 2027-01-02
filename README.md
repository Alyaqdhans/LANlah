<div align="center">

<img src="assets/icon/lanlah-256.png" width="120" alt="LANlah icon">

# LANlah

**One line between you and everyone on your network.**

Voice calls, screen sharing, files and chat, straight from one computer to the other.<br>
No server, no account, no internet. Written in Rust for Windows, macOS and Linux.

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
[![Plugins](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Falyaqdhans.github.io%2FLANlah-plugins%2Findex.json&query=%24.plugins.length&label=plugins&style=flat-square&labelColor=182120&color=9f4417)](https://alyaqdhans.github.io/LANlah/plugins/)

[**Website**](https://alyaqdhans.github.io/LANlah/) ·
[**Download**](https://github.com/Alyaqdhans/LANlah/releases/latest) ·
[**Plugins**](https://alyaqdhans.github.io/LANlah/plugins/) ·
[User guide](docs/guide.md) ·
[How it works](#how-it-works) ·
[Roadmap](#roadmap) ·
[Questions](#questions) ·
[Discussions](https://github.com/Alyaqdhans/LANlah/discussions) ·
[العربية](README.ar.md)

</div>

![A group chat in LANlah](docs/pictures/chat.png)

LANlah finds the people on your network and connects you to them directly. That can be your Wi-Fi at home, a LAN party or the office, or a virtual network like Radmin VPN, Tailscale or ZeroTier. Everything you say, write and share is encrypted on the way, and the only copies are on your computer and on those of the people you talk to.

<details>
<summary><b>Contents</b></summary>

- [Why another chat program](#why-another-chat-program)
- [What it does](#what-it-does)
- [What it looks like](#what-it-looks-like)
- [Install](#install)
- [First steps](#first-steps)
- [Virtual networks](#virtual-networks)
- [Make a plugin](#make-a-plugin)
- [How it works](#how-it-works)
  - [Finding each other](#finding-each-other)
  - [Voice that arrives on time](#voice-that-arrives-on-time)
  - [Screens](#screens)
  - [Files and pictures](#files-and-pictures)
  - [Messages without a server](#messages-without-a-server)
  - [Plugins](#plugins)
  - [The window](#the-window)
- [Formats and standards](#formats-and-standards)
- [Differences between systems](#differences-between-systems)
- [In numbers](#in-numbers)
- [Security and privacy](#security-and-privacy)
- [Settings](#settings)
- [Build it yourself](#build-it-yourself)
- [Project layout](#project-layout)
- [How it is tested](#how-it-is-tested)
- [Roadmap](#roadmap)
- [Questions](#questions)
- [Help and contributing](#help-and-contributing)
- [Thanks](#thanks)
- [License](#license)

</details>

## Why another chat program

When people in the same house talk to each other online, their voices usually travel to a data centre far away and back again. Their messages stay there, and when the internet goes down, so does the conversation.

LANlah takes the short way, from your computer to theirs.

| What matters to you | LANlah | Cloud chat services | Your own voice server |
|---|---|---|---|
| **Account** | None | Required | Often a password |
| **Server** | None | Theirs | Yours, and it has to stay on |
| **Without internet** | Works | Doesn't work | Works on the local network |
| **Where your messages are** | With the people in the chat | On their servers | On your server |
| **If someone rewrites a message** | Everyone notices | You have to trust them | You have to trust the admin |
| **Screen quality** | As good as your network allows | Often depends on your plan | Depends on the software |
| **File size** | No limit | Often depends on your plan | Up to the admin |
| **When a friend is offline** | Your message waits on your computer until you're both online. In a group, whoever already has it can deliver it too | The server keeps them | The server keeps them |
| **You all need to be** | On one network, real or virtual | Online | Able to reach the server |
| **On your phone** | No | Yes | Usually |

## What it does

### Talk

- Every group has a voice chat that you can join and leave whenever you like, and you can call a friend directly.
- **Only your voice comes through.** Echo and background noise are removed: keyboards, fans, dogs, traffic. A small neural network does this on your own computer, and one button turns it off.
- Everyone is about equally loud, and nothing is sent while nobody is speaking.
- **Voice comes first.** It stays clear even while others share their screens over the same connection.
- **A weak connection is enough.** If yours is slow, you get a lighter version of the sound, and everyone else keeps the full quality.
- Use voice activation, push-to-talk or an open microphone, and set the volume of every person from 0 to 200 %.
- **Watch every connection live:** ping, how much it varies, lost packets, and what all of that means for you.

### Share your screen

- Share a whole screen or a single window, with its sound. Several people can share at the same time.
- Text stays sharp and games stay smooth, because LANlah notices what is on the screen and handles each in its own way.
- Everyone gets as much quality as their connection can take, so one slow viewer doesn't ruin it for the others.
- **Ten people can watch over a home connection.** If your upload isn't enough for all of them, the viewers pass the stream on to each other, and you only send it about once.
- **Fast or steady.** While people are talking, everything arrives within a fifth of a second. If nobody is and the connection is bad, the stream runs up to two seconds behind and stops stuttering.
- **Your game keeps its frames.** The graphics card encodes and plays streams on Windows, macOS and Linux, and leaves the processor to the game.
- Watch several streams side by side, in full screen, or in a window of their own that stays on top of your game.
- While your window is hidden, only the sound is sent. The picture is back as soon as you look.

### Chat

- Groups of up to 100 people, and private chats.
- **Full Markdown:** headings, lists, checkboxes, tables, quotes, links, and code with syntax highlighting. You see the result while you type, and there is a button for everything, so you don't have to know the syntax.
- Replies, reactions, editing, deleting, pinned messages and read receipts.
- Search that finds any part of a word, in Arabic and English.
- Write to friends who are offline. The message arrives as soon as you're both online, or someone else in the group who already has it delivers it.
- Export a chat as a web page, Markdown or JSON, pictures included.

### Run a group

- **Roles and permissions.** Decide who can write, talk, share a screen, add people or delete messages. There are 22 permissions, for a whole role or a single person, for good or just for an hour.
- **Classes.** The teacher talks and shares, everyone else listens and watches. Students raise a hand, and one click lets them speak or share.
- **Votes.** A group can also be run by its members. Removing someone, or changing how long messages are kept, then takes a majority.
- **Slow mode.** Choose how long everyone has to wait between two messages, from 5 seconds to an hour.
- There's no server that enforces any of this. Every decision is signed, and every computer applies the same rules.

### Send files

- **Files and folders of any size,** as fast as your network is. Drag them into the window, or paste a picture.
- **Take only what you need from a folder.** Look inside, search it and pick single files before you download anything.
- **From several people at once.** Everyone who already has a part of a file passes it on, so sending something to a whole group often takes only one upload.
- Every part is checked, and a download continues where it stopped, even after a restart.
- **See exactly what is happening,** if you like. A small arrow opens the details of a file: who has which parts, what is moving between whom right now, and how fast.
- **Pictures show up right in the chat,** animated ones too, and open as large as your window.
- **Videos play right in the chat** while they arrive, straight from someone who has them. Jump anywhere in them, and download only the ones you want to keep.
- **Send only a part of a video.** Cut it out in seconds, without encoding it again, so the picture stays exactly as good as it was.
- **Your disk doesn't fill up.** Small files share 5 GB, and old ones make room for new ones. Large files are sent once, to those who are there, and everyone else can ask for them.
- Calls and screens go first. Files take what's left.

### Add your own

- **Plugins** add what LANlah doesn't have: dice, games, shared to-do lists, reminders, voice effects, another way to remove noise, or your own colours, fonts, sounds and languages.
- **Browse them in the app or on [the website](https://alyaqdhans.github.io/LANlah/plugins/).** GitHub builds each one from its public source and tries it out, and it gets a safety score from 0 to 10 with a reason for every point.
- **You decide what they may do.** Plugins run in a sandbox and have to ask for every permission, and you can take it back at any time.
- **[Make one yourself](#make-a-plugin)** in Rust, JavaScript, Python or Go. One command gives you a working project to start from.
- **Scripts and other programs** can use LANlah as well if you let them: `lanlah send Maya "On my way"`.

### Do something else meanwhile

- **Close the window and stay reachable.** The tray icon tells you when there is something new, and its menu has what you need most.
- **Notifications from your system,** with a reply box. You choose how much they show, for each chat separately if you want.
- **Hotkeys that work in games:** push-to-talk, mute, deafen, noise removal, answer and hang up. Any key or mouse button will do.
- It can start together with your computer, with or without the window.

### Look behind the scenes

- **You can look at everything, but you never have to.** Small arrows open the details of messages, calls, streams, files and votes, and of what LANlah itself takes from your computer. They stay closed until you want them.

### Rely on it

- **Nobody can rewrite the past.** Every message is signed and points to the ones before it, so a chat holds together like a chain. If someone changes, removes or sneaks in a message, everyone's LANlah notices. No server, no coins, no mining.
- **Catch up quickly.** When you come back, you get what you've missed from several people at once. You see how far along it is, and start reading at the first new message.
- **It doesn't grow forever.** Messages are kept for a year, unless you or your group decide otherwise, and the settings show how much space each chat takes. The last 200 of every chat always stay, so none is ever empty.
- **A wrong clock gets noticed.** LANlah compares the clocks of everyone who is connected, tells you if yours is off, and uses the right time anyway.
- **Move to another computer** with a single file that only opens with your password. It works as a backup, too.

### Find each other

- Open it, and everyone else who has it open shows up within seconds. No addresses, no invitations.
- It works on all networks your computer is connected to, at the same time.
- Once you know one person, you get to know everyone they know, even on networks where computers can't discover each other.
- **Friends in different networks can talk through you.** One is on Radmin VPN, another on NetBird, and you're in both? LANlah asks if it should connect them through your computer. You can't hear or read what they send.

### Make it yours

- English and Arabic, with a fully mirrored window and text that mixes both.
- Light and dark, five backgrounds from verdigris to pure black, eleven colours for the line, and any size from 75 to 175 %. Your letter has the colour of your line, for everyone. Title bars, menus and icons follow along.
- Everything can be done with the keyboard.
- **Choose the graphics card from a list, as in a game.** On a laptop, the integrated one saves battery.

### Light on your computer

- The installer is 23 MB. While nothing is going on, LANlah uses no processor time.
- It opens in a tenth of a second, and lets the big graphics card of your laptop sleep.
- One program, with no browser inside, no background service and no tracking.
- The only thing it wants from the internet is whether there's an update, and you can switch that off. It looks for plugins only if you let it.

With 1.0.0, everything that was planned is in LANlah. What comes after it are fixes and [your ideas](https://github.com/Alyaqdhans/LANlah/discussions).

## What it looks like

In Arabic, خط (*khatt*) means both a line and handwriting. The window is made of those two things and nothing else: letters, and one line that runs from the person you're talking to down to where you write. The line is whole while you're connected, breaks when someone leaves, and swings under whoever is speaking. When LANlah starts, the line draws the window. [Why it looks like this](docs/design.md).

![Four people in a voice chat, and the line swings under the one who is speaking](docs/pictures/voice.png)

Everyone in a voice chat stands on the line, and it swings under whoever is talking.

![Two people share their screens at the same time. The pictures hang from the line](docs/pictures/show.png)

Shared screens hang from the line. Pull the rod down to make one larger, and push it up when you've seen enough.

![A class. Two students raise a hand, and the teacher can let them speak](docs/pictures/class.png)

In a class, the teacher speaks and shares, and students raise a hand.

![Files stand on lines. The line under a film is as long as what has arrived of it](docs/pictures/files.png)

Files stand on lines too, and each line is as long as what has arrived so far.

![The details of a file. Everyone has a line for the whole of it, thick where they have parts, coloured where parts are moving right now](docs/pictures/file-details.png)

Press the small arrow if you want to know more. Every person has a line for the whole file, thick where they already have it and coloured where something is moving. Here, four people are sending each other the parts of a film.

<table>
<tr>
<td width="50%"><img src="docs/pictures/home.png" alt="Everyone who is online stands on the line"></td>
<td width="50%"><img src="docs/pictures/arabic-home.png" alt="The same window in Arabic, mirrored, in the light theme"></td>
</tr>
<tr>
<td>Everyone who is online stands on the line.</td>
<td>In Arabic, everything is mirrored.</td>
</tr>
<tr>
<td><img src="docs/pictures/plugins.png" alt="The list of plugins, with the safety score of one of them"></td>
<td><img src="docs/pictures/dice.png" alt="A card with dice in a chat. Other people have rolled as well"></td>
</tr>
<tr>
<td>Plugins to choose from, each with its safety score.</td>
<td>One of them in use: dice that everyone can roll.</td>
</tr>
<tr>
<td><img src="docs/pictures/rights.png" alt="The permissions of a role, each with a switch"></td>
<td><img src="docs/pictures/vote.png" alt="A vote in a group. Two people stand on the line, one hangs below it"></td>
</tr>
<tr>
<td>What each role in a group may do.</td>
<td>A group votes. If you agree, you stand on the line.</td>
</tr>
<tr>
<td><img src="docs/pictures/pictures.png" alt="Pictures next to each other in a chat"></td>
<td><img src="docs/pictures/viewer.png" alt="One picture that fills the window, with the others below it"></td>
</tr>
<tr>
<td>Pictures load by themselves and sit side by side.</td>
<td>One of them, as large as the window.</td>
</tr>
<tr>
<td><img src="docs/pictures/writing.png" alt="A list and a table being written, with a preview above"></td>
<td><img src="docs/pictures/connections.png" alt="Every connection has a line that shows its ping"></td>
</tr>
<tr>
<td>Long messages get all the space, with a preview above.</td>
<td>How every connection is doing right now.</td>
</tr>
<tr>
<td><img src="docs/pictures/chain.png" alt="Every person has a row, and a thread leads from each message to the ones before it"></td>
<td><img src="docs/pictures/catching-up.png" alt="The line under the chat is as long as what has arrived"></td>
</tr>
<tr>
<td>What holds a group together: a thread woven between its members.</td>
<td>When you come back, the line grows as your messages arrive.</td>
</tr>
<tr>
<td><img src="docs/pictures/origin.png" alt="Everything about a message: who signed it, when it was written and when it arrived, what it builds on, its fingerprint and its signature"></td>
<td><img src="docs/pictures/away.png" alt="The line is cut, and two messages wait on it"></td>
</tr>
<tr>
<td>Where a message comes from, if you'd like to know.</td>
<td>Omar is offline: the line is cut, and two messages are waiting.</td>
</tr>
</table>

## Install

Get the file for your system from the [latest release](https://github.com/Alyaqdhans/LANlah/releases/latest).

| System | Files | Requires |
|---|---|---|
| Windows 10 and 11 | `setup.exe`, `msi`, portable `zip` | x86-64 |
| macOS 11 and later | `dmg` | Apple silicon or Intel. macOS 14 to share your own screen |
| Linux | `AppImage`, `deb`, `rpm`, `tar.gz` | x86-64 or ARM64, Wayland or X11, and a system at least as new as Ubuntu 22.04 |

The files aren't signed with a paid certificate, so Windows and macOS will warn you the first time you open them. If you want proof that a file was built from this code, [you can check it](#security-and-privacy).

<details open>
<summary><b>Windows 10 and 11</b></summary>

1. Run `LANlah-…-windows-x64-setup.exe`. If Windows says that it protected your PC, choose **More info** and then **Run anyway**.
2. When the firewall asks, allow both **private and public** networks. Windows treats most virtual networks as public.

There are two other ways:

- **For everyone on a computer, or for many computers:** the MSI package `LANlah-…-windows-x64.msi` needs administrator rights. Its wizard asks for the folder and the shortcuts, and lets LANlah through the firewall. You can also [install it silently](docs/guide.md#installing-without-questions).
- **Without installing:** the portable version is a single program.

**To update,** install the new version over the old one. If LANlah is running, it closes for a moment and comes back the way it was. You don't have to restart your computer.

</details>

<details>
<summary><b>macOS 11 and later</b></summary>

1. Open `LANlah-…-macos-universal.dmg` and drag LANlah into Applications.
2. Open it. macOS blocks it the first time, so go to **System Settings → Privacy & Security** and choose **Open Anyway**.
3. Allow it to find devices on local networks, and to use the microphone when you want to talk. Sharing your screen needs macOS 14 or later, but no extra permission.

</details>

<details>
<summary><b>Linux</b></summary>

- **Any distribution:** make the AppImage executable and run it.
- **Debian and Ubuntu:** `sudo apt install ./lanlah_…_amd64.deb`
- **Fedora, RHEL 10 and relatives:** `sudo dnf install ./lanlah-….x86_64.rpm`
- **openSUSE:** `sudo zypper install --allow-unsigned-rpm ./lanlah-….x86_64.rpm`
- **Bazzite, Silverblue and other atomic desktops:** `rpm-ostree install --apply-live ./lanlah-….x86_64.rpm`, and it's there without a restart

If you use a firewall, allow UDP on the ports 47101 and 47110 to 47119. On Wayland, sharing your screen goes through PipeWire and the portal of your desktop, which nearly every distribution includes.

</details>

## First steps

1. **Open LANlah** and enter your name. There's nothing else to sign up for.
2. **Look at the list.** Everyone who has LANlah open on the same network shows up after a few seconds. Press a name to write, or the phone to call.
3. **Press the plus sign** to start a group. The sound waves next to its name open the voice chat, and the screen with the arrow shares your screen.

Nobody there? It's usually the firewall. The [guide](docs/guide.md#troubleshooting) goes through the possible reasons one by one.

## Virtual networks

For friends who live somewhere else. A virtual network makes your computers behave as if they were in the same room.

| Network | What to do |
|---|---|
| Radmin VPN, Hamachi, ZeroTier | Join the same network there and open LANlah. That's all |
| Tailscale, NetBird | Nothing. LANlah asks their apps who is online. Both computers have to be in the same account |
| WireGuard, OpenVPN and others | Add your friend's address with the plus sign. Only one of you has to |

You can switch off any network you don't want LANlah to use. There's more in the [user guide](docs/guide.md#virtual-networks).

## Make a plugin

With LANlah installed, one command creates a small plugin that already works:

```sh
lanlah plugin new python my-plugin    # or rust, javascript, go, look
cd my-plugin
lanlah plugin build .                 # packs it into one .lanlah file
lanlah plugin try .                   # tests it without a window or other people
```

Then open **Settings → Plugins → Follow a folder** in LANlah and choose the folder. The plugin reloads every time you build it.

- **[Your first plugin](https://alyaqdhans.github.io/LANlah/make/your-first-plugin/)** walks you through it, and the pages after it cover everything a plugin can do.
- **[Nine finished plugins](plugins)** show how it's done: dice, four in a row, to-do lists, reminders, text shortcuts, voice effects, noise removal and two looks.
- **A look needs no code.** Colours, fonts, sounds and translations are just files.
- **[Share it](https://github.com/Alyaqdhans/LANlah-plugins)** by filling in a form with the address of your repository. GitHub builds and tests it, and you get an answer within minutes.

## How it works

Every LANlah has one encrypted connection to every other one it can reach. Calls, screens, files and messages all share it, and nobody else is involved.

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart LR
    you(["You"])
    you <--> rayan["Rayan, on the same Wi-Fi"]
    you <--> salim["Salim, through Tailscale"]
    you <--> omar["Omar, through Radmin VPN"]
```

This is the short version. [The architecture](docs/architecture.md) has the long one, and [the protocol](docs/protocol.md) describes every byte on the network.

### Finding each other

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
sequenceDiagram
    participant A as You
    participant B as Someone new
    B->>A: To everyone: I'm here (42 bytes over UDP)
    A->>B: Back to them only: so am I
    A->>B: QUIC connection. Both prove that their key is theirs
    B-->>A: Name, version, and whether they're available
    A-->>B: This is what I have of our chats
    B-->>A: The messages you're missing, signed by their authors
    A-->>B: Other people I know on this network
```

- LANlah calls out by broadcast and multicast, to every computer that Tailscale or NetBird knows, and to the addresses you've entered.
- Such a call is only a hint. Who someone really is, is proven by their key: your identity *is* an Ed25519 key pair. Nobody has to vouch for you, and nobody can hand out your name to someone else.
- There is exactly one connection between two people. If both dial at the same moment, they agree on which one stays.

### Voice that arrives on time

A voice that arrives late is useless. A normal download fills up the queue in front of the slowest part of your connection, and everything behind it has to wait. LANlah avoids that queue instead of standing in it.

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart TB
    subgraph yours["Your computer"]
        direction LR
        mic(["Microphone"]) --> clean["Echo and noise<br>removed"] --> gate{"A voice?"}
        gate -->|"yes"| opus["Opus"]
        gate -->|"no"| rest["Nothing is sent"]
    end
    subgraph theirs["Everyone else's"]
        direction LR
        jitter["Jitter buffer<br>for each person"] --> mix["Mixed<br>and limited"] --> out(["Speakers"])
    end
    yours -->|"ahead of everything else"| theirs
```

- **Its own congestion control** measures how long packets wait on the way and keeps that at a few milliseconds. It finds out how much a connection can carry, and holds its own next to programs that do fill the queue.
- **There's an order:** voice first, then messages and screens, files last. Whatever has to wait does so on your computer, where a voice can still overtake it.
- **Lost packets:** once more than 1 % go missing, every packet also carries the one before it. Any gap that's left is filled in so that you hardly hear it.
- **Everyone gets the voice that fits.** If packets to one person are delayed or lost, only that person gets a lighter version. After a while LANlah tries the better one again, and waits longer each time that turns out to be too early.
- **Everything that isn't a voice is removed** by [DPDFNet-2](https://github.com/ceva-ip/DPDFNet), a neural network made by Ceva for exactly this. It runs on the processor, in [a small engine](crates/lanlah-hush) written just for it.
- Sound has its own thread, which works in steps of ten milliseconds and goes before everything else on the computer.

### Screens

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart TB
    subgraph yours["Your computer"]
        direction LR
        screen(["Screen or<br>window"]) --> kind{"What is<br>shown?"}
        kind -->|"text"| cpu["AV1 on the processor,<br>full colour for every pixel"]
        kind -->|"movement"| gpu["AV1, HEVC or H.264 on<br>the graphics adapter"]
        cpu --> director[["Director"]]
        gpu --> director
    end
    yours -->|"as much as fits"| fast(["Viewers"])
    yours -->|"a lighter version"| slow(["Viewer with a slow line"])
    fast -.->|"room left"| yours
    slow -.->|"room left"| yours
```

- **Two kinds of content.** Text needs every pixel, games need sixty pictures a second. LANlah watches what's being shown and switches by itself.
- **The newest format that every viewer can play.** AV1 is built in, so it always works. HEVC and H.264 are used where the graphics cards on both sides handle them better.
- **Ten times a second,** LANlah checks how much room each connection has and tells the encoder how much it may use.
- **No waiting.** Every picture travels in its own stream, so a lost one doesn't hold up the next, and nothing is delayed on purpose.
- Nothing is recorded or encoded while nobody is watching, and nobody receives a picture they didn't ask for or can't see.

### Files and pictures

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%

flowchart LR
    sender(["Salim sends<br>a film"]) -->|"parts 1, 4, 7 …"| maya(["Maya"])
    sender -->|"parts 2, 5, 8 …"| omar(["Omar"])
    sender -->|"parts 3, 6, 9 …"| you(["You"])
    maya <-->|"what the other<br>is missing"| omar
    omar <-->|"what the other<br>is missing"| you
```

- **A file is identified by its content,** through the BLAKE3 hash that the sender has signed. That hash is built from the hashes of the parts, so each part can be checked the moment it arrives, no matter who sent it.
- **Everyone passes on what they have.** If you have the whole file, others ask you for the parts nobody else has yet. That's why the film above leaves Salim's computer about once and not three times.
- **Continuing is easy,** because everyone knows which parts are missing. It works after a dropped connection, after a restart, and with different people than before.
- **Pictures** come with a few bytes that describe their colours, so their place is there before they are. None of the decoders is written in C, and if one of them trips over a broken picture, LANlah keeps running.

### Messages without a server

A chat isn't a list of messages but a log of events: *posted*, *edited*, *reacted*, *member added*. Every author numbers and signs their own, and that has a few nice consequences:

- To find out what's missing, two computers only compare the latest event of each author.
- You can receive a message from any member, because the signature proves who wrote it.
- The same events always lead to the same chat, in whatever order they arrive.

Every event also names the ones before it by their fingerprints: the last one by the same author, and the latest ones by everybody else. The signature covers that, too.

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart RL
    settled["Salim: Then it is settled"] -->|"names"| maya["Maya: I am in"]
    settled -->|"names"| omar["Omar: Me too"]
    maya -->|"names"| salim["Salim: Who is in for Friday?"]
    omar -->|"names"| salim
```

If someone wanted to change Salim's question, they would have to change everything that came after it, and other people have signed that. This is the idea that holds a blockchain together. LANlah gets by without blocks and mining, because nobody has to agree on one single order: Maya and Omar can write at the same time, and the next message simply names both.

- **Old messages are forgotten** little by little. You can still prove that there was something, because the next entry names the last one that is gone.
- **Votes and permissions** are events as well. Every computer works them out by itself and gets the same result, so there's nobody you have to trust with it.
- Computer clocks are never exactly right, so LANlah uses hybrid logical clocks. They look like normal times, but an answer always comes after the message it answers. And since everyone tells each other what their clock says, a clock that is a year ahead is noticed right away and doesn't affect anyone else.

### Plugins

A plugin is a [WebAssembly component](https://component-model.bytecodealliance.org) that runs inside LANlah, in a sandbox by [Wasmtime](https://wasmtime.dev). It can't see your files, your network or any other program. All it has are the functions LANlah gives it, and you decide which ones.

- **The same file works everywhere,** on Windows, macOS and Linux, in whatever language it was written.
- **A plugin can't slow you down.** Each one has its own thread with limits on time and memory. If one crashes or hangs, it's stopped, and everything else goes on.
- **Updates need the same signature** as the version before, and LANlah asks you again if the new one wants more permissions.
- **Other programs** can use the same functions over [JSON-RPC 2.0](https://www.jsonrpc.org/specification), through a named pipe or a local socket. That's off until you turn it on, and nothing can get in from another computer.

If nobody uses a plugin, LANlah starts just as fast and needs just as much memory as it did without the feature.

### The window

There is no browser inside LANlah. It draws its own window on the graphics card you choose, and only when something changes: with [iced](https://iced.rs) and [wgpu](https://wgpu.rs), through Direct3D 12, Vulkan, Metal or OpenGL. Some parts had to be written from scratch: text fields that mix Arabic and English, the mirrored layout, the line, and lists that keep your place while messages arrive above and below.

The window never waits for the network or the disk. All of that happens on other threads.

## Formats and standards

LANlah uses the newest format that really works on both sides, and falls back to an older one only where it has to.

| For | What is used | Details |
|---|---|---|
| **Transport** | QUIC ([RFC 9000](https://www.rfc-editor.org/rfc/rfc9000)) over UDP | One connection between two people. Voice goes in datagrams ([RFC 9221](https://www.rfc-editor.org/rfc/rfc9221)), everything else in streams |
| **Encryption** | TLS 1.3 ([RFC 8446](https://www.rfc-editor.org/rfc/rfc8446)) | X25519MLKEM768 key exchange, designed to withstand quantum computers as well |
| **Identity** | Ed25519, raw public keys ([RFC 7250](https://www.rfc-editor.org/rfc/rfc7250)) | No certificates and no authority |
| **Congestion control** | Its own, based on delay | Keeps queues at a few milliseconds |
| **Voice** | Opus ([RFC 6716](https://www.rfc-editor.org/rfc/rfc6716)) | 48 kHz, 16 to 128 kbit/s, packets of 10 to 60 ms. The default is 64 kbit/s and 20 ms, and weak connections go down to 12 kbit/s and 60 ms |
| **Sound of a screen** | Opus, stereo | 64 to 256 kbit/s, down to 24 on weak connections |
| **Echo and volume** | WebRTC's audio processing, in Rust | |
| **Noise** | DPDFNet-2 at 48 kHz | Computers that are too slow for it use RNNoise, which also detects when someone is speaking. Plugins can add others |
| **Late and lost sound** | NetEq, the jitter buffer from WebRTC | One for every person |
| **Text on a screen** | AV1, 4:4:4 | libaom with its screen content tools |
| **Movement on a screen** | AV1, HEVC or H.264, 4:2:0 | The encoder of the graphics card |
| **Decoding video** | rav1d for AV1, the graphics card for HEVC and H.264 | rav1d is dav1d in Rust |
| **Files** | BLAKE3, a tree of 256 KiB parts | Each part is checked on its own, and several people can send different parts at once |
| **Pictures in chats** | JPEG XL, AVIF, WebP, PNG, JPEG, GIF, BMP, TIFF, ICO, QOI | Pasted ones become JPEG XL without losing anything. [ThumbHash](https://evanw.github.io/thumbhash/) shows their colours until they arrive |
| **Videos in chats** | MP4, MOV, MKV, WebM, AVI, WMV, FLV, MPEG, 3GP and OGV, with H.264, HEVC, AV1, VP9 and most older formats | FFmpeg in a process of its own, rav1d for AV1, and the graphics card where it can |
| **Messages** | [postcard](https://postcard.jamesmunns.com/wire-format), signed with Ed25519 | Each one names those before it. Older versions skip what they don't know |
| **Hashes** | BLAKE3 | Messages, files and chats are identified by them, and the chain is made of them |
| **History and search** | SQLite with FTS5 | Trigrams find any part of a word, which Arabic needs |
| **Plugins** | WebAssembly components with WASI 0.2, described in [WIT](https://component-model.bytecodealliance.org/design/wit.html) | Packed as `.lanlah`, a `tar.gz` signed with Ed25519 |
| **Other programs** | JSON-RPC 2.0, one message per line | Over a named pipe on Windows, and a Unix socket on macOS and Linux |
| **Settings** | TOML | You can read and change them with any editor |
| **Moving to another computer, backups** | [age](https://c2sp.org/age) with a password, containing a tar | scrypt with 256 MB, ChaCha20-Poly1305. Other programs can open it, too |
| **Exported chats** | HTML, Markdown or JSON | The web page has no scripts and doesn't allow any |
| **Discovery** | Its own beacon of 42 bytes | Broadcast, multicast, Tailscale, NetBird, or an address |

**Why JPEG XL?** It keeps every pixel of a copied picture and is written in a few hundredths of a second. [Chrome](https://developer.chrome.com/blog/jpeg-xl-in-chrome) and [Firefox](https://www.neowin.net/news/google-chrome-155-brings-support-for-jpeg-xl-jxl) support it by now, with the same decoder. For programs that don't, **Save as** turns it into a PNG.

**Why still H.264?** Because the graphics cards in many computers can't encode anything newer fast enough for a game. As soon as everyone watching can play HEVC or AV1, that's what they get.

## Differences between systems

| Feature | Windows | macOS | Linux |
|---|---|---|---|
| **Choosing what to share** | A list with previews | The system's own dialog | The desktop's dialog on Wayland, a list on X11 |
| **Capturing** | Desktop Duplication, Windows Graphics Capture | ScreenCaptureKit | PipeWire on Wayland, shared memory on X11 |
| **Movement on the graphics card** | Directly on cards from NVIDIA and AMD, otherwise Media Foundation | VideoToolbox | Vulkan Video, or AV1 on the processor if the driver can't do it |
| **Sound of a screen** | WASAPI, only from the programs you share | ScreenCaptureKit | PipeWire or PulseAudio |
| **Microphone and speakers** | WASAPI | Core Audio | PipeWire, PulseAudio or ALSA |
| **Drawing the window** | Direct3D 12, Vulkan, OpenGL | Metal | Vulkan, OpenGL |
| **Tray icon** | Next to the clock | In the menu bar and in the Dock | Next to the clock on KDE and many others. GNOME needs [an extension](https://extensions.gnome.org/extension/615/appindicator-support/) |
| **Notifications** | With a reply box and buttons | With a reply box and buttons | With buttons, and a reply box on KDE |
| **Hotkeys in games** | Yes | Yes | On X11, and on Wayland desktops that support them, such as GNOME and KDE |

On Windows and macOS, a picture never leaves the graphics card between the screen and the encoder.

## In numbers

**How late do things arrive?** These are real clients, each on its own network that is as slow as a real home connection. The numbers are milliseconds from one person's microphone or screen to another person's speakers or window, not counting the devices themselves. The first number is typical, 95 % stay below the second, and both belong to whoever had the worst connection:

| Meeting | Voice | Picture | Picture per viewer | A file for everyone else |
|---|---|---|---|---|
| Local network, 4 people, 2 screens | 68, 73 ms | 26, 34 ms | 12 Mbit/s | |
| 20 Mbit/s up and 50 down, 4 people, 2 screens | 87, 88 ms | 132, 179 ms | 7.6 Mbit/s | |
| The same with 5 people who all share | 204, 207 ms | 193, 337 ms | 1.4 to 2.7 Mbit/s | |
| The same with 4 people, one sends a file | 81, 81 ms | | | 16 Mbit/s each |
| The same with 4 people, one shares a screen and sends a file | 81, 83 ms | 97, 178 ms | 8.1 Mbit/s | 0.9 Mbit/s each |
| The same with 7 people, one shares a screen and the others pass it on | 84, 88 ms | 129, 186 ms | 11 Mbit/s | |
| 200 Mbit/s, 4 people, one screen, two files | 67, 67 ms | 33, 40 ms | 12 Mbit/s | 54 to 82 Mbit/s each |
| One Wi-Fi network, 5 people, 3 screens | 74, 78 ms | 163, 171 ms | 3.3 to 3.9 Mbit/s | |
| One of 3 viewers only has 4 Mbit/s | 99, 99 ms | 75, 183 ms | 3.2 and 12 Mbit/s | |

**Voice** stands for everyone who isn't sharing a screen. If you are, your words arrive together with your pictures. On a busy line, those wait for up to 150 ms while people are talking, so that they move evenly.

No voice lost anything you could hear. You can repeat this on any Linux computer with [`scripts/meeting.py`](scripts/meeting.py). Noise removal adds 50 ms if it removes everything, or 10 ms if it removes most of it.

**Voice next to everything else.** How long 99 % of voice packets take at most, in a simulated network that runs the real QUIC code:

| Situation | The distance alone | LANlah | Usual congestion control |
|---|---|---|---|
| 10 Mbit/s up, with a video and a file | 20 ms | 29 ms | 272 ms |
| 5 people, 2 videos, 3 files | 16 ms | 26 ms | up to 286 ms |
| 4 people passing a file around | 16 ms | 26 ms | 221 ms |
| 3 viewers who want more than the line can carry | 20 ms | 36 ms | 106 ms |

Files pay very little for this. In the third situation they arrive at 68 Mbit/s in total, compared with 75 with the usual congestion control.

**Voice on a weak connection.** What you get, and what your connection has to carry for it:

| | Voice | Sound of a screen | On the wire |
|---|---|---|---|
| Full | 64 kbit/s, 20 ms | 128 kbit/s, 20 ms | 91 and 155 kbit/s |
| Light | 24 kbit/s, 40 ms | 48 kbit/s, 40 ms | 38 and 62 kbit/s |
| Lightest | 12 kbit/s, 60 ms | 24 kbit/s, 60 ms | 21 and 33 kbit/s |

**How much noise is left?** Measured with 100 recordings of cafés, buses, keyboards, dogs, vacuum cleaners, knocking and babies. PESQ rates how good a voice sounds compared with the clean original, up to 4.6:

| | PESQ | Noise in pauses | Delay | One processor core |
|---|---|---|---|---|
| Nothing removed | 1.62 | | | |
| **Remove hum:** WebRTC | 1.80 | −7 dB | 7 ms | 0.3 % |
| **Remove most:** RNNoise | 1.92 | −17 dB | 10 ms | 0.6 % |
| DeepFilterNet 3, for comparison | 1.87 | −41 dB | 30 ms | 4 % |
| **Remove everything:** DPDFNet-2 | **2.90** | **−61 dB** | 50 ms | 8 % |

**What does it take?** On a laptop with an Intel Core i7-10750H and its integrated graphics:

| What | How much |
|---|---|
| Installer | 23 MB |
| Until the window is there | 0.1 seconds, 0.3 the very first time |
| Processor while nothing is going on | 0 % |
| Processor in a voice chat | 13 % of one core, 22 % when all noise is removed |
| Processor while also watching a screen | 17 % of one core, 26 % when all noise is removed |
| Memory while watching a screen | 150 to 195 MB |
| Extra memory for plugins | None without any, 6 MB with Dice, 32 MB with all nine |
| A short message on disk, with everything around it | 360 bytes |
| Catching up on 10,000 messages on the same network | about 1.2 seconds |

## Security and privacy

| What is protected | How |
|---|---|
| Everything on the network | TLS 1.3, with new keys for every connection and a key exchange designed to withstand quantum computers |
| Who you're talking to | Everyone proves that they own the key that is their ID. It never leaves their computer |
| Messages that others deliver | They're signed by their author, so nobody can change them |
| Files | Every part is checked against what the sender signed. Only members of the chat can get them |
| The history of a chat | Every message names the ones before it, so anything that was changed, left out or slipped in doesn't fit anymore |
| Your computer | A broken picture or sound from someone else stops that picture or sound, not the program. Videos are opened in a process of their own that can't reach your files, the network or other programs |
| Plugins | They run in a sandbox, and only get what you allow |
| Your backup | The file only opens with your password. Without it, nobody can help you either |
| The program itself | Built on GitHub from this code, with checksums and [attestations](https://docs.github.com/en/actions/concepts/security/artifact-attestations) |

- **LANlah doesn't collect anything.** No telemetry, no analytics, no crash reports, and no server that could be asked for your data. LANlah asks GitHub for the newest version at every start and once a day, which you can switch off in **Settings → About and updates**, and for the list of plugins if you allow it. GitHub sees your address, as every website does, but nothing else about you. LANlah doesn't want anything else from the internet. A plugin can only reach the servers it names, and only if you agree.
- The history on your disk isn't encrypted. If you need that, use the disk encryption of your system.
- On a public network, turn off **Visible to people nearby**. Then only people you know can find you.

`gh attestation verify <file> --repo Alyaqdhans/LANlah` proves that a download was built from this code. [SECURITY.md](SECURITY.md) explains what is protected, what isn't, and how to report a problem.

## Settings

| Page | What you can change there |
|---|---|
| **You** | Your name, a line about you, your ID, moving to another computer |
| **Look** | Language, light or dark, background (also pure black for OLED screens), line colour, size, spacing, clock format, motion, and whether the line draws the window at the start |
| **Chat** | What Enter does, read receipts, whether others see you typing, the formatting buttons |
| **Notifications** | What you're notified about, how much is shown, sounds |
| **Files** | What downloads by itself, space for small and for large files, what counts as large, the download folder, speed limits, whether details start open |
| **Voice** | Microphone, speakers, volumes, a test, when you're heard and how loud you have to be, echo, noise, automatic volume, quality, bitrate, packet length, buffer |
| **Screen sharing** | Text or movement, resolution, frame rate, bitrate, pointer, sound and its bitrate, whether windows stay on top, whether streams you can't see are paused |
| **Shortcuts** | Global hotkeys, and a list of all other shortcuts |
| **Graphics** | The graphics card, the graphics interface, vertical sync |
| **Network** | Visibility, which networks to use, addresses, ports, whether to go by the clocks of the others |
| **Storage** | How much space messages and files take, how long messages are kept, the same for every single chat, and the folder with all your data |
| **Desktop** | What closing the window does, the tray icon, starting with your computer |
| **Plugins** | The ones you have, what each of them may do, the public list, and access for other programs |
| **About** | Version, updates, source code, licences, and what LANlah is using of your computer right now |

Changes apply immediately, except for the graphics card. Everything is stored in one [TOML](https://toml.io) file.

<details>
<summary><b>On the command line</b></summary>

These start LANlah in a different way:

```
lanlah --data <folder>       Keep everything in this folder. With a folder each,
                             several copies can run side by side
lanlah --hidden              Start without opening the window
lanlah --unregister          Undo everything LANlah has set up in the system, such as
                             starting together with the computer
lanlah --remove-data         The same, and also delete everything it has stored: your
                             ID, messages, settings and small files. It doesn't ask first
lanlah --version             Print the version
lanlah --help                Print everything there is
```

And these talk to the LANlah that is already running, once you've turned on **Settings → Plugins → Allow other programs to use LANlah**:

```
lanlah who                                  Who is online
lanlah send Maya "On my way"                Write to a friend or a group
lanlah send Maya --file photo.jpg           Send a file
lanlah read "Friday gaming" 10              The last ten messages
lanlah join "Friday gaming"                 Join a voice chat, then leave, mute, unmute
lanlah follow messages voice                Print what happens as it happens, as JSON
```

</details>

<details>
<summary><b>Where your data is</b></summary>

| System | Data | Settings |
|---|---|---|
| Windows | `%LOCALAPPDATA%\LANlah\data` | `%APPDATA%\LANlah\config` |
| macOS | `~/Library/Application Support/LANlah` | the same folder |
| Linux | `~/.local/share/lanlah` | `~/.config/lanlah` |

`identity.key` is who you are, so never give it to anyone. If you want to be the same person on another computer, use **Settings → Profile → Save as a file**.

Your data stays when you uninstall LANlah. To delete it as well, use **Settings → Storage → Remove everything**, or tick the box in the Windows uninstaller. [More about that](docs/guide.md#uninstalling-lanlah)

</details>

## Build it yourself

You need [Rust](https://rustup.rs), [CMake](https://cmake.org), [NASM](https://nasm.us), Perl and a C compiler.

| System | What to install besides Rust |
|---|---|
| Windows | Visual Studio Build Tools, CMake and NASM. Perl comes with Git |
| macOS | The Command Line Tools and `brew install cmake nasm` |
| Debian, Ubuntu | `sudo apt install build-essential cmake nasm libasound2-dev` |

```sh
git clone https://github.com/Alyaqdhans/LANlah
cd LANlah
cargo run --release
```

If you want to try it on your own, you can invite four simulated friends. They chat, talk and share things:

```sh
cargo run --package lanlah-engine --example company friends
```

## Project layout

LANlah is a workspace of 17 crates. Dependencies between them only go one way, so you can read and test each one on its own.

| Crate | What it does |
|---|---|
| [`lanlah-app`](crates/lanlah-app) | The window |
| [`lanlah-plugins`](crates/lanlah-plugins) | Runs plugins, checks their permissions, and talks to other programs |
| [`lanlah-engine`](crates/lanlah-engine) | Everything LANlah does, without a window |
| [`lanlah-net`](crates/lanlah-net) | Discovery, connections, congestion control, and who gets which pictures |
| [`lanlah-audio`](crates/lanlah-audio) | Records, cleans up, encodes, repairs and plays sound |
| [`lanlah-hush`](crates/lanlah-hush) | Removes everything from a recording that isn't a voice |
| [`lanlah-video`](crates/lanlah-video) | Captures, encodes and decodes screens |
| [`lanlah-files`](crates/lanlah-files) | Splits files into parts, checks them and puts them back together |
| [`lanlah-pictures`](crates/lanlah-pictures) | Opens pictures in all formats and saves pasted ones |
| [`lanlah-films`](crates/lanlah-films) | Plays, previews and cuts videos, in a process of its own |
| [`lanlah-store`](crates/lanlah-store) | History, contacts, permissions and search |
| [`lanlah-desktop`](crates/lanlah-desktop) | The tray icon, notifications, starting with the computer, dropped files |
| [`lanlah-keys`](crates/lanlah-keys) | Global hotkeys |
| [`lanlah-seal`](crates/lanlah-seal) | Files that only open with a password |
| [`lanlah-shield`](crates/lanlah-shield) | Keeps the program running when a decoder trips over broken data |
| [`lanlah-punctual`](crates/lanlah-punctual) | Keeps sound and pictures on time while other programs use the whole processor |
| [`lanlah-wire`](crates/lanlah-wire) | IDs, keys, signed events and messages. No input or output at all |

| Folder | What's in it |
|---|---|
| [`docs`](docs) | The [user guide](docs/guide.md), [plugins](docs/plugins.md), the [architecture](docs/architecture.md), the [protocol](docs/protocol.md), the [design](docs/design.md), and [how to test on GitHub's machines](docs/testing-on-github.md) |
| [`plugins`](plugins) | Nine plugins, the Rust kit for writing them, and the starter projects |
| [`packaging`](packaging) | Installers and packages for every system |
| [`scripts`](scripts) | Tests with real windows and real networks |
| [`website`](website) | [The website](https://alyaqdhans.github.io/LANlah/), built from the guide and this page |
| [`vendor`](vendor) | Copies of three crates with a small change in each, the parts of FFmpeg that LANlah needs, the interfaces of NVIDIA's and AMD's encoders, and the reasons |
| [`assets`](assets) | Fonts, icons and their licences |

## How it is tested

GitHub runs all of this on Windows, macOS and Linux for every change:

- **More than 1,000 tests.** Some use random input for things that must always hold. For the chain, for example, four people write, delete, vote, forget and meet in a different order every time, and have to end up with exactly the same chat.
- **Complete clients that talk to each other.** Their microphones only exist in memory. Each one hums its own note, and the test listens for who can be heard. The screens they share show sand dunes, with a number in the corner that tells which picture arrived.
- **More than 40 simulated networks** with different speeds, buffers, delays, losses and dropouts, in which a minute passes in an instant.
- **A walk through the real app** in both languages, with four simulated friends. It takes more than 100 screenshots.
- Lints, formatting, and the licences and known vulnerabilities of all dependencies.

Before a version is released, every package is built, installed, started and removed again, on Windows also while LANlah is running.

## Roadmap

| Version | What's new | |
|---|---|---|
| [0.1.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.1.0) | Chat | Released |
| [0.2.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.2.0) | Voice | Released |
| [0.2.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.2.1) | RPM and MSI packages | Released |
| [0.3.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.3.0) | Screen sharing | Released |
| [0.3.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.3.1) | Live connection details, full Markdown | Released |
| [0.4.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.4.0) | Chats that nobody can rewrite, catching up with progress, a history that doesn't grow forever, group votes | Released |
| [0.5.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.5.0) | Files and folders of any size from several people at once, pictures in chats, storage limits, a warning when a clock is wrong | Released |
| [0.6.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.6.0) | Tray icon, notifications, hotkeys in games, noise removal, lighter sound for weak connections, details for everything, moving to another computer | Released |
| [0.7.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.7.0) | More viewers by passing streams on, a tenth of the data for quiet scenes, steady streams on weak connections, single files from a folder, the website, a clean uninstall, an instant start | Released |
| [0.7.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.7.1) | Motion: the line draws the window, colours fade into each other, and nothing covers what you're reading | Released |
| [0.8.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.8.0) | Plugins and a place to share them, roles and permissions, classes, `lanlah` on the command line | Released |
| [0.9.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.9.0) | NetBird without typing an address, what's new in every version, a setup wizard for the MSI package, plainer words everywhere | Released |
| [1.0.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v1.0.0) | Friends in different networks connected through you, slow mode, graphics cards on Linux, steady streams over Wi-Fi and VPNs, and every screen polished | Released |
| [1.0.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v1.0.1) | Small fixes from the first day | Released |
| [1.0.2](https://github.com/Alyaqdhans/LANlah/releases/tag/v1.0.2) | A clearer interface, a search for settings, undo, and updates that install themselves everywhere | Released |
| [1.0.3](https://github.com/Alyaqdhans/LANlah/releases/tag/v1.0.3) | There at once when you start it, shared screens that stay calm and clear, and switches that show how things are | Released |
| [1.1.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v1.1.0) | Videos that play right in the chat, sharper games, chats that never end up empty | Released |
| [1.1.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v1.1.1) | A little old telly next to whoever shares their screen, people with the same name told apart, and classes in which the teacher picks who talks | **Latest release** |

[Issue 33](https://github.com/Alyaqdhans/LANlah/issues/33) follows every step, and [the changelog](CHANGELOG.md) lists what's new in each version.

## Questions

<details>
<summary><b>Does it work over the internet?</b></summary>

Yes, through a virtual network like Radmin VPN, Tailscale or ZeroTier. If your friends use different ones, someone who's in both can connect them. On its own, LANlah can't get through the routers of two homes, because that would take a server in between.

</details>

<details>
<summary><b>How many people can talk, and how many can watch?</b></summary>

Everyone sends directly to everyone else, so the limit is each person's upload speed. A voice takes about 90 kbit/s per listener, or less on weak connections, so 5 Mbit/s are enough for dozens of people. A screen takes 2 to 12 Mbit/s per viewer. On a local network that hardly matters. A home connection is enough for two or three viewers, and when there are more, they pass the stream on to each other. With 10 people who can each send 20 Mbit/s, everyone gets 12 Mbit/s instead of 2.3. With 20 people it's 9.5 instead of 0.8.

</details>

<details>
<summary><b>How large can a file be?</b></summary>

As large as the disks on both sides allow. Downloads continue after an interruption, so it's fine if one takes all night. Between two clients on the same computer, LANlah has moved 200 MB per second, so your network will usually be the limit.

</details>

<details>
<summary><b>Is a file sent to one group member after the other?</b></summary>

No, that would take longer. Everyone gets a different part from the sender at the same time, and then they swap parts with each other. The sender uploads about one copy, no matter how many people there are. If everyone has 20 Mbit/s of upload, three people have a 100 MB file after about 50 seconds. One after the other, the last one would wait two minutes.

</details>

<details>
<summary><b>Why can't I download a file someone sent?</b></summary>

Because it's a large one and you weren't there when it was sent. Large files are only sent once, so that nobody has to store everyone else's films. Press the button that asks the sender for it, and they can decide to send it to you.

</details>

<details>
<summary><b>Can I have a group where only I can talk?</b></summary>

Yes. Choose **Class** when you create the group. You talk and share, and everyone else listens and watches. If a student raises a hand, you can let them speak or share for as long as the lesson lasts. You can change every single permission later, for everyone or for one person.

</details>

<details>
<summary><b>Are plugins safe?</b></summary>

Safer than most, but use your judgement. A plugin runs in a sandbox and can only do what you've allowed, and you can change your mind at any time. The ones in the public list are built by GitHub from their source code, tested, and scored from 0 to 10, with reasons you can read before you add them. A `.lanlah` file from somewhere else hasn't been checked by anyone, so only open it if you trust the person who made it.

</details>

<details>
<summary><b>Is there a version for phones?</b></summary>

No, and none is planned. LANlah is a desktop program.

</details>

<details>
<summary><b>Do we all need the same version?</b></summary>

No, you can mix them. An older version skips what it doesn't know: with 0.2 you can talk and chat but don't see shared screens, with 0.3 you don't see votes, with 0.4 you don't see files, and before 0.8 you don't see roles, although everyone else's LANlah still respects them. To be connected through someone else, all three need 1.0 or newer.

</details>

<details>
<summary><b>What happens when someone deletes a message?</b></summary>

It disappears for everyone whose LANlah hears about it, along with its earlier versions. The chain only keeps a fingerprint, and that doesn't tell what was written. As anywhere else, you can't take back what someone has already read or copied.

</details>

<details>
<summary><b>Is this a blockchain?</b></summary>

It uses the part that's useful here: every entry has a signature and the fingerprints of the ones before it, so nobody can change the past without everyone noticing. It has none of the rest. There are no coins, no mining, no fees, and no copies with strangers. Only the people in a chat have it.

</details>

<details>
<summary><b>Will it fill up my disk?</b></summary>

No. Messages are kept for a year, and older ones are removed little by little. A short one takes about 360 bytes, so ten thousand of them need less space than a single song.

Small files share 5 GB. When that's full, the ones nobody has opened for the longest time make room for new ones. Files of 100 MB and more only download if you want them, and they have their own limit.

You can change all of these numbers. **Settings → Storage** shows what every chat takes and lets you decide how long it's kept, from a month to forever.

</details>

<details>
<summary><b>Can I be the same person on two computers?</b></summary>

Yes, but not at the same time. **Settings → Profile → Save as a file** packs up everything. On the other computer, choose **I use LANlah on another computer** when it starts for the first time. After that, you can switch between them whenever you like. If both are running, other people only find one of them, and LANlah tells you.

</details>

<details>
<summary><b>Why does LANlah keep running after I close it?</b></summary>

So that messages and calls still reach you. The tray icon opens the window again, and **Quit LANlah** in its menu ends it completely. If you'd rather have the window do that, change it in **Settings → Startup and window**. While nothing is going on, LANlah uses no processor time.

</details>

<details>
<summary><b>Which graphics interface should I choose?</b></summary>

Leave it on **Automatic**, which picks the best one that works. If the window flickers or stays black, try another one in **Settings → Graphics**.

</details>

## Help and contributing

- **Something doesn't work?** Have a look at the [guide](docs/guide.md#troubleshooting), then [open an issue](https://github.com/Alyaqdhans/LANlah/issues/new/choose).
- **Got a question or an idea?** [Start a discussion](https://github.com/Alyaqdhans/LANlah/discussions), in English or Arabic.
- **Want to help?** [CONTRIBUTING.md](CONTRIBUTING.md) tells you how to get started.
- **Found a security problem?** Please [report it privately](SECURITY.md).

If you like LANlah, a star helps other people find it.

## Thanks

LANlah builds on the work of many people, among them the authors of these projects:

| For | Projects |
|---|---|
| Window | [iced](https://github.com/iced-rs/iced), [wgpu](https://github.com/gfx-rs/wgpu) |
| Network | [quinn](https://github.com/quinn-rs/quinn), [rustls](https://github.com/rustls/rustls), [AWS-LC](https://github.com/aws/aws-lc), [Tokio](https://tokio.rs) |
| Sound | [Opus](https://opus-codec.org), [Sonora](https://github.com/dignifiedquire/sonora), [NetEq](https://github.com/security-union/videocall-rs), [DPDFNet](https://github.com/ceva-ip/DPDFNet), [nnnoiseless](https://github.com/jneem/nnnoiseless), [cpal](https://github.com/RustAudio/cpal) |
| Screens and pictures | [libaom](https://aomedia.googlesource.com/aom), [rav1d](https://github.com/memorysafety/rav1d), [FFmpeg](https://ffmpeg.org), [jxl-rs](https://github.com/libjxl/jxl-rs), [image](https://github.com/image-rs/image) |
| Files | [BLAKE3](https://github.com/BLAKE3-team/BLAKE3), [age](https://age-encryption.org) |
| Desktop | [zbus](https://github.com/z-galaxy/zbus), [ksni](https://github.com/iovxw/ksni), [objc2](https://github.com/madsmtm/objc2), [windows-rs](https://github.com/microsoft/windows-rs) |
| History | [SQLite](https://sqlite.org), [rusqlite](https://github.com/rusqlite/rusqlite) |
| Plugins | [Wasmtime](https://wasmtime.dev), [WebAssembly component model](https://github.com/WebAssembly/component-model) |
| Fonts and icons | [Kufam](https://github.com/originaltype/kufam), [IBM Plex](https://github.com/IBM/plex), [Lucide](https://lucide.dev) for the icons, [Twemoji](https://github.com/jdecked/twemoji) for the emoji, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |

[The licences of the fonts and icons](assets/fonts/licenses) are included, and every package comes with the licences of everything else inside it.

## License

Copyright © 2026 Alyaqdhans. LANlah is free software. You may use it, share it and change it under the terms of the [GNU General Public License](LICENSE), version 3 or any later version. If you pass it on, changed or not, you also have to pass on the source code under the same terms, so LANlah stays open for good. It comes without any warranty. Versions before 0.3.0 are under the MIT license.
