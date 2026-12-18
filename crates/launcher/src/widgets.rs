//! Small pieces the pages share: icons, buttons and text fields of one height, the panel
//! shadow, and how things come into view.

use std::time::Duration;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationElement, AnimationExt, App, BoxShadow, ClickEvent, ElementId, Entity,
    FontWeight, Hsla, SharedString, Stateful, Svg, Transformation, Window, div, ease_out_quint,
    hsla, linear_color_stop, linear_gradient, percentage, point, px, relative, rgb, svg,
};

use crate::assets::LOADER;
use crate::palette::{ONLINE, Palette};

/// The height of every button, dropdown and text field in a panel, so a row of them lines up.
pub const CONTROL: f32 = 36.;
/// How long a panel, page or picture takes to come into view.
const ENTER: Duration = Duration::from_millis(220);
/// One turn of a loader, one sweep of a shimmer.
const SPIN: Duration = Duration::from_millis(1000);
const SHIMMER: Duration = Duration::from_millis(1400);

/// A one-line text field, rounded and as high as the buttons beside it.
pub fn text_field(state: &Entity<InputState>) -> Input {
    Input::new(state).h(px(CONTROL)).px(px(14.)).rounded_full()
}

/// Fades `element` in while it moves `rise` pixels into place (up from below; down from above
/// when negative). It plays when the element first shows, and again whenever `id` changes.
/// With reduced motion GPUI shows the end at once.
pub fn rise_in<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    rise: f32,
) -> AnimationElement<E> {
    element.with_animation(
        id,
        Animation::new(ENTER).with_easing(ease_out_quint()),
        move |e, t| e.opacity(t).relative().top(px(rise * (1. - t))),
    )
}

/// Fades `element` in where it stands, as [`rise_in`] without the move.
pub fn fade_in<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    element.with_animation(
        id,
        Animation::new(ENTER).with_easing(ease_out_quint()),
        |e, t| e.opacity(t),
    )
}

pub fn icon(path: &'static str, size: f32, color: impl Into<Hsla>) -> Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_none()
        .text_color(color.into())
}

/// The soft shadow under panels and buttons over the art.
pub fn shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hsla(0., 0., 0., 0.18),
        offset: point(px(0.), px(4.)),
        blur_radius: px(18.),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// A rounded button with a border, as in the Settings rows.
pub fn pill_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    palette: Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui_kit::Div> {
    pill_shell(id, palette)
        .cursor_pointer()
        .hover(|s| s.border_color(rgb(ONLINE)))
        .child(label.into())
        .on_click(on_click)
}

/// A [`pill_button`] while its work runs: a turning loader before the label, not clickable.
pub fn busy_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    palette: Palette,
) -> Stateful<gpui_kit::Div> {
    pill_shell(id, palette)
        .gap(px(8.))
        .text_color(palette.muted)
        .child(spinner(14., palette.muted))
        .child(label.into())
}

fn pill_shell(id: impl Into<ElementId>, palette: Palette) -> Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(px(CONTROL))
        .px(px(16.))
        .flex()
        .flex_none()
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(palette.divider)
        .bg(palette.field)
        .font_weight(FontWeight::MEDIUM)
}

/// A loader turning once a second, for work under way. With reduced motion GPUI shows it
/// still.
pub fn spinner(size: f32, color: impl Into<Hsla>) -> impl IntoElement {
    icon(LOADER, size, color).with_animation(
        "spinner",
        Animation::new(SPIN).repeat(),
        |loader, t| loader.with_transformation(Transformation::rotate(percentage(t))),
    )
}

/// Over a picture on its way: a faint veil and a light band sweeping across it. With reduced
/// motion GPUI shows the band's last place (off the edge), so the veil alone stays.
pub fn shimmer() -> impl IntoElement {
    let light = hsla(0., 0., 1., 0.16);
    let clear = hsla(0., 0., 1., 0.);
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(hsla(0., 0., 1., 0.05))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(0.5))
                .flex()
                .child(div().flex_1().bg(linear_gradient(
                    90.,
                    linear_color_stop(clear, 0.),
                    linear_color_stop(light, 1.),
                )))
                .child(div().flex_1().bg(linear_gradient(
                    90.,
                    linear_color_stop(light, 0.),
                    linear_color_stop(clear, 1.),
                )))
                .with_animation("shimmer", Animation::new(SHIMMER).repeat(), |band, t| {
                    band.left(relative(-0.5 + 1.5 * t))
                }),
        )
}
