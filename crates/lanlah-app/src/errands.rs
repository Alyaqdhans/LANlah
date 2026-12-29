//! What LANlah does from the command line, without a window.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail, ensure};
use lanlah_engine::Paths;
use lanlah_plugins::author;
use lanlah_plugins::manifest::Manifest;
use lanlah_plugins::package::{ENDING, Package};

use crate::caller::{self, Ask};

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
    for (name, size) in package.files() {
        // Writing into a text always works.
        let _ = write!(text, "\ncontains {name}, {size} bytes");
    }
    text
}
