/**
 * What the documentation consists of, in the order of the menu.
 *
 * Every page is a part of a document in the repository, known by the English title of that part.
 * The Arabic page is the part at the same place in the Arabic document. Without one, the English
 * page is shown there as well.
 */

/** @typedef {{ en: string, ar?: string | undefined }} Source Where the documents are, from the root of the repository. */
/** @typedef {{ of: Source, part?: string, slug?: string, isWhole?: boolean }} Page */
/** @typedef {{ label: string, ar: string, folder: string, pages: Page[] }} Group */

const README = { en: 'README.md', ar: 'README.ar.md' };
const GUIDE = { en: 'docs/guide.md', ar: 'docs/guide.ar.md' };
const PLUGINS = { en: 'docs/plugins.md' };
const ARCHITECTURE = { en: 'docs/architecture.md' };

/** @param {Source} of @param {string[]} parts */
const parts = (of, ...parts) => parts.map((part) => ({ of, part }));
/** @param {string} en @param {string} slug @param {string} [ar] */
const whole = (en, slug, ar) => ({ of: { en, ar }, slug, isWhole: true });

/** @type {Group[]} */
export const groups = [
    {
        label: 'Get started',
        ar: 'ابدأ من هنا',
        folder: 'begin',
        pages: [
            ...parts(README, 'Install', 'First steps'),
            ...parts(GUIDE, 'Finding people', 'Virtual networks', 'Troubleshooting'),
            ...parts(README, 'Questions'),
        ],
    },
    {
        label: 'Calls and screens',
        ar: 'المكالمات والشاشات',
        folder: 'guide',
        pages: parts(GUIDE, 'The line', 'Voice calls', 'Connection quality', 'Sharing your screen'),
    },
    {
        label: 'Messages and files',
        ar: 'الرسائل والملفات',
        folder: 'guide',
        pages: parts(GUIDE, 'Writing messages', 'Sending files', 'Pictures', 'Videos'),
    },
    {
        label: 'Groups',
        ar: 'المجموعات',
        folder: 'guide',
        pages: parts(
            GUIDE,
            'Groups',
            'Roles and rights',
            'Votes',
            'Catching up',
            'The message chain',
            'Wrong clocks',
        ),
    },
    {
        label: 'Plugins',
        ar: 'الإضافات',
        folder: 'guide',
        pages: parts(GUIDE, 'Plugins', 'Plugin safety', 'Scripts and other programs'),
    },
    {
        label: 'On your computer',
        ar: 'على جهازك',
        folder: 'guide',
        pages: [
            ...parts(
                GUIDE,
                'Running in the background',
                'Keyboard shortcuts',
                'Technical details',
                'Settings',
                'Your data',
                'Moving to another computer',
                'Updates',
            ),
            whole('CHANGELOG.md', 'whats-new', 'CHANGELOG.ar.md'),
            ...parts(GUIDE, 'Uninstalling LANlah', 'Installing without questions'),
        ],
    },
    {
        label: 'How it works',
        ar: 'كيف يعمل',
        folder: 'inside',
        pages: [
            ...parts(
                README,
                'How it works',
                'Why another chat program',
                'In numbers',
                'Security and privacy',
                'Formats and standards',
            ),
            whole('docs/design.md', 'design'),
        ],
    },
    {
        label: 'Make a plugin',
        ar: 'اصنع إضافة',
        folder: 'make',
        pages: parts(
            PLUGINS,
            'Your first plugin',
            'The plugin.toml file',
            'Actions and events',
            'Panels and pages',
            'Cards',
            'Voice effects and noise removal',
            'Filtering messages',
            'Permissions',
            'API reference',
            'Themes, sounds and languages',
            'Testing',
            'Share it',
            'Limits',
            'API for other programs',
        ),
    },
    {
        label: 'For developers',
        ar: 'للمطوّرين',
        folder: 'inside',
        pages: [
            ...parts(README, 'Build it yourself'),
            ...parts(
                ARCHITECTURE,
                'Crates',
                'Threads',
                'Message history',
                'Voice',
                'Screen sharing',
                'Files',
                'Startup',
                'The window',
                'Plugins',
                'The desktop',
                'Tests',
            ),
            whole('docs/protocol.md', 'protocol'),
            whole('docs/testing-on-github.md', 'testing-on-github'),
        ],
    },
];

/**
 * Pages that had another address before. Links to them still work.
 * @type {Record<string, string>}
 */
export const moved = {
    'begin/when-something-does-not-work': 'begin/troubleshooting',
    'guide/talking': 'guide/voice-calls',
    'guide/how-the-connection-is-doing': 'guide/connection-quality',
    'guide/showing-something': 'guide/sharing-your-screen',
    'guide/writing': 'guide/writing-messages',
    'guide/deciding-together': 'guide/votes',
    'guide/when-you-were-away': 'guide/catching-up',
    'guide/what-nobody-can-change': 'guide/the-message-chain',
    'guide/when-a-clock-is-wrong': 'guide/wrong-clocks',
    'guide/without-the-window': 'guide/running-in-the-background',
    'guide/keys': 'guide/keyboard-shortcuts',
    'guide/everything-there-is-to-know': 'guide/technical-details',
    'guide/on-another-computer': 'guide/moving-to-another-computer',
    'guide/new-versions': 'guide/updates',
    'guide/removing-lanlah': 'guide/uninstalling-lanlah',
    'inside/history-that-can-come-from-anybody': 'inside/message-history',
    'inside/voices-that-arrive-on-time': 'inside/voice',
    'inside/showing-something': 'inside/screen-sharing',
    'inside/the-start': 'inside/startup',
    'inside/changes': 'guide/whats-new',
};
