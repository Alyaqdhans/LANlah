/** What drawings with SVG have in common. */

/** Changes an attribute, and nothing if it is that already. */
export function put(element: Element | null | undefined, name: string, value: string | number) {
    if (element && element.getAttribute(name) !== String(value)) element.setAttribute(name, String(value));
}

/** A dot that runs along a line. The line does not lie below it, but makes room for it. */
export function addDot(into: Element | null): SVGCircleElement {
    const dot = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
    into?.append(dot);
    return dot;
}

/**
 * Moves a dot. It beats like a heart for as long as it is on its way, and a size below 1 lets it go
 * into the line.
 */
export function moveDot(dot: Element, x: number, y: number, r: number, size: number, seconds: number) {
    put(dot, 'cx', x.toFixed(2));
    put(dot, 'cy', y.toFixed(2));
    put(dot, 'r', (r * size * (1 + 0.16 * Math.sin(seconds * 9))).toFixed(2));
    put(dot, 'stroke-width', (3 * size).toFixed(2));
}
