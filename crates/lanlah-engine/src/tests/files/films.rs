//! Films that are watched before anybody has them.

use super::*;
use crate::{FilmNews, FilmPreview, Screening, Way, is_film};

/// Four seconds with 100 numbered pictures, and after them so many bytes that no player needs.
fn film(folder: &Path, name: &str, rest: usize) -> PathBuf {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lanlah-films/samples");
    let mut content = fs::read(samples.join("h264-aac.mp4")).unwrap();
    if rest > 0 {
        content.extend(u32::try_from(rest).unwrap().to_be_bytes());
        content.extend(b"free");
        content.extend(noise(77, rest - 8));
    }
    write(folder, name, &content)
}

/// Which picture of the film this is.
fn number(screening: &Screening) -> Option<u32> {
    let picture = screening.picture()?;
    let (width, height) = picture.size();
    let field = width / 8;
    Some((0..8).fold(0, |number, bit| {
        let place = (height / 6) * width + bit * field + field / 2;
        number << 1 | u32::from(picture.light()[place as usize] > 125)
    }))
}

impl Client {
    /// Opens a film and waits until it is there.
    fn opens(&mut self, of: AttachmentId) -> Arc<Screening> {
        self.send(Command::Watch(of, 0));
        self.wait("a film", |event| match event {
            Event::Film(FilmNews::Opened(known, screening)) => {
                assert_eq!(known, Some(of));
                Some(screening)
            }
            Event::Film(FilmNews::Failed(_, trouble)) => panic!("{trouble:?}"),
            _ => None,
        })
    }

