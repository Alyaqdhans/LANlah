/**
 * Makes the pages of the documentation from the documents of the repository.
 *
 * Nothing is written twice: whoever changes `docs/guide.md` changes the website. The pages are
 * made before every build and are not kept in the repository.
 */

import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { dirname, join, posix, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import Slugger, { slug as slugOf } from 'github-slugger';
import { groups } from './pages.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
const TARGET = join(ROOT, 'website/src/content/docs');
const GITHUB = 'https://github.com/Alyaqdhans/LANlah';
const LANGUAGES = /** @type {const} */ (['en', 'ar']);
/** Documents that are not parts of the documentation are read on GitHub. */
const HERE = /^(README(\.ar)?\.md|CHANGELOG(\.ar)?\.md|docs\/.+\.md)$/;

/** Text without the signs of Markdown. */
const plain = (/** @type {string} */ text) =>
    text
        .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
        .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
        .replace(/<[^>]+>/g, '')
        .replace(/[*_`]/g, '')
        .replace(/\s+/g, ' ')
        .trim();

/** The lines of a document, and whether each of them belongs to a block of code. */
function* lines(/** @type {string} */ text) {
    let fence = '';
    for (const line of text.split('\n')) {
        const sign = line.match(/^\s*(`{3,}|~{3,})/)?.[1] ?? '';
        const isCode = fence !== '' || sign !== '';
        if (fence === '') fence = sign;
        else if (sign.startsWith(fence)) fence = '';
        yield { line, isCode };
    }
}

/**
 * A document, taken apart at its second level of titles. The first part is whatever comes before
 * them, and has the title of the document.
 */
