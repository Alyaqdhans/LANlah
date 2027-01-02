//! Walls around a projector.
//!
//! Films come from others, and the code that reads them is large and written in C. A projector
//! needs nothing but the two pipes to whoever has started it, so it gets nothing else: whoever
//! breaks into it finds no files, no network and no other programs.
//!
//! On Linux and macOS, a projector builds these walls around itself before it hears about its film.
//! On Windows, it is started with them.

use std::io::{self, Read, Write};

#[cfg_attr(windows, path = "walls/windows.rs")]
#[cfg_attr(target_os = "macos", path = "walls/macos.rs")]
#[cfg_attr(target_os = "linux", path = "walls/linux.rs")]
mod system;

#[cfg(windows)]
pub(crate) use system::{Inmate, start};

/// What a projector says first. Whatever comes before that was said by somebody else.
const HELLO: [u8; 16] = *b"LANlah projector";
/// How much of that there is at most.
const CHATTER: usize = 64 * 1024;

/// What a process does not reach any more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Walls {
    /// The files of the user.
    pub(crate) files: bool,
    pub(crate) network: bool,
    /// Other programs: it can neither start them nor reach into those that are running.
    pub(crate) programs: bool,
}

impl Walls {
    /// Nothing is missing.
    pub(crate) const ALL: Self = Self {
        files: true,
        network: true,
        programs: true,
    };

    const fn to_byte(self) -> u8 {
        self.files as u8 | (self.network as u8) << 1 | (self.programs as u8) << 2
    }

    const fn from_byte(byte: u8) -> Self {
        Self {
            files: byte & 1 != 0,
            network: byte & 2 != 0,
            programs: byte & 4 != 0,
        }
    }
}

/// Builds them around this process, and says which ones there are.
pub(crate) fn enter(out: &mut impl Write) -> io::Result<()> {
    let walls = system::build();
    out.write_all(&HELLO)?;
    out.write_all(&[walls.to_byte()])?;
    out.flush()
}

/// Waits until a projector is ready, and hears which walls it has.
pub(crate) fn greet(news: &mut impl Read) -> io::Result<Walls> {
    let mut last = [0; HELLO.len()];
    for _ in 0..CHATTER {
        // One by one, because whatever comes after that is for somebody else.
        last.rotate_left(1);
        news.read_exact(&mut last[HELLO.len() - 1..])?;
        if last == HELLO {
            let mut walls = [0];
            news.read_exact(&mut walls)?;
            return Ok(Walls::from_byte(walls[0]));
        }
    }
    Err(io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
    use std::path::Path;
    use std::process::{Command, ExitCode};
    use std::time::Duration;
    use std::{env, fs};

    use super::*;
    use crate::Wish;
    use crate::booth::Booth;
    use crate::tests::{alone, open, race, sample};

    /// A program that every computer has.
    const PROGRAM: &str = if cfg!(windows) {
        r"C:\Windows\System32\whoami.exe"
    } else {
        "/usr/bin/true"
    };

    /// Starts one of the tests below as a projector.
    pub(crate) fn booth(test: &str) -> Booth {
        let words = [
            test,
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ];
        Booth::Process {
            program: env::current_exe().unwrap(),
            words: words.map(OsString::from).into(),
        }
    }

    #[test]
    fn nobody_gets_through_the_walls() {
        let desk = tempfile::tempdir().unwrap();
        let letter = desk.path().join("letter.txt");
        fs::write(&letter, "for nobody else").unwrap();
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let mailbox = UdpSocket::bind("127.0.0.1:0").unwrap();
        let ports = [door.local_addr(), mailbox.local_addr()].map(|at| at.unwrap().port());

        let mut projection = booth("walls::tests::tries_to_get_out")
            .start(false)
            .unwrap();
        assert_eq!(projection.walls, Walls::ALL);
        let [door, slot] = ports;
        writeln!(projection.orders, "{}\n{door}\n{slot}", letter.display()).unwrap();
        let mut said = vec![0; 1000];
        let mut length = 0;
        while !said[..length].contains(&b'.') {
            match projection.news.read(&mut said[length..]).unwrap() {
                0 => break,
                count => length += count,
            }
        }
        let said = String::from_utf8_lossy(&said[..length]);
        assert_eq!(said.trim_end(), "got:.");
        let left = fs::read_dir(desk.path()).unwrap();
        assert_eq!(left.count(), 1, "it has written something");
        // Windows does not tell anybody that a packet goes nowhere.
        mailbox
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        assert!(mailbox.recv(&mut [0; 10]).is_err(), "it has sent something");
    }

    /// Films have to play behind them as well as anywhere else, also with a graphics card.
    #[test]
    fn films_play_behind_walls() {
        let _guard = alone();
        for name in [
            "h264-aac.mp4",
            "hevc-bright-flac.mkv",
            "vp9-opus.webm",
            "av1-opus.mp4",
        ] {
            let source = open(&sample(name));
            let wanted = race(&source, &Booth::Here, Wish::default()).unwrap();
            let own = booth("walls::tests::is_a_projector");
            let found = race(&source, &own, Wish::default()).unwrap();
            println!(
                "{name}, {}: {:?} instead of {:?}",
                found.maker, found.first, wanted.first
            );
            assert_eq!(found.maker, wanted.maker, "{name}");
            assert!(found.pictures == wanted.pictures, "{name}");
        }
    }

    #[test]
    #[ignore = "only makes sense for somebody who has a film"]
    fn is_a_projector() -> ExitCode {
        crate::project()
    }

    /// Says what it still gets to, with a dot at the end.
    #[test]
    #[ignore = "only makes sense behind walls"]
    fn tries_to_get_out() {
        let mut out = io::stdout();
        enter(&mut out).unwrap();
        let mut heard = io::stdin().lines();
        let mut next = || heard.next().unwrap().unwrap();
        let (letter, ports) = (next(), [next(), next()]);
        let (letter, patience) = (Path::new(&letter), Duration::from_secs(1));
        let desk = letter.parent().unwrap();
        let [door, slot] = ports.map(|port| (Ipv4Addr::LOCALHOST, port.parse().unwrap()));
        if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
            drop(socket.send_to(b"hello", slot));
        }
        let ways = [
            ("file", fs::read(letter).is_ok()),
            ("folder", fs::read_dir(desk).is_ok()),
            ("writing", fs::write(desk.join("own.txt"), "mine").is_ok()),
            (
                "connection",
                TcpStream::connect_timeout(&door.into(), patience).is_ok(),
            ),
            ("program", Command::new(PROGRAM).spawn().is_ok()),
        ];
        let got = ways.iter().filter(|(_, is_open)| *is_open);
        let got: Vec<&str> = got.map(|(name, _)| *name).collect();
        writeln!(out, "got:{}.", got.join(" ")).unwrap();
    }
}
