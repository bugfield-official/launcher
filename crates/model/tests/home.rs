use launcher_core::{Address, LONGEST_ADDRESS};
use launcher_model::account::{Login, Logins};
use launcher_model::events::EventBanner;
use launcher_model::home::{
    AddServer, ContentState, Home, InstallState, Menu, News, Phase, Slide, StartAction,
};
use launcher_model::i18n::Catalog;
use launcher_model::msg;
use launcher_model::news::Notice;
use launcher_model::servers::{CustomServer, Server, ServerList, ServerLogin};
use launcher_model::speed::Pulse;
use launcher_model::status::Status;
use launcher_model::update::Readiness;

fn server(name: &str, address: &str) -> Server {
    Server {
        name: name.into(),
        region: "Singapore".into(),
        address: address.parse().unwrap(),
        custom: false,
        login: ServerLogin::Bugfield,
    }
}

fn list() -> ServerList {
    ServerList::new(
        vec![
            server("Global", "global.example:18881"),
            server("Friends", "friends.example:18881"),
        ],
        &[],
    )
}

fn home() -> Home {
    Home::new(list(), None, true, logged_in())
}

fn english(text: &launcher_model::i18n::Text) -> String {
    Catalog::english().format(text)
}

fn login(name: &str) -> Login {
    Login {
        uid: "1000002".into(),
        name: name.into(),
        device: format!("device of {name}"),
    }
}

/// Logged in on both listed servers.
fn logged_in() -> Logins {
    let mut logins = Logins::default();
    logins.set(&address("global.example"), login("kai"));
    logins.set(&address("friends.example"), login("ren"));
    logins
}

#[test]
fn without_a_login_the_button_asks_for_one() {
    let mut h = Home::new(list(), None, true, Logins::default());
    assert_eq!(h.start_action(), StartAction::LogIn);
    assert_eq!(h.start_label(), msg::start_log_in());
    assert_eq!(h.begin_start(), None);
    assert_eq!(h.phase(), &Phase::Idle);
    // The game folder comes first.
    h.set_has_game_folder(false);
    assert!(matches!(h.start_action(), StartAction::Install(_)));
    // An offline server does nothing, logged in or not.
    h.set_has_game_folder(true);
    h.set_status(&address("global.example"), Status::Down);
    assert_eq!(h.start_action(), StartAction::Nothing);
}

#[test]
fn each_server_has_its_own_login() {
    let mut h = Home::new(list(), None, true, Logins::default());
    h.logged_in(&address("friends.example"), login("ren"));
    assert_eq!(h.login(), None, "logged in elsewhere");
    assert_eq!(h.start_action(), StartAction::LogIn);
    h.pick(1);
    assert_eq!(h.login(), Some(&login("ren")));
    assert_eq!(
        h.start_action(),
        StartAction::Start(address("friends.example"))
    );
    assert_eq!(
        h.logins().get(&address("friends.example")),
        Some(&login("ren"))
    );
}

#[test]
fn starting_plays_with_the_chosen_servers_login() {
    let mut h = home();
    assert_eq!(
        h.begin_start(),
        Some((address("global.example"), Some(login("kai"))))
    );
}

#[test]
fn logging_in_clears_the_last_message() {
    let mut h = Home::new(list(), None, true, Logins::default());
    h.set_message(Some(msg::account_logged_out()));
    h.logged_in(&address("friends.example"), login("ren"));
    assert_eq!(
        h.status_line(),
        Some(msg::account_logged_out()),
        "another server"
    );
    h.logged_in(&address("global.example"), login("kai"));
    assert_eq!(h.status_line(), None);
}

#[test]
fn logging_out_forgets_only_the_chosen_servers_login() {
    let mut h = home();
    h.toggle_menu(Menu::Options);
    assert_eq!(h.log_out(), Some(login("kai")));
    assert_eq!(h.menu(), None);
    assert_eq!(h.login(), None);
    assert_eq!(h.log_out(), None, "nothing left to log out");
    assert_eq!(
        h.logins().get(&address("friends.example")),
        Some(&login("ren"))
    );
    let mut none = Home::new(ServerList::default(), None, true, logged_in());
    assert_eq!(none.log_out(), None, "no server chosen");
}

#[test]
fn a_refused_login_is_forgotten_and_the_start_asks_for_a_new_one() {
    let mut h = preparing();
    h.login_refused(&address("global.example"));
    assert_eq!(h.phase(), &Phase::Failed(msg::account_logged_out()));
    assert_eq!(h.status_line(), Some(msg::account_logged_out()));
    assert_eq!(h.login(), None);
    assert_eq!(h.start_action(), StartAction::LogIn);
}

/// A login the server no longer knows, found when the launcher asked: forgotten, and the
/// player told to log in again; the start is not touched.
#[test]
fn a_gone_login_on_the_chosen_server_is_forgotten_and_the_player_told() {
    let mut h = home();
    h.toggle_menu(Menu::Account);
    assert!(h.login_gone(&address("global.example"), "device of kai"));
    assert_eq!(h.login(), None);
    assert_eq!(h.start_action(), StartAction::LogIn);
    assert_eq!(h.status_line(), Some(msg::account_logged_out()));
    assert_eq!(h.phase(), &Phase::Idle);
    assert_eq!(h.menu(), None, "the account menu has nothing left to show");
    assert_eq!(
        h.logins().get(&address("friends.example")),
        Some(&login("ren")),
        "other servers keep theirs"
    );
    assert!(
        !h.login_gone(&address("global.example"), "device of kai"),
        "already gone"
    );
}

/// The account that becomes current keeps the menu open; a login that is not the current
/// one, or on a server not chosen, goes without a word.
#[test]
fn a_gone_login_elsewhere_goes_quietly() {
    let mut h = home();
    let global = address("global.example");
    let mio = Login {
        uid: "1000003".into(),
        name: "mio".into(),
        device: "device of mio".into(),
    };
    h.logged_in(&global, mio.clone());
    h.toggle_menu(Menu::Account);

    assert!(
        h.login_gone(&global, "device of kai"),
        "not the current one"
    );
    assert_eq!(h.login(), Some(&mio));
    assert_eq!(h.status_line(), None);
    assert_eq!(h.menu(), Some(Menu::Account));

    assert!(h.login_gone(&address("friends.example"), "device of ren"));
    assert_eq!(h.logins().get(&address("friends.example")), None);
    assert_eq!(h.status_line(), None, "not the chosen server");

    assert!(h.login_gone(&global, "device of mio"));
    assert_eq!(h.status_line(), Some(msg::account_logged_out()));
    assert!(!h.login_gone(&global, "device of nobody"));
}

fn mio() -> Login {
    Login {
        uid: "1000003".into(),
        name: "mio".into(),
        device: "device of mio".into(),
    }
}

/// `who`'s login after changing the password: the same account, a new device.
fn renewed(who: &str) -> Login {
    Login {
        device: format!("new device of {who}"),
        ..login(who)
    }
}

/// A changed password's new login takes the old one's place (no second entry for the
/// account), the other accounts and servers keep theirs, and the line above the start button
/// says so.
#[test]
fn a_changed_password_keeps_the_new_login_in_the_old_ones_place() {
    let mut h = home();
    let global = address("global.example");
    h.logged_in(&global, mio());
    assert!(h.switch_account("1000002"));
    assert_eq!(
        h.password_changed(&global, "device of kai", renewed("kai")),
        None
    );
    assert_eq!(h.login(), Some(&renewed("kai")));
    assert_eq!(
        h.accounts(),
        vec![&renewed("kai"), &mio()],
        "one entry for kai, mio still logged in"
    );
    assert_eq!(h.status_line(), Some(msg::password_changed()));
    assert_eq!(
        h.logins().get(&address("friends.example")),
        Some(&login("ren")),
        "other servers keep theirs"
    );
}

/// The player switched to another account while the change was out: the changed account keeps
/// its place behind it, and the account switched to stays current.
#[test]
fn a_changed_password_keeps_its_accounts_place() {
    let mut h = home();
    let global = address("global.example");
    h.logged_in(&global, mio());
    assert_eq!(
        h.password_changed(&global, "device of kai", renewed("kai")),
        None
    );
    assert_eq!(h.login(), Some(&mio()), "still the current one");
    assert_eq!(h.accounts(), vec![&mio(), &renewed("kai")]);
}

/// The player logged the account out while the change was out: it stays logged out, and the
/// new login is handed back to log out on the server; nothing is said.
#[test]
fn a_changed_password_of_an_account_logged_out_meanwhile_is_handed_back() {
    let mut h = home();
    let global = address("global.example");
    h.log_out();
    assert_eq!(
        h.password_changed(&global, "device of kai", renewed("kai")),
        Some(renewed("kai"))
    );
    assert_eq!(h.login(), None);
    assert_eq!(h.status_line(), None);

    // Logged out, then in again with another device: that newer login is not touched either.
    let again = Login {
        device: "kai's next device".into(),
        ..login("kai")
    };
    h.logged_in(&global, again.clone());
    assert_eq!(
        h.password_changed(&global, "device of kai", renewed("kai")),
        Some(renewed("kai"))
    );
    assert_eq!(h.login(), Some(&again));
}

