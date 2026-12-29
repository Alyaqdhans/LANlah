//! The command line.

use std::ffi::OsString;
use std::path::PathBuf;

use lanlah_engine::Paths;
use lanlah_plugins::starter::Kind;
use lexopt::prelude::*;

use crate::app::plugins::opened;
use crate::caller::Ask;
use crate::errands::Errand;

/// Most words of a command.
const WORDS: usize = 200;

/// What `--help` prints.
pub(crate) const HELP: &str = "\
Chat with everyone on your network, without a server.

Usage: lanlah [options]
       lanlah [options] <command>

Commands for whoever writes plugins:
  plugin new <language> <folder>
                                Start one that works already. The language is rust,
                                javascript, python, go, or look for colours, fonts,
                                sounds and languages, which need no code.
  plugin build <folder>         Make the code of the plugin in this folder, as its
                                plugin.toml says, and pack it.
  plugin pack <folder> [file]   Pack it, signed with your key for plugins.
  plugin check <file>           Say what there is to know about a packed one.
  plugin try [json] <file>      Let one do everything that it can, next to a LANlah that
                                is only imagined, and say what it has done. That also
                                works with a folder.
  plugin words <file>           Make a file such as fr.toml with everything that LANlah
                                says, ready to be translated. If there is one already,
                                it is completed.

Commands for a LANlah that is running. It has to let other programs in, which is a
switch in its settings, and asks you once whether the command line can do this:
  who                           Say who is there.
  chats                         List the conversations.
  read <name> [count]           Print the last messages of a conversation.
  send <name> [text]            Write something, or what comes in if there is no text.
    --file <file>               Send a file along.
  join <name>                   Join the voice of a group, or call somebody.
  leave                         Leave it.
  mute, unmute                  Switch the microphone off or on.
  deafen, undeafen              Stop hearing the others, or hear them again.
  follow [topics]               Print whatever happens, one line of JSON for each. The
                                topics are messages, people, chats, voice, shows, files.
  call <method> [json]          Ask for anything that programs can ask for.

A file that ends in .lanlah is a plugin. LANlah opens it and asks whether to add it.

Options:
  --data <folder>       Keep everything in this folder. Several clients can run
                        side by side with a folder each.
  --hidden              Do not open the window. The icon next to the clock opens it,
                        and so does starting LANlah again.
  --unregister          Take back that LANlah starts together with the computer, and
                        everything else that it has told the system. Uninstallers
                        do that.
  --remove-data         The same, and remove everything that LANlah has kept here: who
                        you are, your messages, your settings and small files. What
                        you have downloaded stays. A LANlah that is running quits
                        first. Nobody asks whether you are sure.
  --screenshot <file>   Take a picture of the window (PPM) shortly after the
                        start and quit.
  --version             Print the version.
  --help                Print this text.";

/// How the application was started.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Options {
    /// Where to keep everything instead of the usual folders.
    pub(crate) data: Option<PathBuf>,
    /// Where to put a picture of the window.
    pub(crate) screenshot: Option<PathBuf>,
    /// Another client is just about to quit, so wait for it.
    pub(crate) follows: bool,
    /// The window does not open at first.
    pub(crate) is_hidden: bool,
    /// Something that the user has opened with it.
    pub(crate) file: Option<PathBuf>,
}

/// What to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// Open the window.
    Run(Options),
    /// Take back everything that was told to the system.
    Unregister,
    /// Remove everything that was kept as well.
    RemoveData(Options),
    /// Do something without a window.
    Errand(Errand, Options),
    /// Print the version.
    Version,
    /// Print how to use the command line.
    Help,
}

