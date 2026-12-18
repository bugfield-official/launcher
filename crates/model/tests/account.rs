//! Talking to a server's account service, and keeping each server's login.

mod common;

use std::io::Write;
use std::time::Duration;

use common::{UPDATES, hot_update, launcher_info, scratch, serve_once, service};
use launcher_core::Address;
use launcher_model::account::{AccountError, Login, Logins, Served, ServerInfo, Service};
use launcher_model::msg;
use launcher_model::servers::ServerLogin;
use serde_json::json;

const TIMEOUT: Duration = Duration::from_secs(5);

fn at(cert: &str, port: u16) -> Service {
    Service::at(
        &format!("https://127.0.0.1:{port}"),
        Some(cert.as_bytes()),
        TIMEOUT,
    )
    .unwrap()
}

fn login_reply() -> String {
    json!({"uid": "1000002", "name": "Kai", "device": "d".repeat(64)}).to_string()
}

#[test]
fn logging_in_sends_the_name_and_password_and_keeps_the_device() {
    let (cert, port, got) = service(vec![(200, login_reply())]);
    let login = at(&cert, port).login("  Kai ", "a long secret").unwrap();
    assert_eq!(
        login,
        Login {
            uid: "1000002".into(),
            name: "Kai".into(),
            device: "d".repeat(64)
        }
    );
    let got = got.join().unwrap();
    assert_eq!(
        (got[0].method.as_str(), got[0].path.as_str()),
        ("POST", "/account/login")
    );
    assert_eq!(
        got[0].body,
        json!({"name": "Kai", "password": "a long secret"})
    );
}

#[test]
fn the_key_exchange_is_post_quantum() {
    let (cert, port, got) = service(vec![(200, login_reply())]);
    at(&cert, port).register("kai", "a long secret").unwrap();
    let got = got.join().unwrap();
    assert_eq!(got[0].path, "/account/register");
    assert_eq!(got[0].group, Some(rustls::NamedGroup::X25519MLKEM768));
}

#[test]
fn playing_gets_the_games_login() {
    let reply = json!({"uid": "1000002", "name": "Kai", "token": "t".repeat(64)}).to_string();
    let (cert, port, got) = service(vec![(200, reply), (200, "{}".into())]);
    let service = at(&cert, port);
    let login = Login {
        uid: "1000002".into(),
        name: "Kai".into(),
        device: "the device".into(),
    };
    let session = service.play(&login).unwrap();
    assert_eq!(
        (
            session.uid.as_str(),
            session.name.as_str(),
            session.token.len()
        ),
        ("1000002", "Kai", 64)
    );
    service.logout(&login).unwrap();
    let got = got.join().unwrap();
    assert_eq!(got[0].path, "/account/play");
    assert_eq!(got[0].body, json!({"device": "the device"}));
    assert_eq!(got[1].path, "/account/logout");
}

#[test]
fn checking_sends_the_device_and_starts_no_game() {
    let (cert, port, got) = service(vec![(
        200,
        json!({"uid": "1000002", "name": "Kai"}).to_string(),
    )]);
    let login = Login {
        uid: "1000002".into(),
        name: "Kai".into(),
        device: "the device".into(),
    };
    assert_eq!(at(&cert, port).check(&login), Ok(()));
    let got = got.join().unwrap();
    assert_eq!(
        (got[0].method.as_str(), got[0].path.as_str()),
        ("POST", "/account/check")
    );
    assert_eq!(got[0].body, json!({"device": "the device"}));
}

/// Only a forgotten device means logging in again; a busy, held-back or broken answer does not.
#[test]
fn only_an_unknown_device_makes_a_check_log_out() {
    let (cert, port, got) = service(vec![
        (401, json!({"error": "bad-device"}).to_string()),
        (429, json!({"error": "too-many-attempts"}).to_string()),
        (500, json!({"error": "server-error"}).to_string()),
        (200, "not json".into()),
    ]);
    let service = at(&cert, port);
    let login = Login {
        uid: "1000002".into(),
        name: "Kai".into(),
        device: "d".into(),
    };
    let answers: Vec<_> = (0..4).map(|_| service.check(&login).unwrap_err()).collect();
    assert_eq!(answers[0], AccountError::Refused("bad-device".into()));
    assert!(answers[0].logged_out());
    assert!(!answers[1].logged_out(), "{:?}", answers[1]);
    assert!(!answers[2].logged_out(), "{:?}", answers[2]);
    assert!(matches!(answers[3], AccountError::Reply(_)));
    got.join().unwrap();
}

