//! The page of the settings about voices.

use iced::Fill;
use iced::widget::{Column, Space, container};
use lanlah_engine::settings::{Activation, Made, Noise, Voice};
use lanlah_engine::{Device, Effort, Side as End, Trouble};
use lanlah_keys::Reach;
use lanlah_plugins::needs::Need;

use super::settings::{
    Sections, change, choice, heading, setting, spaced, texts, toggle, with_ours,
};
use super::{Deed, connections, keys, menus};
use crate::app::keys::Act;
use crate::app::preferences::{self, Change, Page};
use crate::app::voice::Action;
use crate::app::{App, Message};
use crate::ui::controls::{decision, many, segmented};
use crate::ui::fold::{Fold, named};
use crate::ui::i18n::{self, Phrase};
use crate::ui::icons;
use crate::ui::line::Line;
use crate::ui::pile::Pile;
use crate::ui::slider::Slider;
use crate::ui::theme::{NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, gap};

/// The threshold to begin with, in decibels.
const THRESHOLD: i8 = -42;
/// The buffer to begin with, in milliseconds.
const BUFFER: u16 = 60;

pub(super) fn page(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let mut sections = vec![heading(ui, Phrase::MicrophoneTitle, None)];
    sections.extend(microphone(app));
    sections.push(heading(ui, Phrase::WhenHeard, None));
    sections.extend(activation(app));
    sections.push(Space::new().height(18.0).into());
    sections.extend(cleaning(app));
    sections.push(heading(ui, Phrase::SpeakersTitle, None));
    sections.extend(speakers(app));
    let hint = Some(Phrase::SoundQualityHint);
    sections.push(heading(ui, Phrase::SoundQuality, hint));
    sections.extend(quality(app));
    sections.extend(arrivals(app));
    sections
}

fn microphone(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let phrase = if app.voice.is_trying {
        Phrase::StopTrial
    } else {
        Phrase::StartTrial
    };
    let trial = Some(Message::Voice(Action::Try));
    let trial = decision(ui, None, ui.say(phrase), app.voice.is_trying, trial);
    vec![
        devices(app, End::Microphone),
        setting(app, Phrase::HowLoudYouAre, None, gain(app)),
        setting(
            app,
            Phrase::TryMicrophone,
            Some(Phrase::TryMicrophoneHint),
            trial,
        ),
    ]
}

/// How loud the user is for the others, and right now.
fn gain(app: &App) -> Element<'_, Message> {
    let (ui, gain) = (&app.ui, app.settings.voice.gain);
    let slider = Slider::new(ui, 0.0..=200.0, 5.0, gain.into(), |percent| {
        change(Change::Gain(percent as u16))
    });
    let slider = slider.usual(100.0).sound(app.voice.ears.microphone.clone());
    with_number(ui, slider, &format!("{gain} %"))
}

/// How loud everybody else is.
fn volume(app: &App) -> Element<'_, Message> {
    let (ui, volume) = (&app.ui, app.settings.voice.volume);
    let slider = Slider::new(ui, 0.0..=200.0, 5.0, volume.into(), |percent| {
        change(Change::Volume(percent as u16))
    });
    with_number(ui, slider.usual(100.0), &format!("{volume} %"))
}

/// How much of the noise can be removed, by LANlah or by a plugin, and which of that is chosen.
fn levels(app: &App) -> Vec<(String, bool, Message)> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    let models = app.plugins.voices(true);
    let models = models.into_iter();
    // Without its plugin, LANlah does the work by itself.
    let is_added = voice.noise == Noise::Added
        && models
            .clone()
            .any(|(made, ..)| Some(&made) == voice.model.as_ref());
    let noises = [
        (Phrase::NoiseKept, Noise::Kept),
        (Phrase::NoiseSteady, Noise::Steady),
        (Phrase::NoiseMost, Noise::Most),
        (Phrase::NoiseEverything, Noise::Everything),
    ];
    let noises = noises.into_iter().map(|(phrase, noise)| {
        let is_usual = noise == Noise::Everything && voice.noise == Noise::Added;
        let is_chosen = voice.noise == noise || is_usual && !is_added;
        let choose = change(Change::Noise(noise));
        (ui.say(phrase).to_owned(), is_chosen, choose)
    });
    let models = models.map(|(made, _, model)| {
        let is_chosen = is_added && voice.model.as_ref() == Some(&made);
        let label = model.label.say(ui.lang.code()).to_owned();
        (label, is_chosen, change(Change::Model(made)))
    });
    noises.chain(models).collect()
}

