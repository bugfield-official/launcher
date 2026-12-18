//! A newer launcher, told about but not installed: the launcher never replaces itself. The
//! chosen server's update host (its dispatch's `updates`, [`ServerInfo`]) lists the newest
//! launcher for each system at `/Apps/<windows|linux>/latest.json`:
//!
//! ```json
//! {"version": "0.2.0", "file": "BugfieldLauncher-0.2.0-windows.zip"}
//! ```
//!
//! The file sits beside the list. When its version is newer than this launcher's, the
//! launcher says so and links to it; the player downloads and installs it themselves.

use std::time::Duration;

use launcher_core::Address;
use serde_json::Value;

use crate::account::{AccountError, ServerInfo};
use crate::paths::Platform;

/// The longest list read, in bytes.
const MAX_LIST: u64 = 16 * 1024;

/// A launcher newer than this one, and where to download it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLauncher {
    pub version: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LauncherUpdateError {
    #[error("the update host did not answer: {0}")]
    Unreachable(String),
    #[error("the launcher list does not read: {0}")]
    Reply(String),
}

/// The list's folder name for a system.
pub fn system(platform: Platform) -> &'static str {
    match platform {
        Platform::Windows => "windows",
        Platform::Unix => "linux",
    }
}

/// The list's address on the update host `updates` names: its scheme, host and port only
/// (the path is the game data's); `None` when `updates` is no http(s) address.
pub fn list_url(updates: &str, platform: Platform) -> Option<String> {
    let host = host_of(updates)?;
    Some(format!("{host}/Apps/{}/latest.json", system(platform)))
}

/// The update host `updates` is on: its scheme, host and port; `None` when `updates` is no http(s)
/// address.
pub(crate) fn host_of(updates: &str) -> Option<String> {
    let uri: ureq::http::Uri = updates.parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = uri.host().filter(|h| !h.is_empty())?;
    let port = uri.port_u16().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("{scheme}://{host}{port}"))
}

/// A version as its numbers (`0.2.0` -> 0, 2, 0): one to four parts, digits only.
pub fn version_parts(version: &str) -> Option<Vec<u64>> {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    parts
        .iter()
        .map(|p| {
            (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse().ok())
                .flatten()
        })
        .collect()
}

/// `version` is newer than `own` (missing parts count as 0: `0.2` is `0.2.0`).
pub fn is_newer(version: &[u64], own: &[u64]) -> bool {
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    let len = version.len().max(own.len());
    (0..len)
        .map(|i| at(version, i).cmp(&at(own, i)))
        .find(|o| o.is_ne())
        .is_some_and(|o| o.is_gt())
}

/// The launcher the list at `list_url` offers, or `None` when it is not newer than `own`
/// (this launcher's version). The version must read; the file must be a plain name beside
/// the list.
pub fn read(
    json: &str,
    list_url: &str,
    own: &str,
) -> Result<Option<NewLauncher>, LauncherUpdateError> {
    let bad = |what: &str| LauncherUpdateError::Reply(what.to_owned());
    let list: Value = serde_json::from_str(json).map_err(|e| bad(&e.to_string()))?;
    let version = list
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("no version"))?;
    let file = list
        .get("file")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("no file"))?;
    let parts = version_parts(version).ok_or_else(|| bad(&format!("version {version}")))?;
    if !plain_name(file) {
        return Err(bad(&format!("file {file}")));
    }
    let own = version_parts(own).ok_or_else(|| bad(&format!("own version {own}")))?;
    if !is_newer(&parts, &own) {
        return Ok(None);
    }
    let folder = &list_url[..list_url.rfind('/').map_or(0, |i| i + 1)];
    Ok(Some(NewLauncher {
        version: version.to_owned(),
        url: format!("{folder}{file}"),
    }))
}

/// A file name with nothing but letters, digits, `.`, `_` and `-`, not starting with `.`.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Asks the server at `address` for a launcher newer than `own` for `platform`: its dispatch
/// for the update host, then the host's list. `None` when there is none, the server names no
/// update host, or the host lists no launcher.
pub fn check(
    address: &Address,
    own: &str,
    platform: Platform,
    timeout: Duration,
) -> Result<Option<NewLauncher>, LauncherUpdateError> {
    let info = match ServerInfo::fetch(address, timeout) {
        Ok(info) => info,
        Err(AccountError::NoService) => return Ok(None),
        Err(AccountError::Unreachable(e)) => return Err(LauncherUpdateError::Unreachable(e)),
        Err(other) => return Err(LauncherUpdateError::Reply(other.to_string())),
    };
    let Some(list) = list_url(&info.updates, platform) else {
        return Ok(None);
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let reply = agent
        .get(&list)
        .call()
        .map_err(|e| LauncherUpdateError::Unreachable(e.to_string()))?;
    match reply.status().as_u16() {
        200 => {}
        404 => return Ok(None),
        other => return Err(LauncherUpdateError::Reply(format!("status {other}"))),
    }
    let text = reply
        .into_body()
        .with_config()
        .limit(MAX_LIST)
        .read_to_string()
        .map_err(|e| LauncherUpdateError::Reply(e.to_string()))?;
    read(&text, &list, own)
}
