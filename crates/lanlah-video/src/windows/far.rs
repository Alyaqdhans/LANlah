//! Encoding on a card that is not the first one of the computer.
//!
//! In a laptop, the small adapter in the processor mostly comes first. The encoder that NVIDIA
//! brings along for Windows refuses to work then, although the card could do it. Through the
//! interface of NVIDIA itself it does, and through Vulkan as well, which is slower. If none of that
//! works, everything goes on as usual.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use super::encoder::{self, Encoder};
use crate::card;
use crate::codec::{Base, Encode, Image, Outlet, Recipe, VideoError};
use crate::format::Formats;
use crate::making::Maker;
use crate::vulkan;

/// The vendor whose encoder is like that.
const NVIDIA: u32 = 0x10de;

/// Encodes on the better card as long as that works.
pub(crate) struct Far {
    /// Everything that may work, the best way first. There always is one.
    ways: VecDeque<Box<dyn Encode>>,
}

/// Makes an encoder like that if there is a better card, or the usual one.
pub(crate) fn encoder(recipe: Recipe, formats: Formats, outlet: Outlet) -> Box<dyn Encode> {
    let better = encoder::better_card().filter(|card| card.vendor == NVIDIA);
    let usual = Box::new(Encoder::new(recipe, formats, Arc::clone(&outlet)));
    let Some(card) = better else {
        return usual;
    };
    card::aim(card);
    let own = Encoder::own(recipe, formats, Arc::clone(&outlet));
    let vulkan = vulkan::Encoder::new(recipe, formats, outlet);
    let ways: [Box<dyn Encode>; 3] = [Box::new(own), Box::new(vulkan), usual];
    Box::new(Far { ways: ways.into() })
}

impl Far {
    fn now(&self) -> &dyn Encode {
        &*self.ways[0]
    }

    /// Lets the first way that can do it do some work, and goes on without all those before it.
    /// The work hears whether it is another way than before.
    fn attempt<T>(
        &mut self,
        mut work: impl FnMut(&mut dyn Encode, bool) -> Result<T, VideoError>,
    ) -> Result<T, VideoError> {
        let mut is_new = false;
        loop {
            match work(&mut *self.ways[0], is_new) {
                Err(error) if self.ways.len() > 1 => {
                    tracing::info!(%error, "the better card has to encode another way");
                    self.ways.pop_front();
                    is_new = true;
                }
                result => return result,
            }
        }
    }

    /// Tells all of them something. Only the first one answers.
    fn tell<T>(
        &mut self,
        mut say: impl FnMut(&mut dyn Encode) -> Result<T, VideoError>,
    ) -> Result<T, VideoError> {
        let (first, others) = self.ways.make_contiguous().split_at_mut(1);
        for other in others {
            say(&mut **other)?;
        }
        say(&mut *first[0])
    }
}

impl Encode for Far {
    fn is_ready(&mut self, image: Image<'_>, time: u64) -> Result<bool, VideoError> {
        self.attempt(|encoder, _| encoder.is_ready(image, time))
    }

    fn encode(&mut self, image: Image<'_>, time: u64, wish: Base) -> Result<bool, VideoError> {
        self.attempt(|encoder, is_new| {
            // Whoever comes later has nothing that a picture could build on.
            let wish = if is_new { Base::Nothing } else { wish };
            encoder.encode(image, time, wish)
        })
    }

    fn adapt(&mut self, recipe: Recipe) -> Result<bool, VideoError> {
        self.tell(|encoder| encoder.adapt(recipe))
    }

    fn set_budget(&mut self, bits: u32, rate: f32) -> Result<(), VideoError> {
        self.tell(|encoder| encoder.set_budget(bits, rate))
    }

    fn demand(&self) -> Option<f64> {
        self.now().demand()
    }

    fn settles(&self) -> Duration {
        self.now().settles()
    }

    fn is_owing(&self) -> bool {
        self.now().is_owing()
    }

    fn maker(&self) -> Option<Maker> {
        self.now().maker()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::thread;
    use std::time::Instant;

    use super::*;
    use crate::codec::{self, Content};
    use crate::fidelity::EncodedBy;
    use crate::format::Format;
    use crate::picture::Size;
    use crate::scenery::Scenery;
    use crate::windows::textures;

    #[test]
    fn whichever_card_does_it_the_pictures_can_be_shown() {
        let size = Size::new(1280, 720);
        let recipe = Recipe {
            size,
            full: size,
            rate: 60,
            bits: 6_000_000,
            most: 8_000_000,
            content: Content::Lively,
            by: EncodedBy::Adapter,
            has_spares: false,
            patience: Duration::ZERO,
        };
        let mut scenery = Scenery::new(0, false);
        // The pictures of a real show are on one of the cards.
        for texture in textures(Scenery::size()) {
            let shots = Arc::<Mutex<Vec<_>>>::default();
            let shelf = Arc::clone(&shots);
            let outlet: Outlet = Arc::new(move |shot| shelf.lock().unwrap().push(shot));
            let formats = Formats::default().with(Format::Hevc).with(Format::H264);
            let mut encoder = encoder(recipe, formats, outlet);
            let mut picture = |number: u32| {
                let data = scenery.paint(number, number as f32 / 60.0);
                texture.upload(&crate::picture::Pixels {
                    size: Scenery::size(),
                    stride: Scenery::size().width as usize * 4,
                    data,
                });
            };
            picture(0);
            let begin = Instant::now();
            loop {
                match encoder.is_ready(Image::Texture(&texture), 0) {
                    Ok(true) => break,
                    Ok(false) => thread::sleep(Duration::from_millis(5)),
                    Err(error) => return println!("{error}"),
                }
                assert!(begin.elapsed() < Duration::from_secs(20), "never ready");
            }
            let ready = begin.elapsed();
            let mut spent = Duration::ZERO;
            for number in 0..60_u32 {
                picture(number);
                let begin = Instant::now();
                let time = u64::from(number) * 16_667;
                encoder
                    .encode(Image::Texture(&texture), time, Base::Last)
                    .unwrap();
                spent += begin.elapsed();
            }
            let maker = encoder.maker();
            drop(encoder);
            let shots = shots.lock().unwrap();
            let mut decoder = codec::decoder(shots[0].format).unwrap();
            let shown = shots.iter().filter(|shot| {
                let picture = decoder.decode(&shot.data, Some(shot.size));
                picture.is_ok_and(|picture| picture.is_some())
            });
            let shown = shown.count();
            println!(
                "{maker:?}: ready after {ready:?}, {:.1} ms each, {shown} of {}",
                spent.as_secs_f64() * 1000.0 / 60.0,
                shots.len()
            );
            assert!(shown > 40, "{shown}");
        }
    }
}
