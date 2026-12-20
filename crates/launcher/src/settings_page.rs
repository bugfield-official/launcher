//! The Settings page: one short frosted panel of rows over the blurred art.

use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Context, FontWeight, Hsla, MouseButton, ObjectFit,
    SharedString, Window, anchored, deferred, div, img, point, px, rgb, rgba,
};
use launcher_model::home::InstallState;
use launcher_model::i18n::Text;
use launcher_model::launch::{FolderStatus, runner_choices, runner_label};
use launcher_model::msg;
use launcher_model::options::Job;
use launcher_model::paths::Platform;
use launcher_model::settings::{AfterStart, Runner, Theme};
use launcher_model::speed::DownloadLimit;

use crate::app::{Dropdown, HEIGHT, Launcher, WIDTH as WINDOW_WIDTH};
use crate::assets::CHEVRON;
use crate::frame::RAIL_WIDTH;
use crate::kit::WORDMARK_FONT;
use crate::palette::{ACCENT, ONLINE, Palette, WHITE};
use crate::widgets::{CONTROL, busy_button, icon, pill_button, rise_in, shadow, text_field};

const LEFT: f32 = RAIL_WIDTH + 40.;
const TOP: f32 = 72.;
/// The heading's height and the gap under it: where the columns start.
const HEADING_HEIGHT: f32 = 40.;
const COLUMNS_TOP: f32 = TOP + HEADING_HEIGHT + 16.;
/// Room around the columns inside their scrolling area, for the panels' shadows.
const SHADOW_ROOM: f32 = 24.;
/// Two columns: the settings, then About.
const WIDTH: f32 = 680.;
const COLUMN_GAP: f32 = 24.;
const ABOUT_WIDTH: f32 = 360.;
const ABOUT_LOGO_HEIGHT: f32 = 72.;
const LOGO_PLATE: u32 = 0x1e1e22d9;
const PANEL_RADIUS: f32 = 16.;
const LIST_RADIUS: f32 = 12.;
const DROPDOWN_WIDTH: f32 = 260.;
const RISE: f32 = 12.;
const LIST_RISE: f32 = 6.;