/// A change that lands after the player chose another server is kept for its own server,
/// without a word on the chosen one.
#[test]
fn a_changed_password_on_a_server_not_chosen_goes_quietly() {
    let mut h = home();
    let friends = address("friends.example");
    assert_eq!(
        h.password_changed(&friends, "device of ren", renewed("ren")),
        None
    );
    assert_eq!(h.logins().get(&friends), Some(&renewed("ren")));
    assert_eq!(h.status_line(), None);
    assert_eq!(h.login(), Some(&login("kai")), "the chosen server's");
}

fn address(text: &str) -> Address {
    text.parse().unwrap()
}

fn notice(id: i64, image: bool) -> Notice {
    Notice {
        id,
        title: format!("notice {id}"),
        text: String::new(),
        image_url: image.then(|| format!("https://cdn.example/{id}.png")),
        date: None,
    }
}

fn event(id: u32) -> EventBanner {
    EventBanner {
        id,
        name: format!("event {id}"),
        picture: format!("http://global.example:18881/Notices/event-{id}.png"),
        opens: None,
        closes: None,
    }
}

/// A slide as "notice <id>" or "event <id>".
fn slide_key(s: &Slide) -> String {
    match s {
        Slide::Notice(n) => format!("notice {}", n.id),
        Slide::Event(e) => format!("event {}", e.id),
    }
}

/// The shown banner's notice id.
fn banner_notice(h: &Home) -> i64 {
    match h.banner() {
        Some(Slide::Notice(n)) => n.id,
        other => panic!("not a notice: {other:?}"),
    }
}

/// A home ready to start, with the game being prepared.
fn preparing() -> Home {
    let mut h = home();
    assert_eq!(
        h.begin_start().map(|(a, _)| a),
        Some(address("global.example"))
    );
    h
}

// Choosing a server.

#[test]
fn the_saved_server_is_chosen_again() {
    let h = Home::new(list(), Some("friends.example:18881"), true, logged_in());
    assert_eq!(h.selected_index(), Some(1));
    // Saved addresses are read as the player types them.
    let h = Home::new(list(), Some("FRIENDS.example"), true, logged_in());
    assert_eq!(h.selected_index(), Some(1));
}

#[test]
fn otherwise_the_first_server_is_chosen() {
    for saved in [None, Some("gone.example:1"), Some("not an address")] {
        assert_eq!(
            Home::new(list(), saved, true, logged_in()).selected_index(),
            Some(0),
            "{saved:?}"
        );
    }
}

#[test]
fn an_empty_list_chooses_nothing_and_cannot_start() {
    let mut h = Home::new(ServerList::default(), Some("a.example"), true, logged_in());
    assert_eq!(h.selected_index(), None);
    assert!(h.selected().is_none());
    assert_eq!(h.start_action(), StartAction::Nothing);
    assert_eq!(h.start_label(), msg::start_choose_server());
    assert_eq!(h.begin_start().map(|(a, _)| a), None);
    assert_eq!(h.status_line(), None);
}

#[test]
fn picking_another_server_returns_it_and_resets_its_screen() {
    let mut h = home();
    h.set_news(
        &address("global.example"),
        Ok(vec![notice(1, true), notice(2, true)]),
    );
    h.next_banner();
    h.open_notice(0);
    h.set_message(Some(msg::restore_done()));
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.pick(1), Some(address("friends.example")));
    assert_eq!(h.selected_index(), Some(1));
    assert_eq!(h.menu(), None);
    assert_eq!(h.news(), &News::Loading);
    assert_eq!(h.banner_index(), 0);
    assert!(h.reading().is_none());
    assert_eq!(h.status_line(), None);
}

#[test]
fn picking_the_chosen_server_only_closes_the_menu() {
    let mut h = home();
    h.set_news(&address("global.example"), Ok(vec![notice(1, false)]));
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.pick(0), None);
    assert_eq!(h.menu(), None);
    assert_eq!(h.notices().len(), 1);
}

#[test]
fn picking_outside_the_list_does_nothing() {
    let mut h = home();
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.pick(2), None);
    assert_eq!(h.selected_index(), Some(0));
    assert_eq!(h.menu(), Some(Menu::Servers));
}

#[test]
fn the_server_cannot_change_while_the_game_starts() {
    let mut h = preparing();
    assert_eq!(h.pick(1), None);
    h.set_address_text("new.example");
    assert_eq!(h.add_server(), AddServer::Done(None));
    assert_eq!(h.servers().servers().len(), 2);
    h.prepared(Ok(()));
    assert_eq!(h.pick(1), None);
    assert_eq!(h.selected_index(), Some(0));
}

#[test]
fn picking_after_a_failure_clears_it() {
    let mut h = preparing();
    h.prepared(Err(msg::error_no_runner()));
    assert_eq!(h.pick(1), Some(address("friends.example")));
    assert_eq!(h.phase(), &Phase::Idle);
}

#[test]
fn details_say_when_a_server_is_offline() {
    let mut h = home();
    let global = h.servers().servers()[0].clone();
    assert_eq!(h.status(&global.address), Status::Unknown);
    assert_eq!(h.detail(&global), msg::plain("Singapore"));
    h.set_status(&global.address, Status::Up);
    assert_eq!(h.detail(&global), msg::plain("Singapore"));
    h.set_status(&global.address, Status::Down);
    assert_eq!(h.status(&global.address), Status::Down);
    assert_eq!(h.detail(&global), msg::region_offline("Singapore"));
    // Statuses are kept per server.
    let friends = h.servers().servers()[1].clone();
    assert_eq!(h.status(&friends.address), Status::Unknown);
}

#[test]
fn details_say_where_the_game_logs_in_itself() {
    let mut h = Home::new(game_login_list(), None, true, Logins::default());
    h.set_use_bugfield_login(false);
    h.set_address_text("other.example");
    assert!(matches!(h.add_server(), AddServer::Done(Some(_))));
    let servers = h.servers().servers().to_vec();
    let (global, friends, custom) = (&servers[0], &servers[1], &servers[2]);
    assert_eq!(custom.login, ServerLogin::Game);
    for (server, shown, offline) in [
        (
            global,
            msg::region_game_login("Singapore"),
            msg::region_offline("Singapore"),
        ),
        (
            custom,
            msg::custom_region_game_login(),
            msg::custom_region_offline(),
        ),
    ] {
        let a = &server.address;
        assert_eq!(h.detail(server), shown, "before its status is known");
        h.set_status(a, Status::Up);
        assert_eq!(h.detail(server), shown);
        h.set_status(a, Status::Down);
        assert_eq!(h.detail(server), offline, "offline says more");
    }
    assert_eq!(
        h.detail(friends),
        msg::plain("Singapore"),
        "the Bugfield login says nothing"
    );
    assert_eq!(
        english(&msg::region_game_login("Singapore")),
        "Singapore · Game login"
    );
    assert_eq!(
        english(&msg::custom_region_game_login()),
        "Custom · Game login"
    );
}

// The Bugfield login or the game's own.

/// "Global" with the game's own login (as a kit may list it), "Friends" with the Bugfield
/// login.
fn game_login_list() -> ServerList {
    let mut global = server("Global", "global.example:18881");
    global.login = ServerLogin::Game;
    ServerList::new(
        vec![global, server("Friends", "friends.example:18881")],
        &[],
    )
}

#[test]
fn where_the_game_logs_in_itself_it_starts_without_a_launcher_login() {
    let mut h = Home::new(game_login_list(), None, true, Logins::default());
    let global = address("global.example");
    assert!(!h.takes_accounts());
    assert_eq!(h.start_action(), StartAction::Start(global.clone()));
    assert_eq!(h.start_label(), msg::start_game());
    assert_eq!(h.begin_start(), Some((global, None)));
    assert_eq!(h.phase(), &Phase::Preparing);
    // The Bugfield login server beside it still asks for one.
    let mut h = Home::new(game_login_list(), None, true, Logins::default());
    h.pick(1);
    assert!(h.takes_accounts());
    assert_eq!(h.start_action(), StartAction::LogIn);
}

#[test]
fn a_login_kept_for_a_game_login_server_is_not_played_with() {
    let mut h = Home::new(game_login_list(), None, true, logged_in());
    assert_eq!(h.begin_start(), Some((address("global.example"), None)));
    let mut h = Home::new(game_login_list(), None, true, logged_in());
    h.pick(1);
    assert_eq!(
        h.begin_start(),
        Some((address("friends.example"), Some(login("ren"))))
    );
}

#[test]
fn without_a_server_nothing_takes_accounts() {
    let h = Home::new(ServerList::default(), None, true, Logins::default());
    assert!(!h.takes_accounts());
    assert_eq!(h.start_action(), StartAction::Nothing);
}

