mod common;

use std::time::{Duration, Instant};

use common::{dispatch, serve_once};
use launcher_core::Address;
use launcher_model::news::{
    MAX_IMAGE, NewsError, Notice, PictureError, PictureHosts, SERVER_UTC_OFFSET, fetch,
    fetch_image, fetch_shown, keep_pictures_from, month_day, notice_url, parse_notices, plain_text,
};
use serde_json::json;

/// 2026-01-01 00:00:00 UTC.
const NEW_YEAR: i64 = 1_767_225_600;
const NOW: i64 = NEW_YEAR + 30 * 86_400;
const TIMEOUT: Duration = Duration::from_secs(5);

fn reply(notices: serde_json::Value) -> String {
    json!({ "data": notices }).to_string()
}

fn titles(json: &str, now: i64) -> Vec<String> {
    parse_notices(json, now)
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect()
}

/// Shaped as the game's dispatch sends them: three notices, game order 1, 5, 4.
fn live_shaped() -> String {
    reply(json!([
        {"noticeId": 1011, "title": "Urgent notice", "orderId": 1,
         "content": [{"orderId": 1, "text": "Dear Leaders,\n\n**Refunds**\n---\nMore soon.",
                      "imageUrl": "https://cdn.example/WebGM/a.png", "imageHeight": 232}],
         "startTime": NOW - 100, "endTime": NOW + 100, "lastUpdTime": NOW - 50,
         "beforeLoginPopup": true, "oriNoticeId": 643, "language": 1},
        {"noticeId": 64, "title": "Healthy gaming", "orderId": 5,
         "content": [{"orderId": 1, "text": "Play well."}],
         "startTime": NOW - 1000, "endTime": NOW + 1000, "lastUpdTime": NOW - 900},
        {"noticeId": 80, "title": "Fair play", "orderId": 4,
         "content": [{"orderId": 1, "text": "Be fair."}],
         "startTime": NOW - 1000, "endTime": NOW + 1000, "lastUpdTime": NOW - 900}
    ]))
}

#[test]
fn reads_the_games_notice_list_in_its_order() {
    let notices = parse_notices(&live_shaped(), NOW).unwrap();
    let ids: Vec<_> = notices.iter().map(|n| n.id).collect();
    assert_eq!(ids, [1011, 80, 64]);
    let first = &notices[0];
    assert_eq!(first.title, "Urgent notice");
    assert_eq!(first.text, "Dear Leaders,\n\nRefunds\n\nMore soon.");
    assert_eq!(
        first.image_url.as_deref(),
        Some("https://cdn.example/WebGM/a.png")
    );
    assert_eq!(notices[1].image_url, None);
}

#[test]
fn reads_bugfields_shorter_notices() {
    let json = reply(json!([
        {"noticeId": 1, "title": "Bugfield", "content": [{"orderId": 1, "text": "Welcome"}]}
    ]));
    let notices = parse_notices(&json, NOW).unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].text, "Welcome");
    assert_eq!(notices[0].date, None);
    assert_eq!(notices[0].date_label(), "");
}

#[test]
fn shows_only_notices_whose_time_has_come_and_not_gone() {
    let json = reply(json!([
        {"noticeId": 1, "title": "starts now", "startTime": NOW, "content": []},
        {"noticeId": 2, "title": "starts later", "startTime": NOW + 1, "content": []},
        {"noticeId": 3, "title": "ended", "endTime": NOW, "content": []},
        {"noticeId": 4, "title": "ends soon", "endTime": NOW + 1, "content": []},
        {"noticeId": 5, "title": "no times", "content": []}
    ]));
    assert_eq!(titles(&json, NOW), ["starts now", "ends soon", "no times"]);
}

#[test]
fn equal_orders_fall_back_to_the_notice_id() {
    let json = reply(json!([
        {"noticeId": 9, "title": "nine", "orderId": 2},
        {"noticeId": 3, "title": "three", "orderId": 2},
        {"noticeId": 7, "title": "seven"}
    ]));
    assert_eq!(titles(&json, NOW), ["seven", "three", "nine"]);
}

