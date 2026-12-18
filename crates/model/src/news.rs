//! A server's notices: the list the game itself shows, from the dispatch's `get_notice_list`.
//!
//! The reply is `{"data": [notice...]}`; a notice has `noticeId`, `title`, `content` (parts
//! with `orderId`, `text` and an optional `imageUrl`), and optionally `orderId`, `startTime`,
//! `endTime` and `lastUpdTime` (unix seconds).
//!
//! Pictures load only from the server's own hosts (its dispatch, and the update host it names:
//! [`PictureHosts`]), never through a redirect: a custom server could name any address.

use std::time::Duration;

use launcher_core::Address;
use serde::Deserialize;
use serde_json::Value;

use crate::account::ServerInfo;

/// The game's server time, UTC+8, which notice dates are shown in.
pub const SERVER_UTC_OFFSET: i64 = 8 * 3600;
/// The game's code for English notices.
const ENGLISH: &str = "1";
/// The game's code for Windows.
const WINDOWS: &str = "0";
const MAX_REPLY: u64 = 4 * 1024 * 1024;
/// The largest picture download, in bytes.
pub const MAX_IMAGE: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: i64,
    pub title: String,
    /// The text of every part, in order, with the game's markup taken out.
    pub text: String,
    /// The first picture among the parts.
    pub image_url: Option<String>,
    /// Month and day of the last update (or the start), in server time.
    pub date: Option<(u32, u32)>,
}

