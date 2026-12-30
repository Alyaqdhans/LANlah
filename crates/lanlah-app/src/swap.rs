//! Puts a newer version in the place of this one while this one runs.
//!
//! On Linux and macOS, a program that is open does not mind if its file is replaced: it goes on
//! with the old one until it ends. So nobody has to leave a call for an update. LANlah only has
//! to be opened again afterwards, whenever that suits, and the computer never has to restart.

use std::ffi::{OsStr, OsString};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use anyhow::{Context, bail, ensure};
use lanlah_desktop::{Installed, bundle, image, installed, tool};

/// Says that a package should be installed, without a window. The trials of the packages do that.
const SIGN: &str = "--swap";

/// Does that if it was asked for, or returns nothing.
pub(crate) fn take_over(mut arguments: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    if arguments.next().as_deref() != Some(OsStr::new(SIGN)) {
        return None;
    }
    let done = arguments
        .next()
        .zip(installed())
        .map(|(package, installed)| try_to(Path::new(&package), installed));
    Some(match done {
        Some(Ok(Outcome::Done)) => ExitCode::SUCCESS,
        other => {
            // Nobody reads the log of a trial.
            let _ = writeln!(std::io::stderr(), "it was not installed: {other:?}");
            ExitCode::FAILURE
        }
    })
}

/// How it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The newer version is there.
    Done,
    /// Somebody was asked for a password and did not want to give it.
    Declined,
    /// It could not be installed. The old version is still there.
    Failed,
}

/// Installs a package. This takes as long as it takes, and the system may ask for a password.
pub(crate) fn install(package: &Path, installed: Installed) -> Outcome {
    try_to(package, installed).unwrap_or_else(|error| {
        tracing::error!("the update cannot be installed: {error:#}");
        Outcome::Failed
    })
}

fn try_to(package: &Path, installed: Installed) -> anyhow::Result<Outcome> {
    match installed {
        Installed::Rpm | Installed::Debian => by_the_system(package, installed),
        Installed::AppImage => replace_image(package).map(|()| Outcome::Done),
        Installed::Bundle => replace_bundle(package).map(|()| Outcome::Done),
        Installed::Setup | Installed::Package | Installed::Portable => {
            // Windows does not let go of a program that runs, see `replace.rs`.
            Ok(Outcome::Failed)
        }
    }
}

/// Starts this program again, which may be a newer one by now.
pub(crate) fn reopen(options: impl Iterator<Item = OsString>) -> std::io::Result<()> {
    if cfg!(target_os = "macos")
        && let Some(bundle) = bundle()
    {
        // The system should know it as an app, and not as a part of this one.
        let mut open = Command::new("/usr/bin/open");
        open.arg("-n").arg(bundle).arg("--args").args(options);
        return open.stdin(Stdio::null()).spawn().map(drop);
    }
    let program = image().map_or_else(|| std::env::current_exe().map(still_there), Ok)?;
    Command::new(program).args(options).spawn().map(drop)
}

/// Linux says about a file that was replaced that it is deleted.
fn still_there(program: PathBuf) -> PathBuf {
    let text = program.to_str();
    let plain = text.and_then(|text| text.strip_suffix(" (deleted)"));
    plain.map(PathBuf::from).unwrap_or(program)
}

