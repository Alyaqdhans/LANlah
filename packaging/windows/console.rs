//! Lets a terminal wait for LANlah.
//!
//! LANlah has a window, and Windows does not wait for programs with a window. Whatever they
//! print then appears behind the next prompt. Whoever types `lanlah` gets this program, because
//! Windows looks for `lanlah.com` before `lanlah.exe`, and it waits if there is something to
//! wait for.
//!
//! It is built by itself, see `build.ps1`.

use std::env;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let Ok(program) = env::current_exe().map(|own| own.with_extension("exe")) else {
        return ExitCode::FAILURE;
    };
    // Commands are words. Files, links and everything else but these open the window.
    let waits = arguments.iter().any(|argument| {
        let text = argument.to_string_lossy();
        let is_opened = text.starts_with("lanlah:") || text.to_lowercase().ends_with(".lanlah");
        let is_word = !text.starts_with('-') && !(is_opened && arguments.len() == 1);
        is_word || ["--help", "-h", "--version", "-V", "--remove-data"].contains(&&*text)
    });
    let mut command = Command::new(program);
    command.args(arguments);
    if !waits {
        return match command.spawn() {
            Ok(_) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    let code = command.status().ok().and_then(|status| status.code());
    ExitCode::from(u8::try_from(code.unwrap_or(1)).unwrap_or(1))
}
