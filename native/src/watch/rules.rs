//! watch/rules: the session model the rules read and A-01 at the session's end
//! (plugin/helper/lib/watch/rules.pm). The other rules run at a Stop only and are not here.
//!
//! What Perl reads in a hash's own order (the dispatch records of one time) is in nonce order here.

use super::alerts::{self, Alert, Existing};
use super::cache::{self, Cache, Rows};
use super::ctx::Ctx;
use super::io::{self, Die};
use super::sweep;
use crate::corelib::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

/// rules.pm's $JOIN_S.
pub const JOIN_S: f64 = 120.0;
/// The reason an A-01 whose copy landed is closed for.
pub const RESOLVED: &str = "resolved: copy saved";

/// rules.pm's @KINDS: the row kinds the rules read; only these are decoded and kept.
pub const KINDS: &[&str] = &[
    "compact_command",
    "compact_rejected",
    "compacted",
    "config_effective",
    "continue",
    "copy",
    "copy_exists",
    "copy_failed",
    "copy_mismatch",
    "dispatch",
    "handoff_publish",
    "heal",
    "keyset_change",
    "order_anomaly",
    "postcompact",
    "precompact",
    "precompute_or_failed",
    "resume_inject",
    "resume_receipt",
    "stop_failure",
    "sweep_partial",
    "thrash",
    "trigger_disabled_small_window",
    "trigger_unknown",
    "triggers_off",
    "version_change",
    "warn_quota",
    "watch_error",
    "handoff_export",
    "handoff_mode",
    "handoff_race",
    "handoff_skipped",
    "handoff_turn_open",
    "handoff_user_interjected",
    "jobs_caller_refused",
    "queue_add",
    "relaunch_unmatched",
    "permission_denied",
    "stash_dropped",
    "stash_kept",
    "copy_attributed",
    "copy_attribution_ambiguous",
    "copy_attribution_failed",
    "orphan_finished",
    "handoff_turn_start",
    "handoff_turn_end",
    "idle_mismatch",
    "resume_remeasured",
    "resume_remeasure_failed",
    "submit_dropped",
    "queue_contract",
    "approvals_carry",
    "compaction_cold",
    "idle_unshaped",
    "retired_value_stated",
    "ruling_id_only",
];

/// A row and its time (`_t`).
#[derive(Clone, Debug)]
pub struct Row {
    pub t: Option<f64>,
    pub v: Val,
}

impl Row {
    fn new(v: Val) -> Row {
        Row {
            t: io::text_at(&v, "ts").and_then(|t| io::parse_iso(&t)),
            v,
        }
    }
}

/// `sort { (_t($a) // 0) <=> (_t($b) // 0) }`.
fn by_time(rows: &mut [Row]) {
    rows.sort_by(|a, b| a.t.unwrap_or(0.0).total_cmp(&b.t.unwrap_or(0.0)));
}

/// One `bg/slot-<n>.json`.
#[derive(Clone, Debug)]
pub struct Slot {
    pub mtime: f64,
    pub ts: Option<f64>,
    pub tasks: Vec<Val>,
}

/// The session model (rules.pm `load_session`).
#[derive(Clone, Debug, Default)]
pub struct Session {
    by: HashMap<Vec<u8>, Vec<Row>>,
    pub disp: BTreeMap<Vec<u8>, Row>,
    pub disp_list: Vec<Row>,
    /// Joined rollup rows by nonce.
    pub rollup: BTreeMap<Vec<u8>, Val>,
    pub boundary: BTreeMap<Vec<u8>, Val>,
    pub join_conflict: usize,
    /// The newest `copy_attributed` row per id6.
    pub attributed: BTreeMap<Vec<u8>, Row>,
    pub bg: Vec<Slot>,
}

impl Session {
    /// rules.pm `rows_of`: a kind's rows by time.
    pub fn rows_of(&self, ev: &str) -> &[Row] {
        self.by.get(ev.as_bytes()).map_or(&[], Vec::as_slice)
    }
}

