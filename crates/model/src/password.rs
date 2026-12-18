//! The Change password page's state: for which account the request is out, and why the last one
//! failed. The page is for the chosen server's current account; the three fields' text stays in
//! the window, which empties them when the page is left. No password is ever kept here.

use launcher_core::Address;

use crate::account::AccountError;
use crate::i18n::Text;
use crate::login::Answered;
use crate::msg;

/// The account a change is for: its server and its uid there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Whose {
    pub server: Address,
    pub uid: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasswordForm {
    /// The account the request out is for.
    asking: Option<Whose>,
    error: Option<Text>,
}

impl PasswordForm {
    pub fn is_busy(&self) -> bool {
        self.asking.is_some()
    }

    pub fn error(&self) -> Option<&Text> {
        self.error.as_ref()
    }

    /// The change for `whose` is sent with these fields, unless one is empty, the repeated new
    /// password differs, or a request is out. On `true` the request may go. The new password's
    /// own rules are the server's to check.
    pub fn submit(&mut self, whose: Whose, current: &str, new: &str, repeat: &str) -> bool {
        if self.is_busy() {
            return false;
        }
        if current.is_empty() || new.is_empty() || repeat.is_empty() {
            self.error = Some(msg::password_fill_in());
            return false;
        }
        if new != repeat {
            self.error = Some(msg::passwords_differ());
            return false;
        }
        self.asking = Some(whose);
        self.error = None;
        true
    }

    /// The request's answer, the page now showing the form for `showing` (`None`: another
    /// page). On success the form starts over; [`Answered::GoHome`] only while it still shows
    /// the account it was for. A failure is shown only there too.
    pub fn answered<T>(
        &mut self,
        showing: Option<&Whose>,
        result: &Result<T, AccountError>,
    ) -> Answered {
        let still_here = self.asking.is_some() && self.asking.as_ref() == showing;
        self.asking = None;
        match result {
            Ok(_) => {
                *self = PasswordForm::default();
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

    /// The form leaves the screen: its error goes (a request out goes on).
    pub fn leave(&mut self) {
        self.error = None;
    }

    pub fn submit_label(&self) -> Text {
        if self.is_busy() {
            msg::changing_password()
        } else {
            msg::change_password()
        }
    }
}
