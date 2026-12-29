# Plugins by the LANlah project

These are examples, but every one of them is useful on its own. LANlah doesn't come with them: add them with **Settings → Plugins → Find more**, or from [the website](https://alyaqdhans.github.io/LANlah/plugins/).

| | What it does | What it shows you |
|---|---|---|
| [`dice`](dice) | Rolls dice that everyone can see | A command, a panel, and a card that others can use |
| [`four`](four) | Four in a row, for two in any conversation | A game where everyone's copy checks the rules for itself |
| [`list`](list) | A shared list that everyone can tick off and add to | A card with text fields, and what happens when two people do something at once |
| [`reminder`](reminder) | Reminds you of something later | Saving data, timers, and a button in the menu of a message |
| [`shortcuts`](shortcuts) | Turns abbreviations into full text before you send them | Filtering messages, and a page in the settings |
| [`noise-lab`](noise-lab) | Two more ways to remove noise | Noise removal models |
| [`voices`](voices) | Changes how you sound | Voice effects |
| [`shore`](shore) | The colours of sand and sea, and water drops as sounds | Colours and sounds, without any code |
| [`clear`](clear) | Black and white, with letters that are easy to tell apart | Colours and fonts, without any code |

There's also [`sdk`](sdk), the library that makes plugins easy to write in Rust, [`starters`](starters), the templates for `lanlah plugin new`, and [`tester`](tester), which only LANlah's own tests use.

**[The plugin guide](../docs/plugins.md)** explains everything else.

```sh
rustup target add wasm32-wasip2
cd plugins
cargo test                                   # tests the rules of the games on your computer
lanlah plugin build dice                     # compiles the code and packs it
lanlah plugin try dice                       # tests everything it can do
```

Plugins run in the sandbox of LANlah and not directly on your computer, so they're a workspace of their own.
