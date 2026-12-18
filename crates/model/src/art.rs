//! Where a picture sits when it covers a view: the part of the picture the view shows.

/// A rectangle of a picture, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The part of a `picture` (width, height) shown when it covers a `view` (width, height):
/// scaled to fill the view and centred, as CSS `object-fit: cover` and GPUI's
/// `ObjectFit::Cover` show it. `None` when either has no area.
pub fn cover_crop(picture: (u32, u32), view: (u32, u32)) -> Option<Crop> {
    let (pw, ph) = picture;
    let (vw, vh) = view;
    if pw == 0 || ph == 0 || vw == 0 || vh == 0 {
        return None;
    }
    // Compare aspect ratios without floats: pw/ph against vw/vh.
    let (width, height) = if u64::from(pw) * u64::from(vh) > u64::from(vw) * u64::from(ph) {
        // The picture is wider than the view: full height, cut the sides.
        let width = (u64::from(ph) * u64::from(vw)).div_ceil(u64::from(vh)) as u32;
        (width.min(pw), ph)
    } else {
        // Taller (or the same shape): full width, cut top and bottom.
        let height = (u64::from(pw) * u64::from(vh)).div_ceil(u64::from(vw)) as u32;
        (pw, height.min(ph))
    };
    Some(Crop {
        x: (pw - width) / 2,
        y: (ph - height) / 2,
        width,
        height,
    })
}
