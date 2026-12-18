use launcher_core::{Address, AddressError};
use launcher_model::servers::{
    Added, CustomServer, DEFAULT_KIT, KIT_FILE, ListError, Server, ServerList, ServerLogin,
};

const KIT: &str = r#"
[[server]]
name = "Bugfield"
region = "Singapore"
address = "global.example.net:18881"

[[server]]
name = "  Friends server  "
region = "Jakarta"
address = "Friends.Example.net"
"#;

fn kit() -> Vec<Server> {
    ServerList::parse_kit(KIT).unwrap()
}

fn address(text: &str) -> Address {
    text.parse().unwrap()
}

fn entry(name: &str, region: &str, address: &str, extra: &str) -> String {
    format!(
        "[[server]]\nname = \"{name}\"\nregion = \"{region}\"\naddress = \"{address}\"\n{extra}\n"
    )
}

/// A server the player added with the Bugfield login, as the settings keep it.
fn saved(address: &str) -> CustomServer {
    CustomServer {
        address: address.into(),
        login: ServerLogin::Bugfield,
    }
}

fn kit_error(text: &str) -> ListError {
    ServerList::parse_kit(text).expect_err(text)
}

#[test]
fn reads_the_kit_list() {
    let servers = kit();
    assert_eq!(
        servers[0],
        Server {
            name: "Bugfield".into(),
            region: "Singapore".into(),
            address: address("global.example.net:18881"),
            custom: false,
            login: ServerLogin::Bugfield,
        }
    );
    // Names are trimmed; addresses take the default port and lower case.
    assert_eq!(servers[1].name, "Friends server");
    assert_eq!(servers[1].address, address("friends.example.net:18881"));
}

#[test]
fn an_empty_kit_lists_nothing() {
    assert!(ServerList::parse_kit("").unwrap().is_empty());
}

/// Bugfield's own server, as the default list names it.
fn bugfield_default() -> Server {
    Server {
        name: "Bugfield".into(),
        region: "Global".into(),
        address: address("play.bugfield.org:18881"),
        custom: false,
        login: ServerLogin::Bugfield,
    }
}

#[test]
fn the_default_list_is_bugfields_own_server() {
    assert_eq!(
        ServerList::parse_kit(DEFAULT_KIT).unwrap(),
        [bugfield_default()]
    );
}

#[test]
fn a_kit_without_a_server_list_lists_the_default() {
    let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
    assert_eq!(
        ServerList::from_kit_file(Err(missing)),
        (vec![bugfield_default()], None)
    );
}

#[test]
fn a_kits_own_list_replaces_the_default_even_an_empty_one() {
    assert_eq!(ServerList::from_kit_file(Ok(KIT.into())), (kit(), None));
    assert_eq!(ServerList::from_kit_file(Ok(String::new())), (vec![], None));
    assert_eq!(
        ServerList::from_kit_file(Ok("# no servers yet\n".into())),
        (vec![], None)
    );
}

#[test]
fn a_list_that_does_not_read_gives_no_servers_and_says_why() {
    let (servers, why) = ServerList::from_kit_file(Ok("[[server]]\nname = 1\n".into()));
    assert!(servers.is_empty());
    assert!(why.unwrap().starts_with("servers.toml: "));
    let (servers, why) = ServerList::from_kit_file(Ok(entry("A", "R", "a b", "")));
    assert!(servers.is_empty(), "not the default either");
    assert!(why.unwrap().starts_with("server 1: "));
    let unreadable = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let (servers, why) = ServerList::from_kit_file(Err(unreadable));
    assert!(
        servers.is_empty(),
        "a file that is there but unreadable is not a missing one"
    );
    assert!(why.unwrap().starts_with(&format!("{KIT_FILE}: ")));
}

#[test]
fn the_players_copy_of_the_default_address_is_not_listed_twice() {
    let list = ServerList::new(
        ServerList::parse_kit(DEFAULT_KIT).unwrap(),
        &[saved("play.bugfield.org"), saved("127.0.0.1:18881")],
    );
    assert_eq!(list.servers().len(), 2);
    assert_eq!(list.servers()[0], bugfield_default());
    assert!(list.servers()[1].custom);
}