#[test]
fn joins_the_parts_in_their_order_and_skips_empty_ones() {
    let json = reply(json!([
        {"noticeId": 1, "title": "t", "content": [
            {"orderId": 3, "text": "third"},
            {"orderId": 1, "text": "first", "imageUrl": "ftp://not.http/x.png"},
            {"orderId": 2, "text": "  ", "imageUrl": "http://cdn.example/b.png"},
            {"orderId": 4, "imageUrl": "https://cdn.example/c.png"}
        ]}
    ]));
    let notice = &parse_notices(&json, NOW).unwrap()[0];
    assert_eq!(notice.text, "first\n\nthird");
    // The first part's picture is not http, so the next picture is the notice's.
    assert_eq!(
        notice.image_url.as_deref(),
        Some("http://cdn.example/b.png")
    );
}

#[test]
fn skips_entries_that_do_not_read_and_keeps_the_rest() {
    let json = reply(json!([
        {"noticeId": "x", "title": "bad id"},
        {"title": "no id"},
        {"noticeId": 2, "title": 5},
        {"noticeId": 3, "title": "   "},
        {"noticeId": 4, "title": "ok", "content": "not a list"},
        "not an object",
        {"noticeId": 5, "title": " kept "}
    ]));
    assert_eq!(titles(&json, NOW), ["kept"]);
}

