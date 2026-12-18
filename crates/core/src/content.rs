//! The game's content: its YooAsset package `DefaultPackage`. A manifest lists every bundle
//! with its file's md5, CRC and size. The install ships the first bundles under
//! `StreamingAssets`, and the game downloads newer ones into its cache at
//! `yoo/DefaultPackage/CacheFiles/<2>/<md5>/`. Each cache entry holds `__data` and `__info`
//! (the CRC and size the game checks the data against). The manifest the game is on is kept
//! in `yoo/DefaultPackage/ManifestFiles`.
//!
//! Hashes and versions come from a server and name files here, so only their plain shapes
//! are accepted: 32 lowercase hex digits for a hash; letters, digits, `.`, `-` and `_` for a
//! version.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};

use crate::error::{Error, Result, io};
use crate::receive::{Receiving, read_through};
use crate::tracked::write_atomic;

pub const PACKAGE: &str = "DefaultPackage";
const SIGN: u32 = 0x0059_4F4F; // "OOY\0"
const STREAMING: &str = "launcher_Data/StreamingAssets/yoo/DefaultPackage";
const CACHE: &str = "launcher_Data/yoo/DefaultPackage/CacheFiles";
const MANIFESTS: &str = "launcher_Data/yoo/DefaultPackage/ManifestFiles";
/// Where a bundle is written while it downloads, beside its `__data`.
const PART: &str = "__data.part";

/// A content manifest: its version and its bundles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub bundles: Vec<Bundle>,
}

/// One bundle file of the content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    pub name: String,
    /// Its file's md5 in 32 lowercase hex digits, which is also its file name.
    pub hash: String,
    /// Its file's CRC-32 as the game writes it: the 4 little-endian bytes in hex.
    pub crc: String,
    pub size: u64,
}

impl Bundle {
    /// Where the game has this bundle when it ships with it, in its folder.
    pub fn shipped_path(&self) -> String {
        format!("{STREAMING}/{}.bundle", self.hash)
    }
}

impl Manifest {
    /// Reads a YooAsset 2 binary manifest: the header, every asset record, then every bundle
    /// record, to the last byte.
    pub fn parse(bytes: &[u8]) -> Result<Manifest> {
        let mut r = Reader { bytes, at: 0 };
        if r.u32()? != SIGN {
            return Err(bad("not a content manifest"));
        }
        let format = r.string()?;
        if !format.starts_with("2.") {
            return Err(bad(format!("manifest format {format}")));
        }
        r.skip(3 + 4)?; // Three flags, the bundle name style
        r.string()?; // Build pipeline
        if r.string()? != PACKAGE {
            return Err(bad("another package's manifest"));
        }
        let version = r.string()?;
        check_version(&version)?;
        for _ in 0..r.count()? {
            for _ in 0..3 {
                r.string()?; // Address, path, GUID
            }
            r.strings()?; // Tags
            r.skip(4)?; // The bundle it is in
        }
        let mut bundles = Vec::new();
        for _ in 0..r.count()? {
            let name = r.string()?;
            r.skip(4)?; // Unity's CRC
            let hash = r.string()?;
            let crc = r.string()?;
            let size = u64::try_from(r.i64()?).map_err(|_| bad(format!("{name}: size")))?;
            r.skip(1)?; // Encrypted
            r.strings()?; // Tags
            let depends = r.u16()?;
            r.skip(4 * usize::from(depends))?;
            if !is_hex(&hash, 32) || !is_hex(&crc, 8) {
                return Err(bad(format!("{name}: hash {hash:?}, CRC {crc:?}")));
            }
            bundles.push(Bundle {
                name,
                hash,
                crc,
                size,
            });
        }
        if r.at != bytes.len() {
            return Err(bad(format!(
                "{} bytes after the bundles",
                bytes.len() - r.at
            )));
        }
        Ok(Manifest { version, bundles })
    }

    /// The `.hash` file that goes beside a manifest: the md5 of its bytes.
    pub fn hash_of(bytes: &[u8]) -> String {
        hex(&Md5::digest(bytes))
    }

    /// A manifest's file name, for `version`; `.hash` beside it.
    pub fn file_name(version: &str) -> String {
        format!("PackageManifest_{PACKAGE}_{version}.bytes")
    }

    pub fn hash_file_name(version: &str) -> String {
        format!("PackageManifest_{PACKAGE}_{version}.hash")
    }
}

/// The file naming the content version the game is on.
pub const VERSION_FILE: &str = "PackageManifest_DefaultPackage.version";

/// Accepts a content or game version for a file name or an address.
pub fn check_version(version: &str) -> Result<()> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    if version.is_empty() || version.len() > 64 || !version.chars().all(plain) {
        return Err(bad(format!("version {version:?}")));
    }
    Ok(())
}

