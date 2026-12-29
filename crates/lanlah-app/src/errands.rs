//! What LANlah does from the command line, without a window.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, anyhow, bail, ensure};
use lanlah_engine::Paths;
use lanlah_plugins::author;
use lanlah_plugins::looks::Tongue;
use lanlah_plugins::manifest::Manifest;
use lanlah_plugins::package::{ENDING, Package};

use crate::caller::{self, Ask};
use crate::ui::icons::named;
use crate::ui::tongue::{self, Gaps, Translation};

/// Something that needs no window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Errand {
    /// Ask the one that is running.
    Ask(Ask),
    /// Make the code of a plugin and pack it.
    Build(PathBuf),
    /// Pack the plugin in a folder, into this file or next to the folder.
    Pack(PathBuf, Option<PathBuf>),
    /// Say what there is to know about a packed one.
    Check(PathBuf),
    /// Make a file with everything that has to be translated, or complete one.
    Words(PathBuf),
}

/// Does it. Whatever there is to say goes to `say`.
pub(crate) fn run(errand: &Errand, paths: &Paths, say: &mut dyn FnMut(&str)) -> anyhow::Result<()> {
    let text = match errand {
        Errand::Ask(ask) => return caller::run(ask, paths, say),
        Errand::Build(folder) => {
            build(folder)?;
            pack(folder, None, paths)?
        }
        Errand::Pack(folder, to) => pack(folder, to.as_deref(), paths)?,
        Errand::Check(file) => check(file)?,
        Errand::Words(file) => words(file)?,
    };
    say(&text);
    Ok(())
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
