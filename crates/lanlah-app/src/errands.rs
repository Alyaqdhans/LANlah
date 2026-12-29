//! What LANlah does from the command line, without a window.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs::{DirEntry, read_dir};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, anyhow, bail, ensure};
use lanlah_engine::Paths;
use lanlah_plugins::author;
use lanlah_plugins::looks::Tongue;
use lanlah_plugins::manifest::Manifest;
use lanlah_plugins::market::{self, Market};
use lanlah_plugins::needs::Need;
use lanlah_plugins::package::{ENDING, Package};
use lanlah_plugins::starter::{self, Kind};
use lanlah_plugins::trial::{self, Trial};

use crate::caller::{self, Ask};
use crate::ui::icons::named;
use crate::ui::tongue::{self, Gaps, Translation};

/// Something that needs no window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Errand {
    /// Ask the one that is running.
    Ask(Ask),
    /// Start a new plugin in a folder.
    New(Kind, PathBuf),
    /// Make the code of a plugin and pack it.
    Build(PathBuf),
    /// Pack the plugin in a folder, into this file or next to the folder.
    Pack(PathBuf, Option<PathBuf>),
    /// Say what there is to know about a packed one.
    Check(PathBuf),
    /// Let one do everything that it can, next to a LANlah that is only imagined. The flag says
    /// whether other programs are going to read the result.
    Try(PathBuf, bool),
    /// Make a file with everything that has to be translated, or complete one.
    Words(PathBuf),
    /// Sign the plugin of somebody else, or a list of plugins, and put the result there. Only
    /// whoever keeps a list needs that.
    Sign(PathBuf, PathBuf),
}

/// Does it. Whatever there is to say goes to `say`.
pub(crate) fn run(errand: &Errand, paths: &Paths, say: &mut dyn FnMut(&str)) -> anyhow::Result<()> {
    let text = match errand {
        Errand::Ask(ask) => return caller::run(ask, paths, say),
        Errand::New(kind, folder) => new(*kind, folder)?,
        Errand::Build(folder) => {
            build(folder)?;
            pack(folder, None, paths)?
        }
        Errand::Pack(folder, to) => pack(folder, to.as_deref(), paths)?,
        Errand::Check(file) => check(file)?,
        Errand::Try(what, is_json) => return attempt(what, *is_json, paths, say),
        Errand::Words(file) => words(file)?,
        Errand::Sign(what, to) => sign(what, to, paths)?,
    };
    say(&text);
    Ok(())
}

fn new(kind: Kind, folder: &Path) -> anyhow::Result<String> {
    let place = folder.display();
    let written = starter::create(kind, folder).with_context(|| format!("{place}"))?;
    let names = written.iter().map(|path| path.display().to_string());
    let names = names.collect::<Vec<_>>().join("\n");
    Ok(format!("{names}\n\nREADME.md says how to go on."))
}

/// Runs what `plugin.toml` says about that.
fn build(folder: &Path) -> anyhow::Result<()> {
    let file = folder.join("plugin.toml");
    let text = std::fs::read_to_string(&file);
    let text = text.with_context(|| format!("{} cannot be read", file.display()))?;
    let manifest = Manifest::read(&text).map_err(anyhow::Error::msg)?;
    let run = manifest.build.and_then(|build| build.run);
    let Some(run) = run else {
        bail!("plugin.toml does not say how it is built: there is no `build.run`");
    };
    let mut shell = if cfg!(windows) {
        let mut shell = Command::new("cmd");
        shell.arg("/C");
        shell
    } else {
        let mut shell = Command::new("sh");
        shell.arg("-c");
        shell
    };
    // The result has to be where `plugin.toml` says, wherever other things are built.
    shell.env_remove("CARGO_TARGET_DIR");
    let status = shell.arg(&run).current_dir(folder).status();
    let status = status.with_context(|| format!("`{run}` cannot be started"))?;
    ensure!(status.success(), "`{run}` has failed");
    Ok(())
}

