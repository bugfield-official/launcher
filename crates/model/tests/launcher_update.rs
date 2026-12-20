//! A newer launcher on the update host: the list's address, versions, reading the list, and
//! asking a server for it.

mod common;

use std::time::Duration;

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use common::{dispatch, english, serve_once};
use launcher_core::Address;
use launcher_model::launcher_update::{
    LauncherUpdateError, NewLauncher, RELEASE_KEY, check, is_newer, list_url, read, signed_text,
    system, version_parts,
};
use launcher_model::msg;
use launcher_model::paths::Platform;

const TIMEOUT: Duration = Duration::from_secs(5);
const LIST: &str = "https://updates.bugfield.org/Apps/windows/latest.json";

#[test]
fn each_system_has_its_own_list() {
    assert_eq!(system(Platform::Windows), "windows");
    assert_eq!(system(Platform::Unix), "linux");
    assert_eq!(
        list_url("http://127.0.0.1:18890/Resources", Platform::Unix).as_deref(),
        Some("http://127.0.0.1:18890/Apps/linux/latest.json")
    );
    assert_eq!(
        list_url("https://updates.bugfield.org/Resources", Platform::Windows).as_deref(),
        Some(LIST)
    );
    assert_eq!(
        list_url(
            "HTTPS://updates.example.org:8443/a/b?q=1",
            Platform::Windows
        )
        .as_deref(),
        Some("https://updates.example.org:8443/Apps/windows/latest.json"),
        "only the scheme, host and port"
    );
    for bad in ["ftp://x/Resources", "/Resources", "updates", "", "http://"] {
        assert_eq!(list_url(bad, Platform::Windows), None, "{bad:?}");
    }
}

#[test]
fn versions_read_as_one_to_four_numbers() {
    assert_eq!(version_parts("0.1.0"), Some(vec![0, 1, 0]));
    assert_eq!(version_parts("1"), Some(vec![1]));
    assert_eq!(version_parts("1.2.3.4"), Some(vec![1, 2, 3, 4]));
    assert_eq!(version_parts("10.0.123"), Some(vec![10, 0, 123]));
    assert_eq!(version_parts("999999999"), Some(vec![999_999_999]));
    for bad in [
        "",
        ".",
        "1.",
        ".1",
        "1..2",
        "1.2.3.4.5",
        "v1.0",
        "1.0-beta",
        "1.0.0+x",
        " 1.0",
        "1.0 ",
        "-1",
        "1,0",
        "1234567890",
    ] {
        assert_eq!(version_parts(bad), None, "{bad:?}");
    }
}

#[test]
fn newer_is_by_number_with_missing_parts_as_zero() {
    let v = |s: &str| version_parts(s).unwrap();
    assert!(is_newer(&v("0.2.0"), &v("0.1.0")));
    assert!(is_newer(&v("0.1.1"), &v("0.1.0")));
    assert!(is_newer(&v("1.0"), &v("0.99.99")));
    assert!(
        is_newer(&v("0.10.0"), &v("0.9.0")),
        "by number, not by text"
    );
    assert!(is_newer(&v("0.1.0.1"), &v("0.1.0")));
    assert!(!is_newer(&v("0.1.0"), &v("0.1.0")), "the same");
    assert!(!is_newer(&v("0.1"), &v("0.1.0")), "0.1 is 0.1.0");
    assert!(!is_newer(&v("0.1.0"), &v("0.1")));
    assert!(!is_newer(&v("0.0.9"), &v("0.1.0")), "older");
}

const SIZE: u64 = 17_591_086;
const SHA256: &str = "70867b54a0d806a07f6726525b0ec3dff88b8da98baca3df3057bdd7e5061ec4";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A release key for the tests; another seed is someone else's.
fn release_key(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}

/// The public half of the tests' release key.
fn key() -> String {
    hex(release_key(1).public_key().as_ref())
}

/// A list signed by the owner of `seed`'s key for `platform`.
fn signed(seed: u8, platform: Platform, version: &str, file: &str) -> serde_json::Value {
    let text = signed_text(system(platform), version, file, SIZE, SHA256);
    serde_json::json!({
        "version": version,
        "file": file,
        "size": SIZE,
        "sha256": SHA256,
        "signature": hex(release_key(seed).sign(text.as_bytes()).as_ref()),
    })
}

fn list(version: &str, file: &str) -> String {
    signed(1, Platform::Windows, version, file).to_string()
}

fn offered(json: &str, own: &str) -> Result<Option<NewLauncher>, LauncherUpdateError> {
    read(json, LIST, Platform::Windows, own, &key())
}

