//! The login page, for logging in to the chosen server or creating an account on it (using
//! form.rs's panel).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, div, px};
use launcher_model::login::Mode;
use launcher_model::msg;

use crate::app::Launcher;

impl Launcher {
    pub(crate) fn render_login(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let form = &self.login_form;
        let server = self
            .home
            .selected()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let registering = form.mode() == Mode::Register;
        let busy = form.is_busy();
        let panel = self
            .form_panel()
            .child(self.form_title(&form.title(&server)))
            .child(self.form_field(
                registering.then(msg::account_name_hint).as_ref(),
                &self.login_name,
            ))
            .child(self.form_field(
                registering.then(msg::password_hint).as_ref(),
                &self.login_password,
            ))
            .when(registering, |d| {
                d.child(self.form_field(None, &self.login_repeat))
            })
            .when_some(form.error(), |d, error| {
                d.child(self.form_line(error, 13., p.error))
            })
            .child(
                div().relative().child(
                    self.form_submit("login-submit", &form.submit_label(), busy)
                        .on_click(cx.listener(|this, _, window, cx| this.submit_login(window, cx))),
                ),
            )
            .child(
                div().relative().flex().justify_center().child(
                    self.form_link("login-switch", &form.switch_label(), busy)
                        .on_click(cx.listener(|this, _, _, cx| this.switch_login_mode(cx))),
                ),
            )
            .child(
                self.form_line(&msg::old_uid(), 12., p.muted)
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(p.divider),
            );
        self.form_page(panel, "login-enter")
    }
}
