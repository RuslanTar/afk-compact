//! rulings_count: what core reads of the rulings' files (plugin/helper/lib/sessions.pm). Here:
//! `fork_unknown`. The count of unfiled messages and its checks (`rulings_unfiled`, `count_fresh`,
//! `doc_set`) are asked only with the rulings pages on, where the hooks are Perl's.

use super::rc::RunCtx;
use super::{sessions, util};
use crate::args::{reserved_sid, valid_sid};
use crate::jsonc::{self, Val};
use crate::plat::fs;

fn read(path: &[u8], max: usize) -> Option<Val> {
    let raw = fs::read_file(path, Some(max))?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// sessions::fork_unknown: a fork whose pages cannot show its parent's rulings: the parent is not known, or
/// a summary the fork copied is in no document its pages read.
pub fn fork_unknown(rc: &RunCtx, sid: &[u8]) -> bool {
    if !valid_sid(sid) {
        return false;
    }
    let dir = rc
        .watch()
        .map(|w| util::join(&[w, b"/", sid, b"/rulings/"]));
    let file = |name: &[u8], max| read(&util::join(&[dir.as_ref()?, name]), max);
    if let Some(j) = file(b"parent.json", 4096) {
        if util::truthy(j.get("unknown")) {
            return true;
        }
        if util::truthy(j.get("own")) {
            return false;
        }
        let open = file(b"copied.json", 65536).and_then(|c| util::plain_at(&c, "open"));
        let count = |n: &[u8]| {
            (1..=3).contains(&n.len()) && n[0] != b'0' && n.iter().all(u8::is_ascii_digit)
        };
        if open.is_some_and(|n| count(&n.b)) {
            return true;
        }
        let parent = util::plain_at(&j, "parent");
        if parent.is_some_and(|p| valid_sid(&p.b) && !reserved_sid(&p.b) && p.b != sid) {
            return false;
        }
    }
    let why = sessions::lineage(rc, sid).and_then(|l| util::plain_at(&l, "lineage_reason"));
    why.is_some_and(|w| util::is(&w, "fork"))
}
