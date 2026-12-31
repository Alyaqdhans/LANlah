//! What LANlah wears: colours, fonts, sounds and a language that come from plugins.
//!
//! The settings only say where something comes from. It is worn as long as its plugin is there and
//! switched on, and everything is as usual again when it is not.

use std::sync::Arc;

use iced::Color;
use lanlah_engine::settings::{Appearance, Made, Noise, Settings, Wire};
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::{Command, Commander, Paths, Sound};
use lanlah_plugins::looks::{self, Colours, Tongue};
use lanlah_plugins::manifest::{Look, Manifest, Words};
use lanlah_plugins::{Files, Mood, peek};

use super::App;
use super::preferences::Change;
use crate::ui::fonts::{self, Role, Wardrobe};
use crate::ui::i18n::Lang;
use crate::ui::theme::Colors;
use crate::ui::tongue::Translation;

/// A plugin that has something to wear.
pub(super) struct Found {
    manifest: Arc<Manifest>,
    hash: [u8; 32],
    files: Files,
}

/// Something that is worn, and where it comes from. Another version of the same plugin is
/// something else.
struct Piece<T> {
    origin: Option<(Made, [u8; 32])>,
    what: Option<T>,
}

impl<T> Default for Piece<T> {
    fn default() -> Self {
        Self {
            origin: None,
            what: None,
        }
    }
}

impl<T> Piece<T> {
    /// Changes it if the user wants something else, or if that is not there any more. Returns
    /// whether it is different now.
    fn follow(
        &mut self,
        made: Option<&Made>,
        find: &dyn Fn(&PluginId) -> Option<Found>,
        read: impl FnOnce(&Found, &str) -> Option<T>,
    ) -> bool {
        let found = made.and_then(|made| Some((made, find(&made.plugin)?)));
        let origin = found
            .as_ref()
            .map(|(made, found)| ((*made).clone(), found.hash));
        if self.origin == origin {
            return false;
        }
        self.what = found.and_then(|(made, found)| {
            let what = read(&found, &made.name);
            if what.is_none() {
                tracing::warn!(%made, "this is not in the plugin");
            }
            what
        });
        self.origin = origin;
        true
    }
}

/// Everything of plugins that is worn at the moment.
#[derive(Default)]
pub(crate) struct Worn {
    colours: Piece<Colours>,
    language: Piece<Lang>,
    fonts: Piece<Wardrobe>,
    sounds: Piece<String>,
    /// Whether the user is going to hear one of the next sounds.
    chimes: bool,
}

/// One of these files.
fn file<'a>(looks: &[Look], files: &'a Files, name: &str) -> Option<&'a [u8]> {
    let look = looks.iter().find(|look| look.name == name)?;
    files.get(&look.file).map(Vec::as_slice)
}

fn language(found: &Found, name: &str) -> Option<Lang> {
    let file = file(&found.manifest.language, &found.files, name)?;
    let (translation, gaps) = Translation::new(&Tongue::read(file).ok()?);
    tracing::info!(
        name,
        missing = gaps.missing.len(),
        "this language is spoken now"
    );
    Some(translation.speak())
}

fn wardrobe(found: &Found, name: &str) -> Option<Wardrobe> {
    let fonts = found.manifest.fonts.iter().find(|font| font.name == name)?;
    let all = [
        (Role::Text, &fonts.text),
        (Role::Display, &fonts.display),
        (Role::Code, &fonts.code),
    ];
    let all = all.into_iter().flat_map(|(role, paths)| {
        let paths = paths.iter().filter_map(|path| found.files.get(path));
        paths.map(move |file| (role, Arc::new(file.clone())))
    });
    Some(all.collect())
}

/// What is in a plugin, before the house of the plugins is open.
fn look_up(paths: &Paths, plugin: &PluginId) -> Option<Found> {
    let (manifest, hash, files) = peek(paths, plugin)?;
    Some(Found {
        manifest,
        hash,
        files,
    })
}

