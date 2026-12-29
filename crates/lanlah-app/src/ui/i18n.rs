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
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    AnotherComputerHint: "Go on there as the same person, with your settings, the people you know, your groups and all messages. Everything is in one file that only opens with a password.",
        "تابع هناك بصفتك الشخص نفسه، مع إعداداتك ومن تعرفهم ومجموعاتك وكل رسائلك. كل ذلك في ملف واحد لا يُفتح إلا بكلمة مرور.";
    TakeAlong: "Save as a file", "حفظ في ملف";
    BringAlong: "Bring a file here", "إحضار ملف إلى هنا";
    TakeAlongTitle: "A password for the file", "كلمة مرور للملف";
    TakeAlongText: "Whoever has the file and the password is you. Without the password nobody can open it, not even you. Use LANlah on one computer at a time.",
        "من يملك الملف وكلمة المرور يصبح أنت. لا يستطيع أحد فتحه من دون كلمة المرور، ولا حتى أنت. استخدم LANlah على حاسوب واحد في كل مرة.";
    NewPassword: "At least 8 characters", "8 أحرف على الأقل";
    MoveInTitle: "Welcome back", "أهلًا بعودتك";
    MoveInText: "What is the password of {a}?", "ما كلمة مرور {a}؟";
    Password: "Password", "كلمة المرور";
    ShowPassword: "Show the password", "إظهار كلمة المرور";
    HidePassword: "Hide the password", "إخفاء كلمة المرور";
    OpeningFile: "Opening", "جارٍ الفتح";
    WrongPassword: "That is not the password", "كلمة المرور غير صحيحة";
    FileDamaged: "This file is damaged", "هذا الملف تالف";
    FileUnreadable: "This file cannot be read, or there is no room for it", "تعذرت قراءة هذا الملف، أو لا توجد مساحة له";
    FileTooNew: "This file comes from a newer version of LANlah", "هذا الملف من إصدار أحدث من LANlah";
    FileUnknown: "This file does not come from LANlah", "هذا الملف ليس من LANlah";
    GoesOnHere: "{a} goes on here", "{a} يتابع هنا";
    Brought: "Conversations: {a}. Messages: {b}. Small files come again from whoever still has them.",
        "المحادثات: {a}. الرسائل: {b}. أما الملفات الصغيرة فتصل من جديد ممن لا يزال يحتفظ بها.";
    BroughtInstead: "What is here now goes into a folder of its own, so nothing is lost.",
        "ينتقل ما هو موجود هنا الآن إلى مجلد خاص به، فلا يضيع شيء.";
    NoticeTwin: "LANlah is also running on your other computer, {a}. Close one of them, or others cannot rely on reaching you",
        "يعمل LANlah أيضًا على حاسوبك الآخر {a}. أغلق أحدهما، وإلا تعذر على الآخرين الوصول إليك دائمًا";

    /// Plugins
    PagePlugins: "Plugins", "الإضافات";
    PluginsHint: "Plugins add something to LANlah or change it. Each one runs in a closed box and only gets what you allow. You can take that back at any time.",
        "تضيف الإضافات شيئًا إلى LANlah أو تغيّره. تعمل كل واحدة منها داخل صندوق مغلق ولا تحصل إلا على ما تسمح به، ويمكنك التراجع عن ذلك متى شئت.";
    AddPlugin: "Add a plugin", "تثبيت إضافة";
    NoPlugins: "There are none yet", "لا توجد إضافات بعد";
    NoPluginsHint: "A plugin is a file that ends in .lanlah. You can open it here, drop it into this window, or add one that somebody sends you.",
        "الإضافة ملف ينتهي بـ \u{2066}.lanlah\u{2069}، ويمكنك فتحه من هنا، أو إسقاطه في هذه النافذة، أو تثبيت ما يرسله إليك أحدهم.";
    PluginRuns: "Runs", "تعمل";
    PluginReady: "Ready", "جاهزة";
    PluginBusy: "Just a moment", "لحظة من فضلك";
    PluginOff: "Off", "متوقفة";
    PluginBroken: "Has stopped by itself", "توقفت من تلقاء نفسها";
    PluginStopped: "{a} has stopped", "توقفت إضافة {a}";
    PluginAdded: "{a} is here now", "أصبحت إضافة {a} هنا";
    PluginRefuses: "Not sent: {a}", "لم تُرسل: {a}";
    NoPlugin: "{a} cannot be added: {b}", "تعذر تثبيت {a}: {b}";
    StartAgain: "Start it again", "تشغيلها من جديد";
    MadeBy: "By {a}", "من صنع {a}";
    MayDo: "What you allow", "ما تسمح به";
    WantsTo: "It would like to", "تطلب السماح لها بما يلي";
    NeedsNothing: "It does not need anything from you.", "لا تحتاج إلى شيء منك.";
    PluginsYours: "Yours", "إضافاتك";
    FindPlugins: "Find more", "اكتشاف المزيد";
    MarketTitle: "A list that everybody can add to", "قائمة يستطيع الجميع الإضافة إليها";
    MarketHint: "GitHub builds every plugin in it from its public source, tries it, and says how safe it is. LANlah asks for the list once a day and when you look at it. Nothing about you is part of that, but GitHub sees where the question comes from.",
        "يبني GitHub كل إضافة فيها من شيفرتها المنشورة، ويجرّبها، ويبيّن مدى أمانها. يطلب LANlah القائمة مرة كل يوم وعندما تنظر فيها. لا يتضمن ذلك شيئًا عنك، لكن GitHub يرى من أين يأتي الطلب.";
    ShowMarket: "Show the list", "عرض القائمة";
    MarketComing: "The list is on its way", "القائمة في الطريق";
    MarketSilent: "Nobody answers: {a}", "لا أحد يجيب: {a}";
    MarketFrom: "This one is from {a}", "هذه القائمة من {a}";
    AskForMarket: "Ask for a newer list every day", "طلب قائمة أحدث كل يوم";
    PassListOn: "Pass it on to people nearby", "تمريرها إلى من حولك";
    PassListOnHint: "And take a newer one from them. LANlah only believes a list that its keeper has signed.",
        "وأخذ الأحدث منهم. لا يصدّق LANlah إلا قائمة موقعة من القائم عليها.";
    ShareYours: "Share yours", "شارك إضافتك";
    OnTheWebsite: "On the website", "على الموقع";
    EveryKind: "All", "الكل";
    KindThings: "Things to do", "أشياء لتفعلها";
    KindVoice: "Voice", "الصوت";
    KindLooks: "Looks and words", "المظهر والكلمات";
    PluginIsHere: "You have it", "لديك";
    NewerIsThere: "Version {a} is there", "صدر الإصدار {a}";
    HowSafe: "How safe it is", "مدى أمانها";
    Safety: "Safety", "الأمان";
    PluginRests: "Nobody can add it for now: {a}", "لا يمكن إضافتها حاليًا: {a}";
    UpdateTo: "Update to {a}", "التحديث إلى {a}";
    PluginComing: "On its way", "في الطريق";
    ReportPlugin: "Report", "إبلاغ";
    PluginHarmful: "{a} does harm, so LANlah has stopped it: {b}", "إضافة {a} ضارة، لذلك أوقفها LANlah: {b}";
    PluginIsNewer: "There is a new version of {a}: {b}", "صدر إصدار جديد من {a}: {b}";
    PluginDidNotCome: "The plugin did not come: {a}", "لم تصل الإضافة: {a}";
    BuiltByList: "GitHub has built it from its public source and has tried it. It has {a} of 10 points for safety.",
        "بناها GitHub من شيفرتها المنشورة وجرّبها. حصلت على {a} من 10 نقاط للأمان.";
    OnlyLooks: "Nothing in it runs. There are only colours, fonts, sounds or words in it.",
        "لا شيء فيها يعمل، فليس فيها إلا ألوان أو خطوط أو أصوات أو كلمات.";
    Brings: "What it brings", "ما تأتي به";
    IsNew: "new", "جديد";
    NobodyHasChecked: "Nobody has checked this plugin. Only add what you got from somebody you trust.",
        "لم يفحص أحد هذه الإضافة. لا تثبّت إلا ما حصلت عليه ممن تثق به.";
    Everywhere: "Everywhere", "في كل مكان";
    NeedPeople: "See who is there and what they call themselves", "معرفة من هو موجود وما اسمه";
    NeedChats: "See your conversations and who is in them", "رؤية محادثاتك ومن فيها";
    NeedGroups: "Start and change groups, and add or remove people", "إنشاء المجموعات وتغييرها، وإضافة أشخاص أو إزالتهم";
    NeedRead: "Read messages", "قراءة الرسائل";
    NeedWrite: "Write, change and delete messages as you", "كتابة الرسائل وتعديلها وحذفها باسمك";
    NeedVoice: "See who talks, join, leave and mute you", "معرفة من يتحدث، والانضمام والمغادرة وكتم صوتك";
    NeedShows: "See and watch what others show, and end what you show", "رؤية ما يعرضه الآخرون ومشاهدته، وإنهاء ما تعرضه";
    NeedFiles: "Read files that were sent, and send some", "قراءة الملفات المرسلة، وإرسال ملفات";
    NeedNotify: "Tell you something while you do something else", "تنبيهك وأنت منشغل بشيء آخر";
    NeedClipboard: "Put something onto the clipboard, but never read it", "وضع شيء في الحافظة، دون قراءتها أبدًا";
    NeedSettings: "See and change all settings", "رؤية كل الإعدادات وتغييرها";
    NeedWeb: "Talk to {a}", "الاتصال بـ {a}";
    NeedChangeSent: "Look at what you are about to send, change it or stop it", "الاطلاع على ما توشك على إرساله، وتغييره أو منعه";
    NeedChangeShown: "Change how messages of others look to you", "تغيير مظهر رسائل الآخرين لديك";
    NeedOwnVoice: "Work on your voice", "معالجة صوتك";
    LessDetails: "Fewer details", "تفاصيل أقل";
    PluginAuthorKey: "Key of its author", "مفتاح صاحبها";
    PluginHash: "Fingerprint", "البصمة";
    PluginSize: "Size", "الحجم";
    PluginSource: "Comes from", "المصدر";
    PluginSince: "Here since", "هنا منذ";
    PluginLicense: "License", "الترخيص";
    PluginWorked: "Has worked for", "مدة عملها";
    PluginCalls: "Has asked for", "ما طلبته";
    PluginServers: "Has wanted to reach", "ما أرادت الاتصال به";
    PluginNotes: "What it has written down", "ما دوّنته";
    FromFile: "A file", "ملف";
    FromList: "The public list", "القائمة العامة";
    ForAuthors: "For whoever writes plugins", "لمن يكتب الإضافات";
    ForAuthorsHint: "LANlah can follow a folder and start the plugin in it again as soon as something changes there.",
        "يستطيع LANlah متابعة مجلد وإعادة تشغيل الإضافة التي فيه كلما تغيّر شيء.";
    FollowFolder: "Follow a folder", "متابعة مجلد";
    HowToWrite: "How to write one", "كيف تكتب إضافة";
    OtherPrograms: "Other programs", "البرامج الأخرى";
    LetProgramsIn: "Let programs on this computer ask", "السماح لبرامج هذا الجهاز بالسؤال";
    LetProgramsInHint: "Scripts, bots, a keyboard with buttons, or the command line. Each of them has to ask you once and only gets what you allow. Nobody gets in from outside.",
        "نصوص برمجية أو روبوتات أو لوحة أزرار أو سطر الأوامر. على كل منها أن يسألك مرة واحدة، ولا يحصل إلا على ما تسمح به. ولا يدخل أحد من الخارج.";
    ForgetProgram: "Send it away. It has to ask again.", "إخراجه، وعليه أن يسأل من جديد.";
    ProgramAsks: "{a} would like to use LANlah", "يطلب {a} استخدام LANlah";
    LetProgram: "Let it in", "السماح له";
    OnlyKnownPrograms: "Only let in what you have started yourself.", "لا تسمح إلا لما شغّلته بنفسك.";
    RemovePluginTitle: "Remove this plugin?", "إزالة هذه الإضافة؟";
    RemovePluginText: "Everything that it has kept is removed as well. Messages that it has sent stay.",
        "يُزال معها كل ما احتفظت به، أما الرسائل التي أرسلتها فتبقى.";
    CardOf: "This comes from the plugin {a}. Whoever has it sees more.", "هذه الرسالة من الإضافة {a}، ومن يملكها يرى المزيد.";
    ChangedByPlugin: "changed by a plugin", "غيّرتها إضافة";

    /// The icon next to the clock
    OpenLanlah: "Open LANlah", "فتح LANlah";
    QuitLanlah: "Quit LANlah", "إنهاء LANlah";
    HowYouAppear: "How you appear", "كيف تظهر للآخرين";
    StaysTitle: "LANlah is still running", "ما زال LANlah يعمل";
    StaysText: "Messages and calls still reach you. The icon next to the clock opens the window again.",
        "ما زالت الرسائل والمكالمات تصلك. الأيقونة بجانب الساعة تفتح النافذة من جديد.";
    StaysTextInBar: "Messages and calls still reach you. The icon in the menu bar opens the window again.",
        "ما زالت الرسائل والمكالمات تصلك. الأيقونة في شريط القوائم تفتح النافذة من جديد.";
    StaysTextWithoutIcon: "Messages and calls still reach you. Start LANlah again to see its window.",
        "ما زالت الرسائل والمكالمات تصلك. شغّل LANlah من جديد لرؤية نافذته.";

    /// Notices
    PageNotices: "Notifications", "الإشعارات";
    VoiceBegan: "In the voice: {a}", "في المحادثة الصوتية: {a}";
    InterestPersonal: "What is meant for me", "ما يخصني";
    InterestPersonalHint: "Answers to you, votes, and messages with your name in them",
        "الردود عليك والتصويتات والرسائل التي فيها اسمك";
    NoticesHint: "They come from your system, and only while LANlah is not in front. In “Do not disturb”, there are none.",
        "تأتي من نظامك، وفقط عندما لا يكون LANlah في المقدمة. ولا يظهر شيء منها في وضع «عدم الإزعاج».";
    NoticeMessagesHint: "Every conversation can have a choice of its own, in its details",
        "لكل محادثة خيارها الخاص، تجده في تفاصيلها";
    NoticeWording: "What they show", "ما يظهر فيها";
    WordingEverything: "Name and text", "الاسم والنص";
    WordingSender: "Name", "الاسم";
    WordingNothing: "Neither", "لا هذا ولا ذاك";
    NoticeCalls: "Calls", "المكالمات";
    NoticeCallsHint: "You can answer or decline right there", "يمكنك الرد أو الرفض من الإشعار نفسه";
    NoticeVoices: "Voices in groups", "المحادثات الصوتية في المجموعات";
    NoticeVoicesHint: "When somebody is the first one there", "عندما يدخلها أول شخص";
    NoticeOthers: "Everything else", "ما عدا ذلك";
    NoticeOthersHint: "Files that were saved or asked for, votes that are over, and trouble",
        "ملفات حُفظت أو طُلبت، وتصويتات انتهت، ومشكلات";
    NoticeSound: "With a sound", "مع صوت";
    NoticeSoundHint: "The one that your system uses for messages. Calls always ring.",
        "الصوت الذي يستخدمه نظامك للرسائل. والمكالمات ترن دائمًا.";
    NoticeTrialTitle: "See one", "مشاهدة إشعار";
    NoticeTrialHint: "If nothing shows up, look into the settings of your system.",
        "إن لم يظهر شيء، فراجع إعدادات نظامك.";
    ShowNotice: "Show", "إظهار";
    NoticeTrial: "This is what it looks like when something arrives.", "هكذا يبدو الأمر عندما يصلك شيء.";

    /// Keys
    PageKeys: "Keys", "المفاتيح";
    KeysEverywhere: "Whatever is in front", "أيًّا كان ما في المقدمة";
    KeysEverywhereHint: "They work during a game as well, and the game still notices them. LANlah asks the system about these keys only, and never looks at any other.",
        "تعمل أثناء اللعب أيضًا، وتستجيب لها اللعبة كذلك. لا يسأل LANlah النظام إلا عن هذه المفاتيح، ولا ينظر إلى غيرها أبدًا.";
    KeysAskingHint: "Here, only the desktop may listen to keys. It asks you which ones you want to use.",
        "هنا لا يحق إلا لسطح المكتب الاستماع إلى المفاتيح، وسيسألك أيها تريد استخدامه.";
    KeysAsk: "Let the desktop listen to them", "السماح لسطح المكتب بالاستماع إليها";
    KeysHereHint: "This desktop does not let anybody listen to keys while something else is in front.",
        "لا يسمح سطح المكتب هذا لأحد بالاستماع إلى المفاتيح عندما يكون شيء آخر في المقدمة.";
    KeysElsewhere: "Others are chosen in the settings of the desktop, among its shortcuts.",
        "تُختار غيرها في إعدادات سطح المكتب، ضمن اختصاراته.";
    ChooseKeys: "Choose…", "اختر…";
    KeysTaken: "These are the keys to talk. Choose others.", "هذه مفاتيح التحدث، فاختر غيرها.";
    KeyTalk: "Talk while it is held", "التحدث ما دام مضغوطًا";
    KeyMute: "Microphone off and on", "إيقاف الميكروفون وتشغيله";
    KeyDeafen: "Hear nobody, and everybody again", "عدم سماع أحد، ثم سماع الجميع";
    KeyNoise: "Remove the noise around you, and keep it again", "إزالة الضجيج من حولك، ثم إبقاؤه";
    KeyAnswer: "Answer a call", "الرد على مكالمة";
    KeyLeave: "Hang up", "إنهاء المكالمة";
    KeyLeaveHint: "Declines a call, or leaves the voice", "رفض مكالمة أو مغادرة المحادثة الصوتية";
    KeysInWindow: "In the window", "في النافذة";
    KeysInWindowHint: "Everything can be done without a mouse", "يمكن فعل كل شيء دون فأرة";
    KeyNext: "The next thing, or the one before", "التالي أو السابق";
    KeyAround: "Whatever is next in that direction", "ما يليه في ذلك الاتجاه";
    KeyPress: "Press it, or open its menu", "الضغط عليه أو فتح قائمته";
    KeyMenu: "Its menu", "قائمته";
    KeyBack: "Back, and back to writing", "الرجوع، ثم إلى الكتابة";
    KeyNeighbour: "The conversation above or below", "المحادثة السابقة أو التالية";
    KeyCorrect: "Correct what you have just written", "تصحيح آخر ما كتبته";
    KeySize: "Everything larger, smaller or as usual", "تكبير كل شيء أو تصغيره أو إعادته";

    /// The desktop
    PageDesktop: "Desktop", "سطح المكتب";
    WindowTitle: "Window", "النافذة";
    WhenClosed: "When it is closed", "عند إغلاقها";
    WhenClosedHint: "Messages, calls, voices and files can go on without it",
        "يمكن أن تستمر الرسائل والمكالمات والأصوات والملفات من دونها";
    GoesOn: "Go on", "الاستمرار";
    QuitsToo: "Quit", "الإنهاء";
    IconAtClock: "Icon next to the clock", "أيقونة بجانب الساعة";
    IconInBar: "Icon in the menu bar", "أيقونة في شريط القوائم";
    IconHint: "Lights up when something is new, swings while you are in a voice, and has a menu for everything that needs no window",
        "تضيء عند وصول جديد، وتتموّج أثناء المحادثة الصوتية، وفيها قائمة بكل ما لا يحتاج إلى نافذة";
    IconHasNoPlace: "This desktop has no place for it. On GNOME, the extension AppIndicator makes one.",
        "لا مكان لها في سطح المكتب هذا. في GNOME توفره إضافة AppIndicator.";
    StartTitle: "Start", "البدء";
    Autostart: "Start together with the computer", "البدء مع تشغيل الجهاز";
    AutostartHint: "Then nothing is missed because nobody has thought of opening LANlah",
        "حتى لا يفوتك شيء لأنك نسيت فتح LANlah";
    StartHidden: "Without the window", "دون النافذة";
    StartHiddenHint: "Only the icon is there at first", "تظهر الأيقونة وحدها في البداية";
    AutostartFailed: "The system does not allow LANlah to start by itself",
        "لا يسمح النظام لـ LANlah بأن يبدأ من تلقاء نفسه";

    /// Home
    OnTheLineNow: "on the line right now", "على الخط الآن";
    NobodyNearby: "Nobody else is on the line yet", "لا أحد غيرك على الخط بعد";
    NobodyNearbyHint: "Whoever opens LANlah on one of your networks shows up here.",
        "كل من يفتح LANlah على إحدى شبكاتك يظهر هنا.";
    NotNow: "Not on the line", "ليسوا على الخط";

    /// Sidebar
    Search: "Search", "بحث";
    Nearby: "Nearby", "بالقرب منك";
    NewGroup: "New group", "مجموعة جديدة";
    AddByAddress: "Add by address", "إضافة بالعنوان";
    Settings: "Settings", "الإعدادات";
    You: "You", "أنت";

    /// Availability
    Online: "On the line", "على الخط";
    Idle: "Stepped away", "ابتعد قليلًا";
    Busy: "Do not disturb", "عدم الإزعاج";
    Hidden: "Invisible", "غير مرئي";
    Offline: "Off the line", "خارج الخط";
    LastSeen: "Last here", "آخر ظهور";

    /// Conversation
    WriteTo: "Write to", "اكتب إلى";
    EmptyChat: "Nothing here yet. Say hello!", "لا شيء هنا بعد، ألقِ التحية!";
    NotMember: "You are no longer in this group", "لم تعد عضوًا في هذه المجموعة";
    MessageDeleted: "Message deleted", "حُذفت الرسالة";
    MessageMissing: "The original message is not here", "الرسالة الأصلية غير موجودة";
    BlockedMessage: "Message from somebody you blocked", "رسالة من شخص حظرته";
    Edited: "edited", "معدّلة";
    NewThings: "New", "جديد";
    NewSince: "{a} since {b}", "{a} منذ {b}";
    CatchingUp: "Catching up: {a} of {b}", "جارٍ جلب ما فاتك: {a} من {b}";
    CatchingUpFrom: "from {a}", "من {a}";
    CatchingUpShort: "Catching up, {a}", "جلب ما فاتك، {a}";
    JumpToLatest: "Jump to latest", "إلى الأحدث";
    WillBeDelivered: "Arrives when they are back on the line",
        "تصل عند العودة إلى الخط";
    ReplyingTo: "Replying to", "رد على";
    EditingMessage: "Editing message", "تعديل الرسالة";

    /// Files
    Attach: "Send files", "إرسال ملفات";
    AttachFiles: "Files", "ملفات";
    AttachFolder: "A whole folder", "مجلد كامل";
    LetGo: "Let go to send it to {a}", "أفلت لإرساله إلى {a}";
    WaitsForFiles: "Goes out as soon as its files are ready", "تُرسل حالما تجهز ملفاتها";
    OnceFor: "Large files are sent once, to whoever is here: {a}",
        "تُرسل الملفات الكبيرة مرة واحدة إلى من هم على الخط: {a}";
    OnceAway: "Large files are sent once, to whoever is here, and nobody is. The others have to ask you for it later.",
        "تُرسل الملفات الكبيرة مرة واحدة إلى من هم على الخط، ولا أحد الآن. على الآخرين طلبه منك لاحقًا.";
    OnceAwayDirect: "Large files are sent once, and {a} is not here. You will be asked for it later.",
        "تُرسل الملفات الكبيرة مرة واحدة، و{a} ليس على الخط. سيُطلب منك لاحقًا.";
    Download: "Download", "تنزيل";
    ShowInFolder: "Show in its folder", "إظهاره في مجلده";
    SaveAs: "Save as…", "حفظ باسم…";
    RemoveFile: "Remove from the disk", "إزالته من القرص";
    Pause: "Pause", "إيقاف مؤقت";
    GoOn: "Go on", "متابعة";
    LookInside: "Look inside", "تصفح المحتوى";
    PickMore: "Choose more", "اختيار المزيد";
    RestNotPicked: "you did not choose the rest", "لم تختر الباقي";
    SearchInside: "Search in it", "ابحث فيه";
    AllInside: "Everything", "الكل";
    AllFound: "Everything that was found", "كل ما عُثر عليه";
    AreHere: "{a} of them here", "{a} منها هنا";
    PickHint: "Nothing chosen yet", "لم تختر شيئًا بعد";
    NothingInside: "There is nothing in it", "لا شيء بداخله";
    AskingInside: "Finding out what is in it", "جارٍ معرفة محتواه";
    NobodyKnowsInside: "Nobody who has it is on the line. As soon as somebody is, you see here what is in it.",
        "لا أحد ممن لديهم هذا المجلد على الخط. سترى محتواه هنا حالما يكون أحدهم على الخط.";
    CopyFingerprint: "Copy the fingerprint", "نسخ البصمة";
    TryAgain: "Try again", "إعادة المحاولة";
    AskForIt: "Ask {a} for it", "اطلبه من {a}";
    AskAgain: "Ask again", "اطلبه مجددًا";
    FileMissed: "You were not here when this was sent, so it cannot be downloaded.",
        "لم تكن على الخط عند إرساله، لذلك لا يمكن تنزيله.";
    FileAsked: "You have asked {a} for it", "طلبته من {a}";
    FileNotAgain: "{a} does not want to send it again", "لا يريد {a} إرساله مجددًا";
    FileWaits: "Comes as soon as somebody who has it is on the line", "يصل حالما يكون من يملكه على الخط";
    FileWaitsFor: "Comes as soon as {a} is on the line", "يصل حالما يكون {a} على الخط";
    FilePaused: "Paused at {a} of {b}", "متوقف عند {a} من {b}";
    Of: "{a} of {b}", "{a} من {b}";
    TimeLeft: "{a} left", "بقي {a}";
    NoFiles: "Files can only be seen with a newer version of LANlah. Still without it: {a}",
        "لا تُرى الملفات إلا بإصدار أحدث من LANlah، ولا يزال من دونه: {a}";
    Details: "Details", "التفاصيل";
    HideDetails: "Close the details", "إغلاق التفاصيل";
    DetailsTitle: "Open the details of every file", "فتح تفاصيل كل ملف";
    DetailsHint: "Who has which parts, what moves at the moment, and how fast. The small arrow next to a file opens and closes them as well.",
        "من لديه أي الأجزاء، وما ينتقل الآن، وبأي سرعة. والسهم الصغير بجانب الملف يفتحها ويغلقها أيضًا.";
    FileParts: "Parts", "الأجزاء";
    Each: "{a} each", "كل جزء {a}";
    PartsMoving: "On their way", "في الطريق الآن";
    PartsHint: "The whole file as a line: solid where parts are there, and coloured where they move right now",
        "الملف كله في خط: يكون صلبًا حيث وصلت الأجزاء، وملونًا حيث تنتقل الآن";
    FileReceived: "Received", "ما وصلك";
    FileSent: "Sent", "ما أرسلته";
    Copies: "{a} copies", "{a} نسخة";
    FileTook: "Time, and speed on average", "المدة ومتوسط السرعة";
    FileHash: "Fingerprint (BLAKE3)", "البصمة (BLAKE3)";
    CopyHash: "Copy all of it", "نسخها كاملة";
    FromThem: "What has come from them", "ما وصل من هذا الشخص";
    ToThem: "What has gone to them", "ما أُرسل إلى هذا الشخص";
    AlmostThere: "It has arrived, and the system is checking it", "وصل، والنظام يتحقق منه الآن";
    FileGone: "It is not here any more", "لم يعد موجودًا هنا";
    OriginalGone: "The original is not where it was, so nobody can get it", "لم يعد الأصل في مكانه، فلا يستطيع أحد الحصول عليه";
    OriginalChanged: "It has changed since it was sent, so nobody can get it", "تغيّر منذ إرساله، فلا يستطيع أحد الحصول عليه";
    DiskFull: "There is not enough space on the disk", "لا توجد مساحة كافية على القرص";
    DiskLimit: "This disk cannot have files that are so large", "لا يدعم هذا القرص ملفات بهذا الحجم";
    DiskBroken: "The disk does not want to", "تعذر استخدام القرص";
    FolderTooMuch: "There is too much in this folder", "محتوى هذا المجلد أكبر من أن يُرسل";
    GotIt: "Got it: {a}", "وصل إلى: {a}";
    CanGetIt: "Can still get it: {a}", "ما زال متاحًا لـ: {a}";
    NobodyGotIt: "Nobody was here to get it", "لم يكن أحد على الخط ليستلمه";
    AsksForIt: "{a} asks for it", "يطلبه {a}";
    SendIt: "Send it", "أرسله";
    DoNotSendIt: "No", "لا";
    FileWanted: "{a} has missed {b} and asks for it", "فات {a} استلام {b} ويطلبه منك";
    FileGiven: "{a} sends {b} to you", "يرسل إليك {a} ما طلبته: {b}";
    FileRefused: "{a} does not want to send {b} again", "لا يريد {a} إرسال {b} مجددًا";
    FileSaved: "Saved as {a}", "حُفظ باسم {a}";
    PastedPicture: "Picture", "صورة";
    CopyPicture: "Copy the picture", "نسخ الصورة";
    CannotCopy: "That could not be copied", "تعذر نسخ ذلك";
    PictureBefore: "The one before", "السابقة";
    PictureAfter: "The next one", "التالية";
    OpenProgramTitle: "Open this program?", "فتح هذا البرنامج؟";
    OpenProgramText: "It comes from somebody else and can do anything on this computer. Only open it if you were expecting it.",
        "وصلك من شخص آخر ويستطيع فعل أي شيء على هذا الجهاز. لا تفتحه إلا إذا كنت تنتظره.";
    FetchAnywayTitle: "Download it anyway?", "تنزيله على أي حال؟";
    FetchAnywayText: "Large files already take {a} of the {b} you have given them.",
        "تشغل الملفات الكبيرة {a} من أصل {b} خصصتها لها.";

    /// Formats
    Formatting: "Formatting", "التنسيق";
    Bold: "Bold", "عريض";
    Italic: "Italic", "مائل";
    Struck: "Struck through", "مشطوب";
    LinkTo: "Link", "رابط";
    Title: "Title", "عنوان";
    Bullets: "List", "قائمة";
    Numbers: "Numbered list", "قائمة مرقّمة";
    Tasks: "Tasks", "مهام";
    Quote: "Quote", "اقتباس";
    Code: "Code", "شيفرة";
    CodeBlock: "Block of code", "كتلة شيفرة";
    Table: "Table", "جدول";
    Column: "Column", "عمود";
    Rule: "Dividing line", "خط فاصل";
    MoreRoom: "More room to write", "مساحة أكبر للكتابة";
    LessRoom: "Back to the conversation", "العودة إلى المحادثة";
    Preview: "This is how others will see it", "هكذا سيراها الآخرون";

    BeginningDirect: "This is the beginning of your conversation with {a}.",
        "هذه بداية محادثتك مع {a}.";
    BeginningGroup: "This is the beginning of {a}.", "هذه بداية {a}.";
    Forgotten: "What was written before is not kept any more.", "ما كُتب قبل ذلك لم يعد محفوظًا.";
    YouBlocked: "You have blocked this person", "لقد حظرت هذا الشخص";
    IsWriting: "{a} is writing…", "{a} يكتب…";
    TwoWriting: "{a} and {b} are writing…", "{a} و{b} يكتبان…";
    ManyWriting: "Several people are writing…", "عدة أشخاص يكتبون…";
    Writing: "writing…", "يكتب…";
    SeenBy: "Seen by {a}", "شاهدها {a}";

    /// Voices
    Call: "Call", "اتصال";
    TalkWithGroup: "Talk with everybody", "تحدث مع الجميع";
    JoinVoice: "Join", "انضم";
    Calling: "Calling…", "جارٍ الاتصال…";
    IsCalling: "is calling you", "يتصل بك";
    AnswerCall: "Answer", "أجب";
    DeclineCall: "Decline", "رفض";
    HangUp: "Hang up", "إنهاء المكالمة";
    LeaveVoice: "Leave the voice", "مغادرة المحادثة الصوتية";
    MicrophoneOff: "Turn the microphone off", "إغلاق الميكروفون";
    MicrophoneOn: "Turn the microphone on", "فتح الميكروفون";
    RemoveNoise: "Remove the noise around you", "إزالة الضجيج من حولك";
    KeepNoise: "Let others hear the noise around you", "دع الآخرين يسمعون الضجيج من حولك";
    HearNobody: "Stop hearing everybody", "إيقاف سماع الجميع";
    HearEverybody: "Hear everybody again", "سماع الجميع من جديد";
    LostTheLine: "Lost the line…", "انقطع الخط…";
    CallDeclined: "{a} cannot talk right now", "لا يستطيع {a} التحدث الآن";
    NoAnswer: "{a} did not answer", "لم يُجب {a}";
    NoVoice: "{a} needs a newer version of LANlah to talk",
        "يحتاج {a} إلى إصدار أحدث من LANlah للتحدث";
    VolumeOf: "Volume", "مستوى الصوت";
    SilenceSomebody: "Do not hear this voice", "عدم سماع هذا الصوت";
    HearSomebody: "Hear this voice again", "سماع هذا الصوت من جديد";
    TalkedByYou: "You called and talked for {b}", "اتصلت وتحدثتما مدة {b}";
    Talked: "{a} called and you talked for {b}", "اتصل {a} وتحدثتما مدة {b}";
    UnansweredByYou: "You called, but nobody answered", "اتصلت ولم يُجب أحد";
    MissedCall: "Missed call from {a}", "مكالمة فائتة من {a}";
    MicrophoneTrouble: "The microphone does not work", "الميكروفون لا يعمل";
    SpeakersTrouble: "The speakers do not work", "السماعات لا تعمل";

    /// Shows
    Watch: "Watch", "شاهد";
    StopWatching: "Stop watching", "إيقاف المشاهدة";
    WhatToShow: "What do you want to show?", "ماذا تريد أن تعرض؟";
    ShowSomething: "Show a screen or a window", "اعرض شاشة أو نافذة";
    ShowSomethingElse: "Show something else or change how", "غيّر ما تعرضه أو جودته";
    ScreenNumber: "Screen {a}", "الشاشة {a}";
    NothingToShow: "Looking for screens and windows", "جارٍ البحث عن الشاشات والنوافذ";
    ShowingNeedsMore: "Showing something needs macOS 14 or newer", "العرض يتطلب macOS 14 أو أحدث";
    ChooseThere: "Choose a screen or a window", "اختيار شاشة أو نافذة";
    StopShowing: "Stop showing", "إيقاف العرض";
    ShowsScreen: "Shows a screen", "يعرض شاشته";
    ShowsWindow: "Shows a window", "يعرض نافذة";
    NobodyWatches: "Nobody watches yet", "لا أحد يشاهد بعد";
    FillScreen: "Fill the screen", "ملء الشاشة";
    LeaveFullScreen: "Back to the window", "العودة إلى النافذة";
    ShowNumbers: "How well it arrives", "جودة الوصول";
    DetachShow: "In a window of its own", "في نافذة مستقلة";
    AttachShow: "Bring it back", "إعادته إلى مكانه";
    StayOnTop: "Keep it in front", "إبقاؤه في المقدمة";
    NotOnTop: "Do not keep it in front", "عدم إبقائه في المقدمة";
    HearShow: "Hear it", "سماع العرض";
    SilenceShow: "Do not hear it", "كتم صوت العرض";
    VolumeOfShow: "Volume of what is shown", "مستوى صوت العرض";
    ShowIsSilent: "Others see it, but they cannot hear it", "يرى الآخرون العرض لكنهم لا يسمعونه";
    PerSecond: "{a} per second", "{a} في الثانية";
    ShowFailed: "This cannot be shown any more", "لم يعد عرض هذا ممكنًا";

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
    ProposedByYou: "You have proposed a rule", "اقترحت قاعدة";
    Suggests: "{a} proposes", "يقترح {a}";
    SuggestedByYou: "You propose", "تقترح";
    VoteBegan: "A vote has begun", "بدأ تصويت";
    RuleKeep: "Keep messages {a}", "الاحتفاظ بالرسائل {a}";
    RuleRoom: "Give files {a} on every computer", "تخصيص {a} للملفات على كل جهاز";
    RuleLarge: "Send files from {a} on only once", "إرسال الملفات من {a} فأكثر مرة واحدة فقط";
    For: "for {a}", "لمدة {a}";
    ForEver: "for ever", "دائمًا";
    Agree: "Agree", "أوافق";
    Disagree: "Disagree", "لا أوافق";
    AgreeOf: "{a} of {b} agree", "وافق {a} من {b}";
    Until: "until {a}", "حتى {a}";
    RuleAccepted: "Accepted, {a} of {b} agree", "قُبلت بموافقة {a} من {b}";
    RuleRejected: "Rejected, {a} of {b} disagree", "رُفضت، لم يوافق {a} من {b}";
    RuleExpired: "Nothing changes, too few have voted in time", "لا يتغير شيء، لم يصوّت عدد كافٍ في الوقت المحدد";
    GroupAccepted: "{a} has agreed: {b}", "اتفقت مجموعة {a}: {b}";
    GroupRejected: "{a} has rejected: {b}", "رفضت مجموعة {a}: {b}";

    /// How a conversation is kept
    KeepMessages: "Keep messages", "الاحتفاظ بالرسائل";
    AsInSettings: "As in the settings", "كما في الإعدادات";
    AsUsual: "As usual", "كالمعتاد";
    ProposeRule: "Propose a rule…", "اقتراح قاعدة…";
    VoteOn: "Vote on {a}", "التصويت على {a}";
    ProposeTitle: "How long does the group keep messages?", "كم تحتفظ المجموعة بالرسائل؟";
    ProposeHint: "More than half of you have to agree within three days. Everybody can still keep them longer or shorter on their own computer.",
        "يجب أن يوافق أكثر من نصفكم خلال ثلاثة أيام. ويستطيع كل عضو الاحتفاظ بها مدة أطول أو أقصر على جهازه.";
    Propose: "Propose", "اقترح";
    ProposeRoom: "Propose another limit…", "اقتراح حد آخر…";
    ProposeRoomTitle: "How much room do files get?", "كم مساحة تُخصص للملفات؟";
    ProposeRoomHint: "Beyond that, the files that nobody has looked at for the longest time disappear from everybody's computer. More than half of you have to agree within three days. Everybody can still give them less.",
        "عند تجاوزها تختفي من أجهزة الجميع الملفات التي لم تُفتح منذ أطول مدة. يجب أن يوافق أكثر من نصفكم خلال ثلاثة أيام. ويستطيع كل عضو تخصيص مساحة أقل.";
    ProposeLarge: "Propose what is large…", "اقتراح ما يُعد كبيرًا…";
    ProposeLargeTitle: "Which files are sent only once?", "أي الملفات تُرسل مرة واحدة فقط؟";
    ProposeLargeHint: "Files from this size on only go to whoever is on the line. The others have to ask for them. More than half of you have to agree within three days.",
        "الملفات من هذا الحجم فأكثر تصل فقط إلى من هم على الخط، وعلى الآخرين طلبها. يجب أن يوافق أكثر من نصفكم خلال ثلاثة أيام.";
    EarlierVersions: "What it said before", "ما كُتب سابقًا";
    OriginTitle: "Where it comes from", "من أين جاءت";
    OriginNumber: "of {a} in this conversation", "من {a} في هذه المحادثة";
    OriginGenuine: "Signed by {a}. Nobody has changed anything since.",
        "وقّعها {a}، ولم يغيّر أحد فيها شيئًا منذ ذلك الحين.";
    OriginForged: "The signature does not fit. {a} has not written it like that.",
        "التوقيع غير مطابق، فلم يكتبها {a} بهذا الشكل.";
    OriginDeleted: "It was deleted, so there is nothing left that could be checked.",
        "حُذفت، فلم يبقَ منها ما يمكن التحقق منه.";
    WrittenAt: "Written", "كُتبت";
    ArrivedAt: "Arrived", "وصلت";
    AtOnce: "at once", "فورًا";
    Later: "{a} later", "بعد {a}";
    HandedOverBy: "Handed over by", "سلّمها";
    OwnNumber: "Number among theirs", "ترتيبها بين ما كتبه صاحبها";
    EntriesSince: "Entries since then", "المدخلات منذ ذلك الحين";
    SizeOnTheWay: "Size on the way", "حجمها أثناء النقل";
    BuildsOn: "Builds on", "تستند إلى";
    NotHereAnyMore: "Not here any more", "لم تعد هنا";
    OnlyAChange: "changed something", "غيّر شيئًا";
    Fingerprint: "Fingerprint (BLAKE3)", "البصمة (BLAKE3)";
    Signature: "Signature (Ed25519)", "التوقيع (Ed25519)";
    Takes: "What LANlah takes at the moment", "ما يستهلكه LANlah الآن";
    TakesHint: "Measured by the system, once per second while you look at it",
        "بقياس النظام، مرة كل ثانية ما دمت تنظر إليه";
    TakesProcessor: "Processor", "المعالج";
    TakesMemory: "Memory", "الذاكرة";
    RunningFor: "Running for", "يعمل منذ";
    ShowDetails: "Everything about this show", "كل شيء عن هذا العرض";
    TheProcessor: "the processor ({a})", "المعالج ({a})";
    PictureViewers: "Viewers", "المشاهدون";
    PictureFormat: "Format", "الصيغة";
    EncodedBy: "Encoded by", "يرمّزه";
    DecodedBy: "Decoded by", "يفك ترميزه";
    PictureSize: "Size of the pictures", "حجم الصور";
    PictureRate: "Pictures per second", "الصور في الثانية";
    PictureSpeed: "Speed", "السرعة";
    EncodingTime: "Encoding a picture takes", "ترميز الصورة يستغرق";
    DecodingTime: "Decoding a picture takes", "فك ترميز الصورة يستغرق";
    OnTheWay: "On the way", "في الطريق";
    LateBy: "Later than the fastest one", "التأخر عن أسرع صورة";
    PicturesHeld: "Held back, so that nothing stands still", "مؤجل كي لا يتوقف شيء";
    StyleWish: "{a} recommends: {b}", "اقتراح {a}: {b}";
    SoundWaits: "The sound waits for the pictures", "انتظار الصوت للصور";
    Behind: "Behind altogether", "التأخر الإجمالي";
    LeftOut: "Left out, because there is no room for all", "صور متروكة لضيق السعة";
    NewStarts: "New starts", "بدايات جديدة";
    Repairs: "Repairs with an older picture", "إصلاحات بصورة أقدم";
    LayerGood: "For everybody with enough room", "لمن لديه سعة كافية";
    LayerLight: "For everybody else", "لمن عداهم";
    PassingOn: "How it gets to everybody", "كيف يصل إلى الجميع";
    PassingToHint: "The share of what you send that goes to them", "حصته مما ترسله";
    PassingOnHint: "The share of the pictures that goes through their hands", "حصة الصور التي تمر عبره";
    PassingFrom: "Where it comes from", "من أين يصل";
    PassingFromHint: "The share of the pictures that comes from them", "حصة الصور التي تصل منه";
    HandsOn: "Hands on {a}", "يمرّر {a}";
    GetsFromOthers: "gets it from the others", "يصله من الآخرين";
    DoesWithout: "Has no room for {a} of the pictures", "لا يتسع اتصاله لـ {a} من الصور";
    SeesLater: "Sees everything {a} later", "يصله كل شيء متأخرًا {a}";
    OthersSend: "The others send", "يرسل الآخرون";
    YouHandOn: "You hand on", "تمرّر أنت";
    YourLine: "Your connection can send", "يستطيع اتصالك إرسال";
    VotesTitle: "Who has voted, and when", "من صوّت، ومتى";
    VoteAgrees: "agrees", "موافق";
    VoteDisagrees: "disagrees", "غير موافق";
    HasNotVoted: "has not voted", "لم يصوّت";
    VotesNeeded: "Have to agree", "يجب أن يوافق";
    VoteEnds: "Ends", "ينتهي";
    GiversTitle: "What comes from whom", "ماذا يأتي وممن";
    GiversDone: "Everything is here.", "كل شيء هنا.";
    Everything: "Show everything technical right away", "إظهار كل التفاصيل التقنية مباشرة";
    EverythingHint: "Numbers, fingerprints, formats and speeds, wherever there are any. Otherwise, they are one press away.",
        "الأرقام والبصمات والصيغ والسرعات أينما وُجدت. وإلا فهي على بُعد ضغطة واحدة.";
    Chain: "Chain", "السلسلة";
    ChainLength: "length of the chain", "طول السلسلة";
    ChainWhole: "It is unbroken. Everybody signs what they write and names what was there before, so nobody can change, remove or slip in anything without the others noticing.",
        "متصلة بلا انقطاع. كلٌّ يوقّع ما يكتبه ويذكر ما سبقه، فلا يستطيع أحد تغيير شيء أو حذفه أو دسّه دون أن يلاحظ الآخرون.";
    ChainPartly: "Everything is signed. What was written with versions before 0.4 does not name what was there before it, so only what came later is woven together.",
        "كل شيء موقّع. لكن ما كُتب بإصدارات قبل 0.4 لا يذكر ما سبقه، فلا يترابط إلا ما كُتب بعد ذلك.";
    ChainWaits: "Others have seen something that has not arrived here yet. It comes as soon as somebody who has it is on the line.",
        "رأى آخرون شيئًا لم يصل إلى هنا بعد، وسيصل عندما يكون من يملكه على الخط.";
    ChainSplit: "{a} has signed two different things as number {b}. Either they use the same identity on two computers, or they have told people different things.",
        "وقّع {a} شيئين مختلفين بالرقم {b}. إما أنه يستخدم الهوية نفسها على جهازين، أو أنه أخبر الناس بأشياء مختلفة.";
    ChainBackdated: "Number {b} by {a} claims to be older than what it names. Perhaps their clock was wrong.",
        "يدّعي القيد رقم {b} من {a} أنه أقدم مما يذكره، وربما كانت ساعته خاطئة.";
    ChainDoubt: "Something in {a} does not fit together. Its chain says what.",
        "شيء ما في {a} غير متوافق، والتفاصيل في سلسلته.";
    ChainHere: "On this computer", "على هذا الجهاز";
    ChainGone: "Deleted, or too old to be kept", "حُذف أو تجاوز مدة الحفظ";
    ChainExpected: "On its way", "في الطريق";
    ChainUnlinked: "From versions before 0.4, without links", "من إصدارات قبل 0.4 دون روابط";
    OldestMessage: "Oldest message", "أقدم رسالة";
    RoomOnDisk: "Room on the disk", "المساحة على القرص";
    ChainCode: "Whoever has the same history has the same code", "من لديه السجل نفسه لديه الرمز نفسه";
    CheckAll: "Check everything", "افحص كل شيء";
    Checking: "Checking every signature…", "جارٍ فحص كل توقيع…";
    AuditWhole: "Checked all {a}: every signature and every link is right.",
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
    EditGroup: "Edit group", "تعديل المجموعة";
    ClearHistory: "Clear history", "مسح السجل";
    ClearHistoryHint: "Clears this chat on your device. Others keep theirs.",
        "تُمسح المحادثة من جهازك فقط وتبقى لدى الآخرين.";
    Mute: "Mute", "كتم";
    Unmute: "Unmute", "إلغاء الكتم";
    SendMessage: "Send message", "إرسال رسالة";
    Block: "Block", "حظر";
    Unblock: "Unblock", "إلغاء الحظر";
    BlockHint: "They cannot connect to you, and their messages in groups are hidden.",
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
    SeeConnections: "How the connections are doing", "حال الاتصالات";
    ThereAndBack: "There and back", "ذهابًا وإيابًا";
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
    HeldBack: "Held back", "تأخير";
    MadeUp: "Made up", "معوَّض";
    VoiceFormat: "Voice", "الصوت";
    VoiceForThem: "Your voice for them", "صوتك إليه";
    ShowForThem: "Sound of your show", "صوت عرضك";
    IsLighter: "lighter", "أخف";
    IsTwice: "sent twice", "يُرسل مرتين";
    VoiceHeldBack: "Voice held back", "تأخير الصوت";
    VoiceMadeUp: "Voice made up", "المعوَّض من الصوت";
    Encryption: "Encryption", "التشفير";
    TheirClock: "Clock", "الساعة";
    IsRight: "right", "صحيحة";
    IsAhead: "{a} ahead", "متقدمة بمقدار {a}";
    IsBehind: "{a} behind", "متأخرة بمقدار {a}";
    ConnectedFor: "Connected for", "مدة الاتصال";
    Now: "Now", "الآن";
    CopyNumbers: "Copy all numbers", "نسخ كل الأرقام";
    NothingMeasured: "Nothing has been measured yet", "لم يُقس شيء بعد";
    NobodyConnected: "Nobody else is connected", "لا أحد غيرك متصل";
    LinkGood: "Everything arrives in time.", "كل شيء يصل في وقته.";
    LinkFar: "The way is long, so answers come a little late.", "الطريق طويل، لذلك تتأخر الردود قليلًا.";
    LinkBusy: "Packets wait in a queue. One of the two connections is busy, for instance with a download.",
        "تنتظر الحزم في طابور. أحد الاتصالين مشغول، بتنزيل مثلًا.";
    LinkRestless: "The time varies a lot, as with a weak Wi-Fi. A cable helps, or less distance to the router.",
        "الزمن يتفاوت كثيرًا، كما مع شبكة لاسلكية ضعيفة. يفيد الكابل أو الاقتراب من الموجّه.";
    LinkLossy: "Packets get lost. On a Wi-Fi, a cable helps, or less distance to the router.",
        "تضيع حزم في الطريق. في الشبكة اللاسلكية يفيد الكابل أو الاقتراب من الموجّه.";
    LinkTooWeak: "This connection cannot carry your best sound, so a lighter one is sent.",
        "لا يتسع هذا الاتصال لأفضل صوت لديك، لذلك يُرسل صوت أخف.";
    EverybodyAffected: "It is the same with everybody, so it is probably your own connection.",
        "الحال نفسه مع الجميع، فالسبب غالبًا اتصالك أنت.";
    SomebodyAffected: "Only the connection to {a} has trouble, so yours is probably fine.",
        "المشكلة في الاتصال مع {a} فقط، فاتصالك سليم غالبًا.";

    /// Dialogs
    GroupNameHint: "Weekend gaming", "ألعاب نهاية الأسبوع";
    NobodyToAdd: "People you have met show up here", "يظهر هنا من التقيت بهم";
    Create: "Create", "إنشاء";
    Add: "Add", "إضافة";
    Save: "Save", "حفظ";
    Cancel: "Cancel", "إلغاء";
    Close: "Close", "إغلاق";
    Back: "Back", "رجوع";
    Remove: "Remove", "إزالة";
    AddressHint: "IP address or host name", "عنوان IP أو اسم الجهاز";
    AddressText: "For networks that do not find people on their own. Your friend's address is in their network settings.",
        "للشبكات التي لا تعثر على الأشخاص تلقائيًا. ستجد عنوان صديقك في إعدادات الشبكة لديه.";
    DeleteMessageTitle: "Delete this message?", "حذف هذه الرسالة؟";
    DeleteMessageText: "It disappears for everyone.", "ستختفي لدى الجميع.";
    LeaveGroupTitle: "Leave this group?", "مغادرة هذه المجموعة؟";
    LeaveGroupText: "You need an invitation to come back.", "ستحتاج إلى دعوة للعودة.";
    ClearHistoryTitle: "Clear this chat?", "مسح هذه المحادثة؟";
    BlockTitle: "Block this person?", "حظر هذا الشخص؟";
    ClearEverythingTitle: "Clear all conversations?", "مسح كل المحادثات؟";
    ForgetTitle: "Delete older messages?", "حذف الرسائل الأقدم؟";
    ForgetText: "Some messages here are older than that. They disappear from this computer, and others keep theirs.",
        "بعض الرسائل هنا أقدم من ذلك. ستختفي من هذا الجهاز وتبقى لدى الآخرين.";
    RemoveMemberTitle: "Remove this person from the group?", "إزالة هذا الشخص من المجموعة؟";
    RemoveMemberText: "They keep the messages they already have.", "يحتفظ بالرسائل التي وصلته.";

    /// Search
    NoResults: "Nothing found", "لا توجد نتائج";
    Messages: "Messages", "الرسائل";

    /// Settings
    PageProfile: "You", "أنت";
    PageAppearance: "Look", "المظهر";
    PageChat: "Chat", "الدردشة";
    PageVoice: "Voice", "الصوت";
    PageShow: "Showing", "العرض";
    PageGraphics: "Graphics", "الرسومات";
    PageNetwork: "Network", "الشبكة";
    PageStorage: "Storage", "التخزين";
    PageAbout: "About", "حول";

    /// How files are sent and kept
    SmallFiles: "Small files", "الملفات الصغيرة";
    SmallFilesHint: "Everybody in a conversation gets them, and can hand them on to those who come back later. LANlah keeps them by itself.",
        "تصل إلى كل من في المحادثة، ويستطيع كلٌّ منهم إيصالها إلى من يعود لاحقًا. يحتفظ بها LANlah من تلقاء نفسه.";
    FetchTitle: "What comes without asking", "ما يصل دون سؤال";
    FetchEverything: "Everything", "كل شيء";
    FetchPictures: "Pictures", "الصور";
    FetchNothing: "Nothing", "لا شيء";
    RoomTitle: "Room for them", "المساحة المخصصة لها";
    RoomHint: "When that is used up, whatever nobody has looked at for the longest time goes first, and pinned files go last. Groups can agree on a limit of their own.",
        "عند امتلائها يُحذف أولًا ما لم يُفتح منذ أطول مدة، وتبقى الملفات المثبتة إلى الأخير. وتستطيع المجموعات الاتفاق على حد خاص بها.";
    LargeFiles: "Large files", "الملفات الكبيرة";
    LargeFilesHint: "They are sent once, to whoever is on the line. Everybody else sees that there was something, and can ask for it.",
        "تُرسل مرة واحدة إلى من هم على الخط. يرى الآخرون أن شيئًا أُرسل، ويستطيعون طلبه.";
    LargeFrom: "From this size on", "ابتداءً من هذا الحجم";
    LargeFromHint: "Groups can agree on something else.", "تستطيع المجموعات الاتفاق على غير ذلك.";
    LargeRoomHint: "Beyond that, LANlah asks before it downloads another one.",
        "عند تجاوزها يسألك LANlah قبل تنزيل المزيد.";
    FetchLarge: "Download them without asking", "تنزيلها دون سؤال";
    FetchLargeHint: "As long as there is room for them", "ما دامت المساحة تتسع لها";
    GiveAgain: "Send them again without asking me", "إرسالها مجددًا دون سؤالي";
    GiveAgainHint: "Whoever has missed one of yours gets it as soon as they ask for it",
        "من فاته أحد ملفاتك يحصل عليه حالما يطلبه";
    Downloads: "Downloads", "التنزيلات";
    DownloadFolder: "Folder for downloads", "مجلد التنزيلات";
    ChangeFolder: "Change", "تغيير";
    UsualFolder: "Use the usual one", "استخدام المعتاد";
    ChoosePlace: "Ask every time where to save a file", "السؤال كل مرة عن مكان الحفظ";
    Speed: "Speed", "السرعة";
    SpeedHint: "Voices and screens always go first, so a limit is only for the sake of others who use the same network.",
        "الأصوات والشاشات لها الأولوية دائمًا، فالحد يفيد فقط من يشاركونك الشبكة نفسها.";
    UploadLimit: "Sending, in megabits per second", "الإرسال بالميغابت في الثانية";
    DownloadLimit: "Receiving, in megabits per second", "الاستقبال بالميغابت في الثانية";
    NoLimit: "No limit", "دون حد";
    RoomAtMost: "Room at most", "أقصى مساحة";
    OnceFrom: "Sent only once from", "تُرسل مرة واحدة ابتداءً من";
    FileSettings: "Change how files are kept", "تغيير طريقة حفظ الملفات";
    RemoveFiles: "Remove small files", "إزالة الملفات الصغيرة";
    RemoveFilesTitle: "Remove all small files?", "إزالة كل الملفات الصغيرة؟";
    RemoveFilesText: "They disappear from this computer. As long as somebody else has them, they can be downloaded again.",
        "تختفي من هذا الجهاز، ويمكن تنزيلها مجددًا ما دامت لدى شخص آخر.";

    /// How others see the own screen
    ShowFocus: "Good for", "الأنسب لـ";
    ShowFocusHint: "Automatic keeps every letter sharp, and changes over when everything moves, as in games",
        "الوضع التلقائي يُبقي كل حرف واضحًا، ويتحول عندما يتحرك كل شيء كما في الألعاب";
    FocusText: "Text", "النصوص";
    FocusMotion: "Movement", "الحركة";
    ShowHeight: "Height at most", "أقصى ارتفاع";
    ShowHeightHint: "Whoever watches gets no more than fits into their window", "لا يصل إلى المشاهد أكثر مما تتسع له نافذته";
    AsItIs: "As it is", "كما هو";
    ShowRate: "Pictures per second at most", "أقصى عدد صور في الثانية";
    ShowBitrate: "Megabits per second at most", "أقصى ميغابت في الثانية";
    ShowBitrateHint: "For each viewer. Less is used where the network has no room for more",
        "لكل مشاهد، ويُستخدم أقل من ذلك عندما لا تتسع الشبكة لأكثر";
    ShowEncodedBy: "Encoded by", "الترميز بواسطة";
    ShowEncodedByHint: "The processor makes smaller and sharper pictures. The graphics adapter leaves it free for everything else, such as games. Automatic uses the first for text and the second for movement",
        "يصنع المعالج صورًا أصغر حجمًا وأوضح، أما بطاقة الرسومات فتتركه متفرغًا لما عدا ذلك كالألعاب. الوضع التلقائي يختار الأول للنصوص والثانية للحركة";
    ShowStyle: "Quick or clear", "سريع أم واضح";
    ShowStyleHint: "While people talk, quick is best. Clear comes about a second later, but it is sharp and never stands still, even on a bad connection. Automatic notices whether anybody talks, and whoever watches can choose something else",
        "السريع أفضل أثناء الحديث. أما الواضح فيصل متأخرًا نحو ثانية، لكنه حاد ولا يتوقف حتى مع اتصال ضعيف. الوضع التلقائي ينتبه إلى وجود حديث، ويمكن لكل مشاهد أن يختار غيره";
    StyleQuick: "Quick", "سريع";
    StyleClear: "Clear", "واضح";
    ShowPointer: "Show the mouse pointer", "إظهار مؤشر الفأرة";
    ShowSound: "Let others hear it as well", "إسماع الآخرين صوته أيضًا";
    ShowSoundHint: "The whole computer, or only the window you show. Never the voices of others",
        "صوت الجهاز كله، أو صوت النافذة المعروضة فقط، دون أصوات الآخرين";
    ShowSoundBitrate: "Kilobits per second of the sound", "كيلوبت في الثانية للصوت";
    PauseUnseen: "Pause what you cannot see", "إيقاف ما لا تراه مؤقتًا";
    PauseUnseenHint: "While LANlah is minimised or behind another window, only the sound of what others show arrives. Switch it off if another program records this window",
        "عندما تكون نافذة LANlah مصغّرة أو خلف نافذة أخرى، لا يصلك مما يعرضه الآخرون سوى الصوت. أوقف هذا الخيار إذا كان برنامج آخر يسجّل هذه النافذة";
    HandOn: "Hand on what you watch", "تمرير ما تشاهده";
    HandOnHint: "When too many people watch the same show for one connection, everybody passes a part of it on to the others. Voices and your own show always go first",
        "عندما يشاهد العرض نفسه عدد أكبر مما يتحمله اتصال واحد، يمرّر كل مشاهد جزءًا منه إلى الآخرين. الأصوات وما تعرضه أنت لهما الأولوية دائمًا";
    WithSound: "With its sound", "مع الصوت";
    MicrophoneTitle: "Microphone", "الميكروفون";
    SpeakersTitle: "Speakers", "السماعات";
    UsualDevice: "The one the system uses", "الجهاز الذي يستخدمه النظام";
    DevicesLoading: "Looking for devices…", "جارٍ البحث عن الأجهزة…";
    NoDevices: "There is none", "لا يوجد";
    DeviceAway: "Not connected. Until it is back, the usual one is used.",
        "غير موصول، وإلى أن يعود يُستخدم الجهاز المعتاد.";
    TroubleMissing: "There is none", "لا يوجد جهاز";
    TroubleForbidden: "The system does not allow LANlah to use it",
        "لا يسمح النظام لـ LANlah باستخدامه";
    TroubleBusy: "Another application keeps it for itself", "تطبيق آخر يحتكره";
    TroubleBroken: "It does not work", "لا يعمل";
    HowLoudYouAre: "How loud you are", "قوة صوتك";
    HowLoudOthersAre: "How loud the others are", "قوة صوت الآخرين";
    TryMicrophone: "Try the microphone", "تجربة الميكروفون";
    TryMicrophoneHint: "Say something, and hear yourself a moment later.",
        "قل شيئًا واسمع نفسك بعد لحظة.";
    StartTrial: "Try it", "جرّب";
    StopTrial: "Stop", "توقف";
    WhenHeard: "When others hear you", "متى يسمعك الآخرون";
    WhenTalking: "When you talk", "عندما تتحدث";
    WhileHolding: "While you hold a key", "أثناء الضغط على مفتاح";
    Always: "Always", "دائمًا";
    RecogniseVoice: "Recognise your voice", "التعرف على صوتك";
    RecogniseVoiceHint: "Otherwise everything that is loud enough is sent.",
        "وإلا فسيُرسل كل ما كان عاليًا بما يكفي.";
    LoudEnough: "Loud enough", "الحد الأدنى";
    LoudEnoughHint: "Everything beyond the bead is sent.", "يُرسل كل ما يتجاوز الخرزة.";
    TalkKey: "The key", "المفتاح";
    TalkKeyHint: "It works while a game is in front, and the game notices it as well.",
        "يعمل أثناء اللعب، وتستجيب له اللعبة أيضًا.";
    TalkKeyHintAsked: "Your desktop listens to it. The page about keys says which one it is.",
        "سطح المكتب يستمع إليه، وتجده في صفحة المفاتيح.";
    TalkKeyHintHere: "It works while this window is in front.",
        "يعمل عندما تكون هذه النافذة في المقدمة.";
    PressAnyKey: "Press a key…", "اضغط مفتاحًا…";
    RemoveEcho: "Remove the echo", "إزالة الصدى";
    RemoveEchoHint: "Others do not hear themselves through your speakers.",
        "لا يسمع الآخرون أنفسهم من سماعاتك.";
    NoiseTitle: "Noise around you", "الضجيج من حولك";
    NoiseTitleHint: "Removing everything also removes music, and others hear you 40 ms later.",
        "إزالة كل شيء تحذف الموسيقى أيضًا، ويسمعك الآخرون متأخرًا بـ 40 مللي ثانية.";
    NoiseKept: "Leave it", "إبقاؤه";
    NoiseSteady: "Remove hum", "إزالة الأزيز";
    NoiseMost: "Remove most", "إزالة معظمه";
    NoiseEverything: "Remove everything", "إزالة كل شيء";
    NoiseEffort: "At the moment, this takes {a} of one processor core.",
        "يستهلك هذا الآن {a} من نواة واحدة في المعالج.";
    NoiseTooMuch: "This computer is too slow to remove everything, so most of it is removed.",
        "هذا الجهاز أبطأ من أن يزيل كل شيء، لذلك يُزال معظمه.";
    MachineUnusable: "It cannot be used: {a}. LANlah does the work by itself.",
        "لا يمكن استخدامه: {a}. يتولى LANlah العمل بنفسه.";
    MachineForbidden: "Its plugin is not allowed to work on your voice. You can change that on the page about plugins.",
        "لا يُسمح لإضافته بمعالجة صوتك. يمكنك تغيير ذلك في صفحة الإضافات.";
    MachineFailed: "It has stopped working, so LANlah does the work by itself.",
        "توقف عن العمل، لذلك يتولى LANlah العمل بنفسه.";
    MachineTooMuch: "This computer is too slow for it, so LANlah does the work by itself.",
        "هذا الجهاز أبطأ من أن يشغّله، لذلك يتولى LANlah العمل بنفسه.";
    EffectTitle: "Effect", "المؤثر";
    EffectHint: "Others hear you like this. Try it with the microphone.",
        "هكذا يسمعك الآخرون. جرّبه مع الميكروفون.";
    NoEffect: "None", "بلا مؤثر";
    SoundsTitle: "Sounds", "الأصوات";
    SoundsHint: "For calls, and for whoever comes and goes", "للمكالمات، ولمن يدخل أو يخرج";
    TakeKey: "Use {a}", "استخدام {a}";
    EvenVoice: "Even out your volume", "موازنة قوة صوتك";
    EvenVoiceHint: "Quiet words become louder and loud ones quieter.",
        "ترتفع الكلمات الخافتة وتنخفض العالية.";
    SoundQuality: "Quality", "الجودة";
    SoundQualityHint: "Kilobits per second at most, for everybody who hears you.",
        "كيلوبت في الثانية على الأكثر لكل من يسمعك.";
    AdaptVoice: "Automatic quality", "جودة تلقائية";
    AdaptVoiceHint: "Whoever has a weak connection gets a lighter voice, so that it arrives in time. Nothing changes for the others.",
        "من كان اتصاله ضعيفًا يصله صوت أخف ليصل في وقته. ولا يتغير شيء للبقية.";
    PacketLength: "Delay of a packet", "تأخير الحزمة";
    PacketLengthHint: "In milliseconds. Shorter packets arrive sooner and take a little more of the network.",
        "بالمللي ثانية. الحزم الأقصر تصل أسرع وتستهلك الشبكة أكثر قليلًا.";
    AutomaticBuffer: "Bridge gaps automatically", "تجاوز الانقطاعات تلقائيًا";
    AutomaticBufferHint: "Voices are held back only as long as the network makes it necessary.",
        "لا تتأخر الأصوات إلا بقدر ما تفرضه الشبكة.";
    LeastBuffer: "Hold back at least", "أقل مدة للتأخير";
    HowTheyArrive: "How everybody arrives", "كيف يصلك الجميع";
    AboutYou: "About you", "نبذة عنك";
    AboutYouHint: "Shown on your profile", "تظهر في ملفك الشخصي";
    YourId: "Your ID", "معرّفك";
    YourIdHint: "It proves it is really you. There is no password to forget.",
        "يثبت أنك أنت فعلًا، ولا توجد كلمة مرور لتنساها.";
    Theme: "Theme", "السمة";
    ThemeSystem: "System", "النظام";
    ThemeLight: "Light", "فاتح";
    ThemeDark: "Dark", "داكن";
    SheetColor: "Background", "الخلفية";
    Colours: "Colours", "الألوان";
    Fonts: "Fonts", "الخطوط";
    FontsUnusable: "These fonts cannot be used: {a}", "لا يمكن استخدام هذه الخطوط: {a}";
    SheetVerdigris: "Verdigris", "زنجار";
    SheetNight: "Night", "ليل";
    SheetUmber: "Umber", "تراب";
    SheetGraphite: "Graphite", "رصاص";
    WireColor: "Colour of the line", "لون الخط";
    WireCopper: "Copper", "نحاس";
    WireSilver: "Silver", "فضة";
    WireBrass: "Brass", "نحاس أصفر";
    WireCobalt: "Cobalt", "كوبالت";
    WireJade: "Jade", "يشم";
    WireRose: "Rose", "ورد";
    Motion: "Movement", "الحركة";
    MotionHint: "When off, everything arrives at once", "عند الإيقاف يصل كل شيء فورًا";
    Opening: "Opening", "الافتتاح";
    OpeningHint: "When LANlah starts, one line draws the window",
        "حين يبدأ LANlah يرسم خط واحد النافذة كلها";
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
    ReadReceiptsHint: "Lets others see that you have read their messages",
        "تتيح للآخرين معرفة أنك قرأت رسائلهم";
    TypingNotices: "Typing notices", "إشعارات الكتابة";
    TypingNoticesHint: "Lets others see that you are writing", "تتيح للآخرين معرفة أنك تكتب";
    Controls: "Controls for formatting", "أزرار التنسيق";
    ControlsHint: "Bold text, lists, tables and more, right above what you write. Aa next to the text does the same.",
        "نص عريض وقوائم وجداول وغيرها، فوق ما تكتبه مباشرة. الزر Aa بجانب النص يفعل الشيء نفسه.";
    GraphicsAdapter: "Graphics adapter", "بطاقة الرسومات";
    GraphicsAdapterHint: "Draws the window. On a laptop, the integrated one saves battery.",
        "ترسم النافذة. في الحاسوب المحمول توفّر المدمجة طاقة البطارية.";
    AdapterAutomatic: "Automatic", "تلقائي";
    AdapterAutomaticHint: "Prefers the one that saves power", "يفضّل البطاقة الموفرة للطاقة";
    AdapterDedicated: "High performance", "أداء عالٍ";
    AdapterIntegrated: "Power saving", "توفير الطاقة";
    AdapterVirtual: "Virtual", "افتراضية";
    AdapterSoftware: "Software, no graphics card", "برمجية دون بطاقة رسومات";
    AdapterInUse: "In use", "قيد الاستخدام";
    AdaptersLoading: "Looking for graphics adapters…", "جارٍ البحث عن بطاقات الرسومات…";
    GraphicsBackend: "Graphics interface", "واجهة الرسومات";
    GraphicsBackendHint: "Try another one if the window flickers or stays black",
        "جرّب غيرها إذا ومضت النافذة أو بقيت سوداء";
    Automatic: "Automatic", "تلقائي";
    Vsync: "Vertical sync", "المزامنة الرأسية";
    VsyncHint: "Avoids tearing. Off reduces the delay a little.",
        "تمنع تمزق الصورة، وإيقافها يقلل التأخير قليلًا.";
    RestartNeeded: "Takes effect after a restart", "يسري بعد إعادة التشغيل";
    RestartNow: "Restart now", "أعد التشغيل الآن";
    Visible: "Visible to people nearby", "مرئي لمن بالقرب منك";
    VisibleHint: "When off, only people you already know can find you",
        "عند الإيقاف لا يعثر عليك إلا من تعرفهم";
    Networks: "Networks", "الشبكات";
    NetworksHint: "LANlah looks for people on every network that is switched on",
        "يبحث LANlah عن الأشخاص في كل شبكة مفعّلة";
    NoNetworks: "This computer is not connected to any network",
        "هذا الحاسوب غير متصل بأي شبكة";
    KnownAddresses: "Addresses to look for", "عناوين للبحث عنها";
    KnownAddressesHint: "For networks that do not find people on their own",
        "للشبكات التي لا تعثر على الأشخاص تلقائيًا";
    Ports: "Ports", "المنافذ";
    ConnectionPort: "Connection port", "منفذ الاتصال";
    DiscoveryPort: "Discovery port", "منفذ الاكتشاف";
    DiscoveryPortHint: "Must be the same for everybody", "يجب أن يكون نفسه لدى الجميع";
    ListeningOn: "Listening on port", "يستمع على المنفذ";
    SendLimit: "Send at most, in megabits per second", "أقصى سرعة إرسال بالميغابت في الثانية";
    SendLimitHint: "For everything that you show, hand on and send, in every network. Voices are never held back",
        "لكل ما تعرضه وتمرّره وترسله، وفي كل شبكة. ولا يُبطَّأ الصوت أبدًا";
    Time: "Time", "الوقت";
    CommonTime: "Go by the clocks of the others", "اعتماد ساعات الآخرين";
    CommonTimeHint: "If the clock of this computer is wrong, LANlah uses the time that most of the others have. It never changes the clock itself.",
        "إن كانت ساعة هذا الجهاز خاطئة، يستخدم LANlah الوقت الذي تتفق عليه ساعات معظم الآخرين، ولا يغيّر الساعة نفسها أبدًا.";
    ClockAgrees: "The clock of this computer agrees with those of the others.",
        "ساعة هذا الجهاز متوافقة مع ساعات الآخرين.";
    ClockIsAhead: "The clock of this computer is {a} ahead.",
        "ساعة هذا الجهاز متقدمة بمقدار {a}.";
    ClockIsBehind: "The clock of this computer is {a} behind.",
        "ساعة هذا الجهاز متأخرة بمقدار {a}.";
    ZoneIsWrong: "If it looks right to you, its time zone is wrong.",
        "إن بدت لك صحيحة، فالخطأ في منطقتها الزمنية.";
    ClockIsUnknown: "Nobody can say yet whether the clock of this computer is right.",
        "لا يمكن القول بعد إن كانت ساعة هذا الجهاز صحيحة.";
    StorageText: "That is all the room your conversations take on this computer. There is no server, so everybody in a conversation has a copy of it.",
        "هذه كل المساحة التي تشغلها محادثاتك على هذا الجهاز. لا يوجد خادم، فلكل من في المحادثة نسخة منها.";
    KeepMessagesHint: "Older ones are forgotten little by little. Pinned messages stay, and so does whatever says who is in a group.",
        "تُنسى الأقدم شيئًا فشيئًا، وتبقى الرسائل المثبتة وكل ما يحدد أعضاء المجموعة.";
    AsAgreedShort: "As agreed", "حسب الاتفاق";
    AsAgreedHint: "Every group decides about that together. Until it does, that is a year.",
        "تقرر كل مجموعة ذلك معًا، وإلى أن تفعل فالمدة سنة.";
    EveryConversation: "Every conversation", "كل محادثة";
    KeptFor: "{a}, kept {b}", "{a}، تُحفظ {b}";
    RemoveAll: "Remove everything", "إزالة كل شيء";
    RemoveAllHint: "Do this before you uninstall LANlah for good. Your ID, messages, settings and small files disappear from this computer. What you have downloaded stays.",
        "افعل ذلك قبل إزالة LANlah نهائيًا. يختفي من هذا الجهاز معرّفك ورسائلك وإعداداتك والملفات الصغيرة، ويبقى ما نزّلته.";
    RemoveAllTitle: "Remove everything from this computer?", "إزالة كل شيء من هذا الجهاز؟";
    RemoveAllText: "Nobody can bring it back, and to others you will be somebody new. If you may come back one day, save all of it as a file first. LANlah closes after that. Your downloads stay in {a}.",
        "لا يستطيع أحد استعادته، وستكون للآخرين شخصًا جديدًا. إن كنت قد تعود يومًا فاحفظ كل ذلك في ملف أولًا. بعد ذلك يُغلق LANlah، وتبقى تنزيلاتك في {a}.";
    AllRemoved: "Everything is removed. You can uninstall LANlah now.", "أُزيل كل شيء. يمكنك الآن إزالة برنامج LANlah.";
    NotAllRemoved: "Not everything could be removed", "لم يُزَل كل شيء";
    ClearEverything: "Clear everything", "مسح كل شيء";
    ClearEverythingHint: "All messages disappear from this computer. Others keep theirs.",
        "تختفي كل الرسائل من هذا الجهاز وتبقى لدى الآخرين.";
    EveryConversationHint: "Press one to keep it longer or shorter, or to clear it.",
        "اضغط على إحداها للاحتفاظ بها مدة أطول أو أقصر أو لمسحها.";
    KindLocal: "Local network", "شبكة محلية";
    KindVirtual: "Virtual machines", "أجهزة افتراضية";
    KindTunnel: "VPN", "VPN";
    KindLoopback: "This computer", "هذا الحاسوب";
    Version: "Version", "الإصدار";
    NewVersions: "New versions", "الإصدارات الجديدة";
    VersionIsOut: "LANlah {a} is out", "صدر LANlah {a}";
    HasVersion: "{a} already has LANlah {b}", "لدى {a} الإصدار {b} من LANlah";
    SeeNews: "See what is new", "اطّلع على الجديد";
    VersionsNearby: "Say when somebody has a newer version", "التنبيه عندما يكون لدى أحد إصدار أحدث";
    VersionsNearbyHint: "Everybody nearby tells you anyway which version they have",
        "كل من حولك يخبرك أصلًا بالإصدار الذي لديه";
    VersionsOnline: "Ask GitHub once a day", "سؤال GitHub مرة في اليوم";
    VersionsOnlineHint: "Without this, LANlah asks nobody on the internet for anything. GitHub learns where the question comes from, but nothing about you.",
        "من دون هذا لا يسأل LANlah أحدًا على الإنترنت عن شيء. يعرف GitHub من أين جاء السؤال، ولا يعرف شيئًا عنك.";
    IsNewest: "GitHub says that this is the newest version", "يقول GitHub إن هذا أحدث إصدار";
    GithubIsSilent: "GitHub cannot be reached at the moment. LANlah tries again in an hour.",
        "يتعذر الوصول إلى GitHub الآن. يحاول LANlah مجددًا بعد ساعة.";
    SourceCode: "Source code", "الشيفرة المصدرية";
    Licenses: "Licenses of everything inside", "رخص كل ما بداخله";
    License: "Free software under the GNU GPL, version 3 or later", "برنامج حر برخصة GNU GPL، الإصدار 3 أو ما بعده";
    DataFolder: "Data folder", "مجلد البيانات";
    OpenFolder: "Open", "فتح";
    Thanks: "Made with", "صُنع بمساعدة";

    /// Who may do what in a group
    RightsTitle: "Rights", "الصلاحيات";
    RightWrite: "Write messages", "كتابة الرسائل";
    RightSendFiles: "Send files", "إرسال الملفات";
    RightReact: "React to messages", "التفاعل مع الرسائل";
    RightMentionAll: "Call everybody with @everybody", "مناداة الكل بـ @الجميع";
    RightPin: "Pin messages", "تثبيت الرسائل";
    RightDeleteOthers: "Delete what others have written", "حذف ما كتبه الآخرون";
    RightAdd: "Add people", "إضافة أشخاص";
    RightRemove: "Remove people", "إزالة أشخاص";
    RightRestrict: "Keep somebody out, or from writing", "منع شخص من الدخول أو من الكتابة";
    RightLook: "Change the name and the picture", "تغيير الاسم والصورة";
    RightRoles: "Change roles and rights", "تغيير الأدوار والصلاحيات";
    RightPropose: "Propose something", "تقديم اقتراح";
    RightVote: "Vote", "التصويت";
    RightJoin: "Join the voice", "دخول المحادثة الصوتية";
    RightSpeak: "Speak", "التحدث";
    RightHear: "Hear the others", "سماع الآخرين";
    RightMute: "Decide who speaks", "تحديد من يتحدث";
    RightDeafen: "Decide who hears the others", "تحديد من يسمع الآخرين";
    RightWatch: "Watch what others show", "مشاهدة ما يعرضه الآخرون";
    RightShow: "Show something", "عرض شيء";
    RightEndShows: "Decide who shows something", "تحديد من يعرض شيئًا";
    RightPlugins: "Bring plugins that write here", "استخدام إضافات تكتب هنا";
    SectionPeople: "People", "الأشخاص";
    SectionGroup: "The group", "المجموعة";
    SectionShows: "Shows", "العروض";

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
    RemoveRoleText: "Whoever has it is a member like all others then.", "من كان لديه يصبح عضوًا كالبقية.";
    RoleHigher: "Move up", "إلى أعلى";
    RoleLower: "Move down", "إلى أسفل";
    Nobody: "Nobody yet", "لا أحد بعد";

    /// Kinds of groups
    KindOfGroup: "What kind of group is it?", "ما نوع هذه المجموعة؟";
    AsFriends: "Friends", "أصدقاء";
    AsFriendsHint: "Everybody may do the same, and you look after the group.",
        "الجميع سواء، وأنت تعتني بالمجموعة.";
    AsEquals: "Equals", "أنداد";
    AsEqualsHint: "Nobody stands above the others. Whoever wants to remove somebody or change the rights needs a vote.",
        "لا أحد فوق الآخرين. من يريد إزالة شخص أو تغيير الصلاحيات يحتاج إلى تصويت.";
    AsClass: "Class", "صف";
    AsClassHint: "Only you write, speak and show something. Everybody else can raise a hand.",
        "أنت وحدك تكتب وتتحدث وتعرض. ويمكن للبقية رفع أيديهم.";
    AsNews: "News", "أخبار";
    AsNewsHint: "Only you write, and everybody else reads.", "أنت وحدك تكتب، والبقية يقرؤون.";

    /// What somebody has decided
    DeedKind: "{a} has set up the group as: {c}", "جهّز {a} المجموعة على أنها: {c}";
    DeedKindByYou: "You have set up the group as: {c}", "جهّزت المجموعة على أنها: {c}";
    DeedGive: "{a} gave {b} the role: {c}", "أعطى {a} الدور إلى {b}: {c}";
    DeedGiveByYou: "You gave {b} the role: {c}", "أعطيت الدور إلى {b}: {c}";
    DeedGiveYou: "{a} gave you the role: {c}", "أعطاك {a} الدور: {c}";
    DeedStep: "{a} took the role: {c}", "أخذ {a} الدور: {c}";
    DeedStepByYou: "You took the role: {c}", "أخذت الدور: {c}";
    DeedAllow: "{a} allows {b}: {c}", "سمح {a} لـ {b}: {c}";
    DeedAllowByYou: "You allow {b}: {c}", "سمحت لـ {b}: {c}";
    DeedAllowYou: "{a} allows you: {c}", "سمح لك {a}: {c}";
    DeedForbid: "{a} does not allow {b}: {c}", "لا يسمح {a} لـ {b}: {c}";
    DeedForbidByYou: "You do not allow {b}: {c}", "لا تسمح لـ {b}: {c}";
    DeedForbidYou: "{a} does not allow you: {c}", "لا يسمح لك {a}: {c}";
    DeedAllowRole: "{a} allows the role {b}: {c}", "سمح {a} لأصحاب الدور {b}: {c}";
    DeedAllowRoleByYou: "You allow the role {b}: {c}", "سمحت لأصحاب الدور {b}: {c}";
    DeedForbidRole: "{a} does not allow the role {b}: {c}", "لا يسمح {a} لأصحاب الدور {b}: {c}";
    DeedForbidRoleByYou: "You do not allow the role {b}: {c}", "لا تسمح لأصحاب الدور {b}: {c}";
    DeedUsual: "{a} leaves this to the role of {b} again: {c}", "أعاد {a} هذا إلى دور {b}: {c}";
    DeedUsualByYou: "You leave this to the role of {b} again: {c}", "أعدت هذا إلى دور {b}: {c}";
    DeedUsualYou: "{a} leaves this to your role again: {c}", "أعاد {a} هذا إلى دورك: {c}";
    DeedKeepOut: "{a} keeps {b} out", "منع {a} دخول {b}";
    DeedKeepOutByYou: "You keep {b} out", "منعت دخول {b}";
    DeedKeepOutYou: "{a} keeps you out", "منعك {a} من الدخول";
    DeedLetIn: "{a} lets {b} come back", "سمح {a} بعودة {b}";
    DeedLetInByYou: "You let {b} come back", "سمحت بعودة {b}";
    DeedVote: "{a} wants a vote on this from now on: {c}", "يشترط {a} التصويت من الآن على: {c}";
    DeedVoteByYou: "You want a vote on this from now on: {c}", "تشترط التصويت من الآن على: {c}";
    DeedNoVote: "{a} does not want a vote on this any more: {c}", "لم يعد {a} يشترط التصويت على: {c}";
    DeedNoVoteByYou: "You do not want a vote on this any more: {c}", "لم تعد تشترط التصويت على: {c}";
    DeedRole: "{a} named a role: {c}", "سمّى {a} دورًا: {c}";
    DeedRoleByYou: "You named a role: {c}", "سمّيت دورًا: {c}";
    DeedRoleGone: "{a} removed a role", "أزال {a} دورًا";
    DeedRoleGoneByYou: "You removed a role", "أزلت دورًا";
    DeedRank: "{a} changed the order of the roles", "غيّر {a} ترتيب الأدوار";
    DeedRankByYou: "You changed the order of the roles", "غيّرت ترتيب الأدوار";
    DeedLimit: "{a} set a limit for the role {b}: {c}", "وضع {a} حدًا لأصحاب الدور {b}: {c}";
    DeedLimitByYou: "You set a limit for the role {b}: {c}", "وضعت حدًا لأصحاب الدور {b}: {c}";
    DeedHold: "{a} says that this holds after all: what {b} has done", "أقرّ {a} ما فعله {b}";
    DeedHoldByYou: "You say that this holds after all: what {b} has done", "أقررت ما فعله {b}";
    LimitPause: "one message every {a}", "رسالة واحدة كل {a}";
    LimitNoPause: "as many messages as they like", "رسائل بلا حد";
    LimitSize: "files up to {a}", "ملفات حتى {a}";
    LimitNoSize: "files of any size", "ملفات بأي حجم";

    /// What a group votes on
    WishKind: "Set up the group as: {c}", "تجهيز المجموعة على أنها: {c}";
    WishGive: "Give {b} the role: {c}", "إعطاء الدور إلى {b}: {c}";
    WishAllow: "Allow {b}: {c}", "السماح لـ {b}: {c}";
    WishForbid: "Do not allow {b}: {c}", "عدم السماح لـ {b}: {c}";
    WishAllowRole: "Allow the role {b}: {c}", "السماح لأصحاب الدور {b}: {c}";
    WishForbidRole: "Do not allow the role {b}: {c}", "عدم السماح لأصحاب الدور {b}: {c}";
    WishUsual: "Leave this to the role of {b} again: {c}", "إعادة هذا إلى دور {b}: {c}";
    WishKeepOut: "Keep {b} out", "منع دخول {b}";
    WishLetIn: "Let {b} come back", "السماح بعودة {b}";
    WishVote: "Vote on this from now on: {c}", "التصويت من الآن على: {c}";
    WishNoVote: "No vote on this any more: {c}", "دون تصويت بعد الآن على: {c}";
    WishRole: "A role with the name {c}", "دور باسم {c}";
    WishRoleGone: "Remove a role", "إزالة دور";
    WishRank: "Change the order of the roles", "تغيير ترتيب الأدوار";
    WishLimit: "Set a limit for the role {b}: {c}", "وضع حد لأصحاب الدور {b}: {c}";
    WishAdd: "Add {b}", "إضافة {b}";
    WishRemove: "Remove {b}", "إزالة {b}";
    WishName: "Call the group {c}", "تسمية المجموعة {c}";
    WishEmblem: "Give the group the picture {c}", "إعطاء المجموعة الصورة {c}";
    WishElect: "Make {b} the owner, because no owner has been here since {c}",
        "جعل {b} مالكًا، فلا أحد من المالكين كان هنا منذ {c}";

    /// Why something does not work
    RefusedLacks: "Your role does not allow that: {a}", "دورك لا يسمح بهذا: {a}";
    RefusedVote: "The group has to vote on that: {a}", "هذا يحتاج إلى تصويت المجموعة: {a}";
    RefusedTooHigh: "Only somebody with a higher role can decide that", "لا يقرر ذلك إلا من كان دوره أعلى";
    RefusedGenerous: "You cannot give away what you may not do yourself", "لا يمكنك منح ما لا يُسمح لك به";
    RefusedExiled: "This person is kept out", "هذا الشخص ممنوع من الدخول";
    RefusedSoon: "You can write again in {a}", "يمكنك الكتابة مجددًا بعد {a}";
    RefusedLarge: "Files may have {a} at most here", "أقصى حجم للملف هنا {a}";
    RefusedPointless: "That would not change anything", "هذا لن يغيّر شيئًا";
    MayNotWrite: "You may not write here", "لا يُسمح لك بالكتابة هنا";
    MayNotWriteUntil: "You may not write here until {a}", "لا يُسمح لك بالكتابة هنا حتى {a}";
    OnlySomeWrite: "Only some people write here", "بعض الأشخاص فقط يكتبون هنا";

    /// Raised hands
    HandToSpeak: "Raise a hand to speak", "ارفع يدك لتتحدث";
    HandToShow: "Raise a hand to show something", "ارفع يدك لتعرض شيئًا";
    HandToWrite: "Raise a hand", "ارفع يدك";
    HandDown: "Put your hand down", "أنزل يدك";
    HandsTitle: "Raised hands", "الأيدي المرفوعة";
    NoHands: "Nobody raises a hand", "لا أحد يرفع يده";
    WantsToSpeak: "would like to speak", "يريد التحدث";
    WantsToShow: "would like to show something", "يريد عرض شيء";
    WantsToWrite: "would like to write", "يريد الكتابة";
    WantsMore: "would like to do more", "يريد المزيد";
    AllowIt: "Allow", "السماح";
    NotAtTheMoment: "Not now", "ليس الآن";
    SaysNotNow: "{a} has seen your hand, but not now", "رأى {a} يدك، لكن ليس الآن";
    LetSpeak: "Let them speak", "السماح بالتحدث";
    StopSpeaking: "Mute for everybody", "كتم عن الجميع";
    LetShow: "Let them show something", "السماح بالعرض";
    LetShowNothing: "Let them show nothing", "منع العرض";
    LetHear: "Let them hear the others", "السماح بسماع الآخرين";
    LetWrite: "Let them write", "السماح بالكتابة";
    LetMore: "Allow what they ask for", "السماح بما يطلبه";
    StopHearing: "Let them hear nobody", "منع سماع الآخرين";
    MaySpeakNow: "You may speak now", "يمكنك التحدث الآن";
    MayShowNow: "You may show something now", "يمكنك عرض شيء الآن";
    MayDoNow: "You may do this now: {a}", "يُسمح لك الآن: {a}";
    NoLongerSpeak: "The group does not hear you any more", "لم تعد المجموعة تسمعك";
    NoLongerHear: "The group does not let you hear the others any more", "لم تعد المجموعة تسمح لك بسماع الآخرين";
    NoLonger: "You may not do this any more: {a}", "لم يعد يُسمح لك: {a}";

    /// The page about rights
    RightsOf: "What {a} may do", "ما يُسمح به لـ {a}";
    FromPerson: "decided by {a}", "بقرار من {a}";
    FromVote: "needs a vote", "يحتاج إلى تصويت";
    OnlyAbove: "Only somebody with a higher role can change this", "لا يغيّر هذا إلا من كان دوره أعلى";
    OnlyLook: "You can only look at this", "يمكنك الاطلاع على هذا فقط";
    AsTheirRole: "as their role", "حسب الدور";
    HowLong: "For how long?", "إلى متى؟";
    ForGood: "For good", "دائمًا";
    ForThisVoice: "For this voice", "لهذه المحادثة الصوتية";
    LetIn: "Let them come back", "السماح بالعودة";
    KeptOut: "kept out", "ممنوع من الدخول";
    ComeBackTitle: "When can they come back?", "متى يمكن العودة؟";
    AnyTime: "Any time", "في أي وقت";
    AfterTime: "After {a}", "بعد {a}";
    Never: "Never", "أبدًا";
    Limits: "Limits", "الحدود";
    PauseTitle: "Between two messages", "بين رسالتين";
    SizeTitle: "Largest file", "أكبر ملف";
    VotesTab: "Votes", "التصويت";
    VoteHint: "Nobody can do that alone then, not even an owner. More than half of you have to agree within three days.",
        "عندها لا يستطيع أحد فعل ذلك وحده، ولا حتى المالك. ويجب أن يوافق أكثر من نصفكم خلال ثلاثة أيام.";
    DecidedTitle: "What was decided", "ما تقرر";
    WithoutEffect: "without effect", "بلا أثر";
    NothingDecided: "Nobody has decided anything yet.", "لم يقرر أحد شيئًا بعد.";
    OlderVersion: "{a} has an older LANlah that does not know about rights yet.",
        "لدى {a} إصدار أقدم من LANlah لا يعرف الصلاحيات بعد.";
    OverruledTitle: "It does not hold any more", "لم يعد ساريًا";
    OverruledText: "{a} did this before you took a right away, but you had not heard of it yet.",
        "فعل {a} هذا قبل أن تسحب منه صلاحية، ولم تكن قد علمت به.";
    LetHold: "Let it hold", "اعتماده";
    HandOver: "Hand the group over", "تسليم المجموعة";
    HandOverTitle: "Hand the group over?", "تسليم المجموعة؟";
    HandOverText: "This person becomes the owner, and you become an admin. Only they can give it back.",
        "يصبح هذا الشخص المالك وتصبح أنت مشرفًا. ولا يستطيع إعادتها سواه.";
    NoOwner: "Nobody owns this group.", "لا مالك لهذه المجموعة.";
    OwnerSilent: "No owner has been here since {a}.", "لا أحد من المالكين كان هنا منذ {a}.";
    ElectHint: "You can propose somebody: open their menu and choose a role.",
        "يمكنك اقتراح شخص: افتح قائمته واختر دورًا.";
    LastOwnerTitle: "You are the only owner", "أنت المالك الوحيد";
    LastOwnerText: "If you leave, nobody can look after the group until the others have voted for somebody. You can hand it over first.",
        "إن غادرت فلن يعتني أحد بالمجموعة حتى يصوّت البقية لشخص. يمكنك تسليمها أولًا.";

    /// Toasts
    Copied: "Copied", "تم النسخ";
    Saved: "Saved", "تم الحفظ";
    AddressAdded: "LANlah looks for that address now", "يبحث LANlah عن هذا العنوان الآن";
    CannotOpen: "That could not be opened", "تعذر فتح ذلك";
    NoticeNotMember: "You are not a member of this group", "لست عضوًا في هذه المجموعة";
    NoticeLimits: "That is empty or too long", "النص فارغ أو طويل جدًا";
    NoticeStorage: "Your data could not be stored", "تعذر حفظ بياناتك";
    NoticeSettings: "Your settings could not be stored", "تعذر حفظ إعداداتك";
    NoticeClockAhead: "Your clock is {a} ahead, so LANlah goes by the clocks of the others.",
        "ساعتك متقدمة بمقدار {a}، لذلك يعتمد LANlah على ساعات الآخرين.";
    NoticeClockBehind: "Your clock is {a} behind, so LANlah goes by the clocks of the others.",
        "ساعتك متأخرة بمقدار {a}، لذلك يعتمد LANlah على ساعات الآخرين.";
    NoticeClocksDiffer: "Your clock and the one of {a} are {b} apart. Nobody can say which of them is right.",
        "تختلف ساعتك عن ساعة {a} بفارق {b}، ولا أحد يعرف أيهما الصحيحة.";

    /// Start
    AlreadyRunning: "LANlah is already running", "برنامج LANlah يعمل بالفعل";
    CannotStart: "LANlah could not start", "تعذر تشغيل LANlah";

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
    Viewers:
        ["1 watches", "{} watch"],
        ["شخص واحد يشاهد", "شخصان يشاهدان", "{} أشخاص يشاهدون", "{} شخصًا يشاهدون", "{} شخص يشاهدون"];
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
fn reads_rtl(text: &str) -> Option<bool> {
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
