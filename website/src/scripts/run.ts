/** Lets the lines of a comparison run to their numbers, once, when somebody sees them. */

import { calm } from './spring';

const tables = calm.matches ? [] : [...document.querySelectorAll('.compare')];
const seen = new IntersectionObserver(
    (all) => {
        for (const { isIntersecting, target } of all) {
            if (!isIntersecting) continue;
            target.removeAttribute('data-waits');
            target.setAttribute('data-runs', '');
            seen.unobserve(target);
        }
    },
    { rootMargin: '0px 0px -25%' },
);
for (const table of tables) {
    // Whatever is in sight already stays as it is.
    if (table.getBoundingClientRect().top < innerHeight) continue;
    table.setAttribute('data-waits', '');
    seen.observe(table);
}
