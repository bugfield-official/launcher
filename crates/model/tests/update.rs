//! Updating the game's content from a server's update files.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{dispatch, english, game};
use launcher_core::content::{Content, Manifest};
use launcher_core::receive::Receiving;
use launcher_core::testing::{TestBundle, content_manifest, ship_content};
use launcher_model::account::Served;
use launcher_model::msg;
use launcher_model::update::{
    Progress, Readiness, UpdateError, download, plan, readiness, size_text,
};

const BUILD: &str = "2026-10-24-12-00-58";
const SHIPPED: &str = "2026-10-24-12-00-58";
const NEWER: &str = "2026-11-25-12-00-00";
const WAIT: Duration = Duration::from_secs(5);
/// A route of the test update host: path end, status, body.
type Route = (String, u16, Vec<u8>);

fn shipped() -> TestBundle {
    TestBundle::new("ui.bundle", b"shipped with the game".to_vec())
}

fn patch() -> TestBundle {
    TestBundle::new("codepatch.bundle", b"the newer code patch".to_vec())
}

fn map() -> TestBundle {
    TestBundle::new("map.bundle", vec![9u8; 200_000])
}

/// The newer content: the shipped bundle, plus two the game lacks.
fn newer() -> Vec<TestBundle> {
    vec![shipped(), patch(), map()]
}

/// A game folder holding the shipped content.
fn shipped_game(name: &str) -> PathBuf {
    let root = game(name);
    ship_content(&root, SHIPPED, &[shipped()]).unwrap();
    root
}

fn served(port: u16) -> Served {
    Served {
        build: Some(BUILD.into()),
        content: Some(NEWER.into()),
        updates: Some(format!("http://127.0.0.1:{port}/Resources")),
    }
}

/// An update host's routes for the newer manifest and its hash.
fn manifest_routes(bytes: &[u8]) -> Vec<Route> {
    vec![
        (
            format!("/Resources/{BUILD}/{}", Manifest::hash_file_name(NEWER)),
            200,
            Manifest::hash_of(bytes).into_bytes(),
        ),
        (
            format!("/Resources/{BUILD}/{}", Manifest::file_name(NEWER)),
            200,
            bytes.to_vec(),
        ),
    ]
}

fn bundle_route(b: &TestBundle, status: u16, body: Vec<u8>) -> Route {
    (
        format!("/Resources/{BUILD}/{}.bundle", b.record().hash),
        status,
        body,
    )
}

fn names(root: &Path, version: &str) -> Vec<String> {
    let manifest = Manifest::parse(&content_manifest(version, &newer())).unwrap();
    Content::of(root)
        .missing(&manifest)
        .iter()
        .map(|b| b.name.clone())
        .collect()
}

// Whether an update is needed.

#[test]
fn readiness_compares_the_games_content_with_the_servers() {
    let root = shipped_game("update-readiness");
    assert_eq!(
        readiness(&root, &served(1)),
        Readiness::Behind(NEWER.into())
    );
    let same = Served {
        content: Some(SHIPPED.into()),
        ..served(1)
    };
    assert_eq!(readiness(&root, &same), Readiness::Current);
    // A game without any content version is behind.
    let bare = game("update-readiness-bare");
    assert_eq!(
        readiness(&bare, &served(1)),
        Readiness::Behind(NEWER.into())
    );
    // A server that names no content, no build or nowhere to get it asks for nothing.
    for unknown in [
        Served {
            content: None,
            ..served(1)
        },
        Served {
            build: None,
            ..served(1)
        },
        Served {
            updates: None,
            ..served(1)
        },
    ] {
        assert_eq!(
            readiness(&root, &unknown),
            Readiness::Unknown,
            "{unknown:?}"
        );
    }
}

// Planning.

