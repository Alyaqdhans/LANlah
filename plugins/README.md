# Plugins that come from LANlah

They are examples, and all of them are useful. LANlah does not bring them along: get them with **Settings → Plugins → Find more**, or from [the website](https://alyaqdhans.github.io/LANlah/plugins/).

| | What it does | What it shows to whoever writes one |
|---|---|---|
| [`dice`](dice) | Rolls dice for everybody to see | A command, a panel, and a card that others do something with |
| [`four`](four) | Four in a row, for two in any conversation | A game whose rules everybody checks for themselves |
| [`list`](list) | A list that everybody ticks and adds to | A card with fields, and what happens when two people do something at once |
| [`reminder`](reminder) | Tells you something later | Keeping something, the clock, and a button in the menu of a message |
| [`shortcuts`](shortcuts) | Writes out short words before you send them | Looking at messages on their way, and a page in the settings |
| [`noise-lab`](noise-lab) | Two more ways to remove noise | Models that work on voices |
| [`voices`](voices) | Makes you sound like somebody else | Effects for voices |
| [`shore`](shore) | The colours of sand and sea, and drops of water | Colours and sounds, without any code |
| [`clear`](clear) | Black, white, and letters that nobody mixes up | Colours and fonts, without any code |

Next to them are [`sdk`](sdk), which makes it easy in Rust, [`starters`](starters), which is what `lanlah plugin new` writes into a folder, and [`tester`](tester), which only the tests of LANlah use.

**[How to write one](../docs/plugins.md)** says everything else.

```sh
rustup target add wasm32-wasip2
cd plugins
cargo test                                   # the rules of the games, on this computer
lanlah plugin build dice                     # makes the code and packs it
lanlah plugin try dice                       # lets it do everything that it can
```

They run in the sandbox of LANlah and not on this computer, so they are a workspace of their own.