/// rules.pm `load_session` over a cache load.
pub fn load_session(ctx: &Ctx, cache: &Cache) -> Session {
    let mut s = Session::default();
    let Rows {
        classic,
        modr,
        events,
        dispatch,
        rollup,
        ..
    } = &cache.rows;
    for r in classic.iter().chain(modr).chain(events) {
        let ev = io::word_at(r, "ev");
        if KINDS.iter().any(|k| k.as_bytes() == ev) {
            s.by.entry(ev).or_default().push(Row::new(r.clone()));
        }
    }
    s.by.values_mut().for_each(|rows| by_time(rows));
    for d in dispatch {
        if let Some(nonce) = io::text_at(d, "nonce") {
            s.disp.insert(nonce, Row::new(d.clone()));
        }
    }
    s.disp_list = s.disp.values().cloned().collect();
    by_time(&mut s.disp_list);
    (s.rollup, s.boundary, s.join_conflict) = join_rollup(rollup);
    s.attributed = attributed_by_id6(s.rows_of("copy_attributed"));
    s.bg = bg_slots(ctx);
    s
}

type ByNonce = BTreeMap<Vec<u8>, Val>;

/// rules.pm `join_rollup`: the rollup rows (the last of a nonce) joined with the boundary rows (the
/// first of a nonce), the boundary rows, and how many disagree.
pub fn join_rollup(rows: &[Val]) -> (ByNonce, ByNonce, usize) {
    let (mut roll, mut bound) = (ByNonce::new(), ByNonce::new());
    for r in rows {
        let Some(nonce) = io::text_at(r, "nonce") else {
            continue;
        };
        let ev = if unset(r, "ev") {
            b"compaction".to_vec()
        } else {
            io::word_at(r, "ev")
        };
        match ev.as_slice() {
            b"compaction_boundary" => {
                bound.entry(nonce).or_insert_with(|| r.clone());
            }
            b"compaction" => {
                roll.insert(nonce, r.clone());
            }
            _ => {}
        }
    }
    let mut conflicts = 0;
    for (nonce, r) in &mut roll {
        if let Some(b) = bound.get(nonce) {
            *r = join_row(r, b);
            conflicts += usize::from(r.get("_join_conflict").is_some());
        }
    }
    (roll, bound, conflicts)
}

/// `!defined $v->{k}`.
pub fn unset(v: &Val, k: &str) -> bool {
    matches!(v.get(k), None | Some(Val::Null))
}

/// rules.pm `join_row`: a copy of the rollup row with its null fields from the boundary row, and the
/// fields that disagree in `_join_conflict`.
pub fn join_row(roll: &Val, b: &Val) -> Val {
    let mut r = roll.clone();
    let mut conflict = Vec::new();
    for k in ["duration_ms", "post_tokens", "pre_tokens", "precomputed"] {
        if unset(b, k) {
            continue;
        }
        if unset(&r, k) {
            io::set(&mut r, k, b.get(k).cloned().unwrap_or(Val::Null));
        } else if io::word_at(&r, k) != io::word_at(b, k) {
            conflict.push(jsonc::s(k));
        }
    }
    for k in ["idle", "idle_source", "idle_gap_s"] {
        if let Some(v) = b.get(k)
            && (unset(&r, k) || io::word_at(&r, k) == b"unknown")
        {
            io::set(&mut r, k, v.clone());
        }
    }
    if unset(&r, "boundary_uuid") {
        let v = b.get("boundary_uuid").cloned().unwrap_or(Val::Null);
        io::set(&mut r, "boundary_uuid", v);
    }
    if !conflict.is_empty() {
        io::set(&mut r, "_join_conflict", Val::Arr(conflict));
    }
    r
}

/// rules.pm `attributed_by_id6`, over rows in time order.
fn attributed_by_id6(rows: &[Row]) -> BTreeMap<Vec<u8>, Row> {
    let mut out = BTreeMap::new();
    for r in rows {
        if let Some(id6) = io::text_at(&r.v, "id6") {
            out.insert(id6, r.clone());
        }
    }
    out
}