#[test]
fn the_plan_lists_only_what_the_game_lacks() {
    let root = shipped_game("update-plan");
    let bytes = content_manifest(NEWER, &newer());
    let (port, received) = dispatch(manifest_routes(&bytes), 2);
    let plan = plan(&root, &served(port), WAIT).unwrap();
    assert_eq!(plan.version(), NEWER);
    let missing: Vec<_> = plan.missing().iter().map(|b| b.name.as_str()).collect();
    assert_eq!(missing, ["codepatch.bundle", "map.bundle"]);
    assert_eq!(plan.size(), (patch().data.len() + map().data.len()) as u64);
    let received = received.join().unwrap();
    assert!(received[0].line.starts_with(&format!(
        "GET /Resources/{BUILD}/PackageManifest_DefaultPackage_{NEWER}.hash "
    )));
}

#[test]
fn a_list_that_is_not_the_one_named_is_refused() {
    let root = shipped_game("update-plan-bad");
    let bytes = content_manifest(NEWER, &newer());
    // The hash does not match the list.
    let mut routes = manifest_routes(&bytes);
    routes[0].2 = Manifest::hash_of(b"something else").into_bytes();
    let (port, _) = dispatch(routes, 2);
    assert_eq!(
        plan(&root, &served(port), WAIT).err(),
        Some(UpdateError::ManifestHash)
    );
    // The list is of another version than the server named.
    let older = content_manifest(SHIPPED, &newer());
    let mut routes = manifest_routes(&older);
    routes[1].0 = format!("/Resources/{BUILD}/{}", Manifest::file_name(NEWER));
    routes[0].0 = format!("/Resources/{BUILD}/{}", Manifest::hash_file_name(NEWER));
    let (port, _) = dispatch(routes, 2);
    assert!(matches!(
        plan(&root, &served(port), WAIT),
        Err(UpdateError::Reply(_))
    ));
    // Not a list at all, with its own hash.
    let junk = b"<html>not a list</html>".to_vec();
    let (port, _) = dispatch(manifest_routes(&junk), 2);
    assert!(matches!(
        plan(&root, &served(port), WAIT),
        Err(UpdateError::Reply(_))
    ));
    // Not there.
    let (port, _) = dispatch(Vec::<Route>::new(), 1);
    assert!(matches!(
        plan(&root, &served(port), WAIT),
        Err(UpdateError::Reply(_))
    ));
}

#[test]
fn a_plan_needs_a_plain_build_content_and_address() {
    let root = shipped_game("update-plan-names");
    for bad in [
        Served {
            content: Some("../../x".into()),
            ..served(1)
        },
        Served {
            build: Some("a/b".into()),
            ..served(1)
        },
        Served {
            updates: None,
            ..served(1)
        },
    ] {
        assert!(
            matches!(plan(&root, &bad, WAIT), Err(UpdateError::Reply(_))),
            "{bad:?}"
        );
    }
    // A host that does not answer.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    assert!(matches!(
        plan(&root, &served(port), WAIT),
        Err(UpdateError::Unreachable(_))
    ));
}

// Downloading.

fn planned(root: &Path, extra: Vec<Route>, count: usize) -> (launcher_model::update::Plan, u16) {
    let bytes = content_manifest(NEWER, &newer());
    let mut routes = manifest_routes(&bytes);
    routes.extend(extra);
    let (port, _) = dispatch(routes, 2 + count);
    (plan(root, &served(port), WAIT).unwrap(), port)
}

#[test]
fn an_update_fills_the_cache_then_names_the_new_version() {
    let root = shipped_game("update-download");
    let routes = vec![
        bundle_route(&patch(), 200, patch().data),
        bundle_route(&map(), 200, map().data),
    ];
    let (plan, _) = planned(&root, routes, 2);
    let progress = Progress::default();
    download(&root, &plan, &progress, WAIT).unwrap();
    assert_eq!(progress.bytes(), (plan.size(), plan.size()));
    assert!(names(&root, NEWER).is_empty());
    assert_eq!(
        Content::of(&root).version().unwrap().as_deref(),
        Some(NEWER)
    );
    // Now current.
    assert_eq!(readiness(&root, &served(1)), Readiness::Current);
}

