# What's new

What's new in every version of LANlah. You can also read this in the app, under **Settings → About and updates → What's new**.

## 1.1.1 · A telly for whoever shares, easier classes (2027-01-02)

### Screen sharing

- Whoever shares their screen gets a little old telly next to their letter. It shows a play sign until you watch, and then how many people are watching
- Letters keep their colour while somebody shares, and purple is now a colour that you can choose for your line

### Calls and classes

- In a large call, those who matter stand on the line: whoever talks, shares or raises a hand. A number counts everyone else, so even with 40 people you can read every name
- When a teacher lets you speak, a button on the line says so, and your microphone stays off until you press it. Nobody is heard without knowing it
- Add everyone who's on the line to a new group with one press
- When a whole class watches on the same Wi-Fi, a shared screen starts more smoothly, and it catches up as soon as someone raises a hand

### Chats and people

- People whose names begin with the same letter get a small second one: S with a small l is Salim, and S with a small r is Sara
- People with the very same name get a number. It's the same for everyone in the group, so you can call for Ahmed 2

### Fixed

- The note after an update no longer lies on top of names on the start screen

## 1.1.0 · Videos in the chat, sharper games (2027-01-02)

### Videos

- Videos play right in the chat, straight from everyone who has them. Jump anywhere, and download them only if you want to
- The scissors send just a part of a video, and nobody gets more than that
- A harmful video can't reach your files or the network

### Screen sharing

- Games look sharper: on NVIDIA and AMD cards, the same picture needs about a third less bandwidth
- Sharing starts at 30 frames per second. Choose 60 for fast games: NVIDIA cards keep up, even while the game uses the whole card
- You can see who is watching your screen
- Right-click the share button, or press the small arrow next to it, to change the quality and the sound right there

### Calls

- The microphone and the headphones are always there, even without a call, and move up into the call with you
- Both have a menu for the device and the volume, and noise removal has one for its levels

### Chats and people

- Old messages never leave a chat empty: the last 200 stay, however old they are. The first screen asks how long to keep the rest
- Remove people and groups you no longer need from your lists

### Look and feel

- Everyone's letter has the colour of the line they chose, and there are four new ones: turquoise, sky, olive and clay
- The line to someone who's offline breaks in two. When they come back, it closes, and the messages that waited run along it to them
- Going from a chat to the start screen and back looks like opening LANlah
- The icon next to the clock lights up while you talk

### Fixed

- Opening LANlah a second time brings its window back, instead of saying that it's already running
- The list of graphics cards showed some that don't really exist
- "Last seen" and the connection could give away people who appear offline
- On a fast computer, the opening had no time to play
- Quitting while the disk was busy could throw away the progress of a download

## 1.0.3 · Steady shared screens, buttons that show what's on (2027-01-01)

### Screen sharing

- When you watch a shared screen, you always get the size the other person chose, small text stays readable, and the picture no longer jumps around in its own window
- A number next to your letter shows how many people are watching your screen

### Look and feel

- LANlah shows its logo as soon as you open it, and the window closes instantly
- Buttons show how things are right now: a crossed-out bell means muted, a filled star means favourite
- Yes is green and no is red, everywhere
- Icons in menus are grey now, except for the ones that delete or end something
- The settings open all the way to the top again
- Words on buttons no longer get cut off in small windows

### Updates and installing

- On Bazzite and Silverblue, RPM updates no longer need a restart, starting with the next update
- The MSI installer never asks for a restart anymore

## 1.0.2 · Clearer chats, colours with a meaning (2026-12-31)

### Chats

- All messages are on one side now, with a letter, a name and a time. Point at a message to see when it was sent
- You can undo deleting a message for 8 seconds
- The dots that wait on the line tell you which message they are, and hints have a new look

### Calls and screen sharing

- A call waits two minutes for someone who has lost their connection
- The graphics card you choose also encodes your shared screen. Many laptops used the weaker one before
- Files are much faster while someone shares their screen, above all on unstable connections

### Look and feel

