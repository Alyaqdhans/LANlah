/**
 * Everything that is written around plugins, in English and Arabic side by side. What one of them
 * may do is said with the words of LANlah itself, see `Need` in `ui/i18n.rs`.
 */

import type { Language } from '../words';
import type { Group } from './list';

interface Texts {
    title: string;
    description: string;
    list: string;
    all: string;
    headline: string;
    lead: string;
    search: string;
    nothing: string;
    /** What the numbers at the end of every row are. */
    safety: string;
    points: (points: number) => string;
    groups: Record<Group, { name: string; hint: string }>;
    count: (count: number) => string;
    rating: { name: string; hint: string; headline: string };
    make: {
        name: string;
        hint: string;
        headline: string;
        text: string[];
        how: string;
        add: string;
        /** Above the field for the address of its source, and behind it. */
        ask: string;
        send: string;
    };
    add: string;
    asks: string;
    /** Takes its place once LANlah has been called. */
    called: string;
    get: string;
    file: string;
    rests: string;
    /** What one of them may do, in the list and at the top of its page. */
    permissions: (count: number) => string;
    safe: string;
    more: string;
    wants: string;
    /** The same for one that needs nothing, and what that means. */
    wantsNothing: { headline: string; text: string };
    needs: Record<string, string>;
    /** Above the colours that it brings. */
    colours: string;
    details: string;
    versions: string;
    facts: Record<'version' | 'size' | 'license' | 'author' | 'since' | 'servers' | 'hash', string>;
    source: string;
    talk: string;
    report: string;
    likes: (count: number) => string;
}

const en: Texts = {
    title: 'Plugins for LANlah: looks, voice effects and new things to do',
    description:
        'Add something new to LANlah. GitHub builds every plugin from its public source, and each one has a safety score that tells you what it could do.',
    list: 'Kinds of plugins',
    all: 'All plugins',
    headline: 'Make it yours, with plugins.',
    lead: 'Plugins change how LANlah looks, sounds and works. They run in a sandbox and can only do what you allow. One click adds a plugin, and another one removes it.',
    search: 'Find a plugin',
    nothing: 'The list can’t be loaded right now. You can also find it in LANlah, under Settings, Plugins.',
    safety: 'Safety',
    points: (points) => `Safety: ${points} out of 10`,
    groups: {
        things: { name: 'Things to do', hint: 'games, lists, reminders' },
        voice: { name: 'Voice', hint: 'effects and noise removal' },
        looks: { name: 'Looks and languages', hint: 'colours, fonts, sounds, languages' },
    },
    count: (count) => (count === 1 ? '1 plugin' : `${count} plugins`),
    rating: {
        name: 'Safety',
        hint: 'what the score means',
        headline: 'What the score means.',
    },
    make: {
        name: 'Make your own',
        hint: 'Rust, JavaScript, Python, Go',
        headline: 'Make your own.',
        text: [
            'Colours, fonts, sounds and languages don’t need any code. For everything else you can use Rust, JavaScript, Python or Go, and one command gives you a working project to start from.',
            'To share your plugin, just enter the address of its source code. GitHub builds it, tests it and gives it a score, and you have an answer within minutes.',
        ],
        how: 'Your first plugin, step by step',
        add: 'Share yours',
        ask: 'Where is the source code of your plugin?',
        send: 'Send it in',
    },
    add: 'Add to LANlah',
    asks: 'LANlah asks you before it adds anything.',
    called: 'Have a look at LANlah. Nothing there?',
    get: 'Get the latest version',
    file: 'Download the file',
    rests: 'This plugin is paused for now:',
    permissions: (count) =>
        count === 0
            ? 'Needs no permissions'
            : count === 1
              ? 'Asks for 1 permission'
              : `Asks for ${count} permissions`,
    safe: 'How safe it is',
    more: 'What the score means',
    wants: 'It asks for permission to',
    wantsNothing: { headline: 'It needs no permissions', text: 'There is nothing you have to allow.' },
    needs: {
        people: "See who is online and what they're called",
        chats: 'See your conversations and who is in them',
        groups: 'Start and change groups, and add or remove people',
        read: 'Read messages',
        write: 'Write, change and delete messages as you',
        voice: 'See who is talking, join and leave calls, and mute you',
        shows: 'See and watch what others share, and stop what you share',
        files: 'Read files that were sent, and send files',
        notify: "Notify you while you're doing something else",
        clipboard: 'Copy something to the clipboard, but never read it',
        settings: 'See and change all settings',
        web: 'Connect to',
        'change-sent': "See what you're about to send, change it or stop it",
        'change-shown': "Change how other people's messages look to you",
        'own-voice': 'Process your voice',
    },
    colours: 'Its colours',
    details: 'Details',
    versions: 'All versions',
    facts: {
        version: 'Version',
        size: 'Size',
        license: 'License',
        author: 'Made by',
        since: 'Listed since',
        servers: 'Talks to',
        hash: 'Fingerprint (BLAKE3)',
    },
    source: 'Source code',
    talk: 'Reviews',
    report: 'Report a problem',
    likes: (count) => (count === 1 ? 'One person likes it' : `${count} people like it`),
};

