//! Hands files to whoever asks for them.
//!
//! Every connection has a task that waits for questions, and every question one that answers
//! it. Whether somebody may have something is for the actor to decide, which is asked every
//! time.

use std::ops::Range;
use std::sync::Arc;

use bytes::Bytes;
use lanlah_files::{Stock, StockError};
use lanlah_net::{Answer, Hangup, Link, Question};
use lanlah_store::Holding;
use lanlah_wire::file::{COMING, MISSING, Request};
use lanlah_wire::id::{BlobHash, PeerId};
use tokio::sync::{OnceCell, Semaphore, mpsc, oneshot};
use tokio::task::spawn_blocking;
use tokio::time::Instant;

use super::Report;
use super::brake::Brake;
use super::ledger::{Course, Ledger, Passage};
use super::rack::{Rack, written};

/// Questions of one person that are answered at the same time.
const AT_ONCE: usize = 16;
/// Bytes that leave at once.
const PIECE: usize = 64 * 1024;
/// The same if there is a limit.
const SLOW: usize = 32 * 1024;
/// Bytes of a listing that leave at once.
const LISTING: usize = 256 * 1024;

/// Somebody wants to have something.
#[derive(Debug)]
pub(crate) struct Inquiry {
    pub(crate) peer: PeerId,
    pub(crate) request: Request,
    /// Says nothing if they may not have it, or if it is not here.
    pub(crate) reply: oneshot::Sender<Option<(Goods, Arc<Ledger>)>>,
}

/// What somebody may have.
#[derive(Clone, Debug)]
pub(crate) enum Goods {
    /// It was used before.
    Open(BlobHash, Arc<Stock>),
    /// It has to be opened first, by whoever is the first one to ask.
    Closed(Box<Holding>, Door),
}

/// Something that is opened once, no matter how many ask for it at the same time.
pub(crate) type Door = Arc<OnceCell<Arc<Stock>>>;

/// Answers everything that somebody asks for, until the connection ends.
pub(super) async fn serve(
    link: Link,
    rack: Rack,
    brake: Arc<Brake>,
    reports: mpsc::UnboundedSender<Report>,
) {
    let places = Arc::new(Semaphore::new(AT_ONCE));
    while let Some(question) = link.receive_question().await {
        let Ok(place) = Arc::clone(&places).acquire_owned().await else {
            break;
        };
        let clerk = Clerk {
            peer: link.peer(),
            rack: rack.clone(),
            brake: Arc::clone(&brake),
            reports: reports.clone(),
        };
        tokio::spawn(async move {
            if clerk.answer(question).await.is_err() {
                tracing::trace!("somebody does not want the rest of an answer");
            }
            drop(place);
        });
    }
}

struct Clerk {
    peer: PeerId,
    rack: Rack,
    brake: Arc<Brake>,
    reports: mpsc::UnboundedSender<Report>,
}

impl Clerk {
    async fn answer(self, question: Question) -> Result<(), Hangup> {
        let (content, mut answer) = question.read().await?;
        // Whatever comes from a later version cannot be answered.
        let request = postcard::from_bytes::<Request>(&content).map_err(|_unknown| Hangup)?;
        let (reply, goods) = oneshot::channel();
        let inquiry = Inquiry {
            peer: self.peer,
            request,
            reply,
        };
        drop(self.reports.send(Report::Inquiry(inquiry)));
        let goods = match goods.await.ok().flatten() {
            Some((goods, ledger)) => self.open(goods).await.map(|(h, s)| (h, s, ledger)),
            None => None,
        };
        let Some((hash, stock, ledger)) = goods else {
            answer.send(Bytes::from_static(&[MISSING])).await?;
            answer.finish();
            return Ok(());
        };
        match request {
            Request::Listing(_) => self.hand_listing(answer.ahead(), stock).await,
            Request::Parts { first, count, .. } => {
                let parts = first..first.saturating_add(count.into()).min(stock.parts());
                let passage = ledger.note(self.peer, Course::There, parts.clone());
                self.hand_parts(answer, hash, stock, parts, &passage).await
            }
            _ => Err(Hangup),
        }
    }

    async fn open(&self, goods: Goods) -> Option<(BlobHash, Arc<Stock>)> {
        let (holding, door) = match goods {
            Goods::Open(hash, stock) => return Some((hash, stock)),
            Goods::Closed(holding, door) => (holding, door),
        };
        let hash = holding.hash;
        let open = async || {
            let time = Instant::now();
            let rack = self.rack.clone();
            let opened = spawn_blocking(move || rack.open(&holding)).await;
            match opened.ok()? {
                Ok(stock) => {
                    let stock = Arc::new(stock);
                    drop(self.reports.send(Report::Opened(hash, Arc::clone(&stock))));
                    Some(stock)
                }
                Err(error) => {
                    self.report(hash, time, &error);
                    None
                }
            }
        };
        let stock = door.get_or_try_init(|| async { open().await.ok_or(()) });
        Some((hash, Arc::clone(stock.await.ok()?)))
    }

    /// Something was not here any more when somebody looked for it, although it should be.
    fn report(&self, hash: BlobHash, time: Instant, error: &StockError) {
        tracing::warn!(%error, "a file cannot be handed out");
        drop(self.reports.send(Report::Unreadable(hash, time)));
    }

    async fn hand_listing(&self, mut answer: Answer, stock: Arc<Stock>) -> Result<(), Hangup> {
        answer.send(Bytes::from_static(&[COMING])).await?;
        let content = spawn_blocking(move || written(stock.listing(), stock.is_folder())).await;
        let mut content = Bytes::from(content.map_err(|_stopped| Hangup)?);
        while !content.is_empty() {
            let piece = content.split_to(content.len().min(LISTING));
            answer.send(piece).await?;
        }
        answer.finish();
        Ok(())
    }

    async fn hand_parts(
        &self,
        mut answer: Answer,
        hash: BlobHash,
        stock: Arc<Stock>,
        parts: Range<u64>,
        passage: &Passage,
    ) -> Result<(), Hangup> {
        let time = Instant::now();
        answer.send(Bytes::from_static(&[COMING])).await?;
        let read = |part| {
            let stock = Arc::clone(&stock);
            spawn_blocking(move || stock.read(part))
        };
        let last = parts.end;
        let mut next = parts.clone().next().map(read);
        for part in parts {
            let Some(content) = next.take() else {
                break;
            };
            let content = content.await.map_err(|_stopped| Hangup)?;
            // The one after it is read while this one leaves.
            next = (part + 1 < last).then(|| read(part + 1));
            match content {
                Ok(content) => self.send(&mut answer, content, passage).await?,
                // Whoever has asked gets the rest from somebody else.
                Err(StockError::Missing) if !stock.is_complete() => return Err(Hangup),
                Err(error) => {
                    self.report(hash, time, &error);
                    return Err(Hangup);
                }
            }
        }
        answer.finish();
        Ok(())
    }

    /// Hands over a part.
    async fn send(
        &self,
        answer: &mut Answer,
        mut content: Bytes,
        passage: &Passage,
    ) -> Result<(), Hangup> {
        while !content.is_empty() {
            let most = if self.brake.is_on() { SLOW } else { PIECE };
            let piece = content.split_to(content.len().min(most));
            let size = piece.len();
            self.brake.pass(size).await;
            answer.send(piece).await?;
            passage.add(size);
        }
        passage.arrived();
        Ok(())
    }
}