/// rules.pm `_bg_slots`.
fn bg_slots(ctx: &Ctx) -> Vec<Slot> {
    let dir = ctx.in_dir(b"bg");
    let mut slots = Vec::new();
    for f in util::list_dir(&dir) {
        let n = f
            .strip_prefix(b"slot-")
            .and_then(|r| r.strip_suffix(b".json"));
        if !n.is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit)) {
            continue;
        }
        let path = util::join(&[&dir, b"/", &f]);
        let Some(d) = io::read_json_file(&path).filter(util::is_hash) else {
            continue;
        };
        let tasks = ["tasks", "background_tasks"]
            .into_iter()
            .find(|k| !unset(&d, k))
            .and_then(|k| d.get(k));
        let tasks = match tasks {
            None => Vec::new(),
            Some(Val::Arr(a)) => a.iter().filter(|t| util::is_hash(t)).cloned().collect(),
            Some(_) => continue,
        };
        let modified = std::fs::metadata(fs::path(&path)).and_then(|m| m.modified());
        let mtime = modified.ok().and_then(|m| {
            let d = m.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some(d.as_secs() as f64)
        });
        slots.push(Slot {
            mtime: mtime.unwrap_or(0.0),
            ts: Row::new(d).t,
            tasks,
        });
    }
    let at = |s: &Slot| s.ts.unwrap_or(s.mtime);
    slots.sort_by(|a, b| at(a).total_cmp(&at(b)));
    slots
}

/// `/\A(?:saved|exists|late)\z/`.
pub fn landed(copy: &[u8]) -> bool {
    matches!(copy, b"saved" | b"exists" | b"late")
}

/// rules.pm `copy_bad`.
pub fn copy_bad(copy: &[u8]) -> bool {
    copy == b"missing" || copy.starts_with(b"failed") || copy == b"not-found"
}

/// rules.pm `copy_of`: how the compaction's copy ended: the rollup row's word when it is no failure,
/// else a copy row's (by nonce; without one, by time), else a failed, exists or mismatch row's, else
/// `missing`.
pub fn copy_of(s: &Session, nonce: Option<&[u8]>, at: Option<f64>) -> Vec<u8> {
    let rc = nonce
        .and_then(|n| s.rollup.get(n))
        .and_then(|r| io::text_at(r, "copy"));
    if let Some(rc) = rc.as_ref().filter(|c| !copy_bad(c)) {
        return rc.clone();
    }
    let mut copy = None;
    for r in s.rows_of("copy") {
        let hit = match (nonce, unset(&r.v, "nonce")) {
            (Some(n), false) => io::word_at(&r.v, "nonce") == n,
            _ => {
                let near = |(a, b): (f64, f64)| (a - b).abs() <= JOIN_S;
                rc.is_none() && at.zip(r.t).is_some_and(near)
            }
        };
        if hit {
            copy = (!unset(&r.v, "result")).then(|| io::word_at(&r.v, "result"));
            if let Some(c) = copy.as_ref().filter(|c| landed(c)) {
                return c.clone();
            }
        }
    }
    if let Some(c) = rc.or(copy) {
        return c;
    }
    let mut copy = b"missing".to_vec();
    for ev in ["copy_failed", "copy_exists", "copy_mismatch"] {
        for r in s.rows_of(ev) {
            if nonce.is_none_or(|n| io::word_at(&r.v, "nonce") != n) {
                continue;
            }
            copy = match ev {
                "copy_exists" => b"exists".to_vec(),
                "copy_mismatch" => b"mismatch".to_vec(),
                _ if unset(&r.v, "reason") => b"failed:unknown".to_vec(),
                _ => util::join(&[b"failed:", &io::word_at(&r.v, "reason")]),
            };
        }
    }
    copy
}

/// rules.pm `_a01`: the alert of a compaction whose copy is missing or failed. `a` holds its `id`,
/// `key`, `actor` and `line`.
pub fn a01(ctx: &Ctx, ex: &mut Existing, a: &Val, copy: &[u8]) {
    let copy = if copy.starts_with(b"failed") {
        b"failed"
    } else {
        copy
    };
    let get = |k: &str| a.get(k).cloned().unwrap_or(Val::Null);
    // `$a{key} || ...`: null, 0 and an empty text are no key
    let key = Some(get("key")).filter(crate::lock::perl_true);
    let alert = Alert {
        rule: "A-01",
        severity: "critical",
        id_parts: vec![(!unset(a, "id")).then(|| io::word_at(a, "id"))],
        key,
        evidence: jsonc::map(vec![("copy", io::bstr(copy)), ("line", get("line"))]),
        actor: (!unset(a, "actor")).then(|| io::word_at(a, "actor")),
    };
    alerts::raise(ctx, ex, alert);
}

