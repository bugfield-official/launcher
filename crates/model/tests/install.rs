//! Installing the game from a server's update host.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{SDK_LOGIN, UPDATES, english, scratch};
use launcher_core::chunks::CHUNKS;
use launcher_core::content::{Content, Manifest};
use launcher_core::install::{GAME_EXE, MARKER, under_way};
use launcher_core::testing::{TestBundle, content_manifest, game_chunks};
use launcher_core::{GameFolder, SdkLogin};
use launcher_model::account::Served;
use launcher_model::install::{InstallError, Source, free_space, install, repair, update};
use launcher_model::launch::prepare;
use launcher_model::msg;
use launcher_model::speed::SpeedLimit;
use launcher_model::update::{Progress, Readiness, UpdateError, plan, readiness};

const BUILD: &str = "2026-10-24-12-00-58";
const NEWER: &str = "2026-11-25-12-00-00";
const WAIT: Duration = Duration::from_secs(5);
const PLENTY: u64 = u64::MAX;
/// Room asked for beside the game.
const SPARE: u64 = 1024 * 1024 * 1024;
/// The size of the game's chunks here.
const CHUNK: usize = 100_000;
/// The size of its chunks where a small game is mended.
const SMALL: usize = 500;

/// The game's files: the executable shares the first of four chunks with the data file, which
/// runs into the last one.
fn game() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        (GAME_EXE, b"the game".to_vec()),
        (CLIENT, (0..300_000).map(|i| (i / 1000) as u8).collect()),
        ("launcher_Data/a b/文件+1.txt", b"a name to encode".to_vec()),
        ("launcher_Data/empty.txt", Vec::new()),
    ]
}

fn size() -> u64 {
    game().iter().map(|(_, d)| d.len() as u64).sum()
}

fn list(build: &str) -> String {
    game_chunks(build, &game(), CHUNK).0
}

/// What the host has of `files`: their list, and their chunks of `size` bytes.
fn served_files<P: std::fmt::Display>(
    files: &[(P, Vec<u8>)],
    size: usize,
) -> Vec<(String, Vec<u8>)> {
    let (list, mut there) = game_chunks(BUILD, files, size);
    there.push(("files.txt".into(), list.into_bytes()));
    there
}

/// The game's chunk `number`: its name on the host, and its bytes.
fn chunk(number: usize) -> (String, Vec<u8>) {
    game_chunks(BUILD, &game(), CHUNK).1.remove(number)
}

/// What the host sends for a path: the whole file, only its first bytes before it hangs up, or
/// another status.
enum Answer {
    Whole(Vec<u8>),
    Cut(Vec<u8>, usize),
    Status(u16),
    /// The whole file, whatever part was asked for.
    NoRanges(Vec<u8>),
    /// Status 429 with this `Retry-After`.
    Busy(&'static str),
}

/// An update host with byte ranges, as R2 serves them.
struct Host {
    port: u16,
    asked: Arc<Mutex<Vec<Asked>>>,
}

/// A path asked for, with the first byte wanted and, where one was named, the last.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    path: String,
    from: u64,
    to: Option<u64>,
}

impl Host {
    /// `change` answers a path (decoded, with how often it was asked for before); none: 404.
    fn answering(change: impl Fn(&str, usize) -> Option<Answer> + Send + 'static) -> Host {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked: Arc<Mutex<Vec<Asked>>> = Arc::default();
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let stream = stream.unwrap();
                let mut wanted = request(&stream);
                if let Some(path) = wanted.path.strip_prefix(&format!("/Game/{BUILD}/")) {
                    wanted.path = path.to_owned();
                }
                let path = wanted.path.clone();
                let mut log = log.lock().unwrap();
                let before = log.iter().filter(|a| a.path == path).count();
                log.push(wanted.clone());
                drop(log);
                let answer = change(&path, before).unwrap_or(Answer::Status(404));
                send(stream, &wanted, answer);
            }
        });
        Host { port, asked }
    }

    /// A host of the game; `change` may answer a path otherwise.
    fn new(change: impl Fn(&str, usize) -> Option<Answer> + Send + 'static) -> Host {
        Host::holding(served_files(&game(), CHUNK), change)
    }

    fn usual() -> Host {
        Host::new(|_, _| None)
    }

    /// A host of `there`, each at its path; `change` as in [`Host::new`].
    fn holding(
        there: Vec<(String, Vec<u8>)>,
        change: impl Fn(&str, usize) -> Option<Answer> + Send + 'static,
    ) -> Host {
        Host::answering(move |path, before| {
            change(path, before).or_else(|| {
                let (_, data) = there.iter().find(|(p, _)| p == path)?;
                Some(Answer::Whole(data.clone()))
            })
        })
    }

    fn served(&self) -> Served {
        Served {
            build: Some(BUILD.into()),
            content: None,
            updates: Some(format!("http://127.0.0.1:{}/Resources", self.port)),
        }
    }

    fn source(&self) -> Source {
        Source::fetch(&self.served(), WAIT).unwrap()
    }

    /// What was asked for so far, the list left out.
    fn files(&self) -> Vec<Asked> {
        let asked = self.asked.lock().unwrap();
        (asked.iter())
            .filter(|a| a.path != "files.txt")
            .cloned()
            .collect()
    }

    /// The first bytes wanted of `path`, in the order asked.
    fn starts(&self, path: &str) -> Vec<u64> {
        (self.files().iter())
            .filter(|a| a.path == path)
            .map(|a| a.from)
            .collect()
    }

    fn forget(&self) {
        self.asked.lock().unwrap().clear();
    }
}

/// What a request asks for, its path decoded.
fn request(stream: &TcpStream) -> Asked {
    let mut lines = BufReader::new(stream).lines().map(Result::unwrap);
    let line = lines.next().unwrap();
    let raw = line.split(' ').nth(1).unwrap().as_bytes();
    let (mut path, mut i) = (Vec::new(), 0);
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = std::str::from_utf8(&raw[i + 1..i + 3]).unwrap();
            path.push(u8::from_str_radix(hex, 16).unwrap());
            i += 3;
        } else {
            assert!(raw[i].is_ascii_graphic() && raw[i] != b'+', "sent bare");
            path.push(raw[i]);
            i += 1;
        }
    }
    let range = lines.take_while(|l| !l.is_empty()).find_map(|l| {
        let l = l.to_ascii_lowercase();
        let (from, to) = l.strip_prefix("range: bytes=")?.split_once('-')?;
        Some((from.parse().unwrap(), to.parse().ok()))
    });
    let (from, to) = range.unwrap_or((0, None));
    Asked {
        path: String::from_utf8(path).unwrap(),
        from,
        to,
    }
}

