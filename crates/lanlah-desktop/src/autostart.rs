//! Starting together with the computer.
//!
//! Only the system knows whether that happens, because it also lets the user decide. So it
//! is asked every time, and nothing about it is in the settings of LANlah.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

#[cfg(windows)]
pub(crate) use system::command;

/// A program that can start together with the computer. More precisely, it starts as soon as
/// the user has signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Autostart {
    program: PathBuf,
    arguments: Vec<OsString>,
    /// Tests have their own place, so that the computer does not start them.
    place: system::Place,
}

impl Autostart {
    /// This program with some arguments.
    ///
    /// # Errors
    ///
    /// Fails when nobody knows where this program is.
    pub fn new(arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) -> io::Result<Self> {
        // An AppImage unpacks itself to another place every time.
        let image = std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux"));
        let program = image.map_or_else(std::env::current_exe, |image| Ok(image.into()))?;
        Ok(Self {
            program,
            arguments: arguments
                .into_iter()
                .map(|argument| argument.as_ref().to_owned())
                .collect(),
            place: system::Place::usual()?,
        })
    }

    /// Whether it starts together with the computer.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.place.is_on()
    }

    /// Lets it start together with the computer, or not any more.
    ///
    /// # Errors
    ///
    /// Fails when the system does not allow it.
    pub fn set(&self, is_on: bool) -> io::Result<()> {
        if is_on {
            self.place.add(&self.program, &self.arguments)
        } else {
            self.place.remove()
        }
    }

    /// Somebody may have moved the program since it was switched on. If there is nothing left
    /// where it was, the system learns where it is now.
    ///
    /// # Errors
    ///
    /// Fails when the system does not allow it.
    pub fn follow(&self) -> io::Result<()> {
        let is_lost = |program: PathBuf| program != self.program && !program.exists();
        if self.is_on() && self.place.program().is_some_and(is_lost) {
            tracing::info!("the program is somewhere else now");
            self.set(true)?;
        }
        Ok(())
    }

    /// This program is about to be removed, so it does not start together with the computer any
    /// more. Another copy that does so instead is left alone.
    ///
    /// # Errors
    ///
    /// Fails when the system does not allow it.
    pub fn withdraw(&self) -> io::Result<()> {
        // Not everybody writes a path in the same way.
        let real = |program: &Path| program.canonicalize().ok();
        let is_other = |program: PathBuf| {
            let program = real(&program);
            program.is_some() && program != real(&self.program)
        };
        if self.place.program().is_some_and(is_other) {
            return Ok(());
        }
        self.set(false)
    }

    /// The same if it was switched on with exactly these arguments. Several copies can keep
    /// their data in different places, and only one of them starts together with the computer.
    ///
    /// # Errors
    ///
    /// Fails when the system does not allow it.
    pub fn revoke(&self) -> io::Result<()> {
        if self.place.content() == Some(system::written(&self.program, &self.arguments)) {
            return self.set(false);
        }
        Ok(())
    }
}

/// The text between the first two quotation marks, or up to the first space without any.
#[cfg_attr(
    all(target_os = "macos", not(test)),
    expect(dead_code, reason = "it is a list there")
)]
fn first_word(command: &str) -> Option<&str> {
    let command = command.trim();
    match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next(),
        None => command.split(' ').next(),
    }
    .filter(|word| !word.is_empty())
}

#[cfg(windows)]
mod system {
    use super::{OsString, Path, PathBuf, first_word, io};
    use crate::registry;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// What the user has decided in the settings of Windows or in the task manager.
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(super) struct Place {
        run: String,
        approved: String,
        name: String,
    }

    /// An argument as programs understand it, see `CommandLineToArgvW`.
    fn quoted(text: &str) -> String {
        if !text.is_empty() && !text.contains([' ', '\t', '"']) {
            return text.to_owned();
        }
        let mut quoted = String::from("\"");
        let mut slashes = 0;
        for letter in text.chars() {
            if letter == '"' {
                // Every backslash before a quotation mark counts twice.
                quoted.extend(std::iter::repeat_n('\\', slashes + 1));
            }
            slashes = if letter == '\\' { slashes + 1 } else { 0 };
            quoted.push(letter);
        }
        quoted.extend(std::iter::repeat_n('\\', slashes));
        quoted.push('"');
        quoted
    }