- Colours have a meaning: green starts something, red ends or deletes, violet is sharing, blue is pictures and films, yellow needs your attention
- The settings have groups, icons and a search, and they save by themselves

### Updates and installing

- Updates install themselves on Linux and Mac, too, starting with the next one

### Fixed

- Pressing a picture that was still loading, "Clear everything", and the copy button next to long lines of code

## 1.0.1 · Updates with one click (2026-12-30)

### Updates and installing

- LANlah looks for updates by itself and installs them on Windows with one click. You can turn this off
- The switch for starting with your computer is on the first screen now

### Calls and screen sharing

- A sound and a colour tell you when someone starts sharing
- Calls in groups have their own icon, and the chat says how long they were

### Look and feel

- Buttons look like buttons now, and the one for leaving a call is red
- Double-click the paper clip to choose files right away

### Fixed

- You could appear in your own list of people
- The button for noise removal was the wrong way round

## 1.0.0 · Friends in other networks (2026-12-30)

### Connections

- Talk to friends on another network through someone who is on both. That person has to agree first, and can't listen in

### Groups

- Slow mode, from 5 seconds to an hour between two messages
- You see the names of everyone in your groups, even if you've never been connected to them
- Groups and people are separate lists now, and you can fold them up

### Faster

- Shared screens and files are four to five times as fast on unstable connections
- On Linux, the graphics card takes care of games and films, whether you share or watch

### Look and feel

- Press the house or Esc to go back to the start screen
- A black background for OLED screens
- More things move instead of just appearing

### Fixed

- Two members of a group could see different permissions, or miss that a message was deleted
- On Linux, a broken message from another program could cut LANlah off from the desktop ([RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740))

## 0.9.0 · NetBird, and clearer words (2026-12-30)

### Connections

- LANlah finds people over NetBird by itself, and over Tailscale on a Mac
- Shared screens and files are up to five times as fast over Wi-Fi and a VPN

### Look and feel

- Clearer words everywhere, in English and Arabic
- The buttons in a call show what's on and off, with a short sound that you can turn off

### Updates and installing

- You can read what's new in every version right in the app
- A button that looks for updates, in **Settings → About**
- The MSI package has a setup wizard, and uninstalling asks whether to delete your data

### Fixed

- Cut-off words in texts that mix Arabic and English, the number pad, and leftover `.part` files

## 0.8.0 · Plugins, and roles in groups (2026-12-29)

### Plugins