fn send(mut stream: TcpStream, wanted: &Asked, answer: Answer) {
    let nothing = |stream: &mut TcpStream, head: String| {
        let _ = write!(
            stream,
            "HTTP/1.1 {head}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        );
    };
    let ranged = wanted.from > 0 || wanted.to.is_some();
    let (body, up_to, ranged) = match answer {
        Answer::Whole(body) => (body, usize::MAX, ranged),
        Answer::Cut(body, up_to) => (body, up_to, ranged),
        Answer::NoRanges(body) => (body, usize::MAX, false),
        Answer::Busy(wait) => {
            return nothing(&mut stream, format!("429 X\r\nretry-after: {wait}"));
        }
        Answer::Status(status) => return nothing(&mut stream, format!("{status} X")),
    };
    let (at, end) = match ranged {
        true => {
            let last = wanted.to.map_or(body.len(), |to| to as usize + 1);
            (wanted.from as usize, last.min(body.len()))
        }
        false => (0, body.len()),
    };
    let head = match ranged {
        true => format!(
            "206 Partial Content\r\ncontent-range: bytes {at}-{}/{}",
            end - 1,
            body.len()
        ),
        false => "200 OK".into(),
    };
    // The launcher may have hung up (a pause); that is not this host's failure.
    let _ = write!(
        stream,
        "HTTP/1.1 {head}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        end - at
    );
    let up_to = up_to.min(end);
    let _ = stream.write_all(&body[at.min(up_to)..up_to]);
}

fn assert_installed(folder: &Path) {
    for (path, data) in game() {
        assert_eq!(fs::read(folder.join(path)).unwrap(), data, "{path}");
    }
    assert!(!folder.join(MARKER).exists(), "ended");
    assert!(!folder.join(CHUNKS).exists(), "cleared up");
}

/// Under way: the marker stays and the folder is no game yet.
fn assert_under_way(folder: &Path) {
    assert_eq!(under_way(folder).as_deref(), Some(BUILD));
    assert!(!folder.join(GAME_EXE).exists());
}

#[test]
fn the_whole_game_arrives_in_its_chunks() {
    let folder = scratch("install-whole").join("new");
    let host = Host::usual();
    let source = host.source();
    assert_eq!((source.build(), source.size()), (BUILD, size()));
    let progress = Progress::default();
    install(&folder, &source, PLENTY, &progress, WAIT).unwrap();
    assert_installed(&folder);
    assert_eq!(progress.bytes(), (size(), size()));
    let mut asked = host.files();
    asked.sort_by(|a, b| a.path.cmp(&b.path));
    let mut chunks: Vec<Asked> = (0..4)
        .map(|number| Asked {
            path: chunk(number).0,
            from: 0,
            to: None,
        })
        .collect();
    chunks.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(asked, chunks, "each once, and whole");
}

#[test]
fn a_whole_game_asks_for_nothing_more() {
    let folder = scratch("install-again");
    let host = Host::usual();
    install(&folder, &host.source(), PLENTY, &Progress::default(), WAIT).unwrap();
    host.forget();
    let progress = Progress::default();
    install(&folder, &host.source(), PLENTY, &progress, WAIT).unwrap();
    assert!(host.files().is_empty());
    assert_eq!(progress.bytes(), (size(), size()));
    assert_installed(&folder);
}

#[test]
fn a_paused_install_goes_on_where_it_stopped() {
    let folder = scratch("install-pause");
    let progress = Arc::new(Progress::default());
    let asked_to_stop = progress.clone();
    let third = chunk(2).0;
    let host = Host::new(move |path, before| {
        (path == third && before == 0).then(|| {
            asked_to_stop.stop();
            Answer::Cut(chunk(2).1, 40_000)
        })
    });
    let paused = install(&folder, &host.source(), PLENTY, &progress, WAIT);
    assert!(matches!(
        paused,
        Err(InstallError::Download(UpdateError::Stopped))
    ));
    assert_under_way(&folder);
    let whole: Vec<String> = (fs::read_dir(folder.join(CHUNKS)).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.ends_with(".bugfield-part"))
        .filter_map(|name| Some(format!("{}.chunk", name.split_once('-')?.0)))
        .collect();
    host.forget();
    let progress = Progress::default();
    install(&folder, &host.source(), PLENTY, &progress, WAIT).unwrap();
    assert_installed(&folder);
    assert_eq!(progress.bytes(), (size(), size()));
    let again = host.files();
    assert!(again.iter().any(|a| a.path == chunk(2).0));
    assert!(again.iter().all(|a| !whole.contains(&a.path)), "{again:?}");
}

/// The game is 300 KB: at 400 KB a second it takes most of a second, however many files come at
/// once.
#[test]
fn an_install_keeps_to_the_download_limit() {
    let folder = scratch("install-limited");
    let host = Host::usual();
    let speed = Arc::new(SpeedLimit::default());
    speed.set(Some(400_000));
    let progress = Progress::limited(speed);
    let begun = Instant::now();
    install(&folder, &host.source(), PLENTY, &progress, WAIT).unwrap();
    let took = begun.elapsed();
    assert!(took > Duration::from_millis(600), "{took:?}");
    assert_installed(&folder);
    assert_eq!(progress.bytes(), (size(), size()));
}

/// Slowed to a crawl, an install still pauses at once, and goes on from there.
#[test]
fn a_slowed_install_pauses_at_once_and_goes_on() {
    let folder = scratch("install-limited-pause");
    let host = Host::usual();
    let source = host.source();
    let speed = Arc::new(SpeedLimit::default());
    speed.set(Some(1000));
    let progress = Progress::limited(speed);
    std::thread::scope(|scope| {
        let paused = scope.spawn(|| install(&folder, &source, PLENTY, &progress, WAIT));
        let patience = Instant::now() + Duration::from_secs(10);
        while progress.bytes().0 == 0 {
            assert!(Instant::now() < patience, "nothing came");
            std::thread::sleep(Duration::from_millis(5));
        }
        let asked = Instant::now();
        progress.stop();
        assert!(matches!(
            paused.join().unwrap(),
            Err(InstallError::Download(UpdateError::Stopped))
        ));
        assert!(asked.elapsed() < Duration::from_secs(2));
    });
    assert_under_way(&folder);
    install(&folder, &source, PLENTY, &Progress::default(), WAIT).unwrap();
    assert_installed(&folder);
}

#[test]
fn a_connection_cut_part_way_asks_for_the_rest() {
    let folder = scratch("install-cut");
    let second = chunk(1).0;
    let host = Host::new(move |path, before| {
        (path == second && before == 0).then(|| Answer::Cut(chunk(1).1, 40_000))
    });
    let progress = Progress::default();
    install(&folder, &host.source(), PLENTY, &progress, WAIT).unwrap();
    assert_installed(&folder);
    assert_eq!(progress.bytes(), (size(), size()), "no byte counted twice");
    assert_eq!(host.starts(&chunk(1).0), [0, 40_000]);
}

#[test]
fn a_host_without_ranges_sends_the_chunk_again() {
    let folder = scratch("install-no-ranges");
    let second = chunk(1).0;
    let host = Host::new(move |path, before| {
        (path == second).then(|| match before {
            0 => Answer::Cut(chunk(1).1, 40_000),
            _ => Answer::NoRanges(chunk(1).1),
        })
    });
    let progress = Progress::default();
    install(&folder, &host.source(), PLENTY, &progress, WAIT).unwrap();
    assert_installed(&folder);
    assert_eq!(progress.bytes(), (size(), size()), "no byte counted twice");
}

#[test]
fn a_chunk_that_comes_wrong_twice_ends_the_install() {
    let folder = scratch("install-wrong");
    let second = chunk(1).0;
    let host = Host::new(move |path, _| (path == second).then(|| Answer::Whole(vec![8; CHUNK])));
    let failed = install(&folder, &host.source(), PLENTY, &Progress::default(), WAIT);
    let Err(InstallError::Download(UpdateError::Bundle { name, .. })) = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(name, chunk(1).0);
    assert_eq!(times(&host, &name), 2);
    assert_under_way(&folder);
    assert!(!folder.join(CLIENT).exists());
    // The host mended, the same folder is gone on with.
    let mended = Host::usual();
    install(
        &folder,
        &mended.source(),
        PLENTY,
        &Progress::default(),
        WAIT,
    )
    .unwrap();
    assert_installed(&folder);
}

#[test]
fn a_list_that_disagrees_with_its_chunks_ends_the_install() {
    let folder = scratch("install-disagree");
    let lie = |text: String| {
        let line = text.lines().find(|l| l.ends_with(CLIENT)).unwrap();
        let wrong = format!("{}{}", "0".repeat(64), &line[64..]);
        text.replace(line, &wrong).into_bytes()
    };
    let host =
        Host::new(move |path, _| (path == "files.txt").then(|| Answer::Whole(lie(list(BUILD)))));
    let failed = install(&folder, &host.source(), PLENTY, &Progress::default(), WAIT);
    let Err(InstallError::Download(UpdateError::Bundle { name, .. })) = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(name, CLIENT);
    assert_eq!(times(&host, &chunk(1).0), 2, "its chunks came once more");
    assert_under_way(&folder);
    assert!(!folder.join(CLIENT).exists());
}

#[test]
fn a_disk_too_small_is_left_as_it_is() {
    let folder = scratch("install-room").join("new");
    let host = Host::usual();
    let need = size() + SPARE;
    let with = |free| install(&folder, &host.source(), free, &Progress::default(), WAIT);
    let failed = with(need - 1);
    assert!(
        matches!(failed, Err(InstallError::NoRoom { need: n, free }) if (n, free) == (need, need - 1)),
        "{failed:?}"
    );
    assert!(!folder.exists());
    assert!(host.files().is_empty());
    with(need).unwrap();
    // With the game there only the spare room is asked for.
    with(SPARE).unwrap();
}

#[test]
fn the_room_needed_leaves_out_what_came() {
    let folder = scratch("install-room-kept");
    let (host, progress) = (Host::usual(), Progress::default());
    let source = host.source();
    fs::create_dir_all(folder.join(CHUNKS)).unwrap();
    let (name, data) = chunk(1);
    let held = format!("{}-0-{CHUNK}", &name[..64]);
    fs::write(folder.join(CHUNKS).join(held), data).unwrap();
    let need = size() - CHUNK as u64 + SPARE;
    let failed = install(&folder, &source, need - 1, &progress, WAIT);
    assert!(
        matches!(failed, Err(InstallError::NoRoom { need: n, .. }) if n == need),
        "{failed:?}"
    );
    install(&folder, &source, need, &progress, WAIT).unwrap();
    assert_installed(&folder);
    assert_eq!(times(&host, &name), 0);
}

// A host that limits requests.

#[test]
fn a_busy_host_is_waited_for() {
    let folder = scratch("install-busy");
    let second = chunk(1).0;
    let host = Host::new(move |path, before| {
        // More often than a file is tried, and once after a part of it came.
        (path == second).then(|| match before {
            0 => Answer::Cut(chunk(1).1, 40_000),
            1..5 => Answer::Busy("0"),
            _ => Answer::Whole(chunk(1).1),
        })
    });
    let progress = Progress::default();
    install(&folder, &host.source(), PLENTY, &progress, WAIT).unwrap();
    assert_installed(&folder);
    assert_eq!(progress.bytes(), (size(), size()), "no byte counted twice");
    let again = [40_000; 5];
    assert_eq!(host.starts(&chunk(1).0), [&[0], &again[..]].concat());
}

#[test]
fn a_host_that_stays_busy_ends_the_install_for_now() {
    let folder = scratch("install-busy-on");
    let second = chunk(1).0;
    let host = Host::new(move |path, _| (path == second).then_some(Answer::Busy("0")));
    let failed = install(&folder, &host.source(), PLENTY, &Progress::default(), WAIT);
    assert!(
        matches!(failed, Err(InstallError::Download(UpdateError::Busy(_)))),
        "{failed:?}"
    );
    assert_eq!(times(&host, &chunk(1).0), 11);
    assert_under_way(&folder);
}

#[test]
fn a_wait_ends_when_the_player_pauses() {
    let folder = scratch("install-busy-pause");
    let progress = Arc::new(Progress::default());
    let asked_to_stop = progress.clone();
    let second = chunk(1).0;
    let host = Host::new(move |path, _| {
        (path == second).then(|| {
            asked_to_stop.stop();
            Answer::Busy("60")
        })
    });
    let began = std::time::Instant::now();
    let paused = install(&folder, &host.source(), PLENTY, &progress, WAIT);
    assert!(
        matches!(paused, Err(InstallError::Download(UpdateError::Stopped))),
        "{paused:?}"
    );
    assert!(began.elapsed() < Duration::from_secs(30));
    assert_under_way(&folder);
}

#[test]
fn a_busy_host_still_offers_the_game() {
    for (says, waits) in [
        (Some("7"), 7),
        (Some("3600"), 60),
        (Some("Wed, 21 Oct 2015 07:28:00 GMT"), 10),
        (None, 10),
    ] {
        let host = Host::new(move |path, _| {
            (path == "files.txt").then_some(says.map_or(Answer::Status(429), Answer::Busy))
        });
        let failed = Source::fetch(&host.served(), WAIT).unwrap_err();
        let wait = Duration::from_secs(waits);
        assert!(
            matches!(failed, InstallError::Download(UpdateError::Busy(w)) if w == wait),
            "{failed:?}"
        );
    }
}

// The server's content, installed along.

/// A bundle the build brings, which the newer content still has.
fn shipped() -> TestBundle {
    TestBundle::new("ui.bundle", vec![1; 5_000])
}

fn patch() -> TestBundle {
    TestBundle::new("codepatch.bundle", vec![2; 40_000])
}

fn map() -> TestBundle {
    TestBundle::new("map.bundle", vec![3; 60_000])
}

/// What a game with the newer content weighs: the files, the shipped bundle, the two newer ones.
fn newer_size() -> u64 {
    size() + 5_000 + 40_000 + 60_000
}

fn bundle_path(b: &TestBundle) -> String {
    format!("/Resources/{BUILD}/{}.bundle", b.record().hash)
}

/// The update host's two list files for the newer content made of `bundles`.
fn content_lists(bundles: &[TestBundle]) -> [(String, Vec<u8>); 2] {
    let manifest = content_manifest(NEWER, bundles);
    let at = |name: String| format!("/Resources/{BUILD}/{name}");
    [
        (
            at(Manifest::hash_file_name(NEWER)),
            Manifest::hash_of(&manifest).into_bytes(),
        ),
        (at(Manifest::file_name(NEWER)), manifest),
    ]
}

/// A host with [`shipped`] among the game's files and the newer content (the map listed twice,
/// as one bundle file) in its update files.
fn newer_host(change: impl Fn(&str, usize) -> Option<Answer> + Send + 'static) -> Host {
    let mut files: Vec<(String, Vec<u8>)> = (game().into_iter())
        .map(|(path, data)| (path.to_owned(), data))
        .collect();
    files.push((shipped().record().shipped_path(), vec![1; 5_000]));
    let mut there = served_files(&files, CHUNK);
    there.extend([
        (bundle_path(&patch()), patch().data),
        (bundle_path(&map()), map().data),
    ]);
    there.extend(content_lists(&[shipped(), patch(), map(), map()]));
    Host::holding(there, change)
}

fn newer_served(host: &Host) -> Served {
    Served {
        content: Some(NEWER.into()),
        ..host.served()
    }
}

fn newer_source(host: &Host) -> Source {
    Source::fetch(&newer_served(host), WAIT).unwrap()
}

/// How often the host was asked for `path`.
fn times(host: &Host, path: &str) -> usize {
    host.starts(path).len()
}

fn assert_current(folder: &Path, host: &Host) {
    assert_installed(folder);
    let served = newer_served(host);
    assert_eq!(readiness(folder, &served), Readiness::Current);
    assert_eq!(plan(folder, &served, WAIT).unwrap().size(), 0);
}

#[test]
fn an_installed_game_has_the_servers_content_already() {
    let folder = scratch("install-newer").join("new");
    let host = newer_host(|_, _| None);
    let source = newer_source(&host);
    assert_eq!(source.size(), newer_size());
    let progress = Progress::default();
    install(&folder, &source, PLENTY, &progress, WAIT).unwrap();
    assert_eq!(
        progress.bytes(),
        (newer_size(), newer_size()),
        "one download"
    );
    for b in [patch(), map()] {
        assert_eq!(times(&host, &bundle_path(&b)), 1);
    }
    // The build brings this one, in its chunks.
    assert_eq!(times(&host, &bundle_path(&shipped())), 0);
    assert_current(&folder, &host);
}

#[test]
fn an_install_paused_among_the_newer_files_goes_on_there() {
    let folder = scratch("install-newer-pause");
    let progress = Arc::new(Progress::default());
    let asked_to_stop = progress.clone();
    let cut = bundle_path(&map());
    let host = newer_host(move |path, before| {
        (path == cut && before == 0).then(|| {
            asked_to_stop.stop();
            Answer::Cut(vec![3; 60_000], 20_000)
        })
    });
    let paused = install(&folder, &newer_source(&host), PLENTY, &progress, WAIT);
    assert!(matches!(
        paused,
        Err(InstallError::Download(UpdateError::Stopped))
    ));
    assert_under_way(&folder);
    assert_eq!(
        Content::of(&folder).version().unwrap(),
        None,
        "not on it yet"
    );
    let progress = Progress::default();
    install(&folder, &newer_source(&host), PLENTY, &progress, WAIT).unwrap();
    assert_eq!(progress.bytes(), (newer_size(), newer_size()));
    let chunks = host
        .files()
        .into_iter()
        .filter(|a| a.path.ends_with(".chunk"));
    assert_eq!(chunks.count(), 4, "the game's own files came before");
    assert_current(&folder, &host);
}

#[test]
fn the_room_needed_counts_the_newer_files_less_what_came() {
    let folder = scratch("install-newer-room").join("new");
    let host = newer_host(|_, _| None);
    let need = |folder: &Path| match install(
        folder,
        &newer_source(&host),
        0,
        &Progress::default(),
        WAIT,
    ) {
        Err(InstallError::NoRoom { need, .. }) => need,
        other => panic!("{other:?}"),
    };
    assert_eq!(need(&folder), newer_size() + SPARE);
    let map = map().record();
    let part = folder
        .join("launcher_Data/yoo/DefaultPackage/CacheFiles")
        .join(&map.hash[..2])
        .join(&map.hash);
    fs::create_dir_all(&part).unwrap();
    fs::write(part.join("__data.part"), vec![3; 20_000]).unwrap();
    assert_eq!(need(&folder), newer_size() - 20_000 + SPARE);
}

#[test]
fn content_that_is_not_as_named_stops_the_install_before_it_begins() {
    let hash = format!("/Resources/{BUILD}/{}", Manifest::hash_file_name(NEWER));
    let host = newer_host(move |path, _| (path == hash).then(|| Answer::Whole(b"other".to_vec())));
    let failed = Source::fetch(&newer_served(&host), WAIT).unwrap_err();
    assert!(
        matches!(failed, InstallError::Download(UpdateError::ManifestHash)),
        "{failed:?}"
    );
    let missing = Host::usual();
    let failed = Source::fetch(&newer_served(&missing), WAIT).unwrap_err();
    assert!(
        matches!(failed, InstallError::Download(UpdateError::Reply(_))),
        "{failed:?}"
    );
}

#[test]
fn a_server_may_not_offer_the_game() {
    let refused = |served: Served| {
        let e = Source::fetch(&served, WAIT).unwrap_err();
        assert!(matches!(e, InstallError::NotOffered(_)), "{e:?}");
    };
    let host = Host::new(|path, _| (path == "files.txt").then_some(Answer::Status(404)));
    refused(host.served());
    let other = Host::new(|path, _| {
        (path == "files.txt").then(|| Answer::Whole(list("another-build").into_bytes()))
    });
    refused(other.served());
    let served = Host::usual().served();
    for lacking in [
        Served {
            build: None,
            ..served.clone()
        },
        Served {
            updates: None,
            ..served.clone()
        },
        Served {
            build: Some("../up".into()),
            ..served.clone()
        },
        Served {
            updates: Some("ftp://files.example".into()),
            ..served
        },
    ] {
        refused(lacking);
    }
}

#[test]
fn a_damaged_list_or_a_silent_host_installs_nothing() {
    let cut = Host::new(|path, _| {
        let half = list(BUILD).into_bytes()[..100].to_vec();
        (path == "files.txt").then_some(Answer::Whole(half))
    });
    let failed = Source::fetch(&cut.served(), WAIT).unwrap_err();
    assert!(matches!(
        failed,
        InstallError::Download(UpdateError::Game(_))
    ));
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let silent = Served {
        updates: Some(format!("http://127.0.0.1:{port}/Resources")),
        ..cut.served()
    };
    let failed = Source::fetch(&silent, WAIT).unwrap_err();
    assert!(matches!(
        failed,
        InstallError::Download(UpdateError::Unreachable(_))
    ));
}

#[test]
fn free_space_is_the_disks_also_for_a_folder_to_come() {
    let there = scratch("install-space");
    assert!(free_space(&there).unwrap() > 0);
    assert!(free_space(&there.join("not/yet")).unwrap() > 0);
}

#[test]
fn every_failure_says_what_to_do_next() {
    let gb = 1024 * 1024 * 1024;
    for (e, says) in [
        (InstallError::NotOffered("x".into()), "does not offer"),
        (
            InstallError::NoRoom {
                need: 29 * gb,
                free: 12 * gb,
            },
            "29.0 GB",
        ),
        (
            InstallError::FolderInUse("/games/OverField".into()),
            "/games/OverField",
        ),
        (UpdateError::Stopped.into(), "paused"),
        (UpdateError::Busy(WAIT).into(), "busy"),
        (
            UpdateError::Unreachable("timed out".into()).into(),
            "timed out",
        ),
        (
            UpdateError::Bundle {
                name: "a.dll".into(),
                detail: String::new(),
            }
            .into(),
            "a.dll",
        ),
        (
            UpdateError::Game("no such disk".into()).into(),
            "no such disk",
        ),
    ] {
        let text = english(&e.text());
        assert!(text.contains(says), "{text}");
    }
}

// Mending a game.

const CLIENT: &str = "launcher_Data/data.unity3d";
/// A server the game is set up for.
const ELSEWHERE: &str = "play.example.net:9000";

/// A whole game on the newer content, and the host it came from.
struct Mendable {
    folder: PathBuf,
    files: Vec<(String, Vec<u8>)>,
    host: Host,
}

/// `change` as in [`Host::new`].
fn mendable(
    name: &str,
    change: impl Fn(&str, usize) -> Option<Answer> + Send + 'static,
) -> Mendable {
    fn collect(root: &Path, dir: &Path, files: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(root, &path, files);
            } else {
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                files.push((name.replace('\\', "/"), fs::read(&path).unwrap()));
            }
        }
    }
    let folder = common::game(name);
    fs::write(folder.join(GAME_EXE), b"MZ the game").unwrap();
    let mut files = Vec::new();
    collect(&folder, &folder, &mut files);
    files.sort();
    let mut there = served_files(&files, SMALL);
    there.extend([
        (bundle_path(&patch()), patch().data),
        (bundle_path(&map()), map().data),
    ]);
    there.extend(content_lists(&[patch(), map()]));
    let host = Host::holding(there, change);
    let game = Mendable {
        folder,
        files,
        host,
    };
    install(
        &game.folder,
        &newer_source(&game.host),
        PLENTY,
        &Progress::default(),
        WAIT,
    )
    .unwrap();
    game.host.forget();
    game
}

