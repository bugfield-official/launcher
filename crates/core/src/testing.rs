//! Builders for tests, here and in the crates above: the game's own config values, a
//! byte-by-byte writer of the config layout (it shares no code with the crate's encoder),
//! client bundles holding a config, and fake game folders.

use std::fs;
use std::io;
use std::path::Path;

use unity::testing::{BundleSpec, LZ4, MONO_BEHAVIOUR, SerializedSpec, TRANSFORM, data};

use crate::{ConfigProperty, InitConfig, PPtr};

pub const OFFICIAL_LOGIN: &str = "http://dsp-global-of.inutan.com:18881";
pub const OFFICIAL_CDN: &str = "https://cdn-of-global.inutan.com/Resources";
/// The game build the shipped client reports.
pub const PROGRAM_VERSION: &str = "2026-10-24-12-00-58";
pub const CONFIG_PATH_ID: i64 = 2233;

/// The config the game ships, field for field.
pub fn official() -> InitConfig {
    InitConfig {
        game_object: PPtr {
            file_id: 0,
            path_id: 0,
        },
        enabled: 1,
        script: PPtr {
            file_id: 2,
            path_id: 8441,
        },
        name: "InitConfigAsset".into(),
        editor: ConfigProperty {
            development_mode: 1,
            remote_server_ip: "14.103.224.57".into(),
            port: 11001,
            remote_server_enum: 0,
            auto_local_server: 0,
            login_server: "http://14.103.224.57:18881".into(),
            fallback_login_server: String::new(),
            timeout: 10000,
            log_server_ip: String::new(),
            log_server_port: 0,
            debug_flags: [0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0],
            network_log_config: PPtr {
                file_id: 0,
                path_id: 2237,
            },
            yoo_asset_mode: 0,
            cdn_address: "http://127.0.0.1".into(),
            fallback_cdn_address: String::new(),
            preload_flags: [1, 1, 1, 1],
            program_version: String::new(),
            verify_program_version: 1,
            force_language: 9999,
        },
        release: ConfigProperty {
            development_mode: 1,
            remote_server_ip: "14.103.224.57".into(),
            port: 11001,
            remote_server_enum: 0,
            auto_local_server: 1,
            login_server: OFFICIAL_LOGIN.into(),
            fallback_login_server: String::new(),
            timeout: 10000,
            log_server_ip: "14.103.224.57".into(),
            log_server_port: 11001,
            debug_flags: [1, 1, 1, 1, 0, 1, 0, 0, 1, 0, 0],
            network_log_config: PPtr {
                file_id: 0,
                path_id: 2237,
            },
            yoo_asset_mode: 2,
            cdn_address: OFFICIAL_CDN.into(),
            fallback_cdn_address: String::new(),
            preload_flags: [1, 1, 1, 1],
            program_version: PROGRAM_VERSION.into(),
            verify_program_version: 1,
            force_language: 9999,
        },
    }
}

/// The config layout written field by field: little-endian, each field padded to 4.
#[derive(Default)]
pub struct Raw(pub Vec<u8>);

impl Raw {
    fn pad(&mut self) -> &mut Self {
        while !self.0.len().is_multiple_of(4) {
            self.0.push(0);
        }
        self
    }
    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self.pad()
    }
    pub fn byte(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self.pad()
    }
    pub fn pptr(&mut self, file_id: i32, path_id: i64) -> &mut Self {
        self.i32(file_id);
        self.0.extend_from_slice(&path_id.to_le_bytes());
        self
    }
    pub fn string(&mut self, s: &str) -> &mut Self {
        self.i32(s.len() as i32);
        self.0.extend_from_slice(s.as_bytes());
        self.pad()
    }
    pub fn property(&mut self, p: &ConfigProperty) -> &mut Self {
        self.i32(p.development_mode)
            .string(&p.remote_server_ip)
            .u16(p.port)
            .i32(p.remote_server_enum)
            .byte(p.auto_local_server)
            .string(&p.login_server)
            .string(&p.fallback_login_server)
            .i32(p.timeout)
            .string(&p.log_server_ip)
            .u16(p.log_server_port);
        for &b in &p.debug_flags {
            self.byte(b);
        }
        self.pptr(p.network_log_config.file_id, p.network_log_config.path_id)
            .i32(p.yoo_asset_mode)
            .string(&p.cdn_address)
            .string(&p.fallback_cdn_address);
        for &b in &p.preload_flags {
            self.byte(b);
        }
        self.string(&p.program_version)
            .byte(p.verify_program_version)
            .i32(p.force_language)
    }
    pub fn config(c: &InitConfig) -> Vec<u8> {
        let mut r = Raw::default();
        r.pptr(c.game_object.file_id, c.game_object.path_id)
            .byte(c.enabled)
            .pptr(c.script.file_id, c.script.path_id)
            .string(&c.name)
            .property(&c.editor)
            .property(&c.release);
        r.0
    }
}