/// Lets the tools of the system install a package. The desktop asks for the password.
fn by_the_system(package: &Path, installed: Installed) -> anyhow::Result<Outcome> {
    // Each of them knows where everything else comes from that the package needs.
    const RPM: [(&str, &[&str]); 3] = [
        ("dnf", &["install", "--assumeyes"]),
        (
            "zypper",
            &["--non-interactive", "install", "--allow-unsigned-rpm"],
        ),
        ("rpm", &["--upgrade"]),
    ];
    const DEBIAN: [(&str, &[&str]); 2] =
        [("apt-get", &["install", "--yes"]), ("dpkg", &["--install"])];
    /// What `pkexec` ends with if somebody closes the window for the password.
    const DISMISSED: i32 = 126;

    let all: &[(&str, &[&str])] = if installed == Installed::Rpm {
        &RPM
    } else {
        &DEBIAN
    };
    let ask = tool("pkexec").context("nobody can be asked for a password")?;
    let mut found = all
        .iter()
        .filter_map(|(name, arguments)| Some((tool(name)?, arguments)));
    let (tool, arguments) = found.next().context("nothing can install a package")?;
    let output = Command::new(ask)
        .arg(tool)
        .args(*arguments)
        .arg(package)
        .stdin(Stdio::null())
        .output()
        .context("nobody can be asked for a password")?;
    if output.status.success() {
        return Ok(Outcome::Done);
    }
    if output.status.code() == Some(DISMISSED) {
        return Ok(Outcome::Declined);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let last: Vec<_> = said.trim().lines().rev().take(4).collect();
    bail!("{}: {}", output.status, last.join(" / "));
}

/// Puts another file in the place of the one that this program is in.
fn replace_image(package: &Path) -> anyhow::Result<()> {
    let place = image().context("the AppImage is gone")?;
    replace_file(package, &place)
}

fn replace_file(new: &Path, place: &Path) -> anyhow::Result<()> {
    // It is complete before it gets the name. Whoever opens it finds the old one or the new one.
    let beside = place.with_file_name(".LANlah.new");
    std::fs::copy(new, &beside).context("there is no room for it")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let old = std::fs::metadata(place).map_or(0o755, |old| old.permissions().mode());
        std::fs::set_permissions(&beside, std::fs::Permissions::from_mode(old | 0o700))?;
    }
    std::fs::rename(&beside, place).inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })?;
    Ok(())
}

/// Opens an image and puts the bundle in it in the place of this one.
fn replace_bundle(package: &Path) -> anyhow::Result<()> {
    let place = bundle().context("this is no bundle")?;
    let folder = place.parent().context("the bundle is nowhere")?;
    let (new, old) = (
        folder.join(".LANlah.new.app"),
        folder.join(".LANlah.old.app"),
    );
    let mounted = package.with_extension("mounted");
    std::fs::create_dir_all(&mounted)?;
    let clear = |path: &Path| match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    };
    clear(&new)?;
    clear(&old)?;

    let mut open = Command::new("/usr/bin/hdiutil");
    open.args(["attach", "-nobrowse", "-readonly", "-mountpoint"]);
    run(open.arg(&mounted).arg(package))?;
    let copied = run(Command::new("/usr/bin/ditto")
        .arg(mounted.join("LANlah.app"))
        .arg(&new));
    let closed = run(Command::new("/usr/bin/hdiutil")
        .args(["detach", "-force"])
        .arg(&mounted));
    if let Err(error) = closed {
        tracing::warn!("the image stays open: {error:#}");
    }
    copied?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(&new))?;

    std::fs::rename(&place, &old)?;
    if let Err(error) = std::fs::rename(&new, &place) {
        // There is always one of them.
        std::fs::rename(&old, &place)?;
        return Err(error.into());
    }
    if let Err(error) = clear(&old) {
        tracing::warn!(%error, "the old version is still there");
    }
    Ok(())
}

fn run(command: &mut Command) -> anyhow::Result<()> {
    let output = command.stdin(Stdio::null()).output()?;
    let said = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        "{}: {}",
        output.status,
        said.trim()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_was_replaced_is_found_again() {
        let find = |path: &str| still_there(PathBuf::from(path));
        assert_eq!(
            find("/usr/bin/lanlah (deleted)"),
            Path::new("/usr/bin/lanlah")
        );
        assert_eq!(find("/usr/bin/lanlah"), Path::new("/usr/bin/lanlah"));
    }

    #[test]
    fn a_file_is_replaced_at_once_or_not_at_all() {
        let home = tempfile::tempdir().unwrap();
        let (new, place) = (home.path().join("new"), home.path().join("LANlah.AppImage"));
        std::fs::write(&place, "old").unwrap();
        replace_file(&new, &place).unwrap_err();
        assert_eq!(std::fs::read_to_string(&place).unwrap(), "old");
        std::fs::write(&new, "newer").unwrap();
        replace_file(&new, &place).unwrap();
        assert_eq!(std::fs::read_to_string(&place).unwrap(), "newer");
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&place).unwrap().permissions().mode();
            assert_eq!(mode & 0o700, 0o700);
        }
    }
}