impl Mendable {
    fn repair(&self, progress: &Progress) -> Result<usize, InstallError> {
        let source = newer_source(&self.host);
        self.host.forget();
        repair(&self.folder, Some(BUILD), &source, PLENTY, progress, WAIT)
    }

    /// Where `path` lies in the game's chunks: each one's name with the first byte and the last.
    fn lies(&self, path: &str) -> Vec<Asked> {
        let chunks = game_chunks(BUILD, &self.files, SMALL).1;
        let mut from = 0;
        for (name, data) in &self.files {
            if name == path {
                let to = from + data.len() - 1;
                return (from / SMALL..=to / SMALL)
                    .map(|n| Asked {
                        path: chunks[n].0.clone(),
                        from: (from.max(n * SMALL) - n * SMALL) as u64,
                        to: Some((to.min((n + 1) * SMALL - 1) - n * SMALL) as u64),
                    })
                    .collect();
            }
            from += data.len();
        }
        panic!("no {path}");
    }

    fn set_up(&self) {
        let address = ELSEWHERE.parse().unwrap();
        let login = SdkLogin::Launcher(SDK_LOGIN);
        prepare(Some(&self.folder), &address, UPDATES, login).unwrap();
        assert!(self.is_set_up());
    }

    fn is_set_up(&self) -> bool {
        let game = GameFolder::open(&self.folder).unwrap();
        game.state().unwrap().changed()
    }