const ar: Texts = {
    title: 'إضافات LANlah: مظاهر ومؤثرات صوتية وأشياء جديدة',
    description:
        'أضف شيئًا جديدًا إلى LANlah. يبني GitHub كل إضافة من شيفرتها المنشورة، ولكل واحدة درجة أمان تخبرك بما تستطيع فعله.',
    list: 'أنواع الإضافات',
    all: 'كل الإضافات',
    headline: 'اجعله على ذوقك بالإضافات.',
    lead: 'تغيّر الإضافات مظهر LANlah وأصواته وطريقة عمله. تعمل في بيئة معزولة ولا تفعل إلا ما تسمح به. تضيفها بضغطة، وتزيلها بضغطة.',
    search: 'ابحث عن إضافة',
    nothing: 'تعذّر تحميل القائمة الآن. تجدها أيضًا داخل LANlah، في الإعدادات ثم الإضافات.',
    safety: 'الأمان',
    points: (points) => `درجة الأمان: ${points} من 10`,
    groups: {
        things: { name: 'أدوات وألعاب', hint: 'نرد وقوائم وتذكيرات' },
        voice: { name: 'الصوت', hint: 'مؤثرات وإزالة ضجيج' },
        looks: { name: 'المظهر واللغات', hint: 'ألوان وخطوط وأصوات ولغات' },
    },
    count: (count) =>
        count === 1
            ? 'إضافة واحدة'
            : count === 2
              ? 'إضافتان'
              : count <= 10
                ? `${count} إضافات`
                : `${count} إضافة`,
    rating: { name: 'الأمان', hint: 'ماذا تعني الدرجة', headline: 'ماذا تعني درجة الأمان؟' },
    make: {
        name: 'اصنع إضافة',
        hint: '‏Rust وJavaScript وPython وGo',
        headline: 'اصنع إضافتك.',
        text: [
            'الألوان والخطوط والأصوات واللغات لا تحتاج إلى برمجة. ولكل ما عداها استخدم Rust أو JavaScript أو Python أو Go، وأمر واحد يعطيك مشروعًا جاهزًا تبدأ منه.',
            'ولنشر إضافتك أدخل عنوان شيفرتها فقط. يبنيها GitHub ويختبرها ويعطيها درجة، ويصلك الرد خلال دقائق.',
        ],
        how: 'إضافتك الأولى خطوة بخطوة',
        add: 'انشر إضافتك',
        ask: 'أين شيفرة إضافتك؟',
        send: 'أرسلها',
    },
    add: 'أضفها إلى LANlah',
    asks: 'يسألك LANlah قبل أن يضيف أي شيء.',
    called: 'انظر إلى نافذة LANlah. لا شيء هناك؟',
    get: 'نزّل أحدث إصدار',
    file: 'نزّل الملف',
    rests: 'هذه الإضافة موقوفة مؤقتًا:',
    permissions: (count) =>
        count === 0
            ? 'لا تطلب أي صلاحية'
            : count === 1
              ? 'تطلب صلاحية واحدة'
              : count === 2
                ? 'تطلب صلاحيتين'
                : count <= 10
                  ? `تطلب ${count} صلاحيات`
                  : `تطلب ${count} صلاحية`,
    safe: 'مدى أمانها',
    more: 'ماذا تعني الدرجة',
    wants: 'تطلب إذنك في',
    wantsNothing: { headline: 'لا تطلب أي صلاحية', text: 'ليس هناك ما يحتاج إلى موافقتك.' },
    needs: {
        people: 'معرفة من هو متصل وما اسمه',
        chats: 'رؤية محادثاتك ومن فيها',
        groups: 'إنشاء المجموعات وتغييرها، وإضافة أشخاص أو إزالتهم',
        read: 'قراءة الرسائل',
        write: 'كتابة الرسائل وتعديلها وحذفها باسمك',
        voice: 'معرفة من يتحدث، ودخول المكالمات ومغادرتها، وكتم صوتك',
        shows: 'رؤية ما يشاركه الآخرون ومشاهدته، وإيقاف ما تشاركه',
        files: 'قراءة الملفات المرسلة، وإرسال ملفات',
        notify: 'إرسال إشعارات إليك وأنت مشغول بشيء آخر',
        clipboard: 'النسخ إلى الحافظة، دون قراءتها أبدًا',
        settings: 'رؤية كل الإعدادات وتغييرها',
        web: 'الاتصال بـ',
        'change-sent': 'رؤية ما توشك على إرساله، وتغييره أو منعه',
        'change-shown': 'تغيير شكل رسائل الآخرين لديك',
        'own-voice': 'معالجة صوتك',
    },
    colours: 'ألوانها',
    details: 'التفاصيل',
    versions: 'كل الإصدارات',
    facts: {
        version: 'الإصدار',
        size: 'الحجم',
        license: 'الترخيص',
        author: 'المطوّر',
        since: 'منشورة منذ',
        servers: 'تتصل بـ',
        hash: 'البصمة (BLAKE3)',
    },
    source: 'الشيفرة المصدرية',
    talk: 'آراء المستخدمين',
    report: 'أبلغ عن مشكلة',
    likes: (count) =>
        count === 1
            ? 'أعجبت شخصًا واحدًا'
            : count === 2
              ? 'أعجبت شخصين'
              : count <= 10
                ? `أعجبت ${count} أشخاص`
                : `أعجبت ${count} شخصًا`,
};

export const texts: Record<Language, Texts> = { en, ar };
