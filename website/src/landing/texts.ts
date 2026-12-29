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
    title: 'LANlah: voices, screens, files and chat on your own network',
    description:
        'Voices, screens, files and chat go straight from one computer to the other. No server, no account, no internet needed. Free for Windows, macOS and Linux.',
    list: 'Parts of this page',
    headline: 'One line between you and everyone on your network.',
    lead: 'Voices, screens, files and chat go straight from one computer to the other. No server, no account, no internet needed.',
    facts: ['Free and open source', 'Windows, macOS and Linux', 'English and Arabic'],
    scene: {
        label: 'Five people stand on one line. Whatever they say, show, send and write runs along it, from one to the other.',
        people: ['You', 'Maya', 'Salim', 'Omar', 'Noura'],
        parts: ['Voices', 'Screens', 'Files', 'Chat'],
    },
    parts: {
        talk: {
            name: 'Talk',
            hint: 'only voices are heard',
            headline: 'Only voices are heard.',
            text: [
                'Every group has a voice that anybody can walk into and out of. A small neural network on your own computer removes keyboards, fans, dogs and echo, and nothing leaves it for that.',
                'Voices go first. They stay clear while others show their screens and send files over the same connection. Whoever has a weak one gets a lighter voice, which still arrives in time.',
            ],
        },
        show: {
            name: 'Show',
            hint: 'many watch, one sends',
            headline: 'Ten people watch, and you send it about once.',
            text: [
                'Show a screen or a window with its sound, several people at the same time. Letters stay sharp and games stay fluent, because LANlah notices what is shown.',
                'When more people watch than your connection can serve, they pass the pictures on to each other in pieces. That is how a torrent works, but it is done within a tenth of a second.',
            ],
        },
        write: {
            name: 'Write',
            hint: 'two languages in one line',
            headline: 'Arabic and English in one sentence.',
            text: [
                'Text, lists and tables follow the direction of what is written, in a window that can be mirrored completely. All of Markdown works, and there is a button for each of its signs.',
                'Write to people who are away, too. The message waits, and any member of the group who has it already hands it over.',
            ],
        },
        send: {
            name: 'Send',
            hint: 'any size, about once',
            headline: 'A film for five friends leaves your computer about once.',
            text: [
                'Files and folders can be as large as you like. Everybody gets other parts from the sender, and they swap them. Every part is checked, and after an interruption it goes on from there.',
                'Look into a folder before you download it, and take only the files you need.',
            ],
        },
        decide: {
            name: 'Decide',
            hint: 'nobody changes the past',
            headline: 'Nobody can change the past.',
            text: [
                'Everybody signs what they write and names what was there before it. So a conversation holds together like a chain, and whoever changes or removes something breaks it for all to see. There are no coins and no mining.',
                'A group votes on how long it keeps its messages. Not even whoever started it can decide that alone.',
            ],
        },
        change: {
            name: 'Change it',
            hint: 'plugins, rated for safety',
            headline: 'Make it yours.',
            text: [
                'Other colours and letters, another way to remove noise, dice, reminders, or a whole language: plugins add what you miss. Anybody can make one and share it with everybody else.',
                'Each of them runs in a closed box and gets only what you allow. GitHub builds them from public sources and tries them, and every one has points for its safety, with a reason for each.',
            ],
        },
        numbers: {
            name: 'In numbers',
            hint: 'measured, not promised',
            headline: 'Measured, not promised.',
            text: [
                'A voice is worth nothing when it comes late, and everything else on the line can make it late. This is how long it takes with LANlah.',
            ],
        },
        between: {
            name: 'In between',
            hint: 'nothing',
            headline: 'What is between you: nothing.',
            text: [
                'Everything you say, write and show is kept nowhere but on the computers of the people you talk to.',
            ],
        },
        get: {
            name: 'Get it',
            hint: 'Windows, macOS, Linux',
            headline: 'Open it, and whoever else has it open is there.',
            text: [
                'Enter your name. That is the whole registration. Friends who live somewhere else join through Radmin VPN, Tailscale, ZeroTier or any other virtual network.',
            ],
        },
        questions: { name: 'Questions', hint: 'what others ask', headline: 'What others ask.', text: [] },
    },
    pictures: {
        chat: 'A group in LANlah. The line runs from the open group in the list down to the place where one writes.',
        show: 'Two people show something at the same time. Their pictures hang from the line.',
        writing: 'A title, a list and a table are being written. Above them is what others are going to see.',
        'file-details':
            'A film on its way. Everybody has a line for the whole of it, solid where they have parts already.',
        chain: 'Everybody has a row, and a thread leads from each message to those before it.',
    },
    captions: {
        show: 'What somebody shows is let down from the line. Pull the rod to make it larger.',
        'file-details':
            'Everybody has a line for the whole film. It is solid where they have parts, and coloured where parts move right now.',
        chain: 'The thread that holds a group together, woven between its people.',
    },
    strings: { hint: 'Pluck a letter.', people: ['Salim', 'Noura', 'Maya', 'Omar', 'Rayan'] },
    voice: [
        {
            value: '68',
            unit: 'ms',
            text: 'from one microphone to the other speaker, with four people and two screens in the same network. Removing every noise adds 50 ms.',
        },
        {
            value: '21',
            unit: 'kbit/s',
            text: 'are all that a connection has to carry for a voice, if it can do no more',
        },
    ],
    viewers: {
        title: 'What every viewer gets',
        row: (count) => `${count} people watch`,
        helped: 'They pass it on',
        alone: 'Everybody gets it from you',
        unit: 'Mbit/s',
        note: 'A show that could use 12.5 Mbit/s, in homes that can send 20. Simulated network, real protocol.',
        more: 'How that works',
    },
    delay: {
        title: 'How late a voice is at most',
        rows: [
            'Next to a video and a file, with 10 Mbit/s',
            'Next to two videos and three files, among 5 people',
            'While 4 people hand a file to each other',
            'With three viewers who want more than there is',
        ],
        ours: 'LANlah',
        usual: 'Usual congestion control',
        unit: 'ms',
        note: '99 % of the packets are quicker than that. Simulated network, real protocol.',
        more: 'All numbers, and how they were measured',
    },
    costs: [
        { value: '0', unit: '%', text: 'of the processor while nothing happens' },
        { value: '0.1', unit: 's', text: 'until the window is there, on a laptop where it was open before' },
        { value: '360', unit: 'bytes', text: 'on the disk for a short message, with everything around it' },
    ],
    none: [
        { what: 'Server', value: 'None', text: 'Every computer talks to every other one directly.' },
        { what: 'Account', value: 'None', text: 'A key that never leaves your computer proves who you are.' },
        { what: 'Internet', value: 'Not needed', text: 'A cable, a Wi-Fi or a virtual network is enough.' },
        {
            what: 'Counting, crash reports, advertising',
            value: 'None',
            text: 'LANlah asks nobody for anything, unless you let it look for new versions.',
        },
        {
            what: 'Somebody who listens on the way',
            value: 'Hears noise',
            text: 'TLS 1.3, with a key exchange that is meant to resist quantum computers.',
        },
    ],
    compare: 'Compared with other ways to talk',
    download: {
        systems: {
            windows: { name: 'Windows', needs: '10 and 11' },
            macos: { name: 'macOS', needs: '11 and later, Apple and Intel' },
            linux: { name: 'Linux', needs: 'x86-64 and ARM64, Wayland and X11' },
        },
        files: {
            setup: 'Setup',
            msi: 'MSI package, for many computers',
            zip: 'Portable, a single program',
            dmg: 'Disk image',
            appimage: 'AppImage, for every distribution',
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
        unsigned:
            'The files are not signed with a paid certificate, so Windows and macOS ask once before they open them. Everybody can prove that they were built from the published code.',
        how: 'How to install it, step by step',
        sums: 'Checksums (SHA-256)',
        all: 'All versions',
        offline: 'The files are on the page of the newest release.',
    },
    hope: 'nothing else to install',
    coming: 'It is on its way.',
    everything: 'Read the guide',
    plugins: 'All plugins, and how to make one',
    end: 'This page sets no cookies, counts nobody, and loads nothing from anywhere else.',
    license: 'LANlah is free software under the GPL, version 3 or later.',
};