    fn cached(&self, b: &TestBundle) -> PathBuf {
        let hash = b.record().hash;
        self.folder
            .join("launcher_Data/yoo/DefaultPackage/CacheFiles")
            .join(&hash[..2])
            .join(&hash)
            .join("__data")
    }

    /// Every file as the host has it, and the content current.
    fn assert_whole(&self) {
        for (path, data) in &self.files {
            assert!(&fs::read(self.folder.join(path)).unwrap() == data, "{path}");
        }
        for b in [patch(), map()] {
            assert!(fs::read(self.cached(&b)).unwrap() == b.data);
        }
        assert!(!self.is_set_up());
        assert!(!self.folder.join(MARKER).exists());
        assert!(!self.folder.join(CHUNKS).exists());
        let served = newer_served(&self.host);
        assert_eq!(readiness(&self.folder, &served), Readiness::Current);
    }
}

#[test]
fn a_whole_game_needs_no_repair_and_gets_its_own_files_back() {
    let game = mendable("repair-whole", |_, _| None);
    assert_eq!(game.repair(&Progress::default()).unwrap(), 0);
    game.assert_whole();
    game.set_up();
    // No room is asked for when nothing is to come.
    let source = newer_source(&game.host);
    let mended = repair(
        &game.folder,
        Some(BUILD),
        &source,
        0,
        &Progress::default(),
        WAIT,
    );
    assert_eq!(mended.unwrap(), 0, "the launcher's changes are no damage");
    game.assert_whole();
    assert!(
        game.host
            .files()
            .iter()
            .all(|a| a.path.contains("PackageManifest")),
        "only lists were asked for"
    );
}

