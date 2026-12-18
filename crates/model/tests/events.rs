//! The game's event banners (launcher_model::events): reading a server's list, their dates,
//! which hosts their pictures may come from, and whose list the launcher shows.

mod common;

use std::time::Duration;

use common::{UPDATES, dispatch, service};
use launcher_core::Address;
use launcher_model::account::Login;
use launcher_model::events::{EventBanner, fetch_events, keep_events_from, parse_events};
use launcher_model::news::PictureHosts;
use serde_json::json;

const TIMEOUT: Duration = Duration::from_secs(5);
/// 2026-12-03 00:00:00 and 2026-12-30 23:59:59 server time (UTC+8).
const OPENS: i64 = 1_796_227_200;
const CLOSES: i64 = 1_798_646_399;

fn banner(id: u32, picture: &str) -> EventBanner {
    EventBanner {
        id,
        name: format!("event {id}"),
        picture: picture.into(),
        opens: None,
        closes: None,
    }
}

fn login() -> Login {
    Login {
        uid: "1000002".into(),
        name: "kai".into(),
        device: "device of kai".into(),
    }
}

/// Every field read; an entry that does not read is skipped, the rest kept in order.
#[test]
fn a_list_reads_its_good_entries_in_order() {
    let list = json!([
        {"id": 2, "name": " Meteor Gacha ", "picture": "http://a.example/2.png",
         "opens": OPENS, "closes": CLOSES},
        {"id": 1, "picture": "https://a.example/1.png", "opens": null},
        {"name": "no id", "picture": "http://a.example/x.png"},
        {"id": -3, "picture": "http://a.example/x.png"},
        {"id": 5_000_000_000_u64, "picture": "http://a.example/x.png"},
        {"id": 4, "name": "no picture"},
        {"id": 5, "picture": "file:///etc/passwd"},
        {"id": 6, "picture": 7},
        "not an entry",
    ]);
    assert_eq!(
        parse_events(Some(&list)),
        [
            EventBanner {
                id: 2,
                name: "Meteor Gacha".into(),
                picture: "http://a.example/2.png".into(),
                opens: Some(OPENS),
                closes: Some(CLOSES),
            },
            EventBanner {
                id: 1,
                name: String::new(),
                picture: "https://a.example/1.png".into(),
                opens: None,
                closes: None,
            },
        ]
    );
}

/// No list, or something else in its place: no events.
#[test]
fn no_list_is_no_events() {
    assert!(parse_events(None).is_empty());
    for odd in [json!(null), json!({}), json!("events"), json!(3)] {
        assert!(parse_events(Some(&odd)).is_empty(), "{odd}");
    }
}

/// Dates in server time, as the notices show theirs; one side when the other is missing.
#[test]
fn dates_are_shown_in_server_time() {
    let mut e = banner(1, "http://a.example/1.png");
    assert_eq!(e.dates_label(), "", "always on");
    (e.opens, e.closes) = (Some(OPENS), Some(CLOSES));
    assert_eq!(e.dates_label(), "12-03 – 12-30");
    (e.opens, e.closes) = (Some(OPENS), None);
    assert_eq!(e.dates_label(), "12-03 –");
    (e.opens, e.closes) = (None, Some(CLOSES));
    assert_eq!(e.dates_label(), "– 12-30");
    // One second earlier is the day before in server time.
    (e.opens, e.closes) = (Some(OPENS - 1), None);
    assert_eq!(e.dates_label(), "12-02 –");
}

/// A banner is its picture: one from another host is dropped whole.
#[test]
fn events_keep_only_pictures_from_the_servers_hosts() {
    let dispatch: Address = "dispatch.example:18881".parse().unwrap();
    let hosts = PictureHosts::of(&dispatch, Some(UPDATES));
    let mut events = vec![
        banner(1, "http://dispatch.example:18881/Notices/event-1.png"),
        banner(2, "http://elsewhere.example/event-2.png"),
        banner(3, "https://updates.example/event-3.png"),
        banner(4, "http://dispatch.example/event-4.png"),
    ];
    keep_events_from(&mut events, &hosts);
    let ids: Vec<u32> = events.iter().map(|e| e.id).collect();
    assert_eq!(ids, [1, 3]);
}

