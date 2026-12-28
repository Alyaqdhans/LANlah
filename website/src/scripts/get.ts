/** Offers the file for the system of the visitor. Without scripts, the block leads to all of them. */

const block = document.querySelector<HTMLAnchorElement>('[data-get]');
const about = navigator as Navigator & { userAgentData?: { platform?: string; mobile?: boolean } };
const system = `${about.userAgentData?.platform ?? ''} ${navigator.userAgent}`;
const isPhone = about.userAgentData?.mobile === true || /Android|iPhone|iPad|Mobile/.test(system);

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
    }
}

export {};
