/** Marks the part of the page that is being read, in the list beside it. */

const links = [...document.querySelectorAll<HTMLAnchorElement>('.rail a[href^="#"]')];
const parts = links.flatMap((link) => {
    const part = document.getElementById(link.hash.slice(1));
    return part ? [{ link, part }] : [];
});

function mark() {
    const end = scrollY + innerHeight >= document.documentElement.scrollHeight - 4;
    const passed = parts.filter(({ part }) => part.getBoundingClientRect().top < innerHeight * 0.4);
    // Nobody has read anything yet at the top, however much of the page is in sight.
    const open = (scrollY < 4 ? parts[0] : end ? parts.at(-1) : passed.at(-1)) ?? parts[0];
    for (const { link } of parts) {
        if (link === open?.link) link.setAttribute('aria-current', 'true');
        else link.removeAttribute('aria-current');
    }
}

addEventListener('scroll', mark, { passive: true });
addEventListener('resize', mark);
mark();
