//! Films in HDR have to look right on all other screens.

use std::fs;

use super::{busy, sample};
use crate::Canvas;
use crate::native::{Bytes, Foreign, Reel, Wish};

/// A film that nobody is going to watch.
struct Whole(Vec<u8>);

impl Bytes for Whole {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read(&mut self, offset: u64, into: &mut [u8]) -> Option<usize> {
        let rest = self.0.get(offset as usize..).unwrap_or_default();
        let count = rest.len().min(into.len());
        into[..count].copy_from_slice(&rest[..count]);
        Some(count)
    }
}

/// Both ways in which HDR says how bright something is.
#[derive(Clone, Copy, Debug)]
enum Way {
    Pq = 16,
    Hlg = 18,
}

impl Way {
    /// What stands in a film for so many nits.
    fn say(self, nits: f64) -> f64 {
        match self {
            Self::Pq => {
                let y = (nits / 10_000.0).powf(2610.0 / 16_384.0);
                let value = (3424.0 / 4096.0 + 2413.0 / 128.0 * y) / (1.0 + 2392.0 / 128.0 * y);
                value.powf(2523.0 / 32.0)
            }
            // The screen makes differences larger than the camera has seen them.
            Self::Hlg => match (nits / 1000.0).powf(1.0 / 1.2) {
                seen if seen <= 1.0 / 12.0 => (3.0 * seen).sqrt(),
                seen => 0.178_832_77 * (12.0 * seen - 0.284_668_92).ln() + 0.559_910_73,
            },
        }
    }
}

const COLUMN: usize = 16;
const HEIGHT: usize = 32;

/// Somebody who paints pictures in HDR.
struct Painter(Reel);

impl Painter {
    fn new() -> Self {
        let film = Whole(fs::read(sample("h264-aac.mp4")).unwrap());
        Self(Reel::open(Box::new(film), Wish::default()).unwrap())
    }

    /// Paints a picture with columns of these colours: red, green and blue in nits, or the same
    /// amount of each for something grey. Returns what becomes of every column: how bright, how
    /// blue and how red it is.
    fn paint(&mut self, way: Way, columns: &[[f64; 3]]) -> Vec<[f64; 3]> {
        let mut planes = [(); 3].map(|()| Vec::<u8>::new());
        for (place, plane) in planes.iter_mut().enumerate() {
            let share = if place == 0 { 1 } else { 2 };
            let row: Vec<u8> = columns
                .iter()
                .flat_map(|color| {
                    let [red, green, blue] = color.map(|nits| way.say(nits));
                    let bright = 0.2627 * red + 0.678 * green + 0.0593 * blue;
                    let value = match place {
                        0 => 64.0 + 876.0 * bright,
                        1 => 512.0 + 896.0 * (blue - bright) / 1.8814,
                        _ => 512.0 + 896.0 * (red - bright) / 1.4746,
                    };
                    (value.round() as u16).to_le_bytes().repeat(COLUMN / share)
                })
                .collect();
            *plane = row.repeat(HEIGHT / share);
        }
        let width = columns.len() * COLUMN;
        let [light, blue, red] = &planes;
        let foreign = Foreign {
            planes: [(light, 2 * width), (blue, width), (red, width)],
            width: width as u32,
            height: HEIGHT as u32,
            depth: 10,
            layout: 1,
            primaries: 9,
            transfer: way as u8,
            matrix: 9,
            is_full: false,
        };
        let mut canvas = Canvas::new(width as u32, HEIGHT as u32);
        self.0.paint_foreign(&foreign, &mut canvas).unwrap();
        let (pairs, _) = canvas.colour().as_chunks::<2>();
        let average = |values: &mut dyn Iterator<Item = u8>| {
            let (sum, count) = values.fold((0.0, 0.0), |(sum, count), value| {
                (sum + f64::from(value), count + 1.0)
            });
            sum / count
        };
        let columns = (0..columns.len()).map(|column| {
            let of = |across: usize, values: Vec<u8>| {
                let wide = COLUMN / across;
                let rows = values.chunks_exact(width / across);
                let mut own = rows.flat_map(|row| row[column * wide..][..wide].to_vec());
                average(&mut own)
            };
            [
                of(1, canvas.light().to_vec()),
                of(2, pairs.iter().map(|pair| pair[0]).collect()),
                of(2, pairs.iter().map(|pair| pair[1]).collect()),
            ]
        });
        columns.collect()
    }
}