/// The company and product names the game ships.
pub const SHIPPED_COMPANY: &str = "Inutan";
pub const SHIPPED_PRODUCT: &str = "OverField";
pub const PLAYER_SETTINGS: i32 = 129;

/// A Unity string as stored: little-endian length, bytes, zeros to a multiple of 4. Written
/// here apart from the crate's own.
pub fn unity_string(s: &str) -> Vec<u8> {
    let mut out = (s.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(s.as_bytes());
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    out
}

/// A `PlayerSettings` laid out as the game's: 36 bytes, the company and product names, then
/// the rest, 690 bytes in all with the shipped names.
pub fn player_settings(company: &str, product: &str) -> Vec<u8> {
    let mut out = data(36, 5);
    out.extend(unity_string(company));
    out.extend(unity_string(product));
    out.extend(data(690 - 36 - 12 - 16, 6));
    out
}

/// A `data.unity3d` holding these MonoBehaviours (path id, bytes) in `resources.assets`,
/// with a Transform, the game's `PlayerSettings` (in `globalgamemanagers`, first as in the
/// game), another serialized file and a resource file around them.
pub fn bundle_with(monos: &[(i64, Vec<u8>)]) -> Vec<u8> {
    bundle_named(monos, &player_settings(SHIPPED_COMPANY, SHIPPED_PRODUCT))
}

/// [`bundle_with`], with `settings` as its `PlayerSettings` object.
pub fn bundle_named(monos: &[(i64, Vec<u8>)], settings: &[u8]) -> Vec<u8> {
    let mut objects = vec![(1, TRANSFORM, data(40, 1))];
    objects.extend(
        monos
            .iter()
            .map(|(id, bytes)| (*id, MONO_BEHAVIOUR, bytes.clone())),
    );
    objects.push((9, MONO_BEHAVIOUR, data(300, 2)));
    let resources = SerializedSpec::with_objects(&objects);
    let managers = SerializedSpec::with_objects(&[
        (1, PLAYER_SETTINGS, settings.to_vec()),
        (2, TRANSFORM, data(48, 7)),
    ]);
    let manager_assets = SerializedSpec::with_objects(&[(1, MONO_BEHAVIOUR, data(200, 3))]);
    let spec = BundleSpec::of_files(
        &[
            ("globalgamemanagers", managers, 4),
            ("globalgamemanagers.assets", manager_assets, 4),
            ("resources.assets", resources, 4),
            ("resources.assets.resS", data(5000, 4), 0),
        ],
        1024,
        LZ4,
    );
    spec.build()
}

/// A client bundle whose config is `config`.
pub fn bundle_of(config: &InitConfig) -> Vec<u8> {
    bundle_with(&[(CONFIG_PATH_ID, Raw::config(config))])
}

/// Writes a game folder at `root`: `launcher.exe`, `launcher_Data/data.unity3d` holding
/// `bundle`, the metadata and the login window ([`metadata`], [`SHIPPED_LOGIN_EXE`]), and one
/// other file that the launcher must leave alone.
pub fn write_game(root: &Path, bundle: &[u8]) -> io::Result<()> {
    fs::create_dir_all(root.join("launcher_Data"))?;
    fs::write(root.join("launcher_Data/data.unity3d"), bundle)?;
    fs::write(root.join("launcher_Data/other.txt"), b"left alone")?;
    for (path, bytes) in [
        (crate::METADATA, metadata()),
        (crate::LOGIN_EXE, SHIPPED_LOGIN_EXE.to_vec()),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("a folder"))?;
        fs::write(path, bytes)?;
    }
    fs::write(root.join("launcher.exe"), b"MZ")
}

