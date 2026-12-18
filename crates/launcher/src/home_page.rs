//! The Home page over the art: the news card bottom-left, the gear and start buttons
//! bottom-right, and above everything the open menu or notice. Panels are frosted like
//! Collapse's acrylic. The news card follows Collapse's: rounded 20, with its carousel set 4
//! inside, rounded 16 and sliding in from the left.

use std::time::Duration;

use gpui_kit::component::Disableable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, AnyElement, Context, FontWeight, ImageSource, ObjectFit, div,
    ease_out_quint, img, linear_color_stop, linear_gradient, px, relative, rgb, rgba,
};
use launcher_model::home::{Menu, News, StartAction};
use launcher_model::i18n::Text;
use launcher_model::msg;

use crate::app::Launcher;
use crate::assets::{CHEVRON_LEFT, CHEVRON_RIGHT, CLOSE, DOWNLOAD, GEAR, PAUSE, PLAY, REMOVE};
use crate::frame::{PILL_BOTTOM, RAIL_WIDTH, status_dot};
use crate::palette::{ACCENT, ACCENT_HOVER, ONLINE, WHITE};
use crate::widgets::{CONTROL, fade_in, icon, rise_in, shadow, shimmer, spinner, text_field};

const MARGIN: f32 = 24.;
const CARD_WIDTH: f32 = 340.;
const CARD_RADIUS: f32 = 20.;
/// The carousel inside the card: set in by 4, rounded 16.
const CAROUSEL_INSET: f32 = 4.;
const CAROUSEL_RADIUS: f32 = 16.;
/// The carousel has the game's event banners' shape (384x126), so they fill it whole: its
/// width is the card's inside its 1px border, less the inset on both sides.
const BANNER_HEIGHT: f32 = (CARD_WIDTH - 2. - 2. * CAROUSEL_INSET) * 126. / 384.;
const ROW_HEIGHT: f32 = 30.;
const LISTED: usize = 3;
const MENU_RADIUS: f32 = 12.;
const START_WIDTH: f32 = 196.;
const BUTTON_HEIGHT: f32 = 48.;
/// The widest the line above the start button gets, then (below) the widest its text gets,
/// leaving room for the loader and the ×.
const STATUS_WIDTH: f32 = 440.;
const STATUS_TEXT_WIDTH: f32 = STATUS_WIDTH - 28. - 2. * (12. + 8.);
/// The gap between a button and the menu that opens above it.
const MENU_GAP: f32 = 8.;
/// The gap between the pill and the list that opens under it.
const LIST_GAP: f32 = 8.;
/// One sweep of the start button's fill while the game is being set up.
const SWEEP: Duration = Duration::from_millis(1400);
/// A new banner slides in from the left this far, in this long.
const SLIDE: f32 = 28.;
const SLIDE_TIME: Duration = Duration::from_millis(320);
/// How far things move as they come into view.
const RISE: f32 = 12.;
const MENU_RISE: f32 = 8.;
/// The logo top-right, under the title bar; its box keeps the logo's own shape (889 by 428).
const LOGO_TOP: f32 = 64.;
const LOGO_HEIGHT: f32 = 104.;
const LOGO_WIDTH: f32 = LOGO_HEIGHT * 889. / 428.;

