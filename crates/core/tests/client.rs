//! A game folder: reading which server the client asks for, pointing it at another, putting
//! the original back, and what happens when the game updates in between.

mod common;

use std::fs;

use common::{
    CONFIG_PATH_ID, OFFICIAL_CDN, OFFICIAL_LOGIN, PROGRAM_VERSION, Raw, SHIPPED_PRODUCT,
    bundle_with, game, game_with, listing, official, scratch,
};
use launcher_core::{
    Address, Client, Error, InitConfig, LOCK_FILE, LOG_PORT, LONGEST_ADDRESS, LogServer,
    PRODUCT_NAME, Pointed, Restored, State, Target,
};

const DATA: &str = "launcher_Data/data.unity3d";
const ORIGINAL: &str = "data.unity3d.bugfield-original";
const PATCHED: &str = "data.unity3d.bugfield-patched";
const BASE: [&str; 4] = ["Plugins", "data.unity3d", "il2cpp_data", "other.txt"];

fn target(login: &str) -> Target {
    Target {
        login_server: login.into(),
        cdn_address: None,
        log_server: None,
        product_name: None,
    }
}

fn with_cdn(login: &str, cdn: &str) -> Target {
    Target {
        cdn_address: Some(cdn.into()),
        ..target(login)
    }
}

fn official_log() -> LogServer {
    LogServer {
        host: "14.103.224.57".into(),
        port: LOG_PORT,
    }
}

fn files(extra: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = BASE.iter().chain(extra).map(|s| s.to_string()).collect();
    names.sort();
    names
}

const PLAY: &str = "http://play.bugfield.example:18881";
const OTHER: &str = "http://10.0.0.5:7000";
/// Where a server's dispatch says its update files are: another host.
const UPDATES: &str = "https://updates.example/Resources";

// ---------------------------------------------------------------- opening and reading

#[test]
fn a_folder_without_the_data_file_is_not_a_client() {
    let empty = scratch("not-a-client");
    assert!(matches!(
        Client::open(&empty),
        Err(Error::NotAClient { .. })
    ));
    assert!(matches!(
        Client::open(empty.join("missing")),
        Err(Error::NotAClient { .. })
    ));
    fs::create_dir_all(empty.join(DATA)).unwrap();
    assert!(
        matches!(Client::open(&empty), Err(Error::NotAClient { .. })),
        "a folder named data.unity3d"
    );
}

#[test]
fn a_shipped_client_asks_for_the_official_server() {
    let (root, _) = game("shipped", &official());
    let client = Client::open(&root).unwrap();
    assert_eq!(client.data_path(), root.join(DATA));
    assert_eq!(
        client.state().unwrap(),
        State {
            login_server: OFFICIAL_LOGIN.into(),
            fallback_login_server: String::new(),
            cdn_address: OFFICIAL_CDN.into(),
            fallback_cdn_address: String::new(),
            log_server: official_log(),
            product_name: SHIPPED_PRODUCT.into(),
            program_version: PROGRAM_VERSION.into(),
            patched: false
        }
    );
}

#[test]
fn a_bundle_without_the_config() {
    let (root, _) = game_with("no-config", bundle_with(&[]));
    let client = Client::open(&root).unwrap();
    assert!(matches!(client.state(), Err(Error::ConfigNotFound)));
    assert!(matches!(
        client.point_at(&target(PLAY)),
        Err(Error::ConfigNotFound)
    ));
    assert_eq!(listing(&root), files(&[]), "nothing written");
}

#[test]
fn a_config_shaped_object_with_another_name_is_not_it() {
    let mut other = official();
    other.name = "SomethingElse".into();
    let (root, _) = game_with(
        "other-name",
        bundle_with(&[(CONFIG_PATH_ID, Raw::config(&other))]),
    );
    assert!(matches!(
        Client::open(&root).unwrap().state(),
        Err(Error::ConfigNotFound)
    ));
}

