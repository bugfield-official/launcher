//! An OverField client's `launcher_Data/data.unity3d`: reading which server it asks for (and
//! what the game is named, see [`crate::product`]), pointing it at another server, and putting
//! the original back. The launcher keeps its records beside the file, as [`crate::tracked`]
//! describes.

use std::path::{Path, PathBuf};

use unity::{Bundle, SerializedFile};

use crate::address::{Address, LOG_PORT};
use crate::error::{Error, Result};
use crate::init_config::InitConfig;
use crate::lock::FolderLock;
use crate::product::{self, PRODUCT_NAME};
use crate::tracked::Tracked;

pub(crate) const DATA: &str = "launcher_Data/data.unity3d";
const MONO_BEHAVIOUR: i32 = 114;
/// Node flag of a serialized file.
const SERIALIZED: u32 = 4;
/// The smallest serialized file header.
const SERIALIZED_HEADER: usize = 48;

/// Where the client is to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The dispatch URL, e.g. `http://play.example.net:18881`. It is also written as the
    /// client's fallback dispatch: with none, the client asks its makers' name service
    /// (HTTPDNS) for one, telling it the server's name.
    pub login_server: String,
    /// Where the client fetches update files until the dispatch names its own (its
    /// `hot_oss_url`, which may be on another host); `None` keeps the one the client has.
    /// Setting it empties the client's fallback for it, so files missing there are asked for at
    /// the same address again, never at the official CDN.
    pub cdn_address: Option<String>,
    /// Where the client sends its logs; `None` keeps the one the client has.
    pub log_server: Option<LogServer>,
    /// The game's product name: its window title, data folder and settings key
    /// ([`crate::product`]); `None` keeps the one the client has.
    pub product_name: Option<String>,
}

