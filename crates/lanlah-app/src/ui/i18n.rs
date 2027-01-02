//! English and Arabic.
//!
//! Every phrase is declared once with both translations, so a missing one is a
//! compile error rather than something a user finds. Other languages come from plugins, see
//! [`super::tongue`].

use jiff::civil::Weekday;
use jiff::{Timestamp as Instant, ZonedDateTime, tz::TimeZone};
use lanlah_engine::settings::{Clock, Language};
use lanlah_engine::wire::clock::DRIFT;
use lanlah_engine::wire::op::Timestamp;

use super::tongue::Translation;

/// A language of the interface.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum Lang {
    #[default]
    En,
    Ar,
    /// One that a plugin brings.
    Other(&'static Translation),
}

impl PartialEq for Lang {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::En, Self::En) | (Self::Ar, Self::Ar) => true,
            (Self::Other(one), Self::Other(other)) => std::ptr::eq(one, other),
            _ => false,
        }
    }
}

impl Eq for Lang {}

impl Lang {
    /// Resolves the setting, asking the operating system if necessary.
    pub(crate) fn resolve(setting: Language) -> Self {
        match setting {
            Language::English => Self::En,
            Language::Arabic => Self::Ar,
            Language::System => sys_locale::get_locales()
                .find_map(|locale| match locale.get(..2) {
                    Some("ar") => Some(Self::Ar),
                    Some("en") => Some(Self::En),
                    _ => None,
                })
                .unwrap_or_default(),
        }
    }

    /// Whether the language is written from right to left.
    pub(crate) const fn is_rtl(self) -> bool {
        match self {
            Self::En => false,
            Self::Ar => true,
            Self::Other(other) => other.is_rtl,
        }
    }

    /// How everybody else calls it.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ar => "ar",
            Self::Other(other) => &other.code,
        }
    }

    /// What stands between two names.
    pub(crate) fn comma(self) -> &'static str {
        match self {
            Self::En => ",",
            Self::Ar => "،",
            Self::Other(other) => &other.comma,
        }
    }

    /// What stands between two sentences.
    pub(crate) fn semicolon(self) -> &'static str {
        match self {
            Self::En => ";",
            Self::Ar => "؛",
            Self::Other(other) => &other.semicolon,
        }
    }

    /// Several things in a row.
    pub(crate) fn join(self, parts: &[String]) -> String {
        parts.join(&format!("{} ", self.comma()))
    }
}

macro_rules! phrases {
    ($($(#[doc = $about:literal])* $name:ident: $en:literal, $ar:literal;)*) => {
        /// A phrase of the interface.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub(crate) enum Phrase { $($name),* }

        impl Phrase {
            /// All of them, and what those are about that begin here.
            #[expect(clippy::large_stack_arrays, reason = "it is a part of the program")]
            pub(crate) const ALL: &'static [(Self, &'static str)] =
                &[$((Self::$name, concat!($($about)*))),*];

            /// The phrase in a language.
            pub(crate) fn get(self, lang: Lang) -> &'static str {
                match (lang, self) {
                    (Lang::Other(other), _) => other.phrase(self),
                    $((Lang::En, Self::$name) => $en, (Lang::Ar, Self::$name) => $ar,)*
                }
            }
        }
    };
}

