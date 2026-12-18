//! Against a copy of a real OverField client's `launcher_Data/data.unity3d`, named by
//! `OVERFIELD_DATA_UNITY3D` (that file is only read). Without it these tests say so and pass,
//! as the client is not part of this repository.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{OFFICIAL_CDN, OFFICIAL_LOGIN, official, scratch};
use launcher_core::metadata::{Metadata, rewrite};
use launcher_core::{
    APPSFLYER_URLS, Address, Client, FORCE_UPDATE_PATH, NOWHERE, OFFICIAL_FORCE_UPDATE_URL,
    OFFICIAL_SDK_URL, Pointed, Restored, Target,
};

/// A game folder holding a copy of the real data file, and that file's bytes.
fn real_game(name: &str) -> Option<(PathBuf, Vec<u8>)> {
    let Some(path) = std::env::var_os("OVERFIELD_DATA_UNITY3D") else {
        eprintln!("OVERFIELD_DATA_UNITY3D is not set: skipped");
        return None;
    };
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.to_string_lossy()));
    let root = scratch(name);
    fs::create_dir_all(root.join("launcher_Data")).unwrap();
    fs::write(root.join("launcher_Data/data.unity3d"), &bytes).unwrap();
    Some((root, bytes))
}

#[test]
fn the_real_client_asks_for_the_official_server() {
    let Some((root, _)) = real_game("real-state") else {
        return;
    };
    let state = Client::open(&root).unwrap().state().unwrap();
    assert_eq!(
        (state.login_server.as_str(), state.cdn_address.as_str()),
        (OFFICIAL_LOGIN, OFFICIAL_CDN)
    );
    assert_eq!(state.product_name, common::SHIPPED_PRODUCT);
    assert_eq!(
        state.program_version,
        common::PROGRAM_VERSION,
        "the build the test builder copies"
    );
    assert!(!state.patched);
}

/// The real PlayerSettings holds the names where the test builder puts them: 36 bytes in,
/// company then product, 690 bytes in all.
#[test]
fn the_real_player_settings_are_the_ones_the_tests_describe() {
    let Some((_, bytes)) = real_game("real-settings") else {
        return;
    };
    let bundle = unity::Bundle::parse(bytes).unwrap();
    let node = bundle.node("globalgamemanagers").unwrap().clone();
    let start = bundle.read_node(&node, 0, 48).unwrap();
    let table = unity::SerializedFile::parse(
        &bundle
            .read_node(&node, 0, unity::SerializedFile::header_len(&start).unwrap())
            .unwrap(),
    )
    .unwrap();
    let mut settings = table.of_class(common::PLAYER_SETTINGS);
    let object = *settings.next().expect("PlayerSettings");
    assert!(settings.next().is_none(), "one");
    let raw = bundle
        .read_node(&node, object.offset, object.size as usize)
        .unwrap();
    assert_eq!(raw.len(), 690);
    let mut names = common::unity_string(common::SHIPPED_COMPANY);
    names.extend(common::unity_string(common::SHIPPED_PRODUCT));
    assert_eq!(&raw[36..36 + names.len()], names.as_slice());
}

#[test]
fn the_real_config_is_the_one_the_tests_describe() {
    let Some((_, bytes)) = real_game("real-config") else {
        return;
    };
    let bundle = unity::Bundle::parse(bytes).unwrap();
    let node = bundle.node("resources.assets").unwrap().clone();
    let start = bundle.read_node(&node, 0, 48).unwrap();
    let table = unity::SerializedFile::parse(
        &bundle
            .read_node(&node, 0, unity::SerializedFile::header_len(&start).unwrap())
            .unwrap(),
    )
    .unwrap();
    let object = table.object(common::CONFIG_PATH_ID).unwrap();
    let raw = bundle
        .read_node(&node, object.offset, object.size as usize)
        .unwrap();
    let config = launcher_core::InitConfig::decode(&raw).unwrap();
    assert_eq!(config, official(), "every field");
    assert_eq!(config.encode(), raw, "encodes back byte for byte");
}

