//! Other programs on this computer: scripts, bots, or a keyboard with buttons.
//!
//! They speak [JSON-RPC 2.0](https://www.jsonrpc.org/specification), one message per line, over
//! whatever the window lets them in with. The first thing that they say is `hello`, with their
//! name and what they need. The user decides once, and from then on they have a key.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::thread;

use data_encoding::HEXLOWER;
use rustls::crypto::aws_lc_rs;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc as letters;

use crate::calls;
use crate::house::Order;
use crate::manifest::Topic;
use crate::needs::{Extent, Grants, Need};
use crate::own::Own;
use crate::package::write_whole;
use crate::status::Status;
use crate::types::{Fault, Happening};
use crate::visitor::{Shared, Visitor, Who, plain};

/// Where they are written down.
const FILE: &str = "programs.toml";
/// Longest message. A file of 32 MiB has to fit into it.
const LONGEST: u64 = 48 << 20;
/// Letters that can wait for a program. Whoever reads slower than that has to go.
const LETTERS: usize = 1000;
/// Longest name of a program, and longest reason for something that it needs.
const NAME: usize = 48;
const REASON: usize = 400;

/// Errors as JSON-RPC counts them.
mod code {
    pub(super) const NO_JSON: i32 = -32700;
    pub(super) const NO_REQUEST: i32 = -32600;
    pub(super) const NO_METHOD: i32 = -32601;
    pub(super) const WRONG: i32 = -32602;
    pub(super) const FAILED: i32 = -32000;
    pub(super) const NOT_ALLOWED: i32 = -32001;
    pub(super) const UNKNOWN: i32 = -32002;
    pub(super) const NO_HELLO: i32 = -32003;
}

/// A program that the user has let in once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Program {
    /// What it calls itself. There are no two with the same name.
    pub name: String,
    /// Where it was when it came for the first time, as far as the system says that.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// When that was, in milliseconds since 1970.
    pub added: u64,
    /// When it was here for the last time.
    pub used: u64,
    /// What it needs, and why.
    #[serde(default)]
    pub needs: BTreeMap<Need, String>,
    /// What the user has allowed.
    #[serde(default)]
    pub grants: Grants,
    /// The hash of its key.
    key: String,
}

/// A program that wants to be let in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The number to answer to.
    pub number: u64,
    /// What it calls itself.
    pub name: String,
    /// Where it is, as far as the system says that.
    pub path: Option<PathBuf>,
    /// What it needs, and why.
    pub needs: BTreeMap<Need, String>,
    /// What the user has allowed it before, if it was here already.
    pub before: Option<Grants>,
}

/// Everybody who was let in once.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Programs {
    #[serde(default)]
    pub(crate) program: Vec<Program>,
}

impl Programs {
    pub(crate) fn load(folder: &Path) -> Self {
        let text = std::fs::read_to_string(folder.join(FILE));
        let all = text.ok().and_then(|text| {
            let all = toml::from_str(&text);
            all.inspect_err(|error| tracing::warn!(%error, "programs have to ask again"))
                .ok()
        });
        all.unwrap_or_default()
    }

    pub(crate) fn save(&self, folder: &Path) {
        let written = toml::to_string(self)
            .map_err(std::io::Error::other)
            .and_then(|text| {
                std::fs::create_dir_all(folder)?;
                write_whole(&folder.join(FILE), text.as_bytes())
            });
        if let Err(error) = written {
            tracing::warn!(%error, "programs have to ask again the next time");
        }
    }

    /// The one with this key.
    pub(crate) fn with_key(&mut self, name: &str, key: &str) -> Option<&mut Program> {
        let key = sealed(key);
        let mut all = self.program.iter_mut();
        all.find(|program| program.name == name && program.key == key)
    }

    /// Lets somebody in, and gives them a key. Whoever had the same name before cannot come any
    /// more.
    pub(crate) fn admit(
        &mut self,
        request: Request,
        grants: Grants,
        now: u64,
    ) -> Result<String, Fault> {
        let mut key = [0; 32];
        let source = aws_lc_rs::default_provider().secure_random;
        let filled = source.fill(&mut key);
        filled.map_err(|_empty| Fault::failed("there are no random numbers"))?;
        let key = HEXLOWER.encode(&key);
        self.program.retain(|program| program.name != request.name);
        self.program.push(Program {
            name: request.name,
            path: request.path,
            added: now,
            used: now,
            needs: request.needs,
            grants,
            key: sealed(&key),
        });
        Ok(key)
    }
}

