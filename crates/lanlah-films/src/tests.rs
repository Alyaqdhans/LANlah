//! Watches the films in `samples/`, which say themselves what should be seen and heard.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::canvas::Canvas;
use crate::contents::{Contents, Kind};
use crate::errand::Errand;
use crate::native::Wish;
use crate::script::{News, Order, to_samples};
use crate::{Booth, Film, LocalFile, Source, Way, cut, look};

mod broken;
mod glare;
mod watching;

/// A picture of them is seen for so many microseconds, and there are so many.
const PICTURE: i64 = 40_000;
const PICTURES: i64 = 100;
/// Nothing in these tests takes longer.
const PATIENCE: Duration = Duration::from_secs(20);

/// Whoever looks at when something happens has to be alone. All others use the processor as much as
/// they can.
static PEACE: RwLock<()> = RwLock::new(());

/// For a test that needs nothing but the processor.
fn busy() -> RwLockReadGuard<'static, ()> {
    PEACE.read().unwrap_or_else(PoisonError::into_inner)
}

/// For a test that nobody may disturb.
pub(crate) fn alone() -> RwLockWriteGuard<'static, ()> {
    PEACE.write().unwrap_or_else(PoisonError::into_inner)
}

/// What the fields below the number look like: brightness, blue and red.
const FIELDS: [[i32; 3]; 4] = [
    [80, 112, 198],
    [125, 96, 79],
    [74, 191, 118],
    [126, 128, 128],
];

pub(crate) fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("samples")
        .join(name)
}

pub(crate) fn open(path: &Path) -> Arc<dyn Source> {
    Arc::new(LocalFile::open(path).unwrap())
}

/// All of them.
fn samples() -> Vec<String> {
    let files = fs::read_dir(sample("")).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    let mut films: Vec<String> = names.filter(|name| name != "make.py").collect();
    films.sort();
    assert_eq!(films.len(), 21);
    films
}

/// The average of a part of a plane, which has `channels` values for every place.
fn average(
    plane: &[u8],
    row: usize,
    x: (usize, usize),
    y: (usize, usize),
    step: (usize, usize),
) -> i32 {
    let (channels, channel) = step;
    let values = (y.0..y.1).flat_map(|y| (x.0..x.1).map(move |x| (x, y)));
    let values = values.map(|(x, y)| i32::from(plane[y * row + x * channels + channel]));
    let (count, sum) = values.fold((0, 0), |(count, sum), value| (count + 1, sum + value));
    sum / count
}

/// Which picture this is.
pub(crate) fn number(canvas: &Canvas) -> i64 {
    let (width, height) = (canvas.width as usize, canvas.height as usize);
    let field = width / 8;
    (0..8).fold(0, |number, bit| {
        let x = (bit * field + field / 4, bit * field + field * 3 / 4);
        let light = average(canvas.light(), width, x, (height / 12, height / 4), (1, 0));
        number << 1 | i64::from(light > 125)
    })
}

/// How far the colours are from what they should be.
fn distance(canvas: &Canvas) -> i32 {
    let (width, height) = (canvas.width as usize, canvas.height as usize);
    let field = width / 4;
    let all = FIELDS.iter().enumerate().flat_map(|(place, wanted)| {
        let x = (place * field + field / 4, place * field + field * 3 / 4);
        let y = (height / 2, height * 7 / 8);
        let half = ((x.0 / 2, x.1 / 2), (y.0 / 2, y.1 / 2));
        let colour = |channel| average(canvas.colour(), width, half.0, half.1, (2, channel));
        let seen = [
            average(canvas.light(), width, x, y, (1, 0)),
            colour(0),
            colour(1),
        ];
        (0..3).map(move |value| (seen[value] - wanted[value]).abs())
    });
    all.max().unwrap()
}

/// What comes of a film from one place on.
#[derive(Default)]
struct Showing {
    pictures: Vec<(i64, Canvas)>,
    sound: Vec<(i64, Vec<[f32; 2]>)>,
}

impl Showing {
    fn numbers(&self) -> Vec<i64> {
        self.pictures
            .iter()
            .map(|(_, canvas)| number(canvas))
            .collect()
    }

    /// When something is heard at this time or after it.
    fn heard_at(&self, time: i64) -> Option<i64> {
        let end = |piece: &&(i64, Vec<[f32; 2]>)| piece.0 + piece.1.len() as i64 * 1000 / 48;
        let piece = self.sound.iter().find(|piece| end(piece) > time)?;
        Some(piece.0.max(time))
    }

