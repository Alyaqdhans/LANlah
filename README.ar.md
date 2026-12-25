<div align="center">

<img src="assets/icon/lanlah-256.png" width="112" alt="">

# LANlah

**خط واحد بينك وبين كل من على شبكتك.**<br>
دردشة دون خادم ودون حساب ودون إنترنت.

[التنزيل](https://github.com/Alyaqdhans/LANlah/releases/latest) ·
[دليل الاستخدام (بالإنجليزية)](docs/guide.md) ·
[خطة العمل](https://github.com/Alyaqdhans/LANlah/issues/33) ·
[English](README.md)

</div>

![محادثة جماعية في LANlah](docs/pictures/arabic-chat.png)

<div dir="rtl">

يعثر LANlah على من على شبكتك ويصلك بهم مباشرة. قد تكون شبكة المنزل أو المكتب أو تجمع لعب، وقد تكون شبكة افتراضية مثل Radmin VPN أو Tailscale أو ZeroTier. ولا يمر ما تكتبه بأي جهاز ليس لك أو لمن تحادثهم.

## ماذا يفعل؟

- **يعثر على الأشخاص وحده.** افتحه وسيظهر كل من فتحه أيضًا.
- **مجموعات ومحادثات خاصة** فيها الردود والتفاعلات والتعديل والحذف والتثبيت والبحث وإشعارات القراءة والشيفرات والروابط.
- **ينتظر الغائبين.** تصل الرسائل حالما تكونان متصلين معًا، ويمكن لأي عضو في المجموعة أن ينقل إلى غيره ما فاته.
- **العربية والإنجليزية** بواجهة معكوسة بالكامل، ونصوص تمزج بين اللغتين.
- **خاص.** كل اتصال مشفّر، حتى في وجه الحواسيب الكمية مستقبلًا، ويثبت كل شخص هويته بمفتاح لا يغادر جهازه.
- **يتيح لك اختيار بطاقة الرسومات** كما تفعل الألعاب، والمدمجة منها توفّر بطارية الحاسوب المحمول.
- يعمل على **Windows وmacOS وLinux**.

بعد ذلك تأتي [الصوت](https://github.com/Alyaqdhans/LANlah/milestone/2) ثم [مشاركة الشاشة](https://github.com/Alyaqdhans/LANlah/milestone/3) ثم [الملفات](https://github.com/Alyaqdhans/LANlah/milestone/4)، إصدارًا بعد إصدار.

## التثبيت

نزّل ملف نظامك من [أحدث إصدار](https://github.com/Alyaqdhans/LANlah/releases/latest). الملفات غير موقّعة بشهادة مدفوعة، لذلك يسأل Windows وmacOS مرة واحدة قبل فتحها.

**‏Windows 10 و11**

1. شغّل الملف المنتهي بـ `setup.exe`. إذا قال Windows إنه حمى جهازك، فاختر **More info** ثم **Run anyway**.
2. عندما يسأل جدار الحماية، اسمح بالشبكات **الخاصة والعامة**، لأن Windows يعدّ معظم الشبكات الافتراضية عامة.

**‏macOS 11 وما بعده**

1. افتح الملف المنتهي بـ `dmg` واسحب LANlah إلى Applications.
2. افتحه، وسيرفض macOS أول مرة. اذهب إلى **System Settings ← Privacy & Security** واختر **Open Anyway**.
3. اسمح له بالعثور على الأجهزة في الشبكات المحلية.

**‏Linux**

- كل التوزيعات: اجعل ملف AppImage قابلًا للتنفيذ ثم شغّله.
- ‏Debian وUbuntu: ثبّت ملف `deb` بالأمر `sudo apt install`.
- إن كان لديك جدار حماية، فاسمح ببروتوكول UDP على المنفذ 47101 والمنافذ من 47110 إلى 47119.

## الشبكات الافتراضية

| الشبكة | ما عليك فعله |
|---|---|
| Radmin VPN وHamachi وZeroTier | انضموا إلى الشبكة نفسها هناك ثم افتحوا LANlah |
| Tailscale | لا شيء، يسأل LANlah برنامج Tailscale عمّن هو متصل |
| غير ذلك | أضف عنوان صديقك من علامة الزائد، ويكفي أن يفعل ذلك أحدكما |

## الرخصة

‏LANlah برنامج حر [برخصة MIT](LICENSE)، وللخطوط والأيقونات المرفقة [رخصها الخاصة](assets/fonts/licenses). الرموز التعبيرية من [Twemoji](https://github.com/jdecked/twemoji) برخصة [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

</div>
