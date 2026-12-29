/**
 * What others have made for LANlah, read from the public list while the site is built. The list
 * looks after itself at https://github.com/Alyaqdhans/LANlah-plugins, and the site is built again
 * whenever there is something new in it, see `scripts/changed.mjs`.
 */

import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import type { Language } from '../words';

/** The same in several languages, or only in English. */
export type Said = string | Record<string, string>;

export interface Reason {
    points: number;
    most: number;
    why: Said;
}

export interface Plugin {
    id: string;
    version: string;
    name: Said;
    about: Said;
    icon: string | null;
    author: string;
    license: string;
    /** Exactly what it was built from. */
    source: string;
    /** In bytes. */
    size: number;
    hash: string;
    /** What the user has to allow, such as `read`. */
    needs: string[];
    /** The servers that it talks to. */
    web: string[];
    /** What it brings, such as `command` or `colours`. */
    kinds: string[];
    file: string;
    rating: { points: number; reasons: Reason[] };
    /** When it has come into the list, in milliseconds since 1970. */
    added: number;
    /** How many people have said that they like it. */
    stars: number;
    /** The number of the page where they talk about it. */
    talk?: number;
    /** Why nobody can add it for now. */
    rests?: Said;
}

export type Group = 'things' | 'voice' | 'looks';

export const LIST = 'https://github.com/Alyaqdhans/LANlah-plugins';
const INDEX = 'https://alyaqdhans.github.io/LANlah-plugins/index.json';

/** The same groups as in LANlah, see `Group` in `app/market.rs`. */
export function groupOf({ kinds }: Plugin): Group {
    const has = (...names: string[]) => names.some((name) => kinds.includes(name));
    if (has('colours', 'fonts', 'sounds', 'language')) return 'looks';
    return has('noise', 'effect') ? 'voice' : 'things';
}

export function say(what: Said, language: Language): string {
    return typeof what === 'string' ? what : (what[language] ?? what['en'] ?? '');
}

/** The same for the same list, whenever it was made. */
export function markOf(plugins: unknown): string {
    return createHash('sha256').update(JSON.stringify(plugins)).digest('hex');
}

async function read(): Promise<{ plugins: Plugin[]; mark: string }> {
    // Whoever works on the site can look at another list.
    const source = process.env['PLUGINS'] ?? INDEX;
    let text: string;
    if (source.startsWith('https://')) {
        const answer = await fetch(source, { headers: { 'User-Agent': 'lanlah-dev' } });
        if (!answer.ok) throw new Error(`the list of plugins answers with ${answer.status}`);
        text = await answer.text();
    } else {
        text = await readFile(source.startsWith('file:') ? fileURLToPath(source) : source, 'utf8');
    }
    const { format, plugins } = JSON.parse(text) as { format: number; plugins: Plugin[] };
    if (format !== 1) throw new Error(`the list of plugins has the format ${format}`);
    const isFine = ({ id, source, file }: Plugin) =>
        /^[a-z0-9-]+$/.test(id) && [source, file].every((address) => address.startsWith('https://'));
    // What most people like comes first, and among equals what can do the least harm.
    const order = (a: Plugin, b: Plugin) =>
        b.stars - a.stars || b.rating.points - a.rating.points || (a.id < b.id ? -1 : 1);
    return { mark: markOf(plugins), plugins: plugins.filter(isFine).sort(order) };
}

/** Without a network there is nothing, unless the site is to be published. */
export const { plugins, mark } = await read().catch((error: unknown) => {
    if (process.env['CI']) throw error;
    console.warn('The list of plugins is not known:', error);
    return { plugins: [] as Plugin[], mark: '' };
});
