//! A record of what happens, for finding out what went wrong.

use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use tracing::Level;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::layer;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Overrides what is recorded, for instance `LANLAH_LOG=lanlah_net=debug`.
const VARIABLE: &str = "LANLAH_LOG";
/// What is recorded otherwise.
const FILTER: &str =
    "warn,lanlah=info,lanlah_engine=info,lanlah_net=info,lanlah_store=info,wgpu_hal=error";
/// Days that are kept.
const DAYS: usize = 5;

/// How long LANlah has been running. The first one who asks starts the clock.
pub(crate) fn uptime() -> Duration {
    static BEGUN: OnceLock<Instant> = OnceLock::new();

    BEGUN.get_or_init(Instant::now).elapsed()
}

/// Starts recording into a folder, one file per day.
pub(crate) fn start(folder: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(folder)?;
    let files = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("lanlah")
        .filename_suffix("log")
        .max_log_files(DAYS)
        .build(folder)?;
    let filter = EnvFilter::try_from_env(VARIABLE).unwrap_or_else(|_unset| EnvFilter::new(FILTER));
    // Written right away: what matters most is what came last before a crash.
    let file = layer().with_ansi(false).with_writer(files);
    let terminal = cfg!(debug_assertions)
        .then(|| layer().with_writer(std::io::stderr.with_max_level(Level::INFO)));
    tracing_subscriber::registry()
        .with(filter)
        .with(file)
        .with(terminal)
        .init();

    let report = std::panic::take_hook();
    lanlah_shield::install(move |panic| {
        let place = panic.location().map(ToString::to_string);
        let reason = panic.payload_as_str().unwrap_or("no reason given");
        if lanlah_shield::is_shielded() {
            tracing::warn!(place, "somebody has sent something strange: {reason}");
        } else {
            tracing::error!(place, "crashed: {reason}");
            report(panic);
        }
    });
    Ok(())
}
