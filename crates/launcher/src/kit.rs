//! The player kit beside the launcher: the server list, the art and the fonts. None of it is
//! part of the repository (the art is the game's); a missing piece only leaves that part plain
//! (without servers.toml, the launcher lists Bugfield's own server: servers::DEFAULT_KIT).
//!
//! ```text
//! servers.toml        the servers the launcher lists
//! art/home.jpg        the background (blurred by the launcher for Settings and the panels)
//! art/banner.jpg      the news banner when a notice has no picture
//! art/logo.png        the Bugfield logo, white on transparent, shown on Home
//! fonts/*.ttf|otf|ttc the text and wordmark fonts
//! login/PCSDKUI.exe   the SDK login, put in the game in place of the SDK's window on a server
//!                     with the Bugfield login
//! ```

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, Image, ImageFormat};
use launcher_model::servers::{KIT_FILE, Server, ServerList};

const SDK_LOGIN: &str = "login/PCSDKUI.exe";
const FONT_EXTENSIONS: [&str; 3] = ["ttf", "otf", "ttc"];
/// The text font, when the kit brings it.
pub const TEXT_FONT: &str = "Noto Sans";
/// The wordmark font, when the kit brings it.
pub const WORDMARK_FONT: &str = "Montserrat";

pub struct Kit {
    pub servers: Vec<Server>,
    /// Why servers.toml did not read, to show the player.
    pub servers_error: Option<String>,
    pub home_art: Option<Arc<Image>>,
    pub banner_art: Option<Arc<Image>>,
    pub logo: Option<Arc<Image>>,
    /// Families of the fonts the kit registered.
    pub font_families: Vec<String>,
    /// The SDK login for the game, if the kit has it.
    pub sdk_login: Option<Arc<[u8]>>,
}

impl Kit {
    /// The kit folder: `--kit <folder>` on the command line, else the launcher's own folder.
    pub fn folder() -> PathBuf {
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            if arg == "--kit"
                && let Some(dir) = args.next()
            {
                return dir.into();
            }
        }
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_owned))
            .unwrap_or_default()
    }

    /// Reads the kit and registers its fonts.
    pub fn load(dir: &Path, cx: &mut App) -> Self {
        let (servers, servers_error) =
            ServerList::from_kit_file(std::fs::read_to_string(dir.join(KIT_FILE)));
        if let Some(error) = &servers_error {
            log::error!("{error}");
        }
        let sdk_login = match std::fs::read(dir.join(SDK_LOGIN)) {
            Ok(bytes) => Some(Arc::from(bytes)),
            Err(e) => {
                log::error!("{SDK_LOGIN}: {e}");
                None
            }
        };
        Kit {
            servers,
            servers_error,
            home_art: picture(&dir.join("art/home.jpg"), ImageFormat::Jpeg),
            banner_art: picture(&dir.join("art/banner.jpg"), ImageFormat::Jpeg),
            logo: picture(&dir.join("art/logo.png"), ImageFormat::Png),
            font_families: register_fonts(&dir.join("fonts"), cx),
            sdk_login,
        }
    }

    pub fn has_font(&self, family: &str) -> bool {
        self.font_families.iter().any(|f| f == family)
    }
}

fn picture(path: &Path, format: ImageFormat) -> Option<Arc<Image>> {
    match std::fs::read(path) {
        Ok(bytes) => Some(Arc::new(Image::from_bytes(format, bytes))),
        Err(e) => {
            log::info!("{}: {e}", path.display());
            None
        }
    }
}

/// Registers every font file in `dir`; returns the families now available.
fn register_fonts(dir: &Path, cx: &mut App) -> Vec<String> {
    let fonts: Vec<Cow<'static, [u8]>> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| FONT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        })
        .filter_map(|path| std::fs::read(path).ok().map(Cow::Owned))
        .collect();
    if fonts.is_empty() {
        return Vec::new();
    }
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        log::error!("fonts in {}: {e}", dir.display());
        return Vec::new();
    }
    cx.text_system().all_font_names()
}
