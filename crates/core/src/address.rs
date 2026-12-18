//! A server address as players type it: `host` or `host:port`.

use std::fmt;
use std::str::FromStr;

/// The game's default dispatch port is 18881.
pub const DEFAULT_PORT: u16 = 18881;
/// The port the game's client sends its logs to.
pub const LOG_PORT: u16 = 11001;

const MAX_HOST: usize = 253;
const MAX_LABEL: usize = 63;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Address {
    host: String,
    port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("enter a server address")]
    Empty,
    #[error("{0:?} is not a host name or IPv4 address")]
    BadHost(String),
    #[error("{0:?} is not a port (1 to 65535)")]
    BadPort(String),
    /// Longer than [`LONGEST_ADDRESS`] characters, port included.
    #[error("longer than {0} characters, port included")]
    TooLong(usize),
}

/// The longest server address (`host:port`, as [`Address`] shows it) the game's settings hold.
/// TODO: Temporary patching; it goes once the client's config object is made dynamic.
///
/// Currently, the client's config object keeps its shipped size, and
/// holds the dispatch twice (`http://host:port`, its own fallback),
/// the host once more for the logs, and the update address:
/// 33 characters fit for any host and port,
/// with update files at an address no longer than the official CDN's.
///
/// We can remove this once the client's config object is made dynamic.
pub const LONGEST_ADDRESS: usize = 33;

impl Address {
    pub fn new(host: &str, port: u16) -> Result<Self, AddressError> {
        format!("{host}:{port}").parse()
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// What the game's config takes as its login server.
    pub fn login_server(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    /// Refuses an address longer than the game's settings hold ([`LONGEST_ADDRESS`]).
    pub fn check_length(&self) -> Result<(), AddressError> {
        if self.to_string().len() > LONGEST_ADDRESS {
            return Err(AddressError::TooLong(LONGEST_ADDRESS));
        }
        Ok(())
    }
}

impl FromStr for Address {
    type Err = AddressError;

    fn from_str(text: &str) -> Result<Self, AddressError> {
        let text = text.trim().to_ascii_lowercase();
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        let (host, port) = match text.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (text.as_str(), None),
        };
        if !valid_host(host) {
            return Err(AddressError::BadHost(host.to_owned()));
        }
        let port = match port {
            None => DEFAULT_PORT,
            Some(p) if !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()) => {
                match p.parse::<u16>() {
                    Ok(0) | Err(_) => return Err(AddressError::BadPort(p.to_owned())),
                    Ok(port) => port,
                }
            }
            Some(p) => return Err(AddressError::BadPort(p.to_owned())),
        };
        Ok(Address {
            host: host.to_owned(),
            port,
        })
    }
}

/// Letters, digits and inner hyphens in dot-separated host labels.
fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= MAX_LABEL
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}
