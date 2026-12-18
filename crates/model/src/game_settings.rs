//! Importing the Steam game's settings into the launcher's Proton prefix (Linux): the game
//! keeps them in its prefix's registry (`Software\Inutan\OverField`, Unity's PlayerPrefs) and in
//! settings files (`LocalLow/Inutan/OverField/Save/**/*.es3`). The launcher names the game
//! Bugfield (launcher_core::PRODUCT_NAME), so they are copied to `Software\Inutan\Bugfield` and
//! `LocalLow/Inutan/Bugfield`.
//!
//! Only settings are copied: the settings files, and from the registry only the window,
//! graphics quality, monitor and camera values ([`is_setting`]); never analytics records,
//! account ids or last-login values. Wine writes the registry back when the game ends, so this
//! runs only while the game is closed, and only once the launcher's prefix exists (the first
//! start makes it).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::atomic;
use crate::i18n::Text;
use crate::msg;

/// OverField's Steam app id: its prefix is `steamapps/compatdata/<id>/pfx`.
pub const STEAM_APP: u32 = 3_879_660;
const FROM: &str = "OverField";
const TO: &str = "Bugfield";
const USER: &str = "drive_c/users/steamuser";

/// What was copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Imported {
    pub files: usize,
    pub values: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("the Steam game's prefix holds no settings")]
    NoSettings,
    #[error("the launcher's prefix is not made yet")]
    NotStartedYet,
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

fn io_at(path: &Path) -> impl FnOnce(io::Error) -> ImportError + '_ {
    move |source| ImportError::Io {
        path: path.to_owned(),
        source,
    }
}

/// The Steam libraries of a Steam root: the root itself, then each `"path"` its
/// `steamapps/libraryfolders.vdf` names.
pub fn steam_libraries(root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_owned()];
    let vdf = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    for line in vdf.lines() {
        let mut quoted = line.split('"').skip(1).step_by(2);
        if let (Some("path"), Some(path)) = (quoted.next(), quoted.next()) {
            let path = PathBuf::from(path.replace("\\\\", "\\"));
            if !libraries.contains(&path) {
                libraries.push(path);
            }
        }
    }
    libraries
}

/// The Steam game's prefix (`.../compatdata/<STEAM_APP>/pfx`) in the first library of these
/// Steam roots that has one.
pub fn steam_game_prefix(roots: &[PathBuf]) -> Option<PathBuf> {
    roots
        .iter()
        .flat_map(|root| steam_libraries(root))
        .map(|library| library.join(format!("steamapps/compatdata/{STEAM_APP}/pfx")))
        .find(|pfx| pfx.join("user.reg").is_file())
}

/// A registry value the import copies, by its name as Unity stores it (`<key>_h<hash>`): the
/// window (`Screenmanager ...`), graphics quality, monitor and camera (`OptNoCamera...`).
pub fn is_setting(name: &str) -> bool {
    let Some((key, hash)) = name.rsplit_once("_h") else {
        return false;
    };
    !hash.is_empty()
        && hash.bytes().all(|b| b.is_ascii_digit())
        && (key.starts_with("Screenmanager ")
            || key == "UnityGraphicsQuality"
            || key == "UnitySelectMonitor"
            || key.starts_with("OptNoCamera"))
}

/// Copies the Steam game's settings from its prefix `source` into the launcher's `dest` (both
/// `pfx` folders).
pub fn import(source: &Path, dest: &Path) -> Result<Imported, ImportError> {
    let dest_reg = dest.join("user.reg");
    let dest_text = match fs::read_to_string(&dest_reg) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(ImportError::NotStartedYet),
        Err(e) => return Err(io_at(&dest_reg)(e)),
    };
    let source_reg = source.join("user.reg");
    let source_text = fs::read_to_string(&source_reg).map_err(io_at(&source_reg))?;
    let values: Vec<String> = section_values(&source_text, &key(FROM))
        .into_iter()
        .filter(|v| value_name(v).is_some_and(is_setting))
        .collect();
    let saves = source
        .join(USER)
        .join("AppData/LocalLow/Inutan")
        .join(FROM)
        .join("Save");
    let files = settings_files(&saves)?;
    if values.is_empty() && files.is_empty() {
        return Err(ImportError::NoSettings);
    }

    let dest_saves = dest
        .join(USER)
        .join("AppData/LocalLow/Inutan")
        .join(TO)
        .join("Save");
    for file in &files {
        let to = dest_saves.join(file.strip_prefix(&saves).expect("found under it"));
        let bytes = fs::read(file).map_err(io_at(file))?;
        atomic::write(&to, &bytes).map_err(io_at(&to))?;
    }
    let merged = with_values(&dest_text, &key(TO), &values);
    atomic::write(&dest_reg, merged.as_bytes()).map_err(io_at(&dest_reg))?;
    Ok(Imported {
        files: files.len(),
        values: values.len(),
    })
}