#[test]
fn nothing_missing_puts_the_list_in_without_downloading() {
    let root = shipped_game("update-nothing");
    for b in [patch(), map()] {
        let record = b.record();
        let mut incoming = Content::of(&root).receive(&record).unwrap();
        std::io::Write::write_all(&mut incoming, &b.data).unwrap();
        incoming.finish().unwrap();
    }
    let (plan, _) = planned(&root, Vec::new(), 0);
    assert!(plan.missing().is_empty());
    download(&root, &plan, &Progress::default(), WAIT).unwrap();
    assert_eq!(
        Content::of(&root).version().unwrap().as_deref(),
        Some(NEWER)
    );
}

#[test]
fn a_bundle_damaged_once_is_fetched_again() {
    let root = shipped_game("update-retry");
    let mut damaged = patch().data;
    damaged[0] ^= 1;
    let routes = vec![
        bundle_route(&patch(), 200, damaged),
        bundle_route(&patch(), 200, patch().data),
        bundle_route(&map(), 200, map().data),
    ];
    let (plan, _) = planned(&root, routes, 3);
    let progress = Progress::default();
    download(&root, &plan, &progress, WAIT).unwrap();
    assert_eq!(
        progress.bytes(),
        (plan.size(), plan.size()),
        "the damaged try is not counted"
    );
    assert!(names(&root, NEWER).is_empty());
}

#[test]
fn a_bundle_that_never_comes_whole_leaves_the_game_on_its_version() {
    let cases: [(&str, Vec<Route>); 3] = [
        (
            "damaged twice",
            vec![
                bundle_route(&patch(), 200, b"wrong bytes, same length".to_vec()),
                bundle_route(&patch(), 200, b"wrong bytes, same length".to_vec()),
            ],
        ),
        ("not there", Vec::new()),
        (
            "too long",
            vec![
                bundle_route(&patch(), 200, [&patch().data[..], b"!"].concat()),
                bundle_route(&patch(), 200, [&patch().data[..], b"!"].concat()),
            ],
        ),
    ];
    for (i, (what, mut routes)) in cases.into_iter().enumerate() {
        let root = shipped_game(&format!("update-never-{i}"));
        routes.push(bundle_route(&map(), 200, map().data));
        let (plan, _) = planned(&root, routes, 3);
        match download(&root, &plan, &Progress::default(), WAIT) {
            Err(UpdateError::Bundle { name, .. }) => assert_eq!(name, "codepatch.bundle", "{what}"),
            other => panic!("{what}: {other:?}"),
        }
        assert_eq!(
            Content::of(&root).version().unwrap().as_deref(),
            Some(SHIPPED),
            "{what}"
        );
        assert!(
            names(&root, NEWER).contains(&"codepatch.bundle".to_owned()),
            "{what}"
        );
    }
}

#[test]
fn a_paused_update_keeps_what_came_and_goes_on_from_there() {
    let root = shipped_game("update-pause");
    // Paused before it begins: nothing comes, the version stays.
    let (plan, _) = planned(
        &root,
        vec![
            bundle_route(&patch(), 200, patch().data),
            bundle_route(&map(), 200, map().data),
        ],
        2,
    );
    let progress = Progress::default();
    progress.stop();
    assert_eq!(
        download(&root, &plan, &progress, WAIT).err(),
        Some(UpdateError::Stopped)
    );
    assert_eq!(progress.bytes().0, 0);
    assert_eq!(
        Content::of(&root).version().unwrap().as_deref(),
        Some(SHIPPED)
    );
    assert_eq!(names(&root, NEWER).len(), 2);
    // One bundle comes some other way (an earlier update): the next plan lists the rest only.
    let record = map().record();
    let mut incoming = Content::of(&root).receive(&record).unwrap();
    std::io::Write::write_all(&mut incoming, &map().data).unwrap();
    incoming.finish().unwrap();
    let (plan, _) = planned(&root, vec![bundle_route(&patch(), 200, patch().data)], 1);
    let rest: Vec<_> = plan.missing().iter().map(|b| b.name.as_str()).collect();
    assert_eq!(rest, ["codepatch.bundle"]);
    download(&root, &plan, &Progress::default(), WAIT).unwrap();
    assert_eq!(
        Content::of(&root).version().unwrap().as_deref(),
        Some(NEWER)
    );
}