#[test]
fn two_configs_are_ambiguous() {
    let config = Raw::config(&official());
    let (root, _) = game_with(
        "two-configs",
        bundle_with(&[(CONFIG_PATH_ID, config.clone()), (77, config)]),
    );
    let client = Client::open(&root).unwrap();
    assert!(matches!(client.state(), Err(Error::ConfigAmbiguous(2))));
    assert!(matches!(
        client.point_at(&target(PLAY)),
        Err(Error::ConfigAmbiguous(2))
    ));
    assert_eq!(listing(&root), files(&[]));
}

#[test]
fn a_damaged_data_file() {
    let (root, mut bytes) = game("damaged", &official());
    bytes.truncate(bytes.len() / 2);
    fs::write(root.join(DATA), &bytes).unwrap();
    let client = Client::open(&root).unwrap();
    assert!(matches!(client.state(), Err(Error::Unity(_))));
    assert!(matches!(
        client.point_at(&target(PLAY)),
        Err(Error::Unity(_))
    ));
    assert_eq!(fs::read(root.join(DATA)).unwrap(), bytes, "left as it was");
}

// ---------------------------------------------------------------- pointing

#[test]
fn pointing_at_a_server() {
    let (root, original) = game("point", &official());
    let client = Client::open(&root).unwrap();
    assert_eq!(client.point_at(&target(PLAY)).unwrap(), Pointed::Changed);
    assert_eq!(
        client.state().unwrap(),
        State {
            login_server: PLAY.into(),
            fallback_login_server: PLAY.into(),
            cdn_address: OFFICIAL_CDN.into(),
            fallback_cdn_address: String::new(),
            log_server: official_log(),
            product_name: SHIPPED_PRODUCT.into(),
            program_version: PROGRAM_VERSION.into(),
            patched: true
        },
        "the CDN, log server and name stay when none is given"
    );
    assert_eq!(
        fs::read(root.join("launcher_Data").join(ORIGINAL)).unwrap(),
        original,
        "the original is kept"
    );
    let recorded = fs::read_to_string(root.join("launcher_Data").join(PATCHED)).unwrap();
    assert_eq!(recorded.len(), 64, "a SHA-256 in hex");
    assert!(recorded.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        listing(&root),
        files(&[ORIGINAL, PATCHED]),
        "no temporary files left"
    );
    assert_eq!(
        fs::read(root.join("launcher_Data/other.txt")).unwrap(),
        b"left alone"
    );
}

#[test]
fn pointing_with_a_cdn() {
    let (root, _) = game("point-cdn", &official());
    let client = Client::open(&root).unwrap();
    client
        .point_at(&with_cdn(PLAY, "https://updates.example/Resources"))
        .unwrap();
    let state = client.state().unwrap();
    assert_eq!(
        (state.login_server.as_str(), state.cdn_address.as_str()),
        (PLAY, "https://updates.example/Resources")
    );
}

#[test]
fn a_target_for_an_address_sends_logs_to_its_host() {
    let address: Address = "play.bugfield.example:7000".parse().unwrap();
    assert_eq!(
        Target::for_address(&address, UPDATES),
        Target {
            login_server: "http://play.bugfield.example:7000".into(),
            cdn_address: Some(UPDATES.into()),
            log_server: Some(LogServer {
                host: "play.bugfield.example".into(),
                port: LOG_PORT
            }),
            product_name: Some(PRODUCT_NAME.into()),
        }
    );
}

#[test]
fn pointing_at_an_address_moves_the_logs_and_updates_too() {
    let (root, original) = game("point-logs", &official());
    let client = Client::open(&root).unwrap();
    let address: Address = "10.0.0.5".parse().unwrap();
    client
        .point_at(&Target::for_address(&address, UPDATES))
        .unwrap();
    assert_eq!(
        client.state().unwrap(),
        State {
            login_server: "http://10.0.0.5:18881".into(),
            fallback_login_server: "http://10.0.0.5:18881".into(),
            cdn_address: UPDATES.into(),
            fallback_cdn_address: String::new(),
            log_server: LogServer {
                host: "10.0.0.5".into(),
                port: LOG_PORT
            },
            product_name: PRODUCT_NAME.into(),
            program_version: PROGRAM_VERSION.into(),
            patched: true
        }
    );
    client.restore().unwrap();
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    let restored = client.state().unwrap();
    assert_eq!(restored.log_server, official_log());
    assert_eq!(restored.product_name, SHIPPED_PRODUCT);
}

