/**
 * Says whether there is something in the list of plugins that is not on the website yet.
 *
 *     node scripts/changed.mjs
 *
 * It prints `changed=true` or `changed=false`, as GitHub wants it.
 */

import { createHash } from 'node:crypto';

const SITE = 'https://alyaqdhans.github.io';

async function get(/** @type {string} */ address) {
    const answer = await fetch(SITE + address, { headers: { 'User-Agent': 'lanlah-dev' } });
    if (!answer.ok) throw new Error(`${address} answers with ${answer.status}`);
    return answer.text();
}

const { plugins } = JSON.parse(await get('/LANlah-plugins/index.json'));
// The same as in `src/plugins/list.ts`.
const mark = createHash('sha256').update(JSON.stringify(plugins)).digest('hex');
const known = await get('/LANlah/plugins/list.txt').catch(() => '');
console.log(`changed=${known.trim() !== mark}`);
