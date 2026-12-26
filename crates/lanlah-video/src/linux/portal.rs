//! Lets the user choose in the dialog of the desktop.
//!
//! On Wayland, no program can see anything on its own. It asks the portal of the
//! desktop, which shows a dialog and hands over whatever the user has chosen there.

use std::collections::HashMap;
use std::fmt;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};

use futures_util::StreamExt;
use serde::Serialize;
use tokio::runtime::{Builder, Runtime};
use zbus::{Connection, DynamicType, OwnedObjectPath, OwnedVariant, Proxy, Variant};

use super::pipewire::Feed;
use crate::codec::VideoError;

const NAME: &str = "org.freedesktop.portal.Desktop";
const PLACE: &str = "/org/freedesktop/portal/desktop";
const SCREENS: &str = "org.freedesktop.portal.ScreenCast";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";

/// Kinds of things to choose from.
const SCREEN: u32 = 1;
const WINDOW: u32 = 2;
/// Whether the pointer is part of the pictures.
const WITHOUT_POINTER: u32 = 1;
const WITH_POINTER: u32 = 2;

type Options<'a> = HashMap<&'a str, Variant<'a>>;
type Results = HashMap<String, OwnedVariant>;

impl From<zbus::Error> for VideoError {
    fn from(error: zbus::Error) -> Self {
        Self::Broken(error.to_string())
    }
}

/// Something that the user has chosen. The desktop shows that it can be seen until
/// this is dropped.
pub(crate) struct Choice {
    /// Runs while somebody asks the portal for something.
    runtime: Mutex<Runtime>,
    connection: Connection,
    session: OwnedObjectPath,
    node: u32,
    is_window: bool,
}

impl fmt::Debug for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Choice")
            .field("node", &self.node)
            .field("is_window", &self.is_window)
            .finish_non_exhaustive()
    }
}

/// Whether this desktop has such a dialog.
pub(crate) fn is_there() -> bool {
    let has = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    has("WAYLAND_DISPLAY") || std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "wayland")
}

/// Shows the dialog and waits for the user. Returns nothing if they changed their
/// mind.
pub(crate) fn choose(has_pointer: bool) -> Result<Option<Choice>, VideoError> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| VideoError::Broken(error.to_string()))?;
    let chosen = runtime.block_on(ask(has_pointer))?;
    Ok(chosen.map(|(connection, session, node, is_window)| Choice {
        runtime: Mutex::new(runtime),
        connection,
        session,
        node,
        is_window,
    }))
}

async fn ask(
    has_pointer: bool,
) -> Result<Option<(Connection, OwnedObjectPath, u32, bool)>, VideoError> {
    let connection = Connection::session().await?;
    let portal = Proxy::new(&connection, NAME, PLACE, SCREENS).await?;
    let known = |name| portal.get_property::<u32>(name);
    let kinds = known("AvailableSourceTypes").await? & (SCREEN | WINDOW);
    if kinds == 0 {
        return Err(VideoError::Unsupported(
            "the desktop shows nothing".to_owned(),
        ));
    }
    let own = format!("lanlah{}", number());
    let options = Options::from([("session_handle_token", Variant::from(own))]);
    let made = request(&portal, "CreateSession", options, |options| (options,));
    let Some(mut made) = made.await? else {
        return Ok(None);
    };
    let session = made
        .remove("session_handle")
        .and_then(|session| String::try_from(session).ok())
        .and_then(|session| OwnedObjectPath::try_from(session).ok())
        .ok_or_else(|| VideoError::Broken("the desktop forgets the session".to_owned()))?;

    let mut options = Options::from([("types", kinds.into()), ("multiple", false.into())]);
    let wish = if has_pointer {
        WITH_POINTER
    } else {
        WITHOUT_POINTER
    };
    // Old desktops do not say what they can do with the pointer.
    if known("AvailableCursorModes").await.unwrap_or(0) & wish != 0 {
        options.insert("cursor_mode", wish.into());
    }
    let ready = request(&portal, "SelectSources", options, |options| {
        (&session, options)
    });
    if ready.await?.is_none() {
        return Ok(None);
    }
    // The dialog appears now. It does not belong to any window.
    let options = Options::new();
    let started = request(&portal, "Start", options, |options| (&session, "", options));
    let Some(mut started) = started.await? else {
        end(&connection, &session).await;
        return Ok(None);
    };
    let streams = started
        .remove("streams")
        .and_then(|streams| Vec::<(u32, Results)>::try_from(streams).ok());
    let Some((node, about)) = streams.unwrap_or_default().into_iter().next() else {
        end(&connection, &session).await;
        return Ok(None);
    };
    let kind = about.get("source_type").map(u32::try_from);
    let is_window = kind.is_some_and(|kind| kind.is_ok_and(|kind| kind == WINDOW));
    tracing::info!(node, is_window, "something was chosen");
    Ok(Some((connection, session, node, is_window)))
}

