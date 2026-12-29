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
    title: 'Plugins for LANlah: looks, voices and new things to do',
    description:
        'What others have made for LANlah. GitHub builds all of it from public sources, and every plugin is rated by what it could do at worst.',
    list: 'Kinds of plugins',
    all: 'All plugins',
    headline: 'Make it yours.',
    lead: 'Plugins change how LANlah looks, sounds and works. Each one runs in a closed box and gets only what you allow. Add it with one press, and take it back with another.',
    search: 'Find a plugin',
    nothing: 'There is no list at the moment. LANlah has one of its own, below Settings, Plugins.',
    safety: 'Safety',
    points: (points) => `${points} of 10 points for safety`,
    groups: {
        things: { name: 'Things to do', hint: 'games, lists, reminders' },
        voice: { name: 'Voice', hint: 'other ways to clean and change it' },
        looks: { name: 'Looks and words', hint: 'colours, letters, sounds, languages' },
    },
    count: (count) => (count === 1 ? '1 plugin' : `${count} plugins`),
    rating: {
        name: 'Safety',
        hint: 'what the points mean',
        headline: 'What the points mean.',
    },
    make: {
        name: 'Make one',
        hint: 'Rust, JavaScript, Python, Go',
        headline: 'Make your own.',
        text: [
            'Colours, letters, sounds and languages need no code at all. Everything else can be written in Rust, JavaScript, Python or Go, and one command begins it for you.',
            'Whoever wants to share one only names the place of its source. GitHub builds it, tries it and rates it, and within minutes you know what came of it.',
        ],
        how: 'How to make one',
        add: 'Add yours',
        ask: 'Where is the source of your plugin?',
        send: 'Add it',
    },
    add: 'Add to LANlah',
    asks: 'LANlah asks you before it adds anything.',
    called: 'LANlah shows it to you now. Nothing happens?',
    get: 'Get the newest LANlah',
    file: 'Take the file',
    rests: 'Nobody can add it for now:',
    safe: 'How safe it is',
    more: 'What the points mean',
    wants: 'It would like to',
    wantsNothing: { headline: 'It needs nothing', text: 'There is nothing that you would have to allow.' },
    needs: {
        people: 'See who is there and what they call themselves',
        chats: 'See your conversations and who is in them',
        groups: 'Start and change groups, and add or remove people',
        read: 'Read messages',
        write: 'Write, change and delete messages as you',
        voice: 'See who talks, join, leave and mute you',
        shows: 'See and watch what others show, and end what you show',
        files: 'Read files that were sent, and send some',
        notify: 'Tell you something while you do something else',
        clipboard: 'Put something onto the clipboard, but never read it',
        settings: 'See and change all settings',
        web: 'Talk to',
        'change-sent': 'Look at what you are about to send, change it or stop it',
        'change-shown': 'Change how messages of others look to you',
        'own-voice': 'Work on your voice',
    },
    colours: 'Its colours',
    details: 'Details',
    versions: 'All versions',
    facts: {
        version: 'Version',
        size: 'Size',
        license: 'License',
        author: 'Made by',
        since: 'In the list since',
        servers: 'Talks to',
        hash: 'Fingerprint (BLAKE3)',
    },
    source: 'Source code',
    talk: 'What others say',
    report: 'Report it',
    likes: (count) => (count === 1 ? 'One person likes it' : `${count} people like it`),
};