// Adding a server by address: "Use Bugfield Login System".

#[test]
fn use_bugfield_login_is_ticked_until_the_player_unticks_it() {
    let mut h = home();
    assert!(h.use_bugfield_login());
    h.add_server();
    assert!(h.address_error().is_some());
    h.set_use_bugfield_login(false);
    assert!(!h.use_bugfield_login());
    assert_eq!(
        h.address_error(),
        None,
        "changing it clears the last refusal"
    );
    h.set_use_bugfield_login(true);
    assert!(h.use_bugfield_login());
}

#[test]
fn unticked_a_server_is_added_with_the_games_own_login_at_once() {
    let mut h = home();
    h.set_use_bugfield_login(false);
    h.set_address_text("Other.Example:7000");
    assert_eq!(
        h.add_server(),
        AddServer::Done(Some(address("other.example:7000"))),
        "no check"
    );
    assert_eq!(h.checking_address(), None);
    assert_eq!(h.selected_index(), Some(2));
    assert_eq!(h.address_text(), "");
    assert!(!h.takes_accounts());
    assert_eq!(
        h.custom_servers(),
        [CustomServer {
            address: "other.example:7000".into(),
            login: ServerLogin::Game,
        }]
    );
}

#[test]
fn ticked_a_server_is_added_once_it_supports_the_bugfield_login() {
    let mut h = home();
    h.set_address_text("bf.example");
    let bf = address("bf.example");
    assert_eq!(h.add_server(), AddServer::Check(bf.clone()));
    assert_eq!(h.checking_address(), Some(&bf));
    assert_eq!(h.servers().servers().len(), 2, "not before the answer");
    assert_eq!(h.address_text(), "bf.example", "kept while it is checked");
    // One check at a time; an answer for another address changes nothing.
    assert_eq!(h.add_server(), AddServer::Done(None));
    assert_eq!(
        h.add_checked(&address("other.example"), Ok(ServerLogin::Bugfield)),
        None
    );
    assert_eq!(h.servers().servers().len(), 2);
    assert_eq!(
        h.add_checked(&bf, Ok(ServerLogin::Bugfield)),
        Some(bf.clone())
    );
    assert_eq!(h.checking_address(), None);
    assert_eq!(h.selected_index(), Some(2));
    assert_eq!(h.address_text(), "");
    assert_eq!(h.address_error(), None);
    assert!(h.takes_accounts());
    assert_eq!(h.start_action(), StartAction::LogIn);
    assert_eq!(
        h.custom_servers(),
        [CustomServer {
            address: "bf.example:18881".into(),
            login: ServerLogin::Bugfield,
        }]
    );
    // A late second answer changes nothing.
    assert_eq!(h.add_checked(&bf, Ok(ServerLogin::Game)), None);
    assert_eq!(h.servers().servers()[2].login, ServerLogin::Bugfield);
}

#[test]
fn ticked_a_server_without_the_bugfield_login_or_no_answer_is_refused() {
    let mut h = home();
    let other = address("other.example");
    h.set_address_text("other.example");
    assert_eq!(h.add_server(), AddServer::Check(other.clone()));
    assert_eq!(h.add_checked(&other, Ok(ServerLogin::Game)), None);
    assert_eq!(
        h.address_error(),
        Some(&msg::add_server_no_bugfield_login())
    );
    assert_eq!(h.servers().servers().len(), 2, "not added");
    assert_eq!(
        h.address_text(),
        "other.example",
        "kept to untick and add again"
    );
    assert_eq!(h.checking_address(), None);
    assert_eq!(
        english(&msg::add_server_no_bugfield_login()),
        "This server does not support the Bugfield login. Untick “Use Bugfield Login System” to add \
         it with the game's own login."
    );
    // The player unticks it and adds again: in with the game's own login.
    h.set_use_bugfield_login(false);
    assert_eq!(h.add_server(), AddServer::Done(Some(other.clone())));
    assert_eq!(h.servers().servers()[2].login, ServerLogin::Game);

    // No answer: refused with why.
    let mut h = home();
    h.set_address_text("down.example");
    let down = address("down.example");
    assert_eq!(h.add_server(), AddServer::Check(down.clone()));
    let why = msg::account_unreachable("connection refused");
    assert_eq!(h.add_checked(&down, Err(why.clone())), None);
    assert_eq!(h.address_error(), Some(&why));
    assert_eq!(h.servers().servers().len(), 2);
    assert_eq!(h.checking_address(), None, "the player may try again");
    assert_eq!(h.add_server(), AddServer::Check(down));
}

#[test]
fn a_listed_server_is_chosen_without_a_check_and_keeps_its_login() {
    let mut h = Home::new(game_login_list(), None, true, Logins::default());
    h.pick(1);
    h.set_address_text("global.example");
    assert_eq!(
        h.add_server(),
        AddServer::Done(Some(address("global.example"))),
        "ticked, but already listed"
    );
    assert_eq!(h.selected().unwrap().login, ServerLogin::Game);
    assert!(h.custom_servers().is_empty());
}

// Adding a server by address.

#[test]
fn adding_an_address_chooses_it_and_clears_the_field() {
    let mut h = home();
    h.toggle_menu(Menu::Servers);
    h.set_address_text("New.Example:7000");
    let new = address("new.example:7000");
    assert_eq!(h.add_server(), AddServer::Check(new.clone()));
    assert_eq!(h.add_checked(&new, Ok(ServerLogin::Bugfield)), Some(new));
    assert_eq!(h.selected_index(), Some(2));
    assert_eq!(h.address_text(), "");
    assert_eq!(h.address_error(), None);
    assert_eq!(h.menu(), None);
    assert_eq!(
        h.custom_servers(),
        [CustomServer {
            address: "new.example:7000".into(),
            login: ServerLogin::Bugfield,
        }]
    );
}

#[test]
fn adding_a_listed_address_chooses_that_server() {
    let mut h = home();
    h.set_address_text("friends.example");
    assert_eq!(
        h.add_server(),
        AddServer::Done(Some(address("friends.example")))
    );
    assert_eq!(h.selected_index(), Some(1));
    assert!(h.custom_servers().is_empty());
    // The chosen server's own address changes nothing but the field.
    h.set_address_text("friends.example");
    assert_eq!(h.add_server(), AddServer::Done(None));
    assert_eq!(h.address_text(), "");
}

#[test]
fn a_wrong_address_shows_why_until_the_player_types() {
    let mut h = home();
    for (text, error) in [
        ("", msg::address_empty()),
        ("bad host", msg::address_bad_host("bad host")),
        ("a.example:0", msg::address_bad_port("0")),
    ] {
        h.set_address_text(text);
        assert_eq!(h.add_server(), AddServer::Done(None), "{text}");
        assert_eq!(h.address_error(), Some(&error));
        assert_eq!(h.address_text(), text);
        assert_eq!(h.servers().servers().len(), 2);
    }
    h.set_address_text("bad host!");
    assert_eq!(h.address_error(), None);
}

#[test]
fn an_address_longer_than_the_game_takes_is_refused() {
    let too_long = msg::address_too_long(LONGEST_ADDRESS);
    // Port included: 28 + ":7000" is the most, one more is refused.
    let mut h = home();
    let longest = format!("{}:7000", "a".repeat(LONGEST_ADDRESS - 5));
    h.set_address_text(&longest);
    assert_eq!(h.address_error(), None);
    assert!(matches!(h.add_server(), AddServer::Check(_)), "{longest}");
    h.add_checked(
        &h.checking_address().unwrap().clone(),
        Ok(ServerLogin::Bugfield),
    );
    let over = format!("{}:7000", "a".repeat(LONGEST_ADDRESS - 4));
    h.set_address_text(&over);
    assert_eq!(h.address_error(), Some(&too_long), "said while typing");
    assert_eq!(h.add_server(), AddServer::Done(None));
    assert_eq!(h.address_error(), Some(&too_long));
    // Without a port the game's own (18881) counts too, so the host alone may look short.
    let host = "b".repeat(LONGEST_ADDRESS - 6);
    h.set_address_text(&host);
    assert_eq!(h.address_error(), None);
    assert!(matches!(h.add_server(), AddServer::Check(_)), "{host}");
    h.add_checked(
        &h.checking_address().unwrap().clone(),
        Ok(ServerLogin::Bugfield),
    );
    let host = "c".repeat(LONGEST_ADDRESS - 5);
    h.set_address_text(&host);
    assert_eq!(h.address_error(), None, "not yet known while typing");
    assert_eq!(h.add_server(), AddServer::Done(None));
    assert_eq!(h.address_error(), Some(&too_long));
    // Shortening the text takes the warning away.
    h.set_address_text(&over);
    h.set_address_text("a.example");
    assert_eq!(h.address_error(), None);
    assert_eq!(
        Catalog::english().format(&too_long),
        "The game takes addresses of up to 33 characters, port included."
    );
}

