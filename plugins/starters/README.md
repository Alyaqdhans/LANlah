# Hello

A plugin for [LANlah](https://alyaqdhans.github.io/LANlah/).

## Build it

{tools}

Then this makes the code, puts everything into one file and signs it with your key, so that an update can only come from you:

```sh
lanlah plugin build .
```

This shows whether it works, without a window and without other people. LANlah and everybody in it are only imagined:

```sh
lanlah plugin try .
```

## While you work on it

Open Settings, Plugins, Follow a folder in LANlah and choose this one. The plugin starts again as soon as something in here has changed. Its details show what it writes down.

## Where to go from here

- Put your name into `plugin.toml` and `LICENSE`. Any other free licence is fine as well.
- `plugin.toml` says what the plugin adds to LANlah and what it needs. Whatever stands there and is not in the code, or the other way round, is what `lanlah plugin try` tells you.
{files}
- [Everything that a plugin can do](https://alyaqdhans.github.io/LANlah/make/your-first-plugin/), and [how others find it](https://alyaqdhans.github.io/LANlah/make/share-it/).
