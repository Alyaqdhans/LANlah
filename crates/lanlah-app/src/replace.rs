//! Replaces the program with a newer one while it does not run.
//!
//! A program cannot replace itself. So a copy of it waits until it has ended, installs the
//! package and starts what is there then. Nobody has to press anything for that, except where
//! Windows asks whether the installer may change something for everybody.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use anyhow::{Context, bail, ensure};

/// Says that this is such a copy. The package, the program, and how that is started again follow.
const SIGN: &str = "--replace";
/// The name of the copy.
const NAME: &str = if cfg!(windows) {
    "lanlah-updater.exe"
} else {
    "lanlah-updater"
};
/// How often a file is tried to be replaced that is still in use, and the pause in between.
const TRIES: u32 = 40;
const PAUSE: Duration = Duration::from_millis(250);

/// Lets a copy of this program wait for its end and replace it with what is in the package. It is
/// started again with `options` after that.
pub(crate) fn prepare(package: &Path, options: Vec<OsString>) -> io::Result<()> {
    let program = std::env::current_exe()?;
    let copy = package.with_file_name(NAME);
    std::fs::copy(&program, &copy)?;
    let mut waiting = Command::new(copy)
        .arg(SIGN)
        .args([package, &program])
        .args(options)
        .stdin(Stdio::piped())
        .spawn()?;
    // It listens until this closes, which the system does when this program has ended.
    std::mem::forget(waiting.stdin.take());
    Ok(())
}

/// Does what such a copy is there for, or returns nothing if this is not one.
pub(crate) fn take_over(mut arguments: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    if arguments.next().as_deref() != Some(OsStr::new(SIGN)) {
        return None;
    }
    let (Some(package), Some(program)) = (arguments.next(), arguments.next()) else {
        return Some(ExitCode::from(2));
    };
    let (package, program) = (PathBuf::from(package), PathBuf::from(program));
    // Nobody writes anything. It ends together with the program.
    drop(io::copy(&mut io::stdin(), &mut io::sink()));
    let replaced = replace(&package, &program);
    if let Err(error) = &replaced {
        // Whoever wonders finds it next to the package.
        let note = package.with_file_name("trouble.txt");
        drop(std::fs::write(note, format!("{error:#}\n")));
    }
    // If nothing was replaced, the old one is still there.
    let started = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .spawn();
    let is_fine = replaced.is_ok() && started.is_ok();
    Some(if is_fine {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Puts what is in the package in the place of the program. An installer shows how far it is, and
/// keeps what was chosen before.
fn replace(package: &Path, program: &Path) -> anyhow::Result<()> {
    let mut installer = match package.extension().and_then(OsStr::to_str) {
        Some("exe") => {
            let mut setup = Command::new(package);
            setup.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NOCANCEL", "/NORESTART"]);
            setup
        }
        Some("msi") => {
            let mut setup = Command::new(tool("msiexec.exe"));
            setup
                .arg("/i")
                .arg(package)
                .args(["/passive", "/norestart"]);
            setup
        }
        Some("zip") => {
            let folder = program.parent().context("the program is nowhere")?;
            return unpack(package, folder);
        }
        _ => bail!("nobody knows what to do with {}", package.display()),
    };
    let status = installer
        .stdin(Stdio::null())
        .status()
        .context("the installer does not start")?;
    // It is installed as well if only a restart of the computer is missing.
    let is_done = status.success() || status.code() == Some(3010);
    ensure!(is_done, "the installer has ended with {status}");
    Ok(())
}

/// Replaces the files of a portable copy with those in an archive.
fn unpack(archive: &Path, folder: &Path) -> anyhow::Result<()> {
    // Everything has to be there before anything is replaced.
    let new = archive.with_extension("new");
    std::fs::create_dir_all(&new)?;
    let status = Command::new(tool("tar.exe"))
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(&new)
        .stdin(Stdio::null())
        .status()
        .context("nothing can unpack it")?;
    ensure!(status.success(), "it cannot be unpacked: {status}");
    for entry in std::fs::read_dir(&new)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            let place = folder.join(entry.file_name());
            put(&entry.path(), &place).with_context(|| format!("{} stays", place.display()))?;
        }
    }
    Ok(())
}

/// Replaces a file, which may still be in use for a moment.
fn put(from: &Path, to: &Path) -> io::Result<()> {
    let mut left = TRIES;
    loop {
        match std::fs::copy(from, to) {
            Err(_) if left > 0 => {
                left -= 1;
                std::thread::sleep(PAUSE);
            }
            done => return done.map(drop),
        }
    }
}

/// A program that comes with Windows, and not one of the same name somewhere else.
fn tool(name: &str) -> PathBuf {
    let system = std::env::var_os("SystemRoot").map(PathBuf::from);
    system.map_or_else(|| name.into(), |root| root.join("System32").join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_copy_takes_over() {
        let say = |all: &[&str]| {
            take_over(
                all.iter()
                    .map(OsString::from)
                    .collect::<Vec<_>>()
                    .into_iter(),
            )
        };
        assert!(say(&[]).is_none());
        assert!(say(&["--hidden", SIGN]).is_none());
        assert!(say(&[SIGN]).is_some());
    }

    #[cfg(windows)]
    #[test]
    fn a_portable_copy_gets_new_files_and_keeps_the_others() {
        let home = tempfile::tempdir().unwrap();
        let (new, old) = (home.path().join("made"), home.path().join("My LANlah"));
        for folder in [&new, &old] {
            std::fs::create_dir(folder).unwrap();
        }
        std::fs::write(new.join("lanlah.exe"), "new").unwrap();
        std::fs::write(old.join("lanlah.exe"), "old").unwrap();
        std::fs::write(old.join("notes.txt"), "mine").unwrap();
        let archive = home.path().join("LANlah.zip");
        let made = Command::new(tool("tar.exe"))
            .args(["-a", "-cf"])
            .arg(&archive)
            .arg("-C")
            .arg(&new)
            .arg("lanlah.exe")
            .status();
        assert!(made.unwrap().success());

        replace(&archive, &old.join("lanlah.exe")).unwrap();
        let read = |name| std::fs::read_to_string(old.join(name)).unwrap();
        assert_eq!(
            (read("lanlah.exe"), read("notes.txt")),
            ("new".into(), "mine".into())
        );

        // If it is damaged, everything stays as it is.
        std::fs::write(&archive, "nonsense").unwrap();
        replace(&archive, &old.join("lanlah.exe")).unwrap_err();
        assert_eq!(read("lanlah.exe"), "new");
    }
}
