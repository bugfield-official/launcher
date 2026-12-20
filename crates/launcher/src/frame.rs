//! The window's frame: the icon rail on the left and the title bar, both see-through over the
//! art. The title bar moves the window and holds the server pill (Home only) and the minimise
//! and close buttons.

use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, FontWeight, MouseButton, Window, WindowControlArea, div,
    linear_color_stop, linear_gradient, px, rgb, rgba,
};
use launcher_model::home::Menu;
use launcher_model::msg;
use launcher_model::status::Status;

use crate::app::{Launcher, Page};
use crate::assets;
use crate::assets::{CHECK, CHEVRON, CLOSE, GEAR, KEY, LOG_OUT, MINIMISE, PLUS, USER};
use crate::palette::{
    ACCENT, ACTIVE_FROM, ACTIVE_TO, DEV_TAG, HOVER_ON_ART, OFFLINE, ONLINE, RAIL, WHITE,
};
use crate::widgets::{icon, rise_in};

pub const RAIL_WIDTH: f32 = 48.;
pub const TITLE_HEIGHT: f32 = 52.;
/// The server pill and the window buttons beside it: one height, with a gap above and below.
pub const PILL_HEIGHT: f32 = 40.;
/// The Dev Mode tag: a small label, well under the server pill's height.
const TAG_HEIGHT: f32 = 20.;
/// Where the pill ends, for the list that opens under it.
pub const PILL_BOTTOM: f32 = (TITLE_HEIGHT + PILL_HEIGHT) / 2.;
const BUTTON: f32 = 40.;
/// The rail's gap between buttons and its room under the last one.
const RAIL_GAP: f32 = 4.;
const RAIL_BOTTOM: f32 = 8.;
/// An account's initial: in the rail, and in the account menu.
const RAIL_AVATAR: f32 = 26.;
const MENU_AVATAR: f32 = 28.;
const ACCOUNT_MENU_WIDTH: f32 = 240.;
const MENU_RISE: f32 = 8.;
/// The window buttons' gap to the right edge.
const EDGE: f32 = 6.;

impl Launcher {
    pub(crate) fn render_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(RAIL_WIDTH))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(RAIL_GAP))
            .pt(px(TITLE_HEIGHT + RAIL_GAP))
            .pb(px(RAIL_BOTTOM))
            .bg(rgba(RAIL))
            .child(self.rail_button("rail-home", assets::HOME, Page::Home, cx))
            .child(div().flex_1())
            // The account button above Settings; none where the game logs in itself.
            .children(self.home.takes_accounts().then(|| self.account_button(cx)))
            .child(self.rail_button("rail-settings", GEAR, Page::Settings, cx))
            .into_any_element()
    }

    fn rail_button(
        &self,
        id: &'static str,
        path: &'static str,
        page: Page,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        rail_shell(id, self.page == page)
            .child(icon(path, 20., rgb(WHITE)))
            .on_click(cx.listener(move |this, _, window, cx| this.show(page, window, cx)))
    }

    /// Above Settings: the account logged in on the chosen server, as its initial, which opens
    /// the account menu; without a login, a person, which opens the login page.
    fn account_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = matches!(self.page, Page::Login | Page::Password)
            || self.home.menu() == Some(Menu::Account);
        rail_shell("rail-account", active)
            .map(|d| match self.home.login() {
                Some(login) => d.child(avatar(&login.name, RAIL_AVATAR)),
                None => d.child(icon(USER, 20., rgb(WHITE))),
            })
            .on_click(cx.listener(|this, _, window, cx| {
                if this.home.login().is_some() {
                    this.toggle_menu(Menu::Account, cx);
                } else {
                    this.show(Page::Login, window, cx);
                }
            }))
    }

    /// Beside the account button: every account logged in on the chosen server, the current
    /// one ticked (a click on another switches to it, no password), then Add account,
    /// Change password and logging the current one out.
    pub(crate) fn account_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let accounts = self.home.accounts();
        let current = accounts.first().map(|l| l.name.clone()).unwrap_or_default();
        let rows = accounts.iter().enumerate().map(|(i, login)| {
            let uid = login.uid.clone();
            div()
                .id(("account", i))
                .relative()
                .h(px(44.))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(p.soft))
                .child(avatar(&login.name, MENU_AVATAR))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(i == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(login.name.clone()),
                )
                .when(i == 0, |d| d.child(icon(CHECK, 16., rgb(ONLINE))))
                .on_click(cx.listener(move |this, _, _, cx| this.switch_account(&uid, cx)))
        });
        let menu = self
            .menu_panel("account-menu")
            .w(px(ACCOUNT_MENU_WIDTH))
            .children(rows)
            .child(
                div()
                    .relative()
                    .mx(px(8.))
                    .my(px(4.))
                    .h(px(1.))
                    .bg(p.divider),
            )
            .child(
                self.menu_row("add-account", Some(PLUS), msg::add_account())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.show(Page::Login, window, cx)),
                    ),
            )
            .child(
                self.menu_row("change-password", Some(KEY), msg::change_password())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.show(Page::Password, window, cx)),
                    ),
            )
            .child(
                self.menu_row("log-out", Some(LOG_OUT), msg::log_out_of(current))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.log_out(cx);
                        // The page was for the account just logged out.
                        if this.page == Page::Password {
                            this.show(Page::Home, window, cx);
                        }
                    })),
            );
        div()
            .absolute()
            .left(px(RAIL_WIDTH + RAIL_GAP * 2.))
            // Level with the bottom of the account button, which has Settings and the rail's
            // bottom room under it.
            .bottom(px(RAIL_BOTTOM + BUTTON + RAIL_GAP))
            .child(rise_in(menu, "account-menu-enter", MENU_RISE))
    }

    /// The bar across the top: empty on the left (the logo is on Home), the server pill in the
    /// middle on Home, the window buttons on the right.
    pub(crate) fn render_title_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let buttons = div()
            .flex_1()
            .flex()
            .justify_end()
            .gap(px(2.))
            .pr(px(EDGE))
            .child(window_button("minimise", MINIMISE, WindowControlArea::Min))
            .child(window_button("close", CLOSE, WindowControlArea::Close));
        div()
            .absolute()
            .left(px(RAIL_WIDTH))
            .right_0()
            .top_0()
            .child(
                TitleBar::new()
                    .window_controls(false)
                    .h(px(TITLE_HEIGHT))
                    .bg(gpui_kit::transparent_black())
                    .border_0()
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .child(
                                // A row, so the tag is as wide as its text.
                                div()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .pl(px(12.))
                                    .gap(px(6.))
                                    .when(self.settings.dev_mode, |left| left.child(self.dev_tag()))
                                    .when_some(self.new_launcher.clone(), |left, new| {
                                        left.child(self.new_launcher_tag(&new.version, cx))
                                    }),
                            )
                            .when(self.page == Page::Home, |bar| {
                                bar.child(self.server_pill(cx))
                            })
                            .child(buttons),
                    ),
            )
            .into_any_element()
    }

    /// The chosen server: its status dot, name and region. Opens the server list.
    fn server_pill(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let (name, detail, status) = match self.home.selected() {
            Some(server) => (
                server.name.clone().into(),
                self.t(&self.home.detail(server)),
                self.home.status(&server.address),
            ),
            None => (
                self.t(&msg::no_server()),
                self.t(&msg::no_server_hint()),
                Status::Unknown,
            ),
        };
        div()
            .id("server-pill")
            .relative()
            .h(px(PILL_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pl(px(16.))
            .pr(px(14.))
            .rounded_full()
            .border_1()
            .border_color(p.line)
            .text_color(p.ink)
            .cursor_pointer()
            // The bar moves the window; the pill is a button.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.backdrop(PILL_HEIGHT / 2.))
            .child(status_dot(status))
            .child(div().font_weight(FontWeight::MEDIUM).child(name))
            .child(div().text_color(p.muted).child(detail))
            .child(icon(CHEVRON, 12., p.ink))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Servers, cx)))
    }
}

