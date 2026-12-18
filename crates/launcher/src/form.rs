//! The parts of the account pages (Login, Change password): one frosted panel over the blurred
//! art, in the middle of the page, with labelled fields, a line for errors and notes, and the
//! main button.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Div, Entity, FontWeight, Hsla, Stateful, div, px, rgb};
use launcher_model::i18n::Text;

use crate::app::Launcher;
use crate::frame::{RAIL_WIDTH, TITLE_HEIGHT};
use crate::palette::{ACCENT, ACCENT_HOVER, ONLINE, WHITE};
use crate::widgets::{CONTROL, rise_in, shadow, text_field};

const WIDTH: f32 = 400.;
const RADIUS: f32 = 16.;
const RISE: f32 = 12.;

impl Launcher {
    /// The panel the form's parts go in, each above its frosted backdrop.
    pub(crate) fn form_panel(&self) -> Div {
        div()
            .relative()
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(24.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(self.palette().line)
            .shadow(shadow())
            .child(self.backdrop(RADIUS))
    }

    /// `panel` in the middle of the page area, rising into place when the page `id` shows.
    pub(crate) fn form_page(&self, panel: Div, id: &'static str) -> AnyElement {
        div()
            .absolute()
            .left(px(RAIL_WIDTH))
            .right_0()
            .top(px(TITLE_HEIGHT))
            .bottom_0()
            .flex()
            .items_center()
            .justify_center()
            .child(rise_in(panel, id, RISE))
            .into_any_element()
    }

    pub(crate) fn form_title(&self, title: &Text) -> Div {
        div()
            .relative()
            .text_size(px(18.))
            .font_weight(FontWeight::BOLD)
            .child(self.t(title))
    }

    /// A field, named only by the placeholder inside it (as the Android app's), with its hint
    /// below when given.
    pub(crate) fn form_field(&self, hint: Option<&Text>, input: &Entity<InputState>) -> Div {
        let muted = self.palette().muted;
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(text_field(input))
            .when_some(hint, |d, hint| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(self.t(hint)),
                )
            })
    }

    /// A line of small text in `color`: why the form was refused, or a note.
    pub(crate) fn form_line(&self, text: &Text, size: f32, color: impl Into<Hsla>) -> Div {
        div()
            .relative()
            .text_size(px(size))
            .text_color(color)
            .child(self.t(text))
    }

    /// The form's main button, dimmed and still while its request is out (`busy`).
    pub(crate) fn form_submit(&self, id: &'static str, label: &Text, busy: bool) -> Stateful<Div> {
        div()
            .id(id)
            .h(px(CONTROL + 4.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(ACCENT))
            .text_color(rgb(WHITE))
            .font_weight(FontWeight::BOLD)
            .when(busy, |d| d.opacity(0.6))
            .when(!busy, |d| {
                d.cursor_pointer().hover(|s| s.bg(rgb(ACCENT_HOVER)))
            })
            .child(self.t(label))
    }

    /// A link under the main button (switching forms, cancelling), still while `busy`; put it in
    /// a row that centres it (`flex().justify_center()`).
    pub(crate) fn form_link(&self, id: &'static str, label: &Text, busy: bool) -> Stateful<Div> {
        div()
            .id(id)
            .text_size(px(13.))
            .text_color(rgb(ONLINE))
            .when(!busy, |d| d.cursor_pointer().hover(|s| s.underline()))
            .child(self.t(label))
    }
}