/// Names of requests have to differ.
fn number() -> u32 {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    NUMBER.fetch_add(1, Ordering::Relaxed)
}

/// Asks the portal for something that takes time, and waits for the answer. Returns
/// nothing if the user does not want it.
async fn request<'a, B>(
    portal: &Proxy<'_>,
    method: &str,
    mut options: Options<'a>,
    body: impl FnOnce(Options<'a>) -> B,
) -> Result<Option<Results>, VideoError>
where
    B: Serialize + DynamicType,
{
    let connection = portal.connection();
    let token = format!("lanlah{}", number());
    let own = connection
        .unique_name()
        .map(|name| name.as_str().to_owned());
    let own = own.unwrap_or_default().replace(':', "").replace('.', "_");
    // The answer can come before the call returns, so somebody has to listen already.
    let place = format!("{PLACE}/request/{own}/{token}");
    let answer = Proxy::new(connection, NAME, place, REQUEST).await?;
    let mut answers = answer.receive_signal("Response").await?;
    options.insert("handle_token", token.into());
    let _: OwnedObjectPath = portal.call(method, &body(options)).await?;
    let gone = || VideoError::Broken("the desktop does not answer".to_owned());
    let answer = answers.next().await.ok_or_else(gone)?;
    let (code, results): (u32, Results) = answer.body().deserialize()?;
    match code {
        0 => Ok(Some(results)),
        1 => Ok(None),
        _ => Err(VideoError::Broken(format!("{method} was refused"))),
    }
}

/// Tells the desktop that nothing is shown any more.
async fn end(connection: &Connection, session: &OwnedObjectPath) {
    let result: zbus::Result<()> = async {
        let session = Proxy::new(connection, NAME, session, SESSION).await?;
        session.call("Close", &()).await
    }
    .await;
    if let Err(error) = result {
        // The user may have ended it there already.
        tracing::debug!(%error, "a session was closed before");
    }
}

impl Choice {
    /// Whether it is a window and not a screen.
    pub(crate) const fn is_window(&self) -> bool {
        self.is_window
    }

    /// Starts to receive the pictures.
    pub(super) fn open(&self, rate: u32) -> Result<Feed, VideoError> {
        let runtime = self.runtime.lock().unwrap_or_else(PoisonError::into_inner);
        let remote: zbus::Result<zbus::OwnedFd> = runtime.block_on(async {
            let portal = Proxy::new(&self.connection, NAME, PLACE, SCREENS).await?;
            let options = Options::new();
            portal
                .call("OpenPipeWireRemote", &(&self.session, options))
                .await
        });
        // This fails after the user has ended it in the desktop.
        let remote = remote.map_err(|error| {
            tracing::info!(%error, "the desktop does not show it any more");
            VideoError::Gone
        })?;
        Feed::open(OwnedFd::from(remote), self.node, rate)
    }
}

impl Drop for Choice {
    fn drop(&mut self) {
        let runtime = self.runtime.get_mut();
        let runtime = runtime.unwrap_or_else(PoisonError::into_inner);
        runtime.block_on(end(&self.connection, &self.session));
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::capture::Capture;
    use crate::codec::Image;

    /// For somebody in front of a desktop, who has to choose something in the dialog.
    #[test]
    #[ignore = "needs a desktop and somebody who chooses"]
    fn the_desktop_hands_over_what_was_chosen() {
        assert!(is_there());
        let choice = choose(true).unwrap().expect("something was chosen");
        println!("{choice:?}");
        // Whoever watches can come and go.
        for _ in 0..3 {
            let start = Instant::now();
            let mut capture = choice.open(30).unwrap();
            while !capture.next(Duration::from_millis(100)).unwrap() {
                assert!(start.elapsed() < Duration::from_secs(10), "no picture");
            }
            let Some(Image::Memory(pixels)) = capture.image() else {
                panic!("the picture is somewhere else");
            };
            let middle = pixels.size.height as usize / 2 * pixels.stride + pixels.stride / 2;
            let pixel = &pixels.data[middle & !3..][..4];
            println!("{:?} after {:?}: {pixel:?}", pixels.size, start.elapsed());
            assert_eq!(pixels.size, capture.size());
            assert!(pixels.size.pixels() > 0);
        }
    }
}
