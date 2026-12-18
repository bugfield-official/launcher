//! A newer launcher on the update host: the list's address, versions, reading the list, and
//! asking a server for it.

mod common;

use std::time::Duration;

use common::{dispatch, english, serve_once};
use launcher_core::Address;
use launcher_model::launcher_update::{
    LauncherUpdateError, NewLauncher, check, is_newer, list_url, read, system, version_parts,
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

fn list(version: &str, file: &str) -> String {
    serde_json::json!({ "version": version, "file": file }).to_string()
}

#[test]
fn a_newer_launcher_is_offered_beside_the_list() {
    assert_eq!(
        read(
            &list("0.2.0", "BugfieldLauncher-0.2.0-windows.zip"),
            LIST,
            "0.1.0"
        )
        .unwrap(),
        Some(NewLauncher {
            version: "0.2.0".into(),
            url: "https://updates.bugfield.org/Apps/windows/BugfieldLauncher-0.2.0-windows.zip"
                .into(),
        })
    );
    assert_eq!(
        read(&list("0.1.0", "a.zip"), LIST, "0.1.0").unwrap(),
        None,
        "the same"
    );
    assert_eq!(
        read(&list("0.0.9", "a.zip"), LIST, "0.1.0").unwrap(),
        None,
        "older"
    );
    assert_eq!(
        read(&list("0.1", "a.zip"), LIST, "0.1.0").unwrap(),
        None,
        "the same, shorter"
    );
    // Other fields are left alone.
    let more = r#"{"version": "0.3.0", "file": "a.exe", "size": 12, "notes": "x"}"#;
    assert_eq!(read(more, LIST, "0.1.0").unwrap().unwrap().version, "0.3.0");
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
            matches!(
                read(json, LIST, "0.1.0"),
                Err(LauncherUpdateError::Reply(_))
            ),
            "{json}"
        );
    }
    // A list that would not be newer is still refused when it does not read.
    assert!(read(&list("0.0.1", "../a.zip"), LIST, "0.1.0").is_err());
    // So is a launcher whose own version does not read.
    assert!(read(&list("0.2.0", "a.zip"), LIST, "dev").is_err());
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
    let (updates, host) = serve_once(200, list("0.2.0", "l.zip").into_bytes(), None);
    let (port, server) = dispatch_naming(updates);
    let found = check(&address(port), "0.1.0", Platform::Unix, TIMEOUT).unwrap();
    assert_eq!(
        found,
        Some(NewLauncher {
            version: "0.2.0".into(),
            url: format!("http://127.0.0.1:{updates}/Apps/linux/l.zip"),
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
        check(&address(port), "0.1.0", Platform::Windows, TIMEOUT).unwrap(),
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
        check(&address(port), "0.1.0", Platform::Unix, TIMEOUT).unwrap(),
        None
    );
    host.join().unwrap();
    server.join().unwrap();

    // A server without /bugfield/launcher (not Bugfield's): nothing to ask.
    let (port, server) = dispatch(Vec::<(&str, u16, Vec<u8>)>::new(), 1);
    assert_eq!(
        check(&address(port), "0.1.0", Platform::Unix, TIMEOUT).unwrap(),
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
                check(&address(port), "0.1.0", Platform::Unix, TIMEOUT),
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
        check(&address(port), "0.1.0", Platform::Unix, TIMEOUT),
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
        check(&address(closed()), "0.1.0", Platform::Unix, TIMEOUT),
        Err(LauncherUpdateError::Unreachable(_))
    ));
    let (port, server) = dispatch_naming(closed());
    assert!(matches!(
        check(&address(port), "0.1.0", Platform::Unix, TIMEOUT),
        Err(LauncherUpdateError::Unreachable(_))
    ));
    server.join().unwrap();
}

#[test]
fn the_notice_texts() {
    assert_eq!(english(&msg::new_launcher("0.2.0")), "New launcher 0.2.0");
    assert_eq!(
        english(&msg::new_launcher_about("0.2.0")),
        "Launcher 0.2.0 is out."
    );
    assert_eq!(english(&msg::new_launcher_download()), "Download");
}