    /// Waits until something is true about a film.
    fn until(screening: &Screening, what: &str, is_right: impl Fn(&Screening) -> bool) {
        let start = Instant::now();
        while !is_right(screening) {
            let state = screening.state();
            assert!(state.trouble.is_none(), "{state:?}");
            assert!(start.elapsed() < PATIENCE, "{what}: {state:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn sees_the_end(screening: &Screening) {
        Self::until(screening, "the end", |film| film.state().is_over);
        assert_eq!(number(screening), Some(99));
    }
}

#[test]
fn a_film_comes_while_it_is_watched() {
    let ([mut alice, mut bob], chat) = friends(["Alice", "Bob"].map(Client::new));
    let desk = tempfile::tempdir().unwrap();
    let path = film(desk.path(), "holiday.mp4", 3_000_000);
    let of = first(alice.share(chat, &[&path]));
    let entry = bob.receives_files();
    let known = attachments(&entry)[0].film.clone().unwrap();
    assert_eq!((known.width, known.height), (128, 96));
    assert!((3_900..4_200).contains(&known.length), "{}", known.length);
    assert_ne!(known.preview, b"");

    // Everybody gets what it looks like, but nobody the film. Alice has both already, and hears
    // that whenever she opens the chat.
    alice.send(Command::Load(chat, Part::Newest));
    alice.gets(of.trailer());
    let (trailer, _) = bob.gets(of.trailer());
    let preview = FilmPreview::read(&trailer).unwrap();
    assert_eq!(preview.poster.as_ref().unwrap().size(), Size::new(128, 96));
    assert!(preview.tile(preview.closest(2_000).unwrap()).is_some());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(bob.kept(), ["trailer"]);

    let screening = bob.opens(of);
    bob.file(of, |info| info.watched.is_some());
    Client::until(&screening, "a picture", |film| {
        number(film).is_some_and(|number| number > 20)
    });
    // What is in the middle is there as well, and can be seen at once.
    screening.go(3_000_000);
    Client::until(&screening, "another one", |film| {
        number(film).is_some_and(|number| number >= 75)
    });
    Client::sees_the_end(&screening);
    assert_eq!(screening.here(), [0.0..1.0]);
    // So small a film is kept once all of it has come.
    let (here, place) = bob.gets(of);
    assert_eq!(place, Whereabouts::Kept);
    assert_eq!(fs::read(here).unwrap(), fs::read(&path).unwrap());

    // Nobody else has to be there any more.
    drop(alice);
    drop(screening);
    Client::sees_the_end(&bob.opens(of));
    bob.send(Command::StopWatching);
}

#[test]
fn a_film_comes_from_everybody_who_has_it() {
    const SIZE: usize = 9_000_000;
    let small = |settings: &mut Settings| settings.files.large = 1;
    let people = ["Alice", "Bob", "Carol"].map(|name| Client::with(name, small));
    let ([mut alice, mut bob, mut carol], chat) = friends(people);
    let desk = tempfile::tempdir().unwrap();
    let of = first(alice.share(chat, &[&film(desk.path(), "large.mp4", SIZE)]));
    bob.receives_files();
    carol.receives_files();
    bob.fetch(of);
    bob.gets(of);

    // Carol asks both of them at the same time, for other parts.
    let seeders = [alice.me, bob.me];
    carol.send(Command::ShowDetails(vec![of]));
    let screening = carol.opens(of);
    let mut most = 0;
    let given = carol.wait("all of it", |event| {
        let news = match event {
            Event::Files(news) => {
                let ways = news.into_iter().filter_map(|(_, info)| info.watched);
                most = ways.map(|way| way.sources).fold(most, usize::max);
                return None;
            }
            Event::Details(news) => news,
            _ => return None,
        };
        let (_, details) = news.into_iter().next()?;
        let given = seeders.map(|who| {
            let mut people = details.people.iter().filter(|one| one.peer == who);
            people.next().map_or(0, |one| one.gives.bytes)
        });
        (given.iter().sum::<u64>() >= SIZE as u64).then_some(given)
    });
    println!("bytes from each of them: {given:?}");
    assert_eq!(most, 2);
    // Neither of them has to send nearly everything.
    let fair = SIZE as u64 / 5;
    assert!(given.iter().all(|bytes| *bytes > fair), "{given:?}");

    // One of them is enough.
    drop(alice);
    Client::sees_the_end(&screening);
    carol.send(Command::StopWatching);
}

#[test]
fn nobody_gets_more_of_a_film_than_they_need() {
    // Everything would take half a minute.
    let people = ["Alice", "Bob"].map(|name| {
        Client::with(name, |settings| {
            settings.files.download = 8;
        })
    });
    let ([mut alice, mut bob], chat) = friends(people);
    let desk = tempfile::tempdir().unwrap();
    let path = film(desk.path(), "large.mp4", 30_000_000);
    let of = first(alice.share(chat, &[&path]));
    bob.receives_files();
    bob.gets(of.trailer());

    let start = Instant::now();
    let screening = bob.opens(of);
    Client::until(&screening, "a picture", |film| number(film).is_some());
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "{:?}",
        start.elapsed()
    );
    Client::sees_the_end(&screening);
    let mut way = Way::default();
    while let Ok(event) = bob.event() {
        if let Event::Files(news) = event {
            let own = news.into_iter().filter(|(known, _)| *known == of);
            way = own
                .filter_map(|(_, info)| info.watched)
                .next_back()
                .unwrap_or(way);
        }
    }
    assert!((1..12_000_000).contains(&way.done), "{way:?}");
    assert_eq!((way.total, way.sources), (30_012_688, 1));
    let here = screening.here();
    assert!(here[0].start == 0.0 && here[0].end < 0.9, "{here:?}");
    bob.send(Command::StopWatching);
    drop(screening);
    let info = bob.file(of, |info| info.watched.is_none());
    assert_eq!(info.state, FileState::Away);

    // What was watched is still there, and enough to watch it again.
    drop(alice);
    let screening = bob.opens(of);
    Client::sees_the_end(&screening);
    // If the message goes away, so does the film.
    bob.send(Command::Clear(chat));
    let of_film = |event| match event {
        Event::Film(FilmNews::Failed(known, _)) => Some(known),
        _ => None,
    };
    assert_eq!(bob.wait("the end of it", of_film), Some(of));
    drop(screening);
    bob.keeps(&[]);
}

#[test]
fn a_part_of_a_film_goes_its_own_way() {
    let small = |settings: &mut Settings| settings.files.large = 1;
    let people = ["Alice", "Bob"].map(|name| Client::with(name, small));
    let ([mut alice, mut bob], chat) = friends(people);
    let desk = tempfile::tempdir().unwrap();
    let path = film(desk.path(), "holiday.mp4", 3_000_000);

    // Alice sees all of it before she decides, and where it can begin.
    alice.send(Command::WatchFile(path.clone(), 0));
    let screening = alice.wait("a film", |event| match event {
        Event::Film(FilmNews::Opened(None, screening)) => Some(screening),
        _ => None,
    });
    let preview = alice.wait("what it looks like", |event| match event {
        Event::Film(FilmNews::Seen(known, preview)) if known == path => Some(preview),
        _ => None,
    });
    assert!(preview.tile(preview.closest(3_000).unwrap()).is_some());
    // These are looked up while it can be seen already.
    let begin = (0..1000).find_map(|_| {
        let keys = screening.keys();
        let found = keys.iter().find(|key| key.time >= 1_000_000);
        if found.is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        found.map(|key| key.time)
    });
    let begin = begin.unwrap();
    alice.send(Command::StopWatching);
    drop(screening);

    alice.send(Command::Cut {
        draft: 1,
        conversation: chat,
        path: path.clone(),
        name: "holiday: the best".to_owned(),
        times: (begin, 3_000_000),
        size: 20_000,
    });
    let (file, place) = alice.wait("a part", |event| match event {
        Event::Draft(1, Draft::Ready(file, place)) => Some((file, place)),
        Event::Draft(1, Draft::Failed(trouble)) => panic!("{trouble:?}"),
        _ => None,
    });
    // Nothing of the rest is in it, and its name is possible everywhere.
    assert!(file.size < 300_000 && !file.is_once, "{file:?}");
    assert!(is_film(&file.name) && !file.name.contains(':'));
    assert_eq!(fs::metadata(&place).unwrap().len(), file.size);
    let length = (3_000_000 - begin) as u64 / 1000;
    let own = file.film.as_ref().unwrap();
    assert!(
        own.length.abs_diff(length) < 150,
        "{} of {length}",
        own.length
    );

    alice.send(Command::Post {
        conversation: chat,
        text: String::new(),
        reply_to: None,
        files: vec![1],
    });
    let of = first(alice.receives_files().id);
    bob.receives_files();
    let screening = bob.opens(of);
    Client::until(&screening, "the end", |film| film.state().is_over);
    let first = (begin / 40_000) as u32;
    assert!((first + 20..=76).contains(&number(&screening).unwrap()));
    bob.send(Command::StopWatching);
}

#[test]
fn what_nobody_can_cut_leaves_nothing_behind() {
    let ([mut alice, _bob], chat) = friends(["Alice", "Bob"].map(Client::new));
    let desk = tempfile::tempdir().unwrap();
    let broken = write(desk.path(), "broken.mp4", &noise(3, 200_000));
    alice.send(Command::Cut {
        draft: 1,
        conversation: chat,
        path: broken,
        name: "broken".to_owned(),
        times: (0, 1_000_000),
        size: 1000,
    });
    let trouble = alice.wait("trouble", |event| match event {
        Event::Draft(1, Draft::Failed(trouble)) => Some(trouble),
        _ => None,
    });
    assert_eq!(trouble, FileTrouble::Uncut);
    alice.keeps(&[]);
}

#[test]
fn whoever_watches_a_film_can_still_have_it() {
    let small = |settings: &mut Settings| settings.files.large = 1;
    let mut carol = Client::with("Carol", small);
    let people = ["Alice", "Bob"].map(|name| Client::with(name, small));
    let ([mut alice, mut bob], _) = friends(people);
    alice.send(Command::CreateGroup {
        name: "Films".to_owned(),
        emblem: String::new(),
        members: vec![bob.me, carol.me],
        kind: GroupKind::Friends,
    });
    let chat = alice.opened();
    let desk = tempfile::tempdir().unwrap();
    let path = film(desk.path(), "large.mp4", 9_000_000);
    let whole = fs::read(&path).unwrap();
    let of = first(alice.share(chat, &[&path]));
    bob.receives_files();
    let screening = bob.opens(of);
    Client::until(&screening, "a picture", |film| number(film).is_some());
    bob.fetch(of);
    let (here, place) = bob.gets(of);
    assert_eq!(place, Whereabouts::Saved);
    // It goes to where downloads belong, although somebody is looking at it.
    let here = if here.starts_with(bob.home.path().join("files")) {
        let moved =
            |info: &FileInfo| matches!(&info.state, FileState::Here { path, .. } if *path != here);
        match bob.file(of, moved).state {
            FileState::Here { path, .. } => path,
            _ => unreachable!(),
        }
    } else {
        here
    };
    assert_eq!(here.file_name().unwrap(), "large.mp4");
    assert_eq!(fs::read(&here).unwrap(), whole);
    Client::sees_the_end(&screening);
    bob.send(Command::StopWatching);
    drop(screening);
    bob.keeps(&["trailer"]);
    assert!(here.exists());

    // Carol was not there when it was sent, but she can watch it nevertheless.
    carol.meet(&alice);
    assert_eq!(carol.file(of, |_| true).state, FileState::Missed);
    let screening = carol.opens(of);
    Client::sees_the_end(&screening);
    // To have it is another matter.
    carol.send(Command::StopWatching);
    let info = carol.file(of, |info| info.watched.is_none());
    assert_eq!(info.state, FileState::Missed);
}