fn greys(nits: &[f64]) -> Vec<[f64; 3]> {
    nits.iter().map(|nits| [*nits; 3]).collect()
}

/// What is not brighter than paper looks as it does without HDR.
#[test]
fn paper_stays_as_white_as_it_is() {
    let _guard = busy();
    let nits = [0.0, 1.0, 5.0, 20.0, 50.0, 100.0, 150.0, 203.0];
    for way in [Way::Pq, Way::Hlg] {
        let shown = Painter::new().paint(way, &greys(&nits));
        for (nits, [bright, blue, red]) in nits.into_iter().zip(shown) {
            let wanted = 16.0 + 219.0 * (nits / 203.0_f64).powf(1.0 / 2.4);
            assert!(
                (bright - wanted).abs() < 2.0,
                "{way:?}, {nits} nits: {bright} instead of {wanted}"
            );
            assert!((blue - 128.0).abs() < 1.0 && (red - 128.0).abs() < 1.0);
        }
    }
}

/// A bright sky still has clouds, and everything else is not too dark next to it.
#[test]
fn the_sun_burns_nothing() {
    let _guard = busy();
    let nits = [5.0, 20.0, 50.0, 100.0, 203.0, 300.0, 450.0, 700.0, 1000.0];
    for way in [Way::Pq, Way::Hlg] {
        let shown = Painter::new().paint(way, &greys(&nits));
        let bright: Vec<f64> = shown.iter().map(|[bright, ..]| *bright).collect();
        let steps: Vec<f64> = bright.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(steps.iter().all(|step| *step > 4.0), "{way:?}: {bright:?}");
        assert!(
            bright[8] > 230.0 && bright[4] > 140.0 && bright[1] > 60.0,
            "{bright:?}"
        );
    }
}

/// Bright colours do not become others, and not white either.
#[test]
fn a_flame_is_still_orange() {
    let _guard = busy();
    let [flame, sky, grass, paper] = [
        [400.0, 120.0, 10.0],
        [150.0, 300.0, 800.0],
        [60.0, 300.0, 40.0],
        [203.0; 3],
    ];
    for way in [Way::Pq, Way::Hlg] {
        let shown = Painter::new().paint(way, &[flame, sky, grass, paper]);
        let [flame, sky, grass] = [0, 1, 2].map(|place| shown[place]);
        assert!(flame[2] > 160.0 && flame[1] < 100.0, "{way:?}: {flame:?}");
        assert!(sky[1] > 145.0 && sky[2] < 120.0, "{way:?}: {sky:?}");
        assert!(grass[1] < 110.0 && grass[2] < 118.0, "{way:?}: {grass:?}");
    }
}

/// The eye needs a moment for another brightness, but not for another scene.
#[test]
fn scenes_change_at_once_and_light_changes_slowly() {
    let _guard = busy();
    let night = greys(&[0.5, 2.0, 5.0, 20.0]);
    let noon = greys(&[20.0, 100.0, 400.0, 900.0]);
    let mut painter = Painter::new();
    for _ in 0..3 {
        painter.paint(Way::Pq, &night);
    }
    let fresh = Painter::new().paint(Way::Pq, &noon);
    assert_eq!(painter.paint(Way::Pq, &noon), fresh);

    // A lamp becomes brighter, and the wall behind it stays as it is.
    let mut last: Option<f64> = None;
    for step in 0..60 {
        let lamp = 400.0 + 10.0 * f64::from(step);
        let wall = painter.paint(Way::Pq, &greys(&[20.0, 100.0, 100.0, lamp]))[1][0];
        // The first picture is another scene.
        if let Some(last) = last.filter(|_| step > 1) {
            assert!((wall - last).abs() < 3.0, "{step}: from {last} to {wall}");
        }
        last = Some(wall);
    }
}
