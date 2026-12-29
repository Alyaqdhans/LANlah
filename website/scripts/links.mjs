/**
 * Follows every link of the finished site, also those that the landing page and the menus have.
 *
 *     node scripts/links.mjs
 *
 * Every page, part and file they lead to has to be there, and nothing may be loaded from
 * elsewhere.
 */

import { access, readdir, readFile } from 'node:fs/promises';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIST = resolve(dirname(fileURLToPath(import.meta.url)), '../dist');
const BASE = '/LANlah/';

const files = (await readdir(DIST, { recursive: true })).map((file) => file.replaceAll('\\', '/'));
/** @type {Map<string, { text: string, ids: Set<string | undefined> }>} */
const pages = new Map();
for (const file of files.filter((name) => name.endsWith('.html'))) {
    const text = await readFile(join(DIST, file), 'utf8');
    pages.set(file, { text, ids: new Set([...text.matchAll(/\sid="?([^"\s>]+)/g)].map(([, id]) => id)) });
}

const problems = [];
let count = 0;
for (const [file, { text }] of pages) {
    const here = new URL(`${BASE}${file.replace(/index\.html$/, '')}`, 'https://site');
    for (const [, name = '', value = ''] of text.matchAll(/\s(href|src|srcset|action)="([^"]*)"/g)) {
        const targets =
            name === 'srcset' ? value.split(/,\s+/).map((one) => one.trim().split(/\s+/)[0] ?? '') : [value];
        for (const target of targets) {
            if (target === '' || target.startsWith('data:')) continue;
            count += 1;
            const url = new URL(target.replaceAll('&amp;', '&'), here);
            if (url.origin !== here.origin) {
                // One may go elsewhere, also with a form, but nothing comes from there.
                if (!['href', 'action'].includes(name)) problems.push(`${file} loads ${target}`);
                continue;
            }
            const path = decodeURIComponent(url.pathname);
            if (!path.startsWith(BASE)) {
                problems.push(`${file} leads out of the site: ${target}`);
                continue;
            }
            const inside = path.slice(BASE.length);
            const wanted = inside === '' || inside.endsWith('/') ? `${inside}index.html` : inside;
            const page = pages.get(wanted);
            const isThere =
                page !== undefined ||
                (await access(join(DIST, wanted)).then(
                    () => true,
                    () => false,
                ));
            if (!isThere) problems.push(`${file} leads nowhere: ${target}`);
            else if (page && url.hash && !page.ids.has(decodeURIComponent(url.hash.slice(1)))) {
                problems.push(`${file} leads to a part that is not there: ${target}`);
            }
        }
    }
}

console.log(`${count} links on ${pages.size} pages in ${relative(process.cwd(), DIST) || '.'}`);
if (problems.length > 0) {
    console.error([...new Set(problems)].join('\n'));
    process.exitCode = 1;
}
