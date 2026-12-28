/** Switches between day and night, which fade into each other. */

import type { Line } from './line';
import { calm } from './spring';

const root = document.documentElement;

function put(theme: 'light' | 'dark') {
    root.dataset['theme'] = theme;
    try {
        localStorage.setItem('starlight-theme', theme);
    } catch {
        // This browser does not let a page remember anything.
    }
    for (const colour of document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]')) {
        colour.content = theme === 'light' ? '#dfe5e0' : '#182120';
    }
}

for (const button of document.querySelectorAll('[data-theme-switch]')) {
    button.addEventListener('click', () => {
        const change = () => put(root.dataset['theme'] === 'dark' ? 'light' : 'dark');
        if (calm.matches || !('startViewTransition' in document)) return change();
        const line = document.querySelector<Line>('lan-line');
        root.style.setProperty('--former-sheet', getComputedStyle(document.body).backgroundColor);
        const turning = document.startViewTransition(() => {
            if (line) line.recolour(change);
            else change();
        });
        // The old page is a picture now, and the new one comes over it.
        void turning.ready.then(
            () => {
                const pseudoElement = '::view-transition-new(root)';
                root.animate({ opacity: [0, 1] }, { duration: 360, easing: 'ease-in-out', pseudoElement });
            },
            // Whoever presses again has already begun with the next one.
            () => {},
        );
        turning.finished.catch(() => {});
    });
}
