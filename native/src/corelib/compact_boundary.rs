//! compact_boundary: a transcript's compact_boundary rows, and the one of the compaction a PostCompact
//! hook runs in (plugin/helper/lib/transcript.pm boundaries, postcompact.pm own_boundary).

use super::transcript_rows::{Boundary, boundary};
use super::transcript_tail::subagent_files;
use super::util;
use crate::plat::fs;

/// How much of a transcript's end own_boundary reads.
const TAIL: u64 = 8 * 1024 * 1024;

/// transcript::boundaries of a transcript's last `tail` bytes, in the file's order.
pub fn boundaries(path: &[u8], tail: u64) -> Vec<Boundary> {
    if !fs::path(path).is_file() {
        return Vec::new();
    }
    let data = util::read_tail(path, tail).unwrap_or_default();
    data.split(|c| *c == b'\n').filter_map(boundary).collect()
}

/// postcompact::own_boundary: the newest boundary row of the scope's transcript no older than the
/// dispatch (`since`), when it is written already. `agent`: a subagent's id, empty for any.
pub fn own_boundary(
    scope: &str,
    agent: &[u8],
    transcript: Option<&[u8]>,
    sid: &[u8],
    since: f64,
) -> Option<Boundary> {
    let mut rows = match scope {
        "main" => boundaries(transcript?, TAIL),
        "sub" => {
            let files = subagent_files(transcript, Some(sid)).into_iter();
            let own = files.filter(|f| agent.is_empty() || f.agent_id == agent);
            own.flat_map(|f| boundaries(&f.path, TAIL)).collect()
        }
        _ => Vec::new(),
    };
    rows.retain(|b| b.epoch >= since - 1.0);
    // the first of those with the same time
    let newest = |a: Boundary, b: Boundary| if b.epoch > a.epoch { b } else { a };
    rows.into_iter().reduce(newest)
}