#[test]
fn a_server_that_does_not_answer_a_check_logs_nobody_out() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let (cert, _, _) = service(vec![]);
    let e = at(&cert, port).check(&login("kai")).unwrap_err();
    assert!(matches!(e, AccountError::Unreachable(_)), "{e:?}");
    assert!(!e.logged_out());
}

fn kai_on(device: &str) -> Login {
    Login {
        uid: "1000002".into(),
        name: "Kai".into(),
        device: device.into(),
    }
}

/// A change sends the device, the current password and the new one, as typed (no trimming:
/// spaces are part of a password), and the answer is the launcher's new login.
#[test]
fn changing_the_password_sends_both_and_brings_the_new_login() {
    let (cert, port, got) = service(vec![(200, login_reply())]);
    let renewed = at(&cert, port)
        .change_password(&kai_on("the old device"), " a long secret", "a new secret ")
        .unwrap();
    assert_eq!(renewed, kai_on(&"d".repeat(64)));
    let got = got.join().unwrap();
    assert_eq!(
        (got[0].method.as_str(), got[0].path.as_str()),
        ("POST", "/account/password")
    );
    assert_eq!(
        got[0].body,
        json!({
            "device": "the old device",
            "password": " a long secret",
            "new_password": "a new secret "
        })
    );
    assert_eq!(got[0].group, Some(rustls::NamedGroup::X25519MLKEM768));
}

/// A refused change carries the service's code; only a forgotten device means logging in
/// again.
#[test]
fn a_refused_change_carries_the_services_code() {
    let codes = [
        "wrong-password",
        "bad-password",
        "no-password",
        "too-many-attempts",
        "busy",
        "bad-device",
        "server-error",
    ];
    let answers = codes
        .iter()
        .map(|c| (401, json!({"error": c}).to_string()))
        .collect();
    let (cert, port, got) = service(answers);
    let service = at(&cert, port);
    for code in codes {
        let e = service
            .change_password(&kai_on("d"), "a long secret", "a new secret")
            .unwrap_err();
        assert_eq!(e, AccountError::Refused(code.into()));
        assert_eq!(e.logged_out(), code == "bad-device", "{code}");
    }
    got.join().unwrap();
}

/// An answer that is not a whole login is an error, never a login kept with parts missing.
#[test]
fn a_change_answer_that_does_not_read_is_an_error() {
    let (cert, port, got) = service(vec![
        (200, json!({"uid": "1000002", "name": "Kai"}).to_string()),
        (200, json!({"device": "d"}).to_string()),
        (200, "{}".into()),
        (200, "not json".into()),
    ]);
    let service = at(&cert, port);
    for _ in 0..4 {
        assert!(matches!(
            service.change_password(&kai_on("d"), "a long secret", "a new secret"),
            Err(AccountError::Reply(_))
        ));
    }
    got.join().unwrap();
}

#[test]
fn refusals_carry_the_services_code() {
    let codes = [
        "wrong-login",
        "wrong-password",
        "no-password",
        "name-taken",
        "bad-name",
        "bad-password",
        "too-many-attempts",
        "busy",
        "bad-device",
        "server-error",
        "something-new",
    ];
    let answers = codes
        .iter()
        .map(|c| (401, json!({"error": c}).to_string()))
        .collect();
    let (cert, port, got) = service(answers);
    let service = at(&cert, port);
    for code in codes {
        let e = service.login("kai", "a long secret").unwrap_err();
        assert_eq!(e, AccountError::Refused(code.into()));
        assert_eq!(e.logged_out(), code == "bad-device", "{code}");
    }
    got.join().unwrap();
}

