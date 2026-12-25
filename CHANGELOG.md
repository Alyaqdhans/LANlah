# Changes

Every version of LANlah and what is new in it. Version numbers follow [Semantic Versioning](https://semver.org).

## 0.3.0

Not finished yet.

- LANlah is under the GNU General Public License now, version 3 or any later version. Whoever passes it on has to pass on the source code as well, so it stays open for good. Older versions keep the MIT license
- For contributors: building needs NASM and Perl now

## 0.2.1

More ways to install.

- An RPM package for Fedora, Red Hat Enterprise Linux 10, openSUSE and their relatives, for x86-64 and ARM
- An MSI package for Windows computers that somebody looks after: it installs for everybody, asks nothing, and opens the firewall

## 0.2.0

Talk to each other.

- Every group has a voice that members join and leave as they like, and a single person can be called
- People in a voice stand on the line, which swings below whoever is talking
- Echo, noise and differences in volume are removed, each of them only if you want
- Heard when you talk, while you hold a key, or always. The key works while a game is in front (Windows and macOS)
- Voices stay on time no matter what else uses the connection: LANlah keeps the queues of the network short instead of filling them. Lost and late packets are hidden
- How loud every single person is, and how well they arrive in numbers
- Microphone and speakers can be changed while talking, and an unplugged one is replaced at once
- Missed calls are noted in the conversation
- A page in the settings for all of this
- Light enough to stay next to a game: in a voice with four people, LANlah takes about 6 % of a single processor core, and half of that while another window is in front
- For contributors: building needs CMake now, and `libasound2-dev` on Debian and Ubuntu

## 0.1.0

The first release. LANlah finds everybody on your networks and lets you chat, without a server and without an account.

- People appear on their own, on local networks and on virtual ones such as Radmin VPN, Tailscale and ZeroTier
- Groups and private chats with replies, reactions, editing, deleting, pinned messages, search, read receipts and formatting
- Messages to people who are away wait until both of you are online, and members of a group pass on what others have missed
- Every connection is encrypted, and everybody proves who they are
- A window that shows how you are connected: one line leads from the person to the place where you write
- Arabic and English, mirrored where necessary, light and dark, with a choice of backgrounds and colours
- Settings for the look, the chat, the network and the graphics, including a list of all graphics adapters
- For Windows, macOS and Linux
