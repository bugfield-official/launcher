mod common;

use std::fs;
use std::path::PathBuf;

use common::{english, scratch};
use launcher_model::launch::FoundGame;
use launcher_model::servers::{CustomServer, ServerLogin};
use launcher_model::settings::{AfterStart, Runner, Settings, SettingsError, Theme};
use launcher_model::speed::DownloadLimit;

fn full() -> Settings {
    Settings {
        game_folder: Some(PathBuf::from("/games/OverField")),
        game_version: Some("2026-10-24-12-00-58".into()),
        install_folder: Some("/games/new".into()),
        server: Some("play.example.net:18881".into()),
        custom_servers: vec![
            CustomServer {
                address: "a.example.net:18881".into(),
                login: ServerLogin::Bugfield,
            },
            CustomServer {
                address: "10.0.0.2:9000".into(),
                login: ServerLogin::Game,
            },
        ],
        after_start: AfterStart::KeepOpen,
        theme: Theme::Dark,
        runner: Runner::Proton {
            name: "Proton-GE Latest".into(),
        },
        launch_options: "/path/to/launch.sh %command%".into(),
        download_limit: DownloadLimit::parse("2.5"),
        dev_mode: true,
        dev_ca: Some(PathBuf::from("/certs/ca.pem")),
    }
}

#[test]
fn defaults_close_the_launcher_and_follow_the_system_theme() {
    let s = Settings::default();
    assert_eq!(s.after_start, AfterStart::Close);
    assert_eq!(s.theme, Theme::System);
    assert_eq!(s.runner, Runner::Automatic);
    assert_eq!(s.game_folder, None);
    assert_eq!(s.game_version, None);
    assert_eq!(s.server, None);
    assert!(s.custom_servers.is_empty());
    assert_eq!(s.download_limit, None);
}

#[test]
fn every_runner_survives_a_save() {
    let path = scratch("settings-runners").join("launcher.toml");
    for runner in [
        Runner::Automatic,
        Runner::Proton {
            name: "GE-Proton9-27".into(),
        },
        Runner::Wine,
        Runner::Command {
            command: vec!["umu-run".into(), "--flag".into()],
        },
        Runner::Command {
            command: Vec::new(),
        },
    ] {
        let s = Settings {
            runner: runner.clone(),
            ..Settings::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap().runner, runner);
    }
}

#[test]
fn the_runner_is_a_small_table() {
    let path = scratch("settings-runner-table").join("launcher.toml");
    full().save(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("[runner]\nkind = \"proton\"\nname = \"Proton-GE Latest\""),
        "{text}"
    );
    fs::write(&path, "[runner]\nkind = \"wine\"\n").unwrap();
    assert_eq!(Settings::load(&path).unwrap().runner, Runner::Wine);
}

#[test]
fn a_missing_file_means_the_defaults() {
    let dir = scratch("settings-missing");
    assert_eq!(
        Settings::load(&dir.join("launcher.toml")).unwrap(),
        Settings::default()
    );
}

#[test]
fn saves_and_loads_every_field() {
    let path = scratch("settings-roundtrip").join("launcher.toml");
    full().save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), full());
}

#[test]
fn every_choice_survives_a_save() {
    let path = scratch("settings-choices").join("launcher.toml");
    for after_start in AfterStart::ALL {
        for theme in Theme::ALL {
            let s = Settings {
                after_start,
                theme,
                ..Settings::default()
            };
            s.save(&path).unwrap();
            assert_eq!(Settings::load(&path).unwrap(), s);
        }
    }
}

#[test]
fn save_creates_the_folder_and_leaves_no_temporary_file() {
    let dir = scratch("settings-folder");
    let path = dir.join("Bugfield").join("launcher.toml");
    full().save(&path).unwrap();
    let names: Vec<_> = fs::read_dir(dir.join("Bugfield"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["launcher.toml"]);
}

#[test]
fn save_replaces_the_old_file() {
    let path = scratch("settings-replace").join("launcher.toml");
    full().save(&path).unwrap();
    Settings::default().save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), Settings::default());
}

