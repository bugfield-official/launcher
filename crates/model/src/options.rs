//! The game options under the gear button that touch the game's files: checking them and which
//! server they are set up for, and putting the original files back. Each returns the line to
//! show.

use std::path::Path;

use launcher_core::{Address, Restored};

use crate::i18n::Text;
use crate::launch::{LaunchError, check_folder};
use crate::msg;
use crate::servers::ServerList;

/// A game option at work. One runs at a time: the others wait until its result shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Check,
    Restore,
    /// Copying the Steam game's settings (Settings page).
    Import,
}

impl Job {
    /// What shows while it works.
    pub fn text(self) -> Text {
        match self {
            Job::Check => msg::checking_files(),
            Job::Restore => msg::restoring(),
            Job::Import => msg::importing(),
        }
    }
}

/// Reads the game's files and says whether the launcher has set them up, and for which server:
/// its name in `servers`, else its address. Files the launcher has not set up still point
/// where the game shipped; Start sets them up.
pub fn check(folder: Option<&Path>, servers: &ServerList) -> Text {
    let state = check_folder(folder).and_then(|game| game.state().map_err(LaunchError::from));
    match state {
        Ok(state) if state.changed() => {
            let login = &state.client.login_server;
            let address = login.strip_prefix("http://").unwrap_or(login);
            let name = (address.parse::<Address>().ok())
                .and_then(|a| servers.find(&a))
                .and_then(|i| servers.get(i))
                .map(|s| s.name.as_str())
                .unwrap_or(address);
            msg::check_ok_ours(name)
        }
        Ok(_) => msg::check_ok(),
        Err(e) => e.text(),
    }
}

/// Puts back the game's original files, if the launcher changed them.
pub fn restore(folder: Option<&Path>) -> Text {
    let restored = check_folder(folder).and_then(|game| game.restore().map_err(LaunchError::from));
    match restored {
        Ok(Restored::Restored) => msg::restore_done(),
        Ok(Restored::NothingToRestore) => msg::restore_nothing(),
        Err(e) => e.text(),
    }
}
