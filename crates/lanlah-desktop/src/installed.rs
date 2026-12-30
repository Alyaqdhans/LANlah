//! How this program came to the computer, and how a newer one can replace it.

use std::io;
use std::path::Path;

/// What has installed this program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    /// The setup for Windows.
    Setup,
    /// The MSI package.
    Package,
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
        is_here(package).then_some(Installed::Package)
    }
    #[cfg(not(windows))]
    None
}

/// Whether a folder that an installer has written down is this one.
#[cfg(any(windows, test))]
fn is_same(written: &str, folder: &Path) -> bool {
    let plain = |text: &str| text.trim_end_matches(['\\', '/']).to_lowercase();
    !written.is_empty() && plain(written) == plain(&folder.to_string_lossy())
}

/// Starts an installer. It ends this program when it has to replace it.
///
/// # Errors
///
/// Fails when it does not start.
pub fn install(file: &Path) -> io::Result<()> {
    let is_package = file.extension().is_some_and(|kind| kind == "msi");
    let mut command = if is_package {
        // Its wizard knows what was chosen the last time.
        let mut command = std::process::Command::new("msiexec");
        command.arg("/i").arg(file);
        command
    } else {
        // It only shows how far it is, and keeps what was chosen the last time.
        let mut command = std::process::Command::new(file);
        command.args(["/SILENT", "/NOCANCEL"]);
        command
    };
    command.spawn().map(drop)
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
