/** Calls LANlah to show a plugin, and says what to do if nobody answers. */

import { isPhone, sends } from './send';

const block = document.querySelector<HTMLAnchorElement>('[data-add]');

if (block) {
    const { elsewhere, elsewhereName } = block.dataset;
    const label = block.querySelector('[data-name]');
    if (sends(block)) {
        // It says so itself.
    } else if (isPhone && elsewhere && label) {
        // There is no LANlah for phones, so nobody would answer.
        block.href = elsewhere;
        label.textContent = elsewhereName ?? label.textContent;
    } else {
        block.addEventListener('click', (event) => {
            // Some browsers leave the page for an address that nobody answers to, and then there
            // is only an error. In a frame that nobody sees, they stay.
            event.preventDefault();
            const frame = document.createElement('iframe');
            frame.hidden = true;
            frame.src = block.href;
            document.body.append(frame);
            setTimeout(() => {
                frame.remove();
            }, 3000);
            document.querySelector('[data-coming] span')?.removeAttribute('hidden');
            document.querySelector('.hope')?.setAttribute('data-goes', '');
            block.removeAttribute('data-goes');
            requestAnimationFrame(() => block.setAttribute('data-goes', ''));
        });
    }
}

export {};