#[test]
fn a_newer_launcher_is_offered_beside_the_list() {
    assert_eq!(
        offered(
            &list("0.2.0", "Bugfield-Launcher-0.2.0-windows.exe"),
            "0.1.0"
        )
        .unwrap(),
        Some(NewLauncher {
            version: "0.2.0".into(),
            file: "Bugfield-Launcher-0.2.0-windows.exe".into(),
            url: "https://updates.bugfield.org/Apps/windows/Bugfield-Launcher-0.2.0-windows.exe"
                .into(),
            size: SIZE,
            sha256: SHA256.into(),
        })
    );
    for (version, what) in [
        ("0.1.0", "the same"),
        ("0.0.9", "older"),
        ("0.1", "the same, shorter"),
    ] {
        assert_eq!(
            offered(&list(version, "a.exe"), "0.1.0").unwrap(),
            None,
            "{what}"
        );
    }
    // One that is not newer needs no signature: the launchers before signing are listed so.
    let unsigned = r#"{"version": "0.1.0", "file": "a.exe"}"#;
    assert_eq!(offered(unsigned, "0.1.0").unwrap(), None);
    // Other fields are left alone.
    let mut more = signed(1, Platform::Windows, "0.3.0", "a.exe");
    more["notes"] = "x".into();
    let found = offered(&more.to_string(), "0.1.0").unwrap().unwrap();
    assert_eq!(found.version, "0.3.0");
}

/// Every part of a list is the signature's: changed, left out, or signed by someone else or for
/// the other system, the launcher is not offered.
#[test]
fn only_a_launcher_the_release_key_signed_is_offered() {
    let good = signed(1, Platform::Windows, "0.2.0", "a.exe");
    assert!(offered(&good.to_string(), "0.1.0").unwrap().is_some());
    let signature = good["signature"].as_str().unwrap().to_owned();
    let changes: [(&str, serde_json::Value); 13] = [
        ("version", "0.2.1".into()),
        ("file", "b.exe".into()),
        ("size", (SIZE + 1).into()),
        ("size", 0.into()),
        ("size", (-1).into()),
        ("size", (256 * 1024 * 1024 + 1).into()),
        ("size", "17591086".into()),
        ("sha256", SHA256.replace('7', "8").into()),
        ("sha256", SHA256.to_uppercase().into()),
        ("signature", "".into()),
        ("signature", signature[2..].into()),
        ("signature", signature.replace(&signature[..2], "zz").into()),
        ("signature", format!("{signature}00").into()),
    ];
    let mut lists: Vec<serde_json::Value> = Vec::new();
    for (name, value) in changes {
        let mut changed = good.clone();
        changed[name] = value;
        lists.push(changed);
    }
    for name in ["size", "sha256", "signature"] {
        let mut without = good.clone();
        without.as_object_mut().unwrap().remove(name);
        lists.push(without);
    }
    lists.push(signed(2, Platform::Windows, "0.2.0", "a.exe"));
    lists.push(signed(1, Platform::Unix, "0.2.0", "a.exe"));
    for json in lists {
        assert!(
            matches!(
                offered(&json.to_string(), "0.1.0"),
                Err(LauncherUpdateError::Reply(_))
            ),
            "{json}"
        );
    }
    for key in ["", "00", "not made yet", &key()[2..]] {
        assert!(
            read(&good.to_string(), LIST, Platform::Windows, "0.1.0", key).is_err(),
            "key {key:?}"
        );
    }
}

