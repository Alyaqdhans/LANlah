//! A film that somebody watches, with speakers that nobody hears.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::{PICTURE, alone, busy, number, open, sample, wish};
use crate::{Booth, Ear, Film, FilmEvent, Source, State, Trouble, Wish};

/// Speakers that take their time, as real ones do.
#[derive(Default)]
struct Speakers(Mutex<Tape>);

#[derive(Default)]
struct Tape {
    samples: Vec<[f32; 2]>,
    /// How many were heard before it has begun to run, and when that was.
    heard: u64,
    since: Option<Instant>,
    /// Everything that was ever heard, with the time at which that was.
    beeps: Vec<Instant>,
}

impl Tape {
    fn heard(&mut self) -> (u64, Instant) {
        let now = Instant::now();
        let Some(since) = self.since else {
            return (self.heard, now);
        };
        let count = self.heard + now.duration_since(since).as_micros() as u64 * 48 / 1000;
        let count = count.min(self.samples.len() as u64);
        let new = &self.samples[self.heard as usize..count as usize];
        let is_loud = new
            .iter()
            .any(|pair| pair[0].abs().max(pair[1].abs()) > 0.08);
        let was_loud = |at: &Instant| now.duration_since(*at) < Duration::from_millis(500);
        if is_loud && !self.beeps.last().is_some_and(was_loud) {
            self.beeps.push(now);
        }
        (self.heard, self.since) = (count, Some(now));
        (count, now)
    }
}

impl Ear for Speakers {
    fn take(&self, samples: &[[f32; 2]]) {
        self.0.lock().unwrap().samples.extend_from_slice(samples);
    }

    fn clear(&self) {
        let mut tape = self.0.lock().unwrap();
        tape.samples.clear();
        tape.heard = 0;
        tape.since = tape.since.map(|_| Instant::now());
    }

    fn run(&self, runs: bool) {
        let mut tape = self.0.lock().unwrap();
        tape.heard();
        tape.since = runs.then(Instant::now);
    }

    fn heard(&self) -> (u64, Instant) {
        self.0.lock().unwrap().heard()
    }
}

/// The index of some films is in their last bytes, and is fetched first.
const INDEX: u64 = 8 * 1024;

/// Lets a film come in as slowly as somebody wants.
struct Slow {
    inner: Arc<dyn Source>,
    /// How many bytes are there, apart from the index, and whether the rest will never come.
    here: AtomicU64,
    is_gone: AtomicBool,
}

impl Slow {
    fn new(name: &str, here: u64) -> Arc<Self> {
        Arc::new(Self {
            inner: open(&sample(name)),
            here: AtomicU64::new(here),
            is_gone: AtomicBool::new(false),
        })
    }
}

impl Source for Slow {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read(
        &self,
        offset: u64,
        into: &mut [u8],
        is_wanted: &dyn Fn() -> bool,
    ) -> io::Result<usize> {
        let end = (offset + into.len() as u64).min(self.size() - INDEX);
        while offset < end && end > self.here.load(Ordering::Relaxed) {
            if self.is_gone.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::NotFound.into());
            }
            if !is_wanted() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            thread::sleep(Duration::from_millis(2));
        }
        self.inner.read(offset, into, is_wanted)
    }
}

/// Everything that was seen, and when.
type Seen = Arc<Mutex<Vec<(Instant, i64)>>>;

struct Cinema {
    film: Film,
    seen: Seen,
    speakers: Arc<Speakers>,
}

impl Cinema {
    fn open(source: Arc<dyn Source>, begin: i64) -> Self {
        let seen = Seen::default();
        let speakers = Arc::new(Speakers::default());
        let bell = Arc::new(Mutex::new(None::<thread::Thread>));
        let ring = Arc::clone(&bell);
        let ear: Arc<dyn Ear> = Arc::clone(&speakers) as _;
        let mut own = wish();
        own.piece = 4096;
        let report = move |_: FilmEvent| {
            if let Some(thread) = &*ring.lock().unwrap() {
                thread.unpark();
            }
        };
        let film = Film::open(source, Some(ear), &Booth::Here, own, begin, report).unwrap();
        *bell.lock().unwrap() = Some(thread::current());
        Self {
            film,
            seen,
            speakers,
        }
    }

