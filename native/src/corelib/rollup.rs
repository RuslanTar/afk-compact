//! rollup: one row per compaction in `<watch>/<sid>/compactions.jsonl` (plugin/helper/lib/rollup.pm)
//! and the facts in it. `rows` and `join_copies`, which status and the reports read, are not here.

use super::dispatch;
use super::rc::{Emit, RunCtx};
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::watch::io;
use std::io::BufRead;

/// rollup.pm's @FIELDS, in the row's order.
pub const FIELDS: &[&str] = &[
    "session_id",
    "actor",
    "compaction_seq",
    "nonce",
    "id6",
    "join",
    "trigger",
    "midturn",
    "idle",
    "idle_source",
    "idle_gap_s",
    "channel",
    "seat_state",
    "verdict",
    "verdict_source",
    "marker_line",
    "sentinel_from_end",
    "sentinel_place",
    "fabricated_check_tokens",
    "instructions_bytes",
    "summary_chars",
    "shape_class",
    "pre_tokens",
    "post_tokens",
    "duration_ms",
    "precomputed",
    "copy",
    "copy_path",
    "resume",
    "checkpoint_ms",
    "evidence",
    "nudged",
    "continued",
    "halt",
    "proof",
    "proof_lag_ms",
    "settle_waited_ms",
    "acuity",
    "acuity_floor",
];

/// rollup::write: the fields by name (the last one of a name wins; one not given is null); the row's
/// actor is the field's. `ts`: the compaction's own time when the row is written later, else null.
pub fn write(rc: &mut RunCtx, ts: Val, mut given: Vec<(&'static str, Val)>) -> bool {
    debug_assert!(given.iter().all(|(k, _)| FIELDS.contains(k)));
    let mut take = |k: &str| {
        let at = given.iter().rposition(|(g, _)| *g == k);
        at.map_or(Val::Null, |i| given.swap_remove(i).1)
    };
    let row: Vec<_> = FIELDS.iter().map(|k| (*k, take(k))).collect();
    let actor = util::scalar(&row[1].1);
    let how = Emit {
        stream: b"compactions",
        actor,
        ts,
        ..Emit::default()
    };
    rc.emit_with("compaction", row, &how)
}

/// rollup::resume_state: the row's `resume`. The claim file decides first, whatever the actor.
pub fn resume_state(sid_dir: &[u8], nonce: Option<&[u8]>, scope: &str, channel: &[u8]) -> Val {
    let file = nonce.map(|n| util::join(&[sid_dir, b"/resume-claimed/", n]));
    let claim = file.and_then(|f| fs::read_file(&f, None));
    let word = claim.as_ref().map(|c| {
        let n = c.iter().take_while(|c| !io::space(**c)).count();
        &c[..n]
    });
    match word {
        Some(b"dropped:session-end") => return jsonc::s("dropped:session-end"),
        Some(b"none") => return jsonc::s("none-empty"),
        Some(w) if !w.is_empty() => return io::bstr(&util::join(&[b"delivered:", w])),
        _ => {}
    }
    match scope {
        "sub" if channel == b"classic" => jsonc::s("undelivered"),
        "sub" => jsonc::s("none-subagent"),
        "main" => jsonc::s("pending"),
        _ => Val::Null,
    }
}

/// What is known of a main compaction's idleness (rollup::idle_facts).
#[derive(Clone, Debug, PartialEq)]
pub struct Idle {
    pub idle: bool,
    pub source: &'static str,
    pub gap_s: Val,
    /// The mod's record and the native row disagree.
    pub mismatch: bool,
}

/// rollup::idle_facts. `native`: `notice` or `return`, the first native idle row after the boundary.
pub fn idle_facts(rec: Option<&Val>, native: Option<&'static str>) -> Idle {
    let given = rec
        .filter(|r| dispatch::is_mod(Some(r)))
        .and_then(|r| r.get("idle"));
    let said = given
        .filter(|v| **v != Val::Null)
        .map(|v| util::truthy(Some(v)));
    let on = said == Some(true);
    let gap = rec.and_then(|r| util::plain_at(r, "idle_gap_s"));
    let gap = gap.filter(|g| !g.b.is_empty() && g.b.iter().all(u8::is_ascii_digit));
    let channel = rec
        .and_then(|r| r.get("channel"))
        .and_then(util::scalar)
        .unwrap_or_else(|| PStr::ascii(""));
    // the plugin's own idle compaction gets no native notice
    let own = on && native.is_none() && util::is(&channel, "mod-self");
    Idle {
        idle: on || native.is_some(),
        source: match (on, native) {
            (true, Some(_)) => "both",
            (true, None) => "mod",
            (false, Some(n)) => n,
            (false, None) => "none",
        },
        gap_s: gap.map_or(Val::Null, |g| Val::Num(whole(&g.b))),
        mismatch: said.is_some_and(|s| s != native.is_some()) && !own,
    }
}

/// `0 + "<digits>"`.
fn whole(digits: &[u8]) -> Num {
    let t = std::str::from_utf8(digits).unwrap_or("0");
    let int = t.parse::<i64>().map(Num::Iv).or(t.parse().map(Num::Uv));
    int.unwrap_or_else(|_| Num::Nv(crate::lock::perl_numify(digits)))
}

/// rollup::acuity_floor: the floor from the dispatch's checkpoint facts; `-` with none.
pub fn acuity_floor(sid_dir: &[u8], nonce: Option<&[u8]>) -> String {
    let file = nonce.map(|n| util::join(&[sid_dir, b"/checkpoint/", n, b".json"]));
    let raw = file.and_then(|f| fs::read_file(&f, None));
    let Some(c) = raw
        .and_then(|r| jsonc::decode(&r).ok())
        .filter(util::is_hash)
    else {
        return "-".into();
    };
    let own = util::plain_at(&c, "acuity_floor");
    for word in ["stable", "watch", "unstable"] {
        if own.as_ref().is_some_and(|o| util::is(o, word)) {
            return word.into();
        }
    }
    let list = |v: Option<&Val>| match v {
        Some(Val::Arr(a)) => a.clone(),
        _ => Vec::new(),
    };
    let git = c.get("git").filter(|g| util::is_hash(g));
    if !list(git.and_then(|g| g.get("in_progress"))).is_empty() {
        return "unstable".into();
    }
    let word = |j: &Val, k: &str| j.get(k).and_then(util::scalar).map_or(Vec::new(), |p| p.b);
    let runs = |j: &Val| {
        util::is_hash(j)
            && word(j, "kind") != b"cron"
            && matches!(word(j, "status").as_slice(), b"running" | b"pending")
    };
    let busy = list(c.get("inventory")).iter().any(runs);
    if busy { "watch" } else { "stable" }.into()
}

/// rollup::stream_rows of a whole file: the rows of these events alone are decoded, with none named every row.
pub fn stream_rows(path: Option<&[u8]>, evs: &[&str]) -> Vec<Val> {
    let Some(f) = path.and_then(|p| std::fs::File::open(fs::path(p)).ok()) else {
        return Vec::new();
    };
    let wanted = |ev: &[u8]| evs.iter().any(|e| e.as_bytes() == ev);
    let lines = std::io::BufReader::new(f).split(b'\n');
    lines
        .map_while(Result::ok)
        .filter(|l| evs.is_empty() || io::has_ev(l, wanted))
        .filter_map(|l| jsonc::decode(&l).ok())
        .filter(util::is_hash)
        .collect()
}
