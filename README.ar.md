<div align="center" dir="rtl">

<img src="assets/icon/lanlah-256.png" width="120" alt="أيقونة LANlah">

# LANlah

**خط واحد بينك وبين كل من على شبكتك.**

محادثة صوتية وعرض للشاشة ودردشة تنتقل مباشرة من جهاز إلى جهاز.<br>
بلا خادم ولا حساب ولا إنترنت. مكتوب بلغة Rust لأنظمة Windows وmacOS وLinux.

[![الفحوص](https://img.shields.io/github/actions/workflow/status/Alyaqdhans/LANlah/checks.yml?branch=main&style=flat-square&label=checks&labelColor=182120&logo=githubactions&logoColor=white)](https://github.com/Alyaqdhans/LANlah/actions/workflows/checks.yml)
[![الإصدار](https://img.shields.io/github/v/release/Alyaqdhans/LANlah?style=flat-square&label=release&labelColor=182120&color=9f4417&logo=github&logoColor=white)](https://github.com/Alyaqdhans/LANlah/releases/latest)
[![التنزيلات](https://img.shields.io/github/downloads/Alyaqdhans/LANlah/total?style=flat-square&label=downloads&labelColor=182120&color=9f4417)](https://github.com/Alyaqdhans/LANlah/releases)
[![آخر تغيير](https://img.shields.io/github/last-commit/Alyaqdhans/LANlah?style=flat-square&label=last%20change&labelColor=182120&color=9f4417)](https://github.com/Alyaqdhans/LANlah/commits/main)
[![الرخصة](https://img.shields.io/github/license/Alyaqdhans/LANlah?style=flat-square&labelColor=182120&color=9f4417&logo=gnu&logoColor=white)](LICENSE)

[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-9f4417?style=flat-square&labelColor=182120&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZiI%2BPHBhdGggZD0iTTMgM2g4LjV2OC41SDN6TTEyLjUgM0gyMXY4LjVoLTguNXpNMyAxMi41aDguNVYyMUgzek0xMi41IDEyLjVIMjFWMjFoLTguNXoiLz48L3N2Zz4%3D)](#التثبيت)
[![macOS](https://img.shields.io/badge/macOS-11%20and%20later-9f4417?style=flat-square&labelColor=182120&logo=apple&logoColor=white)](#التثبيت)
[![Linux](https://img.shields.io/badge/Linux-x86--64%20%7C%20ARM64-9f4417?style=flat-square&labelColor=182120&logo=linux&logoColor=white)](#التثبيت)
[![اللغات](https://img.shields.io/badge/speaks-English%20%7C%20Arabic-9f4417?style=flat-square&labelColor=182120)](README.md)

[![Rust](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FAlyaqdhans%2FLANlah%2Fmain%2Frust-toolchain.toml&query=%24.toolchain.channel&label=Rust&style=flat-square&labelColor=182120&color=9f4417&logo=rust&logoColor=white)](rust-toolchain.toml)
[![iced وwgpu](https://img.shields.io/badge/window-iced%20%2B%20wgpu-9f4417?style=flat-square&labelColor=182120&logo=webgpu&logoColor=white)](#النافذة)
[![QUIC](https://img.shields.io/badge/network-QUIC-9f4417?style=flat-square&labelColor=182120)](#الصيغ-والمعايير)
[![التشفير](https://img.shields.io/badge/encryption-TLS%201.3%20%2B%20ML--KEM-9f4417?style=flat-square&labelColor=182120)](#الأمان-والخصوصية)
[![الفيديو](https://img.shields.io/badge/video-AV1%20%7C%20HEVC%20%7C%20H.264-9f4417?style=flat-square&labelColor=182120)](#الصيغ-والمعايير)
[![الصوت](https://img.shields.io/badge/voice-Opus-9f4417?style=flat-square&labelColor=182120)](#الصيغ-والمعايير)

[**التنزيل**](https://github.com/Alyaqdhans/LANlah/releases/latest) ·
[دليل الاستخدام (بالإنجليزية)](docs/guide.md) ·
[كيف يعمل](#كيف-يعمل) ·
[الصيغ](#الصيغ-والمعايير) ·
[خطة العمل](#خطة-العمل) ·
[أسئلة](#أسئلة) ·
[النقاشات](https://github.com/Alyaqdhans/LANlah/discussions) ·
[English](README.md)

</div>

![محادثة جماعية في LANlah](docs/pictures/arabic-chat.png)

<div dir="rtl">

يعثر LANlah على من على شبكتك ويصلك بهم مباشرة. قد تكون شبكة المنزل أو المكتب أو تجمع لعب، وقد تكون شبكة افتراضية مثل Radmin VPN أو Tailscale أو ZeroTier. وكل ما تقوله وتكتبه وتعرضه مشفّر في الطريق، ولا يُحفظ إلا على أجهزة من تحادثهم.

<details>
<summary><b>المحتويات</b></summary>

- [لماذا برنامج محادثة آخر؟](#لماذا-برنامج-محادثة-آخر)
- [ماذا يفعل؟](#ماذا-يفعل)
- [كيف يبدو؟](#كيف-يبدو)
- [التثبيت](#التثبيت)
- [الخطوات الأولى](#الخطوات-الأولى)
- [الشبكات الافتراضية](#الشبكات-الافتراضية)
- [كيف يعمل](#كيف-يعمل)
  - [كيف يجد بعضنا بعضًا](#كيف-يجد-بعضنا-بعضًا)
  - [أصوات تصل في وقتها](#أصوات-تصل-في-وقتها)
  - [الشاشات](#الشاشات)
  - [رسائل بلا خادم](#رسائل-بلا-خادم)
  - [النافذة](#النافذة)
- [الصيغ والمعايير](#الصيغ-والمعايير)
- [ما يفعله كل نظام بطريقته](#ما-يفعله-كل-نظام-بطريقته)
- [بالأرقام](#بالأرقام)
- [الأمان والخصوصية](#الأمان-والخصوصية)
- [الإعدادات](#الإعدادات)
- [ابنِه بنفسك](#ابنِه-بنفسك)
- [أين تجد الأشياء](#أين-تجد-الأشياء)
- [كيف يُختبر](#كيف-يُختبر)
- [خطة العمل](#خطة-العمل)
- [أسئلة](#أسئلة)
- [المساعدة والمساهمة](#المساعدة-والمساهمة)
- [شكر](#شكر)
- [الرخصة](#الرخصة)

</details>

## لماذا برنامج محادثة آخر؟

من يجلسون في بيت واحد أو على شبكة افتراضية واحدة يتحدثون عادة عبر جهاز في قارة أخرى. تقطع أصواتهم الطريق مرتين، وتبقى رسائلهم هناك، وإذا انقطع الإنترنت انقطع الحديث.

أما LANlah فيسلك الطريق القصير.

| | LANlah | خدمات المحادثة السحابية | خادم صوت خاص بك |
|---|---|---|---|
| **الحساب** | لا حاجة إليه | مطلوب | كلمة مرور في الغالب |
| **الخادم** | لا يوجد | خادمهم | خادمك، ويجب أن يبقى يعمل |
| **دون إنترنت** | يعمل | لا يعمل | يعمل في الشبكة المحلية |
| **أين الرسائل؟** | عند من كتبها ومن وصلته | على خوادمهم | على خادمك |
| **جودة الشاشة المعروضة** | ما تتحمله شبكتك | كثيرًا ما ترتبط بما تدفعه | تختلف من برنامج إلى آخر |
| **إذا غاب أحد** | تنتظر الرسائل، وينقلها إليه أي عضو | يحفظها الخادم | يحفظها الخادم |
| **أين يجب أن يكون الجميع؟** | على شبكة واحدة، حقيقية أو افتراضية | على الإنترنت | حيث يصلون إلى الخادم |
| **على الهاتف** | غير ممكن | نعم | في الغالب |

## ماذا يفعل؟

### تحدثوا

- لكل مجموعة محادثة صوتية ينضم إليها من يشاء ويغادرها متى شاء، ويمكنك الاتصال بشخص بعينه.
- يُزال الصدى والضجيج، وتتقارب أصوات الجميع في علوها، ولا يُرسل شيء ما دام لا أحد يتكلم.
- **الأصوات أولًا.** تبقى واضحة حتى حين يعرض آخرون شاشاتهم عبر الشبكة نفسها.
- تكلّم فيُسمع صوتك تلقائيًا، أو ما دمت تضغط زرًا، أو دائمًا. ويعمل الزر حتى واللعبة في المقدمة، على Windows وmacOS.
- اضبط علو صوت كل شخص على حدة، من الصمت إلى الضعف.
- **شاهد حال كل اتصال مباشرة:** كم تستغرق الحزم، وكم يتفاوت ذلك، وما يضيع منها، وما معنى ذلك كله.

### اعرض شاشتك

- شاشة كاملة أو نافذة واحدة، مع صوتها، ويمكن أن يعرض أكثر من شخص في الوقت نفسه.
- تبقى الحروف حادة والألعاب سلسة، لأن LANlah يلاحظ ما يُعرض ويرمّز كل نوع بطريقته.
- يصل إلى كل شخص ما تتحمله شبكته، ومن كانت شبكته بطيئة لا يفسد العرض على غيره.
- شاهد عدة عروض جنبًا إلى جنب، أو بملء الشاشة، أو في نافذة مستقلة تبقى أمام لعبتك.

### اكتبوا

- مجموعات حتى 100 شخص، ومحادثات خاصة.
- **صيغة Markdown كاملة:** عناوين وقوائم ومهام تُنجز بضغطة وجداول واقتباسات وروابط، وشيفرات بألوان لغتها. يظهر النص بشكله النهائي وأنت تكتبه، ولكل تنسيق زر، فلا يحتاج أحد إلى حفظ الرموز.
- الردود والتفاعلات والتعديل والحذف والتثبيت وإشعارات القراءة.
- بحث يجد أي جزء من الكلمة، بالعربية والإنجليزية.
- اكتب إلى الغائبين. تصل الرسالة حالما تكونان متصلين معًا، أو ينقلها إليه عضو آخر في المجموعة.

### ليجد بعضكم بعضًا

- افتحه وسيظهر كل من فتحه أيضًا خلال ثوانٍ. بلا عنوان وبلا دعوة.
- يعمل على كل الشبكات التي يتصل بها جهازك، وفي الوقت نفسه.
- يكفي أن تعرف شخصًا واحدًا ليعرّفك بمن يعرفهم، حتى على شبكات لا تنقل النداءات العامة.

### اجعله على ذوقك

- العربية والإنجليزية، بواجهة معكوسة بالكامل ونصوص تمزج بين اللغتين.
- فاتح وداكن، وأربعة أنواع من الورق، وستة ألوان للخط، وأي حجم من 75 إلى 175٪.
- **اختر بطاقة الرسومات من قائمة كما في الألعاب.** والمدمجة منها توفّر بطارية الحاسوب المحمول.

### ولا يزعجك

- حجم المثبّت 13 ميغابايت، ولا يستهلك LANlah المعالج ما دام لا شيء يحدث.
- برنامج واحد، بلا متصفح في داخله، وبلا خدمة تعمل في الخفاء، وبلا أي تقارير تُرسل.

بعد ذلك تأتي [مجموعات لا يستطيع أحد تغيير سجلها](https://github.com/Alyaqdhans/LANlah/milestone/8)، ثم [الملفات والصور](https://github.com/Alyaqdhans/LANlah/milestone/4).

## كيف يبدو؟

كلمة «خط» في العربية تعني الخط المرسوم والخط المكتوب معًا، والنافذة مصنوعة من هذين ولا شيء غيرهما: حروف، وخط واحد يمتد ممن تحادثه إلى حيث تكتب. يكون الخط متصلًا ما دمتما متصلين، وينقطع إذا غادر أحد، ويهتز تحت من يُسمع صوته. [لماذا يبدو هكذا؟](docs/design.md)

![أربعة أشخاص يتحدثون، والخط يهتز تحت من يُسمع صوته](docs/pictures/voice.png)

من ينضم إلى محادثة صوتية يقف على الخط، ويهتز الخط تحت من يتكلم.

![شخصان يعرضان شيئًا في الوقت نفسه، وتتدلى الصورتان من الخط](docs/pictures/show.png)

وما يعرضونه يتدلى من الخط. اسحب العصا لتكبيره، وادفعها إلى الأعلى إذا اكتفيت.

<table>
<tr>
<td width="50%"><img src="docs/pictures/arabic.png" alt="كل من هو متصل يقف على الخط، والواجهة معكوسة"></td>
<td width="50%"><img src="docs/pictures/home.png" alt="الواجهة نفسها بالإنجليزية وفي الوضع الداكن"></td>
</tr>
<tr>
<td>كل من هو متصل يقف على الخط.</td>
<td>وهكذا تبدو بالإنجليزية.</td>
</tr>
<tr>
<td><img src="docs/pictures/arabic-writing.png" alt="قائمة وجدول قيد الكتابة، وفوقهما ما سيراه الآخرون"></td>
<td><img src="docs/pictures/connections.png" alt="لكل اتصال خط يبيّن كم تستغرق الحزم"></td>
</tr>
<tr>
<td>للرسائل الطويلة المساحة كلها، وترى فيها ما سيراه الآخرون.</td>
<td>حال كل اتصال في هذه اللحظة.</td>
</tr>
<tr>
<td><img src="docs/pictures/away.png" alt="الخط مقطوع وعليه رسالتان تنتظران"></td>
<td><img src="docs/pictures/graphics.png" alt="قائمة بطاقات الرسومات"></td>
</tr>
<tr>
<td>عمر غائب: انقطع الخط، وعليه رسالتان تنتظران.</td>
<td>اختر بطاقة الرسومات التي تريدها.</td>
</tr>
</table>

## التثبيت

نزّل ملف نظامك من [أحدث إصدار](https://github.com/Alyaqdhans/LANlah/releases/latest).

| النظام | الملفات | ما يلزم |
|---|---|---|
| ‏Windows 10 و11 | `setup.exe` و`msi` و`zip` محمول | معالج x86-64 |
| ‏macOS 11 وما بعده | `dmg` | معالج Apple أو Intel. ولعرض شاشتك macOS 14 |
| ‏Linux | `AppImage` و`deb` و`rpm` و`tar.gz` | معالج x86-64 أو ARM64، مع Wayland أو X11، ونظام ليس أقدم من Ubuntu 22.04 |

الملفات غير موقّعة بشهادة مدفوعة، لذلك يسأل Windows وmacOS مرة واحدة قبل فتحها. ويمكنك أن [تتثبت](#الأمان-والخصوصية) من أن الملف بُني من هذه الشيفرة نفسها.

<details open>
<summary><b>‏Windows 10 و11</b></summary>

1. شغّل الملف المنتهي بـ `setup.exe`. إذا قال Windows إنه حمى جهازك، فاختر **More info** ثم **Run anyway**.
2. عندما يسأل جدار الحماية، اسمح بالشبكات **الخاصة والعامة**، لأن Windows يعدّ معظم الشبكات الافتراضية عامة.

وهناك طريقتان أخريان:

- **لكل من يستخدم الجهاز، أو لأجهزة كثيرة:** حزمة `msi` تحتاج إلى مسؤول الجهاز، ولا تسأل عن شيء، وتفتح جدار الحماية بنفسها. يثبّتها الأمر `msiexec /i` أو يحدّثها بصمت مع <code dir="ltr">/qn</code>.
- **بلا تثبيت:** النسخة المحمولة `portable` برنامج واحد فقط.

</details>

<details>
<summary><b>‏macOS 11 وما بعده</b></summary>

1. افتح الملف المنتهي بـ `dmg` واسحب LANlah إلى Applications.
2. افتحه، وسيرفض macOS أول مرة. اذهب إلى **System Settings → Privacy & Security** واختر **Open Anyway**.
3. اسمح له بالعثور على الأجهزة في الشبكات المحلية، وباستخدام الميكروفون عندما تريد التحدث. أما عرض الشاشة فيتطلب macOS 14 أو أحدث، ولا يحتاج إلى أي إذن.

</details>

<details>
<summary><b>‏Linux</b></summary>

- **كل التوزيعات:** اجعل ملف AppImage قابلًا للتنفيذ ثم شغّله.
- **‏Debian وUbuntu:** ثبّت ملف `deb` بالأمر `sudo apt install`.
- **‏Fedora وRHEL 10 وما يشبههما:** ثبّت ملف `rpm` بالأمر `sudo dnf install`.
- **‏openSUSE:** ثبّت ملف `rpm` بالأمر `sudo zypper install --allow-unsigned-rpm`.

إن كان لديك جدار حماية، فاسمح ببروتوكول UDP على المنفذ 47101 والمنافذ من 47110 إلى 47119. ويستخدم عرض الشاشة على Wayland برنامج PipeWire وبوابة سطح المكتب، وهما موجودان في كل التوزيعات تقريبًا.

</details>

## الخطوات الأولى

1. **افتح LANlah** واكتب اسمك. هذا هو التسجيل كله.
2. **انظر إلى القائمة.** كل من فتحه على الشبكة نفسها يظهر فيها بعد ثوانٍ. اضغط اسمًا لتكتب إليه، أو الهاتف لتتصل به.
3. **اضغط علامة الزائد** لتبدأ مجموعة. واضغط الموجات بجانب اسمها لتفتح محادثتها الصوتية، ثم الشاشة ذات السهم لتعرض شيئًا.

لم يظهر أحد؟ يمر [الدليل](docs/guide.md#when-something-does-not-work) على الأسباب واحدًا واحدًا، والسبب في الغالب جدار الحماية.

## الشبكات الافتراضية

للأصدقاء الذين يسكنون بعيدًا. تجعل الشبكة الافتراضية أجهزتهم كأنها بجانب جهازك.

| الشبكة | ما عليك فعله |
|---|---|
| Radmin VPN وHamachi وZeroTier | انضموا إلى الشبكة نفسها هناك ثم افتحوا LANlah. هذا كل شيء |
| Tailscale | لا شيء، يسأل LANlah برنامج Tailscale عمّن هو متصل |
| WireGuard وOpenVPN وغيرهما | أضف عنوان صديقك من علامة الزائد، ويكفي أن يفعل ذلك أحدكما |

ويمكنك إيقاف أي شبكة لا تريد استخدامها، كلًّا على حدة. والتفاصيل في [دليل الاستخدام](docs/guide.md#virtual-networks).

## كيف يعمل

لكل نسخة من LANlah اتصال مشفّر واحد بكل نسخة أخرى تستطيع الوصول إليها. تتقاسمه الأصوات والصور والرسائل، ولا طرف آخر في الأمر.

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart RL
    you(["أنت"])
    you <--> rayan["ريان، على شبكة Wi-Fi نفسها"]
    you <--> salim["سالم، عبر Tailscale"]
    you <--> omar["عمر، عبر Radmin VPN"]
```

ما يلي هو الشرح المختصر. والشرح الكامل بالإنجليزية في [بنية البرنامج](docs/architecture.md)، وكل بايت يمر على الشبكة موصوف في [البروتوكول](docs/protocol.md).

### كيف يجد بعضنا بعضًا

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
sequenceDiagram
    participant A as أنت
    participant B as شخص جديد
    B->>A: نداء إلى الجميع: أنا هنا
    A->>B: نداء جوابي إليه وحده
    A->>B: اتصال QUIC يثبت فيه كل طرف أن مفتاحه له
    B-->>A: الاسم والإصدار وهل يريد أن يصله أحد
    A-->>B: ما لدي من محادثاتنا
    B-->>A: ما ينقصك من رسائل، موقّعة ممن كتبها
    A-->>B: من أعرفهم على هذه الشبكة
```

- تُرسل النداءات إلى الشبكة كلها، وإلى كل جهاز يعرفه Tailscale، وإلى العناوين التي أدخلتها. والنداء 42 بايتًا فقط عبر UDP.
- النداء مجرد إشارة. أما هوية الشخص فيثبتها مفتاحه: هويتك *هي* زوج مفاتيح Ed25519، فلا حاجة إلى من يشهد لك، ولا يستطيع أحد أن يعطي اسمك لغيرك.
- بين كل شخصين اتصال واحد لا أكثر. وإذا اتصل الطرفان في اللحظة نفسها اتفقا على أيهما يبقى.

### أصوات تصل في وقتها

لا قيمة لصوت يصل متأخرًا. فالتنزيل العادي يملأ الطابور أمام أبطأ جزء في الاتصال، وينتظر كل ما خلفه. أما LANlah فيتجنب الطابور بدل أن يقف فيه.

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart TB
    subgraph yours["جهازك"]
        direction RL
        mic(["الميكروفون"]) --> clean["إزالة الصدى<br>والضجيج"] --> gate{"أهو كلام؟"}
        gate -->|"نعم"| opus["Opus"]
        gate -->|"لا"| rest["لا يُرسل شيء"]
    end
    subgraph theirs["أجهزة الآخرين"]
        direction RL
        jitter["مخزن مؤقت<br>لكل شخص"] --> mix["المزج<br>وضبط العلو"] --> out(["السماعات"])
    end
    yours -->|"قبل أي شيء آخر على الخط"| theirs
```

- **تحكّم خاص به في الازدحام** يقيس كم تنتظر الحزم في الطريق ويُبقي ذلك عند بضعة أجزاء من ألف من الثانية. يكتشف ما يتحمله الاتصال، ويحافظ على نصيبه بجانب برنامج يملأ الطابور.
- **ترتيب الأهمية:** الأصوات، ثم الصور، ثم كل ما سواها. وما عليه أن ينتظر ينتظر في جهازك، حيث يستطيع الصوت أن يسبقه.
- **الحزم المفقودة:** إذا ضاع أكثر من 1٪ منها حملت كل حزمة معها الحزمة التي قبلها. وما يبقى ناقصًا يُملأ حتى لا تكاد تلاحظه.
- للصوت مسار تنفيذ خاص به يعمل في خطوات من عشرة أجزاء من ألف من الثانية، قبل أي شيء آخر على الجهاز.

### الشاشات

```mermaid
%%{init: {"theme":"base","themeVariables":{"primaryColor":"#182120","primaryTextColor":"#e6ebe7","primaryBorderColor":"#bf6531","secondaryColor":"#182120","secondaryTextColor":"#e6ebe7","secondaryBorderColor":"#bf6531","tertiaryColor":"#24302f","tertiaryTextColor":"#e6ebe7","tertiaryBorderColor":"#5d6b68","lineColor":"#bf6531","textColor":"#bf6531","edgeLabelBackground":"#24302f","clusterBkg":"#24302f","clusterBorder":"#5d6b68","titleColor":"#e6ebe7","actorBkg":"#182120","actorBorder":"#bf6531","actorTextColor":"#e6ebe7","actorLineColor":"#bf6531","signalColor":"#bf6531","signalTextColor":"#bf6531"}}}%%
flowchart TB
    subgraph yours["جهازك"]
        direction RL
        screen(["شاشة أو<br>نافذة"]) --> kind{"ماذا<br>يُعرض؟"}
        kind -->|"نصوص"| cpu["AV1 على المعالج،<br>ويبقى لكل نقطة لونها"]
        kind -->|"حركة"| gpu["AV1 أو HEVC أو H.264<br>على بطاقة الرسومات"]
        cpu --> director[["الموزّع"]]
        gpu --> director
    end
    yours -->|"بقدر ما تتحمل الشبكة"| fast(["المشاهدون"])
    yours -->|"نسخة أخف"| slow(["مشاهد شبكته بطيئة"])
    fast -.->|"ما بقي من سعة"| yours
    slow -.->|"ما بقي من سعة"| yours
```

- **نوعان من الصور.** تحتاج الحروف إلى كل نقطة، وتحتاج الألعاب إلى ستين صورة في الثانية. يراقب LANlah ما يُعرض وينتقل بينهما وحده.
- **أحدث صيغة يستطيع كل المشاهدين عرضها.** يأتي AV1 مع LANlah، فهو يعمل دائمًا. ويُستخدم HEVC وH.264 حيث تكون بطاقات الرسومات عند الطرفين أقدر عليهما.
- **عشر مرات في الثانية** ينظر الموزّع إلى ما تتحمله كل شبكة، ويخبر المرمّز كم بتًا لديه.
- **في أبكر وقت ممكن.** لكل صورة مسارها الخاص، فلا تعطل صورة ضائعة ما بعدها، ولا يُؤخَّر شيء عمدًا.
- لا تُلتقط الشاشة ولا تُرمّز ما دام لا أحد يشاهد، ولا تصل صورة إلى من لم يطلبها.

### رسائل بلا خادم

المحادثة ليست قائمة رسائل، بل سجل عمليات: *كُتبت رسالة*، *عُدّلت*، *أُضيف تفاعل*، *انضم عضو*. ويرقّم كل كاتب عملياته ويوقّعها بنفسه. ولهذا

- يعرف كل جهاز ما ينقص الآخر بمقارنة رقم واحد لكل كاتب،
- يمكن أن تأتي الرسالة من أي عضو، لأن توقيعها يثبت من كتبها،
- تؤدي العمليات نفسها إلى المحادثة نفسها، بأي ترتيب وصلت.

وساعات الأجهزة لا تتطابق تمامًا أبدًا، لذلك يستخدم LANlah ساعات منطقية هجينة. تبدو كالوقت العادي، لكن الرد يأتي دائمًا بعد ما يرد عليه.

### النافذة

لا متصفح داخل LANlah. فهو يرسم نافذته بنفسه، على بطاقة الرسومات التي تختارها، ولا يرسم إلا حين يتغير شيء: بمكتبتي [iced](https://iced.rs) و[wgpu](https://wgpu.rs)، عبر Direct3D 12 أو Vulkan أو Metal أو OpenGL. أما حقول الكتابة التي تمزج العربية بالإنجليزية، والواجهة المعكوسة، والخط، والقوائم التي تحفظ مكانك بينما تصل رسائل فوقه وتحته، فمن صنعه هو.

ولا تنتظر النافذة الشبكة ولا القرص أبدًا، لأن كل ما عدا الرسم يجري في محرك له مسارات تنفيذ خاصة به.

## الصيغ والمعايير

الأحدث مما يعمل فعلًا عند الطرفين، والأقدم حيث لا تزال هناك حاجة إليه.

| الغرض | ما يُستخدم | التفاصيل |
|---|---|---|
| **النقل** | QUIC ‏([RFC 9000](https://www.rfc-editor.org/rfc/rfc9000)) فوق UDP | اتصال واحد بين كل شخصين. تنتقل الأصوات في حزم مستقلة ([RFC 9221](https://www.rfc-editor.org/rfc/rfc9221))، وما عداها في مسارات |
| **التشفير** | TLS 1.3 ‏([RFC 8446](https://www.rfc-editor.org/rfc/rfc8446)) | تبادل المفاتيح X25519MLKEM768 المصمم ليصمد أمام الحواسيب الكمية أيضًا |
| **الهوية** | Ed25519 بمفاتيح عامة مجردة ([RFC 7250](https://www.rfc-editor.org/rfc/rfc7250)) | بلا شهادات، ولا جهة تُسأل |
| **التحكم في الازدحام** | خاص به، يعتمد على التأخير | يُبقي الطوابير عند بضعة أجزاء من ألف من الثانية |
| **الصوت** | Opus ‏([RFC 6716](https://www.rfc-editor.org/rfc/rfc6716)) | ‏48 kHz، من 16 إلى 128 kbit/s، وحزم من 10 إلى 60 ms. والمعتاد 64 kbit/s و20 ms |
| **صوت الشاشة** | Opus مجسّم | من 64 إلى 256 kbit/s |
| **الصدى والضجيج والعلو** | معالجة الصوت من WebRTC بلغة Rust | تميّز RNNoise الكلام من كل ما سواه |
| **الصوت المتأخر والمفقود** | NetEq، المخزن المؤقت من WebRTC | واحد لكل شخص |
| **النصوص على الشاشة** | AV1 بصيغة 4:4:4 | مكتبة libaom بأدواتها المخصصة للشاشات |
| **الحركة على الشاشة** | AV1 أو HEVC أو H.264 بصيغة 4:2:0 | مرمّز بطاقة الرسومات |
| **عرض الصور** | rav1d لصيغة AV1، والنظام لصيغتي HEVC وH.264 | ‏rav1d هو dav1d بلغة Rust |
| **الرسائل** | [postcard](https://postcard.jamesmunns.com/wire-format) موقّعة بـ Ed25519 | تتجاوز الإصدارات الأقدم ما لا تعرفه |
| **البصمات** | BLAKE3 | تُسمّى بها كل رسالة وكل محادثة |
| **السجل والبحث** | SQLite مع FTS5 | البحث بثلاثيات الحروف يجد أي جزء من الكلمة، وهذا ما تحتاجه العربية |
| **الإعدادات** | TOML | يمكن قراءتها وتغييرها بأي محرر |
| **العثور على الأشخاص** | نداء خاص به من 42 بايتًا | نداء عام أو متعدد الوجهات، أو Tailscale، أو عنوان |

**لماذا لا يزال H.264 موجودًا وهو بهذا القدم؟** لأن بطاقات الرسومات في كثير من الأجهزة لا تستطيع ترميز ما هو أحدث بسرعة تكفي لعبة. وحالما يستطيع كل المشاهدين عرض HEVC أو AV1، فهو ما يصلهم.

## ما يفعله كل نظام بطريقته

| | Windows | macOS | Linux |
|---|---|---|---|
| **اختيار ما يُعرض** | قائمة بصور صغيرة | نافذة النظام | نافذة سطح المكتب على Wayland، وقائمة على X11 |
| **الالتقاط** | Desktop Duplication وWindows Graphics Capture | ScreenCaptureKit | PipeWire على Wayland، وذاكرة مشتركة على X11 |
| **ترميز الحركة** | Media Foundation | VideoToolbox | المعالج، [حتى الآن](https://github.com/Alyaqdhans/LANlah/issues/45) |
| **صوت الشاشة** | WASAPI للبرامج المعنية | ScreenCaptureKit | PipeWire أو PulseAudio |
| **الميكروفون والسماعات** | WASAPI | Core Audio | PipeWire أو PulseAudio أو ALSA |
| **رسم النافذة** | Direct3D 12 وVulkan وOpenGL | Metal | Vulkan وOpenGL |
| **زر التحدث واللعبة في المقدمة** | نعم | نعم | [ليس بعد](https://github.com/Alyaqdhans/LANlah/issues/29) |

على Windows وmacOS لا تغادر الصورة بطاقة الرسومات من الشاشة حتى المرمّز.

## بالأرقام

**كم تتأخر الأشياء؟** نسخ حقيقية من البرنامج، لكل منها شبكة بطيئة كشبكات البيوت. والأرقام بأجزاء الألف من الثانية من ميكروفون شخص أو شاشته إلى سماعات غيره أو نافذته، دون الأجهزة نفسها. الرقم الأول هو المعتاد، والثاني لا يتجاوزه إلا 5٪، وكلاهما لمن واجه أكبر صعوبة:

| اللقاء | الأصوات | الصور | الصور لكل مشاهد |
|---|---|---|---|
| شبكة محلية، 4 أشخاص، شاشتان | 69، 71 | 39، 57 | 12 Mbit/s |
| رفع 20 Mbit/s وتنزيل 50، ‏4 أشخاص، شاشتان | 85، 85 | 67، 124 | من 3.5 إلى 4.7 Mbit/s |
| الشبكة نفسها، 5 أشخاص يعرضون جميعًا | 119، 124 | 97، 200 | من 2.3 إلى 2.6 Mbit/s |
| شبكة لاسلكية واحدة، 5 أشخاص، 3 شاشات | 79، 90 | 114، 165 | من 3.1 إلى 3.2 Mbit/s |
| واحد من 3 مشاهدين لديه 4 Mbit/s فقط | 94، 94 | 87، 101 | 3.3 و12.2 Mbit/s |

ولم يفقد أي صوت شيئًا يمكن سماعه. يعيد [`scripts/meeting.py`](scripts/meeting.py) هذه التجربة على أي جهاز Linux.

**صوت بجانب كل ما سواه.** الزمن الذي تحتاجه 99٪ من حزمه على الأكثر، في شبكة مُحاكاة تعمل فيها شيفرة QUIC الحقيقية:

| الحالة | الطريق وحده | LANlah | التحكم المعتاد في الازدحام |
|---|---|---|---|
| رفع 10 Mbit/s مع فيديو وملف | 20 ms | 25 ms | 272 ms |
| ‏5 أشخاص، مقطعا فيديو، 3 ملفات | 16 ms | من 21 إلى 25 ms | حتى 286 ms |
| ‏3 مشاهدين يطلبون أكثر مما يتحمله الخط | 20 ms | 34 ms | 106 ms |

**كم يكلّف؟** على حاسوب محمول بمعالج Intel Core i7-10750H وبطاقته المدمجة:

| ماذا | كم |
|---|---|
| المثبّت | 13 ميغابايت |
| المعالج حين لا يحدث شيء | 0٪ |
| المعالج في محادثة صوتية أو أثناء مشاهدة شاشة | من 10 إلى 20٪ من نواة واحدة |
| الذاكرة أثناء مشاهدة شاشة | من 160 إلى 195 ميغابايت |

## الأمان والخصوصية

| ما هو محمي | كيف؟ |
|---|---|
| كل ما هو في الطريق | TLS 1.3 بمفاتيح جديدة لكل اتصال، وتبادل مفاتيح مصمم ليصمد أمام الحواسيب الكمية |
| من تحادثه | يثبت كل شخص أنه يملك المفتاح الذي هو هويته، ولا يغادر المفتاح جهازه |
| الرسائل التي ينقلها غير كاتبها | موقّعة من كاتبها، فلا يستطيع أحد تغييرها |
| جهازك | إذا وصلت من أحدهم صورة تالفة أو صوت تالف توقفت الصورة أو الصوت، لا البرنامج |
| البرنامج نفسه | يُبنى على GitHub من هذه الشيفرة، مع بصمات و[شهادات منشأ](https://docs.github.com/en/actions/concepts/security/artifact-attestations) |

- **لا شيء يُجمع.** لا قياس استخدام ولا تحليلات ولا تقارير أعطال، ولا خادم يمكن أن يُسأل.
- السجل على قرصك غير مشفّر. استخدم تشفير نظامك إن كنت تحتاج إلى ذلك.
- على شبكة عامة أوقف خيار ظهورك لمن حولك في صفحة الشبكة، فلا يجدك إلا من تعرفهم.

يثبت الأمر التالي أن ملفًا نزّلته بُني من هذه الشيفرة. ويقول [ملف الأمان](SECURITY.md) ما هو محمي وما ليس كذلك، وكيف تبلّغ عن مشكلة.

</div>

```sh
gh attestation verify <file> --repo Alyaqdhans/LANlah
```

<div dir="rtl">

## الإعدادات

| الصفحة | ما فيها |
|---|---|
| **أنت** | الاسم، وسطر عنك، وهويتك |
| **المظهر** | اللغة، فاتح أو داكن، الورق، لون الخط، الحجم، المسافة بين الرسائل، الساعة، الحركة |
| **الدردشة** | ماذا يفعل Enter، وإشعارات القراءة، وهل يرى الآخرون أنك تكتب، وأزرار التنسيق |
| **الصوت** | الميكروفون والسماعات والعلو وتجربة، ومتى يُسمع صوتك ومن أي علو، وزر التحدث، والصدى والضجيج والتسوية، ومعدل البت وطول الحزم والمخزن المؤقت |
| **العرض** | نص أو حركة، والارتفاع، والصور في الثانية، ومعدل البت، والمؤشر، والصوت ومعدله، وهل تبقى النوافذ في المقدمة |
| **الرسومات** | قائمة البطاقات، وواجهة الرسومات، وهل ينتظر الشاشة |
| **الشبكة** | الظهور، والشبكات المستخدمة، والعناوين، والمنافذ |
| **حول** | الإصدار، ومجلد كل البيانات، ورخص كل ما في الداخل |

يسري كل تغيير فورًا، ما عدا بطاقة الرسومات، ويُحفظ كل شيء في ملف [TOML](https://toml.io) واحد.

<details>
<summary><b>من سطر الأوامر</b></summary>

يحفظ `lanlah --data` متبوعًا باسم مجلد كل شيء في ذلك المجلد، فيمكن تشغيل عدة نسخ جنبًا إلى جنب لكل منها مجلده. ويطبع `lanlah --version` رقم الإصدار، و`lanlah --help` كل الخيارات.

</details>

<details>
<summary><b>أين بياناتك؟</b></summary>

| النظام | البيانات | الإعدادات |
|---|---|---|
| Windows | `%LOCALAPPDATA%\LANlah\data` | `%APPDATA%\LANlah\config` |
| macOS | `~/Library/Application Support/LANlah` | المجلد نفسه |
| Linux | `~/.local/share/lanlah` | `~/.config/lanlah` |

الملف `identity.key` هو أنت. انسخه إلى جهازك الجديد لتبقى الشخص نفسه، ولا تعطه لأحد.

</details>

## ابنِه بنفسك

تحتاج إلى [Rust](https://rustup.rs) و[CMake](https://cmake.org) و[NASM](https://nasm.us) وPerl ومترجم للغة C.

| النظام | ما تثبّته إلى جانب Rust |
|---|---|
| Windows | Visual Studio Build Tools وCMake وNASM. ويأتي Perl مع Git |
| macOS | Command Line Tools، ثم `brew install cmake nasm` |
| Debian وUbuntu | `sudo apt install build-essential cmake nasm libasound2-dev` |

</div>

```sh
git clone https://github.com/Alyaqdhans/LANlah
cd LANlah
cargo run --release
```

<div dir="rtl">

ولتجربته وحدك، دع أربعة أشخاص مُحاكين ينضمون إليك. يكتبون ويتحدثون ويعرضون شيئًا:

</div>

```sh
cargo run --package lanlah-engine --example company friends
```

<div dir="rtl">

## أين تجد الأشياء

يتكون LANlah من ثماني حزم، لا يعرف كل منها إلا ما تحته، فيمكن قراءة كل حزمة واختبارها وحدها.

| الحزمة | ما تفعله |
|---|---|
| [`lanlah-app`](crates/lanlah-app) | النافذة |
| [`lanlah-engine`](crates/lanlah-engine) | كل ما يفعله LANlah، دون نافذة |
| [`lanlah-net`](crates/lanlah-net) | العثور على الأشخاص، والاتصالات، والتحكم في الازدحام، ومن تصله أي صور |
| [`lanlah-audio`](crates/lanlah-audio) | تسجيل الصوت وتنقيته وترميزه وإصلاحه وتشغيله |
| [`lanlah-video`](crates/lanlah-video) | التقاط الشاشات وترميزها وفك ترميزها |
| [`lanlah-store`](crates/lanlah-store) | السجل وجهات الاتصال والبحث |
| [`lanlah-shield`](crates/lanlah-shield) | يُبقي البرنامج يعمل إذا تعثّر مفكك الترميز بما أرسله غيرك |
| [`lanlah-wire`](crates/lanlah-wire) | المعرّفات والمفاتيح والعمليات الموقّعة والرسائل |

| المجلد | ما فيه |
|---|---|
| [`docs`](docs) | [الدليل](docs/guide.md) و[بنية البرنامج](docs/architecture.md) و[البروتوكول](docs/protocol.md) و[التصميم](docs/design.md)، بالإنجليزية |
| [`packaging`](packaging) | المثبّتات والحزم لكل نظام |
| [`scripts`](scripts) | اختبارات بنوافذ حقيقية وشبكات حقيقية |
| [`assets`](assets) | الخطوط والأيقونات ورخصها |

## كيف يُختبر

يفعل GitHub هذا على Windows وmacOS وLinux مع كل تغيير:

- **أكثر من 300 اختبار،** بعضها بمدخلات عشوائية لكل ما يجب أن يصح مع أي مدخل.
- **نسخ كاملة يتحدث بعضها إلى بعض.** ميكروفوناتها في الذاكرة فقط. لكل منها نغمة، ويصغي الاختبار ليعرف من يُسمع. وما تعرضه كثبان رملية في زاويتها رقم يقول أي صورة وصلت.
- **27 شبكة مُحاكاة** لها سرعات ومخازن وتأخير وفقد وتوقفات، وتمر فيها الدقيقة في لحظة.
- **جولة في البرنامج الحقيقي** باللغتين مع أربعة أشخاص مُحاكين، تلتقط 47 صورة.
- قواعد الكتابة والتنسيق، ورخص كل المكتبات ومشكلاتها المعروفة.

وقبل نشر أي إصدار تُبنى كل حزمة وتُثبّت وتُشغّل ثم تُزال.

## خطة العمل

| الإصدار | ما يأتي به | |
|---|---|---|
| [0.1.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.1.0) | الدردشة | صدر |
| [0.2.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.2.0) | الصوت | صدر |
| [0.2.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.2.1) | حزم RPM وMSI | صدر |
| [0.3.0](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.3.0) | عرض الشاشة | صدر |
| [0.3.1](https://github.com/Alyaqdhans/LANlah/releases/tag/v0.3.1) | متابعة حية للاتصالات، والكتابة بصيغة Markdown كاملة | **صدر، وهو الأحدث** |
| [0.4.0](https://github.com/Alyaqdhans/LANlah/milestone/8) | مجموعات تتسلسل رسائلها فلا يستطيع أحد تغييرها، ولحاق بما فات مع إظهار التقدم، وسجل لا يكبر بلا حد، وتصويت على قواعد المجموعة | قيد البناء |
| [0.5.0](https://github.com/Alyaqdhans/LANlah/milestone/4) | ملفات ومجلدات بأي حجم ومن عدة أشخاص معًا، والصور في الدردشة، وحدود فلا يمتلئ قرص أحد | بدأ العمل عليه |
| [0.6.0](https://github.com/Alyaqdhans/LANlah/milestone/5) | الإشعارات، وأيقونة بجانب الساعة، وأزرار تعمل في كل مكان، والتنبيه إلى الإصدارات الجديدة، ونقل هويتك | مخطط له |

تتابع [المسألة 33](https://github.com/Alyaqdhans/LANlah/issues/33) كل خطوة، وتسرد [قائمة التغييرات](CHANGELOG.md) جديد كل إصدار.

## أسئلة

<details>
<summary><b>هل يعمل عبر الإنترنت؟</b></summary>

نعم، من خلال شبكة افتراضية مثل Radmin VPN أو Tailscale أو ZeroTier. أما وحده فلا يعبر LANlah موجّهي بيتين، لأن ذلك يحتاج إلى خادم بينهما.

</details>

<details>
<summary><b>كم شخصًا يستطيع أن يتحدث؟ وكم يستطيع أن يشاهد؟</b></summary>

يرسل كل شخص إلى كل شخص مباشرة، فسرعة الرفع عند كل منهم هي الحد. يحتاج الصوت إلى نحو 90 kbit/s لكل مستمع، فتكفي 5 Mbit/s لعشرات منهم. وتحتاج الشاشة إلى ما بين 2 و12 Mbit/s لكل مشاهد. ولا يكاد ذلك يهم في الشبكة المحلية، أما عبر إنترنت المنزل فمشاهدان إلى أربعة عدد واقعي.

</details>

<details>
<summary><b>هل هناك إصدار للهواتف؟</b></summary>

لا، وليس مخططًا له. LANlah برنامج لسطح المكتب.

</details>

<details>
<summary><b>هل يجب أن يكون لدينا جميعًا الإصدار نفسه؟</b></summary>

لا، يمكن أن تختلف الإصدارات. يتجاوز الأقدم ما لا يعرفه: من لديه 0.2 يتحدث معك ويكتب إليك، لكنه لا يرى شاشتك.

</details>

<details>
<summary><b>ماذا يحدث إذا حذف أحد رسالة؟</b></summary>

تختفي عند كل من يصل ذلك إلى نسخته من LANlah. لكن كما في أي مكان آخر، لا يستطيع أحد أن يستعيد ما قرأه غيره أو نسخه.

</details>

<details>
<summary><b>هل أستطيع أن أكون الشخص نفسه على جهازين؟</b></summary>

واحدًا بعد الآخر، بنسخ `identity.key`. لا في الوقت نفسه.

</details>

<details>
<summary><b>أي واجهة رسومات أختار؟</b></summary>

لا تختر شيئًا، فالخيار التلقائي يأخذ أفضل ما يعمل. وإن ارتعشت النافذة أو بقيت سوداء فجرّب غيره في صفحة الرسومات.

</details>

## المساعدة والمساهمة

- **شيء لا يعمل:** انظر في [الدليل](docs/guide.md#when-something-does-not-work)، ثم [افتح مسألة](https://github.com/Alyaqdhans/LANlah/issues/new/choose).
- **سؤال أو فكرة:** [ابدأ نقاشًا](https://github.com/Alyaqdhans/LANlah/discussions) بالعربية أو الإنجليزية.
- **تريد المساعدة؟** يقول [CONTRIBUTING.md](CONTRIBUTING.md) كيف تبدأ.
- **وجدت ثغرة أمنية؟** أبلغ عنها [بشكل خاص](SECURITY.md) من فضلك.

ونجمة منك تساعد غيرك على العثور على LANlah.

## شكر

يقوم LANlah على عمل كثيرين، منهم أصحاب هذه المشاريع:

| الغرض | المشاريع |
|---|---|
| النافذة | [iced](https://github.com/iced-rs/iced) و[wgpu](https://github.com/gfx-rs/wgpu) |
| الشبكة | [quinn](https://github.com/quinn-rs/quinn) و[rustls](https://github.com/rustls/rustls) و[AWS-LC](https://github.com/aws/aws-lc) و[Tokio](https://tokio.rs) |
| الصوت | [Opus](https://opus-codec.org) و[Sonora](https://github.com/dignifiedquire/sonora) و[NetEq](https://github.com/security-union/videocall-rs) و[nnnoiseless](https://github.com/jneem/nnnoiseless) و[cpal](https://github.com/RustAudio/cpal) |
| الصور | [libaom](https://aomedia.googlesource.com/aom) و[rav1d](https://github.com/memorysafety/rav1d) |
| السجل | [SQLite](https://sqlite.org) و[rusqlite](https://github.com/rusqlite/rusqlite) |
| الحروف | [Kufam](https://github.com/originaltype/kufam) و[IBM Plex](https://github.com/IBM/plex)، و[Lucide](https://lucide.dev) للأيقونات، و[Twemoji](https://github.com/jdecked/twemoji) للرموز التعبيرية برخصة [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |

تأتي [رخص الخطوط والأيقونات](assets/fonts/licenses) معها، وفي كل حزمة رخص كل ما في داخلها.

## الرخصة

حقوق النشر © 2026 Alyaqdhans. ‏LANlah برنامج حر: لك أن تستخدمه وتشاركه وتعدّله وفق [رخصة GNU العمومية العامة](LICENSE)، الإصدار 3 أو أي إصدار بعده. ومن يوزّعه، معدَّلًا كان أو كما هو، يوزّع معه شيفرته المصدرية بالشروط نفسها، فيبقى LANlah مفتوحًا دائمًا. وهو يأتي بلا أي ضمان. أما الإصدارات قبل 0.3.0 فهي برخصة MIT.

</div>