impl Launcher {
    pub(crate) fn render_home(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .when_some(self.kit.logo.clone(), |page, logo| {
                page.child(
                    div()
                        .absolute()
                        .right(px(MARGIN))
                        .top(px(LOGO_TOP))
                        .child(fade_in(
                            img(logo)
                                .w(px(LOGO_WIDTH))
                                .h(px(LOGO_HEIGHT))
                                .object_fit(ObjectFit::Contain),
                            "logo-enter",
                        )),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(px(RAIL_WIDTH + MARGIN))
                    .bottom(px(MARGIN))
                    .child(rise_in(self.news_card(cx), "news-enter", RISE)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(MARGIN))
                    .bottom(px(MARGIN))
                    .child(rise_in(self.start_controls(cx), "start-enter", RISE)),
            )
            .into_any_element()
    }

    /// The news card: the carousel, then the notice list.
    fn news_card(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = self.palette();
        div()
            .relative()
            .w(px(CARD_WIDTH))
            .flex()
            .flex_col()
            .rounded(px(CARD_RADIUS))
            .border_1()
            .border_color(p.line)
            .shadow(shadow())
            .child(self.backdrop(CARD_RADIUS))
            .child(div().p(px(CAROUSEL_INSET)).child(self.carousel(cx)))
            .child(
                div()
                    .relative()
                    .px(px(14.))
                    .pt(px(6.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.muted)
                    .child(self.t(&msg::notices())),
            )
            .child(self.notice_list(cx))
    }

    /// The banners take turns: the game's events, then each notice that has a picture,
    /// sliding in from the left; dots top-left, arrows while the pointer is on it.
    fn carousel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.home.banners().len();
        let current = self.home.banner_index();
        let shown = self.home.banner();
        let own_picture = shown
            .and_then(|s| s.picture())
            .and_then(|url| self.pictures.get(url))
            .cloned();
        // The banner's own picture on its way: a shimmer, not the kit's art and title.
        let loading = shown
            .and_then(|s| s.picture())
            .is_some_and(|url| self.picture_pending(url));
        // A banner's own picture is shown whole (the game's event banners are 3:1 strips,
        // notices' pictures wider still); the kit's art is made for the frame and fills it.
        let fit = if own_picture.is_some() {
            ObjectFit::Contain
        } else {
            ObjectFit::Cover
        };
        let picture: Option<ImageSource> = own_picture.clone().map(Into::into).or_else(|| {
            self.kit
                .banner_art
                .clone()
                .filter(|_| !loading)
                .map(Into::into)
        });
        // A banner's own picture carries its own text; over the kit's art goes the banner's
        // title, or the server's name when there is no banner.
        let title = match (shown, &own_picture) {
            (Some(_), Some(_)) => None,
            (Some(slide), None) => Some(slide.title().to_owned()),
            (None, _) => self.home.selected().map(|s| s.name.clone()),
        }
        .filter(|title| !loading && !title.is_empty());
        // Slides in again when the banner changes or its own picture arrives.
        let picture_key = current * 2 + usize::from(own_picture.is_some());
        let open = shown.is_some();
        div()
            .id("carousel")
            .relative()
            .h(px(BANNER_HEIGHT))
            .rounded(px(CAROUSEL_RADIUS))
            .overflow_hidden()
            .bg(rgb(0x304258))
            .shadow(shadow())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.hover_banner(*hovered, cx)))
            .when(loading, |d| d.child(shimmer()))
            .when_some(picture, |d, picture| {
                d.child(
                    img(picture)
                        .size_full()
                        .rounded(px(CAROUSEL_RADIUS))
                        .object_fit(fit)
                        .with_animation(
                            ("banner-picture", picture_key),
                            Animation::new(SLIDE_TIME).with_easing(ease_out_quint()),
                            |picture, t| picture.opacity(t).relative().left(px(-SLIDE * (1. - t))),
                        ),
                )
            })
            .when(open, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.open_banner(cx)))
            })
            .when_some(title, |d, title| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(64.))
                        .flex()
                        .items_end()
                        .px(px(14.))
                        .pb(px(10.))
                        .rounded_b(px(CAROUSEL_RADIUS))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(rgba(0x00000000), 0.),
                            linear_color_stop(rgba(0x0000008c), 1.),
                        ))
                        .text_color(rgb(WHITE))
                        .text_size(px(17.))
                        .font_weight(FontWeight::BOLD)
                        .child(div().truncate().child(title)),
                )
            })
            .when(count > 1, |d| {
                d.child(self.carousel_dots(count, current, cx))
                    .when(self.banner_hovered, |d| {
                        d.child(self.carousel_arrow(false, cx))
                            .child(self.carousel_arrow(true, cx))
                    })
            })
    }

    fn carousel_dots(
        &self,
        count: usize,
        current: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette();
        div()
            .absolute()
            .left(px(8.))
            .top(px(8.))
            .h(px(20.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded_full()
            .bg(p.panel)
            .children((0..count).map(|i| {
                div()
                    .id(("banner-dot", i))
                    .h(px(6.))
                    .w(px(if i == current { 14. } else { 6. }))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if i == current { p.ink } else { p.muted })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.show_banner(i, cx);
                    }))
            }))
    }

    fn carousel_arrow(&self, forward: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        div()
            .id(if forward {
                "banner-next"
            } else {
                "banner-previous"
            })
            .absolute()
            .when(forward, |d| d.right(px(6.)))
            .when(!forward, |d| d.left(px(6.)))
            .top(px((BANNER_HEIGHT - 36.) / 2.))
            .w(px(28.))
            .h(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .bg(p.panel)
            .cursor_pointer()
            .child(icon(
                if forward { CHEVRON_RIGHT } else { CHEVRON_LEFT },
                16.,
                p.ink,
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.step_banner(forward, cx);
            }))
    }

    fn notice_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let empty = |text: Text| {
            div()
                .relative()
                .h(px(ROW_HEIGHT * LISTED as f32))
                .px(px(14.))
                .pt(px(6.))
                .text_size(px(13.))
                .text_color(p.muted)
                .child(self.t(&text))
                .into_any_element()
        };
        if self.home.selected().is_none() {
            return empty(msg::notices_no_server());
        }
        match self.home.news() {
            News::Loading => return empty(msg::notices_loading()),
            News::Failed(_) => return empty(msg::notices_failed()),
            News::Ready(notices) if notices.is_empty() => return empty(msg::notices_none()),
            News::Ready(_) => {}
        }
        div()
            .id("notices")
            .relative()
            .h(px(ROW_HEIGHT * LISTED as f32))
            .mb(px(10.))
            .px(px(14.))
            .overflow_y_scroll()
            .children(self.home.notices().iter().enumerate().map(|(i, notice)| {
                div()
                    .id(("notice", i))
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .border_t_1()
                    .border_color(p.divider)
                    .text_size(px(13.))
                    .cursor_pointer()
                    .hover(|s| s.text_color(p.muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(notice.title.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child(notice.date_label()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.open_notice(i, cx)))
            }))
            .into_any_element()
    }

    fn start_controls(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = self.palette();
        let busy = self.home.is_busy();
        let enabled = self.home.start_action() != StartAction::Nothing;
        let fill = div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .bg(rgba(0x00000029));
        let start = div()
            .id("start")
            .relative()
            .w(px(START_WIDTH))
            .h(px(BUTTON_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .rounded_full()
            .overflow_hidden()
            .bg(rgb(ACCENT))
            .shadow(shadow())
            .text_color(rgb(WHITE))
            .text_size(px(19.))
            .font_weight(FontWeight::BOLD)
            // An update fills the button as it goes; other work (and an update's first
            // moments, before its size is known) sweeps across it.
            .map(|d| match (busy, self.home.download_fraction()) {
                (_, Some(share)) => d.child(fill.w(relative(share))),
                (true, None) => d.child(fill.with_animation(
                    "start-fill",
                    Animation::new(SWEEP).repeat(),
                    |fill, delta| fill.w(relative(delta)),
                )),
                (false, None) => d,
            })
            .when(!enabled && !busy, |d| d.opacity(0.6))
            .when(enabled, |d| {
                d.cursor_pointer().hover(|s| s.bg(rgb(ACCENT_HOVER)))
            })
            .child(icon(start_icon(&self.home.start_action()), 14., rgb(WHITE)))
            .child(div().relative().child(self.t(&self.home.start_label())))
            .on_click(cx.listener(|this, _, window, cx| this.start(window, cx)));
        let gear = div()
            .id("game-options")
            .relative()
            .size(px(BUTTON_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(p.line)
            .shadow(shadow())
            .cursor_pointer()
            .child(self.backdrop(BUTTON_HEIGHT / 2.))
            .child(div().relative().child(icon(GEAR, 20., p.ink)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Options, cx)));
        div()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(8.))
            .when_some(self.home.status_line().map(|l| self.t(&l)), |d, line| {
                // A result or a failed start may be closed; progress may not.
                let closable = !self.home.is_busy() && self.working.is_none();
                d.child(rise_in(
                    div()
                        .relative()
                        .max_w(px(STATUS_WIDTH))
                        .px(px(14.))
                        .py(px(6.))
                        .rounded(px(16.))
                        .border_1()
                        .border_color(p.line)
                        .text_size(px(12.))
                        .child(self.backdrop(16.))
                        .child(
                            div()
                                .relative()
                                .flex()
                                .items_start()
                                .gap(px(8.))
                                // A game option at work: its line, with a loader.
                                .when(self.working.is_some(), |d| d.child(spinner(12., p.muted)))
                                // Long lines wrap inside the pill.
                                .child(div().min_w_0().max_w(px(STATUS_TEXT_WIDTH)).child(line))
                                .when(closable, |d| {
                                    d.child(
                                        div()
                                            .id("status-close")
                                            .flex_none()
                                            .mt(px(2.))
                                            .cursor_pointer()
                                            .child(icon(CLOSE, 12., p.muted))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.dismiss_status(cx)
                                            })),
                                    )
                                }),
                        ),
                    "status-enter",
                    MENU_RISE,
                ))
            })
            .child(div().flex().gap(px(8.)).child(gear).child(start))
    }

    /// The open menu or notice, over a layer that closes it on a click outside.
    pub(crate) fn render_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let content = if let Some(notice) = self.home.reading() {
            self.reader(
                notice.title.clone(),
                notice.text.clone(),
                notice.date_label(),
                cx,
            )
        } else if let Some(event) = self.home.reading_event() {
            self.reader(event.name.clone(), String::new(), event.dates_label(), cx)
        } else {
            match self.home.menu()? {
                Menu::Servers => self.server_list(cx).into_any_element(),
                Menu::Options => self.options_menu(cx).into_any_element(),
                Menu::Account => self.account_menu(cx).into_any_element(),
            }
        };
        let reading = self.home.is_reading();
        let scrim = div()
            .id("scrim")
            .absolute()
            .inset_0()
            .when(reading, |d| d.bg(rgba(0x00000059)))
            // Nothing under it is clicked too (the pill, the gear): a click there only closes.
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_notice(cx);
                this.close_menu(cx);
            }));
        Some(
            div()
                .absolute()
                .inset_0()
                .child(crate::widgets::fade_in(scrim, "scrim-enter"))
                .child(content)
                .into_any_element(),
        )
    }

    /// A frosted menu panel: rounded, bordered, shadowed, closing nothing when clicked.
    pub(crate) fn menu_panel(&self, id: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = self.palette();
        div()
            .id(id)
            .relative()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(6.))
            .rounded(px(MENU_RADIUS))
            .border_1()
            .border_color(p.line)
            .shadow(shadow())
            .text_color(p.ink)
            // The layer behind, which closes the menu, is not reached through it.
            .occlude()
            .child(self.backdrop(MENU_RADIUS))
    }

    /// The row of a server the player added, asking whether to remove it: the question,
    /// Remove, and Cancel.
    fn remove_question(&self, i: usize, name: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        div()
            .id(("remove-question", i))
            .relative()
            .h(px(44.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .rounded(px(8.))
            .bg(p.soft)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.t(&msg::remove_server_question(name.to_owned()))),
            )
            .child(
                div()
                    .id(("remove-confirm", i))
                    .flex_none()
                    .h(px(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(p.strong)
                    .text_color(p.strong_ink)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .child(self.t(&msg::remove_server()))
                    .on_click(cx.listener(|this, _, window, cx| this.remove_server(window, cx))),
            )
            .child(
                div()
                    .id(("remove-cancel", i))
                    .flex_none()
                    .h(px(28.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .text_color(p.muted)
                    .cursor_pointer()
                    .hover(|s| s.text_color(p.ink))
                    .child(self.t(&msg::cancel()))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_remove(cx))),
            )
    }

    fn server_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let selected = self.home.selected_index();
        let rows = self
            .home
            .servers()
            .servers()
            .iter()
            .enumerate()
            .map(|(i, server)| {
                if self.home.removing() == Some(i) {
                    return self.remove_question(i, &server.name, cx).into_any_element();
                }
                let current = selected == Some(i);
                div()
                    .id(("server", i))
                    .relative()
                    .h(px(44.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .border_2()
                    .border_color(if current {
                        rgb(ONLINE).into()
                    } else {
                        gpui_kit::transparent_black()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(p.soft))
                    .child(status_dot(self.home.status(&server.address)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(server.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(p.muted)
                            .child(self.t(&self.home.detail(server))),
                    )
                    .when(server.custom, |row| {
                        row.child(
                            div()
                                .id(("remove-server", i))
                                .flex_none()
                                .size(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(|s| s.bg(p.divider))
                                .child(icon(REMOVE, 14., p.muted))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.ask_remove(i, cx);
                                })),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(i, window, cx)))
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let add = div()
            .id("add-server")
            .h(px(CONTROL))
            .px(px(18.))
            .flex()
            .flex_none()
            .items_center()
            .rounded_full()
            .bg(p.strong)
            .text_color(p.strong_ink)
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .child(self.t(&msg::add_server()))
            .on_click(cx.listener(|this, _, window, cx| this.add_server(window, cx)));
        let list = self
            .menu_panel("server-list")
            .w(px(CARD_WIDTH))
            .children(rows)
            .child(
                div()
                    .relative()
                    .h(px(1.))
                    .mx(px(8.))
                    .my(px(4.))
                    .bg(p.divider),
            )
            .child(
                div()
                    .relative()
                    .px(px(12.))
                    .pt(px(2.))
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(self.t(&msg::add_server_title())),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .pt(px(4.))
                    .pb(px(6.))
                    .child(div().flex_1().min_w_0().child(text_field(&self.address)))
                    .child(add),
            )
            .child(
                div().relative().px(px(12.)).pb(px(12.)).child(
                    Checkbox::new("use-bugfield-login")
                        .label(self.t(&msg::add_server_use_bugfield_login()))
                        .checked(self.home.use_bugfield_login())
                        .disabled(self.home.checking_address().is_some())
                        .on_click(
                            cx.listener(|this, _: &bool, _, cx| this.toggle_bugfield_login(cx)),
                        ),
                ),
            )
            .when(self.home.checking_address().is_some(), |d| {
                d.child(
                    div()
                        .relative()
                        .px(px(12.))
                        .pb(px(6.))
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child(self.t(&msg::add_server_checking())),
                )
            })
            .when_some(self.home.address_error().map(|e| self.t(e)), |d, error| {
                d.child(
                    div()
                        .relative()
                        .px(px(12.))
                        .pb(px(6.))
                        .text_size(px(12.))
                        .text_color(p.error)
                        .child(error),
                )
            });
        div()
            .absolute()
            .left(px(RAIL_WIDTH))
            .right_0()
            .top(px(PILL_BOTTOM + LIST_GAP))
            .flex()
            .justify_center()
            .child(rise_in(list, "servers-enter", -MENU_RISE))
    }

    fn options_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let folder = self.settings.game_folder.as_ref().map_or_else(
            || self.t(&msg::no_game_folder()).to_string(),
            |f| f.display().to_string(),
        );
        let menu = self
            .menu_panel("options-menu")
            .w(px(264.))
            .child(
                self.menu_row("open-folder", None, msg::options_open_folder())
                    .on_click(cx.listener(|this, _, _, cx| this.open_game_folder(cx))),
            )
            .child(
                self.menu_row("check-files", None, msg::options_check_files())
                    .on_click(cx.listener(|this, _, _, cx| this.check_game(cx))),
            )
            .child(
                self.menu_row("repair-game", None, msg::options_repair())
                    .on_click(cx.listener(|this, _, _, cx| this.repair_game(cx))),
            )
            .child(
                self.menu_row("restore-files", None, msg::options_restore())
                    .on_click(cx.listener(|this, _, _, cx| this.restore_game(cx))),
            )
            .child(
                div()
                    .relative()
                    .mx(px(12.))
                    .mt(px(4.))
                    .mb(px(6.))
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(folder),
            );
        div()
            .absolute()
            .right(px(MARGIN))
            .bottom(px(MARGIN + BUTTON_HEIGHT + MENU_GAP))
            .child(rise_in(menu, "options-enter", MENU_RISE))
    }

    /// A clickable row of a menu, with an icon before its label if given.
    pub(crate) fn menu_row(
        &self,
        id: &'static str,
        leading: Option<&'static str>,
        label: Text,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = self.palette();
        div()
            .id(id)
            .relative()
            .h(px(40.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(p.soft))
            .when_some(leading, |d, path| d.child(icon(path, 16., p.ink)))
            .child(self.t(&label))
    }

    fn reader(
        &self,
        title: String,
        text: String,
        date: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let panel = div()
            .id("reader")
            .relative()
            .w(px(640.))
            .max_h(px(560.))
            .flex()
            .flex_col()
            .rounded(px(CARD_RADIUS))
            .border_1()
            .border_color(p.line)
            .shadow(shadow())
            .occlude()
            .child(self.backdrop(CARD_RADIUS))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(20.))
                    .py(px(14.))
                    .border_b_1()
                    .border_color(p.divider)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .child(div().flex_none().text_color(p.muted).child(date))
                    .child(
                        div()
                            .id("reader-close")
                            .flex_none()
                            .px(px(12.))
                            .py(px(4.))
                            .rounded_full()
                            .border_1()
                            .border_color(p.divider)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.soft))
                            .child(self.t(&msg::close()))
                            .on_click(cx.listener(|this, _, _, cx| this.close_notice(cx))),
                    ),
            )
            .child(
                div()
                    .id("reader-text")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(20.))
                    .py(px(14.))
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .child(text),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(rise_in(panel, "reader-enter", RISE))
            .into_any_element()
    }
}

/// The start button's icon for what a click does.
fn start_icon(action: &StartAction) -> &'static str {
    match action {
        StartAction::Install(_) | StartAction::Update(_) => DOWNLOAD,
        StartAction::PauseInstall | StartAction::StopRepair | StartAction::PauseUpdate => PAUSE,
        _ => PLAY,
    }
}
