//! Asks other programs on this computer for something.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

/// How long a program may take to answer.
const PATIENCE: Duration = Duration::from_secs(5);

/// What `name status --json` prints. The program is looked for in these places first, and then
/// wherever the system looks for programs.
pub(crate) async fn status(name: &str, places: &[&str]) -> Vec<u8> {
    let place = places.iter().find(|path| Path::new(path).exists());
    let mut command = Command::new(place.copied().unwrap_or(name));
    command
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        /// Keeps a console window from flashing up.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW)
    };
    match tokio::time::timeout(PATIENCE, command.output()).await {
        Ok(Ok(output)) => output.stdout,
        Ok(Err(error)) => {
            tracing::debug!(%error, name, "a program could not be asked");
            Vec::new()
        }
        Err(_elapsed) => Vec::new(),
    }
}
