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

export interface Picture {
    file: string;
    width: number;
    height: number;
    /** What it shows, for whoever cannot see it. */
    about: Said;
}

/** Colours that a plugin brings: the sheet, the ink and the line, by day and by night. */
export interface Palette {
    label: Said;
    light: [string, string, string];
    dark: [string, string, string];
}

export interface Version {
    version: string;
    /** When it has come into the list. */
    listed: number;
    size: number;
    file: string;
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
    pictures?: Picture[];
    palettes?: Palette[];
    /** All of them, the newest one first. */
    versions?: Version[];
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

/** Whoever works on the site can look at another list, also at one on their own computer. */
const source = process.env['PLUGINS'] ?? INDEX;
const isOwn = !source.startsWith('https://');

/** Gets something of the list. */
export async function load(address: string): Promise<Buffer> {
    if (isOwn && !address.startsWith('https://')) {
        return readFile(address.startsWith('file:') ? fileURLToPath(address) : address);
    }
    const answer = await fetch(address, { headers: { 'User-Agent': 'lanlah-dev' } });
    if (!answer.ok) throw new Error(`${address} answers with ${answer.status}`);
    return Buffer.from(await answer.arrayBuffer());
}

/** What a picture is called on this site. Nothing is loaded from elsewhere. */
export function nameOf({ file }: Picture): string {
    return file.split(/[\\/]/).at(-1) ?? '';
}

/** The same for the same list, whenever it was made. */
export function markOf(plugins: unknown): string {
    return createHash('sha256').update(JSON.stringify(plugins)).digest('hex');
}

async function read(): Promise<{ plugins: Plugin[]; mark: string }> {
    const text = (await load(source)).toString('utf8');
    const { format, plugins } = JSON.parse(text) as { format: number; plugins: Plugin[] };
    if (format !== 1) throw new Error(`the list of plugins has the format ${format}`);
    const isFine = ({ id, source, file, pictures = [], palettes = [], versions = [] }: Plugin) => {
        const addresses = [source, file, ...versions.map((one) => one.file)];
        const drawn = pictures.map((picture) => picture.file);
        const colours = palettes.flatMap(({ light, dark }) => [...light, ...dark]);
        return (
            /^[a-z0-9-]+$/.test(id) &&
            [...addresses, ...(isOwn ? [] : drawn)].every((address) => address.startsWith('https://')) &&
            colours.every((colour) => /^#[0-9a-f]{6}$/i.test(colour))
        );
    };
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
