use std::io::Cursor;
use std::time::{Duration, Instant};

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use launcher_model::news::{MAX_IMAGE, PictureError};
use launcher_model::pictures::{
    BUDGET, MAX_DECODE, MAX_DOWNLOADS, MAX_HEIGHT, MAX_KEPT, MAX_WIDTH, Pictures, RETRIES,
    TRY_AGAIN_AFTER, decode, fit,
};

// Decoding.

fn encoded(picture: &RgbaImage, format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let picture = if format == ImageFormat::Jpeg {
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(picture.clone()).to_rgb8())
    } else {
        DynamicImage::ImageRgba8(picture.clone())
    };
    picture.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

fn checker(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        if (x + y) % 2 == 0 {
            Rgba([200, 30, 60, 255])
        } else {
            Rgba([10, 220, 90, 255])
        }
    })
}

#[test]
fn every_picture_format_decodes() {
    let picture = checker(40, 20);
    for format in [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Gif,
        ImageFormat::WebP,
    ] {
        let decoded = decode(&encoded(&picture, format)).unwrap();
        assert_eq!(decoded.dimensions(), (40, 20), "{format:?}");
    }
    // Lossless formats keep every pixel.
    assert_eq!(
        decode(&encoded(&picture, ImageFormat::Png)).unwrap(),
        picture
    );
    assert_eq!(
        decode(&encoded(&picture, ImageFormat::WebP)).unwrap(),
        picture
    );
}

#[test]
fn a_picture_at_the_largest_size_is_kept_as_it_is() {
    let picture = checker(MAX_WIDTH, MAX_HEIGHT);
    let decoded = decode(&encoded(&picture, ImageFormat::Png)).unwrap();
    assert_eq!(decoded, picture);
}

#[test]
fn larger_pictures_are_made_to_fit_keeping_their_shape() {
    for ((w, h), want) in [
        ((MAX_WIDTH + 1, 10), (MAX_WIDTH, 9)),
        ((2048, 256), (1024, 128)),
        ((600, 1200), (256, 512)),
        ((3000, 1000), (1024, 341)),
    ] {
        let picture = RgbaImage::from_pixel(w, h, Rgba([1, 2, 3, 255]));
        let decoded = decode(&encoded(&picture, ImageFormat::Png)).unwrap();
        assert_eq!(decoded.dimensions(), want, "{w}x{h}");
        assert!(decoded.pixels().all(|p| *p == Rgba([1, 2, 3, 255])));
    }
}

#[test]
fn bytes_that_are_not_a_picture_are_refused() {
    let png = encoded(&checker(8, 8), ImageFormat::Png);
    for bytes in [
        &b""[..],
        b"<html>not found</html>",
        b"BM\x00\x00",
        &png[..png.len() / 2],
        &png[..12],
    ] {
        let e = decode(bytes).unwrap_err();
        assert!(matches!(e, PictureError::NotAPicture(_)), "{e:?}");
        assert!(!e.may_pass());
    }
}

/// A picture whose decoding would take more than MAX_DECODE bytes is refused before its
/// pixels are read: a small download cannot make the launcher take gigabytes.
#[test]
fn a_picture_too_large_to_decode_is_refused() {
    // A large picture within the limit decodes (8-bit grey: a byte a pixel, a quarter of it).
    let side = (MAX_DECODE as f64).sqrt() as u32 / 2;
    let grey = DynamicImage::ImageLuma8(image::GrayImage::new(side, side));
    let mut bytes = Cursor::new(Vec::new());
    grey.write_to(&mut bytes, ImageFormat::Png).unwrap();
    assert!(decode(bytes.get_ref()).is_ok());

    // PNGs that only say how large they are, with no pixels: 3000 by 3000 RGBA (36 MB, over
    // MAX_DECODE but far under the image library's own limit) is refused for its size;
    // 2800 by 2800 (31.4 MB) gets past the size and fails for its missing pixels.
    let png = png_header_only(3000, 3000);
    assert!(png.len() < 100 && (png.len() as u64) < MAX_IMAGE);
    let e = decode(&png).unwrap_err();
    assert!(matches!(e, PictureError::NotAPicture(_)), "{e:?}");
    assert!(e.to_string().to_lowercase().contains("limit"), "{e}");
    let e = decode(&png_header_only(2800, 2800)).unwrap_err();
    assert!(matches!(e, PictureError::NotAPicture(_)), "{e:?}");
    assert!(!e.to_string().to_lowercase().contains("limit"), "{e}");
}

