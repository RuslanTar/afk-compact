//! watch/heading: a section heading as the key of its counts (plugin/helper/lib/watch/shape.pm `_slug`).

use crate::corelib::util;
use crate::jsonc::PStr;

/// watch::shape::_slug: the heading's first three words of `[a-z0-9]`, lower-cased and joined by `_`;
/// `other` when there is none (and for a lone `0`, which Perl reads as false).
pub fn slug(heading: &PStr) -> String {
    let h = String::from_utf8_lossy(&util::lc(heading).b).into_owned();
    let words: Vec<&str> = h
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|w| !w.is_empty())
        .take(3)
        .collect();
    match words.join("_") {
        s if s.is_empty() || s == "0" => "other".into(),
        s => s,
    }
}
