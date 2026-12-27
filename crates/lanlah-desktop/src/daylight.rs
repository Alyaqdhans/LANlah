//! Whether the user likes it light or dark. Desktops on Linux say so through their portal, and
//! elsewhere the window already knows.

use std::future::ready;

use futures_util::{FutureExt, Stream, StreamExt, stream};
use zbus::{Connection, OwnedVariant, Proxy, Variant};

const NAME: &str = "org.freedesktop.portal.Desktop";
const PLACE: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
/// What the setting is called, and where it is.
const SETTING: (&str, &str) = ("org.freedesktop.appearance", "color-scheme");

/// Whether everything on the desktop should be dark: now, and whenever the user changes their
/// mind. It is nothing as long as they do not mind, or if nobody knows.
pub fn daylight() -> impl Stream<Item = Option<bool>> + Send + 'static {
    let begun = listen().map(|choices| match choices {
        Ok(choices) => choices.left_stream(),
        Err(error) => {
            tracing::debug!(%error, "the desktop does not say whether it is dark");
            stream::empty().right_stream()
        }
    });
    begun.flatten_stream()
}

async fn listen() -> zbus::Result<impl Stream<Item = Option<bool>> + Send + 'static> {
    let connection = Connection::session().await?;
    let portal = Proxy::new(&connection, NAME, PLACE, SETTINGS).await?;
    // Before the question, so that nothing is missed in between.
    let about = [(0, SETTING.0), (1, SETTING.1)];
    let changes = portal.receive_signal_with_args("SettingChanged", &about);
    let changes = changes.await?;
    // Newer portals have a better question, but all of them know this one.
    let now: zbus::Result<OwnedVariant> = portal.call("Read", &SETTING).await;
    let now = now.ok().and_then(|choice| is_dark(&choice));
    let later = changes.filter_map(|change| {
        let body = change.body();
        let choice = body.deserialize::<(String, String, Variant<'_>)>();
        ready(choice.ok().map(|(_, _, choice)| is_dark(&choice)))
    });
    Ok(stream::once(ready(now)).chain(later))
}

fn is_dark(choice: &Variant<'_>) -> Option<bool> {
    match choice {
        // The answer to the old question is wrapped twice.
        Variant::Variant(choice) => is_dark(choice),
        Variant::U32(1) => Some(true),
        Variant::U32(2) => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_understood_however_it_is_wrapped() {
        for (choice, expected) in [(0, None), (1, Some(true)), (2, Some(false)), (3, None)] {
            let choice = Variant::U32(choice);
            assert_eq!(is_dark(&choice), expected);
            assert_eq!(is_dark(&Variant::Variant(Box::new(choice))), expected);
        }
        assert_eq!(is_dark(&Variant::from("dark")), None);
    }
}
