//! Starts new plugins, in every language that somebody has tried.

use std::path::{Path, PathBuf};
use std::{fs, io};

use lanlah_engine::wire::card::is_plugin_name;

/// The interface as it is described in WIT, for languages that make their own code out of it.
const INTERFACE: [(&str, &str); 3] = [
    ("types.wit", include_str!("../wit/types.wit")),
    ("exports.wit", include_str!("../wit/exports.wit")),
    ("worlds.wit", include_str!("../wit/worlds.wit")),
];
/// What a plugin offers at first.
const WORLD: &str = include_str!("../../../plugins/starters/world.wit");
const README: &str = include_str!("../../../plugins/starters/README.md");
/// What others may do with it. The public list wants to know that from everybody.
const MIT: &str = include_str!("../../../plugins/starters/MIT.txt");
const CC0: &str = include_str!("../../../plugins/starters/CC0-1.0.txt");

/// How a plugin can be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// In Rust, with a kit of its own.
    Rust,
    /// In JavaScript, or in anything that becomes JavaScript.
    JavaScript,
    /// In Python.
    Python,
    /// In Go.
    Go,
    /// Without code: colours, fonts, sounds and languages.
    Look,
}

/// The files of one of the starters, by their names.
macro_rules! files {
    ($folder:literal: $($name:literal),*) => {
        &[$((
            $name,
            include_str!(concat!("../../../plugins/starters/", $folder, "/", $name)),
        )),*]
    };
}

impl Kind {
    /// All of them.
    pub const ALL: [Self; 5] = [
        Self::Rust,
        Self::JavaScript,
        Self::Python,
        Self::Go,
        Self::Look,
    ];

    /// How it is called in the command line.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::JavaScript => "javascript",
            Self::Python => "python",
            Self::Go => "go",
            Self::Look => "look",
        }
    }

    const fn files(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Rust => files!("rust": "gitignore", "Cargo.toml", "plugin.toml", "src/lib.rs"),
            Self::JavaScript => {
                files!("javascript": "gitignore", "package.json", "plugin.js", "plugin.toml")
            }
            Self::Python => {
                files!("python": "gitignore", "plugin.py", "plugin.toml", "requirements.txt")
            }
            Self::Go => files!(
                "go": "gitignore", "go.mod", "plugin.toml", "texts/texts.go",
                "export_lanlah_plugin_guest/guest.go", "export_lanlah_plugin_panels/panels.go"
            ),
            Self::Look => files!("look": "gitignore", "plugin.toml", "looks/mine.toml"),
        }
    }

    /// The licence that stands in its `plugin.toml`.
    const fn licence(self) -> &'static str {
        match self {
            Self::Rust | Self::JavaScript | Self::Python | Self::Go => MIT,
            Self::Look => CC0,
        }
    }

    /// Whether it needs the interface next to it. Rust gets it with its kit.
    const fn needs_interface(self) -> bool {
        matches!(self, Self::JavaScript | Self::Python | Self::Go)
    }

    /// What has to be there before anything can be built.
    const fn tools(self) -> &'static str {
        match self {
            Self::Rust => {
                "You need [Rust](https://rustup.rs). Run this once:\n\n\
                 ```sh\nrustup target add wasm32-wasip2\n```"
            }
            Self::JavaScript => "You need [Node.js](https://nodejs.org) 22 or newer.",
            Self::Python => {
                "You need [Python](https://www.python.org) 3.10 or newer. Run this once:\n\n\
                 ```sh\npip install -r requirements.txt\n```"
            }
            Self::Go => {
                "You need [Go](https://go.dev) 1.27 or newer, and \
                 [componentize-go](https://github.com/bytecodealliance/componentize-go/releases) \
                 0.5 in your PATH. On Linux and macOS, make it executable with \
                 `chmod +x componentize-go`."
            }
            Self::Look => "You don't need anything except LANlah.",
        }
    }

    /// Where the rest of it is.
    const fn about_files(self) -> &'static str {
        match self {
            Self::Rust => {
                "- `src/lib.rs` is the plugin. `cargo doc --open` shows everything the library offers."
            }
            Self::JavaScript => {
                "- `plugin.js` is the plugin. `wit/deps/lanlah` describes everything it can import. \
                 In JavaScript, names are written without hyphens: `is-main` is `isMain`."
            }
            Self::Python => {
                "- `plugin.py` is the plugin. `componentize-py --wit-path wit --world mine \
                 bindings types` creates a folder with everything it can import, so that your \
                 editor can suggest it. Delete that folder before you build."
            }
            Self::Go => {
                "- `export_lanlah_plugin_guest` and `export_lanlah_plugin_panels` are the plugin, \
                 and `texts` is what they share. After the first build, everything it can import \
                 is in folders next to them."
            }
            Self::Look => "- Your files go into `looks`, `fonts`, `sounds` and `languages`.",
        }
    }
}