- Dice, games, to-do lists, reminders, voice effects and more. They run in a sandbox and ask for every permission
- Find them in **Settings → Plugins** or on [the website](https://alyaqdhans.github.io/LANlah/plugins/), each with a safety score
- Write your own in any language that compiles to WebAssembly
- Make your own colours, sounds and translations, without writing code

### Groups

- Roles and permissions, for good or for a while
- Classes and announcement groups: one person talks, the others raise their hand
- Groups can vote on who joins, who leaves and who owns the group
- `@everyone` notifies the whole group

### More

- Use LANlah from the command line, scripts and bots
- On Wayland, you can drag files into the window
- The guide, the README and the website have been rewritten

## 0.7.1 · Everything moves (2026-12-28)

### Look and feel

- An opening animation that you can skip or turn off
- Colours fade when you switch the theme
- Menus and dialogs move when they close
- Nothing covers your messages or the people in a call anymore

### More

- A short film on [the website](https://alyaqdhans.github.io/LANlah/) shows how LANlah works

### Fixed

- The cursor could disappear in long texts, and some pictures had the wrong colours

## 0.7.0 · A shared screen for as many as you like (2026-12-28)

### Screen sharing

- If your upload is too slow for everyone who watches, they pass the picture on to each other
- Shared screens need far less data, and one bad connection no longer slows down the others
- Choose between a quick picture and a clear one, or let LANlah decide
- Text is sharp right away, and even very slow connections get a picture that moves

### Files

- Look into a folder and pick single files before you download it
- Downloads never replace files that you already have
- You can limit how much LANlah uploads
- **Settings → Storage** can delete everything LANlah has stored

### More

- The window opens faster and doesn't wake the large graphics card of a laptop
- [A website](https://alyaqdhans.github.io/LANlah/) with the downloads and the guide

### Fixed

- The text of an edited message could stay on a disk after it was deleted
- LANlah didn't always notice when another program used its port

## 0.6.0 · Notifications, shortcuts, less noise (2026-12-27)

### On your computer

- LANlah keeps running when you close the window, with an icon next to the clock
- Notifications from your system, and you can reply right there where the system allows it
- Shortcuts that work in any program, such as push to talk and mute
- LANlah tells you about new versions and can start with your computer
- On Windows, updates no longer need a restart

### Calls

- Noise removal for keyboards, fans, dogs and traffic, all on your own computer
- Calls stay on time on slow connections

### More

- Technical details about messages, calls and files, if you want to see them
- Move everything to another computer with one protected file
- Save a chat as a web page, Markdown or JSON
- You can use everything with the keyboard, and search for emoji by name

## 0.5.0 · Files of any size (2026-12-26)

### Files

- Send files and folders of any size. Downloads go on after an interruption
- Downloads come from everyone who already has a part of the file
- The details of a file show who has what, and how fast it is
- Small files download by themselves and take up to 5 GB. Large files are only sent once
- Groups can vote on their limits for files

### Pictures

- Pictures appear in the chat, and you can zoom and browse through them
- Paste pictures from the clipboard

### Good to know

- LANlah shows the right times, even if someone's clock is wrong
- After this update, older versions can't open your history anymore

## 0.4.0 · A history nobody can change (2026-12-26)

### Your history

- Every message is signed and linked to the ones before it, so nobody can secretly change the history
- When you come back, you get what you missed from several people at once
- Messages are kept for a year. You can choose anything from a month to forever
- Groups vote on how long they keep their messages
- See what a message said before it was edited
- Deleted messages are really gone from the disk
- See how much space everything uses, and clear it

### Good to know

- After this update, older versions can't open your history anymore

## 0.3.1 · Formatted messages (2026-12-26)

### Chats

- Full Markdown: headings, lists, tables, quotes, links and code with colours
- Buttons and shortcuts for formatting, and a preview for long texts

### Calls

- See how good the connection to everyone in a call is: delay, lost packets and speed

### Fixed

- Messages with thousands of asterisks could freeze LANlah

## 0.3.0 · Share your screen (2026-12-26)

### Screen sharing

- Share a screen or a window, with its sound. Several people can share at the same time
- Text stays sharp and games stay smooth, with AV1, HEVC or H.264
- Voice goes first when the connection gets tight
- Watch in the chat, in full screen or in a window of its own
- Set the volume of every shared screen

### Good to know

- LANlah is now under the GNU GPL, version 3 or later. Older versions keep the MIT licence
- Building LANlah now needs NASM and Perl

## 0.2.1 · RPM and MSI packages (2026-12-25)

### Updates and installing

- An RPM package for Fedora, Red Hat Enterprise Linux 10 and openSUSE
- An MSI package for Windows

## 0.2.0 · Voice chats and calls (2026-12-25)

### Calls

- A voice chat in every group, and calls between two people
- Echo and noise are removed, and quiet voices get louder
- Push to talk, talk when you speak, or always on
- Voice stays on time, whatever else uses the connection
- Set the volume for each person
- Switch the microphone or the speakers during a call
- Missed calls show up in the chat

### Good to know

- Building LANlah now needs CMake, and `libasound2-dev` on Debian and Ubuntu

## 0.1.0 · Chatting without a server (2026-12-25)

### The first version

- Chat with everyone on your network, without a server and without an account
- People show up by themselves, also over Radmin VPN, Tailscale and ZeroTier
- Groups and private chats with replies, reactions, editing, search and pinned messages
- Messages to people who are offline arrive as soon as you're both online
- Everything is encrypted
- Arabic and English, light and dark
- For Windows, macOS and Linux
