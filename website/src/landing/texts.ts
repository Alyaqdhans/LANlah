/**
 * Everything that is written on the landing page, in English and Arabic side by side. Whatever is
 * missing in one language does not compile.
 *
 * All numbers are measured. The readme says how, in "In numbers", and so does the architecture in
 * "When one line is not enough".
 */

import type { Language } from '../words';

export type Part =
    'talk' | 'show' | 'write' | 'send' | 'decide' | 'change' | 'numbers' | 'between' | 'get' | 'questions';

interface Texts {
    title: string;
    description: string;
    list: string;
    headline: string;
    lead: string;
    facts: string[];
    /** The film next to the headline. The first of these people is whoever looks at it. */
    scene: { label: string; people: string[]; parts: [string, string, string, string] };
    parts: Record<Part, { name: string; hint: string; headline: string; text: string[] }>;
    pictures: Record<'chat' | 'show' | 'writing' | 'file-details' | 'chain', string>;
    captions: Record<'show' | 'file-details' | 'chain', string>;
    strings: { hint: string; people: string[] };
    voice: { value: string; unit: string; text: string }[];
    viewers: {
        title: string;
        row: (count: number) => string;
        helped: string;
        alone: string;
        unit: string;
        note: string;
        more: string;
    };
    delay: {
        title: string;
        rows: string[];
        ours: string;
        usual: string;
        unit: string;
        note: string;
        more: string;
    };
    costs: { value: string; unit: string; text: string }[];
    none: { what: string; value: string; text: string }[];
    compare: string;
    download: {
        systems: Record<'windows' | 'macos' | 'linux', { name: string; needs: string }>;
        files: Record<string, string>;
        button: Record<'windows' | 'macos' | 'linux' | 'other', string>;
        recommended: string;
        /** On a phone, which cannot use any of the files. */
        send: string;
        news: string;
        unsigned: string;
        how: string;
        sums: string;
        all: string;
        offline: string;
    };
    /** Stands where one would write. */
    hope: string;
    /** Takes its place once a file is on its way. */
    coming: string;
    everything: string;
    plugins: string;
    end: string;
    license: string;
}

