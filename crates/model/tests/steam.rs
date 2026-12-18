//! Finding the game Steam installed: app manifests, libraries, Windows' Steam folders, and the
//! folder status when the game came from Steam.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{english, scratch};
use launcher_core::testing::{PROGRAM_VERSION, bundle_of, official, write_game};
use launcher_model::game_settings::STEAM_APP;
use launcher_model::launch::{FolderStatus, FoundGame, GAME_EXE, examine_folder};
use launcher_model::steam::{
    game_in_library, install_dir, installed_game, steam_path, windows_steam_roots,
};

/// An app manifest as Steam writes it, naming `dir` as the install folder.
fn manifest(dir: &str) -> String {
    format!(
        "\"AppState\"\n{{\n\t\"appid\"\t\t\"{STEAM_APP}\"\n\t\"universe\"\t\t\"1\"\n\t\"name\"\t\t\"OverField\"\n\
         \t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"{dir}\"\n\t\"SizeOnDisk\"\t\t\"40213749123\"\n}}\n"
    )
}

/// A Steam library at `library` whose manifest names `dir`; with `exe`, the game's executable
/// is in that folder.
fn library(library: &Path, dir: &str, exe: bool) -> PathBuf {
    let apps = library.join("steamapps");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        apps.join(format!("appmanifest_{STEAM_APP}.acf")),
        manifest(dir),
    )
    .unwrap();
    let folder = apps.join("common").join(dir);
    fs::create_dir_all(&folder).unwrap();
    if exe {
        fs::write(folder.join(GAME_EXE), b"MZ").unwrap();
    }
    folder
}

