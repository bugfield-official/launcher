//! What "Check for updates" says.

mod common;

use common::english;
use launcher_model::launcher_update::{LauncherUpdateError, NewLauncher};
use launcher_model::msg;
use launcher_model::update::Readiness;
use launcher_model::updates::{GameCheck, result};

type Launcher = Result<Option<NewLauncher>, LauncherUpdateError>;

fn newer() -> Launcher {
    Ok(Some(NewLauncher {
        version: "1.1.0".into(),
        file: "l.AppImage".into(),
        url: "https://updates.example.net/Apps/linux/l.AppImage".into(),
        size: 1,
        sha256: String::new(),
    }))
}

fn silent() -> Launcher {
    Err(LauncherUpdateError::Unreachable("refused".into()))
}

#[test]
fn every_pair_of_answers_has_its_line() {
    let current = GameCheck::Answered(Readiness::Current);
    let behind = GameCheck::Answered(Readiness::Behind("2026-12-19-12-00-00".into()));
    let unnamed = GameCheck::Answered(Readiness::Unknown);
    let game = Some(msg::updates_game());
    let unreachable = Some(msg::updates_unreachable());
    let launcher_only = Some(msg::updates_none_launcher());
    for (launcher, check, line) in [
        (Ok(None), &current, Some(msg::updates_none())),
        (Ok(None), &behind, game.clone()),
        (Ok(None), &unnamed, launcher_only.clone()),
        (Ok(None), &GameCheck::NotAsked, launcher_only),
        (Ok(None), &GameCheck::NoAnswer, unreachable.clone()),
        // The card names a newer launcher itself.
        (newer(), &current, None),
        (newer(), &behind, game.clone()),
        (newer(), &unnamed, None),
        (newer(), &GameCheck::NotAsked, None),
        (newer(), &GameCheck::NoAnswer, None),
        // Nothing is called up to date that was not asked about.
        (silent(), &current, unreachable.clone()),
        (silent(), &behind, game),
        (silent(), &unnamed, unreachable.clone()),
        (silent(), &GameCheck::NotAsked, unreachable.clone()),
        (silent(), &GameCheck::NoAnswer, unreachable),
    ] {
        assert_eq!(result(&launcher, check), line, "{launcher:?}, {check:?}");
    }
}

#[test]
fn the_texts() {
    assert_eq!(english(&msg::check_updates()), "Check for updates");
    assert_eq!(english(&msg::updates_none()), "Everything is up to date.");
    assert_eq!(
        english(&msg::updates_none_launcher()),
        "The launcher is up to date."
    );
    assert_eq!(
        english(&msg::updates_game()),
        "New game files are out. Get them on the Home page."
    );
    assert_eq!(
        english(&msg::updates_unreachable()),
        "The server did not answer. Try again later."
    );
}