#[test]
fn update_errors_say_what_to_do() {
    assert_eq!(UpdateError::Stopped.text(), msg::update_paused());
    assert_eq!(UpdateError::ManifestHash.text(), msg::update_bad_list());
    assert_eq!(UpdateError::Busy(WAIT).text(), msg::update_busy());
    assert_eq!(
        UpdateError::Reply("x".into()).text(),
        msg::update_bad_reply()
    );
    assert_eq!(
        english(
            &UpdateError::Bundle {
                name: "map.bundle".into(),
                detail: "d".into()
            }
            .text()
        ),
        "map.bundle came damaged twice. Try again later."
    );
    assert_eq!(
        english(&UpdateError::Unreachable("refused".into()).text()),
        "The update files did not come: refused"
    );
}

#[test]
fn sizes_read_as_kb_mb_and_gb() {
    for (bytes, want) in [
        (0, "0 KB"),
        (1, "1 KB"),
        (1024, "1 KB"),
        (1025, "2 KB"),
        (1024 * 1024 - 1, "1024 KB"),
        (1024 * 1024, "1.0 MB"),
        (356_745_216, "340.2 MB"),
        (3 * 1024 * 1024 * 1024, "3.0 GB"),
    ] {
        assert_eq!(size_text(bytes), want, "{bytes}");
    }
}

// Paths are never left half-written.

#[test]
fn no_part_file_stays_after_a_failed_update() {
    let root = shipped_game("update-no-part");
    let (plan, _) = planned(&root, Vec::new(), 4); // Both not there, twice.
    download(&root, &plan, &Progress::default(), WAIT).unwrap_err();
    let cache = root.join("launcher_Data/yoo/DefaultPackage/CacheFiles");
    let parts = walk(&cache)
        .into_iter()
        .filter(|p| p.ends_with("__data.part"))
        .count();
    assert_eq!(parts, 0);
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn a_part_file_from_before_is_replaced() {
    let root = shipped_game("update-old-part");
    let hash = patch().record().hash;
    let dir = root
        .join("launcher_Data/yoo/DefaultPackage/CacheFiles")
        .join(&hash[..2])
        .join(&hash);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("__data.part"), b"left by a crash").unwrap();
    let (plan, _) = planned(
        &root,
        vec![
            bundle_route(&patch(), 200, patch().data),
            bundle_route(&map(), 200, map().data),
        ],
        2,
    );
    download(&root, &plan, &Progress::default(), WAIT).unwrap();
    assert!(!dir.join("__data.part").exists());
    assert_eq!(fs::read(dir.join("__data")).unwrap(), patch().data);
}

// Going on from where a download stopped.

/// What the test update host does with one request for the map bundle.
#[derive(Debug, Clone, Copy)]
enum Answer {
    /// The bytes asked for: all of them (200), or the range (206).
    AsAsked,
    /// 200 with the whole bundle's length, then the connection closes after this many bytes.
    CutAfter(usize),
    /// As asked, but nothing more after this many bytes, the connection left open.
    SilentAfter(usize),
    /// 200 with the whole bundle, whatever range was asked (a host without ranges).
    Whole,
    /// 206 starting at this byte, whatever was asked.
    StartingAt(usize),
    /// Only this status, no body.
    Status(u16),
}

/// A request the test host received for the map bundle: its `Range` header, if any.
type Asked = Vec<Option<String>>;

/// The path that ends a [`RangedHost`] (no update file is named so).
const STOP: &str = "/stop";

/// An update host on its own port, serving until [`RangedHost::asked`].
struct RangedHost {
    port: u16,
    handle: std::thread::JoinHandle<Asked>,
}

impl RangedHost {
    /// Stops the host; what each map request asked for, in order.
    fn asked(self) -> Asked {
        use std::io::Write;
        let mut s = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.write_all(format!("GET {STOP} HTTP/1.1\r\n\r\n").as_bytes())
            .unwrap();
        self.handle.join().unwrap()
    }
}

