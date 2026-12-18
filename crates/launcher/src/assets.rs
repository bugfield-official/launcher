//! Icons. Every icon the launcher draws is listed here: Lucide icons by name (embedded on
//! their own, not gpui-kit's whole catalog) and the one the launcher draws itself.
//! gpui-kit's default set stays behind them for its own widgets.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

// The Lucide icons, by their names here and their paths below.
gpui_kit::assets::icon_assets!(
    Lucide,
    [
        ChevronDown,
        ChevronLeft,
        ChevronRight,
        Settings,
        CircleUserRound,
        LoaderCircle,
        Check,
        Plus,
        LogOut,
        KeyRound,
        Play,
        Download,
        Pause,
        Minus,
        WindowClose,
        X,
    ]
);

pub const CHEVRON: &str = "icons/chevron-down.svg";
pub const CHEVRON_LEFT: &str = "icons/chevron-left.svg";
pub const CHEVRON_RIGHT: &str = "icons/chevron-right.svg";
pub const GEAR: &str = "icons/settings.svg";
pub const USER: &str = "icons/circle-user-round.svg";
pub const LOADER: &str = "icons/loader-circle.svg";
pub const CHECK: &str = "icons/check.svg";
pub const PLUS: &str = "icons/plus.svg";
pub const LOG_OUT: &str = "icons/log-out.svg";
pub const KEY: &str = "icons/key-round.svg";
pub const PLAY: &str = "icons/play.svg";
pub const DOWNLOAD: &str = "icons/download.svg";
pub const PAUSE: &str = "icons/pause.svg";
pub const MINIMISE: &str = "icons/minus.svg";
pub const CLOSE: &str = "icons/window-close.svg";
/// Removes a server the player added.
pub const REMOVE: &str = "icons/x.svg";
/// The launcher's own.
pub const HOME: &str = "icons/bugfield/home.svg";

/// Every icon above, for the check at start.
pub const ICONS: [&str; 17] = [
    CHEVRON,
    CHEVRON_LEFT,
    CHEVRON_RIGHT,
    GEAR,
    USER,
    LOADER,
    CHECK,
    PLUS,
    LOG_OUT,
    KEY,
    PLAY,
    DOWNLOAD,
    PAUSE,
    MINIMISE,
    CLOSE,
    REMOVE,
    HOME,
];

const OWN: [(&str, &[u8]); 1] = [(HOME, include_bytes!("../assets/icons/home.svg"))];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = OWN.iter().find(|(own, _)| *own == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some(bytes) = Lucide.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(Lucide.list(path)?);
        paths.extend(
            OWN.iter()
                .filter(|(own, _)| own.starts_with(path))
                .map(|(own, _)| SharedString::from(*own)),
        );
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// The launcher's icons that are neither its own nor in the Lucide list above, so they draw
/// as nothing (or only by luck from gpui-kit's set). They are logged at start.
pub fn missing() -> Vec<&'static str> {
    ICONS
        .into_iter()
        .filter(|path| {
            !OWN.iter().any(|(own, _)| own == path) && !matches!(Lucide.load(path), Ok(Some(_)))
        })
        .collect()
}
