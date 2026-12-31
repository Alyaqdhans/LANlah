//! Puts a newer version in the place of this one while this one runs.
//!
//! On Linux and macOS, a program that is open does not mind if its file is replaced: it goes on
//! with the old one until it ends. So nobody has to leave a call for an update. LANlah only has
//! to be opened again afterwards, whenever that suits, and the computer does not have to restart.
//!
//! On a system that is one whole, such as Bazzite, a package is a layer. It is put on the system
//! that starts the next time, and into the one that runs as well, if nothing else is waiting there.

use std::ffi::{OsStr, OsString};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use anyhow::{Context, bail, ensure};
use lanlah_desktop::{Installed, bundle, image, installed, tool};

/// Says that a package should be installed, without a window. The trials of the packages do that.
const SIGN: &str = "--swap";
/// Says to somebody who has the rights for it that a package should become a layer of the system.
const LAYER: &str = "--layer";
/// What this ends with if the newer version waits for the next start of the computer.
const WAITS: u8 = 75;

/// Does that if it was asked for, or returns nothing.
pub(crate) fn take_over(mut arguments: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    let sign = arguments.next()?;
    let package = arguments.next().map(PathBuf::from);
    let done = if sign == SIGN {
        let both = package.zip(installed());
        both.map(|(package, installed)| try_to(&package, installed))
    } else if sign == LAYER {
        package.map(|package| put_layer(&package))
    } else {
        return None;
    };
    Some(match done {
        Some(Ok(Outcome::Done)) => ExitCode::SUCCESS,
        Some(Ok(Outcome::Waits)) => ExitCode::from(WAITS),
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
    /// It is installed, but the computer has to start again before it is there.
    Waits,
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
        Installed::Layer => as_a_layer(package),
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

    let all: &[(&str, &[&str])] = if installed == Installed::Rpm {
        &RPM
    } else {
        &DEBIAN
    };
    let mut found = all
        .iter()
        .filter_map(|(name, arguments)| Some((tool(name)?, arguments)));
    let (tool, arguments) = found.next().context("nothing can install a package")?;
    let arguments = arguments.iter().map(OsStr::new);
    let arguments: Vec<&OsStr> = arguments.chain([package.as_os_str()]).collect();
    with_rights(&tool, &arguments)
}

/// Starts this program once more with the rights to change the system. Everything happens in there,
/// so the desktop asks for the password only once.
fn as_a_layer(package: &Path) -> anyhow::Result<Outcome> {
    let own = std::env::current_exe().map(still_there)?;
    with_rights(&own, &[OsStr::new(LAYER), package.as_os_str()])
}

/// Runs something that changes the system, after the desktop has asked for the password.
fn with_rights(program: &Path, arguments: &[&OsStr]) -> anyhow::Result<Outcome> {
    /// What `pkexec` ends with if somebody closes the window for the password.
    const DISMISSED: i32 = 126;

    let ask = tool("pkexec").context("nobody can be asked for a password")?;
    let output = Command::new(ask)
        .arg(program)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .context("nobody can be asked for a password")?;
    match output.status.code() {
        Some(0) => return Ok(Outcome::Done),
        Some(DISMISSED) => return Ok(Outcome::Declined),
        Some(code) if code == i32::from(WAITS) => return Ok(Outcome::Waits),
        _ => {}
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let last: Vec<_> = said.trim().lines().rev().take(4).collect();
    bail!("{}: {}", output.status, last.join(" / "));
}

/// Puts a package on a system that is one whole. It is there at once if nothing else would come
/// with it.
fn put_layer(package: &Path) -> anyhow::Result<Outcome> {
    /// Says how the system was made.
    const RECIPE: &str = "/usr/share/rpm-ostree/treefile.json";

    let ostree = || {
        let tool = tool("rpm-ostree").context("nothing can put a layer on this system")?;
        anyhow::Ok(Command::new(tool))
    };
    // It takes the place of the one from before, in the system that starts the next time.
    run(ostree()?
        .args(["install", "--uninstall=lanlah"])
        .arg(package))?;
    let changes = answer(ostree()?.args(["db", "diff", "--format=diff"]));
    let is_alone = changes.is_ok_and(|changes| is_only_this(&changes));
    if !is_alone || has_overlays(std::fs::read(RECIPE).unwrap_or_default().as_slice()) {
        return Ok(Outcome::Waits);
    }
    let live = run(ostree()?.args(["apply-live", "--allow-replacement"]));
    Ok(live.map_or_else(
        |error| {
            // It is installed all the same.
            let _ = writeln!(
                std::io::stderr(),
                "the system does not change now: {error:#}"
            );
            Outcome::Waits
        },
        |()| Outcome::Done,
    ))
}

/// Whether only this program would change among everything that is there already. Such a system
/// fetches its own updates in the background, and they wait for the next start as well. Nobody
/// should get another graphics driver while everything runs.
fn is_only_this(changes: &str) -> bool {
    // Before it stands a package that would go or change. What is new disturbs nobody.
    let packages = changes
        .lines()
        .filter_map(|line| line.strip_prefix(['-', '!', '=']));
    // After the name there are the version and the release, and a name can have dashes as well.
    let mut names = packages.map(|package| package.rsplitn(3, '-').nth(2));
    let first = names.next();
    first == Some(Some("lanlah")) && names.all(|name| name == Some("lanlah"))
}

/// Whether a part of the system lies on top of it in a way that a change of the running one would
/// hide until the next start.
fn has_overlays(recipe: &[u8]) -> bool {
    let recipe = serde_json::from_slice::<serde_json::Value>(recipe);
    recipe.is_ok_and(|recipe| recipe["opt-usrlocal"] == "state-overlay")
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
    answer(command).map(drop)
}

/// Runs something and returns what it says.
fn answer(command: &mut Command) -> anyhow::Result<String> {
    let output = command.stdin(Stdio::null()).output()?;
    let said = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        "{}: {}",
        output.status,
        said.trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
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
    fn a_running_system_only_changes_if_nothing_else_comes_along() {
        let head = "ostree diff commit from: booted deployment (3f0a)\n\
                    ostree diff commit to:   pending deployment (91cc)\n";
        let changes = |lines: &str| is_only_this(&format!("{head}{lines}"));
        assert!(changes("!lanlah-1.0.3-1.x86_64\n=lanlah-1.0.4-1.x86_64\n"));
        // Something new that this program needs disturbs nobody.
        assert!(changes(
            "+libei-1.5.0-1.fc44.x86_64\n!lanlah-1.0.3-1.x86_64\n=lanlah-1.0.4-1.x86_64\n"
        ));
        // The system has fetched an update of its own, or somebody has put another layer on it.
        for other in [
            "!mesa-dri-drivers-26.3.2-1.fc44.x86_64\n=mesa-dri-drivers-26.3.3-1.fc44.x86_64\n",
            "-nano-8.7-2.fc44.x86_64\n",
            "!lanlah-tools-1.0-1.x86_64\n=lanlah-tools-1.1-1.x86_64\n",
        ] {
            let lines = format!("!lanlah-1.0.3-1.x86_64\n=lanlah-1.0.4-1.x86_64\n{other}");
            assert!(!changes(&lines), "{other}");
        }
        // Whoever says nothing or something else is not believed.
        assert!(!changes("") && !is_only_this("error: no pending deployment"));
    }

    #[test]
    fn a_system_with_parts_on_top_of_it_waits() {
        assert!(has_overlays(
            br#"{"ref": "x", "opt-usrlocal": "state-overlay"}"#
        ));
        assert!(!has_overlays(br#"{"ref": "x", "opt-usrlocal": "var"}"#));
        assert!(!has_overlays(br#"{"ref": "x"}"#) && !has_overlays(b""));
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
