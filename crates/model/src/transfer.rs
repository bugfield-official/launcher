//! Downloading files from a server's update host: several at a time, each gone on with where an
//! earlier download stopped and checked whole before it takes its place. What the files are and
//! where they go is the caller's ([`crate::update`], [`crate::install`]).

use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use launcher_core::receive::Receiving;

use crate::speed::SpeedLimit;
use crate::update::UpdateError;

/// Files downloaded at once.
pub const WORKERS: usize = 4;
/// Largest list or hash file accepted.
const MAX_LIST: u64 = 64 * 1024 * 1024;
/// A list's body may take this long.
const LIST_BODY_TIME: Duration = Duration::from_secs(120);
/// A file's body may take this long plus a second for every [`SLOWEST`] bytes.
const BODY_GRACE: Duration = Duration::from_secs(30);
const SLOWEST: u64 = 32 * 1024;
const CHUNK: usize = 64 * 1024;
/// How often one file is asked for again after the host said to wait.
const BUSY_WAITS: usize = 10;
/// The wait when the host names none, and the longest one taken.
const BUSY_WAIT: Duration = Duration::from_secs(10);
const LONGEST_BUSY_WAIT: Duration = Duration::from_secs(60);

/// How far a download is, shared with the window, which may also ask it to stop.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    /// The bytes are read here, not downloaded.
    checking: AtomicBool,
    stop: AtomicBool,
    /// The pace it keeps, with every other download.
    speed: Arc<SpeedLimit>,
}

impl Progress {
    /// A download held to `speed`, which may change while it runs.
    pub fn limited(speed: Arc<SpeedLimit>) -> Progress {
        Progress {
            speed,
            ..Progress::default()
        }
    }

    /// Begins a download of `total` bytes, `done` of them here already.
    pub(crate) fn begin(&self, done: u64, total: u64) {
        self.checking.store(false, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.done.store(done, Ordering::Relaxed);
    }

    /// Begins reading through `total` bytes already here.
    pub(crate) fn begin_check(&self, total: u64) {
        self.begin(0, total);
        self.checking.store(true, Ordering::Relaxed);
    }

    /// `bytes` more were read; false when asked to stop.
    pub(crate) fn read(&self, bytes: u64) -> bool {
        self.done.fetch_add(bytes, Ordering::Relaxed);
        !self.stopping()
    }

    /// The bytes are being read through, not downloaded.
    pub fn checking(&self) -> bool {
        self.checking.load(Ordering::Relaxed)
    }

    /// Bytes in their place or on their way, and bytes in all (0 until planned).
    pub fn bytes(&self) -> (u64, u64) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Runs `one` for every item, [`WORKERS`] at a time. Stops at the first that fails, or when
/// asked; what came is kept, so the next download goes on from there.
pub(crate) fn all<T: Sync>(
    items: &[T],
    progress: &Progress,
    one: impl Fn(&T) -> Result<(), UpdateError> + Sync,
) -> Result<(), UpdateError> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let first_error = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(items.len()) {
            scope.spawn(|| {
                while !failed.load(Ordering::Relaxed) && !progress.stopping() {
                    let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        return;
                    };
                    if let Err(e) = one(item) {
                        failed.store(true, Ordering::Relaxed);
                        first_error
                            .lock()
                            .expect("no worker panics holding it")
                            .get_or_insert(e);
                        return;
                    }
                }
            });
        }
    });
    let first_error = first_error
        .into_inner()
        .expect("no worker panics holding it");
    match first_error {
        Some(e) => Err(e),
        None if progress.stopping() => Err(UpdateError::Stopped),
        None => Ok(()),
    }
}

/// Where a download's bytes are: a whole file, or (`from`) the bytes of one from there on, as many
/// as the download wants.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    pub url: String,
    pub from: Option<u64>,
}

impl Place {
    pub fn whole(url: String) -> Place {
        Place { url, from: None }
    }
}

/// The file `name` at `place`, tried twice; `open` begins it or goes on with it. Its bytes count
/// while they come and are taken back if it fails. A host that asks to wait is waited for, which
/// is no try.
pub(crate) fn one<R: Receiving>(
    agent: &ureq::Agent,
    place: &Place,
    name: &str,
    progress: &Progress,
    open: impl Fn() -> launcher_core::Result<R>,
) -> Result<(), UpdateError> {
    let mut last = String::new();
    let (mut tries, mut waits) = (0, 0);
    while tries < 2 {
        let mut counted = 0;
        let result = receive(agent, place, open()?, progress, &mut counted);
        if result.is_err() {
            progress.done.fetch_sub(counted, Ordering::Relaxed);
        }
        match result {
            Ok(()) => return Ok(()),
            Err(UpdateError::Busy(wait)) if waits < BUSY_WAITS => {
                waits += 1;
                wait_out(wait, progress)?;
            }
            Err(e @ (UpdateError::Stopped | UpdateError::Game(_) | UpdateError::Busy(_))) => {
                return Err(e);
            }
            Err(e) => {
                tries += 1;
                last = e.to_string();
            }
        }
    }
    Err(UpdateError::Bundle {
        name: name.to_owned(),
        detail: last,
    })
}