/// The launcher goes out with a release key, and not with the tests' own.
#[test]
fn the_release_key_is_a_key() {
    let shipped = RELEASE_KEY.trim();
    assert_eq!(shipped.len(), 64, "32 bytes in hex: {shipped:?}");
    assert!(shipped.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(shipped, "0".repeat(64));
    assert_ne!(shipped, key());
}

#[test]
fn a_list_that_does_not_read_is_refused() {
    let lists = [
        "".to_owned(),
        "not json".to_owned(),
        "[]".to_owned(),
        r#"{"file": "a.zip"}"#.to_owned(),
        r#"{"version": "0.2.0"}"#.to_owned(),
        r#"{"version": 2, "file": "a.zip"}"#.to_owned(),
        r#"{"version": "0.2.0", "file": 5}"#.to_owned(),
        list("0.2.0-beta", "a.zip"),
        list("latest", "a.zip"),
        list("0.2.0", ""),
        list("0.2.0", "../a.zip"),
        list("0.2.0", "a/b.zip"),
        list("0.2.0", ".a.zip"),
        list("0.2.0", "a b.zip"),
        list("0.2.0", "https://elsewhere.example/a.zip"),
        list("0.2.0", &"a".repeat(129)),
    ];
    for json in &lists {
        assert!(
            matches!(offered(json, "0.1.0"), Err(LauncherUpdateError::Reply(_))),
            "{json}"
        );
    }
    // A list that would not be newer is still refused when it does not read.
    assert!(offered(&list("0.0.1", "../a.zip"), "0.1.0").is_err());
    // So is a launcher whose own version does not read.
    assert!(offered(&list("0.2.0", "a.zip"), "dev").is_err());
}

/// A dispatch naming the update host on `updates_port`, answering `count` requests.
fn dispatch_naming(updates_port: u16) -> (u16, std::thread::JoinHandle<Vec<common::Request>>) {
    let info = format!(
        r#"{{"account_port": null, "updates": "http://127.0.0.1:{updates_port}/Resources"}}"#
    );
    dispatch(vec![("/bugfield/launcher", 200, info.into_bytes())], 1)
}

fn address(port: u16) -> Address {
    Address::new("127.0.0.1", port).unwrap()
}

#[test]
fn the_server_is_asked_for_its_update_host_then_the_host_for_its_list() {
    let newer = signed(1, Platform::Unix, "0.2.0", "l.AppImage").to_string();
    let (updates, host) = serve_once(200, newer.into_bytes(), None);
    let (port, server) = dispatch_naming(updates);
    let found = check(&address(port), "0.1.0", Platform::Unix, &key(), TIMEOUT).unwrap();
    assert_eq!(
        found,
        Some(NewLauncher {
            version: "0.2.0".into(),
            file: "l.AppImage".into(),
            url: format!("http://127.0.0.1:{updates}/Apps/linux/l.AppImage"),
            size: SIZE,
            sha256: SHA256.into(),
        })
    );
    assert_eq!(
        host.join().unwrap().line.trim_end(),
        "GET /Apps/linux/latest.json HTTP/1.1"
    );
    server.join().unwrap();

    // This launcher is the newest.
    let (updates, host) = serve_once(200, list("0.1.0", "l.zip").into_bytes(), None);
    let (port, server) = dispatch_naming(updates);
    assert_eq!(
        check(&address(port), "0.1.0", Platform::Windows, &key(), TIMEOUT).unwrap(),
        None
    );
    host.join().unwrap();
    server.join().unwrap();
}

#[test]
fn a_host_without_a_list_or_a_server_without_the_route_offers_nothing() {
    let (updates, host) = serve_once(404, Vec::new(), None);
    let (port, server) = dispatch_naming(updates);
    assert_eq!(
        check(&address(port), "0.1.0", Platform::Unix, &key(), TIMEOUT).unwrap(),
        None
    );
    host.join().unwrap();
    server.join().unwrap();

    // A server without /bugfield/launcher (not Bugfield's): nothing to ask.
    let (port, server) = dispatch(Vec::<(&str, u16, Vec<u8>)>::new(), 1);
    assert_eq!(
        check(&address(port), "0.1.0", Platform::Unix, &key(), TIMEOUT).unwrap(),
        None
    );
    server.join().unwrap();
}

#[test]
fn a_host_that_answers_wrongly_is_an_error() {
    for (status, body) in [
        (500, b"oops".to_vec()),
        (302, Vec::new()),
        (200, b"not json".to_vec()),
        (200, vec![b' '; 17 * 1024]),
    ] {
        let (updates, host) = serve_once(status, body, None);
        let (port, server) = dispatch_naming(updates);
        assert!(
            matches!(
                check(&address(port), "0.1.0", Platform::Unix, &key(), TIMEOUT),
                Err(LauncherUpdateError::Reply(_))
            ),
            "{status}"
        );
        host.join().unwrap();
        server.join().unwrap();
    }
    // A dispatch naming no http(s) update host.
    let (port, server) = dispatch(
        vec![(
            "/bugfield/launcher",
            200,
            br#"{"updates": "ftp://x/Resources"}"#.to_vec(),
        )],
        1,
    );
    assert!(matches!(
        check(&address(port), "0.1.0", Platform::Unix, &key(), TIMEOUT),
        Err(LauncherUpdateError::Reply(_))
    ));
    server.join().unwrap();
}

#[test]
fn a_server_or_host_that_is_down_is_unreachable() {
    let closed = || {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    };
    assert!(matches!(
        check(&address(closed()), "0.1.0", Platform::Unix, &key(), TIMEOUT),
        Err(LauncherUpdateError::Unreachable(_))
    ));
    let (port, server) = dispatch_naming(closed());
    assert!(matches!(
        check(&address(port), "0.1.0", Platform::Unix, &key(), TIMEOUT),
        Err(LauncherUpdateError::Unreachable(_))
    ));
    server.join().unwrap();
}

#[test]
fn the_notice_texts() {
    assert_eq!(
        english(&msg::new_launcher("0.2.0")),
        "Update launcher to 0.2.0"
    );
    assert_eq!(
        english(&msg::new_launcher_about("0.2.0")),
        "Launcher 0.2.0 is out."
    );
    assert_eq!(english(&msg::new_launcher_update()), "Update");
}
