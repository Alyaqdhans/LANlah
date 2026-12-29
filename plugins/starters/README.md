# Hello

A plugin for [LANlah](https://alyaqdhans.github.io/LANlah/).

## Building it

{tools}

This compiles the code, packs everything into one file and signs it with your key, so that updates can only come from you:

```sh
lanlah plugin build .
```

This tests the plugin in a simulated LANlah, without a window or other people:

```sh
lanlah plugin try .
```

## Working on it

In LANlah, open **Settings → Plugins → Follow a folder** and choose this folder. The plugin restarts every time something in here changes. Its log is in its details.

## Next steps

- Put your name into `plugin.toml` and `LICENSE`. You can also choose another free licence.
- `plugin.toml` lists what the plugin adds to LANlah and which permissions it needs. If that doesn't match the code, `lanlah plugin try` tells you.
{files}
- Read about [everything a plugin can do](https://alyaqdhans.github.io/LANlah/make/your-first-plugin/), and [how to share it](https://alyaqdhans.github.io/LANlah/make/share-it/).
