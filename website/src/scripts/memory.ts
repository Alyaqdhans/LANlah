/** What a page remembers. Some browsers do not let it, and then it simply begins anew. */

/** Until the window is closed. */
export function recall<T>(key: string): T | undefined {
    try {
        return (JSON.parse(sessionStorage.getItem(key) ?? 'null') as T | null) ?? undefined;
    } catch {
        return undefined;
    }
}

export function keep(key: string, value: unknown) {
    try {
        sessionStorage.setItem(key, JSON.stringify(value));
    } catch {
        // The next page does without it.
    }
}
