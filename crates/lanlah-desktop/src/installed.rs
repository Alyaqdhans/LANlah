//! How this program came to the computer, and how a newer one can replace it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// What has installed this program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    /// The setup for Windows.
    Setup,
    /// The MSI package.
    Package,
    /// Nothing. Somebody has unpacked it into a folder of their own.
    Portable,
    /// The RPM package, for instance on Fedora and openSUSE.
    Rpm,
    /// The same package on a system that is one whole, such as Bazzite and Silverblue. It is a layer
    /// on top of that.
    Layer,
    /// The package for Debian, Ubuntu and their relatives.
    Debian,
    /// Nothing. It is a single file on Linux.
    AppImage,
    /// Nothing. It is a bundle on macOS that somebody has put somewhere.
    Bundle,
}

impl Installed {
    /// Whether a newer version can take its place while this one still runs. Then, it only has to
    /// be opened again.
    #[must_use]
    pub const fn changes_in_place(self) -> bool {
        matches!(
            self,
            Self::Rpm | Self::Layer | Self::Debian | Self::AppImage | Self::Bundle
        )
    }
}

/// What has installed the program that is running, or nothing if nobody did, or if a newer one
/// cannot replace it by itself.
#[must_use]
pub fn installed() -> Option<Installed> {
    // Once a newer version is there, nobody could say any more what this one was.
    static KNOWN: OnceLock<Option<Installed>> = OnceLock::new();
    *KNOWN.get_or_init(look)
}

#[cfg(windows)]
fn look() -> Option<Installed> {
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

#[cfg(target_os = "linux")]
fn look() -> Option<Installed> {
    use std::process::Command;

    if let Some(image) = image() {
        return image
            .parent()
            .is_some_and(is_open)
            .then_some(Installed::AppImage);
    }
    let program = std::env::current_exe().ok()?;
    // Without this one, nobody could agree.
    tool("pkexec")?;
    let says = |name: &str, arguments: &[&str], owner: &str| {
        let output = tool(name).and_then(|tool| {
            let mut question = Command::new(tool);
            question.args(arguments).arg(&program).output().ok()
        });
        output.is_some_and(|output| {
            let text = String::from_utf8_lossy(&output.stdout);
            output.status.success() && text.trim_start().starts_with(owner)
        })
    };
    let is_rpm = says("rpm", &["-qf", "--qf", "%{NAME}\\n"], "lanlah\n");
    if Path::new("/run/ostree-booted").exists() {
        let has_layers = is_rpm && tool("rpm-ostree").is_some();
        return has_layers.then_some(Installed::Layer);
    }
    if is_rpm {
        return Some(Installed::Rpm);
    }
    says("dpkg-query", &["-S"], "lanlah:").then_some(Installed::Debian)
}

#[cfg(target_os = "macos")]
fn look() -> Option<Installed> {
    let bundle = bundle()?;
    // What was never moved out of the image it came in runs from a place that is gone later.
    let is_borrowed = bundle.starts_with("/Volumes")
        || bundle
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation");
    let is_ours = !is_borrowed && bundle.parent().is_some_and(is_open);
    is_ours.then_some(Installed::Bundle)
}

/// The bundle on macOS that this program is in.
#[must_use]
pub fn bundle() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    bundle_of(&program).map(Path::to_path_buf)
}

fn bundle_of(program: &Path) -> Option<&Path> {
    let bundle = program.ancestors().nth(3)?;
    let is_bundle = bundle.extension().is_some_and(|ending| ending == "app");
    is_bundle.then_some(bundle)
}

/// The `AppImage` that this program is in.
#[must_use]
pub fn image() -> Option<PathBuf> {
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    // Another one may have started this program.
    let folder = PathBuf::from(std::env::var_os("APPDIR")?);
    let is_ours = std::env::current_exe().is_ok_and(|program| program.starts_with(folder));
    (is_ours && image.is_file()).then_some(image)
}

/// A program of the system, and not one of the same name somewhere else.
#[must_use]
pub fn tool(name: &str) -> Option<PathBuf> {
    let folders = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
    let mut tools = folders
        .into_iter()
        .map(|folder| Path::new(folder).join(name));
    tools.find(|tool| tool.is_file())
}

/// Whether files can be written into a folder.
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

    #[test]
    fn a_program_knows_its_bundle() {
        let program = Path::new("/Applications/LANlah.app/Contents/MacOS/lanlah");
        let bundle = bundle_of(program);
        assert_eq!(bundle, Some(Path::new("/Applications/LANlah.app")));
        assert_eq!(bundle_of(Path::new("/usr/local/bin/lanlah")), None);
    }
}
