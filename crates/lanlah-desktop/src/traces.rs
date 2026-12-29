//! What Windows writes down about programs by itself.
//!
//! It remembers whether a program may show notifications, when it has used the microphone, where
//! its icon was, and more. It keeps that even when the program is gone. Nothing of it does any
//! harm, but somebody who removes LANlah does not want to find it any more.

use std::ffi::OsStr;
use std::io;
use std::path::Path;

use crate::registry;

const CURRENT: &str = r"Software\Microsoft\Windows\CurrentVersion";
/// Where the names of values begin with the path of a program.
const LISTS: [&str; 8] = [
    // What programs are called.
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
    // Which ones run as if Windows was an older one, and which ones have been looked at for that.
    r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
    r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
    // Which graphics card they get.
    r"Software\Microsoft\DirectX\UserGpuPreferences",
    // How often somebody has used them in the taskbar.
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppBadgeUpdated",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppLaunch",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppSwitched",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\ShowJumpView",
];

/// A program, as Windows writes it down.
struct Known<'a> {
    /// The path in small letters, without what comes after the last dot.
    path: String,
    /// The name that it has told Windows.
    name: &'a str,
}

impl Known<'_> {
    /// Whether a text is about it.
    fn is_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        if text == self.name.to_lowercase() {
            return true;
        }
        // Well-known folders have a number instead of a name.
        let rest = text.strip_prefix('{').and_then(|text| text.split_once('}'));
        let Some((_, rest)) = rest else {
            return text.starts_with(&self.path);
        };
        let rest = rest.rfind('.').map_or(rest, |dot| &rest[..=dot]);
        rest.len() > 1 && self.path.ends_with(rest)
    }
}

/// Removes what Windows remembers about a program that has told it this name.
pub(crate) fn remove(program: &Path, name: &str) -> io::Result<()> {
    remove_below("", program, name)
}

/// Tests have a place of their own.
fn remove_below(root: &str, program: &Path, name: &str) -> io::Result<()> {
    let known = Known {
        path: program
            .with_extension("")
            .display()
            .to_string()
            .to_lowercase()
            + ".",
        name,
    };
    for place in [r"Notifications\Settings", r"PushNotifications\Backup"] {
        registry::remove_all(&format!(r"{root}{CURRENT}\{place}\{name}"))?;
    }
    // Who has used the microphone or taken pictures of the screen.
    let consent = format!(r"{root}{CURRENT}\CapabilityAccessManager\ConsentStore");
    let flat = program.display().to_string().replace('\\', "#");
    for what in registry::keys(&consent) {
        registry::remove_all(&format!(r"{consent}\{what}\NonPackaged\{flat}"))?;
    }
    // Icons next to the clock.
    let icons = format!(r"{root}Control Panel\NotifyIconSettings");
    for icon in registry::keys(&icons) {
        let icon = format!(r"{icons}\{icon}");
        let owner = registry::text(&icon, "ExecutablePath");
        if owner.is_some_and(|owner| known.is_in(&owner)) {
            registry::remove_all(&icon)?;
        }
    }
    // Which shortcuts there are, and what they open.
    let shortcuts = format!(r"{root}{CURRENT}\UFH\SHC");
    for number in registry::names(&shortcuts) {
        let texts = registry::texts(&shortcuts, &number);
        if texts.iter().any(|text| known.is_in(text)) {
            registry::remove(&shortcuts, &number)?;
        }
    }
    for list in LISTS {
        let list = format!("{root}{list}");
        for value in registry::names(&list) {
            if known.is_in(&value) {
                registry::remove(&list, &value)?;
            }
        }
    }
    Ok(())
}

/// Removes what Windows has written down when this program crashed. That can contain anything
/// that was in the memory, such as messages.
pub(crate) fn remove_reports(program: &Path, local: &Path) -> io::Result<()> {
    let Some(name) = program.file_name().and_then(OsStr::to_str) else {
        return Ok(());
    };
    let name = name.to_lowercase();
    let reports = local.join(r"Microsoft\Windows\WER");
    let places = [
        (local.join("CrashDumps"), vec![format!("{name}.")]),
        (reports.join("ReportArchive"), kinds(&name)),
        (reports.join("ReportQueue"), kinds(&name)),
    ];
    for (folder, beginnings) in places {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let called = entry.file_name().to_string_lossy().to_lowercase();
            if !beginnings.iter().any(|start| called.starts_with(start)) {
                continue;
            }
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(entry.path())?;
            } else {
                std::fs::remove_file(entry.path())?;
            }
        }
    }
    Ok(())
}