#[test]
fn opening_or_closing_a_menu_clears_the_address_error() {
    let mut h = home();
    h.add_server();
    assert!(h.address_error().is_some());
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.address_error(), None);
    h.add_server();
    h.close_menu();
    assert_eq!(h.address_error(), None);
}

// Menus.

#[test]
fn menus_open_close_and_replace_each_other() {
    let mut h = home();
    assert_eq!(h.menu(), None);
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.menu(), Some(Menu::Servers));
    h.toggle_menu(Menu::Options);
    assert_eq!(h.menu(), Some(Menu::Options));
    h.toggle_menu(Menu::Options);
    assert_eq!(h.menu(), None);
    h.toggle_menu(Menu::Options);
    h.close_menu();
    assert_eq!(h.menu(), None);
}

#[test]
fn no_menu_opens_while_the_game_starts() {
    let mut h = preparing();
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.menu(), None);
    h.prepared(Ok(()));
    h.toggle_menu(Menu::Options);
    assert_eq!(h.menu(), None);
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), None);
}

#[test]
fn the_account_menu_opens_and_replaces_the_others_while_logged_in() {
    let mut h = home();
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), Some(Menu::Account));
    h.toggle_menu(Menu::Options);
    assert_eq!(h.menu(), Some(Menu::Options));
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), Some(Menu::Account));
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), None);
    h.toggle_menu(Menu::Account);
    h.close_menu();
    assert_eq!(h.menu(), None);
}

#[test]
fn the_account_menu_does_not_open_without_a_login() {
    let mut h = Home::new(list(), None, true, Logins::default());
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), None);
    // Another menu stays open: the click on the account bar opens the login page instead.
    h.toggle_menu(Menu::Options);
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), None);
    // A login on another server does not count for the chosen one.
    let mut logins = Logins::default();
    logins.set(&address("friends.example"), login("ren"));
    let mut h = Home::new(list(), None, true, logins);
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), None);
    h.pick(1);
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), Some(Menu::Account));
}

#[test]
fn the_account_menu_closes_when_its_login_goes() {
    // Logging out closes it, and it does not open again.
    let mut h = home();
    h.toggle_menu(Menu::Account);
    assert_eq!(h.log_out().map(|l| l.name), Some("kai".into()));
    assert_eq!(h.menu(), None);
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), None);

    // Choosing another server closes it, even one with a login of its own.
    let mut h = home();
    h.toggle_menu(Menu::Account);
    h.pick(1);
    assert_eq!(h.menu(), None);

    // A login the server refused is gone: the menu closes, opens only once logged in anew,
    // and logging in anew does not bring it back by itself.
    let mut h = home();
    h.toggle_menu(Menu::Account);
    h.login_refused(&address("global.example"));
    assert_eq!(h.menu(), None);
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), None);
    h.logged_in(&address("global.example"), login("kai"));
    assert_eq!(h.menu(), None);
    h.toggle_menu(Menu::Account);
    assert_eq!(h.menu(), Some(Menu::Account));

    // A refused login on another server leaves this one's menu open.
    let mut h = home();
    h.toggle_menu(Menu::Account);
    h.login_refused(&address("friends.example"));
    assert_eq!(h.menu(), Some(Menu::Account));
}

#[test]
fn an_option_result_shows_until_something_else_happens() {
    let mut h = home();
    h.set_message(Some(msg::restore_done()));
    assert_eq!(h.status_line(), Some(msg::restore_done()));
    h.set_message(None);
    assert_eq!(h.status_line(), None);
    h.set_message(Some(msg::restore_nothing()));
    h.begin_start();
    assert_eq!(h.status_line(), Some(msg::status_preparing("Global")));
}

// Starting the game.

#[test]
fn start_needs_a_reachable_server_and_a_game_folder() {
    let mut h = home();
    assert_eq!(
        h.start_action(),
        StartAction::Start(address("global.example"))
    );
    assert_eq!(h.start_label(), msg::start_game());
    // An unchecked server may be tried; a server known to be down may not.
    h.set_status(&address("global.example"), Status::Up);
    assert_eq!(
        h.start_action(),
        StartAction::Start(address("global.example"))
    );
    h.set_status(&address("global.example"), Status::Down);
    assert_eq!(h.start_action(), StartAction::Nothing);
    assert_eq!(h.start_label(), msg::start_server_offline());
    assert_eq!(h.begin_start().map(|(a, _)| a), None);
    assert_eq!(h.phase(), &Phase::Idle);

    let mut h = Home::new(list(), None, false, logged_in());
    assert!(matches!(h.start_action(), StartAction::Install(_)));
    assert_eq!(h.start_label(), msg::start_install());
    assert_eq!(h.begin_start().map(|(a, _)| a), None);
    h.set_has_game_folder(true);
    assert_eq!(
        h.start_action(),
        StartAction::Start(address("global.example"))
    );
}

#[test]
fn a_down_server_wins_over_a_missing_folder() {
    let mut h = Home::new(list(), None, false, logged_in());
    h.set_status(&address("global.example"), Status::Down);
    assert_eq!(h.start_action(), StartAction::Nothing);
    assert_eq!(h.start_label(), msg::start_server_offline());
}

#[test]
fn starting_runs_preparing_then_starting_then_idle() {
    let mut h = home();
    h.toggle_menu(Menu::Options);
    assert_eq!(
        h.begin_start().map(|(a, _)| a),
        Some(address("global.example"))
    );
    assert_eq!(h.phase(), &Phase::Preparing);
    assert!(h.is_busy());
    assert_eq!(h.menu(), None);
    assert_eq!(h.start_label(), msg::start_preparing());
    assert_eq!(h.start_action(), StartAction::Nothing);
    assert_eq!(h.begin_start().map(|(a, _)| a), None);

    h.prepared(Ok(()));
    assert_eq!(h.phase(), &Phase::Starting);
    assert!(h.is_busy());
    assert_eq!(h.start_label(), msg::start_starting());
    assert_eq!(h.status_line(), Some(msg::status_starting("Global")));

    h.started(Ok(()));
    assert_eq!(h.phase(), &Phase::Idle);
    assert!(!h.is_busy());
    assert_eq!(h.start_label(), msg::start_game());
    assert_eq!(h.status_line(), None);
}

#[test]
fn a_failed_step_shows_its_reason_and_the_button_tries_again() {
    let mut h = preparing();
    h.prepared(Err(msg::error_game_files("no config")));
    assert_eq!(
        h.phase(),
        &Phase::Failed(msg::error_game_files("no config"))
    );
    assert!(!h.is_busy());
    assert_eq!(h.status_line(), Some(msg::error_game_files("no config")));
    assert_eq!(h.start_label(), msg::start_game());
    assert_eq!(
        h.begin_start().map(|(a, _)| a),
        Some(address("global.example"))
    );

    h.prepared(Ok(()));
    h.started(Err(msg::error_spawn("wine", "not found")));
    assert_eq!(
        h.phase(),
        &Phase::Failed(msg::error_spawn("wine", "not found"))
    );
    assert_eq!(h.status_line(), Some(msg::error_spawn("wine", "not found")));
}

#[test]
fn results_out_of_turn_are_ignored() {
    let mut h = home();
    h.prepared(Ok(()));
    h.started(Ok(()));
    assert_eq!(h.phase(), &Phase::Idle);
    h.prepared(Err(msg::error_no_runner()));
    assert_eq!(h.phase(), &Phase::Idle);

    let mut h = preparing();
    h.started(Ok(()));
    assert_eq!(h.phase(), &Phase::Preparing);
    h.prepared(Ok(()));
    h.prepared(Err(msg::error_no_runner()));
    assert_eq!(h.phase(), &Phase::Starting);
}

// Notices.

#[test]
fn notices_arrive_for_the_chosen_server() {
    let mut h = home();
    assert_eq!(h.news(), &News::Loading);
    assert!(h.notices().is_empty());
    h.set_news(
        &address("global.example"),
        Ok(vec![notice(1, false), notice(2, true)]),
    );
    assert_eq!(h.notices().len(), 2);
    assert!(matches!(h.news(), News::Ready(n) if n.len() == 2));
}

#[test]
fn notices_for_a_server_no_longer_chosen_are_dropped() {
    let mut h = home();
    h.pick(1);
    h.set_news(&address("global.example"), Ok(vec![notice(1, true)]));
    assert_eq!(h.news(), &News::Loading);
    h.set_news(&address("friends.example"), Err("timed out".into()));
    assert_eq!(h.news(), &News::Failed("timed out".into()));
    assert!(h.notices().is_empty());
}

