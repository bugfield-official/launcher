//! The Change password page, for the chosen server's current account (using form.rs's
//! panel): the current password, the new one twice, and a note that the account's other
//! devices are logged out.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, div};
use launcher_model::msg;

use crate::app::{Launcher, Page};

impl Launcher {
    pub(crate) fn render_password(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let form = &self.password_form;
        let busy = form.is_busy();
        let (name, server) = match (self.home.login(), self.home.selected()) {
            (Some(login), Some(server)) => (login.name.clone(), server.name.clone()),
            _ => Default::default(),
        };
        let panel = self
            .form_panel()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.form_title(&msg::change_password()))
                    .child(self.form_line(&msg::change_password_for(name, server), 13., p.muted)),
            )
            .child(self.form_field(None, &self.password_current))
            .child(self.form_field(Some(&msg::password_hint()), &self.password_new))
            .child(self.form_field(None, &self.password_repeat))
            .when_some(form.error(), |d, error| {
                d.child(self.form_line(error, 13., p.error))
            })
            .child(self.form_line(&msg::change_password_note(), 12., p.muted))
            .child(
                div().relative().child(
                    self.form_submit("password-submit", &form.submit_label(), busy)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.submit_password(window, cx)),
                        ),
                ),
            )
            .child(
                div().relative().flex().justify_center().child(
                    self.form_link("password-cancel", &msg::cancel(), false)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.show(Page::Home, window, cx)),
                        ),
                ),
            );
        self.form_page(panel, "password-enter")
    }
}
