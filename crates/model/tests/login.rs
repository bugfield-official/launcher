//! The login page's state.

use launcher_core::Address;
use launcher_model::account::AccountError;
use launcher_model::login::{Answered, LoginForm, Mode};
use launcher_model::msg;

fn global() -> Address {
    "global.example.net".parse().unwrap()
}

fn other() -> Address {
    "other.example.net:7000".parse().unwrap()
}

fn refused() -> Result<(), AccountError> {
    Err(AccountError::Refused("name-taken".into()))
}

#[test]
fn it_starts_on_logging_in() {
    let form = LoginForm::default();
    assert_eq!(form.mode(), Mode::LogIn);
    assert!(!form.is_busy());
    assert_eq!(form.error(), None);
    assert_eq!(form.title("Bugfield"), msg::login_title("Bugfield"));
    assert_eq!(form.submit_label(), msg::log_in());
    assert_eq!(form.switch_label(), msg::to_register());
}

#[test]
fn switching_mode_changes_the_words_and_clears_the_error() {
    let mut form = LoginForm::default();
    form.submit(&global(), "", "", "");
    assert!(form.error().is_some());
    form.switch_mode();
    assert_eq!(form.mode(), Mode::Register);
    assert_eq!(form.error(), None);
    assert_eq!(form.title("X"), msg::register_title("X"));
    assert_eq!(form.submit_label(), msg::create_account());
    assert_eq!(form.switch_label(), msg::to_login());
    form.switch_mode();
    assert_eq!(form.mode(), Mode::LogIn);
}

#[test]
fn empty_fields_are_not_sent() {
    for (name, password) in [("", "secret"), ("   ", "secret"), ("kai", ""), ("", "")] {
        let mut form = LoginForm::default();
        assert!(
            !form.submit(&global(), name, password, ""),
            "{name:?} {password:?}"
        );
        assert_eq!(form.error(), Some(&msg::login_fill_in()));
        assert!(!form.is_busy());
    }
}

#[test]
fn one_request_at_a_time() {
    let mut form = LoginForm::default();
    assert!(form.submit(&global(), "kai", "a long secret", ""));
    assert!(form.is_busy());
    assert_eq!(form.submit_label(), msg::logging_in());
    assert!(
        !form.submit(&global(), "kai", "a long secret", ""),
        "already sent"
    );
    assert!(
        !form.submit(&other(), "kai", "a long secret", ""),
        "not to another server either"
    );
    form.switch_mode();
    assert_eq!(form.mode(), Mode::LogIn, "no switching while sent");
}

#[test]
fn a_refusal_shows_and_the_form_can_be_sent_again() {
    let mut form = LoginForm::default();
    form.switch_mode();
    form.submit(&global(), "kai", "a long secret", "a long secret");
    assert_eq!(form.answered(Some(&global()), &refused()), Answered::Stay);
    assert!(!form.is_busy());
    assert_eq!(form.error(), Some(&msg::account_name_taken()));
    assert_eq!(form.mode(), Mode::Register, "stays where it was");
    assert!(form.submit(&global(), "kai2", "a long secret", "a long secret"));
}

#[test]
fn success_on_the_same_page_goes_home_and_starts_the_form_over() {
    let mut form = LoginForm::default();
    form.switch_mode();
    form.submit(&global(), "kai", "a long secret", "a long secret");
    assert_eq!(form.answered(Some(&global()), &Ok(())), Answered::GoHome);
    assert_eq!(form, LoginForm::default());
}

/// The player moved on while the request was out (another page, or another server's login
/// page): a success takes them nowhere, a failure is not shown on another server's form, and
/// either way the form is free again.
#[test]
fn an_answer_after_the_player_moved_on_takes_them_nowhere() {
    for showing in [None, Some(other())] {
        let mut form = LoginForm::default();
        form.submit(&global(), "kai", "a long secret", "");
        assert_eq!(
            form.answered(showing.as_ref(), &Ok(())),
            Answered::Stay,
            "{showing:?}"
        );
        assert_eq!(form, LoginForm::default());

        form.submit(&global(), "kai", "a long secret", "");
        assert_eq!(form.answered(showing.as_ref(), &refused()), Answered::Stay);
        assert_eq!(form.error(), None, "{showing:?}");
        assert!(!form.is_busy());
    }
}

/// Back on the same server's login page before the answer: it lands as if never left.
#[test]
fn an_answer_after_coming_back_lands_as_usual() {
    let mut form = LoginForm::default();
    form.submit(&global(), "kai", "a long secret", "");
    form.leave();
    assert_eq!(form.answered(Some(&global()), &refused()), Answered::Stay);
    assert_eq!(form.error(), Some(&msg::account_name_taken()));
}

#[test]
fn an_answer_with_nothing_asked_takes_no_one_anywhere() {
    let mut form = LoginForm::default();
    assert_eq!(form.answered(Some(&global()), &Ok(())), Answered::Stay);
}

#[test]
fn leaving_drops_the_error_but_not_a_request_in_flight() {
    let mut form = LoginForm::default();
    form.submit(&global(), "", "", "");
    form.leave();
    assert_eq!(form.error(), None);
    form.submit(&global(), "kai", "a long secret", "");
    form.leave();
    assert!(form.is_busy());
}

/// Creating an account asks for the password twice: all three fields must be filled in, and
/// the two passwords must be the same, letter case included; nothing is sent otherwise.
#[test]
fn creating_an_account_asks_for_the_password_twice() {
    let refused = [
        ("kai", "a long secret", "", msg::register_fill_in()),
        (
            "",
            "a long secret",
            "a long secret",
            msg::register_fill_in(),
        ),
        ("kai", "", "", msg::register_fill_in()),
        (
            "kai",
            "a long secret",
            "a long secreT",
            msg::passwords_differ(),
        ),
        (
            "kai",
            "a long secret",
            "a long secret ",
            msg::passwords_differ(),
        ),
        (
            "kai",
            "a long secret",
            "another secret",
            msg::passwords_differ(),
        ),
    ];
    for (name, password, repeat, error) in refused {
        let mut form = LoginForm::default();
        form.switch_mode();
        assert!(
            !form.submit(&global(), name, password, repeat),
            "{name:?} {password:?} {repeat:?}"
        );
        assert_eq!(
            form.error(),
            Some(&error),
            "{name:?} {password:?} {repeat:?}"
        );
        assert!(!form.is_busy());
    }
    let mut form = LoginForm::default();
    form.switch_mode();
    assert!(form.submit(&global(), "kai", "a long secret", "a long secret"));
    assert_eq!(form.error(), None);
}

/// Logging in has no repeated password: whatever is passed for it is not looked at.
#[test]
fn logging_in_does_not_ask_for_the_password_twice() {
    for repeat in ["", "something else"] {
        let mut form = LoginForm::default();
        assert!(
            form.submit(&global(), "kai", "a long secret", repeat),
            "{repeat:?}"
        );
    }
}

/// A form refused for a mismatch can be sent once it is put right, and switching to logging
/// in drops the error.
#[test]
fn a_mismatch_is_put_right_or_left_behind() {
    let mut form = LoginForm::default();
    form.switch_mode();
    form.submit(&global(), "kai", "a long secret", "typo");
    assert_eq!(form.error(), Some(&msg::passwords_differ()));
    assert!(form.submit(&global(), "kai", "a long secret", "a long secret"));

    let mut form = LoginForm::default();
    form.switch_mode();
    form.submit(&global(), "kai", "a long secret", "typo");
    form.switch_mode();
    assert_eq!(form.error(), None);
}