#[test]
fn banners_are_the_notices_with_pictures_in_turn() {
    let mut h = home();
    assert!(h.banner().is_none());
    h.next_banner();
    assert_eq!(h.banner_index(), 0);
    h.set_news(
        &address("global.example"),
        Ok(vec![notice(1, true), notice(2, false), notice(3, true)]),
    );
    let ids: Vec<_> = h.banners().iter().map(slide_key).collect();
    assert_eq!(ids, ["notice 1", "notice 3"]);
    assert_eq!(banner_notice(&h), 1);
    h.next_banner();
    assert_eq!(banner_notice(&h), 3);
    h.next_banner();
    assert_eq!(banner_notice(&h), 1);
    h.show_banner(1);
    assert_eq!(banner_notice(&h), 3);
    h.show_banner(2);
    assert_eq!(h.banner_index(), 1);
}

#[test]
fn previous_goes_back_round_to_the_last() {
    let mut h = home();
    h.previous_banner();
    assert_eq!(h.banner_index(), 0);
    h.set_news(
        &address("global.example"),
        Ok(vec![notice(1, true), notice(2, true), notice(3, true)]),
    );
    h.previous_banner();
    assert_eq!(banner_notice(&h), 3);
    h.previous_banner();
    assert_eq!(banner_notice(&h), 2);
    h.next_banner();
    h.next_banner();
    assert_eq!(banner_notice(&h), 1);
    // One banner stays where it is either way.
    h.set_news(&address("global.example"), Ok(vec![notice(9, true)]));
    h.previous_banner();
    h.next_banner();
    assert_eq!(banner_notice(&h), 9);
}

#[test]
fn new_notices_start_the_banner_and_reader_over() {
    let mut h = home();
    let global = address("global.example");
    h.set_news(&global, Ok(vec![notice(1, true), notice(2, true)]));
    h.next_banner();
    h.open_notice(1);
    h.set_news(&global, Ok(vec![notice(1, true), notice(2, true)]));
    assert_eq!(h.banner_index(), 0);
    assert!(h.reading().is_none());
}

#[test]
fn the_reader_opens_listed_notices_only() {
    let mut h = home();
    h.set_news(
        &address("global.example"),
        Ok(vec![notice(1, false), notice(2, false)]),
    );
    h.toggle_menu(Menu::Servers);
    h.open_notice(1);
    assert_eq!(h.reading().unwrap().id, 2);
    assert_eq!(h.menu(), None);
    h.open_notice(5);
    assert_eq!(h.reading().unwrap().id, 2);
    h.close_notice();
    assert!(h.reading().is_none());
}

// The game's event banners in the carousel.

/// The game's events come first, in the server's order, then the notices with pictures.
#[test]
fn the_carousel_shows_the_games_events_then_notices_with_pictures() {
    let mut h = home();
    let global = address("global.example");
    h.set_news(&global, Ok(vec![notice(1, true), notice(2, false)]));
    h.set_events(&global, vec![event(30), event(10)]);
    let keys: Vec<_> = h.banners().iter().map(slide_key).collect();
    assert_eq!(keys, ["event 30", "event 10", "notice 1"]);
    let first = h.banner().unwrap();
    assert_eq!(first.title(), "event 30");
    assert_eq!(
        first.picture(),
        Some("http://global.example:18881/Notices/event-30.png")
    );
    h.next_banner();
    h.next_banner();
    assert_eq!(banner_notice(&h), 1);
    h.next_banner();
    assert_eq!(slide_key(&h.banner().unwrap()), "event 30", "round again");
}

/// Events arriving after the notices keep the banner shown if it is still there; a list
/// shorter than the shown place starts over.
#[test]
fn new_events_keep_the_banner_while_it_exists() {
    let mut h = home();
    let global = address("global.example");
    h.set_events(&global, vec![event(1), event(2), event(3)]);
    h.show_banner(2);
    h.set_events(&global, vec![event(1), event(2), event(3), event(4)]);
    assert_eq!(h.banner_index(), 2);
    h.set_events(&global, vec![event(1)]);
    assert_eq!(h.banner_index(), 0);
    h.set_events(&global, vec![]);
    assert!(h.banner().is_none());
}

/// Events for a server no longer chosen are dropped; choosing another server clears them.
#[test]
fn events_belong_to_the_chosen_server() {
    let mut h = home();
    h.set_events(&address("friends.example"), vec![event(1)]);
    assert!(h.events().is_empty());
    h.set_events(&address("global.example"), vec![event(1)]);
    assert_eq!(h.events().len(), 1);
    h.pick(1);
    assert!(h.events().is_empty());
    assert!(h.banners().is_empty());
}

/// A click opens the shown banner: an event or a notice, never both; new events close an
/// open event, not an open notice.
#[test]
fn a_banner_opens_its_event_or_its_notice() {
    let mut h = home();
    let global = address("global.example");
    h.set_news(&global, Ok(vec![notice(1, false), notice(2, true)]));
    h.set_events(&global, vec![event(7)]);
    h.toggle_menu(Menu::Servers);
    h.open_banner();
    assert_eq!(h.reading_event().unwrap().id, 7);
    assert!(h.reading().is_none());
    assert!(h.is_reading());
    assert_eq!(h.menu(), None);
    h.set_events(&global, vec![event(7)]);
    assert!(!h.is_reading(), "an event list closes its reader");
    h.next_banner();
    h.open_banner();
    assert_eq!(
        h.reading().unwrap().id,
        2,
        "the notice's place among all notices"
    );
    assert!(h.reading_event().is_none());
    h.set_events(&global, vec![event(8)]);
    assert_eq!(h.reading().unwrap().id, 2, "new events leave a notice open");
    h.close_notice();
    assert!(!h.is_reading());
}

/// With nothing in the carousel a click opens nothing.
#[test]
fn an_empty_carousel_opens_nothing() {
    let mut h = home();
    h.open_banner();
    assert!(!h.is_reading());
}

// Several accounts on one server.

fn account(uid: &str, name: &str) -> Login {
    Login {
        uid: uid.into(),
        name: name.into(),
        device: format!("device {uid}"),
    }
}

fn names(h: &Home) -> Vec<String> {
    h.accounts().iter().map(|l| l.name.clone()).collect()
}

#[test]
fn another_account_logs_in_beside_the_current_one_and_takes_over() {
    let mut h = home();
    assert_eq!(names(&h), ["kai"]);
    assert_eq!(
        h.logged_in(&address("global.example"), account("2", "mio")),
        None,
        "another account replaces nothing"
    );
    assert_eq!(names(&h), ["mio", "kai"]);
    assert_eq!(h.login().map(|l| l.name.as_str()), Some("mio"));
    // The same account again hands back its own earlier login, to end on the server.
    assert_eq!(
        h.logged_in(&address("global.example"), account("2", "mio")),
        Some(account("2", "mio"))
    );
    assert_eq!(names(&h), ["mio", "kai"]);
    // The other server's accounts are its own.
    h.pick(1);
    assert_eq!(names(&h), ["ren"]);
}

#[test]
fn switching_accounts_keeps_both_logged_in_and_closes_the_menu() {
    let mut h = home();
    h.logged_in(&address("global.example"), account("2", "mio"));
    h.set_message(Some(msg::restore_done()));
    h.toggle_menu(Menu::Account);
    assert!(h.switch_account("1000002"));
    assert_eq!(h.login().map(|l| l.name.as_str()), Some("kai"));
    assert_eq!(names(&h), ["kai", "mio"]);
    assert_eq!(h.menu(), None);
    assert_eq!(h.status_line(), None, "the old account's result goes");
    // The current account, or one not logged in here, is no switch to make.
    assert!(h.switch_account("1000002"));
    assert!(!h.switch_account("9"));
    assert_eq!(names(&h), ["kai", "mio"]);
    // The game starts with the current account.
    assert_eq!(
        h.start_action(),
        StartAction::Start(address("global.example"))
    );
}

#[test]
fn no_switch_while_the_game_starts() {
    let mut h = home();
    h.logged_in(&address("global.example"), account("2", "mio"));
    assert_eq!(
        h.begin_start().map(|(a, _)| a),
        Some(address("global.example"))
    );
    assert!(!h.switch_account("1000002"));
    assert_eq!(h.login().map(|l| l.name.as_str()), Some("mio"));
}

#[test]
fn logging_out_ends_only_the_current_account() {
    let mut h = home();
    h.logged_in(&address("global.example"), account("2", "mio"));
    h.toggle_menu(Menu::Account);
    assert_eq!(h.log_out(), Some(account("2", "mio")));
    assert_eq!(h.menu(), None);
    assert_eq!(names(&h), ["kai"]);
    assert_eq!(
        h.start_action(),
        StartAction::Start(address("global.example"))
    );
    assert_eq!(h.log_out().map(|l| l.name), Some("kai".into()));
    assert!(h.accounts().is_empty());
    assert_eq!(h.start_action(), StartAction::LogIn);
    assert_eq!(h.log_out(), None);
}

#[test]
fn a_refused_login_drops_only_that_account() {
    let mut h = home();
    h.logged_in(&address("global.example"), account("2", "mio"));
    h.toggle_menu(Menu::Account);
    h.login_refused(&address("global.example"));
    assert_eq!(names(&h), ["kai"]);
    // Another account is still logged in, so its menu may stay open.
    assert_eq!(h.menu(), Some(Menu::Account));
}

