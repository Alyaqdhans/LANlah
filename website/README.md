# LANlah's website

One site with three parts: what LANlah is and where to get it, its documentation, and the [plugins](https://alyaqdhans.github.io/LANlah/plugins/) that people have made. It's published at [alyaqdhans.github.io/LANlah](https://alyaqdhans.github.io/LANlah/) by [a workflow](../.github/workflows/website.yml), which builds it from `main`: after every change, after every release, and whenever there's something new in the [list of plugins](https://github.com/Alyaqdhans/LANlah-plugins).

```sh
cd website
npm ci
npm run dev        # http://localhost:4321/LANlah/ updates as you type. The search only works after a build
npm run check      # formatting and types
npm run build      # builds into `dist`
npm run links      # follows every link in there
npm run preview    # shows the finished site
```

You need Node 22 or later. The site is made with [Astro](https://astro.build) and [Starlight](https://starlight.astro.build), and the result is plain files. There are hardly any scripts, and everything works without them except the search and the button that opens LANlah.

## Where things are

| | |
|---|---|
| [`src/docs/pages.mjs`](src/docs/pages.mjs) | Which pages the documentation has, in the order of the menu, and redirects from old addresses |
| [`src/docs/build.mjs`](src/docs/build.mjs) | Turns the documents of the repository into pages before every build |
| [`src/landing/texts.ts`](src/landing/texts.ts) | All texts on the first page, with English and Arabic side by side |
| [`src/landing/release.ts`](src/landing/release.ts) | Asks GitHub for the files of the latest release, with their sizes and checksums |
| [`src/plugins/list.ts`](src/plugins/list.ts) | Loads the list of plugins. `PLUGINS=some/index.json npm run dev` uses a different one |
| [`src/plugins/texts.ts`](src/plugins/texts.ts) | All texts about plugins, in both languages |
| [`src/plugins/icons.json`](src/plugins/icons.json) | LANlah's icons, made from its font by [`scripts/fonts.py`](scripts/fonts.py) |
| [`src/components`](src/components) | The parts of the pages. [`Frame.astro`](src/components/Frame.astro) surrounds all of them |
| [`src/components/starlight`](src/components/starlight) | Replacements for the parts of Starlight that would look different |
| [`src/scripts/line.ts`](src/scripts/line.ts) | The line |
| [`src/scripts/scene.ts`](src/scripts/scene.ts) | The animation next to the headline |
| [`src/styles`](src/styles) | Colours, fonts and spacing, the same as in the app |

**Nothing is written twice.** The guide, the architecture and the other documents come from [`docs`](../docs) and the README. Change them there, and the site changes too. If you rename a section, rename it in `pages.mjs` as well, otherwise the build tells you that it's missing. The Arabic documents have the same sections in the same order as the English ones, and the build checks that.

**Nothing is loaded from anywhere else.** No fonts, no scripts, no tracking. [`policy.mjs`](src/policy.mjs) makes browsers enforce that.

## How it looks

It's LANlah's window with a page in it. The [design rules](../docs/design.md) apply here too, and the line has a meaning again:

- It starts below the open page in the menu, which is the largest entry there.
- Along the bottom, it's copper as far as you've read, and grey from there on. That's how missed messages arrive in LANlah.
- At its end is the next step. It becomes solid when the line gets there.
- On a phone, the next step is to send the page to your computer, because none of the files is for a phone.
- When you search, the line rises above the search field, and higher above the results.
- Pictures hang from it, like shared screens.
- Everything in a menu has the same icon as in the app, and all of them have one colour. A few coloured ones among many would look like a mistake.
- What decides stands first: a plugin says at the top how safe it is and what it asks for, and its pictures come after that.
- The safety score of a plugin is a piece of line too, solid as far as the score goes.
- On a page that doesn't exist, the line is broken.

There's only one line, and nothing ever covers it. When something needs a line, this one bends, rises or moves there. Only in the animation next to the headline do people stand on a line of their own.

Good looks never replace order. Things that belong together are indented, a little softer, and closer to each other than to whatever comes next: answers to their questions, pages to their group.

## What moves

Every movement tells you something, takes less than half a second, and can be interrupted. If it doesn't, it isn't built. The content of a page is there immediately and doesn't move while you read it.

| What moves | What it tells you |
|---|---|
| The line glides to the open page, even from one page to the next | where you are, and where you came from |
| It rises above the search and follows the results | where you're typing, and what belongs to it |
| The previous entry in the menu shrinks and the new one grows, even from one page to the next | the same |
| An answer is lowered by its bottom edge, and everything below makes room | what it belongs to |
| On a small screen, the menu is a blind on a rod. You can pull it, and its three strokes turn into a cross | where it comes from, and how to close it |
| Pictures are lowered as you scroll | that something is being shown |
| The lines of a comparison run to their numbers at the same speed | who gets there first |
| Light and dark fade into each other, and then the new colour climbs up the line | that it's the same page |
| The arrow of a download falls through the line, and a note takes its place | that something is on its way, and what comes next |
| The same when a plugin is passed on to LANlah | that LANlah is asking now, and what to do if it isn't |

Only one thing moves by itself: the animation next to the headline. It shows what the four words below it mean: voice, screens, files and chat. You can press each of them, and the people too. A voice is a wave that everyone on the line rides on, and a dot that reaches someone passes through the line instead of over their feet. While it's running, a dot falls out of the logo now and then and leads along the line to the next step. You can stop all of it, and it pauses while nobody can see it.

The springs are in [`spring.ts`](src/scripts/spring.ts), with the same numbers as in the app. Everything else is done with style sheets. If you've turned off animations in your system, nothing moves, and there's a picture instead of the animation. Nothing is drawn while nothing moves.

Before you change any of this, look at it ten times slower, in three browsers: Chrome or Edge, Firefox and Safari. Each of them has its own quirks.

## Pictures and fonts

These are made with scripts from what's already in the repository:

```sh
python website/scripts/pictures.py <lanlah> <company>     # the pictures on the first page, needs Pillow
python website/scripts/fonts.py                           # the fonts, needs fonttools and brotli
```

`scripts/card.html` is the picture that appears with a link to the site.
