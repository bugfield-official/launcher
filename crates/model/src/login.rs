//! The login page's state: logging in or creating an account, while the request is out (and for
//! which server), and why the last one failed. The fields' text stays in the window; the
//! password is never kept here, and the window empties its field when the page is left or
//! another server is chosen.

use launcher_core::Address;

use crate::account::AccountError;
use crate::i18n::Text;
use crate::msg;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    LogIn,
    Register,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoginForm {
    mode: Mode,
    /// The server the request out is for.
    asking: Option<Address>,
    error: Option<Text>,
}

/// What the page does with an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answered {
    /// The login worked and the page still shows the server it was for: on to Home.
    GoHome,
    /// Nothing more: a failure is shown on the form, or the player has moved on (another page
    /// or server) and the answer takes them nowhere.
    Stay,
}

impl LoginForm {
    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn is_busy(&self) -> bool {
        self.asking.is_some()
    }

    pub fn error(&self) -> Option<&Text> {
        self.error.as_ref()
    }

    /// Between logging in and creating an account; not while a request is out.
    pub fn switch_mode(&mut self) {
        if self.is_busy() {
            return;
        }
        self.mode = match self.mode {
            Mode::LogIn => Mode::Register,
            Mode::Register => Mode::LogIn,
        };
        self.error = None;
    }

    /// The form is sent to `server` with these fields, unless one is empty, the repeated
    /// password differs (creating an account; `repeat` is not asked when logging in) or a
    /// request is out. On `true` the request may go.
    pub fn submit(&mut self, server: &Address, name: &str, password: &str, repeat: &str) -> bool {
        if self.is_busy() {
            return false;
        }
        let refused = match self.mode {
            _ if name.trim().is_empty() || password.is_empty() => Some(self.fill_in()),
            Mode::Register if repeat.is_empty() => Some(self.fill_in()),
            Mode::Register if repeat != password => Some(msg::passwords_differ()),
            _ => None,
        };
        if let Some(refused) = refused {
            self.error = Some(refused);
            return false;
        }
        self.asking = Some(server.clone());
        self.error = None;
        true
    }

    /// The request's answer, the page now showing the form for `showing` (`None`: another
    /// page). On success the form starts over, ready for another server; a failure is shown
    /// only while the form still shows the server it was for.
    pub fn answered<T>(
        &mut self,
        showing: Option<&Address>,
        result: &Result<T, AccountError>,
    ) -> Answered {
        let still_here = self.asking.is_some() && self.asking.as_ref() == showing;
        self.asking = None;
        match result {
            Ok(_) => {
                *self = LoginForm::default();
                if still_here {
                    Answered::GoHome
                } else {
                    Answered::Stay
                }
            }
            Err(e) => {
                if still_here {
                    self.error = Some(e.text());
                }
                Answered::Stay
            }
        }
    }

    /// The form leaves the screen: its error goes, its mode stays (a request out goes on).
    pub fn leave(&mut self) {
        self.error = None;
    }

    fn fill_in(&self) -> Text {
        match self.mode {
            Mode::LogIn => msg::login_fill_in(),
            Mode::Register => msg::register_fill_in(),
        }
    }

    pub fn title(&self, server: &str) -> Text {
        match self.mode {
            Mode::LogIn => msg::login_title(server),
            Mode::Register => msg::register_title(server),
        }
    }

    pub fn submit_label(&self) -> Text {
        match (self.is_busy(), self.mode) {
            (true, _) => msg::logging_in(),
            (false, Mode::LogIn) => msg::log_in(),
            (false, Mode::Register) => msg::create_account(),
        }
    }

    pub fn switch_label(&self) -> Text {
        match self.mode {
            Mode::LogIn => msg::to_register(),
            Mode::Register => msg::to_login(),
        }
    }
}
