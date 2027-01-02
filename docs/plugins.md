# Plugins for LANlah

Whatever LANlah doesn't do yet, a plugin can add: buttons, commands, panels, games in a conversation, other ways to remove noise, colours, fonts, sounds and languages. A plugin is a single file that ends in `.lanlah`, and the same file works on Windows, macOS and Linux. It runs in a sandbox and only gets what the user allows.

This page is about writing one. How to use plugins is in the [user guide](guide.md#plugins).

- [Your first plugin](#your-first-plugin)
- [The plugin.toml file](#the-plugintoml-file)
- [Actions and events](#actions-and-events)
- [Panels and pages](#panels-and-pages)
- [Cards](#cards)
- [Voice effects and noise removal](#voice-effects-and-noise-removal)
- [Filtering messages](#filtering-messages)
- [Permissions](#permissions)
- [API reference](#api-reference)
- [Themes, sounds and languages](#themes-sounds-and-languages)
- [Testing](#testing)
- [Share it](#share-it)
- [Limits](#limits)
- [API for other programs](#api-for-other-programs)

## Your first plugin

One command gives you a working plugin in the language of your choice:

```sh
lanlah plugin new rust dice
cd dice
lanlah plugin build .     # compiles the code and packs it into dice-0.1.0.lanlah
lanlah plugin try .       # tests everything it can do, without a window
```

Then open **Settings → Plugins → Follow a folder** in LANlah and choose the folder. From now on, the plugin restarts every time you build it. Its log is in its details.

| Language | What you need | Size | Starts in |
|---|---|---|---|
| `rust` | [Rust](https://rustup.rs) and `rustup target add wasm32-wasip2` | 34 KB | 0.06 s |
| `go` | [Go](https://go.dev) 1.27 and [componentize-go](https://github.com/bytecodealliance/componentize-go/releases), with `chmod +x` on Linux and macOS | 0.8 MB | 0.5 s |
| `javascript` | [Node.js](https://nodejs.org) 22, for TypeScript as well | 4.2 MB | 2.7 s |
| `python` | [Python](https://www.python.org) 3.10 and `pip install -r requirements.txt` | 5.9 MB | 2.3 s |
| `look` | Nothing. For colours, fonts, sounds and languages | 2 KB | no time |

These are the sizes of the plugins that this command creates, and the time they take to start for the first time on a laptop. That's when LANlah compiles them for your processor. It keeps the result.

**Any other language** works too, as long as it can produce a [WebAssembly component](https://component-model.bytecodealliance.org) for WASI 0.2. The whole interface is defined in [WIT](https://github.com/Alyaqdhans/LANlah/tree/main/crates/lanlah-plugins/wit), with comments on everything in it, and most languages can generate their own code from that.

**Examples** are in [`plugins`](https://github.com/Alyaqdhans/LANlah/tree/main/plugins): Dice and Four in a row send cards, List has a panel and cards that everyone can tick off, Reminder uses timers, Shortcuts changes what you send, Noise lab and Voices process your voice, and Shore and Easy to read don't contain any code.

This is a complete plugin in Rust. It answers `/roll`:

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

## The plugin.toml file

Everything a plugin adds and every permission it needs is listed in `plugin.toml`, next to the code. LANlah shows this to the user before anything runs.

```toml
id = "dice"                       # lowercase letters, digits and hyphens, up to 40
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

Every text that people see can be in several languages, by language code. English is required, and it's used wherever another language is missing.

| Key | What it's for |
|---|---|
| `id`, `version`, `interface` | Its name for LANlah, three numbers, and the version of the interface it's made for, which is `0.8` |
| `name`, `about` | The name people see, and what the plugin does, in one or two sentences |
| `icon` | The name of an icon from [Lucide](https://lucide.dev/icons/). LANlah has the 239 that are useful in a chat, and `lanlah plugin check` tells you whether yours is one of them |
| `author`, `license`, `source` | Who made it, the licence as an [SPDX](https://spdx.org/licenses/) identifier, and where everyone can read the code |
| `[[picture]]` | `file` and `about` of up to six pictures for its page in [the public list](#share-it), as PNG, JPEG, WebP or AVIF. They aren't part of the package |
| `memory` | How much memory it can use in MiB, up to 512. The default is 64 |
| `[build]` | `run` is the command that builds the code, and `code` is the file that comes out. Without this section, the code is `plugin.wasm` in the same folder |
| `[needs]` | The [permissions](#permissions) it asks for, each with a reason. Nobody should have to allow something without knowing why |
| `web` | The servers it connects to, such as `["api.example.org"]`. This needs the permission `web` |
| `hears` | The [events](#actions-and-events) it wants to get, such as `["messages", "voice"]` |
| `[[button]]` | `name`, `label`, `icon`, and `at` for the menu it's in: `message`, `person`, `chat`, or `writing` for the one next to the text field |
| `[[command]]` | `name` is what people type after the `/`, `about` says what it does, and `takes` is an example of what can follow |
| `[[key]]` | `name`, `label` and `usual`, for example `"Control+Shift+KeyD"`. It doesn't work until the user accepts it |
| `[[panel]]`, `[page]` | `name`, `label` and `icon`. A panel opens when the plugin asks for it, and a page is part of the settings |
| `[[card]]` | `name` and `label` of a [card](#cards) |
| `[[noise]]`, `[[effect]]` | `name`, `label` and `about` of a way to remove noise or a [voice effect](#voice-effects-and-noise-removal) |
| `[[colours]]`, `[[fonts]]`, `[[sounds]]`, `[[language]]` | [Themes](#themes-sounds-and-languages), which don't need any code |

You can have up to 32 of everything with double brackets. Keys that LANlah doesn't know are an error, and `lanlah plugin check` tells you which one it is.

## Actions and events

Every plugin exports `guest`, which has three functions:

- **`start`** runs first, when the user adds the plugin and every time LANlah starts. If it returns an error, the plugin doesn't run, and the user sees why.
- **`act`** is called when the user does something: they've pressed a button or a shortcut, used a command, or done something in a panel.
- **`hear`** is called for everything that happens by itself.

These calls come one after the other, so you never have to lock anything.

**An action**, called a deed in the interface, has a `name` from `plugin.toml`, the `spot` where it happened, and a `value`, which is what was typed after a command or into a field. The spot also tells you which conversation, message or person it's about. This doesn't need any permission, because the user has just pointed at it:

| Spot | Where that is |
|---|---|
| `chat` | A command, or a button next to the text field or in the menu of a conversation |
| `message` | The menu of a message, with its conversation |
| `person` | The menu of a person, with the conversation that was open |
| `panel` | A panel or a page, with its name and the conversation that was open |
| `key` | A shortcut, with the conversation that was open |

**Events** arrive for everything listed in `hears`, as long as the user has allowed what it needs:

| `hears` | Needs | Events |
|---|---|---|
| `messages` | `read` | `said`, `changed`, `deleted`, `writing` |
| `people` | `people` | `person`: someone came online, went offline or changed something about themselves |
| `chats` | `chats` | `chat`: a conversation is new or has changed. `turned`: the user has opened another one |
| `voice` | `voice` | `voice`: call [`voice.now`](#api-reference) to see how things are now |
| `shows` | `shows` | `shows`: call `shows.all` |
| `files` | `files` | `arrived`: a file is here, with its message and position |
| `settings` | `settings` | `settings`: something was changed |

Messages that are more than two minutes old don't cause events. They've only just arrived because someone was offline, and nobody should get ten answers from a bot at once.

`timer` is an event too. You get it after calling `clock.after`, and it doesn't need an entry in `hears`.

## Panels and pages

A plugin says what's there, and LANlah draws it. That's why it looks like the rest of the app, in both text directions, light and dark, large and small. LANlah doesn't work with screen readers yet. You can't draw single pixels, except in pictures.

`panels.draw` returns a view: a list of parts, and the numbers of the ones that go below each other. LANlah calls it when a panel or a page opens, after everything the user does in there, and after `window.redraw`.

| Part | What it is | What you get in `act` |
|---|---|---|
| `heading`, `text`, `markdown` | Text. A `text` can be quiet, loud, good or bad | |
| `button` | A button. One of them can be the main one | |
| `field` | A text field, also for passwords | What was typed, once the user is done |
| `switch` | On or off, with a label | `true` or `false` |
| `choice` | One of several options | The first word of the pair |
| `tick` | A checkbox that shows who has ticked it | `true` or `false` |
| `bar` | A progress bar, from 0 to 1 | |
| `board` | Squares in columns, for games | The number of the square, starting at 0 |
| `table` | Rows of text with a header | |
| `picture` | PNG, JPEG, WebP, AVIF or JPEG XL, up to 1 MiB, with a description for people who can't see it | |
| `person`, `people` | People with their letter, under the name the user knows them by. The plugin doesn't have to know anything about them | |
| `row`, `column` | Other parts next to each other or below each other | |
| `gap` | Some extra space | |

In Rust, there's a shorter way to write it:

```rust
fn draw(&mut self, _name: &str) -> Drawing {
    Drawing::new()
        .heading("Dice")
        .quiet("Everybody sees what you roll.")
        .row(|row| row.button("fewer", "−").button("more", "+"))
        .main_button("roll", "Roll")
}
```

A panel only opens right after the user has done something, because nothing should pop up while they're typing.

## Cards

A card is a message that your plugin draws: a game, a checklist, a poll. `messages.deal` sends one, together with a text for people who don't have the plugin, and `cards.draw` draws it.

**A card never changes.** Everything people do with it is a step. When the user presses something, `cards.press` returns a step, and LANlah sends it to everyone. Steps are signed like messages, and everyone gets them in the same order.

So when you draw a card, work out its current state from the card and its steps **and from nothing else**: not from the time, not from anything the plugin has saved, and not from random numbers. Otherwise people would see different things. Skip steps that make no sense, for example because it wasn't that person's turn. Someone could have changed their copy of the plugin, after all.

[Four in a row](https://github.com/Alyaqdhans/LANlah/tree/main/plugins/four) shows how it works: the card is empty, a step is the number of a column, and the first person who answers is the second player.

## Voice effects and noise removal

Models that remove noise appear next to LANlah's own in **Settings → Voice**, and effects below them. They export `noise` or `effects`, need the permission `own-voice`, and get 480 samples at a time, which is 10 ms of sound with values between -1 and 1. They return the same number of samples.

- This happens a hundred times a second while someone is talking. If a plugin takes more than 4 ms on average, LANlah's own model takes over, and the user sees why.
- They run in their own instance, separate from the rest of the plugin. All they know about it is what's in `keep`, and they can only read that while they're being created. After a change, call `voice.renew`.
- They can't reach anything else, so a noise model has no way to pass your voice on.

[Noise lab](https://github.com/Alyaqdhans/LANlah/tree/main/plugins/noise-lab) brings RNNoise. On a laptop, it takes 0.14 ms for every 10 ms of sound.

## Filtering messages

`filters.before-sending` sees what the user is about to send, and returns `pass`, `change` with another text, or `stop` with a reason. It needs `change-sent`. `filters.before-showing` can show other people's messages differently, for example translated, and needs `change-shown`. LANlah notes below such a message that a plugin has changed it.

Both have 200 ms for this. After that, LANlah carries on without the plugin.

## Permissions

Every permission is listed in `[needs]` with a reason. The user sees both before adding the plugin, can allow each one or not, and can change that at any time. So any call can return `not-allowed`, and a good plugin keeps working without it.

| Permission | What it allows | Can be limited to some conversations | Also for other programs |
|---|---|---|---|
| `people` | See who is online and what they call themselves | | yes |
| `chats` | See the conversations and who is in them | | yes |
| `groups` | Start and change groups, and add or remove people | | yes |
| `read` | Read messages | yes | yes |
| `write` | Write, change and delete messages as the user | yes | yes |
| `voice` | See who is talking, join and leave calls, and mute | | yes |
| `shows` | See and watch what others share, and stop what the user shares | | yes |
| `files` | Read files that were sent, and send files | | yes |
| `notify` | Notify the user while they're doing something else | | yes |
| `clipboard` | Copy something to the clipboard, but never read it | | yes |
| `settings` | See and change all settings | | yes |
| `web` | Connect to the servers in `web` | | |
| `change-sent` | See what the user is about to send, change it or stop it | yes | |
| `change-shown` | Change how other people's messages look | yes | |
| `own-voice` | Process the user's voice | | |

Ask for as little as you can. The worst a plugin could do decides how many [points](guide.md#plugin-safety) it gets for its safety, and reading messages together with `web` costs the most.

## API reference

If something doesn't work, a call returns a `fault`: `not-allowed`, `unknown`, `wrong` or `failed`. The last two come with a reason in English. The exact arguments and results are in [`types.wit`](https://github.com/Alyaqdhans/LANlah/blob/main/crates/lanlah-plugins/wit/types.wit).

People, conversations and messages have IDs that never change. They're plain strings, and there's nothing to read from them.

### People

These need `people`.

| Call | What it does |
|---|---|
| `people.me` | The user |
| `people.all` | Everyone the user has ever met |
| `people.get` | One of them, with `presence`, `last-seen`, `is-favorite` and `is-blocked` |
| `people.set-presence` | `online`, `idle`, `busy` or `offline`. To others, `offline` looks the same as really being offline |

### Conversations

Reading them needs `chats`, and changing them needs `groups`.

| Call | What it does |
|---|---|
| `chats.all` | All of them, the latest first |
| `chats.get` | One of them. `rights` lists what the user is allowed to do in it, such as `write`, `send-files`, `speak`, `show` or `plugins` |
| `chats.current` | The one that's open |
| `chats.show` | Opens one in the window |
| `chats.with-person` | The private conversation with someone |
| `chats.create` | Starts a group. The kinds are `friends`, `equals`, `class` and `news` |
| `chats.rename` | Renames it |
| `chats.add`, `chats.remove` | Adds people, or removes someone |
| `chats.leave` | Leaves it |
| `chats.mute` | Turns notifications for it off or on |

### Messages

Reading them needs `read`, and everything else needs `write`.

| Call | What it does |
|---|---|
| `messages.before`, `messages.after` | Up to 200 messages before or after a place, oldest first |
| `messages.get` | One of them |
| `messages.find` | Messages that contain every word, newest first |
| `messages.send` | Writes something as the user, in Markdown, and optionally as a reply |
| `messages.deal` | Sends a [card](#cards) |
| `messages.add-step` | Adds a step to a card |
| `messages.edit`, `messages.delete` | Changes or deletes something the user has written |
| `messages.react` | Adds an emoji, or takes it back |
| `messages.pin` | Pins or unpins something |
| `votes.open` | Everything a group is voting on. Needs `read` |
| `votes.vote` | Agrees or disagrees. Needs `write` |

### Calls and screens

These need `voice` and `shows`.

| Call | What it does |
|---|---|
| `voice.now` | Where the user is talking, whether they're muted, and who is calling |
| `voice.talkers` | Everyone who's in a call anywhere |
| `voice.join`, `voice.leave` | Joins the call of a group or calls someone, and leaves again |
| `voice.mute`, `voice.deafen` | Turns the microphone off, or everything the user hears |
| `voice.set-volume` | How loud someone is for the user, from 0 to 200 |
| `voice.renew` | Creates the models and effects of this plugin again. Needs `own-voice` |
| `shows.all` | Everything that's being shared right now |
| `shows.choose`, `shows.end` | Lets the user choose what to share, and stops sharing |
| `shows.watch`, `shows.leave` | Starts or stops watching what someone shares |

### Files

These need `files`, and `read` or `write` for the conversation.

| Call | What it does |
|---|---|
| `files.find` | Whether a file is `here`, `arriving` or `away` |
| `files.fetch` | Downloads it. You get an event as soon as it's here |
| `files.read` | Reads up to 1 MiB of it |
| `files.send` | Sends a file of up to 32 MiB |

### The window

| Call | What it does |
|---|---|
| `window.say` | Shows a short note, up to five in ten seconds |
| `window.notify` | Notifies the user while they're doing something else. Needs `notify` |
| `window.open`, `window.close` | Opens a panel right after the user has done something, and closes it |
| `window.redraw` | Draws everything again, because something has changed |
| `window.insert` | Inserts something into the text field |
| `window.copy` | Copies something to the clipboard. Needs `clipboard` |
| `window.visit` | Opens a page in the browser, right after the user has pressed something. An address could carry data out, so this needs `web` and only reaches the servers listed there |
| `window.language`, `window.is-dark` | `en`, `ar` or another language, and whether the dark theme is on |
| `settings.names`, `settings.get`, `settings.set` | Every setting of LANlah as JSON, by names such as `appearance.theme`. Needs `settings` |

### Storage, time and web

None of these needs a permission, except for `web`.

| Call | What it does |
|---|---|
| `keep.get`, `keep.set`, `keep.remove`, `keep.keys` | Stores whatever the plugin needs next time, up to 10 MiB. Keys are text, values are bytes |
| `clock.now` | The time, even if the computer's clock is wrong |
| `clock.offset` | How far the user's time zone is from UTC, in minutes |
| `clock.after`, `clock.cancel` | Sends the event `timer` after some time, up to 30 days. Timers end when LANlah does, so store what has to happen and look at it in `start` |
| `web.fetch` | Sends a request to one of the servers in `web`, only over HTTPS and never within the local network |
| `log.write` | Writes something to the log, which the user can read in the details |

Everything else that languages expect from a system works too, as far as WASI 0.2 defines it: random numbers, the time, and printing, which goes to the log. There are no files, no arguments, no environment and no network.

## Themes, sounds and languages

These are just files. `lanlah plugin new look mine` creates a folder with everything you need, and LANlah checks the files before anyone adds them.

**Colours** need three values for light and three for dark: the background, the text and the line. LANlah mixes all other colours from these. If something would be hard to read, it's moved towards black or white until it isn't.

```toml
# looks/sand.toml, listed under [[colours]] with name, label and file
[light]
sheet = "#f0e9da"
ink = "#211c13"
line = "#0f6a70"
# raised, muted, good and bad are optional

[dark]
sheet = "#221d15"
ink = "#efe8d9"
line = "#74c3c0"
```

**Fonts** are `.ttf` or `.otf` files, one for each weight. `[[fonts]]` lists them: `text` for everything people read, `display` for names and titles, and `code`. Letters that a font doesn't have come from LANlah's own fonts, so Arabic stays readable with a font that only has Latin letters. Please check the licence of a font before you share it.

**Sounds** are a folder with any of `join.wav`, `leave.wav`, `mute.wav`, `unmute.wav`, `deafen.wav`, `undeafen.wav`, `ring.wav`, `wait.wav` and `end.wav`, up to ten seconds each. Since 0.9, there can also be `quiet.wav` and `noisy.wav` for when noise removal goes on and off, and `share.wav` and `unshare.wav` for screen sharing. Since 1.1.1, `word.wav` is for when the group lets you speak. LANlah plays its own sounds for all that are missing.

**A language** is one file with every text in LANlah. This command creates it, with the English text above each line:

```sh
lanlah plugin words languages/fr.toml
```

Lines you leave empty stay in English, so you can translate bit by bit. `{a}`, `{b}` and `{c}` stand for names and numbers and have to stay. When a new version of LANlah comes out, the same command adds the new texts. Texts with numbers have as many forms as the language needs, and the text direction follows from the language code.

## Testing

`lanlah plugin try <folder or file>` starts a simulated LANlah with simulated people in it. The plugin gets every permission it asks for. Then every command, button and shortcut is used once, everything it draws is pressed, someone writes something, its voice models get two seconds of noise, and at the end a whole day passes at once. Nothing it sends reaches real people.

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

If something is wrong, it tells you and exits with an error, so you can use it in CI as well. It also tells you if the plugin uses a permission that isn't in `plugin.toml`, or lists one that it doesn't use. `lanlah plugin try json` prints all of this as JSON.

`lanlah plugin check <file>` shows everything there is to know about a finished package.

## Share it

**With people you know:** just send them the file. When they open it, LANlah tells them that nobody has checked it.

**With everyone:** add it to [the public list](https://github.com/Alyaqdhans/LANlah-plugins). It then appears in LANlah under **Settings → Plugins → Find more** and [on the website](https://alyaqdhans.github.io/LANlah/plugins/).

1. Put the source code in a public repository on GitHub, GitLab or Codeberg, and add a licence as a file such as `LICENSE`. `lanlah plugin new` creates one for you, so you only have to add your name.
2. Run `lanlah plugin try .` once more.
3. [Fill in the form](https://github.com/Alyaqdhans/LANlah-plugins/issues/new?template=add.yml). The address of the repository is all it needs.

You never upload a finished file. GitHub builds the plugin from the source everyone can read, tests it, and comments on your form with its safety score and the reasons for it. Then a person reviews the code, and the plugin is signed and listed.

For **a new version**, raise `version` in `plugin.toml` and push. The list picks it up within six hours. If it asks for more permissions than the last one, it waits for a review.

**To get all ten points:**

- Ask for as little as possible, and use everything you ask for. `lanlah plugin try` tells you what's left over.
- Commit the file that fixes the versions of your dependencies: `Cargo.lock`, `package-lock.json`, `go.sum`, or a `requirements.txt` with `==`.
- Don't commit the compiled code, or anything else that nobody can read.

**Your key.** A plugin that you pack yourself is signed with your own key, which is in `plugins/author.key` in the [LANlah folder](guide.md#your-data). LANlah only accepts an update that's signed with the same key as the version before, so keep a copy of it. Plugins in the list are signed by the list instead.

## Limits

Every plugin runs in [Wasmtime](https://wasmtime.dev), in its own thread. If it takes too long or uses too much, it's stopped, and nothing else is affected.

| What | Limit |
|---|---|
| Starting | 10 s |
| Every other call | 2 s, plus the time a server takes to answer |
| Before a message is sent or shown | 200 ms |
| Voice | 4 ms on average for every 10 ms of sound |
| Memory | What `memory` says: 64 MiB by default, 512 MiB at most |
| `keep` | 10 MiB, with keys of up to 200 bytes |
| Messages it sends | 20 in ten seconds |
| Notes and notifications | 5 in ten seconds, up to 200 and 600 characters |
| Timers | 100 at a time |
| A card and a step | 16 KiB and 1 KiB |
| A view | 1000 parts, up to 12 levels deep |
| An answer from a server | 8 MiB within 30 s |
| The package | 64 MiB with up to 500 files, 256 MiB unpacked |

**The package** is a `.tar.gz` with `plugin.toml`, `plugin.wasm`, the folders `looks`, `fonts`, `sounds` and `languages`, a readme and licences. The last file in it is `signature.toml`, with an Ed25519 signature over the BLAKE3 hashes of all the others. It can't contain links, or names that would mean something else on another system.

## API for other programs

Other programs on the same computer can use the same calls as plugins: scripts, bots, or a macro keypad. The user turns this on in **Settings → Plugins → Allow other programs to use LANlah**, and has to approve every program once.

The easiest way is the command line, which you can start from any language:

```sh
lanlah call people.all
lanlah call messages.send '{"chat": "…", "text": "Hello"}'
lanlah follow messages voice
```

**The direct way** is a named pipe on Windows, and a socket everywhere else. While programs are allowed in, its address is in `door.txt` in the [LANlah folder](guide.md#your-data). Every line in either direction is one [JSON-RPC 2.0](https://www.jsonrpc.org/specification) message. This script works on all three systems:

```python
import json
import os
import socket
import sys

FOLDERS = {"win32": r"%LOCALAPPDATA%\LANlah\data", "darwin": "~/Library/Application Support/LANlah"}
folder = os.path.expandvars(os.path.expanduser(FOLDERS.get(sys.platform, "~/.local/share/lanlah")))


def connect():
    with open(os.path.join(folder, "door.txt"), encoding="utf-8") as file:
        address = file.read().strip()
    if sys.platform == "win32":
        return open(address, "r+b", buffering=0)
    line = socket.socket(socket.AF_UNIX)
    line.connect(address)
    return line.makefile("rwb", buffering=0)


line = connect()


def call(method, **params):
    request = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
    line.write(json.dumps(request).encode() + b"\n")
    while True:
        answer = json.loads(line.readline())
        if answer.get("id") != 1:
            print("event:", answer["params"])
        elif "error" in answer:
            raise RuntimeError(answer["error"]["message"])
        else:
            return answer["result"]


# The user has to approve this once. Save the key, and they won't be asked again.
hello = call("hello", name="My script", needs={"people": "To count who is online"})
print("key:", hello.get("key"))
print([someone["name"] for someone in call("people.all")])
```

- **`hello`** always comes first, with `name`, `needs` with a reason for each permission, and `key` if you have one from last time. The answer contains the `version` of the interface, the `grants`, and a new `key` if the user was asked. If your program needs more than before, the user is asked again.
- **Everything else** is called as in the [API reference](#api-reference), and the arguments have the names from [`types.wit`](https://github.com/Alyaqdhans/LANlah/blob/main/crates/lanlah-plugins/wit/types.wit). You can leave out optional ones, and bytes are written as Base64. `window.open`, `window.close`, `window.redraw`, `messages.deal`, `messages.add-step` and `voice.renew` only make sense for plugins, and so do `keep`, `clock`, `web` and `log`.
- **`listen`** with `{"to": ["messages", "voice"]}` sends you everything that happens from then on, as `{"method": "event", "params": {"said": {…}}}`.

| Error | What it means |
|---|---|
| -32700, -32600, -32601, -32602 | The standard ones of JSON-RPC: not valid JSON, not a valid request, no such call, wrong arguments |
| -32000 | The request was fine, but it didn't work |
| -32001 | The user hasn't allowed that |
| -32002 | There's no such person, conversation or thing |
| -32003 | Call `hello` first |

Up to 32 programs can be connected at the same time. A program that doesn't read its events is disconnected once a thousand of them are waiting.
