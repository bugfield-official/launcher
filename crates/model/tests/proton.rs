mod common;

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use common::scratch;
use launcher_model::proton::{Proton, SCRIPT, find, natural, preferred, steam_roots};

/// A Proton folder with its script.
fn install(root: &Path, place: &str, name: &str) {
    let dir = root.join(place).join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(SCRIPT), "#!/bin/sh\n").unwrap();
}

fn names(found: &[Proton]) -> Vec<&str> {
    found.iter().map(|p| p.name.as_str()).collect()
}

fn proton(name: &str) -> Proton {
    Proton {
        name: name.into(),
        dir: PathBuf::from("/p").join(name),
        steam: PathBuf::from("/s"),
    }
}

fn preferred_of(list: &[&str]) -> Option<String> {
    let found: Vec<_> = list.iter().map(|n| proton(n)).collect();
    preferred(&found).map(|p| p.name.clone())
}

#[test]
fn finds_custom_and_steams_own_protons() {
    let root = scratch("proton-find").join("Steam");
    for name in [
        "Proton-GE Latest",
        "GE-Proton9-27",
        "GE-Proton10-4",
        "DW-Proton Latest",
    ] {
        install(&root, "compatibilitytools.d", name);
    }
    for name in ["Proton 9.0", "Proton - Experimental"] {
        install(&root, "steamapps/common", name);
    }
    // Not Protons: a folder without the script, and a game that happens to have one.
    fs::create_dir_all(root.join("compatibilitytools.d/broken")).unwrap();
    fs::write(root.join("compatibilitytools.d/readme.txt"), "x").unwrap();
    install(&root, "steamapps/common", "SomeGame");
    let found = find(std::slice::from_ref(&root));
    assert_eq!(
        names(&found),
        [
            "Proton-GE Latest",
            "GE-Proton10-4",
            "GE-Proton9-27",
            "Proton - Experimental",
            "Proton 9.0",
            "DW-Proton Latest",
        ]
    );
    let real_root = fs::canonicalize(&root).unwrap();
    for p in &found {
        assert_eq!(p.steam, real_root, "{}", p.name);
        assert!(p.script().is_file(), "{}", p.name);
        assert_eq!(p.script(), p.dir.join("proton"));
    }
}

#[cfg(unix)]
#[test]
fn a_steam_folder_reached_twice_counts_once() {
    let base = scratch("proton-twice");
    let root = base.join("share/Steam");
    install(&root, "compatibilitytools.d", "Proton-GE Latest");
    std::os::unix::fs::symlink(&root, base.join("steam-link")).unwrap();
    let found = find(&[root.clone(), base.join("steam-link"), base.join("missing")]);
    assert_eq!(names(&found), ["Proton-GE Latest"]);
}

#[cfg(unix)]
#[test]
fn a_linked_proton_keeps_both_names() {
    let root = scratch("proton-linked").join("Steam");
    install(&root, "compatibilitytools.d", "GE-Proton10-4");
    std::os::unix::fs::symlink(
        root.join("compatibilitytools.d/GE-Proton10-4"),
        root.join("compatibilitytools.d/Proton-GE Latest"),
    )
    .unwrap();
    assert_eq!(names(&find(&[root])), ["Proton-GE Latest", "GE-Proton10-4"]);
}

#[test]
fn nothing_installed_finds_nothing() {
    let empty = scratch("proton-none");
    assert!(find(&[empty.join("Steam"), empty]).is_empty());
    assert!(find(&[]).is_empty());
    assert_eq!(preferred(&[]), None);
}

#[test]
fn proton_ge_is_preferred_and_its_variants_come_after_it() {
    // Plain Proton-GE: Latest over a numbered build.
    assert_eq!(
        preferred_of(&["GE-Proton10-4", "Proton-GE Latest", "Proton - Experimental"]).as_deref(),
        Some("Proton-GE Latest")
    );
    // A variant such as RTSP is not the default while plain Proton-GE is there.
    assert_eq!(
        preferred_of(&["Proton-GE RTSP Latest", "GE-Proton9-27"]).as_deref(),
        Some("GE-Proton9-27")
    );
    assert_eq!(
        preferred_of(&["Proton-GE RTSP Latest", "Proton - Experimental"]).as_deref(),
        Some("Proton-GE RTSP Latest")
    );
    // The newest numbered GE build.
    assert_eq!(
        preferred_of(&["GE-Proton9-27", "GE-Proton10-4", "GE-Proton10-12"]).as_deref(),
        Some("GE-Proton10-12")
    );
}

#[test]
fn without_proton_ge_experimental_then_the_newest() {
    assert_eq!(
        preferred_of(&["Proton 9.0", "Proton - Experimental", "Proton 10.0"]).as_deref(),
        Some("Proton - Experimental")
    );
    assert_eq!(
        preferred_of(&["Proton 8.0", "Proton 10.0", "Proton 9.0"]).as_deref(),
        Some("Proton 10.0")
    );
}

#[test]
fn this_pcs_kind_of_list_defaults_to_plain_proton_ge() {
    assert_eq!(
        preferred_of(&[
            "DW-Proton Latest",
            "Proton-GE Latest",
            "Proton-GE RTSP Latest",
            "proton-rtsp-11.0-20260609-4",
        ])
        .as_deref(),
        Some("Proton-GE Latest")
    );
}

#[test]
fn ge_is_told_by_name() {
    for name in [
        "Proton-GE Latest",
        "GE-Proton10-4",
        "proton-ge-custom",
        "Proton-GE RTSP Latest",
    ] {
        assert!(proton(name).is_ge(), "{name}");
    }
    for name in [
        "Proton 9.0",
        "DW-Proton Latest",
        "proton-rtsp-11.0",
        "Proton - Experimental",
    ] {
        assert!(!proton(name).is_ge(), "{name}");
    }
}

#[test]
fn names_compare_with_numbers_as_numbers() {
    assert_eq!(natural("GE-Proton10-4", "GE-Proton9-27"), Ordering::Greater);
    assert_eq!(natural("Proton 9.0", "Proton 10.0"), Ordering::Less);
    assert_eq!(natural("a007", "a7"), Ordering::Equal);
    assert_eq!(natural("Proton", "proton"), Ordering::Equal);
    assert_eq!(natural("abc", "abcd"), Ordering::Less);
    assert_eq!(natural("", ""), Ordering::Equal);
    assert_eq!(natural("x2y", "x2z"), Ordering::Less);
}

#[test]
fn steam_is_looked_for_in_its_usual_places() {
    let home = Path::new("/home/p");
    assert_eq!(
        steam_roots(home, None),
        [
            PathBuf::from("/home/p/.local/share/Steam"),
            PathBuf::from("/home/p/.steam/steam"),
            PathBuf::from("/home/p/.steam/root"),
            PathBuf::from("/home/p/.var/app/com.valvesoftware.Steam/data/Steam"),
        ]
    );
    let with_data = steam_roots(home, Some(Path::new("/data")));
    assert_eq!(with_data[0], PathBuf::from("/data/Steam"));
    assert_eq!(with_data.len(), 5);
    // A relative XDG_DATA_HOME is ignored, as the spec says.
    assert_eq!(steam_roots(home, Some(Path::new("data"))).len(), 4);
}
