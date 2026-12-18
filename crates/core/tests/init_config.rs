//! The game's `InitConfigAsset`: decoding, encoding, and fitting new addresses into the
//! object's size.

mod common;

use common::{OFFICIAL_CDN, OFFICIAL_LOGIN, Raw, official};
use launcher_core::{Error, InitConfig};

const OBJECT_SIZE: usize = 516;

/// A config with a different value in every field, so a field read from the wrong place shows.
fn distinct() -> InitConfig {
    let mut c = official();
    c.game_object.path_id = -7;
    c.enabled = 0;
    c.script.file_id = 3;
    c.name = "Named".into();
    for (i, p) in [&mut c.editor, &mut c.release].into_iter().enumerate() {
        let n = i as i32 * 100;
        p.development_mode = n + 1;
        p.remote_server_ip = format!("ip{n}");
        p.port = (n + 2) as u16;
        p.remote_server_enum = n + 3;
        p.auto_local_server = (i + 1) as u8;
        p.login_server = format!("login{n}x");
        p.fallback_login_server = format!("fb{n}");
        p.timeout = n + 4;
        p.log_server_ip = format!("log{n}yz");
        p.log_server_port = (n + 5) as u16;
        p.debug_flags = std::array::from_fn(|k| (k + i) as u8);
        p.network_log_config.path_id = i64::from(n) + 6;
        p.yoo_asset_mode = n + 7;
        p.cdn_address = format!("cdn{n}");
        p.fallback_cdn_address = format!("fbcdn{n}");
        p.preload_flags = [2, 3, 4, (5 + i) as u8];
        p.program_version = format!("v{n}");
        p.verify_program_version = 9;
        p.force_language = n + 8;
    }
    c
}

#[test]
fn the_shipped_config_is_516_bytes() {
    assert_eq!(Raw::config(&official()).len(), OBJECT_SIZE);
    assert_eq!(official().encode().len(), OBJECT_SIZE);
}

#[test]
fn decodes_every_field_from_its_place() {
    for config in [official(), distinct()] {
        assert_eq!(InitConfig::decode(&Raw::config(&config)).unwrap(), config);
    }
}

#[test]
fn encodes_byte_for_byte_as_the_layout() {
    for config in [official(), distinct()] {
        assert_eq!(config.encode(), Raw::config(&config));
    }
}

#[test]
fn strings_of_every_length_round_trip() {
    for len in 0..=9 {
        let mut c = official();
        c.release.login_server = "x".repeat(len);
        c.name = "n".repeat(len);
        let bytes = c.encode();
        assert_eq!(bytes.len() % 4, 0, "length {len}");
        assert_eq!(InitConfig::decode(&bytes).unwrap(), c, "length {len}");
    }
    let mut c = official();
    c.release.login_server = "日本語-ok".into();
    assert_eq!(
        InitConfig::decode(&c.encode()).unwrap(),
        c,
        "UTF-8 beyond ASCII"
    );
}

// ---------------------------------------------------------------- fitting

fn pointed(login: &str, cdn: &str) -> InitConfig {
    let mut c = official();
    c.release.login_server = login.into();
    c.release.cdn_address = cdn.into();
    c
}

#[test]
fn same_length_addresses_leave_the_editor_alone() {
    // 38 bytes like the shipped login, 42 like the shipped CDN.
    let c = pointed(
        "http://dsp-global-of.bugfld.local:18881",
        "https://cdn-of-global.bugfield.io/Resource",
    );
    assert_eq!(
        c.release.login_server.len().next_multiple_of(4),
        OFFICIAL_LOGIN.len().next_multiple_of(4)
    );
    let bytes = c.encode_to_size(OBJECT_SIZE).unwrap();
    assert_eq!(InitConfig::decode(&bytes).unwrap(), c);
}

#[test]
fn longer_addresses_take_room_from_the_editor() {
    let c = pointed(
        "http://play.bugfield.example.net:18881/extra-long-path",
        "https://updates.bugfield.example.net/Resources/longer",
    );
    assert!(c.encode().len() > OBJECT_SIZE);
    let bytes = c.encode_to_size(OBJECT_SIZE).unwrap();
    assert_eq!(bytes.len(), OBJECT_SIZE);
    let back = InitConfig::decode(&bytes).unwrap();
    assert_eq!(
        back.release, c.release,
        "the release config is exactly as asked"
    );
    assert_eq!(
        (back.name, back.script, back.enabled),
        (c.name, c.script, c.enabled)
    );
    for s in [
        &back.editor.remote_server_ip,
        &back.editor.cdn_address,
        &back.editor.program_version,
    ] {
        assert!(s.is_empty());
    }
    assert!(
        back.editor.login_server.bytes().all(|b| b == b' '),
        "the rest is filler"
    );
    assert_eq!(back.editor.port, c.editor.port, "the editor's numbers stay");
}

