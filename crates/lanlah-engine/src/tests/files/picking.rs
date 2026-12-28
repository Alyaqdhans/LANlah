//! Single files of a folder.

use super::*;
use crate::{PartSet, Pick, Portion};

/// What is in the folder that Alice sends, with the sizes of the files.
const FILES: [(&str, usize); 5] = [
    ("maps/world.bin", 3_000_000),
    ("maps/old/city.bin", 1_000_000),
    ("read me.txt", 40),
    ("sounds/intro.ogg", 2_000_000),
    ("sounds/nothing", 0),
];

fn content(name: &str) -> Vec<u8> {
    let number = FILES.iter().position(|(known, _)| *known == name).unwrap();
    noise(100 + number as u64, FILES[number].1)
}

/// Everybody has a limit from which on a file is large that is below the size of the folder.
fn people<const COUNT: usize>(
    names: [&str; COUNT],
    change: impl Fn(&str, &mut Settings),
) -> ([Client; COUNT], ConversationId) {
    friends(names.map(|name| {
        Client::with(name, |settings| {
            settings.files.large = 1;
            change(name, settings);
        })
    }))
}

/// Alice sends the folder. It lies in the one that is returned.
fn send_folder(alice: &mut Client, chat: ConversationId) -> (AttachmentId, TempDir) {
    let desk = tempfile::tempdir().unwrap();
    let folder = desk.path().join("game");
    for (name, _) in FILES {
        write(&folder, name, &content(name));
    }
    (first(alice.share(chat, &[&folder])), desk)
}

impl Inside {
    /// The path of a file from the folder.
    fn name(&self, file: usize) -> String {
        let listing = self.listing.as_ref().unwrap();
        let file = &listing.files[file];
        let mut names = vec![file.name.as_str()];
        let mut folder = file.folder as usize;
        while folder > 0 {
            let known = &listing.folders[folder - 1];
            names.push(&known.name);
            folder = known.parent as usize;
        }
        names.reverse();
        names.join("/")
    }

    /// The names of some files, in alphabetical order.
    fn names(&self, files: &PartSet) -> Vec<String> {
        let files = files.rows().flat_map(|(first, count)| first..first + count);
        let mut names: Vec<String> = files.map(|file| self.name(file as usize)).collect();
        names.sort();
        names
    }

    /// The files with these names.
    fn pick(&self, names: &[&str]) -> Pick {
        let files = &self.listing.as_ref().unwrap().files;
        let mut pick = Pick {
            files: PartSet::none(files.len() as u64),
            size: 0,
        };
        for (file, known) in files.iter().enumerate() {
            if names.contains(&self.name(file).as_str()) {
                pick.files.insert(file as u64);
                pick.size += known.size;
            }
        }
        assert_eq!(pick.files.count(), names.len() as u64);
        pick
    }
}

impl Client {
    /// Waits until the folder that somebody looks into is as it should be, if it is not yet.
    fn finds_inside(&mut self, accept: impl Fn(&Inside) -> bool) -> Inside {
        if let Some(inside) = self.inside.as_ref().filter(|inside| accept(inside)) {
            return inside.clone();
        }
        self.wait("something in a folder", |event| match event {
            Event::Inside(inside) if accept(&inside) => Some(*inside),
            _ => None,
        })
    }

    /// Waits until somebody knows something about how a folder gets around.
    fn finds_details<T>(&mut self, pick: impl Fn(&FileDetails) -> Option<T>) -> T {
        if let Some(found) = self.details.as_ref().and_then(&pick) {
            return found;
        }
        self.wait("something about a folder", |event| match event {
            Event::Details(news) => news.iter().find_map(|(_, details)| pick(details)),
            _ => None,
        })
    }

    fn look(&mut self, of: AttachmentId) -> Inside {
        self.inside = None;
        self.send(Command::LookInside(Some(of)));
        self.finds_inside(|inside| inside.listing.is_some())
    }

    fn pick(&self, of: AttachmentId, pick: Pick) {
        self.send(Command::Fetch {
            of,
            to: None,
            anyway: false,
            pick: Some(pick),
        });
    }

