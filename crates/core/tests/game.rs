//! A whole game folder: the client's server, the login SDK's address in the metadata and the
//! launcher's SDK login, changed together and put back together.

mod common;

use std::fs;
use std::path::Path;

use common::{
    APPSFLYER_LITERALS, FORCE_UPDATE_LITERAL, NEIGHBOURS, OFFICIAL_LOGIN, SDK_LITERAL, SDK_LOGIN,
    SHIPPED_LOGIN_EXE, game, literal_as_game_reads, metadata, metadata_with, official, scratch,
    write_game,
};
use launcher_core::{
    APPSFLYER_URLS, Address, Error, GameFolder, LOCK_FILE, LOGIN_EXE, METADATA, NOWHERE,
    OFFICIAL_FORCE_UPDATE_URL, OFFICIAL_SDK_URL, Pointed, Restored, SdkLogin, Setup,
};

const SHORT: &str = "play.bugfield.example:18881";
/// Longer than the SDK's shipped address, so its literal grows, yet the client's config still
/// holds it: twice (it is its own fallback), its host once more for the logs, and [`UPDATES`].
const LONG: &str = "long-host.bugfield.example:18881";
/// Where the server's dispatch says its update files are: another host.
const UPDATES: &str = "https://updates.bugfield.example/Resources";

fn setup(address: &str) -> Setup<'static> {
    Setup::for_address(
        &address.parse::<Address>().unwrap(),
        UPDATES,
        SdkLogin::Launcher(SDK_LOGIN),
    )
}

/// The metadata's size once set up for `address`: each literal longer than the shipped one
/// is added to the literal data, which grows in steps of 8 bytes.
fn metadata_len_for(address: &str) -> usize {
    let s = setup(address);
    let grown: usize = [
        (OFFICIAL_SDK_URL, &s.sdk_url),
        (OFFICIAL_FORCE_UPDATE_URL, &s.force_update_url),
    ]
    .iter()
    .filter(|(official, new)| new.len() > official.len())
    .map(|(_, new)| new.len())
    .sum();
    metadata().len() + grown.next_multiple_of(8)
}

fn literal(root: &Path, index: usize) -> String {
    literal_as_game_reads(&fs::read(root.join(METADATA)).unwrap(), index).unwrap()
}