#[test]
fn each_refusal_reads_as_its_own_sentence() {
    let text = |code: &str| AccountError::Refused(code.into()).text();
    assert_eq!(text("wrong-login"), msg::account_wrong_login());
    assert_eq!(text("wrong-password"), msg::account_wrong_password());
    assert_eq!(text("no-password"), msg::account_no_password());
    assert_eq!(text("name-taken"), msg::account_name_taken());
    assert_eq!(text("bad-name"), msg::account_bad_name());
    assert_eq!(text("bad-password"), msg::account_bad_password());
    assert_eq!(text("too-many-attempts"), msg::account_too_many());
    assert_eq!(text("busy"), msg::account_busy());
    assert_eq!(text("bad-device"), msg::account_logged_out());
    assert_eq!(text("server-error"), msg::account_server_error());
    assert_eq!(text("anything else"), msg::account_server_error());
    assert_eq!(AccountError::NoService.text(), msg::account_no_service());
    assert_eq!(
        AccountError::Reply("x".into()).text(),
        msg::account_bad_reply()
    );
    assert_eq!(
        AccountError::Unreachable("refused".into()).text(),
        msg::account_unreachable("refused")
    );
}

#[test]
fn replies_that_do_not_read_are_errors() {
    let long = format!("{{\"uid\": \"{}\"}}", "1".repeat(70 * 1024));
    let (cert, port, got) = service(vec![
        (200, "not json".into()),
        (200, json!({"uid": "1"}).to_string()),
        (200, long),
        (500, "not json either".into()),
    ]);
    let service = at(&cert, port);
    for _ in 0..4 {
        assert!(matches!(
            service.login("kai", "a long secret"),
            Err(AccountError::Reply(_))
        ));
    }
    got.join().unwrap();
}

#[test]
fn an_unknown_certificate_gets_no_password() {
    let (_, port, got) = service(vec![(200, login_reply())]);
    let other = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()])
        .unwrap()
        .cert
        .pem();
    let e = at(&other, port).login("kai", "a long secret").unwrap_err();
    assert!(matches!(e, AccountError::Unreachable(_)), "{e:?}");
    assert!(
        got.join().unwrap().is_empty(),
        "no request reached the service"
    );
}

#[test]
fn the_public_authorities_do_not_vouch_for_a_self_signed_service() {
    let (_, port, got) = service(vec![(200, login_reply())]);
    let public = Service::at(&format!("https://127.0.0.1:{port}"), None, TIMEOUT).unwrap();
    assert!(matches!(
        public.login("kai", "a long secret"),
        Err(AccountError::Unreachable(_))
    ));
    assert!(got.join().unwrap().is_empty());
}

#[test]
fn plain_http_is_never_used() {
    let (port, server) = serve_once(200, login_reply().into_bytes(), None);
    let plain = Service::at(&format!("http://127.0.0.1:{port}"), None, TIMEOUT).unwrap();
    assert!(plain.login("kai", "a long secret").is_err());
    // Nothing was sent: let the one-shot server go with a request of its own.
    drop(
        std::net::TcpStream::connect(("127.0.0.1", port))
            .map(|mut s| s.write_all(b"GET / HTTP/1.1\r\n\r\n")),
    );
    assert!(!server.join().unwrap().body.contains("secret"));
}

/// A redirect is an answer, not a place to send the password again: each kind is refused, and
/// the service sees one request only.
#[test]
fn a_redirect_is_not_followed() {
    for status in [301, 302, 303, 307, 308] {
        let (cert, port, got) = service(vec![(status, "{}".into()), (200, login_reply())]);
        let refused = at(&cert, port).login("kai", "a long secret");
        assert!(refused.is_err(), "{status}");
        // Free the service from waiting for a second request.
        drop(std::net::TcpStream::connect(("127.0.0.1", port)));
        let got = got.join().unwrap();
        let paths: Vec<&str> = got.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["/account/login"], "{status}");
    }
}

#[test]
fn a_bad_certificate_file_is_reported() {
    assert!(matches!(
        Service::at("https://127.0.0.1:1", Some(b"not a certificate"), TIMEOUT),
        Err(AccountError::Certificate(_))
    ));
}

