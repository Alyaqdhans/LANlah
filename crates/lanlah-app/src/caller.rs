//! The command line as one of the programs that ask a running LANlah for something.
//!
//! It has no special rights: the user has to let it in once, like everybody else.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use lanlah_engine::Paths;
use serde_json::{Map, Value, json};

/// What it calls itself.
const NAME: &str = "Command line";
/// After this time, it says that somebody has to look at the window.
const MOMENT: Duration = Duration::from_millis(700);
/// Everything that it can be asked for, so that the user only has to decide once.
const NEEDS: [(&str, &str); 7] = [
    ("people", "lanlah who, and to find people by their name"),
    (
        "chats",
        "lanlah chats, and to find conversations by their name",
    ),
    ("read", "lanlah read and lanlah follow"),
    ("write", "lanlah send"),
    ("files", "lanlah send --file"),
    ("voice", "lanlah mute, deafen, join and leave"),
    ("shows", "lanlah follow shows"),
];

/// Something to ask a running LANlah for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    Who,
    Chats,
    Send {
        to: String,
        /// Without one, it is what comes in.
        text: Option<String>,
        file: Option<PathBuf>,
    },
    Read(String, Option<u32>),
    Mute(bool),
    Deafen(bool),
    Join(String),
    Leave,
    Follow(Vec<String>),
    /// Anything that programs can ask for, with its arguments as JSON.
    Call(String, Option<String>),
}

/// The way to a running LANlah.
struct Line<S> {
    stream: BufReader<S>,
    number: u64,
    /// What has happened while something else was awaited.
    events: VecDeque<Value>,
}

impl<S: Read + Write> Line<S> {
    fn new(stream: S) -> Self {
        Self {
            stream: BufReader::new(stream),
            number: 0,
            events: VecDeque::new(),
        }
    }

    fn hear(&mut self) -> anyhow::Result<Value> {
        let mut line = String::new();
        let count = self.stream.read_line(&mut line);
        ensure!(
            count.context("LANlah does not answer any more")? > 0,
            "LANlah does not answer any more"
        );
        serde_json::from_str(&line).context("LANlah has said something odd")
    }

    /// Asks for something and waits for the answer.
    fn ask(&mut self, method: &str, params: &Value) -> anyhow::Result<Value> {
        self.number += 1;
        let request = json!({
            "jsonrpc": "2.0", "id": self.number, "method": method, "params": params,
        });
        let stream = self.stream.get_mut();
        stream.write_all(format!("{request}\n").as_bytes())?;
        stream.flush()?;
        loop {
            let mut answer = self.hear()?;
            if answer["id"] != self.number {
                self.events.push_back(answer);
                continue;
            }
            if let Some(error) = answer.get("error") {
                let text = error["message"].as_str().unwrap_or("it did not work");
                bail!("{text}");
            }
            return Ok(answer["result"].take());
        }
    }
}

/// Does it. Whatever there is to say goes to `say`, line by line.
pub(crate) fn run(ask: &Ask, paths: &Paths, say: &mut dyn FnMut(&str)) -> anyhow::Result<()> {
    let stream = lanlah_desktop::come_in(paths.data()).context(
        "LANlah is not running, or it does not let other programs in. \
         You can change that in its settings, on the page about plugins",
    )?;
    let mut line = Line::new(stream);
    greet(&mut line, paths)?;
    act(&mut line, ask, say)
}

/// Says hello. The first time, the user has to decide, and there is a key after that.
fn greet<S: Read + Write>(line: &mut Line<S>, paths: &Paths) -> anyhow::Result<()> {
    let place = key(paths);
    let kept = std::fs::read_to_string(&place).ok();
    let needs: HashMap<_, _> = NEEDS.into_iter().collect();
    let hello = json!({ "name": NAME, "key": kept, "needs": needs });
    // Nobody knows how long that takes, so somebody has to say what it is about.
    let (done, wait) = mpsc::channel::<()>();
    let hint = std::thread::spawn(move || {
        if wait.recv_timeout(MOMENT) == Err(mpsc::RecvTimeoutError::Timeout) {
            complain("LANlah asks in its window whether the command line can come in.");
        }
    });
    let answer = line.ask("hello", &hello);
    drop(done);
    drop(hint.join());
    let answer = answer.context("the command line cannot come in")?;
    if let Some(key) = answer["key"].as_str() {
        keep(&place, key).context("the key of the command line cannot be kept")?;
    }
    Ok(())
}

fn key(paths: &Paths) -> PathBuf {
    paths.data().join("command-line.key")
}

/// Only the user may read it.
fn keep(place: &Path, key: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(place)?.write_all(key.as_bytes())
}

#[expect(clippy::print_stderr, reason = "somebody waits in front of it")]
fn complain(text: &str) {
    eprintln!("{text}");
}

