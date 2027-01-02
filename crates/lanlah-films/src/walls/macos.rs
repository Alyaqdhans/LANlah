//! The sandbox of macOS, in which the system keeps its own programs as well.

use std::ffi::{CString, c_char, c_int};
use std::path::Path;
use std::{env, fs, ptr};

use super::Walls;

unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    fn sandbox_free_error(error: *mut c_char);
}

/// What is not allowed. Everything else is, because nobody outside of Apple knows what its decoders
/// need. They end the process if they cannot even ask whether their own files are there.
const RULES: &str = "(version 1)
(allow default)
(deny network*)
(deny process-fork)
(deny process-exec*)
(deny signal (target others))
(deny mach-lookup (global-name \"com.apple.pasteboard.1\"))
(deny file-write*)
(deny file-read-data
    (subpath \"/Users\")
    (subpath \"/Volumes\")
    (subpath \"/private/tmp\")
    (subpath \"/private/var/folders\"))
";

/// The same, apart from LANlah itself, which may be anywhere.
fn rules(program: &Path) -> Option<CString> {
    let mut folders = program.ancestors();
    let own = folders.find(|folder| folder.extension().is_some_and(|kind| kind == "app"));
    let own = own.and_then(Path::to_str).map(|own| {
        let own = own.replace('\\', "\\\\").replace('"', "\\\"");
        format!("(allow file-read-data (subpath \"{own}\"))\n")
    });
    CString::new(format!("{RULES}{}", own.unwrap_or_default())).ok()
}

pub(super) fn build() -> Walls {
    let program = env::current_exe().and_then(fs::canonicalize);
    let Some(rules) = program.ok().and_then(|program| rules(&program)) else {
        return Walls::default();
    };
    let mut error = ptr::null_mut();
    // SAFETY: The rules end with a zero, and there is room for the answer.
    let is_done = unsafe { sandbox_init(rules.as_ptr(), 0, &raw mut error) } == 0;
    if !error.is_null() {
        // SAFETY: It comes from the call above, and nobody else has it.
        unsafe { sandbox_free_error(error) };
    }
    if is_done {
        Walls::ALL
    } else {
        Walls::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lanlah_itself_can_be_read() {
        let rules = |path: &str| rules(Path::new(path)).unwrap().into_string().unwrap();
        let bundle = rules("/Users/Sam/My \"Apps\"/LANlah.app/Contents/MacOS/lanlah");
        let wanted = "(subpath \"/Users/Sam/My \\\"Apps\\\"/LANlah.app\"))\n";
        assert!(bundle.ends_with(wanted), "{bundle}");
        // Next to a program without a bundle, there may be anything.
        assert_eq!(rules("/Users/Sam/lanlah"), RULES);
    }
}
