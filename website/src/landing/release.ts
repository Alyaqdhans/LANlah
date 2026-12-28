/**
 * The newest release, read from GitHub while the site is built. The site is built again after
 * every release, so sizes and checksums always belong to the files.
 */

export type System = 'windows' | 'macos' | 'linux';

export interface File {
    kind: string;
    system: System;
    name: string;
    link: string;
    /** Such as `19 MB`. */
    size: string;
    sum: string | undefined;
    /** Such as `ARM64`, where there are several. */
    processor: string | undefined;
}

export interface Release {
    version: string;
    files: File[];
}

const KINDS: [RegExp, string, System][] = [
    [/setup\.exe$/, 'setup', 'windows'],
    [/\.msi$/, 'msi', 'windows'],
    [/windows.*\.zip$/, 'zip', 'windows'],
    [/\.dmg$/, 'dmg', 'macos'],
    [/\.AppImage$/, 'appimage', 'linux'],
    [/\.deb$/, 'deb', 'linux'],
    [/\.rpm$/, 'rpm', 'linux'],
    [/linux.*\.tar\.gz$/, 'tar', 'linux'],
];

interface Asset {
    name: string;
    size: number;
    digest?: string | null;
    browser_download_url: string;
}

async function read(): Promise<Release | undefined> {
    const token = process.env['GITHUB_TOKEN'];
    const answer = await fetch('https://api.github.com/repos/Alyaqdhans/LANlah/releases/latest', {
        headers: { 'User-Agent': 'lanlah-dev', ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    });
    if (!answer.ok) throw new Error(`GitHub answers with ${answer.status}`);
    const { tag_name: tag, assets } = (await answer.json()) as { tag_name: string; assets: Asset[] };
    const files = assets.flatMap((asset): File[] => {
        const [, kind, system] = KINDS.find(([pattern]) => pattern.test(asset.name)) ?? [];
        if (!kind || !system) return [];
        const isArm = /aarch64|arm64/.test(asset.name);
        return [
            {
                kind,
                system,
                name: asset.name,
                link: asset.browser_download_url,
                size: `${Math.round(asset.size / 1e6)} MB`,
                sum: asset.digest?.replace(/^sha256:/, ''),
                processor: system === 'linux' ? (isArm ? 'ARM64' : 'x86-64') : undefined,
            },
        ];
    });
    const rank = (file: File) =>
        KINDS.findIndex(([, kind]) => kind === file.kind) * 2 + (file.processor === 'ARM64' ? 1 : 0);
    files.sort((a, b) => rank(a) - rank(b));
    return { version: tag.replace(/^v/, ''), files };
}

/** What can be downloaded. Without a network there is nothing, unless the site is to be published. */
export const release = await read().catch((error: unknown) => {
    if (process.env['CI']) throw error;
    console.warn('The newest release is not known:', error);
    return undefined;
});
