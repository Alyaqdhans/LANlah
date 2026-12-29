/** Finds pages of the documentation while somebody types. */

interface Hit {
    title: string;
    url: string;
    /** A few words around what was found, which is marked in there. */
    excerpt: string;
}

interface Page extends Omit<Hit, 'title'> {
    meta: { title?: string };
    sub_results: Hit[];
}

interface Pagefind {
    options(options: object): Promise<void>;
    init(): void;
    debouncedSearch(
        text: string,
        options: object,
        wait: number,
    ): Promise<{ results: { data(): Promise<Page> }[] } | null>;
}

/** Pages that are shown. */
const MOST = 9;

class Search extends HTMLElement {
    #index: Promise<Pagefind> | undefined;

    connectedCallback() {
        const input = this.querySelector('input');
        const found = this.querySelector<HTMLElement>('.found');
        if (!input || !found) return;
        const links = () => [...found.querySelectorAll('a')];
        const hint = this.querySelector('kbd');
        if (hint && /Mac/.test(navigator.userAgent)) hint.textContent = '⌘K';
        // The line sees these and rises, see `line.ts`.
        const show = (isOpen: boolean) => {
            this.toggleAttribute('data-found', isOpen);
        };

        // The index is only loaded for somebody who is about to search.
        input.addEventListener('focus', () => void this.#load());
        input.addEventListener('input', () => void this.#look(input.value.trim(), found, show));
        input.addEventListener('focus', () => {
            this.toggleAttribute('data-open', true);
            show(input.value.trim() !== '' && links().length > 0);
        });
        this.addEventListener('focusout', (event) => {
            if (event.relatedTarget instanceof Node && this.contains(event.relatedTarget)) return;
            this.toggleAttribute('data-open', false);
            show(false);
        });
        // Whatever is pressed in there does not take the focus away first.
        found.addEventListener('mousedown', (event) => event.preventDefault());

        this.addEventListener('keydown', (event) => {
            const all = links();
            const place = all.indexOf(document.activeElement as HTMLAnchorElement);
            if (event.key === 'ArrowDown' && 'found' in this.dataset) all[place + 1]?.focus();
            // The first one is above the field, and the way back leads there.
            else if (event.key === 'ArrowUp' && place >= 0) (all[place - 1] ?? input).focus();
            else if (event.key === 'Enter' && place < 0) all[0]?.click();
            else if (event.key === 'Escape') {
                // First what was found goes, and then the field.
                if (place >= 0) input.focus();
                else if (!('found' in this.dataset)) input.blur();
                show(false);
            } else return;
            event.preventDefault();
        });
        addEventListener('keydown', (event) => {
            if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
                event.preventDefault();
                input.focus();
                input.select();
            }
        });
    }

    #load(): Promise<Pagefind> {
        this.#index ??= (async () => {
            const folder = this.dataset['index'] ?? '/pagefind/';
            const pagefind = (await import(/* @vite-ignore */ `${folder}pagefind.js`)) as Pagefind;
            await pagefind.options({ excerptLength: 22 });
            pagefind.init();
            return pagefind;
        })();
        return this.#index;
    }

    async #look(text: string, found: HTMLElement, show: (isOpen: boolean) => void) {
        const list = found.querySelector('ol');
        const remark = found.querySelector('p');
        const status = this.querySelector('[role=status]');
        if (!list || !remark || !status) return;
        if (text === '') return show(false);
        const index = await this.#load().catch(() => undefined);
        const { only } = this.dataset;
        const answer = await index?.debouncedSearch(text, only ? { filters: { kind: only } } : {}, 90);
        // Somebody has gone on typing.
        if (!answer) return;
        const pages = await Promise.all(answer.results.slice(0, MOST).map((result) => result.data()));
        list.replaceChildren(...pages.map(row));
        const { nothing = '', results = '' } = this.dataset;
        remark.textContent = pages.length === 0 ? nothing : '';
        status.textContent = pages.length === 0 ? nothing : `${results} ${pages.length}`;
        const scroller = found.querySelector('.list');
        if (scroller) scroller.scrollTop = 0;
        // Somebody has left in the meantime.
        if (this.contains(document.activeElement)) show(true);
    }
}

/** A page, or the part of it that fits best. */
function row(page: Page): HTMLLIElement {
    const title = page.meta.title ?? '';
    const part = page.sub_results.find((hit) => hit.title !== title) ?? page;
    const isWhole = page.sub_results[0]?.title === title || page.sub_results.length === 0;
    const best = isWhole ? { ...page, title: '' } : { title: '', ...part };
    const item = document.createElement('li');
    const link = document.createElement('a');
    link.href = isWhole ? page.url : best.url;
    const name = document.createElement('strong');
    name.textContent = title;
    link.append(name);
    if (!isWhole && best.title) {
        const where = document.createElement('small');
        where.textContent = best.title;
        link.append(where);
    }
    const words = document.createElement('span');
    // Pagefind has escaped everything but its own marks.
    words.innerHTML = isWhole ? page.excerpt : best.excerpt;
    link.append(words);
    item.append(link);
    return item;
}

customElements.define('lan-search', Search);
