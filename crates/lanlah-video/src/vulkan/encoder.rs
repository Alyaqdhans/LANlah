//! Encodes pictures, wherever they come from.

use std::sync::Arc;
use std::thread::{self, JoinHandle};

use lanlah_punctual::Turn;

use super::gpu::{Gpu, Task};
use super::session::Session;
use super::shelf::{Plan, Shelf};
use crate::codec::{Base, Encode, Encoded, Image, Outlet, Recipe, VideoError};
use crate::convert::{Converter, Tables};
use crate::format::Formats;
use crate::making::Maker;
use crate::picture::Colours;
use crate::ration::{Kind, Ration, TRIES};

/// If there are so many microseconds between two pictures, nobody has to do without any.
const SLOW: u64 = 50_000;

/// Encodes with the first adapter that can do it.
pub(crate) struct Encoder {
    recipe: Recipe,
    /// Pictures per second that really share the bits.
    rate: f32,
    formats: Formats,
    outlet: Outlet,
    inner: Option<Inner>,
    /// One that is not ready yet. The first one takes half a second.
    making: Option<JoinHandle<Result<Session, VideoError>>>,
}

/// Everything that belongs to pictures of one size.
struct Inner {
    session: Session,
    shelf: Shelf,
    ration: Ration,
    converter: Converter,
    tables: Tables,
    /// When the last picture was taken.
    last: Option<u64>,
}

/// The first adapter that can do it, in the newest format that works there.
fn begin(recipe: Recipe, formats: Formats) -> Result<Session, VideoError> {
    Gpu::first(Task::Encode, |gpu| {
        let mut problem = VideoError::Unsupported("it knows other formats".to_owned());
        for format in formats.iter().filter(|format| gpu.formats.has(*format)) {
            let (adapter, name) = (&gpu.name, format.name());
            match Session::new(gpu, format, recipe.size, recipe.rate) {
                Ok(session) => {
                    tracing::debug!(%adapter, name, ?recipe, "an adapter encodes");
                    return Ok(session);
                }
                Err(error) => {
                    tracing::debug!(%adapter, name, %error, "no encoder");
                    problem = error;
                }
            }
        }
        Err(problem)
    })
}

impl Encoder {
    pub(crate) fn new(recipe: Recipe, formats: Formats, outlet: Outlet) -> Self {
        Self {
            recipe,
            rate: recipe.rate as f32,
            formats,
            outlet,
            inner: None,
            making: None,
        }
    }

    /// Goes on with a session that was made for this.
    fn furnish(&self, session: Session) -> Inner {
        let mut ration = Ration::of(self.recipe);
        ration.set_budget(self.recipe.bits, self.rate);
        Inner {
            shelf: Shelf::new(session.places as usize),
            session,
            ration,
            converter: Converter::default(),
            tables: Tables::new(self.recipe.size, Colours::Shared),
            last: None,
        }
    }
}

impl Inner {
    /// Finds out how large a picture like this one gets that builds on nothing.
    fn weigh(&mut self) -> Result<(), VideoError> {
        let secret = Plan::secret();
        for number in 0..TRIES {
            if let Some(step) = self.ration.plan_try(number) {
                let data = self.session.encode(&secret, step)?;
                self.ration.learn_try(step, data.len());
            }
        }
        Ok(())
    }

    /// Encodes the picture on the desk. Nothing builds on every second one if there should be spare
    /// ones.
    fn encode(
        &mut self,
        time: u64,
        wish: Base,
        has_spares: bool,
    ) -> Result<(Plan, Vec<u8>), VideoError> {
        let Some(last) = self.last.replace(time) else {
            self.weigh()?;
            return self
                .make(time, Base::Nothing, false)
                .map(|(plan, data, _)| (plan, data));
        };
        // While hardly anything happens, every picture should make the next one better.
        let has_spares = has_spares && time.saturating_sub(last) <= SLOW;
        let (plan, data, is_too_large) = self.make(time, wish, has_spares)?;
        if !is_too_large {
            return Ok((plan, data));
        }
        // Everything in it is new. Another one that builds on nothing is there sooner.
        tracing::debug!(bytes = data.len(), "a picture is far too large");
        let (plan, data, _) = self.make(time, Base::Nothing, false)?;
        Ok((plan, data))
    }