#[test]
fn a_reply_that_is_not_a_notice_list_is_an_error() {
    for text in [
        "",
        "not json",
        "[]",
        "{}",
        r#"{"data": {}}"#,
        r#"{"data": "x"}"#,
    ] {
        assert!(
            matches!(parse_notices(text, NOW), Err(NewsError::Parse(_))),
            "{text}"
        );
    }
    assert!(parse_notices(r#"{"data": []}"#, NOW).unwrap().is_empty());
}

#[test]
fn dates_are_in_server_time_from_the_last_update_or_the_start() {
    // 23:00 UTC on 31 December is already 1 January at UTC+8.
    let json = reply(json!([
        {"noticeId": 1, "title": "updated", "startTime": NEW_YEAR - 86_400 * 40, "lastUpdTime": NEW_YEAR - 3600},
        {"noticeId": 2, "title": "started", "startTime": NEW_YEAR - 9 * 3600}
    ]));
    let notices = parse_notices(&json, NOW).unwrap();
    assert_eq!(notices[0].date, Some((1, 1)));
    assert_eq!(notices[0].date_label(), "01-01");
    assert_eq!(notices[1].date_label(), "12-31");
    assert_eq!(SERVER_UTC_OFFSET, 8 * 3600);
}

#[test]
fn month_day_follows_the_calendar() {
    assert_eq!(month_day(0), (1, 1));
    assert_eq!(month_day(-1), (12, 31));
    assert_eq!(month_day(951_782_400), (2, 29)); // 2000, a leap year by the 400 rule
    assert_eq!(month_day(951_782_400 + 86_400), (3, 1));
    assert_eq!(month_day(4_107_542_400), (3, 1)); // 2100-03-01: 2100 is not a leap year
    assert_eq!(month_day(4_107_542_400 - 86_400), (2, 28));
    assert_eq!(month_day(NEW_YEAR), (1, 1));
    assert_eq!(month_day(NEW_YEAR - 1), (12, 31));
}

#[test]
fn plain_text_drops_the_games_markup_only() {
    assert_eq!(plain_text("**Bold** text"), "Bold text");
    assert_eq!(plain_text("a\n---\nb"), "a\n\nb");
    assert_eq!(plain_text("a\n  ---  \nb"), "a\n\nb");
    assert_eq!(plain_text("a --- b and ----"), "a --- b and ----");
    assert_eq!(plain_text("\n\n  text  \n\n"), "text");
    assert_eq!(plain_text(""), "");
}

#[test]
fn fetch_posts_to_the_dispatch_with_only_language_and_os() {
    let (port, server) = serve_once(200, live_shaped().into_bytes(), None);
    let address = Address::new("127.0.0.1", port).unwrap();
    assert_eq!(
        notice_url(&address),
        format!("http://127.0.0.1:{port}/dispatch/get_notice_list")
    );
    let notices = fetch(&address, NOW, TIMEOUT).unwrap();
    assert_eq!(notices.len(), 3);
    let request = server.join().unwrap();
    assert_eq!(
        request.line.trim_end(),
        "POST /dispatch/get_notice_list HTTP/1.1"
    );
    assert_eq!(request.body, "language=1&os=0");
    assert!(
        request
            .headers
            .iter()
            .any(|h| h.eq_ignore_ascii_case("content-type: application/x-www-form-urlencoded")),
        "{:?}",
        request.headers
    );
}

#[test]
fn fetch_reports_http_failures() {
    let (port, server) = serve_once(500, b"oops".to_vec(), None);
    let address = Address::new("127.0.0.1", port).unwrap();
    assert!(matches!(
        fetch(&address, NOW, TIMEOUT),
        Err(NewsError::Http(_))
    ));
    server.join().unwrap();

    let (port, server) = serve_once(200, b"<html>".to_vec(), None);
    let address = Address::new("127.0.0.1", port).unwrap();
    assert!(matches!(
        fetch(&address, NOW, TIMEOUT),
        Err(NewsError::Parse(_))
    ));
    server.join().unwrap();
}

#[test]
fn fetch_gives_up_after_the_timeout() {
    let (port, server) = serve_once(
        200,
        live_shaped().into_bytes(),
        Some(Duration::from_secs(3)),
    );
    let address = Address::new("127.0.0.1", port).unwrap();
    let started = Instant::now();
    assert!(matches!(
        fetch(&address, NOW, Duration::from_millis(300)),
        Err(NewsError::Http(_))
    ));
    assert!(started.elapsed() < Duration::from_secs(2));
    server.join().unwrap();
}

#[test]
fn fetch_refuses_an_oversized_reply() {
    let big = format!(
        r#"{{"data": [], "pad": "{}"}}"#,
        "x".repeat(5 * 1024 * 1024)
    );
    let (port, server) = serve_once(200, big.into_bytes(), None);
    let address = Address::new("127.0.0.1", port).unwrap();
    assert!(matches!(
        fetch(&address, NOW, TIMEOUT),
        Err(NewsError::Http(_))
    ));
    server.join().unwrap();
}

#[test]
fn a_closed_server_is_an_http_error() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let address = Address::new("127.0.0.1", port).unwrap();
    assert!(matches!(
        fetch(&address, NOW, TIMEOUT),
        Err(NewsError::Http(_))
    ));
}

#[test]
fn fetch_image_downloads_the_bytes() {
    let png = vec![0x89, b'P', b'N', b'G', 0, 1, 2, 3];
    let (port, server) = serve_once(200, png.clone(), None);
    let url = format!("http://127.0.0.1:{port}/WebGM/a.png");
    assert_eq!(fetch_image(&url, TIMEOUT).unwrap(), png);
    assert_eq!(
        server.join().unwrap().line.trim_end(),
        "GET /WebGM/a.png HTTP/1.1"
    );

    let (port, server) = serve_once(404, Vec::new(), None);
    let url = format!("http://127.0.0.1:{port}/missing.png");
    let e = fetch_image(&url, TIMEOUT).unwrap_err();
    assert!(matches!(e, PictureError::Status(404)), "{e:?}");
    assert!(!e.may_pass());
    server.join().unwrap();
}

/// A host that is busy or failing (408, 429, 5xx) may answer later: those may pass; any other
/// answer than 200 is what the host means, and asking again gives the same.
#[test]
fn fetch_image_tells_the_statuses_that_may_pass() {
    for status in [408, 429, 500, 502, 503, 504, 599] {
        let (port, server) = serve_once(status, b"busy".to_vec(), None);
        let e = fetch_image(&format!("http://127.0.0.1:{port}/a.png"), TIMEOUT).unwrap_err();
        assert!(matches!(e, PictureError::Unreachable(_)), "{status}: {e:?}");
        assert!(e.may_pass(), "{status}");
        server.join().unwrap();
    }
    for status in [201, 204, 400, 401, 403, 404, 410, 418, 451] {
        let (port, server) = serve_once(status, Vec::new(), None);
        let e = fetch_image(&format!("http://127.0.0.1:{port}/a.png"), TIMEOUT).unwrap_err();
        assert!(
            matches!(e, PictureError::Status(s) if s == status),
            "{status}: {e:?}"
        );
        assert!(!e.may_pass(), "{status}");
        server.join().unwrap();
    }
}

/// No answer (a closed port, a host too slow, an answer cut off) may pass.
#[test]
fn fetch_image_failures_to_reach_the_host_may_pass() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let e = fetch_image(&format!("http://127.0.0.1:{port}/a.png"), TIMEOUT).unwrap_err();
    assert!(matches!(e, PictureError::Unreachable(_)), "closed: {e:?}");
    assert!(e.may_pass());

    let (port, server) = serve_once(200, vec![1; 10], Some(Duration::from_secs(3)));
    let started = Instant::now();
    let url = format!("http://127.0.0.1:{port}/a.png");
    let e = fetch_image(&url, Duration::from_millis(300)).unwrap_err();
    assert!(matches!(e, PictureError::Unreachable(_)), "slow: {e:?}");
    assert!(e.may_pass());
    assert!(started.elapsed() < Duration::from_secs(2));
    server.join().unwrap();

    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = s.read(&mut buf);
        s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\n\x89PNG")
            .unwrap();
    });
    let e = fetch_image(&format!("http://127.0.0.1:{port}/a.png"), TIMEOUT).unwrap_err();
    assert!(matches!(e, PictureError::Unreachable(_)), "cut off: {e:?}");
    assert!(e.may_pass());
    server.join().unwrap();
}

