//! rollup_rows: the readers of compactions.jsonl and of a stream's end (plugin/helper/lib/rollup.pm rows,
//! stream_rows with `tail`).

use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::watch::io::{has_ev, set};

/// @JOIN: a null value takes the boundary row's; two that differ are a conflict.
const JOIN: [&str; 4] = ["pre_tokens", "post_tokens", "duration_ms", "precomputed"];
/// @JOIN_IDLE: known once the boundary row is there; `unknown` until then.
const JOIN_IDLE: [&str; 3] = ["idle", "idle_source", "idle_gap_s"];

fn defined<'a>(v: &'a Val, key: &str) -> Option<&'a Val> {
    v.get(key).filter(|v| **v != Val::Null)
}

/// A value as text, a JSON true or false as 1 or 0; None for a list or an object, which equals nothing.
fn shown(v: &Val) -> Option<PStr> {
    match v {
        Val::Bool(b) => Some(PStr::ascii(if *b { "1" } else { "0" })),
        v => util::scalar(v),
    }
}

/// rollup::rows: the compaction rows of `<sid dir>/compactions.jsonl`, each joined by nonce with the first
/// `compaction_boundary` row for it; `join_conflict` is 1 when a size of the two differs.
pub fn rows(sid_dir: &[u8]) -> Vec<Val> {
    let file = util::join(&[sid_dir, b"/compactions.jsonl"]);
    let raw = fs::read_file(&file, None).unwrap_or_default();
    let (mut out, mut bounds): (Vec<Val>, Vec<(PStr, Val)>) = (Vec::new(), Vec::new());
    for line in raw.split(|c| *c == b'\n').filter(|l| !l.is_empty()) {
        let Some(j) = jsonc::decode(line).ok().filter(util::is_hash) else {
            continue;
        };
        let ev = defined(&j, "ev").and_then(util::scalar);
        if !ev.is_some_and(|e| util::is(&e, "compaction_boundary")) {
            out.push(j);
        } else if let Some(n) = j.get("nonce").and_then(util::scalar)
            && !bounds.iter().any(|(b, _)| util::eq(b, &n))
        {
            bounds.push((n, j));
        }
    }
    for r in &mut out {
        let nonce = r.get("nonce").and_then(util::scalar);
        let own = bounds
            .iter()
            .find(|(b, _)| nonce.as_ref().is_some_and(|n| util::eq(b, n)));
        let Some((_, b)) = own else { continue };
        let mut conflict = 0;
        for k in JOIN {
            let Some(theirs) = defined(b, k) else {
                continue;
            };
            match defined(r, k) {
                None => set(r, k, theirs.clone()),
                Some(ours) => {
                    let same = |a: PStr| shown(theirs).is_some_and(|b| util::eq(&a, &b));
                    if !shown(ours).is_some_and(same) {
                        conflict = 1;
                    }
                }
            }
        }
        set(r, "join_conflict", Val::Num(Num::Iv(conflict)));
        for k in JOIN_IDLE {
            let Some(theirs) = b.get(k) else { continue };
            let unknown = |v: &Val| util::plain(v).is_some_and(|p| util::is(&p, "unknown"));
            if defined(r, k).is_none_or(unknown) {
                set(r, k, theirs.clone());
            }
        }
    }
    out
}

/// rollup::stream_rows of a stream's last `tail` bytes: the rows of these events alone are decoded; every
/// one without `evs`.
pub fn stream_tail(path: Option<&[u8]>, evs: Option<&[&str]>, tail: u64) -> Vec<Val> {
    let raw = path.and_then(|p| util::read_tail(p, tail));
    let wanted =
        |l: &&[u8]| evs.is_none_or(|evs| has_ev(l, |ev| evs.iter().any(|e| e.as_bytes() == ev)));
    raw.unwrap_or_default()
        .split(|c| *c == b'\n')
        .filter(wanted)
        .filter_map(|l| jsonc::decode(l).ok())
        .filter(util::is_hash)
        .collect()
}