const en: Texts = {
    title: 'LANlah: voice, screen sharing, files and chat on your own network',
    description:
        'Voice calls, screen sharing, files and chat, straight from one computer to the other. No server, no account, no internet needed. Free for Windows, macOS and Linux.',
    list: 'On this page',
    headline: 'One line between you and everyone on your network.',
    lead: 'Voice calls, screen sharing, files and chat, straight from one computer to the other. No server, no account, no internet needed.',
    facts: ['Free and open source', 'Windows, macOS and Linux', 'English and Arabic'],
    scene: {
        label: 'Five people stand on one line. Everything they say, show, send and write runs along it from one to the other.',
        people: ['You', 'Maya', 'Salim', 'Omar', 'Noura'],
        parts: ['Voice', 'Screens', 'Files', 'Chat'],
    },
    parts: {
        talk: {
            name: 'Voice',
            hint: 'only your voice gets through',
            headline: 'Only your voice gets through.',
            text: [
                'Every group has a voice chat you can drop in and out of. A small neural network on your own computer removes keyboards, fans, dogs and echo. None of your sound leaves your computer for that.',
                'Voice always comes first. It stays clear while others share their screens and send files over the same connection. And if yours is weak, you get a lighter version that still arrives on time.',
            ],
        },
        show: {
            name: 'Screens',
            hint: 'ten watch, you send it once',
            headline: 'Ten people watch, and you send it about once.',
            text: [
                'Share a screen or a single window with its sound, and let others share at the same time. Text stays sharp and games stay smooth, because LANlah notices what is on the screen.',
                'If more people watch than your connection can handle, they pass the pictures on to each other in small pieces. It works like a torrent, except that it only takes a tenth of a second.',
            ],
        },
        write: {
            name: 'Chat',
            hint: 'two languages in one line',
            headline: 'Arabic and English in the same sentence.',
            text: [
                'Text, lists and tables follow the direction of what you write, and the whole window can be mirrored. You can use all of Markdown, or just press the buttons.',
                'You can write to friends who are offline, too. Your message waits for them, and anyone in the group who already has it can deliver it.',
            ],
        },
        send: {
            name: 'Files',
            hint: 'any size, uploaded once',
            headline: 'Send a film to five friends, and upload it about once.',
            text: [
                'Files and folders can be as large as you like. Everyone gets different parts from you and swaps them with the others. Each part is checked, and if something interrupts the download, it continues where it stopped.',
                'Videos play right in the chat, without downloading them first. Jump to any moment, and what you watch comes from everyone who has it. You can also look into a folder first and take only the files you need.',
            ],
        },
        decide: {
            name: 'History',
            hint: 'nobody rewrites the past',
            headline: 'Nobody can rewrite the past.',
            text: [
                'Every message is signed and points to the ones before it, so a chat holds together like a chain. If someone changes or removes something, everyone notices. There are no coins and no mining.',
                'Groups can vote on their rules, or give each member a role with its own permissions. A teacher, for example, can let everyone listen and only a few people speak.',
            ],
        },
        change: {
            name: 'Plugins',
            hint: 'plugins with a safety score',
            headline: 'Make it yours.',
            text: [
                'New colours and fonts, dice, reminders, voice effects, or a whole language: plugins add what you are missing. You can write one yourself and share it with everyone.',
                'Plugins run in a sandbox and can only do what you allow. GitHub builds each one from its public source and tries it out, and it gets a safety score with a reason for every point.',
            ],
        },
        numbers: {
            name: 'Speed',
            hint: 'measured, not promised',
            headline: 'Measured, not promised.',
            text: [
                'A voice that arrives late is useless, and everything else on your connection can slow it down. This is how long it takes with LANlah.',
            ],
        },
        between: {
            name: 'Privacy',
            hint: 'nothing in between',
            headline: 'What’s between you and your friends? Nothing.',
            text: [
                'Everything you say, write and share stays on your computers. There is no copy anywhere else.',
            ],
        },
        get: {
            name: 'Download',
            hint: 'Windows, macOS, Linux',
            headline: 'Open it, and your friends are there.',
            text: [
                'Enter your name, and you’re done. There is nothing to sign up for. Friends who live somewhere else can join through Radmin VPN, Tailscale, ZeroTier or any other virtual network. And if two of them use different ones, LANlah connects them through someone who’s in both.',
            ],
        },
        questions: { name: 'Questions', hint: 'and short answers', headline: 'Good questions.', text: [] },
    },
    pictures: {
        chat: 'A group chat in LANlah. The line runs from the open group in the list down to where you write.',
        show: 'Two people share their screens at the same time. The pictures hang from the line.',
        writing: 'A heading, a list and a table being written, with a preview above them.',
        'file-details':
            'A film being downloaded. Everyone has a line for the whole file, thick where they already have parts of it.',
        chain: 'Every person has a row, and a thread leads from each message to the ones before it.',
    },
    captions: {
        show: 'Shared screens hang from the line. Pull the rod to make one larger.',
        'file-details':
            'Everyone has a line for the whole film. It’s thick where they already have it, and coloured where parts are moving right now.',
        chain: 'The thread that holds a group together, woven between its members.',
    },
    strings: { hint: 'Go on, pluck a letter.', people: ['Salim', 'Noura', 'Maya', 'Omar', 'Rayan'] },
    voice: [
        {
            value: '68',
            unit: 'ms',
            text: 'from your microphone to your friend’s speakers, with four people and two shared screens on the same network. Removing all noise adds 50 ms.',
        },
        {
            value: '21',
            unit: 'kbit/s',
            text: 'is all a voice needs if your connection can’t do any better',
        },
    ],
    viewers: {
        title: 'What each viewer gets',
        row: (count) => `${count} viewers`,
        helped: 'They pass it on to each other',
        alone: 'Everyone gets it from you',
        unit: 'Mbit/s',
        note: 'For a stream that could use 12.5 Mbit/s, between homes with 20 Mbit/s of upload. Simulated network, real protocol.',
        more: 'How that works',
    },
    delay: {
        title: 'The longest a voice takes',
        rows: [
            'Alongside a video and a file, on 10 Mbit/s',
            'Alongside two videos and three files, with 5 people',
            'While 4 people pass a file around',
            'With three viewers who want more than there is',
        ],
        ours: 'LANlah',
        usual: 'Usual congestion control',
        unit: 'ms',
        note: '99 % of the packets are faster than this. Simulated network, real protocol.',
        more: 'All numbers, and how they were measured',
    },
    costs: [
        { value: '0', unit: '%', text: 'of your processor while nothing is going on' },
        { value: '0.1', unit: 's', text: 'until the window is there, on a laptop that has opened it before' },
        { value: '360', unit: 'bytes', text: 'on your disk for a short message, with everything around it' },
    ],
    none: [
        { what: 'Server', value: 'None', text: 'Your computers talk to each other directly.' },
        { what: 'Account', value: 'None', text: 'A key that never leaves your computer proves who you are.' },
        { what: 'Internet', value: 'Not needed', text: 'A cable, Wi-Fi or a virtual network is enough.' },
        {
            what: 'Tracking, crash reports, ads',
            value: 'None',
            text: 'LANlah only asks GitHub whether there’s an update, and you can switch that off.',
        },
        {
            what: 'Someone listening in',
            value: 'Hears noise',
            text: 'TLS 1.3, with a key exchange designed to withstand quantum computers.',
        },
    ],
    compare: 'How it compares with other ways to talk',
    download: {
        systems: {
            windows: { name: 'Windows', needs: '10 and 11' },
            macos: { name: 'macOS', needs: '11 and later, Apple silicon and Intel' },
            linux: { name: 'Linux', needs: 'x86-64 and ARM64, Wayland and X11' },
        },
        files: {
            setup: 'Installer',
            msi: 'MSI package, for everyone on a computer',
            zip: 'Portable, a single program',
            dmg: 'Disk image',
            appimage: 'AppImage, for any distribution',
            deb: 'Debian and Ubuntu',
            rpm: 'Fedora, RHEL and openSUSE',
            tar: 'Archive',
        },
        button: {
            windows: 'Download for Windows',
            macos: 'Download for macOS',
            linux: 'Download for Linux',
            other: 'Get it for your computer',
        },
        recommended: 'Recommended',
        send: 'Send it to your computer',
        news: 'What’s new',
        unsigned:
            'The files aren’t signed with a paid certificate, so Windows and macOS will warn you the first time you open them. You can check for yourself that they were built from the published code.',
        how: 'How to install it, step by step',
        sums: 'Checksums (SHA-256)',
        all: 'All versions',
        offline: 'You’ll find the files on the page of the latest release.',
    },
    hope: 'and nothing else to install',
    coming: 'It’s on its way.',
    everything: 'Read the guide',
    plugins: 'See all plugins, or make your own',
    end: 'This page sets no cookies, tracks nobody, and loads nothing from other sites.',
    license: 'LANlah is free software under the GPL, version 3 or later.',
};