#[test]
fn only_the_damaged_files_bytes_come() {
    let game = mendable("repair-damaged", |_, _| None);
    // The same size with other bytes, and files that are gone.
    fs::write(game.folder.join(GAME_EXE), b"MZ THE GAME").unwrap();
    fs::write(game.cached(&map()), vec![4; 60_000]).unwrap();
    fs::remove_file(game.cached(&patch())).unwrap();
    let progress = Progress::default();
    assert_eq!(game.repair(&progress).unwrap(), 3);
    game.assert_whole();
    let whole = |b: &TestBundle| Asked {
        path: bundle_path(b),
        from: 0,
        to: None,
    };
    let mut asked = game.host.files();
    let mut wanted = game.lies(GAME_EXE);
    wanted.extend([whole(&patch()), whole(&map())]);
    let by_path = |a: &Asked, b: &Asked| a.path.cmp(&b.path);
    asked.sort_by(by_path);
    wanted.sort_by(by_path);
    assert_eq!(asked, wanted);
    let bytes = 11 + 40_000 + 60_000;
    assert_eq!(progress.bytes(), (bytes, bytes));
    assert!(!progress.checking());
    assert_eq!(game.repair(&Progress::default()).unwrap(), 0);
}

#[test]
fn a_damaged_file_over_several_chunks_comes_from_each() {
    let game = mendable("repair-over-chunks", |_, _| None);
    let (path, data) = (game.files.iter())
        .max_by_key(|(_, data)| data.len())
        .unwrap();
    assert!(game.lies(path).len() > 1);
    fs::write(game.folder.join(path), vec![0; data.len()]).unwrap();
    assert_eq!(game.repair(&Progress::default()).unwrap(), 1);
    game.assert_whole();
    assert_eq!(game.host.files().len(), game.lies(path).len());
}

