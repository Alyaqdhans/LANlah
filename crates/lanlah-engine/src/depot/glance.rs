//! Looks into folders without fetching anything of them.

use std::sync::Arc;

use lanlah_net::Link;
use lanlah_wire::file::AttachmentId;
use tokio::sync::mpsc;
use tokio::task::spawn_blocking;

use super::Report;
use super::brake::Brake;
use super::haul::ask_for_listing;
use super::rack::{Kind, Rack};

/// Asks somebody what is in a folder, and remembers it.
pub(super) async fn ask(
    link: Link,
    of: AttachmentId,
    kind: Kind,
    rack: Rack,
    brake: Arc<Brake>,
    reports: mpsc::UnboundedSender<Report>,
) {
    let peer = link.peer();
    let listing = match ask_for_listing(link, of, kind, brake).await {
        Ok(listing) => {
            let saved = spawn_blocking(move || {
                if let Err(error) = rack.save(kind, &listing) {
                    // It can be asked for again.
                    tracing::warn!(%error, "what is in a folder could not be stored");
                }
                Arc::new(listing)
            });
            saved.await.ok()
        }
        Err(failure) => {
            tracing::debug!(?peer, ?failure, "nobody knows yet what is in a folder");
            None
        }
    };
    // The actor may be gone already.
    drop(reports.send(Report::Listed(kind.hash, listing)));
}