impl Launcher {
    pub(crate) fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let folder = self.settings.game_folder.as_ref();
        let folder_text = folder.map_or_else(
            || self.t(&msg::game_folder_none()).to_string(),
            |f| f.display().to_string(),
        );
        let after_start: Vec<_> = AfterStart::ALL
            .iter()
            .map(|a| (*a, self.t(&a.text()).to_string()))
            .collect();
        let themes: Vec<_> = Theme::ALL
            .iter()
            .map(|t| (*t, self.t(&t.text()).to_string()))
            .collect();
        let runners: Vec<_> = runner_choices(&self.settings.runner, &self.protons)
            .into_iter()
            .map(|r| {
                let label = self.t(&runner_label(&r, &self.protons)).to_string();
                (r, label)
            })
            .collect();
        let note =
            |text: &Option<Text>, color| text.as_ref().map(|t| (self.t(t).to_string(), color));
        // A game option's line: muted while it works, then its result.
        let job_note = |text: &Option<Text>, job: Job| {
            note(
                text,
                if self.working == Some(job) {
                    p.muted
                } else {
                    p.ink
                },
            )
        };
        // An install put off is told of until another folder is picked.
        let put_off = (self.settings.install_folder.as_ref()).filter(|_| {
            self.home.install() == InstallState::Paused
                && !matches!(
                    self.folder_status,
                    FolderStatus::Free(_) | FolderStatus::Problem(_) | FolderStatus::Checking
                )
        });
        let folder_note = match put_off {
            Some(folder) => Some(msg::install_paused_in(folder.display().to_string())),
            None => self.folder_status.text(),
        };
        let folder_note = folder_note.map(|text| {
            let color = match self.folder_status {
                FolderStatus::Found(_) | FolderStatus::FoundInSteam(_) | FolderStatus::Free(_) => {
                    p.ink
                }
                FolderStatus::Problem(_) => p.error,
                FolderStatus::Unchecked if put_off.is_some() => p.ink,
                FolderStatus::Unchecked | FolderStatus::Checking => p.muted,
            };
            (self.t(&text).to_string(), color)
        });
        let install_label = match (&self.folder_status, put_off) {
            _ if self.home.is_busy() => None,
            (FolderStatus::Free(_), _) => Some(msg::start_install()),
            (_, Some(_)) => Some(msg::start_resume()),
            _ => None,
        };
        let custom = matches!(self.settings.runner, Runner::Command { .. });
        let limited = self.settings.download_limit.is_some();
        let limit_note = self.typed_download_limit(cx).is_none().then(|| {
            let wrong =
                msg::download_limit_wrong(DownloadLimit::LEAST.text(), DownloadLimit::MOST.text());
            (self.t(&wrong).to_string(), p.error)
        });
        let panel = div()
            .relative()
            .flex()
            .flex_col()
            .py(px(4.))
            .rounded(px(PANEL_RADIUS))
            .border_1()
            .border_color(p.line)
            .shadow(shadow())
            .child(self.backdrop(PANEL_RADIUS))
            .child(row(
                p,
                true,
                labelled(
                    p,
                    self.t(&msg::game_folder()),
                    Some(folder_text),
                    folder_note,
                ),
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .when_some(install_label, |buttons, label| {
                        buttons.child(self.action_button(
                            "install-apart",
                            label,
                            false,
                            cx.listener(|this, _, window, cx| this.install_apart(window, cx)),
                        ))
                    })
                    .child(self.action_button(
                        "choose-folder",
                        if folder.is_some() {
                            msg::change()
                        } else {
                            msg::choose()
                        },
                        self.folder_status == FolderStatus::Checking,
                        cx.listener(|this, _, _, cx| this.choose_folder(cx)),
                    )),
            ))
            .child(row(
                p,
                false,
                labelled(p, self.t(&msg::download_speed()), None, None),
                self.dropdown(
                    Dropdown::DownloadSpeed,
                    &[
                        (false, self.t(&msg::download_speed_no_limit()).to_string()),
                        (true, self.t(&msg::download_speed_custom()).to_string()),
                    ],
                    &limited,
                    Launcher::set_download_limited,
                    cx,
                ),
            ))
            .when(limited, |panel| {
                panel.child(row(
                    p,
                    false,
                    labelled(
                        p,
                        self.t(&msg::download_limit()),
                        Some(self.t(&msg::download_limit_hint()).to_string()),
                        limit_note,
                    ),
                    div()
                        .w(px(DROPDOWN_WIDTH))
                        .flex_none()
                        .child(text_field(&self.download_limit)),
                ))
            })
            .child(row(
                p,
                false,
                labelled(p, self.t(&msg::after_start()), None, None),
                self.dropdown(
                    Dropdown::AfterStart,
                    &after_start,
                    &self.settings.after_start,
                    Launcher::set_after_start,
                    cx,
                ),
            ))
            .child(row(
                p,
                false,
                labelled(p, self.t(&msg::theme()), None, None),
                self.dropdown(
                    Dropdown::Theme,
                    &themes,
                    &self.settings.theme,
                    Launcher::set_theme,
                    cx,
                ),
            ))
            .when(Platform::current() == Platform::Unix, |panel| {
                panel
                    .child(row(
                        p,
                        false,
                        labelled(p, self.t(&msg::run_with()), None, None),
                        self.dropdown(
                            Dropdown::Runner,
                            &runners,
                            &self.settings.runner,
                            Launcher::set_runner,
                            cx,
                        ),
                    ))
                    .when(custom, |panel| {
                        panel.child(row(
                            p,
                            false,
                            labelled(
                                p,
                                self.t(&msg::command()),
                                Some(self.t(&msg::command_hint()).to_string()),
                                None,
                            ),
                            div()
                                .w(px(DROPDOWN_WIDTH))
                                .flex_none()
                                .child(text_field(&self.command)),
                        ))
                    })
                    .child(row(
                        p,
                        false,
                        labelled(
                            p,
                            self.t(&msg::game_settings()),
                            Some(self.t(&msg::game_settings_hint()).to_string()),
                            job_note(&self.import_note, Job::Import),
                        ),
                        self.action_button(
                            "import-settings",
                            msg::import(),
                            self.working == Some(Job::Import),
                            cx.listener(|this, _, _, cx| this.import_game_settings(cx)),
                        ),
                    ))
            })
            .child(stacked_row(
                p,
                labelled(
                    p,
                    self.t(&msg::launch_options()),
                    Some(self.t(&msg::launch_options_hint()).to_string()),
                    None,
                ),
                text_field(&self.launch_options),
            ))
            .child(row(
                p,
                false,
                labelled(
                    p,
                    self.t(&msg::dev_mode()),
                    Some(self.t(&msg::dev_mode_hint()).to_string()),
                    None,
                ),
                self.dropdown(
                    Dropdown::DevMode,
                    &[
                        (false, self.t(&msg::off()).to_string()),
                        (true, self.t(&msg::on()).to_string()),
                    ],
                    &self.settings.dev_mode,
                    Launcher::set_dev_mode,
                    cx,
                ),
            ))
            .child(row(
                p,
                false,
                labelled(
                    p,
                    self.t(&msg::restore_files()),
                    Some(self.t(&msg::restore_files_hint()).to_string()),
                    job_note(&self.restore_note, Job::Restore),
                ),
                self.action_button(
                    "restore",
                    msg::restore(),
                    self.working == Some(Job::Restore),
                    cx.listener(|this, _, _, cx| this.restore_game(cx)),
                ),
            ));
        let columns = div()
            .flex()
            .items_start()
            .gap(px(COLUMN_GAP))
            .child(rise_in(panel.w(px(WIDTH)), "settings-enter", RISE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(COLUMN_GAP))
                    .child(rise_in(self.about_card(cx), "about-enter", RISE))
                    .when(self.settings.dev_mode, |column| {
                        column.child(rise_in(self.dev_card(cx), "dev-enter", RISE))
                    }),
            );
        div()
            .absolute()
            .inset_0()
            .child(div().absolute().left(px(LEFT)).top(px(TOP)).child(heading(
                self.t(&msg::settings_title()),
                self.t(&msg::settings_subtitle()),
                self.kit.has_font(WORDMARK_FONT),
            )))
            .child(
                // The columns scroll under the heading when they are taller than the window;
                // the padding keeps the panels' shadows inside the scrolled area.
                div()
                    .id("settings-scroll")
                    .absolute()
                    .left(px(LEFT - SHADOW_ROOM))
                    .right_0()
                    .top(px(COLUMNS_TOP - SHADOW_ROOM))
                    .bottom_0()
                    .overflow_y_scroll()
                    .p(px(SHADOW_ROOM))
                    .child(columns),
            )
            .into_any_element()
    }

    /// A row's button; while its work runs, a loader and no click.
    fn action_button(
        &self,
        id: &'static str,
        label: Text,
        busy: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = self.palette();
        if busy {
            busy_button(id, self.t(&label), p)
        } else {
            pill_button(id, self.t(&label), p, on_click)
        }
    }

    /// Under About while Dev Mode is on: the local certificate trusted for servers on this PC
    /// or a private network.
    fn dev_card(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = self.palette();
        let chosen = self
            .settings
            .trusted_ca()
            .map(|path| path.display().to_string());
        div()
            .relative()
            .w(px(ABOUT_WIDTH))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(20.))
            .rounded(px(PANEL_RADIUS))
            .border_1()
            .border_color(p.line)
            .shadow(shadow())
            .child(self.backdrop(PANEL_RADIUS))
            .child(
                div()
                    .relative()
                    .font_weight(FontWeight::BOLD)
                    .child(self.t(&msg::dev_mode())),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.t(&msg::local_ca())),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .truncate()
                            .child(
                                chosen
                                    .clone()
                                    .unwrap_or_else(|| self.t(&msg::local_ca_none()).to_string()),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(self.t(&msg::local_ca_hint())),
            )
            .when_some(self.dev_note.as_ref().map(|n| self.t(n)), |card, note| {
                card.child(
                    div()
                        .relative()
                        .text_size(px(13.))
                        .text_color(p.error)
                        .child(note),
                )
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .gap(px(8.))
                    .pt(px(4.))
                    .child(pill_button(
                        "dev-ca-choose",
                        self.t(&if chosen.is_some() {
                            msg::change()
                        } else {
                            msg::choose()
                        }),
                        p,
                        cx.listener(|this, _, _, cx| this.choose_dev_ca(cx)),
                    ))
                    .when(chosen.is_some(), |buttons| {
                        buttons.child(pill_button(
                            "dev-ca-clear",
                            self.t(&msg::clear()),
                            p,
                            cx.listener(|this, _, _, cx| this.clear_dev_ca(cx)),
                        ))
                    }),
            )
    }

    /// The right column: the logo, the launcher's version, and any problem with the settings
    /// file or the kit.
    fn about_card(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = self.palette();
        div()
            .relative()
            .w(px(ABOUT_WIDTH))
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(20.))
            .rounded(px(PANEL_RADIUS))
            .border_1()
            .border_color(p.line)
            .shadow(shadow())
            .child(self.backdrop(PANEL_RADIUS))
            .when_some(self.kit.logo.clone(), |card, logo| {
                card.child(
                    div()
                        .relative()
                        .flex()
                        .flex_none()
                        .self_start()
                        .p(px(8.))
                        .rounded(px(10.))
                        // The logo is white: on the light theme it sits on a dark plate.
                        .when(!self.is_dark(), |plate| plate.bg(rgba(LOGO_PLATE)))
                        .child(
                            img(logo)
                                .h(px(ABOUT_LOGO_HEIGHT))
                                .w(px(ABOUT_LOGO_HEIGHT * 889. / 428.))
                                .object_fit(ObjectFit::Contain),
                        ),
                )
            })
            .child(
                div()
                    .relative()
                    .pt(px(4.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(self.t(&msg::version(env!("CARGO_PKG_VERSION")))),
            )
            .when_some(self.new_launcher.clone(), |card, new| {
                card.child(
                    div()
                        .relative()
                        .flex()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .child(
                            div()
                                .text_color(p.ink)
                                .child(self.t(&msg::new_launcher_about(&new.version))),
                        )
                        .child(
                            div()
                                .id("new-launcher-update")
                                .text_color(rgb(ACCENT))
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .child(
                                    self.t(&(self.launcher_coming_text())
                                        .unwrap_or_else(msg::new_launcher_update)),
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.update_launcher(cx))),
                        ),
                )
            })
            .child(div().relative().flex().pt(px(4.)).child(self.action_button(
                "check-updates",
                msg::check_updates(),
                self.checking_updates,
                cx.listener(|this, _, _, cx| this.check_updates(cx)),
            )))
            .when_some(
                self.updates_note.as_ref().map(|n| self.t(n)),
                |card, note| {
                    card.child(
                        div()
                            .relative()
                            .text_size(px(13.))
                            .text_color(p.ink)
                            .child(note),
                    )
                },
            )
            .when_some(self.note.as_ref().map(|n| self.t(n)), |card, note| {
                card.child(
                    div()
                        .relative()
                        .pt(px(6.))
                        .text_size(px(13.))
                        .text_color(p.error)
                        .child(note),
                )
            })
    }

    /// A dropdown: the chosen option and a chevron. Open, its options show in a frosted list
    /// under it, above everything; a click outside the list closes it.
    fn dropdown<T: Clone + PartialEq + 'static>(
        &self,
        which: Dropdown,
        options: &[(T, String)],
        chosen: &T,
        pick: fn(&mut Launcher, T, &mut Context<Launcher>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette();
        let open = self.dropdown == Some(which);
        let label = options
            .iter()
            .find(|(value, _)| value == chosen)
            .map_or(String::new(), |(_, label)| label.clone());
        let button = div()
            .id(("dropdown", which as usize))
            .w(px(DROPDOWN_WIDTH))
            .h(px(CONTROL))
            .px(px(16.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .rounded_full()
            .border_1()
            .border_color(if open { rgb(ONLINE).into() } else { p.divider })
            .bg(p.field)
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .child(div().truncate().child(label))
            .child(icon(CHEVRON, 12., p.ink))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_dropdown(which, cx)));
        div().relative().flex_none().child(button).when(open, |d| {
            let list = self
                .dropdown_list(options, chosen, pick, cx)
                .w(px(DROPDOWN_WIDTH));
            d.child(
                // Behind the list, the whole window: a click there closes it.
                deferred(
                    anchored().position(point(px(0.), px(0.))).child(
                        div()
                            .id("dropdown-outside")
                            .w(px(WINDOW_WIDTH))
                            .h(px(HEIGHT))
                            // Nothing under it is clicked too, the button included, so a
                            // second click on the button closes the list and stays closed.
                            .occlude()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.close_dropdown(cx)),
                            ),
                    ),
                )
                .with_priority(1),
            )
            .child(
                // A point at the button's bottom-right corner, which the list hangs from.
                div().absolute().right_0().bottom_0().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopRight)
                            .offset(point(px(0.), px(6.)))
                            .child(rise_in(
                                list,
                                ("dropdown-enter", which as usize),
                                -LIST_RISE,
                            )),
                    )
                    .with_priority(2),
                ),
            )
        })
    }

    fn dropdown_list<T: Clone + PartialEq + 'static>(
        &self,
        options: &[(T, String)],
        chosen: &T,
        pick: fn(&mut Launcher, T, &mut Context<Launcher>),
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = self.palette();
        div()
            .id("dropdown-list")
            .relative()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(6.))
            .rounded(px(LIST_RADIUS))
            .border_1()
            .border_color(p.line)
            .shadow(shadow())
            .text_color(p.ink)
            .occlude()
            .child(self.backdrop(LIST_RADIUS))
            .children(options.iter().enumerate().map(|(i, (value, label))| {
                let current = value == chosen;
                let value = value.clone();
                div()
                    .id(("dropdown-option", i))
                    .relative()
                    .h(px(CONTROL))
                    .flex()
                    .items_center()
                    .px(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.soft))
                    .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(div().truncate().child(label.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| pick(this, value.clone(), cx)))
            }))
    }
}