/// A dispatch on loopback answering once with `status` and `body`.
fn dispatch(status: u16, body: &[u8]) -> Address {
    let (port, _) = serve_once(status, body.to_vec(), None);
    format!("127.0.0.1:{port}").parse().unwrap()
}

#[test]
fn the_service_is_found_through_the_dispatch_on_the_same_host() {
    let (port, request) = serve_once(200, launcher_info(18443), None);
    let address: Address = format!("127.0.0.1:{port}").parse().unwrap();
    let service = Service::find(&address, None, TIMEOUT).unwrap();
    assert_eq!(service.base(), "https://127.0.0.1:18443");
    assert!(
        request
            .join()
            .unwrap()
            .line
            .starts_with("GET /bugfield/launcher ")
    );
}

#[test]
fn the_dispatch_names_the_account_port_and_the_update_files() {
    let info = ServerInfo::fetch(&dispatch(200, &launcher_info(18443)), TIMEOUT).unwrap();
    assert_eq!(
        info,
        ServerInfo {
            account_port: Some(18443),
            updates: UPDATES.into(),
            events: Vec::new(),
        }
    );
    // Update files on any web address, the server's own included.
    for updates in ["http://127.0.0.1:18881/Resources", "https://u.example/R"] {
        let body = json!({"account_port": 1, "updates": updates}).to_string();
        let info = ServerInfo::fetch(&dispatch(200, body.as_bytes()), TIMEOUT).unwrap();
        assert_eq!(info.updates, updates);
    }
}

#[test]
fn a_dispatch_without_accounts_still_names_its_update_files() {
    for body in [
        json!({"account_port": null, "updates": UPDATES}),
        json!({"updates": UPDATES}),
    ] {
        let address = dispatch(200, body.to_string().as_bytes());
        let info = ServerInfo::fetch(&address, TIMEOUT).unwrap();
        assert_eq!((info.account_port, info.updates.as_str()), (None, UPDATES));
        assert!(matches!(
            Service::of(&address, &info, None, TIMEOUT),
            Err(AccountError::NoService)
        ));
    }
}

#[test]
fn a_dispatch_without_the_launcher_answer_or_with_a_bad_one_is_reported() {
    assert!(matches!(
        Service::find(&dispatch(404, b""), None, TIMEOUT),
        Err(AccountError::NoService)
    ));
    for (status, body) in [
        (
            200,
            json!({"account_port": 0, "updates": UPDATES}).to_string(),
        ),
        (
            200,
            json!({"account_port": 70000, "updates": UPDATES}).to_string(),
        ),
        (
            200,
            json!({"account_port": "18443", "updates": UPDATES}).to_string(),
        ),
        (200, json!({"account_port": 18443}).to_string()),
        (
            200,
            json!({"account_port": 18443, "updates": ""}).to_string(),
        ),
        (
            200,
            json!({"account_port": 18443, "updates": "ftp://u.example/R"}).to_string(),
        ),
        (
            200,
            json!({"account_port": 18443, "updates": 7}).to_string(),
        ),
        (200, "{}".to_owned()),
        (200, "junk".to_owned()),
        (500, String::from_utf8(launcher_info(18443)).unwrap()),
        (302, String::new()),
    ] {
        assert!(
            matches!(
                ServerInfo::fetch(&dispatch(status, body.as_bytes()), TIMEOUT),
                Err(AccountError::Reply(_))
            ),
            "{status} {body}"
        );
    }
    let closed: Address = "127.0.0.1:1".parse().unwrap();
    assert!(matches!(
        Service::find(&closed, None, TIMEOUT),
        Err(AccountError::Unreachable(_))
    ));
}

