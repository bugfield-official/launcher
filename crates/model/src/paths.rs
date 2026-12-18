//! Where the launcher keeps the player's settings and its own data, and where Steam keeps Proton.

use std::ffi::OsString;
use std::path::PathBuf;

const FOLDER: &str = "Bugfield";
const UNIX_FOLDER: &str = "bugfield";
const SETTINGS_FILE: &str = "launcher.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Unix,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Unix
        }
    }
}

/// The player's settings file: `%APPDATA%\Bugfield\launcher.toml` on Windows,
/// `$XDG_CONFIG_HOME/bugfield/launcher.toml` (or `~/.config/...`) elsewhere. `None` when the
/// environment names no such place.
pub fn settings_file(
    platform: Platform,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let folder = match platform {
        Platform::Windows => set("APPDATA")?.join(FOLDER),
        Platform::Unix => match set("XDG_CONFIG_HOME").filter(|p| p.is_absolute()) {
            Some(config) => config.join(UNIX_FOLDER),
            None => set("HOME")?.join(".config").join(UNIX_FOLDER),
        },
    };
    Some(folder.join(SETTINGS_FILE))
}

/// [`settings_file`] for this process's platform and environment.
pub fn default_settings_file() -> Option<PathBuf> {
    settings_file(Platform::current(), |name| std::env::var_os(name))
}

/// The launcher's data folder (the game's Windows folders under Proton or Wine):
/// `%LOCALAPPDATA%\Bugfield` on Windows, `$XDG_DATA_HOME/bugfield` (or `~/.local/share/...`)
/// elsewhere. `None` when the environment names no such place.
pub fn data_folder(platform: Platform, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    Some(match platform {
        Platform::Windows => set("LOCALAPPDATA")?.join(FOLDER),
        Platform::Unix => match set("XDG_DATA_HOME").filter(|p| p.is_absolute()) {
            Some(data) => data.join(UNIX_FOLDER),
            None => set("HOME")?.join(".local/share").join(UNIX_FOLDER),
        },
    })
}

/// [`data_folder`] for this process's platform and environment.
pub fn default_data_folder() -> Option<PathBuf> {
    data_folder(Platform::current(), |name| std::env::var_os(name))
}

/// The launcher's log, in [`data_folder`]: the folder the launcher is installed in may not
/// be writable. The last run's log is kept beside it as [`PREVIOUS_LOG_FILE`].
pub const LOG_FILE: &str = "launcher.log";
pub const PREVIOUS_LOG_FILE: &str = "launcher-prev.log";

/// [`LOG_FILE`] in [`data_folder`].
pub fn log_file(platform: Platform, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    Some(data_folder(platform, var)?.join(LOG_FILE))
}

/// [`log_file`] for this process's platform and environment.
pub fn default_log_file() -> Option<PathBuf> {
    log_file(Platform::current(), |name| std::env::var_os(name))
}

/// This user's Steam roots, for this process's environment: on Windows the registry's and
/// Program Files' ([`crate::steam::windows_steam_roots`]), elsewhere normal and Flatpak Steam
/// under the home folder.
pub fn default_steam_roots() -> Vec<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        return crate::steam::windows_steam_roots(
            steam_registry().as_deref(),
            var("ProgramFiles(x86)").as_deref(),
            var("ProgramFiles").as_deref(),
        );
    }
    let Some(home) = var("HOME") else {
        return Vec::new();
    };
    crate::proton::steam_roots(&home, var("XDG_DATA_HOME").as_deref())
}

/// What `reg query` prints for Steam's own folder (Windows), without a console window.
#[cfg(windows)]
fn steam_registry() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(not(windows))]
fn steam_registry() -> Option<String> {
    None
}

/// The game as this user's Steam installed it ([`crate::steam::installed_game`]).
pub fn installed_steam_game() -> Option<PathBuf> {
    crate::steam::installed_game(&default_steam_roots())
}

/// The Proton builds installed for this user's Steam.
pub fn installed_protons() -> Vec<crate::proton::Proton> {
    crate::proton::find(&default_steam_roots())
}