/// Every file under the folder with its bytes, records included; the lock's file left out (it
/// is no part of the game, and the first action makes it).
fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path != root.join(LOCK_FILE) {
                let name = path.strip_prefix(root).unwrap().display().to_string();
                files.push((name, fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

fn sdk_as_game_reads(root: &Path) -> String {
    literal_as_game_reads(&fs::read(root.join(METADATA)).unwrap(), SDK_LITERAL).unwrap()
}

#[test]
fn a_folder_needs_the_metadata_and_the_login_window() {
    for file in [METADATA, LOGIN_EXE] {
        let (root, _) = game(&format!("needs-{}", file.len()), &official());
        fs::remove_file(root.join(file)).unwrap();
        match GameFolder::open(&root) {
            Err(Error::NotAClient { missing, .. }) => assert_eq!(missing, file),
            other => panic!("{file}: {:?}", other.map(|_| ())),
        }
    }
}

#[test]
fn a_shipped_game_is_unchanged() {
    let (root, _) = game("game-shipped", &official());
    let state = GameFolder::open(&root).unwrap().state().unwrap();
    assert_eq!(state.client.login_server, OFFICIAL_LOGIN);
    assert_eq!(state.sdk_url, OFFICIAL_SDK_URL);
    assert!(!state.login_replaced);
    assert!(!state.changed());
}

#[test]
fn the_sdk_and_the_reinstall_order_go_to_the_servers_dispatch() {
    let s = setup(SHORT);
    assert_eq!(s.sdk_url, "http://play.bugfield.example:18881");
    assert_eq!(s.client.login_server, s.sdk_url);
    assert_eq!(
        s.force_update_url,
        "http://play.bugfield.example:18881/Packages/ForceUpdateConfig.json"
    );
    assert_eq!(s.client.cdn_address.as_deref(), Some(UPDATES));
    assert_eq!(s.login, SdkLogin::Launcher(SDK_LOGIN));
}

#[test]
fn pointing_changes_all_three_and_keeps_each_original() {
    let (root, _) = game("game-point", &official());
    let folder = GameFolder::open(&root).unwrap();
    assert_eq!(folder.point_at(&setup(SHORT)).unwrap(), Pointed::Changed);

    let state = folder.state().unwrap();
    assert_eq!(
        state.client.login_server,
        "http://play.bugfield.example:18881"
    );
    assert!(state.client.patched);
    assert_eq!(state.sdk_url, "http://play.bugfield.example:18881");
    assert!(state.login_replaced);
    assert!(state.changed());
    assert_eq!(sdk_as_game_reads(&root), state.sdk_url);
    assert_eq!(fs::read(root.join(LOGIN_EXE)).unwrap(), SDK_LOGIN);
    for file in [METADATA, LOGIN_EXE] {
        let original = root.join(format!("{file}.bugfield-original"));
        assert!(original.is_file(), "{file}");
    }
    assert_eq!(
        fs::read(root.join(format!("{LOGIN_EXE}.bugfield-original"))).unwrap(),
        SHIPPED_LOGIN_EXE
    );
    assert_eq!(
        fs::read(root.join(format!("{METADATA}.bugfield-original"))).unwrap(),
        metadata()
    );
    let changed = fs::read(root.join(METADATA)).unwrap();
    for (i, neighbour) in [(0, NEIGHBOURS[0]), (2, NEIGHBOURS[1]), (3, NEIGHBOURS[2])] {
        assert_eq!(literal_as_game_reads(&changed, i).unwrap(), neighbour);
    }
    assert_eq!(
        literal(&root, FORCE_UPDATE_LITERAL),
        "http://play.bugfield.example:18881/Packages/ForceUpdateConfig.json"
    );
    for index in APPSFLYER_LITERALS {
        assert_eq!(literal(&root, index), NOWHERE, "AppsFlyer literal {index}");
    }
    assert_eq!(
        state.client.fallback_login_server,
        state.client.login_server
    );
    assert_eq!(state.client.cdn_address, UPDATES);
    assert_eq!(state.client.fallback_cdn_address, "");
}

#[test]
fn appsflyer_and_the_reinstall_order_are_changed_wherever_they_are() {
    let literals = [
        APPSFLYER_URLS[1],
        OFFICIAL_SDK_URL,
        APPSFLYER_URLS[1],
        OFFICIAL_FORCE_UPDATE_URL,
        OFFICIAL_FORCE_UPDATE_URL,
        "kept",
    ];
    let (root, _) = game("game-everywhere", &official());
    fs::write(root.join(METADATA), metadata_with(31, &literals)).unwrap();
    let folder = GameFolder::open(&root).unwrap();
    folder.point_at(&setup(SHORT)).unwrap();
    let force = "http://play.bugfield.example:18881/Packages/ForceUpdateConfig.json";
    let read: Vec<String> = (0..literals.len()).map(|i| literal(&root, i)).collect();
    assert_eq!(
        read,
        [
            NOWHERE,
            "http://play.bugfield.example:18881",
            NOWHERE,
            force,
            force,
            "kept"
        ]
    );
}

#[test]
fn a_game_without_appsflyer_or_the_reinstall_order_needs_only_the_sdk() {
    let (root, _) = game("game-sdk-only", &official());
    fs::write(
        root.join(METADATA),
        metadata_with(31, &["a", OFFICIAL_SDK_URL]),
    )
    .unwrap();
    let folder = GameFolder::open(&root).unwrap();
    assert_eq!(folder.point_at(&setup(SHORT)).unwrap(), Pointed::Changed);
    assert_eq!(literal(&root, 0), "a");
    assert_eq!(literal(&root, 1), "http://play.bugfield.example:18881");
}

#[test]
fn pointing_again_at_the_same_server_writes_nothing() {
    let (root, _) = game("game-again", &official());
    let folder = GameFolder::open(&root).unwrap();
    folder.point_at(&setup(SHORT)).unwrap();
    let before = snapshot(&root);
    assert_eq!(folder.point_at(&setup(SHORT)).unwrap(), Pointed::Unchanged);
    assert_eq!(snapshot(&root), before);
}

#[test]
fn changes_are_made_from_the_original_so_they_never_pile_up() {
    let (root, _) = game("game-pile", &official());
    let folder = GameFolder::open(&root).unwrap();
    let size = || fs::metadata(root.join(METADATA)).unwrap().len() as usize;
    folder.point_at(&setup(LONG)).unwrap();
    assert_eq!(sdk_as_game_reads(&root), format!("http://{LONG}"));
    assert!(metadata_len_for(LONG) > metadata().len());
    assert_eq!(size(), metadata_len_for(LONG));
    folder.point_at(&setup(LONG)).unwrap();
    folder.point_at(&setup("10.0.0.5:7000")).unwrap();
    assert_eq!(sdk_as_game_reads(&root), "http://10.0.0.5:7000");
    assert_eq!(metadata_len_for("10.0.0.5:7000"), metadata().len());
    assert_eq!(size(), metadata().len(), "everything fits where it was");
    folder.point_at(&setup(LONG)).unwrap();
    assert_eq!(size(), metadata_len_for(LONG));
}

#[test]
fn restoring_puts_every_file_back() {
    let (root, _) = game("game-restore", &official());
    let before = snapshot(&root);
    let folder = GameFolder::open(&root).unwrap();
    folder.point_at(&setup(LONG)).unwrap();
    folder.point_at(&setup(SHORT)).unwrap();
    assert_eq!(folder.restore().unwrap(), Restored::Restored);
    assert_eq!(snapshot(&root), before, "byte for byte, records gone");
    assert!(!folder.state().unwrap().changed());
    assert_eq!(folder.restore().unwrap(), Restored::NothingToRestore);
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_dispatch_too_long_for_the_client_changes_no_file() {
    // The metadata and the SDK login would take it; the client's config cannot, and that is
    // found before anything is written.
    let (root, _) = game("game-too-long", &official());
    let before = snapshot(&root);
    let folder = GameFolder::open(&root).unwrap();
    let too_long = format!("{}.bugfield.example.net:18881", "a".repeat(30));
    assert!(matches!(
        folder.point_at(&setup(&too_long)),
        Err(Error::AddressesTooLong { .. })
    ));
    assert_eq!(snapshot(&root), before);
    // Also after an earlier server: that one stays, whole.
    folder.point_at(&setup(SHORT)).unwrap();
    let pointed = snapshot(&root);
    assert!(folder.point_at(&setup(&too_long)).is_err());
    assert_eq!(snapshot(&root), pointed);
}

#[test]
fn a_bad_sdk_address_or_sdk_login_changes_nothing() {
    let (root, _) = game("game-refuse", &official());
    let before = snapshot(&root);
    let folder = GameFolder::open(&root).unwrap();
    for url in [
        "",
        "ftp://x",
        "http://",
        "http://host/path",
        "http://bad host",
        "http://ünicode",
        "play.example:1",
    ] {
        let bad = Setup {
            sdk_url: url.into(),
            ..setup(SHORT)
        };
        assert!(
            matches!(folder.point_at(&bad), Err(Error::BadUrl(_))),
            "{url:?}"
        );
    }
    // The reinstall order and the update files have paths, but are web addresses all the same.
    for url in [
        "",
        "ftp://x/y",
        "http://",
        "http:///path",
        "http://bad host/x",
    ] {
        let bad_order = Setup {
            force_update_url: url.into(),
            ..setup(SHORT)
        };
        let mut bad_updates = setup(SHORT);
        bad_updates.client.cdn_address = Some(url.into());
        for bad in [bad_order, bad_updates] {
            assert!(
                matches!(folder.point_at(&bad), Err(Error::BadUrl(_))),
                "{url:?}"
            );
        }
    }
    let big = vec![b'M'; 17 * 1024 * 1024];
    for exe in [&b""[..], b"not a program", b"ZM", &big[..]] {
        let bad = Setup {
            login: SdkLogin::Launcher(exe),
            ..setup(SHORT)
        };
        assert!(matches!(folder.point_at(&bad), Err(Error::BadLoginExe)));
    }
    assert_eq!(snapshot(&root), before);
}

#[test]
fn metadata_without_exactly_one_sdk_address_changes_nothing() {
    for (name, literals) in [
        ("none", vec!["a", "b"]),
        ("two", vec![OFFICIAL_SDK_URL, "b", OFFICIAL_SDK_URL]),
    ] {
        let (root, _) = game(&format!("game-sdk-{name}"), &official());
        fs::write(root.join(METADATA), metadata_with(31, &literals)).unwrap();
        let before = snapshot(&root);
        let folder = GameFolder::open(&root).unwrap();
        let expected = literals.iter().filter(|l| **l == OFFICIAL_SDK_URL).count();
        match folder.point_at(&setup(SHORT)) {
            Err(Error::SdkUrlNotFound(n)) => assert_eq!(n, expected, "{name}"),
            other => panic!("{name}: {other:?}"),
        }
        assert_eq!(
            snapshot(&root),
            before,
            "{name}: the dispatch is unchanged too"
        );
        assert!(matches!(folder.state(), Err(Error::SdkUrlNotFound(_))));
    }
}

#[test]
fn a_game_update_in_between_counts_as_the_new_original() {
    let (root, _) = game("game-update", &official());
    let folder = GameFolder::open(&root).unwrap();
    folder.point_at(&setup(SHORT)).unwrap();
    // The update brings a new login window and new metadata.
    let updated_exe = b"MZ an updated login window".to_vec();
    let updated_metadata = metadata_with(31, &[OFFICIAL_SDK_URL, "new"]);
    fs::write(root.join(LOGIN_EXE), &updated_exe).unwrap();
    fs::write(root.join(METADATA), &updated_metadata).unwrap();
    let state = folder.state().unwrap();
    assert!(!state.login_replaced);
    assert_eq!(state.sdk_url, OFFICIAL_SDK_URL);

    folder.point_at(&setup(SHORT)).unwrap();
    assert_eq!(
        literal_as_game_reads(&fs::read(root.join(METADATA)).unwrap(), 0).unwrap(),
        "http://play.bugfield.example:18881"
    );
    folder.restore().unwrap();
    assert_eq!(fs::read(root.join(LOGIN_EXE)).unwrap(), updated_exe);
    assert_eq!(fs::read(root.join(METADATA)).unwrap(), updated_metadata);
}

#[test]
fn a_damaged_saved_original_is_not_written_back() {
    let (root, _) = game("game-damaged", &official());
    let folder = GameFolder::open(&root).unwrap();
    folder.point_at(&setup(SHORT)).unwrap();
    let saved = root.join(format!("{METADATA}.bugfield-original"));
    fs::write(&saved, metadata_with(31, &["no address here"])).unwrap();
    let changed = fs::read(root.join(METADATA)).unwrap();
    assert!(matches!(folder.restore(), Err(Error::Verify(_))));
    assert_eq!(fs::read(root.join(METADATA)).unwrap(), changed);
}

#[test]
fn the_sdk_login_already_in_place_is_left_alone() {
    let root = scratch("game-sdk-login-present");
    write_game(&root, &common::bundle_of(&official())).unwrap();
    fs::write(root.join(LOGIN_EXE), SDK_LOGIN).unwrap();
    let folder = GameFolder::open(&root).unwrap();
    folder.point_at(&setup(SHORT)).unwrap();
    assert!(
        !root.join(format!("{LOGIN_EXE}.bugfield-original")).exists(),
        "no change, so no backup"
    );
}

fn game_login(address: &str) -> Setup<'static> {
    Setup::for_address(
        &address.parse::<Address>().unwrap(),
        UPDATES,
        SdkLogin::Game,
    )
}

#[test]
fn with_the_games_own_login_the_sdk_keeps_its_address() {
    let s = game_login(SHORT);
    assert_eq!(s.sdk_url, OFFICIAL_SDK_URL);
    assert_eq!(s.client.login_server, "http://play.bugfield.example:18881");
    assert_eq!(
        s.force_update_url,
        "http://play.bugfield.example:18881/Packages/ForceUpdateConfig.json"
    );
    assert_eq!(s.client.cdn_address.as_deref(), Some(UPDATES));
    assert_eq!(s.login, SdkLogin::Game);
}

#[test]
fn the_games_own_login_leaves_its_login_window_and_sdk_address() {
    let (root, _) = game("game-own-login", &official());
    let folder = GameFolder::open(&root).unwrap();
    assert_eq!(
        folder.point_at(&game_login(SHORT)).unwrap(),
        Pointed::Changed
    );

    let state = folder.state().unwrap();
    assert_eq!(
        state.client.login_server,
        "http://play.bugfield.example:18881"
    );
    assert!(state.client.patched);
    assert_eq!(state.sdk_url, OFFICIAL_SDK_URL);
    assert_eq!(sdk_as_game_reads(&root), OFFICIAL_SDK_URL);
    assert!(!state.login_replaced);
    assert!(state.changed(), "the dispatch is the server's");
    assert_eq!(fs::read(root.join(LOGIN_EXE)).unwrap(), SHIPPED_LOGIN_EXE);
    assert!(
        !root.join(format!("{LOGIN_EXE}.bugfield-original")).exists(),
        "the login window untouched"
    );
    assert_eq!(
        literal(&root, FORCE_UPDATE_LITERAL),
        "http://play.bugfield.example:18881/Packages/ForceUpdateConfig.json"
    );
    for index in APPSFLYER_LITERALS {
        assert_eq!(literal(&root, index), NOWHERE);
    }

    let pointed = snapshot(&root);
    assert_eq!(
        folder.point_at(&game_login(SHORT)).unwrap(),
        Pointed::Unchanged
    );
    assert_eq!(snapshot(&root), pointed, "again: nothing written");
    assert_eq!(folder.restore().unwrap(), Restored::Restored);
    assert!(!folder.state().unwrap().changed());
}

#[test]
fn moving_between_the_launchers_login_and_the_games_own_swaps_the_login_window() {
    let (root, _) = game("game-login-swap", &official());
    let shipped = snapshot(&root);
    let folder = GameFolder::open(&root).unwrap();
    folder.point_at(&setup(SHORT)).unwrap();
    assert_eq!(fs::read(root.join(LOGIN_EXE)).unwrap(), SDK_LOGIN);

    // To a server with the game's own login: its window and SDK address come back.
    assert_eq!(
        folder.point_at(&game_login(LONG)).unwrap(),
        Pointed::Changed
    );
    let state = folder.state().unwrap();
    assert!(!state.login_replaced);
    assert_eq!(state.sdk_url, OFFICIAL_SDK_URL);
    assert_eq!(fs::read(root.join(LOGIN_EXE)).unwrap(), SHIPPED_LOGIN_EXE);
    assert!(!root.join(format!("{LOGIN_EXE}.bugfield-original")).exists());
    assert_eq!(
        state.client.login_server,
        "http://long-host.bugfield.example:18881"
    );

    // And back to the launcher's.
    assert_eq!(folder.point_at(&setup(SHORT)).unwrap(), Pointed::Changed);
    let state = folder.state().unwrap();
    assert!(state.login_replaced);
    assert_eq!(state.sdk_url, "http://play.bugfield.example:18881");
    folder.restore().unwrap();
    assert_eq!(snapshot(&root), shipped, "restored as shipped");
}

#[test]
fn the_games_own_login_keeps_a_login_window_its_update_brought() {
    let (root, _) = game("game-own-updated", &official());
    let folder = GameFolder::open(&root).unwrap();
    folder.point_at(&setup(SHORT)).unwrap();
    // The server's update brings its own login window over the launcher's.
    let updated = b"MZ the server's own login window".to_vec();
    fs::write(root.join(LOGIN_EXE), &updated).unwrap();
    folder.point_at(&game_login(SHORT)).unwrap();
    assert_eq!(fs::read(root.join(LOGIN_EXE)).unwrap(), updated);
    assert!(!folder.state().unwrap().login_replaced);
}