/// Adding or checking a server asks its dispatch how players log in there.
#[test]
fn a_server_takes_the_bugfield_login_only_with_an_account_service() {
    let find = |status, body: &[u8]| ServerLogin::find(&dispatch(status, body), TIMEOUT);
    assert_eq!(find(200, &launcher_info(18443)), Ok(ServerLogin::Bugfield));
    for body in [
        json!({"account_port": null, "updates": UPDATES}),
        json!({"updates": UPDATES}),
    ] {
        assert_eq!(
            find(200, body.to_string().as_bytes()),
            Ok(ServerLogin::Game),
            "{body}"
        );
    }
    // No /bugfield/launcher at all: any other OverField dispatch.
    assert_eq!(find(404, b""), Ok(ServerLogin::Game));
    // A bad answer or no answer says nothing.
    for (status, body) in [(500, &b"oops"[..]), (200, b"junk"), (302, b"")] {
        assert!(
            matches!(find(status, body), Err(AccountError::Reply(_))),
            "{status}"
        );
    }
    let closed: Address = "127.0.0.1:1".parse().unwrap();
    assert!(matches!(
        ServerLogin::find(&closed, TIMEOUT),
        Err(AccountError::Unreachable(_))
    ));
}

fn login(name: &str) -> Login {
    Login {
        uid: "1".into(),
        name: name.into(),
        device: format!("device-{name}"),
    }
}

#[test]
fn logins_are_kept_per_server() {
    let (a, b): (Address, Address) = (
        "a.example".parse().unwrap(),
        "b.example:7000".parse().unwrap(),
    );
    let mut logins = Logins::default();
    assert_eq!(logins.get(&a), None);
    assert_eq!(logins.set(&a, login("kai")), None);
    assert_eq!(logins.set(&b, login("ren")), None);
    // The same account (uid) logging in again replaces its earlier login, handed back.
    assert_eq!(logins.set(&a, login("kai2")), Some(login("kai")));
    assert_eq!(logins.get(&a), Some(&login("kai2")), "replaced");
    assert_eq!(logins.accounts(&a).count(), 1);
    assert_eq!(logins.get(&b), Some(&login("ren")));
    assert_eq!(logins.remove(&a), Some(login("kai2")));
    assert_eq!(logins.remove(&a), None);
    assert_eq!(logins.get(&b), Some(&login("ren")));
}

fn account(uid: &str, name: &str) -> Login {
    Login {
        uid: uid.into(),
        name: name.into(),
        device: format!("device-{uid}"),
    }
}

fn names<'a>(accounts: impl Iterator<Item = &'a Login>) -> Vec<&'a str> {
    accounts.map(|l| l.name.as_str()).collect()
}

#[test]
fn several_accounts_stay_logged_in_on_one_server_the_last_used_current() {
    let (a, b): (Address, Address) = ("a.example".parse().unwrap(), "b.example".parse().unwrap());
    let mut logins = Logins::default();
    logins.set(&a, account("1", "kai"));
    logins.set(&b, account("1", "kai on b"));
    logins.set(&a, account("2", "ren"));
    logins.set(&a, account("3", "mio"));
    assert_eq!(names(logins.accounts(&a)), ["mio", "ren", "kai"]);
    assert_eq!(logins.get(&a), Some(&account("3", "mio")));
    // Switching makes another current and keeps everyone logged in; no other server moves.
    assert!(logins.switch(&a, "1"));
    assert_eq!(names(logins.accounts(&a)), ["kai", "mio", "ren"]);
    assert_eq!(names(logins.accounts(&b)), ["kai on b"]);
    // Switching to the current one, or to an account not logged in here, changes nothing.
    assert!(logins.switch(&a, "1"));
    assert!(!logins.switch(&a, "9"));
    assert!(!logins.switch(&b, "2"));
    assert_eq!(names(logins.accounts(&a)), ["kai", "mio", "ren"]);
    // Logging in again as an account already here replaces only its own login.
    assert_eq!(
        logins.set(&a, account("2", "ren")),
        Some(account("2", "ren"))
    );
    assert_eq!(names(logins.accounts(&a)), ["ren", "kai", "mio"]);
    // Logging out ends the current one; the one used before it takes over.
    assert_eq!(logins.remove(&a), Some(account("2", "ren")));
    assert_eq!(logins.get(&a), Some(&account("1", "kai")));
    assert_eq!(logins.remove(&a), Some(account("1", "kai")));
    assert_eq!(logins.remove(&a), Some(account("3", "mio")));
    assert_eq!(logins.get(&a), None);
    assert_eq!(names(logins.accounts(&b)), ["kai on b"]);
}