async function read(/** @type {string} */ file) {
    const text = (await readFile(join(ROOT, file), 'utf8')).replace(/\r\n/g, '\n');
    const slugger = new Slugger();
    let part = { title: '', anchor: '', anchors: /** @type {string[]} */ ([]), body: '' };
    const parts = [part];
    for (const { line, isCode } of lines(text)) {
        const [, level = '', title = ''] = (!isCode && line.match(/^(#{1,6})\s+(.*?)\s*$/)) || [];
        const anchor = level && slugger.slug(plain(title));
        if (level === '#') {
            part.title = title;
        } else if (level === '##') {
            part = { title, anchor, anchors: [], body: '' };
            parts.push(part);
        } else {
            if (anchor) part.anchors.push(anchor);
            part.body += `${line}\n`;
        }
    }
    return { file, parts };
}

/** Every page with where it comes from and where it goes, and the menu that leads to them. */
async function plan() {
    const documents = new Map();
    const load = async (/** @type {string} */ file) => {
        if (!documents.has(file)) documents.set(file, await read(file));
        return documents.get(file);
    };
    const pages = [];
    const menu = [];
    for (const { label, ar, folder, pages: entries } of groups) {
        const items = [];
        for (const { of, part, slug: own, isWhole } of entries) {
            const english = await load(of.en);
            const place = isWhole ? 0 : english.parts.findIndex((/** @type {any} */ p) => p.title === part);
            if (place < 0) throw new Error(`${of.en} has no part called "${part}"`);
            const slug = `${folder}/${own ?? slugOf(plain(english.parts[place].title))}`;
            items.push({ slug });
            for (const language of LANGUAGES) {
                const file = of[language];
                if (!file) continue;
                const document = await load(file);
                if (document.parts.length !== english.parts.length) {
                    throw new Error(
                        `${file} has ${document.parts.length - 1} parts, but ${of.en} has ${english.parts.length - 1}`,
                    );
                }
                pages.push({ language, slug, place, isWhole: isWhole === true, document });
            }
        }
        menu.push({ label, translations: { ar }, collapsed: true, items });
    }
    return { pages, menu };
}

/** Finds the address of something that a document points to. */
function guide(/** @type {Awaited<ReturnType<typeof plan>>['pages']} */ pages, /** @type {string} */ base) {
    const places = new Map();
    for (const page of pages) {
        const { document, place, isWhole, language, slug } = page;
        const address = `${base}/${language === 'en' ? '' : `${language}/`}${slug}/`;
        const inside = isWhole ? document.parts : [document.parts[place]];
        if (isWhole) places.set(document.file, address);
        for (const part of inside) {
            const isPage = part === inside[0];
            if (part.anchor)
                places.set(`${document.file}#${part.anchor}`, isPage ? address : `${address}#${part.anchor}`);
            for (const anchor of part.anchors)
                places.set(`${document.file}#${anchor}`, `${address}#${anchor}`);
        }
    }
    return (/** @type {string} */ link, /** @type {string} */ from) => {
        if (/^[a-z]+:/i.test(link)) return link;
        const [path, anchor] = link.split('#');
        const file = path ? posix.normalize(posix.join(posix.dirname(from), path)) : from;
        const wanted = anchor ? `${file}#${decodeURIComponent(anchor)}` : file;
        const found = places.get(wanted);
        if (found) return found;
        if (HERE.test(file) && anchor && !path)
            throw new Error(`${from} points to #${anchor}, which is on no page`);
        // A guide without a part begins with its first page.
        if (file === 'docs/guide.md' || file === 'docs/guide.ar.md')
            return places.get([...places.keys()].find((key) => key.startsWith(`${file}#`)));
        return `${GITHUB}/blob/main/${file}${anchor ? `#${anchor}` : ''}`;
    };
}

/** Adapts a part of a document to its new place. */
function rewrite(
    /** @type {string} */ body,
    /** @type {string} */ from,
    /** @type {string} */ target,
    /** @type {(link: string, from: string) => string} */ find,
    /** @type {boolean} */ moves,
) {
    const picture = (/** @type {string} */ path) =>
        relative(dirname(target), join(ROOT, posix.join(posix.dirname(from), path))).replaceAll('\\', '/');
    let isDrawing = false;
    let text = '';
    for (const { line, isCode } of lines(body)) {
        // Drawings made of text are only for GitHub.
        if (/^```mermaid/.test(line)) isDrawing = true;
        if (isDrawing) {
            if (line === '```') isDrawing = false;
            continue;
        }
        if (isCode) {
            text += `${line}\n`;
            continue;
        }
        // The title of the part has become that of the page, so everything below it moves up.
        if (moves && /^###/.test(line)) {
            text += `${line.slice(1)}\n`;
            continue;
        }
        // The readme in Arabic has to say its direction, a page knows it.
        if (/^<\/?div( dir="(rtl|ltr)")?>$/.test(line) || /^<!--.*-->$/.test(line)) continue;
        // What unfolds is one thing, so that it can be let down, see `base.css`.
        if (/^<summary>.*<\/summary>$/.test(line)) {
            text += `${line}\n<div>\n`;
            continue;
        }
        if (line === '</details>') {
            text += `</div>\n${line}\n`;
            continue;
        }
        text += `${line
            .replace(/(!\[[^\]]*\])\(([^)\s]+)\)/g, (_, alt, path) =>
                /^https?:/.test(path) ? `${alt}(${path})` : `${alt}(${picture(path)})`,
            )
            .replace(
                /(^|[^!])(\[(?:[^\][]|\[[^\]]*\])*\])\(([^)\s]+)\)/g,
                (_, before, label, link) => `${before}${label}(${find(link, from)})`,
            )}\n`;
    }
    return text.trim();
}

/** The first sentences of a page, for search engines and for whoever is sent a link. */
function summary(/** @type {string} */ body) {
    const paragraph = body
        .split(/\n{2,}/)
        .find((block) => /^[\p{L}*[]/u.test(block) && plain(block).length > 40);
    const text = plain(paragraph ?? '');
    if (text.length <= 160) return text;
    const cut = text.slice(0, 160);
    const end = Math.max(cut.lastIndexOf('. '), cut.lastIndexOf('؟ '), cut.lastIndexOf('? '));
    return end > 60 ? cut.slice(0, end + 1) : `${cut.slice(0, cut.lastIndexOf(' '))}…`;
}

/** Makes all pages below an address such as `/LANlah`, and returns the menu. */
export async function build(/** @type {string} */ base) {
    const { pages, menu } = await plan();
    const find = guide(pages, base);
    await rm(TARGET, { recursive: true, force: true });
    for (const { document, place, isWhole, language, slug } of pages) {
        const folder = language === 'en' ? '' : language;
        const target = join(TARGET, folder, `${slug}.md`);
        const own = isWhole ? document.parts : [document.parts[place]];
        const whole = own
            .map((/** @type {any} */ part, /** @type {number} */ index) =>
                index ? `## ${part.title}\n${part.body}` : part.body,
            )
            .join('\n');
        // The menu lists the parts already.
        const body = rewrite(
            isWhole ? whole.replace(/^(\s*- \[[^\]]*\]\(#[^)]*\)\n)+/m, '') : whole,
            document.file,
            target,
            find,
            !isWhole,
        );
        const front = {
            title: plain(own[0].title),
            description: summary(body),
            editUrl: `${GITHUB}/edit/main/${document.file}`,
        };
        const head = Object.entries(front).map(([key, value]) => `${key}: ${JSON.stringify(value)}`);
        await mkdir(dirname(target), { recursive: true });
        await writeFile(target, `---\n${head.join('\n')}\n---\n\n${body}\n`);
    }
    return menu;
}