const ar: Texts = {
    title: 'LANlah: أصوات وشاشات وملفات ودردشة على شبكتك أنت',
    description:
        'تنتقل الأصوات والشاشات والملفات والرسائل مباشرة من جهاز إلى جهاز. بلا خادم ولا حساب، ولا حاجة إلى الإنترنت. مجاني لأنظمة Windows وmacOS وLinux.',
    list: 'أقسام هذه الصفحة',
    headline: 'خط واحد بينك وبين كل من على شبكتك.',
    lead: 'تنتقل الأصوات والشاشات والملفات والرسائل مباشرة من جهاز إلى جهاز. بلا خادم ولا حساب، ولا حاجة إلى الإنترنت.',
    facts: ['مجاني ومفتوح المصدر', 'Windows وmacOS وLinux', 'بالعربية والإنجليزية'],
    scene: {
        label: 'خمسة أشخاص يقفون على خط واحد، وعليه يسير كل ما يقولونه ويعرضونه ويرسلونه ويكتبونه من واحد إلى الآخر.',
        people: ['أنت', 'مايا', 'سالم', 'عمر', 'نورة'],
        parts: ['أصوات', 'شاشات', 'ملفات', 'رسائل'],
    },
    parts: {
        talk: {
            name: 'تحدّثوا',
            hint: 'لا يُسمع إلا الصوت',
            headline: 'لا يُسمع إلا صوتك.',
            text: [
                'لكل مجموعة محادثة صوتية يدخلها من شاء ويخرج متى شاء. وتزيل شبكة عصبية صغيرة على جهازك أنت لوحات المفاتيح والمراوح والكلاب والصدى، ولا يغادر جهازك شيء لذلك.',
                'والأصوات أولًا. تبقى واضحة بينما يعرض الآخرون شاشاتهم ويرسلون ملفاتهم عبر الاتصال نفسه. ومن كان اتصاله ضعيفًا حصل على صوت أخف، ويصله مع ذلك في وقته.',
            ],
        },
        show: {
            name: 'اعرضوا',
            hint: 'كثيرون يشاهدون، وواحد يرسل',
            headline: 'عشرة يشاهدون، وترسله مرة واحدة تقريبًا.',
            text: [
                'اعرض شاشة أو نافذة مع صوتها، وعدة أشخاص في الوقت نفسه. تبقى الحروف واضحة والألعاب سلسة، لأن LANlah يلاحظ ما الذي يُعرض.',
                'وإذا زاد المشاهدون على ما يحتمله اتصالك تبادلوا الصور قطعًا فيما بينهم. هكذا يعمل التورنت، لكن ذلك يتم هنا خلال عُشر ثانية.',
            ],
        },
        write: {
            name: 'اكتبوا',
            hint: 'لغتان في سطر واحد',
            headline: 'العربية والإنجليزية في جملة واحدة.',
            text: [
                'النصوص والقوائم والجداول تتبع اتجاه ما يُكتب، في نافذة يمكن عكسها بالكامل. وتعمل Markdown كلها، ولكل علامة من علاماتها زر.',
                'واكتب إلى الغائبين أيضًا. تنتظر الرسالة، ويسلّمها أي عضو في المجموعة وصلته من قبل.',
            ],
        },
        send: {
            name: 'أرسلوا',
            hint: 'أي حجم، ومرة واحدة تقريبًا',
            headline: 'فيلم لخمسة أصدقاء يغادر جهازك مرة واحدة تقريبًا.',
            text: [
                'للملفات والمجلدات أي حجم تريد. يحصل كل واحد من المرسل على أجزاء مختلفة ثم يتبادلونها. ويُفحص كل جزء، وبعد الانقطاع يكمل من حيث توقف.',
                'وانظر داخل المجلد قبل أن تنزّله، وخذ منه ما تحتاجه فقط.',
            ],
        },
        decide: {
            name: 'قرّروا',
            hint: 'لا أحد يغيّر الماضي',
            headline: 'لا أحد يستطيع تغيير الماضي.',
            text: [
                'يوقّع كل شخص ما يكتبه ويذكر ما سبقه. فتتماسك المحادثة كالسلسلة، ومن غيّر شيئًا أو حذفه كسرها أمام الجميع. ولا عملات هنا ولا تعدين.',
                'وتصوّت المجموعة على مدة الاحتفاظ برسائلها. ولا يستطيع حتى من أنشأها أن يقرر ذلك وحده.',
            ],
        },
        change: {
            name: 'غيّروا',
            hint: 'إضافات بتقييم لأمانها',
            headline: 'اجعله كما تحب.',
            text: [
                'ألوان وحروف أخرى، أو طريقة أخرى لإزالة الضجيج، أو نرد أو تذكيرات أو لغة كاملة: تضيف الإضافات ما ينقصك. ويستطيع أي شخص أن يصنع واحدة ويشاركها مع الجميع.',
                'تعمل كل واحدة داخل صندوق مغلق ولا تحصل إلا على ما تسمح به. يبنيها GitHub من شيفرة منشورة ويجرّبها، ولكل واحدة نقاط لأمانها، ولكل نقطة سبب.',
            ],
        },
        numbers: {
            name: 'بالأرقام',
            hint: 'مَقيسة لا موعودة',
            headline: 'مَقيسة لا موعودة.',
            text: ['لا قيمة لصوت يصل متأخرًا، وكل ما عداه على الخط قد يؤخره. وهذا ما يستغرقه مع LANlah.'],
        },
        between: {
            name: 'بينكم',
            hint: 'لا شيء',
            headline: 'ما بينكم: لا شيء.',
            text: ['كل ما تقوله وتكتبه وتعرضه لا يُحفظ إلا على أجهزة من تحادثهم.'],
        },
        get: {
            name: 'نزّله',
            hint: '‏Windows وmacOS وLinux',
            headline: 'افتحه، فيظهر كل من فتحه.',
            text: [
                'اكتب اسمك. هذا هو التسجيل كله. وينضم من يسكن بعيدًا عبر Radmin VPN أو Tailscale أو ZeroTier أو أي شبكة افتراضية أخرى.',
            ],
        },
        questions: { name: 'أسئلة', hint: 'ما يسأله الآخرون', headline: 'ما يسأله الآخرون.', text: [] },
    },
    pictures: {
        chat: 'مجموعة في LANlah. يمتد الخط من المجموعة المفتوحة في القائمة إلى المكان الذي يُكتب فيه.',
        show: 'شخصان يعرضان شيئًا في الوقت نفسه، وتتدلى الصورتان من الخط.',
        writing: 'عنوان وقائمة وجدول قيد الكتابة، وفوقها ما سيراه الآخرون.',
        'file-details': 'فيلم في الطريق. لكل شخص خط يمثّله كله، وهو متصل حيث وصلته الأجزاء.',
        chain: 'لكل شخص صف، ويمتد خيط من كل رسالة إلى ما قبلها.',
    },
    captions: {
        show: 'ما يعرضه أحدهم يتدلى من الخط. اسحب القضيب لتكبّره.',
        'file-details': 'لكل شخص خط يمثّل الفيلم كله. يكون متصلًا حيث وصلته الأجزاء، وملوّنًا حيث تنتقل الآن.',
        chain: 'الخيط الذي يمسك المجموعة، منسوج بين أفرادها.',
    },
    strings: { hint: 'انقر حرفًا كما تنقر وترًا.', people: ['سالم', 'نورة', 'مايا', 'عمر', 'ريان'] },
    voice: [
        {
            value: '68',
            unit: 'مللي ثانية',
            text: 'من الميكروفون إلى السماعة، مع أربعة أشخاص وشاشتين في الشبكة نفسها. وتضيف إزالة كل ضجيج 50 مللي ثانية.',
        },
        {
            value: '21',
            unit: 'كيلوبت في الثانية',
            text: 'هي كل ما يحمله الاتصال من أجل صوت، إن لم يقدر على أكثر',
        },
    ],
    viewers: {
        title: 'ما يحصل عليه كل مشاهد',
        row: (count) => (count === 2 ? 'مشاهدان' : count > 10 ? `${count} مشاهدًا` : `${count} مشاهدين`),
        helped: 'يمررونه بعضهم إلى بعض',
        alone: 'يصل إلى الجميع منك',
        unit: 'ميغابت في الثانية',
        note: 'عرض يستطيع استخدام 12.5 ميغابت في الثانية، في بيوت تستطيع إرسال 20. الشبكة محاكاة والبروتوكول حقيقي.',
        more: 'كيف يعمل ذلك',
    },
    delay: {
        title: 'أقصى تأخر للصوت',
        rows: [
            'بجانب فيديو وملف، مع 10 ميغابت في الثانية',
            'بجانب عرضين وثلاثة ملفات بين 5 أشخاص',
            'أثناء تبادل 4 أشخاص ملفًا',
            'مع ثلاثة مشاهدين يريدون أكثر مما يتسع له الخط',
        ],
        ours: 'LANlah',
        usual: 'التحكم المعتاد في الازدحام',
        unit: 'مللي ثانية',
        note: 'تصل 99 % من الحزم أسرع من ذلك. الشبكة محاكاة والبروتوكول حقيقي.',
        more: 'كل الأرقام، وكيف قيست',
    },
    costs: [
        { value: '0', unit: '%', text: 'من المعالج ما دام لا شيء يحدث' },
        { value: '0.1', unit: 'ثانية', text: 'حتى تظهر النافذة، على حاسوب محمول فُتحت عليه من قبل' },
        { value: '360', unit: 'بايت', text: 'على القرص لرسالة قصيرة مع كل ما حولها' },
    ],
    none: [
        { what: 'الخادم', value: 'لا يوجد', text: 'يتحدث كل جهاز إلى كل جهاز مباشرة.' },
        { what: 'الحساب', value: 'لا يوجد', text: 'مفتاح لا يغادر جهازك أبدًا يثبت من أنت.' },
        { what: 'الإنترنت', value: 'غير لازم', text: 'يكفي كابل أو شبكة Wi-Fi أو شبكة افتراضية.' },
        {
            what: 'الإحصاء وتقارير الأعطال والإعلانات',
            value: 'لا يوجد',
            text: 'لا يسأل LANlah أحدًا عن شيء، ما لم تسمح له بالبحث عن الإصدارات الجديدة.',
        },
        {
            what: 'من يتنصت في الطريق',
            value: 'يسمع ضجيجًا',
            text: 'تشفير TLS 1.3 مع تبادل مفاتيح مصمم ليصمد أمام الحواسيب الكمية.',
        },
    ],
    compare: 'مقارنة بطرق أخرى للتحدث',
    download: {
        systems: {
            windows: { name: 'Windows', needs: 'الإصداران 10 و11' },
            macos: { name: 'macOS', needs: 'الإصدار 11 وما بعده، Apple وIntel' },
            linux: { name: 'Linux', needs: 'معالجات x86-64 وARM64، مع Wayland وX11' },
        },
        files: {
            setup: 'برنامج التثبيت',
            msi: 'حزمة MSI لأجهزة كثيرة',
            zip: 'محمول، برنامج واحد',
            dmg: 'صورة قرص',
            appimage: 'AppImage لكل التوزيعات',
            deb: 'Debian وUbuntu',
            rpm: 'Fedora وRHEL وopenSUSE',
            tar: 'أرشيف',
        },
        button: {
            windows: 'نزّله لنظام Windows',
            macos: 'نزّله لنظام macOS',
            linux: 'نزّله لنظام Linux',
            other: 'احصل عليه لحاسوبك',
        },
        unsigned:
            'الملفات غير موقّعة بشهادة مدفوعة، لذلك يسأل Windows وmacOS مرة واحدة قبل فتحها. ويستطيع أي شخص أن يثبت أنها بُنيت من الشيفرة المنشورة.',
        how: 'كيف تثبّته خطوة خطوة',
        sums: 'مجاميع التحقق (SHA-256)',
        all: 'كل الإصدارات',
        offline: 'الملفات في صفحة أحدث إصدار.',
    },
    hope: 'ولا شيء آخر تثبّته',
    coming: 'إنه في الطريق إليك.',
    everything: 'اقرأ الدليل',
    plugins: 'كل الإضافات، وكيف تصنع واحدة',
    end: 'لا تستخدم هذه الصفحة ملفات تعريف الارتباط، ولا تحصي أحدًا، ولا تحمّل شيئًا من أي مكان آخر.',
    license: 'LANlah برنامج حر برخصة GPL، الإصدار 3 أو أحدث.',
};

export const texts: Record<Language, Texts> = { en, ar };