/// An update host: the newer manifest and its hash, the patch whole, and the map answered
/// request by request as `answers` says (then as asked).
fn ranged_host(answers: Vec<Answer>) -> RangedHost {
    use std::io::{BufRead, BufReader, Write};
    let bytes = content_manifest(NEWER, &newer());
    let mut files = manifest_routes(&bytes);
    files.push(bundle_route(&patch(), 200, patch().data));
    let map_path = bundle_route(&map(), 200, Vec::new()).0;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let mut answers = answers.into_iter();
        let mut asked = Vec::new();
        let mut silent = Vec::new();
        loop {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
            if path == STOP {
                break;
            }
            let mut range = None;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("range")
                {
                    range = Some(value.trim().to_owned());
                }
            }
            let mut out = stream;
            let send = |out: &mut std::net::TcpStream, status: &str, extra: &str, body: &[u8]| {
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                    body.len()
                );
                let _ = out.write_all(head.as_bytes());
                let _ = out.write_all(body);
            };
            if path != map_path {
                match files.iter().find(|(p, _, _)| path.ends_with(p.as_str())) {
                    Some((_, _, body)) => send(&mut out, "200 OK", "", body),
                    None => send(&mut out, "404 Not Found", "", b""),
                }
                continue;
            }
            let data = map().data;
            let from = range
                .as_deref()
                .and_then(|r| r.strip_prefix("bytes="))
                .and_then(|r| r.strip_suffix('-'))
                .and_then(|n| n.parse::<usize>().ok());
            asked.push(range);
            let ranged = |out: &mut std::net::TcpStream, at: usize| {
                let extra = format!(
                    "Content-Range: bytes {at}-{}/{}\r\n",
                    data.len() - 1,
                    data.len()
                );
                send(out, "206 Partial Content", &extra, &data[at..]);
            };
            match answers.next().unwrap_or(Answer::AsAsked) {
                Answer::AsAsked => match from {
                    Some(at) if at < data.len() => ranged(&mut out, at),
                    Some(_) => send(&mut out, "416 Range Not Satisfiable", "", b""),
                    None => send(&mut out, "200 OK", "", &data),
                },
                Answer::CutAfter(n) => {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    );
                    let _ = out.write_all(head.as_bytes());
                    let _ = out.write_all(&data[..n]);
                    let _ = out.shutdown(std::net::Shutdown::Both);
                }
                Answer::SilentAfter(n) => {
                    let at = from.unwrap_or(0);
                    let (size, left) = (data.len(), data.len() - at);
                    let head = match from {
                        None => format!("HTTP/1.1 200 OK\r\nContent-Length: {left}\r\n\r\n"),
                        Some(_) => format!(
                            "HTTP/1.1 206 X\r\nContent-Length: {left}\r\n\
                             Content-Range: bytes {at}-{}/{size}\r\n\r\n",
                            size - 1
                        ),
                    };
                    let _ = out.write_all(head.as_bytes());
                    let _ = out.write_all(&data[at..at + n]);
                    silent.push(out);
                }
                Answer::Whole => send(&mut out, "200 OK", "", &data),
                Answer::StartingAt(at) => ranged(&mut out, at),
                Answer::Status(code) => send(&mut out, &format!("{code} X"), "", b""),
            }
        }
        asked
    });
    RangedHost { port, handle }
}

fn map_part(root: &Path) -> PathBuf {
    let hash = map().record().hash;
    root.join("launcher_Data/yoo/DefaultPackage/CacheFiles")
        .join(&hash[..2])
        .join(&hash)
        .join("__data.part")
}

/// Plans the newer content from a ranged host answering the map as `answers` says, then
/// downloads it; the map's requests are what the host saw.
fn update_from(root: &Path, answers: Vec<Answer>) -> (Result<(), UpdateError>, Asked) {
    let host = ranged_host(answers);
    let plan = plan(root, &served(host.port), WAIT).unwrap();
    let done = download(root, &plan, &Progress::default(), WAIT);
    (done, host.asked())
}

