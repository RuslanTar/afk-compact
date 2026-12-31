//! watch/files: the rest of watch::io (plugin/helper/lib/watch/io.pm `local_date`, `sha256_hex`,
//! `write_atomic`); `io` has the others.

use crate::corelib::util;
use crate::{sha, timefmt};

/// watch::io::local_date: the local day, `2026-10-21`.
pub fn local_date(t: f64) -> String {
    timefmt::day(t)
}

/// watch::io::sha256_hex of bytes. The digest is compiled in, so there is no answer without one.
pub fn sha256_hex(bytes: &[u8]) -> String {
    sha::hex256(bytes)
}

/// watch::io::write_atomic: the file replaced whole (0600), or false with the old one untouched.
pub fn write_atomic(path: &[u8], content: &[u8]) -> bool {
    util::write_atomic_tidy(path, content, 0o600).is_ok()
}
