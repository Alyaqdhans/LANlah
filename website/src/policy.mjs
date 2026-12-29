/**
 * What a browser may load: nothing from anywhere else. The page says so to its visitors, and
 * with this the browser makes sure of it.
 */
export const POLICY = [
    "default-src 'self'",
    // The theme is put on before anything is drawn, and the search is written in WebAssembly.
    "script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data:",
    // Only to call LANlah itself, see `scripts/add.ts`.
    'frame-src lanlah:',
    "object-src 'none'",
    "base-uri 'none'",
    // A plugin is added with a form on GitHub, and this site only fills in the first line of it.
    'form-action https://github.com',
].join('; ');
