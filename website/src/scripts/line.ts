/**
 * The line of LANlah, around a page.
 *
 * It begins below what is open in the list, runs down between the list and the page, and curls
 * along the lower end. In the application, the copper there reaches as far as missed messages
 * have arrived. Here it reaches as far as somebody has read, and at the end of the page it
 * arrives at the next step.
 */

/** Pulls something to zero, without a jump when it is pushed away again. */
class Pull {
    value = 0;
    #speed = 0;

    /** Goes on for some seconds. Returns whether it is still moving. */
    step(seconds: number): boolean {
        const omega = (2 * Math.PI) / 0.36;
        const push = this.#speed + omega * this.value;
        const decay = Math.exp(-omega * seconds);
        this.#speed = (this.#speed - push * omega * seconds) * decay;
        this.value = (this.value + push * seconds) * decay;
        if (Math.abs(this.value) < 0.3 && Math.abs(this.#speed) < 2) {
            this.value = 0;
            this.#speed = 0;
        }
        return this.value !== 0;
    }
}

const BEND = 18;
const calm = matchMedia('(prefers-reduced-motion: reduce)');

class Line extends HTMLElement {
    readonly #way = new Pull();
    #from: Element | null = null;
    #height: number | undefined;
    #before = 0;
    #asked = 0;

    connectedCallback() {
        const ask = () => this.#ask();
        // The list can be scrolled as well, and that does not bubble.
        addEventListener('scroll', ask, { passive: true, capture: true });
        addEventListener('resize', ask);
        void document.fonts.ready.then(ask);
        const list = document.querySelector('.rail');
        if (list) {
            new ResizeObserver(ask).observe(list);
            const options = { subtree: true, attributeFilter: ['aria-current', 'open'] };
            new MutationObserver(ask).observe(list, options);
        }
        new ResizeObserver(ask).observe(document.body);
        this.#draw(0);
    }

    #ask() {
        if (this.#asked === 0) this.#asked = requestAnimationFrame((now) => this.#draw(now));
    }

    #draw(now: number) {
        this.#asked = 0;
        const line = this.querySelector('path');
        const foot = document.querySelector('.foot');
        const block = document.querySelector('.foot .block');
        if (!line || !foot) return;
        const { clientWidth: width, clientHeight: height, scrollHeight, dir } = document.documentElement;
        // Everything is counted from where reading begins. Arabic is mirrored by the style sheet.
        const start = (box: DOMRect) => (dir === 'rtl' ? width - box.right : box.left);
        const floor = foot.getBoundingClientRect().bottom - parseFloat(getComputedStyle(foot).paddingBottom);
        const bottom = floor - 1.5;
        const list = document.querySelector('.rail');
        const isBeside = list?.checkVisibility() === true && !list.matches(':popover-open');
        const goal = block ? start(block.getBoundingClientRect()) : width;

        let path: string;
        let turn: number;
        if (isBeside) {
            const box = list.getBoundingClientRect();
            const open = list.querySelector('[aria-current]');
            const row = open?.getBoundingClientRect();
            turn = start(box) + box.width - 1.5;
            let top = row ? Math.min(Math.max(row.bottom + 5, 0), bottom - 3 * BEND) : 0;
            if (open !== this.#from) {
                if (this.#from && this.#height !== undefined && !calm.matches)
                    this.#way.value += this.#height - top;
                this.#from = open;
            }
            this.#height = top;
            const seconds = Math.min((now - this.#before) / 1000, 0.034);
            if (this.#way.value !== 0) {
                if (this.#way.step(seconds > 0 ? seconds : 1 / 60)) this.#ask();
                top += this.#way.value;
            }
            this.#before = now;
            path = `M0 ${top}H${turn - BEND}Q${turn} ${top} ${turn} ${top + BEND}`;
        } else {
            // On a small screen it comes down at the side.
            const bar = document.querySelector('.bar')?.getBoundingClientRect();
            turn = parseFloat(getComputedStyle(this).getPropertyValue('--side')) || 12;
            path = `M${turn} ${bar?.bottom ?? 0}`;
        }
        if ('cut' in document.documentElement.dataset) {
            // Nobody can be reached here.
            line.setAttribute('d', `${path}V${height * 0.24}q0 26 -13 44`);
            return;
        }
        path += `V${bottom - BEND}Q${turn} ${bottom} ${turn + BEND} ${bottom}`;
        const way = scrollHeight - height;
        const read = way > 4 ? Math.min(scrollY / way, 1) : 1;
        const reached = turn + BEND + read * Math.max(goal - turn - BEND, 0);
        line.setAttribute('d', `${path}H${reached}`);
        document.documentElement.toggleAttribute('data-read', read > 0.985);
    }
}

customElements.define('lan-line', Line);
