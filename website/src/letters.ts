/** People as letters, as in LANlah. */

/**
 * How far a letter reaches below its line of writing, relative to its size. They stand on the
 * other line with whatever is lowest. The numbers are from the font.
 */
const DEPTHS: Record<string, number> = { س: 0.256, ن: 0.26, م: 0.168, ع: 0.256, ر: 0.26 };

/** The letter of a name, and how much higher it has to be written to stand on the line. */
export function letterOf(name: string): { letter: string; depth: number } {
    const letter = [...name][0] ?? '';
    return { letter, depth: DEPTHS[letter] ?? 0 };
}
