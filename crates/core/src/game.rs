//! Everything the launcher changes in a game folder to play on a server:
//! - `data.unity3d`: the dispatch, update files and log server ([`Client`]);
//! - `global-metadata.dat`: the constant strings in the game's code, a few of which are
//!   changed. The login SDK's web API (`PackageSettings.baseUrl`) points at the server when it
//!   has the launcher's login; the game reports the player's session there (a heartbeat every
//!   minute, with the session's token). The reinstall order (`ForceUpdateConfig.json`, read
//!   when the dispatch names another program version) points at the server. AppsFlyer's
//!   reports (install, session and purchase events, with the device's id) go nowhere;
//! - `PCSDKUI.exe`: the login SDK's window, which the game opens to log in. For a server with
//!   the launcher's login it is replaced by the launcher's SDK login, which logs in with the
//!   session the launcher hands it; for any other server the game keeps its own ([`SdkLogin`]).
//!
//! Each file keeps its own original (see [`crate::tracked`]); restoring puts back every file the
//! launcher changed.

use std::path::Path;

use crate::address::Address;
use crate::client::{Client, DATA, Pointed, Restored, State, Target};
use crate::error::{Error, Result};
use crate::lock::FolderLock;
use crate::metadata::{self, Metadata};
use crate::tracked::Tracked;

pub const METADATA: &str = "launcher_Data/il2cpp_data/Metadata/global-metadata.dat";
pub const LOGIN_EXE: &str = "launcher_Data/Plugins/Win/PCSDK_release/PCSDKUI.exe";
/// The files the launcher changes to set a game up.
pub const SET_UP: [&str; 3] = [DATA, METADATA, LOGIN_EXE];
/// The login SDK's web API as the game ships it.
pub const OFFICIAL_SDK_URL: &str = "https://sdkapi-of-global.inutan.com";
/// The reinstall order as the game ships it: on the official CDN.
pub const OFFICIAL_FORCE_UPDATE_URL: &str =
    "http://cdn-of-global.inutan.com/Packages/ForceUpdateConfig.json";
/// Where a dispatch serves the reinstall order.
pub const FORCE_UPDATE_PATH: &str = "/Packages/ForceUpdateConfig.json";
/// AppsFlyer's report addresses as the game ships them, live and test.
pub const APPSFLYER_URLS: [&str; 6] = [
    "https://events.appsflyer.com/v1.0/c2s/first_open/app/nativepc/",
    "https://events.appsflyer.com/v1.0/c2s/session/app/nativepc/",
    "https://events.appsflyer.com/v1.0/c2s/inapp/app/nativepc/",
    "https://sandbox-events.appsflyer.com/v1.0/c2s/first_open/app/nativepc/",
    "https://sandbox-events.appsflyer.com/v1.0/c2s/session/app/nativepc/",
    "https://sandbox-events.appsflyer.com/v1.0/c2s/inapp/app/nativepc/",
];
/// Where AppsFlyer's reports go instead: port 0, which nothing can listen on, so each report
/// fails on this computer before a byte is sent. The game logs the failure and goes on.
pub const NOWHERE: &str = "http://127.0.0.1:0/";
/// The largest SDK login program accepted, far above what one needs.
const MAX_LOGIN_EXE: usize = 16 * 1024 * 1024;

/// How the game logs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdkLogin<'a> {
    /// The launcher's SDK login, put in place of the SDK's login window: a Windows program.
    Launcher(&'a [u8]),
    /// The game's own login window and SDK address, as it shipped them or as the server's
    /// updates bring them.
    Game,
}

/// What a game folder is set up for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup<'a> {
    pub client: Target,
    /// The login SDK's web API, `http://` or `https://`, no path.
    pub sdk_url: String,
    /// The reinstall order's address, `http://` or `https://`.
    pub force_update_url: String,
    pub login: SdkLogin<'a>,
}

impl<'a> Setup<'a> {
    /// The setup for a server: its dispatch for the client and for the reinstall order, and its
    /// update files at `updates` (the address its dispatch gives the game).
    ///
    /// With the launcher's login the SDK reports to the server too, so the session's token goes
    /// back to the server that issued it. With the game's own login the SDK keeps the game's own
    /// address.
    pub fn for_address(address: &Address, updates: &str, login: SdkLogin<'a>) -> Self {
        Setup {
            client: Target::for_address(address, updates),
            sdk_url: match login {
                SdkLogin::Launcher(_) => address.login_server(),
                SdkLogin::Game => OFFICIAL_SDK_URL.to_owned(),
            },
            force_update_url: format!("{}{FORCE_UPDATE_PATH}", address.login_server()),
            login,
        }
    }
}

/// What a game folder is set up for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameState {
    pub client: State,
    pub sdk_url: String,
    /// The SDK's login window is the launcher's SDK login.
    pub login_replaced: bool,
}

impl GameState {
    /// Any of the files is the launcher's.
    pub fn changed(&self) -> bool {
        self.client.patched || self.sdk_url != OFFICIAL_SDK_URL || self.login_replaced
    }
}

pub struct GameFolder {
    client: Client,
    metadata: Tracked,
    login: Tracked,
}