#[test]
fn a_kit_that_is_not_toml_or_has_unknown_fields_is_refused() {
    assert!(matches!(kit_error("[[server]"), ListError::Parse(_)));
    for extra in ["ping = true", "discord = \"https://discord.gg/x\""] {
        assert!(
            matches!(
                kit_error(&entry("A", "B", "a.example", extra)),
                ListError::Parse(_)
            ),
            "{extra}"
        );
    }
    assert!(matches!(
        kit_error("[[server]]\nname = \"A\"\nregion = \"B\""),
        ListError::Parse(_)
    ));
    assert!(matches!(
        kit_error("[[servers]]\nname = \"A\""),
        ListError::Parse(_)
    ));
}

#[test]
fn every_wrong_entry_is_refused_with_its_number() {
    let good = entry("Good", "Here", "good.example", "");
    let cases = [
        (entry("", "Here", "a.example", ""), "name"),
        (entry("   ", "Here", "a.example", ""), "name"),
        (entry(&"n".repeat(41), "Here", "a.example", ""), "name"),
        (entry("A", "", "a.example", ""), "region"),
        (entry("A", &"r".repeat(25), "a.example", ""), "region"),
        (entry("A", "Here", "bad host", ""), "host"),
        (entry("A", "Here", "a.example:0", ""), "port"),
    ];
    for (bad, word) in cases {
        match kit_error(&format!("{good}{bad}")) {
            ListError::Server { index, reason } => {
                assert_eq!(index, 2, "{bad}");
                assert!(reason.contains(word), "{bad}: {reason}");
            }
            other => panic!("{bad}: {other:?}"),
        }
    }
}

#[test]
fn limits_are_inclusive() {
    let text = entry(&"n".repeat(40), &"r".repeat(24), "a.example", "");
    assert_eq!(ServerList::parse_kit(&text).unwrap().len(), 1);
}