    /// The same, and says whether it is far too large for the line.
    fn make(
        &mut self,
        time: u64,
        wish: Base,
        has_spares: bool,
    ) -> Result<(Plan, Vec<u8>, bool), VideoError> {
        let plan = self.shelf.plan(time, wish, has_spares);
        let kind = match plan.base {
            Base::Nothing => Kind::Start,
            _ if plan.is_spare => Kind::Spare,
            _ => Kind::Usual,
        };
        let step = self.ration.next(time, kind);
        let data = self.session.encode(&plan, step)?;
        let is_too_large = self.ration.learn(time, data.len());
        Ok((plan, data, is_too_large))
    }
}

impl Encode for Encoder {
    fn maker(&self) -> Option<Maker> {
        let gpu = &self.inner.as_ref()?.session.gpu;
        Some(Maker::Adapter(Arc::clone(&gpu.name)))
    }

    fn is_ready(&mut self, _image: Image<'_>, _time: u64) -> Result<bool, VideoError> {
        if self.inner.is_some() {
            return Ok(true);
        }
        if let Some(making) = self.making.take() {
            if !making.is_finished() {
                self.making = Some(making);
                return Ok(false);
            }
            let broken = |_| VideoError::Broken("nobody has made the encoder".to_owned());
            let session = making.join().map_err(broken)??;
            self.inner = Some(self.furnish(session));
            return Ok(true);
        }
        let (recipe, formats) = (self.recipe, self.formats);
        let make = move || {
            Turn::Early.take();
            begin(recipe, formats)
        };
        let thread = thread::Builder::new().name("maker".to_owned());
        let making = thread.spawn(make);
        self.making = Some(making.map_err(|error| VideoError::Broken(error.to_string()))?);
        Ok(false)
    }

    fn encode(&mut self, image: Image<'_>, time: u64, wish: Base) -> Result<bool, VideoError> {
        let mut inner = match self.inner.take() {
            Some(inner) => inner,
            None => self.furnish(begin(self.recipe, self.formats)?),
        };
        inner.converter.take(image, &mut inner.tables)?;
        inner.session.load(&inner.tables)?;
        let (plan, data) = inner.encode(time, wish, self.recipe.has_spares)?;
        (self.outlet)(Encoded {
            format: inner.session.format,
            data: data.into(),
            base: plan.base,
            is_spare: plan.is_spare,
            kept: inner.shelf.kept(),
            time,
            size: self.recipe.size,
        });
        self.inner = Some(inner);
        Ok(true)
    }

    fn adapt(&mut self, recipe: Recipe) -> Result<bool, VideoError> {
        let known = self.recipe;
        let is_possible = recipe.size == known.size && recipe.rate <= known.rate;
        if is_possible {
            self.recipe = Recipe {
                content: recipe.content,
                has_spares: recipe.has_spares,
                patience: recipe.patience,
                ..known
            };
            if let Some(inner) = &mut self.inner {
                inner.ration.suit(recipe);
            }
        }
        Ok(is_possible)
    }

    fn set_budget(&mut self, bits: u32, rate: f32) -> Result<(), VideoError> {
        (self.recipe.bits, self.rate) = (bits, rate);
        if let Some(inner) = &mut self.inner {
            inner.ration.set_budget(bits, rate);
        }
        Ok(())
    }

    fn demand(&self) -> Option<f64> {
        let bits = self.inner.as_ref()?.ration.demand()?;
        Some(f64::from(bits) / self.recipe.size.pixels() as f64)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::codec::{self, Content, Decode};
    use crate::fidelity::EncodedBy;
    use crate::format::Format;
    use crate::picture::{Pixels, Planes, Size};
    use crate::scenery::Scenery;
    use crate::units;

    type Shelf = Arc<Mutex<Vec<Encoded>>>;

    fn recipe(size: Size, bits: u32) -> Recipe {
        Recipe {
            size,
            full: size,
            rate: 30,
            bits,
            most: 8_000_000,
            content: Content::Lively,
            by: EncodedBy::default(),
            has_spares: true,
            patience: Duration::ZERO,
        }
    }

    fn image(data: &[u8]) -> Image<'_> {
        Image::Memory(Pixels {
            size: Scenery::size(),
            stride: Scenery::size().width as usize * 4,
            data,
        })
    }