#[test]
fn a_host_without_ranges_cannot_send_a_part() {
    let ranges = Arc::new(AtomicBool::new(true));
    let has_ranges = ranges.clone();
    let game = mendable("repair-no-ranges", move |path, _| {
        (path.ends_with(".chunk") && !has_ranges.load(Ordering::SeqCst))
            .then(|| Answer::NoRanges(vec![0; SMALL]))
    });
    fs::write(game.folder.join(GAME_EXE), b"MZ THE GAME").unwrap();
    ranges.store(false, Ordering::SeqCst);
    let failed = game.repair(&Progress::default());
    assert!(
        matches!(
            failed,
            Err(InstallError::Download(UpdateError::Bundle { .. }))
        ),
        "{failed:?}"
    );
    let kept = fs::read(game.folder.join(GAME_EXE)).unwrap();
    assert_eq!(kept, b"MZ THE GAME", "left as it was");
    ranges.store(true, Ordering::SeqCst);
    assert_eq!(game.repair(&Progress::default()).unwrap(), 1);
    game.assert_whole();
}

#[test]
fn wrong_bytes_in_a_part_are_asked_for_again() {
    let lies = Arc::new(Mutex::new(0));
    let left = lies.clone();
    let game = mendable("repair-part-wrong", move |path, _| {
        let mut left = left.lock().unwrap();
        (path.ends_with(".chunk") && *left > 0).then(|| {
            *left -= 1;
            Answer::Whole(vec![0; SMALL])
        })
    });
    let spoil = || fs::write(game.folder.join(GAME_EXE), b"MZ THE GAME").unwrap();
    spoil();
    *lies.lock().unwrap() = 1;
    let progress = Progress::default();
    assert_eq!(game.repair(&progress).unwrap(), 1);
    assert_eq!(progress.bytes(), (11, 11), "no byte counted twice");
    game.assert_whole();
    spoil();
    *lies.lock().unwrap() = 2;
    let failed = game.repair(&Progress::default());
    assert!(
        matches!(&failed, Err(InstallError::Download(UpdateError::Bundle { name, .. })) if name == GAME_EXE),
        "{failed:?}"
    );
    assert_eq!(game.repair(&Progress::default()).unwrap(), 1);
    game.assert_whole();
}

#[test]
fn a_file_whose_saved_original_is_damaged_is_downloaded() {
    let game = mendable("repair-original", |_, _| None);
    game.set_up();
    let saved = game.folder.join(format!("{CLIENT}.bugfield-original"));
    fs::write(&saved, b"not the original").unwrap();
    assert!(game.repair(&Progress::default()).unwrap() > 0);
    game.assert_whole();
    // And the game can be set up and put back again.
    game.set_up();
    GameFolder::open(&game.folder).unwrap().restore().unwrap();
    game.assert_whole();
}

#[test]
fn a_repair_stopped_while_it_checks_downloads_nothing() {
    let game = mendable("repair-stop-check", |_, _| None);
    fs::write(game.folder.join(GAME_EXE), b"MZ THE GAME").unwrap();
    let progress = Progress::default();
    progress.stop();
    let stopped = game.repair(&progress);
    assert!(
        matches!(stopped, Err(InstallError::Download(UpdateError::Stopped))),
        "{stopped:?}"
    );
    assert!(progress.checking());
    assert!(game.host.files().is_empty());
    assert_eq!(game.repair(&Progress::default()).unwrap(), 1);
    game.assert_whole();
}

#[test]
fn a_repair_stopped_part_way_goes_on_from_there() {
    let progress = Arc::new(Progress::default());
    let asked_to_stop = progress.clone();
    let cut = bundle_path(&map());
    // Asked for once by the install; then the player stops the repair.
    let installed = Arc::new(Mutex::new(false));
    let repairing = installed.clone();
    let game = mendable("repair-stop", move |path, _| {
        (path == cut && std::mem::take(&mut *repairing.lock().unwrap())).then(|| {
            asked_to_stop.stop();
            Answer::Cut(map().data, 20_000)
        })
    });
    *installed.lock().unwrap() = true;
    fs::write(game.cached(&map()), vec![4; 60_000]).unwrap();
    let stopped = game.repair(&progress);
    assert!(
        matches!(stopped, Err(InstallError::Download(UpdateError::Stopped))),
        "{stopped:?}"
    );
    assert!(!game.folder.join(MARKER).exists(), "still a game");
    assert_eq!(game.repair(&Progress::default()).unwrap(), 1);
    game.assert_whole();
}

#[test]
fn a_server_without_content_mends_the_builds_files_alone() {
    let game = mendable("repair-no-content", |_, _| None);
    fs::write(game.folder.join(GAME_EXE), b"MZ THE GAME").unwrap();
    let spoilt = vec![4; 60_000];
    fs::write(game.cached(&map()), &spoilt).unwrap();
    let source = game.host.source();
    let progress = Progress::default();
    let mended = repair(&game.folder, Some(BUILD), &source, PLENTY, &progress, WAIT);
    assert_eq!(mended.unwrap(), 1);
    assert!(fs::read(game.cached(&map())).unwrap() == spoilt);
    assert_eq!(game.repair(&Progress::default()).unwrap(), 1, "the bundle");
    game.assert_whole();
}

