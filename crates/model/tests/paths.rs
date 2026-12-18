use std::ffi::OsString;
use std::path::PathBuf;

use launcher_model::paths::{
    LOG_FILE, PREVIOUS_LOG_FILE, Platform, data_folder, log_file, settings_file,
};

fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
    move |name| {
        pairs
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| OsString::from(v))
    }
}

#[test]
fn windows_uses_appdata() {
    assert_eq!(
        settings_file(
            Platform::Windows,
            env(&[("APPDATA", r"C:\Users\p\AppData\Roaming")])
        ),
        Some(
            PathBuf::from(r"C:\Users\p\AppData\Roaming")
                .join("Bugfield")
                .join("launcher.toml")
        )
    );
}

#[test]
fn windows_without_appdata_has_no_place() {
    assert_eq!(
        settings_file(Platform::Windows, env(&[("HOME", "/home/p")])),
        None
    );
    assert_eq!(
        settings_file(Platform::Windows, env(&[("APPDATA", "")])),
        None
    );
}

#[test]
fn unix_prefers_xdg_config_home() {
    assert_eq!(
        settings_file(
            Platform::Unix,
            env(&[("XDG_CONFIG_HOME", "/cfg"), ("HOME", "/home/p")])
        ),
        Some(PathBuf::from("/cfg/bugfield/launcher.toml"))
    );
}

#[test]
fn unix_falls_back_to_home_config() {
    let expected = Some(PathBuf::from("/home/p/.config/bugfield/launcher.toml"));
    assert_eq!(
        settings_file(Platform::Unix, env(&[("HOME", "/home/p")])),
        expected
    );
    // An empty or relative XDG_CONFIG_HOME is to be ignored, as the spec says.
    assert_eq!(
        settings_file(
            Platform::Unix,
            env(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/p")])
        ),
        expected
    );
    assert_eq!(
        settings_file(
            Platform::Unix,
            env(&[("XDG_CONFIG_HOME", "relative/cfg"), ("HOME", "/home/p")])
        ),
        expected
    );
}

#[test]
fn unix_without_any_home_has_no_place() {
    assert_eq!(settings_file(Platform::Unix, env(&[])), None);
    assert_eq!(
        settings_file(Platform::Unix, env(&[("APPDATA", "/x")])),
        None
    );
}

#[test]
fn current_platform_matches_the_build() {
    assert_eq!(
        Platform::current(),
        if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Unix
        }
    );
}

#[test]
fn data_goes_in_the_platforms_data_place() {
    assert_eq!(
        data_folder(
            Platform::Windows,
            env(&[("LOCALAPPDATA", r"C:\Users\p\AppData\Local")])
        ),
        Some(PathBuf::from(r"C:\Users\p\AppData\Local").join("Bugfield"))
    );
    assert_eq!(
        data_folder(
            Platform::Windows,
            env(&[("APPDATA", r"C:\x"), ("LOCALAPPDATA", "")])
        ),
        None
    );
    assert_eq!(
        data_folder(
            Platform::Unix,
            env(&[("XDG_DATA_HOME", "/data"), ("HOME", "/home/p")])
        ),
        Some(PathBuf::from("/data/bugfield"))
    );
    // An empty or relative XDG_DATA_HOME is ignored.
    let home = Some(PathBuf::from("/home/p/.local/share/bugfield"));
    assert_eq!(
        data_folder(
            Platform::Unix,
            env(&[("XDG_DATA_HOME", ""), ("HOME", "/home/p")])
        ),
        home
    );
    assert_eq!(
        data_folder(
            Platform::Unix,
            env(&[("XDG_DATA_HOME", "relative/data"), ("HOME", "/home/p")])
        ),
        home
    );
    assert_eq!(data_folder(Platform::Unix, env(&[])), None);
}

/// The log goes in the data folder, never beside the program (an installed launcher's folder
/// may not be writable); with no data folder there is no log.
#[test]
fn the_log_goes_in_the_data_folder() {
    assert_eq!(
        log_file(
            Platform::Windows,
            env(&[("LOCALAPPDATA", r"C:\Users\p\AppData\Local")])
        ),
        Some(
            PathBuf::from(r"C:\Users\p\AppData\Local")
                .join("Bugfield")
                .join("launcher.log")
        )
    );
    assert_eq!(
        log_file(Platform::Unix, env(&[("HOME", "/home/p")])),
        Some(PathBuf::from("/home/p/.local/share/bugfield/launcher.log"))
    );
    assert_eq!(log_file(Platform::Windows, env(&[])), None);
    assert_eq!(log_file(Platform::Unix, env(&[])), None);
    assert_ne!(LOG_FILE, PREVIOUS_LOG_FILE);
}
