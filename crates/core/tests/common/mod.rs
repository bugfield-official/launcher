//! Shared by the core tests: the builders in `launcher_core::testing`, and fake game folders
//! in Cargo's temporary folder for tests.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use launcher_core::InitConfig;
pub use launcher_core::testing::*;

/// A fresh, empty folder for one test under Cargo's temporary folder for tests.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("core")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A game folder whose client ships `config`. Returns the folder and the data file's bytes.
pub fn game(name: &str, config: &InitConfig) -> (PathBuf, Vec<u8>) {
    game_with(name, bundle_of(config))
}

pub fn game_with(name: &str, bundle: Vec<u8>) -> (PathBuf, Vec<u8>) {
    let root = scratch(name);
    write_game(&root, &bundle).unwrap();
    (root, bundle)
}

/// File names in `launcher_Data`, sorted.
pub fn listing(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(root.join("launcher_Data"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
