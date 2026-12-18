//! Importing the Steam game's settings into the launcher's prefix: which values and files are
//! copied (and which never are), what is kept, refusals, and finding Steam's prefix.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::scratch;
use launcher_model::game_settings::{
    ImportError, Imported, STEAM_APP, import, import_from_steam, is_setting, steam_game_prefix,
    steam_libraries,
};
use launcher_model::msg;

const HEADER: &str = "WINE REGISTRY Version 2\n;; All keys relative to \\\\User\\\\S-1-5-21-0-0-0-1000\n\n#arch=win64\n";

/// The Steam game's registry: settings, an analytics record and an account id over several
/// lines, a last-login value, and another key after.
fn steam_reg() -> String {
    format!(
        "{HEADER}
[Software\\\\Inutan\\\\OverField] 1795366563
#time=1dc5bd2f1e2a3b4
\"Screenmanager Resolution Width_h182942802\"=dword:00000780
\"Screenmanager Fullscreen mode_h3630240806\"=dword:00000001
\"UnityGraphicsQuality_h1669003810\"=dword:00000002
\"OptNoCameraShake_h12345\"=hex:01,00,\\
  00,00
\"3e9b196609224f889fbc769234200511_#account_id_h2046623200\"=hex:38,38,\\
  00
\"lastloginuid_h44\"=hex:31,32
\"UnitySelectMonitor_h17969598\"=dword:00000000

[Software\\\\Wine] 1795366563
\"Version\"=\"win10\"
"
    )
}

/// The launcher's registry after a start: its own Bugfield key (an older window width and a
/// minimap pin), and another key after.
fn launcher_reg() -> String {
    format!(
        "{HEADER}
[Software\\\\Inutan\\\\Bugfield] 1795366999
#time=1dc5bd2f1e2a3c5
\"Screenmanager Resolution Width_h182942802\"=dword:00000500
\"minimap_pins_h9\"=hex:01,\\
  02

[Software\\\\Wine\\\\Fonts] 1795366999
\"LogPixels\"=dword:00000060
"
    )
}

const SAVES: &str = "drive_c/users/steamuser/AppData/LocalLow/Inutan";

