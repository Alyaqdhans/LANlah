# The website of LANlah

One site for two things: what LANlah is and where to get it, and its documentation. It is published at [alyaqdhans.github.io/LANlah](https://alyaqdhans.github.io/LANlah/) by [a workflow](../.github/workflows/website.yml), from whatever is in `main`, and once more after every release.

```sh
cd website
npm ci
npm run dev        # http://localhost:4321/LANlah/, changes appear at once. The search only works after a build
npm run check      # format and types
npm run build      # into `dist`
npm run links      # follows every link in there
npm run preview    # shows what was built
```

It needs Node 22 or later, and is made with [Astro](https://astro.build) and [Starlight](https://starlight.astro.build). The result is plain files. There are hardly any scripts, and everything but the search works without them.

## Where things are

| | |
|---|---|
| [`src/docs/pages.mjs`](src/docs/pages.mjs) | What the documentation consists of, in the order of the menu |
| [`src/docs/build.mjs`](src/docs/build.mjs) | Makes its pages from the documents of the repository, before every build |
| [`src/landing/texts.ts`](src/landing/texts.ts) | Everything on the first page, in English and Arabic side by side |
| [`src/landing/release.ts`](src/landing/release.ts) | Asks GitHub for the files of the newest release, with their sizes and checksums |
| [`src/components`](src/components) | The parts of the pages. [`Frame.astro`](src/components/Frame.astro) is what is around all of them |
| [`src/components/starlight`](src/components/starlight) | What replaces the look of Starlight |
| [`src/scripts/line.ts`](src/scripts/line.ts) | The line |
| [`src/styles`](src/styles) | Colours, letters and distances, the same as in the application |

**Nothing is written twice.** The guide, the architecture and so on are taken from [`docs`](../docs) and the readme. Change them there, and the site changes. If a part gets another title, change it in `pages.mjs` as well, or the build says that it is missing. The Arabic documents have the same parts in the same order as the English ones, and the build says so if they do not.

**Nothing comes from anywhere else.** No fonts, no scripts, no counting. [`policy.mjs`](src/policy.mjs) tells browsers to make sure of that.

## Its look

It is the window of LANlah, with a page in it. The [rules for that](../docs/design.md) hold here as well, and the line has a meaning again:

- It begins below what is open in the list, which is the largest entry there.
- Along the lower end it is copper as far as somebody has read, and grey from there on. In LANlah, that is how missed messages arrive.
- At its end stands the next step. It becomes solid when the line has arrived.
- It lights up below the field to search in, because one writes there.
- Pictures hang from it, like everything that is shown.
- On a page that does not exist, it is cut.

## Pictures and fonts

They are made with scripts, from what is in the repository already:

```sh
python website/scripts/pictures.py <lanlah> <company>     # the pictures of the first page, needs Pillow
python website/scripts/fonts.py                           # the fonts, needs fonttools and brotli
```

`scripts/card.html` is what is shown with a link to the site.
