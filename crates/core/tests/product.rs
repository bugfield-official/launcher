//! The game's product name (window title, data folder, settings key): renamed in place, its
//! object shrinking in the same slot, everything else left as it was; refusals that write
//! nothing; restoring the shipped name.

mod common;

use std::fs;
use std::path::Path;

use common::{
    CONFIG_PATH_ID, PLAYER_SETTINGS, Raw, SHIPPED_COMPANY, SHIPPED_PRODUCT, bundle_named, game,
    game_with, listing, official, player_settings, unity_string,
};
use launcher_core::{Client, Error, PRODUCT_NAME, Pointed, Restored, Target};
use unity::{Bundle, SerializedFile};

const DATA: &str = "launcher_Data/data.unity3d";
const PLAY: &str = "http://play.bugfield.example:18881";

fn named(product: Option<&str>) -> Target {
    Target {
        login_server: PLAY.into(),
        cdn_address: None,
        log_server: None,
        product_name: product.map(str::to_owned),
    }
}

/// `globalgamemanagers` of the data file: its object table and bytes.
fn managers(root: &Path) -> (SerializedFile, Vec<u8>) {
    let bundle = Bundle::parse(fs::read(root.join(DATA)).unwrap()).unwrap();
    let node = bundle.node("globalgamemanagers").unwrap().clone();
    let bytes = bundle.read_node(&node, 0, node.size as usize).unwrap();
    (SerializedFile::parse(&bytes).unwrap(), bytes)
}

fn object(table: &SerializedFile, bytes: &[u8], path_id: i64) -> Vec<u8> {
    let o = table.object(path_id).unwrap();
    bytes[o.offset as usize..o.offset as usize + o.size as usize].to_vec()
}

#[test]
fn the_game_is_renamed_in_place() {
    let (root, original) = game("rename", &official());
    let (table, before) = managers(&root);
    let shipped = object(&table, &before, 1);
    let client = Client::open(&root).unwrap();
    assert_eq!(
        client.point_at(&named(Some(PRODUCT_NAME))).unwrap(),
        Pointed::Changed
    );
    assert_eq!(client.state().unwrap().product_name, PRODUCT_NAME);

    // The bundle's files keep their places and lengths (its touched blocks are stored
    // uncompressed, so the bundle file itself grows).
    let nodes = |bytes: Vec<u8>| Bundle::parse(bytes).unwrap().nodes().to_vec();
    assert_eq!(
        nodes(fs::read(root.join(DATA)).unwrap()),
        nodes(original.clone())
    );
    let (table_now, after) = managers(&root);
    assert_eq!(after.len(), before.len());
    // The object: the names, then the rest as shipped, 4 bytes shorter ("Bugfield" pads to 8,
    // "OverField" to 12); its old slot ends in zeros.
    let renamed = object(&table_now, &after, 1);
    let mut want = shipped[..36].to_vec();
    want.extend(unity_string(SHIPPED_COMPANY));
    want.extend(unity_string(PRODUCT_NAME));
    want.extend_from_slice(&shipped[36 + 12 + 16..]);
    assert_eq!(renamed, want);
    let slot = table.object(1).unwrap();
    let end = slot.offset as usize + slot.size as usize;
    assert_eq!(&after[end - 4..end], &[0; 4]);
    // Every other object is where it was, as it was.
    for o in table.objects.iter().filter(|o| o.path_id != 1) {
        assert_eq!(table_now.object(o.path_id), Some(o));
        assert_eq!(
            object(&table_now, &after, o.path_id),
            object(&table, &before, o.path_id)
        );
    }
    assert_eq!(
        table_now.object(1).map(|o| (o.offset, o.size, o.class_id)),
        Some((slot.offset, slot.size - 4, PLAYER_SETTINGS))
    );

    assert_eq!(client.restore().unwrap(), Restored::Restored);
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
    assert_eq!(client.state().unwrap().product_name, SHIPPED_PRODUCT);
}

