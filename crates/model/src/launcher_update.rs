//! A newer launcher. The chosen server's update host (its dispatch's `updates`,
//! [`ServerInfo`]) lists the newest launcher for each system at
//! `/Apps/<windows|linux>/latest.json`:
//!
//! ```json
//! {"version": "0.2.0", "file": "Bugfield-Launcher-0.2.0-windows.exe", "size": 17591086,
//!  "sha256": "<64 hex digits>", "signature": "<128 hex digits>"}
//! ```
//!
//! The file sits beside the list. Anyone can run a server and name an update host, so a newer
//! launcher counts only with a signature (Ed25519) of [`RELEASE_KEY`]'s owner over all of it
//! ([`signed_text`]). The launcher then offers it, and replaces itself with it when the player
//! says so ([`crate::self_update`]).

use std::time::Duration;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use launcher_core::Address;
use serde_json::Value;

use crate::account::{AccountError, ServerInfo};
use crate::paths::Platform;

/// The longest list read, in bytes.
const MAX_LIST: u64 = 16 * 1024;
/// The largest launcher taken, in bytes: it is held in memory while it comes.
const MAX_LAUNCHER: u64 = 256 * 1024 * 1024;

/// The public half of the key that signs releases, in hex. A launcher built from this source
/// with changes of its own needs a key of its own here.
pub const RELEASE_KEY: &str = include_str!("../release-key.pub");

/// A launcher newer than this one, signed, and where to download it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLauncher {
    pub version: String,
    pub file: String,
    pub url: String,
    pub size: u64,
    /// In lower-case hex.
    pub sha256: String,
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

/// What the release key signs for the launcher `file` of `version` for `system` ([`system`]):
/// all that is listed, so that no part of it can be another release's.
pub fn signed_text(system: &str, version: &str, file: &str, size: u64, sha256: &str) -> String {
    format!("bugfield-launcher\n{system}\n{version}\n{file}\n{size}\n{sha256}\n")
}

/// The launcher for `platform` the list at `list_url` offers, or `None` when it is not newer
/// than `own` (this launcher's version). The version must read; the file must be a plain name
/// beside the list; a newer one must be signed by the owner of `key` (a public key in hex).
pub fn read(
    json: &str,
    list_url: &str,
    platform: Platform,
    own: &str,
    key: &str,
) -> Result<Option<NewLauncher>, LauncherUpdateError> {
    let bad = |what: &str| LauncherUpdateError::Reply(what.to_owned());
    let list: Value = serde_json::from_str(json).map_err(|e| bad(&e.to_string()))?;
    let text = |name: &str| {
        (list.get(name).and_then(Value::as_str)).ok_or_else(|| bad(&format!("no {name}")))
    };
    let version = text("version")?;
    let file = text("file")?;
    let parts = version_parts(version).ok_or_else(|| bad(&format!("version {version}")))?;
    if !plain_name(file) {
        return Err(bad(&format!("file {file}")));
    }
    let own = version_parts(own).ok_or_else(|| bad(&format!("own version {own}")))?;
    if !is_newer(&parts, &own) {
        return Ok(None);
    }
    let size = (list.get("size").and_then(Value::as_u64))
        .filter(|s| (1..=MAX_LAUNCHER).contains(s))
        .ok_or_else(|| bad("no size, or too large a one"))?;
    let sha256 = text("sha256")?;
    let signed = signed_text(system(platform), version, file, size, sha256);
    if !is_signed(signed.as_bytes(), text("signature")?, key) {
        return Err(bad(&format!(
            "launcher {version} is not signed for release"
        )));
    }
    let folder = &list_url[..list_url.rfind('/').map_or(0, |i| i + 1)];
    Ok(Some(NewLauncher {
        version: version.to_owned(),
        file: file.to_owned(),
        url: format!("{folder}{file}"),
        size,
        sha256: sha256.to_owned(),
    }))
}

/// Whether `signature` is one of `text` by the owner of `key`, both in hex.
fn is_signed(text: &[u8], signature: &str, key: &str) -> bool {
    let (Some(signature), Some(key)) = (from_hex(signature), from_hex(key.trim())) else {
        return false;
    };
    (UnparsedPublicKey::new(&ED25519, key))
        .verify(text, &signature)
        .is_ok()
}

fn from_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect()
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
/// update host, or the host lists no launcher. A newer one must be signed by the owner of `key`.
pub fn check(
    address: &Address,
    own: &str,
    platform: Platform,
    key: &str,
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
    read(&text, &list, platform, own, key)
}
