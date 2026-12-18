//! The banners' own pictures (notices' and the game's events'): decoded within limits, kept
//! in a cache of bounded size, and downloaded again when a try fails in a way that may pass.
//!
//! Any server the player adds names its pictures, so nothing here trusts their number or size:
//! a picture is decoded only up to [`MAX_DECODE`] bytes, kept at most [`MAX_WIDTH`] by
//! [`MAX_HEIGHT`] (the banner's size on the largest screens), and the cache holds at most
//! [`BUDGET`] bytes of decoded pictures and [`MAX_KEPT`] pictures, dropping the least lately
//! wanted first.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::time::{Duration, Instant};

use image::imageops::FilterType;
use image::{ImageFormat, ImageReader, Limits, RgbaImage};

use crate::news::{PictureError, PictureFormat, picture_format};

/// A picture is kept at most this wide...
pub const MAX_WIDTH: u32 = 1024;
/// ...and this high (the banner is 330 by 108 points; three pixels a point at most).
pub const MAX_HEIGHT: u32 = 512;
/// The most memory decoding one picture may take, in bytes: a larger one is refused.
pub const MAX_DECODE: u64 = 32 * 1024 * 1024;
/// The decoded pictures kept, in bytes.
pub const BUDGET: usize = 24 * 1024 * 1024;
/// The most pictures kept, however small.
pub const MAX_KEPT: usize = 64;
/// Downloads under way at once.
pub const MAX_DOWNLOADS: usize = 4;
/// The waits before the second and the third try, after a failure that may pass.
pub const RETRIES: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(8)];
/// A picture that failed every try is tried again when it is wanted after this long.
pub const TRY_AGAIN_AFTER: Duration = Duration::from_secs(5 * 60);

/// A downloaded picture decoded (RGBA), its first frame only, made to fit [`MAX_WIDTH`] by
/// [`MAX_HEIGHT`].
pub fn decode(bytes: &[u8]) -> Result<RgbaImage, PictureError> {
    let format = picture_format(bytes)
        .ok_or_else(|| PictureError::NotAPicture("not PNG, JPEG, GIF or WebP".into()))?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), image_format(format));
    reader.limits(limits);
    let picture = reader
        .decode()
        .map_err(|e| PictureError::NotAPicture(e.to_string()))?;
    let size = (picture.width(), picture.height());
    let (width, height) = fit(size, (MAX_WIDTH, MAX_HEIGHT));
    let picture = if (width, height) == size {
        picture
    } else {
        picture.resize_exact(width, height, FilterType::Triangle)
    };
    Ok(picture.into_rgba8())
}

/// `size` made to fit within `bound`, keeping its shape; never larger, never empty.
pub fn fit(size: (u32, u32), bound: (u32, u32)) -> (u32, u32) {
    let (w, h) = (u64::from(size.0.max(1)), u64::from(size.1.max(1)));
    let (bw, bh) = (u64::from(bound.0.max(1)), u64::from(bound.1.max(1)));
    if w <= bw && h <= bh {
        return (w as u32, h as u32);
    }
    // The tighter side sets the scale.
    if w * bh >= h * bw {
        (bw as u32, (h * bw / w).max(1) as u32)
    } else {
        ((w * bh / h).max(1) as u32, bh as u32)
    }
}

fn image_format(format: PictureFormat) -> ImageFormat {
    match format {
        PictureFormat::Png => ImageFormat::Png,
        PictureFormat::Jpeg => ImageFormat::Jpeg,
        PictureFormat::Gif => ImageFormat::Gif,
        PictureFormat::Webp => ImageFormat::WebP,
    }
}

#[derive(Debug)]
enum Entry<T> {
    /// To download once `at` comes; `failures` earlier tries failed.
    Queued {
        failures: usize,
        at: Instant,
    },
    Loading {
        failures: usize,
    },
    Ready {
        picture: T,
        size: usize,
        used: u64,
    },
    /// Every try failed, the last at `at`.
    Failed {
        at: Instant,
    },
}

/// What came of a download.
#[derive(Debug)]
pub struct Finished<T> {
    /// The picture is tried again after this wait: download what
    /// [`Pictures::next_download`] gives then.
    pub retry_in: Option<Duration>,
    /// Pictures no longer kept, to free wherever they were drawn.
    pub dropped: Vec<T>,
}

/// The banners' pictures by URL: kept, on their way, or failed.
#[derive(Debug)]
pub struct Pictures<T> {
    entries: HashMap<String, Entry<T>>,
    /// The pictures the banners show now, in their order.
    wanted: Vec<String>,
    wanted_set: HashSet<String>,
    budget: usize,
    used: usize,
    tick: u64,
}

impl<T> Default for Pictures<T> {
    fn default() -> Self {
        Pictures::new(BUDGET)
    }
}

impl<T> Pictures<T> {
    /// A cache keeping at most `budget` bytes of pictures.
    pub fn new(budget: usize) -> Self {
        Pictures {
            entries: HashMap::new(),
            wanted: Vec::new(),
            wanted_set: HashSet::new(),
            budget,
            used: 0,
            tick: 0,
        }
    }

