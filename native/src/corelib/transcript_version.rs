//! Part of plugin/helper/lib/transcript.pm: `version`, the third source of the Claude Code version.

use super::util;
use crate::jsonc::{self, PStr};
use crate::plat::fs;

/// How much of the transcript's end is read.
const TAIL: u64 = 64 * 1024;

/// transcript::version: the version of the newest row that has one in the last 64 KB.
pub fn version(path: &[u8]) -> Option<PStr> {
    if !fs::path(path).is_file() {
        return None;
    }
    let tail = util::read_tail(path, TAIL)?;
    util::split(&tail, b'\n').into_iter().rev().find_map(|l| {
        if !l.windows(9).any(|w| w == b"\"version\"") {
            return None;
        }
        let row = jsonc::decode(l).ok().filter(util::is_hash)?;
        util::plain_at(&row, "version").filter(|v| super::rc::version_ok(&v.b))
    })
}
