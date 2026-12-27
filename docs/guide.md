# User guide

- [The line](#the-line)
- [Finding people](#finding-people)
- [Virtual networks](#virtual-networks)
- [Talking](#talking)
- [How the connection is doing](#how-the-connection-is-doing)
- [Showing something](#showing-something)
- [Writing](#writing)
- [Sending files](#sending-files)
- [Pictures](#pictures)
- [Groups](#groups)
- [Deciding together](#deciding-together)
- [When you were away](#when-you-were-away)
- [What nobody can change](#what-nobody-can-change)
- [When a clock is wrong](#when-a-clock-is-wrong)
- [Keyboard](#keyboard)
- [Settings](#settings)
- [Your data](#your-data)
- [When something does not work](#when-something-does-not-work)

## The line

One line runs from the person you talk to down to the place where you write. It shows how things are:

| You see | It means |
|---|---|
| The line is whole | You are connected directly |
| The line is cut | Nobody in this conversation can be reached |
| Dots on the loose end | Messages that will be delivered later |
| It ends below the page and goes on in grey | You were away, and what you have missed is arriving |
| A line below somebody's letter | They are online |
| Half a line | They stepped away |
| A line with a gap | They do not want to be disturbed |
| No line and a grey letter | They are not there |
| The line also runs along the top | People talk to each other here |
| It swings below somebody | This is who you hear |
| A screen hangs from it | Somebody shows something, and you watch |

Press the name of the open conversation to unroll everything about it: members, pinned messages, the connection, [what holds it together](#what-nobody-can-change), how long its messages are kept, muting, blocking.

## Finding people

LANlah looks for people on every network your computer is attached to. Whoever has it open on the same network shows up within a few seconds. You do not need an address, a name or an invitation.

If you do not want strangers to find you, for instance on a public Wi-Fi, switch off **Settings → Network → Visible to people nearby**. People you already know still can.

People you have met are remembered with the address they had, so they are found again even on networks that carry no announcements.

## Virtual networks

**Radmin VPN, Hamachi, ZeroTier.** They behave like a local network. Join the same network there, open LANlah, and you see each other. On Windows, let the firewall allow public networks for LANlah, because Windows counts these adapters as public.

**Tailscale.** It does not carry announcements, so LANlah asks the Tailscale program for the computers that are online and calls them directly. There is nothing to set up.

**WireGuard, OpenVPN and others.** Most of them do not carry announcements either. Press the plus sign, choose **Add by address** and enter your friend's address in the virtual network. They find it in LANlah under **Settings → Network**. It is enough if one of you does this. As soon as two people are connected, they introduce the others they know, so everybody finds everybody.

Networks you do not want to use can be switched off one by one in **Settings → Network**.

## Talking

**In a group,** press the sound waves next to its name to open its voice. Whoever is there stands on the line at the top. Others see that in their list and join with one press, whenever they like. Nobody is rung out of bed for that.

**To call one person,** press the telephone next to their name. It rings on their side until they answer, decline, or 45 seconds have passed. A missed call is noted in the conversation and counts as unread.

While you talk, a row above your own name shows where, no matter what else you look at. Switch off your microphone there, stop hearing the others, or hang up.

Press a letter on the line to change how loud that person is for you, from nothing to twice as loud. LANlah remembers it.

LANlah notices when you talk and sends nothing in between. If it cuts you off, or if it sends your keyboard as well, **Settings → Voice** has everything for that: a volume from which on you are heard, a key to hold while you talk, and stronger removal of noise. The key also works while a game is in front, on Windows and macOS. On Linux it works while LANlah is in front.

Your microphone is only open while you are in a voice or try it out in the settings.

## How the connection is doing

While you are in a voice, a small curve next to the time shows how long packets take there and back, for whoever has the most trouble. Press it, and everybody gets a line of their own. The higher a line runs, the longer packets take, and the same height means the same time for everybody.

![Everybody has a line that shows how long packets take](pictures/connections.png)

Press somebody for everything about this one connection. The same is in the menu of every person who is connected, and in the details of a private conversation, also when nobody talks.

![The last five minutes of one connection, its numbers, and what they mean](pictures/connection.png)

| You see | It means |
|---|---|
| The curve | The last minutes. The haze above it reaches up to the slowest packet of each second, and a red mark below it says that something got lost |
| Average, varies by, slowest packet | How long packets took there and back in the last minutes |
| Lost | Share of what you sent that never arrived. Above 1 %, LANlah sends every piece of a voice twice |
| You send, you receive | What goes back and forth at the moment, and what it consists of |
| Voice held back | How long their voice waits so that late packets are not missed |
| Voice made up | How much of the sound had to be filled in |

Below the largest number, a sentence says what all this means and what helps. If only one person has trouble, it is usually their connection, and if everybody has it, it is usually yours. The button at the top copies all numbers, for whoever helps you.

## Showing something

While you are in a voice, everybody in it can show a screen or a window to the others, several people at the same time.

**To show something,** press the screen with the arrow in the row above your own name, and choose what. Below the pictures you can say how good it should be:

![Screens and windows hang from a line, and below them is how good they should be](pictures/choose.png)

| Choice | What it does |
|---|---|
| Good for | **Automatic** keeps every letter sharp, and changes over when everything moves, as in a game. **Text** and **Movement** decide it for good |
| Height at most | 1080 is enough for most. More shows more detail, and takes more of the network |
| Pictures per second at most | 60 for games, 30 is enough for everything else |
| With its sound | Others hear the program of the window, or the whole computer when you show a screen. They never hear each other come back |

Everybody gets as much as their connection can carry, and nobody gets more than fits into their window. If somebody has a slow connection, the others do not notice. Voices always go first.

Your own place on the line says how many people watch. Press that to show something else or to change how good it is. The same button in the row above your name ends it. Nothing leaves your computer before the first of the others watches.

**To watch,** press **Watch** below the name of whoever shows something. The picture is let down from the line.

- Pull the rod at its lower end to make it larger or smaller. Push it all the way up to stop.
- Move the pointer over it for everything else: the sound, how well it arrives, a window of its own, and the whole screen. A double click also fills the screen, and Escape leaves it.
- In a window of its own, it can stay in front of everything else, for instance next to a game. Close that window to bring it back.
- When several people show something, press a small picture to make it the large one.
- Press a letter on the line to change how loud somebody's show is for you, next to how loud they are themselves.
- While you cannot see a show, because LANlah is minimised, closed, or completely behind another window, you only get its sound. The pictures are there again as soon as you are. If another program records LANlah while it is behind something else, switch that off in **Settings, Showing**.

What systems can do differs:

| System | Showing | Choosing |
|---|---|---|
| Windows 10 and 11 | Screens and windows, with sound | In LANlah. Windows 10 draws a yellow frame around a window that is shown |
| macOS 14 and later | Screens, windows and programs, with sound | In a window of macOS. You do not have to give LANlah any permission for that |
| macOS 11 to 13 | Nothing, but you can watch | |
| Linux with Wayland | Whatever your desktop offers, with the sound of the whole computer | In a dialog of your desktop |
| Linux with X11 | Screens and windows, with sound | In LANlah |

On Linux, the processor does all the work, because LANlah cannot use the graphics adapter for this there yet. For a game, choose a height of 720.

## Writing

Enter sends, Shift+Enter starts a new line. You can swap that in **Settings → Chat**.

Messages are Markdown, which you may know from GitHub. While you write, the text already looks the way it is going to, and the signs around it stand back. You do not have to know any of them: **Aa** next to the text unfolds a control for each. Whatever is on where you write stands on a piece of the line.

![Controls above the text, and above them what others are going to see](pictures/writing.png)

| You write | You get | Keys |
|---|---|---|
| `**bold**` | **bold** | Ctrl+B |
| `*italic*` or `_italic_` | *italic* | Ctrl+I |
| `~~struck~~` | ~~struck~~ | Ctrl+Shift+X |
| `` `code` `` | `code` | Ctrl+E |
| `[the wiki](https://example.com)` | a link with a name | Ctrl+Shift+U, or select some words and paste an address over them |
| `# ` to `###### ` at the beginning of a line | a title, from large to small | Ctrl+Shift+H |
| `- ` or `* ` | a list | Ctrl+Shift+8 |
| `1. ` or `١. ` | a numbered list | Ctrl+Shift+7 |
| `- [ ] ` or `- [x] ` | a task, open or done | Ctrl+Shift+L |
| `> ` | a quote | Ctrl+Shift+9 |
| three backticks above and below, the first ones with the name of a language if you like | a block of code, in the colours of that language | Ctrl+Shift+C |
| `---` | a line that divides | |
| `:coffee:` | ☕ | |

- **Lists** go on by themselves with the next line, and an empty entry ends them. Tab moves an entry further in, Shift+Tab further out.
- **Tasks** in your own messages can be ticked by pressing their box, and everybody sees that.
- **Tables** are easiest with their control: point at the size you want and fill in the cells. Tab goes to the next one, and behind the last one another row begins. In the line below the head, colons say which side a column is aligned to: `:---`, `:---:` or `---:`.
- **Code:** in the middle of it, Enter starts a new line instead of sending. Ctrl+Enter sends from everywhere.
- **Something long** gets all the room when you press the arrows at the end of the controls, or Ctrl+Shift+E. Next to it, or above it, you see what others are going to see. Escape brings the conversation back.
- A backslash takes the meaning away from the sign behind it: `\*` is just a star.

Somebody with an older version of LANlah sees some of the signs instead of what they mean.

Point at a message to react to it, answer, or see more. Right-click works as well. The up key in an empty field corrects your last message.

If somebody is not there, write anyway. The message waits on your computer and is delivered when both of you are online. In a group, any member who already has it can pass it on, and nobody can change it on the way because every message is signed by its author.

## Sending files

Drop files or folders into the window, or press the paper clip next to the text. They stand above the text until you send them, with a message or without one, up to ten at a time. There is no limit for how large they are.

![Files in a conversation. The line below one of them has come a quarter of the way](pictures/files.png)

The line below a file shows how it is doing. A whole line means that it is here, a part of it that it is on its way, and no line that you do not have it. Press the name to open a file. Right-click it for everything else: show it in its folder, save it somewhere else, or remove it from your disk.

Every part is checked when it arrives, so you get exactly what was sent. When a connection breaks or you close LANlah, it goes on from there the next time. If several people have a file, or only parts of it, it comes from all of them at once.

A file for a group does not go to one person after the other. Everybody gets a different part from its sender, and they pass their parts on to each other. So its sender uploads about one copy, no matter how many of you there are.

**Details.** Press the small arrow behind the size to see what is going on, and press it again when you have seen enough:

![The details of a file that four people hand to each other](pictures/file-details.png)

- Everybody has a line that stands for the whole file. It is solid where they have parts already, and coloured where parts move between them and you right now.
- Below that is what has come from them (↓) and what has gone to them (↑), and how fast that is at the moment.
- At the end are the numbers: how many parts there are, how many are on their way, how long it has taken, and how many copies you have sent. That is seldom more than one, no matter how many of you there are.
- The fingerprint is the BLAKE3 hash of the content. The program `b3sum` prints the same one, so anybody can check that two files are equal. For a folder, it is that of its list of contents.

Pictures have the same in their menu, with a right-click. If you always want to see all of it, let the details open by themselves in **Settings, Files**. Everybody in a conversation can see who has how much of its files.

Files never get in the way of voices or of what somebody shows. They take what is left, so on a narrow line they are slow while somebody shows a screen.

**Small files** belong to everybody in the conversation. They come by themselves, LANlah keeps them, and whoever comes back later gets them from anybody who has them. They have 5 GB of room. When that is used up, whatever nobody has looked at for the longest time goes first, and the files of pinned messages go last.

**Large files,** from 100 MB on, are sent once, to those who are on the line. That way, nobody has to keep the films of everybody else. They go to your folder for downloads when you press **Download**. Whoever was not there sees what was sent and by whom, but cannot download it. They can press **Ask for it**, and whoever has sent it decides.

Your own large files stay where they are, so do not move them before the others have them. Below the file you see who has got it and who can still get it.

A group can [agree](#deciding-together) on how much room small files get, and from which size on a file is large. Your own limits always count more.

People with a version before 0.5 do not see files. LANlah tells you who that is when you send one.

## Pictures

Pictures stand in the conversation as soon as they arrive, and those that move do so. JPEG, PNG, GIF, WebP, AVIF, JPEG XL, BMP, TIFF, ICO and QOI are shown.

**To send one that you have copied,** for instance a part of your screen, press Ctrl+V. It is packed as JPEG XL, which loses nothing.

**Press a picture** to give it all the room there is:

![A picture with all the room there is, and the others of the conversation below it](pictures/viewer.png)

Turn the wheel to come closer, and pull the picture to see another part of it. The arrow keys go on to the next one, and Escape goes back. The buttons at the bottom copy the picture, save it somewhere else, or show it in its folder. A JPEG XL can also be saved as PNG, for programs that do not know it yet.

## Groups

Press the plus sign, choose **New group**, give it a name and pick people. Everybody in a group can rename it, add people and pin messages. The person who started it can remove people and delete any message. Deleting removes a message for everybody.

A group has up to 100 members. New members see what was written before they came.

## Deciding together

Some things concern the whole group: for how long it keeps its messages, how much room small files get, and from which size on a file is only sent once. Nobody decides about that alone, not even whoever started the group.

**To propose something,** press the name of the group, then **Keep messages** or **Files**, and choose what to propose. Everybody finds the vote in the conversation:

![A vote in a group. Two people stand on the line, one hangs below it](pictures/vote.png)

- Whoever agrees stands on the line, whoever does not hangs below it. Those in grey have not made up their minds.
- The mark on the line shows how many are needed: more than half of the members. As soon as they are reached, the rule holds.
- There are three days to vote. Until it is decided, you can change your mind.
- Whoever joins the group later cannot vote on what was proposed before.

A rule is what everybody does unless they decide otherwise for their own computer. You always have the last word on what is kept on yours.

## When you were away

As soon as somebody from the conversation is on the line, you get what you have missed, from several people at once if possible. The line below the conversation grows as far as messages have arrived, and dots run along it from the others. Next to it you see how many there are, and who hands them over. In the list, every conversation says how far it is.

![Two thirds of the messages have arrived, and the line below the conversation is as long as that](pictures/catching-up.png)

The conversation opens at the first message that you have not seen, and says how many are new and since when. The button in the corner leads to the newest one.

You do not need the person who wrote something for that. Any member of a group hands over what others have written.

## What nobody can change

Everybody signs what they write. And everything somebody writes also names what was there before it: their own last entry, and the newest ones by the others. So every message holds on to those before it, like the links of a chain. Whoever wanted to change something in the past would have to change everything that came after it, and others have signed that.

Press the name of a conversation and then **Chain** to see it:

![Everybody has a row, and a thread leads from each entry to those before it](pictures/chain.png)

| You see | It means |
|---|---|
| The thread | The latest entries. Everybody has a row, and every knot is something they wrote, reacted to or changed. The thread leads to what was there before. Where two people wrote at the same time, it splits |
| The code | Whoever has the same history has the same code. Read it to each other if you want to be sure |
| **Check everything** | Goes through all entries again, with every signature and every link. For a long conversation, that takes some seconds |
| Deleted, or too old to be kept | How many entries are not here any more. The chain still proves that there was something, and how much |

If something does not fit, LANlah tells you at once. From then on, there is a red mark next to **Chain**, and the sentence below the number says what it is. Two things can happen. Somebody has signed two different things with the same number, which is what happens when the same `identity.key` is used on two computers at once. Or an entry claims to be older than what it answers, which no version of LANlah would do by itself.

An edited message keeps its earlier versions. Right-click it and choose **What it said before**. When a message is deleted, all of its versions disappear for everybody.

People with a version before 0.4 can still take part. What they write is signed, but does not name what was there before, so it is only held by what others write after it. They do not see votes either, so they count as undecided.

## When a clock is wrong

Some computers have the wrong time, because their battery is empty or because somebody has changed it for a game. LANlah compares the clocks of everybody who is connected. If yours is wrong and the others agree, it tells you so and goes by theirs. It never changes the clock itself.

If only two of you are there and nobody knows whose clock is right, both of you are told. As soon as a third person is there, it is clear.

**Settings → Network → Time** says how your clock is doing. If it is ahead by a few hours but looks right to you, its time zone is wrong. How the clocks of the others are doing is in the details of their [connection](#how-the-connection-is-doing).

Messages that were written with a clock that is ahead are shown with the time at which they really were written, as far as anybody can tell. Before version 0.5, a single one of them moved everything after it into the future.

## Keyboard

| Keys | What happens |
|---|---|
| Ctrl+K or Ctrl+F | Search people, groups and messages |
| Alt+Up, Alt+Down | The conversation above or below |
| Page Up, Page Down | Scroll through the conversation |
| Up in an empty field | Correct your last message |
| Escape | Close whatever is open |
| Ctrl+, | Settings |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Larger, smaller, normal size |
| Ctrl+Shift+E | All the room for writing, or the conversation again |
| Ctrl+V with a copied picture | Send it with the next message |
| Left and right in a picture | The one before or after it |

The keys for bold text, lists and so on are [above](#writing). On a Mac, use Command instead of Ctrl. Just start typing to write, there is no need to click into the field first.

## Settings

**You.** Your name, a line about you, and your ID, which is how others can be sure that it is you. Also the way to [another computer](#on-another-computer).

**Look.** Language, light or dark, background, the colour of the line, the size of everything, time format, and whether things move.

**Chat.** What Enter does, whether others see that you have read or are writing something, and whether the controls for formatting are there.

**Files.** What comes without asking, how much room small and large files may take, from which size on a file is large, where downloads go and whether to ask every time, whether others get your large files again without asking you, and how fast files are sent and received at most.

**Voice.** Microphone and speakers, how loud you and the others are, a way to hear yourself, when others hear you, what is removed from your voice, and how much of the network it takes. New devices are used at once, and when one is unplugged, the usual one takes over.

**Showing.** How good the things are that you show at most, how much of the network they take for each viewer, and whether others see your mouse pointer and hear the sound.

**Graphics.** Which graphics adapter draws the window. Laptops usually have two: the integrated one saves battery, the dedicated one is fast. Chat needs little, so the automatic choice saves battery. If the window flickers or stays black, try another graphics interface.

**Network.** Which networks are used, addresses to look for, and ports. Everybody must use the same discovery port to find each other. Also whether LANlah goes by the clocks of the others when yours is [wrong](#when-a-clock-is-wrong).

**Storage.** How much room your conversations and files take, for how long messages are kept, and what every single conversation has to do with that. [More below](#your-data).

## Your data

Everything is on your computer and on those of the people you talk to, and nowhere else. **Settings → Storage** says how much room it takes and opens the folder.

**It does not grow for ever.** Messages are kept for a year. After that they are forgotten little by little, the oldest ones first. Three things stay: pinned messages, who is in a group, and what the group has agreed on. A short message takes about 360 bytes, so ten thousand of them need less room than a single song.

You decide for how long:

| Where | What it is for |
|---|---|
| **Settings → Storage → Keep messages** | All conversations. **As agreed** means what a group has decided, and otherwise a year |
| Press a conversation below that, or **Keep messages** in its details | Only this one. That counts more than everything else |
| **Propose a rule** in the same menu | The whole group, [if it agrees](#deciding-together) |

If you choose a shorter time and something would disappear, LANlah asks first. What you forget stays with the others, but you do not get it back from them: LANlah only asks for what it is supposed to keep.

**To clear** a single conversation, press it in the same list. **Clear everything** below the list does that for all of them. Only your own copy disappears.

**To save** a conversation, right-click it in the list and choose **Save as a file**. A web page is for reading and printing, Markdown for writing on, and JSON for programs. Pictures and other small files lie in a folder next to it. Anybody can open all of that without LANlah, so think about who you give it to.

**Files** have a [limit of their own](#sending-files). A file goes when the last message it belongs to goes, except for those in your folder for downloads, which are yours. **Remove small files** removes everything that LANlah keeps by itself. As long as somebody else still has something, you can download it again.

If the clock of your computer leaps ahead by more than a week, nothing is forgotten until it has been like that for two days, or until the clocks of others say the same. So setting it ahead for a game does not cost you any messages.

| System | Folder |
|---|---|
| Windows | `%LOCALAPPDATA%\LANlah\data`, settings in `%APPDATA%\LANlah\config` |
| macOS | `~/Library/Application Support/LANlah` |
| Linux | `~/.local/share/lanlah`, settings in `~/.config/lanlah` |

Files that LANlah keeps by itself are in `files` inside of this folder, in numbered folders but under their real names.

`identity.key` is your identity. Whoever has this file can pretend to be you, so do not give it to anybody. To be the same person somewhere else, [take everything along](#on-another-computer).

Connections are encrypted. The history on your disk is not, so anybody who can use your account on the computer can read it.

`lanlah --data <folder>` keeps everything in a folder of your choice, for instance on a USB stick. With a folder each, several people or several copies can run side by side.

## On another computer

**To take everything along,** open **Settings, You**, press **Save as a file** and choose a password. In the file are your ID, your settings, the people you know, your groups and all of your messages. Without the password nobody can open it, not even you.

**On the other computer,** press **I use LANlah on another computer** when it starts for the first time, or **Bring a file here** in **Settings, You**. LANlah starts again, and you go on where you were. Small files come again by themselves from whoever still has them. Originals of large files stay where they are. If somebody has used LANlah there before, that is not lost, but lies in the folder `before` next to it.

**Use LANlah on one of your computers at a time.** When both of them are running, others only find one, and LANlah tells you. Apart from that you can change between them whenever you like: what you have written on one comes to the other from the people you have written to.

**As a backup.** The same file brings everything back when a disk breaks. Save a new one now and then.

**Without LANlah.** The file has the format of [age](https://age-encryption.org), and in it is an ordinary archive with your messages as a SQLite database. `age --decrypt Rayan.lanlah | tar --extract` unpacks it.

## When something does not work

**Nobody shows up.**

1. Are you on the same network? Both computers should list it under **Settings → Network**, with addresses that begin alike.
2. Is a firewall in the way? On Windows, open **Allow an app through Windows Firewall** and tick both boxes for LANlah. Elsewhere, allow UDP on the ports 47101 and 47110 to 47119.
3. Guest networks and some hotspots keep devices apart on purpose. A virtual network such as Radmin VPN or Tailscale gets around that.
4. Add the address of the other computer by hand.

**Nobody hears me.** Look at your own letter at the bottom of the list. The line below it swings when you are heard. If it does not:

1. Is the microphone switched off, in the row above your name or on the headset itself?
2. **Settings → Voice → Try it** lets you hear yourself. If you hear nothing, choose another microphone.
3. The system may forbid it. On Windows, allow desktop apps to use the microphone in **Settings → Privacy → Microphone**. On macOS, allow LANlah in **System Settings → Privacy & Security → Microphone**.

**Voices break up.** Press [the small curve](#how-the-connection-is-doing) next to the time. If packets get lost or a lot is made up, the network is the reason, often a weak Wi-Fi. If somebody else in your home fills the connection, voices arrive late, and there is little LANlah can do about that.

**I hear both, but they do not hear each other.** Voices go straight from one computer to the other. Two people who have no network in common do not reach each other, even if you reach both. Meet on the same virtual network.

**The picture is blurry or stands still now and then.** Move the pointer over it and press the gauge. The numbers say what arrives: the size, pictures and megabits per second, and how late they are. If there are few megabits, one of the two connections has no room for more. Usually it is the upload of whoever shows something, which all viewers share.

**I cannot show anything on Linux.** On Wayland, that needs the portal of your desktop: `xdg-desktop-portal` and the part of it that belongs to your desktop, for instance `xdg-desktop-portal-gnome` or `xdg-desktop-portal-kde`, and PipeWire. Nearly every distribution brings them along.

**Others see what I show, but they do not hear it.** On Windows, sound needs Windows 10 with all updates or Windows 11. On Linux, it needs PipeWire or PulseAudio.

**A file does not arrive.** The line of text below it says what it is waiting for. Somebody who has it must be on the line, and for a large file that is usually only its sender. If their computer says that the original is gone, they have moved it. When all of it has arrived, Windows still checks large files for viruses, which takes a few seconds.

**Dropping files does not work on Linux.** With Wayland, use the paper clip for now.

**It says that LANlah is already running.** Two copies cannot share a folder. Look for the other window.

**The window stays black or flickers.** Start it with another graphics interface: open `settings.toml` in the settings folder and write `backend = "open-gl"` below `[graphics]`.

Still stuck? [Open an issue](https://github.com/Alyaqdhans/LANlah/issues/new/choose) and add the newest file from the `logs` folder. It contains addresses of your networks and names of adapters, but no messages.