// The line above the start button.

#[test]
fn a_result_closes_by_its_cross_or_when_its_time_is_up() {
    let mut h = home();
    h.set_message(Some(msg::restore_done()));
    h.dismiss_status();
    assert_eq!(h.status_line(), None);

    h.set_message(Some(msg::restore_done()));
    let key = h.status_key();
    h.expire_status(key);
    assert_eq!(h.status_line(), None);
}

#[test]
fn an_earlier_lines_timer_leaves_a_later_line_alone() {
    let mut h = home();
    h.set_message(Some(msg::restore_done()));
    let first = h.status_key();
    h.set_message(Some(msg::restore_nothing()));
    h.expire_status(first);
    assert_eq!(h.status_line(), Some(msg::restore_nothing()));
    h.expire_status(h.status_key());
    assert_eq!(h.status_line(), None);
}

#[test]
fn a_failed_start_closes_and_the_button_starts_again() {
    let mut h = home();
    h.begin_start();
    h.prepared(Err(msg::account_busy()));
    assert_eq!(h.status_line(), Some(msg::account_busy()));
    let key = h.status_key();
    h.expire_status(key);
    assert_eq!(h.status_line(), None);
    assert_eq!(h.phase(), &Phase::Idle);
    assert_eq!(h.start_label(), msg::start_game());

    // The same when the game itself would not start, closed by its cross.
    h.begin_start();
    h.prepared(Ok(()));
    h.started(Err(msg::error_no_runner()));
    assert_eq!(h.status_line(), Some(msg::error_no_runner()));
    h.dismiss_status();
    assert_eq!((h.status_line(), h.phase()), (None, &Phase::Idle));
}

#[test]
fn a_start_under_way_cannot_be_closed_and_its_lines_timers_do_nothing() {
    let mut h = home();
    h.set_message(Some(msg::restore_done()));
    let before = h.status_key();
    h.begin_start();
    let preparing = h.status_key();
    assert_ne!(preparing, before, "starting shows a new line");
    h.dismiss_status();
    h.expire_status(preparing);
    h.expire_status(before);
    assert_eq!(h.status_line(), Some(msg::status_preparing("Global")));
    h.prepared(Ok(()));
    h.dismiss_status();
    h.expire_status(h.status_key());
    assert_eq!(h.status_line(), Some(msg::status_starting("Global")));
    // Started: no line left to close.
    h.started(Ok(()));
    assert_eq!(h.status_line(), None);
}

// Updating the game's content.

const NEWER: &str = "2026-11-25-12-00-00";

fn behind() -> Home {
    let mut h = home();
    h.set_readiness(&address("global.example"), Readiness::Behind(NEWER.into()));
    h
}

#[test]
fn content_behind_the_servers_asks_for_an_update_first() {
    let h = behind();
    assert_eq!(h.content(), &ContentState::Behind(NEWER.into()));
    assert_eq!(
        h.start_action(),
        StartAction::Update(address("global.example"))
    );
    assert_eq!(h.start_label(), msg::start_update());
    // Even before logging in; the game folder still comes first, an offline server wins.
    let mut h = Home::new(list(), None, true, Logins::default());
    h.set_readiness(&address("global.example"), Readiness::Behind(NEWER.into()));
    assert_eq!(
        h.start_action(),
        StartAction::Update(address("global.example"))
    );
    h.set_has_game_folder(false);
    assert_eq!(
        h.start_action(),
        StartAction::Install(address("global.example"))
    );
    let mut h = behind();
    h.set_status(&address("global.example"), Status::Down);
    assert_eq!(h.start_action(), StartAction::Nothing);
    // Current or unknown content starts as before.
    for readiness in [Readiness::Current, Readiness::Unknown] {
        let mut h = home();
        h.set_readiness(&address("global.example"), readiness);
        assert_eq!(
            h.start_action(),
            StartAction::Start(address("global.example"))
        );
    }
}

#[test]
fn readiness_counts_only_for_the_chosen_server() {
    let mut h = home();
    h.set_readiness(&address("friends.example"), Readiness::Behind(NEWER.into()));
    assert_eq!(h.content(), &ContentState::Unknown);
    let mut h = behind();
    h.pick(1);
    assert_eq!(
        h.content(),
        &ContentState::Unknown,
        "another server: asked again"
    );
}

#[test]
fn an_update_shows_its_progress_and_the_button_pauses_it() {
    let mut h = behind();
    h.set_message(Some(msg::restore_done()));
    let key = h.status_key();
    assert_eq!(h.begin_update(), Some(address("global.example")));
    assert_ne!(h.status_key(), key);
    assert_eq!(h.start_action(), StartAction::PauseUpdate);
    assert_eq!(h.start_label(), msg::start_pause());
    assert_eq!(h.status_line(), Some(msg::status_update_planning()));
    assert_eq!(h.download_fraction(), None);
    h.update_progress(256 * 1024 * 1024, 1024 * 1024 * 1024);
    assert_eq!(
        h.status_line(),
        Some(msg::status_downloading("256.0 MB", "1.0 GB", "25"))
    );
    assert_eq!(h.download_fraction(), Some(0.25));
    // Nothing comes for a while, then it goes on.
    h.set_pulse(Pulse::Silent);
    assert_eq!(
        h.status_line(),
        Some(msg::status_no_data("256.0 MB", "1.0 GB", "25"))
    );
    assert_eq!(h.start_action(), StartAction::PauseUpdate);
    h.set_pulse(Pulse::Speed(3 * 1024 * 1024 + 500 * 1024));
    assert_eq!(
        h.status_line(),
        Some(msg::status_downloading_at(
            "256.0 MB", "1.0 GB", "25", "3.5 MB"
        ))
    );
    // More than the total is shown as all of it.
    h.update_progress(5, 4);
    assert_eq!(h.download_fraction(), Some(1.0));
    // A second update does not begin while one runs.
    assert_eq!(h.begin_update(), None);
}

#[test]
fn nothing_else_happens_while_updating() {
    let mut h = behind();
    h.logged_in(
        &address("global.example"),
        Login {
            uid: "2".into(),
            name: "mio".into(),
            device: "d".into(),
        },
    );
    h.begin_update();
    assert!(h.is_busy());
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.menu(), None);
    assert_eq!(h.pick(1), None);
    assert!(!h.switch_account("1000002"));
    assert_eq!(h.begin_start(), None);
    h.dismiss_status();
    assert_eq!(h.status_line(), Some(msg::status_update_planning()));
    // Readiness found meanwhile does not end it.
    h.set_readiness(&address("global.example"), Readiness::Current);
    assert!(matches!(h.content(), ContentState::Updating { .. }));
}

#[test]
fn a_finished_update_makes_the_game_current_and_says_so() {
    let mut h = behind();
    h.begin_update();
    h.update_finished(Ok(()));
    assert_eq!(h.content(), &ContentState::Current);
    assert_eq!(h.status_line(), Some(msg::update_done()));
    assert_eq!(
        h.start_action(),
        StartAction::Start(address("global.example"))
    );
    // Its line closes like any result.
    h.expire_status(h.status_key());
    assert_eq!(h.status_line(), None);
}

#[test]
fn a_paused_or_failed_update_leaves_the_game_behind_with_why() {
    for why in [msg::update_paused(), msg::update_bad_list()] {
        let mut h = behind();
        h.begin_update();
        h.update_progress(10, 100);
        h.update_finished(Err(why.clone()));
        assert_eq!(h.content(), &ContentState::Behind(NEWER.into()));
        assert_eq!(h.status_line(), Some(why));
        assert_eq!(
            h.start_action(),
            StartAction::Update(address("global.example"))
        );
        assert!(!h.is_busy());
    }
    // Finishing when no update runs changes nothing.
    let mut h = home();
    h.update_finished(Ok(()));
    assert_eq!(h.content(), &ContentState::Unknown);
    assert_eq!(h.status_line(), None);
}

// Removing the player's servers.

/// Another account than [`login`]'s.
fn other_account(name: &str, uid: &str) -> Login {
    Login {
        uid: uid.into(),
        ..login(name)
    }
}

/// The kit's Global and Friends, then two servers the player added: a.example (Bugfield
/// login, two accounts kept) and b.example (the game's own login).
fn with_added(chosen: &str) -> Home {
    let mut logins = logged_in();
    logins.set(&address("a.example"), other_account("mia", "1000003"));
    logins.set(&address("a.example"), other_account("noa", "1000004"));
    let added = [
        CustomServer {
            address: "a.example:18881".into(),
            login: ServerLogin::Bugfield,
        },
        CustomServer {
            address: "b.example:18881".into(),
            login: ServerLogin::Game,
        },
    ];
    let kit = vec![
        server("Global", "global.example:18881"),
        server("Friends", "friends.example:18881"),
    ];
    Home::new(ServerList::new(kit, &added), Some(chosen), true, logins)
}

