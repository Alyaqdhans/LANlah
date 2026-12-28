/**
 * The line of LANlah, around a page. There is only one, and nothing ever lies on it.
 *
 * It begins below what is open in the list, runs down between the list and the page, and curls
 * along the lower end. In the application, the copper there reaches as far as missed messages
 * have arrived. Here it reaches as far as somebody has read, and at the end of the page it
 * arrives at the next step. Where somebody searches, it rises over the field and over what was
 * found.
 */

import { keep, recall } from './memory';
import { calm, Clock, Spring } from './spring';

type Point = readonly [x: number, y: number];

/** How round the corners are, as `--bend`. */
const BEND = 18;
/** How long a new colour waits before it sets off, so that the page has changed by then. */
const LATER = 260;
const KEY = 'lanlah-line';

/** How the line was on the page before. */
interface Before {
    /** Where it began, how much of it was copper, and how high it stood above the search. */
    top: number;
    copper: number;
    rise: number;
    /** What was drawn in a window of this size, see `Line.astro`. */
    width: number;
    height: number;
    paths: string[][];
}

/** A way through all of these points with round corners, and how long it is. */
function through(points: readonly Point[]): { path: string; length: number } {
    const parts = points.slice(1).map(([x, y], index) => {
        const [fromX, fromY] = points[index] ?? [x, y];
        const length = Math.hypot(x - fromX, y - fromY);
        const across = length > 0 ? (x - fromX) / length : 0;
        const down = length > 0 ? (y - fromY) / length : 0;
        return { x, y, length, across, down };
    });
    // Two corners share what is between them.
    const room = (index: number) => {
        const isEnd = index === 0 || index === parts.length - 1;
        return (parts[index]?.length ?? 0) / (isEnd ? 1 : 2);
    };
    let path = `M${points[0]?.join(' ')}`;
    let length = 0;
    parts.forEach(({ x, y, length: own, across, down }, index) => {
        const next = parts[index + 1];
        const turn = next ? across * next.down - down * next.across : 0;
        const r = turn === 0 ? 0 : Math.min(BEND, room(index), room(index + 1));
        path += `L${x - across * r} ${y - down * r}`;
        if (next && r > 0) {
            path += `A${r} ${r} 0 0 ${turn > 0 ? 1 : 0} ${x + next.across * r} ${y + next.down * r}`;
        }
        length += own - r * (2 - Math.PI / 2);
    });
    return { path, length };
}

/** A pattern of strokes that only draws these parts of a line. */
function only(parts: readonly (readonly [from: number, to: number])[]): string {
    let place = 0;
    let pattern = '0';
    for (const [from, to] of parts) {
        if (to <= Math.max(from, place)) continue;
        pattern += ` ${Math.max(from, place) - place} ${to - Math.max(from, place)}`;
        place = to;
    }
    return `${pattern} 99999`;
}

export class Line extends HTMLElement {
    /** How far it is from where it should begin. */
    readonly #way = new Spring(0, 0.36);
    /** How high it stands above the field to search in. */
    readonly #rise = new Spring(0, 0.3);
    /** How far the copper has run on to the end of the field, from 0 to 1. */
    readonly #lit = new Spring(0, 0.34, 0.002);
    /** How much of it has been written, from 0 to 1. */
    readonly #written = new Spring(1, 0.9, 0.001);
    /** How much more of it is copper than has been read. It runs back on a new page. */
    readonly #more = new Spring(0, 0.4);
    /** How much of it still has its former colour, from 0 to 1, counted from where it begins. */
    readonly #former = new Spring(0, 0.8, 0.001);
    readonly #clock = new Clock();
    #open: Element | null = null;
    #top: number | undefined;
    #copper: number | undefined;
    #isHere = false;
    #asked = 0;
    #later: ReturnType<typeof setTimeout> | undefined;