    /// All arguments of a program on one line.
    pub(crate) fn command(arguments: &[OsString]) -> String {
        let arguments = arguments.iter().map(|text| quoted(&text.to_string_lossy()));
        arguments.collect::<Vec<_>>().join(" ")
    }

    /// How a program with its arguments is written down there.
    pub(super) fn written(program: &Path, arguments: &[OsString]) -> String {
        // The path is always in quotation marks. Otherwise, Windows would try
        // `C:\Program.exe` first.
        let text = format!("\"{}\" {}", program.display(), command(arguments));
        text.trim_end().to_owned()
    }

    impl Place {
        #[expect(clippy::unnecessary_wraps, reason = "it can fail elsewhere")]
        pub(super) fn usual() -> io::Result<Self> {
            Ok(Self {
                run: RUN.to_owned(),
                approved: APPROVED.to_owned(),
                name: "LANlah".to_owned(),
            })
        }

        pub(super) fn is_on(&self) -> bool {
            // Odd numbers say that somebody has switched it off.
            let is_forbidden =
                registry::first_byte(&self.approved, &self.name).is_some_and(|byte| byte % 2 == 1);
            registry::text(&self.run, &self.name).is_some() && !is_forbidden
        }

        /// What is written there.
        pub(super) fn content(&self) -> Option<String> {
            registry::text(&self.run, &self.name)
        }

        pub(super) fn program(&self) -> Option<PathBuf> {
            first_word(&self.content()?).map(PathBuf::from)
        }

        pub(super) fn add(&self, program: &Path, arguments: &[OsString]) -> io::Result<()> {
            let command = written(program, arguments);
            registry::set_text(&self.run, Some(&self.name), &command)?;
            // Whoever switches it on here does not want it to be off there.
            registry::remove(&self.approved, &self.name)
        }

        pub(super) fn remove(&self) -> io::Result<()> {
            registry::remove(&self.run, &self.name)?;
            registry::remove(&self.approved, &self.name)
        }
    }

    #[cfg(test)]
    pub(super) mod tests {
        use super::*;
        use crate::registry::remove_all;
        use crate::registry::tests::set_bytes;

        /// A place that nobody looks at, which goes away at the end.
        pub(in super::super) struct Aside(String);

        impl Aside {
            pub(in super::super) fn new(name: &str) -> (Self, Place) {
                let key = format!(r"Software\LANlah test {name} {}", std::process::id());
                let place = Place {
                    run: format!(r"{key}\Run"),
                    approved: format!(r"{key}\Approved"),
                    name: "LANlah".to_owned(),
                };
                (Self(key), place)
            }
        }

        impl Drop for Aside {
            fn drop(&mut self) {
                remove_all(&self.0).unwrap();
            }
        }