impl Launcher {
    /// "Update launcher to 0.2.0": filled like the Start button, so it is seen; a click does it,
    /// and the tag says how far it is.
    fn new_launcher_tag(&self, version: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let label = (self.launcher_coming_text()).unwrap_or_else(|| msg::new_launcher(version));
        div()
            .id("new-launcher")
            .h(px(TAG_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .px(px(8.))
            .rounded_full()
            .bg(rgb(ACCENT))
            .text_color(rgb(WHITE))
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            // The bar moves the window; the tag is a button.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.t(&label))
            .on_click(cx.listener(|this, _, _, cx| this.update_launcher(cx)))
    }

    /// "Dev Mode", always in sight while it is on: a tiny outline in the game's teal, nothing
    /// filled.
    fn dev_tag(&self) -> impl IntoElement {
        div()
            .h(px(TAG_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .px(px(8.))
            .rounded_full()
            .border_1()
            .border_color(rgb(DEV_TAG))
            .text_color(rgb(DEV_TAG))
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.t(&msg::dev_mode()))
    }
}

/// An account's initial in a round teal badge.
fn avatar(name: &str, size: f32) -> impl IntoElement {
    let initial = name.chars().next().map(|c| c.to_uppercase().to_string());
    div()
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgb(ACCENT))
        .text_color(rgb(WHITE))
        .text_size(px(size / 2.))
        .font_weight(FontWeight::BOLD)
        .children(initial)
}

/// A rail button's square: the gradient while its page or menu is the one shown, a light
/// hover otherwise.
fn rail_shell(id: &'static str, active: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .when(active, |d| {
            d.bg(linear_gradient(
                135.,
                linear_color_stop(rgb(ACTIVE_FROM), 0.),
                linear_color_stop(rgb(ACTIVE_TO), 1.),
            ))
        })
        .when(!active, |d| d.hover(|s| s.bg(rgba(HOVER_ON_ART))))
}

pub fn status_dot(status: Status) -> impl IntoElement {
    let color = match status {
        Status::Down => OFFLINE,
        Status::Up | Status::Unknown => ONLINE,
    };
    div().size(px(8.)).flex_none().rounded_full().bg(rgb(color))
}

/// Minimise or close, drawn by the launcher. On Windows the system handles them as caption
/// buttons, each covering the bar's drag area under it: of areas that overlap, the bar's would
/// be taken. Elsewhere a click does the work.
fn window_button(
    id: &'static str,
    path: &'static str,
    area: WindowControlArea,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(PILL_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .hover(|s| s.bg(rgba(HOVER_ON_ART)))
        .child(icon(path, 14., rgb(WHITE)))
        .when(cfg!(windows), |d| d.occlude().window_control_area(area))
        .when(!cfg!(windows), |d| {
            d.on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window: &mut Window, _| match area {
                WindowControlArea::Min => window.minimize_window(),
                _ => window.remove_window(),
            })
        })
}