#[test]
fn the_same_address_twice_is_refused_even_written_differently() {
    let text = entry("A", "Here", "a.example", "") + &entry("B", "There", "A.EXAMPLE:18881", "");
    match kit_error(&text) {
        ListError::Server { index, reason } => {
            assert_eq!(index, 2);
            assert!(reason.contains("twice"), "{reason}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_players_addresses_follow_the_kit_in_order() {
    let list = ServerList::new(kit(), &[saved("b.example:1"), saved("a.example:2")]);
    let names: Vec<_> = list.servers().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        ["Bugfield", "Friends server", "b.example:1", "a.example:2"]
    );
    let added = &list.servers()[2];
    assert_eq!(added.region, "", "its region is a message, not data");
    assert!(added.custom);
}

#[test]
fn saved_addresses_that_no_longer_read_or_repeat_are_left_out() {
    let list = ServerList::new(
        kit(),
        &[
            saved("not an address"),
            saved("global.example.net"),
            saved("c.example"),
            saved("C.example:18881"),
            saved(""),
        ],
    );
    assert_eq!(list.servers().len(), 3);
    assert_eq!(list.custom_servers(), [saved("c.example:18881")]);
}

#[test]
fn adding_a_new_address_appends_it() {
    let mut list = ServerList::new(kit(), &[]);
    assert_eq!(
        list.add(" New.Example:7000 ", ServerLogin::Bugfield),
        Ok(Added::New(2))
    );
    assert_eq!(list.get(2).unwrap().address, address("new.example:7000"));
    assert_eq!(list.custom_servers(), [saved("new.example:7000")]);
}

#[test]
fn adding_a_listed_address_finds_it() {
    let mut list = ServerList::new(kit(), &[saved("c.example")]);
    assert_eq!(
        list.add("global.example.net:18881", ServerLogin::Bugfield),
        Ok(Added::Known(0))
    );
    assert_eq!(
        list.add("friends.example.net", ServerLogin::Bugfield),
        Ok(Added::Known(1))
    );
    assert_eq!(
        list.add("C.EXAMPLE:18881", ServerLogin::Bugfield),
        Ok(Added::Known(2))
    );
    assert_eq!(list.servers().len(), 3);
    assert_eq!(Added::Known(2).index(), 2);
    assert_eq!(Added::New(5).index(), 5);
}

#[test]
fn adding_a_wrong_address_changes_nothing() {
    let mut list = ServerList::new(kit(), &[]);
    let before = list.clone();
    assert_eq!(
        list.add("", ServerLogin::Bugfield),
        Err(AddressError::Empty)
    );
    assert!(matches!(
        list.add("bad host", ServerLogin::Bugfield),
        Err(AddressError::BadHost(_))
    ));
    assert!(matches!(
        list.add("a.example:99999", ServerLogin::Bugfield),
        Err(AddressError::BadPort(_))
    ));
    assert_eq!(list, before);
}

#[test]
fn finds_and_gets_by_address_and_place() {
    let list = ServerList::new(kit(), &[]);
    assert_eq!(list.find(&address("friends.example.net")), Some(1));
    assert_eq!(list.find(&address("other.example")), None);
    assert!(list.get(1).is_some());
    assert!(list.get(2).is_none());
}

#[test]
fn only_the_players_addresses_are_saved() {
    let list = ServerList::new(kit(), &[]);
    assert!(list.custom_servers().is_empty());
}

// How players log in on each server.

#[test]
fn the_kit_may_give_a_server_the_games_own_login() {
    let text = entry("Bugfield", "Global", "a.example", "")
        + &entry("Other", "Global", "b.example", "login = \"game\"")
        + &entry("Named", "Global", "c.example", "login = \"bugfield\"");
    let logins: Vec<_> = ServerList::parse_kit(&text)
        .unwrap()
        .iter()
        .map(|s| s.login)
        .collect();
    assert_eq!(
        logins,
        [
            ServerLogin::Bugfield,
            ServerLogin::Game,
            ServerLogin::Bugfield
        ],
        "the Bugfield login unless the kit says otherwise"
    );
    for wrong in ["login = \"steam\"", "login = \"Game\"", "login = 1"] {
        assert!(
            matches!(
                kit_error(&entry("Bad", "Global", "a.example", wrong)),
                ListError::Parse(_)
            ),
            "{wrong}"
        );
    }
}

#[test]
fn an_added_server_keeps_the_login_it_was_added_with() {
    let mut list = ServerList::new(kit(), &[]);
    assert_eq!(
        list.add("game.example", ServerLogin::Game),
        Ok(Added::New(2))
    );
    assert_eq!(
        list.add("bf.example", ServerLogin::Bugfield),
        Ok(Added::New(3))
    );
    assert_eq!(list.get(2).unwrap().login, ServerLogin::Game);
    assert_eq!(list.get(3).unwrap().login, ServerLogin::Bugfield);
    assert_eq!(
        list.custom_servers(),
        [
            CustomServer {
                address: "game.example:18881".into(),
                login: ServerLogin::Game,
            },
            saved("bf.example:18881"),
        ],
        "saved with their logins"
    );
    // A listed server keeps its own, whatever the second add says.
    assert_eq!(
        list.add("game.example", ServerLogin::Bugfield),
        Ok(Added::Known(2))
    );
    assert_eq!(list.get(2).unwrap().login, ServerLogin::Game);
    assert_eq!(
        list.add("global.example.net", ServerLogin::Game),
        Ok(Added::Known(0))
    );
    assert_eq!(list.get(0).unwrap().login, ServerLogin::Bugfield);
}

#[test]
fn saved_servers_come_back_with_their_logins() {
    let saved_game = CustomServer {
        address: "g.example:1".into(),
        login: ServerLogin::Game,
    };
    let list = ServerList::new(kit(), &[saved("b.example:1"), saved_game.clone()]);
    assert_eq!(list.get(2).unwrap().login, ServerLogin::Bugfield);
    assert_eq!(list.get(3).unwrap().login, ServerLogin::Game);
    assert_eq!(list.custom_servers(), [saved("b.example:1"), saved_game]);
}

#[test]
fn a_typed_address_reads_or_says_why_not() {
    assert_eq!(
        ServerList::read_address(" New.Example:7000 "),
        Ok(address("new.example:7000"))
    );
    assert_eq!(ServerList::read_address(""), Err(AddressError::Empty));
    let long = format!("{}.example", "a".repeat(40));
    assert!(matches!(
        ServerList::read_address(&long),
        Err(AddressError::TooLong(_))
    ));
}

#[test]
fn only_the_players_servers_can_be_removed() {
    let mut list = ServerList::new(kit(), &[saved("a.example:1"), saved("b.example:2")]);
    assert_eq!(list.remove(0), None, "a kit server stays");
    assert_eq!(list.remove(1), None);
    assert_eq!(list.remove(4), None, "outside the list");
    let gone = list.remove(2).unwrap();
    assert_eq!(gone.address, address("a.example:1"));
    assert!(gone.custom);
    assert_eq!(list.servers().len(), 3);
    assert_eq!(list.custom_servers(), [saved("b.example:2")]);
    assert_eq!(list.find(&address("a.example:1")), None);
    assert_eq!(
        list.find(&address("b.example:2")),
        Some(2),
        "the ones after move up"
    );
}
