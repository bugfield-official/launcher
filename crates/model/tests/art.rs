use launcher_model::art::{Crop, cover_crop};

fn crop(x: u32, y: u32, width: u32, height: u32) -> Option<Crop> {
    Some(Crop {
        x,
        y,
        width,
        height,
    })
}

#[test]
fn the_same_shape_shows_the_whole_picture() {
    assert_eq!(cover_crop((1600, 900), (1280, 720)), crop(0, 0, 1600, 900));
    // Smaller than the view: scaled up, still whole.
    assert_eq!(cover_crop((320, 180), (1280, 720)), crop(0, 0, 320, 180));
}

#[test]
fn a_taller_picture_loses_top_and_bottom_equally() {
    // The Home art: 1600x1112 in the 1280x720 window shows 1600x900 from y 106.
    assert_eq!(
        cover_crop((1600, 1112), (1280, 720)),
        crop(0, 106, 1600, 900)
    );
}

#[test]
fn a_wider_picture_loses_its_sides_equally() {
    assert_eq!(
        cover_crop((2000, 720), (1280, 720)),
        crop(360, 0, 1280, 720)
    );
    assert_eq!(cover_crop((101, 100), (100, 100)), crop(0, 0, 100, 100));
}

#[test]
fn nothing_has_no_crop() {
    for (picture, view) in [
        ((0, 10), (10, 10)),
        ((10, 0), (10, 10)),
        ((10, 10), (0, 10)),
        ((10, 10), (10, 0)),
    ] {
        assert_eq!(cover_crop(picture, view), None, "{picture:?} {view:?}");
    }
}

#[test]
fn every_crop_fits_inside_the_picture_with_the_views_shape() {
    let sizes = [
        1, 2, 3, 7, 100, 333, 720, 1080, 1112, 1280, 1600, 1920, 4096,
    ];
    for &pw in &sizes {
        for &ph in &sizes {
            for (vw, vh) in [(1280, 720), (340, 150), (1, 1), (3, 7)] {
                let c = cover_crop((pw, ph), (vw, vh)).unwrap();
                assert!(
                    c.x + c.width <= pw && c.y + c.height <= ph,
                    "{pw}x{ph} {c:?}"
                );
                assert!(
                    c.width == pw || c.height == ph,
                    "{pw}x{ph} in {vw}x{vh}: {c:?}"
                );
                // The crop's shape is the view's, to within a pixel of rounding.
                let error =
                    (u64::from(c.width) * vh as u64).abs_diff(u64::from(c.height) * vw as u64);
                assert!(error <= vw.max(vh) as u64, "{pw}x{ph} in {vw}x{vh}: {c:?}");
                // Centred: the cut is split evenly, give or take a pixel.
                assert!(
                    (pw - c.width) / 2 == c.x && (ph - c.height) / 2 == c.y,
                    "{c:?}"
                );
            }
        }
    }
}

#[test]
fn huge_pictures_do_not_overflow() {
    let c = cover_crop((u32::MAX, 1), (1, u32::MAX)).unwrap();
    assert_eq!((c.width, c.height), (1, 1));
    assert_eq!(c.x, (u32::MAX - 1) / 2);
}