impl Notice {
    /// `MM-DD`, or empty when the notice has no date.
    pub fn date_label(&self) -> String {
        self.date
            .map(|(m, d)| format!("{m:02}-{d:02}"))
            .unwrap_or_default()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum NewsError {
    #[error("{0}")]
    Http(String),
    #[error("the server's notices do not read: {0}")]
    Parse(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawNotice {
    notice_id: i64,
    title: String,
    #[serde(default)]
    content: Vec<RawPart>,
    #[serde(default)]
    order_id: i64,
    start_time: Option<i64>,
    end_time: Option<i64>,
    last_upd_time: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPart {
    #[serde(default)]
    order_id: i64,
    #[serde(default)]
    text: String,
    image_url: Option<String>,
}

/// The notices showing at `now` (unix seconds), in the game's order. Entries that do not read
/// are skipped; a reply that is not a notice list is an error.
pub fn parse_notices(json: &str, now: i64) -> Result<Vec<Notice>, NewsError> {
    let reply: Value = serde_json::from_str(json).map_err(|e| NewsError::Parse(e.to_string()))?;
    let entries = reply
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| NewsError::Parse("no data list".into()))?;
    let mut raw: Vec<RawNotice> = entries
        .iter()
        .filter_map(|v| RawNotice::deserialize(v).ok())
        .filter(|n| !n.title.trim().is_empty())
        .filter(|n| n.start_time.is_none_or(|t| t <= now) && n.end_time.is_none_or(|t| now < t))
        .collect();
    raw.sort_by_key(|n| (n.order_id, n.notice_id));
    Ok(raw.into_iter().map(Notice::from).collect())
}

impl From<RawNotice> for Notice {
    fn from(mut raw: RawNotice) -> Self {
        raw.content.sort_by_key(|p| p.order_id);
        let text = raw
            .content
            .iter()
            .map(|p| plain_text(&p.text))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let image_url = raw
            .content
            .iter()
            .find_map(|p| p.image_url.clone().filter(|u| is_http(u)));
        Notice {
            id: raw.notice_id,
            title: raw.title.trim().to_owned(),
            text,
            image_url,
            date: raw
                .last_upd_time
                .or(raw.start_time)
                .map(|t| month_day(t + SERVER_UTC_OFFSET)),
        }
    }
}

/// The notice text without the game's markup: `**bold**` marks and `---` rule lines.
pub fn plain_text(text: &str) -> String {
    text.lines()
        .map(|line| {
            if line.trim() == "---" {
                String::new()
            } else {
                line.replace("**", "")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// Month and day of a unix time (already shifted to the wanted time zone).
pub fn month_day(unix: i64) -> (u32, u32) {
    // Days to civil date (H. Hinnant's algorithm), proleptic Gregorian calendar.
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (month as u32, day as u32)
}

/// The dispatch's notice list URL for a server.
pub fn notice_url(address: &Address) -> String {
    format!("{}/dispatch/get_notice_list", address.login_server())
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(true)
        .max_redirects(0)
        .build()
        .into()
}

/// A URL's origin: scheme, host (lower case) and port (the scheme's own when none is written).
type Origin = (String, String, u16);

fn origin(url: &str) -> Option<Origin> {
    let uri: ureq::http::Uri = url.parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    let default = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let host = uri.host().filter(|h| !h.is_empty())?.to_ascii_lowercase();
    Some((scheme, host, uri.port_u16().unwrap_or(default)))
}

/// Where a server's notice pictures may load from: its dispatch and the host of the update
/// files it names, each exactly (scheme, host and port).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureHosts(Vec<Origin>);

impl PictureHosts {
    /// `updates`: the update files' address the dispatch names (`/bugfield/launcher`), if any.
    pub fn of(dispatch: &Address, updates: Option<&str>) -> Self {
        let mut hosts: Vec<Origin> = origin(&dispatch.login_server()).into_iter().collect();
        hosts.extend(updates.and_then(origin));
        PictureHosts(hosts)
    }

    pub fn allows(&self, url: &str) -> bool {
        origin(url).is_some_and(|o| self.0.contains(&o))
    }
}

/// Drops the pictures `hosts` does not allow; the notices stay, without them.
pub fn keep_pictures_from(notices: &mut [Notice], hosts: &PictureHosts) {
    for notice in notices {
        if notice
            .image_url
            .as_deref()
            .is_some_and(|url| !hosts.allows(url))
        {
            notice.image_url = None;
        }
    }
}

/// A server's notices for the launcher to show: pictures only from its own hosts (the update
/// host as its dispatch names it; just the dispatch when it names none).
pub fn fetch_shown(
    address: &Address,
    now: i64,
    timeout: Duration,
) -> Result<Vec<Notice>, NewsError> {
    let mut notices = fetch(address, now, timeout)?;
    let updates = ServerInfo::fetch(address, timeout)
        .ok()
        .map(|info| info.updates);
    keep_pictures_from(&mut notices, &PictureHosts::of(address, updates.as_deref()));
    Ok(notices)
}

/// Asks a server for its notices, as the game does before login.
pub fn fetch(address: &Address, now: i64, timeout: Duration) -> Result<Vec<Notice>, NewsError> {
    let text = agent(timeout)
        .post(&notice_url(address))
        .send_form([("language", ENGLISH), ("os", WINDOWS)])
        .map_err(|e| NewsError::Http(e.to_string()))?
        .into_body()
        .with_config()
        .limit(MAX_REPLY)
        .read_to_string()
        .map_err(|e| NewsError::Http(e.to_string()))?;
    parse_notices(&text, now)
}

/// Why a picture did not download.
#[derive(Debug, thiserror::Error)]
pub enum PictureError {
    #[error("{0} is not an http or https link")]
    NotHttp(String),
    /// The host could not be reached or did not answer in time, or answered that it is
    /// busy or failing (408, 429, 5xx): it may come on a later try.
    #[error("{0}")]
    Unreachable(String),
    /// Any other answer than 200, a redirect included: asking again gives the same.
    #[error("status {0}")]
    Status(u16),
    #[error("larger than {MAX_IMAGE} bytes")]
    TooLarge,
    /// Not a PNG, JPEG, GIF or WebP picture, or one that does not decode.
    #[error("not a picture: {0}")]
    NotAPicture(String),
    /// Any other failure (a bad TLS certificate, a broken answer): asking again gives the same.
    #[error("{0}")]
    Failed(String),
}

impl PictureError {
    /// A failure that may pass, worth trying again soon.
    pub fn may_pass(&self) -> bool {
        matches!(self, PictureError::Unreachable(_))
    }
}

impl From<ureq::Error> for PictureError {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(code) => status_error(code),
            ureq::Error::BodyExceedsLimit(_) => PictureError::TooLarge,
            ureq::Error::Io(_)
            | ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed => PictureError::Unreachable(e.to_string()),
            other => PictureError::Failed(other.to_string()),
        }
    }
}

fn status_error(code: u16) -> PictureError {
    if code == 408 || code == 429 || (500..600).contains(&code) {
        PictureError::Unreachable(format!("status {code}"))
    } else {
        PictureError::Status(code)
    }
}

/// Downloads a notice's picture; only a 200 answer counts (a redirect is not followed).
pub fn fetch_image(url: &str, timeout: Duration) -> Result<Vec<u8>, PictureError> {
    if !is_http(url) {
        return Err(PictureError::NotHttp(url.to_owned()));
    }
    let reply = agent(timeout).get(url).call()?;
    if reply.status() != 200 {
        return Err(status_error(reply.status().as_u16()));
    }
    Ok(reply
        .into_body()
        .with_config()
        .limit(MAX_IMAGE)
        .read_to_vec()?)
}

/// The picture formats notices use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

/// A picture's format from its first bytes; `None` for anything else.
pub fn picture_format(bytes: &[u8]) -> Option<PictureFormat> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(PictureFormat::Png),
        [0xff, 0xd8, 0xff, ..] => Some(PictureFormat::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(PictureFormat::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(PictureFormat::Webp),
        _ => None,
    }
}

pub(crate) fn is_http(url: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        url.strip_prefix(scheme)
            .is_some_and(|rest| !rest.is_empty())
    })
}