    /// When something begins to beep in one ear within a third of a second around a time.
    fn beep(&self, ear: usize, around: i64) -> Option<i64> {
        let near = (around - 333_000)..(around + 333_000);
        let pieces = self.sound.iter().flat_map(|(time, samples)| {
            let times = (0..samples.len() as i64).map(move |place| time + place * 1000 / 48);
            times.zip(samples)
        });
        let mut loud = pieces.filter(|(time, pair)| near.contains(time) && pair[ear].abs() > 0.08);
        loud.next().map(|(time, _)| time)
    }
}

fn wish() -> Wish {
    Wish {
        threads: 2,
        has_help: false,
        ..Wish::default()
    }
}

/// Plays a film from a time to the end, as fast as possible. Everybody would see pictures of the
/// right size, but for these tests, they come as the camera has seen them.
fn play(errand: &mut Errand<'_>, contents: &Contents, turn: u32, time: i64) -> Showing {
    let way = Way::Exact;
    errand.order(&Order::Go { turn, time, way }, &[]).unwrap();
    let room = Order::Room {
        pictures: 1000,
        samples: 48_000 * 20,
    };
    errand.order(&room, &[]).unwrap();
    let mut showing = Showing::default();
    let mut missing = errand.playing.clone();
    while !missing.is_empty() {
        let (news, load) = errand.next().unwrap().expect("there was enough time");
        match news {
            News::Picture {
                turn: own,
                time,
                width,
                height,
                ..
            } if own == turn => {
                let (wide, high) = contents.shown().unwrap();
                assert!(wide.abs_diff(width) < 2 && high.abs_diff(height) < 2);
                // The number is only on top if nobody has turned it.
                let turn = contents.usual(Kind::Pictures).unwrap().look.unwrap().turn;
                let canvas = Canvas::of(width, height, load).unwrap();
                showing.pictures.push((time, canvas.turned(4 - turn)));
            }
            News::Sound { turn: own, time } if own == turn => {
                showing.sound.push((time, to_samples(&load)));
            }
            News::Over { turn: own, kind } if own == turn => missing.retain(|other| *other != kind),
            _ => {}
        }
    }
    showing
}

fn is_old(name: &str) -> bool {
    let old = ["mpeg", "wmv", "flv", "h263", "theora", "vp8"];
    old.iter().any(|kind| name.contains(kind))
}

#[test]
fn every_film_is_seen_and_heard_from_one_end_to_the_other() {
    let _guard = busy();
    for name in samples() {
        let source = open(&sample(&name));
        let mut errand = Errand::begin(&source, &Booth::Here, wish()).unwrap();
        errand.until = Some(Instant::now() + PATIENCE);
        let contents = errand
            .open()
            .unwrap_or_else(|trouble| panic!("{name}: {trouble}"));
        let shown = contents.shown().unwrap();
        let size = match () {
            () if name.contains("turned") => (96, 128),
            () if name.contains("wide") => (171, 96),
            // Its pixels were never square.
            () if name.starts_with("h263") => (140, 96),
            () => (128, 96),
        };
        assert_eq!(shown, size, "{name}");
        // Files without an index can only be looked at from both ends.
        let length = contents.duration.unwrap();
        assert!((3_700_000..4_200_000).contains(&length), "{name}: {length}");

        let showing = play(&mut errand, &contents, 1, 0);
        let numbers = showing.numbers();
        let wanted: Vec<i64> = (0..PICTURES).collect();
        assert_eq!(numbers, wanted, "{name}");
        // Some files only count thousandths of a second, and some let the first picture wait.
        let (time, canvas) = &showing.pictures[60];
        let shift = time - 60 * PICTURE;
        for (place, (time, _)) in (0..).zip(&showing.pictures).skip(1) {
            let late = time - shift - place * PICTURE;
            assert!(late.abs() <= 1_000, "{name}: {place} at {time}");
        }
        let far = distance(canvas);
        if !name.contains("bright") {
            assert!(far <= 3, "{name}: {far}");
        }

        if contents.usual(Kind::Sound).is_none() {
            continue;
        }
        // Every beep belongs to a picture.
        for (second, ears) in [(1, [true, false]), (2, [false, true]), (3, [true, true])] {
            for (ear, beeps) in ears.into_iter().enumerate() {
                let beeps = beeps || name.contains("full-range");
                let time = showing.beep(ear, second * 1_000_000 + shift);
                let Some(time) = time else {
                    assert!(!beeps, "{name}: nothing beeps at {second}");
                    continue;
                };
                assert!(beeps, "{name}: the other ear beeps at {second}");
                let late = time - second * 1_000_000 - shift;
                let bound = if is_old(&name) { 60_000 } else { 6_000 };
                assert!(late.abs() < bound, "{name}: {late} at {second}");
            }
        }
    }
}

