/** Movement as in LANlah, see `crates/lanlah-app/src/ui/motion.rs`. */

/** Whoever does not want movement gets the result at once. */
export const calm = matchMedia('(prefers-reduced-motion: reduce)');

/**
 * A value that is pulled to its target. It can be sent somewhere else at any time and goes there
 * from where it is, as fast as it is.
 */
export class Spring {
    value: number;
    target: number;
    /** How long it takes, in seconds. */
    response: number;
    /** Below this it counts as arrived. */
    readonly #near: number;
    #speed = 0;

    constructor(value: number, response: number, near = 0.3) {
        this.value = value;
        this.target = value;
        this.response = response;
        this.#near = near;
    }

    get rests(): boolean {
        return this.value === this.target && this.#speed === 0;
    }

    /** Is somewhere else at once, and rests there. */
    jump(value: number) {
        this.value = value;
        this.target = value;
        this.#speed = 0;
    }

    /** Is let go with this speed, per second. */
    throw(speed: number) {
        this.#speed = speed;
    }

    /** Goes on for some seconds. How many pictures there are makes no difference. */
    step(seconds: number) {
        if (calm.matches) this.jump(this.target);
        if (this.rests) return;
        const omega = (2 * Math.PI) / this.response;
        const away = this.value - this.target;
        const push = this.#speed + omega * away;
        const decay = Math.exp(-omega * seconds);
        const left = (away + push * seconds) * decay;
        this.#speed = (this.#speed - push * omega * seconds) * decay;
        this.value = this.target + left;
        if (Math.abs(left) < this.#near && Math.abs(this.#speed) < this.#near * 8) this.jump(this.target);
    }
}

/**
 * How far something has come that runs along a line, after a share of its time. It sets off and
 * stops softly, and is equally quick in between.
 */
export function ride(share: number, soft = 0.16): number {
    const t = Math.min(Math.max(share, 0), 1);
    if (t < soft) return t ** 2 / (2 * soft * (1 - soft));
    if (t > 1 - soft) return 1 - (1 - t) ** 2 / (2 * soft * (1 - soft));
    return (t - soft / 2) / (1 - soft);
}

/** Measures the time between pictures. After a pause, movement goes on instead of skipping ahead. */
export class Clock {
    #before: number | undefined;

    seconds(now: number): number {
        const seconds = this.#before === undefined ? 1 / 60 : (now - this.#before) / 1000;
        this.#before = now;
        return Math.min(Math.max(seconds, 0), 0.034);
    }

    /** Nothing moves. The time until something does will not count. */
    rest() {
        this.#before = undefined;
    }
}
