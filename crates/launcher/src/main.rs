//! Bugfield Launcher: pick a server, read its notices, and start OverField on it.
//!
//!     bugfield-launcher [--kit <folder>]
//!
//! The kit (server list, art, fonts) is read from the launcher's own folder unless `--kit`
//! names another.

// On Windows, only the launcher's window opens, without a console behind it.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod assets;
mod form;
mod frame;
mod frost;
mod home_page;
mod kit;
mod logfile;
mod login_page;
mod motion;
mod palette;
mod password_page;
mod settings_page;
mod view;
mod widgets;

use std::sync::Arc;

use gpui_kit::component::Theme as KitTheme;
use launcher_model::i18n::Catalog;
use launcher_model::paths;
use launcher_model::self_update;
use launcher_model::settings;

use crate::kit::{Kit, TEXT_FONT};
use crate::palette::Palette;

/// Tells the installer that a launcher runs, so that it asks to close it first: it looks for a
/// mutex of this name (tools/package/windows.nsi). Windows drops it when the launcher ends.
#[cfg(windows)]
fn announce_running() {
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::w;

    // SAFETY: the name is a constant; the handle stays open for as long as the launcher runs.
    if let Err(e) = unsafe { CreateMutexW(None, false, w!("BugfieldLauncher")) } {
        log::warn!("the installer will not see this launcher run: {e}");
    }
}

fn main() {
    logfile::start();
    #[cfg(windows)]
    announce_running();
    if let Some(data) = paths::default_data_folder() {
        self_update::tidy(&data);
    }
    let settings_path = paths::default_settings_file();
    let (settings, note) = settings::load_noted(settings_path.as_deref());
    if let Some(note) = &note {
        log::warn!("settings: {note:?}");
    }
    // English only for now; the catalog falls back to it for any language added later.
    // TODO: Goes once the launcher ships another language and picks the player's.
    let catalog = Arc::new(Catalog::english());
    for icon in assets::missing() {
        log::error!("icon {icon} is not among the launcher's icons: it draws as nothing");
    }
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            // Fonts first: the kit's theme looks its fonts up while it starts.
            let kit = Arc::new(Kit::load(&Kit::folder(), cx));
            gpui_kit::init(cx);
            if kit.has_font(TEXT_FONT) {
                KitTheme::global_mut(cx).font_family = TEXT_FONT.into();
            }
            Palette::of(settings.theme, palette::is_dark(cx.window_appearance())).apply(cx);
            cx.set_reduce_motion(motion::reduced());
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            app::open(settings, settings_path, note, kit, catalog, cx);
        });
}