fn server_names(h: &Home) -> Vec<&str> {
    h.servers()
        .servers()
        .iter()
        .map(|s| s.name.as_str())
        .collect()
}

#[test]
fn the_kits_servers_have_nothing_to_remove() {
    let mut h = with_added("global.example");
    for index in [0, 1, 4, 99] {
        assert!(!h.ask_remove(index), "{index}");
        assert_eq!(h.removing(), None);
        assert_eq!(h.remove_asked(), None);
    }
    assert_eq!(server_names(&h).len(), 4);
}

#[test]
fn asking_then_cancelling_changes_nothing() {
    let mut h = with_added("global.example");
    assert!(h.ask_remove(2));
    assert_eq!(h.removing(), Some(2));
    h.cancel_remove();
    assert_eq!(h.removing(), None);
    assert_eq!(h.remove_asked(), None, "nothing is asked any more");
    assert_eq!(server_names(&h).len(), 4);
    assert_eq!(h.custom_servers().len(), 2);
}

#[test]
fn closing_the_menu_or_picking_a_server_takes_the_question_back() {
    let mut h = with_added("global.example");
    h.toggle_menu(Menu::Servers);
    assert!(h.ask_remove(3));
    h.close_menu();
    assert_eq!(h.removing(), None);
    h.toggle_menu(Menu::Servers);
    assert!(h.ask_remove(3));
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.removing(), None, "the menu closed");
    assert!(h.ask_remove(3));
    h.pick(1);
    assert_eq!(h.removing(), None);
    assert_eq!(server_names(&h).len(), 4);
}

#[test]
fn asking_about_another_server_moves_the_question() {
    let mut h = with_added("global.example");
    assert!(h.ask_remove(2));
    assert!(h.ask_remove(3));
    assert_eq!(h.removing(), Some(3));
    let removed = h.remove_asked().unwrap();
    assert_eq!(removed.address, address("b.example"));
    assert_eq!(server_names(&h), ["Global", "Friends", "a.example:18881"]);
}

#[test]
fn a_removed_server_goes_with_every_login_kept_for_it() {
    let mut h = with_added("global.example");
    assert!(h.ask_remove(2));
    let removed = h.remove_asked().unwrap();
    assert_eq!(removed.address, address("a.example"));
    assert_eq!(
        removed.logins,
        [
            other_account("noa", "1000004"),
            other_account("mia", "1000003")
        ],
        "current first, to log out on the server"
    );
    assert_eq!(removed.chosen, None, "the chosen server stays");
    assert_eq!(server_names(&h), ["Global", "Friends", "b.example:18881"]);
    assert_eq!(
        h.custom_servers(),
        [CustomServer {
            address: "b.example:18881".into(),
            login: ServerLogin::Game,
        }],
        "what is saved"
    );
    assert_eq!(h.logins().accounts(&address("a.example")).count(), 0);
    assert_eq!(
        h.logins().get(&address("global.example")),
        Some(&login("kai"))
    );
    assert_eq!(
        h.logins().get(&address("friends.example")),
        Some(&login("ren"))
    );
    assert_eq!(h.selected().unwrap().name, "Global");
    assert_eq!(h.removing(), None);
}

#[test]
fn a_server_without_logins_goes_with_none() {
    let mut h = with_added("global.example");
    assert!(h.ask_remove(3));
    let removed = h.remove_asked().unwrap();
    assert!(removed.logins.is_empty());
    assert_eq!(h.logins(), &{
        let mut l = logged_in();
        l.set(&address("a.example"), other_account("mia", "1000003"));
        l.set(&address("a.example"), other_account("noa", "1000004"));
        l
    });
}

#[test]
fn removing_the_chosen_server_chooses_the_first_one_left() {
    let mut h = with_added("a.example");
    assert_eq!(h.selected().unwrap().name, "a.example:18881");
    h.set_news(&address("a.example"), Ok(vec![]));
    assert!(h.ask_remove(2));
    let removed = h.remove_asked().unwrap();
    assert_eq!(removed.chosen, Some(address("global.example")));
    assert_eq!(h.selected_index(), Some(0));
    assert_eq!(
        h.news(),
        &News::Loading,
        "its screen starts over, as a pick does"
    );
    assert_eq!(h.login(), Some(&login("kai")));
}

#[test]
fn removing_a_server_above_the_chosen_one_keeps_the_choice() {
    let mut h = with_added("b.example");
    assert_eq!(h.selected_index(), Some(3));
    assert!(h.ask_remove(2));
    let removed = h.remove_asked().unwrap();
    assert_eq!(removed.chosen, None);
    assert_eq!(h.selected_index(), Some(2));
    assert_eq!(h.selected().unwrap().address, address("b.example"));
}

#[test]
fn removing_the_only_server_leaves_nothing_chosen() {
    let added = [CustomServer {
        address: "a.example:18881".into(),
        login: ServerLogin::Bugfield,
    }];
    let mut h = Home::new(
        ServerList::new(vec![], &added),
        None,
        true,
        Logins::default(),
    );
    assert_eq!(h.selected_index(), Some(0));
    assert!(h.ask_remove(0));
    let removed = h.remove_asked().unwrap();
    assert_eq!(removed.chosen, None);
    assert_eq!(h.selected_index(), None);
    assert!(h.servers().servers().is_empty());
    assert_eq!(h.start_action(), StartAction::Nothing);
}

#[test]
fn a_removed_servers_status_is_forgotten() {
    let mut h = with_added("global.example");
    h.set_status(&address("a.example"), Status::Down);
    assert!(h.ask_remove(2));
    h.remove_asked().unwrap();
    assert_eq!(h.status(&address("a.example")), Status::default());
}

#[test]
fn nothing_is_removed_while_the_game_starts() {
    let mut h = with_added("global.example");
    assert!(h.ask_remove(2));
    assert!(h.begin_start().is_some());
    assert_eq!(h.remove_asked(), None);
    assert!(!h.ask_remove(3), "nor asked");
    assert_eq!(server_names(&h).len(), 4);
    assert_eq!(h.logins().accounts(&address("a.example")).count(), 2);
}

#[test]
fn the_remove_texts() {
    assert_eq!(
        english(&msg::remove_server_question("a.example")),
        "Remove a.example?"
    );
    assert_eq!(english(&msg::remove_server()), "Remove");
}

// Installing the game and setting it up for a server.

/// No game folder, nobody logged in.
fn without_game() -> Home {
    Home::new(list(), None, false, Logins::default())
}

#[test]
fn without_a_game_the_button_installs_it() {
    let here = address("global.example");
    let mut h = without_game();
    assert_eq!(h.start_action(), StartAction::Install(here.clone()));
    assert_eq!(h.start_label(), msg::start_install());
    // What is known of another game says nothing about one still to come.
    h.set_patched(&here, false);
    h.set_readiness(&here, Readiness::Behind(NEWER.into()));
    assert_eq!(h.start_action(), StartAction::Install(here.clone()));
    h.set_status(&here, Status::Down);
    assert_eq!(h.start_action(), StartAction::Nothing);
    assert_eq!(h.begin_install(), None);
    assert_eq!(h.status_line(), Some(msg::start_server_offline()));
    let mut h = Home::new(ServerList::new(vec![], &[]), None, false, Logins::default());
    assert_eq!(h.begin_install(), None);
    assert_eq!(h.status_line(), Some(msg::start_choose_server()));
}

#[test]
fn a_server_without_the_game_asks_for_a_folder() {
    let mut h = without_game();
    h.set_not_offered(&address("friends.example"));
    assert!(matches!(h.start_action(), StartAction::Install(_)));
    h.set_not_offered(&address("global.example"));
    assert_eq!(h.start_action(), StartAction::ChooseGameFolder);
    h.pick(1);
    assert_eq!(
        h.start_action(),
        StartAction::Install(address("friends.example")),
        "another server may offer it"
    );
}

#[test]
fn an_install_shows_its_progress_and_the_button_pauses_it() {
    let mut h = without_game();
    h.toggle_menu(Menu::Servers);
    assert_eq!(h.begin_install(), Some(address("global.example")));
    assert!(h.is_busy());
    assert_eq!(h.menu(), None);
    assert_eq!(h.start_action(), StartAction::PauseInstall);
    assert_eq!(h.start_label(), msg::start_pause());
    assert_eq!(h.status_line(), Some(msg::status_update_planning()));
    assert_eq!(h.download_fraction(), None);
    h.install_progress(7 * 1024 * 1024 * 1024, 28 * 1024 * 1024 * 1024);
    assert_eq!(h.download_fraction(), Some(0.25));
    assert_eq!(
        english(&h.status_line().unwrap()),
        "Downloading 7.0 GB of 28.0 GB (25%)"
    );
    h.install_progress(5, 4);
    assert_eq!(h.download_fraction(), Some(1.0));
    assert_eq!(h.begin_install(), None, "one at a time");
    h.pick(1);
    assert_eq!(h.selected().unwrap().address, address("global.example"));
}