    /// Looks until something is as it should be, and remembers every picture in between.
    fn until(&self, what: &str, is_right: impl Fn(&State) -> bool) -> State {
        let begin = Instant::now();
        loop {
            if let Some(picture) = self.film.picture() {
                let mut seen = self.seen.lock().unwrap();
                let number = number(&picture);
                if seen.last().is_none_or(|(_, last)| *last != number) {
                    seen.push((Instant::now(), number));
                }
            }
            let state = self.film.state();
            if is_right(&state) {
                return state;
            }
            let passed = begin.elapsed();
            assert!(
                passed < Duration::from_secs(10),
                "{what} never happens: {state:?}"
            );
            thread::park_timeout(Duration::from_millis(3));
        }
    }

    fn now(&self) -> i64 {
        number(&self.film.picture().unwrap())
    }
}

#[test]
fn pictures_and_sound_come_when_it_is_time() {
    let _guard = alone();
    let cinema = Cinema::open(open(&sample("h264-aac.mp4")), 1_700_000);
    let state = cinema.until("the end", |state| state.is_over);
    assert!(!state.is_playing && !state.is_waiting && state.trouble.is_none());
    assert!(state.time >= 3_900_000, "{}", state.time);
    let seen = cinema.seen.lock().unwrap().clone();
    let numbers: Vec<i64> = seen.iter().map(|(_, number)| *number).collect();
    // Another program may have needed the processor for a moment, but not for long.
    assert!(numbers.is_sorted() && numbers.len() > 50, "{numbers:?}");
    assert_eq!((numbers[0], numbers.last()), (42, Some(&99)));
    // From the second picture on, each of them is seen when it should be.
    let (start, first) = seen[1];
    for (at, number) in &seen[1..] {
        let wanted = (number - first) * PICTURE;
        let late = at.duration_since(start).as_micros() as i64 - wanted;
        assert!(late.abs() < 70_000, "{number} is {late} late");
    }
    // It beeps when picture 50 and 75 are seen.
    let beeps = cinema.speakers.0.lock().unwrap().beeps.clone();
    for (beep, wanted) in beeps.iter().zip([50, 75]) {
        let place = numbers.iter().position(|number| *number >= wanted).unwrap();
        let (shown, number) = seen[place];
        let beep = *beep + Duration::from_micros(((number - wanted) * PICTURE) as u64);
        let late = beep.duration_since(shown).max(shown.duration_since(beep));
        assert!(
            late < Duration::from_millis(70),
            "{late:?} apart at {wanted}"
        );
    }
    assert_eq!(beeps.len(), 2);

    // After the end, it begins anew.
    cinema.film.play();
    cinema.until("the beginning", |state| !state.is_over && !state.is_waiting);
    assert!(cinema.now() < 15, "{}", cinema.now());
}

