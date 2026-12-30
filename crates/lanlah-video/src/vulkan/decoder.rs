//! Decodes on the graphics adapter through Vulkan.

use std::ffi::c_void;
use std::sync::Arc;

use super::gpu::{Gpu, Task};
use super::play::{Look, Plan, Player};
use super::{read_avc, read_hevc, trial};
use crate::codec::{Decode, VideoError};
use crate::format::Format;
use crate::making::Maker;
use crate::picture::{Colours, Planes, Pool, Size};
use crate::units::units;

/// Reads a stream, whatever its format is.
enum Reader {
    Hevc(read_hevc::Reader),
    Avc(read_avc::Reader),
}

impl Reader {
    fn new(format: Format) -> Self {
        match format {
            Format::Hevc => Self::Hevc(read_hevc::Reader::default()),
            _ => Self::Avc(read_avc::Reader::default()),
        }
    }

    /// Whether a unit belongs to a picture.
    fn is_slice(&self, unit: &[u8]) -> bool {
        match self {
            Self::Hevc(_) => read_hevc::Reader::is_slice(unit),
            Self::Avc(_) => read_avc::Reader::is_slice(unit),
        }
    }

    /// Whether a picture begins with this slice. In both formats, that is the first thing it says.
    fn is_first(&self, slice: &[u8]) -> bool {
        let head = match self {
            Self::Hevc(_) => 2,
            Self::Avc(_) => 1,
        };
        slice.get(head).is_some_and(|byte| byte >> 7 == 1)
    }

    /// Learns from a header. Returns whether there was anything new in it.
    fn learn(&mut self, unit: &[u8]) -> Result<bool, VideoError> {
        match self {
            Self::Hevc(reader) => reader.learn(unit),
            Self::Avc(reader) => reader.learn(unit),
        }
    }

    /// What the picture looks like that begins with this slice.
    fn look(&self, unit: &[u8]) -> Option<Look> {
        match self {
            Self::Hevc(reader) => reader.look(unit),
            Self::Avc(reader) => reader.look(unit),
        }
    }

    /// Describes everything that it knows.
    fn tell<T>(&self, run: impl FnOnce(*const c_void) -> T) -> T {
        match self {
            Self::Hevc(reader) => reader.tell(|info| run((&raw const *info).cast())),
            Self::Avc(reader) => reader.tell(|info| run((&raw const *info).cast())),
        }
    }

    /// Begins anew with so many places.
    fn begin(&mut self, places: usize) {
        match self {
            Self::Hevc(reader) => reader.begin(places),
            Self::Avc(reader) => reader.begin(places),
        }
    }

    fn plan(&mut self, slices: &[&[u8]]) -> Result<Plan, VideoError> {
        match self {
            Self::Hevc(reader) => reader.plan(slices),
            Self::Avc(reader) => reader.plan(slices),
        }
    }
}

/// Decodes with the first graphics adapter that can do it.
pub(crate) struct Decoder {
    player: Option<Player>,
    reader: Reader,
    gpu: Arc<Gpu>,
    format: Format,
    /// Whether the adapter has not heard of the latest headers yet.
    is_new: bool,
    pool: Pool,
}

impl Decoder {
    pub(crate) fn new(format: Format) -> Result<Self, VideoError> {
        Gpu::first(Task::Decode, |gpu| {
            if !gpu.formats.has(format) {
                let reason = format!("{} does not know {}", gpu.name, format.name());
                return Err(VideoError::Unsupported(reason));
            }
            trial::pass(gpu, format, || Ok(Box::new(Self::on(gpu, format))))?;
            Ok(Self::on(gpu, format))
        })
    }

    fn on(gpu: &Arc<Gpu>, format: Format) -> Self {
        Self {
            player: None,
            reader: Reader::new(format),
            gpu: Arc::clone(gpu),
            format,
            is_new: false,
            pool: Pool::default(),
        }
    }

    /// Gets ready for pictures that look like that. Other ones need a session of their own.
    fn prepare(&mut self, look: Look) -> Result<(), VideoError> {
        let is_fit = |player: &Player| player.look == look;
        if !self.player.as_ref().is_some_and(is_fit) {
            // Its memory can be used again.
            self.player = None;
            let player = Player::new(&self.gpu, self.format, look)?;
            self.reader.begin(player.places);
            self.player = Some(player);
            self.is_new = true;
        }
        if let Some(player) = self.player.as_mut().filter(|_| self.is_new) {
            // SAFETY: The reader is one for this format, and it describes everything that is
            // needed.
            self.reader.tell(|about| unsafe { player.learn(about) })?;
            self.is_new = false;
        }
        Ok(())
    }
}

impl Decode for Decoder {
    fn maker(&self) -> Maker {
        Maker::Adapter(Arc::clone(&self.gpu.name))
    }