/// Sits out `wait`, unless asked to stop.
fn wait_out(wait: Duration, progress: &Progress) -> Result<(), UpdateError> {
    let until = Instant::now() + wait;
    loop {
        if progress.stopping() {
            return Err(UpdateError::Stopped);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
}

/// What a reply with status 429 asks for: its `Retry-After` in seconds.
fn busy<T>(reply: &ureq::http::Response<T>) -> UpdateError {
    let asked = (reply.headers().get("retry-after"))
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
        .map_or(BUSY_WAIT, Duration::from_secs);
    UpdateError::Busy(asked.min(LONGEST_BUSY_WAIT))
}

/// One try at a file. What an earlier try left of it stays and only the rest is asked for (`Range:
/// bytes=<kept>-`): a `206` that starts there goes on from it, a `200` (a host that sends whole
/// files only) starts the file over, and is no answer for a part of one. A download that breaks
/// off, is paused, or finds the disk full keeps what came for next time; one whose bytes are wrong,
/// or whose answer does not fit what was asked, loses it.
fn receive<R: Receiving>(
    agent: &ureq::Agent,
    place: &Place,
    mut incoming: R,
    progress: &Progress,
    counted: &mut u64,
) -> Result<(), UpdateError> {
    let url = &place.url;
    let size = incoming.wanted();
    let kept = incoming.received();
    *counted += kept;
    progress.done.fetch_add(kept, Ordering::Relaxed);
    if kept == size {
        return finish(incoming);
    }
    let body_time = BODY_GRACE + Duration::from_secs((size - kept) / SLOWEST);
    let mut request = agent.get(url);
    let at = place.from.unwrap_or(0) + kept;
    if let Some(from) = place.from {
        request = request.header("Range", format!("bytes={at}-{}", from + size - 1));
    } else if kept > 0 {
        request = request.header("Range", format!("bytes={kept}-"));
    }
    let reply = match request
        .config()
        .timeout_recv_body(Some(body_time))
        .build()
        .call()
    {
        Ok(reply) => reply,
        Err(e) => {
            incoming.keep();
            return Err(UpdateError::Unreachable(e.to_string()));
        }
    };
    match (kept, reply.status().as_u16()) {
        (0, 200) if place.from.is_none() => {}
        (_, 200) if place.from.is_none() => {
            // The whole file came: its earlier bytes are not counted twice.
            incoming.restart()?;
            *counted -= kept;
            progress.done.fetch_sub(kept, Ordering::Relaxed);
        }
        (_, 206) if starts_at(reply.headers().get("content-range"), at) => {}
        (_, 429) => {
            incoming.keep();
            return Err(busy(&reply));
        }
        (_, status) => {
            if status == 206 || status == 416 {
                // Not the rest asked for: start over next time.
                incoming.abandon();
            } else {
                incoming.keep();
            }
            return Err(UpdateError::Reply(format!("{url}: status {status}")));
        }
    }
    let left = size - incoming.received();
    let mut body = reply.into_body().into_reader().take(left.saturating_add(1));
    let mut buf = vec![0; CHUNK];
    loop {
        if progress.stopping() {
            incoming.keep();
            return Err(UpdateError::Stopped);
        }
        let n = match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                incoming.keep();
                return Err(UpdateError::Unreachable(e.to_string()));
            }
        };
        if let Err(e) = incoming.write_all(&buf[..n]) {
            // "other": more bytes than the file has; anything else is the disk
            if e.kind() == std::io::ErrorKind::Other {
                incoming.abandon();
                return Err(UpdateError::Reply(e.to_string()));
            }
            incoming.keep();
            return Err(UpdateError::Game(e.to_string()));
        }
        *counted += n as u64;
        progress.done.fetch_add(n as u64, Ordering::Relaxed);
        // Asked to stop meanwhile, it ends as the loop goes round.
        let _ = wait_out(progress.speed.came(n as u64, Instant::now()), progress);
    }
    if incoming.received() < size {
        // The answer ended early: what came is kept for the next try.
        let got = incoming.received();
        incoming.keep();
        return Err(UpdateError::Unreachable(format!(
            "{url}: cut off at {got} of {size} bytes"
        )));
    }
    finish(incoming)
}

/// Checks the whole file and puts it in its place; one that does not match is thrown away.
fn finish(incoming: impl Receiving) -> Result<(), UpdateError> {
    use launcher_core::Error as E;
    incoming.finish().map_err(|e| match e {
        E::BundleMismatch { .. } | E::FileMismatch(_) => UpdateError::Reply(e.to_string()),
        other => other.into(),
    })
}

/// A `Content-Range` that starts at `at` (`bytes <at>-<end>/<size>`).
fn starts_at(range: Option<&ureq::http::HeaderValue>, at: u64) -> bool {
    range
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("bytes "))
        .and_then(|v| v.split_once('-'))
        .is_some_and(|(start, _)| start.trim().parse::<u64>() == Ok(at))
}

pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(timeout))
        .timeout_recv_response(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into()
}

/// A list or hash file, whole in memory.
pub(crate) fn fetch(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, UpdateError> {
    let reply = agent
        .get(url)
        .config()
        .timeout_recv_body(Some(LIST_BODY_TIME))
        .build()
        .call()
        .map_err(|e| UpdateError::Unreachable(e.to_string()))?;
    if reply.status().as_u16() == 429 {
        return Err(busy(&reply));
    }
    if reply.status().as_u16() != 200 {
        return Err(UpdateError::Reply(format!(
            "{url}: status {}",
            reply.status()
        )));
    }
    reply
        .into_body()
        .with_config()
        .limit(MAX_LIST)
        .read_to_vec()
        .map_err(|e| UpdateError::Unreachable(e.to_string()))
}
