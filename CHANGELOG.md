# What's new

What's new in every version of LANlah. You can also read this in the app, under **Settings → About and updates → What's new**.

## 1.0.3 (2027-01-01)

- LANlah shows its logo as soon as you open it, and the window closes instantly
- Buttons show how things are right now: a crossed-out bell means muted, a filled star means favourite
- Yes is green and no is red, everywhere
- When you watch a shared screen, you always get the size the other person chose, small text stays readable, and the picture no longer jumps around in its own window
- A number next to your letter shows how many people are watching your screen
- The settings open all the way to the top again
- On Bazzite and Silverblue, RPM updates no longer need a restart, starting with the next update
- Words on buttons no longer get cut off in small windows
- The MSI installer never asks for a restart anymore
- Icons in menus are grey now, except for the ones that delete or end something

## 1.0.2 (2026-12-31)

- All messages are on one side now, with a letter, a name and a time. Point at a message to see when it was sent
- Colours have a meaning: green starts something, red ends or deletes, violet is sharing, blue is pictures and films, yellow needs your attention
- The settings have groups, icons and a search, and they save by themselves
- You can undo deleting a message for 8 seconds
- Updates install themselves on Linux and Mac, too, starting with the next one
- A call waits two minutes for someone who has lost their connection
- Files are much faster while someone shares their screen, above all on unstable connections
- The graphics card you choose also encodes your shared screen. Many laptops used the weaker one before
- Hints have a new look, and the dots that wait on the line tell you which message they are
- Fixed: pressing a picture that was still loading, "Clear everything", and the copy button next to long lines of code

## 1.0.1 (2026-12-30)

- LANlah looks for updates by itself and installs them on Windows with one click. You can turn this off
- The switch for starting with your computer is on the first screen now
- Double-click the paper clip to choose files right away
- A sound and a colour tell you when someone starts sharing
- Calls in groups have their own icon, and the chat says how long they were
- Buttons look like buttons now, and the one for leaving a call is red
- Fixed: you could appear in your own list of people
- Fixed: the button for noise removal was the wrong way round

## 1.0.0 (2026-12-30)

- Talk to friends on another network through someone who is on both. That person has to agree first, and can't listen in
- Slow mode for groups, from 5 seconds to an hour between two messages
- You see the names of everyone in your groups, even if you've never been connected to them
- Groups and people are separate lists now, and you can fold them up
- Press the house or Esc to go back to the start screen
- A black background for OLED screens
- Shared screens and files are four to five times as fast on unstable connections
- On Linux, the graphics card takes care of games and films, whether you share or watch
- More things move instead of just appearing
- Fixed: two members of a group could see different permissions, or miss that a message was deleted
- Fixed: on Linux, a broken message from another program could cut LANlah off from the desktop ([RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740))

## 0.9.0 (2026-12-30)

- LANlah finds people over NetBird by itself, and over Tailscale on a Mac
- Clearer words everywhere, in English and Arabic
- You can read what's new in every version right in the app
- A button that looks for updates, in **Settings → About**
- The MSI package has a setup wizard, and uninstalling asks whether to delete your data
- The buttons in a call show what's on and off, with a short sound that you can turn off
- Shared screens and files are up to five times as fast over Wi-Fi and a VPN
- Fixed: cut-off words in texts that mix Arabic and English, the number pad, and leftover `.part` files

## 0.8.0 (2026-12-29)