/// The Settings row's action: imports from the Steam game into the prefix in `data` (the
/// launcher's data folder), and says how it went.
pub fn import_from_steam(data: Option<&Path>, steam_roots: &[PathBuf]) -> Text {
    let Some(data) = data else {
        return msg::error_no_data_folder();
    };
    let Some(source) = steam_game_prefix(steam_roots) else {
        return msg::import_no_steam_game();
    };
    let dest = data.join(crate::launch::PROTON_PREFIX).join("pfx");
    match import(&source, &dest) {
        Ok(done) => msg::import_done(done.files, done.values),
        Err(ImportError::NoSettings) => msg::import_no_steam_game(),
        Err(ImportError::NotStartedYet) => msg::import_start_first(),
        Err(ImportError::Io { path, source }) => {
            msg::error_file(path.display().to_string(), source.to_string())
        }
    }
}

/// Seconds since 1970, as Wine dates a registry section.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `Software\Inutan\<product>` as the registry file writes a key.
fn key(product: &str) -> String {
    format!("[Software\\\\Inutan\\\\{product}]")
}

/// The game's settings files under `saves`, in a steady order.
fn settings_files(saves: &Path) -> Result<Vec<PathBuf>, ImportError> {
    let mut found = Vec::new();
    let mut folders = vec![saves.to_owned()];
    while let Some(folder) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(io_at(&folder)(e)),
        };
        for entry in entries {
            let path = entry.map_err(io_at(&folder))?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "es3") {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// The values of a key's section (a value may go on over lines ending in a backslash).
fn section_values(text: &str, key: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut lines = text
        .lines()
        .skip_while(|line| !is_header(line, key))
        .skip(1);
    let mut current: Option<String> = None;
    for line in lines.by_ref() {
        if let Some(value) = current.as_mut() {
            value.push('\n');
            value.push_str(line);
            if !line.ends_with('\\') {
                values.push(current.take().expect("open"));
            }
            continue;
        }
        if line.starts_with('[') {
            break;
        }
        if line.starts_with('"') {
            if line.ends_with('\\') {
                current = Some(line.to_owned());
            } else {
                values.push(line.to_owned());
            }
        }
    }
    values.extend(current);
    values
}

fn is_header(line: &str, key: &str) -> bool {
    line.strip_prefix(key)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// A value line's name: `"name"=...`.
fn value_name(value: &str) -> Option<&str> {
    value
        .strip_prefix('"')?
        .split_once("\"=")
        .map(|(name, _)| name)
}

/// The registry file with these values in the key's section: a value of the same name is
/// replaced, others are added; the section is made when missing. Everything else stays.
fn with_values(text: &str, key: &str, values: &[String]) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().position(|line| is_header(line, key)) else {
        let mut out = text.trim_end_matches('\n').to_owned();
        out.push_str(&format!("\n\n{key} {}\n", unix_now()));
        for value in values {
            out.push_str(value);
            out.push('\n');
        }
        return out;
    };
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.starts_with('['))
        .map_or(lines.len(), |i| start + 1 + i);
    let section = lines[start + 1..end].join("\n");
    let kept: Vec<String> = {
        let mut kept = Vec::new();
        let mut in_replaced = false;
        for line in section.lines() {
            if in_replaced {
                in_replaced = line.ends_with('\\');
                continue;
            }
            let replaced = value_name(line)
                .is_some_and(|name| values.iter().any(|v| value_name(v) == Some(name)));
            if replaced {
                in_replaced = line.ends_with('\\');
                continue;
            }
            kept.push(line.to_owned());
        }
        while kept.last().is_some_and(|l| l.is_empty()) {
            kept.pop();
        }
        kept
    };
    let mut out: Vec<String> = lines[..=start].iter().map(|l| l.to_string()).collect();
    out.extend(kept);
    out.extend(values.iter().cloned());
    if end < lines.len() {
        out.push(String::new());
        out.extend(lines[end..].iter().map(|l| l.to_string()));
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}
