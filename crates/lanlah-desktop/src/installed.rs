//! How this program came to the computer, and how a newer one can replace it.

#[cfg(any(windows, test))]
use std::path::Path;

/// What has installed this program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    /// The setup for Windows.
    Setup,
    /// The MSI package.
    Package,
    /// Nothing. Somebody has unpacked it into a folder of their own.
    Portable,
}

/// What has installed the program that is running, or nothing if nobody did, or if a newer one
/// cannot replace it by itself.
#[must_use]
pub fn installed() -> Option<Installed> {
    #[cfg(windows)]
    {
        use crate::registry::{Whose, text_of};

        // The number is that in lanlah.iss.
        const SETUP: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E3B0B7C-6A0B-4B7E-9E57-2F0B5D1C4A91}_is1";
        const PACKAGE: &str = r"Software\LANlah";

        let program = std::env::current_exe().ok()?;
        let own = program.parent()?;
        let is_here = |folder: Option<String>| folder.is_some_and(|folder| is_same(&folder, own));
        let setup =
            [Whose::Own, Whose::Everybody].map(|whose| text_of(whose, SETUP, "InstallLocation"));
        if setup.into_iter().any(is_here) {
            return Some(Installed::Setup);
        }
        let package = text_of(Whose::Everybody, PACKAGE, "Folder");
        if is_here(package) {
            return Some(Installed::Package);
        }
        // Only a package brings this one along, and whoever builds it does not have it.
        let is_portable = own.join("lanlah.com").exists() && is_open(own);
        is_portable.then_some(Installed::Portable)
    }
    #[cfg(not(windows))]
    None
}

/// Whether files can be written into a folder.
#[cfg(windows)]
fn is_open(folder: &Path) -> bool {
    let trial = folder.join(".lanlah-trial");
    let is_fine = std::fs::write(&trial, []).is_ok();
    std::fs::remove_file(trial).is_ok() && is_fine
}

/// Whether a folder that an installer has written down is this one.
#[cfg(any(windows, test))]
fn is_same(written: &str, folder: &Path) -> bool {
    let plain = |text: &str| text.trim_end_matches(['\\', '/']).to_lowercase();
    !written.is_empty() && plain(written) == plain(&folder.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_the_same_however_it_is_written() {
        let folder = Path::new(r"C:\Program Files\LANlah");
        assert!(is_same(r"C:\Program Files\LANlah\", folder));
        assert!(is_same(r"c:\program files\lanlah", folder));
        assert!(!is_same(r"C:\Program Files", folder));
        assert!(!is_same("", Path::new("")));
    }
}