fn info(account_port: Option<u16>, events: serde_json::Value) -> Vec<u8> {
    json!({"account_port": account_port, "updates": UPDATES, "events": events})
        .to_string()
        .into_bytes()
}

/// Logged out: the dispatch's list, pictures from elsewhere dropped.
#[test]
fn logged_out_the_launcher_shows_the_events_anyone_sees() {
    let (port, server) = dispatch(
        vec![(
            "/bugfield/launcher",
            200,
            info(
                None,
                json!([
                    {"id": 1, "picture": "http://127.0.0.1:1/ignored"},
                    {"id": 2, "picture": "https://updates.example/event-2.png"},
                ]),
            ),
        )],
        1,
    );
    let address: Address = format!("127.0.0.1:{port}").parse().unwrap();
    let events = fetch_events(&address, None, None, TIMEOUT).unwrap();
    let ids: Vec<u32> = events.iter().map(|e| e.id).collect();
    assert_eq!(ids, [2], "port 1 is not the dispatch's");
    server.join().unwrap();
}

/// Logged in: the player's list from the account service, asked with the login's device.
#[test]
fn logged_in_the_launcher_shows_its_players_events() {
    let mine = json!({"events": [
        {"id": 7, "name": "mine", "picture": "https://updates.example/event-7.png"},
    ]});
    let (cert, service_port, received) = service(vec![(200, mine.to_string())]);
    let (port, server) = dispatch(
        vec![(
            "/bugfield/launcher",
            200,
            info(
                Some(service_port),
                json!([{"id": 2, "picture": "https://updates.example/event-2.png"}]),
            ),
        )],
        1,
    );
    let address: Address = format!("127.0.0.1:{port}").parse().unwrap();
    let events = fetch_events(&address, Some(&login()), Some(cert.as_bytes()), TIMEOUT).unwrap();
    assert_eq!(events.iter().map(|e| e.id).collect::<Vec<_>>(), [7]);
    server.join().unwrap();
    let asked = received.join().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (asked[0].method.as_str(), asked[0].path.as_str()),
        ("POST", "/account/events")
    );
    assert_eq!(asked[0].body, json!({"device": "device of kai"}));
}

/// A login the service refuses, or a server without an account service, shows the events
/// anyone sees (the login check deals with the login).
#[test]
fn without_the_players_list_the_launcher_shows_anyones() {
    let anyones = json!([{"id": 2, "picture": "https://updates.example/event-2.png"}]);
    let refused = json!({"error": "bad-device"}).to_string();
    let (cert, service_port, received) = service(vec![(401, refused)]);
    let (port, server) = dispatch(
        vec![(
            "/bugfield/launcher",
            200,
            info(Some(service_port), anyones.clone()),
        )],
        1,
    );
    let address: Address = format!("127.0.0.1:{port}").parse().unwrap();
    let events = fetch_events(&address, Some(&login()), Some(cert.as_bytes()), TIMEOUT).unwrap();
    assert_eq!(events.iter().map(|e| e.id).collect::<Vec<_>>(), [2]);
    server.join().unwrap();
    received.join().unwrap();

    let (port, server) = dispatch(vec![("/bugfield/launcher", 200, info(None, anyones))], 1);
    let address: Address = format!("127.0.0.1:{port}").parse().unwrap();
    let events = fetch_events(&address, Some(&login()), None, TIMEOUT).unwrap();
    assert_eq!(
        events.iter().map(|e| e.id).collect::<Vec<_>>(),
        [2],
        "no service"
    );
    server.join().unwrap();
}

/// A dispatch without the launcher answer is an error, not an empty list.
#[test]
fn a_dispatch_without_the_launcher_answer_is_an_error() {
    let (port, server) = dispatch(vec![("/bugfield/launcher", 404, Vec::new())], 1);
    let address: Address = format!("127.0.0.1:{port}").parse().unwrap();
    assert!(fetch_events(&address, None, None, TIMEOUT).is_err());
    server.join().unwrap();
}