/// Nobody who reads the file can use a key that stands in it.
fn sealed(key: &str) -> String {
    blake3::hash(key.as_bytes()).to_hex().to_string()
}

/// Somebody at the door.
pub(crate) struct Newcomer {
    pub(crate) number: u64,
    pub(crate) path: Option<PathBuf>,
    lines: Receiver<String>,
    answers: letters::Sender<String>,
}

/// What a program says about itself.
pub(crate) struct Hello {
    pub(crate) name: String,
    pub(crate) key: Option<String>,
    pub(crate) needs: BTreeMap<Need, String>,
    pub(crate) path: Option<PathBuf>,
    pub(crate) answer: Sender<Result<Welcome, Fault>>,
}

/// What it gets to know when it is let in.
pub(crate) struct Welcome {
    pub(crate) name: String,
    /// Only if it is a new one.
    pub(crate) key: Option<String>,
    pub(crate) grants: Arc<RwLock<Grants>>,
    pub(crate) status: Arc<Status>,
}

/// What happens at the door for other programs.
pub(crate) enum Visit {
    /// Somebody is there.
    Meet(Newcomer),
    /// They say who they are.
    Hello(u64, Hello),
    /// The user has decided whether they can come in.
    Answer(u64, Option<Grants>),
    /// They want to hear of what happens.
    Listen(u64, Ear),
    /// They have left.
    Leave(u64),
    /// The user has changed what they may do.
    Allow(String, Need, Extent),
    /// The user does not want them here any more.
    Dismiss(String),
}

/// Where a program hears of what happens.
pub(crate) struct Ear {
    pub(crate) topics: BTreeSet<Topic>,
    pub(crate) letters: letters::Sender<String>,
}

impl Ear {
    /// Tells it something. Says whether it still listens.
    pub(crate) fn tell(&self, happening: &Happening) -> bool {
        let letter = json!({ "jsonrpc": "2.0", "method": "event", "params": happening });
        self.letters.try_send(letter.to_string()).is_ok()
    }
}

/// Speaks with a program until one of both has enough.
pub(crate) async fn serve<S>(stream: S, number: u64, path: Option<PathBuf>, orders: Sender<Order>)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let (read, mut write) = tokio::io::split(stream);
    let (to_thread, lines) = mpsc::channel();
    let (answers, mut inbox) = letters::channel(LETTERS);
    let newcomer = Newcomer {
        number,
        path,
        lines,
        answers,
    };
    // Its thread may still wait for the user, and ends with this. Whoever does not want to
    // speak with it any more may just stop to wait for this function.
    let _goodbye = Goodbye(number, orders.clone());
    if orders.send(Order::Visit(Visit::Meet(newcomer))).is_err() {
        return;
    }
    let hears = async {
        let mut read = BufReader::new(read);
        loop {
            let mut line = Vec::new();
            let count = (&mut read).take(LONGEST).read_until(b'\n', &mut line).await;
            // Nobody is there any more, or they never come to an end.
            if !count.is_ok_and(|count| count > 0 && line.ends_with(b"\n")) {
                return;
            }
            let line = String::from_utf8_lossy(&line).trim().to_owned();
            if !line.is_empty() && to_thread.send(line).is_err() {
                return;
            }
        }
    };
    let says = async {
        while let Some(letter) = inbox.recv().await {
            let sent = async {
                write.write_all(letter.as_bytes()).await?;
                write.write_all(b"\n").await?;
                write.flush().await
            };
            if sent.await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = hears => {}
        () = says => {}
    }
}

/// Says that a program is not here any more.
struct Goodbye(u64, Sender<Order>);

impl Drop for Goodbye {
    fn drop(&mut self) {
        drop(self.1.send(Order::Visit(Visit::Leave(self.0))));
    }
}