#[test]
fn a_repair_without_room_changes_no_damaged_file() {
    let game = mendable("repair-room", |_, _| None);
    fs::write(game.folder.join(GAME_EXE), b"MZ THE GAME").unwrap();
    let source = newer_source(&game.host);
    let need = SPARE + b"MZ THE GAME".len() as u64;
    let with = |free| {
        let progress = Progress::default();
        repair(&game.folder, Some(BUILD), &source, free, &progress, WAIT)
    };
    let failed = with(need - 1);
    assert!(
        matches!(failed, Err(InstallError::NoRoom { need: n, .. }) if n == need),
        "{failed:?}"
    );
    assert_eq!(
        fs::read(game.folder.join(GAME_EXE)).unwrap(),
        b"MZ THE GAME"
    );
    assert_eq!(with(need).unwrap(), 1);
}

#[test]
fn a_game_of_another_build_is_left_as_it_is() {
    let game = mendable("repair-build", |_, _| None);
    game.set_up();
    let source = newer_source(&game.host);
    let progress = Progress::default();
    let refused = repair(&game.folder, Some("1"), &source, PLENTY, &progress, WAIT).unwrap_err();
    assert!(
        matches!(refused, InstallError::OtherBuild { .. }),
        "{refused:?}"
    );
    assert_eq!(
        refused.repair_text(),
        msg::error_version_differs("1", BUILD)
    );
    assert_eq!(refused.text(), refused.repair_text());
    assert!(game.is_set_up(), "nothing was taken out");
    // A game whose build was never read is checked against the server's.
    let mended = repair(&game.folder, None, &source, PLENTY, &progress, WAIT);
    assert_eq!(mended.unwrap(), 0);
}

#[test]
fn a_failed_repair_speaks_of_a_repair() {
    let gb = 1024 * 1024 * 1024;
    let no_room = InstallError::NoRoom {
        need: 3 * gb,
        free: gb,
    };
    let silent = InstallError::from(UpdateError::Unreachable("timed out".into()));
    for (e, says) in [
        (
            InstallError::NotOffered("x".into()),
            "This server does not offer the game's files, so it cannot repair them.",
        ),
        (
            no_room,
            "The repair needs 3.0 GB and the disk has 1.0 GB free.",
        ),
        (
            UpdateError::Stopped.into(),
            "Repair stopped: what came is kept for next time.",
        ),
        (silent, "The game's files did not come: timed out"),
    ] {
        assert_eq!(english(&e.repair_text()), says);
    }
}

// Updating a game, with the files it lacks.

/// What [`update`] does to the game at `folder`, from `host`'s newer content.
fn updated(folder: &Path, host: &Host, free: u64, progress: &Progress) -> Result<(), InstallError> {
    host.forget();
    update(
        folder,
        Some(BUILD),
        &newer_served(host),
        free,
        progress,
        WAIT,
    )
}

/// Takes the downloaded content out again: the game is as it was first shipped.
fn without_content(folder: &Path) {
    fs::remove_dir_all(folder.join("launcher_Data/yoo")).unwrap();
}

/// The chunks and bundles asked for, the lists left out.
fn data_asked(host: &Host) -> Vec<Asked> {
    (host.files().into_iter())
        .filter(|a| !a.path.contains("PackageManifest"))
        .collect()
}

#[test]
fn an_update_brings_the_shipped_files_a_game_lacks() {
    let host = newer_host(|_, _| None);
    let folder = scratch("update-shipped-missing");
    let source = newer_source(&host);
    install(&folder, &source, PLENTY, &Progress::default(), WAIT).unwrap();
    without_content(&folder);
    // The update files have the newer bundles only: these two come from the chunks.
    let bundle = folder.join(shipped().record().shipped_path());
    fs::remove_file(&bundle).unwrap();
    fs::write(folder.join(CLIENT), b"cut short").unwrap();
    fs::remove_file(folder.join("launcher_Data/empty.txt")).unwrap();
    // The client's data is one of the files the launcher sets up: it is left to a repair.
    updated(&folder, &host, PLENTY, &Progress::default()).unwrap();
    assert!(fs::read(&bundle).unwrap() == shipped().data);
    assert_eq!(
        fs::read(folder.join("launcher_Data/empty.txt")).unwrap(),
        b""
    );
    assert_eq!(fs::read(folder.join(CLIENT)).unwrap(), b"cut short");
    assert_eq!(times(&host, &bundle_path(&shipped())), 0);
    let served = newer_served(&host);
    assert_eq!(readiness(&folder, &served), Readiness::Current);
    assert_eq!(plan(&folder, &served, WAIT).unwrap().size(), 0);
    assert!(!folder.join(CHUNKS).exists(), "cleared up");
    assert!(!folder.join(MARKER).exists(), "a game all along");
}

#[test]
fn an_update_of_a_whole_game_asks_for_the_content_alone() {
    let game = mendable("update-whole", |_, _| None);
    without_content(&game.folder);
    game.set_up();
    let progress = Progress::default();
    // As without any files to come, no room is asked for.
    updated(&game.folder, &game.host, 0, &progress).unwrap();
    let mut asked: Vec<String> = data_asked(&game.host).into_iter().map(|a| a.path).collect();
    asked.sort();
    let mut wanted = [bundle_path(&patch()), bundle_path(&map())];
    wanted.sort();
    assert_eq!(asked, wanted);
    assert_eq!(progress.bytes(), (100_000, 100_000));
    assert!(game.is_set_up(), "what the launcher changed stays");
    // Nothing is left to do the next time.
    updated(&game.folder, &game.host, 0, &Progress::default()).unwrap();
    assert_eq!(data_asked(&game.host), []);
    assert_eq!(game.repair(&Progress::default()).unwrap(), 0);
    game.assert_whole();
}

#[test]
fn an_update_mends_missing_and_cut_files_of_a_game_set_up() {
    let game = mendable("update-mends", |_, _| None);
    without_content(&game.folder);
    game.set_up();
    let others: Vec<(String, Vec<u8>)> = (game.files.iter())
        .filter(|(path, _)| !launcher_core::SET_UP.contains(&path.as_str()))
        .filter(|(_, data)| data.len() > 1)
        .cloned()
        .collect();
    let (gone, cut) = (&others[0], &others[others.len() - 1]);
    fs::remove_file(game.folder.join(&gone.0)).unwrap();
    fs::write(game.folder.join(&cut.0), &cut.1[..1]).unwrap();
    let progress = Progress::default();
    updated(&game.folder, &game.host, PLENTY, &progress).unwrap();
    for (path, data) in [gone, cut] {
        assert!(&fs::read(game.folder.join(path)).unwrap() == data, "{path}");
    }
    let mut bytes = 100_000 + gone.1.len() as u64;
    if gone.0 != cut.0 {
        bytes += cut.1.len() as u64;
    }
    assert_eq!(progress.bytes(), (bytes, bytes));
    assert!(game.is_set_up());
    let served = newer_served(&game.host);
    assert_eq!(readiness(&game.folder, &served), Readiness::Current);
}