#[test]
fn a_cut_off_download_goes_on_from_where_it_stopped() {
    let root = shipped_game("update-resume-cut");
    let (done, asked) = update_from(&root, vec![Answer::CutAfter(50_000)]);
    assert_eq!(done, Ok(()), "the second try finishes it");
    assert_eq!(
        asked,
        [None, Some("bytes=50000-".into())],
        "only the rest asked for"
    );
    assert!(names(&root, NEWER).is_empty());
    assert!(!map_part(&root).exists());
    assert_eq!(
        Content::of(&root).version().unwrap().as_deref(),
        Some(NEWER)
    );
}

#[test]
fn a_part_left_by_an_earlier_update_is_gone_on_from() {
    let root = shipped_game("update-resume-part");
    fs::create_dir_all(map_part(&root).parent().unwrap()).unwrap();
    fs::write(map_part(&root), &map().data[..120_000]).unwrap();
    let host = ranged_host(vec![]);
    let plan = plan(&root, &served(host.port), WAIT).unwrap();
    let progress = Progress::default();
    download(&root, &plan, &progress, WAIT).unwrap();
    assert_eq!(host.asked(), [Some("bytes=120000-".into())]);
    assert_eq!(
        progress.bytes(),
        (plan.size(), plan.size()),
        "the kept bytes count as done"
    );
    assert!(names(&root, NEWER).is_empty());
}

#[test]
fn a_whole_part_is_not_asked_for_again() {
    let root = shipped_game("update-resume-whole");
    fs::create_dir_all(map_part(&root).parent().unwrap()).unwrap();
    fs::write(map_part(&root), map().data).unwrap();
    // No request for the map.
    let host = ranged_host(vec![]);
    let plan = plan(&root, &served(host.port), WAIT).unwrap();
    download(&root, &plan, &Progress::default(), WAIT).unwrap();
    assert!(host.asked().is_empty());
    assert!(names(&root, NEWER).is_empty());
}

#[test]
fn a_host_without_ranges_sends_the_whole_bundle_again() {
    let root = shipped_game("update-resume-no-ranges");
    fs::create_dir_all(map_part(&root).parent().unwrap()).unwrap();
    fs::write(map_part(&root), &map().data[..1000]).unwrap();
    let (done, asked) = update_from(&root, vec![Answer::Whole]);
    assert_eq!(done, Ok(()));
    assert_eq!(asked, [Some("bytes=1000-".into())]);
    assert!(names(&root, NEWER).is_empty(), "started over, not appended");
}

#[test]
fn an_answer_that_is_not_the_rest_starts_the_bundle_over() {
    for (what, answer) in [
        ("a range from elsewhere", Answer::StartingAt(10)),
        ("a range past the end", Answer::Status(416)),
    ] {
        let root = shipped_game(&format!("update-resume-wrong-{}", what.len()));
        fs::create_dir_all(map_part(&root).parent().unwrap()).unwrap();
        fs::write(map_part(&root), &map().data[..1000]).unwrap();
        let (done, asked) = update_from(&root, vec![answer]);
        assert_eq!(done, Ok(()), "{what}: the second try starts over");
        assert_eq!(asked, [Some("bytes=1000-".into()), None], "{what}");
        assert!(names(&root, NEWER).is_empty(), "{what}");
    }
}

#[test]
fn a_part_with_wrong_bytes_is_thrown_away_and_fetched_whole() {
    let root = shipped_game("update-resume-wrong-bytes");
    fs::create_dir_all(map_part(&root).parent().unwrap()).unwrap();
    fs::write(map_part(&root), vec![1u8; 1000]).unwrap(); // Wrong bytes: the map is all 9s
    let (done, asked) = update_from(&root, vec![]);
    assert_eq!(done, Ok(()));
    assert_eq!(
        asked,
        [Some("bytes=1000-".into()), None],
        "whole the second time"
    );
    assert!(names(&root, NEWER).is_empty());
}