impl Target {
    /// The target for a server: its dispatch, its update files at `updates`, the client's logs
    /// sent to the dispatch's host, and the game named [`PRODUCT_NAME`].
    pub fn for_address(address: &Address, updates: &str) -> Self {
        Target {
            login_server: address.login_server(),
            cdn_address: Some(updates.to_owned()),
            log_server: Some(LogServer {
                host: address.host().to_owned(),
                port: LOG_PORT,
            }),
            product_name: Some(PRODUCT_NAME.to_owned()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogServer {
    pub host: String,
    pub port: u16,
}

/// Which servers the client asks for, and whether the launcher set them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub login_server: String,
    pub fallback_login_server: String,
    pub cdn_address: String,
    pub fallback_cdn_address: String,
    pub log_server: LogServer,
    pub product_name: String,
    /// The game build (Release ProgramVersion), which a server must serve.
    pub program_version: String,
    /// The launcher wrote this file, and can put the original back.
    pub patched: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointed {
    Changed,
    /// The client already asked for that server; nothing was written.
    Unchanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restored {
    Restored,
    /// The file is not one the launcher wrote; nothing was changed.
    NothingToRestore,
}

pub struct Client {
    root: PathBuf,
    data: Tracked,
}

/// A worked-out change to the data file: the bytes it was made from, and the new bytes
/// (`None` when the file already reads that way).
pub(crate) struct Planned {
    current: Vec<u8>,
    patched: Option<Vec<u8>>,
}

/// The config object's place in the bundle's data, and what it holds.
struct Located {
    offset: u64,
    size: usize,
    config: InitConfig,
}

impl Client {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let data = root.as_ref().join(DATA);
        if !data.is_file() {
            return Err(Error::NotAClient {
                path: root.as_ref().to_owned(),
                missing: DATA.into(),
            });
        }
        Ok(Client {
            root: root.as_ref().to_owned(),
            data: Tracked::new(data),
        })
    }

    pub fn data_path(&self) -> &Path {
        self.data.path()
    }

    pub fn state(&self) -> Result<State> {
        let _held = FolderLock::shared(&self.root)?;
        self.state_now()
    }

    /// The game folder (its lock: [`crate::lock`]).
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// [`Self::state`], for a caller that holds the folder's lock.
    pub(crate) fn state_now(&self) -> Result<State> {
        let bytes = self.data.read()?;
        let bundle = Bundle::parse(bytes.clone())?;
        let config = locate(&bundle)?.config;
        let product_name = product::locate(&bundle)?.name;
        Ok(State {
            login_server: config.release.login_server,
            fallback_login_server: config.release.fallback_login_server,
            cdn_address: config.release.cdn_address,
            fallback_cdn_address: config.release.fallback_cdn_address,
            log_server: LogServer {
                host: config.release.log_server_ip,
                port: config.release.log_server_port,
            },
            product_name,
            program_version: config.release.program_version,
            patched: self.data.is_ours(&bytes)?,
        })
    }

    pub fn point_at(&self, target: &Target) -> Result<Pointed> {
        let _held = FolderLock::exclusive(&self.root)?;
        self.apply(self.plan(target)?)
    }

    /// The change [`Self::point_at`] would make, worked out and checked (it fits and it reads
    /// back) but not written, so a caller that changes other files too can find out first.
    pub(crate) fn plan(&self, target: &Target) -> Result<Planned> {
        let bytes = self.data.read()?;
        let bundle = Bundle::parse(bytes.clone())?;
        let found = locate(&bundle)?;
        let mut config = found.config.clone();
        config.release.login_server.clone_from(&target.login_server);
        config
            .release
            .fallback_login_server
            .clone_from(&target.login_server);
        if let Some(cdn) = &target.cdn_address {
            config.release.cdn_address.clone_from(cdn);
            config.release.fallback_cdn_address.clear();
        }
        if let Some(log) = &target.log_server {
            config.release.log_server_ip.clone_from(&log.host);
            config.release.log_server_port = log.port;
        }
        let mut patched = None;
        if config != found.config {
            let object = config.encode_to_size(found.size)?;
            patched = Some(bundle.patched(found.offset, &object)?);
        }
        if let Some(name) = &target.product_name {
            let base = match &patched {
                Some(p) => Bundle::parse(p.clone())?,
                None => bundle,
            };
            if let Some(renamed) = product::renamed(&base, name)? {
                patched = Some(renamed);
            }
        }
        if let Some(p) = &patched {
            verify(p, &config)?;
        }
        Ok(Planned {
            current: bytes,
            patched,
        })
    }

    pub(crate) fn apply(&self, planned: Planned) -> Result<Pointed> {
        match planned.patched {
            None => Ok(Pointed::Unchanged),
            Some(patched) => {
                self.data.write(&planned.current, &patched)?;
                Ok(Pointed::Changed)
            }
        }
    }

    pub fn restore(&self) -> Result<Restored> {
        let _held = FolderLock::exclusive(&self.root)?;
        self.restore_now()
    }

    /// [`Self::restore`], for a caller that holds the folder's lock.
    pub(crate) fn restore_now(&self) -> Result<Restored> {
        self.data
            .restore(|original| locate(&Bundle::parse(original.to_vec())?).map(drop))
    }
}

/// The one `InitConfigAsset` among the bundle's serialized files.
fn locate(bundle: &Bundle) -> Result<Located> {
    let mut found = Vec::new();
    for node in bundle
        .nodes()
        .iter()
        .filter(|n| n.flags & SERIALIZED != 0 && n.size >= SERIALIZED_HEADER as u64)
    {
        let start = bundle.read_node(node, 0, SERIALIZED_HEADER)?;
        let len = SerializedFile::header_len(&start)?;
        let table = SerializedFile::parse(&bundle.read_node(node, 0, len)?)?;
        for object in table
            .objects
            .iter()
            .filter(|o| o.class_id == MONO_BEHAVIOUR)
        {
            let bytes = bundle.read_node(node, object.offset, object.size as usize)?;
            if let Ok(config) = InitConfig::decode(&bytes)
                && config.name == InitConfig::NAME
            {
                found.push(Located {
                    offset: node.offset + object.offset,
                    size: bytes.len(),
                    config,
                });
            }
        }
    }
    match found.len() {
        0 => Err(Error::ConfigNotFound),
        1 => Ok(found.pop().expect("one")),
        n => Err(Error::ConfigAmbiguous(n)),
    }
}

/// Checks that the new file holds exactly the config that was meant.
fn verify(bytes: &[u8], want: &InitConfig) -> Result<()> {
    let bundle = Bundle::parse(bytes.to_vec()).map_err(|e| Error::Verify(e.to_string()))?;
    let found = locate(&bundle).map_err(|e| Error::Verify(e.to_string()))?;
    if found.config.release != want.release {
        return Err(Error::Verify("the release config differs".into()));
    }
    Ok(())
}