fn act<S: Read + Write>(
    line: &mut Line<S>,
    ask: &Ask,
    say: &mut dyn FnMut(&str),
) -> anyhow::Result<()> {
    match ask {
        Ask::Who => {
            let all = line.ask("people.all", &json!({}))?;
            for one in list(&all) {
                let (name, presence) = (word(one, "name"), word(one, "presence"));
                say(&format!("{presence:<8} {name}"));
            }
        }
        Ask::Chats => {
            let all = line.ask("chats.all", &json!({}))?;
            for chat in list(&all) {
                let unread = chat["unread"].as_u64().unwrap_or(0);
                let unread = if unread > 0 {
                    unread.to_string()
                } else {
                    String::new()
                };
                say(&format!("{unread:>4} {}", word(chat, "name")));
            }
        }
        Ask::Send { to, text, file } => {
            let chat = find(line, to)?;
            let text = match text {
                Some(text) => text.clone(),
                None if file.is_some() => String::new(),
                None => {
                    let mut text = String::new();
                    std::io::stdin().read_to_string(&mut text)?;
                    text
                }
            };
            let Some(file) = file else {
                line.ask("messages.send", &json!({ "chat": chat, "text": text }))?;
                return Ok(());
            };
            let content = std::fs::read(file);
            let content = content.with_context(|| format!("{} cannot be read", file.display()))?;
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let params = json!({
                "chat": chat, "name": name, "content": base64(&content), "text": text,
            });
            line.ask("files.send", &params)?;
        }
        Ask::Read(chat, count) => {
            let chat = find(line, chat)?;
            let names = names(line)?;
            let count = count.unwrap_or(20);
            let all = line.ask("messages.before", &json!({ "chat": chat, "count": count }))?;
            for note in list(&all) {
                say(&written(note, &names));
            }
        }
        Ask::Mute(is_muted) => drop(line.ask("voice.mute", &json!({ "is-muted": is_muted }))?),
        Ask::Deafen(is_deafened) => {
            line.ask("voice.deafen", &json!({ "is-deafened": is_deafened }))?;
        }
        Ask::Join(chat) => {
            let chat = find(line, chat)?;
            line.ask("voice.join", &json!({ "chat": chat }))?;
        }
        Ask::Leave => drop(line.ask("voice.leave", &json!({}))?),
        Ask::Follow(topics) => {
            let topics = if topics.is_empty() {
                vec!["messages".to_owned()]
            } else {
                topics.clone()
            };
            line.ask("listen", &json!({ "to": topics }))?;
            loop {
                let event = match line.events.pop_front() {
                    Some(event) => event,
                    None => line.hear()?,
                };
                // Whoever reads this is most likely another program.
                say(&event["params"].to_string());
            }
        }
        Ask::Call(method, params) => {
            let params = match params {
                Some(params) => serde_json::from_str(params).context("this is not JSON")?,
                None => Value::Object(Map::new()),
            };
            let answer = line.ask(method, &params)?;
            if !answer.is_null() {
                say(&serde_json::to_string_pretty(&answer)?);
            }
        }
    }
    Ok(())
}

fn list(all: &Value) -> impl Iterator<Item = &Value> {
    all.as_array().into_iter().flatten()
}

fn word<'a>(of: &'a Value, name: &str) -> &'a str {
    of[name].as_str().unwrap_or_default()
}

/// Everybody's name, by who they are.
fn names<S: Read + Write>(line: &mut Line<S>) -> anyhow::Result<HashMap<String, String>> {
    let (all, me) = (
        line.ask("people.all", &json!({}))?,
        line.ask("people.me", &json!({}))?,
    );
    let all = list(&all).chain([&me]);
    let all = all.map(|one| (word(one, "id").to_owned(), word(one, "name").to_owned()));
    Ok(all.collect())
}

/// Finds a conversation by its name or by who it is with.
fn find<S: Read + Write>(line: &mut Line<S>, name: &str) -> anyhow::Result<String> {
    let chats = line.ask("chats.all", &json!({}))?;
    if let Some(id) = pick(list(&chats), name)? {
        return Ok(id);
    }
    let people = line.ask("people.all", &json!({}))?;
    let Some(id) = pick(list(&people), name)? else {
        bail!("there is no conversation and nobody called {name:?}");
    };
    let chat = line.ask("chats.with-person", &json!({ "id": id }))?;
    Ok(chat.as_str().unwrap_or_default().to_owned())
}

/// The one with this name or identifier, or the only one whose name begins like this.
fn pick<'a>(all: impl Iterator<Item = &'a Value>, name: &str) -> anyhow::Result<Option<String>> {
    let wanted = name.to_lowercase();
    let mut close = Vec::new();
    for one in all {
        let own = word(one, "name").to_lowercase();
        if own == wanted || word(one, "id") == name {
            return Ok(Some(word(one, "id").to_owned()));
        }
        if own.starts_with(&wanted) {
            close.push(one);
        }
    }
    if close.len() > 1 {
        let names: Vec<_> = close.iter().map(|one| word(one, "name")).collect();
        bail!("{name:?} could be {}", names.join(", "));
    }
    Ok(close.first().map(|one| word(one, "id").to_owned()))
}

