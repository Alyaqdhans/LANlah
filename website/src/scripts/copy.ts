/** A button at every piece of code that copies it, and says that it did. */

const template = document.querySelector<HTMLTemplateElement>('#copy');
const status = document.getElementById('copied');

for (const code of template ? document.querySelectorAll('.sl-markdown-content pre, pre.order') : []) {
    const button = template?.content.firstElementChild?.cloneNode(true);
    if (!(button instanceof HTMLButtonElement)) continue;
    // Around it, because the code itself can be moved sideways.
    const frame = document.createElement('div');
    frame.className = 'code';
    code.replaceWith(frame);
    frame.append(code, button);
    let timer = 0;
    button.addEventListener('click', () => {
        void navigator.clipboard.writeText(code.textContent.trimEnd()).then(() => {
            button.toggleAttribute('data-copied', true);
            if (status) status.textContent = button.dataset['done'] ?? '';
            clearTimeout(timer);
            timer = window.setTimeout(() => {
                button.toggleAttribute('data-copied', false);
                if (status) status.textContent = '';
            }, 1600);
        });
    });
}

export {};
