//! Frosted panels, as Collapse's acrylic: a blurred copy of the Home art the size of the
//! window, of which each panel shows the part behind it (rounded like the panel), under a
//! tint. GPUI cannot blur what is behind an element, so the blur is made once, here.

use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{Bounds, Corners, Hsla, Pixels, RenderImage, canvas, div, point, px};
use image::imageops::{self, FilterType};
use launcher_model::art::cover_crop;

/// The blurred copy is a quarter of the window's size; it is smooth when scaled up.
const SHRINK: u32 = 4;
/// Blur strength at that size (a sigma of 24 window pixels).
const SIGMA: f32 = 6.;

/// A blurred copy of `jpeg` as it covers a `view` (width, height), or `None` when the
/// picture does not read.
pub fn blurred(jpeg: &[u8], view: (u32, u32)) -> Option<Arc<RenderImage>> {
    let picture = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .map_err(|e| log::error!("the Home art does not read: {e}"))
        .ok()?
        .to_rgba8();
    let crop = cover_crop(picture.dimensions(), view)?;
    let shown = imageops::crop_imm(&picture, crop.x, crop.y, crop.width, crop.height).to_image();
    let small = imageops::resize(
        &shown,
        (view.0 / SHRINK).max(1),
        (view.1 / SHRINK).max(1),
        FilterType::Triangle,
    );
    let mut frosted = imageops::fast_blur(&small, SIGMA);
    // GPUI keeps pictures as BGRA.
    for pixel in frosted.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(frosted)])))
}

/// The backdrop of a panel with corners of `radius`: the blurred art behind it (when made)
/// under `tint`. Put it first among the panel's children.
pub fn backdrop(blur: Option<Arc<RenderImage>>, radius: f32, tint: Hsla) -> impl IntoElement {
    let corners = Corners::all(px(radius));
    div()
        .absolute()
        .inset_0()
        .when_some(blur, |d, blur| {
            d.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let whole: Bounds<Pixels> =
                            Bounds::new(point(px(0.), px(0.)), window.viewport_size());
                        if let Err(e) = window.paint_image(bounds, whole, corners, blur, 0, false) {
                            log::error!("frost: {e}");
                        }
                    },
                )
                .size_full(),
            )
        })
        .child(div().absolute().inset_0().rounded(px(radius)).bg(tint))
}
