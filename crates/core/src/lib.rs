//! Points an OverField client at a Bugfield server and puts it back, reads and fills the
//! game's content cache, and installs the game.

mod address;
pub mod chunks;
mod client;
pub mod content;
mod error;
mod game;
mod init_config;
pub mod install;
mod lock;
pub mod metadata;
mod product;
pub mod receive;
mod tracked;

pub use address::{Address, AddressError, DEFAULT_PORT, LOG_PORT, LONGEST_ADDRESS};
pub use client::{Client, LogServer, Pointed, Restored, State, Target};
pub use error::{Error, Result};
pub use game::{
    APPSFLYER_URLS, FORCE_UPDATE_PATH, GameFolder, GameState, LOGIN_EXE, METADATA, NOWHERE,
    OFFICIAL_FORCE_UPDATE_URL, OFFICIAL_SDK_URL, SET_UP, SdkLogin, Setup,
};
pub use init_config::{ConfigProperty, InitConfig, PPtr};
pub use lock::LOCK_FILE;
pub use product::PRODUCT_NAME;

#[cfg(feature = "testing")]
pub mod testing;