#[test]
fn point_and_restore_the_real_client() {
    let Some((root, original)) = real_game("real-point") else {
        return;
    };
    let client = Client::open(&root).unwrap();
    let address: Address = "play.bugfield.example.net".parse().unwrap();
    let target = Target::for_address(&address, "https://updates.bugfield.example.net/Resources");
    assert_eq!(client.point_at(&target).unwrap(), Pointed::Changed);
    let state = client.state().unwrap();
    assert_eq!(state.login_server, target.login_server);
    assert_eq!(state.fallback_login_server, target.login_server);
    assert_eq!(Some(state.cdn_address), target.cdn_address);
    assert_eq!(state.fallback_cdn_address, "");
    assert_eq!(Some(state.log_server), target.log_server);
    assert_eq!(Some(state.product_name), target.product_name);
    assert!(state.patched);
    let patched_len = fs::metadata(client.data_path()).unwrap().len() as usize;
    assert!(
        patched_len < original.len() + 512 * 1024,
        "only the touched blocks grow: {patched_len}"
    );

    assert_eq!(client.restore().unwrap(), Restored::Restored);
    assert_eq!(
        fs::read(client.data_path()).unwrap(),
        original,
        "byte for byte"
    );
}

/// The real client's `global-metadata.dat`, named by `OVERFIELD_METADATA` (only read).
fn real_metadata() -> Option<Vec<u8>> {
    let Some(path) = std::env::var_os("OVERFIELD_METADATA") else {
        eprintln!("OVERFIELD_METADATA is not set: skipped");
        return None;
    };
    Some(fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.to_string_lossy())))
}

#[test]
fn the_real_metadata_holds_each_address_the_launcher_changes_once() {
    let Some(bytes) = real_metadata() else {
        return;
    };
    let metadata = Metadata::parse(&bytes).unwrap();
    for official in [OFFICIAL_SDK_URL, OFFICIAL_FORCE_UPDATE_URL]
        .into_iter()
        .chain(APPSFLYER_URLS)
    {
        assert_eq!(metadata.find(official).len(), 1, "{official}");
    }
}

fn int(bytes: &[u8], at: usize) -> usize {
    i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

/// Every section the header names, as (field, bytes), the game's way: from the header alone.
fn sections(bytes: &[u8]) -> Vec<(usize, Vec<u8>)> {
    let header_end = int(bytes, 8);
    (8..header_end)
        .step_by(8)
        .map(|field| {
            let (offset, size) = (int(bytes, field), int(bytes, field + 4));
            (field, bytes[offset..offset + size].to_vec())
        })
        .collect()
}

#[test]
fn the_real_metadata_set_up_for_a_server_reads_the_same_everywhere_else() {
    let Some(bytes) = real_metadata() else {
        return;
    };
    let before = Metadata::parse(&bytes).unwrap();
    let index = |official: &str| before.find(official)[0].index;
    for host in [
        "203.0.113.10:18881",
        "a-rather-long-host-name.bugfield.example.net:18881",
    ] {
        let (sdk, force) = (
            format!("http://{host}"),
            format!("http://{host}{FORCE_UPDATE_PATH}"),
        );
        let mut changes = vec![
            (index(OFFICIAL_SDK_URL), sdk.as_str()),
            (index(OFFICIAL_FORCE_UPDATE_URL), force.as_str()),
        ];
        changes.extend(APPSFLYER_URLS.iter().map(|url| (index(url), NOWHERE)));
        let changed = rewrite(&bytes, &changes).unwrap();
        let after = Metadata::parse(&changed).unwrap();
        assert_eq!(before.len(), after.len());
        for (i, text) in &changes {
            assert_eq!(
                common::literal_as_game_reads(&changed, *i).as_deref(),
                Some(*text)
            );
        }
        let changed_ones: Vec<usize> = changes.iter().map(|(i, _)| *i).collect();
        let differ: Vec<usize> = (0..before.len())
            .filter(|&i| before.value(i) != after.value(i))
            .collect();
        let mut expected = changed_ones.clone();
        expected.sort();
        assert_eq!(differ, expected, "{host}: only the changed literals");
        // Every other section reads byte for byte as before, wherever it now starts.
        let (old, new) = (sections(&bytes), sections(&changed));
        assert_eq!(old.len(), new.len());
        for ((field, was), (_, now)) in old.iter().zip(&new) {
            if *field != 16 && *field != 8 {
                assert!(was == now, "{host}: section at header field {field:#x}");
            }
        }
        assert_eq!(
            changed.len() - bytes.len(),
            int(&changed, 20) - int(&bytes, 20),
            "{host}: the file grew by what the literal data grew"
        );
    }
}