/// Saves at once (two launchers, or a launcher's tasks) each write a copy of their own: every
/// save works, the file is whole (one of them), and no copy is left behind.
#[test]
fn saves_at_once_each_work_and_leave_one_whole_file() {
    let dir = scratch("settings-at-once");
    let path = dir.join("launcher.toml");
    let savers: Vec<_> = (0..4)
        .map(|i| {
            let path = path.clone();
            std::thread::spawn(move || {
                let s = if i % 2 == 0 {
                    full()
                } else {
                    Settings::default()
                };
                for _ in 0..50 {
                    s.save(&path).unwrap();
                }
            })
        })
        .collect();
    for saver in savers {
        saver.join().unwrap();
    }
    let loaded = Settings::load(&path).unwrap();
    assert!(loaded == full() || loaded == Settings::default());
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["launcher.toml"]);
}

#[test]
fn a_partial_file_takes_defaults_for_the_rest() {
    let path = scratch("settings-partial").join("launcher.toml");
    fs::write(&path, "theme = \"dark\"\n").unwrap();
    assert_eq!(
        Settings::load(&path).unwrap(),
        Settings {
            theme: Theme::Dark,
            ..Settings::default()
        }
    );
}

#[test]
fn choices_are_written_in_kebab_case() {
    let path = scratch("settings-kebab").join("launcher.toml");
    full().save(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("after_start = \"keep-open\""), "{text}");
    assert!(text.contains("theme = \"dark\""), "{text}");
    fs::write(&path, "after_start = \"minimise\"\n").unwrap();
    assert_eq!(
        Settings::load(&path).unwrap().after_start,
        AfterStart::Minimise
    );
}

#[test]
fn unreadable_settings_are_parse_errors() {
    let path = scratch("settings-bad").join("launcher.toml");
    for text in [
        "theme = \"purple\"",
        "after_start = \"close-it\"",
        "colour = \"blue\"",
        "runner = \"wine\"",
        "runner = []",
        "[runner]\nkind = \"steam\"",
        "[runner]\nkind = \"proton\"",
        "[runner]\nkind = \"proton\"\nname = \"x\"\ncommand = []",
        "[runner]\nname = \"x\"",
        "this is not toml",
    ] {
        fs::write(&path, text).unwrap();
        match Settings::load(&path) {
            Err(SettingsError::Parse { path: p, .. }) => assert_eq!(p, path),
            other => panic!("{text}: {other:?}"),
        }
    }
}

#[test]
fn a_folder_in_the_files_place_is_an_io_error() {
    let path = scratch("settings-dir").join("launcher.toml");
    fs::create_dir_all(&path).unwrap();
    assert!(matches!(
        Settings::load(&path),
        Err(SettingsError::Io { .. })
    ));
    assert!(matches!(full().save(&path), Err(SettingsError::Io { .. })));
    assert!(matches!(
        Settings::load_or_recover(&path),
        Err(SettingsError::Io { .. })
    ));
}

#[test]
fn recover_moves_a_bad_file_aside_and_uses_defaults() {
    let dir = scratch("settings-recover");
    let path = dir.join("launcher.toml");
    fs::write(&path, "theme = \"purple\"").unwrap();
    let loaded = Settings::load_or_recover(&path).unwrap();
    assert_eq!(loaded.settings, Settings::default());
    let bad = dir.join("launcher.toml.bad");
    assert_eq!(loaded.moved_aside.as_deref(), Some(bad.as_path()));
    assert_eq!(fs::read_to_string(&bad).unwrap(), "theme = \"purple\"");
    assert!(!path.exists());
    // The next save starts a new file; the player's old one stays aside.
    full().save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), full());
    assert_eq!(fs::read_to_string(&bad).unwrap(), "theme = \"purple\"");
}

#[test]
fn recover_keeps_good_and_missing_files_as_they_are() {
    let dir = scratch("settings-recover-good");
    let path = dir.join("launcher.toml");
    let missing = Settings::load_or_recover(&path).unwrap();
    assert_eq!(missing.settings, Settings::default());
    assert_eq!(missing.moved_aside, None);
    full().save(&path).unwrap();
    let good = Settings::load_or_recover(&path).unwrap();
    assert_eq!(good.settings, full());
    assert_eq!(good.moved_aside, None);
    assert!(path.exists() && !dir.join("launcher.toml.bad").exists());
}