/// A Steam root whose `libraryfolders.vdf` lists itself and `others`.
fn root_listing(root: &Path, others: &[&Path]) {
    fs::create_dir_all(root.join("steamapps")).unwrap();
    let mut vdf = String::from("\"libraryfolders\"\n{\n");
    for (i, path) in std::iter::once(root)
        .chain(others.iter().copied())
        .enumerate()
    {
        vdf += &format!(
            "\t\"{i}\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n",
            path.display()
        );
    }
    vdf += "}\n";
    fs::write(root.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
}

#[test]
fn the_install_folder_is_read_from_the_manifest() {
    assert_eq!(
        install_dir(&manifest("OverField")).as_deref(),
        Some("OverField")
    );
    assert_eq!(
        install_dir(&manifest("Over Field (CBT)")).as_deref(),
        Some("Over Field (CBT)")
    );
    // Steam writes "installdir"; any case reads.
    assert_eq!(install_dir("\"InstallDir\"\t\t\"A\"").as_deref(), Some("A"));
    // The first one counts.
    assert_eq!(
        install_dir("\"installdir\" \"A\"\n\"installdir\" \"B\"").as_deref(),
        Some("A")
    );
    for bad in ["", "..", ".", "a/b", "a\\b", "C:game", "../OverField"] {
        assert_eq!(install_dir(&manifest(bad)), None, "{bad:?}");
    }
    assert_eq!(
        install_dir("\"AppState\"\n{\n\t\"name\"\t\t\"OverField\"\n}"),
        None
    );
    assert_eq!(install_dir("not a manifest"), None);
    assert_eq!(install_dir("\"installdir\""), None, "no value");
}

#[test]
fn a_librarys_manifest_names_the_game_folder() {
    let lib = scratch("steam-library");
    assert_eq!(game_in_library(&lib), None, "no manifest");
    let folder = library(&lib, "OverField", false);
    assert_eq!(
        game_in_library(&lib),
        Some(folder),
        "named, whether or not it is there"
    );
    // A manifest that is far too long for one is not read.
    fs::write(
        lib.join(format!("steamapps/appmanifest_{STEAM_APP}.acf")),
        format!("{}{}", manifest("OverField"), " ".repeat(70_000)),
    )
    .unwrap();
    assert_eq!(game_in_library(&lib), None, "too long");
    // Another app's manifest is not the game's.
    let other = scratch("steam-other-app");
    fs::create_dir_all(other.join("steamapps")).unwrap();
    fs::write(
        other.join("steamapps/appmanifest_570.acf"),
        manifest("dota 2 beta"),
    )
    .unwrap();
    assert_eq!(game_in_library(&other), None);
}

#[test]
fn every_library_of_every_root_is_searched() {
    let dir = scratch("steam-roots");
    let root = dir.join("Steam");
    let first = dir.join("Games/SteamLibrary");
    let second = dir.join("More/SteamLibrary");
    root_listing(&root, &[&first, &second]);
    assert_eq!(
        installed_game(std::slice::from_ref(&root)),
        None,
        "not installed"
    );

    let game = library(&second, "OverField", true);
    assert_eq!(
        installed_game(std::slice::from_ref(&root)),
        Some(game.clone()),
        "in the last library"
    );

    // A library whose manifest names a folder without the game is passed over.
    library(&first, "OverField", false);
    assert_eq!(
        installed_game(std::slice::from_ref(&root)),
        Some(game.clone()),
        "the first lacks it"
    );

    // In the root's own library, it is found first.
    let own = library(&root, "OverField", true);
    assert_eq!(
        installed_game(std::slice::from_ref(&root)),
        Some(own.clone())
    );

    // A second root (another link to the same Steam, or Flatpak Steam) after the first.
    let flatpak = dir.join("flatpak/Steam");
    let other = library(&flatpak, "OverField", true);
    assert_eq!(installed_game(&[root.clone(), flatpak.clone()]), Some(own));
    assert_eq!(installed_game(&[flatpak, root]), Some(other));

    assert_eq!(installed_game(&[]), None, "no Steam");
    assert_eq!(
        installed_game(&[dir.join("missing")]),
        None,
        "a root that is not there"
    );
}

#[test]
fn a_game_found_in_steam_reads_as_a_game_folder() {
    let dir = scratch("steam-real-game");
    let root = dir.join("Steam");
    root_listing(&root, &[]);
    let folder = library(&root, "OverField", false);
    write_game(&folder, &bundle_of(&official())).unwrap();
    let found = installed_game(std::slice::from_ref(&root)).unwrap();
    assert_eq!(found, folder);
    assert_eq!(
        examine_folder(Some(&found)).unwrap(),
        FoundGame {
            version: PROGRAM_VERSION.into()
        }
    );
}

#[test]
fn the_folder_status_says_the_game_came_from_steam() {
    let status = FolderStatus::FoundInSteam(FoundGame {
        version: PROGRAM_VERSION.into(),
    });
    assert_eq!(
        english(&status.text().unwrap()),
        "OverField found in Steam: game version 2026-10-24-12-00-58"
    );
}

#[test]
fn steams_folder_is_read_from_the_registry_query() {
    let out = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    SteamPath    REG_SZ    c:/program files (x86)/steam\r\n\r\n";
    assert_eq!(
        steam_path(out),
        Some(PathBuf::from("c:/program files (x86)/steam"))
    );
    assert_eq!(
        steam_path("    SteamPath    REG_SZ    D:/Games/Steam Lib/Steam"),
        Some(PathBuf::from("D:/Games/Steam Lib/Steam")),
        "spaces in the path"
    );
    for bad in [
        "",
        "ERROR: The system was unable to find the specified registry key or value.",
        "    SteamPath    REG_SZ    ",
        "    SteamPathOld    REG_SZ    c:/old",
        "    SteamExe    REG_SZ    c:/steam/steam.exe",
        "    SteamPath    REG_DWORD    0x1",
    ] {
        assert_eq!(steam_path(bad), None, "{bad:?}");
    }
}

#[test]
fn windows_steam_roots_come_from_the_registry_then_program_files() {
    let reg = "    SteamPath    REG_SZ    D:/Steam";
    let x86 = Path::new("C:\\Program Files (x86)");
    let pf = Path::new("C:\\Program Files");
    assert_eq!(
        windows_steam_roots(Some(reg), Some(x86), Some(pf)),
        [
            PathBuf::from("D:/Steam"),
            x86.join("Steam"),
            pf.join("Steam")
        ]
    );
    assert_eq!(
        windows_steam_roots(None, Some(x86), Some(pf)),
        [x86.join("Steam"), pf.join("Steam")],
        "no Steam in the registry"
    );
    assert_eq!(
        windows_steam_roots(Some("ERROR: not found"), None, Some(pf)),
        [pf.join("Steam")]
    );
    // The registry naming the usual place, and the two Program Files being one, list it once.
    let same = format!("    SteamPath    REG_SZ    {}", x86.join("Steam").display());
    assert_eq!(
        windows_steam_roots(Some(&same), Some(x86), Some(x86)),
        [x86.join("Steam")]
    );
    assert_eq!(windows_steam_roots(None, None, None), Vec::<PathBuf>::new());
}

/// The folder the player picks: a game, room for one, or something else.
#[test]
fn a_picked_folder_is_a_game_or_room_for_one_or_neither() {
    let dir = scratch("picked-folder");
    let empty = dir.join("empty");
    fs::create_dir(&empty).unwrap();
    let status = FolderStatus::picked(&empty);
    assert_eq!(status, FolderStatus::Free(empty.clone()));
    assert_eq!(
        english(&status.text().unwrap()),
        format!("The game can be installed in {}.", empty.display())
    );
    // An install put off there goes on.
    let install = launcher_core::install::Install::begin(&empty, PROGRAM_VERSION).unwrap();
    assert_eq!(
        FolderStatus::picked(&empty),
        FolderStatus::Free(empty.clone())
    );
    install.finish().unwrap();
    // Other files: not a game, and no room for one.
    fs::write(empty.join("notes.txt"), "mine").unwrap();
    assert!(matches!(
        FolderStatus::picked(&empty),
        FolderStatus::Problem(_)
    ));
    // The executable alone is a damaged game, never room for another.
    let damaged = dir.join("damaged");
    fs::create_dir(&damaged).unwrap();
    fs::write(damaged.join("launcher.exe"), "").unwrap();
    assert!(matches!(
        FolderStatus::picked(&damaged),
        FolderStatus::Problem(_)
    ));
    let game = dir.join("game");
    write_game(&game, &bundle_of(&official())).unwrap();
    assert_eq!(
        FolderStatus::picked(&game),
        FolderStatus::Found(FoundGame {
            version: PROGRAM_VERSION.into()
        })
    );
}
