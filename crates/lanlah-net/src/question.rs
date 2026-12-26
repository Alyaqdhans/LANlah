//! Asking somebody for something large, such as a part of a file.
//!
//! Every question has a stream of its own, and the answer comes back in the same one. It
//! leaves when nothing more urgent waits, so it slows down neither voices nor pictures.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use quinn::{RecvStream, SendStream, VarInt};
use tokio::sync::{mpsc, oneshot};

use crate::flow::{Load, Order, Turn};
use crate::record::{self, Record, Way};

/// Bytes of a question.
const LONGEST: usize = 1024;
/// How long a question may take to arrive.
const PATIENCE: Duration = Duration::from_secs(10);

/// The other side is gone, does not want any more, or cannot go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the other side has hung up")]
pub struct Hangup;

/// Something that somebody asks for.
#[derive(Debug)]
pub struct Question {
    pub(crate) content: RecvStream,
    pub(crate) answer: Answer,
}

impl Question {
    /// Waits until the question has arrived, and returns it together with the way to
    /// answer it.
    ///
    /// # Errors
    ///
    /// Fails when it does not arrive completely or is far too long.
    pub async fn read(mut self) -> Result<(Bytes, Answer), Hangup> {
        let content = tokio::time::timeout(PATIENCE, self.content.read_to_end(LONGEST));
        let content = content.await.map_err(|_too_slow| Hangup)?;
        let content = content.map_err(|_incomplete| Hangup)?;
        Ok((content.into(), self.answer))
    }
}

/// The way to answer a question. Whoever asked notices when it is dropped before the end.
#[derive(Debug)]
pub struct Answer {
    stream: Option<SendStream>,
    turn: Turn,
    courier: mpsc::UnboundedSender<Order>,
}

impl Answer {
    pub(crate) const fn new(
        stream: SendStream,
        number: u64,
        courier: mpsc::UnboundedSender<Order>,
    ) -> Self {
        let turn = Turn {
            is_large: true,
            number,
        };
        Self {
            stream: Some(stream),
            turn,
            courier,
        }
    }

    /// Lets the answer overtake others. Only meant for short ones.
    #[must_use]
    pub const fn ahead(mut self) -> Self {
        self.turn.is_large = false;
        self
    }

    /// Sends the next piece of the answer. Waits until it has left, which can take a
    /// while when there are more urgent things to send.
    ///
    /// # Errors
    ///
    /// Fails when nobody wants to have the answer any more.
    pub async fn send(&mut self, piece: Bytes) -> Result<(), Hangup> {
        if piece.is_empty() {
            return Ok(());
        }
        let stream = self.stream.take().ok_or(Hangup)?;
        let (back, returned) = oneshot::channel();
        let load = Load {
            stream,
            left: piece,
            back,
        };
        let order = Order::Load(self.turn, load);
        self.courier.send(order).map_err(|_gone| Hangup)?;
        self.stream = Some(returned.await.map_err(|_gone| Hangup)?);
        Ok(())
    }

    /// Says that this was everything.
    pub fn finish(mut self) {
        if let Some(mut stream) = self.stream.take() {
            // Only fails for streams that are already closed.
            drop(stream.finish());
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(stream) = &mut self.stream {
            drop(stream.reset(VarInt::from_u32(0)));
        }
    }
}

/// The answer to a question, as it arrives. Dropping it tells the other side to stop.
#[derive(Debug)]
pub struct Reply {
    pub(crate) stream: RecvStream,
    pub(crate) record: Arc<Record>,
}

impl Reply {
    /// Waits for the next piece, which has at most `most` bytes. Returns nothing after the
    /// last one. May be interrupted without losing anything.
    ///
    /// # Errors
    ///
    /// Fails when the rest will never come.
    pub async fn next(&mut self, most: usize) -> Result<Option<Bytes>, Hangup> {
        let chunk = self.stream.read_chunk(most, true).await;
        let chunk = chunk.map_err(|_incomplete| Hangup)?;
        let bytes = chunk.map(|chunk| chunk.bytes);
        let size = bytes.as_ref().map_or(0, Bytes::len);
        self.record.pass(Way::Down, record::files(size));
        Ok(bytes)
    }
}
