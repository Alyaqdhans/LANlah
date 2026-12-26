//! The icon in the menu bar.
//!
//! The menu bar has no colours of its own, so only the opacity of the pictures counts, and
//! the system fills them with whatever can be seen on it.

use std::cell::RefCell;
use std::io;
use std::ptr::null_mut;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAppearanceCustomization, NSBitmapImageRep, NSControlStateValueOff, NSControlStateValueOn,
    NSDeviceRGBColorSpace, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSUserInterfaceLayoutDirection, NSVariableStatusItemLength,
};
use objc2_foundation::{NSInteger, NSObject, NSSize, NSString};

use super::{Face, Item, Picture, Touch, Touched};
use crate::shade::system::appearance;

/// Points on each side of the icon.
const SIDE: u32 = 16;
/// Pixels in a point, on ordinary screens and on those of Apple.
const DENSITIES: [u32; 2] = [1, 2];

struct Inside {
    touched: Touched,
    /// What to tell for every choice in the menu.
    choices: RefCell<Vec<u32>>,
}

define_class!(
    // SAFETY: Its parent allows everything, and it has no `Drop` of its own.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LANlahMenuListener"]
    #[ivars = Inside]
    struct Listener;

    // SAFETY: The parent has all of this.
    unsafe impl NSObjectProtocol for Listener {}

    impl Listener {
        // SAFETY: That is what the menu calls, with the item that was chosen.
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            let place = usize::try_from(item.tag()).ok();
            let choice = place.and_then(|place| self.ivars().choices.borrow().get(place).copied());
            if let Some(id) = choice {
                (self.ivars().touched)(Touch::Choice(id, None));
            }
        }
    }
);

impl Listener {
    fn new(touched: Touched, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Inside {
            touched,
            choices: RefCell::default(),
        });
        // SAFETY: This is how every object of the parent begins.
        unsafe { msg_send![super(this), init] }
    }

    /// Adds everything to a menu.
    fn fill(&self, menu: &NSMenu, items: &[Item], face: &Face, main: MainThreadMarker) {
        menu.setAutoenablesItems(false);
        menu.setAppearance(appearance(face.shade).as_deref());
        if face.is_rtl {
            menu.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::RightToLeft);
        }
        for item in items {
            let made = match item {
                Item::Line => NSMenuItem::separatorItem(main),
                Item::Choice {
                    id,
                    text,
                    is_on,
                    is_usable,
                } => {
                    let made = entry(text, main);
                    let mut choices = self.ivars().choices.borrow_mut();
                    made.setTag(choices.len() as NSInteger);
                    choices.push(*id);
                    let target: &AnyObject = self.as_ref();
                    // SAFETY: The menu goes away together with the listener, which has such
                    // a method.
                    unsafe {
                        made.setTarget(Some(target));
                        made.setAction(Some(sel!(choose:)));
                    }
                    made.setEnabled(*is_usable);
                    made.setState(if *is_on == Some(true) {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });
                    made
                }
                Item::Menu { text, items } => {
                    let made = entry(text, main);
                    let inner = NSMenu::new(main);
                    self.fill(&inner, items, face, main);
                    made.setSubmenu(Some(&inner));
                    made
                }
            };
            menu.addItem(&made);
        }
    }
}

fn entry(text: &str, main: MainThreadMarker) -> Retained<NSMenuItem> {
    let item = NSMenuItem::new(main);
    item.setTitle(&NSString::from_str(text));
    item
}

/// A picture in one of several sizes.
fn copy(picture: &Picture) -> Option<Retained<NSBitmapImageRep>> {
    let side = picture.side as NSInteger;
    // SAFETY: The system makes room for all pixels by itself.
    let made = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            null_mut(),
            side,
            side,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            side * 4,
            32,
        )
    }?;
    let room = made.bitmapData();
    if room.is_null() {
        return None;
    }
    // Black, and as opaque as it was.
    let pixels = picture.pixels.as_chunks::<4>().0.iter();
    let pixels: Vec<u8> = pixels.flat_map(|pixel| [0, 0, 0, pixel[3]]).collect();
    // SAFETY: There is room for so many rows of so many bytes, see above.
    unsafe { room.copy_from_nonoverlapping(pixels.as_ptr(), pixels.len()) };
    let points = f64::from(SIDE);
    made.setSize(NSSize::new(points, points));
    Some(made)
}

fn image(pictures: &[Picture]) -> Retained<NSImage> {
    let points = f64::from(SIDE);
    let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(points, points));
    for density in DENSITIES {
        let mut pictures = pictures.iter();
        let picture = pictures.find(|picture| picture.side == SIDE * density);
        if let Some(copy) = picture.and_then(copy) {
            image.addRepresentation(&copy);
        }
    }
    image.setTemplate(true);
    image
}

pub(super) struct Tray {
    item: Retained<NSStatusItem>,
    listener: Retained<Listener>,
    face: Face,
    main: MainThreadMarker,
}

impl Tray {
    pub(super) fn show(face: Face, touched: Touched) -> io::Result<Self> {
        let main = MainThreadMarker::new()
            .ok_or_else(|| io::Error::other("the menu bar belongs to the main thread"))?;
        let bar = NSStatusBar::systemStatusBar();
        let this = Self {
            item: bar.statusItemWithLength(NSVariableStatusItemLength),
            listener: Listener::new(touched, main),
            face,
            main,
        };
        this.put();
        Ok(this)
    }

    /// Makes everything look like the face.
    fn put(&self) {
        let (face, main) = (&self.face, self.main);
        if let Some(button) = self.item.button(main) {
            button.setImage(Some(&image(&face.pictures)));
            button.setToolTip(Some(&NSString::from_str(&face.tip)));
        }
        let menu = NSMenu::new(main);
        self.listener.ivars().choices.borrow_mut().clear();
        self.listener.fill(&menu, &face.menu, face, main);
        self.item.setMenu(Some(&menu));
    }

    pub(super) fn change(&mut self, face: Face) {
        if self.face != face {
            self.face = face;
            self.put();
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}
