//! What the player chose: the game folder (and the build read there), the server, servers
//! added by address, what happens when the game starts, the theme, (off Windows) the program
//! that runs the game, the launch options, the download speed, and Dev Mode.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::atomic;
use crate::i18n::Text;
use crate::launch::FoundGame;
use crate::msg;
use crate::servers::CustomServer;
use crate::speed::DownloadLimit;

const BAD_SUFFIX: &str = ".bad";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// The OverField folder (the one holding `launcher.exe`).
    pub game_folder: Option<PathBuf>,
    /// The game build read in that folder when it was chosen; a server must serve it. The
    /// folder is read only when another one is chosen.
    pub game_version: Option<String>,
    /// The folder an install is under way in, until the game is whole there.
    pub install_folder: Option<PathBuf>,
    /// The chosen server's address, `host:port`.
    pub server: Option<String>,
    /// Servers the player added by address, in the order added, with how players log in there.
    pub custom_servers: Vec<CustomServer>,
    pub after_start: AfterStart,
    pub theme: Theme,
    /// Off Windows: what runs the game.
    pub runner: Runner,
    /// Steam-style launch options (see [`crate::launch_options`]), as the player typed them.
    pub launch_options: String,
    /// The most the launcher downloads, in KB a second; none: as fast as it comes.
    pub download_limit: Option<DownloadLimit>,
    /// Dev Mode: for testing against a server on this PC or a private network.
    pub dev_mode: bool,
    /// In Dev Mode, a local certificate authority (PEM) trusted for such servers. Kept only
    /// while Dev Mode is on: see [`Settings::set_dev_mode`].
    pub dev_ca: Option<PathBuf>,
}

impl Settings {
    /// The game to play was chosen, found or installed, and read: its folder and the build
    /// found there. An install under way elsewhere stays.
    pub fn set_game(&mut self, folder: PathBuf, found: FoundGame) {
        self.game_folder = Some(folder);
        self.game_version = Some(found.version);
    }

    /// The folder to go on installing in: the one kept, while an install is under way there.
    pub fn paused_install(&self) -> Option<&Path> {
        self.install_folder
            .as_deref()
            .filter(|f| launcher_core::install::under_way(f).is_some())
    }

    /// Turns Dev Mode on or off. Off, the local certificate is forgotten: it is never trusted
    /// again until Dev Mode is back on and it is chosen again.
    pub fn set_dev_mode(&mut self, on: bool) {
        self.dev_mode = on;
        if !on {
            self.dev_ca = None;
        }
    }

    /// The local certificate to trust now: the chosen one, in Dev Mode only (a file edited by
    /// hand to name one with Dev Mode off still trusts nothing).
    pub fn trusted_ca(&self) -> Option<&Path> {
        self.dev_ca.as_deref().filter(|_| self.dev_mode)
    }
}

/// What runs the game off Windows.
///
/// ```toml
/// [runner]
/// kind = "proton"              # or "automatic", "wine", "command"
/// name = "Proton-GE Latest"    # proton: the folder's name
/// # command = ["wine64"]      # command: the game's path is added at the end
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Runner {
    /// Proton-GE when it is installed, else another Proton, else Wine.
    #[default]
    Automatic,
    /// A Proton build, by its folder's name.
    Proton { name: String },
    /// The system's Wine.
    Wine,
    /// The player's own command line.
    Command { command: Vec<String> },
}

/// What the launcher window does once the game has started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AfterStart {
    #[default]
    Close,
    Minimise,
    KeepOpen,
}

impl AfterStart {
    pub const ALL: [AfterStart; 3] = [
        AfterStart::Close,
        AfterStart::Minimise,
        AfterStart::KeepOpen,
    ];

    pub fn text(self) -> Text {
        match self {
            AfterStart::Close => msg::after_start_close(),
            AfterStart::Minimise => msg::after_start_minimise(),
            AfterStart::KeepOpen => msg::after_start_keep_open(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    /// As the system's light or dark setting.
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];

    pub fn text(self) -> Text {
        match self {
            Theme::System => msg::theme_system(),
            Theme::Light => msg::theme_light(),
            Theme::Dark => msg::theme_dark(),
        }
    }

    /// Dark or not, given whether the system is set to dark.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Theme::System => system_dark,
            Theme::Light => false,
            Theme::Dark => true,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}: {message}", path.display())]
    Parse { path: PathBuf, message: String },
}

/// Settings as loaded, and where an unreadable file was moved to.
#[derive(Debug)]
pub struct Loaded {
    pub settings: Settings,
    /// The settings file did not read; it was moved here and defaults are used.
    pub moved_aside: Option<PathBuf>,
}

impl Settings {
    /// Reads the settings file; a missing file means the defaults.
    pub fn load(path: &Path) -> Result<Settings, SettingsError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(source) => {
                return Err(SettingsError::Io {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        toml::from_str(&text).map_err(|e| SettingsError::Parse {
            path: path.to_owned(),
            message: e.message().to_owned(),
        })
    }

    /// Like [`Settings::load`], but a file that does not parse is moved to `<file>.bad`, so the
    /// next save does not overwrite what the player had, and the defaults are used.
    pub fn load_or_recover(path: &Path) -> Result<Loaded, SettingsError> {
        match Settings::load(path) {
            Ok(settings) => Ok(Loaded {
                settings,
                moved_aside: None,
            }),
            Err(SettingsError::Parse { .. }) => {
                let mut bad = path.to_owned().into_os_string();
                bad.push(BAD_SUFFIX);
                let bad = PathBuf::from(bad);
                fs::rename(path, &bad).map_err(|source| SettingsError::Io {
                    path: path.to_owned(),
                    source,
                })?;
                Ok(Loaded {
                    settings: Settings::default(),
                    moved_aside: Some(bad),
                })
            }
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let text = toml::to_string(self).expect("settings always serialise");
        atomic::write(path, text.as_bytes()).map_err(|source| SettingsError::Io {
            path: path.to_owned(),
            source,
        })
    }
}

/// The player's settings at `path`, and a note for the player when they could not be used as
/// they were: no place to keep them, a file moved aside, or one that did not load.
pub fn load_noted(path: Option<&Path>) -> (Settings, Option<Text>) {
    let Some(path) = path else {
        return (Settings::default(), Some(msg::settings_no_place()));
    };
    match Settings::load_or_recover(path) {
        Ok(loaded) => {
            let note = loaded
                .moved_aside
                .map(|bad| msg::settings_moved_aside(bad.display().to_string()));
            (loaded.settings, note)
        }
        Err(e) => (
            Settings::default(),
            Some(msg::settings_not_loaded(e.to_string())),
        ),
    }
}
