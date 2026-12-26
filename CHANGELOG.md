# Changes

Every version of LANlah and what is new in it. Version numbers follow [Semantic Versioning](https://semver.org).

## 0.5.0

Files, pictures, and clocks that are wrong.

- **Send files and folders of any size.** Drop them into the window or press the paper clip. Every part is checked, so what arrives is what was sent, and after an interruption or a restart it goes on from there
- **From several people at once.** Whoever has a part already hands it on, so a file for a whole group often leaves its sender's computer only once. Voices and screens still go first
- **See exactly what happens.** The small arrow next to a file opens its details: a line for everybody that shows which parts they have, what moves between whom at this moment, how fast that is, and how many copies you have sent. They are closed unless you want to see them
- **Small files belong to everybody in a conversation.** They come by themselves, and whoever comes back later gets them from anybody who has them. LANlah has 5 GB for them, and when that is used up, whatever nobody has looked at for the longest time goes first
- **Large files are sent once,** to those who are on the line. Everybody else sees that there was something and can ask its sender for it, so nobody has to keep the films of all others
- **Pictures stand in the conversation,** and those that move do so. Press one to give it all the room there is, turn the wheel to come closer, and go on with the arrow keys
- Paste a picture right from the clipboard. It travels as JPEG XL, which loses nothing
- Groups can vote on how much room small files get, and from which size on a file is only sent once. Your own limits always count more
- A page in the settings for all of this: what comes without asking, how much room it may take, where downloads go, and how fast files are sent and received
- **One wrong clock does not spoil a conversation any more.** LANlah compares the clocks of everybody who is connected. If yours is wrong, it tells you so and goes by the others, and what somebody has written with a clock that was a year ahead gets the right time
- Left and right cannot trade places any more in what others show while the computer is very busy
- Older versions can still take part, but they do not see files. LANlah tells you who that is when you send one
- The history is taken over at the first start. After that, versions before 0.5 cannot open it any more

## 0.4.0

Groups you can rely on, and a history that does not grow for ever.

- **A chain that nobody can change.** Everybody signs what they write, and names what was there before it. So a conversation holds together like a chain: nobody can change, remove or slip in anything without the others noticing, not even whoever wrote it. The details of a conversation show how it is woven together, have a code that two people can compare, and check every single signature if you like. If something does not fit, LANlah says so at once
- **Catching up.** Whoever comes back gets what they have missed from several people at once. The line below the conversation grows as far as messages have arrived, the list says how many percent that is, and the conversation opens at the first new message and says how many there are, and since when
- **Messages are kept for a year,** and older ones are forgotten little by little. Pinned ones stay. You can decide otherwise, for everything or for a single conversation, from a month to for ever. A clock that somebody sets ahead for a while, for instance because of a game, does not cost any messages
- **Groups vote.** Anybody can propose for how long the group keeps its messages, and more than half of the members decide about it within three days. Whoever agrees stands on the line, whoever does not hangs below it
- See what a message said before it was edited
- What is deleted or forgotten is really gone from the disk, and what is kept takes about a third of the room
- A page in the settings for all of this: how much room everything takes, how long it is kept, what every single conversation has to do with that, where a vote is open, and a way to clear one of them or everything
- A group that somebody clears stays in the list. Before, it was gone until somebody else wrote there
- Whoever reads something further up stays there, no matter how much arrives in the meantime
- In the middle of a long conversation, the button that leads to the newest message is there again
- In Arabic, the large number of a connection stands where reading begins
- Older versions can still take part. They do not see votes, and what they write is signed, but not woven into the chain
- The history is taken over at the first start. After that, versions before 0.4 cannot open it any more

## 0.3.1

Connections and Markdown.

- See live how the connections to everybody in a voice are doing: a line for each person that runs the higher, the longer packets take. A press shows the last five minutes, the average, how much it varies, lost packets, what is sent and received at the moment, the network, and what all that means
- All of Markdown: titles, lists inside of lists, tasks to tick, tables, quotes inside of quotes, links with a name, lines that divide, and code in the colours of its language with a button that copies it. Italic letters are real ones now
- Text looks the way it is going to while you write it. **Aa** next to it unfolds controls for everything Markdown can do, and there are keys for them such as Ctrl+B
- Lists go on by themselves, Tab moves entries and goes from cell to cell in tables, and an address pasted over some words makes a link of them
- All the room for something long, with a view of what others are going to see: press the arrows at the end of the controls, or Ctrl+Shift+E
- In the middle of some code, Enter starts a new line instead of sending
- Messages that are made to keep others waiting, for instance out of thousands of stars, do not work any more

## 0.3.0

Show each other something.

- Everybody in a voice can show a screen or a window, with its sound, and several people can do that at once
- Letters stay sharp and games stay fluent: LANlah notices what is shown, and encodes it with the processor or the graphics adapter, in the newest format that everybody who watches can show (AV1, HEVC or H.264)
- Everybody gets as much as their connection can carry. Whoever can carry far less than the others gets a lighter version. Voices always go first
- What others show hangs from the line like a projection screen. Pull the rod to make it larger, push it up to stop watching. It can also fill the screen, or have a window of its own that stays in front of a game
- How loud a show is for you, and in numbers how well it arrives
- Choosing works the way every system wants it: a list with small pictures on Windows and X11, the dialog of the desktop on Wayland, and on macOS 14 and later the window of the system, for which LANlah needs no permission
- A page in the settings for how good shows are at most
- Voices come on time where several people use the same wireless network, and when a connection suddenly gets slower
- LANlah is under the GNU General Public License now, version 3 or any later version. Whoever passes it on has to pass on the source code as well, so it stays open for good. Older versions keep the MIT license
- The licenses of all other programs inside LANlah come with it, see the settings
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