        #[test]
        fn arguments_arrive_as_they_are() {
            assert_eq!(quoted("--hidden"), "--hidden");
            assert_eq!(quoted(r"D:\my data"), r#""D:\my data""#);
            assert_eq!(quoted(r"D:\my data\"), r#""D:\my data\\""#);
            assert_eq!(quoted(r#"a\"b"#), r#""a\\\"b""#);
            assert_eq!(quoted(""), "\"\"");
            let arguments = ["--hidden", "--data", r"D:\my data"].map(OsString::from);
            assert_eq!(command(&arguments), r#"--hidden --data "D:\my data""#);
            assert_eq!(command(&[]), "");
        }

        #[test]
        fn what_the_user_says_to_windows_counts() {
            let (_aside, place) = Aside::new("approved");
            let program = Path::new(r"C:\x\lanlah.exe");
            place.add(program, &[]).unwrap();
            assert!(place.is_on());
            // That is what the task manager writes: allowed, and then switched off.
            set_bytes(&place.approved, "LANlah", &[2, 0, 0, 0]);
            assert!(place.is_on());
            set_bytes(&place.approved, "LANlah", &[3, 0, 0, 0, 1, 2, 3, 4]);
            assert!(!place.is_on());
            // Until they switch it on here.
            place.add(program, &[]).unwrap();
            assert!(place.is_on());
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::{OsString, Path, PathBuf, io};

    /// The same as the identifier of the application.
    const NAME: &str = "io.github.alyaqdhans.lanlah";

    /// A list of what has to be started belongs to every user.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(super) struct Place {
        file: PathBuf,
    }

    fn escaped(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    impl Place {
        pub(super) fn usual() -> io::Result<Self> {
            let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
            Ok(Self::within(&home.join("Library/LaunchAgents")))
        }

        pub(super) fn within(folder: &Path) -> Self {
            Self {
                file: folder.join(format!("{NAME}.plist")),
            }
        }

        pub(super) fn is_on(&self) -> bool {
            self.file.exists()
        }

        /// What is written there.
        pub(super) fn content(&self) -> Option<String> {
            std::fs::read_to_string(&self.file).ok()
        }

        pub(super) fn program(&self) -> Option<PathBuf> {
            let text = self.content()?;
            let (_, rest) = text.split_once("<array>")?;
            let (_, rest) = rest.split_once("<string>")?;
            let (program, _) = rest.split_once("</string>")?;
            let program = program
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            Some(program.into())
        }

        pub(super) fn add(&self, program: &Path, arguments: &[OsString]) -> io::Result<()> {
            super::write(&self.file, &written(program, arguments))
        }

        pub(super) fn remove(&self) -> io::Result<()> {
            super::remove(&self.file)
        }
    }

    /// How a program with its arguments is written down there.
    pub(super) fn written(program: &Path, arguments: &[OsString]) -> String {
        let program = program.as_os_str().to_owned();
        let words = std::iter::once(&program).chain(arguments);
        let words: Vec<_> = words.map(|word| escaped(&word.to_string_lossy())).collect();
        let words = words.join("</string>\n\t\t<string>");
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{NAME}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{words}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
</dict>
</plist>
"#
        )
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::{OsString, Path, PathBuf, first_word, io};

    /// A folder with everything that desktops start.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(super) struct Place {
        file: PathBuf,
    }

    /// A word as desktops understand it, see "The Exec key" in the Desktop Entry
    /// Specification.
    fn quoted(text: &str) -> String {
        let mut quoted = String::from("\"");
        for letter in text.chars() {
            match letter {
                // Once for the word, and once more for the value it is in.
                '"' | '`' | '$' => quoted.extend(['\\', '\\', letter]),
                '\\' => quoted.push_str(r"\\\\"),
                // A single one stands for something else.
                '%' => quoted.push_str("%%"),
                _ => quoted.push(letter),
            }
        }
        quoted.push('"');
        quoted
    }

    impl Place {
        pub(super) fn usual() -> io::Result<Self> {
            let folder = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
            let folder = folder.filter(|folder| folder.is_absolute());
            let home = || std::env::home_dir().map(|home| home.join(".config"));
            let folder = folder.or_else(home).ok_or(io::ErrorKind::NotFound)?;
            Ok(Self::within(&folder.join("autostart")))
        }

        pub(super) fn within(folder: &Path) -> Self {
            Self {
                file: folder.join("lanlah.desktop"),
            }
        }

        /// What is written there.
        pub(super) fn content(&self) -> Option<String> {
            std::fs::read_to_string(&self.file).ok()
        }

        pub(super) fn is_on(&self) -> bool {
            let text = self.content().unwrap_or_default();
            // That is how desktops switch something off without removing it.
            let is_off = |line: &str| {
                let line = line.replace(' ', "");
                line == "Hidden=true" || line == "X-GNOME-Autostart-enabled=false"
            };
            text.contains("Exec=") && !text.lines().any(is_off)
        }

        pub(super) fn program(&self) -> Option<PathBuf> {
            let text = self.content()?;
            let command = text.lines().find_map(|line| line.strip_prefix("Exec="))?;
            let program = first_word(command)?;
            Some(program.replace("%%", "%").into())
        }

        pub(super) fn add(&self, program: &Path, arguments: &[OsString]) -> io::Result<()> {
            super::write(&self.file, &written(program, arguments))
        }

        pub(super) fn remove(&self) -> io::Result<()> {
            super::remove(&self.file)
        }
    }

    /// How a program with its arguments is written down there.
    pub(super) fn written(program: &Path, arguments: &[OsString]) -> String {
        let mut command = quoted(&program.to_string_lossy());
        for argument in arguments {
            command.push(' ');
            command.push_str(&quoted(&argument.to_string_lossy()));
        }
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=LANlah\n\
             Exec={command}\n\
             Icon=lanlah\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n"
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn words_are_quoted_twice() {
            assert_eq!(quoted("--hidden"), "\"--hidden\"");
            assert_eq!(quoted("/a b/$x"), r#""/a b/\\$x""#);
            assert_eq!(quoted("100%"), "\"100%%\"");
        }
    }
}

#[cfg(unix)]
fn write(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, text)
}

#[cfg(unix)]
fn remove(file: &Path) -> io::Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    fn aside(name: &str) -> (impl Drop + use<>, system::Place) {
        system::tests::Aside::new(name)
    }

    #[cfg(unix)]
    fn aside(_name: &str) -> (tempfile::TempDir, system::Place) {
        let folder = tempfile::tempdir().unwrap();
        let place = system::Place::within(&folder.path().join("made when it is needed"));
        (folder, place)
    }

    fn autostart(program: &Path, place: &system::Place) -> Autostart {
        Autostart {
            program: program.to_owned(),
            arguments: ["--data", "my data & more", "--hidden"]
                .map(OsString::from)
                .into(),
            place: place.clone(),
        }
    }

    #[test]
    fn it_can_be_switched_on_and_off() {
        let (_aside, place) = aside("switch");
        let program = std::env::current_exe().unwrap();
        let autostart = autostart(&program, &place);
        assert!(!autostart.is_on());
        autostart.set(true).unwrap();
        assert!(autostart.is_on());
        assert_eq!(place.program(), Some(program));
        autostart.set(false).unwrap();
        assert!(!autostart.is_on());
        // Nobody minds if there is nothing to remove.
        autostart.set(false).unwrap();
    }

    #[test]
    fn it_finds_a_program_that_was_moved() {
        let (_aside, place) = aside("moved");
        let folder = tempfile::tempdir().unwrap();
        let (old, new) = (folder.path().join("old one"), folder.path().join("new one"));
        std::fs::write(&old, "").unwrap();
        autostart(&old, &place).set(true).unwrap();
        // Two copies may exist next to each other, and then the user has picked one of them.
        let now = autostart(&new, &place);
        now.follow().unwrap();
        assert_eq!(place.program(), Some(old.clone()));
        std::fs::remove_file(&old).unwrap();
        now.follow().unwrap();
        assert_eq!(place.program(), Some(new));
        // Whoever has switched it off does not get it back.
        now.set(false).unwrap();
        now.follow().unwrap();
        assert!(!now.is_on());
    }

    #[test]
    fn whoever_is_removed_does_not_start_any_more() {
        let (_aside, place) = aside("removed");
        let folder = tempfile::tempdir().unwrap();
        let (one, other) = (folder.path().join("one"), folder.path().join("other"));
        std::fs::write(&one, "").unwrap();
        std::fs::write(&other, "").unwrap();
        autostart(&other, &place).set(true).unwrap();
        let removed = autostart(&one, &place);
        removed.withdraw().unwrap();
        assert!(removed.is_on(), "the user wants another copy to start");
        removed.set(true).unwrap();
        removed.withdraw().unwrap();
        assert!(!removed.is_on());
        // Nobody can start what is not there.
        autostart(&other, &place).set(true).unwrap();
        std::fs::remove_file(&other).unwrap();
        removed.withdraw().unwrap();
        assert!(!removed.is_on());
        removed.withdraw().unwrap();
    }

    #[test]
    fn a_copy_with_other_data_still_starts() {
        let (_aside, place) = aside("copies");
        let one = autostart(Path::new("/some where/lanlah"), &place);
        let other = Autostart {
            arguments: vec!["--data".into(), "other data".into()],
            ..one.clone()
        };
        one.set(true).unwrap();
        other.revoke().unwrap();
        assert!(one.is_on());
        one.revoke().unwrap();
        assert!(!one.is_on());
        one.revoke().unwrap();
    }

    #[test]
    fn a_command_begins_with_a_program() {
        assert_eq!(first_word(r#""C:\a b\x.exe" --y"#), Some(r"C:\a b\x.exe"));
        assert_eq!(
            first_word("/usr/bin/lanlah --hidden"),
            Some("/usr/bin/lanlah")
        );
        assert_eq!(first_word("  "), None);
    }
}