phrases! {
    /// Welcome
    WelcomeTitle: "Get on the line", "ادخل على الخط";
    WelcomeText: "One line between you and everyone on your network. No account, no server.",
        "خط واحد بينك وبين كل من على شبكتك، دون حساب ودون خادم.";
    YourName: "Your name", "اسمك";
    YourNameHint: "What should people call you?", "بماذا يناديك الآخرون؟";
    GetStarted: "Start", "ابدأ";

    /// Conversations as files
    SaveConversation: "Save as a file", "حفظ في ملف";
    WebPage: "Web page", "صفحة ويب";
    ForPrograms: "JSON, for programs", "JSON للبرامج";
    FilesOf: "{a} files", "ملفات {a}";
    NotWritten: "This conversation could not be saved", "تعذر حفظ هذه المحادثة";

    /// Another computer
    IAmElsewhere: "I use LANlah on another computer", "أستخدم LANlah على حاسوب آخر";
    AnotherComputer: "On another computer", "على حاسوب آخر";
    AnotherComputerHint: "Carry on there with your people, groups and messages. The file only opens with a password.",
        "تابع هناك مع أصدقائك ومجموعاتك ورسائلك. لا يُفتح الملف إلا بكلمة مرور.";
    TakeAlong: "Save as a file", "حفظ في ملف";
    BringAlong: "Bring a file here", "إحضار ملف إلى هنا";
    TakeAlongTitle: "A password for the file", "كلمة مرور للملف";
    TakeAlongText: "Anyone who has the file and the password can be you. Without the password nobody can open it, not even you. Use LANlah on one computer at a time.",
        "من يحصل على الملف وكلمة المرور يستطيع أن يكون أنت. ولا يستطيع أحد فتحه دون كلمة المرور، ولا حتى أنت. استخدم LANlah على حاسوب واحد في كل مرة.";
    NewPassword: "At least 8 characters", "8 أحرف على الأقل";
    MoveInTitle: "Welcome back", "أهلًا بعودتك";
    MoveInText: "What is the password of {a}?", "ما كلمة مرور {a}؟";
    Password: "Password", "كلمة المرور";
    PasswordIsHidden: "The password is hidden", "كلمة المرور مخفية";
    PasswordIsShown: "The password is visible", "كلمة المرور ظاهرة";
    OpeningFile: "Opening", "جارٍ الفتح";
    WrongPassword: "That's not the password", "كلمة المرور غير صحيحة";
    FileDamaged: "This file is damaged", "هذا الملف تالف";
    FileUnreadable: "This file can't be read, or there's no space for it",
        "تعذرت قراءة هذا الملف، أو لا توجد مساحة كافية له";
    FileTooNew: "This file comes from a newer version of LANlah", "هذا الملف من إصدار أحدث من LANlah";
    FileUnknown: "This file isn't from LANlah", "هذا الملف ليس من LANlah";
    GoesOnHere: "Continue as {a}", "المتابعة باسم {a}";
    Brought: "Conversations: {a}. Messages: {b}. Small files come back from people who still have them.",
        "المحادثات: {a}. الرسائل: {b}. أما الملفات الصغيرة فتعود ممن لا يزال يحتفظ بها.";
    BroughtInstead: "What's here now moves to a separate folder, so nothing is lost.",
        "ينتقل ما هو موجود هنا الآن إلى مجلد منفصل، فلا يضيع شيء.";
    NoticeTwin: "LANlah is also running on your other computer, {a}. Close one of them, or people can't always reach you",
        "يعمل LANlah أيضًا على حاسوبك الآخر {a}. أغلق أحدهما، وإلا فقد لا يصل إليك الآخرون";

    /// Plugins
    PagePlugins: "Plugins", "الإضافات";
    PluginsHint: "Plugins add something to LANlah. Each one only gets what you allow.",
        "الإضافات تزيد شيئًا إلى LANlah، ولا تحصل أي منها إلا على ما تسمح به.";
    AddPlugin: "Add a plugin", "تثبيت إضافة";
    NoPlugins: "No plugins yet", "لا توجد إضافات بعد";
    NoPluginsHint: "Look under “Find more”, open a file that ends in .lanlah, or drop one into this window.",
        "تصفّح «اكتشاف المزيد»، أو افتح ملفًا ينتهي بـ \u{2066}.lanlah\u{2069}، أو أفلته في هذه النافذة.";
    PluginRuns: "Running", "تعمل";
    PluginReady: "Ready", "جاهزة";
    PluginBusy: "Just a moment", "لحظة من فضلك";
    PluginOff: "Off", "متوقفة";
    PluginBroken: "Stopped unexpectedly", "توقفت بشكل غير متوقع";
    PluginStopped: "{a} has stopped", "توقفت إضافة {a}";
    PluginAdded: "{a} was added", "تم تثبيت {a}";
    PluginRefuses: "Not sent: {a}", "لم تُرسل: {a}";
    NoPlugin: "{a} can't be added: {b}", "تعذر تثبيت {a}: {b}";
    StartAgain: "Start it again", "تشغيلها من جديد";
    MadeBy: "By {a}", "من صنع {a}";
    MayDo: "Permissions", "الصلاحيات";
    WantsTo: "It asks for permission to", "تطلب إذنك في";
    NeedsNothing: "It doesn't need any permissions.", "لا تحتاج إلى أي صلاحية.";
    PluginsYours: "Yours", "إضافاتك";
    FindPlugins: "Find more", "اكتشاف المزيد";
    MarketTitle: "A list anyone can add to", "قائمة يستطيع أي شخص النشر فيها";
    MarketHint: "Every plugin is built from public source code and tested. GitHub sees your address when LANlah loads the list, but nothing else about you.",
        "كل إضافة تُبنى من مصدر مفتوح وتُختبر. يرى GitHub عنوانك عند تحميل القائمة ولا يعرف عنك غير ذلك.";
    ShowMarket: "Show the list", "عرض القائمة";
    MarketComing: "Loading the list", "جارٍ تحميل القائمة";
    MarketSilent: "The list can't be loaded: {a}", "تعذر تحميل القائمة: {a}";
    MarketFrom: "This list is from {a}", "هذه القائمة من {a}";
    AskForMarket: "Check for a newer list every day", "البحث عن قائمة أحدث كل يوم";
    PassListOn: "Share it with people nearby", "مشاركتها مع من حولك";
    PassListOnHint: "And get newer ones from them. LANlah only accepts a list with the right signature.",
        "والحصول على الأحدث منهم. لا يقبل LANlah إلا قائمة بتوقيع صحيح.";
    ShareYours: "Share yours", "شارك إضافتك";
    OnTheWebsite: "On the website", "على الموقع";
    EveryKind: "All", "الكل";
    KindThings: "Things to do", "أدوات وألعاب";
    KindVoice: "Voice", "الصوت";
    KindLooks: "Looks and languages", "المظهر واللغات";
    PluginIsHere: "Installed", "مثبتة";
    NewerIsThere: "Version {a} is available", "يتوفر الإصدار {a}";
    HowSafe: "How safe it is", "مدى أمانها";
    Safety: "Safety", "الأمان";
    PluginRests: "Paused for now: {a}", "موقوفة مؤقتًا: {a}";
    UpdateTo: "Update to {a}", "التحديث إلى {a}";
    PluginComing: "Downloading", "جارٍ التنزيل";
    ReportPlugin: "Report", "إبلاغ";
    PluginHarmful: "{a} is harmful, so LANlah has stopped it: {b}",
        "إضافة {a} ضارة، لذلك أوقفها LANlah: {b}";
    PluginIsNewer: "There's a new version of {a}: {b}", "صدر إصدار جديد من {a}: {b}";
    PluginDidNotCome: "The plugin couldn't be downloaded: {a}", "تعذر تنزيل الإضافة: {a}";
    BuiltByList: "GitHub built it from its public source code and tested it. Its safety score is {a} out of 10.",
        "بناها GitHub من شيفرتها المنشورة واختبرها. ودرجة أمانها {a} من 10.";
    OnlyLooks: "It contains no code, only colours, fonts, sounds or texts.",
        "لا تحتوي على شيفرة، بل على ألوان أو خطوط أو أصوات أو نصوص فقط.";
    Brings: "What it adds", "ما تضيفه";
    IsNew: "new", "جديد";
    NobodyHasChecked: "Nobody has checked this plugin. Only add plugins from people you trust.",
        "لم يفحص أحد هذه الإضافة. لا تثبّت إلا إضافات ممن تثق بهم.";
    Everywhere: "Everywhere", "في كل مكان";
    NeedPeople: "See who is online and what they're called", "معرفة من هو متصل وما اسمه";
    NeedChats: "See your conversations and who is in them", "رؤية محادثاتك ومن فيها";
    NeedGroups: "Start and change groups, and add or remove people", "إنشاء المجموعات وتغييرها، وإضافة أشخاص أو إزالتهم";
    NeedRead: "Read messages", "قراءة الرسائل";
    NeedWrite: "Write, change and delete messages as you", "كتابة الرسائل وتعديلها وحذفها باسمك";
    NeedVoice: "See who is talking, join and leave calls, and mute you",
        "معرفة من يتحدث، ودخول المكالمات ومغادرتها، وكتم صوتك";
    NeedShows: "See and watch what others share, and stop what you share",
        "رؤية ما يشاركه الآخرون ومشاهدته، وإيقاف ما تشاركه";
    NeedFiles: "Read files that were sent, and send files", "قراءة الملفات المرسلة، وإرسال ملفات";
    NeedNotify: "Notify you while you're doing something else",
        "إرسال إشعارات إليك وأنت مشغول بشيء آخر";
    NeedClipboard: "Copy something to the clipboard, but never read it",
        "النسخ إلى الحافظة، دون قراءتها أبدًا";
    NeedSettings: "See and change all settings", "رؤية كل الإعدادات وتغييرها";
    NeedWeb: "Connect to {a}", "الاتصال بـ {a}";
    NeedChangeSent: "See what you're about to send, change it or stop it",
        "رؤية ما توشك على إرساله، وتغييره أو منعه";
    NeedChangeShown: "Change how other people's messages look to you",
        "تغيير شكل رسائل الآخرين لديك";
    NeedOwnVoice: "Process your voice", "معالجة صوتك";
    LessDetails: "Fewer details", "تفاصيل أقل";
    PluginAuthorKey: "Author's key", "مفتاح المؤلف";
    PluginHash: "Fingerprint", "البصمة";
    PluginSize: "Size", "الحجم";
    PluginSource: "Installed from", "مصدرها";
    PluginSince: "Installed on", "تاريخ التثبيت";
    PluginLicense: "License", "الترخيص";
    PluginWorked: "Processor time", "وقت المعالج";
    PluginCalls: "Calls it has made", "ما استدعته";
    PluginServers: "Servers it wanted to reach", "الخوادم التي أرادت الاتصال بها";
    PluginNotes: "Log", "السجل";
    FromFile: "A file", "ملف";
    FromList: "The public list", "القائمة العامة";
    ForAuthors: "For plugin developers", "لمطوّري الإضافات";
    ForAuthorsHint: "LANlah can watch a folder and restart the plugin in it whenever something changes.",
        "يستطيع LANlah مراقبة مجلد وإعادة تشغيل الإضافة التي فيه كلما تغيّر شيء.";
    FollowFolder: "Follow a folder", "متابعة مجلد";
    HowToWrite: "How to make a plugin", "كيف تصنع إضافة";
    OtherPrograms: "Other programs", "البرامج الأخرى";
    LetProgramsIn: "Allow other programs to use LANlah", "السماح للبرامج الأخرى باستخدام LANlah";
    LetProgramsInHint: "Each program has to ask you once and only gets what you allow. Nobody gets in from another computer.",
        "على كل برنامج أن يستأذنك مرة، ولا يحصل إلا على ما تسمح به. لا يدخل أحد من جهاز آخر.";
    ForgetProgram: "Take back its access. It has to ask again.",
        "إلغاء السماح له، وعليه أن يسأل من جديد.";
    ProgramAsks: "{a} wants to use LANlah", "يريد {a} استخدام LANlah";
    LetProgram: "Allow", "السماح";
    OnlyKnownPrograms: "Only allow programs you've started yourself.",
        "لا تسمح إلا لبرامج شغّلتها بنفسك.";
    RemovePluginTitle: "Remove this plugin?", "إزالة هذه الإضافة؟";
    RemovePluginText: "Everything it has saved is deleted too. Messages it has sent stay.",
        "يُحذف معها كل ما حفظته، أما الرسائل التي أرسلتها فتبقى.";
    CardOf: "This is from the plugin {a}. People who have it see more.",
        "هذه الرسالة من الإضافة {a}، ومن لديه الإضافة يرى المزيد.";
    ChangedByPlugin: "changed by a plugin", "غيّرتها إضافة";

    /// The icon next to the clock
    OpenLanlah: "Open LANlah", "فتح LANlah";
    QuitLanlah: "Quit LANlah", "إنهاء LANlah";
    HowYouAppear: "Your status", "حالتك";
    StaysTitle: "LANlah is still running", "ما زال LANlah يعمل";
    StaysText: "You still get messages and calls. The icon next to the clock opens the window again.",
        "ستظل الرسائل والمكالمات تصلك. والأيقونة التي بجانب الساعة تفتح النافذة من جديد.";
    StaysTextInBar: "You still get messages and calls. The icon in the menu bar opens the window again.",
        "ستظل الرسائل والمكالمات تصلك. والأيقونة التي في شريط القوائم تفتح النافذة من جديد.";
    StaysTextWithoutIcon: "You still get messages and calls. Start LANlah again to see its window.",
        "ستظل الرسائل والمكالمات تصلك. شغّل LANlah من جديد لترى نافذته.";

    /// Notices
    PageNotices: "Notifications", "الإشعارات";
    VoiceBegan: "In the call: {a}", "في المكالمة: {a}";
    InterestPersonal: "Only what's for me", "ما يخصني فقط";
    InterestPersonalHint: "Replies to you, votes, and messages that mention you",
        "الردود عليك والتصويتات والرسائل التي تذكرك";
    NoticesHint: "They come from your system, and only while you aren't looking at LANlah. With “Do not disturb”, there are none.",
        "تأتي من نظامك، وفقط عندما لا تكون نافذة LANlah أمامك. ولا يظهر شيء منها في وضع «عدم الإزعاج».";
    NoticeMessagesHint: "Every conversation can have its own setting, in its details",
        "لكل محادثة إعدادها الخاص في تفاصيلها";
    NoticeWording: "What they show", "ما يظهر فيها";
    WordingEverything: "Name and text", "الاسم والنص";
    WordingSender: "Name", "الاسم";
    WordingNothing: "Neither", "لا هذا ولا ذاك";
    NoticeCalls: "Calls", "المكالمات";
    NoticeCallsHint: "You can answer or decline right there", "يمكنك الرد أو الرفض من الإشعار نفسه";
    NoticeVoices: "Group calls", "مكالمات المجموعات";
    NoticeVoicesHint: "When the first person joins", "عندما ينضم أول شخص";
    NoticeOthers: "Everything else", "ما عدا ذلك";
    NoticeOthersHint: "Saved or requested files, finished votes, and problems",
        "ملفات حُفظت أو طُلبت، وتصويتات انتهت، ومشكلات";
    NoticeSound: "With a sound", "مع صوت";
    NoticeSoundHint: "The one your system uses for messages. Calls always ring.",
        "الصوت الذي يستخدمه نظامك للرسائل. والمكالمات ترن دائمًا.";
    NoticeTrialTitle: "See an example", "مشاهدة مثال";
    NoticeTrialHint: "If nothing shows up, check your system's settings.",
        "إن لم يظهر شيء، فراجع إعدادات نظامك.";
    ShowNotice: "Show", "إظهار";
    NoticeTrial: "This is what a notification looks like.", "هكذا يبدو الإشعار.";

    /// Keys
    PageKeys: "Shortcuts", "الاختصارات";
    KeysEverywhere: "In any program", "في أي برنامج";
    KeysEverywhereHint: "They work in games too. LANlah never looks at any other keys.",
        "تعمل في الألعاب أيضًا، ولا ينظر LANlah إلى أي مفاتيح أخرى.";
    KeysAskingHint: "Here, only the desktop can listen for keys. It asks you which ones you want to use.",
        "هنا لا يستطيع متابعة المفاتيح إلا سطح المكتب، وسيسألك أيها تريد استخدامه.";
    KeysAsk: "Let the desktop listen for them", "السماح لسطح المكتب بمتابعتها";
    KeysHereHint: "This desktop doesn't let programs listen for keys while another window is in the foreground.",
        "لا يسمح سطح المكتب هذا للبرامج بمتابعة المفاتيح عندما تكون نافذة أخرى في المقدمة.";
    KeysElsewhere: "To change them, open the keyboard shortcuts in your desktop's settings.",
        "لتغييرها افتح اختصارات لوحة المفاتيح في إعدادات سطح المكتب.";
    ChooseKeys: "Choose…", "اختر…";
    KeysTaken: "These are your push-to-talk keys. Choose others.",
        "هذه مفاتيح التحدث لديك، فاختر غيرها.";
    KeyTalk: "Push to talk", "التحدث أثناء الضغط";
    KeyMute: "Mute and unmute", "كتم الميكروفون وتشغيله";
    KeyDeafen: "Stop hearing everyone, and start again", "إيقاف سماع الجميع، ثم إعادته";
    KeyNoise: "Remove the noise around you, and keep it again", "إزالة الضجيج من حولك، ثم إبقاؤه";
    KeyAnswer: "Answer a call", "الرد على مكالمة";
    KeyLeave: "Hang up", "إنهاء المكالمة";
    KeyLeaveHint: "Declines a call or leaves it", "رفض المكالمة أو مغادرتها";
    KeysInWindow: "In the window", "في النافذة";
    KeysInWindowHint: "You can do everything without a mouse", "تستطيع فعل كل شيء دون فأرة";
    KeyNext: "Next or previous item", "العنصر التالي أو السابق";
    KeyAround: "The next item in that direction", "أقرب عنصر في ذلك الاتجاه";
    KeyPress: "Press it, or open its menu", "الضغط عليه أو فتح قائمته";
    KeyMenu: "Open its menu", "فتح قائمته";
    KeyBack: "Go back step by step, up to the start screen", "الرجوع خطوة بخطوة حتى شاشة البداية";
    KeyNeighbour: "Previous or next conversation", "المحادثة السابقة أو التالية";
    KeyCorrect: "Edit your last message", "تعديل آخر رسالة لك";
    KeySize: "Larger, smaller, normal size", "تكبير، تصغير، الحجم المعتاد";

    /// The desktop
    PageDesktop: "Startup and window", "بدء التشغيل والنافذة";
    WindowTitle: "Window", "النافذة";
    WhenClosed: "When you close it", "عند إغلاقها";
    WhenClosedHint: "Messages, calls and files can keep going without it",
        "يمكن أن تستمر الرسائل والمكالمات والملفات من دونها";
    GoesOn: "Keep running", "الاستمرار";
    QuitsToo: "Quit", "الإنهاء";
    IconAtClock: "Icon next to the clock", "أيقونة بجانب الساعة";
    IconInBar: "Icon in the menu bar", "أيقونة في شريط القوائم";
    IconHint: "Lights up when there's something new, swings during a call, and has a menu for everything that doesn't need a window",
        "تضيء عند وصول جديد، وتهتز أثناء المكالمة، وفيها قائمة بكل ما لا يحتاج إلى نافذة";
    IconHasNoPlace: "This desktop has no place for it. On GNOME, the extension AppIndicator adds one.",
        "لا مكان لها في سطح المكتب هذا. وفي GNOME تضيفه إضافة AppIndicator.";
    StartTitle: "Startup", "بدء التشغيل";
    Autostart: "Start with the computer", "التشغيل مع الجهاز";
    AutostartHint: "So you don't miss anything because you forgot to open LANlah",
        "حتى لا يفوتك شيء لأنك نسيت فتح LANlah";
    StartHidden: "Without the window", "دون النافذة";
    StartHiddenHint: "Only the icon appears at first", "تظهر الأيقونة وحدها في البداية";
    AutostartFailed: "The system doesn't allow LANlah to start by itself",
        "لا يسمح النظام لـ LANlah بأن يعمل تلقائيًا";

    /// Home
    OnTheLineNow: "on the line right now", "على الخط الآن";
    NobodyNearby: "Nobody else is on the line yet", "لا أحد غيرك على الخط بعد";
    LookingOn: "LANlah is looking on these networks:", "يبحث LANlah في هذه الشبكات:";
    NetworkUnused: "switched off in the settings", "موقوفة في الإعدادات";
    SameNetwork: "Is your friend in one of them, with LANlah open? If you still don't see each other, add their address.",
        "هل صديقك في إحداها وLANlah مفتوح لديه؟ إن لم يظهر أحدكما للآخر، فأضف عنوانه.";
    CopyAddress: "Copy my address", "نسخ عنواني";
    NobodyFound: "Try part of a name or a word from a message.",
        "جرّب جزءًا من اسم أو كلمة من رسالة.";
    GroupPart: "Group", "المجموعة";
    RulesPart: "Rules and storage", "القواعد والتخزين";
    NotNow: "Not on the line", "ليسوا على الخط";

    /// Sidebar
    Search: "Search", "بحث";
    Nearby: "Nearby", "بالقرب منك";
    HomeAgain: "Start screen", "شاشة البداية";
    ListGroups: "Groups", "المجموعات";
    ListPeople: "People", "الأشخاص";
    NewGroup: "New group", "مجموعة جديدة";
    AddByAddress: "Add by address", "إضافة بالعنوان";
    Settings: "Settings", "الإعدادات";
    You: "You", "أنت";

    /// Availability
    Online: "On the line", "على الخط";
    Idle: "Away", "بعيد عن الجهاز";
    Busy: "Do not disturb", "عدم الإزعاج";
    Hidden: "Invisible", "غير مرئي";
    Offline: "Off the line", "خارج الخط";
    LastSeen: "Last seen", "آخر ظهور";

    /// Conversation
    WriteTo: "Write to", "اكتب إلى";
    EmptyChat: "Nothing here yet. Say hello!", "لا شيء هنا بعد، ألقِ التحية!";
    NotMember: "You're no longer in this group", "لم تعد عضوًا في هذه المجموعة";
    MessageDeleted: "Message deleted", "حُذفت الرسالة";
    Undo: "Undo", "تراجع";
    MessageMissing: "The original message isn't here", "الرسالة الأصلية غير موجودة";
    BlockedMessage: "Message from someone you've blocked", "رسالة من شخص حظرته";
    Edited: "edited", "معدّلة";
    NewThings: "New", "جديد";
    NewSince: "{a} since {b}", "{a} منذ {b}";
    CatchingUp: "Catching up: {a} of {b}", "جارٍ جلب ما فاتك: {a} من {b}";
    CatchingUpFrom: "from {a}", "من {a}";
    CatchingUpShort: "Catching up, {a}", "جلب ما فاتك، {a}";
    JumpToLatest: "Jump to latest", "إلى الأحدث";
    WillBeDelivered: "Will arrive when they're back online", "تصل عند اتصال الطرف الآخر";
    ReplyingTo: "Replying to", "رد على";
    EditingMessage: "Editing message", "تعديل الرسالة";

    /// Files
    Attach: "Send files", "إرسال ملفات";
    AttachFiles: "Files", "ملفات";
    AttachPart: "Part of a video", "جزء من فيديو";
    AttachFolder: "A whole folder", "مجلد كامل";
    LetGo: "Drop to send to {a}", "أفلت للإرسال إلى {a}";
    WaitsForFiles: "Will be sent as soon as its files are ready", "تُرسل بمجرد أن تجهز ملفاتها";
    OnceFor: "Large files are only sent once, to people who are online now: {a}",
        "تُرسل الملفات الكبيرة مرة واحدة إلى المتصلين الآن: {a}";
    OnceAway: "Large files are only sent once, to people who are online, and nobody is. The others have to ask you for it later.",
        "تُرسل الملفات الكبيرة مرة واحدة إلى المتصلين، ولا أحد متصل الآن. على الآخرين أن يطلبوه منك لاحقًا.";
    OnceAwayDirect: "Large files are only sent once, and {a} is offline. They'll have to ask you for it later.",
        "تُرسل الملفات الكبيرة مرة واحدة، و{a} غير متصل. سيُطلب منك لاحقًا.";
    Download: "Download", "تنزيل";
    ShowInFolder: "Show in its folder", "إظهاره في مجلده";
    SaveAs: "Save as…", "حفظ باسم…";
    RemoveFile: "Delete from the disk", "حذفه من القرص";
    Pause: "Pause", "إيقاف مؤقت";
    PauseKeeps: "Pause, and keep what has arrived", "إيقاف مؤقت مع الاحتفاظ بما وصل";
    CancelDeletes: "Cancel, and delete what has arrived", "إلغاء وحذف ما وصل";
    GoOn: "Resume", "متابعة";
    PauseDownload: "Pause the download", "إيقاف التنزيل مؤقتًا";
    GoOnDownload: "Resume the download", "متابعة التنزيل";
    CancelDownload: "Cancel the download", "إلغاء التنزيل";
    LookInside: "Look inside", "تصفح المحتوى";
    PickFolder: "Select everything in it", "تحديد كل ما فيه";
    DropFolder: "Select nothing in it", "إلغاء تحديد ما فيه";
    PickMore: "Choose more", "اختيار المزيد";
    RestNotPicked: "you didn't select the rest", "لم تحدد الباقي";
    SearchInside: "Search this folder", "ابحث في المجلد";
    AllInside: "Everything", "الكل";
    AllFound: "Everything that was found", "كل ما عُثر عليه";
    AreHere: "{a} of them downloaded", "نُزّل منها {a}";
    PickHint: "Nothing selected yet", "لم تحدد شيئًا بعد";
    NothingInside: "This folder is empty", "هذا المجلد فارغ";
    AskingInside: "Loading the list of files", "جارٍ تحميل قائمة الملفات";
    NobodyKnowsInside: "Nobody who has this folder is online. As soon as someone is, you'll see its contents here.",
        "لا أحد ممن لديهم هذا المجلد متصل الآن. سترى محتواه هنا بمجرد أن يتصل أحدهم.";
    CopyFingerprint: "Copy the fingerprint", "نسخ البصمة";
    TryAgain: "Try again", "إعادة المحاولة";
    AskForIt: "Ask {a} for it", "اطلبه من {a}";
    AskAgain: "Ask again", "اطلبه مجددًا";
    FileMissed: "You weren't online when this was sent, so you can't download it.",
        "لم تكن متصلًا عند إرساله، لذلك لا يمكنك تنزيله.";
    FileAsked: "You've asked {a} for it", "طلبته من {a}";
    FileNotAgain: "{a} doesn't want to send it again", "لا يريد {a} إرساله مجددًا";
    FileWaits: "Waiting for someone who has it to come online", "بانتظار أن يتصل شخص لديه الملف";
    FileWaitsFor: "Waiting for {a} to come online", "بانتظار اتصال {a}";
    FilePaused: "Paused at {a} of {b}", "متوقف عند {a} من {b}";
    Of: "{a} of {b}", "{a} من {b}";
    TimeLeft: "{a} left", "بقي {a}";
    NoFiles: "People need a newer version of LANlah to see files. Still without it: {a}",
        "يحتاج عرض الملفات إلى إصدار أحدث من LANlah. ولا يزال من دونه: {a}";
    Details: "Details", "التفاصيل";
    HideDetails: "Close the details", "إغلاق التفاصيل";
    DetailsTitle: "Always open the details of files", "فتح تفاصيل الملفات دائمًا";
    DetailsHint: "Who has which parts, and how fast they move",
        "من لديه أي الأجزاء، وبأي سرعة تنتقل";
    FileParts: "Parts", "الأجزاء";
    Each: "{a} each", "كل جزء {a}";
    PartsMoving: "On their way", "في الطريق الآن";
    PartsHint: "The whole file as a line: solid where parts have arrived, and coloured where they're moving right now",
        "الملف كله في خط: يكون صلبًا حيث وصلت الأجزاء، وملونًا حيث تنتقل الآن";
    FileReceived: "Received", "ما وصلك";
    FileSent: "Sent", "ما أرسلته";
    Copies: "{a} copies", "{a} نسخة";
    FileTook: "Time and average speed", "المدة ومتوسط السرعة";
    FileHash: "Fingerprint (BLAKE3)", "البصمة (BLAKE3)";
    CopyHash: "Copy it in full", "نسخها كاملة";
    FromThem: "Received from them", "ما وصل من هذا الشخص";
    ToThem: "Sent to them", "ما أُرسل إلى هذا الشخص";
    AlmostThere: "It has arrived, and your system is checking it", "وصل، والنظام يتحقق منه الآن";
    FileGone: "It's not here anymore", "لم يعد موجودًا هنا";
    FileMadeRoom: "Deleted here to make room for newer files", "حُذف من هنا لإفساح المجال لملفات أحدث";
    OriginalGone: "The original isn't where it was, so nobody can download it",
        "لم يعد الأصل في مكانه، فلا يستطيع أحد تنزيله";
    OriginalChanged: "It has changed since it was sent, so nobody can download it",
        "تغيّر منذ إرساله، فلا يستطيع أحد تنزيله";
    DiskFull: "There's not enough space on the disk", "لا توجد مساحة كافية على القرص";
    DiskLimit: "This disk doesn't support files this large", "لا يدعم هذا القرص ملفات بهذا الحجم";
    DiskBroken: "The disk can't be used", "تعذر استخدام القرص";
    FolderTooMuch: "This folder has too much in it to be sent", "محتوى هذا المجلد أكبر من أن يُرسل";
    GotIt: "Received by: {a}", "وصل إلى: {a}";
    CanGetIt: "Can still download it: {a}", "ما زال متاحًا لـ: {a}";
    NobodyGotIt: "Nobody was online to get it", "لم يكن أحد متصلًا ليستلمه";
    AsksForIt: "{a} is asking for it", "يطلبه {a}";
    SendIt: "Send it", "أرسله";
    DoNotSendIt: "No", "لا";
    FileWanted: "{a} missed {b} and is asking for it", "فات {a} استلام {b} ويطلبه منك";
    FileGiven: "{a} is sending you {b}", "يرسل إليك {a} ما طلبته: {b}";
    FileRefused: "{a} doesn't want to send {b} again", "لا يريد {a} إرسال {b} مجددًا";
    FileSaved: "Saved as {a}", "حُفظ باسم {a}";
    PastedPicture: "Picture", "صورة";
    CopyPicture: "Copy the picture", "نسخ الصورة";
    CannotCopy: "This couldn't be copied", "تعذر نسخ ذلك";
    PictureBefore: "Previous", "السابقة";
    PictureAfter: "Next", "التالية";
    OpenProgramTitle: "Open this program?", "فتح هذا البرنامج؟";
    OpenProgramText: "It was sent by someone else and can do anything on this computer. Only open it if you were expecting it.",
        "أرسله شخص آخر ويستطيع فعل أي شيء على هذا الجهاز. لا تفتحه إلا إذا كنت تتوقعه.";
    FetchAnywayTitle: "Download it anyway?", "تنزيله على أي حال؟";
    FetchAnywayText: "Large files already use {a} of the {b} you've set for them.",
        "تشغل الملفات الكبيرة {a} من أصل {b} خصصتها لها.";

    /// Formats
    Formatting: "Formatting", "التنسيق";
    Bold: "Bold", "عريض";
    Italic: "Italic", "مائل";
    Struck: "Strikethrough", "مشطوب";
    LinkTo: "Link", "رابط";
    Title: "Heading", "عنوان";
    Bullets: "List", "قائمة";
    Numbers: "Numbered list", "قائمة مرقّمة";
    Tasks: "Tasks", "مهام";
    Quote: "Quote", "اقتباس";
    Code: "Code", "شيفرة";
    CodeBlock: "Code block", "كتلة شيفرة";
    Table: "Table", "جدول";
    Column: "Column", "عمود";
    Rule: "Dividing line", "خط فاصل";
    MoreRoom: "Use the whole window", "استخدام النافذة كلها";
    LessRoom: "Back to the conversation", "العودة إلى المحادثة";
    Preview: "This is how others will see it", "هكذا سيراها الآخرون";

    BeginningDirect: "This is the beginning of your conversation with {a}.",
        "هذه بداية محادثتك مع {a}.";
    BeginningGroup: "This is the beginning of {a}.", "هذه بداية {a}.";
    Forgotten: "Older messages are no longer kept.", "لم تعد الرسائل الأقدم محفوظة.";
    ForgottenAfter: "Older messages were deleted after {a}.", "حُذفت الرسائل الأقدم بعد {a}.";
    ForgottenCleared: "You deleted the older messages.", "حذفت الرسائل الأقدم.";
    YouBlocked: "You've blocked this person", "لقد حظرت هذا الشخص";
    IsWriting: "{a} is typing…", "{a} يكتب…";
    TwoWriting: "{a} and {b} are typing…", "{a} و{b} يكتبان…";
    ManyWriting: "Several people are typing…", "عدة أشخاص يكتبون…";
    Writing: "typing…", "يكتب…";
    SeenBy: "Seen by {a}", "شاهدها {a}";

    /// Voices
    Call: "Call", "اتصال";
    TalkWithGroup: "Talk with the group", "تحدث مع المجموعة";
    JoinVoice: "Join", "انضم";
    JoinAndWatch: "Join and watch", "انضم وشاهد";
    Calling: "Calling…", "جارٍ الاتصال…";
    IsCalling: "is calling you", "يتصل بك";
    AnswerCall: "Answer", "أجب";
    DeclineCall: "Decline", "رفض";
    HangUp: "Hang up", "إنهاء المكالمة";
    LeaveVoice: "Leave the call", "مغادرة المكالمة";
    MicrophoneIsOn: "Microphone is on", "الميكروفون يعمل";
    MicrophoneIsOff: "Microphone is off", "الميكروفون مكتوم";
    SoundIsOn: "Sound is on", "الصوت يعمل";
    SoundIsOff: "Sound is off", "الصوت متوقف";
    // Without a call, nobody has to think that the microphone is on all the time.
    MicrophoneOnInCalls: "Microphone on in calls", "الميكروفون يعمل في المكالمات";
    MicrophoneOffInCalls: "Microphone off in calls", "الميكروفون مكتوم في المكالمات";
    SoundOnInCalls: "Sound on in calls", "الصوت يعمل في المكالمات";
    SoundOffInCalls: "Sound off in calls", "الصوت متوقف في المكالمات";
    NoiseIsRemoved: "Noise removal is on", "إزالة الضجيج تعمل";
    NoiseIsKept: "Noise removal is off", "إزالة الضجيج متوقفة";
    ShowIsOn: "Screen sharing is on", "مشاركة الشاشة تعمل";
    ShowIsOff: "Screen sharing is off", "مشاركة الشاشة متوقفة";
    Options: "Options", "الخيارات";
    Sound: "Sound", "الصوت";
    NoiseRemoval: "Noise removal", "إزالة الضجيج";
    LostTheLine: "Waiting {a}", "في الانتظار {a}";
    CallDeclined: "{a} can't talk right now", "لا يستطيع {a} التحدث الآن";
    NoAnswer: "{a} didn't answer", "لم يُجب {a}";
    NoVoice: "{a} needs a newer version of LANlah to talk",
        "يحتاج {a} إلى إصدار أحدث من LANlah للتحدث";
    VolumeOf: "Volume", "مستوى الصوت";
    SilenceSomebody: "Mute for yourself", "كتم هذا الشخص عندك";
    HearSomebody: "Hear this person again", "سماع هذا الشخص من جديد";
    TalkedByYou: "You called and talked for {b}", "اتصلت وتحدثتما مدة {b}";
    Talked: "{a} called and you talked for {b}", "اتصل {a} وتحدثتما مدة {b}";
    GroupTalked: "The call lasted {a}", "استمرت المكالمة {a}";
    UnansweredByYou: "You called, but nobody answered", "اتصلت ولم يُجب أحد";
    MissedCall: "Missed call from {a}", "مكالمة فائتة من {a}";
    MicrophoneTrouble: "The microphone isn't working", "الميكروفون لا يعمل";
    SpeakersTrouble: "The speakers aren't working", "السماعات لا تعمل";

    /// Shows
    Watch: "Watch", "شاهد";
    WatchOf: "Watch {a}'s screen", "شاهد شاشة {a}";
    StopWatching: "Stop watching", "إيقاف المشاهدة";
    WhatToShow: "What do you want to share?", "ماذا تريد أن تشارك؟";
    ShowSomething: "Share a screen or a window", "شارك شاشة أو نافذة";
    ShowSomethingElse: "Share something else or change the quality", "غيّر ما تشاركه أو جودته";
    ShareAnother: "Share something else", "مشاركة شيء آخر";
    MoreSettings: "More settings", "مزيد من الإعدادات";
    ScreenNumber: "Screen {a}", "الشاشة {a}";
    NothingToShow: "Looking for screens and windows", "جارٍ البحث عن الشاشات والنوافذ";
    ShowingNeedsMore: "Screen sharing needs macOS 14 or newer",
        "تتطلب مشاركة الشاشة macOS 14 أو أحدث";
    ChooseThere: "Choose a screen or a window", "اختيار شاشة أو نافذة";
    StopShowing: "Stop sharing", "إيقاف المشاركة";
    ShowsScreen: "Sharing a screen", "مشاركة شاشة";
    ShowsWindow: "Sharing a window", "مشاركة نافذة";
    WhoWatches: "Who's watching", "من يشاهد";
    NobodyWatches: "Nobody is watching right now", "لا أحد يشاهد الآن";
    NobodyWatchesHint: "Nothing is sent until someone starts watching", "لا يُرسل شيء حتى يبدأ أحد بالمشاهدة";
    WatchersUnknown: "{a} has an older version of LANlah, which doesn't say who else is watching",
        "لدى {a} إصدار أقدم من LANlah لا يذكر من يشاهد غيرك";
    FillScreen: "Full screen", "ملء الشاشة";
    LeaveFullScreen: "Leave full screen", "الخروج من ملء الشاشة";
    ShowNumbers: "Connection details", "تفاصيل الاتصال";
    DetachShow: "Open in a separate window", "فتح في نافذة مستقلة";
    AttachShow: "Bring it back", "إعادته إلى مكانه";
    PlayFilm: "Play", "تشغيل";
    FilmIsApart: "Playing in its own window", "يعمل في نافذة مستقلة";
    FilmBroken: "This video is damaged", "هذا الفيديو تالف";
    FilmOpens: "Opening the video…", "جارٍ فتح الفيديو…";
    CutFilm: "Send only a part of it", "إرسال جزء منه فقط";
    CutHint: "Drag the two ends of the line to choose a part", "اسحب طرفي الخط لاختيار الجزء الذي تريده";
    CutStiff: "A part of this video has to begin where the video does. Drag the right end to choose where it stops",
        "لا يمكن أن يبدأ جزء من هذا الفيديو إلا من أوله. اسحب الطرف الأيمن لتحديد نهايته";
    TakePart: "Attach this part", "إرفاق هذا الجزء";
    TakeWhole: "Attach all of it", "إرفاقه كاملًا";
    Roughly: "about {a}", "نحو {a}";
    FilmUncut: "This kind of video can't be cut. You can still send all of it", "لا يمكن قص هذا النوع من الفيديو، لكنك تستطيع إرساله كاملًا";
    FilmUnknown: "LANlah can't play this kind of video. You can still download it", "لا يستطيع LANlah تشغيل هذا النوع من الفيديو، لكنك تستطيع تنزيله";
    SoundOfFilm: "Sound track", "المسار الصوتي";
    FilmWaits: "Nobody who has this video is online. It goes on as soon as someone comes back", "لا أحد ممن لديهم هذا الفيديو متصل الآن. سيستمر حالما يعود أحدهم";
    IsNotOnTop: "Doesn't stay on top", "لا يبقى في المقدمة";
    IsOnTop: "Stays on top", "يبقى في المقدمة";
    VolumeOfShow: "Volume of the shared screen", "مستوى صوت الشاشة";
    ShowIsSilent: "Others can see it, but they can't hear it", "يراه الآخرون لكنهم لا يسمعونه";
    PerSecond: "{a} per second", "{a} في الثانية";
    ShowFailed: "This can't be shared anymore", "لم تعد مشاركة هذا ممكنة";

    /// What happened in a group
    CreatedByYou: "You created the group", "أنشأت المجموعة";
    CreatedBy: "{a} created the group", "أنشأ {a} المجموعة";
    AddedByYou: "You added {b}", "أضفت إلى المجموعة: {b}";
    AddedYou: "{a} added you", "أضافك {a} إلى المجموعة";
    Added: "{a} added {b}", "أضاف {a} إلى المجموعة: {b}";
    YouLeft: "You left the group", "غادرت المجموعة";
    Left: "{a} left the group", "غادر {a} المجموعة";
    RemovedByYou: "You removed {b}", "أزلت من المجموعة: {b}";
    RemovedYou: "{a} removed you from the group", "أزالك {a} من المجموعة";
    Removed: "{a} removed {b}", "أزال {a} من المجموعة: {b}";
    NamedByYou: "You named the group {b}", "غيّرت اسم المجموعة إلى {b}";
    Named: "{a} named the group {b}", "غيّر {a} اسم المجموعة إلى {b}";
    NewEmblemByYou: "You changed the group picture", "غيّرت صورة المجموعة";
    NewEmblem: "{a} changed the group picture", "غيّر {a} صورة المجموعة";

    /// What a group decides together
    Proposes: "{a} proposes a rule", "يقترح {a} قاعدة";
    ProposedByYou: "You proposed a rule", "اقترحت قاعدة";
    Suggests: "{a} proposes", "يقترح {a}";
    SuggestedByYou: "You propose", "تقترح";
    VoteBegan: "A vote has begun", "بدأ تصويت";
    RuleKeep: "Keep messages {a}", "الاحتفاظ بالرسائل {a}";
    RuleRoom: "Use up to {a} for files on every computer", "تخصيص {a} للملفات على كل جهاز";
    RuleLarge: "Only send files from {a} once", "إرسال الملفات من {a} فأكثر مرة واحدة فقط";
    RuleLast: "Always keep the last {a} messages", "الاحتفاظ دائمًا بآخر {a} رسالة";
    RuleNotLast: "Delete old messages, even the last ones", "حذف الرسائل القديمة حتى الأخيرة منها";
    For: "for {a}", "لمدة {a}";
    ForEver: "forever", "دائمًا";
    Agree: "Agree", "أوافق";
    Disagree: "Disagree", "لا أوافق";
    AgreeOf: "{a} of {b} agree", "وافق {a} من {b}";
    Until: "until {a}", "حتى {a}";
    RuleAccepted: "Accepted, {a} of {b} agree", "قُبلت بموافقة {a} من {b}";
    RuleRejected: "Rejected, {a} of {b} disagree", "رُفضت، لم يوافق {a} من {b}";
    RuleExpired: "Nothing changes, because too few people voted in time",
        "لا يتغير شيء، لم يصوّت عدد كافٍ في الوقت المحدد";
    GroupAccepted: "{a} agreed: {b}", "اتفقت مجموعة {a}: {b}";
    GroupRejected: "{a} rejected: {b}", "رفضت مجموعة {a}: {b}";

    /// How a conversation is kept
    KeepMessages: "Keep messages", "الاحتفاظ بالرسائل";
    AsInSettings: "As in the settings", "كما في الإعدادات";
    AsUsual: "As usual", "كالمعتاد";
    ProposeRule: "Propose a rule…", "اقتراح قاعدة…";
    LastMessages: "the last messages", "آخر الرسائل";
    LastStay: "The last {a} always stay", "آخر {a} تبقى دائمًا";
    LastGo: "Even the last ones go", "حتى الأخيرة تُحذف";
    VoteOn: "Vote on {a}", "التصويت على {a}";
    ProposeTitle: "How long does the group keep messages?", "كم تحتفظ المجموعة بالرسائل؟";
    ProposeHint: "More than half of you have to agree within three days. Everyone can still keep them longer or shorter on their own computer.",
        "يجب أن يوافق أكثر من نصفكم خلال ثلاثة أيام. ويستطيع كل عضو الاحتفاظ بها مدة أطول أو أقصر على جهازه.";
    Propose: "Propose", "اقترح";
    ProposeRoom: "Propose another limit…", "اقتراح حد آخر…";
    ProposeRoomTitle: "How much space do files get?", "كم مساحة تُخصص للملفات؟";
    ProposeRoomHint: "Above this, files that nobody has opened for the longest time are deleted from everyone's computer. More than half of you have to agree within three days. Everyone can still give them less.",
        "عند تجاوزها تُحذف من أجهزة الجميع الملفات التي لم تُفتح منذ أطول مدة. يجب أن يوافق أكثر من نصفكم خلال ثلاثة أيام. ويستطيع كل عضو تخصيص مساحة أقل.";
    ProposeLarge: "Propose which files are large…", "اقتراح ما يُعد كبيرًا…";
    ProposeLargeTitle: "Which files are sent only once?", "أي الملفات تُرسل مرة واحدة فقط؟";
    ProposeLargeHint: "Files from this size only go to people who are online. The others have to ask for them. More than half of you have to agree within three days.",
        "الملفات من هذا الحجم فأكثر تصل فقط إلى المتصلين، وعلى الآخرين طلبها. يجب أن يوافق أكثر من نصفكم خلال ثلاثة أيام.";
    EarlierVersions: "Earlier versions", "النسخ السابقة";
    OriginTitle: "Message details", "تفاصيل الرسالة";
    OriginNumber: "of {a} in this conversation", "من {a} في هذه المحادثة";
    OriginGenuine: "Signed by {a}. Nobody has changed it since.",
        "وقّعها {a}، ولم يغيّر أحد فيها شيئًا منذ ذلك الحين.";
    OriginForged: "The signature doesn't match. {a} didn't write it like this.",
        "التوقيع غير مطابق، فلم يكتبها {a} بهذا الشكل.";
    OriginDeleted: "It was deleted, so there's nothing left to check.",
        "حُذفت، فلم يبقَ منها ما يمكن التحقق منه.";
    WrittenAt: "Written", "كُتبت";
    ArrivedAt: "Arrived", "وصلت";
    AtOnce: "immediately", "فورًا";
    Later: "{a} later", "بعد {a}";
    HandedOverBy: "Passed on by", "مرّرها";
    OwnNumber: "Number among their messages", "ترتيبها بين ما كتبه صاحبها";
    EntriesSince: "Entries since then", "المدخلات منذ ذلك الحين";
    SizeOnTheWay: "Size when sent", "حجمها أثناء النقل";
    BuildsOn: "Builds on", "تستند إلى";
    NotHereAnyMore: "No longer here", "لم تعد هنا";
    OnlyAChange: "changed something", "غيّر شيئًا";
    Fingerprint: "Fingerprint (BLAKE3)", "البصمة (BLAKE3)";
    Signature: "Signature (Ed25519)", "التوقيع (Ed25519)";
    Takes: "What LANlah is using right now", "ما يستهلكه LANlah الآن";
    TakesHint: "Measured by the system, once a second while you're looking at it",
        "بقياس النظام، مرة كل ثانية ما دمت تنظر إليه";
    TakesProcessor: "Processor", "المعالج";
    TakesMemory: "Memory", "الذاكرة";
    RunningFor: "Running for", "يعمل منذ";
    ShowDetails: "Screen sharing details", "تفاصيل مشاركة الشاشة";
    TheProcessor: "the processor ({a})", "المعالج ({a})";
    PictureViewers: "Viewers", "المشاهدون";
    PictureFormat: "Format", "الصيغة";
    EncodedBy: "Encoded by", "يرمّزه";
    DecodedBy: "Decoded by", "يفك ترميزه";
    PictureSize: "Resolution", "الدقة";
    PictureRate: "Frames per second", "الإطارات في الثانية";
    PictureSpeed: "Speed", "السرعة";
    EncodingTime: "Encoding a frame takes", "ترميز الإطار يستغرق";
    DecodingTime: "Decoding a frame takes", "فك ترميز الإطار يستغرق";
    OnTheWay: "On the way", "في الطريق";
    LateBy: "Behind the fastest frame", "التأخر عن أسرع إطار";
    PicturesHeld: "Delayed, so that nothing freezes", "مؤجل حتى لا تتجمد الصورة";
    StyleWish: "{a} recommends: {b}", "اقتراح {a}: {b}";
    SoundWaits: "The sound waits for the picture", "انتظار الصوت للصور";
    Behind: "Total delay", "التأخير الإجمالي";
    LeftOut: "Skipped, because the connection is full", "إطارات متروكة لامتلاء الاتصال";
    NewStarts: "Keyframes", "إطارات رئيسية";
    Repairs: "Repairs with an older frame", "إصلاحات بإطار أقدم";
    LayerGood: "For everyone with a fast enough connection", "لمن اتصاله سريع بما يكفي";
    LayerLight: "For everyone else", "لمن عداهم";
    PassingOn: "How it gets to everyone", "كيف يصل إلى الجميع";
    PassingToHint: "The share of your upload that goes to them", "حصته مما ترسله";
    PassingOnHint: "The share of the picture that goes through them", "حصة الصور التي تمر عبره";
    PassingFrom: "Where it comes from", "من أين يصل";
    PassingFromHint: "The share of the picture that comes from them", "حصة الصور التي تصل منه";
    HandsOn: "Passes on {a}", "يمرّر {a}";
    GetsFromOthers: "gets it from the others", "يصله من الآخرين";
    DoesWithout: "Misses {a} of the frames, because their connection is full",
        "ينقصه {a} من الإطارات لامتلاء اتصاله";
    SeesLater: "Sees everything {a} later", "يصله كل شيء متأخرًا {a}";
    OthersSend: "The others send", "يرسل الآخرون";
    YouHandOn: "You pass on", "تمرّر أنت";
    YourLine: "Your connection can upload", "يستطيع اتصالك رفع";
    VotesTitle: "Who has voted, and when", "من صوّت، ومتى";
    VoteAgrees: "agrees", "موافق";
    VoteDisagrees: "disagrees", "غير موافق";
    HasNotVoted: "hasn't voted", "لم يصوّت";
    VotesNeeded: "Votes needed", "الأصوات اللازمة";
    VoteEnds: "Ends", "ينتهي";
    GiversTitle: "Who sends what", "من يرسل ماذا";
    GiversDone: "Everything is here.", "كل شيء هنا.";
    Everything: "Always show technical details", "إظهار التفاصيل التقنية دائمًا";
    EverythingHint: "Numbers, fingerprints, formats and speeds, wherever there are any. Otherwise they're one press away.",
        "الأرقام والبصمات والصيغ والسرعات أينما وُجدت. وإلا فهي على بُعد ضغطة واحدة.";
    Chain: "Chain", "السلسلة";
    ChainLength: "length of the chain", "طول السلسلة";
    ChainWhole: "It's unbroken. Everyone signs what they write and names what came before, so nobody can change, remove or slip in anything without the others noticing.",
        "متصلة بلا انقطاع. كلٌّ يوقّع ما يكتبه ويذكر ما سبقه، فلا يستطيع أحد تغيير شيء أو حذفه أو دسّه دون أن يلاحظ الآخرون.";
    ChainPartly: "Everything is signed. Messages from versions before 0.4 don't name what came before them, so only later ones are linked.",
        "كل شيء موقّع. لكن ما كُتب بإصدارات قبل 0.4 لا يذكر ما سبقه، فلا يترابط إلا ما كُتب بعد ذلك.";
    ChainWaits: "Others have seen something that hasn't arrived here yet. It comes as soon as someone who has it is online.",
        "رأى آخرون شيئًا لم يصل إلى هنا بعد، وسيصل عندما يتصل شخص لديه ذلك.";
    ChainSplit: "{a} signed two different things as number {b}. Either they use the same identity on two computers, or they've told people different things.",
        "وقّع {a} شيئين مختلفين بالرقم {b}. إما أنه يستخدم الهوية نفسها على جهازين، أو أنه أخبر الناس بأشياء مختلفة.";
    ChainBackdated: "Number {b} by {a} claims to be older than what it refers to. Perhaps their clock was wrong.",
        "يدّعي القيد رقم {b} من {a} أنه أقدم مما يذكره، وربما كانت ساعته خاطئة.";
    ChainDoubt: "Something in {a} doesn't add up. Its chain explains what.",
        "شيء ما في {a} غير متطابق، والتفاصيل في سلسلته.";
    ChainHere: "On this computer", "على هذا الجهاز";
    ChainGone: "Deleted, or too old to be kept", "حُذف أو تجاوز مدة الحفظ";
    ChainExpected: "On its way", "في الطريق";
    ChainUnlinked: "From versions before 0.4, without links", "من إصدارات قبل 0.4 دون روابط";
    OldestMessage: "Oldest message", "أقدم رسالة";
    RoomOnDisk: "Space on the disk", "المساحة على القرص";
    ChainCode: "People with the same history have the same code",
        "من لديه السجل نفسه لديه الرمز نفسه";
    CheckAll: "Check everything", "افحص كل شيء";
    Checking: "Checking every signature…", "جارٍ فحص كل توقيع…";
    AuditWhole: "Checked all {a}: every signature and every link is correct.",
        "فُحصت كلها ({a}): كل التواقيع والروابط صحيحة.";
    AuditBroken: "Something on this computer was changed or is missing. Places: {a}",
        "تغيّر شيء على هذا الجهاز أو فُقد. عدد المواضع: {a}";

    /// Message actions
    Reply: "Reply", "رد";
    React: "React", "تفاعل";
    Edit: "Edit", "تعديل";
    Copy: "Copy", "نسخ";
    CopyText: "Copy text", "نسخ النص";
    Cut: "Cut", "قص";
    Paste: "Paste", "لصق";
    SelectAll: "Select all", "تحديد الكل";
    Pin: "Pin", "تثبيت";
    Unpin: "Unpin", "إلغاء التثبيت";
    Delete: "Delete", "حذف";
    More: "More", "المزيد";
    Send: "Send", "إرسال";
    Emoji: "Emoji", "رموز تعبيرية";
    OpenLink: "Open link", "فتح الرابط";
    CopyLink: "Copy link", "نسخ الرابط";

    /// Conversation details
    PinnedMessages: "Pinned messages", "الرسائل المثبتة";
    NothingPinned: "Nothing is pinned here", "لا توجد رسائل مثبتة";
    Owner: "Owner", "المالك";
    AddPeople: "Add people", "إضافة أشخاص";
    RemoveFromGroup: "Remove from group", "إزالة من المجموعة";
    LeaveGroup: "Leave group", "مغادرة المجموعة";
    RemoveGroup: "Remove group", "إزالة المجموعة";
    EditGroup: "Edit group", "تعديل المجموعة";
    ClearHistory: "Clear history", "مسح السجل";
    ClearHistoryHint: "Clears this chat on your computer. The others keep theirs.",
        "تُمسح المحادثة من جهازك فقط وتبقى لدى الآخرين.";
    Mute: "Mute", "كتم";
    Unmute: "Unmute", "إلغاء الكتم";
    SendMessage: "Send message", "إرسال رسالة";
    Block: "Block", "حظر";
    Unblock: "Unblock", "إلغاء الحظر";
    RemovePerson: "Remove from the list", "إزالة من القائمة";
    BlockHint: "They can't connect to you, and their messages in groups are hidden.",
        "لن يتمكن من الاتصال بك، وستُخفى رسائله في المجموعات.";
    Nickname: "Nickname", "اسم مستعار";
    NicknameHint: "Only you see it", "لا يراه سواك";
    CopyId: "Copy ID", "نسخ المعرّف";
    AddFavorite: "Add to favourites", "إضافة إلى المفضلة";
    RemoveFavorite: "Remove from favourites", "إزالة من المفضلة";
    About: "About", "نبذة";
    Name: "Name", "الاسم";
    Identity: "ID", "المعرّف";
    Connection: "Connection", "الاتصال";

    /// Connections
    Connections: "Connections", "الاتصالات";
    SeeConnections: "Connection quality", "جودة الاتصال";
    ThereAndBack: "Round trip", "ذهابًا وإيابًا";
    Average: "Average", "المتوسط";
    VariesBy: "Varies by", "التفاوت";
    SlowestPacket: "Slowest packet", "أبطأ حزمة";
    LostPackets: "Lost", "مفقود";
    YouSend: "You send", "ترسل";
    YouReceive: "You receive", "تستقبل";
    TrafficSound: "Sound", "الصوت";
    TrafficPictures: "Pictures", "الصور";
    TrafficMessages: "Messages", "الرسائل";
    TrafficFiles: "Files", "الملفات";
    TrafficPassed: "For others", "لآخرين";
    Through: "Through {a}", "عبر {a}";
    ThroughHint: "You're in different networks. Everything goes through {a}, but nobody can hear or read it there.",
        "أنتما في شبكتين مختلفتين. يمر كل شيء عبر {a}، ولا يمكن سماعه أو قراءته هناك.";
    BridgeTitle: "{a} and {b} can't reach each other", "{a} و{b} لا يصل أحدهما إلى الآخر";
    BridgeHint: "You're in both of their networks. Connect them through your computer? You can't hear or read what they send.",
        "أنت في شبكة كل منهما. هل تصلهما عبر جهازك؟ لن تسمع ما يرسلانه ولن تقرأه.";
    BridgeSeveral: "{a} can't all reach each other", "{a} لا يصل بعضهم إلى بعض";
    BridgeSeveralHint: "You can reach all of them. Connect them through your computer? You can't hear or read what they send.",
        "أنت تصل إليهم جميعًا. هل تصلهم عبر جهازك؟ لن تسمع ما يرسلونه ولن تقرأه.";
    BridgeSettle: "Don't ask again", "لا تسألني مجددًا";
    BridgeSettleHint: "Goes for everyone in your groups. You can change it in the settings.",
        "يسري ذلك على كل من في مجموعاتك، ويمكنك تغييره من الإعدادات.";
    BridgeConnect: "Connect", "وصل";
    BridgeOnce: "Once", "هذه المرة";
    BridgeOnceHint: "Until you quit LANlah", "حتى تُنهي LANlah";
    BridgeNo: "No", "لا";
    BridgeOpen: "{a} and {b} are connected through you", "{a} و{b} متصلان عبر جهازك";
    BridgeStop: "Stop", "إيقاف";
    Bridging: "Connect others through you", "وصل الآخرين عبر جهازك";
    BridgingHint: "For two people in your groups who only meet through you. You can't hear or read what they send.",
        "لشخصين في مجموعاتك لا يصل أحدهما إلى الآخر إلا عبرك. لا يمكنك سماع ما يرسلانه أو قراءته.";
    BridgingAsk: "Ask me", "اسألني";
    BridgeLimit: "Maximum megabits per second for them", "أقصى ميغابت في الثانية لهما";
    BridgeLimitHint: "Your own calls, screens and files always go first.",
        "لمكالماتك وشاشاتك وملفاتك الأولوية دائمًا.";
    BridgePair: "{a} and {b}", "{a} و{b}";
    HeldBack: "Delayed", "تأخير";
    MadeUp: "Filled in", "معوَّض";
    VoiceFormat: "Voice", "الصوت";
    VoiceForThem: "Your voice for them", "صوتك إليه";
    ShowForThem: "Sound of your screen", "صوت شاشتك";
    IsLighter: "lighter", "أخف";
    IsTwice: "sent twice", "يُرسل مرتين";
    VoiceHeldBack: "Voice delayed by", "تأخير الصوت";
    VoiceMadeUp: "Voice filled in", "المعوَّض من الصوت";
    Encryption: "Encryption", "التشفير";
    TheirClock: "Clock", "الساعة";
    IsRight: "right", "صحيحة";
    IsAhead: "{a} ahead", "متقدمة بمقدار {a}";
    IsBehind: "{a} behind", "متأخرة بمقدار {a}";
    ConnectedFor: "Connected for", "مدة الاتصال";
    Now: "Now", "الآن";
    CopyNumbers: "Copy all numbers", "نسخ كل الأرقام";
    NothingMeasured: "Nothing measured yet", "لم يُقس شيء بعد";
    NobodyConnected: "Nobody else is connected", "لا أحد غيرك متصل";
    LinkGood: "Everything arrives on time.", "كل شيء يصل في وقته.";
    LinkFar: "It's a long way, so answers take a little longer.",
        "المسافة طويلة، لذلك تتأخر الردود قليلًا.";
    LinkBusy: "Packets are waiting in a queue. One of the two connections is busy, for example with a download.",
        "تنتظر الحزم في طابور. أحد الاتصالين مشغول، بتنزيل مثلًا.";
    LinkRestless: "The delay varies a lot, as on weak Wi-Fi. A cable helps, or moving closer to the router.",
        "الزمن يتفاوت كثيرًا، كما مع شبكة لاسلكية ضعيفة. يفيد الكابل أو الاقتراب من الموجّه.";
    LinkLossy: "Packets are getting lost. On Wi-Fi, a cable helps, or moving closer to the router.",
        "تضيع حزم في الطريق. في الشبكة اللاسلكية يفيد الكابل أو الاقتراب من الموجّه.";
    LinkTooWeak: "This connection can't carry your best sound, so a lighter version is sent.",
        "لا يتسع هذا الاتصال لأفضل صوت لديك، لذلك يُرسل صوت أخف.";
    EverybodyAffected: "Everyone has the same problem, so it's probably your own connection.",
        "المشكلة نفسها مع الجميع، فالسبب غالبًا اتصالك أنت.";
    SomebodyAffected: "Only the connection to {a} has trouble, so yours is probably fine.",
        "المشكلة في الاتصال مع {a} فقط، فاتصالك سليم غالبًا.";

    /// Dialogs
    GroupNameHint: "Weekend gaming", "ألعاب نهاية الأسبوع";
    PickGroupPicture: "Choose a group picture", "اختر صورة للمجموعة";
    EverybodyThere: "Everyone on the line", "كل من على الخط";
    NobodyToAdd: "People you have met show up here", "يظهر هنا من التقيت بهم";
    Create: "Create", "إنشاء";
    Add: "Add", "إضافة";
    Save: "Save", "حفظ";
    Cancel: "Cancel", "إلغاء";
    Close: "Close", "إغلاق";
    Back: "Back", "رجوع";
    Remove: "Remove", "إزالة";
    AddressHint: "IP address or host name", "عنوان IP أو اسم الجهاز";
    AddressText: "For networks where LANlah doesn't find people by itself. Your friend's address is in their network settings.",
        "للشبكات التي لا يعثر فيها LANlah على الأشخاص تلقائيًا. ستجد عنوان صديقك في إعدادات الشبكة لديه.";
    LeaveGroupTitle: "Leave this group?", "مغادرة هذه المجموعة؟";
    LeaveGroupText: "You need an invitation to come back.", "ستحتاج إلى دعوة للعودة.";
    RemoveGroupTitle: "Remove this group?", "إزالة هذه المجموعة؟";
    RemoveGroupText: "It disappears from your list, together with everything that was said in it. The others keep theirs.",
        "تختفي من قائمتك مع كل ما قيل فيها، وتبقى لدى الآخرين.";
    ClearHistoryTitle: "Clear this chat?", "مسح هذه المحادثة؟";
    BlockTitle: "Block this person?", "حظر هذا الشخص؟";
    RemovePersonTitle: "Remove this person?", "إزالة هذا الشخص؟";
    RemovePersonText: "Your chat with them is deleted from this computer too. When they're on the line again, they're back in the list.",
        "تُحذف محادثتك معه من هذا الجهاز أيضًا. ويعود إلى القائمة عندما يتصل من جديد.";
    ClearEverythingTitle: "Clear all conversations?", "مسح كل المحادثات؟";
    ForgetTitle: "Delete older messages?", "حذف الرسائل الأقدم؟";
    ForgetText: "Some messages here are older than that. They're deleted from this computer, and the others keep theirs.",
        "بعض الرسائل هنا أقدم من ذلك. ستُحذف من هذا الجهاز وتبقى لدى الآخرين.";
    RemoveMemberTitle: "Remove this person from the group?", "إزالة هذا الشخص من المجموعة؟";
    RemoveMemberText: "They keep the messages they already have.", "يحتفظ بالرسائل التي وصلته.";

    /// Search
    NoResults: "Nothing found", "لا توجد نتائج";
    Messages: "Messages", "الرسائل";

    /// Settings
    PagesYou: "You", "أنت";
    PagesTalking: "Talking", "التواصل";
    PagesComputer: "This computer", "هذا الجهاز";
    PagesProgram: "LANlah", "LANlah";
    NoSettingFound: "Try another word, such as \"noise\" or \"port\".",
        "جرّب كلمة أخرى مثل «الضوضاء» أو «المنفذ».";
    SearchSettings: "Search settings", "ابحث في الإعدادات";
    PageProfile: "Profile", "ملفك الشخصي";
    PageAppearance: "Look", "المظهر";
    PageChat: "Chat", "الدردشة";
    PageVoice: "Voice", "الصوت";
    PageShow: "Screen sharing", "مشاركة الشاشة";
    PageGraphics: "Graphics", "الرسومات";
    PageNetwork: "Network", "الشبكة";
    PageStorage: "Storage", "التخزين";
    PageAbout: "About and updates", "حول LANlah والتحديثات";

    /// How files are sent and kept
    SmallFiles: "Small files", "الملفات الصغيرة";
    SmallFilesHint: "Everyone in a chat gets them, also those who come back later",
        "يحصل عليها كل من في المحادثة، حتى من يعود لاحقًا";
    FetchTitle: "Download automatically", "التنزيل التلقائي";
    FetchEverything: "Everything", "كل شيء";
    FetchPictures: "Pictures", "الصور";
    FetchNothing: "Nothing", "لا شيء";
    RoomTitle: "Space for them", "المساحة المخصصة لها";
    RoomHint: "When it's full, the files opened longest ago are deleted first, pinned ones last",
        "عند الامتلاء تُحذف أولًا الملفات التي لم تُفتح منذ أطول مدة، والمثبتة أخيرًا";
    LargeFiles: "Large files", "الملفات الكبيرة";
    LargeFilesHint: "They're only sent once, to people who are online. Everyone else sees that something was sent, and can ask for it.",
        "تُرسل مرة واحدة إلى المتصلين حينها. ويرى الآخرون أن شيئًا أُرسل، ويستطيعون طلبه.";
    LargeFrom: "From this size", "ابتداءً من هذا الحجم";
    LargeFromHint: "Groups can vote on a different size.", "تستطيع المجموعات الاتفاق على غير ذلك.";
    LargeRoomHint: "Above this, LANlah asks before it downloads another one.",
        "عند تجاوزها يسألك LANlah قبل تنزيل المزيد.";
    FetchLarge: "Download them automatically", "تنزيلها تلقائيًا";
    FetchLargeHint: "As long as there's space for them", "ما دامت المساحة تتسع لها";
    GiveAgain: "Send them again without asking me", "إرسالها مجددًا دون سؤالي";
    GiveAgainHint: "People who missed one of your files get it as soon as they ask for it",
        "من فاته أحد ملفاتك يحصل عليه حالما يطلبه";
    Films: "Videos", "الفيديوهات";
    FilmsHint: "They play right in the chat, straight from someone who has them. Download only what you want to keep.",
        "تعمل داخل المحادثة مباشرة ممن لديه نسخة منها، فلا تنزّل إلا ما تريد الاحتفاظ به.";
    FetchFilms: "Download small videos automatically", "تنزيل الفيديوهات الصغيرة تلقائيًا";
    FetchFilmsHint: "Like other small files, so they play even when nobody else is online",
        "مثل بقية الملفات الصغيرة، فتعمل حتى دون أن يكون أحد متصلًا";
    FilmRoom: "Space for videos you watched", "المساحة المخصصة لما شاهدته";
    FilmRoomHint: "What you didn't download is deleted after a day, or earlier if this is full",
        "ما لم تنزّله يُحذف بعد يوم، أو قبل ذلك إذا امتلأت";
    FilmsWatched: "Videos you watched", "فيديوهات شاهدتها";
    Downloads: "Downloads", "التنزيلات";
    DownloadFolder: "Downloads folder", "مجلد التنزيلات";
    ChangeFolder: "Change", "تغيير";
    UsualFolder: "Use the default", "استخدام المعتاد";
    ChoosePlace: "Ask every time where to save a file", "السؤال كل مرة عن مكان الحفظ";
    Speed: "Speed", "السرعة";
    SpeedHint: "Voice and screens always go first, so a limit only helps others on the same network.",
        "للصوت والشاشات الأولوية دائمًا، فالحد يفيد فقط من يشاركونك الشبكة نفسها.";
    UploadLimit: "Sending, in megabits per second", "الإرسال بالميغابت في الثانية";
    DownloadLimit: "Receiving, in megabits per second", "الاستقبال بالميغابت في الثانية";
    NoLimit: "No limit", "دون حد";
    RoomAtMost: "Maximum space", "أقصى مساحة";
    OnceFrom: "Only sent once from", "تُرسل مرة واحدة ابتداءً من";
    FileSettings: "File settings", "إعدادات الملفات";
    RemoveFiles: "Delete small files", "حذف الملفات الصغيرة";
    RemoveFilesTitle: "Delete all small files?", "حذف كل الملفات الصغيرة؟";
    RemoveFilesText: "They're deleted from this computer. As long as someone else has them, you can download them again.",
        "تُحذف من هذا الجهاز، ويمكنك تنزيلها مجددًا ما دامت لدى شخص آخر.";

    /// How others see the own screen
    ShowFocus: "Optimise for", "الأنسب لـ";
    ShowFocusHint: "Automatic keeps text sharp and switches over when everything moves, as in games",
        "الوضع التلقائي يُبقي كل حرف واضحًا، ويتحول عندما يتحرك كل شيء كما في الألعاب";
    FocusText: "Text", "النصوص";
    FocusMotion: "Motion", "الحركة";
    ShowHeight: "Maximum height", "أقصى ارتفاع";
    ShowHeightHint: "Everyone gets this size, however large their window is",
        "يصل هذا الحجم إلى الجميع، مهما كان حجم نافذتهم";
    AsItIs: "Original", "كما هو";
    ShowRate: "Maximum frames per second", "أقصى عدد إطارات في الثانية";
    ShowBitrate: "Maximum megabits per second", "أقصى ميغابت في الثانية";
    ShowBitrateHint: "For each viewer. LANlah uses less when the network is full",
        "لكل مشاهد. ويستخدم LANlah أقل من ذلك عندما تمتلئ الشبكة";
    ShowEncodedBy: "Encoded by", "الترميز بواسطة";
    ShowEncodedByHint: "Processor: sharper text. Graphics card: better for games",
        "المعالج: نص أوضح. بطاقة الرسومات: أفضل للألعاب";
    ShowStyle: "Quick or clear", "سريع أم واضح";
    ShowStyleHint: "Automatic is quick while people talk. Clear is sharper, but a second behind",
        "التلقائي سريع أثناء الكلام. الواضح أدق لكنه متأخر ثانية";
    StyleQuick: "Quick", "سريع";
    StyleClear: "Clear", "واضح";
    ShowPointer: "Show the mouse pointer", "إظهار مؤشر الفأرة";
    ShowSound: "Share the sound too", "مشاركة الصوت أيضًا";
    ShowSoundHint: "The sound of the whole computer, or only of the window you share. Never the voices of the others",
        "صوت الجهاز كله، أو صوت النافذة التي تشاركها فقط، دون أصوات الآخرين";
    ShowSoundBitrate: "Kilobits per second of the sound", "كيلوبت في الثانية للصوت";
    PauseUnseen: "Pause screens you can't see", "إيقاف الشاشات التي لا تراها";
    PauseUnseenHint: "While LANlah is hidden, you only get the sound. Turn this off if you record the window",
        "عندما يكون LANlah مخفيًا يصلك الصوت فقط. أوقفه إذا كنت تسجل النافذة";
    HandOn: "Pass on what you watch", "تمرير ما تشاهده";
    HandOnHint: "With many viewers, everyone passes on a part. Voice always goes first",
        "مع كثرة المشاهدين يمرر كل واحد جزءًا، والصوت له الأولوية دائمًا";
    WithSound: "With sound", "مع الصوت";
    MicrophoneTitle: "Microphone", "الميكروفون";
    SpeakersTitle: "Speakers", "السماعات";
    UsualDevice: "The system default", "الجهاز الافتراضي للنظام";
    DevicesLoading: "Looking for devices…", "جارٍ البحث عن الأجهزة…";
    NoDevices: "None found", "لم يُعثر على أي جهاز";
    DeviceAway: "Not connected. Until it's back, the default one is used.",
        "غير موصول، وإلى أن يعود يُستخدم الجهاز الافتراضي.";
    TroubleMissing: "None found", "لا يوجد جهاز";
    TroubleForbidden: "The system doesn't allow LANlah to use it",
        "لا يسمح النظام لـ LANlah باستخدامه";
    TroubleBusy: "Another program is using it", "يستخدمه برنامج آخر";
    TroubleBroken: "It doesn't work", "لا يعمل";
    HowLoudYouAre: "Your volume", "قوة صوتك";
    HowLoudOthersAre: "Volume of the others", "قوة صوت الآخرين";
    TryMicrophone: "Test the microphone", "تجربة الميكروفون";
    TryMicrophoneHint: "Say something and hear yourself a moment later.",
        "قل شيئًا واسمع نفسك بعد لحظة.";
    StartTrial: "Try it", "جرّب";
    StopTrial: "Stop", "توقف";
    WhenHeard: "When others hear you", "متى يسمعك الآخرون";
    WhenTalking: "When you talk", "عندما تتحدث";
    WhileHolding: "While you hold a key", "أثناء الضغط على مفتاح";
    Always: "Always", "دائمًا";
    RecogniseVoice: "Recognise your voice", "التعرف على صوتك";
    RecogniseVoiceHint: "Otherwise, everything that's loud enough is sent.",
        "وإلا فسيُرسل كل ما كان عاليًا بما يكفي.";
    LoudEnough: "Threshold", "الحد الأدنى";
    LoudEnoughHint: "Everything beyond the marker is sent.", "يُرسل كل ما يتجاوز العلامة.";
    TalkKey: "The key", "المفتاح";
    TalkKeyHint: "It works while you're in a game, and the game receives it too.",
        "يعمل وأنت داخل لعبة، ويصل إلى اللعبة أيضًا.";
    TalkKeyHintAsked: "Your desktop listens for it. You'll find the key under Shortcuts.",
        "يتابعه سطح المكتب، وتجده في صفحة الاختصارات.";
    TalkKeyHintHere: "It only works while this window is in the foreground.",
        "يعمل فقط عندما تكون هذه النافذة في المقدمة.";
    PressAnyKey: "Press a key…", "اضغط مفتاحًا…";
    RemoveEcho: "Remove the echo", "إزالة الصدى";
    RemoveEchoHint: "Others won't hear themselves through your speakers.",
        "لا يسمع الآخرون أنفسهم من سماعاتك.";
    NoiseTitle: "Noise around you", "الضجيج من حولك";
    NoiseTitleHint: "Removing everything also removes music, and others hear you 40 ms later.",
        "إزالة كل شيء تحذف الموسيقى أيضًا، ويسمعك الآخرون متأخرًا بـ 40 مللي ثانية.";
    NoiseKept: "Keep it", "إبقاؤه";
    NoiseSteady: "Remove hum", "إزالة الأزيز";
    NoiseMost: "Remove most", "إزالة معظمه";
    NoiseEverything: "Remove everything", "إزالة كل شيء";
    NoiseEffort: "Right now, this takes {a} of one processor core.",
        "يستهلك هذا الآن {a} من نواة واحدة في المعالج.";
    NoiseTooMuch: "This computer is too slow to remove everything, so most of it is removed.",
        "هذا الجهاز أبطأ من أن يزيل كل شيء، لذلك يُزال معظمه.";
    MachineUnusable: "It can't be used: {a}. LANlah uses its own instead.",
        "لا يمكن استخدامه: {a}. يستخدم LANlah ما لديه بدلًا منه.";
    MachineForbidden: "Its plugin isn't allowed to process your voice. You can change that under Plugins.",
        "لا يُسمح لإضافته بمعالجة صوتك. يمكنك تغيير ذلك في صفحة الإضافات.";
    MachineFailed: "It stopped working, so LANlah uses its own instead.",
        "توقف عن العمل، لذلك يستخدم LANlah ما لديه بدلًا منه.";
    MachineTooMuch: "This computer is too slow for it, so LANlah uses its own instead.",
        "هذا الجهاز أبطأ من أن يشغّله، لذلك يستخدم LANlah ما لديه بدلًا منه.";
    EffectTitle: "Effect", "المؤثر";
    EffectHint: "This is how others hear you. Try it with the microphone test.",
        "هكذا يسمعك الآخرون. جرّبه باختبار الميكروفون.";
    NoEffect: "None", "بلا مؤثر";
    SoundsTitle: "Sounds", "الأصوات";
    SoundsHint: "For calls, and when people join or leave", "للمكالمات، وعندما ينضم شخص أو يغادر";
    ClicksTitle: "Sounds for buttons", "أصوات للأزرار";
    ClicksHint: "When you switch your microphone, the sound, noise removal or screen sharing on or off",
        "عند تشغيل الميكروفون أو الصوت أو إزالة الضجيج أو مشاركة الشاشة أو إيقافها";
    TakeKey: "Use {a}", "استخدام {a}";
    EvenVoice: "Even out your volume", "موازنة قوة صوتك";
    EvenVoiceHint: "Quiet words become louder and loud ones quieter.",
        "ترتفع الكلمات الخافتة وتنخفض العالية.";
    SoundQuality: "Quality", "الجودة";
    SoundQualityHint: "Maximum kilobits per second, for everyone who hears you.",
        "كيلوبت في الثانية على الأكثر لكل من يسمعك.";
    AdaptVoice: "Automatic quality", "جودة تلقائية";
    AdaptVoiceHint: "People with a weak connection get a lighter version, so that it arrives on time. Nothing changes for the others.",
        "من كان اتصاله ضعيفًا يصله صوت أخف ليصل في وقته. ولا يتغير شيء للبقية.";
    PacketLength: "Packet length", "طول الحزمة";
    PacketLengthHint: "In milliseconds. Shorter packets arrive sooner and use a little more of the network.",
        "بالمللي ثانية. الحزم الأقصر تصل أسرع وتستهلك الشبكة أكثر قليلًا.";
    AutomaticBuffer: "Smooth out gaps automatically", "تجاوز الانقطاعات تلقائيًا";
    AutomaticBufferHint: "Voice is only delayed as much as the network makes necessary.",
        "لا تتأخر الأصوات إلا بقدر ما تفرضه الشبكة.";
    LeastBuffer: "Minimum delay", "أقل تأخير";
    HowTheyArrive: "How well you hear everyone", "كيف تسمع الآخرين";
    AboutYou: "About you", "نبذة عنك";
    AboutYouHint: "Shown on your profile", "تظهر في ملفك الشخصي";
    YourId: "Your ID", "معرّفك";
    YourIdHint: "It proves that it's really you. There's no password to forget.",
        "يثبت أنك أنت فعلًا، ولا توجد كلمة مرور لتنساها.";
    Theme: "Theme", "السمة";
    ThemeSystem: "System", "النظام";
    ThemeLight: "Light", "فاتح";
    ThemeDark: "Dark", "داكن";
    SheetColor: "Background", "الخلفية";
    Colours: "Colours", "الألوان";
    Fonts: "Fonts", "الخطوط";
    FontsUnusable: "These fonts can't be used: {a}", "لا يمكن استخدام هذه الخطوط: {a}";
    SheetVerdigris: "Verdigris", "زنجار";
    SheetNight: "Night", "ليل";
    SheetUmber: "Umber", "تراب";
    SheetGraphite: "Graphite", "رصاص";
    SheetBlack: "Black", "أسود";
    SheetWhite: "White", "أبيض";
    WireColor: "Colour of the line", "لون الخط";
    WireForAll: "{a}. Everyone sees your letter in this colour.",
        "{a}. وبهذا اللون يرى الجميع حرفك.";
    WireOnlyHere: "{a}. Only you see it. For the others, your letter is copper.",
        "{a}. تراه أنت وحدك، وحرفك عند الآخرين نحاسي.";
    WireCopper: "Copper", "نحاس";
    WireSilver: "Silver", "فضة";
    WireBrass: "Brass", "نحاس أصفر";
    WireCobalt: "Cobalt", "كوبالت";
    WireJade: "Jade", "يشم";
    WireRose: "Rose", "ورد";
    WireTurquoise: "Turquoise", "فيروز";
    WireSky: "Sky", "سماء";
    WireOlive: "Olive", "زيتون";
    WireClay: "Clay", "فخار";
    WirePurple: "Purple", "بنفسجي";
    Motion: "Movement", "الحركة";
    MotionHint: "When off, everything changes instantly", "عند الإيقاف يتغير كل شيء فورًا";
    Opening: "Opening animation", "حركة الافتتاح";
    OpeningHint: "When LANlah starts, one line draws the window",
        "حين يبدأ LANlah يرسم خط واحد النافذة كلها";
    Splash: "Logo while opening", "الشعار أثناء الفتح";
    SplashHint: "You see at once that LANlah is starting, even if the graphics card takes a moment",
        "ترى فورًا أن LANlah يبدأ، حتى إن احتاجت بطاقة الرسومات إلى لحظة";
    Language: "Language", "اللغة";
    LanguageSystem: "System", "النظام";
    Size: "Size", "الحجم";
    SizeHint: "Makes everything larger or smaller", "يكبّر كل شيء أو يصغّره";
    Density: "Message spacing", "تباعد الرسائل";
    DensityComfortable: "Comfortable", "مريح";
    DensityCompact: "Compact", "مضغوط";
    ClockSetting: "Time format", "صيغة الوقت";
    Clock12: "12 hours", "12 ساعة";
    Clock24: "24 hours", "24 ساعة";
    EnterSends: "Enter sends the message", "زر Enter يرسل الرسالة";
    EnterSendsHint: "Shift+Enter starts a new line. When off, Ctrl+Enter sends.",
        "يبدأ Shift+Enter سطرًا جديدًا. عند الإيقاف يرسل Ctrl+Enter.";
    ReadReceipts: "Read receipts", "إشعارات القراءة";
    ReadReceiptsHint: "Others can see that you've read their messages",
        "يستطيع الآخرون معرفة أنك قرأت رسائلهم";
    TypingNotices: "Typing indicator", "إشعارات الكتابة";
    TypingNoticesHint: "Others can see that you're typing", "يستطيع الآخرون معرفة أنك تكتب";
    Controls: "Formatting buttons", "أزرار التنسيق";
    ControlsHint: "Bold text, lists, tables and more, right above the text field. The Aa button next to it does the same.",
        "نص عريض وقوائم وجداول وغيرها، فوق حقل الكتابة مباشرة. والزر Aa بجانبه يفعل الشيء نفسه.";
    GraphicsAdapter: "Graphics card", "بطاقة الرسومات";
    GraphicsAdapterHint: "Draws the window and encodes your shared screen. On a laptop, the integrated one saves battery.",
        "ترسم النافذة وترمّز شاشتك المشاركة. في الحاسوب المحمول توفّر المدمجة طاقة البطارية.";
    AdapterAutomatic: "Automatic", "تلقائي";
    AdapterAutomaticHint: "Prefers the one that saves power", "يفضّل البطاقة الموفرة للطاقة";
    AdapterDedicated: "High performance", "أداء عالٍ";
    AdapterIntegrated: "Power saving", "توفير الطاقة";
    AdapterVirtual: "Virtual", "افتراضية";
    AdapterSoftware: "Software, no graphics card", "برمجية دون بطاقة رسومات";
    AdapterInUse: "In use", "قيد الاستخدام";
    AdaptersLoading: "Looking for graphics cards…", "جارٍ البحث عن بطاقات الرسومات…";
    GraphicsBackend: "Graphics interface", "واجهة الرسومات";
    GraphicsBackendHint: "Try another one if the window flickers or stays black",
        "جرّب غيرها إذا ومضت النافذة أو بقيت سوداء";
    Automatic: "Automatic", "تلقائي";
    FilmsOnCard: "Play videos with the graphics card", "تشغيل الفيديو ببطاقة الرسومات";
    FilmsOnCardHint: "Saves power, most of all with 4K. Turn it off if videos look wrong",
        "يوفر الطاقة، خصوصًا مع دقة 4K. أوقفه إن ظهرت المقاطع بشكل خاطئ";
    Vsync: "Vertical sync", "المزامنة الرأسية";
    VsyncHint: "Avoids tearing. Turning it off reduces the delay a little.",
        "تمنع تمزق الصورة، وإيقافها يقلل التأخير قليلًا.";
    RestartNeeded: "Takes effect after a restart", "يسري بعد إعادة التشغيل";
    RestartNow: "Restart now", "أعد التشغيل الآن";
    Visible: "Visible to people nearby", "مرئي لمن بالقرب منك";
    VisibleHint: "When off, only people you already know can find you",
        "عند الإيقاف لا يعثر عليك إلا من تعرفهم";
    Networks: "Networks", "الشبكات";
    NetworksHint: "LANlah looks for people on every network that is switched on",
        "يبحث LANlah عن الأشخاص في كل شبكة مفعّلة";
    NoNetworks: "This computer isn't connected to any network", "هذا الحاسوب غير متصل بأي شبكة";
    KnownAddresses: "Addresses to look for", "عناوين للبحث عنها";
    KnownAddressesHint: "For networks where LANlah doesn't find people by itself",
        "للشبكات التي لا يعثر فيها LANlah على الأشخاص تلقائيًا";
    Ports: "Ports", "المنافذ";
    ConnectionPort: "Connection port", "منفذ الاتصال";
    DiscoveryPort: "Discovery port", "منفذ الاكتشاف";
    DiscoveryPortHint: "Has to be the same for everyone", "يجب أن يكون نفسه لدى الجميع";
    ListeningOn: "Listening on port", "يستمع على المنفذ";
    SendLimit: "Maximum upload, in megabits per second", "أقصى سرعة رفع بالميغابت في الثانية";
    SendLimitHint: "For everything you share, pass on and send, on every network. Voice is never held back",
        "لكل ما تشاركه وتمرّره وترسله، وفي كل شبكة. ولا يُبطَّأ الصوت أبدًا";
    Time: "Time", "الوقت";
    CommonTime: "Use the others' clocks", "اعتماد ساعات الآخرين";
    CommonTimeHint: "If this computer's clock is wrong, LANlah uses the time most of the others have. It never changes the clock itself.",
        "إن كانت ساعة هذا الجهاز خاطئة، يستخدم LANlah الوقت الذي تتفق عليه ساعات معظم الآخرين، ولا يغيّر الساعة نفسها أبدًا.";
    ClockAgrees: "This computer's clock agrees with the others.",
        "ساعة هذا الجهاز متوافقة مع ساعات الآخرين.";
    ClockIsAhead: "This computer's clock is {a} ahead.", "ساعة هذا الجهاز متقدمة بمقدار {a}.";
    ClockIsBehind: "This computer's clock is {a} behind.", "ساعة هذا الجهاز متأخرة بمقدار {a}.";
    ZoneIsWrong: "If it looks right to you, its time zone is wrong.",
        "إن بدت لك صحيحة، فالخطأ في منطقتها الزمنية.";
    ClockIsUnknown: "It isn't clear yet whether this computer's clock is right.",
        "لا يمكن القول بعد إن كانت ساعة هذا الجهاز صحيحة.";
    StorageText: "This is all the space your conversations use on this computer. There's no server, so everyone in a conversation has a copy of it.",
        "هذه كل المساحة التي تشغلها محادثاتك على هذا الجهاز. لا يوجد خادم، فلكل من في المحادثة نسخة منها.";
    KeepMessagesHint: "Older ones are deleted bit by bit. Pinned messages stay, and so does the information about who is in a group.",
        "تُحذف الأقدم شيئًا فشيئًا، وتبقى الرسائل المثبتة ومعلومات أعضاء المجموعات.";
    KeepLast: "Always keep the last messages of a chat", "إبقاء آخر رسائل كل محادثة دائمًا";
    KeepLastHint: "The newest {a} stay, however old they are. Groups can decide otherwise.",
        "تبقى أحدث {a} رسالة مهما كان عمرها. وللمجموعات أن تقرر غير ذلك.";
    AsAgreedShort: "As agreed", "حسب الاتفاق";
    AsAgreedHint: "Every group decides this together. Until it does, messages are kept for a year.",
        "تقرر كل مجموعة ذلك معًا، وإلى أن تفعل تُحفظ الرسائل سنة.";
    EveryConversation: "Every conversation", "كل محادثة";
    KeptFor: "{a}, kept {b}", "{a}، تُحفظ {b}";
    RemoveAll: "Delete all data", "حذف كل البيانات";
    RemoveAllHint: "Your ID, messages, settings and small files are deleted from this computer. Downloaded files stay.",
        "يُحذف معرّفك ورسائلك وإعداداتك وملفاتك الصغيرة من هذا الجهاز، وتبقى الملفات التي نزّلتها.";
    RemoveAllTitle: "Delete all data from this computer?", "حذف كل البيانات من هذا الجهاز؟";
    RemoveAllText: "Nobody can bring it back, and to others you'll be a new person. If you might come back one day, save everything as a file first. LANlah closes afterwards. Your downloads stay where they are.",
        "لا يستطيع أحد استعادتها، وستكون للآخرين شخصًا جديدًا. إن كنت قد تعود يومًا فاحفظ كل شيء في ملف أولًا. بعد ذلك يُغلق LANlah، وتبقى تنزيلاتك في مكانها.";
    AllRemoved: "Everything is deleted. You can uninstall LANlah now.",
        "حُذف كل شيء. يمكنك الآن إزالة برنامج LANlah.";
    NotAllRemoved: "Not everything could be deleted", "لم يُحذف كل شيء";
    NothingStored: "No messages or files", "لا رسائل ولا ملفات";
    HasCleared: "All messages are deleted from this computer", "حُذفت كل الرسائل من هذا الجهاز";
    ClearEverything: "Clear everything", "مسح كل شيء";
    ClearEverythingHint: "All messages are deleted from this computer. The others keep theirs, and the people you know and your groups stay.",
        "تُحذف كل الرسائل من هذا الجهاز وتبقى لدى الآخرين.";
    EveryConversationHint: "Press one to keep it longer or shorter, or to clear it.",
        "اضغط على إحداها للاحتفاظ بها مدة أطول أو أقصر أو لمسحها.";
    KindLocal: "Local network", "شبكة محلية";
    KindVirtual: "Virtual machines", "أجهزة افتراضية";
    KindTunnel: "VPN", "VPN";
    KindLoopback: "This computer", "هذا الحاسوب";
    Version: "Version", "الإصدار";
    NewVersions: "Updates", "التحديثات";
    // The name and the number belong together, also where everything else goes the other way.
    VersionIsOut: "LANlah {a} is out", "صدر \u{2066}LANlah {a}\u{2069}";
    HasVersion: "{a} already has LANlah {b}", "لدى {a} الإصدار {b} من LANlah";
    NewerIsOut: "{a} is out", "صدر {a}";
    UpdateNow: "Update", "تحديث";
    UpdateLater: "Not now", "ليس الآن";
    UpdateSkip: "Skip this version", "تخطي هذا الإصدار";
    UpdateComes: "Downloading {a}", "جارٍ التنزيل {a}";
    UpdateInstalls: "Installing", "جارٍ التثبيت";
    UpdateInstalled: "Installed", "تم التثبيت";
    UpdateReopen: "Reopen LANlah", "إعادة فتح LANlah";
    UpdateAsks: "Your system may ask for your password.", "قد يطلب نظامك كلمة المرور.";
    UpdateReady: "The new version is installed. Finish what you're doing and reopen LANlah whenever you like.",
        "تم تثبيت الإصدار الجديد. أكمل ما تفعله ثم أعد فتح LANlah متى شئت.";
    UpdateWaits: "The new version is installed. You'll have it the next time you start your computer.",
        "تم تثبيت الإصدار الجديد، وستجده عند تشغيل جهازك في المرة القادمة.";
    UpdateFailed: "The update didn't work. You can get it from the website instead.",
        "لم ينجح التحديث. يمكنك الحصول عليه من الموقع بدلًا من ذلك.";
    CheckForUpdates: "Look for a newer version", "البحث عن إصدار أحدث";
    CheckHint: "This asks GitHub. It sees your address, but nothing else about you.",
        "يُسأل GitHub عن ذلك. يرى عنوانك، ولا يعرف عنك شيئًا آخر.";
    CheckNow: "Check now", "ابحث الآن";
    Looking: "Looking…", "جارٍ البحث…";
    WhatsNew: "What's new", "ما الجديد";
    OwnVersion: "Your version", "إصدارك";
    NewerVersion: "New", "جديد";
    ChangesOutside: "GitHub knows what's new in it.", "تجد الجديد فيه على GitHub.";
    FetchChanges: "Show it", "عرضه";
    HasUpdated: "LANlah is now version {a}. See what's new", "صار LANlah بالإصدار {a}. اطّلع على الجديد";
    VersionsNearby: "Tell me when someone has a newer version",
        "التنبيه عندما يكون لدى أحد إصدار أحدث";
    VersionsNearbyHint: "People nearby tell you which version they have anyway",
        "كل من حولك يخبرك أصلًا بالإصدار الذي لديه";
    VersionsOnline: "Check for updates automatically", "البحث عن التحديثات تلقائيًا";
    VersionsOnlineHint: "At every start and once a day. GitHub sees your address, but nothing else about you.",
        "عند كل تشغيل ومرة في اليوم. يرى GitHub عنوانك ولا يعرف عنك غير ذلك.";
    IsNewest: "This is the latest version", "هذا أحدث إصدار";
    GithubIsSilent: "GitHub can't be reached right now. Is there an internet connection?",
        "يتعذر الوصول إلى GitHub الآن. هل أنت متصل بالإنترنت؟";
    SourceCode: "Source code", "الشيفرة المصدرية";
    Licenses: "Licences of everything included", "رخص كل ما بداخله";
    License: "Free software under the GNU GPL, version 3 or later", "برنامج حر برخصة GNU GPL، الإصدار 3 أو ما بعده";
    DataFolder: "Data folder", "مجلد البيانات";
    OpenFolder: "Open", "فتح";
    Thanks: "Made with", "صُنع بمساعدة";

    /// Who may do what in a group
    RightsTitle: "Rights", "الصلاحيات";
    RightWrite: "Write messages", "كتابة الرسائل";
    RightSendFiles: "Send files", "إرسال الملفات";
    RightReact: "React to messages", "التفاعل مع الرسائل";
    RightMentionAll: "Notify everyone with @everyone", "تنبيه الكل باستخدام @الجميع";
    RightPin: "Pin messages", "تثبيت الرسائل";
    RightDeleteOthers: "Delete other people's messages", "حذف ما كتبه الآخرون";
    RightAdd: "Add people", "إضافة أشخاص";
    RightRemove: "Remove people", "إزالة أشخاص";
    RightRestrict: "Keep someone out, or from writing", "منع شخص من الدخول أو من الكتابة";
    RightLook: "Change the name and the picture", "تغيير الاسم والصورة";
    RightRoles: "Change roles and rights", "تغيير الأدوار والصلاحيات";
    RightPropose: "Make proposals", "تقديم اقتراح";
    RightVote: "Vote", "التصويت";
    RightJoin: "Join the call", "دخول المكالمة";
    RightSpeak: "Talk", "التحدث";
    RightHear: "Hear the others", "سماع الآخرين";
    RightMute: "Decide who can talk", "تحديد من يتحدث";
    RightDeafen: "Decide who can hear the others", "تحديد من يسمع الآخرين";
    RightWatch: "Watch shared screens", "مشاهدة الشاشات المشتركة";
    RightShow: "Share a screen", "مشاركة الشاشة";
    RightEndShows: "Decide who can share a screen", "تحديد من يشارك الشاشة";
    RightPlugins: "Use plugins that write here", "استخدام إضافات تكتب هنا";
    SectionPeople: "People", "الأشخاص";
    SectionGroup: "The group", "المجموعة";
    SectionShows: "Screens", "الشاشات";

    /// Roles
    RoleAdmin: "Admin", "مشرف";
    RoleMember: "Member", "عضو";
    RoleTeacher: "Teacher", "المعلّم";
    RoleAssistant: "Assistant", "مساعد";
    RoleStudent: "Student", "طالب";
    RolePublisher: "Publisher", "الناشر";
    RoleEditor: "Editor", "محرّر";
    RoleReader: "Reader", "قارئ";
    Role: "Role", "الدور";
    NewRole: "New role", "دور جديد";
    NewRoleHint: "Helper", "معاون";
    NameOfRole: "Name of the role", "اسم الدور";
    RenameRole: "Rename", "إعادة التسمية";
    WhoHasIt: "Who has it", "أصحاب هذا الدور";
    RemoveRole: "Remove this role", "إزالة هذا الدور";
    RemoveRoleTitle: "Remove this role?", "إزالة هذا الدور؟";
    RemoveRoleText: "People who have it become normal members.", "من كان لديه يصبح عضوًا عاديًا.";
    RoleHigher: "Move up", "إلى أعلى";
    RoleLower: "Move down", "إلى أسفل";
    Nobody: "Nobody yet", "لا أحد بعد";

    /// Kinds of groups
    KindOfGroup: "What kind of group is it?", "ما نوع هذه المجموعة؟";
    AsFriends: "Friends", "أصدقاء";
    AsFriendsHint: "Everyone can do the same, and you're the owner.",
        "الجميع متساوون، وأنت المالك.";
    AsEquals: "Equals", "أنداد";
    AsEqualsHint: "Nobody is above the others. Removing someone or changing the rights takes a vote.",
        "لا أحد أعلى من الآخرين. وإزالة شخص أو تغيير الصلاحيات يحتاج إلى تصويت.";
    AsClass: "Class", "صف";
    AsClassHint: "Only you write, talk and share your screen. Everyone else can raise a hand.",
        "أنت وحدك تكتب وتتحدث وتشارك شاشتك. ويمكن للبقية رفع أيديهم.";
    AsNews: "News", "أخبار";
    AsNewsHint: "Only you write, and everyone else reads.", "أنت وحدك تكتب، والبقية يقرؤون.";

    /// What somebody has decided
    DeedKind: "{a} set up the group as: {c}", "جهّز {a} المجموعة على أنها: {c}";
    DeedKindByYou: "You set up the group as: {c}", "جهّزت المجموعة على أنها: {c}";
    DeedGive: "{a} gave {b} the role: {c}", "أعطى {a} الدور إلى {b}: {c}";
    DeedGiveByYou: "You gave {b} the role: {c}", "أعطيت الدور إلى {b}: {c}";
    DeedGiveYou: "{a} gave you the role: {c}", "أعطاك {a} الدور: {c}";
    DeedStep: "{a} took the role: {c}", "أخذ {a} الدور: {c}";
    DeedStepByYou: "You took the role: {c}", "أخذت الدور: {c}";
    DeedAllow: "{a} allows {b}: {c}", "سمح {a} لـ {b}: {c}";
    DeedAllowByYou: "You allow {b}: {c}", "سمحت لـ {b}: {c}";
    DeedAllowYou: "{a} allows you: {c}", "سمح لك {a}: {c}";
    DeedForbid: "{a} doesn't allow {b}: {c}", "لا يسمح {a} لـ {b}: {c}";
    DeedForbidByYou: "You don't allow {b}: {c}", "لا تسمح لـ {b}: {c}";
    DeedForbidYou: "{a} doesn't allow you: {c}", "لا يسمح لك {a}: {c}";
    DeedAllowRole: "{a} allows the role {b}: {c}", "سمح {a} لأصحاب الدور {b}: {c}";
    DeedAllowRoleByYou: "You allow the role {b}: {c}", "سمحت لأصحاب الدور {b}: {c}";
    DeedForbidRole: "{a} doesn't allow the role {b}: {c}", "لا يسمح {a} لأصحاب الدور {b}: {c}";
    DeedForbidRoleByYou: "You don't allow the role {b}: {c}", "لا تسمح لأصحاب الدور {b}: {c}";
    DeedUsual: "{a} leaves this to the role of {b} again: {c}", "أعاد {a} هذا إلى دور {b}: {c}";
    DeedUsualByYou: "You leave this to the role of {b} again: {c}", "أعدت هذا إلى دور {b}: {c}";
    DeedUsualYou: "{a} leaves this to your role again: {c}", "أعاد {a} هذا إلى دورك: {c}";
    DeedKeepOut: "{a} keeps {b} out", "منع {a} دخول {b}";
    DeedKeepOutByYou: "You keep {b} out", "منعت دخول {b}";
    DeedKeepOutYou: "{a} keeps you out", "منعك {a} من الدخول";
    DeedLetIn: "{a} lets {b} come back", "سمح {a} بعودة {b}";
    DeedLetInByYou: "You let {b} come back", "سمحت بعودة {b}";
    DeedVote: "{a} requires a vote for this from now on: {c}", "يشترط {a} التصويت من الآن على: {c}";
    DeedVoteByYou: "You require a vote for this from now on: {c}", "تشترط التصويت من الآن على: {c}";
    DeedNoVote: "{a} no longer requires a vote for this: {c}", "لم يعد {a} يشترط التصويت على: {c}";
    DeedNoVoteByYou: "You no longer require a vote for this: {c}", "لم تعد تشترط التصويت على: {c}";
    DeedRole: "{a} named a role: {c}", "سمّى {a} دورًا: {c}";
    DeedRoleByYou: "You named a role: {c}", "سمّيت دورًا: {c}";
    DeedRoleGone: "{a} removed a role", "أزال {a} دورًا";
    DeedRoleGoneByYou: "You removed a role", "أزلت دورًا";
    DeedRank: "{a} changed the order of the roles", "غيّر {a} ترتيب الأدوار";
    DeedRankByYou: "You changed the order of the roles", "غيّرت ترتيب الأدوار";
    DeedLimit: "{a} set a limit for the role {b}: {c}", "وضع {a} حدًا لأصحاب الدور {b}: {c}";
    DeedLimitByYou: "You set a limit for the role {b}: {c}", "وضعت حدًا لأصحاب الدور {b}: {c}";
    DeedHold: "{a} confirmed what {b} had done", "أقرّ {a} ما فعله {b}";
    DeedHoldByYou: "You confirmed what {b} had done", "أقررت ما فعله {b}";
    LimitPause: "one message every {a}", "رسالة واحدة كل {a}";
    LimitNoPause: "no limit on messages", "رسائل بلا حد";
    LimitSize: "files up to {a}", "ملفات حتى {a}";
    LimitNoSize: "files of any size", "ملفات بأي حجم";

    /// What a group votes on
    WishKind: "Set up the group as: {c}", "تجهيز المجموعة على أنها: {c}";
    WishGive: "Give {b} the role: {c}", "إعطاء الدور إلى {b}: {c}";
    WishAllow: "Allow {b}: {c}", "السماح لـ {b}: {c}";
    WishForbid: "Don't allow {b}: {c}", "عدم السماح لـ {b}: {c}";
    WishAllowRole: "Allow the role {b}: {c}", "السماح لأصحاب الدور {b}: {c}";
    WishForbidRole: "Don't allow the role {b}: {c}", "عدم السماح لأصحاب الدور {b}: {c}";
    WishUsual: "Leave this to the role of {b} again: {c}", "إعادة هذا إلى دور {b}: {c}";
    WishKeepOut: "Keep {b} out", "منع دخول {b}";
    WishLetIn: "Let {b} come back", "السماح بعودة {b}";
    WishVote: "Require a vote for this from now on: {c}", "التصويت من الآن على: {c}";
    WishNoVote: "No longer require a vote for this: {c}", "دون تصويت بعد الآن على: {c}";
    WishRole: "A role called {c}", "دور باسم {c}";
    WishRoleGone: "Remove a role", "إزالة دور";
    WishRank: "Change the order of the roles", "تغيير ترتيب الأدوار";
    WishLimit: "Set a limit for the role {b}: {c}", "وضع حد لأصحاب الدور {b}: {c}";
    WishAdd: "Add {b}", "إضافة {b}";
    WishRemove: "Remove {b}", "إزالة {b}";
    WishName: "Name the group {c}", "تسمية المجموعة {c}";
    WishEmblem: "Give the group the picture {c}", "إعطاء المجموعة الصورة {c}";
    WishElect: "Make {b} the owner, because no owner has been online since {c}",
        "جعل {b} مالكًا، لأن أحدًا من المالكين لم يتصل منذ {c}";

    /// Why something does not work
    RefusedLacks: "Your role doesn't allow this: {a}", "دورك لا يسمح بهذا: {a}";
    RefusedVote: "The group has to vote on this: {a}", "هذا يحتاج إلى تصويت المجموعة: {a}";
    RefusedTooHigh: "Only someone with a higher role can decide this",
        "لا يقرر ذلك إلا من كان دوره أعلى";
    RefusedGenerous: "You can't give away rights you don't have", "لا يمكنك منح صلاحية ليست لديك";
    RefusedExiled: "This person is being kept out", "هذا الشخص ممنوع من الدخول";
    RefusedSoon: "You can write again in {a}", "يمكنك الكتابة مجددًا بعد {a}";
    RefusedLarge: "Files can be up to {a} here", "أقصى حجم للملف هنا {a}";
    RefusedPointless: "This wouldn't change anything", "هذا لن يغيّر شيئًا";
    MayNotWrite: "You aren't allowed to write here", "لا يُسمح لك بالكتابة هنا";
    MayNotWriteUntil: "You aren't allowed to write here until {a}",
        "لا يُسمح لك بالكتابة هنا حتى {a}";
    OnlySomeWrite: "Only some people can write here", "بعض الأشخاص فقط يكتبون هنا";

    /// Raised hands
    HandToSpeak: "Ask to talk", "اطلب التحدث";
    HandToShow: "Ask to share your screen", "اطلب مشاركة شاشتك";
    HandToWrite: "Raise your hand", "ارفع يدك";
    HandDown: "Lower your hand", "أنزل يدك";
    HandsTitle: "Raised hands", "الأيدي المرفوعة";
    NoHands: "No raised hands", "لا توجد أيدٍ مرفوعة";
    WantsToSpeak: "wants to talk", "يريد التحدث";
    WantsToShow: "wants to share their screen", "يريد مشاركة شاشته";
    WantsToWrite: "wants to write", "يريد الكتابة";
    WantsMore: "wants to do more", "يريد المزيد";
    AllowIt: "Allow", "السماح";
    NotAtTheMoment: "Not now", "ليس الآن";
    SaysNotNow: "{a} has seen your hand: not now", "رأى {a} يدك، لكن ليس الآن";
    LetSpeak: "Let them talk", "السماح بالتحدث";
    StopSpeaking: "Mute for everyone", "كتم عن الجميع";
    LetShow: "Let them share a screen", "السماح بمشاركة الشاشة";
    LetShowNothing: "Don't let them share a screen", "منع مشاركة الشاشة";
    LetHear: "Let them hear the others", "السماح بسماع الآخرين";
    LetWrite: "Let them write", "السماح بالكتابة";
    LetMore: "Allow what they ask for", "السماح بما يطلبه";
    StopHearing: "Don't let them hear the others", "منع سماع الآخرين";
    MaySpeakNow: "You can talk now", "يمكنك التحدث الآن";
    SwitchMicrophoneOn: "Turn on the microphone", "تشغيل الميكروفون";
    SpeakNow: "You can talk. Turn on the microphone", "يمكنك التحدث. شغّل الميكروفون";
    MayShowNow: "You can share your screen now", "يمكنك مشاركة شاشتك الآن";
    MayDoNow: "You can do this now: {a}", "يُسمح لك الآن: {a}";
    NoLongerSpeak: "The group can't hear you anymore", "لم تعد المجموعة تسمعك";
    NoLongerHear: "You can't hear the group anymore", "لم يعد بإمكانك سماع المجموعة";
    NoLonger: "You can no longer do this: {a}", "لم يعد يُسمح لك: {a}";

    /// The page about rights
    RightsOf: "What {a} can do", "ما يُسمح به لـ {a}";
    FromPerson: "decided by {a}", "بقرار من {a}";
    FromVote: "needs a vote", "يحتاج إلى تصويت";
    OnlyAbove: "Only someone with a higher role can change this",
        "لا يغيّر هذا إلا من كان دوره أعلى";
    OnlyLook: "You can only view this", "يمكنك الاطلاع على هذا فقط";
    AsTheirRole: "as their role", "حسب الدور";
    HowLong: "For how long?", "إلى متى؟";
    ForGood: "For good", "دائمًا";
    ForThisVoice: "Until the call ends", "حتى نهاية المكالمة";
    LetIn: "Let them come back", "السماح بالعودة";
    KeptOut: "kept out", "ممنوع من الدخول";
    ComeBackTitle: "When can they come back?", "متى يمكن العودة؟";
    AnyTime: "Any time", "في أي وقت";
    AfterTime: "After {a}", "بعد {a}";
    Never: "Never", "أبدًا";
    SlowMode: "Slow mode", "الوضع البطيء";
    SlowModeOff: "Off", "متوقف";
    SlowModeHint: "Everyone except owners and admins can write once in that time. A timer shows when they can write again.",
        "يستطيع الجميع أن يكتبوا مرة واحدة في هذه المدة، ما عدا المالك والمشرفين. ويُظهر مؤقت متى يمكنهم الكتابة من جديد.";
    SlowModeForAll: "Everyone can write once in that time. A timer shows when you can write again.",
        "يستطيع كل واحد أن يكتب مرة واحدة في هذه المدة. ويُظهر مؤقت متى يمكنك الكتابة من جديد.";
    SlowModeOf: "Slow mode: {a} between messages", "الوضع البطيء: {a} بين كل رسالتين";
    SendsSoon: "This will be sent in {a}", "تُرسل رسالتك بعد {a}";
    SendWhenOver: "Send it when the time is up", "إرسالها عند انتهاء الوقت";
    HoldBack: "Don't send it yet", "لا ترسلها الآن";
    Limits: "Limits", "الحدود";
    PauseTitle: "Between two messages", "بين رسالتين";
    SizeTitle: "Largest file", "أكبر ملف";
    VotesTab: "Votes", "التصويت";
    VoteHint: "Nobody can do this alone then, not even an owner. More than half of you have to agree within three days.",
        "عندها لا يستطيع أحد فعل ذلك وحده، ولا حتى المالك. ويجب أن يوافق أكثر من نصفكم خلال ثلاثة أيام.";
    DecidedTitle: "What was decided", "ما تقرر";
    WithoutEffect: "without effect", "بلا أثر";
    NothingDecided: "Nothing has been decided yet.", "لم يتقرر شيء بعد.";
    OlderVersion: "{a} has an older LANlah that doesn't know about rights yet.",
        "لدى {a} إصدار أقدم من LANlah لا يعرف الصلاحيات بعد.";
    OverruledTitle: "This no longer counts", "لم يعد ساريًا";
    OverruledText: "{a} did this before you took away the right, but you didn't know about it yet.",
        "فعل {a} هذا قبل أن تسحب منه صلاحية، ولم تكن قد علمت به.";
    LetHold: "Keep it", "اعتماده";
    HandOver: "Hand the group over", "تسليم المجموعة";
    HandOverTitle: "Hand the group over?", "تسليم المجموعة؟";
    HandOverText: "This person becomes the owner and you become an admin. Only they can give it back.",
        "يصبح هذا الشخص المالك وتصبح أنت مشرفًا. ولا يستطيع إعادتها سواه.";
    NoOwner: "This group has no owner.", "لا مالك لهذه المجموعة.";
    OwnerSilent: "No owner has been online since {a}.", "لم يتصل أحد من المالكين منذ {a}.";
    ElectHint: "You can propose someone: open their menu and choose a role.",
        "يمكنك اقتراح شخص: افتح قائمته واختر دورًا.";
    LastOwnerTitle: "You are the only owner", "أنت المالك الوحيد";
    LastOwnerText: "If you leave, nobody can manage the group until the others have voted for a new owner. You can hand it over first.",
        "إن غادرت فلن يدير أحد المجموعة حتى يصوّت البقية لمالك جديد. يمكنك تسليمها أولًا.";

    /// Toasts
    Copied: "Copied", "تم النسخ";
    Saved: "Saved", "تم الحفظ";
    AddressAdded: "LANlah is looking for that address now", "يبحث LANlah عن هذا العنوان الآن";
    CannotOpen: "This couldn't be opened", "تعذر فتح ذلك";
    NoticeNotMember: "You aren't a member of this group", "لست عضوًا في هذه المجموعة";
    NoticeLimits: "That is empty or too long", "النص فارغ أو طويل جدًا";
    NoticeStorage: "Your data couldn't be saved", "تعذر حفظ بياناتك";
    NoticeSettings: "Your settings couldn't be saved", "تعذر حفظ إعداداتك";
    NoticeClockAhead: "Your clock is {a} ahead, so LANlah uses the others' time.",
        "ساعتك متقدمة بمقدار {a}، لذلك يستخدم LANlah وقت الآخرين.";
    NoticeClockBehind: "Your clock is {a} behind, so LANlah uses the others' time.",
        "ساعتك متأخرة بمقدار {a}، لذلك يستخدم LANlah وقت الآخرين.";
    NoticeClocksDiffer: "Your clock and the one of {a} are {b} apart. It isn't clear which one is right.",
        "تختلف ساعتك عن ساعة {a} بفارق {b}، وليس واضحًا أيهما الصحيحة.";

    /// Start
    AlreadyRunning: "LANlah is running, but it doesn't respond. End it with the task manager of your system, then open it again.",
        "برنامج LANlah يعمل لكنه لا يستجيب. أنهِه من مدير المهام في نظامك، ثم افتحه من جديد.";
    CannotStart: "LANlah couldn't start", "تعذر تشغيل LANlah";

    /// Dates
    Today: "Today", "اليوم";
    Yesterday: "Yesterday", "أمس";
    Tomorrow: "Tomorrow", "غدًا";
    JustNow: "just now", "الآن";
}