const ar: Texts = {
    title: 'إضافات LANlah: مظهر وأصوات وأشياء جديدة',
    description:
        'ما صنعه الآخرون من أجل LANlah. يبنيها GitHub كلها من شيفرة منشورة، وتُقيَّم كل إضافة بأسوأ ما تستطيع فعله.',
    list: 'أنواع الإضافات',
    all: 'كل الإضافات',
    headline: 'اجعله كما تحب.',
    lead: 'تغيّر الإضافات مظهر LANlah وأصواته وما يستطيع فعله. تعمل كل واحدة داخل صندوق مغلق ولا تحصل إلا على ما تسمح به. تضيفها بضغطة، وتزيلها بأخرى.',
    search: 'ابحث عن إضافة',
    nothing: 'لا توجد قائمة حاليًا. في LANlah قائمة خاصة به، تجدها في الإعدادات ثم الإضافات.',
    safety: 'الأمان',
    points: (points) => `${points} من 10 نقاط للأمان`,
    groups: {
        things: { name: 'أشياء لتفعلها', hint: 'ألعاب وقوائم وتذكيرات' },
        voice: { name: 'الصوت', hint: 'طرق أخرى لتنقيته وتغييره' },
        looks: { name: 'المظهر والكلمات', hint: 'ألوان وحروف وأصوات ولغات' },
    },
    count: (count) =>
        count === 1
            ? 'إضافة واحدة'
            : count === 2
              ? 'إضافتان'
              : count <= 10
                ? `${count} إضافات`
                : `${count} إضافة`,
    rating: { name: 'الأمان', hint: 'ماذا تعني النقاط', headline: 'ماذا تعني النقاط.' },
    make: {
        name: 'اصنع إضافة',
        hint: '‏Rust وJavaScript وPython وGo',
        headline: 'اصنع إضافتك.',
        text: [
            'الألوان والحروف والأصوات واللغات لا تحتاج إلى أي شيفرة. وكل ما عداها يُكتب بلغة Rust أو JavaScript أو Python أو Go، وأمر واحد يبدؤه لك.',
            'ومن أراد مشاركة إضافته فما عليه إلا أن يذكر مكان شيفرتها. يبنيها GitHub ويجرّبها ويقيّمها، وتعرف النتيجة خلال دقائق.',
        ],
        how: 'كيف تصنع إضافة',
        add: 'أضف إضافتك',
        ask: 'أين شيفرة إضافتك؟',
        send: 'أضفها',
    },
    add: 'أضفها إلى LANlah',
    asks: 'يسألك LANlah قبل أن يضيف أي شيء.',
    called: 'يعرضها LANlah عليك الآن. لم يحدث شيء؟',
    get: 'احصل على أحدث LANlah',
    file: 'خذ الملف',
    rests: 'لا يمكن إضافتها حاليًا:',
    safe: 'مدى أمانها',
    more: 'ماذا تعني النقاط',
    wants: 'تطلب السماح لها بما يلي',
    wantsNothing: { headline: 'لا تطلب شيئًا', text: 'لا يوجد ما تحتاج إلى السماح به.' },
    needs: {
        people: 'معرفة من هو موجود وما اسمه',
        chats: 'رؤية محادثاتك ومن فيها',
        groups: 'إنشاء المجموعات وتغييرها، وإضافة أشخاص أو إزالتهم',
        read: 'قراءة الرسائل',
        write: 'كتابة الرسائل وتعديلها وحذفها باسمك',
        voice: 'معرفة من يتحدث، والانضمام والمغادرة وكتم صوتك',
        shows: 'رؤية ما يعرضه الآخرون ومشاهدته، وإنهاء ما تعرضه',
        files: 'قراءة الملفات المرسلة، وإرسال ملفات',
        notify: 'تنبيهك وأنت منشغل بشيء آخر',
        clipboard: 'وضع شيء في الحافظة، دون قراءتها أبدًا',
        settings: 'رؤية كل الإعدادات وتغييرها',
        web: 'الاتصال بـ',
        'change-sent': 'الاطلاع على ما توشك على إرساله، وتغييره أو منعه',
        'change-shown': 'تغيير مظهر رسائل الآخرين لديك',
        'own-voice': 'معالجة صوتك',
    },
    colours: 'ألوانها',
    details: 'التفاصيل',
    versions: 'كل الإصدارات',
    facts: {
        version: 'الإصدار',
        size: 'الحجم',
        license: 'الترخيص',
        author: 'من صنع',
        since: 'في القائمة منذ',
        servers: 'تتصل بـ',
        hash: 'البصمة (BLAKE3)',
    },
    source: 'الشيفرة المصدرية',
    talk: 'ماذا يقول الآخرون',
    report: 'أبلغ عنها',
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
