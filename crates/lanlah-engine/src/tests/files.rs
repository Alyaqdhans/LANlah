//! Files on their way between complete clients.

use std::fs;
use std::path::{Path, PathBuf};

use lanlah_wire::file::AttachmentId;
use lanlah_wire::id::OpId;
use lanlah_wire::op::Attachment;

use super::*;
use crate::settings::Fetch;
use crate::{Draft, FileInfo, FileState, FileTrouble, Standing, Whereabouts};

/// Something that cannot be made smaller, and that is different for every `seed`.
fn noise(seed: u64, size: usize) -> Vec<u8> {
    let mut state = seed * 2 + 1;
    let words = std::iter::repeat_with(move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    });
    words.flatten().take(size).collect()
}

fn write(folder: &Path, name: &str, content: &[u8]) -> PathBuf {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, content).unwrap();
    path
}

fn attachments(entry: &Entry) -> &[Attachment] {
    match &entry.content {
        Content::Message { attachments, .. } => attachments,
        _ => &[],
    }
}

fn first(message: OpId) -> AttachmentId {
    AttachmentId {
        message,
        position: 0,
    }
}

impl Client {
    /// Gets a file ready and tells what others are going to see of it.
    fn attach(&mut self, draft: u64, conversation: ConversationId, path: &Path) -> Attachment {
        self.send(Command::Attach {
            draft,
            conversation,
            path: path.to_owned(),
        });
        self.wait("a file being ready", |event| match event {
            Event::Draft(number, Draft::Ready(file, _)) if number == draft => Some(*file),
            Event::Draft(number, Draft::Failed(trouble)) => panic!("{number}: {trouble:?}"),
            _ => None,
        })
    }

    /// Sends files and returns the message.
    fn share(&mut self, conversation: ConversationId, paths: &[&Path]) -> OpId {
        let numbers = paths.iter().zip(1..);
        for (path, number) in numbers.clone() {
            self.attach(number, conversation, path);
        }
        self.send(Command::Post {
            conversation,
            text: String::new(),
            reply_to: None,
            files: numbers.map(|(_, number)| number).collect(),
        });
        self.receives_files().id
    }

    /// Waits for a new message with files.
    fn receives_files(&mut self) -> Entry {
        self.wait("a message with files", |event| match event {
            Event::Entries { added, .. } => added
                .into_iter()
                .find(|entry| !attachments(entry).is_empty()),
            _ => None,
        })
    }

    /// Waits until something has become of a file.
    fn file(&mut self, of: AttachmentId, accept: impl Fn(&FileInfo) -> bool) -> FileInfo {
        let mut last = None;
        let start = Instant::now();
        loop {
            match self.events.try_recv() {
                Ok(Event::Files(news)) => {
                    for (known, info) in news {
                        if known != of {
                            continue;
                        }
                        if accept(&info) {
                            return info;
                        }
                        last = Some(info);
                    }
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) if start.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("nothing has become of a file: {error}, {last:?}"),
            }
        }
    }

    /// Waits until a file is here, and returns where.
    fn gets(&mut self, of: AttachmentId) -> (PathBuf, Whereabouts) {
        let info = self.file(of, |info| matches!(info.state, FileState::Here { .. }));
        match info.state {
            FileState::Here { path, place } => (path, place),
            _ => unreachable!(),
        }
    }

    fn fetch(&self, of: AttachmentId) {
        self.send(Command::Fetch {
            of,
            to: None,
            anyway: false,
        });
    }

    /// Everything that LANlah keeps by itself.
    fn kept(&self) -> Vec<String> {
        let folders = fs::read_dir(self.home.path().join("files"));
        let folders = folders.into_iter().flatten().flatten();
        let folders = folders.filter(|folder| folder.file_name() != "listings");
        let files = folders.flat_map(|folder| fs::read_dir(folder.path()).into_iter().flatten());
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }

    /// Waits until exactly this is kept.
    fn keeps(&self, names: &[&str]) {
        let start = Instant::now();
        while self.kept() != names {
            assert!(start.elapsed() < PATIENCE, "{:?}", self.kept());
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Clients that know each other, and a group of all of them.
fn friends<const COUNT: usize>(mut clients: [Client; COUNT]) -> ([Client; COUNT], ConversationId) {
    for later in 1..COUNT {
        let (before, others) = clients.split_at_mut(later);
        for client in before {
            others[0].meet(client);
        }
        others[0].everybody_online(later);
    }
    let members = clients[1..].iter().map(|client| client.me).collect();
    clients[0].send(Command::CreateGroup {
        name: "Friends".to_owned(),
        emblem: String::new(),
        members,
    });
    let chat = clients[0].opened();
    for client in &mut clients[1..] {
        client.conversation(|c| c.id == chat && c.members.len() == COUNT);
    }
    (clients, chat)
}

#[test]
fn small_files_and_folders_reach_everybody_by_themselves() {
    let clients = ["Alice", "Bob", "Carol"].map(Client::new);
    let ([mut alice, mut bob, mut carol], chat) = friends(clients);
    let desk = tempfile::tempdir().unwrap();
    let photo = noise(1, 3_000_000);
    let photo_path = write(desk.path(), "صورة.jpg", &photo);
    let folder = desk.path().join("notes");
    write(&folder, "one.txt", b"one");
    write(&folder, "deep/two.bin", &noise(2, 700_000));
    write(&folder, "deep/empty", b"");

    let message = alice.share(chat, &[&photo_path, &folder]);
    // From now on, nobody needs the originals any more.
    fs::remove_file(&photo_path).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    for client in [&mut bob, &mut carol] {
        let entry = client.receives_files();
        assert_eq!(entry.id, message);
        let names: Vec<_> = attachments(&entry)
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(names, ["صورة.jpg", "notes"]);
        let mut here = HashSet::new();
        client.wait("both files", |event| {
            let Event::Files(news) = event else {
                return None;
            };
            for (of, info) in news {
                if let FileState::Here { path, place } = info.state {
                    assert_eq!(place, Whereabouts::Kept);
                    here.insert((of.position, path));
                }
            }
            (here.len() == 2).then_some(())
        });
        for (position, path) in here {
            if position == 0 {
                assert_eq!(fs::read(path).unwrap(), photo);
            } else {
                assert_eq!(fs::read(path.join("one.txt")).unwrap(), b"one");
                assert_eq!(
                    fs::read(path.join("deep/two.bin")).unwrap(),
                    noise(2, 700_000)
                );
                assert_eq!(fs::read(path.join("deep/empty")).unwrap(), b"");
            }
        }
        client.keeps(&["notes", "صورة.jpg"]);
    }

    // Nothing is left of what is deleted.
    alice.send(Command::Delete(chat, message));
    for client in [&alice, &bob, &carol] {
        client.keeps(&[]);
    }
}

#[test]
fn large_files_are_for_those_who_are_there() {
    let small = |settings: &mut Settings| settings.files.large = 1;
    let clients = ["Alice", "Bob"].map(|name| Client::with(name, small));
    let mut carol = Client::with("Carol", small);
    let ([mut alice, mut bob], _) = friends(clients);
    alice.send(Command::CreateGroup {
        name: "Games".to_owned(),
        emblem: String::new(),
        members: vec![bob.me, carol.me],
    });
    let chat = alice.opened();
    let desk = tempfile::tempdir().unwrap();
    let content = noise(3, 9_000_000);
    let path = write(desk.path(), "game.zip", &content);
    let of = first(alice.share(chat, &[&path]));

    // Bob is there and may have it, but nobody decides that for him.
    let may = |peer, standing| move |info: &FileInfo| info.standings.contains(&(peer, standing));
    alice.file(of, may(bob.me, Standing::Allowed));
    bob.file(of, may(bob.me, Standing::Allowed));
    bob.fetch(of);
    let (saved, place) = bob.gets(of);
    assert_eq!(place, Whereabouts::Saved);
    assert_eq!(saved, bob.home.path().join("downloads").join("game.zip"));
    assert_eq!(fs::read(&saved).unwrap(), content);
    // It was not copied anywhere.
    assert!(alice.kept().is_empty() && bob.kept().is_empty());
    alice.file(of, may(bob.me, Standing::Served));

    // Carol was not there. She sees that there was something, and can ask for it.
    carol.meet(&alice);
    assert_eq!(carol.file(of, |_| true).state, FileState::Missed);
    carol.meet(&bob);
    carol.fetch(of);
    carol.file(of, |info| matches!(info.state, FileState::Waiting(_)));
    carol.send(Command::Cancel(of));
    carol.file(of, |info| info.state == FileState::Missed);
    carol.send(Command::AskFor(of));
    carol.file(of, |info| info.state == FileState::Asked);
    let asks = alice.wait("a question", |event| match event {
        Event::Notice(Notice::FileWanted(peer, note)) => Some((peer, note.of, note.name)),
        _ => None,
    });
    assert_eq!(asks, (carol.me, of, "game.zip".to_owned()));
    let peer = carol.me;
    let answer = |agrees| Command::Give { of, peer, agrees };
    alice.send(answer(false));
    carol.file(of, |info| info.state == FileState::Refused);
    // She does not give up, and Alice changes her mind.
    carol.send(Command::AskFor(of));
    alice.file(of, may(carol.me, Standing::Asks));
    alice.send(answer(true));
    let (saved, _) = carol.gets(of);
    assert_eq!(fs::read(&saved).unwrap(), content);
    alice.file(of, may(carol.me, Standing::Served));
}

#[test]
fn it_goes_on_after_a_restart() {
    let clients = ["Alice", "Bob"].map(|name| {
        Client::with(name, |settings| {
            settings.files.large = 1;
            settings.files.fetch_large = true;
            // It takes at least four seconds.
            settings.files.download = 40;
        })
    });
    let ([mut alice, mut bob], chat) = friends(clients);
    let desk = tempfile::tempdir().unwrap();
    let content = noise(4, 20_000_000);
    let path = write(desk.path(), "film.mkv", &content);
    let of = first(alice.share(chat, &[&path]));
    let is_some_here = |info: &FileInfo| match info.state {
        FileState::Arriving(way) => way.done > 8_000_000,
        _ => false,
    };
    bob.file(of, is_some_here);
    let mut bob = bob.restart();
    let place = bob.home.path().join("downloads").join("film.mkv");
    assert!(!place.exists());
    bob.settings.files.download = 0;
    bob.send(Command::Configure(Box::new(bob.settings.clone())));
    let person = bob.online(alice.me);
    let (saved, _) = bob.gets(of);
    assert_eq!(saved, place);
    assert_eq!(fs::read(&saved).unwrap(), content);
    // Most of it was there already.
    let past = person.connection.unwrap().record.read();
    let received: u64 = past.seconds.iter().map(|second| second.down.files).sum();
    assert!(received < 13_500_000, "{received} bytes came again");
}

#[test]
fn it_can_wait_and_be_called_off() {
    let clients = ["Alice", "Bob"].map(|name| {
        Client::with(name, |settings| {
            settings.files.large = 1;
            settings.files.upload = 20;
        })
    });
    let ([mut alice, mut bob], chat) = friends(clients);
    let desk = tempfile::tempdir().unwrap();
    let path = write(desk.path(), "large.bin", &noise(5, 30_000_000));
    let of = first(alice.share(chat, &[&path]));
    bob.file(of, |info| !info.standings.is_empty());
    bob.fetch(of);
    let is_going = |info: &FileInfo| matches!(info.state, FileState::Arriving(way) if way.done > 1_000_000 && way.speed > 0);
    bob.file(of, is_going);
    bob.send(Command::Pause(of));
    let info = bob.file(
        of,
        |info| matches!(info.state, FileState::Paused(way) if way.done > 0),
    );
    let FileState::Paused(before) = info.state else {
        unreachable!()
    };
    bob.fetch(of);
    bob.file(
        of,
        |info| matches!(info.state, FileState::Arriving(way) if way.done > before.done),
    );
    bob.send(Command::Cancel(of));
    bob.file(of, |info| info.state == FileState::Away);
    let folder = bob.home.path().join("downloads");
    let start = Instant::now();
    while fs::read_dir(&folder).unwrap().count() > 0 {
        assert!(start.elapsed() < PATIENCE, "something is left");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn they_hand_it_to_each_other() {
    const SIZE: usize = 12_000_000;
    let clients = ["Alice", "Bob", "Carol", "Dana"].map(|name| {
        Client::with(name, |settings| {
            if name == "Alice" {
                // Her connection is much slower than everybody else's.
                settings.files.upload = 40;
            }
        })
    });
    let ([mut alice, mut bob, mut carol, mut dana], chat) = friends(clients);
    let desk = tempfile::tempdir().unwrap();
    let content = noise(6, SIZE);
    let path = write(desk.path(), "talk.mp3", &content);
    let start = Instant::now();
    let of = first(alice.share(chat, &[&path]));
    for client in [&mut bob, &mut carol, &mut dana] {
        let (saved, _) = client.gets(of);
        assert_eq!(fs::read(saved).unwrap(), content);
    }
    // One copy takes 2.4 seconds. Three of them would take more than seven.
    let took = start.elapsed().as_secs_f64();
    assert!(took < 5.0, "{took:.1} s");
}

#[test]
fn what_is_too_much_goes() {
    let [alice, bob] = ["Alice", "Bob"].map(|name| {
        Client::with(name, |settings| {
            if name == "Bob" {
                settings.files.room = 2;
            }
        })
    });
    let ([mut alice, mut bob], chat) = friends([alice, bob]);
    let desk = tempfile::tempdir().unwrap();
    let mut sent = Vec::new();
    for number in 1..=3 {
        let name = format!("{number}.png");
        let path = write(desk.path(), &name, &noise(number, 900_000));
        let of = first(alice.share(chat, &[&path]));
        bob.gets(of);
        sent.push(of);
    }
    bob.file(sent[0], |info| info.state == FileState::Away);
    bob.keeps(&["2.png", "3.png"]);
    // Alice still has it, so it can come back.
    bob.fetch(sent[0]);
    bob.gets(sent[0]);
    bob.file(sent[1], |info| info.state == FileState::Away);
    bob.keeps(&["1.png", "3.png"]);
    alice.keeps(&["1.png", "2.png", "3.png"]);
}

#[test]
fn a_missing_original_is_noticed() {
    let clients =
        ["Alice", "Bob"].map(|name| Client::with(name, |settings| settings.files.large = 1));
    let ([mut alice, mut bob], chat) = friends(clients);
    let desk = tempfile::tempdir().unwrap();
    let path = write(desk.path(), "map.iso", &noise(7, 2_000_000));
    let of = first(alice.share(chat, &[&path]));
    bob.file(of, |info| !info.standings.is_empty());
    let away = desk.path().join("elsewhere");
    fs::rename(&path, &away).unwrap();
    bob.fetch(of);
    let gone = FileState::Failed(FileTrouble::Gone);
    alice.file(of, |info| info.state == gone);
    bob.file(of, |info| matches!(info.state, FileState::Waiting(_)));

    // It is there again, and Alice says so.
    fs::rename(&away, &path).unwrap();
    alice.fetch(of);
    alice.file(of, |info| matches!(info.state, FileState::Here { .. }));
    bob.gets(of);
}

#[test]
fn whatever_cannot_be_sent_says_why() {
    let mut alice = Client::new("Alice");
    alice.send(Command::OpenDirect(PeerId::from_bytes([9; 32])));
    let conversation = alice.opened();
    alice.send(Command::Attach {
        draft: 1,
        conversation,
        path: alice.home.path().join("nothing"),
    });
    let failure = alice.wait("a failure", |event| match event {
        Event::Draft(1, Draft::Failed(trouble)) => Some(trouble),
        _ => None,
    });
    assert_eq!(failure, FileTrouble::Gone);

    // What is not sent after all leaves nothing behind.
    let path = write(alice.home.path(), "x.bin", &noise(8, 500_000));
    alice.attach(2, conversation, &path);
    alice.keeps(&["x.bin"]);
    alice.send(Command::Detach(2));
    alice.keeps(&[]);
}

#[test]
fn everything_that_is_kept_can_be_removed_at_once() {
    let ([mut alice, mut bob], chat) = friends(["Alice", "Bob"].map(Client::new));
    let desk = tempfile::tempdir().unwrap();
    let names = ["list.txt", "map.png"];
    let paths = names.map(|name| write(desk.path(), name, name.as_bytes()));
    let of = first(alice.share(chat, &[&paths[0], &paths[1]]));
    bob.receives_files();
    bob.keeps(&names);
    bob.send(Command::RemoveFiles);
    bob.file(of, |info| info.state == FileState::Away);
    let stored = bob.wait("the size of everything", |event| match event {
        Event::Stored(stored) => Some(stored),
        _ => None,
    });
    assert_eq!(stored.kept, 0);
    bob.keeps(&[]);
    // Alice still has it.
    bob.fetch(of);
    bob.gets(of);
    bob.keeps(&names[..1]);
}

#[test]
fn what_an_older_version_did_not_fetch_comes_after_the_update() {
    let clients = ["Alice", "Bob"].map(|name| {
        // An older version does not fetch anything.
        Client::with(name, |settings| settings.files.fetch = Fetch::Nothing)
    });
    let ([mut alice, mut bob], chat) = friends(clients);
    let desk = tempfile::tempdir().unwrap();
    let content = noise(3, 300_000);
    let path = write(desk.path(), "map.png", &content);
    let of = first(alice.share(chat, &[&path]));
    assert_eq!(bob.receives_files().id, of.message);
    bob.engine.take().unwrap().quit();

    // This is what is left of the history if version 0.4 has written it.
    let history = Paths::within(bob.home.path()).history();
    let history = rusqlite::Connection::open(history).unwrap();
    let older = "DROP TABLE attachment; DROP TABLE content; DROP TABLE standing;
        DROP TABLE clock; DROP INDEX op_by_date; DROP INDEX op_guessed;
        ALTER TABLE op DROP COLUMN date; ALTER TABLE op DROP COLUMN is_guess;
        ALTER TABLE conversation DROP COLUMN active; PRAGMA user_version = 2;";
    history.execute_batch(older).unwrap();
    drop(history);
    bob.settings.files.fetch = Fetch::Everything;
    let mut bob = Client::open(bob.home, bob.settings);
    let is_waiting = |info: &FileInfo| matches!(info.state, FileState::Waiting(_));
    bob.file(of, is_waiting);
    bob.meet(&alice);
    let (here, _) = bob.gets(of);
    assert_eq!(fs::read(here).unwrap(), content);
}

/// `cargo test --profile fast -p lanlah-engine speed_between -- --ignored --show-output`, with
/// the size in megabytes in `SIZE`.
#[test]
#[ignore = "says how fast this computer is"]
fn speed_between_clients() {
    let size = std::env::var("SIZE").map_or(1000, |size| size.parse().unwrap());
    let clients = ["Alice", "Bob"]
        .map(|name| Client::with(name, |settings| settings.files.fetch_large = true));
    let ([mut alice, mut bob], chat) = friends(clients);
    let desk = tempfile::tempdir().unwrap();
    let block = noise(1, 1_000_000);
    let path = desk.path().join("large.bin");
    let mut file = fs::File::create(&path).unwrap();
    for number in 0..size {
        let mut block = block.clone();
        block[..8].copy_from_slice(&u64::to_le_bytes(number));
        std::io::Write::write_all(&mut file, &block).unwrap();
    }
    drop(file);
    let start = Instant::now();
    alice.attach(1, chat, &path);
    println!("ready after {:.2} s", start.elapsed().as_secs_f64());
    let start = Instant::now();
    alice.send(Command::Post {
        conversation: chat,
        text: String::new(),
        reply_to: None,
        files: vec![1],
    });
    let of = first(alice.receives_files().id);
    let mut most = 0;
    let mut last = 0;
    loop {
        let info = bob.file(of, |_| true);
        match info.state {
            FileState::Arriving(way) => {
                if way.done - last > 50_000_000 {
                    last = way.done;
                    println!(
                        "{:5.2} s: {} MB, {} MB/s",
                        start.elapsed().as_secs_f64(),
                        way.done / 1_000_000,
                        way.speed / 1_000_000
                    );
                }
                most = way.speed.max(most);
            }
            FileState::Here { .. } => break,
            _ => {}
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    println!(
        "{size} MB in {seconds:.2} s: {:.0} MB/s, at best {} MB/s",
        size as f64 / seconds,
        most / 1_000_000
    );
}

#[test]
fn pictures_say_what_they_look_like() {
    use lanlah_wire::op::{Glimpse, Media};

    let clients = ["Alice", "Bob"].map(Client::new);
    let ([mut alice, mut bob], chat) = friends(clients);
    let sky = |y: u32| {
        if y < 60 {
            [80, 150, 230, 255]
        } else {
            [210, 180, 120, 255]
        }
    };
    let picture = Arc::new(crate::pictures::Raw {
        width: 200,
        height: 100,
        pixels: (0..100).flat_map(|y| sky(y).repeat(200)).collect(),
    });
    alice.send(Command::Paste {
        draft: 1,
        conversation: chat,
        name: "beach".to_owned(),
        picture: Arc::clone(&picture),
    });
    let path = alice.wait("a picture being ready", |event| match event {
        Event::Draft(1, Draft::Ready(_, path)) => Some(path),
        _ => None,
    });
    assert!(path.is_file());
    alice.send(Command::Post {
        conversation: chat,
        text: String::new(),
        reply_to: None,
        files: vec![1],
    });
    let entry = bob.receives_files();
    let file = &attachments(&entry)[0];
    assert_eq!(file.name, "beach.jxl");
    let Media::Image {
        width,
        height,
        preview,
    } = &file.media
    else {
        panic!("{file:?}");
    };
    assert_eq!((*width, *height), (200, 100));
    let blur = Glimpse::decode(preview).blur;
    assert!(crate::pictures::blurred(&blur).is_some());
    let (here, _) = bob.gets(first(entry.id));
    assert_eq!(crate::pictures::unpack(&here).unwrap(), *picture);

    // Outside of LANlah, it can also be a PNG.
    let to = bob.home.path().join("beach.png");
    bob.send(Command::SaveAs(first(entry.id), to.clone()));
    let saved = bob.wait("a copy", |event| match event {
        Event::Notice(Notice::FileSaved(path)) => Some(path),
        _ => None,
    });
    assert_eq!(saved, to);
    assert!(fs::read(&to).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(crate::pictures::unpack(&to).unwrap(), *picture);
}