/// How long something took, like on a clock.
pub(crate) fn duration(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    isolate(&if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    })
}

macro_rules! counted {
    ($($(#[$doc:meta])* $name:ident: $en:expr, $ar:expr;)*) => {
        /// Something that is counted.
        #[derive(Clone, Copy, Debug)]
        pub(crate) enum Counted { $($(#[$doc])* $name),* }

        impl Counted {
            /// All of them.
            pub(crate) const ALL: &'static [Self] = &[$(Self::$name),*];

            /// The forms English and Arabic need: one, many; and one, two, few (3 to 10), many
            /// (11 to 99), other (100 and up).
            const fn forms(self) -> ([&'static str; 2], [&'static str; 5]) {
                match self { $(Self::$name => ($en, $ar)),* }
            }
        }
    };
}

counted! {
    Members:
        ["1 member", "{} members"],
        ["عضو واحد", "عضوان", "{} أعضاء", "{} عضوًا", "{} عضو"];
    Online:
        ["1 on the line", "{} on the line"],
        ["واحد على الخط", "اثنان على الخط", "{} على الخط", "{} على الخط", "{} على الخط"];
    WatchScreens:
        ["Watch 1 screen", "Watch {} screens"],
        ["شاهد شاشة واحدة", "شاهد شاشتين", "شاهد {} شاشات", "شاهد {} شاشة", "شاهد {} شاشة"];
    Viewers:
        ["1 viewer", "{} viewers"],
        ["مشاهد واحد", "مشاهدان", "{} مشاهدين", "{} مشاهدًا", "{} مشاهد"];
    NewMessages:
        ["1 new message", "{} new messages"],
        ["رسالة جديدة", "رسالتان جديدتان", "{} رسائل جديدة", "{} رسالة جديدة", "{} رسالة جديدة"];
    Messages:
        ["1 message", "{} messages"],
        ["رسالة واحدة", "رسالتان", "{} رسائل", "{} رسالة", "{} رسالة"];
    /// Messages and everything else that happens in a conversation.
    Entries:
        ["1 entry", "{} entries"],
        ["مدخل واحد", "مدخلان", "{} مدخلات", "{} مدخلًا", "{} مدخل"];
    Files:
        ["1 file", "{} files"],
        ["ملف واحد", "ملفان", "{} ملفات", "{} ملفًا", "{} ملف"];
    /// People that something comes from.
    Sources:
        ["from 1 person", "from {} people"],
        ["من شخص واحد", "من شخصين", "من {} أشخاص", "من {} شخصًا", "من {} شخص"];
    /// Others besides those who were named.
    Others:
        ["and 1 more", "and {} more"],
        ["وشخص آخر", "وشخصان آخران", "و{} أشخاص آخرين", "و{} شخصًا آخر", "و{} شخص آخر"];
    /// Votes that are missing until something is accepted.
    MoreVotes:
        ["one more is enough", "{} more are needed"],
        ["يكفي صوت واحد", "ينقص صوتان", "تنقص {} أصوات", "ينقص {} صوتًا", "ينقص {} صوت"];
    Minutes:
        ["1 minute ago", "{} minutes ago"],
        ["قبل دقيقة", "قبل دقيقتين", "قبل {} دقائق", "قبل {} دقيقة", "قبل {} دقيقة"];
    Hours:
        ["1 hour ago", "{} hours ago"],
        ["قبل ساعة", "قبل ساعتين", "قبل {} ساعات", "قبل {} ساعة", "قبل {} ساعة"];
    Days:
        ["1 day ago", "{} days ago"],
        ["قبل يوم", "قبل يومين", "قبل {} أيام", "قبل {} يومًا", "قبل {} يوم"];
    /// What the user is about to change.
    Changes:
        ["1 change", "{} changes"],
        ["تغيير واحد", "تغييران", "{} تغييرات", "{} تغييرًا", "{} تغيير"];
    Hands:
        ["1 hand is raised", "{} hands are raised"],
        ["يد واحدة مرفوعة", "يدان مرفوعتان", "{} أيدٍ مرفوعة", "{} يدًا مرفوعة", "{} يد مرفوعة"];
    /// Where a plugin may do something.
    InConversations:
        ["In 1 conversation", "In {} conversations"],
        ["في محادثة واحدة", "في محادثتين", "في {} محادثات", "في {} محادثة", "في {} محادثة"];
    /// How far two clocks are apart. Longer times are said as below.
    ApartSeconds:
        ["1 second", "{} seconds"],
        ["ثانية واحدة", "ثانيتين", "{} ثوانٍ", "{} ثانية", "{} ثانية"];
    ApartMinutes:
        ["1 minute", "{} minutes"],
        ["دقيقة واحدة", "دقيقتين", "{} دقائق", "{} دقيقة", "{} دقيقة"];
    ApartHours:
        ["1 hour", "{} hours"],
        ["ساعة واحدة", "ساعتين", "{} ساعات", "{} ساعة", "{} ساعة"];
    /// How long something is kept.
    KeptDays:
        ["1 day", "{} days"],
        ["يوم واحد", "يومين", "{} أيام", "{} يومًا", "{} يوم"];
    KeptMonths:
        ["1 month", "{} months"],
        ["شهر واحد", "شهرين", "{} أشهر", "{} شهرًا", "{} شهر"];
    KeptYears:
        ["1 year", "{} years"],
        ["سنة واحدة", "سنتين", "{} سنوات", "{} سنة", "{} سنة"];
}

impl Counted {
    /// What it is in English, for one and for several.
    pub(super) const fn english(self) -> [&'static str; 2] {
        self.forms().0
    }

    /// The number together with what is counted.
    pub(crate) fn say(self, lang: Lang, n: usize) -> String {
        let (en, ar) = self.forms();
        let form = match (lang, n) {
            (Lang::Other(other), _) if let Some(form) = other.counted(self, n) => form,
            (Lang::En | Lang::Other(_), 1) => en[0],
            (Lang::En | Lang::Other(_), _) => en[1],
            (Lang::Ar, 1) => ar[0],
            (Lang::Ar, 2) => ar[1],
            (Lang::Ar, _) => match n % 100 {
                3..=10 => ar[2],
                11..=99 => ar[3],
                _ => ar[4],
            },
        };
        form.replace("{}", &number(n as u64))
    }
}

/// A count as people read it.
pub(crate) fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (position, digit) in digits.chars().enumerate() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// So much of a disk.
pub(crate) fn bytes(count: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    // Whatever is there takes at least a kilobyte.
    let mut amount = count.max(count.min(1) << 10) as f64 / 1024.0;
    let mut unit = 0;
    while amount >= 999.5 && unit + 1 < UNITS.len() {
        amount /= 1024.0;
        unit += 1;
    }
    // Whole numbers are easier to read, and nobody needs parts of a kilobyte.
    let is_whole = unit == 0 || amount >= 99.95 || amount.fract() < 0.05;
    let digits = usize::from(!is_whole);
    isolate(&format!("{amount:.digits$} {}", UNITS[unit]))
}

/// Fills names into a phrase, whatever direction they are written in.
pub(crate) fn tell(lang: Lang, phrase: Phrase, a: &str, b: &str) -> String {
    phrase
        .get(lang)
        .replace("{a}", &embed(a))
        .replace("{b}", &embed(b))
}

/// Protects text of unknown direction from the text around it.
pub(crate) fn embed(text: &str) -> String {
    format!("\u{2068}{text}\u{2069}")
}

/// Somebody and what they say, in the reading order of what is said. Otherwise
/// an ellipsis would end up between the two.
pub(crate) fn attribute(lang: Lang, name: &str, text: &str) -> String {
    let is_rtl = reads_rtl(text)
        .or_else(|| reads_rtl(name))
        .unwrap_or(lang.is_rtl());
    let mark = if is_rtl { '\u{200f}' } else { '\u{200e}' };
    format!("{mark}{}: {}", embed(name), embed(text))
}

/// Whether a text starts with a letter that is written from right to left.
pub(super) fn reads_rtl(text: &str) -> Option<bool> {
    let letter = text.chars().find(|c| c.is_alphabetic())?;
    let hebrew_to_arabic = '\u{0590}'..='\u{08ff}';
    let presentation_forms = '\u{fb1d}'..='\u{fefc}';
    Some(hebrew_to_arabic.contains(&letter) || presentation_forms.contains(&letter))
}

/// Names in a row, separated like in the language of the interface.
pub(crate) fn list(lang: Lang, names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|name| embed(name)).collect();
    lang.join(&names)
}

/// The same within a sentence, where the last name follows an "and". In Arabic, all but the first
/// one do.
pub(crate) fn everybody(lang: Lang, names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => embed(only),
        [first @ .., last] => {
            let first = if lang == Lang::Ar {
                everybody(lang, first)
            } else {
                list(lang, first)
            };
            tell(lang, Phrase::BridgePair, &first, last)
        }
    }
}

/// Several things in a row, in the reading order of the interface, whatever language they
/// are in.
pub(crate) fn in_order(lang: Lang, text: &str) -> String {
    let mark = if lang.is_rtl() {
        '\u{200f}'
    } else {
        '\u{200e}'
    };
    format!("{mark}{text}")
}

/// Keeps a value such as `192.168.1.5` or `25 MB` in left-to-right order inside
/// Arabic text.
pub(crate) fn isolate(text: &str) -> String {
    format!("\u{2066}{text}\u{2069}")
}

/// In English and in Arabic.
pub(super) const MONTHS: ([&str; 12], [&str; 12]) = (
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    [
        "يناير",
        "فبراير",
        "مارس",
        "أبريل",
        "مايو",
        "يونيو",
        "يوليو",
        "أغسطس",
        "سبتمبر",
        "أكتوبر",
        "نوفمبر",
        "ديسمبر",
    ],
);

/// In English and in Arabic, beginning with Monday.
pub(super) const WEEKDAYS: ([&str; 7], [&str; 7]) = (
    [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    [
        "الاثنين",
        "الثلاثاء",
        "الأربعاء",
        "الخميس",
        "الجمعة",
        "السبت",
        "الأحد",
    ],
);

fn weekday(lang: Lang, day: Weekday) -> &'static str {
    let index = day.to_monday_zero_offset() as usize;
    match lang {
        Lang::Ar => WEEKDAYS.1[index],
        Lang::Other(other) if let Some(name) = other.weekdays.get(index) => name,
        _ => WEEKDAYS.0[index],
    }
}

fn month(lang: Lang, month: i8) -> &'static str {
    let index = usize::from(month.unsigned_abs()) - 1;
    match lang {
        Lang::Ar => MONTHS.1[index],
        Lang::Other(other) if let Some(name) = other.months.get(index) => name,
        _ => MONTHS.0[index],
    }
}

/// The way a date is written, with its parts in it. The year only has two digits in the short
/// one.
fn write_date(pattern: &str, lang: Lang, date: jiff::civil::Date, is_short: bool) -> String {
    let number = |number: i32| number.to_string();
    let (month, year) = if is_short {
        let year = i32::from(date.year()) % 100;
        (number(date.month().into()), number(year))
    } else {
        (
            month(lang, date.month()).to_owned(),
            number(date.year().into()),
        )
    };
    pattern
        .replace("{weekday}", weekday(lang, date.weekday()))
        .replace("{day}", &number(date.day().into()))
        .replace("{month}", &month)
        .replace("{year}", &year)
}

/// A day of this year, one of another year, and one of numbers only.
pub(super) fn dates(lang: Lang) -> [&'static str; 3] {
    match lang {
        Lang::En => [
            "{weekday}, {day} {month}",
            "{day} {month} {year}",
            "{day}/{month}/{year}",
        ],
        Lang::Ar => [
            "{weekday}، {day} {month}",
            "{day} {month} {year}",
            "{day}/{month}/{year}",
        ],
        Lang::Other(other) => other.dates(),
    }
}

/// A point in time in the user's time zone.
pub(crate) fn local(time: Timestamp) -> ZonedDateTime {
    let millis = i64::try_from(time.as_millis()).unwrap_or(i64::MAX);
    Instant::from_millisecond(millis)
        .unwrap_or(Instant::UNIX_EPOCH)
        .to_zoned_datetime(TimeZone::system())
}

/// The time of day.
pub(crate) fn time_of_day(lang: Lang, clock: Clock, time: &ZonedDateTime) -> String {
    let (hour, minute) = (time.hour(), time.minute());
    match clock {
        Clock::TwentyFourHours => format!("{hour:02}:{minute:02}"),
        Clock::TwelveHours => {
            let shown = match hour % 12 {
                0 => 12,
                other => other,
            };
            let half = match (lang, hour / 12) {
                (Lang::Other(other), half) if let Some(name) = other.halves.get(half as usize) => {
                    name
                }
                (Lang::Ar, 0) => "ص",
                (Lang::Ar, _) => "م",
                (_, 0) => "AM",
                (_, _) => "PM",
            };
            format!("{shown}:{minute:02} {half}")
        }
    }
}

/// The day, relative to today where that is shorter.
pub(crate) fn day(lang: Lang, time: &ZonedDateTime, now: &ZonedDateTime) -> String {
    let (date, today) = (time.date(), now.date());
    if date == today {
        return Phrase::Today.get(lang).to_owned();
    }
    if today.yesterday().is_ok_and(|yesterday| yesterday == date) {
        return Phrase::Yesterday.get(lang).to_owned();
    }
    let days = (today - date).get_days();
    if (0..7).contains(&days) {
        return weekday(lang, date.weekday()).to_owned();
    }
    let [this_year, another_year, _] = dates(lang);
    let is_this_year = date.year() == today.year();
    let pattern = if is_this_year {
        this_year
    } else {
        another_year
    };
    write_date(pattern, lang, date, false)
}

/// The day with its name and the year, for whoever reads it much later.
pub(crate) fn full_day(lang: Lang, time: &ZonedDateTime) -> String {
    let name = weekday(lang, time.weekday());
    let date = write_date(dates(lang)[1], lang, time.date(), false);
    format!("{name}{} {date}", lang.comma())
}

/// A date with its year, such as that of a release.
pub(crate) fn date(lang: Lang, date: jiff::civil::Date) -> String {
    write_date(dates(lang)[1], lang, date, false)
}

/// The same for the middle of a sentence.
pub(crate) fn day_within(lang: Lang, time: &ZonedDateTime, now: &ZonedDateTime) -> String {
    let day = day(lang, time, now);
    if [Phrase::Today, Phrase::Yesterday]
        .map(|phrase| phrase.get(lang))
        .contains(&day.as_str())
    {
        day.to_lowercase()
    } else {
        day
    }
}

/// A point in time close to now, for the middle of a sentence. It can also be in the future.
pub(crate) fn moment(
    lang: Lang,
    clock: Clock,
    time: &ZonedDateTime,
    now: &ZonedDateTime,
) -> String {
    let (date, today) = (time.date(), now.date());
    let of_day = time_of_day(lang, clock, time);
    let day = match (today - date).get_days() {
        0 => return embed(&of_day),
        -1 => Phrase::Tomorrow.get(lang).to_lowercase(),
        -6..0 => weekday(lang, date.weekday()).to_owned(),
        _ => day_within(lang, time, now),
    };
    format!("{day}{} {}", lang.comma(), embed(&of_day))
}

/// The time of day as exactly as anybody knows it. It looks the same everywhere.
pub(crate) fn to_the_millisecond(time: &ZonedDateTime) -> String {
    let (hour, minute, second) = (time.hour(), time.minute(), time.second());
    format!(
        "{hour:02}:{minute:02}:{second:02}.{:03}",
        time.millisecond()
    )
}

/// When something happened, with the day.
pub(crate) fn exactly(lang: Lang, time: &ZonedDateTime, now: &ZonedDateTime) -> String {
    let of_day = isolate(&to_the_millisecond(time));
    format!("{}{} {of_day}", day(lang, time, now), lang.comma())
}

/// When something happened, as short as possible: the time today, otherwise the
/// day.
pub(crate) fn short_time(
    lang: Lang,
    clock: Clock,
    time: &ZonedDateTime,
    now: &ZonedDateTime,
) -> String {
    let (date, today) = (time.date(), now.date());
    let days = (today - date).get_days();
    if date == today {
        time_of_day(lang, clock, time)
    } else if (1..7).contains(&days) {
        day(lang, time, now)
    } else {
        write_date(dates(lang)[2], lang, date, true)
    }
}

/// About how far two clocks are apart, given in milliseconds.
pub(crate) fn span(lang: Lang, millis: u64) -> String {
    let minutes = (millis + 30_000) / 60_000;
    let hours = (minutes + 30) / 60;
    let days = (hours + 12) / 24;
    let (what, count) = match (minutes, hours, days) {
        (..90, _, _) => (Counted::ApartMinutes, minutes.max(1)),
        (_, ..48, _) => (Counted::ApartHours, hours),
        (_, _, ..60) => (Counted::KeptDays, days),
        (_, _, ..350) => (Counted::KeptMonths, (days + 15) / 30),
        _ => (Counted::KeptYears, (days + 182) / 365),
    };
    what.say(lang, count as usize)
}

/// So many seconds, in the unit in which people would say it. It is never less than that.
pub(crate) fn seconds(lang: Lang, seconds: u32) -> String {
    let (what, count) = match seconds {
        ..120 => (Counted::ApartSeconds, seconds),
        120..7200 => (Counted::ApartMinutes, seconds.div_ceil(60)),
        7200..172_800 => (Counted::ApartHours, seconds.div_ceil(3600)),
        _ => (Counted::KeptDays, seconds.div_ceil(86_400)),
    };
    // A single minute, hour or day is that, and not so many of the smaller ones.
    let (what, count) = match (what, count) {
        (Counted::ApartSeconds, 60) => (Counted::ApartMinutes, 1),
        (Counted::ApartMinutes, 60) => (Counted::ApartHours, 1),
        (Counted::ApartHours, 24) => (Counted::KeptDays, 1),
        other => other,
    };
    what.say(lang, count as usize)
}

/// Whether a clock that is so many milliseconds off may look right to whoever sits in front of
/// it. Then it is its time zone that is wrong, and those are quarters of an hour apart.
pub(crate) fn may_be_the_zone(millis: u64) -> bool {
    const QUARTER: u64 = 15 * 60_000;
    let drift = DRIFT.as_millis() as u64;
    let beside = millis % QUARTER;
    let is_even = beside <= drift || beside >= QUARTER - drift;
    is_even && (2 * QUARTER - drift..=26 * 4 * QUARTER + drift).contains(&millis)
}

/// How long ago something happened.
pub(crate) fn ago(lang: Lang, time: Timestamp, now: Timestamp) -> String {
    let minutes = (now.since(time).as_secs() / 60) as usize;
    match minutes {
        0 => Phrase::JustNow.get(lang).to_owned(),
        1..60 => Counted::Minutes.say(lang, minutes),
        60..1440 => Counted::Hours.say(lang, minutes / 60),
        _ => Counted::Days.say(lang, minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_arabic(c: char) -> bool {
        ('\u{600}'..='\u{6ff}').contains(&c)
    }

    #[test]
    fn the_last_name_follows_an_and() {
        let all = ["Maya", "Salim", "عمر"].map(str::to_owned);
        let told = |lang, count: usize| -> String {
            let text = everybody(lang, &all[..count]);
            text.chars()
                .filter(|c| !('\u{2066}'..='\u{2069}').contains(c))
                .collect()
        };
        assert_eq!(
            [0, 1, 2].map(|count| told(Lang::En, count)),
            ["", "Maya", "Maya and Salim"]
        );
        assert_eq!(told(Lang::En, 3), "Maya, Salim and عمر");
        assert_eq!(told(Lang::Ar, 3), "Maya وSalim وعمر");
    }

    #[test]
    fn every_phrase_is_translated() {
        for (phrase, _) in Phrase::ALL {
            let (en, ar) = (phrase.get(Lang::En), phrase.get(Lang::Ar));
            assert!(
                !en.trim().is_empty() && !ar.trim().is_empty(),
                "{phrase:?} is empty"
            );
            assert!(
                !en.chars().any(is_arabic),
                "{phrase:?} has Arabic in the English text"
            );
            // VPN is VPN everywhere.
            assert!(
                ar.chars().any(is_arabic) || en == ar,
                "{phrase:?} is not translated"
            );
            assert!(
                !en.contains('\u{2014}') && !ar.contains('\u{2014}'),
                "{phrase:?}"
            );
        }
    }

    #[test]
    fn arabic_counts_use_the_right_form() {
        let say = |n| Counted::Members.say(Lang::Ar, n);
        assert_eq!(say(1), "عضو واحد");
        assert_eq!(say(2), "عضوان");
        assert_eq!(say(3), "3 أعضاء");
        assert_eq!(say(11), "11 عضوًا");
        assert_eq!(say(100), "100 عضو");
        assert_eq!(say(103), "103 أعضاء");
        assert_eq!(Counted::Members.say(Lang::En, 1), "1 member");
        assert_eq!(Counted::Members.say(Lang::En, 5), "5 members");
    }

    #[test]
    fn numbers_and_sizes_are_easy_to_read() {
        let grouped = [0, 7, 999, 1000, 45_678, 1_234_567].map(number);
        assert_eq!(grouped, ["0", "7", "999", "1,000", "45,678", "1,234,567"]);
        assert_eq!(
            Counted::NewMessages.say(Lang::En, 1204),
            "1,204 new messages"
        );
        assert_eq!(Counted::KeptMonths.say(Lang::Ar, 3), "3 أشهر");
        let sizes = [
            0,
            3,
            40_000,
            1 << 20,
            13_002_342,
            700 << 20,
            5 << 30,
            5 << 40,
        ];
        let sizes = sizes.map(|size| bytes(size).replace(['\u{2066}', '\u{2069}'], ""));
        assert_eq!(
            sizes,
            [
                "0 KB", "1 KB", "39 KB", "1 MB", "12.4 MB", "700 MB", "5 GB", "5 TB"
            ]
        );
    }

    #[test]
    fn short_times_are_said_as_people_do() {
        for (count, english, arabic) in [
            (1, "1 second", "ثانية واحدة"),
            (45, "45 seconds", "45 ثانية"),
            (60, "1 minute", "دقيقة واحدة"),
            (90, "90 seconds", "90 ثانية"),
            (300, "5 minutes", "5 دقائق"),
            (301, "6 minutes", "6 دقائق"),
            (3600, "1 hour", "ساعة واحدة"),
            (2 * 3600, "2 hours", "ساعتين"),
            (86_400, "1 day", "يوم واحد"),
            (7 * 86_400, "7 days", "7 أيام"),
        ] {
            assert_eq!(seconds(Lang::En, count), english);
            assert_eq!(seconds(Lang::Ar, count), arabic);
        }
    }

    #[test]
    fn it_is_clear_how_far_a_clock_is_off() {
        const MINUTE: u64 = 60_000;
        const DAY: u64 = 24 * 60 * MINUTE;
        for (millis, english, arabic) in [
            (61_000, "1 minute", "دقيقة واحدة"),
            (2 * MINUTE + 29_000, "2 minutes", "دقيقتين"),
            (89 * MINUTE, "89 minutes", "89 دقيقة"),
            (3 * 60 * MINUTE - 900, "3 hours", "3 ساعات"),
            (26 * 60 * MINUTE, "26 hours", "26 ساعة"),
            (3 * DAY, "3 days", "3 أيام"),
            (90 * DAY, "3 months", "3 أشهر"),
            (365 * DAY, "1 year", "سنة واحدة"),
            (56 * 365 * DAY, "56 years", "56 سنة"),
        ] {
            assert_eq!(span(Lang::En, millis), english);
            assert_eq!(span(Lang::Ar, millis), arabic);
        }
        for (minutes, may_be) in [
            (1, false),
            (15, false),
            (30, true),
            (60, true),
            (67, false),
            (345, true),
            (26 * 60, true),
            (48 * 60, false),
            (365 * 24 * 60, false),
        ] {
            assert_eq!(may_be_the_zone(minutes * MINUTE), may_be, "{minutes}");
            assert_eq!(may_be_the_zone(minutes * MINUTE - 20_000), may_be);
        }
    }

    #[test]
    fn placeholders_are_the_same_in_both_languages() {
        for (phrase, _) in Phrase::ALL {
            let (en, ar) = (phrase.get(Lang::En), phrase.get(Lang::Ar));
            for name in ["{a}", "{b}", "{c}"] {
                assert_eq!(en.contains(name), ar.contains(name), "{phrase:?} {name}");
            }
        }
        let told = tell(Lang::Ar, Phrase::Added, "Ali", "سالم");
        assert_eq!(
            told,
            "أضاف \u{2068}Ali\u{2069} إلى المجموعة: \u{2068}سالم\u{2069}"
        );
    }

    #[test]
    fn what_is_said_decides_the_reading_order() {
        let is_rtl = |name, text| attribute(Lang::En, name, text).starts_with('\u{200f}');
        assert!(is_rtl("Maya", "أهلًا"));
        assert!(!is_rtl("نورة", "hello"));
        assert!(is_rtl("نورة", "🔥🔥"));
        assert!(!is_rtl("Maya", "🔥🔥"));
        assert!(attribute(Lang::Ar, "1", "2").starts_with('\u{200f}'));
    }

    #[test]
    fn dates_are_relative_when_close() {
        let zone = TimeZone::UTC;
        let at = |y, m, d, h| {
            jiff::civil::date(y, m, d)
                .at(h, 5, 0, 0)
                .to_zoned_datetime(zone.clone())
                .unwrap()
        };
        let now = at(2026, 12, 25, 20);
        assert_eq!(day(Lang::En, &at(2026, 12, 25, 1), &now), "Today");
        assert_eq!(day(Lang::Ar, &at(2026, 12, 24, 23), &now), "أمس");
        assert_eq!(day(Lang::En, &at(2026, 12, 21, 8), &now), "Monday");
        assert_eq!(
            day(Lang::En, &at(2026, 11, 2, 8), &now),
            "Monday, 2 November"
        );
        assert_eq!(day(Lang::Ar, &at(2025, 3, 9, 8), &now), "9 مارس 2025");
        assert_eq!(time_of_day(Lang::En, Clock::TwelveHours, &now), "8:05 PM");
        assert_eq!(
            time_of_day(Lang::Ar, Clock::TwelveHours, &at(2026, 1, 1, 0)),
            "12:05 ص"
        );
        assert_eq!(time_of_day(Lang::En, Clock::TwentyFourHours, &now), "20:05");
        assert_eq!(
            short_time(Lang::En, Clock::TwelveHours, &at(2026, 11, 2, 8), &now),
            "2/11/26"
        );
        let moment = |lang, time| {
            let text = moment(lang, Clock::TwentyFourHours, &time, &now);
            text.replace(['\u{2068}', '\u{2069}'], "")
        };
        assert_eq!(moment(Lang::En, at(2026, 12, 25, 9)), "09:05");
        assert_eq!(moment(Lang::En, at(2026, 12, 24, 9)), "yesterday, 09:05");
        assert_eq!(moment(Lang::Ar, at(2026, 12, 26, 9)), "غدًا، 09:05");
        assert_eq!(moment(Lang::En, at(2026, 12, 28, 9)), "Monday, 09:05");
        assert_eq!(
            moment(Lang::En, at(2026, 11, 2, 8)),
            "Monday, 2 November, 08:05"
        );
    }
}