    connectedCallback() {
        const ask = () => this.#ask();
        // The list can be scrolled as well, and that does not bubble.
        addEventListener('scroll', ask, { passive: true, capture: true });
        addEventListener('resize', ask);
        void document.fonts.ready.then(ask);
        const list = document.querySelector('.rail');
        const search = document.querySelector('lan-search');
        const sizes = new ResizeObserver(ask);
        const changes = new MutationObserver(ask);
        for (const element of [
            list,
            list?.querySelector('.cloth'),
            document.body,
            search?.querySelector('.list'),
        ]) {
            if (element) sizes.observe(element);
        }
        if (list) changes.observe(list, { subtree: true, attributeFilter: ['aria-current', 'open'] });
        if (search) changes.observe(search, { attributeFilter: ['data-open', 'data-found'] });

        // It comes from where it was on the page before. The first time, it is written.
        const before = recall<Before>(KEY);
        if (before && !calm.matches) {
            this.#top = before.top;
            this.#copper = before.copper;
            this.#rise.value = before.rise;
        } else if (!calm.matches) this.#written.value = 0;
        addEventListener('pagehide', () => {
            const now: Before = {
                top: this.#top ?? 0,
                copper: this.#copper ?? 0,
                rise: this.#rise.value,
                width: innerWidth,
                height: innerHeight,
                paths: [...this.querySelectorAll('path')].map((path) =>
                    ['d', 'stroke-dasharray'].map((name) => path.getAttribute(name) ?? ''),
                ),
            };
            keep(KEY, now);
        });
        this.#draw(performance.now());
    }