/// How reports about a program begin.
fn kinds(name: &str) -> Vec<String> {
    let kinds = ["appcrash", "apphang", "critical"];
    kinds.map(|kind| format!("{kind}_{name}_")).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::set_texts;

    const NAME: &str = "Someone.Talks";

    struct Aside(String);

    impl Drop for Aside {
        fn drop(&mut self) {
            registry::remove_all(self.0.trim_end_matches('\\')).unwrap();
        }
    }

    #[test]
    fn windows_forgets_one_program_and_no_other() {
        let aside = Aside(format!(
            r"Software\LANlah test traces {}\",
            std::process::id()
        ));
        let root = &aside.0;
        let own = r"C:\Program Files\Talks\talks.exe";
        let other = r"C:\Program Files\Talks more\talks.exe";
        let places = |program: &str, name: &str| {
            let flat = program.replace('\\', "#");
            let [mui, store, _, _, _, _, switched, _] = LISTS;
            let shared = if program == own {
                "Talks"
            } else {
                "Talks more"
            };
            [
                (
                    format!(r"{CURRENT}\Notifications\Settings\{name}"),
                    "Enabled".to_owned(),
                ),
                (
                    format!(
                        r"{CURRENT}\CapabilityAccessManager\ConsentStore\microphone\NonPackaged\{flat}"
                    ),
                    "LastUsed".to_owned(),
                ),
                (mui.to_owned(), format!("{program}.FriendlyAppName")),
                (store.to_owned(), program.to_uppercase()),
                (switched.to_owned(), name.to_owned()),
                (
                    switched.to_owned(),
                    format!(r"{{6D809377-6AF0-444B-8957-A3773F02200E}}\{shared}\talks.exe"),
                ),
            ]
        };
        let icon = |number: u8| format!(r"{root}Control Panel\NotifyIconSettings\{number}");
        let shortcuts = format!(r"{root}{CURRENT}\UFH\SHC");
        for (number, program, name) in [(1, own, NAME), (2, other, "Someone.Else")] {
            let shortcut = [r"C:\Start Menu\Talks.lnk", program];
            set_texts(&shortcuts, &number.to_string(), &shortcut);
            for (key, value) in places(program, name) {
                registry::set_text(&format!("{root}{key}"), Some(&value), "x").unwrap();
            }
            registry::set_text(&icon(number), Some("ExecutablePath"), program).unwrap();
        }

        remove_below(root, Path::new(own), NAME).unwrap();
        for (key, value) in places(own, NAME) {
            let left = registry::text(&format!("{root}{key}"), &value);
            assert_eq!(left, None, "{key} still has {value}");
        }
        assert_eq!(registry::text(&icon(1), "ExecutablePath"), None);
        assert_eq!(registry::names(&shortcuts), ["2"]);
        for (key, value) in places(other, "Someone.Else") {
            let left = registry::text(&format!("{root}{key}"), &value);
            assert_eq!(left.as_deref(), Some("x"), "{key} has lost {value}");
        }
        assert_eq!(
            registry::text(&icon(2), "ExecutablePath").as_deref(),
            Some(other)
        );
        // There is nothing left to do, which is fine.
        remove_below(root, Path::new(own), NAME).unwrap();
    }

    #[test]
    fn reports_about_crashes_go_as_well() {
        let folder = tempfile::tempdir().unwrap();
        let local = folder.path();
        let paths = |name: &str| {
            [
                local.join(format!(r"CrashDumps\{name}.4711.dmp")),
                local.join(format!(
                    r"Microsoft\Windows\WER\ReportArchive\AppCrash_{name}_1234\Report.wer"
                )),
            ]
        };
        let (own, others) = (paths("Talks.exe"), paths("walks.exe"));
        for path in own.iter().chain(&others) {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        remove_reports(Path::new(r"C:\Talks\talks.exe"), local).unwrap();
        assert!(own.iter().all(|path| !path.exists()));
        assert!(others.iter().all(|path| path.exists()));
        // Most people have none of these folders.
        remove_reports(Path::new("talks.exe"), &local.join("nothing")).unwrap();
    }
}
