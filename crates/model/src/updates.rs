//! "Check for updates" in Settings: what the chosen server's answers say about the launcher and
//! the game together.

use crate::i18n::Text;
use crate::launcher_update::{LauncherUpdateError, NewLauncher};
use crate::msg;
use crate::update::Readiness;

/// What was learnt about the game's content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameCheck {
    /// There is no game, or work is under way in its files.
    NotAsked,
    NoAnswer,
    Answered(Readiness),
}

/// The line under the button. `None` when a newer launcher is all there is: the About card says
/// so itself, with its download.
pub fn result(
    launcher: &Result<Option<NewLauncher>, LauncherUpdateError>,
    game: &GameCheck,
) -> Option<Text> {
    match (launcher, game) {
        (_, GameCheck::Answered(Readiness::Behind(_))) => Some(msg::updates_game()),
        (Ok(Some(_)), _) => None,
        (Err(_), _) | (_, GameCheck::NoAnswer) => Some(msg::updates_unreachable()),
        (_, GameCheck::Answered(Readiness::Current)) => Some(msg::updates_none()),
        (_, GameCheck::NotAsked | GameCheck::Answered(Readiness::Unknown)) => {
            Some(msg::updates_none_launcher())
        }
    }
}