#[test]
fn whoever_goes_somewhere_sees_and_hears_what_belongs_there() {
    let _guard = busy();
    for name in samples() {
        let source = open(&sample(&name));
        let mut errand = Errand::begin(&source, &Booth::Here, wish()).unwrap();
        errand.until = Some(Instant::now() + PATIENCE);
        let contents = errand.open().unwrap();
        let all = play(&mut errand, &contents, 1, 0);
        // Forwards and backwards, onto places where the film can begin, close to them, and beyond
        // the end.
        let times = [
            500, 1_000, 1_990, 3_600, 2_510, 20, 980, 3_950, 2_000, 9_000, 0,
        ];
        for (turn, time) in (2..).zip(times.map(|millis| millis * 1_000)) {
            let showing = play(&mut errand, &contents, turn, time);
            let seen = all.pictures.iter().rposition(|(shown, _)| *shown <= time);
            let seen = seen.unwrap_or(0) as i64;
            let numbers = showing.numbers();
            let is_end = time > 3_900_000;
            if is_end {
                // Whoever goes to the end still sees something.
                assert!(
                    numbers.last() == Some(&(PICTURES - 1)),
                    "{name}: {numbers:?} at {time}"
                );
                assert!(numbers.len() < 9, "{name}: {numbers:?} at {time}");
                continue;
            }
            let wanted: Vec<i64> = (seen..PICTURES).collect();
            assert_eq!(numbers, wanted, "{name} at {time}");
            let times: Vec<i64> = showing.pictures.iter().map(|(time, _)| *time).collect();
            let before = all.pictures[seen as usize..].iter().map(|(time, _)| *time);
            assert_eq!(times, before.collect::<Vec<_>>(), "{name} at {time}");
            if contents.usual(Kind::Sound).is_none() {
                continue;
            }
            let heard = showing.sound.first().map(|(time, _)| *time).unwrap();
            let wanted = all.heard_at(time).unwrap();
            // What lies in front of the picture with which the film goes on may be missing.
            assert!((heard - wanted).abs() < 30_000, "{name}: {heard} at {time}");
            // It beeps when it did before.
            for second in 1..4 {
                let around = second * 1_000_000;
                let ear = usize::from(second == 2);
                let (then, now) = (all.beep(ear, around), showing.beep(ear, around));
                if then.is_some_and(|then| then > time + 60_000) {
                    let late = now.unwrap() - then.unwrap();
                    assert!(late.abs() < 3_000, "{name}: {late} at {second} from {time}");
                }
            }
        }
    }
}

#[test]
fn others_see_what_a_film_is_about() {
    let _guard = busy();
    for name in samples() {
        let source = open(&sample(&name));
        let outline = look(&source, &Booth::Here, wish(), (16, 64, 96), PATIENCE).unwrap();
        let turn = outline
            .contents
            .usual(Kind::Pictures)
            .unwrap()
            .look
            .unwrap()
            .turn;
        // In so short a film, more would look the same.
        assert!(
            (9..=10).contains(&outline.tiles.len()),
            "{name}: {}",
            outline.tiles.len()
        );
        for (place, tile) in outline.tiles.iter().enumerate() {
            let (width, height) = tile.canvas.size();
            assert!(width.max(height) == 64, "{name}: {width} × {height}");
            let seen = number(&tile.canvas.turned(4 - turn));
            let wanted = place as i64 * PICTURES / outline.tiles.len() as i64;
            assert!(
                (seen - wanted).abs() <= 7,
                "{name}: {seen} instead of {wanted}"
            );
        }
        let poster = outline.poster.unwrap();
        assert_eq!(poster.canvas.width.max(poster.canvas.height), 96);
        let shown = number(&poster.canvas.turned(4 - turn));
        assert!((8..=12).contains(&shown), "{name}: {shown}");
    }
}

