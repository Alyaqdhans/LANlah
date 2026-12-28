/** The people on the first page, see `Scene.astro`. */

import type { Line } from './line';
import { calm, Clock, ride, Spring } from './spring';
import { addDot, moveDot, put } from './svg';

/** While the line swings, it is drawn through points that are this far apart. */
const STEP = 6;
/** How quickly a dot runs along it, and how quickly a voice does, per second. */
const SPEED = 420;
const SOUND = 660;
/** How long its waves are, and how high where somebody talks. */
const WAVE = 88;
const LOUD = 8;
/** How often a dot sets off on the line around the page, in seconds. */
const EVERY = 7;
/** It is only something to look at, so a quick screen does not get all of its pictures. */
const PICTURE = 10.5;

interface Person {
    /** How far it is from where the line begins. */
    place: number;
    /** How far the letter reaches to both sides. */
    wide: number;
    group: SVGElement;
    letter: SVGGraphicsElement;
    name: SVGElement;
    /** How far it has come out of the line, from 0 to 1. */
    out: Spring;
    /** Is heard, or has got something, until then. */
    until: number;
}

interface Talk {
    place: number;
    begun: number;
    ends: number;
}

interface Bead {
    from: number;
    to: number;
    begun: number;
    takes: number;
    size: number;
    arrives: () => void;
    dot: SVGElement;
}

/** A place on the line, and where it gives way to. */
interface Point {
    x: number;
    y: number;
    across: number;
    down: number;
}

/** A part of the film: how long it is, and what happens after how many seconds. */
interface Act {
    seconds: number;
    plan: [after: number, act: () => void][];
}

const between = (value: number, from: number, to: number) => Math.min(Math.max(value, from), to);

class Scene extends HTMLElement {
    /** For how long it has been running. */
    #time = 0;
    #plan: { at: number; act: () => void }[] = [];
    #people: Person[] = [];
    #talks: Talk[] = [];
    #beads: Bead[] = [];
    readonly #written = new Spring(0, 1.25, 0.001);
    readonly #screen = new Spring(1, 0.55, 0.002);

    #line!: SVGPathElement;
    /** Its way while nobody talks, how long it is, and what is on it. */
    #still = '';
    #length = 0;
    #points: Point[] = [];

    readonly #clock = new Clock();
    #asked = 0;
    #drawn = 0;
    #waits: ReturnType<typeof setTimeout> | undefined;
    #isSeen = false;
    #isStopped = false;
    /** When the next dot sets off on the line around the page. */
    #next = 3.2;

