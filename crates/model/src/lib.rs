//! What Bugfield Launcher knows and decides, apart from drawing it: the player's settings, the
//! server list and each server's status, the servers' notices and event banners and their
//! pictures, how the game is started, and the state of the Home screen. The window only shows
//! this state and passes clicks in. What it shows is [`i18n::Text`], put into words by an
//! [`i18n::Catalog`].

pub mod account;
pub mod art;
mod atomic;
pub mod events;
pub mod game_settings;
pub mod home;
pub mod i18n;
pub mod install;
pub mod launch;
pub mod launch_options;
pub mod launcher_update;
pub mod login;
pub mod msg;
pub mod news;
pub mod options;
pub mod password;
pub mod paths;
pub mod pictures;
pub mod proton;
pub mod self_update;
pub mod servers;
pub mod settings;
pub mod slideshow;
pub mod speed;
pub mod status;
pub mod steam;
mod transfer;
pub mod update;
pub mod updates;