impl GameFolder {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        let client = Client::open(root)?;
        for file in [METADATA, LOGIN_EXE] {
            if !root.join(file).is_file() {
                return Err(Error::NotAClient {
                    path: root.to_owned(),
                    missing: file.into(),
                });
            }
        }
        Ok(GameFolder {
            client,
            metadata: Tracked::new(root.join(METADATA)),
            login: Tracked::new(root.join(LOGIN_EXE)),
        })
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn state(&self) -> Result<GameState> {
        let _held = FolderLock::shared(self.client.root())?;
        let client = self.client.state_now()?;
        let current = self.metadata.read()?;
        let index = sdk_literal(&self.metadata.original(&current)?)?;
        let sdk_url = Metadata::parse(&current)?
            .value(index)
            .map(|v| String::from_utf8_lossy(v).into_owned())
            .ok_or_else(|| Error::Metadata("the SDK address points outside the file".into()))?;
        let login_replaced = self.login.is_ours(&self.login.read()?)?;
        Ok(GameState {
            client,
            sdk_url,
            login_replaced,
        })
    }

    /// Sets the folder up for `setup`. Every change is worked out and checked before any file
    /// is written; the dispatch changes last, so a failed write on the way leaves the game on
    /// its old server.
    pub fn point_at(&self, setup: &Setup) -> Result<Pointed> {
        check_url(&setup.sdk_url, false)?;
        check_url(&setup.force_update_url, true)?;
        if let Some(updates) = &setup.client.cdn_address {
            check_url(updates, true)?;
        }
        if let SdkLogin::Launcher(exe) = setup.login {
            check_login_exe(exe)?;
        }
        let _held = FolderLock::exclusive(self.client.root())?;
        let (current_metadata, new_metadata) = self.plan_metadata(setup)?;
        let client = self.client.plan(&setup.client)?;
        let metadata = if new_metadata == current_metadata {
            Pointed::Unchanged
        } else {
            self.metadata.write(&current_metadata, &new_metadata)?;
            Pointed::Changed
        };
        let login = self.set_login(setup.login)?;
        let client = self.client.apply(client)?;
        Ok(if [metadata, login, client].contains(&Pointed::Changed) {
            Pointed::Changed
        } else {
            Pointed::Unchanged
        })
    }

    /// Puts back every file the launcher changed.
    pub fn restore(&self) -> Result<Restored> {
        let _held = FolderLock::exclusive(self.client.root())?;
        let results = [
            self.client.restore_now()?,
            self.metadata
                .restore(|original| sdk_literal(original).map(drop))?,
            self.login.restore(check_login_exe)?,
        ];
        Ok(if results.contains(&Restored::Restored) {
            Restored::Restored
        } else {
            Restored::NothingToRestore
        })
    }

    /// The metadata now and as `setup` wants it. Always made from the original, so repeated
    /// changes never pile up.
    fn plan_metadata(&self, setup: &Setup) -> Result<(Vec<u8>, Vec<u8>)> {
        let current = self.metadata.read()?;
        let original = self.metadata.original(&current)?;
        let changed = metadata::rewrite(&original, &literal_changes(&original, setup)?)?;
        Ok((current, changed))
    }

    /// Puts in the login window `login` wants: the launcher's in place of the SDK's, or the
    /// SDK's own back.
    fn set_login(&self, login: SdkLogin) -> Result<Pointed> {
        match login {
            SdkLogin::Launcher(sdk_login) => {
                let current = self.login.read()?;
                if current == sdk_login {
                    return Ok(Pointed::Unchanged);
                }
                self.login.write(&current, sdk_login)?;
                Ok(Pointed::Changed)
            }
            SdkLogin::Game => Ok(match self.login.restore(check_login_exe)? {
                Restored::Restored => Pointed::Changed,
                Restored::NothingToRestore => Pointed::Unchanged,
            }),
        }
    }
}

/// Every literal the launcher changes, with its new text. The SDK's address must be there
/// once; the others are changed wherever they are, and a game without them needs no change.
fn literal_changes<'s>(original: &[u8], setup: &'s Setup) -> Result<Vec<(usize, &'s str)>> {
    let metadata = Metadata::parse(original)?;
    let mut changes = vec![(sdk_literal(original)?, setup.sdk_url.as_str())];
    let mut everywhere = |official: &str, text: &'s str| {
        changes.extend(
            metadata
                .find(official)
                .iter()
                .map(|found| (found.index, text)),
        );
    };
    everywhere(OFFICIAL_FORCE_UPDATE_URL, &setup.force_update_url);
    for official in APPSFLYER_URLS {
        everywhere(official, NOWHERE);
    }
    Ok(changes)
}

/// The literal holding the SDK's address, in metadata as the game shipped it.
fn sdk_literal(original: &[u8]) -> Result<usize> {
    match Metadata::parse(original)?.find(OFFICIAL_SDK_URL).as_slice() {
        [one] => Ok(one.index),
        found => Err(Error::SdkUrlNotFound(found.len())),
    }
}

/// An `http://` or `https://` address of printable ASCII, with a path only if `path`.
fn check_url(url: &str, path: bool) -> Result<()> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"));
    let fine = rest.is_some_and(|rest| {
        let host = rest.split('/').next().unwrap_or_default();
        !host.is_empty() && (path || host == rest) && rest.bytes().all(|b| b.is_ascii_graphic())
    });
    if fine {
        Ok(())
    } else {
        Err(Error::BadUrl(url.to_owned()))
    }
}

/// A Windows program (it starts with `MZ`) of a sensible size.
fn check_login_exe(bytes: &[u8]) -> Result<()> {
    if bytes.starts_with(b"MZ") && bytes.len() <= MAX_LOGIN_EXE {
        Ok(())
    } else {
        Err(Error::BadLoginExe)
    }
}