/// "Settings" in the game's page-title style: a thin bar, the title, a small caps line.
fn heading(title: SharedString, subtitle: SharedString, wordmark_font: bool) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .text_color(rgb(WHITE))
        .child(div().w(px(2.)).h(px(HEADING_HEIGHT)).bg(rgb(WHITE)))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(28.))
                        .line_height(px(31.))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(wordmark_font, |d| d.font_family(WORDMARK_FONT))
                        .child(subtitle),
                ),
        )
}

/// One setting: its text on the left, its control on the right.
fn row(
    p: Palette,
    first: bool,
    text: impl IntoElement,
    control: impl IntoElement,
) -> impl IntoElement {
    div()
        .relative()
        .min_h(px(64.))
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(20.))
        .py(px(10.))
        .when(!first, |d| d.border_t_1().border_color(p.divider))
        .child(div().flex_1().min_w_0().child(text))
        .child(control)
}

/// A setting's name, a hint under it, and a note (an error or a result) in its colour.
fn labelled(
    p: Palette,
    name: SharedString,
    hint: Option<String>,
    note: Option<(String, Hsla)>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().font_weight(FontWeight::MEDIUM).child(name))
        .when_some(hint, |d, hint| {
            d.child(div().text_size(px(13.)).text_color(p.muted).child(hint))
        })
        .when_some(note, |d, (note, color)| {
            d.child(div().text_size(px(13.)).text_color(color).child(note))
        })
}

/// A setting whose control needs the panel's width: its text, then the control under it.
fn stacked_row(p: Palette, text: impl IntoElement, control: impl IntoElement) -> impl IntoElement {
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(20.))
        .py(px(12.))
        .border_t_1()
        .border_color(p.divider)
        .child(text)
        .child(control)
}