#[test]
fn a_refused_file_keeps_what_came_for_the_next_update() {
    let root = shipped_game("update-resume-keep");
    fs::create_dir_all(map_part(&root).parent().unwrap()).unwrap();
    fs::write(map_part(&root), &map().data[..1000]).unwrap();
    // The host refuses it both tries: the update stops, the part stays for next time.
    let (done, asked) = update_from(&root, vec![Answer::Status(403), Answer::Status(403)]);
    assert!(matches!(done, Err(UpdateError::Bundle { .. })), "{done:?}");
    assert_eq!(asked.len(), 2);
    assert_eq!(fs::read(map_part(&root)).unwrap(), &map().data[..1000]);
    // The next update goes on from it.
    let (done, asked) = update_from(&root, vec![]);
    assert_eq!(done, Ok(()));
    assert_eq!(asked, [Some("bytes=1000-".into())]);
}

// A lost connection is no failure: the download goes on by itself.

#[test]
fn a_connection_lost_again_and_again_only_costs_the_rest() {
    let root = shipped_game("update-lost-often");
    let began = Instant::now();
    let host = ranged_host(vec![
        Answer::CutAfter(10_000),
        Answer::SilentAfter(20_000),
        Answer::SilentAfter(1),
        Answer::SilentAfter(5_000),
    ]);
    let plan = plan(&root, &served(host.port), WAIT).unwrap();
    let progress = Progress::default();
    download(&root, &plan, &progress, Duration::from_millis(300)).unwrap();
    let from = |n: u32| Some(format!("bytes={n}-"));
    assert_eq!(
        host.asked(),
        [None, from(10_000), from(30_000), from(30_001), from(35_001)]
    );
    assert_eq!(progress.bytes(), (plan.size(), plan.size()));
    assert_eq!(progress.arrived(), None, "nothing is asked for any more");
    assert!(names(&root, NEWER).is_empty());
    // A silent connection costs its limit, and one that brought something no wait.
    let took = began.elapsed();
    assert!(took < Duration::from_secs(4), "{took:?}");
}

#[test]
fn a_host_in_trouble_is_asked_again_after_growing_waits() {
    let root = shipped_game("update-host-trouble");
    let began = Instant::now();
    let answers = [500, 503].map(Answer::Status).to_vec();
    let (done, asked) = update_from(&root, answers);
    assert_eq!(done, Ok(()));
    assert_eq!(asked, [None, None, None]);
    let took = began.elapsed();
    assert!(took >= Duration::from_secs(3), "1 s, then 2 s: {took:?}");
}

#[test]
fn a_refused_file_ends_the_wait_for_another() {
    let root = shipped_game("update-lost-refused");
    // The map's host is in trouble for good; the patch is not there.
    let trouble = (0..20).map(|_| bundle_route(&map(), 503, Vec::new()));
    let (plan, _) = planned(&root, trouble.collect(), 40);
    let began = Instant::now();
    match download(&root, &plan, &Progress::default(), WAIT) {
        Err(UpdateError::Bundle { name, .. }) => assert_eq!(name, "codepatch.bundle"),
        other => panic!("{other:?}"),
    }
    let took = began.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn a_download_without_connection_can_be_paused() {
    let root = shipped_game("update-lost-pause");
    let host = ranged_host(vec![]);
    let plan = plan(&root, &served(host.port), WAIT).unwrap();
    host.asked(); // Gone from here on.
    fs::create_dir_all(map_part(&root).parent().unwrap()).unwrap();
    fs::write(map_part(&root), &map().data[..1000]).unwrap();
    let progress = Progress::default();
    let done = std::thread::scope(|scope| {
        let going = scope.spawn(|| download(&root, &plan, &progress, WAIT));
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!going.is_finished(), "it keeps trying");
        progress.stop();
        let asked = Instant::now();
        let done = going.join().unwrap();
        assert!(asked.elapsed() < Duration::from_secs(1), "at once");
        done
    });
    assert_eq!(done, Err(UpdateError::Stopped));
    assert_eq!(fs::read(map_part(&root)).unwrap(), &map().data[..1000]);
    assert_eq!(
        Content::of(&root).version().unwrap().as_deref(),
        Some(SHIPPED)
    );
}
