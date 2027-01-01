# What's new

Every version of LANlah and what's new in it. You can also read this in LANlah itself, under **Settings → About and updates → What's new**. Version numbers follow [Semantic Versioning](https://semver.org).

## 1.0.3 (2027-01-01)

There at once, gone at once, and calm in between.

- **You see at once that LANlah is starting.** On Windows, the logo is there 30 ms after you've opened it, even if your graphics card needs a second to wake up: its ball falls in, draws the line and knocks on it. When the window is ready, the logo opens into it, and the ball takes the line along to your name. On Linux, the pointer shows that LANlah is on its way
- **A closed window is gone at once**
- **A switch shows how things are now.** The bell is only crossed out when a chat is muted, a favourite has a filled star, and a pinned message a filled pin. The same goes for people you've muted for yourself, for what someone may do in a call, and for windows that stay on top
- **Yes is green and no is red, everywhere:** when you vote, when someone raises their hand, asks you for a file, calls you or wants to connect through you. The votes themselves and their result have these colours, too
- **A shared screen stays where it is.** In a window of its own and in full screen, the picture could shift back and forth without end, because both computers kept correcting each other. Now its place only depends on your window
- **You get the size that was chosen,** no matter how large your window is. Until now, enlarging the window could even make the picture worse, and every change of it interrupted the others. Only the small pictures next to a large one are sent smaller
- **Clearer in every size:** thin lines and small letters stay complete in a small window, and a picture that's smaller than its place gets clear edges instead of blurry ones
- **The bar below a shared screen stays in your hand** while you pull it
- **The wind blows again when someone starts to share,** and their letter stays violet for as long as they do. The frame around it is gone. A small circle on the line next to your own letter counts who's watching, and pressing it shows all the details
- **The settings are pulled all the way up again,** and the line leaves the window there instead of turning around halfway
- **Updates without a restart on Bazzite, Silverblue and other atomic desktops:** the RPM package replaces itself there too, while everything runs. If your system has an update of its own waiting, LANlah says that you'll have the new version after the next restart. This works from the next update on
- **Buttons keep their words** in a small window and with large text. What doesn't fit goes to a second line, and the buttons at the end of a dialog are always there
- **No installer asks for a restart anymore.** If a virus scanner looked into LANlah just when the MSI package replaced or removed it, Windows wanted to restart the computer, and with `/qn` it could do that without asking
- A name stays below its letter when someone mutes themselves. The icon stands behind it now
- In menus, all icons are grey now, except for what deletes or ends something

## 1.0.2 (2026-12-31)

Easier to see, easier to find, and the first evening with real computers.

- **Messages all stand on one side now,** with the letter, the name and the time on top. Your own letter has the colour of the line. Calls and deleted messages begin at the same edge and have a time too, and every other message shows its time when you point at it
- **Colours mean something:** green begins something or is done, red ends or deletes, violet is sharing, blue is pictures, films and sounds, and yellow wants your attention
- **Whoever shares a screen stands in one.** Press their letter to watch. At your own letter you see how many people are watching, and pressing it shares something else
- **The settings are in groups, with icons and a search.** Type "noise" or "start", and LANlah takes you to the setting and marks it
- **You don't have to save anything in the settings anymore.** Your name and the ports are saved while you type, like everything else
- **Undo for deleted messages:** a message disappears at once, and you have 8 seconds to bring it back
- Buttons, choices and menus have clear edges now, also on the black background. Small buttons are larger, and what deletes something is red everywhere
- The details of a group are in parts: the group, its members, and rules and storage
- If nobody is there yet, LANlah shows which networks it's looking on, and your address in each of them
- **Update installs itself on Linux and Mac, too.** RPM, DEB, AppImage and the Mac app are replaced while LANlah runs, so you can stay in a call. On Linux, the desktop asks for your password. After that, LANlah only opens itself again. This works from the next update on, because the version you have does the updating
- **A call waits for two minutes** when someone loses their connection, and as soon as a network is back, LANlah dials everyone at once
- **Files and pictures are faster while someone shares their screen,** above all on restless connections. In simulated networks, a file got three to eleven times as much
- **The graphics card you choose also encodes your shared screen,** and if you haven't chosen one, the strongest does while your computer is plugged in. On laptops with an NVIDIA card, Windows always used the small one in the processor
- Pressing a picture that's still loading no longer sets its progress back. It opens as soon as it's here
- A shared screen no longer grows and shrinks by a pixel while you watch
- **Clear everything** clears everything, and chats with nothing in them no longer appear in Storage
- **Hints come in a bubble that grows out of the button you're pointing at.** The line runs along it and dips down to the button. After the first one, the next ones don't make you wait
- **The dots that wait on the line tell you what they are:** point at one to read the message and when you wrote it, or press it to go there
- Code with long lines has its copy button again, and it stays in sight while you scroll
- The wind is back for noise removal, and the headphones are next to the microphone

## 1.0.1 (2026-12-30)

Fixes and improvements from the first day.

- **You're no longer in your own list of people.** After its first restart, version 1.0.0 took you for one of your friends, and you could even call yourself. If you did, that chat goes away, unless you wrote something in it
- **The button for noise removal is the right way round:** crossed out means off, like the microphone next to it. It shows a broom now instead of the wind
- **Start with the computer** is easier to find: on the first screen, where you enter your name, in the menu of the icon next to the clock, and at the top of **Settings → Desktop**
- **Double-click the paper clip** to go straight to choosing files. One press still opens the menu
- **LANlah checks for updates by itself now,** at every start and once a day. If there's a new version, a popup shows what's new in it, with **Update**, **Not now** and **Skip this version**. On Windows, that's all you have to press: **Update** downloads it and checks that it's genuine, then LANlah closes, replaces its files and comes back as the new version. You can switch the check off in **Settings → About**
- The title of the window shows your version, and the newer one if there is one
- **When someone in your call starts sharing,** you hear a sound, and a gust blows the colour of the line into their letter. It stays that way as long as they share
- **Settings open like a sail:** the line sweeps up from the button you've pressed and pulls the page with it
- Calls in groups have an icon of their own: two phones. When everyone has left, the chat says how long the call was, as it already did for calls between two people
- **Buttons look like buttons:** agree and disagree in votes, raised hands, declining a call, connecting friends, buttons of plugins and more were only grey words. What you voted for is filled in now
- The red button for leaving a call shows a crossed-out phone again
- The line below the open chat comes in from the edge of the window, and during a call it has no patches anymore. Whatever you unfold in the list no longer covers a part of it

## 1.0.0 (2026-12-30)

The final release: polished from the first screen to the last.

- **Talk to friends in another network,** through someone who is in both. One friend is on Radmin VPN, another on NetBird, and you're in both? Then they can call each other and share screens and files through your computer. LANlah asks you first, once for everyone who's waiting, and only until you tell it not to ask again. You can't hear or read what they send
- **Slow mode for groups.** Choose how long everyone has to wait between two messages, from 5 seconds to an hour. A timer shows when you can write again, and what you've written is sent by itself as soon as the time is up
- **Names of everyone in your groups,** even if you've never been connected to them. Friends pass names on, and because everyone signs their own, nobody can change one on the way. Until now, you only saw a code
- **Groups and people are two separate parts of the list,** and you can fold up either of them. Online, away and do not disturb have their own colours
- **A way back to the start screen:** press the house at the top, or Esc
- **Everything that comes and goes moves now,** so you see where it comes from and where it went: options that appear with a switch, the details of a file, folders in an archive, search results, chats, and people who join a call
- **A black background** for OLED screens, in **Settings → Look**. By day, it's white
- Press anywhere on the row of a setting to switch it, not just on the small switch at its end
- **Shared screens stay sharp on restless connections.** On Wi-Fi, mobile networks or a VPN, every packet can take a different time. LANlah took that for a traffic jam and sent less and less. In simulated networks like that, a shared screen gets 4 times as much now, a file 5 times as much, and voices are still on time
- **On Linux, the graphics card takes care of games and films now,** both when you share your screen and when you watch someone else's. It uses Vulkan Video, which current drivers from NVIDIA, AMD and Intel support. That leaves the processor to the game
- **A friend on Linux no longer slows your game down.** As soon as one of them watched, the processor of whoever was sharing had to do all the work, because Linux could only play AV1. Now the graphics card does it for everyone
- Files you can download and screens you can watch are hard to miss now
- Short notes, such as "Saved", appear below the line and don't cover your messages anymore
- Lists fade where they go on, instead of cutting a row in half
- Leaving a call has a red button of its own, so nobody takes it for a switch anymore
- The dot that shows a message on its way waits a moment and takes its time, so you can see it
- When several people changed the rights in a group at the same moment, two members could end up seeing different rights. That can't happen anymore
- If someone tried to delete a message just as they lost the right to do that, it could be missing for good for friends who came back later. Now everyone gets it
- When two people react to a message at the same moment, everyone sees them in the same order
- On Linux, a damaged message from another program can't cut LANlah off from the desktop anymore ([RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740))

## 0.9.0 (2026-12-30)

Easier to set up, easier to read, and better on real connections.

- **Find people over NetBird by itself,** without typing an address, just like over Tailscale. LANlah asks the NetBird app which computers are in the network
- On a Mac, LANlah recognises Tailscale now, so it finds people there by itself too
- **Plainer words everywhere in the app,** in English and Arabic. About 500 texts have been rewritten, and some settings have new names: "Showing" is now "Screen sharing", and "Keys" is now "Shortcuts"
- **What's new in every version,** in a popup you can scroll through, even without internet: **Settings → About → What's new**. After an update, LANlah offers to show it once
- **Check now** in **Settings → About** looks for a newer version right away. If there is one, you can read what's new in it before you download it
- **A setup wizard for the MSI package,** in English and Arabic. You choose the folder, the shortcuts, and whether LANlah is allowed in Windows Firewall. Updates keep your choices, and you can change them later in the Windows settings
- **Uninstalling asks whether to delete your data,** no matter how you installed LANlah. LANlah also clears what Windows has noted about it in the registry
- **The buttons in a call show what's on and off** right now, instead of what pressing them would do, and so does the menu of the icon next to the clock. You also hear a short sound when you switch something. One setting turns these sounds off
- **Screens and files are up to five times as fast on restless connections,** for example over Wi-Fi and a VPN. LANlah used to take every short pause of such a network for a traffic jam and slowed down
- In texts that mix Arabic and English, a word at the end of a line is no longer cut off
- The number pad types digits again while Num Lock is on. It used to move the cursor
- Cancelling a paused download no longer leaves a large `.part` file behind
- Volume sliders show the right pointer
- Long names of settings pages, for example in a language from a plugin, get a little smaller instead of being cut off

## 0.8.0 (2026-12-29)

Plugins, roles and permissions.

- **Plugins.** Add what LANlah doesn't have: dice, games, shared to-do lists, reminders, voice effects or another way to remove noise. Each plugin runs in a sandbox and asks for every permission it wants, and for messages you can even choose the chats it may see
- **A place to find and share them,** in **Settings → Plugins** and on [the website](https://alyaqdhans.github.io/LANlah/plugins/). GitHub builds every plugin in the list from its public source, tries it out and gives it a safety score from 0 to 10, with a reason for each point. LANlah tells you when there's a new version and stops plugins that turn out to be harmful. It only downloads the list if you allow it, and people nearby can pass it on, so this works without internet, too
- **Write your own** in Rust, JavaScript, Python, Go or anything else that compiles to WebAssembly. `lanlah plugin new` gives you a working project to start from
- **Your own colours, fonts, sounds and languages,** without writing any code. LANlah makes sure that everything stays readable, and `lanlah plugin words` creates a file with every text that needs translating
- **Roles and permissions in groups.** Decide who can write, talk, share a screen, add people and more. There are 22 permissions, for a role or for one person, for good, for an hour, or until the voice chat ends. No server is needed: every decision is signed, and every LANlah applies the same rules
- **Classes.** One person teaches, everyone else listens and watches. If you'd like to say something, raise your hand, and the teacher lets you speak with one click. There are also announcement groups, and groups where everyone is equal and nobody can be removed without a vote
- **Votes about people.** A group can require a vote before someone is added, removed or given other permissions. If its owner has been away for a month, the group can vote for a new one
- **Remove someone for a while:** for an hour, a day, a week or for good
- **Limits for each role:** how long to wait between two messages, and how large files can be
- **Use LANlah from the command line,** from scripts or bots, for example `lanlah send Maya "On my way"`. It's off until you turn it on, and every program has to ask you first
- **`@everyone`** notifies the whole group, even people who only want to hear about messages for them. You decide who may use it
- `.lanlah` files and `lanlah:` links open in LANlah, and the Windows setup can add `lanlah` to your command line
- On Linux with Wayland, you can now drag files into the window
- Someone you unblock is back online right away. That used to take up to five minutes
- In Arabic, a word after "and" keeps its style. Bold, italics, code and links used to get lost there
- The scroll bar next to a list leaves room for the line that passes it
- The user guide, the README and the website have been rewritten in plain language, in English and Arabic

## 0.7.1 (2026-12-28)

The app comes to life.

- **An opening animation.** When LANlah starts, one line draws the whole window, beginning at your name. It takes a second and a half, but you can use everything right away, and any key or click skips it. You can turn it off in **Settings → Look**
- **Colours fade over** when you pick another theme, background or line colour, or when your system switches between day and night
- **Menus and dialogs roll back** into the line they came from, instead of just disappearing
- **Nothing covers what you're reading anymore.** The button that takes you to the newest message sits below the line now, and in a narrow window the call buttons no longer cover the people in the call
- When someone joins a call, the others move over to make room
- The line colours have names now
- In a low window, the cursor stays visible in a long text
- Some pictures with unusual colour tables now show the right colours
- **[The website](https://alyaqdhans.github.io/LANlah/)** shows in a short film what happens on the line

## 0.7.0 (2026-12-28)

More people at once, and shared screens that hold up on slow connections.

- **Everyone watching helps.** If too many people watch for one connection, they pass the picture on to each other in small pieces, within a tenth of a second. The person sharing only uploads it about once. With 10 people who can each upload 20 Mbit/s, everyone gets 11 Mbit/s instead of 1.6. It only happens when it's needed, never within the same building, and you can turn it off
- **Far less data for calm pictures.** While someone types, a shared screen uses about 0.1 Mbit/s, where it used up to 3 before
- **One bad connection doesn't spoil it for the others.** If something gets lost on the way to one person, they get a small repair instead of everyone getting a complete new picture. And someone with a slower connection gets fewer pictures per second, while the others keep full speed
- **Quick or clear.** While people are talking, you see everything right away. If nobody is talking and the connection is bad, the picture arrives up to two seconds late, but it doesn't freeze. This happens automatically, and you can also choose yourself
- **Slides and text are sharp right away,** instead of after half a second
- **Slow connections get a picture that moves.** With 0.3 Mbit/s, the first picture appears after 1 to 2 seconds instead of 6, and then 20 to 30 follow every second. Games run smoothly at 3 Mbit/s
- **Games no longer get in the way.** Voice and shared screens stay smooth while a game keeps your processor busy
- Shared screens no longer freeze when their size changes, and no longer switch back and forth between two sizes
- **Only take what you need from a folder.** Look inside before you download anything, search it, and pick single files or folders. The list stays fast even with a million files
- **Leave without a trace.** **Settings → Storage** can delete everything LANlah has stored on your computer, and the Windows setup asks about it when you uninstall. `lanlah --remove-data` does the same in scripts
- **Your own files in the download folder stay untouched.** If a file with the same name arrives, the new one gets a number
- **Opens faster.** The window is there after a tenth of a second instead of two thirds. LANlah also no longer wakes the large graphics card of a laptop, which saves battery
- **[A website](https://alyaqdhans.github.io/LANlah/)** with the right download for your computer and the whole guide, in English and Arabic
- **Faster encoding.** The graphics card of a laptop now takes 8 to 13 ms per picture instead of 20 to 40
- **Voice arrives sooner** next to shared screens and files, because LANlah measures how much your connection can send
- See who passes on how much, and who your picture comes from
- Sound and picture of a shared screen stay in sync
- **Deleted means deleted.** If a message was edited and then deleted while someone was away, the edited text could stay on their disk without anyone seeing it. Now it's deleted there too, including what older versions left behind
- Parts of a message no longer get lost when a table row has too many cells, or when code starts right after its opening marks
- If a file is gone for a moment, for example because its drive was unplugged, everyone waiting for it gets it as soon as it's back
- If another program already uses LANlah's port, LANlah takes the next one. On Windows and macOS it didn't always notice, and then nobody could reach you
- **Settings → Network** can limit everything you upload, except for voice
- Choose whether the processor or the graphics card encodes your shared screen
- People with versions before 0.7 can still take part. They get the picture straight from the person sharing

## 0.6.0 (2026-12-27)

At home on every desktop.

- **LANlah keeps running when you close the window,** with messages, calls and files. An icon next to the clock, or in the menu bar on a Mac, shows when there's something new. If you'd rather quit, one setting changes that
- **Notifications from your system** for messages, calls and more. You decide how much they show, and every conversation can have its own setting. Where the system allows it, you can reply right there
- **Shortcuts that work in any program,** even during a game: push to talk, mute, stop hearing everyone, remove noise, answer and hang up. Use any key or mouse button
- **Background noise is gone:** keyboards, fans, dogs, traffic. A small neural network removes it on your own computer. A button next to the microphone turns it off, for example when you play music
- **Voice for weak connections.** People with a slow connection get a lighter version that arrives on time, and everyone else keeps full quality
- **See all the details, if you want to.** Small arrows open technical details about messages, voice, shared screens, votes and LANlah itself. They're closed at first, and one setting opens them all
- **Move to another computer** with one file, protected by a password: your ID, settings, people, groups and messages. It's also a backup
- **Save a conversation** as a web page, Markdown or JSON, with its pictures and small files
- **Shared screens you can't see use no data.** While the window is hidden, you only get the sound, and the picture is back as soon as you look
- **Hear about new versions.** LANlah tells you when someone around you has a newer one. It can also ask GitHub once a day, if you allow it
- LANlah can start with your computer, with or without its window
- Title bars, menus and icons follow your theme
- You can do everything with the keyboard, and find emoji by name in English and Arabic
- On Windows, updating no longer needs a restart. LANlah closes and comes back as it was
- Voice stays on time even on very slow connections: with 0.45 Mbit/s it takes about 95 ms next to a shared screen, instead of up to 320
- A file that nobody has anymore says that it's waiting, and long quotes show that there's more

## 0.5.0 (2026-12-26)

Files, pictures, and wrong clocks.

- **Send files and folders of any size.** Drop them into the window or press the paper clip. Every part is checked, and after an interruption or a restart the download continues where it stopped
- **Downloads from several people at once.** Whoever already has a part passes it on, so a file for the whole group often leaves your computer only once. Voice and shared screens still go first
- **See exactly what's happening.** The small arrow next to a file shows who has which parts, what's being sent to whom, and how fast
- **Small files belong to everyone in a conversation.** They download by themselves, and people who come back later get them from anyone who has them. LANlah uses up to 5 GB for them, and deletes the ones nobody has opened for the longest time first
- **Large files are only sent once,** to the people who are online. Everyone else sees that there was something and can ask for it
- **Pictures appear in the conversation,** animated ones too. Press one to see it in full size, zoom with the mouse wheel and browse with the arrow keys
- Paste pictures straight from the clipboard, without losing quality
- Groups can vote on how much space small files get, and from which size on a file counts as large
- A settings page for all of this
- **A wrong clock no longer messes up a conversation.** LANlah compares your clock with everyone else's, tells you if yours is wrong, and shows the right times
- On a very busy computer, left and right no longer swap places in the sound of a shared screen
- People with older versions can still take part, but they don't see files. LANlah tells you who that is
- Your history is converted when you first start this version. Versions before 0.5 can't open it afterwards

## 0.4.0 (2026-12-26)

Groups you can rely on.

- **A message chain that nobody can change.** Everyone signs what they write, and each message names the ones before it. So nobody can change, remove or add anything without the others noticing, not even the author. The details of a conversation show the chain, a code that two people can compare, and a check of every signature
- **Catching up.** When you come back, you get what you missed from several people at once. The line shows how far it is, and the conversation opens at the first new message
- **Messages are kept for a year,** pinned ones for longer. You can choose anything from a month to forever, for everything or for one conversation. A clock that's wrong for a while doesn't cost you any messages
- **Groups vote.** Anyone can propose how long the group keeps messages. If more than half agree within three days, it counts
- See what a message said before it was edited
- What's deleted is really gone from the disk, and what's kept uses about a third of the space
- A settings page that shows how much space everything uses, and lets you clear one conversation or all of them
- A group you've cleared stays in the list
- While you're reading older messages, new ones no longer move the page
- The button that takes you to the newest message is back in the middle of long conversations
- In Arabic, the large number of a connection is now on the right side
- People with older versions can still take part, but they don't see votes
- Your history is converted when you first start this version. Versions before 0.4 can't open it afterwards

## 0.3.1 (2026-12-26)

Connections and Markdown.

- **See live how good the connections are** to everyone in a call. Press one for the last five minutes, the average, lost packets, the data rate, and what it all means
- **Full Markdown:** headings, nested lists, tasks, tables, quotes, links, and code with colours and a copy button
- **Text looks right while you type it.** **Aa** next to it opens buttons for all formatting, and there are shortcuts such as Ctrl+B
- Lists continue by themselves, Tab indents and moves through table cells, and pasting an address over a word makes it a link
- More room for long texts, with a preview: press the arrows next to the formatting buttons, or Ctrl+Shift+E
- Inside code, Enter starts a new line instead of sending
- Messages made to freeze other people's LANlah, for example with thousands of asterisks, no longer work

## 0.3.0 (2026-12-26)

Share your screen.

- **Share a screen or a window, with its sound.** Several people in a call can share at the same time
- **Text stays sharp, and games stay smooth.** LANlah notices what you share and uses the newest video format that everyone watching supports (AV1, HEVC or H.264)
- **Everyone gets as much as their connection can handle.** Voice always goes first
- The shared screen hangs from the line like a projection screen. Pull the rod to make it larger, or push it up to stop watching. It can also fill the screen or have a window of its own that stays on top of a game
- Set the volume of a shared screen just for yourself, and see in numbers how well it arrives
- You choose what to share the way your system does it: a list with previews on Windows and X11, the desktop's own dialog on Wayland, and the system's window on macOS 14 and later
- A settings page for the quality
- Voice arrives on time even when several people use the same Wi-Fi, or when a connection suddenly gets slower
- **LANlah is now under the GNU GPL, version 3 or later.** If you pass it on, you have to pass on the source code too, so it stays open for good. Older versions keep the MIT licence
- The licences of everything inside LANlah are included, see the settings
- For contributors: building now needs NASM and Perl

## 0.2.1 (2026-12-25)

More ways to install.

- An RPM package for Fedora, Red Hat Enterprise Linux 10, openSUSE and similar systems, for x86-64 and ARM
- An MSI package for Windows that installs LANlah for everyone on a computer, for administrators

## 0.2.0 (2026-12-25)

Talk to each other.

- **Every group has a voice chat** that you can join and leave whenever you like. You can also call a single person
- People in a call stand on the line, and it swings below whoever is talking
- Echo and noise are removed, and quiet voices get louder. You can turn each of these off
- Choose when others hear you: when you talk, while you hold a key, or always. The key also works during a game (Windows and macOS)
- **Voice stays on time, no matter what else uses the connection.** LANlah keeps the queues in the network short instead of filling them, and covers up lost packets
- Set the volume for each person, and see in numbers how well they arrive
- Switch microphone and speakers during a call. If you unplug one, LANlah uses the next one right away
- Missed calls show up in the conversation
- A settings page for all of this
- Light enough to run next to a game: in a call with four people, LANlah uses about 6 % of a single processor core, and half of that in the background
- For contributors: building now needs CMake, and `libasound2-dev` on Debian and Ubuntu

## 0.1.0 (2026-12-25)

The first release. LANlah finds everyone on your network and lets you chat, without a server and without an account.

- People show up by themselves, on local networks and on virtual ones such as Radmin VPN, Tailscale and ZeroTier
- Groups and private chats with replies, reactions, editing, deleting, pinned messages, search, read receipts and formatting
- Messages to people who are offline are delivered as soon as you're both online. In groups, the other members pass on what someone missed
- Every connection is encrypted, and everyone proves who they are
- One line leads from the person you've chosen to the place where you write
- Arabic and English, light and dark, with several backgrounds and colours
- Settings for the look, chat, network and graphics, with a list of all graphics cards
- For Windows, macOS and Linux