/// The content of one game folder.
#[derive(Debug, Clone)]
pub struct Content {
    root: PathBuf,
}

impl Content {
    pub fn of(game_root: impl AsRef<Path>) -> Content {
        Content {
            root: game_root.as_ref().to_owned(),
        }
    }

    /// The content version the game is on: the last one it (or the launcher) put in its
    /// cache, else the one it shipped with. `None` when neither is there.
    pub fn version(&self) -> Result<Option<String>> {
        for dir in [MANIFESTS, STREAMING] {
            let path = self.root.join(dir).join(VERSION_FILE);
            match fs::read_to_string(&path) {
                Ok(text) => {
                    let version = text.trim().to_owned();
                    check_version(&version)?;
                    return Ok(Some(version));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(io(path)(e)),
            }
        }
        Ok(None)
    }

    /// The bundles of `manifest` that the game has neither shipped nor cached as the manifest
    /// lists them, each listed once.
    pub fn missing<'m>(&self, manifest: &'m Manifest) -> Vec<&'m Bundle> {
        let mut seen = std::collections::HashSet::new();
        manifest
            .bundles
            .iter()
            .filter(|b| seen.insert(b.hash.as_str()))
            .filter(|b| !self.is_shipped(b) && !self.is_cached(b))
            .collect()
    }

    /// The bundles of `manifest` the game lacks ([`Self::missing`]) or holds in its cache with
    /// other bytes, each once. `checked` is told how many bytes were read; when it answers false
    /// the check ends as `None`.
    pub fn damaged<'m>(
        &self,
        manifest: &'m Manifest,
        mut checked: impl FnMut(u64) -> bool,
    ) -> Result<Option<Vec<&'m Bundle>>> {
        let mut found = self.missing(manifest);
        let mut seen: std::collections::HashSet<&str> =
            found.iter().map(|b| b.hash.as_str()).collect();
        for bundle in &manifest.bundles {
            if !seen.insert(&bundle.hash) || self.is_shipped(bundle) {
                continue;
            }
            let path = self.cache_dir(bundle).join("__data");
            let data = fs::File::open(&path).map_err(io(&path))?;
            let mut sum = Md5::new();
            let whole = read_through(data, &path, |piece| {
                sum.update(piece);
                checked(piece.len() as u64)
            })?;
            if !whole {
                return Ok(None);
            }
            if hex(&sum.finalize()) != bundle.hash {
                found.push(bundle);
            }
        }
        Ok(Some(found))
    }

    /// Bytes still to come for `bundles`: their sizes less what is in their part files.
    pub fn left(&self, bundles: &[&Bundle]) -> u64 {
        let here = |b: &Bundle| {
            fs::metadata(self.cache_dir(b).join(PART)).map_or(0, |m| m.len().min(b.size))
        };
        bundles.iter().map(|b| b.size - here(b)).sum()
    }

    fn is_shipped(&self, bundle: &Bundle) -> bool {
        let path = self.root.join(bundle.shipped_path());
        fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == bundle.size)
    }

    fn is_cached(&self, bundle: &Bundle) -> bool {
        let dir = self.cache_dir(bundle);
        fs::metadata(dir.join("__data")).is_ok_and(|m| m.is_file() && m.len() == bundle.size)
            && fs::read(dir.join("__info")).is_ok_and(|info| info == cache_info(bundle))
    }

    fn cache_dir(&self, bundle: &Bundle) -> PathBuf {
        self.root
            .join(CACHE)
            .join(&bundle.hash[..2])
            .join(&bundle.hash)
    }

    /// Starts writing `bundle` into the cache, or goes on from what an earlier download left
    /// in its part file (see [`Incoming::keep`]).
    ///
    /// Those earlier bytes are read back into the checks, so [`Incoming::finish`] still checks
    /// the whole bundle, and the bundle counts as cached only then. A part file longer than the
    /// bundle is started over.
    pub fn receive<'b>(&self, bundle: &'b Bundle) -> Result<Incoming<'b>> {
        if !is_hex(&bundle.hash, 32) || !is_hex(&bundle.crc, 8) {
            return Err(bad(format!("{}: not a bundle record", bundle.name)));
        }
        let dir = self.cache_dir(bundle);
        fs::create_dir_all(&dir).map_err(io(&dir))?;
        let part = dir.join(PART);
        let mut incoming = Incoming {
            bundle,
            dir,
            file: fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part)
                .map_err(io(&part))?,
            part,
            md5: Md5::new(),
            crc: crc32fast::Hasher::new(),
            size: 0,
        };
        let kept = incoming.file.metadata().map_err(io(&incoming.part))?.len();
        if kept > bundle.size {
            incoming.restart()?;
            return Ok(incoming);
        }
        let earlier = fs::File::open(&incoming.part).map_err(io(&incoming.part))?;
        read_through(earlier, &incoming.part, |piece| {
            incoming.md5.update(piece);
            incoming.crc.update(piece);
            incoming.size += piece.len() as u64;
            true
        })?;
        Ok(incoming)
    }

    /// Puts a manifest in the game's cache as the content it is on: the manifest and its
    /// hash first, the version file last, so the game never names a version whose manifest
    /// is not there. Returns the version.
    pub fn put_manifest(&self, bytes: &[u8]) -> Result<String> {
        let version = Manifest::parse(bytes)?.version;
        let dir = self.root.join(MANIFESTS);
        fs::create_dir_all(&dir).map_err(io(&dir))?;
        write_atomic(&dir.join(Manifest::file_name(&version)), bytes)?;
        write_atomic(
            &dir.join(Manifest::hash_file_name(&version)),
            Manifest::hash_of(bytes).as_bytes(),
        )?;
        write_atomic(&dir.join(VERSION_FILE), version.as_bytes())?;
        Ok(version)
    }
}

