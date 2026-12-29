# The website of LANlah

One site for three things: what LANlah is and where to get it, its documentation, and the [plugins](https://alyaqdhans.github.io/LANlah/plugins/) that others have made. It is published at [alyaqdhans.github.io/LANlah](https://alyaqdhans.github.io/LANlah/) by [a workflow](../.github/workflows/website.yml), from whatever is in `main`, once more after every release, and whenever there is something new in the [list of plugins](https://github.com/Alyaqdhans/LANlah-plugins).

```sh
cd website
npm ci
npm run dev        # http://localhost:4321/LANlah/, changes appear at once. The search only works after a build
npm run check      # format and types
npm run build      # into `dist`
npm run links      # follows every link in there
npm run preview    # shows what was built
```

It needs Node 22 or later, and is made with [Astro](https://astro.build) and [Starlight](https://starlight.astro.build). The result is plain files. There are hardly any scripts, and everything but the search and calling LANlah works without them.

## Where things are

| | |
|---|---|
| [`src/docs/pages.mjs`](src/docs/pages.mjs) | What the documentation consists of, in the order of the menu |
| [`src/docs/build.mjs`](src/docs/build.mjs) | Makes its pages from the documents of the repository, before every build |
| [`src/landing/texts.ts`](src/landing/texts.ts) | Everything on the first page, in English and Arabic side by side |
| [`src/landing/release.ts`](src/landing/release.ts) | Asks GitHub for the files of the newest release, with their sizes and checksums |
| [`src/plugins/list.ts`](src/plugins/list.ts) | Asks the list of plugins what is in it. `PLUGINS=some/index.json npm run dev` takes another one |
| [`src/plugins/texts.ts`](src/plugins/texts.ts) | Everything around plugins, in both languages |
| [`src/plugins/icons.json`](src/plugins/icons.json) | The icons of LANlah, made by [`scripts/fonts.py`](scripts/fonts.py) out of its font |
| [`src/components`](src/components) | The parts of the pages. [`Frame.astro`](src/components/Frame.astro) is what is around all of them |
| [`src/components/starlight`](src/components/starlight) | What replaces the look of Starlight |
| [`src/scripts/line.ts`](src/scripts/line.ts) | The line |
| [`src/scripts/scene.ts`](src/scripts/scene.ts) | The film next to the headline |
| [`src/styles`](src/styles) | Colours, letters and distances, the same as in the application |

**Nothing is written twice.** The guide, the architecture and so on are taken from [`docs`](../docs) and the readme. Change them there, and the site changes. If a part gets another title, change it in `pages.mjs` as well, or the build says that it is missing. The Arabic documents have the same parts in the same order as the English ones, and the build says so if they do not.

**Nothing comes from anywhere else.** No fonts, no scripts, no counting. [`policy.mjs`](src/policy.mjs) tells browsers to make sure of that.

## Its look

It is the window of LANlah, with a page in it. The [rules for that](../docs/design.md) hold here as well, and the line has a meaning again:

- It begins below what is open in the list, which is the largest entry there.
- Along the lower end it is copper as far as somebody has read, and grey from there on. In LANlah, that is how missed messages arrive.
- At its end stands the next step. It becomes solid when the line has arrived.
- Where somebody searches, it rises over the field, and higher over what was found.
- Pictures hang from it, like everything that is shown.
- How safe a plugin is, is a piece of line as well: solid as far as it is safe.
- On a page that does not exist, it is cut.

There is only one, and nothing ever lies on top of it. What needs a line gets this one: it bends, rises or moves there. Only in the film next to the headline do people stand on a line of their own.

A look never replaces order. What belongs to something begins further in, is written a little softer, and is closer to it than to whatever comes next: answers to their questions, pages to their group.

## What moves

Every movement says something, takes less than half a second, and can be interrupted. Whatever does not is not built. What is on a page is there at once and does not move while it is read.

| Moves | Tells |
|---|---|
| The line glides to what is open now, also from page to page | where one is, and where one came from |
| It rises over the search and follows what was found | where one writes, and what belongs to it |
| What was open shrinks in the list, and what is open now grows, also from page to page | the same |
| An answer is let down by its lower edge, and whatever is below makes room | what it belongs to |
| The list on a small screen is a blind on a rod. It can be pulled, and its three strokes become a cross | where it comes from, and how it goes away |
| Pictures are let down as far as somebody scrolls | that something is shown |
| The lines of a comparison run to their numbers, all equally quick | who arrives first |
| Day and night fade into each other, and then the new colour runs up the line | that it is the same page |
| The arrow of a download falls through the line, and a remark takes its place | that something is on its way, and what comes next |
| The same when a plugin is handed to LANlah | that LANlah asks now, and what to do if it does not |

One thing moves by itself: the film next to the headline. It shows what the four words below it mean, which are voices, screens, files and chat. Each of them can be pressed, and so can the people. A voice is a wave that everybody on the line rides on, and a dot that comes to somebody goes through the line instead of over their feet. While it runs, a dot falls out of the logo now and then, and leads along the line to the next step. All of it can be stopped, and stands still while nobody sees it.

The springs are in [`spring.ts`](src/scripts/spring.ts), with the numbers of the application. Everything else is done by style sheets. Whoever has switched off movement in their system gets all of it without any, with a picture instead of the film, and nothing is drawn while nothing moves.

Before a change of any of this, look at it ten times slower, in three browsers: Chrome or Edge, Firefox and Safari. Each of them has something of its own.

## Pictures and fonts

They are made with scripts, from what is in the repository already:

```sh
python website/scripts/pictures.py <lanlah> <company>     # the pictures of the first page, needs Pillow
python website/scripts/fonts.py                           # the fonts, needs fonttools and brotli
```

`scripts/card.html` is what is shown with a link to the site.