/// Listens to a program, on a thread of its own, because its wishes can take a while.
pub(crate) fn listen(
    newcomer: Newcomer,
    shared: Arc<Shared>,
    outbox: PathBuf,
) -> std::io::Result<()> {
    let talk = thread::Builder::new().name("program".to_owned());
    talk.spawn(move || {
        let mut talk = Talk {
            number: newcomer.number,
            path: newcomer.path,
            answers: newcomer.answers,
            shared,
            outbox,
            visitor: None,
        };
        for line in newcomer.lines {
            if let Some(answer) = talk.hear(&line)
                && talk.answers.blocking_send(answer.to_string()).is_err()
            {
                break;
            }
        }
    })?;
    Ok(())
}

/// A conversation with a program.
struct Talk {
    number: u64,
    path: Option<PathBuf>,
    answers: letters::Sender<String>,
    shared: Arc<Shared>,
    outbox: PathBuf,
    /// Nothing until it has said hello and was let in.
    visitor: Option<Visitor>,
}

/// Why something cannot be answered.
struct Problem {
    code: i32,
    text: String,
    fault: Option<Fault>,
}

impl Problem {
    fn new(code: i32, text: impl Into<String>) -> Self {
        Self {
            code,
            text: text.into(),
            fault: None,
        }
    }
}

impl From<Fault> for Problem {
    fn from(fault: Fault) -> Self {
        let code = match &fault {
            Fault::NotAllowed(_) => code::NOT_ALLOWED,
            Fault::Unknown => code::UNKNOWN,
            Fault::Wrong(_) => code::WRONG,
            Fault::Failed(_) => code::FAILED,
        };
        Self {
            code,
            text: fault.to_string(),
            fault: Some(fault),
        }
    }
}

type Outcome = Result<Value, Problem>;

impl Talk {
    /// Answers a line, unless nobody wants an answer.
    fn hear(&mut self, line: &str) -> Option<Value> {
        match serde_json::from_str(line) {
            Ok(Value::Array(all)) if !all.is_empty() => {
                let answers = all.into_iter().filter_map(|one| self.answer(one));
                let answers: Vec<Value> = answers.collect();
                (!answers.is_empty()).then_some(Value::Array(answers))
            }
            Ok(one) => self.answer(one),
            Err(error) => {
                let problem = Problem::new(code::NO_JSON, error.to_string());
                Some(reply(&Value::Null, Err(problem)))
            }
        }
    }

    fn answer(&mut self, request: Value) -> Option<Value> {
        let Value::Object(mut request) = request else {
            let problem = Problem::new(code::NO_REQUEST, "a request is an object");
            return Some(reply(&Value::Null, Err(problem)));
        };
        let id = request.remove("id");
        let method = request.remove("method");
        let outcome = match (method, request.remove("params")) {
            (Some(Value::String(method)), None | Some(Value::Null)) => {
                self.act(&method, Map::new())
            }
            (Some(Value::String(method)), Some(Value::Object(params))) => self.act(&method, params),
            (Some(Value::String(_)), Some(_)) => Err(Problem::new(
                code::WRONG,
                "every argument has a name, so `params` is an object",
            )),
            _ => Err(Problem::new(code::NO_REQUEST, "there is no `method`")),
        };
        // Whoever does not number their request does not want to hear anything.
        id.map(|id| reply(&id, outcome))
    }

    fn act(&mut self, method: &str, params: Map<String, Value>) -> Outcome {
        if method == "hello" {
            return self.hello(Value::Object(params));
        }
        let Some(visitor) = &self.visitor else {
            return Err(Problem::new(
                code::NO_HELLO,
                "the first thing to say is `hello`",
            ));
        };
        if method == "listen" {
            return self.listen(Value::Object(params));
        }
        // Whatever a program wants, the user has told it to.
        visitor.pressed.set(Some(std::time::Instant::now()));
        match calls::ask(visitor, method, params) {
            Some(answer) => Ok(answer?),
            None => Err(Problem::new(
                code::NO_METHOD,
                format!("there is no `{method}`"),
            )),
        }
    }