/// A picture over the size limit is refused, and that does not pass.
#[test]
fn fetch_image_refuses_an_oversized_picture() {
    let at_limit = vec![7; MAX_IMAGE as usize];
    let (port, server) = serve_once(200, at_limit.clone(), None);
    let url = format!("http://127.0.0.1:{port}/a.png");
    assert_eq!(fetch_image(&url, TIMEOUT).unwrap().len(), at_limit.len());
    server.join().unwrap();

    let (port, server) = serve_once(200, vec![7; MAX_IMAGE as usize + 1], None);
    let url = format!("http://127.0.0.1:{port}/a.png");
    let e = fetch_image(&url, TIMEOUT).unwrap_err();
    assert!(matches!(e, PictureError::TooLarge), "{e:?}");
    assert!(!e.may_pass());
    server.join().unwrap();
}

/// A picture whose host answers with a redirect is not loaded, and the redirect not followed.
#[test]
fn fetch_image_follows_no_redirect() {
    use std::io::{Read, Write};
    let target = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let target_port = target.local_addr().unwrap().port();
    target.set_nonblocking(true).unwrap();
    for status in [301, 302, 303, 307, 308] {
        let first = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = first.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = first.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let head = format!(
                "HTTP/1.1 {status} X\r\nlocation: http://127.0.0.1:{target_port}/b.png\r\n\
                 content-length: 0\r\nconnection: close\r\n\r\n"
            );
            s.write_all(head.as_bytes()).unwrap();
        });
        let url = format!("http://127.0.0.1:{port}/a.png");
        let e = fetch_image(&url, TIMEOUT).unwrap_err();
        assert!(
            matches!(e, PictureError::Status(s) if s == status),
            "{status}: {e:?}"
        );
        assert!(!e.may_pass(), "{status}");
        server.join().unwrap();
    }
    assert!(
        target.accept().is_err(),
        "the redirect's target was never asked"
    );
}

/// Pictures load only from the dispatch itself and the update host it names: same scheme,
/// host (any case) and port (the scheme's own when none is written).
#[test]
fn pictures_may_come_only_from_the_servers_own_hosts() {
    let dispatch: Address = "dispatch.example:18881".parse().unwrap();
    let hosts = PictureHosts::of(&dispatch, Some("https://cdn.example/Resources"));
    for url in [
        "http://dispatch.example:18881/Notices/a.png",
        "HTTP://Dispatch.Example:18881/a.png",
        "https://cdn.example/WebGM/a.png",
        "https://cdn.example:443/a.png",
        "https://CDN.example/a.png?size=2",
    ] {
        assert!(hosts.allows(url), "{url}");
    }
    for url in [
        "http://dispatch.example/a.png",                    // Another port
        "https://dispatch.example:18881/a.png",             // Another scheme
        "http://cdn.example/a.png",                         // The update host over plain http
        "https://cdn.example:8443/a.png",                   // Another port
        "http://dispatch.example:18881@evil.example/a.png", // A name before @ is no host
        "http://evil.example/a.png",
        "http://127.0.0.1:18881/a.png",
        "https://sub.cdn.example/a.png",
        "file:///etc/passwd",
        "ftp://cdn.example/a.png",
        "a.png",
        "",
    ] {
        assert!(!hosts.allows(url), "{url}");
    }
    let only_dispatch = PictureHosts::of(&dispatch, None);
    assert!(only_dispatch.allows("http://dispatch.example:18881/a.png"));
    assert!(!only_dispatch.allows("https://cdn.example/a.png"));
    let unreadable = PictureHosts::of(&dispatch, Some("not an address"));
    assert_eq!(unreadable, only_dispatch);
}

fn notice_with(id: i64, image_url: Option<&str>) -> Notice {
    Notice {
        id,
        title: format!("notice {id}"),
        text: String::new(),
        image_url: image_url.map(str::to_owned),
        date: None,
    }
}

