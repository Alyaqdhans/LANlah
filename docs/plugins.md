# Plugins for LANlah

Whatever LANlah does not do, a plugin can add: buttons, commands, panels, games in a conversation, other ways to remove noise, colours, fonts, sounds and languages. A plugin is one file that ends in `.lanlah`. It is the same for Windows, macOS and Linux, runs in a closed box, and only gets what the user allows.

This is about writing one. How to use them is in the [guide](guide.md#plugins).

- [Your first plugin](#your-first-plugin)
- [What plugin.toml says](#what-plugintoml-says)
- [What it does](#what-it-does)
- [What it shows](#what-it-shows)
- [Messages of a new kind](#messages-of-a-new-kind)
- [Voices](#voices)
- [Messages on their way](#messages-on-their-way)
- [What the user has to allow](#what-the-user-has-to-allow)
- [Every single call](#every-single-call)
- [Looks without code](#looks-without-code)
- [Trying it](#trying-it)
- [Share it](#share-it)
- [What holds it back](#what-holds-it-back)
- [For other programs](#for-other-programs)

## Your first plugin

One command starts a plugin that works already, in the language of your choice:

```sh
lanlah plugin new rust dice
cd dice
lanlah plugin build .     # makes the code and packs it into dice-0.1.0.lanlah
lanlah plugin try .       # lets it do everything that it can, without a window
```

Then open **Settings → Plugins → Follow a folder** in LANlah and choose the folder. From now on, the plugin starts again whenever you have built it. Its details show what it writes down.

| Language | What you need | Size | Ready after |
|---|---|---|---|
| `rust` | [Rust](https://rustup.rs) and `rustup target add wasm32-wasip2` | 34 KB | 0.06 s |
| `go` | [Go](https://go.dev) 1.27 and [componentize-go](https://github.com/bytecodealliance/componentize-go/releases), with `chmod +x` on Linux and macOS | 0.8 MB | 0.5 s |
| `javascript` | [Node.js](https://nodejs.org) 22, also for TypeScript | 4.2 MB | 2.7 s |
| `python` | [Python](https://www.python.org) 3.10 and `pip install -r requirements.txt` | 5.9 MB | 2.3 s |
| `look` | Nothing. For colours, fonts, sounds and languages | 2 KB | at once |

Sizes and times are those of the plugins that this command makes, measured on a laptop the first time that they start. LANlah compiles them for the processor then and keeps the result.

**Any other language** works as well, as long as it can make a [WebAssembly component](https://component-model.bytecodealliance.org) for WASI 0.2. The whole interface is described in [WIT](https://github.com/Alyaqdhans/LANlah/tree/main/crates/lanlah-plugins/wit), with a sentence about every single thing in it, and most languages make their own code out of that.

**Examples** are in [`plugins`](https://github.com/Alyaqdhans/LANlah/tree/main/plugins): Dice and Four in a row send cards, List has a panel and cards that everybody ticks, Reminder uses the clock, Shortcuts changes what you send, Noise lab and Voices work on your voice, and Shore and Easy to read need no code.

This is a whole plugin in Rust. It answers to `/roll`:

```rust
use lanlah_plugin::*;

struct Dice;

impl Plugin for Dice {
    fn start() -> Result<Self, String> {
        Ok(Self)
    }

    fn act(&mut self, deed: Deed) {
        if let (Some(chat), "roll") = (deed.chat(), deed.name.as_str()) {
            let number = random(6) + 1;
            complain(messages::send(chat, &format!("🎲 {number}"), None));
        }
    }
}

export!(Dice);
```

## What plugin.toml says

Everything that a plugin adds and everything that it needs stands in `plugin.toml`, next to the code. LANlah shows it to the user before anything runs.

```toml
id = "dice"                       # small letters, digits and hyphens, up to 40
version = "1.0.0"
interface = "0.8"
name = { en = "Dice", ar = "نرد" }
about = { en = "Rolls dice for everybody to see.", ar = "ارمِ النرد أمام الجميع." }
icon = "dices"
author = "Your name"
license = "MIT"
source = "https://github.com/you/dice"

[build]
run = "cargo build --release --target wasm32-wasip2"
code = "target/wasm32-wasip2/release/dice.wasm"

[needs]
write = { en = "To show everybody what you have rolled", ar = "لعرض ما رميته على الجميع" }

[[command]]
name = "roll"
about = { en = "Rolls dice", ar = "رمي النرد" }
takes = "2d6"
```

Everything that people read can be written in several languages, by their codes. English has to be there, and takes the place of whatever is missing.

| Key | What it is for |
|---|---|
| `id`, `version`, `interface` | Its name for LANlah, three numbers, and the version of the interface that it was made for. That is `0.8` |
| `name`, `about` | What people call it, and what it is good for, in one or two sentences |
| `icon` | One of the icons of [Lucide](https://lucide.dev/icons/) by its name. LANlah has the 239 that are useful in a chat, and `lanlah plugin check` says whether yours is one of them |
| `author`, `license`, `source` | Who has made it, the licence as [SPDX](https://spdx.org/licenses/) writes it, and where everybody can read the code |
| `[[picture]]` | `file` and `about` of up to six pictures as PNG, JPEG, WebP or AVIF, for its page in [the public list](#share-it). The package does without them |
| `memory` | How many MiB it may have, up to 512. Without it, 64 |
| `[build]` | `run` makes the code, and `code` says where it is then. Without it, the code is `plugin.wasm` in the same folder |
| `[needs]` | Everything that [the user has to allow](#what-the-user-has-to-allow), each with the reason. Nobody allows something without knowing why |
| `web` | The servers that it talks to, such as `["api.example.org"]`. That needs `web` |
| `hears` | What it wants to [hear of](#what-it-does), such as `["messages", "voice"]` |
| `[[button]]` | `name`, `label`, `icon`, and `at` for the menu that it is in: `message`, `person`, `chat`, or `writing` for the one where the user writes |
| `[[command]]` | `name` is what stands behind the `/`, `about` says what it does, and `takes` shows an example of what can be written behind it |
| `[[key]]` | `name`, `label` and `usual`, for example `"Control+Shift+KeyD"`. Nothing listens to it until the user takes it |
| `[[panel]]`, `[page]` | `name`, `label` and `icon`. A panel opens when the plugin wants it to, and a page is part of the settings |
| `[[card]]` | `name` and `label` of a [new kind of messages](#messages-of-a-new-kind) |
| `[[noise]]`, `[[effect]]` | `name`, `label` and `about` of something that [works on voices](#voices) |
| `[[colours]]`, `[[fonts]]`, `[[sounds]]`, `[[language]]` | [Looks](#looks-without-code), which need no code |

There can be up to 32 of everything with two brackets. Whatever LANlah does not know is a mistake, and `lanlah plugin check` says which one.

## What it does

A plugin always exports `guest`, which has three functions:

- **`start`** is the beginning of everything: when the user adds the plugin, and at every start of LANlah. Whoever returns an error is not started, and the user sees why.
- **`act`** is there for the user. They have pressed a button or a key, have given a command, or have done something in a panel.
- **`hear`** is there for everything that happens by itself.

All of it happens one after the other, so nothing has to be locked.

**A deed** consists of its `name` from `plugin.toml`, of the `spot` where it happened, and of a `value`, which is what stands behind a command or was written into a field. The spot also says which conversation it is about, and which message or person. Nobody has to allow that, because the user has just pointed at it:

| Spot | Where that is |
|---|---|
| `chat` | A command, or a button where one writes or in the menu of a conversation |
| `message` | The menu of a message, with its conversation |
| `person` | The menu of somebody, with the conversation that was open |
| `panel` | A panel or a page, with its name and the conversation that was open |
| `key` | A key, with the conversation that was open |

**Events** come for whatever stands in `hears`, as long as the user has allowed what it needs:

| `hears` | Needs | Events |
|---|---|---|
| `messages` | `read` | `said`, `changed`, `deleted`, `writing` |
| `people` | `people` | `person`: somebody has come, has gone or has changed something about themselves |
| `chats` | `chats` | `chat`: a conversation is new or different. `turned`: the user looks at another one |
| `voice` | `voice` | `voice`: ask [`voice.now`](#every-single-call) what holds from now on |
| `shows` | `shows` | `shows`: ask `shows.all` |
| `files` | `files` | `arrived`: a file is here, with its message and position |
| `settings` | `settings` | `settings`: something was changed |

What was said more than two minutes ago is no event any more. It has only just arrived because somebody was away, and nobody should get ten answers from a bot at once.

`timer` is an event as well. It comes after `clock.after` and needs no word in `hears`.

## What it shows

A plugin says what is there, and LANlah draws it. So it looks like everything else, in both directions, light and dark, large and small, and people who use a screen reader have it as well. There is no way to draw something pixel by pixel, except for pictures.

`panels.draw` returns a view: a list of parts, and the numbers of those that stand below each other. LANlah asks for it when a panel or a page opens, after everything that the user does in there, and after `window.redraw`.

| Part | What it is | What comes back in `act` |
|---|---|---|
| `heading`, `text`, `markdown` | Words. A text can be quiet, loud, good or bad | |
| `button` | Something to press. One of them can be the main one | |
| `field` | A line to write on, also for something secret | What was written, once the user is done |
| `switch` | On or off, with a word about it | `true` or `false` |
| `choice` | One out of several | The first word of the pair |
| `tick` | Something to tick, and who has done so | `true` or `false` |
| `bar` | How far something is, from 0 to 1 | |
| `board` | Squares in columns, for games | The number of the square, from 0 |
| `table` | Rows of words below a head | |
| `picture` | PNG, JPEG, WebP, AVIF or JPEG XL, up to 1 MiB, and what it shows for whoever cannot see it | |
| `person`, `people` | Somebody with their letter, called as the user calls them. The plugin does not have to know anything about them | |
| `row`, `column` | Other parts next to each other or below each other | |
| `gap` | Some more room | |

In Rust, that is shorter:

```rust
fn draw(&mut self, _name: &str) -> Drawing {
    Drawing::new()
        .heading("Dice")
        .quiet("Everybody sees what you roll.")
        .row(|row| row.button("fewer", "−").button("more", "+"))
        .main_button("roll", "Roll")
}
```

A panel only opens right after the user has done something, because nothing should appear by itself while they are writing.

## Messages of a new kind

A card is a message that a plugin draws: a game, a list to tick, a poll. `messages.deal` sends one, with a text for everybody who does not have the plugin, and `cards.draw` draws it.

**A card never changes.** Whatever people do with it is a step. `cards.press` returns one when the user has pressed something, and LANlah sends it to everybody. It is signed like every message, and everybody gets all steps in the same order.

So whoever draws a card works out what holds now from the card and its steps, **and from nothing else**: not from the time, not from what the plugin remembers, not from chance. Otherwise people would not see the same. A step that makes no sense has to be left out, for example because it was not somebody's turn. Somebody else may have changed their plugin, after all.

This is how [Four in a row](https://github.com/Alyaqdhans/LANlah/tree/main/plugins/four) works: the card is empty, a step is the number of a column, and whoever answers first is the second player.

## Voices

Models that remove noise stand next to the one of LANlah in **Settings → Voice**, and effects below that. They export `noise` or `effects`, need `own-voice`, and get 480 samples at a time, which are 10 ms between -1 and 1. They return as many.

- That happens a hundred times a second while somebody talks. Whoever needs more than 4 ms on average is replaced by the model of LANlah, and the user sees why.
- They run in an instance of their own, next to everything else that the plugin does. All that they know of it is what stands in `keep`, and they can only read that while they are being made. After a change, call `voice.renew`.
- They cannot reach anything else. A model for noise has no way to pass a voice on.

[Noise lab](https://github.com/Alyaqdhans/LANlah/tree/main/plugins/noise-lab) brings RNNoise. On a laptop, it takes 0.14 ms for every 10 ms.

## Messages on their way

`filters.before-sending` sees what the user is about to send, and returns `pass`, `change` with another text, or `stop` with a reason. It needs `change-sent`. `filters.before-showing` can show messages of others in another way, for instance translated, and needs `change-shown`. Below such a message it says that a plugin has changed it.

There are 200 ms for that. After that, LANlah goes on without the plugin.

## What the user has to allow

Everything here stands in `[needs]` with a reason. The user sees both before the plugin is added, can allow each of them or not, and can change that at any time. So a call can always answer `not-allowed`, and a good plugin goes on without it.

| Need | What it allows | For some conversations only | For other programs |
|---|---|---|---|
| `people` | See who is there and what they call themselves | | yes |
| `chats` | See the conversations and who is in them | | yes |
| `groups` | Start and change groups, and add or remove people | | yes |
| `read` | Read messages | yes | yes |
| `write` | Write, change and delete messages as the user | yes | yes |
| `voice` | See who talks, join, leave and mute | | yes |
| `shows` | See and watch what others show, and end what the user shows | | yes |
| `files` | Read files that were sent, and send some | | yes |
| `notify` | Tell the user something while they do something else | | yes |
| `clipboard` | Put something onto the clipboard, but never read it | | yes |
| `settings` | See and change all settings | | yes |
| `web` | Talk to the servers in `web` | | |
| `change-sent` | Look at what the user is about to send, change it or stop it | yes | |
| `change-shown` | Change how messages of others look | yes | |
| `own-voice` | Work on the voice of the user | | |

Ask for as little as you can. What a plugin could do at worst decides how many [points](guide.md#how-safe-a-plugin-is) it gets for its safety, and reading messages together with `web` costs most of them.

## Every single call

All of them return a `fault` if something does not work: `not-allowed`, `unknown`, `wrong` or `failed`, the last two with a reason in English. What exactly goes in and comes out stands in [`types.wit`](https://github.com/Alyaqdhans/LANlah/blob/main/crates/lanlah-plugins/wit/types.wit).

People, conversations and messages are known by identifiers that never change. They are texts, and there is nothing to be read out of them.

### People

Needs `people`.

| Call | What it does |
|---|---|
| `people.me` | The user |
| `people.all` | Everybody whom the user has ever met |
| `people.get` | One of them, with `presence`, `last-seen`, `is-favorite` and `is-blocked` |
| `people.set-presence` | `online`, `idle`, `busy` or `offline`, which nobody else can tell from being away |

### Conversations

Looking at them needs `chats`, and changing them `groups`.

| Call | What it does |
|---|---|
| `chats.all` | All of them, the latest one first |
| `chats.get` | One of them. `rights` says what the user may do in there, such as `write`, `send-files`, `speak`, `show` or `plugins` |
| `chats.current` | The one that the user looks at |
| `chats.show` | Shows one in the window |
| `chats.with-person` | The private conversation with somebody |
| `chats.create` | Starts a group. The kinds are `friends`, `equals`, `class` and `news` |
| `chats.rename` | Gives it another name |
| `chats.add`, `chats.remove` | Brings people in, or removes somebody |
| `chats.leave` | Leaves it |
| `chats.mute` | Does not tell the user about anything in it any more, or does so again |

### Messages

Looking at them needs `read`, and everything else `write`.

| Call | What it does |
|---|---|
| `messages.before`, `messages.after` | Up to 200 messages before or behind a place, oldest first |
| `messages.get` | One of them |
| `messages.find` | Those that contain every word, the newest one first |
| `messages.send` | Writes something as the user, with Markdown, also as an answer |
| `messages.deal` | Sends a [card](#messages-of-a-new-kind) |
| `messages.add-step` | Does something with a card |
| `messages.edit`, `messages.delete` | Changes or removes something that the user has written |
| `messages.react` | Adds an emoji, or takes it back |
| `messages.pin` | Pins something, or not any more |
| `votes.open` | Everything that a group is voting on. Needs `read` |
| `votes.vote` | Agrees or disagrees. Needs `write` |

### Voices and shows

Need `voice` and `shows`.

| Call | What it does |
|---|---|
| `voice.now` | Where the user talks, whether they are muted, and who is calling |
| `voice.talkers` | Everybody who talks anywhere |
| `voice.join`, `voice.leave` | Joins the voice of a group or calls somebody, and leaves again |
| `voice.mute`, `voice.deafen` | Switches the microphone off, or everything that is heard |
| `voice.set-volume` | How loud somebody is for the user, from 0 to 200 |
| `voice.renew` | Prepares the models and effects of this plugin once more. Needs `own-voice` |
| `shows.all` | Everything that is shown at the moment |
| `shows.choose`, `shows.end` | Lets the user choose something to show, and ends that |
| `shows.watch`, `shows.leave` | Watches what somebody shows, or not any more |

### Files

Need `files`, and `read` or `write` for that conversation.

| Call | What it does |
|---|---|
| `files.find` | Whether something is `here`, `arriving` or `away` |
| `files.fetch` | Fetches it. There is an event as soon as it is here |
| `files.read` | Reads up to 1 MiB of it |
| `files.send` | Sends a file of up to 32 MiB |

### The window

| Call | What it does |
|---|---|
| `window.say` | Shows a short note, up to five in ten seconds |
| `window.notify` | Tells the user something while they do something else. Needs `notify` |
| `window.open`, `window.close` | Opens a panel right after the user has done something, and closes it |
| `window.redraw` | Draws everything once more, because something is different now |
| `window.insert` | Puts something into the place where the user writes |
| `window.copy` | Puts something onto the clipboard. Needs `clipboard` |
| `window.visit` | Opens a page in the browser, right after the user has pressed something. An address can carry something out, so this needs `web` and only reaches the servers in there |
| `window.language`, `window.is-dark` | `en`, `ar` or another language, and whether it is dark |
| `settings.names`, `settings.get`, `settings.set` | Every setting of LANlah, by names such as `appearance.theme`, as JSON. Needs `settings` |

### What belongs to the plugin

These need nothing, except for `web`.

| Call | What it does |
|---|---|
| `keep.get`, `keep.set`, `keep.remove`, `keep.keys` | Whatever it wants to know the next time, up to 10 MiB. The key is a text, and the value are bytes |
| `clock.now` | What time it is, even if the clock of the computer is wrong |
| `clock.offset` | How far the time of the user is from UTC, in minutes |
| `clock.after`, `clock.cancel` | Sends the event `timer` after some time, for up to 30 days. None of them survives the end of LANlah, so keep what has to happen and look at it in `start` |
| `web.fetch` | Asks one of the servers in `web` for something, only over HTTPS and never in the own network |
| `log.write` | Writes something down that the user can read in the details |

Everything else that languages expect from a system is there as well, as far as WASI 0.2 describes it: random numbers, the time, and what is printed goes to the log. There are no files, no arguments, no environment and no network.

## Looks without code

These are only files. `lanlah plugin new look mine` makes a folder with all of it, and LANlah checks them before anybody adds them.

**Colours** need three for the day and three for the night: what everything is written on, what it is written with, and the line. LANlah mixes all others from those, and whatever could not be read comes closer to black or white until it can be.

```toml
# looks/sand.toml, below [[colours]] with name, label and file
[light]
sheet = "#f0e9da"
ink = "#211c13"
line = "#0f6a70"
# raised, muted, good and bad if you like

[dark]
sheet = "#221d15"
ink = "#efe8d9"
line = "#74c3c0"
```

**Fonts** are `.ttf` or `.otf` files, with one file for each weight. `[[fonts]]` has lists of them: `text` for everything that is read, `display` for names and titles, and `code`. Letters that a font does not have come from the fonts of LANlah, so Arabic stays readable in a font that only knows Latin letters. Please mind the licence of a font.

**Sounds** are a folder with some of `join.wav`, `leave.wav`, `mute.wav`, `unmute.wav`, `deafen.wav`, `undeafen.wav`, `ring.wav`, `wait.wav` and `end.wav`, up to ten seconds each.

**A language** is one file with everything that LANlah says:

```sh
lanlah plugin words languages/fr.toml
```

makes it, with the English text above every line. Whatever is empty stays English, so a language can grow. `{a}`, `{b}` and `{c}` stand for names and numbers and have to stay. The same command adds what is new in the next version of LANlah. For numbers, there are as many forms as the language has, and the direction follows from its code.

## Trying it

`lanlah plugin try <folder or file>` starts a LANlah that is only imagined, with imagined people in it. The plugin gets everything that it asks for, and then every command, button and key is used once, everything that it draws is pressed, somebody writes something, its models work on two seconds of noise, and in the end a whole day passes at once. Nobody real gets what it sends.

```text
dice 1.0.0, 48 KB
ready    after 55 ms
worked   1 ms
memory   1115 KB
asked    clock.now 8, keep.get 1, keep.set 7, messages.deal 2, window.close 1, window.language 16, window.open 2
used     write
drew     cup with 6 parts, the card roll with 4 parts
did      opened the panel cup
did      sent a card, and for all others: 🎲 2d6: 5 + 5 = 10
```

If something is wrong, it says so and ends with an error, so this also works on a server that builds the plugin. `lanlah plugin try json` says the same as JSON. What it uses without saying so in `plugin.toml` stands there as well, and so does what it asks for without using it.

`lanlah plugin check <file>` says everything that there is to know about a finished one.

## Share it

**With people you know,** just send them the file. Whoever opens it sees that nobody has checked it.

**With everybody,** there is [a public list](https://github.com/Alyaqdhans/LANlah-plugins). LANlah shows it in **Settings → Plugins → Find more**, and it is [on the website](https://alyaqdhans.github.io/LANlah/plugins/) as well:

1. Put the source into a public repository on GitHub, GitLab or Codeberg, together with a file such as `LICENSE`. `lanlah plugin new` brings one, you only write your name into it.
2. Run `lanlah plugin try .` once more.
3. [Fill in the form](https://github.com/Alyaqdhans/LANlah-plugins/issues/new?template=add.yml). All it needs is the address of the source.

You never send a finished file. GitHub builds it from exactly the source that everybody can read, tries it, and writes below your form how many points it gets for its safety and why. Then a person reads it, and it is signed and listed.

For **a new version**, raise `version` in `plugin.toml` and push. The list looks for it every six hours. If it wants more than the one before, it waits until a person has read it.

**For all ten points:**

- Need as little as possible, and use all of it. `lanlah plugin try` tells you what is left over.
- Commit the file that says exactly which versions of other things go in: `Cargo.lock`, `package-lock.json`, `go.sum`, or a `requirements.txt` with `==`.
- Do not commit the finished code, or anything else that nobody can read.

**Your key.** A plugin that you pack yourself is signed with a key of your own, in `plugins/author.key` in the [folder of LANlah](guide.md#your-data). LANlah only takes an update from whoever has signed the version before, so keep a copy of it. Plugins in the list are signed by the list instead.

## What holds it back

A plugin runs in [Wasmtime](https://wasmtime.dev), in a thread of its own. Whoever takes too long or needs too much is ended, and nothing else notices.

| What | How much |
|---|---|
| Start | 10 s |
| Everything else | 2 s, and as long as a server takes to answer |
| Before a message is sent or shown | 200 ms |
| A voice | 4 ms on average for every 10 ms |
| Memory | What `memory` says, usually 64 MiB, and up to 512 MiB |
| `keep` | 10 MiB, and up to 200 bytes for a key |
| Messages that it sends | 20 in ten seconds |
| Notes and notifications | 5 in ten seconds, up to 200 and 600 characters |
| Timers | 100 at a time |
| A card and a step | 16 KiB and 1 KiB |
| A view | 1000 parts, 12 of them inside of each other |
| An answer from a server | 8 MiB within 30 s |
| The package | 64 MiB with up to 500 files, 256 MiB unpacked |

**The package** is a `.tar.gz` with `plugin.toml`, `plugin.wasm`, the folders `looks`, `fonts`, `sounds` and `languages`, a readme and licences. The last file in it is `signature.toml`, with an Ed25519 signature over the BLAKE3 hashes of all others. It has no links in it, and no names that could mean something else on another system.

## For other programs

Whatever a plugin can ask for, other programs on the same computer can ask for as well: scripts, bots, or a keyboard with buttons. The user switches that on in **Settings → Plugins → Let programs on this computer ask**, and has to let every program in once.

The simplest way is the command line, which every language can start:

```sh
lanlah call people.all
lanlah call messages.send '{"chat": "…", "text": "Hello"}'
lanlah follow messages voice
```

**The direct way** is a named pipe on Windows, and a socket everywhere else. Its address stands in `door.txt` in the [folder of LANlah](guide.md#your-data), for as long as programs may come in. Every line in both directions is one message of [JSON-RPC 2.0](https://www.jsonrpc.org/specification). This works on all three systems:

```python
import json
import os
import socket
import sys

FOLDERS = {"win32": r"%LOCALAPPDATA%\LANlah\data", "darwin": "~/Library/Application Support/LANlah"}
folder = os.path.expandvars(os.path.expanduser(FOLDERS.get(sys.platform, "~/.local/share/lanlah")))


def come_in():
    with open(os.path.join(folder, "door.txt"), encoding="utf-8") as file:
        address = file.read().strip()
    if sys.platform == "win32":
        return open(address, "r+b", buffering=0)
    line = socket.socket(socket.AF_UNIX)
    line.connect(address)
    return line.makefile("rwb", buffering=0)


line = come_in()


def ask(method, **params):
    question = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
    line.write(json.dumps(question).encode() + b"\n")
    while True:
        answer = json.loads(line.readline())
        if answer.get("id") != 1:
            print("meanwhile:", answer["params"])
        elif "error" in answer:
            raise RuntimeError(answer["error"]["message"])
        else:
            return answer["result"]


# The first time, the user has to agree. Keep the key, and nobody has to be asked again.
hello = ask("hello", name="My script", needs={"people": "To count who is there"})
print("key:", hello.get("key"))
print([someone["name"] for someone in ask("people.all")])
```

- **`hello`** is the first thing to say: `name`, `needs` with a reason for each, and `key` if there is one from the last time. The answer has the `version` of the interface, the `grants`, and a new `key` if the user was asked. Whoever needs more than before is asked about again.
- **Everything else** is called as [above](#every-single-call), with arguments that have the names from [`types.wit`](https://github.com/Alyaqdhans/LANlah/blob/main/crates/lanlah-plugins/wit/types.wit). Whatever is optional can be left out, and bytes are written as Base64. `window.open`, `window.close`, `window.redraw`, `messages.deal`, `messages.add-step` and `voice.renew` only make sense for plugins, and so do `keep`, `clock`, `web` and `log`.
- **`listen`** with `{"to": ["messages", "voice"]}` sends whatever happens from then on, as `{"method": "event", "params": {"said": {…}}}`.

| Error | What it means |
|---|---|
| -32700, -32600, -32601, -32602 | As JSON-RPC defines them: no JSON, no request, no such call, wrong arguments |
| -32000 | It was fine to ask, but it did not work |
| -32001 | The user has not allowed that |
| -32002 | There is nobody or nothing like that |
| -32003 | The first thing to say is `hello` |

Up to 32 programs can be there at the same time. Whoever does not read what happens for a thousand messages has to go.