    /** Changes its colour, a moment later, from where one writes up to where it begins. */
    recolour(change: () => void) {
        const paths = this.querySelectorAll('path');
        // Whoever changes their mind before it has climbed half way still sees the former one.
        if (this.#former.value < 0.5) {
            const colours = [...paths].slice(0, 2).map((path) => getComputedStyle(path).stroke);
            colours.forEach((colour, index) => paths[index + 2]?.style.setProperty('stroke', colour));
            this.#former.jump(1);
        }
        change();
        this.#former.target = 1;
        clearTimeout(this.#later);
        this.#later = setTimeout(() => {
            this.#former.target = 0;
            this.#ask();
        }, LATER);
        this.#ask();
    }

    #ask() {
        if (this.#asked === 0) this.#asked = requestAnimationFrame((now) => this.#draw(now));
    }

    #draw(now: number) {
        this.#asked = 0;
        const paths = this.querySelectorAll('path');
        const foot = document.querySelector('.foot');
        if (!foot) return;
        const { clientWidth: width, clientHeight: height, scrollHeight, dir } = document.documentElement;
        // Everything is counted from where reading begins. Arabic is mirrored by the style sheet.
        const place = (element: Element) => {
            const box = element.getBoundingClientRect();
            const start = dir === 'rtl' ? width - box.right : box.left;
            return { start, end: start + box.width, top: box.top, bottom: box.bottom, height: box.height };
        };
        const low = place(foot).bottom - parseFloat(getComputedStyle(foot).paddingBottom) - 1.5;
        const block = foot.querySelector('.block:not([hidden])');
        const isThere = block?.checkVisibility({ visibilityProperty: true }) === true;
        const goal = block && isThere ? place(block) : { start: width, end: width };

        const list = document.querySelector('.rail');
        const isBeside = list !== null && getComputedStyle(this).getPropertyValue('--side') === '';
        let turn: number;
        let begin: Point[];
        if (isBeside) {
            const open = list.querySelector('[aria-current]');
            turn = place(list).end - 1.5;
            const top = open ? Math.min(Math.max(place(open).bottom + 5, 0), low - 3 * BEND) : 0;
            if (open !== this.#open || this.#open === null) {
                if (this.#top !== undefined && !calm.matches) this.#way.value += this.#top - top;
                this.#way.target = 0;
                this.#open = open;
            }
            this.#top = top;
            begin = [
                [0, top + this.#way.value],
                [turn, top + this.#way.value],
            ];
        } else {
            // On a small screen it comes down at the side.
            const bar = document.querySelector('.bar')?.getBoundingClientRect();
            turn = parseFloat(getComputedStyle(this).getPropertyValue('--side'));
            begin = [[turn, bar?.bottom ?? 0]];
        }
        if ('cut' in document.documentElement.dataset) {
            // Nobody can be reached here.
            const cut = through([...begin, [turn, height * 0.24]]);
            const until = (cut.length + 60) * this.#former.value;
            for (const path of paths) path.setAttribute('d', `${cut.path}q0 26 -13 44`);
            paths[0]?.setAttribute('stroke-dasharray', only([[until, cut.length + 60]]));
            paths[2]?.setAttribute('stroke-dasharray', only([[0, until]]));
            this.#go(now);
            return;
        }

        const flat = through([...begin, [turn, low], [width, low]]);
        const over = this.#over(low, turn, width, place, isBeside);
        const whole = over ? through([...begin, ...over.points, [width, low]]) : flat;

        // How much of it is copper, first as if it was flat, and then with what it takes to rise.
        const way = scrollHeight - height;
        const read = way > 4 ? Math.min(Math.max(scrollY / way, 0), 1) : 1;
        const from = turn + BEND;
        const reached = from + read * Math.max(goal.start - from, 0);
        const along = (x: number) => {
            const more = whole.length - flat.length;
            const share = over ? Math.min(Math.max((x - over.start) / (over.end - over.start), 0), 1) : 0;
            return flat.length - (width - x) + more * share;
        };
        let copper = along(reached);
        if (over) copper += this.#lit.value * Math.max(along(Math.min(over.end + BEND, width)) - copper, 0);
        if (this.#copper !== undefined && !this.#isHere) {
            this.#more.value = this.#copper - copper;
            this.#more.target = 0;
        }
        this.#isHere = true;
        this.#copper = copper;
        copper = Math.max(copper + this.#more.value, 0);
        const { length } = whole;
        const isRead = read > 0.985;
        // The rest begins where the copper ends, and makes room for a block that is solid.
        const isSolid = block && isThere && (isRead || !block.matches('.step'));
        const gap = along(goal.start);
        const parts = [
            [[0, copper]],
            [
                [copper, isSolid ? gap : length],
                [gap + goal.end - goal.start, length],
            ],
        ] as const;
        // While it is written it ends somewhere, and while its colour changes there are two of them.
        const written = length * this.#written.value;
        const until = length * this.#former.value;
        parts.forEach((part, index) => {
            const between = (from: number, to: number) =>
                only(part.map(([a, b]) => [Math.max(a, from), Math.min(b, to)] as const));
            paths[index]?.setAttribute('stroke-dasharray', between(until, written));
            paths[index + 2]?.setAttribute('stroke-dasharray', between(0, Math.min(until, written)));
        });
        for (const path of paths) path.setAttribute('d', whole.path);
        document.documentElement.toggleAttribute('data-read', isRead);
        this.#go(now);
    }

    /** The way over the field to search in, while it is higher than nothing. */
    #over(
        low: number,
        turn: number,
        width: number,
        place: (element: Element) => { start: number; end: number; height: number },
        isBeside: boolean,
    ): { points: Point[]; start: number; end: number } | undefined {
        const search = document.querySelector<HTMLElement>('lan-search');
        const found = search?.querySelector<HTMLElement>('.found');
        const list = found?.querySelector<HTMLElement>('.list');
        const field = search?.querySelector('label');
        if (!search || !found || !list || !field) return undefined;
        const isOpen = 'open' in search.dataset;
        const base = place(field).height + 3;
        const height = 'found' in search.dataset ? list.offsetHeight : 0;
        this.#rise.target = isOpen ? base + height : 0;
        this.#rise.response = this.#rise.target < this.#rise.value ? 0.22 : 0.3;
        this.#lit.target = isOpen ? 1 : 0;
        const rise = this.#rise.value;
        const above = Math.max(rise - base, 0);
        found.style.setProperty('--rise', `${above}px`);
        found.style.setProperty('--round', `${Math.min(BEND, rise / 2)}px`);
        // What was found goes when it is out of sight.
        if (above > 0) found.hidden = false;
        else if (height === 0) found.hidden = true;
        if (rise <= 0) return undefined;
        const { start, end } = place(found);
        const top = low - rise;
        const right = end > width - 2 * BEND ? width + 2 * BEND : end;
        const down: Point[] = [
            [right, top],
            [right, low],
        ];
        // On a small screen it runs down at the side already, and only turns earlier.
        if (!isBeside) return { points: [[turn, top], ...down], start: turn, end: Math.min(right, width) };
        return { points: [[turn, low], [start, low], [start, top], ...down], start, end: right };
    }

    /** Asks for another picture while something moves. */
    #go(now: number) {
        const all = [this.#way, this.#rise, this.#lit, this.#written, this.#more, this.#former];
        if (all.every((spring) => spring.rests)) {
            this.#clock.rest();
            return;
        }
        const seconds = this.#clock.seconds(now);
        for (const spring of all) spring.step(seconds);
        this.#ask();
    }
}

customElements.define('lan-line', Line);