#[test]
fn places_are_found_quickly_in_long_films() {
    let _guard = busy();
    for name in samples() {
        let source = open(&sample(&name));
        let mut errand = Errand::begin(&source, &Booth::Here, wish()).unwrap();
        errand.until = Some(Instant::now() + PATIENCE);
        let contents = errand.open().unwrap();
        let turn = contents.usual(Kind::Pictures).unwrap().look.unwrap().turn;
        let times = [2_100_000, 0, 3_500_000, 1_040_000, 990_000].to_vec();
        errand
            .order(
                &Order::Visit {
                    times: times.clone(),
                },
                &[],
            )
            .unwrap();
        let mut seen = vec![None; times.len()];
        loop {
            match errand.next().unwrap().unwrap() {
                (
                    News::Picture {
                        turn: place,
                        time,
                        width,
                        height,
                        ..
                    },
                    load,
                ) => {
                    let canvas = Canvas::of(width, height, load).unwrap();
                    seen[place as usize] = Some((time, number(&canvas.turned(4 - turn))));
                }
                (News::Done, _) => break,
                _ => {}
            }
        }
        for (time, seen) in times.iter().zip(seen) {
            let (shown, number) = seen.unwrap_or_else(|| panic!("{name}: nothing at {time}"));
            // All of them can begin once in a second, more or less.
            assert!(number % 25 < 5, "{name}: {number} at {time}");
            let early = time - shown;
            assert!(
                (-100_000..2_100_000).contains(&early),
                "{name}: {shown} at {time}"
            );
        }
    }
}

/// Where a word is that says what follows.
fn find(file: &[u8], word: &[u8]) -> Option<usize> {
    file.windows(word.len()).position(|bytes| bytes == word)
}

/// Nobody should send more of a film than they have seen: whatever is shown where a part begins is
/// its first picture.
#[test]
fn a_part_begins_where_it_should() {
    let _guard = busy();
    for name in samples() {
        let source = open(&sample(&name));
        let film = Film::open(Arc::clone(&source), None, &Booth::Here, wish(), 0, |_| {}).unwrap();
        let wait = |what: &str, is_right: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !is_right() {
                assert!(
                    start.elapsed() < PATIENCE,
                    "{name}: {what}: {:?}",
                    film.state()
                );
                thread::sleep(Duration::from_millis(5));
            }
        };
        wait("the first picture", &|| film.picture().is_some());
        let mut times: Vec<i64> = film.keys().iter().map(|key| key.time).collect();
        // Some files do not say where they can begin. Somebody still can look at every place.
        times.extend([2_600_000, 1_100_000, 0]);
        for time in times.into_iter().filter(|time| *time < 3_000_000) {
            film.seek(time);
            wait("a key", &|| film.state().is_shown);
            let shown = film.picture().unwrap();
            let begin = film.state().seen;
            let mut file = Vec::new();
            let sink = |offset: u64, bytes: &[u8]| {
                let offset = offset as usize;
                file.resize(file.len().max(offset + bytes.len()), 0);
                file[offset..offset + bytes.len()].copy_from_slice(bytes);
                Ok(())
            };
            cut(&source, &Booth::Here, (begin, 3_600_000), sink).unwrap();
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("part");
            fs::write(&path, &file).unwrap();
            let outline = look(&open(&path), &Booth::Here, wish(), (1, 128, 128), PATIENCE);
            let outline = outline.unwrap();
            let turn = outline.contents.usual(Kind::Pictures).unwrap();
            let turn = turn.look.unwrap().turn;
            let first = number(&outline.tiles[0].canvas.turned(4 - turn));
            let shown = number(&shown.turned(4 - turn));
            assert_eq!(first, shown, "{name}: {time}, {begin}");
        }
    }
}