/// What is done to the sound of the microphone.
fn cleaning(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    let title = ui.say(Phrase::NoiseTitle);
    let hint = Some(ui.say(Phrase::NoiseTitleHint));
    // So many phrases do not fit next to an explanation.
    let noise = Column::new()
        .push(texts(ui, title, hint))
        .push(many(ui, levels(app)))
        .push(Fold::new(effort(app)))
        .align_x(ui.start());
    let mut sections = vec![
        toggle(
            ui,
            Phrase::RemoveEcho,
            Some(Phrase::RemoveEchoHint),
            voice.echo,
            Change::Echo,
        ),
        toggle(
            ui,
            Phrase::EvenVoice,
            Some(Phrase::EvenVoiceHint),
            voice.level,
            Change::EvenVoice,
        ),
        named(Phrase::NoiseTitle, spaced(noise)),
    ];
    sections.extend(effects(app));
    sections
}

/// What plugins can do to the voice of the user once the noise is gone.
fn effects(app: &App) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let effects = app.plugins.voices(false);
    if effects.is_empty() {
        return None;
    }
    let chosen = app.settings.voice.effect.as_ref();
    let is_there = effects.iter().any(|(made, ..)| Some(made) == chosen);
    let none = (
        ui.say(Phrase::NoEffect).to_owned(),
        !is_there,
        change(Change::Effect(None)),
    );
    let effects = effects.into_iter().map(|(made, _, effect)| {
        let label = effect.label.say(ui.lang.code()).to_owned();
        let is_chosen = chosen == Some(&made);
        (label, is_chosen, change(Change::Effect(Some(made))))
    });
    let title = ui.say(Phrase::EffectTitle);
    let hint = Some(ui.say(Phrase::EffectHint));
    let effort = app.voice.effect_effort.filter(|_| is_there);
    let content = Column::new()
        .push(texts(ui, title, hint))
        .push(many(ui, [none].into_iter().chain(effects)))
        .push(Fold::new(
            chosen.and_then(|chosen| about(app, chosen, effort)),
        ))
        .align_x(ui.start());
    Some(named(Phrase::EffectTitle, spaced(content)))
}

/// Something from a plugin that works on the voice: why it does not, or what it takes.
fn about<'a>(app: &App, made: &Made, effort: Option<Effort>) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let resident = app.plugins.resident(&made.plugin);
    let is_allowed = resident.is_some_and(|resident| resident.grants.has(Need::OwnVoice));
    let text = if let Some(why) = app.plugins.faults.get(made) {
        i18n::tell(ui.lang, Phrase::MachineUnusable, &i18n::isolate(why), "")
    } else if resident.is_some() && !is_allowed {
        ui.say(Phrase::MachineForbidden).to_owned()
    } else if effort.is_some_and(|effort| effort.has_failed) {
        ui.say(Phrase::MachineFailed).to_owned()
    } else if effort.is_some_and(|effort| effort.is_too_much) {
        ui.say(Phrase::MachineTooMuch).to_owned()
    } else {
        let effort = effort.filter(|_| app.settings.appearance.details)?;
        let share = i18n::isolate(&format!("{:.0} %", effort.share * 100.0));
        i18n::tell(ui.lang, Phrase::NoiseEffort, &share, "")
    };
    let text = ui.paragraph(&text, size::SMALL, ui.colors.muted);
    Some(container(text).padding([6.0, 0.0]).into())
}

/// What it takes to remove everything, for whoever wants to know, or if it is too much.
fn effort(app: &App) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    if voice.noise == Noise::Added
        && let Some(model) = &voice.model
    {
        return about(app, model, app.voice.effort);
    }
    let effort = app.voice.effort?;
    if voice.noise != Noise::Everything {
        return None;
    }
    let text = if effort.is_too_much {
        ui.say(Phrase::NoiseTooMuch).to_owned()
    } else if app.settings.appearance.details {
        let share = i18n::isolate(&format!("{:.0} %", effort.share * 100.0));
        i18n::tell(ui.lang, Phrase::NoiseEffort, &share, "")
    } else {
        return None;
    };
    let text = ui.paragraph(&text, size::SMALL, ui.colors.muted);
    Some(container(text).padding([6.0, 0.0]).into())
}