    /// Says who it is, and waits until the user has decided.
    fn hello(&mut self, params: Value) -> Outcome {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Params {
            name: String,
            #[serde(default)]
            key: Option<String>,
            #[serde(default)]
            needs: BTreeMap<Need, String>,
        }
        let wrong = |text: String| Problem::new(code::WRONG, text);
        let params: Params =
            serde_json::from_value(params).map_err(|error| wrong(error.to_string()))?;
        let name = plain(&params.name, NAME);
        if name.is_empty() || name != params.name {
            return Err(wrong("name: between 1 and 48 characters".to_owned()));
        }
        if let Some(need) = params.needs.keys().find(|need| !need.is_for_programs()) {
            return Err(wrong(format!("needs: `{need}` is only for plugins")));
        }
        let needs = params.needs.into_iter();
        let needs = needs.map(|(need, why)| (need, plain(&why, REASON)));
        let (answer, wait) = mpsc::channel();
        let hello = Hello {
            name,
            key: params.key,
            needs: needs.collect(),
            path: self.path.clone(),
            answer,
        };
        let gone = || Problem::from(Fault::failed("LANlah is about to quit"));
        let sent = self
            .shared
            .house
            .send(Order::Visit(Visit::Hello(self.number, hello)));
        sent.map_err(|_gone| gone())?;
        let welcome = wait.recv().map_err(|_gone| gone())??;
        let grants = Arc::clone(&welcome.grants);
        self.visitor = Some(Visitor::new(
            Who::Program(welcome.name),
            Arc::clone(&welcome.grants),
            Arc::clone(&self.shared),
            welcome.status,
            Own::default(),
            Vec::new(),
            self.outbox.clone(),
        ));
        let grants = grants
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut answer = json!({
            "version": calls::VERSION,
            "grants": *grants,
        });
        if let Some(key) = welcome.key {
            answer["key"] = Value::String(key);
        }
        Ok(answer)
    }

    /// Wants to hear of what happens from now on.
    fn listen(&self, params: Value) -> Outcome {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Params {
            to: BTreeSet<Topic>,
        }
        let params: Params = serde_json::from_value(params)
            .map_err(|error| Problem::new(code::WRONG, error.to_string()))?;
        if let Some(visitor) = &self.visitor {
            for topic in &params.to {
                visitor.allowed(topic.needs())?;
            }
        }
        let ear = Ear {
            topics: params.to,
            letters: self.answers.clone(),
        };
        drop(
            self.shared
                .house
                .send(Order::Visit(Visit::Listen(self.number, ear))),
        );
        Ok(Value::Null)
    }
}

fn reply(id: &Value, outcome: Outcome) -> Value {
    match outcome {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(problem) => {
            let mut error = json!({ "code": problem.code, "message": problem.text });
            if let Some(fault) = problem.fault {
                error["data"] = json!(fault);
            }
            json!({ "jsonrpc": "2.0", "id": id, "error": error })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_opens_the_door_only_for_its_owner() {
        let folder = tempfile::tempdir().unwrap();
        let mut programs = Programs::load(folder.path());
        let request = |name: &str| Request {
            number: 1,
            name: name.to_owned(),
            path: None,
            needs: BTreeMap::from([(Need::Voice, "To mute".to_owned())]),
            before: None,
        };
        let grants = || Grants::of([Need::Voice]);
        let key = programs.admit(request("Deck"), grants(), 5).unwrap();
        programs
            .admit(request("Bot"), Grants::default(), 6)
            .unwrap();
        programs.save(folder.path());
        let text = std::fs::read_to_string(folder.path().join(FILE)).unwrap();
        assert!(!text.contains(&key));
        let mut programs = Programs::load(folder.path());
        let deck = programs.with_key("Deck", &key).unwrap();
        assert!(deck.grants.has(Need::Voice));
        assert!(programs.with_key("Bot", &key).is_none());
        assert!(programs.with_key("Deck", "wrong").is_none());
        // Whoever comes with the same name takes its place.
        let other = programs.admit(request("Deck"), grants(), 7).unwrap();
        assert!(programs.with_key("Deck", &key).is_none());
        assert!(programs.with_key("Deck", &other).is_some());
        assert_eq!(programs.program.len(), 2);
    }
}