#[test]
fn a_part_of_a_film_is_a_film() {
    let _guard = busy();
    let folder = tempfile::tempdir().unwrap();
    for name in samples() {
        let source = open(&sample(&name));
        let mut errand = Errand::begin(&source, &Booth::Here, wish()).unwrap();
        errand.until = Some(Instant::now() + PATIENCE);
        let contents = errand.open().unwrap();
        let all = play(&mut errand, &contents, 1, 0);
        let languages = |contents: &Contents| -> Vec<String> {
            let tracks = contents.of(Kind::Sound);
            tracks.map(|track| track.language.clone()).collect()
        };
        let languages_before = languages(&contents);

        let mut file = Vec::new();
        let sink = |offset: u64, bytes: &[u8]| {
            let offset = offset as usize;
            file.resize(file.len().max(offset + bytes.len()), 0);
            file[offset..offset + bytes.len()].copy_from_slice(bytes);
            Ok(())
        };
        let (is_mp4, size) = cut(&source, &Booth::Here, (1_200_000, 3_300_000), sink).unwrap();
        file.truncate(size as usize);
        // Whoever gets it can begin at once, because what is in it comes first.
        let (index, pictures): (&[u8], &[u8]) = if is_mp4 {
            (b"moov", b"mdat")
        } else {
            (&[0x1c, 0x53, 0xbb, 0x6b], &[0x1f, 0x43, 0xb6, 0x75])
        };
        assert!(
            find(&file, index).unwrap() < find(&file, pictures).unwrap(),
            "{name}"
        );
        let size = fs::metadata(sample(&name)).unwrap().len() as usize;
        let most = size + 80_000;
        assert!(file.len() < most, "{name}: {} of {size}", file.len());

        let path = folder.path().join("part");
        fs::write(&path, &file).unwrap();
        let source = open(&path);
        let mut errand = Errand::begin(&source, &Booth::Here, wish()).unwrap();
        errand.until = Some(Instant::now() + PATIENCE);
        let contents = errand.open().unwrap();
        // Nobody should lose a language.
        let known = languages(&contents);
        assert_eq!(known.len(), languages_before.len(), "{name}");
        if name.contains("languages") {
            assert_eq!(known, ["eng", "ara"]);
            assert_eq!(known, languages_before);
        }
        let part = play(&mut errand, &contents, 1, 0);
        let numbers = part.numbers();
        let (first, last) = (numbers[0], numbers[numbers.len() - 1]);
        let wanted: Vec<i64> = (first..=last).collect();
        assert_eq!(numbers, wanted, "{name}");
        assert!((22..=30).contains(&first), "{name}: from {first}");
        assert!((78..=83).contains(&last), "{name}: to {last}");
        let start = part.pictures[0].0;
        for (place, (time, _)) in (0..).zip(&part.pictures) {
            let late = time - start - place * PICTURE;
            assert!(late.abs() <= 1_000, "{name}: {place} at {time}");
        }
        // The pieces of some sounds are a quarter of a second long, and none of them is cut.
        let length = contents.duration.unwrap();
        let wanted = (last - first) * PICTURE;
        assert!(
            (length - wanted).abs() < 300_000,
            "{name}: {length} instead of {wanted}"
        );
        // It still beeps when picture 50 is seen, and 75.
        if contents.usual(Kind::Sound).is_none() {
            continue;
        }
        for (ear, place) in [(1, 50), (0, 75)] {
            let late = |showing: &Showing, first: i64| {
                let (time, _) = showing.pictures[(place - first) as usize];
                showing.beep(ear, time).unwrap() - time
            };
            let (then, now) = (late(&all, 0), late(&part, first));
            assert!(
                (then - now).abs() < 4_000,
                "{name}: {now} instead of {then}"
            );
        }
    }
}

/// What has come of a film, as fast as possible.
pub(crate) struct Race {
    /// Every picture as a number.
    pub(crate) pictures: Vec<u64>,
    /// Some of them as they are.
    some: Vec<Vec<u8>>,
    pub(crate) maker: String,
    /// How long it took until the first one, and altogether.
    pub(crate) first: Duration,
    all: Duration,
}