/// A login the server no longer knows is forgotten by its device, current or not; the others
/// and other servers' stay in their order.
#[test]
fn a_login_is_forgotten_by_its_device() {
    let (a, b): (Address, Address) = ("a.example".parse().unwrap(), "b.example".parse().unwrap());
    let mut logins = Logins::default();
    logins.set(&b, account("1", "kai on b"));
    logins.set(&a, account("1", "kai"));
    logins.set(&a, account("2", "ren"));
    logins.set(&a, account("3", "mio"));

    assert_eq!(
        logins.forget(&a, "device-2"),
        Some(account("2", "ren")),
        "not current"
    );
    assert_eq!(names(logins.accounts(&a)), ["mio", "kai"]);
    assert_eq!(
        logins.forget(&a, "device-3"),
        Some(account("3", "mio")),
        "current"
    );
    assert_eq!(
        logins.get(&a),
        Some(&account("1", "kai")),
        "the one before takes over"
    );

    assert_eq!(logins.forget(&a, "device-3"), None, "already gone");
    assert_eq!(logins.forget(&a, "device-9"), None, "never here");
    assert_eq!(
        logins.forget(&"c.example".parse().unwrap(), "device-1"),
        None,
        "another server's device"
    );
    assert_eq!(
        names(logins.accounts(&b)),
        ["kai on b"],
        "same device name, other server"
    );
    assert_eq!(logins.forget(&a, "device-1"), Some(account("1", "kai")));
    assert_eq!(logins.get(&a), None);
    assert_eq!(names(logins.accounts(&b)), ["kai on b"]);
}

#[test]
fn several_accounts_come_back_in_their_order_and_an_older_file_still_reads() {
    let dir = scratch("logins-several");
    let path = dir.join("logins.toml");
    let a: Address = "a.example".parse().unwrap();
    let mut logins = Logins::default();
    logins.set(&a, account("1", "kai"));
    logins.set(&a, account("2", "ren"));
    logins.save(&path).unwrap();
    let back = Logins::load(&path);
    assert_eq!(back, logins);
    assert_eq!(names(back.accounts(&a)), ["ren", "kai"]);
    // A file written with one login per server: that login is the current one.
    std::fs::write(
        &path,
        "[[login]]\nserver = \"a.example:18881\"\nuid = \"1\"\nname = \"kai\"\ndevice = \"d\"\n",
    )
    .unwrap();
    let old = Logins::load(&path);
    assert_eq!(old.get(&a).map(|l| l.name.as_str()), Some("kai"));
    assert_eq!(old.accounts(&a).count(), 1);
}

