//! The command line.

use std::ffi::OsString;
use std::path::PathBuf;

use lexopt::prelude::*;

/// What `--help` prints.
pub(crate) const HELP: &str = "\
Chat with everyone on your network, without a server.

Usage: lanlah [options]

Options:
  --data <folder>       Keep everything in this folder. Several clients can run
                        side by side with a folder each.
  --hidden              Do not open the window. The icon next to the clock opens it,
                        and so does starting LANlah again.
  --unregister          Take back that LANlah starts together with the computer, and
                        everything else that it has told the system. Uninstallers
                        do that.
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
    /// Another client is just about to quit; wait for it.
    pub(crate) follows: bool,
    /// The window does not open at first.
    pub(crate) is_hidden: bool,
}

/// What to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// Open the window.
    Run(Options),
    /// Take back everything that was told to the system.
    Unregister,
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
        let mut parser = lexopt::Parser::from_args(arguments);
        while let Some(argument) = parser.next()? {
            match argument {
                Long("data") => options.data = Some(parser.value()?.into()),
                Long("screenshot") => options.screenshot = Some(parser.value()?.into()),
                Long("follow") => options.follows = true,
                Long("hidden") => options.is_hidden = true,
                Long("unregister") => return Ok(Self::Unregister),
                Short('V') | Long("version") => return Ok(Self::Version),
                Short('h') | Long("help") => return Ok(Self::Help),
                other => return Err(other.unexpected()),
            }
        }
        Ok(Self::Run(options))
    }
}

impl Options {
    /// The arguments that start the application again just like this.
    pub(crate) fn again(&self) -> Vec<OsString> {
        self.with("--follow", true)
    }

    /// The arguments with which the system starts it, for example together with the computer.
    pub(crate) fn at_start(&self, is_hidden: bool) -> Vec<OsString> {
        self.with("--hidden", is_hidden)
    }

    fn with(&self, option: &str, is_wanted: bool) -> Vec<OsString> {
        let option = is_wanted.then(|| option.into());
        let data = self.data.iter().flat_map(|folder| {
            // The system may start it somewhere else.
            let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.clone());
            ["--data".into(), folder.into()]
        });
        option.into_iter().chain(data).collect()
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
        assert_eq!(Request::parse(["--help"]).ok(), Some(Request::Help));
        let unregister = Request::parse(["--unregister"]).ok();
        assert_eq!(unregister, Some(Request::Unregister));
    }
}