impl Worn {
    /// Only the colours and the language, for whoever cannot wait for anything else.
    pub(crate) fn at_first(paths: &Paths, settings: &Settings) -> Self {
        let mut worn = Self::default();
        worn.renew(settings, &|plugin| look_up(paths, plugin));
        worn
    }

    /// Puts on what has to be right from the first picture on. The house is not open yet.
    pub(crate) fn at_start(paths: &Paths, settings: &Settings) -> Self {
        let mut worn = Self::at_first(paths, settings);
        let find = |plugin: &PluginId| look_up(paths, plugin);
        let made = settings.appearance.fonts.as_ref();
        if worn.fonts.follow(made, &find, wardrobe)
            && let Some(wardrobe) = &worn.fonts.what
        {
            // They were tried on when the user has chosen them.
            fonts::wear(wardrobe);
        }
        worn
    }

    /// Takes the colours and the language that the user wants now.
    fn renew(&mut self, settings: &Settings, find: &dyn Fn(&PluginId) -> Option<Found>) {
        let look = &settings.appearance;
        self.colours
            .follow(look.colours.as_ref(), find, |found, name| {
                let file = file(&found.manifest.colours, &found.files, name)?;
                Colours::read(file).ok()
            });
        self.language
            .follow(look.translation.as_ref(), find, language);
    }

    /// The same for what takes a moment. It is ready later, without anybody waiting for it.
    fn renew_slowly(
        &mut self,
        settings: &Settings,
        find: &dyn Fn(&PluginId) -> Option<Found>,
        engine: Option<Commander>,
    ) {
        let made = settings.appearance.fonts.as_ref();
        if self.fonts.follow(made, find, wardrobe) {
            fonts::change(self.fonts.what.clone().unwrap_or_default());
        }
        let made = settings.voice.sounds.as_ref();
        let is_heard = std::mem::take(&mut self.chimes);
        let mut files = None;
        let is_other = self.sounds.follow(made, find, |found, name| {
            let mut sounds = found.manifest.sounds.iter();
            let folder = sounds.find(|look| look.name == name)?.file.clone();
            files = Some(Arc::clone(&found.files));
            Some(folder)
        });
        if let Some(engine) = engine.filter(|_| is_other) {
            let folder = self.sounds.what.clone();
            // They are read and converted, and that is nothing the window should wait for.
            tokio::task::spawn_blocking(move || {
                let sounds = folder.zip(files);
                let sounds = sounds.map(|(folder, files)| looks::sounds(&files, &folder));
                match sounds.transpose() {
                    Ok(sounds) => engine.send(Command::Dub(sounds.unwrap_or_default())),
                    Err(error) => tracing::warn!(error, "these sounds cannot be played"),
                }
                if is_heard {
                    engine.send(Command::Chime(Sound::Join));
                }
            });
        }
    }

    /// The user is about to change this. Whoever chooses sounds hears one of them.
    pub(super) const fn expect(&mut self, change: &Change) {
        self.chimes = matches!(change, Change::Sounds(_));
    }

    /// The colours that the user wants by day or by night.
    pub(crate) fn colors(&self, is_dark: bool, look: &Appearance) -> Colors {
        match &self.colours.what {
            Some(colours) => Colors::made(is_dark, colours, look.wire),
            None => Colors::new(is_dark, look.sheet, look.wire),
        }
    }

    /// The line that belongs to the colours of a plugin, if any are worn.
    pub(crate) fn line(&self, is_dark: bool) -> Option<Color> {
        let colours = self.colours.what.as_ref()?;
        Some(Colors::made(is_dark, colours, Wire::Added).line)
    }

    /// The language of the interface.
    pub(crate) fn lang(&self, look: &Appearance) -> Lang {
        let own = || Lang::resolve(look.language);
        self.language.what.unwrap_or_else(own)
    }
}