fn pack(folder: &Path, to: Option<&Path>, paths: &Paths) -> anyhow::Result<String> {
    let key = author::key(paths).context("the key that signs your plugins cannot be used")?;
    let bytes = Package::pack(folder, &key)?;
    let package = Package::read(&bytes)?;
    let (name, version) = (&package.id.name, &package.manifest.version);
    let to = to.map_or_else(
        || folder.join(format!("{name}-{version}.{ENDING}")),
        Path::to_owned,
    );
    std::fs::write(&to, &bytes).with_context(|| format!("{} cannot be written", to.display()))?;
    Ok(format!("{}\n{}", to.display(), describe(&package)))
}

fn check(file: &Path) -> anyhow::Result<String> {
    Ok(describe(&Package::open(file)?))
}

fn sign(what: &Path, to: &Path, paths: &Paths) -> anyhow::Result<String> {
    let key = author::key(paths).context("the key cannot be used")?;
    let keeper = key.peer();
    let content = std::fs::read(what).with_context(|| format!("{}", what.display()))?;
    let is_list = what.extension().is_some_and(|ending| ending == "json");
    let (signed, about) = if is_list {
        let market = Market::read(&content)?;
        let about = format!("a list with {} plugins", market.plugins.len());
        (market::sign(&content, &key).into_bytes(), about)
    } else {
        let package = Package::read(&content)?;
        let signed = package.sign(&key)?;
        (signed.clone(), describe(&Package::read(&signed)?))
    };
    std::fs::write(to, signed).with_context(|| format!("{} cannot be written", to.display()))?;
    Ok(format!("{}\nsigned by {keeper}\n{about}", to.display()))
}

/// Tries a plugin, as a file or as the folder that somebody is working in.
fn attempt(
    what: &Path,
    is_json: bool,
    paths: &Paths,
    say: &mut dyn FnMut(&str),
) -> anyhow::Result<()> {
    let folder = tempfile::tempdir().context("there is no room to try anything")?;
    let packed = folder.path().join(format!("tried.{ENDING}"));
    let file = if what.is_dir() {
        pack(what, Some(&packed), paths)?;
        &packed
    } else {
        what
    };
    let trial = trial::run(file)?;
    if is_json {
        say(&serde_json::to_string_pretty(&trial)?);
    } else {
        say(&report(&trial));
        if what.is_dir() && !has_licence(what) {
            say("missing  a file with the licence, such as LICENSE. The public list wants one");
        }
    }
    ensure!(trial.is_fine(), "not everything works");
    Ok(())
}

/// Whether there is a file with the licence, next to the plugin or at the top of its repository.
fn has_licence(folder: &Path) -> bool {
    let is_licence = |entry: std::io::Result<DirEntry>| {
        let name = entry.map(|entry| entry.file_name().to_string_lossy().to_uppercase());
        name.is_ok_and(|name| name.starts_with("LICEN") || name.starts_with("COPYING"))
    };
    let is_in = |place: &Path| read_dir(place).is_ok_and(|mut files| files.any(is_licence));
    let whole = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    let top = whole.ancestors().find(|place| place.join(".git").exists());
    is_in(&whole) || top.is_some_and(is_in)
}

/// What there is to know about a trial, for whoever has made the plugin.
fn report(trial: &Trial) -> String {
    let name = trial.plugin.split('@').next().unwrap_or_default();
    let mut text = format!(
        "{name} {}, {} KB\nready    after {} ms\nworked   {} ms\nmemory   {} KB",
        trial.version,
        trial.size.div_ceil(1000),
        trial.start,
        trial.worked,
        trial.memory.div_ceil(1000),
    );
    let mut line = |name: &str, what: String| {
        if !what.is_empty() {
            let _ = write!(text, "\n{name:<8} {what}");
        }
    };
    let several = |all: Vec<String>| all.join(", ");
    let needs = |all: &BTreeSet<Need>| several(all.iter().map(Need::to_string).collect());
    let calls = trial.calls.iter();
    line(
        "asked",
        several(
            calls
                .map(|(call, count)| format!("{call} {count}"))
                .collect(),
        ),
    );
    line("used", needs(&trial.used));
    line("unused", needs(&trial.unused));
    line("servers", several(trial.servers.iter().cloned().collect()));
    let drawn = trial.drawn.iter();
    line(
        "drew",
        several(
            drawn
                .map(|(what, parts)| format!("{what} with {parts} parts"))
                .collect(),
        ),
    );
    let voices = trial.voices.iter();
    let percent = |(name, share): (&String, &f32)| format!("{name} {:.1} %", share * 100.0);
    line("voices", several(voices.map(percent).collect()));
    for deed in &trial.deeds {
        line("did", deed.clone());
    }
    for note in &trial.log {
        line("wrote", note.clone());
    }
    for fault in &trial.faults {
        line("WRONG", fault.clone());
    }
    text
}

