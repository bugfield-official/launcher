//! Updating the game's content before it starts, as the game itself would after its title
//! screen. The server's dispatch names its content version and where its update files are.
//! The manifest comes from there (checked against its hash), then every bundle the game
//! lacks, each checked against the manifest before it goes into the game's cache. The
//! manifest goes in last, so a stopped update never leaves the game on a version it does not
//! hold.
//! A bundle cut off part way (a broken connection, Pause) goes on from where it stopped next
//! time, asking the update host only for the rest (an HTTP range).

use std::path::Path;
use std::time::Duration;

use launcher_core::content::{Bundle, Content, Manifest, check_version};

use crate::account::Served;
use crate::i18n::Text;
use crate::msg;
use crate::transfer::{self, Lost, Place, agent, fetch};

pub use crate::transfer::{Progress, WORKERS};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    #[error("the update files did not come: {0}")]
    Unreachable(String),
    #[error("the update files are not as the server named them: {0}")]
    Reply(String),
    #[error("the update list does not match its hash")]
    ManifestHash,
    #[error("{name} did not come whole twice: {detail}")]
    Bundle { name: String, detail: String },
    #[error("the game's files: {0}")]
    Game(String),
    /// The system does not let the player write there.
    #[error("{0} is protected")]
    Protected(String),
    /// The host takes no more requests from here for now (status 429), and how long it asks to
    /// wait.
    #[error("the host asks to wait {} seconds", .0.as_secs())]
    Busy(Duration),
    #[error("stopped")]
    Stopped,
}

impl UpdateError {
    pub fn text(&self) -> Text {
        match self {
            UpdateError::Unreachable(detail) => msg::update_unreachable(detail),
            UpdateError::Reply(_) => msg::update_bad_reply(),
            UpdateError::ManifestHash => msg::update_bad_list(),
            UpdateError::Bundle { name, .. } => msg::update_bad_file(name),
            UpdateError::Game(detail) => msg::error_game_files(detail),
            UpdateError::Protected(path) => msg::error_protected(path),
            UpdateError::Busy(_) => msg::update_busy(),
            UpdateError::Stopped => msg::update_paused(),
        }
    }
}

impl From<launcher_core::Error> for UpdateError {
    fn from(e: launcher_core::Error) -> Self {
        match e.protected() {
            Some(path) => UpdateError::Protected(path.display().to_string()),
            None => UpdateError::Game(e.to_string()),
        }
    }
}

/// Whether the game in a folder has the content a server serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readiness {
    Current,
    /// The server serves this newer (or other) content version.
    Behind(String),
    /// The server names no content, or nowhere to get it: nothing to do before the start.
    Unknown,
}

/// Compares the content version of the game in `folder` with what `served` names. A game
/// whose own version does not read is behind.
pub fn readiness(folder: &Path, served: &Served) -> Readiness {
    let (Some(want), Some(_), Some(_)) = (&served.content, &served.build, &served.updates) else {
        return Readiness::Unknown;
    };
    match Content::of(folder).version() {
        Ok(Some(have)) if &have == want => Readiness::Current,
        _ => Readiness::Behind(want.clone()),
    }
}

/// The content a server serves, as its update host has it.
#[derive(Debug, Clone)]
pub(crate) struct Offer {
    files: String,
    bytes: Vec<u8>,
    manifest: Manifest,
}