pub(crate) fn race(source: &Arc<dyn Source>, booth: &Booth, wish: Wish) -> Option<Race> {
    let start = Instant::now();
    let mut errand = Errand::begin(source, booth, wish).unwrap();
    errand.until = Some(start + Duration::from_secs(60));
    let mut maker = loop {
        match errand.next().unwrap().unwrap().0 {
            News::Opened { maker, unknown, .. } if unknown.is_none() => break maker,
            News::Opened { .. } | News::Failed(_) => return None,
            _ => {}
        }
    };
    let (kind, track) = (Kind::Sound, None);
    errand.order(&Order::Choose { kind, track }, &[]).unwrap();
    let (turn, time, way) = (1, 0, Way::Exact);
    errand.order(&Order::Go { turn, time, way }, &[]).unwrap();
    if let Some(side) = std::env::var_os("LANLAH_FIT") {
        let side = side.to_str().unwrap().parse().unwrap();
        let (width, height) = (side, side);
        errand.order(&Order::Fit { width, height }, &[]).unwrap();
    }
    let room = |pictures| Order::Room {
        pictures,
        samples: 0,
    };
    errand.order(&room(10), &[]).unwrap();
    let (mut pictures, mut some, mut first) = (Vec::new(), Vec::new(), None);
    loop {
        let (news, load) = errand.next().unwrap().unwrap();
        match news {
            News::Picture { .. } => {
                first.get_or_insert_with(|| start.elapsed());
                let (words, _) = load.as_chunks::<8>();
                let words = words.iter().map(|word| u64::from_le_bytes(*word));
                pictures.push(words.fold(0_u64, |sum, word| {
                    (sum.rotate_left(5) ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15)
                }));
                if pictures.len() % 20 == 0 {
                    some.push(load);
                }
                errand.order(&room(1), &[]).unwrap();
            }
            News::Maker(other) => maker = other,
            News::Over { turn: 1, .. } => break,
            _ => {}
        }
    }
    Some(Race {
        pictures,
        some,
        maker,
        first: first?,
        all: start.elapsed(),
    })
}

/// Processors write in blocks, also at the end of a row. Where one thread ends and the next one
/// begins, that must not leave anything behind.
#[test]
fn threads_leave_each_other_alone() {
    let _guard = busy();
    for name in ["h263-aac.3gp", "h264-wide-pixels.mkv"] {
        let source = open(&sample(name));
        let painted = |threads| {
            let wish = Wish {
                threads,
                has_help: false,
                ..Wish::default()
            };
            race(&source, &Booth::Here, wish).unwrap().pictures
        };
        let wanted = painted(1);
        for turn in 0..3 {
            assert!(painted(4) == wanted, "{name}, turn {turn}");
        }
    }
}

/// How far two pictures are from each other: on average, and at the worst place.
fn difference(one: &[u8], other: &[u8]) -> (f64, u8) {
    let all = one.iter().zip(other).map(|(a, b)| a.abs_diff(*b));
    let (sum, most) = all.fold((0, 0), |(sum, most), by| {
        (sum + u64::from(by), by.max(most))
    });
    (sum as f64 / one.len() as f64, most)
}

/// Every graphics card has to show exactly what the processor does, and says how fast it is. Where
/// there is none, the processor has to go on by itself. Other films can be in the folder
/// `LANLAH_FILMS`.
#[test]
fn graphics_cards_show_the_same() {
    let _guard = alone();
    let others = std::env::var_os("LANLAH_FILMS").map(|folder| {
        let paths = fs::read_dir(folder).unwrap();
        paths.map(|entry| entry.unwrap().path()).collect()
    });
    let own = || samples().iter().map(|name| sample(name)).collect();
    let mut paths: Vec<PathBuf> = others.unwrap_or_else(own);
    paths.sort();
    let mut wrong = Vec::new();
    for path in paths {
        let (source, name) = (open(&path), path.file_name().unwrap().to_string_lossy());
        let (mut wanted, mut usual) = (None, Vec::<Vec<u8>>::new());
        for adapter in [None, Some(0), Some(1)] {
            let wish = Wish {
                has_help: adapter.is_some(),
                adapter,
                piece: 1 << 20,
                ..Wish::default()
            };
            let Some(own) = race(&source, &Booth::Here, wish) else {
                println!("{name}: nobody can show this");
                break;
            };
            let rate = own.pictures.len() as f64 / own.all.as_secs_f64();
            let (maker, first) = (&own.maker, own.first);
            println!("{name}, {adapter:?}, {maker}: {rate:.0} per second, {first:?} at first");
            let wanted = wanted.get_or_insert_with(|| own.pictures.clone());
            let is_same = own.pictures == *wanted;
            // Some old formats leave open how exact a decoder has to be, and ten bits can become
            // eight in more than one way.
            let pairs = usual.iter().zip(&own.some);
            let far = pairs.map(|(a, b)| difference(a, b));
            let (far, most) = far.fold((0.0, 0), |all: (f64, u8), one| {
                (all.0.max(one.0), all.1.max(one.1))
            });
            if !is_same {
                println!("   up to {far:.2} away on average, {most} at the worst place");
            }
            if own.pictures.len() != wanted.len() || far > 1.0 {
                wrong.push(format!("{name} on {adapter:?}"));
            }
            if adapter.is_none() {
                usual = own.some;
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