#[test]
fn another_projector_goes_on_if_a_graphics_card_breaks_one() {
    let _guard = busy();
    // It breaks after a third of them, and the rest needs another one.
    let left = Arc::new(AtomicU64::new(600_000));
    let booth = Booth::Fragile(Arc::clone(&left));
    let source = open(&sample("h264-aac.mp4"));
    let wish = Wish {
        has_help: true,
        ..wish()
    };
    let film = Film::open(Arc::clone(&source), None, &booth, wish, 1_000_000, |_| {}).unwrap();
    let wait = |film: &Film, what: &str, is_right: &dyn Fn(&State) -> bool| {
        let begin = Instant::now();
        while !is_right(&film.state()) {
            let state = film.state();
            assert!(
                begin.elapsed() < Duration::from_secs(10),
                "{what}: {state:?}"
            );
            thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&film, "the end", &|state| state.is_over);
    let state = film.state();
    assert!(
        state.trouble.is_none() && state.time >= 3_900_000,
        "{state:?}"
    );
    assert_eq!(number(&film.picture().unwrap()), 99);
    drop(film);

    // If that was not the reason, it is the film itself.
    left.store(1000, Ordering::Relaxed);
    let wish = Wish {
        has_help: false,
        ..wish
    };
    let film = Film::open(source, None, &booth, wish, 0, |_| {}).unwrap();
    wait(&film, "trouble", &|state| {
        state.trouble == Some(Trouble::Crashed)
    });
}

#[test]
fn whoever_watches_decides_when_and_where_it_goes_on() {
    let _guard = busy();
    let cinema = Cinema::open(open(&sample("vp9-opus.webm")), 0);
    cinema.until("a few pictures", |state| state.time > 200_000);
    cinema.film.pause();
    let before = cinema.film.state().time;
    thread::sleep(Duration::from_millis(150));
    let state = cinema.film.state();
    assert!((state.time - before).abs() < 30_000 && !state.is_playing);

    // While it stands still, it shows the picture that it was told to go to.
    cinema.film.go(2_600_000);
    cinema.until("the picture", |_| cinema.now() == 65);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(cinema.now(), 65);
    assert_eq!(cinema.film.state().time, 2_600_000);

    // Looking for a place shows the pictures on which others build, as quickly as possible.
    cinema.film.play();
    for time in [500, 900, 1_300, 1_700, 3_300, 3_100] {
        cinema.film.seek(time * 1000);
        assert_eq!(cinema.film.state().time, time * 1000);
    }
    cinema.until("a picture close to it", |state| {
        state.is_sought && cinema.now() == 75
    });
    thread::sleep(Duration::from_millis(100));
    assert_eq!(cinema.now(), 75);
    cinema.film.go(3_100_000);
    let state = cinema.until("the film", |state| !state.is_waiting && cinema.now() >= 77);
    assert!(state.is_playing && !state.is_sought);

    // Without sound, it goes on as well.
    cinema.film.choose_sound(None);
    let state = cinema.until("the end", |state| state.is_over);
    assert_eq!(state.sound, None);
}

#[test]
fn a_film_waits_for_what_is_still_on_its_way() {
    let _guard = busy();
    let slow = Slow::new("mpeg4-mp3.avi", u64::MAX);
    let cinema = Cinema::open(Arc::clone(&slow) as _, 0);
    cinema.until("the beginning", |state| state.time > 100_000);
    // So small a film is looked at completely when it is opened. From now on, three quarters of it
    // are there.
    slow.here.store(slow.size() / 4 * 3, Ordering::Relaxed);
    let state = cinema.until("the gap", |state| {
        state.is_waiting && state.time > 1_200_000
    });
    assert!(state.is_playing && !state.is_over, "{state:?}");
    let stopped = cinema.now();
    thread::sleep(Duration::from_millis(150));
    assert!(cinema.now() - stopped <= 1);

    // Whoever goes back to what is there does not have to wait.
    let begin = Instant::now();
    cinema.film.go(0);
    cinema.until("the beginning", |state| {
        !state.is_waiting && cinema.now() < 5
    });
    assert!(
        begin.elapsed() < Duration::from_millis(500),
        "{:?}",
        begin.elapsed()
    );

    slow.here.store(u64::MAX, Ordering::Relaxed);
    cinema.film.go(3_500_000);
    cinema.until("the end", |state| state.is_over);
    assert_eq!(cinema.now(), 99);
}

#[test]
fn nobody_waits_for_a_film_that_never_comes() {
    let _guard = busy();
    let slow = Slow::new("mpeg4-mp3.avi", u64::MAX);
    let cinema = Cinema::open(Arc::clone(&slow) as _, 0);
    cinema.until("the beginning", |state| state.time > 100_000);
    slow.here.store(slow.size() / 4 * 3, Ordering::Relaxed);
    cinema.until("the gap", |state| state.is_waiting);
    slow.is_gone.store(true, Ordering::Relaxed);
    let state = cinema.until("the bad news", |state| state.trouble.is_some());
    assert_eq!(state.trouble, Some(Trouble::Gone));
    drop(cinema);

    // Whoever closes a film that is stuck does not get stuck as well.
    for here in [0, 300, 20_000] {
        let slow = Slow::new("mpeg4-mp3.avi", here);
        let cinema = Cinema::open(slow, 0);
        thread::sleep(Duration::from_millis(50));
        let begin = Instant::now();
        drop(cinema);
        assert!(
            begin.elapsed() < Duration::from_millis(300),
            "{:?}",
            begin.elapsed()
        );
    }
}