    fn decode(
        &mut self,
        data: &[u8],
        shown: Option<Size>,
    ) -> Result<Option<Arc<Planes>>, VideoError> {
        let units = units(data);
        for unit in &units {
            self.is_new |= self.reader.learn(unit)?;
        }
        let slices = units.into_iter().filter(|unit| self.reader.is_slice(unit));
        let mut slices: Vec<_> = slices.collect();
        let Some(first) = slices.first() else {
            return Ok(None);
        };
        let strange = || VideoError::Broken("nobody understands a picture".to_owned());
        let look = self.reader.look(first).ok_or_else(strange)?;
        self.prepare(look)?;
        // Every picture comes on its own.
        let mut others = slices.iter().skip(1);
        if let Some(next) = others.position(|unit| self.reader.is_first(unit)) {
            slices.truncate(next + 1);
        }
        let plan = self.reader.plan(&slices)?;
        let Some(player) = &mut self.player else {
            return Ok(None);
        };
        player.play(&slices, &plan, shown.is_some())?;
        let Some(shown) = shown else {
            return Ok(None);
        };
        let data = player.read()?;
        let paint = |planes: &mut Planes| planes.cut(data, look.layout());
        let size = look.size.overlap(shown);
        Ok(Some(self.pool.paint(size, Colours::Shared, paint)))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use super::super::encoder::Encoder;
    use super::super::gpu::NEEDS_CARRIER;
    use super::*;
    use crate::codec::{Base, Content, Encode, Encoded, Image, Outlet, Recipe};
    use crate::convert::{Converter, Tables};
    use crate::fidelity::EncodedBy;
    use crate::format::Formats;
    use crate::picture::Pixels;
    #[cfg(windows)]
    use crate::scenery::Scene;
    use crate::scenery::Scenery;

    /// It does not consist of whole blocks.
    const SIZE: Size = Size::new(1100, 618);
    /// What was missed in the middle of a show, and the picture that repairs that.
    const MISSED: std::ops::Range<u32> = 40..45;
    const REPAIR: u32 = 50;

    type Shelf = Arc<Mutex<Vec<Encoded>>>;

    fn recipe(size: Size) -> Recipe {
        Recipe {
            size,
            full: Scenery::size(),
            rate: 30,
            bits: 4_000_000,
            most: 8_000_000,
            content: Content::Lively,
            by: EncodedBy::Adapter,
            has_spares: false,
            patience: Duration::ZERO,
        }
    }

    fn outlet() -> (Outlet, Shelf) {
        let shelf = Shelf::default();
        let outlet = Arc::clone(&shelf);
        (
            Arc::new(move |shot| outlet.lock().unwrap().push(shot)),
            shelf,
        )
    }

    const fn pixels(data: &[u8]) -> Pixels<'_> {
        Pixels {
            size: Scenery::size(),
            stride: Scenery::size().width as usize * 4,
            data,
        }
    }

    /// What an encoder makes of a show, in which somebody has to go on from an older picture, and
    /// somebody else joins later. Nothing if it cannot do that.
    fn record(
        encoder: &mut dyn Encode,
        shelf: &Shelf,
        mut scenery: Scenery,
        give: impl Fn(&mut dyn Encode, &[u8], u64, Base) -> Result<bool, VideoError>,
    ) -> Result<Vec<Encoded>, VideoError> {
        let mut shots: Vec<Encoded> = Vec::new();
        for number in 0..90_u32 {
            let picture = scenery.paint(number, number as f32 / 30.0);
            let kept = shots.get(MISSED.start as usize - 1).map(|shot| shot.kept);
            let kept = kept.and_then(|kept| kept.into_iter().flatten().max());
            let wish = match number {
                0 | 70 => Base::Nothing,
                REPAIR => kept.map_or(Base::Last, Base::Kept),
                _ => Base::Last,
            };
            let begin = Instant::now();
            while !give(encoder, picture, u64::from(number) * 33_333, wish)? {
                assert!(begin.elapsed() < Duration::from_secs(5), "it is stuck");
            }
            while shelf.lock().unwrap().is_empty() {
                assert!(begin.elapsed() < Duration::from_secs(5), "nothing came");
                std::thread::sleep(Duration::from_micros(200));
            }
            shots.push(shelf.lock().unwrap().remove(0));
        }
        Ok(shots)
    }

