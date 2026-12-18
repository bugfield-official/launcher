//! The game's `InitConfigAsset`: where the client asks for its login server and its hot
//! update files. It holds two `ConfigProperty` records. The game reads `release`; `editor` is
//! used only in the Unity editor, so its room can go to a longer address, as the object must
//! keep its size.
//!
//! All fields are little-endian, and every field ends on a 4-byte boundary, single bytes
//! included.

use crate::error::{Error, Result};

/// A reference to another object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PPtr {
    pub file_id: i32,
    pub path_id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigProperty {
    pub development_mode: i32,
    pub remote_server_ip: String,
    pub port: u16,
    pub remote_server_enum: i32,
    pub auto_local_server: u8,
    pub login_server: String,
    pub fallback_login_server: String,
    pub timeout: i32,
    pub log_server_ip: String,
    pub log_server_port: u16,
    pub debug_flags: [u8; 11],
    pub network_log_config: PPtr,
    pub yoo_asset_mode: i32,
    pub cdn_address: String,
    pub fallback_cdn_address: String,
    pub preload_flags: [u8; 4],
    pub program_version: String,
    pub verify_program_version: u8,
    pub force_language: i32,
}

impl ConfigProperty {
    fn strings_mut(&mut self) -> [&mut String; 7] {
        [
            &mut self.remote_server_ip,
            &mut self.login_server,
            &mut self.fallback_login_server,
            &mut self.log_server_ip,
            &mut self.cdn_address,
            &mut self.fallback_cdn_address,
            &mut self.program_version,
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InitConfig {
    pub game_object: PPtr,
    pub enabled: u8,
    pub script: PPtr,
    pub name: String,
    pub editor: ConfigProperty,
    pub release: ConfigProperty,
}

impl InitConfig {
    pub const NAME: &'static str = "InitConfigAsset";

    /// Reads an object's bytes; they must hold exactly one `InitConfigAsset`.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = Decoder { bytes, pos: 0 };
        let config = InitConfig {
            game_object: r.pptr("m_GameObject")?,
            enabled: r.byte("m_Enabled")?,
            script: r.pptr("m_Script")?,
            name: r.string("m_Name")?,
            editor: r.property()?,
            release: r.property()?,
        };
        if r.pos != bytes.len() {
            return Err(Error::Config(format!(
                "{} bytes left after the config",
                bytes.len() - r.pos
            )));
        }
        Ok(config)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = Encoder::default();
        w.pptr(self.game_object);
        w.byte(self.enabled);
        w.pptr(self.script);
        w.string(&self.name);
        w.property(&self.editor);
        w.property(&self.release);
        w.out
    }

    /// The config encoded in exactly `size` bytes. When it is not that size as it is, the
    /// editor's strings are emptied and one of them takes up what is left.
    pub fn encode_to_size(&self, size: usize) -> Result<Vec<u8>> {
        let bytes = self.encode();
        if bytes.len() == size {
            return Ok(bytes);
        }
        let mut fitted = self.clone();
        for s in fitted.editor.strings_mut() {
            s.clear();
        }
        let least = fitted.encode().len();
        if least > size {
            return Err(Error::AddressesTooLong { over: least - size });
        }
        // Each string field is a length, then its bytes padded to 4. So filling an empty one
        // with `left` bytes makes it exactly `left` bytes longer, when `left` is a multiple of 4.
        let left = size - least;
        if !left.is_multiple_of(4) {
            return Err(Error::Config(format!(
                "{size} bytes is not a whole number of fields"
            )));
        }
        fitted.editor.login_server = " ".repeat(left);
        let bytes = fitted.encode();
        debug_assert_eq!(bytes.len(), size);
        Ok(bytes)
    }
}

struct Decoder<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Decoder<'_> {
    fn take(&mut self, n: usize, what: &str) -> Result<&[u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&end| end <= self.bytes.len());
        let Some(end) = end else {
            return Err(Error::Config(format!(
                "{what} runs past the end ({} bytes)",
                self.bytes.len()
            )));
        };
        let out = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    /// Skips to the next multiple of 4; the padding must be zeros.
    fn align(&mut self, what: &str) -> Result<()> {
        let pad = self.pos.next_multiple_of(4) - self.pos;
        if self.take(pad, what)?.iter().any(|&b| b != 0) {
            return Err(Error::Config(format!(
                "{what} is followed by non-zero padding"
            )));
        }
        Ok(())
    }

    fn i32(&mut self, what: &str) -> Result<i32> {
        Ok(i32::from_le_bytes(
            self.take(4, what)?.try_into().expect("4 bytes"),
        ))
    }

    fn i64(&mut self, what: &str) -> Result<i64> {
        Ok(i64::from_le_bytes(
            self.take(8, what)?.try_into().expect("8 bytes"),
        ))
    }

    fn u16(&mut self, what: &str) -> Result<u16> {
        let v = u16::from_le_bytes(self.take(2, what)?.try_into().expect("2 bytes"));
        self.align(what)?;
        Ok(v)
    }

    fn byte(&mut self, what: &str) -> Result<u8> {
        let v = self.take(1, what)?[0];
        self.align(what)?;
        Ok(v)
    }

    fn bytes<const N: usize>(&mut self, what: &str) -> Result<[u8; N]> {
        let mut out = [0; N];
        for b in &mut out {
            *b = self.byte(what)?;
        }
        Ok(out)
    }

    fn pptr(&mut self, what: &str) -> Result<PPtr> {
        Ok(PPtr {
            file_id: self.i32(what)?,
            path_id: self.i64(what)?,
        })
    }

    fn string(&mut self, what: &str) -> Result<String> {
        let len = self.i32(what)?;
        let len =
            usize::try_from(len).map_err(|_| Error::Config(format!("{what} has length {len}")))?;
        let text = std::str::from_utf8(self.take(len, what)?)
            .map_err(|_| Error::Config(format!("{what} is not UTF-8")))?
            .to_owned();
        self.align(what)?;
        Ok(text)
    }

    fn property(&mut self) -> Result<ConfigProperty> {
        Ok(ConfigProperty {
            development_mode: self.i32("DevelopmentMode")?,
            remote_server_ip: self.string("RemoteServerIP")?,
            port: self.u16("Port")?,
            remote_server_enum: self.i32("RemoteServerEnum")?,
            auto_local_server: self.byte("AutoLocalServer")?,
            login_server: self.string("LoginServer")?,
            fallback_login_server: self.string("FallBackLoginServer")?,
            timeout: self.i32("Timeout")?,
            log_server_ip: self.string("LogServerIP")?,
            log_server_port: self.u16("LogServerPort")?,
            debug_flags: self.bytes("debug flags")?,
            network_log_config: self.pptr("NetworkLogConfig")?,
            yoo_asset_mode: self.i32("YooAssetMode")?,
            cdn_address: self.string("CDNAddress")?,
            fallback_cdn_address: self.string("FallBackCDNAddress")?,
            preload_flags: self.bytes("preload flags")?,
            program_version: self.string("ProgramVersion")?,
            verify_program_version: self.byte("IsVerifyProgramVersion")?,
            force_language: self.i32("ForeceLaguageType")?,
        })
    }
}

#[derive(Default)]
struct Encoder {
    out: Vec<u8>,
}

impl Encoder {
    fn align(&mut self) {
        self.out.resize(self.out.len().next_multiple_of(4), 0);
    }