/// Makes a plugin that works already, in a folder that is not there yet or is empty. It is called
/// like the folder.
///
/// # Errors
///
/// Fails if a plugin cannot be called like that, if there is something in the folder, or if it
/// cannot be written.
pub fn create(kind: Kind, folder: &Path) -> io::Result<Vec<PathBuf>> {
    let whole = std::path::absolute(folder)?;
    let title = whole.file_name().unwrap_or_default().to_string_lossy();
    let id = title.to_lowercase().replace([' ', '_'], "-");
    if !is_plugin_name(&id) {
        let why = format!("`{id}`: only small letters, digits and hyphens, up to 40");
        return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    }
    if fs::read_dir(folder).is_ok_and(|mut inside| inside.next().is_some()) {
        let why = "this folder isn't empty";
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, why));
    }
    // Whatever has the name of the plugin in it.
    let code = format!("release/{}.wasm", id.replace('-', "_"));
    let kit = format!("tag = \"v{}\"", env!("CARGO_PKG_VERSION"));
    let own = |text: &str| {
        text.replace("id = \"hello\"", &format!("id = \"{id}\""))
            .replace(
                "name = \"hello\"\nversion",
                &format!("name = \"{id}\"\nversion"),
            )
            .replace("\"name\": \"hello\"", &format!("\"name\": \"{id}\""))
            .replace(
                "name = { en = \"Hello\", ar = \"أهلًا\" }",
                &format!("name = \"{title}\""),
            )
            .replace("release/hello.wasm", &code)
            .replace("tag = \"v0.0.0\"", &kit)
            .replace("you/hello", &format!("you/{id}"))
    };
    let mut files: Vec<(String, String)> = kind
        .files()
        .iter()
        .map(|(name, content)| match *name {
            "gitignore" => (".gitignore".to_owned(), (*content).to_owned()),
            name => (name.to_owned(), own(content)),
        })
        .collect();
    let readme = README
        .replace("# Hello", &format!("# {title}"))
        .replace("{tools}", kind.tools())
        .replace("{files}", kind.about_files());
    files.push(("README.md".to_owned(), readme));
    files.push(("LICENSE".to_owned(), kind.licence().to_owned()));
    if kind.needs_interface() {
        files.push(("wit/world.wit".to_owned(), WORLD.to_owned()));
        files.extend(
            INTERFACE
                .map(|(name, content)| (format!("wit/deps/lanlah/{name}"), content.to_owned())),
        );
    }
    let mut written = Vec::new();
    for (name, content) in files {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap_or(folder))?;
        fs::write(&path, content)?;
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use lanlah_engine::wire::identity::Identity;

    use super::*;
    use crate::manifest::Manifest;
    use crate::package::Package;
    use crate::trial;

    #[test]
    fn a_new_plugin_is_called_like_its_folder() {
        let place = tempfile::tempdir().unwrap();
        for kind in Kind::ALL {
            let folder = place.path().join(format!("My {} plugin", kind.name()));
            let written = create(kind, &folder).unwrap();
            let text = fs::read_to_string(folder.join("plugin.toml")).unwrap();
            let manifest = Manifest::read(&text).unwrap();
            assert_eq!(manifest.id, format!("my-{}-plugin", kind.name()));
            assert_eq!(
                manifest.name.say("en"),
                format!("My {} plugin", kind.name())
            );
            for path in &written {
                let text = fs::read_to_string(path).unwrap();
                let is_leftover = |odd: &&str| text.contains(*odd);
                let odd = ["{tools}", "{files}", "v0.0.0", "release/hello"];
                assert_eq!(
                    odd.into_iter().find(is_leftover),
                    None,
                    "{}",
                    path.display()
                );
                assert!(!text.contains('\u{2014}'), "{}", path.display());
            }
            let licence = fs::read_to_string(folder.join("LICENSE")).unwrap();
            let name = manifest.license.split('-').next().unwrap();
            assert!(licence.contains(name), "{licence}");
            // Nobody loses what they have written.
            create(kind, &folder).unwrap_err();
        }
        create(Kind::Rust, &place.path().join("ägypten")).unwrap_err();
    }

    #[test]
    fn a_look_can_be_packed_right_away() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("mine");
        create(Kind::Look, &folder).unwrap();
        let bytes = Package::pack(&folder, &Identity::generate().unwrap()).unwrap();
        assert!(Package::read(&bytes).unwrap().manifest.is_plain());
    }

    /// Builds all of them and lets them do everything that they can. The languages that are not
    /// on this computer are left out, unless `LANLAH_ALL_LANGUAGES` is set.
    #[test]
    #[ignore = "needs Rust, Node.js, Python and Go, and downloads a lot"]
    fn new_plugins_work_in_every_language() {
        let place = tempfile::tempdir().unwrap();
        let kit = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/sdk").replace('\\', "/");
        for kind in Kind::ALL {
            let tool = match kind {
                Kind::Rust => "cargo",
                Kind::JavaScript => "npm",
                Kind::Python => "componentize-py",
                Kind::Go => "componentize-go",
                Kind::Look => continue,
            };
            let shell = |line: &str, folder: &Path| {
                let mut shell = if cfg!(windows) {
                    let mut shell = Command::new("cmd");
                    shell.arg("/C");
                    shell
                } else {
                    let mut shell = Command::new("sh");
                    shell.arg("-c");
                    shell
                };
                // Everything goes where `plugin.toml` says, wherever these tests are built.
                shell.env_remove("CARGO_TARGET_DIR");
                shell.arg(line).current_dir(folder);
                shell.output().unwrap()
            };
            if !shell(&format!("{tool} --version"), place.path())
                .status
                .success()
            {
                let needed = std::env::var_os("LANLAH_ALL_LANGUAGES").is_some();
                assert!(!needed, "{tool} is not there");
                println!("{}: there is no {tool} here", kind.name());
                continue;
            }
            let folder = place.path().join(kind.name());
            create(kind, &folder).unwrap();
            if kind == Kind::Rust {
                // The kit as it is here, and not as it was in the last version.
                let cargo = fs::read_to_string(folder.join("Cargo.toml")).unwrap();
                let line = cargo
                    .lines()
                    .find(|line| line.starts_with("lanlah-plugin"))
                    .unwrap();
                let here = format!("lanlah-plugin = {{ path = \"{kit}\" }}");
                let cargo = format!("{}\n[workspace]\n", cargo.replace(line, &here));
                fs::write(folder.join("Cargo.toml"), cargo).unwrap();
            }
            let text = fs::read_to_string(folder.join("plugin.toml")).unwrap();
            let how = Manifest::read(&text).unwrap().build.unwrap();
            let built = shell(&how.run.unwrap(), &folder);
            let said = String::from_utf8_lossy(&built.stderr);
            assert!(built.status.success(), "{}: {said}", kind.name());
            let bytes = Package::pack(&folder, &Identity::generate().unwrap()).unwrap();
            let packed = folder.join("packed.lanlah");
            fs::write(&packed, bytes).unwrap();
            let trial = trial::run(&packed).unwrap();
            println!("{}: {trial:#?}", kind.name());
            assert!(trial.is_fine() && trial.unused.is_empty(), "{trial:#?}");
            assert_eq!(trial.drawn["counter"], 3);
            assert!(trial.deeds.contains(&"said: Hello World".to_owned()));
        }
    }
}