fn prefix(root: &Path, reg: &str, product: &str, files: &[(&str, &str)]) -> PathBuf {
    let pfx = root.join("pfx");
    fs::create_dir_all(&pfx).unwrap();
    fs::write(pfx.join("user.reg"), reg).unwrap();
    for (name, text) in files {
        let path = pfx.join(SAVES).join(product).join("Save").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    pfx
}

fn steam(root: &Path) -> PathBuf {
    prefix(
        root,
        &steam_reg(),
        "OverField",
        &[
            ("Mobile/LOCAL/SettingData.es3", "graphics"),
            ("Mobile/LOCAL/KeySetting.es3", "keys"),
            ("Mobile/1234567/MapMark.es3", "pins"),
            ("Mobile/LOCAL/notes.txt", "not a settings file"),
        ],
    )
}

#[test]
fn only_settings_values_and_files_are_copied() {
    let root = scratch("import-copies");
    let source = steam(&root.join("steam"));
    let dest = prefix(&root.join("launcher"), &launcher_reg(), "Bugfield", &[]);
    assert_eq!(
        import(&source, &dest).unwrap(),
        Imported {
            files: 3,
            values: 5
        }
    );
    let reg = fs::read_to_string(dest.join("user.reg")).unwrap();
    let want = format!(
        "{HEADER}
[Software\\\\Inutan\\\\Bugfield] 1795366999
#time=1dc5bd2f1e2a3c5
\"minimap_pins_h9\"=hex:01,\\
  02
\"Screenmanager Resolution Width_h182942802\"=dword:00000780
\"Screenmanager Fullscreen mode_h3630240806\"=dword:00000001
\"UnityGraphicsQuality_h1669003810\"=dword:00000002
\"OptNoCameraShake_h12345\"=hex:01,00,\\
  00,00
\"UnitySelectMonitor_h17969598\"=dword:00000000

[Software\\\\Wine\\\\Fonts] 1795366999
\"LogPixels\"=dword:00000060
"
    );
    assert_eq!(reg, want);
    assert!(!reg.contains("account_id") && !reg.contains("lastlogin"));

    let saves = dest.join(SAVES).join("Bugfield/Save/Mobile");
    for (name, text) in [
        ("LOCAL/SettingData.es3", "graphics"),
        ("LOCAL/KeySetting.es3", "keys"),
        ("1234567/MapMark.es3", "pins"),
    ] {
        assert_eq!(
            fs::read_to_string(saves.join(name)).unwrap(),
            text,
            "{name}"
        );
    }
    assert!(!saves.join("LOCAL/notes.txt").exists());
    assert!(
        !dest.join(SAVES).join("OverField").exists(),
        "nothing under OverField"
    );
    assert_eq!(
        fs::read_to_string(source.join("user.reg")).unwrap(),
        steam_reg(),
        "the Steam game's own left alone"
    );
}

#[test]
fn importing_again_changes_nothing_more() {
    let root = scratch("import-twice");
    let source = steam(&root.join("steam"));
    let dest = prefix(&root.join("launcher"), &launcher_reg(), "Bugfield", &[]);
    import(&source, &dest).unwrap();
    let once = fs::read_to_string(dest.join("user.reg")).unwrap();
    import(&source, &dest).unwrap();
    assert_eq!(fs::read_to_string(dest.join("user.reg")).unwrap(), once);
}

#[test]
fn a_prefix_without_the_bugfield_key_gets_one() {
    let root = scratch("import-new-key");
    let source = steam(&root.join("steam"));
    let bare = format!("{HEADER}\n[Software\\\\Wine] 1795366999\n\"Version\"=\"win10\"\n");
    let dest = prefix(&root.join("launcher"), &bare, "Bugfield", &[]);
    import(&source, &dest).unwrap();
    let reg = fs::read_to_string(dest.join("user.reg")).unwrap();
    let (before, section) = reg
        .split_once("\n\n[Software\\\\Inutan\\\\Bugfield] ")
        .unwrap();
    assert_eq!(format!("{before}\n"), bare, "everything else as it was");
    let (stamp, values) = section.split_once('\n').unwrap();
    assert!(stamp.parse::<u64>().is_ok(), "{stamp:?}");
    assert_eq!(values.lines().filter(|l| l.starts_with('"')).count(), 5);
}

#[test]
fn before_the_first_start_nothing_is_written() {
    let root = scratch("import-not-started");
    let source = steam(&root.join("steam"));
    let dest = root.join("launcher/pfx");
    assert!(matches!(
        import(&source, &dest),
        Err(ImportError::NotStartedYet)
    ));
    assert!(!root.join("launcher").exists());
}

#[test]
fn a_steam_prefix_without_settings_is_refused() {
    let root = scratch("import-nothing");
    let source = prefix(
        &root.join("steam"),
        &format!("{HEADER}\n"),
        "OverField",
        &[],
    );
    let dest = prefix(&root.join("launcher"), &launcher_reg(), "Bugfield", &[]);
    assert!(matches!(
        import(&source, &dest),
        Err(ImportError::NoSettings)
    ));
    assert_eq!(
        fs::read_to_string(dest.join("user.reg")).unwrap(),
        launcher_reg()
    );
}

#[test]
fn settings_are_told_by_their_names() {
    for name in [
        "Screenmanager Resolution Width_h182942802",
        "Screenmanager Fullscreen mode_h3630240806",
        "UnityGraphicsQuality_h1669003810",
        "UnitySelectMonitor_h17969598",
        "OptNoCameraShake_h1",
    ] {
        assert!(is_setting(name), "{name}");
    }
    for name in [
        "Screenmanager Resolution Width",
        "UnityGraphicsQuality_h",
        "UnityGraphicsQuality_hx1",
        "UnityGraphicsQualityX_h1",
        "3e9b196609224f889fbc769234200511_#account_id_h2046623200",
        "lastloginuid_h44",
        "",
    ] {
        assert!(!is_setting(name), "{name}");
    }
}

#[test]
fn every_steam_library_is_searched_for_the_games_prefix() {
    let root = scratch("import-libraries");
    let steam_root = root.join("Steam");
    let other = root.join("Games/SteamLibrary");
    fs::create_dir_all(steam_root.join("steamapps")).unwrap();
    fs::write(
        steam_root.join("steamapps/libraryfolders.vdf"),
        format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"label\"\t\t\"\"\n\t}}\n}}\n",
            steam_root.display(),
            other.display()
        ),
    )
    .unwrap();
    assert_eq!(
        steam_libraries(&steam_root),
        [steam_root.clone(), other.clone()]
    );
    assert_eq!(steam_game_prefix(std::slice::from_ref(&steam_root)), None);

    let pfx = other.join(format!("steamapps/compatdata/{STEAM_APP}/pfx"));
    fs::create_dir_all(&pfx).unwrap();
    fs::write(pfx.join("user.reg"), steam_reg()).unwrap();
    assert_eq!(steam_game_prefix(&[steam_root]), Some(pfx));
    assert_eq!(
        steam_libraries(&root.join("no-steam")),
        [root.join("no-steam")]
    );
}

#[test]
fn the_settings_row_says_how_it_went() {
    let root = scratch("import-row");
    assert_eq!(import_from_steam(None, &[]), msg::error_no_data_folder());
    let data = root.join("data");
    assert_eq!(
        import_from_steam(Some(&data), &[root.join("no-steam")]),
        msg::import_no_steam_game()
    );
    let steam_root = root.join("Steam");
    steam(&steam_root.join(format!("steamapps/compatdata/{STEAM_APP}")));
    assert_eq!(
        import_from_steam(Some(&data), std::slice::from_ref(&steam_root)),
        msg::import_start_first()
    );
    prefix(
        &data.join("proton-prefix"),
        &launcher_reg(),
        "Bugfield",
        &[],
    );
    assert_eq!(
        import_from_steam(Some(&data), &[steam_root]),
        msg::import_done(3usize, 5usize)
    );
}