    fn i32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn u16(&mut self, v: u16) {
        self.out.extend_from_slice(&v.to_le_bytes());
        self.align();
    }

    fn byte(&mut self, v: u8) {
        self.out.push(v);
        self.align();
    }

    fn pptr(&mut self, p: PPtr) {
        self.i32(p.file_id);
        self.out.extend_from_slice(&p.path_id.to_le_bytes());
    }

    fn string(&mut self, s: &str) {
        self.i32(s.len() as i32);
        self.out.extend_from_slice(s.as_bytes());
        self.align();
    }

    fn property(&mut self, p: &ConfigProperty) {
        self.i32(p.development_mode);
        self.string(&p.remote_server_ip);
        self.u16(p.port);
        self.i32(p.remote_server_enum);
        self.byte(p.auto_local_server);
        self.string(&p.login_server);
        self.string(&p.fallback_login_server);
        self.i32(p.timeout);
        self.string(&p.log_server_ip);
        self.u16(p.log_server_port);
        p.debug_flags.iter().for_each(|&b| self.byte(b));
        self.pptr(p.network_log_config);
        self.i32(p.yoo_asset_mode);
        self.string(&p.cdn_address);
        self.string(&p.fallback_cdn_address);
        p.preload_flags.iter().for_each(|&b| self.byte(b));
        self.string(&p.program_version);
        self.byte(p.verify_program_version);
        self.i32(p.force_language);
    }
}