fn speakers(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    let mut sections = vec![
        devices(app, End::Speakers),
        setting(app, Phrase::HowLoudOthersAre, None, volume(app)),
    ];
    let sounds = app.offered_sounds();
    if !sounds.is_empty() {
        let sounds = with_ours(app, sounds, Change::Sounds);
        let hint = Some(Phrase::SoundsHint);
        sections.push(choice(app, Phrase::SoundsTitle, hint, sounds));
    }
    let (clicks, hint) = (voice.clicks, Some(Phrase::ClicksHint));
    sections.push(toggle(
        ui,
        Phrase::ClicksTitle,
        hint,
        clicks,
        Change::Clicks,
    ));
    sections
}

/// How much of the network a voice takes, and how long it is held back.
fn quality(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    let bitrates = Voice::BITRATES.map(|kilobits| {
        let is_chosen = voice.bitrate == kilobits;
        let message = change(Change::Bitrate(kilobits));
        (kilobits.to_string(), is_chosen, message)
    });
    let packets = Voice::PACKETS.map(|milliseconds| {
        let is_chosen = voice.packet == milliseconds;
        let message = change(Change::Packet(milliseconds));
        (milliseconds.to_string(), is_chosen, message)
    });
    let mut sections = vec![
        words(ui, bitrates),
        toggle(
            ui,
            Phrase::AdaptVoice,
            Some(Phrase::AdaptVoiceHint),
            voice.adapts,
            Change::AdaptVoice,
        ),
        setting(
            app,
            Phrase::PacketLength,
            Some(Phrase::PacketLengthHint),
            segmented(ui, packets),
        ),
        toggle(
            ui,
            Phrase::AutomaticBuffer,
            Some(Phrase::AutomaticBufferHint),
            voice.buffer.is_none(),
            |on| Change::Buffer((!on).then_some(BUFFER)),
        ),
    ];
    if let Some(buffer) = voice.buffer {
        let range = Voice::BUFFERS;
        let range = f32::from(*range.start())..=f32::from(*range.end());
        let slider = Slider::new(ui, range, 10.0, buffer.into(), |milliseconds| {
            change(Change::Buffer(Some(milliseconds as u16)))
        });
        let slider = with_number(ui, slider, &format!("{buffer} ms"));
        sections.push(setting(app, Phrase::LeastBuffer, None, slider));
    }
    sections
}

/// Choices on a line of their own.
fn words<'a>(
    ui: &Ui,
    choices: impl IntoIterator<Item = (impl Into<String>, bool, Message)>,
) -> Element<'a, Message> {
    ui.row([segmented(ui, choices), gap()]).into()
}

/// A slider with its value next to it.
fn with_number<'a>(ui: &Ui, slider: Slider<'a, Message>, number: &str) -> Element<'a, Message> {
    let number = Line::new(i18n::isolate(number))
        .color(ui.colors.muted)
        .fill(ui.end());
    let number = container(number).width(62.0);
    ui.row([slider.into(), number.into()]).spacing(12.0).into()
}

/// The microphones or speakers to choose from.
fn devices(app: &App, end: End) -> Element<'_, Message> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    let mut rows = Pile::new().width(Fill);
    if let Some(trouble) = app.voice.troubles.get(&end) {
        let phrase = match trouble {
            Trouble::Missing => Phrase::TroubleMissing,
            Trouble::Forbidden => Phrase::TroubleForbidden,
            Trouble::Busy => Phrase::TroubleBusy,
            Trouble::Broken => Phrase::TroubleBroken,
        };
        let line = Line::new(ui.say(phrase)).color(ui.colors.bad);
        let line = container(line.fill(ui.start())).padding([6.0, 0.0]);
        rows = rows.push(named(trouble, line));
    }
    let Some(devices) = &app.voice.devices else {
        let line = Line::new(ui.say(Phrase::DevicesLoading)).color(ui.colors.muted);
        let line = container(line.fill(ui.start())).padding([10.0, 0.0]);
        return rows.push(named(Phrase::DevicesLoading, line)).into();
    };
    let (found, usual, chosen) = match end {
        End::Microphone => (
            &devices.microphones,
            &devices.usual_microphone,
            &voice.microphone,
        ),
        End::Speakers => (&devices.speakers, &devices.usual_speakers, &voice.speakers),
    };
    let pick = move |id: Option<String>| {
        change(match end {
            End::Microphone => Change::Microphone(id),
            End::Speakers => Change::Speakers(id),
        })
    };
    let nobody = ui.say(Phrase::NoDevices).to_owned();
    let usual = device(
        ui,
        ui.say(Phrase::UsualDevice),
        Some(usual.clone().unwrap_or(nobody)),
        chosen.is_none(),
        pick(None),
    );
    rows = rows.push(named(Phrase::UsualDevice, usual));
    let is_chosen = |device: &Device| chosen.as_ref() == Some(&device.id);
    for one in found {
        let message = pick(Some(one.id.clone()));
        let row = device(ui, &one.name, None, is_chosen(one), message);
        rows = rows.push(named(&one.id, row));
    }
    if chosen.is_some() && !found.iter().any(is_chosen) {
        let hint = container(ui.hint(Phrase::DeviceAway)).padding([4.0, 0.0]);
        rows = rows.push(named(Phrase::DeviceAway, hint));
    }
    rows.into()
}