impl Request {
    /// Understands command line arguments, not including the program itself.
    pub(crate) fn parse(
        arguments: impl IntoIterator<Item = impl Into<OsString>>,
    ) -> Result<Self, lexopt::Error> {
        let mut options = Options::default();
        let mut words = Vec::new();
        let mut file = None;
        let mut is_over = false;
        let mut parser = lexopt::Parser::from_args(arguments);
        while let Some(argument) = parser.next()? {
            match argument {
                Long("data") => options.data = Some(parser.value()?.into()),
                Long("screenshot") => options.screenshot = Some(parser.value()?.into()),
                Long("follow") => options.follows = true,
                Long("file") => file = Some(parser.value()?.into()),
                Long("hidden") => options.is_hidden = true,
                Long("unregister") => return Ok(Self::Unregister),
                Long("remove-data") => is_over = true,
                Short('V') | Long("version") => return Ok(Self::Version),
                Short('h') | Long("help") => return Ok(Self::Help),
                Value(word) if words.len() < WORDS => words.push(word),
                other => return Err(other.unexpected()),
            }
        }
        // Desktops open files and links like this.
        if let [one] = &words[..]
            && let Some(what) = opened(one)
        {
            options.file = Some(what);
            return Ok(Self::Run(options));
        }
        if !words.is_empty() {
            return Ok(Self::Errand(errand(words, file)?, options));
        }
        Ok(if is_over {
            Self::RemoveData(options)
        } else {
            Self::Run(options)
        })
    }
}

/// Understands what somebody wants LANlah to do without a window.
fn errand(words: Vec<OsString>, file: Option<PathBuf>) -> Result<Errand, lexopt::Error> {
    let mut words = words.into_iter();
    let mut next = |what: &str| {
        let word = words.next();
        word.ok_or_else(|| lexopt::Error::from(format!("{what} is missing")))
    };
    let first = next("the command")?;
    let mut text = |what: &str| next(what)?.string();
    let ask = match first.to_str() {
        Some("plugin") => None,
        Some("who") => Some(Ask::Who),
        Some("chats") => Some(Ask::Chats),
        Some("leave") => Some(Ask::Leave),
        Some("mute") => Some(Ask::Mute(true)),
        Some("unmute") => Some(Ask::Mute(false)),
        Some("deafen") => Some(Ask::Deafen(true)),
        Some("undeafen") => Some(Ask::Deafen(false)),
        Some("join") => Some(Ask::Join(text("the name")?)),
        Some("read") => {
            let name = text("the name")?;
            let count = text("").ok().map(|count| count.parse()).transpose();
            let count = count.map_err(|_word| "the count is not a number")?;
            Some(Ask::Read(name, count))
        }
        Some("send") => {
            let to = text("the name")?;
            let words: Vec<String> = std::iter::from_fn(|| text("").ok()).collect();
            let text = (!words.is_empty()).then(|| words.join(" "));
            Some(Ask::Send { to, text, file })
        }
        Some("follow") => Some(Ask::Follow(std::iter::from_fn(|| text("").ok()).collect())),
        Some("call") => Some(Ask::Call(text("the method")?, text("").ok())),
        _ => return Err(format!("there is no command {}", first.display()).into()),
    };
    if let Some(ask) = ask {
        return match words.next() {
            Some(more) => Err(lexopt::Error::UnexpectedArgument(more)),
            None => Ok(Errand::Ask(ask)),
        };
    }
    let second = next("what to do with a plugin")?;
    let errand = match second.to_str() {
        Some("new") => {
            let language = next("the language: rust, javascript, python, go or look")?;
            let mut kinds = Kind::ALL.into_iter();
            let kind = kinds.find(|kind| language == kind.name());
            let kind = kind.ok_or_else(|| {
                let language = language.display();
                format!("{language}: it can be rust, javascript, python, go or look")
            })?;
            Errand::New(kind, next("the folder")?.into())
        }
        Some("build") => Errand::Build(next("the folder")?.into()),
        Some("pack") => Errand::Pack(next("the folder")?.into(), next("").ok().map(Into::into)),
        Some("check") => Errand::Check(next("the file")?.into()),
        Some("try") => {
            let first = next("the file or the folder")?;
            match next("").ok() {
                Some(second) if first == "json" => Errand::Try(second.into(), true),
                Some(more) => return Err(lexopt::Error::UnexpectedArgument(more)),
                None => Errand::Try(first.into(), false),
            }
        }
        Some("words") => Errand::Words(next("the file")?.into()),
        Some("sign") => Errand::Sign(next("the file")?.into(), next("where to put it")?.into()),
        _ => return Err(format!("nothing can {} a plugin", second.display()).into()),
    };
    match words.next() {
        Some(more) => Err(lexopt::Error::UnexpectedArgument(more)),
        None => Ok(errand),
    }
}

