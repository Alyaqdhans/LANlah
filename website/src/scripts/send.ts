/** On a phone, none of the files is of any use, but the page can go where they are. */

const about = navigator as Navigator & { userAgentData?: { mobile?: boolean } };

export const isPhone =
    about.userAgentData?.mobile === true || /Android|iPhone|iPad|Mobile/.test(navigator.userAgent);

/** Lets the next step send this page to somewhere else. Not every browser can do that. */
export function sends(block: HTMLAnchorElement): boolean {
    if (!isPhone || !('share' in navigator)) return false;
    const label = block.querySelector('[data-name]');
    if (label) label.textContent = block.dataset['send'] ?? label.textContent;
    block.setAttribute('data-sends', '');
    block.addEventListener('click', (event) => {
        event.preventDefault();
        const url = document.querySelector<HTMLLinkElement>('link[rel=canonical]')?.href ?? location.href;
        // Whoever changes their mind has not done anything wrong.
        navigator.share({ title: document.title, url }).catch(() => undefined);
    });
    return true;
}