/// What the button for the microphone or for the headphones offers: which one it is, how loud
/// it is, and the way to everything else.
pub(super) fn menu(app: &App, end: End) -> Vec<Element<'_, Message>> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    let inset = |content| {
        container(content)
            .padding(ui.pad(0.0, 18.0, 6.0, 18.0))
            .into()
    };
    let title = |phrase| menus::title(ui, phrase);
    let small = |text: &str| Line::new(text).size(size::SMALL).color(ui.colors.muted);
    let (name, chosen) = match end {
        End::Microphone => (Phrase::MicrophoneTitle, &voice.microphone),
        End::Speakers => (Phrase::SpeakersTitle, &voice.speakers),
    };
    let pick = move |id: Option<String>| {
        change(match end {
            End::Microphone => Change::Microphone(id),
            End::Speakers => Change::Speakers(id),
        })
    };
    let mut items = vec![title(name)];
    if let Some(devices) = &app.voice.devices {
        let (found, usual) = match end {
            End::Microphone => (&devices.microphones, &devices.usual_microphone),
            End::Speakers => (&devices.speakers, &devices.usual_speakers),
        };
        let first = ui.say(Phrase::UsualDevice);
        items.push(menus::option(ui, first, chosen.is_none(), pick(None)));
        let usual = usual.as_deref().unwrap_or(ui.say(Phrase::NoDevices));
        let usual = small(&i18n::embed(usual)).fill(ui.start());
        items.push(
            container(usual)
                .padding(ui.pad(0.0, 18.0, 6.0, 52.0))
                .into(),
        );
        items.extend(found.iter().map(|device| {
            let is_chosen = chosen.as_ref() == Some(&device.id);
            let label = i18n::embed(&device.name);
            menus::option(ui, &label, is_chosen, pick(Some(device.id.clone())))
        }));
    } else {
        items.push(inset(small(ui.say(Phrase::DevicesLoading)).into()));
    }
    items.push(menus::space());
    match end {
        End::Microphone => {
            items.extend([title(Phrase::HowLoudYouAre), inset(gain(app))]);
            items.push(title(Phrase::WhenHeard));
            let moments = moments(app).into_iter();
            items.extend(
                moments.map(|(label, is_chosen, message)| {
                    menus::option(ui, label, is_chosen, message)
                }),
            );
        }
        End::Speakers => items.extend([title(Phrase::HowLoudOthersAre), inset(volume(app))]),
    }
    items.push(menus::space());
    let all = Message::Preferences(preferences::Action::Open(Page::Voice));
    items.push(Deed::new(icons::SETTINGS, Phrase::MoreSettings, all).in_menu(ui));
    items
}

/// What the button for noise offers: how much of it goes, what else is done to the voice of the
/// user, and the way to everything else.
pub(super) fn noise(app: &App) -> Vec<Element<'_, Message>> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    let inset = |content| container(content).padding([0.0, 18.0]).into();
    let mut items = vec![menus::title(ui, Phrase::NoiseTitle)];
    let levels = levels(app).into_iter();
    items.extend(
        levels.map(|(label, is_chosen, message)| menus::option(ui, &label, is_chosen, message)),
    );
    items.push(Fold::new(effort(app).map(inset)).into());
    items.push(menus::space());
    let echo = Change::Echo as fn(bool) -> Change;
    for (phrase, is_on, changed) in [
        (Phrase::RemoveEcho, voice.echo, echo),
        (Phrase::EvenVoice, voice.level, Change::EvenVoice),
    ] {
        items.push(inset(toggle(ui, phrase, None, is_on, changed)));
    }
    items.push(menus::space());
    let all = Message::Preferences(preferences::Action::Open(Page::Voice));
    items.push(Deed::new(icons::SETTINGS, Phrase::MoreSettings, all).in_menu(ui));
    items
}