impl Options {
    /// The folders that everything is kept in, unless nobody knows where they are.
    pub(crate) fn paths(&self) -> Option<Paths> {
        match &self.data {
            Some(folder) => Some(Paths::within(folder)),
            None => Paths::system(),
        }
    }

    /// The arguments that start the application again just like this.
    pub(crate) fn again(&self) -> Vec<OsString> {
        self.with(&["--follow"])
    }

    /// The arguments that remove everything as soon as this one has quit.
    pub(crate) fn afterwards(&self) -> Vec<OsString> {
        self.with(&["--remove-data", "--follow"])
    }

    /// The arguments with which the system starts it, for example together with the computer.
    pub(crate) fn at_start(&self, is_hidden: bool) -> Vec<OsString> {
        self.with(if is_hidden { &["--hidden"] } else { &[] })
    }

    fn with(&self, options: &[&str]) -> Vec<OsString> {
        let options = options.iter().map(Into::into);
        let data = self.data.iter().flat_map(|folder| {
            // The system may start it somewhere else.
            let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.clone());
            ["--data".into(), folder.into()]
        });
        options.chain(data).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_keeps_the_data_folder() {
        let Ok(Request::Run(options)) = Request::parse(["--data", "some folder"]) else {
            panic!("these arguments are fine");
        };
        assert_eq!(options.data, Some(PathBuf::from("some folder")));
        let understand = |arguments| match Request::parse(arguments) {
            Ok(Request::Run(options)) => options,
            other => panic!("the application has to understand itself: {other:?}"),
        };
        let folder = std::path::absolute("some folder").ok();
        let again = understand(options.again());
        assert_eq!(again.data, folder);
        assert!(again.follows && !again.is_hidden);
        let started = understand(options.at_start(true));
        assert_eq!(started.data, folder);
        assert!(started.is_hidden && !started.follows);
        assert!(!understand(options.at_start(false)).is_hidden);
        assert_eq!(Options::default().at_start(false), Vec::<OsString>::new());
    }

    #[test]
    fn mistakes_are_reported() {
        Request::parse(["--dta", "x"]).unwrap_err();
        Request::parse(["--data"]).unwrap_err();
        Request::parse(["file.txt"]).unwrap_err();
        Request::parse(["plugin", "pack"]).unwrap_err();
        Request::parse(["plugin", "check", "a", "b"]).unwrap_err();
        assert_eq!(Request::parse(["--help"]).ok(), Some(Request::Help));
        let unregister = Request::parse(["--unregister"]).ok();
        assert_eq!(unregister, Some(Request::Unregister));
    }