/// rules.pm `_waits_on`: this run's reconcile left that stash waiting (or could not take the lock) and
/// it is still in pending/.
pub fn waits_on(ctx: &Ctx, file: Option<&[u8]>) -> bool {
    let word = |f: &&[u8]| {
        let ok = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-');
        !f.is_empty() && f.iter().all(ok)
    };
    let Some(f) = file.filter(word) else {
        return false;
    };
    if !ctx.waits.busy && !ctx.waits.files.values().any(|w| w == f) {
        return false;
    }
    let path = ctx.in_dir(&util::join(&[b"pending/", f]));
    fs::path(&path).is_file()
}

/// rules.pm `_a01_held`: the held A-01s that wait on; one whose copy is missing for good is raised.
pub fn a01_held(ctx: &Ctx, s: &Session, sess: &Val, ex: &mut Existing) -> Result<Vec<Val>, Die> {
    let Some(Val::Arr(held)) = sess.get("a01_held") else {
        return Ok(Vec::new());
    };
    let mut keep = Vec::new();
    for h in held {
        if !util::is_hash(h) || io::text_at(h, "id").is_none() {
            continue;
        }
        ctx.tick()?;
        let nonce = (!unset(h, "nonce")).then(|| io::word_at(h, "nonce"));
        let t = h.get("t").filter(|t| **t != Val::Null).map(io::number);
        let copy = copy_of(s, nonce.as_deref(), t);
        if !copy_bad(&copy) {
            continue;
        }
        if copy == b"missing" && waits_on(ctx, io::text_at(h, "stash").as_deref()) {
            keep.push(h.clone());
            continue;
        }
        a01(ctx, ex, h, &copy);
    }
    Ok(keep)
}

/// rules.pm `_a01_resolved`: closes the open A-01s whose copy has been saved since.
pub fn a01_resolved(ctx: &Ctx, s: &Session, ex: &mut Existing) -> Result<(), Die> {
    let open = ex.open.clone();
    for r in open.iter().filter(|r| io::word_at(r, "rule") == b"A-01") {
        if ex.closed.contains_key(&io::word_at(r, "alert_id")) {
            continue;
        }
        let nonce = r
            .get("key")
            .filter(|k| util::is_hash(k))
            .and_then(|k| io::text_at(k, "nonce"));
        let hex =
            |n: &Vec<u8>| n.len() == 8 && n.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
        let Some(nonce) = nonce.filter(hex) else {
            continue;
        };
        if !landed(&copy_of(s, Some(&nonce), None)) {
            continue;
        }
        ctx.tick()?;
        alerts::close_alert(ctx, ex, r, RESOLVED);
    }
    Ok(())
}

/// rules.pm `a01_end`: the session's end, after its last reconcile (`ctx.waits`): the held A-01s as a
/// Stop checks them, and the open ones whose copy landed. True when it ran.
pub fn a01_end(ctx: &mut Ctx, deadline: Option<Instant>) -> Result<bool, Die> {
    ctx.deadline = deadline;
    let ctx = &*ctx;
    let mut ex = alerts::load_existing(ctx, None);
    let open = ex.open.iter().any(|r| io::word_at(r, "rule") == b"A-01");
    let mut ran = false;
    sweep::with_state(ctx, |state| {
        let sess = state
            .and_then(|s| io::get_mut(s, "session"))
            .filter(|s| util::is_hash(s));
        let held = sess
            .as_ref()
            .is_some_and(|s| matches!(s.get("a01_held"), Some(Val::Arr(a)) if !a.is_empty()));
        if !held && !open {
            return Ok(false);
        }
        let cache = cache::load(ctx, KINDS, deadline);
        if !cache.complete {
            return Ok(false);
        }
        let s = load_session(ctx, &cache);
        ran = true;
        a01_resolved(ctx, &s, &mut ex)?;
        let Some(sess) = sess.filter(|_| held) else {
            return Ok(false);
        };
        let keep = a01_held(ctx, &s, sess, &mut ex)?;
        if keep.is_empty() {
            io::delete(sess, "a01_held");
        } else {
            io::set(sess, "a01_held", Val::Arr(keep));
        }
        Ok(true)
    })?;
    Ok(ran)
}
