//! The download speed: the player's limit (the number they typed, and the pace that holds every
//! download under way to it together), and how fast one is ([`Meter`]).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const KB: u64 = 1024;
/// A download may run this far ahead, so short waits that end late do not add up.
const SLACK: Duration = Duration::from_millis(50);

/// A limit the player set, saved in KB a second and typed in MB a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u64", into = "u64")]
pub struct DownloadLimit {
    kb: u64,
}

impl DownloadLimit {
    /// Shared by the files downloaded at once, less would run into the time a file may take.
    pub const LEAST: DownloadLimit = DownloadLimit { kb: KB / 2 };
    pub const MOST: DownloadLimit = DownloadLimit { kb: 1000 * KB };

    /// The limit typed as MB a second (`2.5` or `2,5`); `None` when it is no number from
    /// [`Self::LEAST`] to [`Self::MOST`].
    pub fn parse(text: &str) -> Option<DownloadLimit> {
        let mb: f64 = text.trim().replace(',', ".").parse().ok()?;
        let kb = mb * KB as f64;
        let range = Self::LEAST.kb as f64..=Self::MOST.kb as f64;
        range.contains(&kb).then(|| DownloadLimit {
            kb: kb.round() as u64,
        })
    }

    /// In MB a second, as the player types it, with at most two decimals.
    pub fn text(self) -> String {
        let text = format!("{:.2}", self.kb as f64 / KB as f64);
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }

    /// Bytes a second.
    pub fn bytes(self) -> u64 {
        self.kb * KB
    }
}

/// What "Custom" begins with: 5 MB a second.
impl Default for DownloadLimit {
    fn default() -> Self {
        DownloadLimit { kb: 5 * KB }
    }
}

/// A number out of range in the settings file counts as the nearest one in it.
impl From<u64> for DownloadLimit {
    fn from(kb: u64) -> Self {
        DownloadLimit {
            kb: kb.clamp(Self::LEAST.kb, Self::MOST.kb),
        }
    }
}

impl From<DownloadLimit> for u64 {
    fn from(limit: DownloadLimit) -> Self {
        limit.kb
    }
}

/// The pace of every download together; it can change while they run. No limit by default.
#[derive(Debug, Default)]
pub struct SpeedLimit(Mutex<Pace>);

#[derive(Debug, Default)]
struct Pace {
    /// Bytes a second.
    limit: Option<u64>,
    /// When the bytes that came so far are due at that speed.
    due: Option<Instant>,
}

impl SpeedLimit {
    /// Holds the downloads to `limit` bytes a second from now on, or to nothing.
    pub fn set(&self, limit: Option<u64>) {
        *self.0.lock().expect("no download panics holding it") = Pace {
            limit: limit.filter(|bytes| *bytes > 0),
            due: None,
        };
    }

    /// `bytes` more came at `now`: how long to wait before reading on.
    pub fn came(&self, bytes: u64, now: Instant) -> Duration {
        let mut pace = self.0.lock().expect("no download panics holding it");
        let Some(limit) = pace.limit else {
            return Duration::ZERO;
        };
        let earliest = now.checked_sub(SLACK).unwrap_or(now);
        let from = pace.due.map_or(now, |due| due.max(earliest));
        let due = from + Duration::from_secs_f64(bytes as f64 / limit as f64);
        pace.due = Some(due);
        due.saturating_duration_since(now)
    }
}

/// How fast a download is, from the bytes that arrived each time the window looks at it.
#[derive(Debug, Default)]
pub struct Meter {
    /// When, and how many had arrived by then: the last [`MEASURED`].
    seen: VecDeque<(Instant, u64)>,
    /// When the last bytes were seen to come.
    heard: Option<Instant>,
    /// The speed told last, and when.
    told: Option<(Instant, u64)>,
}

/// A speed is the average of the last seconds ...
const MEASURED: Duration = Duration::from_secs(5);
/// ... told once there are so many of them, and anew only as often, so that it can be read.
const TOLD_EVERY: Duration = Duration::from_secs(1);
/// A download without a byte for this long is [`Pulse::Silent`].
const SILENCE: Duration = Duration::from_secs(10);

/// How a download goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pulse {
    /// Too new to tell.
    #[default]
    Unknown,
    /// Bytes a second.
    Speed(u64),
    /// Nothing comes.
    Silent,
}

impl Meter {
    /// `arrived` bytes have come in all by `now`; `None`: nothing is asked for, and measuring
    /// begins anew.
    pub fn read(&mut self, arrived: Option<u64>, now: Instant) -> Pulse {
        let Some(arrived) = arrived else {
            *self = Meter::default();
            return Pulse::Unknown;
        };
        let before = self.seen.back().map(|(_, bytes)| *bytes);
        if before != Some(arrived) || self.heard.is_none() {
            self.heard = Some(now);
        }
        self.seen.push_back((now, arrived));
        // The oldest kept is the last one at least that old.
        while (self.seen.get(1)).is_some_and(|(at, _)| now.duration_since(*at) >= MEASURED) {
            self.seen.pop_front();
        }
        if self
            .heard
            .is_some_and(|at| now.duration_since(at) >= SILENCE)
        {
            self.told = None;
            return Pulse::Silent;
        }
        if let Some((at, speed)) = self.told
            && now.duration_since(at) < TOLD_EVERY
        {
            return Pulse::Speed(speed);
        }
        let (since, bytes) = self.seen[0];
        let time = now.duration_since(since);
        if time < TOLD_EVERY {
            return Pulse::Unknown;
        }
        let speed = ((arrived - bytes) as f64 / time.as_secs_f64()) as u64;
        self.told = Some((now, speed));
        Pulse::Speed(speed)
    }
}