impl Offer {
    /// Fetches the manifest of the content `served` names and checks it against its hash file
    /// and its version.
    pub(crate) fn fetch(served: &Served, timeout: Duration) -> Result<Offer, UpdateError> {
        let (Some(build), Some(version), Some(updates)) =
            (&served.build, &served.content, &served.updates)
        else {
            return Err(UpdateError::Reply(
                "no content version or update address".into(),
            ));
        };
        for v in [build, version] {
            check_version(v).map_err(|e| UpdateError::Reply(e.to_string()))?;
        }
        let files = format!("{updates}/{build}");
        let agent = agent(timeout);
        let hash = fetch(
            &agent,
            &format!("{files}/{}", Manifest::hash_file_name(version)),
        )?;
        let bytes = fetch(&agent, &format!("{files}/{}", Manifest::file_name(version)))?;
        if String::from_utf8_lossy(&hash).trim() != Manifest::hash_of(&bytes) {
            return Err(UpdateError::ManifestHash);
        }
        let manifest = Manifest::parse(&bytes).map_err(|e| UpdateError::Reply(e.to_string()))?;
        if &manifest.version != version {
            return Err(UpdateError::Reply(format!(
                "the list is for {}, not {version}",
                manifest.version
            )));
        }
        Ok(Offer {
            files,
            bytes,
            manifest,
        })
    }

    pub(crate) fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Keeps only the bundles `wanted` takes; the manifest goes into the game whole either way.
    pub(crate) fn only(&mut self, wanted: impl FnMut(&Bundle) -> bool) {
        self.manifest.bundles.retain(wanted);
    }

    /// Downloads `bundles` into the cache `content`, [`WORKERS`] at a time.
    pub(crate) fn receive(
        &self,
        content: &Content,
        bundles: &[&Bundle],
        agent: &ureq::Agent,
        progress: &Progress,
    ) -> Result<(), UpdateError> {
        transfer::all(bundles, progress, |bundle| {
            let url = format!("{}/{}.bundle", self.files, bundle.hash);
            let place = Place::whole(url);
            transfer::one(
                agent,
                &place,
                &bundle.name,
                progress,
                Lost::KeepTrying,
                || content.receive(bundle),
            )
        })
    }

    /// Puts the manifest in, once every bundle is there: the game is on this content now.
    pub(crate) fn settle(&self, content: &Content) -> Result<(), UpdateError> {
        content.put_manifest(&self.bytes)?;
        Ok(())
    }
}

/// What an update will download: the server's manifest and the bundles the game lacks.
#[derive(Debug, Clone)]
pub struct Plan {
    offer: Offer,
    missing: Vec<Bundle>,
}

impl Plan {
    pub fn version(&self) -> &str {
        &self.offer.manifest.version
    }

    pub fn missing(&self) -> &[Bundle] {
        &self.missing
    }

    /// Bytes to download.
    pub fn size(&self) -> u64 {
        self.missing.iter().map(|b| b.size).sum()
    }
}

/// Fetches the manifest of the content `served` names from its update files, checks it
/// against its hash file and its version, and lists the bundles the game in `folder` lacks.
pub fn plan(folder: &Path, served: &Served, timeout: Duration) -> Result<Plan, UpdateError> {
    let offer = Offer::fetch(served, timeout)?;
    let missing = Content::of(folder)
        .missing(&offer.manifest)
        .into_iter()
        .cloned()
        .collect();
    Ok(Plan { offer, missing })
}

/// Downloads every bundle of `plan` into the cache of the game in `folder`, [`WORKERS`] at a
/// time, each tried twice; then puts the manifest in. Stops at the first bundle that does
/// not come, or when asked: the bundles already checked in stay, and so does the part of
/// one cut off on its way, so the next update goes on from there.
pub fn download(
    folder: &Path,
    plan: &Plan,
    progress: &Progress,
    timeout: Duration,
) -> Result<(), UpdateError> {
    progress.begin(0, plan.size());
    let content = Content::of(folder);
    let missing: Vec<&Bundle> = plan.missing.iter().collect();
    plan.offer
        .receive(&content, &missing, &agent(timeout), progress)?;
    plan.offer.settle(&content)
}

/// A byte count as the player reads it: KB below a megabyte, then MB, then GB with one
/// decimal.
pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.;
    let b = bytes as f64;
    if b < KB * KB {
        format!("{} KB", (b / KB).ceil() as u64)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.1} GB", b / (KB * KB * KB))
    }
}
