//! Against a running Bugfield server with its account service: `BUGFIELD_SERVER` names its
//! dispatch (`host:port`) and `BUGFIELD_SERVER_CA` the certificate its account service uses
//! (a test server's own). Without them these tests say so and pass. Each run makes a fresh
//! account.

mod common;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{SDK_LOGIN, game};
use launcher_core::testing::PROGRAM_VERSION;
use launcher_core::{Address, GameFolder};
use launcher_model::account::{AccountError, Service};
use launcher_model::launch::{NotReady, Play, get_ready};

const WAIT: Duration = Duration::from_secs(10);

fn server() -> Option<(Address, std::path::PathBuf)> {
    let (Some(address), Some(ca)) = (
        std::env::var("BUGFIELD_SERVER").ok(),
        std::env::var_os("BUGFIELD_SERVER_CA"),
    ) else {
        eprintln!("BUGFIELD_SERVER and BUGFIELD_SERVER_CA are not set: skipped");
        return None;
    };
    Some((address.parse().unwrap(), ca.into()))
}

#[test]
fn register_play_and_get_a_game_ready() {
    let Some((address, ca)) = server() else {
        return;
    };
    let pem = std::fs::read(&ca).unwrap();
    let service = Service::find(&address, Some(&pem), WAIT).unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
        % 1_000_000_000;
    let name = format!("e2e{stamp}");
    let made = service.register(&name, "a long secret").unwrap();
    assert_eq!(made.name, name);
    assert_eq!(
        service.register(&name.to_uppercase(), "a long secret"),
        Err(AccountError::Refused("name-taken".into()))
    );
    assert_eq!(
        service.login(&name, "wrong secret"),
        Err(AccountError::Refused("wrong-login".into()))
    );
    let login = service.login(&name, "a long secret").unwrap();
    assert_eq!(login.uid, made.uid);

    let root = game("real-server");
    let session = get_ready(
        Some(&root),
        Some(PROGRAM_VERSION),
        &address,
        Play::Bugfield {
            login: &login,
            sdk_login: SDK_LOGIN,
        },
        Some(&ca),
        WAIT,
    )
    .unwrap()
    .expect("a session");
    assert_eq!(
        (session.uid.as_str(), session.name.as_str()),
        (made.uid.as_str(), name.as_str())
    );
    let state = GameFolder::open(&root).unwrap().state().unwrap();
    assert_eq!(state.sdk_url, format!("http://{address}"));
    assert!(state.login_replaced);

    // Logged out, the launcher's login no longer plays, and a check says so.
    assert_eq!(service.check(&login), Ok(()));
    service.logout(&login).unwrap();
    assert!(service.check(&login).unwrap_err().logged_out());
    assert_eq!(
        get_ready(
            Some(&root),
            Some(PROGRAM_VERSION),
            &address,
            Play::Bugfield {
                login: &login,
                sdk_login: SDK_LOGIN
            },
            Some(&ca),
            WAIT
        ),
        Err(NotReady::LoggedOut)
    );
    // The other launcher (the registration's) still does.
    assert_eq!(service.check(&made), Ok(()));
    assert!(service.play(&made).is_ok());
}

/// Changing the password from one launcher against the real service: a wrong current password
/// changes nothing; the right one keeps this launcher (with a new device) and logs the other
/// out; only the new password logs in after.
#[test]
fn change_the_password_from_one_launcher() {
    let Some((address, ca)) = server() else {
        return;
    };
    let pem = std::fs::read(&ca).unwrap();
    let service = Service::find(&address, Some(&pem), WAIT).unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
        % 1_000_000_000;
    let name = format!("pw{stamp}");
    let made = service.register(&name, "a long secret").unwrap();
    let other = service.login(&name, "a long secret").unwrap();

    assert_eq!(
        service.change_password(&made, "wrong secret", "a new long secret"),
        Err(AccountError::Refused("wrong-password".into()))
    );
    assert_eq!(
        service.change_password(&made, "a long secret", "short"),
        Err(AccountError::Refused("bad-password".into()))
    );
    assert_eq!(service.check(&other), Ok(()), "nothing changed yet");

    let renewed = service
        .change_password(&made, "a long secret", "a new long secret")
        .unwrap();
    assert_eq!((&renewed.uid, &renewed.name), (&made.uid, &made.name));
    assert_ne!(renewed.device, made.device);
    assert_eq!(service.check(&renewed), Ok(()));
    assert!(service.check(&made).unwrap_err().logged_out());
    assert!(service.check(&other).unwrap_err().logged_out());
    assert_eq!(
        service.login(&name, "a long secret"),
        Err(AccountError::Refused("wrong-login".into()))
    );
    assert!(service.login(&name, "a new long secret").is_ok());
    assert!(service.play(&renewed).is_ok());
}