    /// An encoder for a format, and what comes out of it. Nothing if no adapter can do that.
    fn start(format: Format, size: Size, bits: u32) -> Option<(Encoder, Shelf)> {
        let shelf = Shelf::default();
        let outlet = Arc::clone(&shelf);
        let outlet = Arc::new(move |shot| outlet.lock().unwrap().push(shot));
        let formats = Formats::default().with(format);
        let mut encoder = Encoder::new(recipe(size, bits), formats, outlet);
        let mut scenery = Scenery::new(0, false);
        match encoder.encode(image(scenery.paint(0, 0.0)), 0, Base::Nothing) {
            Ok(_) => {}
            Err(VideoError::Unsupported(why)) => {
                println!("{}: {why}", format.name());
                return None;
            }
            Err(error) => panic!("{}: {error}", format.name()),
        }
        shelf.lock().unwrap().clear();
        encoder.inner.as_mut().unwrap().last = None;
        Some((encoder, shelf))
    }

    /// How much of a picture got lost, in decibels. Higher is better.
    fn likeness(picture: &Planes, wanted: &Tables) -> f64 {
        let brightness = picture.brightness();
        let pairs = brightness.iter().zip(&wanted.brightness);
        let wrong: f64 = pairs
            .map(|(is, should)| (f64::from(*is) - f64::from(*should)).powi(2))
            .sum();
        let mean = wrong / wanted.brightness.len() as f64;
        10.0 * (255.0_f64.powi(2) / mean.max(1e-3)).log10()
    }

    /// Shows a picture to somebody. Returns how much it looks like the real one.
    fn show(decoder: &mut dyn Decode, shot: &Encoded, picture: &[u8]) -> f64 {
        let mut wanted = Tables::new(shot.size, Colours::Shared);
        Converter::default()
            .take(image(picture), &mut wanted)
            .unwrap();
        let shown = decoder.decode(&shot.data, Some(shot.size)).unwrap();
        likeness(&shown.expect("it is there at once"), &wanted)
    }

    #[test]
    fn it_gets_ready_somewhere_else() {
        let size = Size::new(640, 360);
        let formats = Formats::default().with(Format::Hevc);
        let mut encoder = Encoder::new(recipe(size, 1_000_000), formats, Arc::new(drop));
        let mut scenery = Scenery::new(0, false);
        let picture = image(scenery.paint(0, 0.0));
        let start = Instant::now();
        loop {
            match encoder.is_ready(picture, 0) {
                Ok(true) => break,
                Ok(false) => thread::sleep(Duration::from_millis(5)),
                Err(VideoError::Unsupported(why)) => return println!("{why}"),
                Err(error) => panic!("{error}"),
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "it is never ready"
            );
        }
        encoder.set_budget(500_000, 15.0).unwrap();
        assert!(encoder.encode(picture, 0, Base::Last).unwrap());
        assert!(matches!(encoder.maker(), Some(Maker::Adapter(_))));
    }

    #[test]
    fn pictures_come_out_as_they_went_in() {
        // The second one does not consist of whole blocks.
        for (size, bits) in [
            (Size::new(1280, 720), 4_000_000),
            (Size::new(1920, 1080), 6_000_000),
        ] {
            for format in [Format::Hevc, Format::H264] {
                let Some((mut encoder, shelf)) = start(format, size, bits) else {
                    continue;
                };
                let mut decoder = codec::decoder(format).unwrap();
                let mut scenery = Scenery::new(0, true);
                let (mut spent, mut bytes, mut worst) = (Duration::ZERO, 0, f64::INFINITY);
                for number in 0..60_u32 {
                    let picture = scenery.paint(number, number as f32 / 30.0);
                    let time = u64::from(number) * 33_333;
                    let begin = Instant::now();
                    encoder.encode(image(picture), time, Base::Last).unwrap();
                    spent += begin.elapsed();
                    let shot = shelf.lock().unwrap().remove(0);
                    assert_eq!(shot.base == Base::Nothing, number == 0);
                    let is_spare = units::is_spare(format, units::units(&shot.data));
                    assert_eq!(
                        (shot.is_spare, is_spare),
                        (number % 2 == 1, number % 2 == 1)
                    );
                    bytes += shot.data.len();
                    worst = worst.min(show(&mut *decoder, &shot, picture));
                }
                println!(
                    "{} by {:?}: {:.1} ms for every picture, {} kbit/s, at least {worst:.1} dB",
                    format.name(),
                    encoder.maker(),
                    spent.as_secs_f64() * 1000.0 / 60.0,
                    bytes * 8 / 2 / 1000,
                );
                assert!(worst > 45.0, "{worst}");
                assert!(bytes * 8 / 2 < bits as usize * 3 / 2, "{bytes}");
            }
        }
    }