/// A microphone or speakers that can be chosen.
fn device<'a>(
    ui: &Ui,
    name: &str,
    note: Option<String>,
    is_chosen: bool,
    message: Message,
) -> Element<'a, Message> {
    let colors = &ui.colors;
    let mark = if is_chosen {
        colors.line
    } else {
        iced::Color::TRANSPARENT
    };
    let name = Line::new(i18n::embed(name)).font(NAME).color(if is_chosen {
        colors.line
    } else {
        colors.ink
    });
    let note = note.map(|note| {
        Line::new(i18n::embed(&note))
            .size(size::SMALL)
            .color(colors.muted)
            .fill(ui.start())
            .into()
    });
    let end = icons::CHECK.view(18.0, mark).into();
    let rest = note.unwrap_or_else(gap);
    let row = ui.row([name.into(), rest, end]).spacing(14.0);
    Tile::new(row, Look::row(colors))
        .height(42.0)
        .padding(ui.pad(0.0, 14.0, 0.0, 0.0))
        .width(Fill)
        .on_press(message)
        .into()
}

/// When others can hear the user.
fn moments(app: &App) -> [(&'static str, bool, Message); 3] {
    [
        (Phrase::WhenTalking, Activation::Voice),
        (Phrase::WhileHolding, Activation::Key),
        (Phrase::Always, Activation::Always),
    ]
    .map(|(phrase, activation)| {
        (
            app.ui.say(phrase),
            app.settings.voice.activation == activation,
            change(Change::Activation(activation)),
        )
    })
}

/// When others hear the user, and what that takes.
fn activation(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let voice = &app.settings.voice;
    let mut sections = vec![words(ui, moments(app))];
    match voice.activation {
        Activation::Voice => {
            sections.push(toggle(
                ui,
                Phrase::RecogniseVoice,
                Some(Phrase::RecogniseVoiceHint),
                voice.threshold.is_none(),
                |on| Change::Threshold((!on).then_some(THRESHOLD)),
            ));
            if let Some(threshold) = voice.threshold {
                let range = Voice::THRESHOLDS;
                let (least, most) = (f32::from(*range.start()), f32::from(*range.end()));
                let slider = Slider::new(ui, least..=most, 1.0, threshold.into(), |decibels| {
                    change(Change::Threshold(Some(decibels as i8)))
                });
                let slider = slider.meter(app.voice.ears.microphone.clone(), move |loudness| {
                    // Loudness counts from -60 decibels to 0.
                    let decibels = (loudness - 1.0) * 60.0;
                    ((decibels - least) / (most - least)).clamp(0.0, 1.0)
                });
                let slider = with_number(ui, slider, &format!("{threshold} dB"));
                let hint = Some(Phrase::LoudEnoughHint);
                sections.push(setting(app, Phrase::LoudEnough, hint, slider));
            }
        }
        Activation::Key => {
            let hint = match app.keys.reach {
                Reach::Everywhere => Phrase::TalkKeyHint,
                Reach::Asking if app.keys.known.is_some() => Phrase::TalkKeyHintAsked,
                _ => Phrase::TalkKeyHintHere,
            };
            let key = keys::chooser(app, &Act::Talk);
            sections.push(setting(app, Phrase::TalkKey, Some(hint), key));
        }
        Activation::Always => {}
    }
    sections
}

/// How well everybody in the voice of the user arrives.
fn arrivals(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let Some(place) = app.voice.place() else {
        return Vec::new();
    };
    let everybody: Vec<_> = app
        .participants(place)
        .iter()
        .filter_map(|one| Some((one.peer, connections::numbers(app, one.peer)?)))
        .collect();
    let Some((_, names)) = everybody.first() else {
        return Vec::new();
    };
    let is_wide = !super::is_tight(app);
    let cell = |text: &str, text_size| {
        let line = Line::new(text)
            .size(text_size)
            .color(ui.colors.muted)
            .fill(ui.end());
        container(line)
            .width(if is_wide { 108.0 } else { 74.0 })
            .into()
    };
    let head = names
        .iter()
        .map(|(name, _)| cell(ui.say(*name), size::SMALL));
    let head = ui.row(std::iter::once(gap()).chain(head));
    let rows = everybody.iter().map(|(peer, numbers)| {
        let name = Line::new(app.name_in(app.voice.place(), *peer));
        let name = name.font(NAME).fill(ui.start());
        let numbers = numbers.iter().map(|(_, value)| cell(value, size::BODY));
        let row = ui.row(std::iter::once(name.into()).chain(numbers));
        named(peer, row.height(36.0))
    });
    [heading(ui, Phrase::HowTheyArrive, None), head.into()]
        .into_iter()
        .chain(rows)
        .collect()
}