#[test]
fn every_choice_has_its_own_label() {
    let after: Vec<_> = AfterStart::ALL.iter().map(|a| english(&a.text())).collect();
    assert_eq!(
        after,
        [
            "Close the launcher",
            "Minimise the launcher",
            "Keep it open"
        ]
    );
    let themes: Vec<_> = Theme::ALL.iter().map(|t| english(&t.text())).collect();
    assert_eq!(themes, ["Use system setting", "Light", "Dark"]);
}

#[test]
fn only_the_system_theme_follows_the_system() {
    for system_dark in [false, true] {
        assert_eq!(Theme::System.is_dark(system_dark), system_dark);
        assert!(!Theme::Light.is_dark(system_dark));
        assert!(Theme::Dark.is_dark(system_dark));
    }
}

#[test]
fn files_from_before_the_system_theme_still_read() {
    let path = scratch("settings-old-theme").join("launcher.toml");
    for (text, theme) in [
        ("theme = \"light\"", Theme::Light),
        ("theme = \"dark\"", Theme::Dark),
        ("theme = \"system\"", Theme::System),
        ("", Theme::System),
    ] {
        fs::write(&path, text).unwrap();
        assert_eq!(Settings::load(&path).unwrap().theme, theme, "{text}");
    }
}

#[test]
fn loading_notes_what_the_player_should_know() {
    use launcher_model::msg;
    use launcher_model::settings::load_noted;
    assert_eq!(
        load_noted(None),
        (Settings::default(), Some(msg::settings_no_place()))
    );

    let dir = scratch("settings-noted");
    let path = dir.join("launcher.toml");
    assert_eq!(
        load_noted(Some(&path)),
        (Settings::default(), None),
        "no file yet"
    );
    full().save(&path).unwrap();
    assert_eq!(load_noted(Some(&path)), (full(), None));

    std::fs::write(&path, "theme = [").unwrap();
    let bad = dir.join("launcher.toml.bad");
    assert_eq!(
        load_noted(Some(&path)),
        (
            Settings::default(),
            Some(msg::settings_moved_aside(bad.display().to_string()))
        )
    );

    // A folder where the file should be does not read at all.
    std::fs::create_dir_all(dir.join("folder.toml")).unwrap();
    let (settings, note) = load_noted(Some(&dir.join("folder.toml")));
    assert_eq!(settings, Settings::default());
    assert_eq!(note.unwrap().id(), msg::settings_not_loaded("").id());
}

#[test]
fn dev_mode_is_off_and_trusts_nothing_by_default() {
    let s = Settings::default();
    assert!(!s.dev_mode);
    assert_eq!(s.dev_ca, None);
    assert_eq!(s.trusted_ca(), None);
}

#[test]
fn turning_dev_mode_off_forgets_the_local_certificate() {
    let mut s = Settings::default();
    s.set_dev_mode(true);
    s.dev_ca = Some(PathBuf::from("/certs/ca.pem"));
    assert_eq!(s.trusted_ca(), Some(std::path::Path::new("/certs/ca.pem")));
    s.set_dev_mode(false);
    assert_eq!(s.dev_ca, None);
    assert_eq!(s.trusted_ca(), None);
    s.set_dev_mode(true);
    assert_eq!(s.trusted_ca(), None, "chosen again, not remembered");
}

#[test]
fn a_certificate_named_with_dev_mode_off_is_not_trusted() {
    let dir = scratch("settings-dev-edited");
    let path = dir.join("launcher.toml");
    std::fs::write(&path, "dev_mode = false\ndev_ca = \"/certs/ca.pem\"\n").unwrap();
    let s = Settings::load(&path).unwrap();
    assert_eq!(s.trusted_ca(), None);
    std::fs::write(&path, "dev_mode = true\ndev_ca = \"/certs/ca.pem\"\n").unwrap();
    let s = Settings::load(&path).unwrap();
    assert_eq!(s.trusted_ca(), Some(std::path::Path::new("/certs/ca.pem")));
}