#[test]
fn a_log_server_change_alone_is_a_change() {
    let (root, _) = game("logs-only", &official());
    let client = Client::open(&root).unwrap();
    let mut logs_only = target(OFFICIAL_LOGIN);
    logs_only.log_server = Some(LogServer {
        host: "logs.example".into(),
        port: 9,
    });
    assert_eq!(client.point_at(&logs_only).unwrap(), Pointed::Changed);
    let state = client.state().unwrap();
    assert_eq!(state.login_server, OFFICIAL_LOGIN);
    assert_eq!(
        (state.log_server.host.as_str(), state.log_server.port),
        ("logs.example", 9)
    );
    assert_eq!(client.point_at(&logs_only).unwrap(), Pointed::Unchanged);
}

#[test]
fn only_the_release_addresses_change() {
    let (root, _) = game("only-release", &official());
    let client = Client::open(&root).unwrap();
    client
        .point_at(&with_cdn(PLAY, "https://u.example/Resources"))
        .unwrap();
    let bundle = unity::Bundle::parse(fs::read(root.join(DATA)).unwrap()).unwrap();
    let raw = Raw::config(&official());
    let node = bundle.node("resources.assets").unwrap().clone();
    let start = bundle.read_node(&node, 0, 48).unwrap();
    let table = unity::SerializedFile::parse(
        &bundle
            .read_node(&node, 0, unity::SerializedFile::header_len(&start).unwrap())
            .unwrap(),
    )
    .unwrap();
    let object = table.object(CONFIG_PATH_ID).unwrap();
    assert_eq!(object.size as usize, raw.len(), "the object keeps its size");
    let now =
        InitConfig::decode(&bundle.read_node(&node, object.offset, raw.len()).unwrap()).unwrap();
    let mut want = official().release;
    want.login_server = PLAY.into();
    want.fallback_login_server = PLAY.into();
    want.cdn_address = "https://u.example/Resources".into();
    assert_eq!(now.release, want);
    assert_eq!((now.name, now.script), (official().name, official().script));
}

#[test]
fn the_fallback_dispatch_is_always_the_dispatch() {
    // With no fallback the client asks its makers' name service for one; with another it
    // would turn to that one after a failed request.
    for fallback in ["", "http://elsewhere.example:18881"] {
        let mut config = official();
        config.release.fallback_login_server = fallback.into();
        let (root, _) = game(&format!("fallback-{}", fallback.len()), &config);
        let client = Client::open(&root).unwrap();
        assert_eq!(client.state().unwrap().fallback_login_server, fallback);
        client.point_at(&target(PLAY)).unwrap();
        assert_eq!(client.state().unwrap().fallback_login_server, PLAY);
    }
}

#[test]
fn an_update_address_empties_the_fallback_for_it() {
    let mut config = official();
    config.release.fallback_cdn_address = "https://cdn2-of-global.example/Resources".into();
    let (root, _) = game("fallback-cdn", &config);
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    assert_eq!(
        client.state().unwrap().fallback_cdn_address,
        config.release.fallback_cdn_address,
        "kept while the update address is kept"
    );
    client.point_at(&with_cdn(PLAY, UPDATES)).unwrap();
    let state = client.state().unwrap();
    assert_eq!(
        (
            state.cdn_address.as_str(),
            state.fallback_cdn_address.as_str()
        ),
        (UPDATES, "")
    );
}

