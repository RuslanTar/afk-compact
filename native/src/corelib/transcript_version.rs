//! Part of plugin/helper/lib/transcript.pm: `version`, the third source of the Claude Code version.

use super::util;
use crate::jsonc::{self, PStr};
use crate::plat::fs;

/// How much of the transcript's end is read.
const TAIL: u64 = 64 * 1024;

/// util::read_tail of a regular file: its last `max` bytes, from the first whole line on when the
/// file is longer.
fn tail(path: &[u8], max: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(fs::path(path)).ok()?;
    let size = f.metadata().ok()?.len();
    if size > max {
        f.seek(SeekFrom::Start(size - max)).ok()?;
    }
    let mut out = Vec::new();
    f.take(max).read_to_end(&mut out).ok()?;
    if size > max {
        let nl = out.iter().position(|&c| c == b'\n');
        out.drain(..nl.map_or(0, |i| i + 1));
    }
    Some(out)
}

/// transcript::version: the version of the newest row that has one in the last 64 KB.
pub fn version(path: &[u8]) -> Option<PStr> {
    if !fs::path(path).is_file() {
        return None;
    }
    let tail = tail(path, TAIL)?;
    util::split(&tail, b'\n').into_iter().rev().find_map(|l| {
        if !l.windows(9).any(|w| w == b"\"version\"") {
            return None;
        }
        let row = jsonc::decode(l).ok().filter(util::is_hash)?;
        util::plain_at(&row, "version").filter(|v| super::rc::version_ok(&v.b))
    })
}
