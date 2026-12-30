//! Where everything is kept.

use std::path::{Path, PathBuf};

use directories::{ProjectDirs, UserDirs};

/// Folders the client reads and writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    config: PathBuf,
    data: PathBuf,
    downloads: PathBuf,
}

impl Paths {
    /// The usual folders of the operating system, or `None` if it has no idea.
    #[must_use]
    pub fn system() -> Option<Self> {
        let project = ProjectDirs::from("", "", "LANlah")?;
        let downloads = UserDirs::new()
            .and_then(|user| user.download_dir().map(Path::to_owned))
            .unwrap_or_else(|| project.data_local_dir().to_owned());
        Some(Self {
            config: project.config_dir().to_owned(),
            data: project.data_local_dir().to_owned(),
            downloads: downloads.join("LANlah"),
        })
    }

    /// Everything below one folder, for portable use and for running several
    /// clients side by side.
    #[must_use]
    pub fn within(root: &Path) -> Self {
        Self {
            config: root.to_owned(),
            data: root.to_owned(),
            downloads: root.join("downloads"),
        }
    }

    /// Creates the folders that are always needed.
    ///
    /// # Errors
    ///
    /// Fails when a folder cannot be created.
    pub fn create(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.config)?;
        std::fs::create_dir_all(&self.data)
    }

    /// The settings file.
    #[must_use]
    pub fn settings(&self) -> PathBuf {
        self.config.join("settings.toml")
    }

    /// The private key.
    #[must_use]
    pub fn identity(&self) -> PathBuf {
        self.data.join("identity.key")
    }

    /// The chat history.
    #[must_use]
    pub fn history(&self) -> PathBuf {
        self.data.join("history.db")
    }

    /// The folder with files that LANlah keeps by itself.
    #[must_use]
    pub fn files(&self) -> PathBuf {
        self.data.join("files")
    }

    /// The folder with everything from another computer that takes its place here at the next
    /// start.
    #[must_use]
    pub fn arriving(&self) -> PathBuf {
        self.data.join("arriving")
    }

    /// The file whose lock keeps a second client away from the same data.
    #[must_use]
    pub fn lock(&self) -> PathBuf {
        self.data.join("running.lock")
    }

    /// What is remembered about the window.
    #[must_use]
    pub fn window(&self) -> PathBuf {
        self.data.join("window.toml")
    }

    /// The icon that notifications have.
    #[must_use]
    pub fn icon(&self) -> PathBuf {
        self.data.join("icon.png")
    }

    /// The folder with everything about plugins.
    #[must_use]
    pub fn plugins(&self) -> PathBuf {
        self.data.join("plugins")
    }

    /// The folder for a newer version until it is installed.
    #[must_use]
    pub fn updates(&self) -> PathBuf {
        self.data.join("updates")
    }

    /// The folder for log files.
    #[must_use]
    pub fn logs(&self) -> PathBuf {
        self.data.join("logs")
    }

    /// The folder everything but settings and downloads is kept in.
    #[must_use]
    pub fn data(&self) -> &Path {
        &self.data
    }

    /// Where received files go unless the user chose another folder.
    #[must_use]
    pub fn downloads(&self) -> &Path {
        &self.downloads
    }
}