#[test]
fn an_install_stopped_part_way_is_resumed() {
    let mut h = without_game();
    h.begin_install();
    h.install_progress(10, 100);
    h.install_finished(Err(msg::install_paused()), true);
    assert_eq!(h.install(), InstallState::Paused);
    assert_eq!(h.status_line(), Some(msg::install_paused()));
    assert!(matches!(h.start_action(), StartAction::Install(_)));
    assert_eq!(h.start_label(), msg::start_resume());
    h.begin_install();
    h.install_finished(Err(msg::install_not_offered()), false);
    assert_eq!(h.start_label(), msg::start_install(), "nothing was begun");
    // One found when the launcher opens.
    let mut h = without_game();
    h.set_install_paused();
    assert_eq!(h.start_label(), msg::start_resume());
    h.begin_install();
    h.set_install_paused();
    assert_eq!(h.start_action(), StartAction::PauseInstall, "already going");
}

#[test]
fn an_installed_game_goes_on_to_the_next_step() {
    let here = address("global.example");
    let mut h = without_game();
    h.install_finished(Ok(()), false);
    assert!(
        matches!(h.start_action(), StartAction::Install(_)),
        "none was under way"
    );
    h.begin_install();
    h.install_finished(Ok(()), false);
    assert_eq!(h.status_line(), Some(msg::install_done()));
    assert_eq!(h.install(), InstallState::None);
    h.set_patched(&here, false);
    h.set_readiness(&here, Readiness::Behind(NEWER.into()));
    // Patch, then Update, then Log in
    assert_eq!(h.start_action(), StartAction::Patch(here.clone()));
    assert_eq!(h.start_label(), msg::start_patch());
    assert_eq!(h.begin_patch(), Some(here.clone()));
    h.patch_finished(Ok(()));
    assert_eq!(h.start_action(), StartAction::Update(here));
    h.begin_update();
    h.update_finished(Ok(()));
    assert_eq!(h.start_action(), StartAction::LogIn);
}

#[test]
fn a_game_set_up_for_another_server_is_patched_first() {
    let here = address("global.example");
    let mut h = home();
    assert_eq!(h.begin_patch(), None, "not known: Start sets it up");
    h.set_patched(&address("friends.example"), false);
    assert_eq!(h.start_action(), StartAction::Start(here.clone()));
    h.set_patched(&here, false);
    assert_eq!(h.begin_patch(), Some(here.clone()));
    assert!(h.is_busy());
    assert_eq!(h.start_action(), StartAction::Nothing);
    assert_eq!(h.start_label(), msg::start_preparing());
    h.set_patched(&here, true);
    h.patch_finished(Err(msg::error_no_game_folder()));
    assert_eq!(h.status_line(), Some(msg::error_no_game_folder()));
    assert_eq!(
        h.start_action(),
        StartAction::Patch(here.clone()),
        "tried again"
    );
    h.begin_patch();
    h.patch_finished(Ok(()));
    assert_eq!(h.start_action(), StartAction::Start(here));
    let name = h.selected().unwrap().name.clone();
    assert_eq!(h.status_line(), Some(msg::patch_done(name)));
    h.patch_finished(Err(msg::error_no_game_folder()));
    assert!(matches!(h.start_action(), StartAction::Start(_)), "ended");
    h.pick(1);
    assert!(
        !matches!(h.start_action(), StartAction::Patch(_)),
        "asked again for the other server"
    );
}

// Mending the game.

#[test]
fn a_repair_checks_then_downloads_and_the_button_stops_it() {
    const GB: u64 = 1024 * 1024 * 1024;
    let mut h = home();
    h.toggle_menu(Menu::Options);
    assert_eq!(h.begin_repair(), Some(address("global.example")));
    assert!(h.is_busy());
    assert_eq!(h.menu(), None);
    assert_eq!(h.start_action(), StartAction::StopRepair);
    assert_eq!(english(&h.start_label()), "Stop");
    assert_eq!(h.status_line(), Some(msg::status_update_planning()));
    assert_eq!(h.download_fraction(), None);
    h.repair_progress(true, 7 * GB, 28 * GB);
    assert_eq!(
        english(&h.status_line().unwrap()),
        "Checking 7.0 GB of 28.0 GB (25%)"
    );
    assert_eq!(h.download_fraction(), Some(0.25));
    h.repair_progress(false, GB, 2 * GB);
    assert_eq!(
        english(&h.status_line().unwrap()),
        "Downloading 1.0 GB of 2.0 GB (50%)"
    );
    h.repair_progress(false, 5, 4);
    assert_eq!(h.download_fraction(), Some(1.0), "never past the end");
    // Nothing else meanwhile.
    assert_eq!(h.begin_repair(), None, "one at a time");
    assert!(h.begin_start().is_none());
    h.pick(1);
    assert_eq!(h.selected().unwrap().address, address("global.example"));
    h.set_install_paused();
    h.install_finished(Ok(()), false);
    assert_eq!(h.start_action(), StartAction::StopRepair, "no install");
}

#[test]
fn a_repair_says_what_it_did() {
    for (result, says) in [
        (Ok(0), "Every game file is as it should be."),
        (Ok(1), "One damaged file was replaced."),
        (Ok(12), "12 damaged files were replaced."),
        (
            Err(msg::repair_stopped()),
            "Repair stopped: what came is kept for next time.",
        ),
    ] {
        let mut h = home();
        h.begin_repair();
        h.repair_finished(result);
        assert_eq!(english(&h.status_line().unwrap()), says);
        assert_eq!(h.install(), InstallState::None);
        assert!(matches!(h.start_action(), StartAction::Start(_)));
    }
    let mut h = home();
    h.repair_finished(Ok(3));
    h.repair_progress(true, 1, 2);
    assert_eq!(h.status_line(), None, "none was under way");
    assert!(!h.is_busy());
}

#[test]
fn a_repair_needs_a_game_and_a_server_that_answers() {
    let mut h = without_game();
    assert_eq!(h.begin_repair(), None);
    assert_eq!(h.status_line(), Some(msg::error_no_game_folder()));
    assert!(!h.is_busy());
    let mut h = home();
    h.set_status(&address("global.example"), Status::Down);
    assert_eq!(h.begin_repair(), None);
    assert_eq!(h.status_line(), Some(msg::start_server_offline()));
    assert!(!h.is_busy());
    let mut h = Home::new(ServerList::new(vec![], &[]), None, true, Logins::default());
    assert_eq!(h.begin_repair(), None);
    assert_eq!(h.status_line(), Some(msg::start_choose_server()));
}

/// A second copy, installed from Settings while a game is in use.
#[test]
fn an_install_beside_a_game_leaves_that_game_in_use() {
    let here = address("global.example");
    let mut h = home();
    let before = h.start_action();
    assert_eq!(h.begin_install(), Some(here.clone()));
    assert_eq!(h.start_action(), StartAction::PauseInstall);
    h.install_finished(Err(msg::install_paused()), true);
    assert_eq!(h.install(), InstallState::Paused);
    assert_eq!(h.start_action(), before, "the button is the game's again");
    assert_eq!(h.status_line(), Some(msg::install_paused_apart()));
    assert_eq!(
        english(&h.status_line().unwrap()),
        "Install paused: what came is kept. Resume it in Settings."
    );
    // Another reason stays as it is.
    assert_eq!(h.begin_install(), Some(here.clone()));
    h.install_finished(Err(msg::update_busy()), true);
    assert_eq!(h.status_line(), Some(msg::update_busy()));
    assert_eq!(h.install(), InstallState::Paused);
    // Whole, the new one is set up next.
    assert_eq!(h.begin_install(), Some(here.clone()));
    h.install_finished(Ok(()), false);
    assert_eq!(h.status_line(), Some(msg::install_done()));
    h.set_patched(&here, false);
    assert_eq!(h.start_action(), StartAction::Patch(here));
}

#[test]
fn an_install_beside_a_game_needs_a_server_that_answers() {
    let mut h = home();
    h.set_status(&address("global.example"), Status::Down);
    assert_eq!(h.begin_install(), None);
    assert_eq!(h.status_line(), Some(msg::start_server_offline()));
    assert_eq!(h.install(), InstallState::None);
    assert!(!h.is_busy());
    let mut h = preparing();
    assert_eq!(h.begin_install(), None, "the game is being started");
    assert_eq!(h.install(), InstallState::None);
}

#[test]
fn only_an_install_put_off_is_forgotten() {
    let mut h = home();
    assert!(!h.forget_install());
    h.begin_install();
    assert!(!h.forget_install(), "one under way goes on");
    assert_eq!(h.start_action(), StartAction::PauseInstall);
    h.install_finished(Err(msg::install_paused()), true);
    assert!(h.forget_install());
    assert_eq!(h.install(), InstallState::None);
}
