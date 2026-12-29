import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';
import starlightLinksValidator from 'starlight-links-validator';
import { build } from './src/docs/build.mjs';
import { moved } from './src/docs/pages.mjs';
import { POLICY } from './src/policy.mjs';

const site = 'https://alyaqdhans.github.io';
const base = '/LANlah';

// The documents of the repository become pages before anything else happens.
const menu = await build(base);

// Whoever has saved an address from before still gets there, in both languages.
const redirects = Object.fromEntries(
    Object.entries(moved).flatMap(([from, to]) =>
        ['', 'ar/'].map((language) => [`/${language}${from}`, `${base}/${language}${to}/`]),
    ),
);

const own = (/** @type {string} */ name) => `./src/components/starlight/${name}.astro`;

export default defineConfig({
    site,
    base,
    trailingSlash: 'always',
    redirects,
    devToolbar: { enabled: false },
    markdown: { shikiConfig: { theme: 'css-variables' } },
    integrations: [
        starlight({
            title: 'LANlah',
            favicon: '/icon.svg',
            locales: {
                root: { label: 'English', lang: 'en' },
                ar: { label: 'العربية', lang: 'ar', dir: 'rtl' },
            },
            sidebar: menu,
            customCss: ['./src/styles/base.css', './src/styles/frame.css', './src/styles/docs.css'],
            components: {
                FallbackContentNotice: own('FallbackContentNotice'),
                Header: own('Header'),
                PageFrame: own('PageFrame'),
                Pagination: own('Pagination'),
                Sidebar: own('Sidebar'),
                ThemeProvider: own('ThemeProvider'),
                TwoColumnContent: own('TwoColumnContent'),
            },
            head: [
                { tag: 'meta', attrs: { 'http-equiv': 'Content-Security-Policy', content: POLICY } },
                // A keyboard on the screen pushes up what one writes in.
                {
                    tag: 'meta',
                    attrs: {
                        name: 'viewport',
                        content: 'width=device-width, initial-scale=1, interactive-widget=resizes-content',
                    },
                },
            ],
            credits: false,
            disable404Route: true,
            expressiveCode: false,
            plugins: [starlightLinksValidator({ errorOnFallbackPages: false })],
        }),
    ],
});
