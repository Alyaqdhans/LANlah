//! Somebody goes on with everything at another computer.

use lanlah_seal::Password;

use super::*;
use crate::{Archive, move_in, unpack, welcome};

#[test]
fn whoever_moves_to_another_computer_loses_nothing() {
    let (mut anna, mut bob, chat) = acquaintances();
    anna.post(chat, "written on the old one");
    bob.hears("written on the old one");
    let password = Password::new("بيت جديد");
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("Anna.lanlah");
    anna.send(Command::TakeAlong {
        password: password.clone(),
        to: file.clone(),
    });
    let saved = anna.wait("the file", |event| match event {
        Event::Notice(Notice::FileSaved(path)) => Some(path),
        Event::Notice(notice) => panic!("{notice:?}"),
        _ => None,
    });
    assert_eq!(saved, file);
    // This is not in the file, but Bob knows it.
    anna.post(chat, "one more thing");
    bob.hears("one more thing");
    let (me, settings) = (anna.me, anna.settings.clone());
    drop(anna);

    let paths = Paths::within(home.path());
    let guest = unpack(&file, &password, &paths).unwrap();
    assert_eq!((guest.me, &*guest.name), (me, "Anna"));
    welcome(&paths, false).unwrap();
    assert!(move_in(&paths).unwrap());
    let mut anna = Client::open(home, settings);
    assert_eq!(anna.me, me);
    // She does not wait until Bob is there.
    anna.post(chat, "written on the new one");
    anna.hears("written on the new one");
    anna.meet(&bob);
    bob.hears("written on the new one");
    anna.hears("one more thing");

    let expected = [
        "written on the old one",
        "one more thing",
        "written on the new one",
    ];
    for client in [&mut anna, &mut bob] {
        let mut known: Vec<String> = Vec::new();
        for entry in client.history(chat) {
            known.extend(text(&entry).map(str::to_owned));
        }
        assert!(known.ends_with(&expected.map(str::to_owned)), "{known:?}");
        client.send(Command::Inspect(chat));
        let chain = client.wait("the chain", |event| match event {
            Event::Insight(insight) if insight.conversation == chat => Some(insight.chain),
            _ => None,
        });
        assert_eq!(chain.flaws, [], "nobody has told different things");
    }

    // Somebody else can read along, for instance to write everything into a file.
    let paths = Paths::within(anna.home.path());
    let archive = Archive::open(&paths, me).unwrap();
    let entries: Vec<Entry> = archive.read(chat).flat_map(Result::unwrap).collect();
    assert!(texts(&entries).ends_with(&expected));
    Archive::open(&Paths::within(&paths.files()), me).unwrap_err();
}
