# User guide

[العربية](guide.ar.md)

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
- [Who may do what](#who-may-do-what)
- [Deciding together](#deciding-together)
- [When you were away](#when-you-were-away)
- [What nobody can change](#what-nobody-can-change)
- [When a clock is wrong](#when-a-clock-is-wrong)
- [Plugins](#plugins)
- [How safe a plugin is](#how-safe-a-plugin-is)
- [Other programs](#other-programs)
- [Without the window](#without-the-window)
- [Keys](#keys)
- [Everything there is to know](#everything-there-is-to-know)
- [Settings](#settings)
- [Your data](#your-data)
- [On another computer](#on-another-computer)
- [New versions](#new-versions)
- [Removing LANlah](#removing-lanlah)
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

LANlah notices when you talk and sends nothing in between. If it cuts you off, **Settings → Voice** has something for that: a volume from which on you are heard, or a key to hold while you talk. That [key](#keys) also works while a game is in front.

**Noise.** Everything around your voice is removed: keyboards, fans, dogs, traffic, and music as well. If others are supposed to hear that, press the button next to the microphone, and press it again when you are done. **Settings → Voice** has four steps, from leaving everything to removing everything. The strongest one makes you 40 ms later for the others than the one before it, and takes about a tenth of one processor core. If your computer is too slow for it, LANlah uses the one before it and says so.

**Weak connections.** Whoever has one gets a lighter voice, or a very light one if that is still too much, so that it arrives in time. The others still hear the full quality. After a while LANlah tries the better one again. What somebody gets, and why, is in the details of their [connection](#how-the-connection-is-doing). If you switch **Automatic quality** off, everybody gets what you have chosen, however it arrives.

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

Everybody gets as much as their connection can carry, and nobody gets more than fits into their window. If somebody has a slower connection, they get a few pictures less, or lighter ones, and the others do not notice. Voices always go first.

Your own place on the line says how many people watch. Press that to show something else or to change how good it is. The same button in the row above your name ends it. Nothing leaves your computer before the first of the others watches.

**To watch,** press **Watch** below the name of whoever shows something. The picture is let down from the line.

- Pull the rod at its lower end to make it larger or smaller. Push it all the way up to stop.
- Move the pointer over it for everything else: the sound, how well it arrives, a window of its own, and the whole screen. A double click also fills the screen, and Escape leaves it.
- In a window of its own, it can stay in front of everything else, for instance next to a game. Close that window to bring it back.
- When several people show something, press a small picture to make it the large one.
- Press a letter on the line to change how loud somebody's show is for you, next to how loud they are themselves.
- **Quick or clear?** While people talk, you see everything at once. If nobody says anything and the connection is bad, a show comes up to two seconds later, but nothing stands still and everything is sharper. That happens by itself. If you would rather decide, press the numbers next to the name while they are shown, and choose **Quick** or **Clear** at the top. Whoever shows something can recommend one of them in **Settings, Showing**, for instance for a lecture.
- While you cannot see a show, because LANlah is minimised, closed, or completely behind another window, you only get its sound. The pictures are there again as soon as you are. If another program records LANlah while it is behind something else, switch that off in **Settings, Showing**.

**When many people watch.** The connection of a home can send a good picture to two or three people. When there are more, everybody who watches passes a part of it on to the others, so whoever shows it only has to send it about once. With 10 people who can send 20 Mbit/s each, everybody gets about seven times as much as before. You do not have to do anything for that:

- It only happens when it is needed, and never in the same building, where there is room for everybody.
- Voices and what you show yourself always go first.
- Nobody can change what they pass on, and only those who watch get anything.
- The gauge shows how it gets around: from whom the pictures come, who passes how much on, and how much your connection can send.
- Your connection is needed for that. If you do not want it, switch off **Hand on what you watch** in **Settings, Showing**. You still get everything.
- Those who have a version before 0.7 get their pictures straight from whoever shows them, as before.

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

**Single files of a folder.** Press **Look inside** below a folder to see what is in it. Nothing of it is downloaded for that. A press on a file chooses it, and the mark at the end of a row chooses a whole folder. At the bottom you see how much that is altogether:

![What is in a folder. A folder of photos and a single file are chosen](pictures/inside.png)

- **Download** fetches what you have chosen and nothing else. The message says how many files you have, and that you did not want the rest.
- **Choose more** opens the list again at any time. What is here stands on a line, and a press opens it. With a right-click, you can save a single file somewhere else.
- If the folder is still on its way, all of it is chosen. Take away what you do not need.
- Type something to search in large folders. The first row then chooses everything that was found.
- What you have can go on to others, even if whoever has sent the folder is gone.

If you have put a file of your own into such a folder and later choose one with the same name, yours stays and gets a number.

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

Press the plus sign, choose **New group**, give it a name, say what kind of group it is, and pick people. A group has up to 100 members. New members see what was written before they came.

| Kind | What it means |
|---|---|
| **Friends** | Everybody can write, talk, show something, add people, pin messages and rename the group. You can also remove people and delete any message |
| **Equals** | The same, but nobody stands above the others, not even you. Whoever wants to remove somebody or change the rights needs a [vote](#deciding-together) |
| **Class** | Only you write, talk and show something. Everybody else hears and sees you, can react, and can raise a hand |
| **News** | Only you write, and everybody else reads |

That is only the beginning. Whatever a kind of group allows can be changed later, for everybody or for a single person.

## Who may do what

Press the name of a group and then **Rights**. Everybody can look at that, and whoever may change it presses what should be different and then **Save**.

![The rights of students in a class](pictures/rights.png)

**A role** says what somebody may do. Every group has three: whoever started it is the owner, or the teacher in a class. Admins, or assistants, look after the group together with the owner, and everybody else is a member. Press **New role** to make others, such as somebody who may only delete messages. You give somebody a role in their menu, which opens when you press their name.

**An exception** is about a single person. Open their menu and choose **Rights**, change something, and say for how long: for good, for an hour, a day or a week, or for as long as the voice goes on. After that, their role decides again. Next to every exception, it says who has made it.

- Nobody can change something about somebody who stands above them, or give away what they may not do themselves.
- Among several owners, whoever has been one for longer stands above the others. You can always give up your own role.
- **Limits** at the end of the page say how much time has to pass between two messages, and how large a file may be.
- **Votes** at the top of the page is about what nobody can do alone, such as removing people.
- **What was decided** at the end says who has decided what and when. Nobody can change that afterwards.

### Raising a hand

![A class. Two people raise a hand, and the teacher can let them speak](pictures/class.png)

Whoever may not talk in a voice has a hand where others have their microphone. Press it and say whether you would like to talk or to show something. Where you may not write, **Raise a hand** stands in the place of the text.

Whoever can allow it sees the hand next to your name, and below the line how many are raised. They press that and choose **Allow** or **Not now**. In a voice, you may do it for as long as that goes on, and you can write for a day. If they are doing something else at that moment, they get a notification.

### Removing somebody

Open the menu of somebody and choose **Remove from group**. You can say when they can come back: at any time, after an hour, a day or a week, or never. Until then, nobody can add them. Whoever is kept out stands at the end of the members, with a button that lets them come back earlier.

If the only owner leaves, or if no owner has been there for 30 days, the group can vote for another one. When it is time for that, it says so between the details of the group.

People with a version before 0.8 know nothing about roles. They still see their usual buttons, but what they may not do does not reach anybody. A small shield next to their name says so.

## Deciding together

Some things concern the whole group: for how long it keeps its messages, how much room small files get, and from which size on a file is only sent once. Nobody decides about that alone, not even whoever started the group.

**To propose something,** press the name of the group, then **Keep messages** or **Files**, and choose what to propose. Everybody finds the vote in the conversation:

![A vote in a group. Two people stand on the line, one hangs below it](pictures/vote.png)

- Whoever agrees stands on the line, whoever does not hangs below it. Those in grey have not made up their minds.
- The mark on the line shows how many are needed: more than half of the members. As soon as they are reached, the rule holds.
- There are three days to vote. Until it is decided, you can change your mind.
- A group can also vote on people: who is added or removed, who gets which role, or what it is called. That is the case for whatever stands under **Votes** in its [rights](#who-may-do-what). Then the button that usually does it says **Propose**.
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

## Plugins

Plugins change how LANlah looks, sounds and works: other colours and letters, another way to remove noise, effects for your voice, dice, games, reminders, lists to tick, or a whole language. Anybody can [make one](plugins.md).

They are in **Settings → Plugins**, and there are three ways to get one:

- **Find more** is a list that everybody can add to. The first time, LANlah asks whether it may get the list from GitHub. Every plugin in it has points for [how safe it is](#how-safe-a-plugin-is). Press one to read where the points come from and what it would like to do, and then **Add**.
- **On the [website](https://alyaqdhans.github.io/LANlah/plugins/)**, the button on the page of a plugin leads right there.
- **A file that ends in `.lanlah`** is a plugin as well. Open it, drop it onto the window, or press **Add a plugin**. Nobody has checked such a file, so only take it from somebody you trust.

![The list of plugins, with the points of one of them](pictures/plugins.png)

**Nothing happens without you.** Every plugin runs in a closed box, without a way to your files, your network or other programs. Before one is added, you see everything that it would like to do, each with the reason for it, and decide about every single thing. For messages, you can also say in which conversations. Press the plugin in the list to change any of that later.

![The question before a plugin is added](pictures/adding-a-plugin.png)

What they bring is where you would look for it:

| What | Where |
|---|---|
| Buttons | In the menus of messages, people and conversations, and next to where you write |
| Commands | Write `/`, and those that fit appear |
| Colours, letters, languages | **Settings → Look** |
| Sounds, ways to remove noise, effects for your voice | **Settings → Voice** |
| Keys | **Settings → Keys**. None of them works before you have taken it |

Some send cards, such as a game or a list that everybody in the conversation can use. Whoever does not have the plugin sees a text instead. In a group, [a role](#who-may-do-what) can say who may bring plugins that write there.

![Dice that others have rolled along with](pictures/dice.png)

**New versions** of plugins from the list are offered in the same place, and LANlah asks again if one wants more than before.

**When something goes wrong.** A plugin that takes too long or needs too much room is stopped, and LANlah says why. The switch next to its name turns it off. **Remove** removes it together with everything that it has kept, and the messages that it has sent stay. **Details** say how much it has worked, what it has asked for, and what it has written down about itself.

## How safe a plugin is

GitHub builds every plugin in the list from the source that everybody can read, and tries it next to a LANlah that is only imagined. For what comes of that, each of them gets up to ten points:

| What is looked at | Points | What counts |
|---|---|---|
| **What it could do at worst** | 0 to 4 | Four if it needs nothing, and none if it sees messages and talks to servers. What it promises does not matter, only what it is allowed to do |
| **Where it comes from** | 0 to 2 | Its source says exactly what is in it. A point is gone if there is something that nobody can read, that can change by itself, or that has known weaknesses |
| **What it does when it is tried** | 0 to 2 | LANlah presses its buttons and sends it messages and voices. A point is gone if it asks for more than it uses |
| **Whether somebody has read it** | 0 or 1 | A person has read the source of exactly this version, or it comes from LANlah itself |
| **How long it has been there** | 0 or 1 | More than 30 days, without a report that was true |

Many points are no promise, and few are no accusation: whoever has to read messages to do their work could do more harm than a colour. LANlah asks you in any case.

How many people like a plugin stands on its page on the website, and has nothing to do with its points.

**If something is wrong with one,** press **Report** below it. Whatever turns out to be harmful gets onto a list of its own. LANlah then stops it wherever it is, and says why. People nearby pass that list on to each other, so it also arrives where there is no internet.

## Other programs

Scripts, bots, a keyboard with buttons or the command line can use LANlah as well. That is off at first: switch on **Settings → Plugins → Let programs on this computer ask**. Every program then has to ask you once, and only gets what you allow. Nobody gets in from another computer.

The command line is one of them:

```sh
lanlah who                                 # who is there
lanlah send "Friday gaming" "Who is in?"   # write something
make 2>&1 | tail -5 | lanlah send Maya     # or whatever comes in
lanlah read Maya 10                        # the last messages
lanlah join "Friday gaming"                # and leave, mute, unmute, deafen
lanlah follow messages voice               # whatever happens, as JSON
```

`lanlah --help` lists all of it. On Windows, the setup asks whether every command line should know `lanlah`. How programs of your own talk to it is [described here](plugins.md#for-other-programs).

## Without the window

**When you close the window,** messages, calls, voices and files go on. The icon next to the clock, which is in the menu bar on macOS, lights up when something is new and swings while you are in a voice. Press it to get the window back, with what was open before. Starting LANlah again does the same.

Its menu has everything that needs no window: answer a call, switch the microphone off, leave a voice, how you appear to others, and **Quit LANlah**, which really ends it. If the window should always do that when you close it, choose so in **Settings → Desktop**.

Some desktops on Linux have no place for such icons. GNOME gets one with the extension [AppIndicator](https://extensions.gnome.org/extension/615/appindicator-support/). Without a place for the icon, closing the window ends LANlah, unless you decide otherwise.

**Notifications** tell you about messages, calls, voices in groups and everything else while you look at something else. Press one to see what it is about. You can answer a message right there on Windows, macOS and KDE, and take or decline a call on every system.

- **Settings → Notifications** says what you are told about, whether it makes a sound, and how much it shows: who has written what, only who, or neither.
- Every conversation can have a choice of its own. Press its name and then **Notifications**: everything, only what answers you, or nothing.
- LANlah uses the notifications of your system. So whatever you have set there counts as well, for example that nobody disturbs you during a game.

**Together with the computer.** In **Settings → Desktop**, LANlah can start as soon as you sign in, with or without its window.

## Keys

**Whatever is in front,** also during a game, these can have a key: talk while it is held, switch the microphone off and on, hear nobody, remove noise, answer a call and hang up. Choose them in **Settings → Keys**, by pressing what you want to use: a key, several of them together, or a button of the mouse. The game notices them as well, so take something it does not use. LANlah asks the system about these keys only, and never looks at any other.

On Linux with Wayland, only the desktop may listen to keys. It asks you which ones you want to use. GNOME 48 and later and KDE Plasma know how to do that.

**In the window,** everything can be done without a mouse:

| Keys | What happens |
|---|---|
| Tab, Shift+Tab | The next thing, or the one before |
| Arrow keys | Whatever is next in that direction |
| Enter | Press it |
| Shift+F10, or the menu key | Its menu |
| Escape | Close whatever is open, and back to writing |
| Ctrl+K or Ctrl+F | Search people, groups and messages |
| Alt+Up, Alt+Down | The conversation above or below |
| Page Up, Page Down | Scroll through the conversation |
| Up in an empty field | Correct your last message |
| Ctrl+, | Settings |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Larger, smaller, normal size |
| Ctrl+Shift+E | All the room for writing, or the conversation again |
| Ctrl+V with a copied picture | Send it with the next message |
| Left and right in a picture | The one before or after it |

The keys for bold text, lists and so on are [above](#writing). On a Mac, use Command instead of Ctrl. Just start typing to write, there is no need to click into the field first.

## Everything there is to know

LANlah looks simple, and everything technical is one press away:

![Everything about a message: who has signed it, how it came here, what it builds on, its fingerprint and its signature](pictures/origin.png)

| About | Where | What is there |
|---|---|---|
| A message | Right-click it, **Details** | Its place in the chain, when it was written and when it arrived, who has handed it over, what it builds on, its size, fingerprint and signature |
| A voice | Press [the small curve](#how-the-connection-is-doing), then somebody | Formats, bits per second, how much is held back, lost and made up, and what the removal of noise takes |
| What somebody shows | Move the pointer over it and press the gauge. For what you show yourself, press your place on the line | The format, who encodes and decodes it, size, pictures per second, speed, how late it is, how often something was missing, how many pictures there was no room for, and [who passes it on](#showing-something) |
| A file | [The small arrow](#sending-files) behind its size | Who has which parts, what moves right now, and how fast |
| A vote | The small arrow below it | Who has voted, and when |
| What you have missed | Press the line while it grows | What comes from whom |
| LANlah itself | **Settings → About** | How much of the processor, the memory and the network it takes right now |

If you want to see all of that right away, switch on **Show everything technical right away** in **Settings → Look**.

## Settings

**You.** Your name, a line about you, and your ID, which is how others can be sure that it is you. Also the way to [another computer](#on-another-computer).

**Look.** Language, light or dark, background, the colour of the line, the size of everything, time format, whether things move, and whether one line draws the window when LANlah starts. A key or a press ends that at once.

**Chat.** What Enter does, whether others see that you have read or are writing something, and whether the controls for formatting are there.

**Notifications.** What you are told about while you look at something else, how much it shows, and whether it makes a sound. [More above](#without-the-window).

**Files.** What comes without asking, how much room small and large files may take, from which size on a file is large, where downloads go and whether to ask every time, whether others get your large files again without asking you, and how fast files are sent and received at most.

**Voice.** Microphone and speakers, how loud you and the others are, a way to hear yourself, when others hear you, what is removed from your voice, and how much of the network it takes, by itself or as you like. New devices are used at once, and when one is unplugged, the usual one takes over.

**Showing.** How good the things are that you show at most, how much of the network they take for each viewer, whether others should see them at once or rather clearly, and whether they see your mouse pointer and hear the sound. On Windows and macOS, also who encodes them: the processor makes smaller and sharper pictures, and the graphics adapter leaves it free for a game. Also whether pictures that you cannot see are paused, and whether you pass on what you watch when [many people](#showing-something) do.

**Keys.** Those that work whatever is in front, and a list of all others. [More above](#keys).

**Graphics.** Which graphics adapter draws the window. Laptops usually have two: the integrated one saves battery, the dedicated one is fast. Chat needs little, so the automatic choice saves battery. If the window flickers or stays black, try another graphics interface.

**Network.** Which networks are used, addresses to look for, how much may leave your computer per second, and ports. That limit is for shows and files together, in every network, and voices are never held back. Everybody must use the same discovery port to find each other. Also whether LANlah goes by the clocks of the others when yours is [wrong](#when-a-clock-is-wrong).

**Storage.** How much room your conversations and files take, for how long messages are kept, and what every single conversation has to do with that. [More below](#your-data).

**Desktop.** What happens when you close the window, the icon, and starting together with the computer.

**Plugins.** Which ones you have, what they may do, where to find more, and whether other programs may ask for something. [More above](#plugins).

**About.** The version, [newer ones](#new-versions), the source code, and what LANlah takes from your computer at the moment.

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

**To take everything along,** open **Settings, You**, press **Save as a file** and choose a password. In the file are your ID, your settings, the people you know, your groups, all of your messages, and your plugins with what they keep. Without the password nobody can open it, not even you.

**On the other computer,** press **I use LANlah on another computer** when it starts for the first time, or **Bring a file here** in **Settings, You**. LANlah starts again, and you go on where you were. Small files come again by themselves from whoever still has them. Originals of large files stay where they are. If somebody has used LANlah there before, that is not lost, but lies in the folder `before` next to it.

**Use LANlah on one of your computers at a time.** When both of them are running, others only find one, and LANlah tells you. Apart from that you can change between them whenever you like: what you have written on one comes to the other from the people you have written to.

**As a backup.** The same file brings everything back when a disk breaks. Save a new one now and then.

**Without LANlah.** The file has the format of [age](https://age-encryption.org), and in it is an ordinary archive with your messages as a SQLite database. `age --decrypt Rayan.lanlah | tar --extract` unpacks it.

## New versions

**Settings → About** says when there is a newer version. LANlah learns that from the people around you: as soon as one of them has it, it tells you once, and one press leads you to the page where you get it.

If you want to know earlier, switch on **Ask GitHub once a day**. It is off at first, because LANlah asks nobody on the internet for anything by itself. GitHub learns where the question comes from, as every web page does, but nothing about you.

**To update,** install the new version over the old one. On Windows, a LANlah that runs ends for that and comes back as it was, with its window or without it. On macOS and Linux, quit it first. Everything you have stays. Everybody can do that whenever they like, because different versions understand each other.

## Removing LANlah

Uninstall it like any other program. What it has kept for you stays in [its folders](#your-data), in case you come back.

**If all of that should go as well,** press **Remove** at the end of **Settings → Storage** before you uninstall it. Your ID, your messages, your settings and small files disappear from your computer, LANlah closes, and the system does not start it any more. What you have downloaded stays. Nobody can bring back the rest, so save it [as a file](#on-another-computer) first if you may come back one day.

| System | How to uninstall it |
|---|---|
| Windows, with the setup | **Settings → Apps → Installed apps**. It asks whether everything should go, so you do not need the button |
| Windows, with the MSI package | The same place. It does not ask, but `msiexec /x <package> REMOVEDATA=1` removes everything |
| macOS | Pull LANlah from **Applications** to the trash |
| Linux | `sudo apt remove lanlah` or `sudo dnf remove lanlah`. An AppImage is a single file that you can delete |

**In scripts,** `lanlah --remove-data` does the same as the button, without asking. A LANlah that is running quits first. The uninstaller of the setup is `unins000.exe`: with `/VERYSILENT` it does not ask anything, and with `/VERYSILENT /REMOVEDATA` everything goes.

None of this needs a restart. Everybody who uses the same computer with an account of their own has data of their own, and that stays until they remove it.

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

**The picture is blurry or stands still now and then.** Move the pointer over it and press the gauge. The numbers say what arrives: the size, pictures and megabits per second, and how late they are. If there are few megabits, one of the two connections has no room for more. Usually it is the upload of whoever shows something, which all viewers share. Then it helps if all of them have version 0.7 or later, because they [pass it on](#showing-something) to each other.

**I cannot show anything on Linux.** On Wayland, that needs the portal of your desktop: `xdg-desktop-portal` and the part of it that belongs to your desktop, for instance `xdg-desktop-portal-gnome` or `xdg-desktop-portal-kde`, and PipeWire. Nearly every distribution brings them along.

**Others see what I show, but they do not hear it.** On Windows, sound needs Windows 10 with all updates or Windows 11. On Linux, it needs PipeWire or PulseAudio.

**A file does not arrive.** The line of text below it says what it is waiting for. Somebody who has it must be on the line, and for a large file that is usually only its sender. If their computer says that the original is gone, they have moved it. When all of it has arrived, Windows still checks large files for viruses, which takes a few seconds.

**Dropping files does not work on Linux.** With Wayland, use the paper clip for now.

**It says that LANlah is already running.** Usually, starting it once more brings its window to the front. If you see this instead, the one that runs does not answer. It may be about to quit, so try again after a moment, and otherwise end it with the task manager of your system.

**I am not told about messages.** Press **Show** in **Settings → Notifications**. If nothing shows up, the notifications of LANlah are switched off in the settings of your system, or you have asked your system not to disturb you. On Linux, the desktop needs a service for notifications, which nearly all of them have.

**There is no icon next to the clock.** Windows hides new ones behind the small arrow there. Drag it out to keep it in view. On GNOME, it needs [an extension](#without-the-window).

**The window stays black or flickers.** Start it with another graphics interface: open `settings.toml` in the settings folder and write `backend = "open-gl"` below `[graphics]`.

Still stuck? [Open an issue](https://github.com/Alyaqdhans/LANlah/issues/new/choose) and add the newest file from the `logs` folder. It contains addresses of your networks and names of adapters, but no messages.
