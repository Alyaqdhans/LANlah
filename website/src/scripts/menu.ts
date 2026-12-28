/**
 * The list on a small screen is a blind. A press on something in it rolls it up, and so does one
 * next to it. Its rod can be taken: the blind follows the hand, and goes on from there.
 */

const menu = document.getElementById('menu');
const grip = menu?.querySelector<HTMLElement>('.grip');

menu?.addEventListener('click', (event) => {
    const { target } = event;
    const isDone = target === menu || (target instanceof Element && target.closest('a') !== null);
    if (isDone && menu.matches(':popover-open')) menu.hidePopover();
});

if (menu && grip) {
    /** Where the hand has been, not longer than a moment ago. */
    let trail: { y: number; at: number }[] = [];
    let start = 0;

    grip.addEventListener('pointerdown', (event) => {
        // Otherwise a mouse would mark the text above.
        event.preventDefault();
        grip.setPointerCapture(event.pointerId);
        start = event.clientY;
        trail = [{ y: start, at: event.timeStamp }];
        menu.toggleAttribute('data-held', true);
    });
    grip.addEventListener('pointermove', (event) => {
        if (trail.length === 0) return;
        const { clientY: y, timeStamp: at } = event;
        trail = [...trail.filter((place) => at - place.at < 80), { y, at }];
        const pull = y - start;
        // There is no more of it, so it only gives way a little.
        menu.style.setProperty('--pull', `${pull > 0 ? pull ** 0.7 : pull}px`);
    });
    const leave = (event: PointerEvent) => {
        const last = trail.at(-1);
        if (!last) return;
        const pull = last.y - start;
        // Whoever has stopped before letting go is not in a hurry any more.
        const [first = last] = trail.filter((place) => event.timeStamp - place.at < 80);
        const speed = last.at > first.at ? (last.y - first.y) / (last.at - first.at) : 0;
        // Where it would come to rest decides. Whoever only presses wants it to go as well.
        const isTap = Math.abs(pull) < 4 && event.type === 'pointerup';
        const goes = isTap || pull + speed * 120 < -menu.clientHeight * 0.3;
        trail = [];
        menu.toggleAttribute('data-held', false);
        if (goes) menu.hidePopover();
        menu.style.removeProperty('--pull');
    };
    grip.addEventListener('pointerup', leave);
    grip.addEventListener('pointercancel', leave);
}

export {};
