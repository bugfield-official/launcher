//! The game's event banners: the events a server's game shows in its main-screen banner, which
//! the launcher's carousel shows too. A Bugfield server lists them in its launcher answer
//! (`/bugfield/launcher`, the ones anyone sees) and, for a logged-in launcher, on its account
//! service (`/account/events`, the ones that player's game shows):
//!
//!   {"events": [{"id", "name", "picture", "opens", "closes"}]}   opens and closes in unix
//!   seconds, null when the event has none
//!
//! An entry that does not read (no id, no http(s) picture) is skipped, not the whole list.

use std::time::Duration;

use launcher_core::Address;
use serde_json::Value;

use crate::account::{AccountError, Login, ServerInfo, Service};
use crate::news::{PictureHosts, SERVER_UTC_OFFSET, is_http, month_day};

/// One event in the banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventBanner {
    pub id: u32,
    /// Its English name; empty when the game has none.
    pub name: String,
    /// Its banner, as the game draws it.
    pub picture: String,
    /// When it opens and closes, in unix seconds; `None` when it has no start or no end.
    pub opens: Option<i64>,
    pub closes: Option<i64>,
}

impl EventBanner {
    /// When it runs, in server time as the notices' dates are: "12-03 – 12-30", one side for
    /// an event with no start or no end, empty for one always on.
    pub fn dates_label(&self) -> String {
        let day = |t: Option<i64>| {
            t.map(|t| month_day(t + SERVER_UTC_OFFSET))
                .map(|(m, d)| format!("{m:02}-{d:02}"))
        };
        match (day(self.opens), day(self.closes)) {
            (None, None) => String::new(),
            (from, until) => format!(
                "{} – {}",
                from.unwrap_or_default(),
                until.unwrap_or_default()
            )
            .trim()
            .to_owned(),
        }
    }
}

/// The events of an answer's `events` list, in its order.
pub fn parse_events(list: Option<&Value>) -> Vec<EventBanner> {
    let Some(Value::Array(list)) = list else {
        return Vec::new();
    };
    list.iter().filter_map(event).collect()
}

fn event(v: &Value) -> Option<EventBanner> {
    let time = |key: &str| v.get(key).and_then(Value::as_i64);
    Some(EventBanner {
        id: u32::try_from(v.get("id")?.as_u64()?).ok()?,
        name: (v.get("name").and_then(Value::as_str))
            .unwrap_or_default()
            .trim()
            .to_owned(),
        picture: (v.get("picture")?.as_str())
            .filter(|p| is_http(p))?
            .to_owned(),
        opens: time("opens"),
        closes: time("closes"),
    })
}

/// Drops the events whose picture `hosts` does not allow (a banner is its picture).
pub fn keep_events_from(events: &mut Vec<EventBanner>, hosts: &PictureHosts) {
    events.retain(|e| hosts.allows(&e.picture));
}

/// The banners to show for the server at `address`: with a `login`, that player's (from the
/// account service; `local_ca` as for [`Service::find`]), else, or when the service does not
/// answer them, the ones anyone sees. A logged-out login is found by the login check, not
/// here. Only pictures from the server's own hosts are kept.
pub fn fetch_events(
    address: &Address,
    login: Option<&Login>,
    local_ca: Option<&[u8]>,
    timeout: Duration,
) -> Result<Vec<EventBanner>, AccountError> {
    let info = ServerInfo::fetch(address, timeout)?;
    let players = login.and_then(|login| {
        Service::of(address, &info, local_ca, timeout)
            .and_then(|service| service.events(login))
            .ok()
    });
    let mut events = players.unwrap_or_else(|| info.events.clone());
    keep_events_from(&mut events, &PictureHosts::of(address, Some(&info.updates)));
    Ok(events)
}
