//! The window's layers, back to front: the art, the page, the rail, the title bar, and the
//! open menu or notice.

use gpui_kit::prelude::*;
use gpui_kit::{Context, ObjectFit, Window, div, img, px, rgb};

use crate::app::{Launcher, Page};
use crate::frost;
use crate::widgets::fade_in;

/// Behind the art, and in its place when the kit has none.
const BACKDROP: u32 = 0x141a2e;

impl Launcher {
    /// A frosted panel's backdrop, for corners of `radius`.
    pub(crate) fn backdrop(&self, radius: f32) -> impl IntoElement {
        frost::backdrop(self.blur.clone(), radius, self.palette().panel)
    }
}

impl Render for Launcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.time_status(cx);
        let p = self.palette();
        // Settings and Login sit on the blurred art; until it is made, on the art itself.
        let blurred_page = self.page != Page::Home && self.blur.is_some();
        let art = self.kit.home_art.clone().filter(|_| !blurred_page);
        let page = match self.page {
            Page::Home => self.render_home(cx),
            Page::Settings => self.render_settings(cx),
            Page::Login => self.render_login(cx),
            Page::Password => self.render_password(cx),
        };
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(BACKDROP))
            .text_size(px(14.))
            .text_color(p.ink)
            .when_some(art, |root, art| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(img(art).size_full().object_fit(ObjectFit::Cover)),
                )
            })
            .when(blurred_page, |root| {
                root.child(frost::backdrop(
                    self.blur.clone(),
                    0.,
                    gpui_kit::transparent_black(),
                ))
            })
            .child(fade_in(
                div().absolute().inset_0().child(page),
                ("page", self.page as usize),
            ))
            .child(self.render_rail(cx))
            .child(self.render_title_bar(cx))
            .children(self.render_overlay(cx))
    }
}
