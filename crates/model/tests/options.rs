mod common;

use std::fs;

use common::{SDK_LOGIN, UPDATES, english, game, scratch};
use launcher_core::{GameFolder, LOGIN_EXE, METADATA, SdkLogin};
use launcher_model::launch::prepare;
use launcher_model::msg;
use launcher_model::options::{Job, check, restore};
use launcher_model::servers::{Server, ServerList, ServerLogin};

const GAME_FILES: [&str; 3] = ["launcher_Data/data.unity3d", METADATA, LOGIN_EXE];

/// The player's list: "Friends" at play.example.net:9000, and nothing else.
fn servers() -> ServerList {
    let friends = Server {
        name: "Friends".into(),
        region: "Global".into(),
        address: "play.example.net:9000".parse().unwrap(),
        custom: false,
        login: ServerLogin::Bugfield,
    };
    ServerList::new(vec![friends], &[])
}

fn read_all(root: &std::path::Path) -> Vec<Vec<u8>> {
    GAME_FILES
        .iter()
        .map(|f| fs::read(root.join(f)).unwrap())
        .collect()
}

/// Files the launcher has not set up yet: original, and Start will set them up (the address
/// the game shipped with is not shown).
#[test]
fn check_says_start_sets_up_a_game_not_set_up_yet() {
    let root = game("options-check");
    assert_eq!(check(Some(&root), &servers()), msg::check_ok());
    assert_eq!(
        english(&check(Some(&root), &servers())),
        "Game files are original. Start sets them up for the server you choose."
    );
}

/// Files the launcher set up: the server by its name in the list.
#[test]
fn check_names_the_server_the_game_is_set_up_for() {
    let root = game("options-check-ours");
    prepare(
        Some(&root),
        &"play.example.net:9000".parse().unwrap(),
        UPDATES,
        SdkLogin::Launcher(SDK_LOGIN),
    )
    .unwrap();
    assert_eq!(
        check(Some(&root), &servers()),
        msg::check_ok_ours("Friends")
    );
    assert_eq!(
        english(&check(Some(&root), &servers())),
        "Game files are set up for Friends."
    );
}

/// A server no longer in the list is named by its address.
#[test]
fn check_names_a_server_not_in_the_list_by_its_address() {
    let root = game("options-check-unlisted");
    prepare(
        Some(&root),
        &"other.example.net:18881".parse().unwrap(),
        UPDATES,
        SdkLogin::Launcher(SDK_LOGIN),
    )
    .unwrap();
    assert_eq!(
        check(Some(&root), &servers()),
        msg::check_ok_ours("other.example.net:18881")
    );
}

#[test]
fn check_changes_nothing() {
    let root = game("options-check-readonly");
    let before = read_all(&root);
    let entries = fs::read_dir(root.join("launcher_Data")).unwrap().count();
    check(Some(&root), &servers());
    assert_eq!(read_all(&root), before);
    assert_eq!(
        fs::read_dir(root.join("launcher_Data")).unwrap().count(),
        entries
    );
}

#[test]
fn check_explains_what_is_wrong() {
    assert_eq!(check(None, &servers()), msg::error_no_game_folder());
    let empty = scratch("options-check-empty");
    assert_eq!(
        check(Some(&empty), &servers()),
        msg::error_not_a_game(empty.display().to_string(), "launcher.exe")
    );
    let root = game("options-check-broken");
    fs::write(root.join("launcher_Data/data.unity3d"), b"junk").unwrap();
    assert_eq!(
        check(Some(&root), &servers()).id(),
        msg::error_game_files("").id()
    );
    let root = game("options-check-no-metadata");
    fs::remove_file(root.join(METADATA)).unwrap();
    assert_eq!(
        check(Some(&root), &servers()),
        msg::error_not_a_game(root.display().to_string(), METADATA)
    );
}

#[test]
fn restore_puts_every_original_back() {
    let root = game("options-restore");
    let original = read_all(&root);
    prepare(
        Some(&root),
        &"play.example.net".parse().unwrap(),
        UPDATES,
        SdkLogin::Launcher(SDK_LOGIN),
    )
    .unwrap();
    assert_ne!(read_all(&root), original);
    assert_eq!(restore(Some(&root)), msg::restore_done());
    assert_eq!(read_all(&root), original);
    assert!(!GameFolder::open(&root).unwrap().state().unwrap().changed());
    // A second restore finds nothing to do.
    assert_eq!(restore(Some(&root)), msg::restore_nothing());
}

#[test]
fn restore_leaves_files_the_launcher_did_not_write() {
    let root = game("options-restore-untouched");
    let before = read_all(&root);
    assert_eq!(restore(Some(&root)), msg::restore_nothing());
    assert_eq!(read_all(&root), before);
}

#[test]
fn restore_explains_what_is_wrong() {
    assert_eq!(restore(None), msg::error_no_game_folder());
    let empty = scratch("options-restore-empty");
    assert_eq!(
        restore(Some(&empty)),
        msg::error_not_a_game(empty.display().to_string(), "launcher.exe")
    );
}

#[test]
fn each_option_at_work_says_so() {
    assert_eq!(english(&Job::Check.text()), "Checking the game files…");
    assert_eq!(
        english(&Job::Restore.text()),
        "Putting the original game files back…"
    );
    assert_eq!(
        english(&Job::Import.text()),
        "Copying the Steam game's settings…"
    );
}