/// A message as a line of text.
fn written(note: &Value, names: &HashMap<String, String>) -> String {
    let author = word(note, "author");
    let name = names.get(author).map_or("?", String::as_str);
    let mut text = word(note, "text").to_owned();
    for file in list(&note["attachments"]) {
        if !text.is_empty() {
            text.push(' ');
        }
        text.extend(["[", word(file, "name"), "]"]);
    }
    format!("{name}: {text}")
}

/// Bytes as they travel in JSON.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut all = [0; 3];
        all[..chunk.len()].copy_from_slice(chunk);
        let bits = u32::from_be_bytes([0, all[0], all[1], all[2]]);
        for place in 0..4 {
            text.push(if place <= chunk.len() {
                char::from(LETTERS[(bits >> (18 - 6 * place) & 63) as usize])
            } else {
                '='
            });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// Somebody who answers everything with what was prepared, and remembers the questions.
    struct Fake {
        answers: Cursor<Vec<u8>>,
        asked: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.answers.read(buf)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.asked.write(buf)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn play(ask: &Ask, answers: &[Value]) -> (anyhow::Result<()>, Vec<String>, Vec<Value>) {
        let answers = answers.iter().map(|answer| format!("{answer}\n"));
        let stream = Fake {
            answers: Cursor::new(answers.collect::<String>().into_bytes()),
            asked: Vec::new(),
        };
        let mut line = Line::new(stream);
        let mut said = Vec::new();
        let result = act(&mut line, ask, &mut |text| said.push(text.to_owned()));
        let asked = String::from_utf8(line.stream.into_inner().asked).unwrap();
        let asked = asked
            .lines()
            .map(|line| serde_json::from_str(line).unwrap());
        (result, said, asked.collect())
    }

    fn answer(number: u64, result: impl Into<Value>) -> Value {
        json!({ "jsonrpc": "2.0", "id": number, "result": result.into() })
    }

    #[test]
    fn something_is_sent_by_name() {
        let send = Ask::Send {
            to: "sal".to_owned(),
            text: Some("hi".to_owned()),
            file: None,
        };
        let chats = json!([{ "id": "g", "name": "Friends" }]);
        let people = json!([{ "id": "s", "name": "Salem" }, { "id": "m", "name": "Maya" }]);
        let event = json!({ "jsonrpc": "2.0", "method": "event", "params": "voice" });
        let (result, _, asked) = play(
            &send,
            &[
                answer(1, chats),
                event,
                answer(2, people),
                answer(3, "c"),
                answer(4, Value::Null),
            ],
        );
        result.unwrap();
        assert_eq!(asked[2]["params"], json!({ "id": "s" }));
        assert_eq!(asked[3]["method"], "messages.send");
        assert_eq!(asked[3]["params"], json!({ "chat": "c", "text": "hi" }));
    }

    #[test]
    fn nobody_guesses_who_is_meant() {
        let all = [
            json!({ "id": "1", "name": "Maya" }),
            json!({ "id": "2", "name": "Mayar" }),
            json!({ "id": "3", "name": "Omar" }),
        ];
        let pick = |name| pick(all.iter(), name);
        assert_eq!(pick("maya").unwrap().as_deref(), Some("1"));
        assert_eq!(pick("om").unwrap().as_deref(), Some("3"));
        assert_eq!(pick("2").unwrap().as_deref(), Some("2"));
        assert_eq!(pick("salem").unwrap(), None);
        assert!(pick("may").unwrap_err().to_string().contains("Mayar"));
    }

    #[test]
    fn whatever_does_not_work_is_said() {
        let error = json!({
            "jsonrpc": "2.0", "id": 1,
            "error": { "code": -32001, "message": "the user has not allowed that: voice" },
        });
        let (result, ..) = play(&Ask::Leave, &[error]);
        assert!(result.unwrap_err().to_string().contains("voice"));
        let (result, ..) = play(&Ask::Leave, &[]);
        assert!(result.is_err());
    }

    #[test]
    fn events_are_passed_on() {
        let event = |text: &str| json!({ "method": "event", "params": { "said": text } });
        let answers = [event("a"), answer(1, Value::Null), event("b")];
        let (_, said, asked) = play(&Ask::Follow(Vec::new()), &answers);
        assert_eq!(said, [r#"{"said":"a"}"#, r#"{"said":"b"}"#]);
        assert_eq!(asked[0]["params"], json!({ "to": ["messages"] }));
    }

    #[test]
    fn bytes_become_letters() {
        for (bytes, text) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (&[255, 254, 253], "//79"),
        ] {
            assert_eq!(base64(bytes), text);
        }
    }
}