    /// Shows a show to somebody who has missed something, and who does not look all the time.
    /// `check` gets whatever is there to see.
    fn watch(
        name: &str,
        shots: &[Encoded],
        decoder: &mut dyn Decode,
        mut check: impl FnMut(u32, &Encoded, Arc<Planes>),
    ) {
        let is_repaired = matches!(shots[REPAIR as usize].base, Base::Kept(_));
        let mut spent = Duration::ZERO;
        for (number, shot) in (0..).zip(shots) {
            if is_repaired && (MISSED.start..REPAIR).contains(&number) {
                continue;
            }
            let is_seen = number % 11 != 3;
            let begin = Instant::now();
            let shown = decoder.decode(&shot.data, is_seen.then_some(shot.size));
            spent += begin.elapsed();
            let shown = shown.unwrap_or_else(|error| panic!("{name}, {number}: {error}"));
            assert_eq!(shown.is_some(), is_seen, "{name}, {number}");
            if let Some(shown) = shown {
                assert_eq!(shown.size(), shot.size, "{name}, {number}");
                check(number, shot, shown);
            }
        }
        let each = spent.as_secs_f64() * 1000.0 / shots.len() as f64;
        println!("{name}: {each:.2} ms for every picture, with a repair: {is_repaired}");
    }

    /// Our own decoder, unless no adapter can do that.
    fn ours(format: Format) -> Option<Decoder> {
        match Decoder::new(format) {
            Ok(decoder) => Some(decoder),
            Err(error) => {
                println!("{}: {error}", format.name());
                None
            }
        }
    }

    /// Decibels between what a picture shows and what it should.
    fn likeness(shown: &Planes, wanted: &Tables) -> f64 {
        let pairs = shown.brightness().iter().zip(&wanted.brightness);
        let wrong: f64 = pairs
            .map(|(is, should)| f64::from(is.abs_diff(*should)).powi(2))
            .sum();
        let mean = wrong / wanted.brightness.len() as f64;
        10.0 * (255.0_f64.powi(2) / mean.max(1e-3)).log10()
    }

    #[test]
    fn it_shows_what_the_own_encoder_has_seen() {
        for (format, needs_carrier) in [
            (Format::Hevc, false),
            (Format::H264, false),
            (Format::Hevc, true),
            (Format::H264, true),
        ] {
            NEEDS_CARRIER.set(needs_carrier);
            let Some(mut decoder) = ours(format) else {
                continue;
            };
            let (outlet, shelf) = outlet();
            let formats = Formats::default().with(format);
            let mut encoder = Encoder::new(recipe(SIZE), formats, outlet);
            let mut scenery = Scenery::new(0, true);
            let shots = scenery.clone();
            let shots = record(&mut encoder, &shelf, shots, |encoder, data, time, wish| {
                encoder.encode(Image::Memory(pixels(data)), time, wish)
            });
            let shots = match shots {
                Ok(shots) => shots,
                Err(error) => {
                    println!("{}: {error}", format.name());
                    continue;
                }
            };
            let mut worst = f64::MAX;
            let others = decoder.gpu.carrier.iter().count();
            let name = format!("{} by {:?} and {others}", format.name(), decoder.maker());
            assert!(others == 1 || !needs_carrier, "{name}");
            watch(&name, &shots, &mut decoder, |number, shot, shown| {
                let picture = scenery.paint(number, number as f32 / 30.0);
                let mut wanted = Tables::new(shot.size, Colours::Shared);
                Converter::default()
                    .take(Image::Memory(pixels(picture)), &mut wanted)
                    .unwrap();
                worst = worst.min(likeness(&shown, &wanted));
            });
            println!("{name}: at least {worst:.1} dB");
            assert!(worst > 44.0, "{name}: {worst:.1} dB");
        }
    }

    /// Shows the same to our own decoder and to the one of the system. They have to come to
    /// exactly the same result.
    #[cfg(windows)]
    fn compare(format: Format, name: &str, shots: &[Encoded]) {
        let Some(mut decoder) = ours(format) else {
            return;
        };
        let mut theirs = Vec::new();
        let mut system = crate::windows::Decoder::new(format).unwrap();
        watch(name, shots, &mut system, |_, _, shown| theirs.push(shown));
        let mut theirs = theirs.into_iter();
        watch(name, shots, &mut decoder, |number, _, shown| {
            let is_same = Some(shown) == theirs.next();
            assert!(is_same, "{name}: picture {number} is another one");
        });
    }

