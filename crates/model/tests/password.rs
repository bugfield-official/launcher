//! The Change password page's state.

use launcher_core::Address;
use launcher_model::account::AccountError;
use launcher_model::login::Answered;
use launcher_model::msg;
use launcher_model::password::{PasswordForm, Whose};

fn kai() -> Whose {
    Whose {
        server: "global.example.net".parse().unwrap(),
        uid: "1000002".into(),
    }
}

/// Another account on the same server.
fn mio() -> Whose {
    Whose {
        uid: "1000003".into(),
        ..kai()
    }
}

/// The same account number on another server: another account.
fn elsewhere() -> Whose {
    Whose {
        server: "other.example.net:7000".parse::<Address>().unwrap(),
        ..kai()
    }
}

const CURRENT: &str = "a long secret";
const NEW: &str = "a new long secret";

fn refused(code: &str) -> Result<(), AccountError> {
    Err(AccountError::Refused(code.into()))
}

#[test]
fn it_starts_free_with_nothing_to_say() {
    let form = PasswordForm::default();
    assert!(!form.is_busy());
    assert_eq!(form.error(), None);
    assert_eq!(form.submit_label(), msg::change_password());
}

/// All three fields must be filled in; nothing is sent otherwise.
#[test]
fn empty_fields_are_not_sent() {
    for (current, new, repeat) in [
        ("", NEW, NEW),
        (CURRENT, "", NEW),
        (CURRENT, NEW, ""),
        (CURRENT, "", ""),
        ("", "", ""),
    ] {
        let mut form = PasswordForm::default();
        assert!(
            !form.submit(kai(), current, new, repeat),
            "{current:?} {new:?} {repeat:?}"
        );
        assert_eq!(form.error(), Some(&msg::password_fill_in()));
        assert!(!form.is_busy());
    }
}

/// The new password must be typed the same twice, letter case and spaces included.
#[test]
fn the_new_password_must_be_the_same_twice() {
    for repeat in [
        "a new long secreT",
        "a new long secret ",
        " a new long secret",
        CURRENT,
    ] {
        let mut form = PasswordForm::default();
        assert!(!form.submit(kai(), CURRENT, NEW, repeat), "{repeat:?}");
        assert_eq!(form.error(), Some(&msg::passwords_differ()));
        assert!(!form.is_busy());
    }
}

/// The new password's own rules (length, not the name) are the server's to judge, and so is
/// giving the current password again: the form sends them.
#[test]
fn the_rules_of_the_new_password_are_left_to_the_server() {
    for new in ["short", CURRENT, "kai"] {
        let mut form = PasswordForm::default();
        assert!(form.submit(kai(), CURRENT, new, new), "{new:?}");
    }
}

#[test]
fn one_request_at_a_time() {
    let mut form = PasswordForm::default();
    assert!(form.submit(kai(), CURRENT, NEW, NEW));
    assert!(form.is_busy());
    assert_eq!(form.error(), None);
    assert_eq!(form.submit_label(), msg::changing_password());
    assert!(!form.submit(kai(), CURRENT, NEW, NEW), "already sent");
    assert!(
        !form.submit(mio(), CURRENT, NEW, NEW),
        "nor for another account"
    );
    assert!(
        !form.submit(kai(), "", "", ""),
        "nor checked while one is out"
    );
    assert_eq!(form.error(), None);
}

/// A refusal shows in the service's own words, and the form can be sent again; a refusal
/// put right on the form clears the error.
#[test]
fn a_refusal_shows_and_the_form_can_be_sent_again() {
    for (code, text) in [
        ("wrong-password", msg::account_wrong_password()),
        ("bad-password", msg::account_bad_password()),
        ("too-many-attempts", msg::account_too_many()),
        ("busy", msg::account_busy()),
        ("bad-device", msg::account_logged_out()),
    ] {
        let mut form = PasswordForm::default();
        form.submit(kai(), CURRENT, NEW, NEW);
        assert_eq!(form.answered(Some(&kai()), &refused(code)), Answered::Stay);
        assert!(!form.is_busy());
        assert_eq!(form.error(), Some(&text), "{code}");
        assert!(form.submit(kai(), CURRENT, NEW, NEW));
        assert_eq!(form.error(), None);
    }
}

#[test]
fn success_on_the_same_page_goes_home_and_starts_the_form_over() {
    let mut form = PasswordForm::default();
    form.submit(kai(), "wrong", NEW, NEW);
    form.answered(Some(&kai()), &refused("wrong-password"));
    form.submit(kai(), CURRENT, NEW, NEW);
    assert_eq!(form.answered(Some(&kai()), &Ok(())), Answered::GoHome);
    assert_eq!(form, PasswordForm::default());
}

/// The player moved on while the request was out (another page, or the page now for another
/// account or server): a success takes them nowhere, a failure is not shown there, and either
/// way the form is free again.
#[test]
fn an_answer_after_the_player_moved_on_takes_them_nowhere() {
    for showing in [None, Some(mio()), Some(elsewhere())] {
        let mut form = PasswordForm::default();
        form.submit(kai(), CURRENT, NEW, NEW);
        assert_eq!(
            form.answered(showing.as_ref(), &Ok(())),
            Answered::Stay,
            "{showing:?}"
        );
        assert_eq!(form, PasswordForm::default());

        form.submit(kai(), CURRENT, NEW, NEW);
        let answered = form.answered(showing.as_ref(), &refused("wrong-password"));
        assert_eq!(answered, Answered::Stay);
        assert_eq!(form.error(), None, "{showing:?}");
        assert!(!form.is_busy());
    }
}

/// Back on the same account's page before the answer: it lands as if never left.
#[test]
fn an_answer_after_coming_back_lands_as_usual() {
    let mut form = PasswordForm::default();
    form.submit(kai(), CURRENT, NEW, NEW);
    form.leave();
    let answered = form.answered(Some(&kai()), &refused("wrong-password"));
    assert_eq!(answered, Answered::Stay);
    assert_eq!(form.error(), Some(&msg::account_wrong_password()));
}

#[test]
fn an_answer_with_nothing_asked_takes_no_one_anywhere() {
    let mut form = PasswordForm::default();
    assert_eq!(form.answered(Some(&kai()), &Ok(())), Answered::Stay);
    assert_eq!(form, PasswordForm::default());
}

#[test]
fn leaving_drops_the_error_but_not_a_request_in_flight() {
    let mut form = PasswordForm::default();
    form.submit(kai(), "", "", "");
    form.leave();
    assert_eq!(form.error(), None);
    form.submit(kai(), CURRENT, NEW, NEW);
    form.leave();
    assert!(form.is_busy());
}
