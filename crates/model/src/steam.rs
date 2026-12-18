//! The game as Steam installed it, found for a player who has not chosen a game folder yet.
//!
//! Steam records each installed game in its library as `steamapps/appmanifest_<app>.acf`, whose
//! `"installdir"` is the game's folder under `steamapps/common`. Every library of every Steam
//! root is asked (as [`crate::game_settings::steam_libraries`] lists them), and the first
//! folder that holds the game's executable is the one found.
//!
//! Steam's roots: on Linux under the home folder ([`crate::proton::steam_roots`]); on Windows
//! the folder the registry names (`HKCU\Software\Valve\Steam`, `SteamPath`), then Program
//! Files' `Steam` ([`windows_steam_roots`]).

use std::fs;
use std::path::{Path, PathBuf};

use crate::game_settings::{STEAM_APP, steam_libraries};
use crate::launch::GAME_EXE;

/// The longest manifest read, in bytes (Steam's are a few hundred).
const MAX_MANIFEST: u64 = 64 * 1024;

/// The game's folder as Steam installed it, in the first library of these roots that has it.
pub fn installed_game(roots: &[PathBuf]) -> Option<PathBuf> {
    let mut seen = Vec::new();
    for library in roots.iter().flat_map(|root| steam_libraries(root)) {
        if seen.contains(&library) {
            continue;
        }
        seen.push(library.clone());
        let Some(folder) = game_in_library(&library) else {
            continue;
        };
        if folder.join(GAME_EXE).is_file() {
            return Some(folder);
        }
    }
    None
}

/// The game's folder in one Steam library, as its manifest names it (whether or not it is there).
pub fn game_in_library(library: &Path) -> Option<PathBuf> {
    let manifest = library.join(format!("steamapps/appmanifest_{STEAM_APP}.acf"));
    if fs::metadata(&manifest).ok()?.len() > MAX_MANIFEST {
        return None;
    }
    let text = fs::read_to_string(manifest).ok()?;
    let dir = install_dir(&text)?;
    Some(library.join("steamapps/common").join(dir))
}

/// The `"installdir"` of an app manifest: a plain folder name (no separators, not `.` or `..`).
pub fn install_dir(manifest: &str) -> Option<String> {
    manifest.lines().find_map(|line| {
        let mut quoted = line.split('"').skip(1).step_by(2);
        match (quoted.next(), quoted.next()) {
            (Some(key), Some(value)) if key.eq_ignore_ascii_case("installdir") => {
                let plain = !value.is_empty()
                    && value != "."
                    && value != ".."
                    && !value.contains(['/', '\\', ':', '\0']);
                plain.then(|| value.to_owned())
            }
            _ => None,
        }
    })
}

/// Where Steam may live on Windows: the folder the registry names (`SteamPath`, as `reg query`
/// prints it), then `Steam` in Program Files (x86) and in Program Files, each once.
pub fn windows_steam_roots(
    reg_query: Option<&str>,
    program_files_x86: Option<&Path>,
    program_files: Option<&Path>,
) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let candidates = reg_query
        .and_then(steam_path)
        .into_iter()
        .chain(program_files_x86.map(|p| p.join("Steam")))
        .chain(program_files.map(|p| p.join("Steam")));
    for root in candidates {
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

/// `SteamPath` from `reg query HKCU\Software\Valve\Steam /v SteamPath` output
/// (`    SteamPath    REG_SZ    c:/program files (x86)/steam`).
pub fn steam_path(reg_query: &str) -> Option<PathBuf> {
    reg_query.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix("SteamPath")?;
        let value = rest.trim_start().strip_prefix("REG_SZ")?.trim();
        (!value.is_empty()).then(|| PathBuf::from(value))
    })
}
