//! The servers the player can pick: those listed in the kit's `servers.toml`, then those the
//! player added by address, each with how players log in there.
//!
//! ```toml
//! [[server]]
//! name = "Bugfield"
//! region = "Global"
//! address = "play.bugfield.org"
//! # login = "game"   # the game's own login; the Bugfield login when left out
//! ```

use std::collections::HashSet;

use launcher_core::{Address, AddressError};
use serde::{Deserialize, Serialize};

const MAX_NAME: usize = 40;
const MAX_REGION: usize = 24;

/// The kit's server list file.
pub const KIT_FILE: &str = "servers.toml";

/// The list when the kit brings no [`KIT_FILE`]: Bugfield's own server.
pub const DEFAULT_KIT: &str = r#"[[server]]
name = "Bugfield"
region = "Global"
address = "play.bugfield.org"
"#;

/// How players log in on a server: chosen when it is added (or in the kit), never guessed
/// later.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerLogin {
    /// The Bugfield login: accounts in the launcher, through the server's account service, and
    /// the launcher's SDK login in the game.
    #[default]
    Bugfield,
    /// The game's own login window (as it shipped, or as the server's updates bring it).
    Game,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    /// Empty for a server added by address.
    pub region: String,
    pub address: Address,
    /// Added by the player, not listed in the kit.
    pub custom: bool,
    pub login: ServerLogin,
}

impl Server {
    fn custom(address: Address, login: ServerLogin) -> Self {
        Server {
            name: address.to_string(),
            region: String::new(),
            address,
            custom: true,
            login,
        }
    }
}

/// A server the player added, as the settings keep it: `{ address = "host:port", login =
/// "game" }`, or a plain address (the Bugfield login), as launchers before the choice saved it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedServer")]
pub struct CustomServer {
    pub address: String,
    pub login: ServerLogin,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SavedServer {
    Address(String),
    Server {
        address: String,
        #[serde(default)]
        login: ServerLogin,
    },
}

impl From<SavedServer> for CustomServer {
    fn from(saved: SavedServer) -> Self {
        match saved {
            SavedServer::Address(address) => CustomServer {
                address,
                login: ServerLogin::Bugfield,
            },
            SavedServer::Server { address, login } => CustomServer { address, login },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    #[error("servers.toml: {0}")]
    Parse(String),
    #[error("server {index}: {reason}")]
    Server { index: usize, reason: String },
}

/// Where an added address ended up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    New(usize),
    /// The list already had that address.
    Known(usize),
}

impl Added {
    pub fn index(self) -> usize {
        match self {
            Added::New(i) | Added::Known(i) => i,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerList {
    servers: Vec<Server>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KitFile {
    #[serde(default)]
    server: Vec<KitServer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KitServer {
    name: String,
    region: String,
    address: String,
    #[serde(default)]
    login: ServerLogin,
}

impl ServerList {
    /// Reads a kit's `servers.toml`. Any wrong entry refuses the whole file, so a broken kit is
    /// noticed rather than shipped with servers missing.
    pub fn parse_kit(text: &str) -> Result<Vec<Server>, ListError> {
        let file: KitFile =
            toml::from_str(text).map_err(|e| ListError::Parse(e.message().to_owned()))?;
        let mut seen = HashSet::new();
        file.server
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let index = i + 1;
                let wrong = |reason: String| ListError::Server { index, reason };
                let name = s.name.trim().to_owned();
                let region = s.region.trim().to_owned();
                if name.is_empty() || name.chars().count() > MAX_NAME {
                    return Err(wrong(format!("name must be 1 to {MAX_NAME} characters")));
                }
                if region.is_empty() || region.chars().count() > MAX_REGION {
                    return Err(wrong(format!(
                        "region must be 1 to {MAX_REGION} characters"
                    )));
                }
                let address: Address = s
                    .address
                    .parse()
                    .map_err(|e: AddressError| wrong(e.to_string()))?;
                if !seen.insert(address.clone()) {
                    return Err(wrong(format!("{address} is listed twice")));
                }
                Ok(Server {
                    name,
                    region,
                    address,
                    custom: false,
                    login: s.login,
                })
            })
            .collect()
    }

    /// The kit's list from reading its [`KIT_FILE`]: the file's servers (even none), or
    /// [`DEFAULT_KIT`]'s when the kit has no such file. A file that cannot be read or does not
    /// read as a list gives no servers, and why (to show the player).
    pub fn from_kit_file(read: std::io::Result<String>) -> (Vec<Server>, Option<String>) {
        let text = match read {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_KIT.to_owned(),
            Err(e) => return (Vec::new(), Some(format!("{KIT_FILE}: {e}"))),
        };
        match Self::parse_kit(&text) {
            Ok(servers) => (servers, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        }
    }

    /// The kit's servers, then the player's. Addresses that no longer read or are already
    /// listed are left out.
    pub fn new(kit: Vec<Server>, custom: &[CustomServer]) -> Self {
        let mut list = ServerList { servers: kit };
        for saved in custom {
            if let Ok(address) = saved.address.parse() {
                list.add_address(address, saved.login);
            }
        }
        list
    }

    pub fn servers(&self) -> &[Server] {
        &self.servers
    }

    pub fn get(&self, index: usize) -> Option<&Server> {
        self.servers.get(index)
    }

    pub fn find(&self, address: &Address) -> Option<usize> {
        self.servers.iter().position(|s| &s.address == address)
    }

    /// An address the player typed, `host` or `host:port`, if the game's settings hold it.
    pub fn read_address(text: &str) -> Result<Address, AddressError> {
        let address: Address = text.parse()?;
        address.check_length()?;
        Ok(address)
    }

    /// Adds a server the player typed, with how players log in there (one already listed
    /// keeps its own).
    pub fn add(&mut self, text: &str, login: ServerLogin) -> Result<Added, AddressError> {
        Ok(self.add_address(Self::read_address(text)?, login))
    }

    /// The player's own servers, to save.
    pub fn custom_servers(&self) -> Vec<CustomServer> {
        self.servers
            .iter()
            .filter(|s| s.custom)
            .map(|s| CustomServer {
                address: s.address.to_string(),
                login: s.login,
            })
            .collect()
    }

    pub fn add_address(&mut self, address: Address, login: ServerLogin) -> Added {
        if let Some(i) = self.find(&address) {
            return Added::Known(i);
        }
        self.servers.push(Server::custom(address, login));
        Added::New(self.servers.len() - 1)
    }

    /// Takes out the player's server at `index`; the kit's servers stay (they come back with
    /// the kit anyway). Returns the one taken out.
    pub fn remove(&mut self, index: usize) -> Option<Server> {
        if !self.servers.get(index)?.custom {
            return None;
        }
        Some(self.servers.remove(index))
    }
}