    /// A dark window over which a thin, faint line moves up and vanishes, like the settings do.
    fn sweep(share: Option<f32>) -> Vec<u8> {
        let size = Scenery::size();
        let (width, height) = (size.width as usize, size.height as usize);
        let mut picture = [32, 33, 24, 255].repeat(width * height);
        for x in 0..width {
            let Some(share) = share else { break };
            let slope = 0.35 * x as f32 / width as f32;
            for (behind, strength) in [(0.0, 1.0), (0.07, 0.3), (0.14, 0.16), (0.23, 0.1)] {
                let y = (1.0 - share + behind + slope) * height as f32;
                for (row, part) in [(y as usize, 1.0), (y as usize + 1, 0.6)] {
                    let Some(at) = (row < height).then_some((row * width + x) * 4) else {
                        continue;
                    };
                    for (channel, line) in [(0, 85.0), (1, 139.0), (2, 233.0)] {
                        let old = f32::from(picture[at + channel]);
                        let new = old + (line - old) * strength * part;
                        picture[at + channel] = new as u8;
                    }
                }
            }
        }
        picture
    }

    #[test]
    fn nothing_stays_behind_when_everything_stands_still() {
        let size = Size::new(1920, 1080);
        for format in [Format::Hevc, Format::H264] {
            for bits in [600_000, 2_000_000, 8_000_000] {
                let Some((mut encoder, shelf)) = start(format, size, bits) else {
                    continue;
                };
                let mut decoder = codec::decoder(format).unwrap();
                let mut time = 0;
                let mut last = None;
                for number in 0..46_u32 {
                    let is_moving = (4..40).contains(&number);
                    let share = is_moving.then(|| (number - 4) as f32 / 36.0 * 1.6);
                    let picture = sweep(share);
                    time += if number < 40 { 16_667 } else { 120_000 };
                    encoder.encode(image(&picture), time, Base::Last).unwrap();
                    let shot = shelf.lock().unwrap().remove(0);
                    last = decoder.decode(&shot.data, Some(shot.size)).unwrap();
                }
                let last = last.unwrap();
                let mut wanted = Tables::new(size, Colours::Shared);
                let still = sweep(None);
                Converter::default()
                    .take(image(&still), &mut wanted)
                    .unwrap();
                let pairs = last.brightness().iter().zip(&wanted.brightness);
                let wrong: Vec<u8> = pairs.map(|(is, should)| is.abs_diff(*should)).collect();
                // The brightness has 256 steps, and nobody sees so few of them.
                let most = *wrong.iter().max().unwrap();
                assert!(most <= 6, "{} at {bits}: {most}", format.name());
            }
        }
    }

    /// Somebody misses some pictures, and goes on from an older one that they have.
    #[test]
    fn whoever_has_missed_something_goes_on_from_an_older_one() {
        let size = Size::new(1280, 720);
        let Some((mut encoder, shelf)) = start(Format::Hevc, size, 4_000_000) else {
            return;
        };
        let (mut everybody, mut somebody) = (
            codec::decoder(Format::Hevc).unwrap(),
            codec::decoder(Format::Hevc).unwrap(),
        );
        let mut scenery = Scenery::new(0, true);
        let mut kept = None;
        let mut repaired = 0;
        for number in 0..90_u32 {
            let picture = scenery.paint(number, number as f32 / 30.0);
            let time = u64::from(number) * 33_333;
            // They miss five of them, and say so a little later.
            let is_missed = (40..45).contains(&number);
            let wish = if number == 50 {
                Base::Kept(kept.expect("something is always kept"))
            } else {
                Base::Last
            };
            encoder.encode(image(picture), time, wish).unwrap();
            let shot = shelf.lock().unwrap().remove(0);
            assert_eq!(shot.base, if number == 0 { Base::Nothing } else { wish });
            if number == 39 {
                // The newest one that they have, and that is not going to be replaced soon.
                kept = shot.kept.into_iter().flatten().max();
            }
            let likeness = show(&mut *everybody, &shot, picture);
            assert!(likeness > 45.0, "{number}: {likeness}");
            if number == 50 {
                repaired = shot.data.len();
            }
            if !is_missed && !(45..50).contains(&number) {
                let likeness = show(&mut *somebody, &shot, picture);
                assert!(likeness > 45.0, "{number}: {likeness}");
            }
        }
        encoder
            .encode(image(scenery.paint(90, 3.0)), 3_000_000, Base::Nothing)
            .unwrap();
        let whole = shelf.lock().unwrap().remove(0).data.len();
        println!("a repair has {repaired} bytes, and a picture that builds on nothing {whole}");
        assert!(2 * repaired < whole);
    }
}
