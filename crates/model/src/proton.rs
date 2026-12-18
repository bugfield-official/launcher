//! Proton builds on this PC (Steam's own and those in `compatibilitytools.d`, such as
//! Proton-GE), and the one that runs the game by default: Proton-GE.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// The script in a Proton folder that runs a Windows program.
pub const SCRIPT: &str = "proton";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proton {
    /// The folder's name, as Steam lists it (e.g. "Proton-GE Latest", "Proton 9.0").
    pub name: String,
    /// The folder holding the `proton` script.
    pub dir: PathBuf,
    /// The Steam folder it belongs to, which Proton is told about when it runs.
    pub steam: PathBuf,
}

impl Proton {
    /// A Proton-GE build (GloriousEggroll's), by its usual names.
    pub fn is_ge(&self) -> bool {
        let name = self.name.to_ascii_lowercase();
        name.contains("proton-ge") || name.contains("ge-proton")
    }

    pub fn script(&self) -> PathBuf {
        self.dir.join(SCRIPT)
    }
}

/// Where Steam may live under a home folder: the usual place, its older links, and the
/// Flatpak's. Not checked; [`find`] skips what is missing.
pub fn steam_roots(home: &Path, xdg_data: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data) = xdg_data.filter(|d| d.is_absolute()) {
        roots.push(data.join("Steam"));
    }
    roots.extend([
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".steam/root"),
        home.join(".var/app/com.valvesoftware.Steam/data/Steam"),
    ]);
    roots
}

/// Every Proton in these Steam folders, most preferred first (see [`preferred`]). A Steam
/// folder reached by more than one path counts once.
pub fn find(roots: &[PathBuf]) -> Vec<Proton> {
    let mut seen_roots = HashSet::new();
    let mut found = Vec::new();
    for root in roots {
        let Ok(real_root) = fs::canonicalize(root) else {
            continue;
        };
        if !seen_roots.insert(real_root.clone()) {
            continue;
        }
        let places = [
            (real_root.join("compatibilitytools.d"), false),
            (real_root.join("steamapps/common"), true),
        ];
        for (place, steams_own) in places {
            for entry in fs::read_dir(&place).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                // Steam's own folder also holds games; its Protons are named so.
                if steams_own && !name.starts_with("Proton") {
                    continue;
                }
                let dir = entry.path();
                if dir.join(SCRIPT).is_file() {
                    found.push(Proton {
                        name,
                        dir,
                        steam: real_root.clone(),
                    });
                }
            }
        }
    }
    found.sort_by(|a, b| {
        rank(b)
            .cmp(&rank(a))
            .then_with(|| natural(&b.name, &a.name))
    });
    found
}

/// The Proton to use when the player has not chosen one: plain Proton-GE (its "Latest"
/// folder, else its newest build), else a Proton-GE variant (such as RTSP), else Steam's
/// Experimental, else the newest other Proton.
pub fn preferred(found: &[Proton]) -> Option<&Proton> {
    found.iter().max_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| natural(&a.name, &b.name))
    })
}

/// How much a build is preferred, highest first.
fn rank(proton: &Proton) -> u8 {
    let name = proton.name.to_ascii_lowercase();
    let latest = name.contains("latest");
    match (proton.is_ge(), is_plain(&name)) {
        (true, true) if latest => 4,
        (true, true) => 3,
        (true, false) => 2,
        (false, _) if name.contains("experimental") => 1,
        (false, _) => 0,
    }
}

/// The name has no word beyond "proton", "ge", "latest" and version numbers, so the build
/// is not a variant for special cases.
fn is_plain(lower_name: &str) -> bool {
    lower_name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|word| word.trim_matches(|c: char| c.is_ascii_digit()))
        .all(|word| matches!(word, "" | "proton" | "ge" | "latest"))
}

/// Compares names with their numbers as numbers: "GE-Proton10-4" after "GE-Proton9-27".
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let da = a.iter().take_while(|c| c.is_ascii_digit()).count();
                let db = b.iter().take_while(|c| c.is_ascii_digit()).count();
                let (na, nb) = (trim_zeros(&a[..da]), trim_zeros(&b[..db]));
                let order = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
                if order != Ordering::Equal {
                    return order;
                }
                a = &a[da..];
                b = &b[db..];
            }
            (Some(x), Some(y)) => {
                let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a = &a[1..];
                b = &b[1..];
            }
        }
    }
}

fn trim_zeros(digits: &[u8]) -> &[u8] {
    let zeros = digits.iter().take_while(|&&d| d == b'0').count();
    &digits[zeros..]
}