#[test]
fn shorter_addresses_are_padded_to_size() {
    let c = pointed("http://a:1", "");
    assert!(c.encode().len() < OBJECT_SIZE);
    let bytes = c.encode_to_size(OBJECT_SIZE).unwrap();
    assert_eq!(bytes.len(), OBJECT_SIZE);
    assert_eq!(InitConfig::decode(&bytes).unwrap().release, c.release);
}

#[test]
fn the_longest_address_that_fits_and_one_byte_more() {
    let mut least = official();
    for s in [
        &mut least.editor.remote_server_ip,
        &mut least.editor.login_server,
        &mut least.editor.fallback_login_server,
        &mut least.editor.log_server_ip,
        &mut least.editor.cdn_address,
        &mut least.editor.fallback_cdn_address,
        &mut least.editor.program_version,
    ] {
        s.clear();
    }
    let room = OBJECT_SIZE - least.encode().len();

    // A login that ends on a 4-byte boundary and uses every spare byte.
    let mut fit = official();
    fit.release.login_server = "a".repeat(OFFICIAL_LOGIN.len().next_multiple_of(4) + room);
    let bytes = fit
        .encode_to_size(OBJECT_SIZE)
        .expect("exactly the room there is");
    assert_eq!(InitConfig::decode(&bytes).unwrap().release, fit.release);
    assert!(
        InitConfig::decode(&bytes)
            .unwrap()
            .editor
            .login_server
            .is_empty(),
        "no filler left"
    );

    fit.release.login_server.push('a');
    match fit.encode_to_size(OBJECT_SIZE) {
        Err(Error::AddressesTooLong { over }) => {
            assert_eq!(over, 4, "one more byte costs a 4-byte step")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn sizes_that_cannot_hold_a_config() {
    let c = official();
    assert!(matches!(
        c.encode_to_size(100),
        Err(Error::AddressesTooLong { .. })
    ));
    assert!(matches!(
        c.encode_to_size(0),
        Err(Error::AddressesTooLong { .. })
    ));
    assert!(
        matches!(c.encode_to_size(OBJECT_SIZE + 2), Err(Error::Config(_))),
        "not a multiple of 4"
    );
    assert_eq!(
        c.encode_to_size(OBJECT_SIZE + 8).unwrap().len(),
        OBJECT_SIZE + 8,
        "a larger object takes filler"
    );
}

#[test]
fn the_cdn_is_free_to_change_alone() {
    let mut c = official();
    c.release.cdn_address = "https://u.example/Resources".into();
    let back = InitConfig::decode(&c.encode_to_size(OBJECT_SIZE).unwrap()).unwrap();
    assert_eq!(back.release.login_server, OFFICIAL_LOGIN);
    assert_eq!(back.release.cdn_address, "https://u.example/Resources");
    assert_ne!(back.release.cdn_address, OFFICIAL_CDN);
}

// ---------------------------------------------------------------- refusals

fn config_error(bytes: &[u8]) -> String {
    match InitConfig::decode(bytes) {
        Err(Error::Config(reason)) => reason,
        other => panic!("expected a config error, got {other:?}"),
    }
}

#[test]
fn every_cut_short_config_is_refused() {
    let bytes = official().encode();
    for len in 0..bytes.len() {
        config_error(&bytes[..len]);
    }
}

#[test]
fn bytes_after_the_config_are_refused() {
    let mut bytes = official().encode();
    bytes.extend_from_slice(&[0; 4]);
    assert!(config_error(&bytes).contains("4 bytes left"));
}

#[test]
fn padding_must_be_zeros() {
    // m_Enabled is one byte then three of padding, after the 12-byte m_GameObject.
    let mut bytes = official().encode();
    bytes[13] = 1;
    assert!(config_error(&bytes).contains("m_Enabled"));
    // m_Name "InitConfigAsset" is 15 bytes: one byte of padding after it.
    let mut bytes = official().encode();
    let name_end = 12 + 4 + 12 + 4 + 15;
    bytes[name_end] = b'!';
    assert!(config_error(&bytes).contains("m_Name"));
}

#[test]
fn bad_string_lengths_are_refused() {
    let at = 12 + 4 + 12; // m_Name's length
    for len in [-1i32, i32::MIN, 10_000, i32::MAX] {
        let mut bytes = official().encode();
        bytes[at..at + 4].copy_from_slice(&len.to_le_bytes());
        assert!(config_error(&bytes).contains("m_Name"), "length {len}");
    }
}

#[test]
fn a_string_that_is_not_utf8_is_refused() {
    let mut bytes = official().encode();
    bytes[12 + 4 + 12 + 4] = 0xff;
    assert!(config_error(&bytes).contains("UTF-8"));
}