const ar: Texts = {
    title: 'LANlah: صوت ومشاركة شاشة وملفات ودردشة على شبكتك',
    description:
        'مكالمات صوتية ومشاركة شاشة وملفات ودردشة، من جهازك إلى أجهزة أصدقائك مباشرة. بلا خادم ولا حساب ولا حاجة إلى الإنترنت. مجاني على Windows وmacOS وLinux.',
    list: 'في هذه الصفحة',
    headline: 'خط واحد يصلك بكل من على شبكتك.',
    lead: 'مكالمات صوتية ومشاركة شاشة وملفات ودردشة، من جهازك إلى أجهزة أصدقائك مباشرة. بلا خادم ولا حساب ولا حاجة إلى الإنترنت.',
    facts: ['مجاني ومفتوح المصدر', 'Windows وmacOS وLinux', 'بالعربية والإنجليزية'],
    scene: {
        label: 'خمسة أشخاص يقفون على خط واحد، يمر عليه كل ما يقولونه ويشاركونه ويرسلونه ويكتبونه من واحد إلى الآخر.',
        people: ['أنت', 'مايا', 'سالم', 'عمر', 'نورة'],
        parts: ['صوت', 'شاشات', 'ملفات', 'رسائل'],
    },
    parts: {
        talk: {
            name: 'الصوت',
            hint: 'لا يصل سوى صوتك',
            headline: 'لا يصل إليهم سوى صوتك.',
            text: [
                'لكل مجموعة محادثة صوتية تدخلها وتخرج منها متى شئت. تزيل شبكة عصبية صغيرة على جهازك صوت لوحة المفاتيح والمراوح والكلاب والصدى، ولا يغادر جهازك أي صوت من أجل ذلك.',
                'والصوت أولًا دائمًا. يبقى واضحًا بينما يشارك غيرك الشاشات والملفات عبر الاتصال نفسه. وإن كان اتصالك ضعيفًا وصلتك نسخة أخف في وقتها.',
            ],
        },
        show: {
            name: 'الشاشات',
            hint: 'عشرة يشاهدون، وترسلها مرة',
            headline: 'عشرة يشاهدون شاشتك، وترسلها مرة واحدة تقريبًا.',
            text: [
                'شارك شاشتك كلها أو نافذة واحدة مع صوتها، ويمكن لغيرك أن يشارك في الوقت نفسه. تبقى النصوص واضحة والألعاب سلسة، لأن LANlah ينتبه إلى ما على الشاشة.',
                'وإن زاد المشاهدون على ما يتحمله اتصالك مرّروا الصور بعضهم إلى بعض على أجزاء صغيرة. الفكرة نفسها التي يقوم عليها التورنت، لكنها هنا لا تستغرق سوى عُشر ثانية.',
            ],
        },
        write: {
            name: 'الدردشة',
            hint: 'لغتان في سطر واحد',
            headline: 'العربية والإنجليزية في جملة واحدة.',
            text: [
                'تتبع النصوص والقوائم والجداول اتجاه ما تكتبه، ويمكن عكس النافذة كلها. استخدم صيغة Markdown كاملة، أو اكتفِ بالأزرار.',
                'واكتب إلى أصدقائك حتى وهم غير متصلين. تنتظرهم رسالتك، ويمكن لأي عضو وصلته أن يوصلها إليهم.',
            ],
        },
        send: {
            name: 'الملفات',
            hint: 'أي حجم، وترفعه مرة',
            headline: 'أرسل فيلمًا إلى خمسة أصدقاء، وارفعه مرة واحدة تقريبًا.',
            text: [
                'أرسل ملفات ومجلدات بأي حجم. يأخذ كل واحد منك أجزاء مختلفة ثم يتبادلونها. يُفحص كل جزء، وإن انقطع التنزيل أكمل من حيث توقف.',
                'وتعمل مقاطع الفيديو داخل المحادثة دون تنزيلها أولًا. انتقل إلى أي لحظة، وما تشاهده يصلك من كل من لديه المقطع. ويمكنك أيضًا أن تتصفح مجلدًا قبل تنزيله وتأخذ منه ما تحتاجه فقط.',
            ],
        },
        decide: {
            name: 'السجل',
            hint: 'لا أحد يغيّر ما مضى',
            headline: 'لا أحد يستطيع تغيير ما مضى.',
            text: [
                'كل رسالة موقّعة وتشير إلى ما قبلها، فتترابط المحادثة كحلقات السلسلة. وإن غيّر أحد شيئًا أو حذفه انتبه الجميع. بلا عملات ولا تعدين.',
                'وتستطيع المجموعة أن تصوّت على قواعدها، أو تعطي كل عضو دورًا له صلاحياته. فيمكن للمعلّم مثلًا أن يجعل الجميع يستمعون ولا يتحدث إلا من يسمح له.',
            ],
        },
        change: {
            name: 'الإضافات',
            hint: 'إضافات بدرجة أمان',
            headline: 'اجعله على ذوقك.',
            text: [
                'ألوان وخطوط جديدة، أو نرد، أو تذكيرات، أو مؤثرات صوتية، أو لغة كاملة: ستجد ما ينقصك في الإضافات. ويمكنك أن تكتب إضافتك وتشاركها مع الجميع.',
                'تعمل الإضافة في بيئة معزولة ولا تفعل إلا ما تسمح به. يبنيها GitHub من شيفرتها المنشورة ويجرّبها، ولها درجة أمان مع سبب لكل نقطة.',
            ],
        },
        numbers: {
            name: 'السرعة',
            hint: 'قياسات لا وعود',
            headline: 'قياسات لا وعود.',
            text: [
                'لا فائدة من صوت يصل متأخرًا، وكل ما يمر عبر اتصالك قد يؤخّره. هذا ما يستغرقه الصوت مع LANlah.',
            ],
        },
        between: {
            name: 'الخصوصية',
            hint: 'لا شيء بينكم',
            headline: 'ماذا بينك وبين أصدقائك؟ لا شيء.',
            text: ['كل ما تقوله وتكتبه وتشاركه يبقى على أجهزتكم، ولا توجد منه نسخة في أي مكان آخر.'],
        },
        get: {
            name: 'التنزيل',
            hint: '‏Windows وmacOS وLinux',
            headline: 'افتحه، وستجد أصدقاءك هناك.',
            text: [
                'اكتب اسمك وابدأ. لا يوجد أي تسجيل. وأصدقاؤك الذين يسكنون بعيدًا ينضمون إليك عبر Radmin VPN أو Tailscale أو ZeroTier أو أي شبكة افتراضية أخرى. وإن استخدم اثنان منهم شبكتين مختلفتين وصلهما LANlah عبر من هو في الشبكتين.',
            ],
        },
        questions: { name: 'أسئلة شائعة', hint: 'وإجابات قصيرة', headline: 'أسئلة في محلّها.', text: [] },
    },
    pictures: {
        chat: 'محادثة جماعية في LANlah. يمتد الخط من المجموعة المفتوحة في القائمة إلى المكان الذي تكتب فيه.',
        show: 'شخصان يشاركان شاشتيهما في الوقت نفسه، والصورتان معلّقتان بالخط.',
        writing: 'عنوان وقائمة وجدول أثناء الكتابة، وفوقها معاينة.',
        'file-details': 'فيلم أثناء تنزيله. لكل شخص خط يمثل الملف كله، سميك حيث وصلته الأجزاء.',
        chain: 'لكل شخص صف، ويمتد خيط من كل رسالة إلى ما قبلها.',
    },
    captions: {
        show: 'الشاشات معلّقة بالخط. اسحب العصا لتكبير الصورة.',
        'file-details': 'لكل شخص خط يمثل الفيلم كله. يكون سميكًا حيث وصلته الأجزاء، وملوّنًا حيث تنتقل الآن.',
        chain: 'الخيط الذي يربط المجموعة، منسوج بين أعضائها.',
    },
    strings: { hint: 'جرّب أن تنقر حرفًا كما تنقر وترًا.', people: ['سالم', 'نورة', 'مايا', 'عمر', 'ريان'] },
    voice: [
        {
            value: '68',
            unit: 'مللي ثانية',
            text: 'من ميكروفونك إلى سماعات صديقك، مع أربعة أشخاص وشاشتين على الشبكة نفسها. وتضيف إزالة كل الضجيج 50 مللي ثانية.',
        },
        {
            value: '21',
            unit: 'كيلوبت في الثانية',
            text: 'هي كل ما يحتاجه الصوت إن لم يتحمل اتصالك أكثر',
        },
    ],
    viewers: {
        title: 'ما يحصل عليه كل مشاهد',
        row: (count) => (count === 2 ? 'مشاهدان' : count > 10 ? `${count} مشاهدًا` : `${count} مشاهدين`),
        helped: 'يمرّرونه بعضهم إلى بعض',
        alone: 'يأخذه الجميع منك',
        unit: 'ميغابت في الثانية',
        note: 'لبث قد يصل إلى 12.5 ميغابت في الثانية، بين بيوت سرعة الرفع فيها 20. الشبكة مُحاكاة والبروتوكول حقيقي.',
        more: 'كيف يعمل ذلك',
    },
    delay: {
        title: 'أقصى ما يستغرقه الصوت',
        rows: [
            'مع فيديو وملف، على 10 ميغابت في الثانية',
            'مع مقطعي فيديو وثلاثة ملفات بين 5 أشخاص',
            'بينما يتبادل 4 أشخاص ملفًا',
            'مع ثلاثة مشاهدين يحتاجون أكثر من المتاح',
        ],
        ours: 'LANlah',
        usual: 'التحكم المعتاد بالازدحام',
        unit: 'مللي ثانية',
        note: 'تصل 99 % من الحزم أسرع من ذلك. الشبكة مُحاكاة والبروتوكول حقيقي.',
        more: 'كل الأرقام وطريقة قياسها',
    },
    costs: [
        { value: '0', unit: '%', text: 'من المعالج حين لا يحدث شيء' },
        { value: '0.1', unit: 'ثانية', text: 'حتى تظهر النافذة، على حاسوب محمول سبق أن فتحها' },
        { value: '360', unit: 'بايت', text: 'على القرص لرسالة قصيرة مع كل ما يلزمها' },
    ],
    none: [
        { what: 'الخادم', value: 'لا يوجد', text: 'تتحدث أجهزتكم بعضها إلى بعض مباشرة.' },
        { what: 'الحساب', value: 'لا يوجد', text: 'يثبت هويتك مفتاح لا يغادر جهازك أبدًا.' },
        { what: 'الإنترنت', value: 'غير مطلوب', text: 'يكفي كابل أو شبكة Wi-Fi أو شبكة افتراضية.' },
        {
            what: 'التتبّع وتقارير الأعطال والإعلانات',
            value: 'لا يوجد',
            text: 'يسأل LANlah موقع GitHub عن التحديثات فقط، وتستطيع إيقاف ذلك.',
        },
        {
            what: 'من يحاول التنصّت',
            value: 'يسمع ضجيجًا',
            text: 'تشفير TLS 1.3 مع تبادل مفاتيح مصمم ليصمد أمام الحواسيب الكمية.',
        },
    ],
    compare: 'مقارنة مع البدائل الأخرى',
    download: {
        systems: {
            windows: { name: 'Windows', needs: 'الإصداران 10 و11' },
            macos: { name: 'macOS', needs: 'الإصدار 11 فأحدث، على Apple وIntel' },
            linux: { name: 'Linux', needs: 'معالجات x86-64 وARM64، مع Wayland وX11' },
        },
        files: {
            setup: 'المثبّت',
            msi: 'حزمة MSI، لكل مستخدمي الجهاز',
            zip: 'نسخة محمولة، برنامج واحد',
            dmg: 'صورة قرص',
            appimage: 'AppImage لأي توزيعة',
            deb: 'Debian وUbuntu',
            rpm: 'Fedora وRHEL وopenSUSE',
            tar: 'أرشيف',
        },
        button: {
            windows: 'نزّله على Windows',
            macos: 'نزّله على macOS',
            linux: 'نزّله على Linux',
            other: 'نزّله على حاسوبك',
        },
        recommended: 'الأنسب لك',
        send: 'أرسله إلى حاسوبك',
        news: 'ما الجديد',
        unsigned:
            'الملفات غير موقّعة بشهادة مدفوعة، لذلك سيحذّرك Windows وmacOS أول مرة تفتحها. ويمكنك أن تتحقق بنفسك من أنها بُنيت من الشيفرة المنشورة.',
        how: 'طريقة التثبيت خطوة بخطوة',
        sums: 'بصمات التحقق (SHA-256)',
        all: 'كل الإصدارات',
        offline: 'تجد الملفات في صفحة أحدث إصدار.',
    },
    hope: 'ولا حاجة إلى تثبيت أي شيء آخر',
    coming: 'إنه في الطريق إليك.',
    everything: 'اقرأ الدليل',
    plugins: 'تصفّح الإضافات، أو اصنع إضافتك',
    end: 'لا تستخدم هذه الصفحة ملفات تعريف الارتباط، ولا تتتبّع أحدًا، ولا تحمّل شيئًا من مواقع أخرى.',
    license: 'LANlah برنامج حر برخصة GPL، الإصدار 3 أو أحدث.',
};

export const texts: Record<Language, Texts> = { en, ar };