#[test]
fn a_set_up_file_that_is_gone_comes_with_an_update() {
    for path in launcher_core::SET_UP {
        let game = mendable(
            &format!("update-set-up-{}", path.rsplit('/').next().unwrap()),
            |_, _| None,
        );
        fs::remove_file(game.folder.join(path)).unwrap();
        updated(&game.folder, &game.host, PLENTY, &Progress::default()).unwrap();
        game.assert_whole();
    }
}

#[test]
fn a_server_without_the_game_still_updates_its_content() {
    let offered = Arc::new(AtomicBool::new(true));
    let is_offered = offered.clone();
    let game = mendable("update-not-offered", move |path, _| {
        (path == "files.txt" && !is_offered.load(Ordering::SeqCst)).then_some(Answer::Status(404))
    });
    without_content(&game.folder);
    offered.store(false, Ordering::SeqCst);
    updated(&game.folder, &game.host, 0, &Progress::default()).unwrap();
    game.assert_whole();
}

#[test]
fn an_update_stopped_before_it_downloads_changes_nothing() {
    let host = newer_host(|_, _| None);
    let folder = scratch("update-stopped");
    let source = newer_source(&host);
    install(&folder, &source, PLENTY, &Progress::default(), WAIT).unwrap();
    without_content(&folder);
    let bundle = folder.join(shipped().record().shipped_path());
    fs::remove_file(&bundle).unwrap();
    let progress = Progress::default();
    progress.stop();
    let stopped = updated(&folder, &host, PLENTY, &progress).unwrap_err();
    assert_eq!(stopped.update_text(), msg::update_paused());
    let served = newer_served(&host);
    assert_eq!(
        readiness(&folder, &served),
        Readiness::Behind(NEWER.into()),
        "Update is offered again"
    );
    updated(&folder, &host, PLENTY, &Progress::default()).unwrap();
    assert!(fs::read(&bundle).unwrap() == shipped().data);
    assert_eq!(readiness(&folder, &served), Readiness::Current);
}

#[test]
fn an_update_whose_files_do_not_come_leaves_the_game_behind() {
    let broken = Arc::new(AtomicBool::new(false));
    let is_broken = broken.clone();
    let host = newer_host(move |path, _| {
        (path.ends_with(".chunk") && is_broken.load(Ordering::SeqCst))
            .then_some(Answer::Status(404))
    });
    let folder = scratch("update-no-chunks");
    let source = newer_source(&host);
    install(&folder, &source, PLENTY, &Progress::default(), WAIT).unwrap();
    without_content(&folder);
    fs::remove_file(folder.join(shipped().record().shipped_path())).unwrap();
    broken.store(true, Ordering::SeqCst);
    updated(&folder, &host, PLENTY, &Progress::default()).unwrap_err();
    let served = newer_served(&host);
    assert_eq!(readiness(&folder, &served), Readiness::Behind(NEWER.into()));
    broken.store(false, Ordering::SeqCst);
    updated(&folder, &host, PLENTY, &Progress::default()).unwrap();
    assert_eq!(readiness(&folder, &served), Readiness::Current);
}

#[test]
fn an_update_with_files_to_come_needs_room() {
    let host = newer_host(|_, _| None);
    let folder = scratch("update-room");
    let source = newer_source(&host);
    install(&folder, &source, PLENTY, &Progress::default(), WAIT).unwrap();
    without_content(&folder);
    fs::remove_file(folder.join(shipped().record().shipped_path())).unwrap();
    let need = SPARE + 5_000 + 100_000;
    let failed = updated(&folder, &host, need - 1, &Progress::default());
    assert!(
        matches!(failed, Err(InstallError::NoRoom { need: n, .. }) if n == need),
        "{failed:?}"
    );
    assert_eq!(data_asked(&host), []);
    updated(&folder, &host, need, &Progress::default()).unwrap();
}

#[test]
fn a_game_of_another_build_is_not_updated() {
    let game = mendable("update-build", |_, _| None);
    without_content(&game.folder);
    game.host.forget();
    let served = newer_served(&game.host);
    let progress = Progress::default();
    let refused = update(&game.folder, Some("1"), &served, PLENTY, &progress, WAIT).unwrap_err();
    assert_eq!(
        refused.update_text(),
        msg::error_version_differs("1", BUILD)
    );
    assert_eq!(data_asked(&game.host), []);
    // A game whose build was never read is taken as the server's.
    update(&game.folder, None, &served, PLENTY, &progress, WAIT).unwrap();
    game.assert_whole();
}

#[test]
fn a_failed_update_speaks_of_an_update() {
    let gb = 1024 * 1024 * 1024;
    let no_room = InstallError::NoRoom {
        need: 3 * gb,
        free: gb,
    };
    let silent = InstallError::from(UpdateError::Unreachable("timed out".into()));
    for (e, says) in [
        (
            no_room,
            "The update needs 3.0 GB and the disk has 1.0 GB free.",
        ),
        (
            UpdateError::Stopped.into(),
            "Update paused: what came is kept for next time.",
        ),
        (silent, "The update files did not come: timed out"),
    ] {
        assert_eq!(english(&e.update_text()), says);
    }
}

/// A folder the player may not write to, as Program Files is, until it is dropped.
#[cfg(unix)]
struct Protected(PathBuf);

#[cfg(unix)]
impl Protected {
    fn new(folder: PathBuf) -> Protected {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        Protected(folder)
    }
}

#[cfg(unix)]
impl Drop for Protected {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[cfg(unix)]
#[test]
fn a_protected_folder_is_refused_before_anything_is_downloaded() {
    let protected = Protected::new(scratch("install-protected"));
    let host = Host::usual();
    // The folder itself, and one to be made in it.
    for folder in [protected.0.clone(), protected.0.join("OverField")] {
        let refused =
            install(&folder, &host.source(), PLENTY, &Progress::default(), WAIT).unwrap_err();
        let text = english(&refused.text());
        assert!(text.starts_with(&folder.display().to_string()), "{text}");
        assert!(
            text.ends_with(
                " is protected: the launcher may not write there. Choose another folder."
            ),
            "{text}"
        );
        assert_eq!(refused.update_text(), refused.text());
        assert_eq!(refused.repair_text(), refused.text());
        assert_eq!(under_way(&folder), None);
    }
    assert!(host.files().is_empty(), "nothing was downloaded");
}

#[cfg(unix)]
#[test]
fn a_game_in_a_protected_folder_says_so_when_it_is_set_up() {
    use launcher_core::Address;
    let folder = common::game("set-up-protected");
    let address: Address = "play.example.net:18881".parse().unwrap();
    let protected = Protected::new(folder);
    let refused = prepare(
        Some(&protected.0),
        &address,
        UPDATES,
        SdkLogin::Launcher(SDK_LOGIN),
    )
    .unwrap_err();
    let text = english(&refused.text());
    assert!(text.contains(" is protected: "), "{text}");
}
