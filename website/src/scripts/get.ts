/** Offers the file for the system of the visitor. Without scripts, the block leads to all of them. */

const block = document.querySelector<HTMLAnchorElement>('[data-get]');
const about = navigator as Navigator & { userAgentData?: { platform?: string; mobile?: boolean } };
const system = `${about.userAgentData?.platform ?? ''} ${navigator.userAgent}`;
const isPhone = about.userAgentData?.mobile === true || /Android|iPhone|iPad|Mobile/.test(system);

if (block && isPhone && 'share' in navigator) {
    // None of the files is for a phone, but the page can go where they are.
    const label = block.querySelector('[data-name]');
    if (label) label.textContent = block.dataset.send ?? label.textContent;
    block.setAttribute('data-sends', '');
    block.addEventListener('click', (event) => {
        event.preventDefault();
        const url = document.querySelector<HTMLLinkElement>('link[rel=canonical]')?.href ?? location.href;
        // Whoever changes their mind has not done anything wrong.
        navigator.share({ title: document.title, url }).catch(() => undefined);
    });
}

if (block && !isPhone) {
    const kind = /Windows/.test(system)
        ? 'windows'
        : /Mac/.test(system)
          ? 'macos'
          : /Linux/.test(system)
            ? 'linux'
            : undefined;
    const link = kind && block.dataset[kind];
    const read = (name: string) =>
        (JSON.parse(block.dataset[name] ?? '{}') as Record<string, string>)[kind ?? ''];
    const label = block.querySelector('[data-name]');
    const size = document.querySelector('[data-size]');
    if (kind && link && label) {
        block.href = link;
        label.textContent = read('names') ?? label.textContent;
        if (size) size.textContent = read('sizes') ?? size.textContent;
        document.getElementById(`get-${kind}`)?.classList.add('is-yours');
        // A browser says little about it, so the page says that something happens, and what is next.
        if (!link.startsWith('#')) {
            block.addEventListener('click', () => {
                document.querySelector('[data-coming] span')?.removeAttribute('hidden');
                document.querySelector('.hope')?.setAttribute('data-goes', '');
                block.removeAttribute('data-goes');
                requestAnimationFrame(() => block.setAttribute('data-goes', ''));
            });
        }
    }
}

export {};