    /// Waits until everything is here that was picked, and returns where.
    fn gets_portion(&mut self, of: AttachmentId, files: u64) -> (PathBuf, Portion) {
        let info = self.file(of, |info| {
            let picked = info.picked.is_some_and(|picked| picked.files == files);
            picked && matches!(info.state, FileState::Here { .. })
        });
        match info.state {
            FileState::Here { path, .. } => (path, info.picked.unwrap()),
            _ => unreachable!(),
        }
    }

    /// The files in a folder on the disk. Makes sure that all of them are what was sent.
    fn finds(&self, folder: &Path) -> Vec<String> {
        assert!(folder.starts_with(self.home.path()));
        let mut found = Vec::new();
        let mut open = vec![folder.to_owned()];
        while let Some(next) = open.pop() {
            for entry in fs::read_dir(next).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    open.push(path);
                    continue;
                }
                let name = path.strip_prefix(folder).unwrap().to_str().unwrap();
                let name = name.replace('\\', "/");
                if FILES.iter().any(|(known, _)| *known == name) {
                    assert!(fs::read(&path).unwrap() == content(&name), "{name}");
                }
                found.push(name);
            }
        }
        found.sort();
        found
    }
}

/// How many bytes of files have come from somebody.
fn received(person: &Person) -> u64 {
    let past = person.connection.as_ref().unwrap().record.read();
    past.seconds.iter().map(|second| second.down.files).sum()
}

#[test]
fn single_files_can_be_picked_and_handed_on() {
    let ([mut alice, mut bob, mut carol], chat) = people(["Alice", "Bob", "Carol"], |_, _| ());
    let (of, _desk) = send_folder(&mut alice, chat);
    bob.file(of, |info| !info.standings.is_empty());

    // Nothing arrives as long as Bob only looks.
    let inside = bob.look(of);
    assert_eq!((inside.have.count(), inside.wanted.count()), (0, 0));
    assert!(inside.places.is_none() && inside.have.size() > 10);
    let all = PartSet::all(FILES.len() as u64);
    let mut names = FILES.map(|(name, _)| name.to_owned());
    names.sort();
    assert_eq!(inside.names(&all), names);
    assert!(!bob.home.path().join("downloads/game").exists());

    let some = ["maps/old/city.bin", "read me.txt"];
    bob.pick(of, inside.pick(&some));
    let (path, portion) = bob.gets_portion(of, 2);
    assert_eq!(portion.size, 1_000_040);
    assert_eq!(path, bob.home.path().join("downloads").join("game"));
    assert_eq!(bob.finds(&path), some);
    let inside = bob.finds_inside(|inside| inside.have.count() >= 5);
    assert_eq!(inside.names(&inside.wanted), some);
    let places = inside.places.as_ref().unwrap();
    let city = (0..5).find(|file| inside.name(*file) == some[0]).unwrap();
    assert_eq!(places.file(city).unwrap(), path.join(some[0]));
    // Alice does not take that for everything.
    alice.send(Command::ShowDetails(vec![of]));
    alice.finds_details(|details| {
        let held = &details.people.iter().find(|one| one.peer == bob.me)?.held;
        assert_ne!(*held, Held::Everything);
        let is_all = count(held, inside.have.size()) == inside.have.count();
        is_all.then_some(())
    });

    // Now Bob is the only one who is there, and he knows what is in the folder.
    alice.engine.take().unwrap().quit();
    carol.send(Command::ShowDetails(vec![of]));
    let seen = carol.look(of);
    assert_eq!(seen.names(&all), names);
    carol.pick(of, seen.pick(&some[..1]));
    let (path, _) = carol.gets_portion(of, 1);
    assert_eq!(carol.finds(&path), some[..1]);
    let from = carol.finds_details(|details| {
        let given = details.people.iter().find(|one| one.gives.bytes > 0);
        given.map(|one| one.peer)
    });
    assert_eq!(from, bob.me);
    // He does not have this one.
    carol.pick(of, seen.pick(&[some[0], "maps/world.bin"]));
    carol.file(of, |info| matches!(info.state, FileState::Waiting(_)));

    let alice = Client::open(alice.home, alice.settings);
    alice.meet(&carol);
    let (path, portion) = carol.gets_portion(of, 2);
    assert_eq!(portion.size, 4_000_000);
    assert_eq!(carol.finds(&path), ["maps/old/city.bin", "maps/world.bin"]);
}