#[test]
fn a_game_already_so_named_is_not_written() {
    let (root, _) = game("already-named", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&named(Some(PRODUCT_NAME))).unwrap();
    let once = fs::read(root.join(DATA)).unwrap();
    assert_eq!(
        client.point_at(&named(Some(PRODUCT_NAME))).unwrap(),
        Pointed::Unchanged
    );
    assert_eq!(fs::read(root.join(DATA)).unwrap(), once);
}

#[test]
fn no_name_given_keeps_the_shipped_one() {
    let (root, _) = game("keeps-name", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&named(None)).unwrap();
    assert_eq!(client.state().unwrap().product_name, SHIPPED_PRODUCT);
}

/// The name may take the shipped one's room exactly (16 bytes with its length and padding: up
/// to 12 bytes of UTF-8), not one byte more; a longer one writes nothing.
#[test]
fn a_name_fits_the_shipped_ones_room_and_no_more() {
    for (i, (name, fits)) in [
        ("BugfieldGame", true),
        ("BugfieldGames", false),
        ("", true),
        ("Ünïcödé!", true),
        ("Ünïcödé!!", false),
    ]
    .into_iter()
    .enumerate()
    {
        let (root, original) = game(&format!("room-{i}"), &official());
        let client = Client::open(&root).unwrap();
        let result = client.point_at(&named(Some(name)));
        if fits {
            result.unwrap_or_else(|e| panic!("{name:?}: {e}"));
            assert_eq!(client.state().unwrap().product_name, name);
        } else {
            assert!(
                matches!(result, Err(Error::ProductNameTooLong { room: 16, .. })),
                "{name:?}: {result:?}"
            );
            assert_eq!(fs::read(root.join(DATA)).unwrap(), original, "{name:?}");
            assert_eq!(listing(&root).len(), 4, "{name:?}: no records");
        }
    }
}

/// Switching servers keeps the name, and the first original.
#[test]
fn another_server_keeps_the_name_and_the_first_original() {
    let (root, original) = game("switch-named", &official());
    let client = Client::open(&root).unwrap();
    client.point_at(&named(Some(PRODUCT_NAME))).unwrap();
    let mut other = named(Some(PRODUCT_NAME));
    other.login_server = "http://10.0.0.5:7000".into();
    client.point_at(&other).unwrap();
    let state = client.state().unwrap();
    assert_eq!(
        (state.login_server.as_str(), state.product_name.as_str()),
        ("http://10.0.0.5:7000", PRODUCT_NAME)
    );
    client.restore().unwrap();
    assert_eq!(fs::read(root.join(DATA)).unwrap(), original);
}

/// A game whose PlayerSettings does not read as expected is left alone: no company name, the
/// company name twice, or a name that runs past the object.
#[test]
fn unexpected_player_settings_write_nothing() {
    let config = Raw::config(&official());
    let mut twice = player_settings(SHIPPED_COMPANY, SHIPPED_PRODUCT);
    twice.extend(unity_string(SHIPPED_COMPANY));
    let mut runs_past = vec![0; 36];
    runs_past.extend(unity_string(SHIPPED_COMPANY));
    runs_past.extend_from_slice(&100u32.to_le_bytes());
    runs_past.extend_from_slice(b"short");
    for (i, settings) in [
        player_settings("Elsewhere", SHIPPED_PRODUCT),
        twice,
        runs_past,
    ]
    .into_iter()
    .enumerate()
    {
        let (root, original) = game_with(
            &format!("odd-settings-{i}"),
            bundle_named(&[(CONFIG_PATH_ID, config.clone())], &settings),
        );
        let client = Client::open(&root).unwrap();
        let result = client.point_at(&named(Some(PRODUCT_NAME)));
        assert!(
            matches!(result, Err(Error::ProductName(_))),
            "{i}: {result:?}"
        );
        assert!(matches!(client.state(), Err(Error::ProductName(_))), "{i}");
        assert_eq!(fs::read(root.join(DATA)).unwrap(), original, "{i}");
    }
}