    #[test]
    fn a_running_one_can_be_asked() {
        let ask = |arguments: &[&str]| match Request::parse(arguments) {
            Ok(Request::Errand(Errand::Ask(ask), _)) => ask,
            other => panic!("{other:?}"),
        };
        assert_eq!(ask(&["who"]), Ask::Who);
        assert_eq!(ask(&["unmute"]), Ask::Mute(false));
        let sent = Ask::Send {
            to: "Maya".to_owned(),
            text: Some("see you".to_owned()),
            file: None,
        };
        assert_eq!(ask(&["send", "Maya", "see", "you"]), sent);
        let sent = Ask::Send {
            to: "Maya".to_owned(),
            text: None,
            file: Some("a.txt".into()),
        };
        assert_eq!(ask(&["send", "Maya", "--file", "a.txt"]), sent);
        assert_eq!(
            ask(&["read", "Maya", "5"]),
            Ask::Read("Maya".to_owned(), Some(5))
        );
        let topics = ["voice", "shows"].map(str::to_owned).to_vec();
        assert_eq!(ask(&["follow", "voice", "shows"]), Ask::Follow(topics));
        for bad in [
            &["read", "Maya", "x"][..],
            &["send"],
            &["who", "else"],
            &["dance"],
        ] {
            Request::parse(bad).unwrap_err();
        }
        // Desktops start it with the file that was opened.
        let file = std::path::absolute("dice.LANLAH").unwrap();
        let Ok(Request::Run(options)) = Request::parse([file.as_os_str()]) else {
            panic!("this is a plugin");
        };
        assert_eq!(options.file, Some(file));
    }

    #[test]
    fn desktops_open_plugins_in_their_own_way() {
        let opens = |word: &str| match Request::parse([word]) {
            Ok(Request::Run(options)) => options.file,
            _ => None,
        };
        let path = |text: &str| std::path::absolute(text).ok();
        assert_eq!(opens("dice.lanlah"), path("dice.lanlah"));
        assert_eq!(
            opens("/home/me/my dice.lanlah"),
            path("/home/me/my dice.lanlah")
        );
        let address = "file:///home/me/my%20dice%20%F0%9F%8E%B2.LANLAH";
        assert_eq!(opens(address), path("/home/me/my dice 🎲.LANLAH"));
        assert_eq!(
            opens("lanlah:plugin/dice"),
            Some("lanlah:plugin/dice".into())
        );
        for odd in [
            "file:///home/me/a.txt",
            "file:///a%2.lanlah",
            "file:///%ff.lanlah",
            "a.txt",
        ] {
            assert_eq!(opens(odd), None, "{odd}");
        }
    }

    #[test]
    fn plugins_are_packed_from_the_command_line() {
        let errand = |arguments: &[&str]| match Request::parse(arguments) {
            Ok(Request::Errand(errand, options)) => (errand, options.data),
            other => panic!("{other:?}"),
        };
        let (pack, data) = errand(&["plugin", "pack", "dice", "--data", "x"]);
        assert_eq!(pack, Errand::Pack("dice".into(), None));
        assert_eq!(data, Some("x".into()));
        let (new, _) = errand(&["plugin", "new", "python", "dice"]);
        assert_eq!(new, Errand::New(Kind::Python, "dice".into()));
        let (attempt, _) = errand(&["plugin", "try", "json", "dice"]);
        assert_eq!(attempt, Errand::Try("dice".into(), true));
        let (attempt, _) = errand(&["plugin", "try", "json"]);
        assert_eq!(attempt, Errand::Try("json".into(), false));
        let (words, _) = errand(&["plugin", "words", "fr.toml"]);
        assert_eq!(words, Errand::Words("fr.toml".into()));
        for odd in [
            &["plugin", "new", "cobol", "x"][..],
            &["plugin", "try", "a", "b"],
        ] {
            Request::parse(odd).unwrap_err();
        }
        let (pack, _) = errand(&["plugin", "pack", "dice", "d.lanlah"]);
        assert_eq!(pack, Errand::Pack("dice".into(), Some("d.lanlah".into())));
    }

    #[test]
    fn everything_is_only_removed_from_the_right_folder() {
        let Ok(Request::RemoveData(options)) = Request::parse(["--remove-data"]) else {
            panic!("these arguments are fine");
        };
        assert_eq!(options, Options::default());
        let own = Options {
            data: Some("some folder".into()),
            ..Options::default()
        };
        let Ok(Request::RemoveData(options)) = Request::parse(own.afterwards()) else {
            panic!("the application has to understand itself");
        };
        assert_eq!(options.data, std::path::absolute("some folder").ok());
        assert!(options.follows);
    }
}
