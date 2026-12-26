<div align="center">

<img src="assets/icon/lanlah-256.png" width="112" alt="">

# LANlah

**One line between you and everyone on your network.**<br>
Talk, chat and show your screen without a server, without an account and without the internet.

[Download](https://github.com/Alyaqdhans/LANlah/releases/latest) ·
[User guide](docs/guide.md) ·
[Roadmap](https://github.com/Alyaqdhans/LANlah/issues/33) ·
[العربية](README.ar.md)

</div>

![A group conversation in LANlah](docs/pictures/chat.png)

LANlah finds the people on your network and connects you to them directly. That can be the network at home, at a LAN party or in the office, and just as well a virtual one such as Radmin VPN, Tailscale or ZeroTier. Nothing you say or write passes a computer that does not belong to you or the people you talk to.

## What it does

- **Finds people on its own.** Open it, and whoever else has it open appears.
- **Talk to each other.** Every group has a voice to join and leave, and a single person can be called. Echo and noise are removed, and voices stay clear no matter what else uses the network.
- **Show your screen.** A whole screen or a single window, with its sound, to everybody in the voice, and several people at once. Letters stay sharp, games stay fluent, and everybody gets as much as their connection can carry.
- **Groups and private chats** with replies, reactions, editing, deleting, pinned messages, search, read receipts, code and links.
- **Waits for people who are away.** Messages arrive as soon as both of you are online, and any member of a group can pass on what others have missed.
- **Arabic and English**, including a fully mirrored layout and text that mixes both.
- **Private.** Every connection is encrypted, also against future quantum computers, and everybody proves who they are with a key that never leaves their computer.
- **Lets you choose the graphics adapter**, like a game does. On a laptop, the integrated one saves battery.
- **Light.** The installer is 13 MB, and while nothing happens LANlah uses no processor time. It can stay open next to a game.
- Runs on **Windows, macOS and Linux**.

[Files](https://github.com/Alyaqdhans/LANlah/milestone/4) come next.

![Four people talk to each other, and the line swings below the one who is heard](docs/pictures/voice.png)

Whoever is in a voice stands on the line, and it swings below the one who is talking.

![Two people show something at the same time. Their pictures hang from the line](docs/pictures/show.png)

What they show is let down from the line. Pull the rod to make it larger, push it up when you have seen enough.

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
<td><img src="docs/pictures/away.png" alt="The line is cut, two messages wait on it"></td>
<td><img src="docs/pictures/graphics.png" alt="The list of graphics adapters"></td>
</tr>
<tr>
<td>Omar is away: the line is cut, and two messages wait on it.</td>
<td>Choose which graphics adapter is used.</td>
</tr>
</table>

## Install

Get the file for your system from the [latest release](https://github.com/Alyaqdhans/LANlah/releases/latest). The files are not signed with a paid certificate, which is why Windows and macOS ask once before they open them.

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

If a firewall is active, allow UDP on the ports 47101 and 47110 to 47119.
</details>

## Virtual networks

| Network | What to do |
|---|---|
| Radmin VPN, Hamachi, ZeroTier | Join the same network there and open LANlah. That is all |
| Tailscale | Nothing. LANlah asks Tailscale who is online |
| Anything else | Add your friend's address with the plus sign. One of you is enough |

More in the [user guide](docs/guide.md#virtual-networks).

## Build it yourself

You need [Rust](https://rustup.rs), [CMake](https://cmake.org), [NASM](https://nasm.us), Perl and a C compiler. On Windows, that is the Visual Studio Build Tools, and Perl comes with Git. On Debian and Ubuntu, `sudo apt install build-essential cmake nasm libasound2-dev` installs all of it except Rust.

```sh
git clone https://github.com/Alyaqdhans/LANlah
cd LANlah
cargo run --release
```

[How LANlah works inside](docs/architecture.md), [its protocol](docs/protocol.md) and [why it looks the way it does](docs/design.md) are written down as well. [Contributions are welcome](CONTRIBUTING.md).

## License

Copyright © 2026 Alyaqdhans. LANlah is free software: you may use it, share it and change it under the terms of the [GNU General Public License](LICENSE), version 3 or any later version. Whoever passes it on, changed or not, passes on the source code under the same terms, so LANlah stays open for good. It comes without any warranty. Versions before 0.3.0 are under the MIT license.

The fonts and icons it comes with have [licenses of their own](assets/fonts/licenses). The emoji are [Twemoji](https://github.com/jdecked/twemoji), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