    #[cfg(windows)]
    #[test]
    fn it_shows_the_same_as_the_decoder_of_the_system() {
        let storm = Scene {
            has_storm: true,
            ..Scene::default()
        };
        for format in [Format::Hevc, Format::H264] {
            let formats = Formats::default().with(format);
            let (outlet, shelf) = outlet();
            let mut encoder = Encoder::new(recipe(SIZE), formats, outlet);
            let scenery = Scenery::of(storm);
            let shots = record(
                &mut encoder,
                &shelf,
                scenery,
                |encoder, data, time, wish| encoder.encode(Image::Memory(pixels(data)), time, wish),
            );
            match shots {
                Ok(shots) => compare(format, &format!("own {}", format.name()), &shots),
                Err(error) => println!("own {}: {error}", format.name()),
            }
            for texture in crate::windows::textures(Scenery::size()) {
                let (outlet, shelf) = self::outlet();
                let mut encoder = crate::windows::Encoder::new(recipe(SIZE), formats, outlet);
                let scenery = Scenery::of(storm);
                let shots = record(
                    &mut encoder,
                    &shelf,
                    scenery,
                    |encoder, data, time, wish| {
                        texture.upload(&pixels(data));
                        encoder.encode(Image::Texture(&texture), time, wish)
                    },
                );
                let name = format!("{} from {:?}", format.name(), encoder.maker());
                match shots {
                    Ok(shots) => compare(format, &name, &shots),
                    Err(error) => println!("{name}: {error}"),
                }
            }
        }
    }

    /// A sum over a picture, in which every colour stands on its own, as others publish it.
    fn sum(planes: &Planes) -> u32 {
        let (mut low, mut high) = (0_u32, 0_u32);
        let (blue, red) = (
            planes.colour().iter().step_by(2),
            planes.colour().iter().skip(1).step_by(2),
        );
        for byte in planes.brightness().iter().chain(blue).chain(red) {
            low = (low + u32::from(*byte)) % 65_521;
            high = (high + low) % 65_521;
        }
        high << 16 | low
    }

    /// Decodes the official streams for one of the formats: `h264` or `hevc` in the folder that
    /// `LANLAH_STREAMS` names, with the sums of all pictures in `ref`. The names are those of
    /// `FFmpeg`, which publishes all of them.
    #[test]
    #[ignore = "it needs streams that are not in here"]
    fn it_understands_the_official_streams() {
        let folder = std::env::var("LANLAH_STREAMS").expect("a folder");
        let folder = std::path::Path::new(&folder);
        let mut wrong = Vec::new();
        for (format, kind) in [(Format::H264, "h264"), (Format::Hevc, "hevc")] {
            let mut files: Vec<_> = std::fs::read_dir(folder.join(kind))
                .unwrap()
                .map(|file| file.unwrap().path())
                .collect();
            files.sort();
            for file in files {
                let name = file.file_stem().unwrap().to_string_lossy().into_owned();
                let sums = folder.join(format!("ref/{kind}-conformance-{name}"));
                let sums = std::fs::read_to_string(sums).unwrap();
                let mut wanted: Vec<_> = sums
                    .lines()
                    .filter(|line| !line.starts_with('#'))
                    .filter_map(|line| line.rsplit(',').next()?.trim().strip_prefix("0x"))
                    .filter_map(|sum| u32::from_str_radix(sum, 16).ok())
                    .collect();
                let data = std::fs::read(&file).unwrap();
                let (sums, spent, problem) = play(format, &data);
                // They are not published in the order in which they are decoded.
                let all = wanted.len();
                for sum in &sums {
                    if let Some(place) = wanted.iter().position(|wanted| wanted == sum) {
                        wanted.swap_remove(place);
                    }
                }
                let right = all - wanted.len();
                let is_right = right == all && problem.is_none();
                let word = if is_right { "right" } else { "WRONG" };
                let each = spent.as_secs_f64() * 1000.0 / sums.len().max(1) as f64;
                println!("{word} {kind} {name}: {right} of {all}, {each:.2} ms, {problem:?}");
                if !is_right {
                    wrong.push(name);
                }
            }
        }
        println!("{} are wrong: {wrong:?}", wrong.len());
    }

    /// Decodes a file until something goes wrong. Returns the sums of all pictures, and how long
    /// it has taken.
    fn play(format: Format, data: &[u8]) -> (Vec<u32>, Duration, Option<VideoError>) {
        let reader = Reader::new(format);
        let mut pictures: Vec<Vec<u8>> = vec![Vec::new()];
        let mut has_slice = false;
        for unit in units(data) {
            let is_slice = reader.is_slice(unit);
            // Whatever comes before the first slice belongs to it.
            if has_slice && (!is_slice || reader.is_first(unit)) {
                pictures.push(Vec::new());
                has_slice = false;
            }
            has_slice |= is_slice;
            let picture = pictures.last_mut().unwrap();
            picture.extend([0, 0, 1]);
            picture.extend(unit);
        }
        let mut decoder = Decoder::new(format).unwrap();
        let everything = Size::new(u32::MAX, u32::MAX);
        let (mut sums, mut spent) = (Vec::new(), Duration::ZERO);
        for picture in pictures {
            let begin = Instant::now();
            let shown = decoder.decode(&picture, Some(everything));
            spent += begin.elapsed();
            match shown {
                Ok(shown) => sums.extend(shown.map(|shown| sum(&shown))),
                Err(error) => return (sums, spent, Some(error)),
            }
        }
        (sums, spent, None)
    }
}
