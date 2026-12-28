/** Ways with round corners, as every line of LANlah has them. */

export type Point = readonly [x: number, y: number];

/** How round the corners are, as `--bend`. */
export const BEND = 18;

/** A way through all of these points with round corners, and how long it is. */
export function through(points: readonly Point[]): { path: string; length: number } {
    const parts = points.slice(1).map(([x, y], index) => {
        const [fromX, fromY] = points[index] ?? [x, y];
        const length = Math.hypot(x - fromX, y - fromY);
        const across = length > 0 ? (x - fromX) / length : 0;
        const down = length > 0 ? (y - fromY) / length : 0;
        return { x, y, length, across, down };
    });
    // Two corners share what is between them.
    const room = (index: number) => {
        const isEnd = index === 0 || index === parts.length - 1;
        return (parts[index]?.length ?? 0) / (isEnd ? 1 : 2);
    };
    let path = `M${points[0]?.join(' ')}`;
    let length = 0;
    parts.forEach(({ x, y, length: own, across, down }, index) => {
        const next = parts[index + 1];
        const turn = next ? across * next.down - down * next.across : 0;
        const r = turn === 0 ? 0 : Math.min(BEND, room(index), room(index + 1));
        path += `L${x - across * r} ${y - down * r}`;
        if (next && r > 0) {
            path += `A${r} ${r} 0 0 ${turn > 0 ? 1 : 0} ${x + next.across * r} ${y + next.down * r}`;
        }
        length += own - r * (2 - Math.PI / 2);
    });
    return { path, length };
}