/// A picture from elsewhere is dropped; its notice stays.
#[test]
fn notices_keep_only_pictures_from_the_servers_hosts() {
    let dispatch: Address = "dispatch.example:18881".parse().unwrap();
    let hosts = PictureHosts::of(&dispatch, Some("https://cdn.example/Resources"));
    let mut notices = vec![
        notice_with(1, Some("http://dispatch.example:18881/Notices/a.png")),
        notice_with(2, Some("https://evil.example/a.png")),
        notice_with(3, None),
        notice_with(4, Some("https://cdn.example/b.png")),
    ];
    keep_pictures_from(&mut notices, &hosts);
    let pictures: Vec<Option<&str>> = notices.iter().map(|n| n.image_url.as_deref()).collect();
    assert_eq!(
        pictures,
        [
            Some("http://dispatch.example:18881/Notices/a.png"),
            None,
            None,
            Some("https://cdn.example/b.png"),
        ]
    );
    assert_eq!(notices.len(), 4, "every notice stays");
}

/// The launcher's notices: the update host comes from the dispatch's launcher answer; a
/// dispatch without that answer allows only itself.
#[test]
fn fetch_shown_learns_the_update_host_from_the_dispatch() {
    let list = reply(json!([
        {"noticeId": 1, "title": "kept", "content": [{"orderId": 1, "text": "a",
            "imageUrl": "http://pictures.example/a.png"}]},
        {"noticeId": 2, "title": "dropped", "content": [{"orderId": 1, "text": "b",
            "imageUrl": "http://elsewhere.example/b.png"}]},
    ]))
    .into_bytes();
    let launcher = json!({"account_port": null, "updates": "http://pictures.example/Resources"})
        .to_string()
        .into_bytes();
    let (port, server) = dispatch(
        vec![
            ("/get_notice_list", 200, list.clone()),
            ("/bugfield/launcher", 200, launcher),
        ],
        2,
    );
    let address: Address = format!("127.0.0.1:{port}").parse().unwrap();
    let shown = fetch_shown(&address, 0, TIMEOUT).unwrap();
    let pictures: Vec<_> = shown.iter().map(|n| (n.id, n.image_url.clone())).collect();
    assert_eq!(
        pictures,
        [(1, Some("http://pictures.example/a.png".into())), (2, None)]
    );
    server.join().unwrap();

    let (port, server) = dispatch(vec![("/get_notice_list", 200, list)], 2);
    let address: Address = format!("127.0.0.1:{port}").parse().unwrap();
    let shown = fetch_shown(&address, 0, TIMEOUT).unwrap();
    assert!(
        shown.iter().all(|n| n.image_url.is_none()),
        "no launcher answer: {shown:?}"
    );
    server.join().unwrap();
}

#[test]
fn fetch_image_refuses_other_schemes_without_connecting() {
    for url in [
        "file:///etc/passwd",
        "ftp://a/b.png",
        "https://",
        "a.png",
        "",
    ] {
        assert!(
            matches!(fetch_image(url, TIMEOUT), Err(PictureError::NotHttp(_))),
            "{url}"
        );
    }
}

#[test]
fn picture_formats_are_told_by_their_first_bytes() {
    use launcher_model::news::{PictureFormat, picture_format};
    assert_eq!(
        picture_format(b"\x89PNG\r\n\x1a\n...."),
        Some(PictureFormat::Png)
    );
    assert_eq!(
        picture_format(b"\xff\xd8\xff\xe0...."),
        Some(PictureFormat::Jpeg)
    );
    assert_eq!(picture_format(b"GIF89a...."), Some(PictureFormat::Gif));
    assert_eq!(picture_format(b"GIF87a...."), Some(PictureFormat::Gif));
    assert_eq!(
        picture_format(b"RIFF\x10\0\0\0WEBPVP8 "),
        Some(PictureFormat::Webp)
    );
    // A RIFF that is not WebP (a WAV), text, truncated headers, nothing.
    assert_eq!(picture_format(b"RIFF\x10\0\0\0WAVEfmt "), None);
    assert_eq!(picture_format(b"<svg xmlns="), None);
    assert_eq!(picture_format(b"\x89PN"), None);
    assert_eq!(picture_format(b"\xff\xd8"), None);
    assert_eq!(picture_format(b"RIFF\x10\0\0\0WEB"), None);
    assert_eq!(picture_format(b""), None);
}
