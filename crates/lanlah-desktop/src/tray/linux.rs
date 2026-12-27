//! The icon as most desktops on Linux know it, a "status notifier item".
//!
//! KDE and many others have a place for it. GNOME needs an extension for that, which some
//! distributions bring along.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ksni::menu::{CheckmarkItem, MenuItem, StandardItem, Submenu, TextDirection};
use ksni::{Category, Error, Icon, ToolTip, TrayMethods};
use tokio::runtime::Handle;
use tokio::sync::watch;

use super::{Face, Item, Touch, Touched};

/// The picture as desktops want it: opacity, red, green and blue.
fn icon(picture: &super::Picture) -> Icon {
    let mut data = picture.pixels.clone();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    let side = picture.side as i32;
    Icon {
        width: side,
        height: side,
        data,
    }
}

/// A single underscore would mark the key for what comes after it.
fn label(text: &str) -> String {
    text.replace('_', "__")
}

struct Shown {
    face: Face,
    touched: Touched,
    /// Whether there is a place for it.
    is_there: AtomicBool,
}

impl Shown {
    fn tell_place(&self, is_there: bool) {
        self.is_there.store(is_there, Ordering::Relaxed);
        (self.touched)(Touch::Place(is_there));
    }

    fn item(item: &Item) -> MenuItem<Self> {
        match item {
            Item::Line => MenuItem::Separator,
            Item::Choice {
                id,
                text,
                is_on,
                is_usable,
            } => {
                let id = *id;
                let activate = Box::new(move |this: &mut Self, token| {
                    (this.touched)(Touch::Choice(id, token));
                });
                match is_on {
                    None => StandardItem {
                        label: label(text),
                        enabled: *is_usable,
                        activate,
                        ..StandardItem::default()
                    }
                    .into(),
                    Some(is_on) => CheckmarkItem {
                        label: label(text),
                        enabled: *is_usable,
                        checked: *is_on,
                        activate,
                        ..CheckmarkItem::default()
                    }
                    .into(),
                }
            }
            Item::Menu { text, items } => Submenu {
                label: label(text),
                submenu: items.iter().map(Self::item).collect(),
                ..Submenu::default()
            }
            .into(),
        }
    }
}

impl ksni::Tray for Shown {
    fn id(&self) -> String {
        "lanlah".to_owned()
    }

    fn category(&self) -> Category {
        Category::Communications
    }

    fn title(&self) -> String {
        "LANlah".to_owned()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.face.pictures.iter().map(icon).collect()
    }

    fn tool_tip(&self) -> ToolTip {
        let tip = self.face.tip.as_str();
        let (title, description) = tip.split_once('\n').unwrap_or((tip, ""));
        ToolTip {
            title: title.to_owned(),
            description: crate::escaped(description).replace('\n', "<br/>"),
            ..ToolTip::default()
        }
    }

    fn text_direction(&self) -> TextDirection {
        if self.face.is_rtl {
            TextDirection::RightToLeft
        } else {
            TextDirection::LeftToRight
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.face.menu.iter().map(Self::item).collect()
    }

    fn activate(&mut self, _x: i32, _y: i32, xdg_token: Option<String>) {
        (self.touched)(Touch::Icon(xdg_token));
    }

    fn tray_unavailable(&self, reason: Error) -> bool {
        tracing::info!(%reason, "there is no place for the icon");
        self.tell_place(false);
        // There may be one later, for instance when the desktop has just started.
        true
    }

    fn tray_available(&self) {
        self.tell_place(true);
    }
}

/// Shows the icon until nobody wants it any more.
async fn live(shown: Shown, mut faces: watch::Receiver<Face>) {
    let touched = Arc::clone(&shown.touched);
    let shown = match shown.assume_sni_available(true).spawn().await {
        Ok(shown) => shown,
        Err(error) => {
            tracing::info!(%error, "there is no icon");
            touched(Touch::Place(false));
            return;
        }
    };
    // Otherwise, somebody has said already that there is no place for it.
    let is_there = shown.update(|shown| *shown.is_there.get_mut()).await;
    if is_there == Some(true) {
        touched(Touch::Place(true));
    }
    while faces.changed().await.is_ok() {
        let face = faces.borrow_and_update().clone();
        shown.update(|shown| shown.face = face).await;
    }
    shown.shutdown().await;
}

pub(super) struct Tray {
    faces: watch::Sender<Face>,
}

impl Tray {
    pub(super) fn show(face: Face, touched: Touched) -> io::Result<Self> {
        let runtime = Handle::try_current().map_err(io::Error::other)?;
        let (faces, changes) = watch::channel(face.clone());
        let shown = Shown {
            face,
            touched,
            is_there: AtomicBool::new(true),
        };
        runtime.spawn(live(shown, changes));
        Ok(Self { faces })
    }

    pub(super) fn change(&mut self, face: Face) {
        // Nobody listens if there is no icon.
        drop(self.faces.send(face));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Picture;

    #[test]
    fn pictures_begin_with_the_opacity() {
        let picture = Picture {
            side: 1,
            pixels: vec![1, 2, 3, 200],
        };
        assert_eq!(icon(&picture).data, [200, 1, 2, 3]);
    }

    #[test]
    fn names_keep_their_underscores() {
        assert_eq!(label("lan_party_2"), "lan__party__2");
    }
}