/// The language that the user has chosen, for whoever only wants to say something.
pub(crate) fn spoken(paths: &Paths, settings: &Settings) -> Lang {
    let look = &settings.appearance;
    let other = look.translation.as_ref().and_then(|made| {
        let (manifest, hash, files) = peek(paths, &made.plugin)?;
        let found = Found {
            manifest,
            hash,
            files,
        };
        language(&found, &made.name)
    });
    other.unwrap_or_else(|| Lang::resolve(look.language))
}

/// Something that plugins offer: where it is, what it is called, and whether it is worn.
pub(crate) type Offered = (Made, String, bool);

impl App {
    /// Wears what the settings say, as far as somebody has it.
    pub(super) fn wear(&mut self) {
        // As long as nobody knows who is there, everything stays as it was at the start.
        if !self.plugins.is_met {
            return;
        }
        let residents = &self.plugins.residents;
        let find = |plugin: &PluginId| {
            let resident = residents.iter().find(|resident| resident.id == *plugin);
            let resident = resident.filter(|resident| resident.mood != Mood::Off)?;
            Some(Found {
                manifest: Arc::clone(&resident.manifest),
                hash: resident.hash,
                files: Arc::clone(&resident.files),
            })
        };
        let engine = self.engine.as_ref().map(lanlah_engine::Engine::commander);
        self.worn.renew(&self.settings, &find);
        self.worn.renew_slowly(&self.settings, &find, engine);
    }

    /// Everything of a kind that plugins offer.
    fn offered<'a, T: 'a>(
        &'a self,
        all: impl Fn(&'a Manifest) -> &'a [T],
        about: impl Fn(&'a T) -> (&'a str, &'a Words),
        chosen: Option<&Made>,
    ) -> Vec<Offered> {
        let lang = self.ui.lang.code();
        let residents = self.plugins.residents.iter();
        let residents = residents.filter(|resident| resident.mood != Mood::Off);
        let offered = residents.flat_map(|resident| {
            let all = all(&resident.manifest).iter().map(&about);
            all.map(|(name, label)| {
                let made = Made {
                    plugin: resident.id.clone(),
                    name: name.to_owned(),
                };
                let is_worn = chosen == Some(&made);
                (made, label.say(lang).to_owned(), is_worn)
            })
        });
        offered.collect()
    }

    /// Colours that can be chosen besides our own.
    pub(crate) fn offered_colours(&self) -> Vec<Offered> {
        let chosen = self.settings.appearance.colours.as_ref();
        self.offered(|all| &all.colours, |one| (&one.name, &one.label), chosen)
    }

    /// Languages that can be chosen besides our own.
    pub(crate) fn offered_languages(&self) -> Vec<Offered> {
        let chosen = self.settings.appearance.translation.as_ref();
        self.offered(|all| &all.language, |one| (&one.name, &one.label), chosen)
    }

    /// Fonts that can be chosen besides our own.
    pub(crate) fn offered_fonts(&self) -> Vec<Offered> {
        let chosen = self.settings.appearance.fonts.as_ref();
        self.offered(|all| &all.fonts, |one| (&one.name, &one.label), chosen)
    }

    /// Models that remove noise, or effects for the voice of the user.
    pub(crate) fn offered_machines(&self, is_noise: bool) -> Vec<Offered> {
        let voice = &self.settings.voice;
        let chosen = if is_noise {
            let is_added = voice.noise == Noise::Added;
            voice.model.as_ref().filter(|_| is_added)
        } else {
            voice.effect.as_ref()
        };
        if is_noise {
            self.offered(|all| &all.noise, |one| (&one.name, &one.label), chosen)
        } else {
            self.offered(|all| &all.effect, |one| (&one.name, &one.label), chosen)
        }
    }

    /// Sounds that can be chosen besides our own.
    pub(crate) fn offered_sounds(&self) -> Vec<Offered> {
        let chosen = self.settings.voice.sounds.as_ref();
        self.offered(|all| &all.sounds, |one| (&one.name, &one.label), chosen)
    }
}