#[test]
fn a_choice_lasts_and_can_grow_until_it_is_everything() {
    let ([mut alice, mut bob], chat) = people(["Alice", "Bob"], |name, settings| {
        if name == "Bob" {
            // Two megabytes take about two seconds.
            settings.files.download = 8;
        }
    });
    let (of, _desk) = send_folder(&mut alice, chat);
    bob.file(of, |info| !info.standings.is_empty());
    let inside = bob.look(of);
    bob.pick(of, inside.pick(&["sounds/intro.ogg", "read me.txt"]));
    bob.file(of, |info| match info.state {
        FileState::Arriving(way) => {
            assert_eq!(way.total, 2_000_040);
            way.done > 1_400_000
        }
        _ => false,
    });
    // After a restart, it goes on with these files and no others.
    let mut bob = bob.restart();
    bob.settings.files.download = 0;
    bob.send(Command::Configure(Box::new(bob.settings.clone())));
    let person = bob.online(alice.me);
    let (path, portion) = bob.gets_portion(of, 2);
    assert_eq!(portion.size, 2_000_040);
    assert_eq!(bob.finds(&path), ["read me.txt", "sounds/intro.ogg"]);
    let again = received(&person);
    assert!(again < 1_800_000, "{again} bytes came again");

    // Nothing happens to it when he starts again.
    let mut bob = bob.restart();
    bob.online(alice.me);
    let inside = bob.look(of);
    assert_eq!(
        inside.names(&inside.wanted),
        ["read me.txt", "sounds/intro.ogg"]
    );
    bob.send(Command::Load(chat, Part::Newest));
    bob.gets_portion(of, 2);

    // He puts something of his own next to it before he gets more.
    fs::create_dir_all(path.join("maps")).unwrap();
    fs::write(path.join("maps/world.bin"), "my own world").unwrap();
    let more = ["maps/world.bin", "read me.txt", "sounds/intro.ogg"];
    bob.pick(of, inside.pick(&more));
    let (path, _) = bob.gets_portion(of, 3);
    let names = ["maps/world (2).bin", more[0], more[1], more[2]];
    assert_eq!(bob.finds(&path), names);
    assert_eq!(fs::read(path.join(names[0])).unwrap(), b"my own world");

    // In the end he wants all of it, and Alice hears about that.
    let all = FILES.map(|(name, _)| name);
    bob.pick(of, inside.pick(&all));
    let info = bob.file(of, |info| {
        info.picked.is_none() && matches!(info.state, FileState::Here { .. })
    });
    assert_eq!(info.standings, [(bob.me, Standing::Served)]);
    assert_eq!(bob.finds(&path).len(), FILES.len() + 1);
    alice.file(of, |info| {
        info.standings.contains(&(bob.me, Standing::Served))
    });
}

#[test]
fn whoever_changes_their_mind_keeps_what_is_complete() {
    let ([mut alice, mut bob], chat) = people(["Alice", "Bob"], |name, settings| {
        if name == "Alice" {
            settings.files.upload = 8;
        }
    });
    let (of, _desk) = send_folder(&mut alice, chat);
    bob.file(of, |info| !info.standings.is_empty());
    let is_going = |bytes: u64| {
        move |info: &FileInfo| match info.state {
            FileState::Arriving(way) => way.done > bytes,
            _ => false,
        }
    };
    let folder = bob.home.path().join("downloads").join("game");

    // Everything is on its way, but only one file is of use after all.
    bob.fetch(of);
    bob.file(of, is_going(500_000));
    let inside = bob.look(of);
    assert_eq!(inside.wanted.count(), FILES.len() as u64);
    bob.pick(of, inside.pick(&["maps/old/city.bin"]));
    bob.file(of, |info| {
        let picked = Portion {
            files: 1,
            size: 1_000_000,
        };
        info.picked == Some(picked) && matches!(info.state, FileState::Arriving(_))
    });
    let info = bob.file(of, |info| matches!(info.state, FileState::Here { .. }));
    // Small files may have been faster than that.
    let found = bob.finds(&folder);
    assert_eq!(info.picked.unwrap().files, found.len() as u64, "{found:?}");
    let is_expected = |name: &String| name.ends_with("city.bin") || content(name).len() < 100;
    assert!(found.iter().all(is_expected), "{found:?}");

    // What is complete stays if the rest is called off, and nothing else does.
    let mut more: Vec<&str> = found.iter().map(String::as_str).collect();
    more.push("maps/world.bin");
    bob.pick(of, inside.pick(&more));
    bob.file(of, is_going(1_600_000));
    bob.send(Command::Cancel(of));
    let (path, portion) = bob.gets_portion(of, found.len() as u64);
    assert_eq!(path, folder);
    assert!(portion.size < 1_000_100);
    assert_eq!(bob.finds(&folder), found);

    // If there is nothing complete, nothing is left.
    bob.send(Command::RemoveFile(of));
    bob.file(of, |info| info.state == FileState::Away);
    let start = Instant::now();
    while folder.exists() {
        assert!(start.elapsed() < PATIENCE, "something is left");
        std::thread::sleep(Duration::from_millis(20));
    }
    bob.pick(of, inside.pick(&["maps/world.bin"]));
    bob.file(of, is_going(500_000));
    bob.send(Command::Cancel(of));
    bob.file(of, |info| info.state == FileState::Away);
    assert!(!folder.exists());
}