/// The login window the game ships, as far as the launcher can tell: a Windows program.
pub const SHIPPED_LOGIN_EXE: &[u8] = b"MZ the SDK's own login window";
/// The launcher's SDK login, which replaces it.
pub const SDK_LOGIN: &[u8] = b"MZ the launcher's SDK login";
/// The literals around the SDK's address in [`metadata`]; their bytes must never change.
pub const NEIGHBOURS: [&str; 3] = ["/userCenter/onlineHeartbeat", "callLogin", "x"];
/// The SDK address's literal number in [`metadata`].
pub const SDK_LITERAL: usize = 1;
/// The reinstall order's literal number in [`metadata`].
pub const FORCE_UPDATE_LITERAL: usize = 4;
/// AppsFlyer's report addresses' literal numbers in [`metadata`], in the order of
/// [`crate::APPSFLYER_URLS`].
pub const APPSFLYER_LITERALS: std::ops::Range<usize> = 5..11;
/// The header's size in [`metadata_with`], where its literal table starts.
pub const METADATA_HEADER: usize = 256;
/// The header field (an offset and size pair) of the section after the literal data in
/// [`metadata_with`]. The pair after it is unused, (0, 0), as some are in real files.
pub const NEXT_SECTION_FIELD: usize = 24;
/// The section after the literal data, as the real file has more sections there.
pub const TRAILER: [u8; 64] = [0xEE; 64];

/// A `global-metadata.dat` of format `version` holding `literals`, their data packed in order
/// and another section after it, each named in the header. Written field by field, sharing no
/// code with the crate.
pub fn metadata_with(version: i32, literals: &[&str]) -> Vec<u8> {
    let table = METADATA_HEADER;
    let table_size = literals.len() * 8;
    let data = table + table_size;
    let data_size: usize = literals.iter().map(|l| l.len()).sum();
    let mut out = Vec::new();
    out.extend_from_slice(&0xFAB1_1BAFu32.to_le_bytes());
    for value in [
        version,
        table as i32,
        table_size as i32,
        data as i32,
        data_size as i32,
        (data + data_size) as i32,
        TRAILER.len() as i32,
    ] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.resize(METADATA_HEADER, 0);
    let mut at = 0u32;
    for literal in literals {
        out.extend_from_slice(&(literal.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        at += literal.len() as u32;
    }
    for literal in literals {
        out.extend_from_slice(literal.as_bytes());
    }
    out.extend_from_slice(&TRAILER);
    out
}

/// The metadata the game ships, as far as the launcher cares: the SDK's address once (literal
/// [`SDK_LITERAL`]) between other literals, then the reinstall order and AppsFlyer's report
/// addresses.
pub fn metadata() -> Vec<u8> {
    let mut literals = vec![
        NEIGHBOURS[0],
        crate::OFFICIAL_SDK_URL,
        NEIGHBOURS[1],
        NEIGHBOURS[2],
        crate::OFFICIAL_FORCE_UPDATE_URL,
    ];
    literals.extend(crate::APPSFLYER_URLS);
    metadata_with(31, &literals)
}

/// Literal `index` as the game reads it: the entry's length and data index from the header's
/// offsets, nothing else checked.
pub fn literal_as_game_reads(bytes: &[u8], index: usize) -> Option<String> {
    let int = |at: usize| -> Option<i64> {
        Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?).into())
    };
    let entry = usize::try_from(int(8)?).ok()? + index * 8;
    let length = u32::from_le_bytes(bytes.get(entry..entry + 4)?.try_into().ok()?) as usize;
    let start = usize::try_from(int(16)? + int(entry + 4)?).ok()?;
    String::from_utf8(bytes.get(start..start + length)?.to_vec()).ok()
}

/// One bundle of a test content: its name and bytes.
pub struct TestBundle {
    pub name: &'static str,
    pub data: Vec<u8>,
}

impl TestBundle {
    pub fn new(name: &'static str, data: impl Into<Vec<u8>>) -> TestBundle {
        TestBundle {
            name,
            data: data.into(),
        }
    }

    /// Its manifest record, worked out here (md5 and CRC from the md-5 and crc32fast crates
    /// directly).
    pub fn record(&self) -> crate::content::Bundle {
        use md5::{Digest, Md5};
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        crate::content::Bundle {
            name: self.name.to_owned(),
            hash: hex(&Md5::digest(&self.data)),
            crc: hex(&crc32fast::hash(&self.data).to_le_bytes()),
            size: self.data.len() as u64,
        }
    }
}