#[test]
fn saved_logins_come_back_and_only_this_user_may_read_them() {
    let dir = scratch("logins");
    let path = dir.join("data/logins.toml");
    let a: Address = "a.example".parse().unwrap();
    let mut logins = Logins::default();
    logins.set(&a, login("kai"));
    logins.save(&path).unwrap();
    assert_eq!(Logins::load(&path), logins);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    // Saved again over an older file, it stays private.
    logins.set(&a, login("ren"));
    logins.save(&path).unwrap();
    assert_eq!(Logins::load(&path).get(&a), Some(&login("ren")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn missing_or_broken_logins_mean_logging_in_again() {
    let dir = scratch("logins-broken");
    assert_eq!(Logins::load(&dir.join("none.toml")), Logins::default());
    let broken = dir.join("broken.toml");
    std::fs::write(&broken, "login = 5").unwrap();
    assert_eq!(Logins::load(&broken), Logins::default());
}

#[test]
fn only_this_pc_and_private_networks_are_local() {
    use launcher_model::account::is_local;
    for local in [
        "localhost",
        "LOCALHOST",
        "127.0.0.1",
        "127.1.2.3",
        "10.0.0.5",
        "172.16.0.1",
        "172.31.255.254",
        "192.168.1.20",
        "169.254.10.10",
    ] {
        assert!(is_local(local), "{local}");
    }
    for public in [
        "8.8.8.8",
        "172.15.0.1",
        "172.32.0.1",
        "192.169.0.1",
        "100.64.0.1",
        "play.example.net",
        "localhost.example.net",
        "my-pc.lan",
        "127.0.0.1.example.net",
    ] {
        assert!(!is_local(public), "{public}");
    }
}

#[test]
fn the_local_certificate_is_trusted_for_a_local_server() {
    let (cert, port, got) = service(vec![(200, login_reply())]);
    let (dispatch, _) = serve_once(200, launcher_info(port), None);
    let local: Address = format!("127.0.0.1:{dispatch}").parse().unwrap();
    let service = Service::find(&local, Some(cert.as_bytes()), TIMEOUT).unwrap();
    assert_eq!(service.login("kai", "a long secret").unwrap().name, "Kai");
    assert_eq!(got.join().unwrap().len(), 1);
}

#[test]
fn a_chosen_file_must_be_a_certificate() {
    use launcher_model::account::check_ca;
    let (cert, _, _) = service(Vec::new());
    assert_eq!(check_ca(cert.as_bytes()), Ok(()));
    assert!(matches!(
        check_ca(b"not a certificate"),
        Err(AccountError::Certificate(_))
    ));
    assert!(matches!(check_ca(b""), Err(AccountError::Certificate(_))));
}

#[test]
fn the_local_certificate_is_not_trusted_for_a_server_by_name() {
    // A name (here one that may resolve to this PC) is never local: its account service is
    // checked against the public authorities even with a local certificate passed, so the
    // self-signed service is refused before any password goes.
    let (cert, port, got) = service(vec![(200, login_reply())]);
    let (dispatch, _) = serve_once(200, launcher_info(port), None);
    let named: Address = format!("localhost.localdomain:{dispatch}").parse().unwrap();
    let tried = Service::find(&named, Some(cert.as_bytes()), TIMEOUT)
        .and_then(|service| service.login("kai", "a long secret"));
    assert!(tried.is_err());
    // Unblock the service if nothing reached it.
    drop(std::net::TcpStream::connect(("127.0.0.1", port)));
    assert!(got.join().unwrap().is_empty(), "no password sent");
}

// What a server serves.

fn served(answer: serde_json::Value) -> Served {
    let (port, _) = serve_once(200, answer.to_string().into_bytes(), None);
    Served::ask(&Address::new("127.0.0.1", port).unwrap(), "b", TIMEOUT).unwrap()
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

#[test]
fn what_a_server_serves_is_asked_as_the_game_asks() {
    let (port, request) = serve_once(200, hot_update("2026-10-24-12-00-58_2026-11-25"), None);
    let address = Address::new("127.0.0.1", port).unwrap();
    assert_eq!(
        Served::ask(&address, "2026-10-24-12-00-58", TIMEOUT),
        Ok(Served {
            build: some("2026-10-24-12-00-58"),
            content: some("2026-11-25"),
            updates: None,
        })
    );
    let request = request.join().unwrap();
    assert!(
        request
            .line
            .starts_with("POST /dispatch/client_hot_update ")
    );
    assert!(
        request
            .headers
            .iter()
            .any(|h| h.eq_ignore_ascii_case("content-type: application/x-www-form-urlencoded"))
    );
    assert_eq!(request.body, "version=2026-10-24-12-00-58&os=0");
}

#[test]
fn the_answer_is_read_in_its_parts() {
    // The build alone, or with an empty content part.
    assert_eq!(
        served(json!({"currentVersion": "b1"})),
        Served {
            build: some("b1"),
            ..Served::default()
        }
    );
    assert_eq!(served(json!({"currentVersion": "b1_"})).content, None);
    // Only the first `_` splits.
    assert_eq!(
        served(json!({"currentVersion": "b1_c_2"})).content,
        some("c_2")
    );
    // Nothing named, or not as text.
    assert_eq!(served(json!({"status": true})), Served::default());
    assert_eq!(
        served(json!({"currentVersion": 7, "hotOssUrl": 8})),
        Served::default()
    );
    // The update address: the first http(s) one of the game's list, no closing slash.
    for (list, want) in [
        (
            "http://u.example/Resources",
            some("http://u.example/Resources"),
        ),
        (
            "https://u.example/Resources/",
            some("https://u.example/Resources"),
        ),
        (
            "https://a.example/R;http://b.example/R",
            some("https://a.example/R"),
        ),
        (
            "ftp://a.example/R; http://b.example/R",
            some("http://b.example/R"),
        ),
        ("file:///etc", None),
        ("", None),
    ] {
        assert_eq!(served(json!({"hotOssUrl": list})).updates, want, "{list}");
    }
}

#[test]
fn what_a_server_serves_that_cannot_be_asked_is_an_error() {
    // Nothing listens on the port any more.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let address = Address::new("127.0.0.1", port).unwrap();
    assert!(matches!(
        Served::ask(&address, "b", TIMEOUT),
        Err(AccountError::Unreachable(_))
    ));
    // A redirect is not followed: the answer must come from the chosen server.
    let (port, _) = serve_once(302, Vec::new(), None);
    let address = Address::new("127.0.0.1", port).unwrap();
    assert!(matches!(
        Served::ask(&address, "b", TIMEOUT),
        Err(AccountError::Reply(_))
    ));
    // An answer that is not JSON.
    let (port, _) = serve_once(200, b"<html>".to_vec(), None);
    let address = Address::new("127.0.0.1", port).unwrap();
    assert!(matches!(
        Served::ask(&address, "b", TIMEOUT),
        Err(AccountError::Reply(_))
    ));
}

/// After a password change the account's new device takes the old one's place among the
/// server's accounts, current or not; a device no longer kept (on that server) changes nothing
/// and hands the new login back.
#[test]
fn a_new_device_replaces_the_old_one_in_its_place() {
    let (a, b): (Address, Address) = ("a.example".parse().unwrap(), "b.example".parse().unwrap());
    let mut logins = Logins::default();
    logins.set(&b, account("1", "kai on b"));
    logins.set(&a, account("1", "kai"));
    logins.set(&a, account("2", "ren"));
    let renewed = Login {
        device: "new device-1".into(),
        ..account("1", "kai")
    };

    assert_eq!(logins.replace(&a, "device-1", renewed.clone()), Ok(()));
    assert_eq!(logins.get(&a), Some(&account("2", "ren")), "still current");
    assert_eq!(
        logins.accounts(&a).collect::<Vec<_>>(),
        [&account("2", "ren"), &renewed],
        "in kai's place, once"
    );
    assert_eq!(
        logins.get(&b),
        Some(&account("1", "kai on b")),
        "the same device name on another server is untouched"
    );

    let current = Login {
        device: "new device-2".into(),
        ..account("2", "ren")
    };
    assert_eq!(logins.replace(&a, "device-2", current.clone()), Ok(()));
    assert_eq!(
        logins.get(&a),
        Some(&current),
        "the current one stays current"
    );

    let stray = Login {
        device: "stray".into(),
        ..account("1", "kai")
    };
    for (server, device) in [
        (&a, "device-1"),
        (&a, "device-9"),
        (&"c.example".parse().unwrap(), "device-1"),
    ] {
        assert_eq!(
            logins.replace(server, device, stray.clone()),
            Err(stray.clone()),
            "{server} {device}"
        );
    }
    assert_eq!(logins.accounts(&a).count(), 2, "nothing added");
}

#[test]
fn forgetting_a_server_drops_all_its_logins_and_keeps_the_others() {
    let account = |name: &str, uid: &str| Login {
        uid: uid.into(),
        ..login(name)
    };
    let (a, b): (Address, Address) = ("a.example".parse().unwrap(), "b.example".parse().unwrap());
    let mut logins = Logins::default();
    logins.set(&a, account("kai", "1"));
    logins.set(&b, login("ren"));
    logins.set(&a, account("mia", "2"));
    assert_eq!(
        logins.forget_server(&a),
        [account("mia", "2"), account("kai", "1")],
        "every login on it, current first"
    );
    assert_eq!(logins.accounts(&a).count(), 0);
    assert_eq!(logins.get(&b), Some(&login("ren")));
    assert!(
        logins.forget_server(&a).is_empty(),
        "nothing left the second time"
    );
    assert!(
        logins
            .forget_server(&"c.example".parse().unwrap())
            .is_empty(),
        "a server with no logins"
    );
    assert_eq!(logins.get(&b), Some(&login("ren")));
}