/// A bundle on its way into the cache: written to a part file and checked as it comes.
pub struct Incoming<'b> {
    bundle: &'b Bundle,
    dir: PathBuf,
    part: PathBuf,
    file: fs::File,
    md5: Md5,
    crc: crc32fast::Hasher,
    size: u64,
}

impl Write for Incoming<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.size + buf.len() as u64 > self.bundle.size {
            return Err(io::Error::other("longer than the manifest says"));
        }
        let n = self.file.write(buf)?;
        self.md5.update(&buf[..n]);
        self.crc.update(&buf[..n]);
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Receiving for Incoming<'_> {
    fn wanted(&self) -> u64 {
        self.bundle.size
    }

    /// Checks the whole bundle against its record (size, md5, CRC), and only then makes it
    /// the cache entry.
    ///
    /// The old `__info` is removed first, then the data takes its place, and the new `__info`
    /// is written last. A bundle that does not match is thrown away.
    fn finish(self) -> Result<()> {
        let Incoming {
            bundle,
            dir,
            part,
            file,
            md5,
            crc,
            size,
        } = self;
        let found = (
            size,
            hex(&md5.finalize()),
            hex(&crc.finalize().to_le_bytes()),
        );
        let synced = file.sync_all();
        drop(file);
        if found != (bundle.size, bundle.hash.clone(), bundle.crc.clone()) {
            let _ = fs::remove_file(&part);
            return Err(Error::BundleMismatch {
                name: bundle.name.clone(),
                detail: format!(
                    "{} bytes, md5 {}, CRC {} (wanted {}, {}, {})",
                    found.0, found.1, found.2, bundle.size, bundle.hash, bundle.crc
                ),
            });
        }
        synced.map_err(io(&part))?;
        let info = dir.join("__info");
        match fs::remove_file(&info) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(io(&info)(e)),
            _ => {}
        }
        let data = dir.join("__data");
        fs::rename(&part, &data).map_err(io(&data))?;
        write_atomic(&info, &cache_info(bundle))
    }

    fn received(&self) -> u64 {
        self.size
    }

    fn restart(&mut self) -> Result<()> {
        self.file.set_len(0).map_err(io(&self.part))?;
        self.md5 = Md5::new();
        self.crc = crc32fast::Hasher::new();
        self.size = 0;
        Ok(())
    }

    fn keep(self) {
        if self.size == 0 {
            return self.abandon();
        }
        let _ = self.file.sync_all();
    }

    fn abandon(self) {
        drop(self.file);
        let _ = fs::remove_file(&self.part);
    }
}

/// The `__info` beside a cache entry's data: the CRC text (u16 length first) and the size.
pub fn cache_info(bundle: &Bundle) -> Vec<u8> {
    let mut info = Vec::with_capacity(2 + bundle.crc.len() + 8);
    info.extend_from_slice(&(bundle.crc.len() as u16).to_le_bytes());
    info.extend_from_slice(bundle.crc.as_bytes());
    info.extend_from_slice(&bundle.size.to_le_bytes());
    info
}

fn bad(detail: impl Into<String>) -> Error {
    Error::Manifest(detail.into())
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Reads the manifest's little-endian fields, refusing to run past its end.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let end = self
            .at
            .checked_add(n)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| bad("the manifest ends early"))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(drop)
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("2 bytes"),
        ))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }

    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().expect("8 bytes"),
        ))
    }

    /// A record count; negative ones are refused.
    fn count(&mut self) -> Result<u32> {
        let n = i32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes"));
        u32::try_from(n).map_err(|_| bad(format!("count {n}")))
    }

    fn string(&mut self) -> Result<String> {
        let n = usize::from(self.u16()?);
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| bad("a name is not UTF-8"))
    }

    fn strings(&mut self) -> Result<()> {
        for _ in 0..self.u16()? {
            self.string()?;
        }
        Ok(())
    }
}