/// A YooAsset 2.0.0 binary manifest of `bundles` at `version`, written field by field as the
/// game's package builder writes it (it shares no code with the reader): two assets per
/// bundle, tags and dependencies on some records so the reader must step over them.
pub fn content_manifest(version: &str, bundles: &[TestBundle]) -> Vec<u8> {
    let mut out = Vec::new();
    let string = |out: &mut Vec<u8>, s: &str| {
        out.extend_from_slice(&(s.len() as u16).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    };
    out.extend_from_slice(b"OOY\0");
    string(&mut out, "2.0.0");
    out.extend_from_slice(&[0, 0, 0]);
    out.extend_from_slice(&0i32.to_le_bytes());
    string(&mut out, "BuiltinBuildPipeline");
    string(&mut out, "DefaultPackage");
    string(&mut out, version);
    out.extend_from_slice(&((bundles.len() * 2) as i32).to_le_bytes());
    for (i, b) in bundles.iter().enumerate() {
        for n in 0..2 {
            string(&mut out, "");
            string(&mut out, &format!("Assets/ResBundle/{}/{n}.prefab", b.name));
            string(&mut out, "");
            if n == 1 {
                out.extend_from_slice(&1u16.to_le_bytes());
                string(&mut out, "tag");
            } else {
                out.extend_from_slice(&0u16.to_le_bytes());
            }
            out.extend_from_slice(&(i as i32).to_le_bytes());
        }
    }
    out.extend_from_slice(&(bundles.len() as i32).to_le_bytes());
    for (i, b) in bundles.iter().enumerate() {
        let record = b.record();
        string(&mut out, b.name);
        out.extend_from_slice(&0x1234_5678u32.to_le_bytes());
        string(&mut out, &record.hash);
        string(&mut out, &record.crc);
        out.extend_from_slice(&(record.size as i64).to_le_bytes());
        out.push(0);
        let tags: &[&str] = if i % 2 == 0 { &[] } else { &["a", "bb"] };
        out.extend_from_slice(&(tags.len() as u16).to_le_bytes());
        for tag in tags {
            string(&mut out, tag);
        }
        let depends: Vec<i32> = (0..i as i32).collect();
        out.extend_from_slice(&(depends.len() as u16).to_le_bytes());
        for d in depends {
            out.extend_from_slice(&d.to_le_bytes());
        }
    }
    out
}

/// Gives the game in `root` the content it shipped with: `bundles` under StreamingAssets
/// and the shipped version file.
pub fn ship_content(root: &Path, version: &str, bundles: &[TestBundle]) -> io::Result<()> {
    let dir = root.join("launcher_Data/StreamingAssets/yoo/DefaultPackage");
    fs::create_dir_all(&dir)?;
    for b in bundles {
        fs::write(dir.join(format!("{}.bundle", b.record().hash)), &b.data)?;
    }
    fs::write(dir.join(crate::content::VERSION_FILE), version)
}

/// The list of a game build's `files` in chunks of `chunk_size` bytes, as the update host serves
/// it, and those chunks, each with its file's name.
pub fn game_chunks<P: std::fmt::Display>(
    build: &str,
    files: &[(P, Vec<u8>)],
    chunk_size: usize,
) -> (String, Vec<(String, Vec<u8>)>) {
    use sha2::{Digest, Sha256};
    let sum = |data: &[u8]| -> String {
        let sum = Sha256::digest(data);
        sum.iter().map(|b| format!("{b:02x}")).collect()
    };
    let all: Vec<u8> = files.iter().flat_map(|(_, data)| data.clone()).collect();
    let chunks: Vec<(String, Vec<u8>)> = (all.chunks(chunk_size))
        .map(|chunk| (format!("{}.chunk", sum(chunk)), chunk.to_vec()))
        .collect();
    let mut list = format!("bugfield-game 2 {build} {chunk_size}\n");
    for (path, data) in files {
        list += &format!("{} {} {path}\n", sum(data), data.len());
    }
    for (_, chunk) in &chunks {
        list += &format!("chunk {}\n", sum(chunk));
    }
    list += &format!("end {} {}\n", files.len(), chunks.len());
    (list, chunks)
}
