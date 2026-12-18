//! The launcher's colours: the game's own (white, dark grey text, teal main button), with
//! see-through panels over the art, in a light and a dark theme; and gpui-kit's widgets set to
//! match.

use gpui_kit::component::Theme as KitTheme;
use gpui_kit::{App, Hsla, WindowAppearance, rgb, rgba};
use launcher_model::settings::Theme;

/// The system is set to a dark appearance.
pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// The main button: the game's teal, a little deeper so white text reads (3:1 at 19 px bold).
pub const ACCENT: u32 = 0x00a3a9;
pub const ACCENT_HOVER: u32 = 0x00959b;
/// A server that answers.
pub const ONLINE: u32 = 0x00afb5;
/// A server that does not answer.
pub const OFFLINE: u32 = 0xa4a4a4;
pub const WHITE: u32 = 0xffffff;
/// The Dev Mode tag: outline and text in the game's teal, nothing filled (6.2:1 over the kit's
/// night sky there).
pub const DEV_TAG: u32 = 0x00afb5;
/// The rail over the art.
pub const RAIL: u32 = 0x0e122275;
/// A white wash for buttons on the rail and title bar.
pub const HOVER_ON_ART: u32 = 0xffffff29;
/// The game's active tab, blue into cyan.
pub const ACTIVE_FROM: u32 = 0x2692de;
pub const ACTIVE_TO: u32 = 0x57d2e7;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub ink: Hsla,
    /// Secondary text; dark enough to read on a panel over bright art.
    pub muted: Hsla,
    /// Panels over the art: see-through, as far as muted text still reads (4.5:1) with the
    /// brightest or darkest art behind.
    pub panel: Hsla,
    pub line: Hsla,
    pub divider: Hsla,
    /// Hover inside a panel.
    pub soft: Hsla,
    /// Text fields: solid, so typing stays easy to read.
    pub field: Hsla,
    pub strong: Hsla,
    pub strong_ink: Hsla,
    pub error: Hsla,
}

impl Palette {
    /// The palette for a `theme`, given whether the system is set to dark.
    pub fn of(theme: Theme, system_dark: bool) -> Self {
        if theme.is_dark(system_dark) {
            Self::dark()
        } else {
            Self::light()
        }
    }

    fn light() -> Self {
        Palette {
            ink: rgb(0x3a3a3a).into(),
            muted: rgb(0x555555).into(),
            panel: rgba(0xffffffcc).into(),
            line: rgba(0xffffff8c).into(),
            divider: rgba(0x0000001a).into(),
            soft: rgba(0x00000012).into(),
            field: rgb(0xffffff).into(),
            strong: rgb(0x373737).into(),
            strong_ink: rgb(0xffffff).into(),
            error: rgb(0xb3263e).into(),
        }
    }

    fn dark() -> Self {
        Palette {
            ink: rgb(0xececec).into(),
            muted: rgb(0xb8b8b8).into(),
            panel: rgba(0x1e1e22d1).into(),
            line: rgba(0xffffff1f).into(),
            divider: rgba(0xffffff17).into(),
            soft: rgba(0xffffff14).into(),
            field: rgb(0x1f1f22).into(),
            strong: rgb(0xececec).into(),
            strong_ink: rgb(0x262626).into(),
            error: rgb(0xff8a9b).into(),
        }
    }

    /// Sets gpui-kit's colours (text fields, popovers) to this palette.
    pub fn apply(self, cx: &mut App) {
        let colors = &mut KitTheme::global_mut(cx).colors;
        colors.background = self.field;
        colors.foreground = self.ink;
        colors.input = self.divider;
        colors.border = self.divider;
        colors.ring = rgb(ONLINE).into();
        colors.caret = self.ink;
        colors.muted_foreground = self.muted;
        colors.popover = self.panel;
        colors.popover_foreground = self.ink;
        colors.accent = self.soft;
        colors.accent_foreground = self.ink;
        colors.selection = rgba(0x00afb540).into();
        // The frame gpui-kit draws on Linux: no line round the window, the art meets the shadow.
        colors.window_border = gpui_kit::transparent_black();
    }
}
