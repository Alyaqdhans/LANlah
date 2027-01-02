# User guide

[العربية](guide.ar.md)

- [The line](#the-line)
- [Finding people](#finding-people)
- [Virtual networks](#virtual-networks)
- [Voice calls](#voice-calls)
- [Connection quality](#connection-quality)
- [Sharing your screen](#sharing-your-screen)
- [Writing messages](#writing-messages)
- [Sending files](#sending-files)
- [Pictures](#pictures)
- [Videos](#videos)
- [Groups](#groups)
- [Roles and rights](#roles-and-rights)
- [Votes](#votes)
- [Catching up](#catching-up)
- [The message chain](#the-message-chain)
- [Wrong clocks](#wrong-clocks)
- [Plugins](#plugins)
- [Plugin safety](#plugin-safety)
- [Scripts and other programs](#scripts-and-other-programs)
- [Running in the background](#running-in-the-background)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Technical details](#technical-details)
- [Settings](#settings)
- [Your data](#your-data)
- [Moving to another computer](#moving-to-another-computer)
- [Updates](#updates)
- [Uninstalling LANlah](#uninstalling-lanlah)
- [Troubleshooting](#troubleshooting)

## The line

One line runs from the person you're talking to down to the place where you write. It shows you how things are:

| What you see | What it means |
|---|---|
| An unbroken line | You're connected directly |
| A broken line | Nobody in this conversation can be reached right now |
| Dots at the loose end | Messages that will be delivered later. Point at one to see what it says and when you wrote it, or press it to go there |
| The line ends below the page and continues in grey | You were away, and the messages you missed are arriving |
| A green line under someone's letter | They're online |
| Half a line, in yellow | They're away from their computer |
| A red line with a gap | They don't want to be disturbed |
| The colour of a letter | The one this person has chosen for their line. Someone with a version older than 1.1 has a letter in the colour of the text |
| A grey letter without a line | They're offline |
| The line also runs along the top | There's a call in this conversation |
| An old telly next to someone's letter | They're sharing their screen. A play sign means that you can watch, and a number says how many people are watching |
| A small second letter, such as S with a small r | Someone else in this group has the same letter. The small one is the next letter that only their name has: S with a small r is Sara, and S with a small l is Salim |
| A number next to a letter and behind a name | Several people have the same name. The number is the same for everyone in the group, so you can call for Ahmed 2 |
| A number at the end of the line, such as +34 | In a large call, that many more people are there |
| The line swings under someone | That's who you hear talking |
| A screen hangs from the line | Someone is sharing it, and you're watching |

Next to it is the list, in two parts: **Groups** and **People**. Press the name of a part to fold it up. It then says how many unread messages are in there. The house at the top takes you back to the start screen, where everyone who's online stands on the line. Everyone else you've met is listed below. To remove someone, right-click them there and choose **Remove from the list**. Your chat with them goes too, and as soon as they're online again, they're back.

Press the name of an open conversation to see everything about it: members, pinned messages, the connection, [its history](#the-message-chain), how long messages are kept, muting and blocking.

## Finding people

LANlah looks for people on every network your computer is connected to. Anyone on the same network who has it open shows up within a few seconds. You don't need an address, a username or an invitation.

If you don't want strangers to find you, for example on public Wi-Fi, turn off **Settings → Network → Visible to people nearby**. People you already know can still find you.

LANlah remembers the last address of everyone you've met, so it finds them again even on networks that don't carry announcements.

## Virtual networks

**Radmin VPN, Hamachi and ZeroTier** behave like a local network. Join the same network there, open LANlah, and you'll see each other. On Windows, let LANlah through the firewall on public networks as well, because Windows treats these adapters as public.

**Tailscale and NetBird** don't carry announcements, so LANlah asks their apps which computers are in the network and calls them directly. There's nothing to set up in LANlah. Both computers have to be in the same account, because two accounts are two separate networks. With NetBird, the second computer doesn't need an account of its own: create a setup key at `app.netbird.io` under **Settings → Setup Keys**, and join with `netbird up --setup-key KEY`.

**WireGuard, OpenVPN, Cloudflare Mesh and others** usually don't carry announcements either. Press the plus sign, choose **Add by address** and enter your friend's address in the virtual network. They can find it in LANlah under **Settings → Network**. Only one of you has to do this. Once two people are connected, they introduce the others they know, so in the end everyone finds everyone.

**Friends in different networks.** If one friend is only on NetBird and another one only on Radmin VPN, they can't see each other. If you're in both networks, they can still talk, call and share through your computer:

- LANlah asks you first. A question appears below the letter of one of the two: **Connect**, **Once** until you quit LANlah, or **No**. It goes away by itself after a while, and the small mark next to their names brings it back.
- If several people are waiting, it's one question for all of them. From the second time on, you can turn on **Don't ask again**. Your answer, **Always** or **Never**, then goes for everyone in your groups.
- You can't hear or read what they send. It's encrypted from one end to the other.
- It uses some of your upload, but your own calls, screens and files always go first. You can set a limit.
- Press the mark to see how much it is right now, or to stop it. Everything you've decided is in **Settings → Network → Connect others through you**, where you can also choose to always or never allow it.

The other two see the same mark next to each other's names, and through whom they're connected. If they find a direct way later, LANlah uses that instead, and comes back to you if it breaks. All three have to be in the same group and use LANlah 1.0 or later. Written messages reach everyone in a group in any case, because the members pass them on.

You can turn off any network you don't want to use in **Settings → Network**.

## Voice calls

**In a group,** press the sound waves next to its name to start talking. Everyone in the call stands on the line at the top. The others see that in their list and can join with one press whenever they like. Nobody's computer rings for it.

**To call one person,** press the phone next to their name. It rings on their side until they answer, decline, or 45 seconds have passed. A missed call is noted in the conversation and counts as unread. When a call is over, the chat says how long it was, in groups too.

During a call, a row above your own name shows where you're talking, whatever else you're looking at. Use it to mute your microphone, stop hearing the others, or hang up. Without a call, the microphone and the headphones stand next to your name. What you choose there is how your next call begins.

Right-click the microphone, the headphones, noise removal or screen sharing, or press the small arrow next to it, and you can choose another device, change the volume or the quality, and get to the rest of the settings.

**In a large call,** not everyone fits on the line with a name you can read. So it shows the people who matter right now: whoever talks, shares a screen or raises a hand, and always you. The number at its end counts everyone else.

Press someone's name on the line to change how loud they are for you, from silent to twice as loud. LANlah remembers it.

LANlah notices when you talk and sends nothing in between. If it cuts you off, you can change that in **Settings → Voice**: set how loud you have to be, or hold a key while you talk. The [key](#keyboard-shortcuts) also works while you're in a game.

**Noise.** Everything around your voice is removed: keyboards, fans, dogs, traffic, and music too. If you want the others to hear it, press the button next to the headphones, and press it again when you're done. Its small arrow and **Settings → Voice** have four levels, from keeping everything to removing everything. The strongest one adds 40 ms of delay compared to the one before it, and uses about a tenth of one processor core. If your computer is too slow for it, LANlah uses the level before and tells you.

**Weak connections.** If someone's connection is weak, they get a lighter version of your voice, or a very light one if that's still too much, so that it arrives in time. Everyone else still hears full quality. After a while, LANlah tries the better version again. You can see what each person gets, and why, in the details of their [connection](#connection-quality). If you turn off **Automatic quality**, everyone gets the quality you chose, however it arrives.

Your microphone is only on while you're in a call or testing it in the settings.

## Connection quality

During a call, a small curve next to the time shows how long packets take to get there and back, for the person with the worst connection. Press it to see a curve for each person. The higher the curve, the longer packets take, and the scale is the same for everyone.

![A curve for each person shows how long packets take](pictures/connections.png)

Press a person to see everything about that connection. You'll find the same page in the menu of everyone who's connected, and in the details of a private conversation, even when nobody is talking.

![The last five minutes of one connection, its numbers, and what they mean](pictures/connection.png)

| What you see | What it means |
|---|---|
| The curve | The last few minutes. The haze above it reaches up to the slowest packet of each second, and a red mark below it means that something got lost |
| Average, varies by, slowest packet | How long packets took there and back in the last few minutes |
| Lost | How much of what you sent never arrived. Above 1%, LANlah sends every piece of your voice twice |
| You send, you receive | What's going back and forth right now, and what it's made up of |
| Voice held back | How long their voice waits, so that late packets still fit in |
| Voice made up | How much of the sound had to be filled in |

Under the largest number, a sentence tells you what all this means and what could help. If only one person has trouble, it's usually their connection. If everyone does, it's usually yours. The button at the top copies all the numbers, in case you want to send them to someone who's helping you.

## Sharing your screen

In a call, everyone can share a screen or a window, and several people can do it at the same time.

**To share something,** press the screen with the arrow in the row above your own name and choose what to share. Below the previews you can set the quality:

![Screens and windows to choose from, with the quality settings below them](pictures/choose.png)

| Setting | What it does |
|---|---|
| Good for | **Automatic** keeps text sharp and switches over when everything moves, as in a game. **Text** and **Movement** make it stay with one of them |
| Height at most | 1080 is enough for most things. A larger number shows more detail and uses more of the network |
| Pictures per second at most | 30 is enough for almost everything. Choose 60 for fast games |
| With its sound | The others hear the program in the window, or your whole computer if you share a screen. They don't hear their own voices come back |

You can also change all of this while you're sharing, without opening the settings: right-click the button, or press the small arrow next to it.

Everyone gets the size you've chosen here, as long as their connection can handle it. If someone has a slower connection, they get fewer or lighter pictures, and the others don't notice. Voice always goes first.

While you share, a little old telly stands next to your letter, and the number on its screen says how many people are watching. Press the telly to see who they are, or your letter to share something else or to change the quality. To stop sharing, press the same button in the row above your name. For everything about the picture, right-click your letter and choose **Screen sharing details**. Nothing leaves your computer until the first person starts watching.

**To watch,** press the telly next to the person who's sharing, or their letter. The picture is lowered from the line, and the play sign on the telly turns into the number of people watching. Press it again to see who they are.

- Drag the bar at its lower edge to make it larger or smaller. That changes nothing for the person sharing or for the others. Push it all the way up to stop watching.
- Move the pointer over the picture for everything else: sound, connection details, a separate window and full screen. A double click also goes full screen, and Escape leaves it.
- The separate window can stay on top of everything else, next to a game for example. Close it to bring the picture back.
- If several people are sharing, press a small picture to make it the large one.
- Press someone's name on the line to change how loud their shared sound is, separately from their voice.
- **Quick or clear?** While people are talking, or raise a hand to do so, you see everything right away. If nobody is talking and the connection is bad, the picture arrives up to two seconds late, but it doesn't freeze and it's sharper. This happens automatically. If you'd rather decide yourself, press the numbers next to the name while they're visible, and choose **Quick** or **Clear** at the top. The person sharing can recommend one of them in **Settings → Screen sharing**, for a lecture for example.
- While you can't see the picture, because LANlah is minimised, closed or completely covered by another window, you only get the sound. The picture comes back as soon as you do. If another program records LANlah in the background, turn this off in **Settings → Screen sharing**.

**When many people are watching.** A home connection can usually send a good picture to two or three people. If there are more, each viewer passes part of the picture on to the others, so the person sharing only has to upload it about once. With 10 people who can each upload 20 Mbit/s, everyone gets about seven times as much as without it. You don't have to do anything for that:

- It only happens when it's needed, and never within the same building, where there's enough room for everyone.
- Voice and anything you share yourself always go first.
- Nobody can change what they pass on, and only viewers receive anything.
- Press the gauge on the picture to see the route it takes: who sends it to you, who passes on how much, and how much your connection can upload.
- This uses some of your upload. If you don't want that, turn off **Pass on what you watch** in **Settings → Screen sharing**. You still get everything.
- People with a version older than 0.7 get the picture straight from the person sharing, as before.

What's possible depends on the system:

| System | Sharing | How you choose |
|---|---|---|
| Windows 10 and 11 | Screens and windows, with sound | In LANlah. Windows 10 draws a yellow frame around a shared window |
| macOS 14 and later | Screens, windows and apps, with sound | In a macOS window. LANlah doesn't need any permission for it |
| macOS 11 to 13 | Not possible, but you can watch | |
| Linux with Wayland | Whatever your desktop offers, with the sound of the whole computer | In a dialog of your desktop |
| Linux with X11 | Screens and windows, with sound | In LANlah |

On Linux, the graphics card takes care of games and films if its driver supports Vulkan Video, as current ones from NVIDIA, AMD and Intel do. That goes for sharing and for watching. Otherwise the processor does everything. For games, choose a height of 720 then.

## Writing messages

Enter sends, Shift+Enter starts a new line. You can swap them in **Settings → Chat**.

Messages use Markdown, which you may know from GitHub. As you type, the text already looks the way it's going to, and the symbols around it fade. You don't have to know any of them: press **Aa** next to the text field to get a button for each. Formats that are on where you're typing are underlined.

![Formatting buttons above the text, and above them a preview of the message](pictures/writing.png)

| You type | You get | Shortcut |
|---|---|---|
| `**bold**` | **bold** | Ctrl+B |
| `*italic*` or `_italic_` | *italic* | Ctrl+I |
| `~~struck~~` | ~~struck~~ | Ctrl+Shift+X |
| `` `code` `` | `code` | Ctrl+E |
| `[the wiki](https://example.com)` | a link with a name | Ctrl+Shift+U, or select some words and paste an address over them |
| `# ` to `###### ` at the start of a line | a heading, from large to small | Ctrl+Shift+H |
| `- ` or `* ` | a list | Ctrl+Shift+8 |
| `1. ` or `١. ` | a numbered list | Ctrl+Shift+7 |
| `- [ ] ` or `- [x] ` | a task, open or done | Ctrl+Shift+L |
| `> ` | a quote | Ctrl+Shift+9 |
| three backticks above and below, with the name of a language after the first ones if you like | a code block, in the colours of that language | Ctrl+Shift+C |
| `---` | a dividing line | |
| `:coffee:` | ☕ | |

- **Lists** continue on the next line by themselves, and an empty entry ends them. Tab moves an entry in, Shift+Tab moves it back out.
- **Tasks** in your own messages can be ticked by pressing their box, and everyone sees it.
- **Tables** are easiest with their button: point at the size you want and fill in the cells. Tab goes to the next cell, and after the last one it adds a row. In the line below the header, colons set the alignment of a column: `:---`, `:---:` or `---:`.
- **Code:** inside a code block, Enter starts a new line instead of sending. Ctrl+Enter sends from anywhere.
- **Long texts** get the whole window when you press the arrows at the end of the buttons, or Ctrl+Shift+E. You see a preview next to your text or above it. Escape brings the conversation back.
- A backslash switches off the symbol after it: `\*` is just an asterisk.

People with an older version of LANlah see some of the symbols instead of the formatting.

Point at a message to react to it, reply or see more. Right-clicking works too. The up arrow in an empty field edits your last message.

If someone is offline, write to them anyway. The message waits on your computer and is delivered when you're both online. In a group, any member who already has it can pass it on, and nobody can change it on the way, because every message is signed by its author.

## Sending files

Drop files or folders into the window, or press the paper clip next to the text. Double-click it to go straight to choosing files. They wait above the text until you send them, with or without a message, up to ten at a time. There's no size limit.

![Files in a conversation. A quarter of one of them has arrived, as the line below it shows](pictures/files.png)

The line below a file shows its progress. A full line means you have it, part of a line that it's on its way, and no line that you don't have it. Press the name to open a file. Right-click it for everything else: show it in its folder, save it somewhere else, or delete it from your disk.

Every part is checked when it arrives, so you get exactly what was sent. If the connection drops or you close LANlah, the download continues from there next time. If several people have a file, or parts of it, it comes from all of them at once.

A file for a group isn't sent to one person after another. Everyone gets a different part from the sender, and they pass their parts on to each other. So the sender uploads about one copy, no matter how many of you there are.

**Details.** Press the small arrow behind the size to see what's going on, and press it again to close the details:

![The details of a file that four people pass on to each other](pictures/file-details.png)

- Each person has a line that stands for the whole file. It's solid where they already have parts, and coloured where parts are moving between them and you right now.
- Below it you see what you've received from them (↓) and sent to them (↑), and how fast it's going.
- At the end are the numbers: how many parts there are, how many are on their way, how long it has taken, and how many copies you've sent. That's rarely more than one, however many of you there are.
- The fingerprint is the BLAKE3 hash of the content. The program `b3sum` prints the same one, so anyone can check that two files are identical. For a folder, it's the hash of its list of contents.

For pictures, you'll find the same in the right-click menu. If you always want to see the details, turn that on in **Settings → Files**. Everyone in a conversation can see who has how much of its files.

Files never get in the way of voice or a shared screen. They use what's left, so on a slow connection they take longer while someone is sharing.

**Single files from a folder.** Press **Look inside** below a folder to see what's in it, without downloading anything. Press a file to select it, or the mark at the end of a row to select a whole folder. At the bottom you see the total size:

![The contents of a folder. A folder of photos and a single file are selected](pictures/inside.png)

- **Download** gets the files you selected and nothing else. The message then says how many files you have, and that you didn't want the rest.
- **Choose more** opens the list again at any time. Files you already have are underlined, and a press opens them. Right-click a file to save it somewhere else.
- If the folder is already on its way, everything is selected. Deselect what you don't need.
- In large folders, just type to search. The first row then selects everything that was found.
- What you have can go on to others, even if the person who sent the folder has left.

If you've put a file of your own into such a folder and then download one with the same name, yours is kept and gets a number in its name.

**Small files** belong to everyone in the conversation. They download by themselves, LANlah keeps them, and anyone who comes back later gets them from whoever has them. They can use up to 5 GB. When that's full, the files that nobody has opened for the longest time are deleted first, and files in pinned messages last.

**Large files,** from 100 MB, are only sent once, to the people who are online. That way nobody has to store everyone else's films. They go to your downloads folder when you press **Download**. People who weren't there can see what was sent and by whom, but they can't download it. They can ask the sender for it, who then decides. Everyone can [watch videos](#videos), though.

Your own large files stay where they are, so don't move them until the others have them. Below the file you can see who has it and who can still get it.

A group can [vote](#votes) on how much space small files get, and from which size a file counts as large. Your own limits always take priority.

People with a version older than 0.5 don't see files. LANlah tells you who that is when you send one.

## Pictures

Pictures appear in the conversation as soon as they arrive, and animated ones play. LANlah shows JPEG, PNG, GIF, WebP, AVIF, JPEG XL, BMP, TIFF, ICO and QOI.

**To send a picture you've copied,** such as a screenshot, press Ctrl+V. It's sent as JPEG XL, without any loss of quality.

**Press a picture** to see it large:

![A picture in the large view, with the other pictures of the conversation below it](pictures/viewer.png)

Turn the mouse wheel to zoom, and drag the picture to see another part of it. The arrow keys go to the next one, and Escape goes back. The buttons at the bottom copy the picture, save it somewhere else, or show it in its folder. You can also save a JPEG XL as PNG, for programs that can't open it yet.

## Videos

Videos play right in the conversation. They come straight from the people who have them while you watch, so you don't have to download anything, however large they are:

![A video in a conversation. The pointer is on its line, and a small picture shows that moment](pictures/video.png)

- **Press it** to play or to pause. Press twice to fill the screen, or give it a window of its own.
- **The line below it is its time.** Point at it to see what happens there, and press or drag to go there. The part that's already on your computer is a little stronger.
- **Press Download** if you want to keep it. What you've only watched is deleted after a day, or when everything you've watched takes more than 2 GB. You can change that in **Settings → Files**.
- **Right-click it** to change the volume, up to 200 %, or to choose another sound track.
- **You can watch large videos too,** even if you weren't there when they were sent. Someone who has them just needs to be online.
- **Everyone helps.** If several people have a video, or only parts of it, it comes from all of them at once, and the time says from how many. So it starts sooner, and goes on when the sender leaves. Every part is checked, so nobody can slip you another video.

**To send only a part of a video,** press the scissors next to it before you send it, or press the paper clip and choose **Part of a video**:

![A page with a video and all of it in small. The line rises around the part that was chosen](pictures/cut.png)

Drag the two ends of the line. The large picture always shows where the part begins or ends. In a long video, hold an end still for a moment and everything around it comes closer. The mouse wheel does the same. Nothing is encoded again, so it only takes a moment and looks exactly like the original, but the part can only begin at certain places. Marks below the line show where they are. The others only get this part, and can't see or download the rest.

If a video fills the screen or has its own window, Space pauses it, the arrow keys go five seconds back or forward, F changes between the window and the whole screen, and M turns the sound off.

LANlah plays MP4, MKV, WebM, MOV, AVI, WMV, FLV, MPEG and TS, with H.264, HEVC, AV1, VP9 and most older codecs in them. Videos in HDR, which many phones record, look right on every screen. If LANlah can't play one, download it and open it with another program.

## Groups

Press the plus sign, choose **New group**, give it a name, choose what kind of group it is, and pick the people. If everyone is online already, as in a class, one press on **Everyone on the line** picks them all. A group can have up to 100 members. New members can read what was written before they joined.

| Kind | What it means |
|---|---|
| **Friends** | Everyone can write, talk, share their screen, add people, pin messages and rename the group. You can also remove people and delete any message |
| **Equals** | The same, but nobody is above the others, not even you. Removing someone or changing the rights takes a [vote](#votes) |
| **Class** | Only you write, talk and share your screen. Everyone else can hear and see you, react, and raise a hand |
| **News** | Only you write, and everyone else reads |

That's just the start. You can change what a group allows later, for everyone or for one person.

When you leave a group, it stays in your list so that you can still read it. To get rid of it, right-click it and choose **Remove group**.

You see the names of everyone in your groups, even of people you've never been connected to. Friends pass the names on, and nobody can change them on the way, because everyone signs their own.

### A whole class

A class of 40 people works well. This was measured with 40 real copies of LANlah in simulated networks, all of them watching the teacher's screen:

- **Everyone finds everyone** within 3 seconds on a network with cables, and within 10 on a single Wi-Fi.
- **Voice** needs next to nothing. It's a tenth of a second late, even if all 40 are on the same Wi-Fi.
- **A shared screen** is sent to each of them. On a network with cables, that's easy: with 2 Mbit/s for everyone, the teacher's computer sends 95 Mbit/s, needs a third of one processor core, and the picture is smooth. A single Wi-Fi is full with that. LANlah then sends simpler pictures, so that voices still get through: when a student answers, they're a fifth of a second late.
- **A student's computer** has very little to do. It needs less than a tenth of one processor core, and hardly any upload.

If your class is on Wi-Fi, connect the teacher's computer with a cable. Then the Wi-Fi has to carry everything once instead of twice, which leaves twice as much for the picture.

### Slow mode

When everyone writes at once, press the name of the group and then **Slow mode**. Choose how long everyone has to wait between two messages, from 5 seconds to an hour. Owners and admins don't have to wait.

While you wait, the seconds count down where the send button is. You can go on writing, and you can press them already: your message is sent by itself as soon as the time is up. Press them again if you change your mind.

## Roles and rights

Press the name of a group and then **Rights**, below its members. Everyone can look at this page. If you're allowed to change something, press it and then **Save**.

![The rights of students in a class](pictures/rights.png)

**A role** says what someone can do. Every group has three: the person who started it is the owner, or the teacher in a class. Admins, or assistants, look after the group together with the owner, and everyone else is a member. Press **New role** to make your own, for example for someone who can only delete messages. To give someone a role, press their name and choose it in the menu.

**An exception** is for one person. Open their menu, choose **Rights**, change something, and choose how long it lasts: for good, for an hour, a day or a week, or until the call ends. After that, their role applies again. Every exception shows who made it.

- You can't change anything for people above you, or give away rights you don't have yourself.
- If there are several owners, the one who has been an owner the longest is above the others. You can always give up your own role.
- **Limits** at the end of the page set how much time has to pass between two messages, and how large a file can be.
- **Votes** at the top of the page lists what nobody can do alone, such as removing people.
- **What was decided** at the end shows who decided what, and when. Nobody can change that afterwards.

### Raising your hand

![A class. Two people have raised their hands, and the teacher can let them speak](pictures/class.png)

If you aren't allowed to talk in a call, you have a hand where others have their microphone. Press it and say whether you'd like to talk or share your screen. Where you aren't allowed to write, **Raise your hand** takes the place of the text field.

The people who can allow it see a hand next to your name, and how many hands are raised below the line. They press that and choose **Allow** or **Not now**. In a call, this lasts until the call ends. For writing, it lasts a day. If they're busy with something else, they get a notification.

As soon as you may talk, you hear a sound, and a button on the line says **You can talk. Turn on the microphone**. Nobody hears you until you press it. If you hold a key while you talk, that key is all you need.

### Removing someone

Open the person's menu and choose **Remove from group**. You can choose when they can come back: at any time, after an hour, a day or a week, or never. Until then, nobody can add them. People who are kept out are listed below the members, with a button that lets them back in earlier.

If the only owner leaves, or no owner has been online for 30 days, the group can vote for a new one. When that's possible, you'll see it in the details of the group.

People with a version older than 0.8 don't know about roles. They still see their usual buttons, but whatever they aren't allowed to do doesn't reach anyone. A small shield next to their name tells you who that is.

## Votes

Some things affect the whole group: how long messages are kept, whether the last ones always stay, how much space small files get, and from which size a file is only sent once. Nobody decides that alone, not even the person who started the group.

**To propose something,** press the name of the group, then **Keep messages** or **Files**, and choose what you want to propose. Everyone finds the vote in the conversation:

![A vote in a group. Two people stand on the line, and one hangs below it](pictures/vote.png)

- People who agree stand on the line, and people who don't hang below it. Grey letters haven't voted yet.
- The mark on the line shows how many votes it takes: more than half of the members. As soon as that's reached, the rule applies.
- A vote is open for three days, and you can change your mind until it's decided.
- A group can also vote on people: who is added or removed, who gets which role, or what the group is called. That goes for everything listed under **Votes** in its [rights](#roles-and-rights). The usual button then says **Propose**.
- If you join the group later, you can't vote on older proposals.

A rule is what everyone's LANlah does unless they choose something else for their own computer. You always have the last word on what's kept on yours.

## Catching up

As soon as someone from the conversation is online, you get the messages you missed, from several people at once if possible. The line below the conversation grows as they arrive, with dots running along it. Next to it you see how many there are and who they come from. In the list, every conversation shows how far it is.

![Two thirds of the messages have arrived, so the line is two thirds long](pictures/catching-up.png)

The conversation opens at the first message you haven't seen, and tells you how many are new and since when. The button in the corner takes you to the latest one.

The person who wrote a message doesn't have to be there. Any member of a group can pass on what the others have written.

## The message chain

Everyone signs what they write. Every message also names what came before it: the author's own last entry and the latest ones from the others. That way each message holds on to the ones before it, like the links of a chain. To change something in the past, you'd have to change everything that came after it, and other people have signed that.

Press the name of a conversation and then **Chain** to see it:

![Everyone has a row, and threads lead from each entry to the ones before it](pictures/chain.png)

| What you see | What it means |
|---|---|
| The threads | The latest entries. Everyone has a row, and every knot is something they wrote, reacted to or changed. Threads lead to what came before, and split where two people wrote at the same time |
| The code | People with the same history have the same code. Read it out to each other if you want to be sure |
| **Check everything** | Goes through all entries again, with every signature and every link. In a long conversation, this takes a few seconds |
| Deleted, or too old to be kept | How many entries aren't here anymore. The chain still proves that they existed, and how many there were |

If something doesn't add up, LANlah tells you right away. From then on there's a red mark next to **Chain**, and the sentence below the number explains it. There are two possible reasons. Either someone signed two different things with the same number, which happens when the same `identity.key` is used on two computers at once. Or an entry claims to be older than the message it replies to, which no version of LANlah would do by itself.

An edited message keeps its earlier versions. Right-click it and choose **Earlier versions**. When a message is deleted, all of its versions disappear for everyone. For 8 seconds, **Undo** next to it brings it back.

People with a version older than 0.4 can still take part. What they write is signed but doesn't name what came before, so only the messages written after it hold it in place. They don't see votes either, so they count as undecided.

## Wrong clocks

Some computers have the wrong time, because their battery is empty or because someone changed it for a game. LANlah compares the clocks of everyone who's connected. If yours is wrong and the others agree with each other, LANlah tells you and uses their time. It never changes the clock itself.

If there are only two of you, nobody knows whose clock is right, so you're both told. As soon as a third person is there, it's clear.

**Settings → Network → Time** shows how your clock is doing. If it's a few hours ahead but looks right to you, its time zone is wrong. How the others' clocks are doing is in the details of their [connection](#connection-quality).

Messages that were written with a clock that's ahead are shown with the time they were really written, as far as anyone can tell. Before version 0.5, a single one of them moved everything after it into the future.

## Plugins

Plugins change how LANlah looks, sounds and works: new colours and fonts, another way to remove noise, voice effects, dice, games, reminders, to-do lists, or a whole language. Anyone can [make one](plugins.md).

You'll find them in **Settings → Plugins**, and there are three ways to add one:

- **Find more** is a list that anyone can add to. The first time, LANlah asks whether it may load the list from GitHub. Every plugin in it has a score for [how safe it is](#plugin-safety). Press one to see the reasons for its score and the permissions it asks for, and then press **Add**.
- **On the [website](https://alyaqdhans.github.io/LANlah/plugins/)**, the button on a plugin's page takes you to the same place.
- **A file that ends in `.lanlah`** is a plugin too. Open it, drop it onto the window, or press **Add a plugin**. Nobody has checked a file like that, so only add one from someone you trust.

![The list of plugins, with the safety score of one of them](pictures/plugins.png)

**Nothing happens without your permission.** Every plugin runs in a sandbox, without access to your files, your network or other programs. Before you add one, you see every permission it asks for and the reason, and you decide on each of them. For messages, you can also choose which conversations it may see. To change any of this later, press the plugin in the list.

![The question before a plugin is added](pictures/adding-a-plugin.png)

You'll find what plugins add where you'd expect it:

| What | Where |
|---|---|
| Buttons | In the menus of messages, people and conversations, and next to the text field |
| Commands | Type `/`, and the ones that fit appear |
| Colours, fonts, languages | **Settings → Look** |
| Sounds, noise removal, voice effects | **Settings → Voice** |
| Shortcuts | **Settings → Shortcuts**. None of them works until you've accepted it |

Some plugins send cards, such as a game or a list that everyone in the conversation can use. People without the plugin see a text instead. In a group, [a role](#roles-and-rights) can decide who may use plugins that write there.

![Dice that others have rolled too](pictures/dice.png)

**Updates** for plugins from the list are offered in the same place, and LANlah asks you again if one wants more permissions than before.

**If something goes wrong:** a plugin that takes too long or uses too much memory is stopped, and LANlah tells you why. The switch next to its name turns it off. **Remove** deletes it together with everything it has saved, but the messages it sent stay. **Details** shows how much it has worked, what it has asked for, and its log.

## Plugin safety

GitHub builds every plugin in the list from its public source code, and tests it with a simulated LANlah. Based on that, each plugin gets up to ten points:

| What is checked | Points | What counts |
|---|---|---|
| **The worst it could do** | 0 to 4 | Four points if it needs no permissions, none if it can read messages and connect to a server. What counts is what it's allowed to do, not what it promises |
| **Where it comes from** | 0 to 2 | Its source shows exactly what's in it. It loses a point if something is unreadable, can change by itself, or has known vulnerabilities |
| **What it does in the test** | 0 to 2 | LANlah presses its buttons and sends it messages and voice. It loses a point if it asks for permissions it doesn't use |
| **Code review** | 0 or 1 | Someone has reviewed the source of exactly this version, or it's made by the LANlah project itself |
| **Time in the list** | 0 or 1 | More than 30 days without a confirmed problem |

A high score isn't a guarantee, and a low one isn't an accusation: a plugin that has to read messages to do its job could simply do more harm than a colour theme. LANlah asks for your permission either way.

The number of people who like a plugin is on its page on the website, and has nothing to do with its score.

**If something is wrong with a plugin,** press **Report** below it. Harmful plugins go on a separate list. LANlah then stops them on every computer and says why. People on the same network pass that list on to each other, so it also reaches places without internet.

## Scripts and other programs

Scripts, bots, macro keypads and the command line can use LANlah too. This is off at first: turn on **Settings → Plugins → Allow other programs to use LANlah**. Every program then has to ask you once, and only gets what you allow. Nobody can get in from another computer.

The command line is one of them:

```sh
lanlah who                                 # who's online
lanlah send "Friday gaming" "Who is in?"   # send a message
make 2>&1 | tail -5 | lanlah send Maya     # or the output of another program
lanlah read Maya 10                        # the last messages
lanlah join "Friday gaming"                # also leave, mute, unmute, deafen
lanlah follow messages voice               # everything that happens, as JSON
```

`lanlah --help` lists all commands. On Windows, the setup asks whether you want to be able to use `lanlah` in every terminal. How your own programs can talk to it is [described here](plugins.md#api-for-other-programs).

## Running in the background

**When you close the window,** messages, calls and files keep going. The icon next to the clock, or in the menu bar on macOS, lights up when there's something new. During a call, it shows how things are: its line swings, and turns green while the others hear you. The dot on the line is hollow while you're muted, and the line lies still when you've turned the sound off. The menu bar of macOS has no colours, so the line swings further there instead. Press the icon to get the window back, just as you left it. Starting LANlah again does the same.

The menu of the icon has everything that doesn't need a window: answer a call, mute your microphone, leave a call, set your status, and **Quit LANlah**, which really closes it. If closing the window should always do that, choose it in **Settings → Startup and window**.

Some desktops on Linux have no place for icons like this. GNOME gets one with the extension [AppIndicator](https://extensions.gnome.org/extension/615/appindicator-support/). Without it, closing the window quits LANlah, unless you choose otherwise.

**Notifications** tell you about messages, calls, group calls and everything else while you're doing something else. Press one to see what it's about. On Windows, macOS and KDE you can reply to a message right there, and on every system you can answer or decline a call.

- **Settings → Notifications** decides what you're told about, whether it makes a sound, and how much it shows: who wrote and what, only who, or neither.
- Every conversation can have its own setting. Press its name and then **Notifications**: everything, only replies to you, or nothing.
- LANlah uses the notifications of your system. Whatever you've set there applies too, such as not being disturbed during a game.

**Starting with your computer.** In **Settings → Startup and window**, you can let LANlah start as soon as you sign in, with or without its window. The switch is also on the first screen, where you enter your name, and in the menu of the icon.

## Keyboard shortcuts

**In any program,** even in a game, you can have a key for these: push to talk, mute and unmute your microphone, stop hearing everyone, remove noise, answer a call and hang up. Choose them in **Settings → Shortcuts** by pressing what you want to use: a key, several of them together, or a mouse button. The game notices them too, so pick something it doesn't use. LANlah asks the system about these keys only, and never looks at any others.

On Linux with Wayland, only the desktop may listen for keys, so it asks you which ones you want to use. This works with GNOME 48 or later and with KDE Plasma.

**In the window,** you can do everything without a mouse:

| Keys | What they do |
|---|---|
| Tab, Shift+Tab | Next or previous item |
| Arrow keys | The next item in that direction |
| Enter | Press it |
| Shift+F10, or the menu key | Open its menu |
| Escape | Close what's open. When nothing is, go back from a chat to the start screen. What you were writing stays in the chat |
| Ctrl+K or Ctrl+F | Search people, groups and messages |
| Alt+Up, Alt+Down | Previous or next conversation |
| Page Up, Page Down | Scroll through the conversation |
| Up in an empty field | Edit your last message |
| Ctrl+, | Settings |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Larger, smaller, normal size |
| Ctrl+Shift+E | Use the whole window for writing, or go back to the conversation |
| Ctrl+V with a copied picture | Add it to your next message |
| Left and right in a picture | Previous or next picture |
| Space, left and right, F, M in a large video | Pause, five seconds back or forward, fill the screen, sound on or off |

The shortcuts for bold text, lists and so on are [above](#writing-messages). On a Mac, use Command instead of Ctrl. To write, just start typing. You don't have to click into the text field first.

## Technical details

LANlah looks simple, but everything technical is one press away:

![The details of a message: who signed it, how it got here, what it builds on, its fingerprint and its signature](pictures/origin.png)

| About | Where | What you'll find |
|---|---|---|
| A message | Right-click it, **Details** | Its place in the chain, when it was written and when it arrived, who passed it on, what it builds on, its size, fingerprint and signature |
| A call | Press [the small curve](#connection-quality), then a person | Formats, bits per second, how much is held back, lost and filled in, and how much work the noise removal takes |
| A shared screen | Move the pointer over it and press the gauge, or right-click the letter of the person sharing and choose **Screen sharing details**. That works for your own screen too | The format, what encodes and decodes it, size, pictures per second, speed, delay, how often something was missing, how many pictures didn't fit, and [who passes it on](#sharing-your-screen) |
| A file | [The small arrow](#sending-files) behind its size | Who has which parts, what's moving right now, and how fast |
| A vote | The small arrow below it | Who voted, and when |
| Messages you missed | Press the line while it grows | What comes from whom |
| LANlah itself | **Settings → About and updates** | How much of the processor, the memory and the network it's using right now |

If you want to see all of this right away, turn on **Always show technical details** in **Settings → Look**.

## Settings

**You.** Your name, a line about yourself, and your ID, which lets others be sure that it's you. This is also where you [move to another computer](#moving-to-another-computer).

**Look.** Language, light or dark, the background, which can also be pure black for OLED screens, the colour of the line, in which everyone else sees your letter, the size of everything, the time format, whether things move, and whether one line draws the window when LANlah starts. Any key or click skips that. On Windows, you can also choose whether you see the logo until the window is ready.

**Chat.** What Enter does, whether others see that you've read something or are typing, and whether the formatting buttons are shown.

**Notifications.** What you're told about while you're doing something else, how much it shows, and whether it makes a sound. [More above](#running-in-the-background).

**Files.** What downloads by itself, how much space small and large files can use, from which size a file counts as large, where downloads go and whether to ask every time, whether others get your large files again without asking you, and how fast files are sent and received at most.

**Voice.** Microphone and speakers, how loud you and the others are, a way to hear yourself, when others hear you, what's removed from your voice, and how much of the network it uses. New devices are used right away, and if you unplug one, the default takes over.

**Screen sharing.** The best quality you send, how much of the network each viewer can use, whether viewers should see it right away or as clearly as possible, and whether they see your mouse pointer and hear the sound. You can also choose what encodes the picture: the processor makes smaller and sharper pictures, and the graphics card keeps the processor free for a game. And you can choose whether pictures you can't see are paused, and whether you pass on what you watch when [many people](#sharing-your-screen) do.

**Shortcuts.** The ones that work in any program, and a list of all the others. [More above](#keyboard-shortcuts).

**Graphics.** Which graphics card draws the window. Laptops usually have two: the integrated one saves battery, and the dedicated one is fast. Chat doesn't need much, so the automatic choice saves battery. If the window flickers or stays black, try another graphics interface. The card can also play your videos, which saves power. Turn that off if they look wrong.

**Network.** Which networks are used, addresses to look for, how much your computer may upload per second, and ports. The upload limit covers screens and files together, on every network, and voice is never held back. Everyone has to use the same discovery port to find each other. This is also where you choose whether LANlah uses the others' clocks when yours is [wrong](#wrong-clocks).

**Storage.** How much space your conversations and files use, how long messages are kept, and the same for every single conversation. [More below](#your-data).

**Desktop.** What happens when you close the window, the icon, and starting with your computer.

**Plugins.** Which ones you have, what they may do, where to find more, and whether other programs can use LANlah. [More above](#plugins).

**About.** The version, [updates](#updates), the source code, and what LANlah is using on your computer right now.

## Your data

Everything is on your computer and on those of the people you talk to, and nowhere else. **Settings → Storage** shows how much space it uses, and opens the folder.

**It doesn't grow forever.** Messages are kept for a year. After that they're deleted bit by bit, the oldest ones first. The newest 200 of every chat always stay, however old they are, so a chat with an old friend is never empty. Three more things stay: pinned messages, who is in a group, and what the group has agreed on. A short message takes about 360 bytes, so ten thousand of them need less space than a single song.

You decide how long:

| Where | What it applies to |
|---|---|
| **Settings → Storage → Keep messages** | All conversations. **As agreed** means what a group has decided, and a year if it hasn't |
| Press a conversation below that, or **Keep messages** in its details | Only this conversation. This counts more than everything else |
| **Propose a rule** in the same menu | The whole group, [if it agrees](#votes) |
| **Settings → Storage → Always keep the last messages of a chat** | All conversations. Without it, only the age counts, and a quiet chat can be empty one day |

The first screen, where you enter your name, asks how long as well. And at the top of a chat, you see after how long older messages were deleted.

If you choose a shorter time and something would be deleted, LANlah asks first. The others keep what you delete this way, but you won't get it back from them: LANlah only asks for messages it's supposed to keep.

**To clear** one conversation, press it in the same list. **Clear everything** below the list does that for all of them. Only your own copy is deleted.

**To export** a conversation, right-click it in the list and choose **Save as a file**. A web page is best for reading and printing, Markdown for editing, and JSON for programs. Pictures and other small files are in a folder next to it. Anyone can open these files without LANlah, so think about who you give them to.

**Files** have [a limit of their own](#sending-files), so an old message can still be there when its file is gone. It says so then. And a file is deleted together with the last message it belongs to, except for the ones in your downloads folder, which are yours. **Delete small files** deletes everything that LANlah has stored by itself. As long as someone else still has a file, you can download it again.

If your computer's clock jumps ahead by more than a week, nothing is deleted until it has been like that for two days, or until the clocks of others say the same. So changing the clock for a game doesn't cost you any messages.

| System | Folder |
|---|---|
| Windows | `%LOCALAPPDATA%\LANlah\data`, settings in `%APPDATA%\LANlah\config` |
| macOS | `~/Library/Application Support/LANlah` |
| Linux | `~/.local/share/lanlah`, settings in `~/.config/lanlah` |

Files that LANlah stores by itself are in `files` inside this folder, in numbered folders but with their real names.

`identity.key` is your identity. Anyone who has this file can pretend to be you, so don't give it to anyone. If you want to be the same person on another computer, [take everything with you](#moving-to-another-computer).

Connections are encrypted. The history on your disk isn't, so anyone who can use your account on the computer can read it.

`lanlah --data <folder>` keeps everything in a folder you choose, for example on a USB stick. With a folder each, several people or several copies can run side by side.

## Moving to another computer

**To take everything with you,** open **Settings → Profile**, press **Save as a file** and choose a password. The file contains your ID, your settings, the people you know, your groups, all of your messages, and your plugins with what they've saved. Without the password nobody can open it, not even you.

**On the other computer,** press **I use LANlah on another computer** when it starts for the first time, or **Bring a file here** in **Settings → Profile**. LANlah restarts, and you carry on where you left off. Small files come back by themselves from whoever still has them. The originals of large files stay where they are. If someone has used LANlah on that computer before, nothing is lost: their data is moved to a folder called `before`, right next to it.

**Use LANlah on one of your computers at a time.** If both are running, others only find one of them, and LANlah tells you. Apart from that, you can switch between them whenever you like: what you've written on one reaches the other through the people you wrote to.

**As a backup.** The same file brings everything back if a disk breaks. Save a new one now and then.

**Without LANlah.** The file uses the [age](https://age-encryption.org) format, and inside it is an ordinary archive with your messages in a SQLite database. `age --decrypt Rayan.lanlah | tar --extract` unpacks it.

## Updates

**LANlah looks for a newer version** at every start and once a day. If there is one, a popup shows what's new in it, as soon as you're not in a call, in fullscreen or writing something:

- **Update** downloads it and checks that it's genuine. Then LANlah closes, replaces its files and comes back by itself. That works with the setup, the MSI package and the portable version. If LANlah is installed for everyone on the computer, Windows asks for your permission. On Linux and macOS, LANlah installs it while it's running, so you can finish your call, and then only opens itself again. On Linux, your desktop asks for your password for the RPM and DEB packages. On Bazzite, Silverblue and other atomic desktops, the new version is there at once too, unless your system has an update of its own waiting. Then LANlah tells you that you'll have it the next time you start your computer. If LANlah was installed in any other way, the button opens the download page.
- **Not now** asks again at the next start.
- **Skip this version** keeps quiet until there's an even newer one.

LANlah also hears about new versions from the people around you, as soon as one of them has it.

**To switch that off,** go to **Settings → About and updates** and turn off **Check for updates automatically**. LANlah asks GitHub, which sees where the question comes from, as every website does, but nothing about you.

**To look yourself,** press **Check now** in **Settings → About and updates**. That works even if the automatic check is off.

**What's new,** right next to it, opens a list of all versions with their changes. The newest one is on top. What's new in your version and all versions before it is always there, even without internet. If there's a newer version, you can read about it before you download it.

**To update,** install the new version over the old one. On Windows, a running LANlah closes for the update and comes back as it was, with or without its window. On macOS and Linux, quit it first. All your data stays. Everyone can update whenever they like, because different versions understand each other.

## Uninstalling LANlah

Uninstall it like any other program. Your data stays in [its folders](#your-data), in case you come back.

**To delete your data too,** press **Delete** at the end of **Settings → Storage** before you uninstall. Your ID, your messages, your settings and small files are deleted from your computer, LANlah closes, and it no longer starts with your system. Files you've downloaded stay. Nobody can bring back the rest, so save it [as a file](#moving-to-another-computer) first if you might come back one day.

| System | How to uninstall it |
|---|---|
| Windows | **Settings → Apps → Installed apps**. It asks whether to delete your data as well, so you don't need the button |
| macOS | Drag LANlah from **Applications** to the bin |
| Linux | `sudo apt remove lanlah`, `sudo dnf remove lanlah` or, on atomic desktops, `rpm-ostree uninstall lanlah`. An AppImage is a single file that you can just delete |

**In scripts,** `lanlah --remove-data` does the same as the button, without asking. If LANlah is running, it closes first. The uninstaller of the setup is `unins000.exe`: with `/VERYSILENT` it doesn't ask anything, and with `/VERYSILENT /REMOVEDATA` it deletes everything. For the MSI package, that's `msiexec /x <package> /qn`, with or without `REMOVEDATA=1`.

None of this needs a restart. Everyone who has their own account on the same computer has their own data, which stays until they remove it.

**Leftovers of an older version.** Up to version 0.8, the MSI package didn't ask about your data, and Windows kept a few entries in the registry, such as whether LANlah may show notifications. If LANlah is gone and you want to get rid of that too, paste this into PowerShell. It can't be undone:

```powershell
Remove-Item "$env:LOCALAPPDATA\LANlah", "$env:APPDATA\LANlah" -Recurse -Force -ErrorAction Ignore
Remove-Item HKCU:\Software\LANlah, HKCU:\Software\Classes\AppUserModelId\Alyaqdhans.LANlah, HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Alyaqdhans.LANlah -Recurse -Force -ErrorAction Ignore
Remove-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run LANlah -ErrorAction Ignore
```

## Installing without questions

This is for administrators who install LANlah on many Windows computers. The MSI package does it without showing anything:

```bat
msiexec /i LANlah-…-windows-x64.msi /qn
```

Each choice of the wizard has a name that you can add at the end, for example `DESKTOP=1`:

| Name | Without it |
|---|---|
| `INSTALLFOLDER="D:\LANlah"` | `C:\Program Files\LANlah` |
| `STARTMENU=0` for no shortcut in the start menu | There is one |
| `DESKTOP=1` for a shortcut on the desktop | There is none |
| `FIREWALL=0` to leave Windows Firewall alone | LANlah is allowed, on all networks |
| `ADDPATH=1` to make the `lanlah` command available in terminals | It isn't |

An update keeps all of that, so you don't have to repeat it. `msiexec` ends with 0 when everything went well, or with 3010 if another program, such as a virus scanner, was looking into a file of LANlah right then. Windows replaces or deletes that file when the computer starts the next time. LANlah never restarts a computer, and doesn't ask for it.

## Troubleshooting

**Nobody shows up.**

1. Are you on the same network? Both computers should list it under **Settings → Network**, with addresses that start the same way.
2. Is a firewall in the way? On Windows, open **Allow an app through Windows Firewall** and tick both boxes for LANlah. On other systems, allow UDP on port 47101 and on ports 47110 to 47119.
3. Guest networks and some hotspots keep devices apart on purpose. A virtual network such as Radmin VPN or Tailscale gets around that.
4. Add the address of the other computer by hand.

**Nobody can hear me.** Look at your own letter at the bottom of the list. The line below it swings when the others can hear you. If it doesn't:

1. Is the microphone muted, in the row above your name or on the headset itself?
2. **Settings → Voice → Try it** lets you hear yourself. If you hear nothing, choose another microphone.
3. Your system may be blocking it. On Windows, allow desktop apps to use the microphone in **Settings → Privacy → Microphone**. On macOS, allow LANlah in **System Settings → Privacy & Security → Microphone**.

**Voices cut out.** Press [the small curve](#connection-quality) next to the time. If packets get lost or a lot is filled in, the network is the reason, often weak Wi-Fi. If someone else at home is using up the connection, voices arrive late, and there's little LANlah can do about that.

**I can hear two people, but they can't hear each other.** Voice goes straight from one computer to the other, so they need a network in common. If each of them shares one with you, LANlah can [connect them through your computer](#virtual-networks): look for the small mark next to their names. All three need version 1.0 or later for that. Otherwise, meet on the same virtual network.

**The picture is blurry or freezes now and then.** Move the pointer over it and press the gauge. The numbers show what arrives: the size, pictures and megabits per second, and the delay. If there are few megabits, one of the two connections is full. Usually it's the upload of the person sharing, which all viewers have to share. In that case it helps if all of them have version 0.7 or later, because they [pass it on](#sharing-your-screen) to each other.

**I can't share my screen on Linux.** On Wayland, this needs the portal of your desktop: `xdg-desktop-portal` and the part of it for your desktop, such as `xdg-desktop-portal-gnome` or `xdg-desktop-portal-kde`, and PipeWire. Nearly every distribution comes with them.

**Others see my screen, but they can't hear the sound.** On Windows, sound needs Windows 11, or Windows 10 with all updates. On Linux, it needs PipeWire or PulseAudio.

**A file doesn't arrive.** The text below it says what it's waiting for. Someone who has the file has to be online, and for a large file that's usually only the sender. If the sender's computer says that the original isn't there anymore, they've moved it. Once all of it has arrived, Windows checks large files for viruses, which takes a few seconds.

**It says that LANlah is already running.** Usually, starting it again just brings its window to the front. If you see this message instead, the LANlah that's running doesn't respond. It may be about to close, so try again in a moment. If that doesn't help, end it in the task manager of your system.

**I don't get notifications.** Press **Show** in **Settings → Notifications**. If nothing appears, notifications for LANlah are turned off in the settings of your system, or your system is set to not disturb you. On Linux, the desktop needs a notification service, which nearly all of them have.

**There's no icon next to the clock.** Windows hides new ones behind the small arrow there. Drag it out to keep it visible. On GNOME, it needs [an extension](#running-in-the-background).

**The window stays black or flickers.** Start it with another graphics interface: open `settings.toml` in the settings folder and write `backend = "open-gl"` below `[graphics]`.

Still stuck? [Open an issue](https://github.com/Alyaqdhans/LANlah/issues/new/choose) and attach the newest file from the `logs` folder. It contains the addresses of your networks and the names of your adapters, but no messages.
