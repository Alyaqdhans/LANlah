/**
 * What the documentation consists of, in the order of the menu.
 *
 * Every page is a part of a document in the repository, known by the English title of that part.
 * The Arabic page is the part at the same place in the Arabic document. Without one, the English
 * page is shown there as well.
 */

/** @typedef {{ en: string, ar?: string }} Source Where the documents are, from the root of the repository. */
/** @typedef {{ of: Source, part?: string, slug?: string, isWhole?: boolean }} Page */
/** @typedef {{ label: string, ar: string, folder: string, pages: Page[] }} Group */

const README = { en: 'README.md', ar: 'README.ar.md' };
const GUIDE = { en: 'docs/guide.md', ar: 'docs/guide.ar.md' };
const ARCHITECTURE = { en: 'docs/architecture.md' };

/** @param {Source} of @param {string[]} parts */
const parts = (of, ...parts) => parts.map((part) => ({ of, part }));
/** @param {string} en @param {string} slug */
const whole = (en, slug) => ({ of: { en }, slug, isWhole: true });

/** @type {Group[]} */
export const groups = [
    {
        label: 'Begin',
        ar: 'البداية',
        folder: 'begin',
        pages: [
            ...parts(README, 'Install', 'First steps'),
            ...parts(GUIDE, 'Finding people', 'Virtual networks', 'When something does not work'),
            ...parts(README, 'Questions'),
        ],
    },
    {
        label: 'Talk and show',
        ar: 'التحدث والعرض',
        folder: 'guide',
        pages: parts(GUIDE, 'The line', 'Talking', 'How the connection is doing', 'Showing something'),
    },
    {
        label: 'Write and send',
        ar: 'الكتابة والإرسال',
        folder: 'guide',
        pages: parts(GUIDE, 'Writing', 'Sending files', 'Pictures'),
    },
    {
        label: 'Groups',
        ar: 'المجموعات',
        folder: 'guide',
        pages: parts(
            GUIDE,
            'Groups',
            'Who may do what',
            'Deciding together',
            'When you were away',
            'What nobody can change',
            'When a clock is wrong',
        ),
    },
    {
        label: 'Your computer',
        ar: 'حاسوبك',
        folder: 'guide',
        pages: parts(
            GUIDE,
            'Without the window',
            'Keys',
            'Everything there is to know',
            'Settings',
            'Your data',
            'On another computer',
            'New versions',
            'Removing LANlah',
        ),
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
        label: 'For whoever builds on it',
        ar: 'لمن يبني عليه',
        folder: 'inside',
        pages: [
            ...parts(README, 'Build it yourself'),
            ...parts(
                ARCHITECTURE,
                'Crates',
                'Threads',
                'History that can come from anybody',
                'Voices that arrive on time',
                'Showing something',
                'Files',
                'The start',
                'The window',
                'The desktop',
                'Tests',
            ),
            whole('docs/protocol.md', 'protocol'),
            whole('docs/testing-on-github.md', 'testing-on-github'),
            whole('CHANGELOG.md', 'changes'),
        ],
    },
];
