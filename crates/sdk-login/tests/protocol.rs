//! What the SDK login tells the game, for each thing the game asks.

use std::collections::HashMap;

use sdk_login::{Action, ENV_NAME, ENV_TOKEN, ENV_UID, Session, messages, pipe_name};
use serde_json::{Value, json};

fn session() -> Session {
    Session {
        uid: "1000002".into(),
        name: "Kai \"the\" player".into(),
        token: "ab".repeat(32),
    }
}

fn parsed(messages: Vec<String>) -> Vec<Value> {
    messages
        .iter()
        .map(|m| serde_json::from_str(m).unwrap())
        .collect()
}

#[test]
fn the_games_argument_names_the_action() {
    let cases = [
        (
            "gameName||qgpc&action||callLogin&url||https://x/?a=1&b=2",
            Action::Login,
        ),
        ("\"gameName||qgpc&action||callLogin&url||y\"", Action::Login),
        ("gameName||qgpc&action||callPay&url||y", Action::Pay),
        (
            "gameName||qgpc&action||callUserCenter",
            Action::Other("callUserCenter".into()),
        ),
        ("", Action::Login),
        ("gameName||qgpc", Action::Login),
    ];
    for (args, want) in cases {
        assert_eq!(Action::from_args(args), want, "{args}");
    }
}

#[test]
fn a_login_with_a_session_succeeds_after_init() {
    let s = session();
    assert_eq!(
        parsed(messages(&Action::Login, Some(&s))),
        [
            json!({"action": "init", "params": {}}),
            json!({"action": "loginSuccess", "params": {
                "authToken": s.token, "timeleft": "-1", "uid": "1000002",
                "userToken": s.token, "username": "Kai \"the\" player"
            }}),
        ]
    );
}

#[test]
fn without_a_session_the_login_is_cancelled() {
    assert_eq!(
        parsed(messages(&Action::Login, None))[1],
        json!({"action": "loginCancel", "params": {}})
    );
}

#[test]
fn payments_and_other_requests_are_declined() {
    let s = session();
    assert_eq!(
        parsed(messages(&Action::Pay, Some(&s)))[1],
        json!({"action": "payCancel", "params": {}})
    );
    let other = parsed(messages(&Action::Other("callUserCenter".into()), Some(&s)));
    assert_eq!(other[0]["action"], "init");
    assert_eq!(other[1], json!({"action": "loginCancel", "params": {}}));
}

#[test]
fn every_message_is_one_line_of_json() {
    for m in messages(&Action::Login, Some(&session())) {
        assert!(!m.contains('\n'), "{m}");
    }
}

fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    move |name| map.get(name).cloned()
}

#[test]
fn the_session_travels_in_the_environment() {
    let s = session();
    let env: Vec<(&str, &str)> = s.env().to_vec();
    assert_eq!(Session::from_env(env_of(&env)).as_ref(), Some(&s));
    let names: Vec<&str> = env.iter().map(|(k, _)| *k).collect();
    assert_eq!(names, [ENV_UID, ENV_NAME, ENV_TOKEN]);
}

#[test]
fn a_partial_or_odd_session_is_no_session() {
    let good = [(ENV_UID, "1000002"), (ENV_NAME, "kai"), (ENV_TOKEN, "abc")];
    assert!(Session::from_env(env_of(&good)).is_some());
    for missing in 0..3 {
        let mut some = good.to_vec();
        some.remove(missing);
        assert_eq!(Session::from_env(env_of(&some)), None, "without {missing}");
    }
    let long_uid = "1".repeat(21);
    let long_token = "a".repeat(257);
    let long_name = "n".repeat(65);
    for (name, value) in [
        (ENV_UID, ""),
        (ENV_UID, "12a"),
        (ENV_UID, long_uid.as_str()),
        (ENV_NAME, ""),
        (ENV_NAME, "a\nb"),
        (ENV_NAME, long_name.as_str()),
        (ENV_TOKEN, ""),
        (ENV_TOKEN, "has space"),
        (ENV_TOKEN, "ü"),
        (ENV_TOKEN, long_token.as_str()),
    ] {
        let mut odd = good.to_vec();
        odd.retain(|(k, _)| *k != name);
        odd.push((name, value));
        assert_eq!(Session::from_env(env_of(&odd)), None, "{name}={value:?}");
    }
    // Names may be any language.
    let mut named = good.to_vec();
    named[1] = (ENV_NAME, "名前");
    assert!(Session::from_env(env_of(&named)).is_some());
}

#[test]
fn the_pipe_is_named_after_the_game() {
    assert_eq!(pipe_name(4242), r"\\.\pipe\quickpc4242");
}
