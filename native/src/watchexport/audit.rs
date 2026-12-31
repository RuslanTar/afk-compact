//! watchexport/audit: the checks of `watch audit` (plugin/helper/lib/watch/report.pm `audit`), which the
//! report shows too: a session's compactions counted three ways, every dispatch settled, every
//! `watch_error` with its class.

use super::report_stats::{Sessions, cat, compactions, ev, text_or, truth};
use crate::jsonc::Val;
use crate::watch::io;
use std::collections::BTreeSet;

/// The events that settle a dispatch.
const SETTLED: [&[u8]; 6] = [
    b"compacted",
    b"compact_rejected",
    b"compaction_unresolved",
    b"precompute_or_failed",
    b"skip",
    b"copy_failed",
];

/// audit: the problems, one line each, and how many sessions have rows.
pub fn audit(all: &Sessions) -> (Vec<Vec<u8>>, usize) {
    let mut fail = Vec::new();
    let mut n = 0;
    for (sid, rows) in all.iter().filter(|(_, r)| !r.is_empty()) {
        n += 1;
        session(&sid[..sid.len().min(12)], rows, &mut fail);
    }
    (fail, n)
}

fn session(label: &[u8], rows: &[Val], fail: &mut Vec<Vec<u8>>) {
    let of = |name: &'static [u8]| rows.iter().filter(move |r| ev(r) == name);
    let (c, _) = compactions(rows);
    if c.iter().any(|c| c.sweep) {
        let own = |r: &&Val| text_or(r, "form", "main") == b"main";
        let main = |r: &&Val| io::word_at(r, "actor") == b"main" && !truth(r.get("precomputed"));
        let bounds = c.iter().filter(|c| c.main && !c.precomputed).count();
        let post = of(b"postcompact").filter(own).count();
        let roll = of(b"compaction").filter(main).count();
        if bounds != post || (roll != 0 && roll != bounds) {
            let end = format!(": boundaries {bounds}, postcompact {post}, rollup {roll}");
            fail.push(cat(&[&"counts ", &label, &end]));
        }
    }
    let settled = rows.iter().filter(|r| SETTLED.contains(&&ev(r)[..]));
    let settled: BTreeSet<Vec<u8>> = settled.filter_map(|r| io::text_at(r, "nonce")).collect();
    for d in of(b"dispatch").filter(|d| io::word_at(d, "trigger") != b"precompute") {
        if let Some(nonce) = io::text_at(d, "nonce").filter(|n| !settled.contains(n)) {
            let end = " has no compacted row and no explained failure";
            fail.push(cat(&[&"dispatch ", &label, &": nonce ", &nonce, &end]));
        }
    }
    for _ in of(b"watch_error").filter(|w| io::word_at(w, "error_class").is_empty()) {
        fail.push(cat(&[&"watch_error ", &label, &": a row without a class"]));
    }
}
