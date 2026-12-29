# Changes

Every version of LANlah and what is new in it. Version numbers follow [Semantic Versioning](https://semver.org).

## Unreleased

- **Find people over NetBird by itself,** without typing an address, just like over Tailscale. LANlah asks the NetBird app which computers are in the network
- On a Mac, LANlah recognises Tailscale now, so it finds people there by itself too
- **Plainer words everywhere in the app,** in English and Arabic. About 500 texts have been rewritten, and some settings have new names: "Showing" is now "Screen sharing", and "Keys" is now "Shortcuts"
- **A setup wizard for the MSI package,** in English and Arabic. You choose the folder, the shortcuts, and whether LANlah is allowed in Windows Firewall. Updates keep your choices, and you can change them later in the Windows settings
- **Uninstalling asks whether to delete your data,** no matter how you installed LANlah. Nothing stays behind in the registry anymore, not even what Windows remembers by itself
- Long names of settings pages, for example in a language from a plugin, get a little smaller instead of being cut off

## 0.8.0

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
- **@everybody** notifies the whole group, even people who only want to hear about messages for them. You decide who may use it
- `.lanlah` files and `lanlah:` links open in LANlah, and the Windows setup can add `lanlah` to your command line
- On Linux with Wayland, you can now drag files into the window
- Someone you unblock is back online right away. That used to take up to five minutes
- In Arabic, a word after "and" keeps its style. Bold, italics, code and links used to get lost there
- The scroll bar next to a list leaves room for the line that passes it
- The user guide, the README and the website have been rewritten in plain language, in English and Arabic

## 0.7.1

Movement that says something.

- **One line draws the window.** When LANlah starts, there is nothing but you. Then one line is written from your name through the window, and everything comes out of it: whoever is there rises, and what hangs below it comes down. That takes a second and a half, but nobody has to wait for it. Everything works from the first moment, and a key or a press ends it. A switch in **Settings, Look** turns it off
- **Colours change while you watch.** Another theme, background or line fades in, and a moment later the new colour climbs up the line. The same happens when your system changes between day and night
- **Whatever closes goes somewhere.** Menus and dialogs are rolled up into the line they came from, short notes go back into theirs, and the page that asks for your name sinks into its line once it has one. Before, they were gone at once. The place where you write grows with every line, and the conversation glides out of its way
- **Nothing covers what you read.** The way back to the newest message hangs below the line now, instead of lying on the conversation. In a narrow window, the buttons of a call do not stand on the people in it any more, and the last rows of the details end above the line
- Whoever comes steps onto the line, and the others move together to make room
- The colour of the line has a name that one can read, and the one that is chosen swells
- In a low window, the cursor stays in sight in a long text. It used to end up below the line
- The colours of some pictures are right now, for instance those with a table of their own for each of the three
- **[The website](https://alyaqdhans.github.io/LANlah/)** shows on its first page what happens on the line, in a film of four parts that can be pressed and stopped. Answers are let down and belong to their questions at first sight, the line rises over the search instead of getting a second one, and phones get pictures that can be read there

## 0.7.0

More people at once.

- **Everybody who watches helps.** When too many people watch a show for one connection, they pass it on to each other in pieces, like a torrent, but within a tenth of a second. Whoever shows it only sends it about once. With 10 people who can send 20 Mbit/s each, everybody gets 11 Mbit/s instead of 1.6, and with 20 people 10 instead of 0.8. It happens by itself when it is needed, never in the same building, and a switch keeps your connection out of it
- **Calm scenes take a tenth.** LANlah stops where nobody can tell the difference any more. Somebody who types takes about 0.1 Mbit/s and a landscape that moves 0.3, where it was up to 3 before
- **Nobody spoils a show for the others.** When something does not arrive at somebody, the show goes on from an older picture that they still have. That takes 24 kB instead of 137 in a wild scene, and next to nothing while somebody types. Before, everybody had to get a complete new picture then, and when a laptop fell asleep, they got one twice a second
- **Somebody with a slower connection does not slow the others down.** They get a little fewer pictures, which are just as sharp, instead of everybody getting less. With 10 Mbit/s next to a fast connection, one gets 9.8 Mbit/s and the other 8.8, where both had 7.2 before. The details of a show say how many pictures are left out, and for whom
- **Quick or clear.** While people talk, a show is seen at once. If nobody says anything and the connection is bad, it comes up to two seconds later, but nothing stands still any more: with 5 Mbit/s in a restless wireless network, a show used to stop 100 times a minute, and now it does once. That happens by itself, sound and voice stay with the pictures, and everybody who watches can choose something else. Whoever shows something can recommend what fits
- **A new page is sharp at once.** The next slide used to be blurred for more than half a second. Now it can be read as soon as it is there, and in films, the first picture after a cut is sharper as well
- **Slow connections get a show that flows.** On a line with 0.3 Mbit/s, a full page of text used to begin again and again, for up to 6 seconds before anything could be seen. Now, something is there after 1 to 2 seconds, and then it moves 20 to 30 times a second. Even with 0.1 Mbit/s, where nothing at all arrived before, there is a new picture nearly every second. Files use more of such a line as well: with 1 Mbit/s, one gets 0.8 where it got 0.6, and a voice next to it is there after 55 ms instead of 96
- **Games and films flow on weak connections.** LANlah decides for every single picture how large it may be, where the graphics adapter used to do that. So a wild scene has 30 pictures a second with 720 lines at 3 Mbit/s, and comes at most a tenth of a second late. Nothing begins anew any more whenever the connection gets better or worse
- **Games do not get in the way any more.** While something else kept the whole processor busy, voices came a third of a second late and in pieces, and a show dropped to nine pictures a second. Now both are as good as on a computer that has nothing else to do
- **A show goes on while it changes.** When it got smaller or larger, it used to stand still for a quarter of a second, and for up to two seconds next to a game that needs the whole computer. Now the old size goes on until the new one is ready
- **Films and calm games stay large on weak connections.** A show gets smaller only when what it shows really needs more than there is. Before, everything was treated like the wildest game
- A file next to a show that people hand to each other does not stand still for seconds any more
- **Take only what you need from a folder.** Look inside before anything is downloaded, search in it, choose single files or whole folders, and see how large they are altogether. More can come later. The list stays quick, also with a million files in it
- **Leave without a trace.** **Settings, Storage** can remove everything that LANlah has kept on your computer, and the setup for Windows asks whether it should. Your downloads stay, and nobody has to restart anything. `lanlah --remove-data` does the same for scripts
- **Files that you put into a folder stay yours.** When one with the same name arrives, yours gets a number
- **Open at once.** The window is there after a tenth of a second, where it took two thirds of one. On a laptop with two graphics cards it is as quick when you bring it back with the icon next to the clock, which took almost a second. LANlah does not wake the large card any more only to leave it alone, and that saves battery as well
- **[A website](https://alyaqdhans.github.io/LANlah/)** that says what LANlah is, has the right download for your computer, and the whole guide with a search. In English and Arabic, and so is the guide itself now
- **Shows are quicker.** The graphics adapter of a laptop encodes a picture in 8 to 13 ms, where it took 20 to 40
- A screen that is connected to a second graphics card is encoded by the first one if that card refuses to do it. That used to be left to the processor
- **Voices stay quicker** next to everything else. LANlah measures how much your connection can send, and shows and files share it at one pace
- See who passes on how much of a show, and from whom your pictures come
- The sound of a show waits for its pictures, so that you hear what you see
- On a connection that is just between two sizes, a show does not go back and forth between them every few seconds any more, and it finds the right size sooner when it begins
- **Deleted is deleted.** When a message was changed and then deleted, somebody who was away in the meantime could end up with the changed text on their disk. Nobody was able to see it, but it stayed there. Now it goes there as well, and so does whatever older versions have left behind
- Nothing of a message gets lost any more when a row of a table has a cell too many, or when some code begins right behind its first signs
- When a file is gone for a moment, for instance because its disk was unplugged, everybody who waits for it gets it as soon as it is back. That used to take up to half a minute, and in rare cases it never came
- If another program already uses the port of LANlah, it takes the next one. On Windows and macOS, it did not always notice that, and then nobody was able to reach you
- A limit for everything that leaves your computer, except for voices, in **Settings, Network**
- Decide who encodes what you show, the processor or the graphics adapter, in **Settings, Showing**
- Versions before 0.7 still take part. They get their pictures straight from whoever shows them

## 0.6.0

At home on every desktop, quieter, and open about everything it does.

- **Everything goes on when you close the window:** messages, calls, voices and files. An icon next to the clock, or in the menu bar of macOS, says whether there is something new, opens the window again, and has a menu for whatever you need without it. If you would rather quit, one setting changes that
- **Notifications of your system** for messages, calls and everything else, with an answer right there where the system has room for one. You decide how much they show, and every conversation can have a choice of its own
- **Keys that work whatever is in front,** also during a game: talk, switch the microphone or everything off, remove noise, answer and hang up. Take any key or mouse button. On Wayland, the desktop listens to them, which GNOME and KDE can do
- **Every noise around your voice is gone:** keyboards, fans, dogs, traffic. A small neural network on your own computer does that, and nothing leaves it. A button next to the microphone switches it off, for instance to play music. This is on for everybody who has never chosen anything else
- **Voices for weak connections.** Whoever has one gets a lighter voice, or a very light one, and it arrives in time. Everybody else still gets the full quality, and as soon as there is room again, so does everybody. The sound of shows does the same
- **Everything can be known, and nothing has to be.** Small arrows open the details of a message and of the way it has taken, of voices, shows and votes, of what arrives after an absence, and of what LANlah itself takes from your computer. They are closed, unless a setting opens all of them
- **Take everything along to another computer,** in a file that only opens with a password: your ID, settings, people, groups and messages. It is a backup as well, and programs that know the format of [age](https://age-encryption.org) can open it without LANlah
- **Save a conversation** as a web page, as Markdown or as JSON, with its pictures and small files next to it. Right-click it in the list
- **Hidden shows cost nothing.** While nobody can see your window, only the sound of what others show arrives, and the pictures are there again as soon as you look
- **Know about new versions.** LANlah says so when somebody around you has a newer one. It can also ask GitHub once a day, but only if you allow that
- Start together with the computer, also without the window. The window opens where it was, and starting LANlah again brings it to the front
- Title bars, menus and icons follow your theme and the colour of the line, and the theme of the system on all desktops
- Everything can be done with the keyboard, and emoji can be found by their names in English and Arabic
- On Windows, an update or an uninstall ends a LANlah that runs, so nobody has to restart the computer. After an update it comes back as it was
- A voice stays on time next to a show even on very slow connections. With 0.45 Mbit/s, it takes about 95 ms where it took up to 320 ms before
- A file that nobody has any more says that it waits, and long quotes show that there is more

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