    connectedCallback() {
        const line = this.querySelector<SVGPathElement>('.line');
        if (!line) return;
        this.#line = line;
        this.#still = line.getAttribute('d') ?? '';
        this.#length = Number(this.dataset['length']);
        for (let index = 0; index * STEP < this.#length + STEP; index += 1) {
            const place = Math.min(index * STEP, this.#length);
            const [from, to] = [line.getPointAtLength(place - 1), line.getPointAtLength(place + 1)];
            const far = Math.hypot(to.x - from.x, to.y - from.y);
            const { x, y } = line.getPointAtLength(place);
            this.#points.push({ x, y, across: (to.y - from.y) / far, down: (from.x - to.x) / far });
        }
        this.#people = [...this.querySelectorAll<SVGGElement>('.person')].flatMap((group, index) => {
            const letter = group.querySelector<SVGTextElement>('.letter');
            const name = group.querySelector<SVGTextElement>('.name');
            if (!letter || !name) return [];
            // Whoever is pressed says something to everybody else.
            group.addEventListener('pointerdown', () => this.#greet(index));
            const place = Number(group.dataset['place']);
            return [{ place, wide: 0, group, letter, name, out: new Spring(0, 0.42, 0.002), until: 0 }];
        });
        this.querySelectorAll('[data-act]').forEach((button, index) => {
            button.addEventListener('click', () => {
                this.#stop(false);
                this.#play(index);
            });
        });
        this.querySelector('[data-stop]')?.addEventListener('click', () => this.#stop(!this.#isStopped));
        // How wide a letter is can only be measured once there is a font.
        void document.fonts.ready.then(() => {
            for (const person of this.#people) person.wide = person.letter.getBBox().width / 2;
        });

        if (calm.matches) this.#rest();
        else {
            // First the line is written, and everybody comes out of it.
            this.#screen.jump(0);
            this.#plan = [
                { at: 0.3, act: () => (this.#written.target = 1) },
                { at: 2.1, act: () => this.#play(0) },
            ];
        }
        calm.addEventListener('change', () => (calm.matches ? this.#rest() : this.#play(0)));
        // Nobody has to draw what nobody sees.
        const seen = new IntersectionObserver(
            ([entry]) => {
                this.#isSeen = entry?.isIntersecting ?? false;
                this.#ask();
            },
            { threshold: 0.3 },
        );
        seen.observe(this);
        this.#draw();
    }

    /** A picture with everything in it, for whoever does not want movement. */
    #rest() {
        this.#written.jump(1);
        this.#screen.jump(1);
        for (const person of this.#people) person.out.jump(1);
        this.#talks = [];
        for (const { dot } of this.#beads.splice(0)) dot.remove();
        this.#draw();
    }

    #stop(isStopped: boolean) {
        this.#isStopped = isStopped;
        put(this.querySelector('[data-stop]'), 'aria-pressed', String(isStopped));
        if (isStopped) document.querySelector<Line>('lan-line')?.settle();
        else this.#ask();
    }

    /** Shows a part of the film from its beginning. Whatever is on its way still arrives. */
    #play(index: number) {
        this.querySelectorAll('[data-act]').forEach((button, other) => {
            if (other === index) button.setAttribute('aria-current', 'true');
            else button.removeAttribute('aria-current');
        });
        for (const talk of this.#talks) talk.ends = Math.min(talk.ends, this.#time + 0.1);
        this.#screen.target = 0;
        const acts = [this.#voices, this.#screens, this.#files, this.#messages];
        const { plan, seconds } = acts[index]?.call(this) ?? { plan: [], seconds: 0 };
        this.#plan = plan.map(([after, act]) => ({ at: this.#time + after, act }));
        this.#plan.push({ at: this.#time + seconds, act: () => this.#play((index + 1) % acts.length) });
        this.#ask();
    }

    #voices(): Act {
        const plan: Act['plan'] = [
            [0.1, () => this.#talk(0, 1.7)],
            [2.6, () => this.#talk(3, 1)],
            [3.9, () => this.#talk(1, 1.4)],
        ];
        return { seconds: 6.6, plan };
    }

    /** Somebody shows something, and it keeps running to everybody. */
    #screens(): Act {
        const pictures = Array.from({ length: 7 }, (_, index): Act['plan'][number] => [
            0.8 + index * 0.42,
            () => {
                this.#send(3, 0, 0.72);
                this.#send(3, 4, 0.72);
            },
        ]);
        const plan: Act['plan'] = [
            [0.1, () => (this.#screen.target = 1)],
            ...pictures,
            [5.4, () => (this.#screen.target = 0)],
        ];
        return { seconds: 6.4, plan };
    }

    /** Everybody gets another part, and then they swap them. */
    #files(): Act {
        const swap = (...pairs: [from: number, to: number][]) => {
            return () => pairs.forEach(([from, to]) => this.#send(from, to, 0.85));
        };
        const plan: Act['plan'] = [
            [0.1, swap([0, 4])],
            [0.3, swap([0, 3])],
            [0.5, swap([0, 2])],
            [0.7, swap([0, 1])],
            [3.5, swap([4, 3], [1, 2])],
            [4.5, swap([3, 4], [2, 1])],
            [5.5, swap([3, 2])],
        ];
        return { seconds: 7.2, plan };
    }

    #messages(): Act {
        const plan: Act['plan'] = [
            [0.1, () => this.#send(0, 2)],
            [2.3, () => this.#send(2, 0)],
            [4.6, () => this.#send(4, 0)],
        ];
        return { seconds: 8.4, plan };
    }

    #greet(index: number) {
        if (calm.matches) return;
        this.#stop(false);
        this.#talk(index, 0.5);
    }

    #talk(index: number, seconds: number) {
        const person = this.#people[index];
        if (!person) return;
        this.#talks.push({ place: person.place, begun: this.#time, ends: this.#time + seconds });
        person.until = this.#time + seconds;
    }

    #send(from: number, to: number, size = 1) {
        const [sender, receiver] = [this.#people[from], this.#people[to]];
        if (!sender || !receiver) return;
        const dot = addDot(this.querySelector('.beads'));
        const takes = 0.35 + Math.abs(receiver.place - sender.place) / SPEED;
        // Whoever gets something looks up.
        const arrives = () => (receiver.until = Math.max(receiver.until, this.#time + 0.35));
        const [place, goal] = [sender.place, receiver.place];
        this.#beads.push({ from: place, to: goal, begun: this.#time, takes, size, arrives, dot });
    }

    /** Asks for another picture, now or when something happens again. */
    #ask() {
        clearTimeout(this.#waits);
        if (this.#asked === 0) this.#asked = requestAnimationFrame((now) => this.#go(now));
    }

    #go(now: number) {
        this.#asked = 0;
        if (!this.#isSeen || this.#isStopped || calm.matches) return this.#clock.rest();
        if (now - this.#drawn < PICTURE) return this.#ask();
        this.#drawn = now;
        const seconds = this.#clock.seconds(now);
        this.#time += seconds;
        while ((this.#plan[0]?.at ?? Infinity) <= this.#time) this.#plan.shift()?.act();
        if (this.#time >= this.#next) {
            // On the line around the page, one leads to where LANlah is.
            document.querySelector<Line>('lan-line')?.send();
            this.#next = this.#time + EVERY;
        }
        const springs = [this.#written, this.#screen, ...this.#people.map(({ out }) => out)];
        for (const spring of springs) spring.step(seconds);
        const written = this.#written.value * this.#length;
        for (const person of this.#people) {
            if (written > person.place) person.out.target = 1;
            person.group.classList.toggle('is-heard', person.until > this.#time);
        }
        // A voice is over when the last of it has passed everybody.
        this.#talks = this.#talks.filter(({ ends }) => this.#time < ends + this.#length / SOUND);
        this.#draw();

        const isMoving =
            this.#talks.length > 0 ||
            this.#beads.length > 0 ||
            this.#screen.value > 0 ||
            springs.some(({ rests }) => !rests) ||
            this.#people.some(({ until }) => until > this.#time);
        if (isMoving) return this.#ask();
        const wait = Math.max(Math.min(this.#plan[0]?.at ?? Infinity, this.#next) - this.#time, 0);
        this.#clock.rest();
        this.#waits = setTimeout(() => {
            this.#time += wait;
            this.#ask();
        }, wait * 1000);
    }

    /** How far the line is from where it rests, at this place. */
    #swing(place: number): number {
        return this.#talks.reduce((sum, talk) => {
            // It is smooth where somebody stands, and gets quieter on its way.
            const way = Math.hypot(place - talk.place, 30) - 30;
            const said = this.#time - talk.begun - way / SOUND;
            const long = talk.ends - talk.begun;
            if (said <= 0 || said >= long) return sum;
            const begins = Math.min(said / 0.16, (long - said) / 0.16, 1);
            const speaks = 0.62 + 0.38 * Math.sin(said * 9.4) * Math.sin(said * 4.3 + 1);
            const quiet = 0.3 + 0.7 * Math.exp(-way / 260);
            return sum + LOUD * begins * speaks * quiet * Math.sin((said * SOUND * 2 * Math.PI) / WAVE);
        }, 0);
    }

    /** Where something is that has come so far on the line, however it swings. */
    #at(place: number): { x: number; y: number } {
        const index = between(Math.floor(place / STEP), 0, this.#points.length - 2);
        const [one, other] = [this.#points[index], this.#points[index + 1]];
        if (!one || !other) return { x: 0, y: 0 };
        const share = place / STEP - index;
        const mix = (key: keyof Point) => one[key] + (other[key] - one[key]) * share;
        const swing = this.#swing(place);
        return { x: mix('x') + mix('across') * swing, y: mix('y') + mix('down') * swing };
    }

    #draw() {
        const isHeard = this.#talks.length > 0;
        const points = isHeard
            ? this.#points.map(({ x, y, across, down }, index) => {
                  const swing = this.#swing(index * STEP);
                  return `${(x + across * swing).toFixed(1)} ${(y + down * swing).toFixed(1)}`;
              })
            : [];
        put(this.#line, 'd', isHeard ? `M${points.join('L')}` : this.#still);
        const written = this.#written.value;
        put(this.#line, 'stroke-dasharray', written < 1 ? `${written * this.#length} 99999` : 'none');

        // Whoever stands on it goes with it.
        for (const { place, group, letter, name, out } of this.#people) {
            const down = this.#points[Math.round(place / STEP)]?.down ?? 0;
            put(group, 'transform', `translate(0 ${isHeard ? down * this.#swing(place) : 0})`);
            const hidden = 1 - between(out.value, 0, 1);
            put(letter, 'transform', `translate(0 ${hidden * 108})`);
            put(name, 'transform', `translate(0 ${hidden * -32})`);
        }

        this.#beads = this.#beads.filter((bead) => {
            const { from, to, begun, takes, dot } = bead;
            const share = (this.#time - begun) / takes;
            if (share >= 1) {
                bead.arrives();
                dot.remove();
                return false;
            }
            const place = from + (to - from) * ride(share);
            const { x, y } = this.#at(place);
            // Where somebody stands on the line, it goes through it.
            const edges = this.#people.map((person) => Math.abs(place - person.place) - person.wide);
            const size = between(Math.min(...edges) / 14, 0, 1);
            moveDot(dot, x, y, 7 * bead.size, size, this.#time - begun);
            return true;
        });

        const shown = this.#screen.value;
        const screen = this.querySelector<SVGGElement>('.screen');
        put(screen, 'visibility', shown > 0.01 ? 'visible' : 'hidden');
        const hangs = Number(screen?.dataset['height']) * (shown - 1);
        put(this.querySelector('.unrolled'), 'transform', `translate(0 ${hangs})`);
        put(this.querySelector('.pole'), 'transform', `translate(0 ${hangs})`);
        if (shown === 0) return;
        // It is a film, so it moves on.
        const pan = Math.sin(this.#time / 3) * 46;
        put(this.querySelector('.far'), 'transform', `translate(${pan * 0.5} 0)`);
        put(this.querySelector('.near'), 'transform', `translate(${pan} 0)`);
    }
}

customElements.define('lan-scene', Scene);