#[test]
fn a_part_of_what_is_too_much_may_fit() {
    let ([mut alice, mut bob], chat) = people(["Alice", "Bob"], |name, settings| {
        if name == "Bob" {
            settings.files.large_room = 3;
        }
    });
    let (of, _desk) = send_folder(&mut alice, chat);
    bob.file(of, |info| !info.standings.is_empty());
    let asks = |bob: &mut Client| {
        bob.wait("a question", |event| match event {
            Event::TooMuch { taken, most, .. } => Some((taken, most)),
            _ => None,
        })
    };
    bob.fetch(of);
    assert_eq!(asks(&mut bob), (0, 3 << 20));
    let inside = bob.look(of);
    bob.pick(of, inside.pick(&["sounds/intro.ogg"]));
    let (path, _) = bob.gets_portion(of, 1);
    // The next one does not fit any more, unless the user says so. What is here stays.
    let both = inside.pick(&["sounds/intro.ogg", "maps/world.bin"]);
    bob.pick(of, both.clone());
    assert_eq!(asks(&mut bob), (2_000_000, 3 << 20));
    assert_eq!(bob.finds(&path), ["sounds/intro.ogg"]);
    bob.send(Command::Fetch {
        of,
        to: None,
        anyway: true,
        pick: Some(both),
    });
    let (path, portion) = bob.gets_portion(of, 2);
    assert_eq!(portion.size, 5_000_000);
    assert_eq!(bob.finds(&path), ["maps/world.bin", "sounds/intro.ogg"]);
}

#[test]
fn what_is_in_a_folder_can_be_seen_as_soon_as_somebody_is_there() {
    let ([mut alice, mut bob], chat) = people(["Alice", "Bob"], |_, _| ());
    let (of, desk) = send_folder(&mut alice, chat);
    bob.file(of, |info| !info.standings.is_empty());
    alice.engine.take().unwrap().quit();
    bob.send(Command::LookInside(Some(of)));
    let inside = bob.finds_inside(|inside| !inside.is_coming);
    assert!(inside.listing.is_none());
    let mut alice = Client::open(alice.home, alice.settings);
    alice.meet(&bob);
    let inside = bob.finds_inside(|inside| inside.listing.is_some());
    assert_eq!(inside.listing.unwrap().files.len(), FILES.len());

    // Whoever has sent it sees the originals, and can copy a single one of them.
    let inside = alice.look(of);
    let inside = if inside.places.is_some() {
        inside
    } else {
        alice.finds_inside(|inside| inside.places.is_some())
    };
    assert!(inside.have.is_complete() && inside.wanted.is_complete());
    let file = (0..5).find(|file| inside.name(*file) == "read me.txt");
    let own = inside.places.unwrap().file(file.unwrap()).unwrap();
    assert_eq!(own, desk.path().join("game").join("read me.txt"));
    let to = alice.home.path().join("copy.txt");
    alice.send(Command::SaveOne {
        of,
        file: file.unwrap(),
        to: to.clone(),
    });
    let saved = alice.wait("a copy", |event| match event {
        Event::Notice(Notice::FileSaved(path)) => Some(path),
        _ => None,
    });
    assert_eq!(saved, to);
    assert_eq!(fs::read(to).unwrap(), content("read me.txt"));
}