/// A PNG of `width` by `height` RGBA pixels with its header, an empty data chunk and its end.
fn png_header_only(width: u32, height: u32) -> Vec<u8> {
    let mut ihdr = Vec::new();
    ihdr.extend(width.to_be_bytes());
    ihdr.extend(height.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    // An empty zlib stream.
    let idat = [0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
    for (kind, data) in [(&b"IHDR"[..], &ihdr[..]), (b"IDAT", &idat), (b"IEND", &[])] {
        png.extend((data.len() as u32).to_be_bytes());
        let mut chunk = kind.to_vec();
        chunk.extend(data);
        png.extend(&chunk);
        png.extend(crc32(&chunk).to_be_bytes());
    }
    png
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[test]
fn fit_keeps_the_shape_within_the_bound_and_never_enlarges() {
    let bound = (1024, 512);
    assert_eq!(fit((300, 100), bound), (300, 100));
    assert_eq!(fit((1024, 512), bound), (1024, 512));
    assert_eq!(fit((1025, 512), bound), (1024, 511));
    assert_eq!(fit((1024, 513), bound), (1022, 512));
    assert_eq!(fit((4096, 2048), bound), (1024, 512));
    assert_eq!(fit((2000, 500), bound), (1024, 256));
    assert_eq!(fit((500, 2000), bound), (128, 512));
    // Extreme shapes keep at least one pixel a side.
    assert_eq!(fit((1_000_000, 1), bound), (1024, 1));
    assert_eq!(fit((1, 1_000_000), bound), (1, 512));
    assert_eq!(fit((u32::MAX, u32::MAX), bound), (512, 512));
    // Empty sizes count as one pixel.
    assert_eq!(fit((0, 0), bound), (1, 1));
    assert_eq!(fit((0, 5000), bound), (1, 512));
}

// The cache.

const MIB: usize = 1024 * 1024;

fn ok(name: &'static str, size: usize) -> Result<(&'static str, usize), PictureError> {
    Ok((name, size))
}

fn busy() -> Result<(&'static str, usize), PictureError> {
    Err(PictureError::Unreachable("status 503".into()))
}

/// Every download that is due, in order.
fn due(pictures: &mut Pictures<&'static str>, now: Instant) -> Vec<String> {
    std::iter::from_fn(|| pictures.next_download(now)).collect()
}

#[test]
fn wanted_pictures_download_in_the_banners_order_a_few_at_a_time() {
    let now = Instant::now();
    let mut pictures = Pictures::default();
    let urls = ["a", "b", "c", "d", "e", "f"];
    pictures.want(urls, now);
    assert!(urls.iter().all(|u| pictures.first_try(u)));
    let first = due(&mut pictures, now);
    assert_eq!(first, urls[..MAX_DOWNLOADS]);
    assert_eq!(pictures.next_download(now), None);

    let done = pictures.finished("b", ok("B", 10), now);
    assert!(done.retry_in.is_none() && done.dropped.is_empty());
    assert_eq!(pictures.get("b"), Some(&"B"));
    assert!(!pictures.first_try("b"));
    assert_eq!(due(&mut pictures, now), ["e"]);
    pictures.finished("a", ok("A", 10), now);
    assert_eq!(due(&mut pictures, now), ["f"]);
    assert_eq!(pictures.next_download(now), None);
}

#[test]
fn a_url_wanted_twice_downloads_once() {
    let now = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a", "b", "a", "a"], now);
    assert_eq!(due(&mut pictures, now), ["a", "b"]);
    // Wanted again while under way: not asked for twice.
    pictures.want(["a", "b"], now);
    assert_eq!(due(&mut pictures, now), Vec::<String>::new());
}

#[test]
fn a_kept_picture_is_not_downloaded_again() {
    let now = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a"], now);
    due(&mut pictures, now);
    pictures.finished("a", ok("A", 10), now);
    // Another server's banners, then back.
    pictures.want(["x"], now);
    pictures.want(["a"], now);
    assert_eq!(due(&mut pictures, now), Vec::<String>::new());
    assert_eq!(pictures.get("a"), Some(&"A"));
}

#[test]
fn a_failure_that_may_pass_is_tried_twice_more_after_a_wait() {
    let start = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a"], start);
    due(&mut pictures, start);

    let done = pictures.finished("a", busy(), start);
    assert_eq!(done.retry_in, Some(RETRIES[0]));
    // Not before the wait; the banner shows the kit's art meanwhile.
    assert!(!pictures.first_try("a") && !pictures.failed("a"));
    assert_eq!(
        pictures.next_download(start + RETRIES[0] - Duration::from_millis(1)),
        None
    );
    let second = start + RETRIES[0];
    assert_eq!(due(&mut pictures, second), ["a"]);

    let done = pictures.finished("a", busy(), second);
    assert_eq!(done.retry_in, Some(RETRIES[1]));
    assert_eq!(pictures.next_download(second + RETRIES[1] / 2), None);
    let third = second + RETRIES[1];
    assert_eq!(due(&mut pictures, third), ["a"]);

    let done = pictures.finished("a", busy(), third);
    assert_eq!(done.retry_in, None);
    assert!(pictures.failed("a"));
    assert_eq!(
        pictures.next_download(third + Duration::from_secs(3600)),
        None
    );
}

#[test]
fn a_retry_that_succeeds_keeps_the_picture() {
    let start = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a"], start);
    due(&mut pictures, start);
    pictures.finished("a", busy(), start);
    let later = start + RETRIES[0];
    assert_eq!(due(&mut pictures, later), ["a"]);
    let done = pictures.finished("a", ok("A", 10), later);
    assert!(done.retry_in.is_none());
    assert_eq!(pictures.get("a"), Some(&"A"));
    assert!(!pictures.failed("a"));
}

#[test]
fn failures_that_do_not_pass_are_not_tried_again_soon() {
    let now = Instant::now();
    for e in [
        PictureError::NotHttp("ftp://a".into()),
        PictureError::Status(404),
        PictureError::Status(302),
        PictureError::TooLarge,
        PictureError::NotAPicture("html".into()),
        PictureError::Failed("bad certificate".into()),
    ] {
        let mut pictures = Pictures::<&str>::default();
        pictures.want(["a"], now);
        due(&mut pictures, now);
        let done = pictures.finished("a", Err(e), now);
        assert_eq!(done.retry_in, None);
        assert!(pictures.failed("a"));
        assert!(!pictures.first_try("a"));
        assert_eq!(pictures.next_download(now + RETRIES[1] * 10), None);
    }
}

#[test]
fn a_failed_picture_is_tried_again_when_wanted_after_a_while() {
    let start = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a"], start);
    due(&mut pictures, start);
    pictures.finished("a", Err(PictureError::Status(404)), start);

    let soon = start + TRY_AGAIN_AFTER - Duration::from_secs(1);
    pictures.want(["a"], soon);
    assert!(pictures.failed("a"));
    assert_eq!(pictures.next_download(soon), None);

    let later = start + TRY_AGAIN_AFTER;
    pictures.want(["a"], later);
    assert!(pictures.first_try("a"));
    assert_eq!(due(&mut pictures, later), ["a"]);
    pictures.finished("a", ok("A", 10), later);
    assert_eq!(pictures.get("a"), Some(&"A"));
}

#[test]
fn pictures_no_longer_shown_are_not_tried_again() {
    let now = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a", "b"], now);
    due(&mut pictures, now);
    // The player moved to another server while both were on their way.
    pictures.want(["x"], now);
    let done = pictures.finished("a", busy(), now);
    assert_eq!(done.retry_in, None);
    assert!(!pictures.failed("a") && !pictures.first_try("a"));
    pictures.finished("b", Err(PictureError::Status(404)), now);
    assert!(!pictures.failed("b"));
    assert_eq!(pictures.others(), 1);
    pictures.want(["c"], now);
    assert_eq!(due(&mut pictures, now), ["c"]);
}

#[test]
fn a_picture_that_comes_after_it_left_the_banners_is_still_kept() {
    let now = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a"], now);
    due(&mut pictures, now);
    pictures.want(["x"], now);
    pictures.finished("a", ok("A", 10), now);
    assert_eq!(pictures.get("a"), Some(&"A"));
}

#[test]
fn a_retry_waiting_is_forgotten_when_its_banner_goes() {
    let now = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a"], now);
    due(&mut pictures, now);
    pictures.finished("a", busy(), now);
    pictures.want(["x"], now);
    assert_eq!(due(&mut pictures, now + RETRIES[0]), ["x"]);
    assert_eq!(pictures.others(), 1);
}

#[test]
fn queued_and_failed_pictures_are_forgotten_with_their_banners() {
    let now = Instant::now();
    let mut pictures = Pictures::<&str>::default();
    // A server that names many pictures, every one failing.
    let many: Vec<String> = (0..1000).map(|i| format!("p{i}")).collect();
    pictures.want(many.iter().map(String::as_str), now);
    while let Some(url) = pictures.next_download(now) {
        pictures.finished(&url, Err(PictureError::Status(404)), now);
    }
    assert_eq!(pictures.others(), 1000);
    pictures.want(["a"], now);
    assert_eq!(pictures.others(), 1);
    assert_eq!(pictures.kept(), 0);
}

#[test]
fn a_finish_for_a_download_never_started_changes_nothing() {
    let now = Instant::now();
    let mut pictures = Pictures::default();
    pictures.want(["a"], now);
    let done = pictures.finished("a", ok("A", 10), now);
    assert_eq!(done.dropped, ["A"]);
    assert_eq!(pictures.get("a"), None);
    assert!(pictures.first_try("a"));
    let done = pictures.finished("z", ok("Z", 10), now);
    assert_eq!(done.dropped, ["Z"]);
    assert_eq!(pictures.used(), 0);
}

/// Loads `urls` one by one as wanted at `now`, each of `size` bytes; returns what was dropped.
fn load(
    pictures: &mut Pictures<&'static str>,
    urls: &[&'static str],
    size: usize,
    now: Instant,
) -> Vec<&'static str> {
    let mut dropped = Vec::new();
    for url in urls {
        pictures.want([*url], now);
        let started = pictures.next_download(now).unwrap();
        assert_eq!(started, *url);
        dropped.extend(pictures.finished(url, ok(url, size), now).dropped);
    }
    dropped
}

#[test]
fn the_cache_drops_the_least_lately_wanted_pictures_to_stay_in_budget() {
    let now = Instant::now();
    let mut pictures = Pictures::new(10 * MIB);
    assert!(load(&mut pictures, &["a", "b", "c"], 3 * MIB, now).is_empty());
    assert_eq!(pictures.used(), 9 * MIB);
    // Exactly at the budget still fits.
    pictures.want(["d"], now);
    due(&mut pictures, now);
    assert!(pictures.finished("d", ok("d", MIB), now).dropped.is_empty());
    assert_eq!(pictures.used(), 10 * MIB);
    // One byte more drops the oldest.
    pictures.want(["e"], now);
    due(&mut pictures, now);
    assert_eq!(pictures.finished("e", ok("e", 1), now).dropped, ["a"]);
    assert_eq!(pictures.used(), 7 * MIB + 1);
    assert_eq!(pictures.get("a"), None);

    // Wanting "b" again makes it the latest used: "c" goes before it.
    pictures.want(["b"], now);
    pictures.want(["f"], now);
    due(&mut pictures, now);
    assert_eq!(pictures.finished("f", ok("f", 3 * MIB), now).dropped, ["c"]);
    assert!(pictures.get("b").is_some());
    assert!(pictures.used() <= 10 * MIB);
}

#[test]
fn pictures_shown_now_go_last() {
    let now = Instant::now();
    let mut pictures = Pictures::new(10 * MIB);
    // "old" from another server, then this server's three.
    load(&mut pictures, &["old"], 3 * MIB, now);
    pictures.want(["s1", "s2", "s3"], now);
    let started = due(&mut pictures, now);
    assert_eq!(started, ["s1", "s2", "s3"]);
    assert!(
        pictures
            .finished("s1", ok("s1", 3 * MIB), now)
            .dropped
            .is_empty()
    );
    assert_eq!(
        pictures.finished("s2", ok("s2", 5 * MIB), now).dropped,
        ["old"]
    );
    // Only shown ones are left: the least lately used goes, never the one just come.
    assert_eq!(
        pictures.finished("s3", ok("s3", 6 * MIB), now).dropped,
        ["s1", "s2"]
    );
    assert_eq!(pictures.get("s3"), Some(&"s3"));
    assert_eq!(pictures.used(), 6 * MIB);
}

#[test]
fn a_picture_larger_than_the_whole_budget_is_not_kept() {
    let now = Instant::now();
    let mut pictures = Pictures::new(10 * MIB);
    load(&mut pictures, &["a"], MIB, now);
    pictures.want(["huge"], now);
    due(&mut pictures, now);
    let done = pictures.finished("huge", ok("huge", 10 * MIB + 1), now);
    assert_eq!(done.dropped, ["huge"]);
    assert_eq!(done.retry_in, None);
    assert!(pictures.failed("huge"));
    // What was kept stays.
    assert_eq!(pictures.get("a"), Some(&"a"));
    assert_eq!(pictures.used(), MIB);
}

#[test]
fn at_most_max_kept_pictures_are_kept_however_small() {
    let now = Instant::now();
    let mut pictures = Pictures::default();
    let names: Vec<&'static str> = (0..MAX_KEPT + 5)
        .map(|i| &*Box::leak(format!("p{i}").into_boxed_str()))
        .collect();
    let dropped = load(&mut pictures, &names, 4, now);
    assert_eq!(pictures.kept(), MAX_KEPT);
    assert_eq!(dropped, names[..5]);
    assert_eq!(pictures.used(), 4 * MAX_KEPT);
}

#[test]
fn the_default_budget_holds_a_full_set_of_banners() {
    // Every picture at the largest size kept, RGBA.
    let largest = (MAX_WIDTH * MAX_HEIGHT * 4) as usize;
    assert!(BUDGET / largest >= 12, "{}", BUDGET / largest);
    let now = Instant::now();
    let mut pictures = Pictures::default();
    let names: Vec<&'static str> = (0..BUDGET / largest)
        .map(|i| &*Box::leak(format!("p{i}").into_boxed_str()))
        .collect();
    assert!(load(&mut pictures, &names, largest, now).is_empty());
    assert_eq!(load(&mut pictures, &["one-more"], largest, now), ["p0"]);
}