- Plugins: dice, games, to-do lists, reminders, voice effects and more. They run in a sandbox and ask for every permission
- Find them in **Settings → Plugins** or on [the website](https://alyaqdhans.github.io/LANlah/plugins/), each with a safety score
- Write your own in any language that compiles to WebAssembly
- Make your own colours, sounds and translations, without writing code
- Roles and permissions in groups, for good or for a while
- Classes and announcement groups: one person talks, the others raise their hand
- Groups can vote on who joins, who leaves and who owns the group
- Use LANlah from the command line, scripts and bots
- `@everyone` notifies the whole group
- On Wayland, you can drag files into the window
- The guide, the README and the website have been rewritten

## 0.7.1 (2026-12-28)

- An opening animation that you can skip or turn off
- Colours fade when you switch the theme
- Menus and dialogs move when they close
- Nothing covers your messages or the people in a call anymore
- A short film on [the website](https://alyaqdhans.github.io/LANlah/) shows how LANlah works
- Fixed: the cursor could disappear in long texts, and some pictures had the wrong colours

## 0.7.0 (2026-12-28)

- If your upload is too slow for everyone who watches, they pass the picture on to each other
- Shared screens need far less data, and one bad connection no longer slows down the others
- Choose between a quick picture and a clear one, or let LANlah decide
- Text is sharp right away, and even very slow connections get a picture that moves
- Look into a folder and pick single files before you download it
- **Settings → Storage** can delete everything LANlah has stored
- The window opens faster and doesn't wake the large graphics card of a laptop
- [A website](https://alyaqdhans.github.io/LANlah/) with the downloads and the guide
- You can limit how much LANlah uploads
- Downloads never replace files that you already have
- Fixed: the text of an edited message could stay on a disk after it was deleted
- Fixed: LANlah didn't always notice when another program used its port

## 0.6.0 (2026-12-27)

- LANlah keeps running when you close the window, with an icon next to the clock
- Notifications from your system, and you can reply right there where the system allows it
- Shortcuts that work in any program, such as push to talk and mute
- Noise removal for keyboards, fans, dogs and traffic, all on your own computer
- Calls stay on time on slow connections
- Technical details about messages, calls and files, if you want to see them
- Move everything to another computer with one protected file
- Save a chat as a web page, Markdown or JSON
- LANlah tells you about new versions and can start with your computer
- You can use everything with the keyboard, and search for emoji by name
- On Windows, updates no longer need a restart

## 0.5.0 (2026-12-26)

- Send files and folders of any size. Downloads go on after an interruption
- Downloads come from everyone who already has a part of the file
- The details of a file show who has what, and how fast it is
- Small files download by themselves and take up to 5 GB. Large files are only sent once
- Pictures appear in the chat, and you can zoom and browse through them
- Paste pictures from the clipboard
- Groups can vote on their limits for files
- LANlah shows the right times, even if someone's clock is wrong
- After this update, older versions can't open your history anymore

## 0.4.0 (2026-12-26)

- Every message is signed and linked to the ones before it, so nobody can secretly change the history
- When you come back, you get what you missed from several people at once
- Messages are kept for a year. You can choose anything from a month to forever
- Groups vote on how long they keep their messages
- See what a message said before it was edited
- Deleted messages are really gone from the disk
- See how much space everything uses, and clear it
- After this update, older versions can't open your history anymore

## 0.3.1 (2026-12-26)

- See how good the connection to everyone in a call is: delay, lost packets and speed
- Full Markdown: headings, lists, tables, quotes, links and code with colours
- Buttons and shortcuts for formatting, and a preview for long texts
- Fixed: messages with thousands of asterisks could freeze LANlah

## 0.3.0 (2026-12-26)

- Share a screen or a window, with its sound. Several people can share at the same time
- Text stays sharp and games stay smooth, with AV1, HEVC or H.264
- Voice goes first when the connection gets tight
- Watch in the chat, in full screen or in a window of its own
- Set the volume of every shared screen
- LANlah is now under the GNU GPL, version 3 or later. Older versions keep the MIT licence
- Building LANlah now needs NASM and Perl

## 0.2.1 (2026-12-25)

- An RPM package for Fedora, Red Hat Enterprise Linux 10 and openSUSE
- An MSI package for Windows

## 0.2.0 (2026-12-25)

- A voice chat in every group, and calls between two people
- Echo and noise are removed, and quiet voices get louder
- Push to talk, talk when you speak, or always on
- Voice stays on time, whatever else uses the connection
- Set the volume for each person
- Switch the microphone or the speakers during a call
- Missed calls show up in the chat
- Building LANlah now needs CMake, and `libasound2-dev` on Debian and Ubuntu

## 0.1.0 (2026-12-25)

- The first release: chat with everyone on your network, without a server and without an account
- People show up by themselves, also over Radmin VPN, Tailscale and ZeroTier
- Groups and private chats with replies, reactions, editing, search and pinned messages
- Messages to people who are offline arrive as soon as you're both online
- Everything is encrypted
- Arabic and English, light and dark
- For Windows, macOS and Linux