#[test]
fn pointing_where_it_already_points_writes_nothing() {
    let mut pointed = official();
    pointed.release.fallback_login_server = OFFICIAL_LOGIN.into();
    let (root, original) = game("already", &pointed);
    let client = Client::open(&root).unwrap();
    assert_eq!(
        client
            .point_at(&with_cdn(OFFICIAL_LOGIN, OFFICIAL_CDN))
            .unwrap(),
        Pointed::Unchanged
    );
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    assert_eq!(listing(&root), files(&[]), "no backup for no change");

    client.point_at(&target(PLAY)).unwrap();
    let patched = fs::read(root.join(DATA)).unwrap();
    assert_eq!(client.point_at(&target(PLAY)).unwrap(), Pointed::Unchanged);
    assert_eq!(fs::read(root.join(DATA)).unwrap(), patched);
}

#[test]
fn pointing_again_keeps_the_first_original() {
    let (root, original) = game("again", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    client.point_at(&target(OTHER)).unwrap();
    assert_eq!(client.state().unwrap().login_server, OTHER);
    assert!(client.state().unwrap().patched);
    assert_eq!(
        fs::read(root.join("launcher_Data").join(ORIGINAL)).unwrap(),
        original
    );
}

#[test]
fn addresses_too_long_change_nothing() {
    let (root, original) = game("too-long", &official());
    let client = Client::open(&root).unwrap();
    let long = format!("http://{}.example:18881", "a".repeat(200));
    assert!(matches!(
        client.point_at(&target(&long)),
        Err(Error::AddressesTooLong { .. })
    ));
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    assert_eq!(listing(&root), files(&[]));
}

#[test]
fn every_address_up_to_the_longest_fits_the_shipped_config() {
    // The worst case for each port width: the host takes the rest, and update files are at an
    // address as long as the official CDN's.
    let updates = format!(
        "https://{}/Resources",
        "u".repeat(OFFICIAL_CDN.len() - "https:///Resources".len())
    );
    assert_eq!(updates.len(), OFFICIAL_CDN.len());
    for port in [1u16, 80, 7000, 18881, 65535] {
        let host = "a".repeat(LONGEST_ADDRESS - 1 - port.to_string().len());
        let address = Address::new(&host, port).unwrap();
        assert_eq!(address.to_string().len(), LONGEST_ADDRESS);
        let (root, _) = game(&format!("longest-{port}"), &official());
        let client = Client::open(&root).unwrap();
        client
            .point_at(&Target::for_address(&address, &updates))
            .unwrap_or_else(|e| panic!("{address}: {e}"));
        assert_eq!(client.state().unwrap().login_server, address.login_server());
    }
    // One character more does not fit with a one-digit port: the limit is not loose.
    let over = Address::new(&"a".repeat(LONGEST_ADDRESS - 1), 1).unwrap();
    let (root, _) = game("longest-over", &official());
    assert!(matches!(
        Client::open(&root)
            .unwrap()
            .point_at(&Target::for_address(&over, &updates)),
        Err(Error::AddressesTooLong { .. })
    ));
}

#[test]
fn a_long_address_fits_using_the_editor_room_up_to_its_end() {
    // The dispatch is written twice (it is its own fallback): 48 bytes each is the most the
    // shipped release strings and the emptied editor record hold.
    let longest = "http://a-fairly-long-host.bugfield.example:18881";
    assert_eq!(longest.len(), 48);
    assert!(longest.len() > OFFICIAL_LOGIN.len() + 4);
    let (root, _) = game("long-fits", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(longest)).unwrap();
    assert_eq!(client.state().unwrap().login_server, longest);
    assert_eq!(client.state().unwrap().fallback_login_server, longest);

    let one_more = "http://a-fairly-long-hosts.bugfield.example:18881";
    let (root, original) = game("long-over", &official());
    let client = Client::open(&root).unwrap();
    // Strings are padded to 4 bytes: 49 takes 52, twice, 4 bytes past the room.
    assert!(matches!(
        client.point_at(&target(one_more)),
        Err(Error::AddressesTooLong { over: 4 })
    ));
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
}

// ---------------------------------------------------------------- restoring

#[test]
fn restoring_puts_back_the_exact_original() {
    let (root, original) = game("restore", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    client.point_at(&target(OTHER)).unwrap();
    assert_eq!(client.restore().unwrap(), Restored::Restored);
    assert_eq!(
        fs::read(root.join(DATA)).unwrap(),
        original,
        "byte for byte"
    );
    assert_eq!(listing(&root), files(&[]), "backup and record are gone");
    assert!(!client.state().unwrap().patched);
}

#[test]
fn restoring_a_client_never_pointed_does_nothing() {
    let (root, original) = game("restore-fresh", &official());
    let client = Client::open(&root).unwrap();
    assert_eq!(client.restore().unwrap(), Restored::NothingToRestore);
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    assert_eq!(listing(&root), files(&[]));
}

#[test]
fn restoring_twice() {
    let (root, original) = game("restore-twice", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    assert_eq!(client.restore().unwrap(), Restored::Restored);
    assert_eq!(client.restore().unwrap(), Restored::NothingToRestore);
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
}

#[test]
fn point_restore_point_again() {
    let (root, original) = game("cycle", &official());
    let client = Client::open(&root).unwrap();
    for _ in 0..3 {
        client.point_at(&target(PLAY)).unwrap();
        assert_eq!(client.state().unwrap().login_server, PLAY);
        client.restore().unwrap();
        assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    }
}

// ---------------------------------------------------------------- the game changes the file

const UPDATED_VERSION: &str = "2026-12-01-00-00-00";

/// The same client after a game update: another config value, so other bytes.
fn updated_bundle() -> Vec<u8> {
    let mut config = official();
    config.release.program_version = UPDATED_VERSION.into();
    bundle_with(&[(CONFIG_PATH_ID, Raw::config(&config))])
}

#[test]
fn the_state_names_the_game_build_before_and_after_pointing_and_updates() {
    let (root, _) = game("version", &official());
    let client = Client::open(&root).unwrap();
    assert_eq!(client.state().unwrap().program_version, PROGRAM_VERSION);
    // Pointing changes the addresses, never the build the game reports.
    client.point_at(&target(PLAY)).unwrap();
    assert_eq!(client.state().unwrap().program_version, PROGRAM_VERSION);
    fs::write(root.join(DATA), updated_bundle()).unwrap();
    assert_eq!(client.state().unwrap().program_version, UPDATED_VERSION);
}

#[test]
fn an_update_after_pointing_is_not_the_launchers_to_restore() {
    let (root, original) = game("updated-restore", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    let updated = updated_bundle();
    fs::write(root.join(DATA), &updated).unwrap();

    assert!(!client.state().unwrap().patched);
    assert_eq!(client.state().unwrap().login_server, OFFICIAL_LOGIN);
    assert_eq!(client.restore().unwrap(), Restored::NothingToRestore);
    assert_eq!(
        fs::read(root.join(DATA)).unwrap(),
        updated,
        "the update stays"
    );
    assert_eq!(
        fs::read(root.join("launcher_Data").join(ORIGINAL)).unwrap(),
        original,
        "untouched until the next point"
    );
}

#[test]
fn pointing_after_an_update_saves_the_update_as_the_original() {
    let (root, _) = game("updated-point", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    let updated = updated_bundle();
    fs::write(root.join(DATA), &updated).unwrap();

    client.point_at(&target(PLAY)).unwrap();
    assert_eq!(
        fs::read(root.join("launcher_Data").join(ORIGINAL)).unwrap(),
        updated
    );
    client.restore().unwrap();
    assert_eq!(
        fs::read(root.join(DATA)).unwrap(),
        updated,
        "restore gives the update back, not the old file"
    );
}

#[test]
fn a_missing_original_is_an_error_and_changes_nothing() {
    let (root, _) = game("lost-original", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    let patched = fs::read(root.join(DATA)).unwrap();
    fs::remove_file(root.join("launcher_Data").join(ORIGINAL)).unwrap();
    assert!(matches!(client.restore(), Err(Error::Io { .. })));
    assert_eq!(fs::read(root.join(DATA)).unwrap(), patched);
}

#[test]
fn a_damaged_original_is_not_put_back() {
    let (root, _) = game("bad-original", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    let patched = fs::read(root.join(DATA)).unwrap();
    fs::write(root.join("launcher_Data").join(ORIGINAL), b"not a bundle").unwrap();
    assert!(matches!(client.restore(), Err(Error::Verify(_))));
    assert_eq!(fs::read(root.join(DATA)).unwrap(), patched);

    let (root, _) = game("original-without-config", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    fs::write(root.join("launcher_Data").join(ORIGINAL), bundle_with(&[])).unwrap();
    assert!(matches!(client.restore(), Err(Error::Verify(_))));
    assert_eq!(client.state().unwrap().login_server, PLAY);
}

#[test]
fn a_stray_record_does_not_make_a_file_ours() {
    let (root, original) = game("stray-record", &official());
    fs::write(root.join("launcher_Data").join(PATCHED), "0".repeat(64)).unwrap();
    let client = Client::open(&root).unwrap();
    assert!(!client.state().unwrap().patched);
    assert_eq!(client.restore().unwrap(), Restored::NothingToRestore);
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
}

// ---------------------------------------------------------------- failures and turns

/// Where the data file's new copy is written before it replaces the file. A folder put there
/// makes that write fail, as a game holding the file open does on Windows.
const BLOCKER: &str = "launcher_Data/data.unity3d.bugfield-tmp";

/// A server switch that fails when the game file is written leaves the old server's file in
/// place, still counted as the launcher's; the next switch does not take it for the shipped
/// file, so restoring still gives the shipped file back.
#[test]
fn a_switch_that_fails_part_way_loses_nothing() {
    let (root, original) = game("fails-part-way", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    let on_play = fs::read(root.join(DATA)).unwrap();

    fs::create_dir(root.join(BLOCKER)).unwrap();
    assert!(matches!(
        client.point_at(&target(OTHER)),
        Err(Error::Io { .. })
    ));
    assert_eq!(fs::read(root.join(DATA)).unwrap(), on_play);
    let state = client.state().unwrap();
    assert!(state.patched, "still the launcher's");
    assert_eq!(state.login_server, PLAY);

    fs::remove_dir(root.join(BLOCKER)).unwrap();
    client.point_at(&target(OTHER)).unwrap();
    assert_eq!(
        fs::read(root.join("launcher_Data").join(ORIGINAL)).unwrap(),
        original,
        "the saved original is still the shipped file"
    );
    assert_eq!(client.restore().unwrap(), Restored::Restored);
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    assert_eq!(listing(&root), files(&[]));
}

/// A first change that fails leaves the shipped file as it was and not the launcher's.
#[test]
fn a_first_change_that_fails_leaves_the_shipped_file() {
    let (root, original) = game("first-fails", &official());
    let client = Client::open(&root).unwrap();
    fs::create_dir(root.join(BLOCKER)).unwrap();
    assert!(client.point_at(&target(PLAY)).is_err());
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    assert!(!client.state().unwrap().patched);
    assert_eq!(client.restore().unwrap(), Restored::NothingToRestore);

    fs::remove_dir(root.join(BLOCKER)).unwrap();
    client.point_at(&target(PLAY)).unwrap();
    assert_eq!(client.restore().unwrap(), Restored::Restored);
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    assert_eq!(listing(&root), files(&[]));
}

/// Launchers (or one launcher's tasks) acting on one folder at once take turns: every action
/// works, and the shipped file comes back whole at the end.
#[test]
fn actions_at_once_on_one_folder_take_turns() {
    let (root, original) = game("at-once", &official());
    let workers: Vec<_> = (0..4)
        .map(|i| {
            let root = root.clone();
            std::thread::spawn(move || {
                let client = Client::open(&root).unwrap();
                for _ in 0..10 {
                    let to = if i % 2 == 0 { PLAY } else { OTHER };
                    client.point_at(&target(to)).unwrap();
                    client.state().unwrap();
                    if i == 3 {
                        client.restore().unwrap();
                    }
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    let client = Client::open(&root).unwrap();
    client.restore().unwrap();
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    assert_eq!(listing(&root), files(&[]), "no copy left behind");
    assert!(root.join(LOCK_FILE).is_file(), "the lock's file stays");
}