#[test]
fn choosing_a_game_keeps_its_folder_and_build_together() {
    let path = scratch("settings-game").join("launcher.toml");
    let mut s = Settings::default();
    s.set_game(
        PathBuf::from("/games/OverField"),
        FoundGame {
            version: "2026-10-24-12-00-58".into(),
        },
    );
    assert_eq!(s.game_folder, Some(PathBuf::from("/games/OverField")));
    assert_eq!(s.game_version.as_deref(), Some("2026-10-24-12-00-58"));
    s.save(&path).unwrap();
    let back = Settings::load(&path).unwrap();
    assert_eq!(back.game_version.as_deref(), Some("2026-10-24-12-00-58"));
    // Another folder replaces both.
    s.set_game(
        PathBuf::from("/other"),
        FoundGame {
            version: "2026-12-01-00-00-00".into(),
        },
    );
    assert_eq!(s.game_folder, Some(PathBuf::from("/other")));
    assert_eq!(s.game_version.as_deref(), Some("2026-12-01-00-00-00"));
}

#[test]
fn settings_written_before_the_build_was_kept_still_read() {
    let path = scratch("settings-no-build").join("launcher.toml");
    fs::write(&path, "game_folder = \"/games/OverField\"\n").unwrap();
    let s = Settings::load(&path).unwrap();
    assert_eq!(s.game_folder, Some(PathBuf::from("/games/OverField")));
    assert_eq!(s.game_version, None);
}

/// Added servers as earlier launchers saved them (plain addresses) read as the Bugfield login.
/// Saved again, each carries its login.
#[test]
fn added_servers_saved_before_the_login_choice_keep_the_bugfield_login() {
    let path = scratch("settings-old-servers").join("launcher.toml");
    fs::write(
        &path,
        "custom_servers = [\"127.0.0.1:18881\", { address = \"g.example:1\", login = \"game\" }, \
         { address = \"b.example:1\" }]\n",
    )
    .unwrap();
    let s = Settings::load(&path).unwrap();
    assert_eq!(
        s.custom_servers,
        [
            CustomServer {
                address: "127.0.0.1:18881".into(),
                login: ServerLogin::Bugfield,
            },
            CustomServer {
                address: "g.example:1".into(),
                login: ServerLogin::Game,
            },
            CustomServer {
                address: "b.example:1".into(),
                login: ServerLogin::Bugfield,
            },
        ]
    );
    s.save(&path).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("login = \"bugfield\""), "{saved}");
    assert!(saved.contains("login = \"game\""), "{saved}");
    assert_eq!(Settings::load(&path).unwrap(), s);
}

#[test]
fn an_added_server_with_an_unknown_login_does_not_read() {
    let path = scratch("settings-bad-login").join("launcher.toml");
    fs::write(
        &path,
        "custom_servers = [{ address = \"a.example\", login = \"steam\" }]\n",
    )
    .unwrap();
    assert!(Settings::load(&path).is_err());
}

#[test]
fn a_paused_install_is_gone_on_with_while_it_is_there() {
    let dir = scratch("settings-install");
    let mut settings = Settings::default();
    assert_eq!(settings.paused_install(), None);
    settings.install_folder = Some(dir.clone());
    assert_eq!(settings.paused_install(), None, "nothing was begun there");
    let install = launcher_core::install::Install::begin(&dir, "2026-10-24-12-00-58").unwrap();
    assert_eq!(settings.paused_install(), Some(dir.as_path()));
    install.finish().unwrap();
    assert_eq!(settings.paused_install(), None, "the game is whole");
    // A game found or chosen meanwhile leaves it to go on.
    launcher_core::install::Install::begin(&dir, "2026-10-24-12-00-58").unwrap();
    let found = launcher_model::launch::FoundGame {
        version: "1".into(),
    };
    settings.set_game(PathBuf::from("/games/OverField"), found);
    assert_eq!(settings.paused_install(), Some(dir.as_path()));
}

#[test]
fn a_download_limit_is_kept_in_kb_and_in_range() {
    let path = scratch("settings-limit").join("launcher.toml");
    full().save(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("download_limit = 2560\n"), "{text}");
    for (kept, limit) in [
        ("1", DownloadLimit::LEAST),
        ("99999999", DownloadLimit::MOST),
    ] {
        fs::write(&path, format!("download_limit = {kept}\n")).unwrap();
        assert_eq!(Settings::load(&path).unwrap().download_limit, Some(limit));
    }
    Settings::default().save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap().download_limit, None);
}