/// Makes a file for a language, or adds what is new to one that is there already.
fn words(file: &Path) -> anyhow::Result<String> {
    let path = file.display();
    let known = if file.exists() {
        let content = std::fs::read(file).with_context(|| format!("{path} cannot be read"))?;
        Tongue::read(&content).map_err(|why| anyhow!("{path}: {why}"))?
    } else {
        Tongue::new(&file.file_stem().unwrap_or_default().to_string_lossy())
    };
    let text = tongue::template(&known);
    // Nobody should find out that this is no language only after having translated everything.
    let whole = Tongue::read(text.as_bytes())
        .map_err(|why| anyhow!("{why}. A language has a file such as fr.toml or pt-BR.toml"))?;
    std::fs::write(file, &text).with_context(|| format!("{path} cannot be written"))?;
    Ok(format!("{path}\n{}", spoken(&whole)))
}

/// How far a translation is.
fn spoken(tongue: &Tongue) -> String {
    /// Names of texts that are listed.
    const SOME: usize = 8;

    let (_, gaps) = Translation::new(tongue);
    let few = |names: &[String]| {
        let more = names.len().saturating_sub(SOME);
        let names = names[..names.len() - more].join(", ");
        if more > 0 {
            format!("{names} and {more} more")
        } else {
            names
        }
    };
    let mut text = format!("language {}", tongue.code);
    for (what, names) in [
        ("still English", &gaps.missing),
        (
            "still English, because {a}, {b}, {c} or {} are not where they should be",
            &gaps.odd,
        ),
        ("not in this LANlah", &gaps.unknown),
    ] {
        if !names.is_empty() {
            let _ = write!(text, "\n         {} {what}: {}", names.len(), few(names));
        }
    }
    if gaps == Gaps::default() {
        text += ", complete";
    }
    text
}

/// What there is to know about a plugin, for whoever has made it.
fn describe(package: &Package) -> String {
    let manifest = &package.manifest;
    let mut text = format!(
        "{} {}, {} KB\nauthor   {}\nhash     {}",
        manifest.name.say("en"),
        manifest.version,
        package.size.div_ceil(1000),
        package.id.author,
        package.hash.map(|byte| format!("{byte:02x}")).concat(),
    );
    let needs = manifest.needs.iter();
    let needs = needs.map(|(need, why)| format!("\nneeds    {need}: {}", why.say("en")));
    text.extend(needs);
    for look in &manifest.language {
        let content = package.file(&look.file).unwrap_or_default();
        if let Ok(tongue) = Tongue::read(content) {
            text = format!("{text}\n{}", spoken(&tongue));
        }
    }
    let icons = [&manifest.icon].into_iter();
    let icons = icons.chain(manifest.button.iter().map(|button| &button.icon));
    let icons = icons.chain(manifest.panel.iter().map(|panel| &panel.icon));
    for name in icons.flatten().filter(|name| named(name).is_none()) {
        let _ = write!(
            text,
            "\nno icon is called {name}, so it is a piece of a puzzle"
        );
    }
    for (name, size) in package.files() {
        // Writing into a text always works.
        let _ = write!(text, "\ncontains {name}, {size} bytes");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_licence_is_next_to_the_plugin_or_at_the_top() {
        let place = tempfile::tempdir().unwrap();
        let plugin = place.path().join("plugins/dice");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::create_dir(place.path().join(".git")).unwrap();
        // Somewhere in between, it could belong to something else.
        std::fs::write(place.path().join("plugins/LICENSE"), "").unwrap();
        assert!(!has_licence(&plugin));
        for name in ["Copying.txt", "LICENCE", "license.md"] {
            for folder in [place.path(), &plugin] {
                std::fs::write(folder.join(name), "").unwrap();
                assert!(has_licence(&plugin), "{name}");
                std::fs::remove_file(folder.join(name)).unwrap();
            }
        }
    }
}