    /// The banners now show these pictures, in this order: the ones not kept are queued (a
    /// failed one only [`TRY_AGAIN_AFTER`] its last try), the kept ones count as just used, and
    /// queued or failed ones no longer shown are forgotten. Kept ones stay, for a later return.
    pub fn want<'a>(&mut self, urls: impl IntoIterator<Item = &'a str>, now: Instant) {
        self.wanted.clear();
        self.wanted_set.clear();
        for url in urls {
            if self.wanted_set.insert(url.to_owned()) {
                self.wanted.push(url.to_owned());
            }
        }
        for url in &self.wanted {
            self.tick += 1;
            match self.entries.get_mut(url) {
                None => {
                    let queued = Entry::Queued {
                        failures: 0,
                        at: now,
                    };
                    self.entries.insert(url.clone(), queued);
                }
                Some(Entry::Ready { used, .. }) => *used = self.tick,
                Some(entry @ Entry::Failed { .. }) => {
                    if let Entry::Failed { at } = *entry
                        && now.saturating_duration_since(at) >= TRY_AGAIN_AFTER
                    {
                        *entry = Entry::Queued {
                            failures: 0,
                            at: now,
                        };
                    }
                }
                Some(Entry::Queued { .. } | Entry::Loading { .. }) => {}
            }
        }
        let wanted = &self.wanted_set;
        self.entries.retain(|url, entry| {
            matches!(entry, Entry::Ready { .. } | Entry::Loading { .. }) || wanted.contains(url)
        });
    }

    /// The next picture to download now, in the banners' order, while fewer than
    /// [`MAX_DOWNLOADS`] are under way; it then counts as under way.
    pub fn next_download(&mut self, now: Instant) -> Option<String> {
        let loading = self
            .entries
            .values()
            .filter(|e| matches!(e, Entry::Loading { .. }))
            .count();
        if loading >= MAX_DOWNLOADS {
            return None;
        }
        let url = self.wanted.iter().find(
            |url| matches!(self.entries.get(*url), Some(Entry::Queued { at, .. }) if *at <= now),
        )?;
        let entry = self.entries.get_mut(url)?;
        if let Entry::Queued { failures, .. } = *entry {
            *entry = Entry::Loading { failures };
        }
        Some(url.clone())
    }

    /// A download under way ended: with the picture and its size in bytes, or how it failed.
    /// A failure that may pass is tried again while the picture is wanted, at most
    /// [`RETRIES`] more times.
    pub fn finished(
        &mut self,
        url: &str,
        result: Result<(T, usize), PictureError>,
        now: Instant,
    ) -> Finished<T> {
        let mut done = Finished {
            retry_in: None,
            dropped: Vec::new(),
        };
        let Some(&Entry::Loading { failures }) = self.entries.get(url) else {
            done.dropped.extend(result.ok().map(|(picture, _)| picture));
            return done;
        };
        let wanted = self.wanted_set.contains(url);
        match result {
            Ok((picture, size)) if size > self.budget => {
                self.fail(url, wanted, now);
                done.dropped.push(picture);
            }
            Ok((picture, size)) => {
                self.tick += 1;
                let used = self.tick;
                self.entries.insert(
                    url.to_owned(),
                    Entry::Ready {
                        picture,
                        size,
                        used,
                    },
                );
                self.used += size;
                done.dropped = self.make_room(url);
            }
            Err(e) if e.may_pass() && wanted && failures < RETRIES.len() => {
                let wait = RETRIES[failures];
                self.entries.insert(
                    url.to_owned(),
                    Entry::Queued {
                        failures: failures + 1,
                        at: now + wait,
                    },
                );
                done.retry_in = Some(wait);
            }
            Err(_) => self.fail(url, wanted, now),
        }
        done
    }

    fn fail(&mut self, url: &str, wanted: bool, now: Instant) {
        if wanted {
            self.entries
                .insert(url.to_owned(), Entry::Failed { at: now });
        } else {
            self.entries.remove(url);
        }
    }

    /// Drops pictures until the kept ones fit: first the ones no banner shows now, then the
    /// shown ones, least lately used first; never `newest`.
    fn make_room(&mut self, newest: &str) -> Vec<T> {
        let mut dropped = Vec::new();
        while self.used > self.budget || self.kept() > MAX_KEPT {
            let victim = self
                .entries
                .iter()
                .filter_map(|(url, entry)| match entry {
                    Entry::Ready { used, .. } if url != newest => {
                        Some(((self.wanted_set.contains(url), *used), url.clone()))
                    }
                    _ => None,
                })
                .min()
                .map(|(_, url)| url);
            let Some(victim) = victim else { break };
            if let Some(Entry::Ready { picture, size, .. }) = self.entries.remove(&victim) {
                self.used -= size;
                dropped.push(picture);
            }
        }
        dropped
    }

    /// The picture, once kept.
    pub fn get(&self, url: &str) -> Option<&T> {
        match self.entries.get(url) {
            Some(Entry::Ready { picture, .. }) => Some(picture),
            _ => None,
        }
    }

    /// The picture's first try is still to come or under way. Later tries go on unseen: the
    /// banner shows the kit's art meanwhile, and the picture when it comes.
    pub fn first_try(&self, url: &str) -> bool {
        matches!(
            self.entries.get(url),
            Some(Entry::Queued { failures: 0, .. } | Entry::Loading { failures: 0 })
        )
    }

    /// The picture failed every try.
    pub fn failed(&self, url: &str) -> bool {
        matches!(self.entries.get(url), Some(Entry::Failed { .. }))
    }

    /// Bytes of pictures kept.
    pub fn used(&self) -> usize {
        self.used
    }

    /// Pictures kept.
    pub fn kept(&self) -> usize {
        self.entries
            .values()
            .filter(|e| matches!(e, Entry::Ready { .. }))
            .count()
    }

    /// Pictures queued, under way or failed: everything else known besides the kept ones.
    pub fn others(&self) -> usize {
        self.entries.len() - self.kept()
    }
}
