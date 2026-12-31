//! watch/session_rules: the rules of a Stop over the whole session (plugin/helper/lib/watch/rules.pm
//! `_session_rules`): A-11, A-14, A-15, A-17, A-18, A-24 and A-25.

use super::alerts;
use super::ctx::by;
use super::evaluate::{Eval, parts};
use super::hturn::{OPEN_AFTER_ROW_S, Turns};
use super::io::{self, Die};
use super::rules::Row;
use super::task_dirs::{self, Places, WATCH_MB_CAP, progress_mtime, utc_date, watch_mb};
use super::values::{at, digits, get, has, int, int_of, is, items, key, last, num, opt, own};
use super::values::{part, put, text};
use crate::corelib::util;
use crate::jsonc::{self, Val};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// hturn.pm's $SKEW_S.
const SKEW_S: f64 = 5.0;
/// How long a dispatch waits for its `compacted` row, a PreCompact for its PostCompact, and an output
/// must not move to be quiet.
const WAIT_S: f64 = 900.0;
/// The PreCompact times and the output paths the session state keeps.
const PRE_MAX: usize = 200;
const TASK_OUT_MAX: usize = 200;
const BELOW_QUOTA: &str = "resolved: below quota";

/// `$excluded`: a dispatch that is no main compaction: a precomputed one, or a subagent's.
fn excluded(d: &Row) -> bool {
    is(&d.v, "trigger", "precompute") || at(&d.v, "agent_id").is_some()
}

fn is_mod(d: &Row) -> bool {
    io::word_at(&d.v, "channel").starts_with(b"mod-")
}

fn ts(r: &Row) -> Vec<u8> {
    io::word_at(&r.v, "ts")
}

/// A plain nonce of a row, as text.
fn nonce(r: &Row) -> Option<Vec<u8>> {
    text(&r.v, "nonce")
}

pub fn run(e: &mut Eval) -> Result<(), Die> {
    e.after_steps();
    e.pre_without_post();
    e.ctx.tick()?;
    e.failures();
    e.halted_without_handoff();
    e.receipts_and_canaries();
    e.ctx.tick()?;
    e.watch_size();
    e.errors_a_day();
    e.ctx.tick()?;
    e.stalled_items();
    Ok(())
}

impl Eval<'_> {
    /// A-17 (a), a skipped after-step, and (b), a mod dispatch without a `compacted` row in 15 minutes.
    fn after_steps(&mut self) {
        let s = self.s;
        // a call Claude Code rejected as headless, and one the host cannot run, are explained
        let mut done: HashSet<Vec<u8>> = HashSet::new();
        for r in s.rows_of("compact_rejected") {
            if is(&r.v, "error_class", "headless") {
                done.extend(nonce(r));
            }
        }
        for r in s.rows_of("compact_command") {
            if is(&r.v, "error_class", "no-command") || is(&r.v, "error_class", "input-ended") {
                done.extend(nonce(r));
            }
        }
        // the continue of a planned compaction went out: a later load did the step
        for r in s.rows_of("continue") {
            let op = text(&r.v, "op").filter(|_| is(&r.v, "result", "submitted"));
            let of = op.as_deref().and_then(|op| op.strip_prefix(b"c-"));
            done.extend(
                of.filter(|n| !n.is_empty() && !n.contains(&b'\n'))
                    .map(<[u8]>::to_vec),
            );
        }
        for r in s.rows_of("compacted") {
            let own = part(&r.v, &["nonce"]);
            done.extend(own.clone());
            let Some(skip) = text(&r.v, "skip") else {
                continue;
            };
            // the mod dropped its dispatch for a native compaction, or for a person's turn
            if skip == b"native-ran" || skip == b"user-first" {
                continue;
            }
            if s.disp.get(&own.unwrap_or_default()).is_some_and(excluded) {
                continue;
            }
            let id = vec![Some(b"skip".to_vec()), part(&r.v, &["nonce", "ts"])];
            let failed = io::bstr(&util::join(&[b"skipped:", &skip]));
            self.raise("A-17", "critical", id, vec![("failed", failed)]);
        }
        for d in s.disp_list.iter().filter(|d| is_mod(d) && !excluded(d)) {
            let n = io::word_at(&d.v, "nonce");
            if done.contains(&n) || !d.t.is_some_and(|t| self.ctx.now - t >= WAIT_S) {
                continue;
            }
            let key = jsonc::map(vec![
                ("session_id", opt(self.ctx.sid.as_deref())),
                ("actor", jsonc::s("main")),
                ("compaction_seq", Val::Null),
                ("nonce", get(&d.v, "nonce")),
            ]);
            let evidence = vec![("failed", jsonc::s("no-after"))];
            let id = parts(&[b"no-after", &n]);
            self.raise_for("A-17", "critical", id, Some(key), None, evidence);
        }
    }

    /// A-17 (c): a PreCompact that no PostCompact followed. One of the auto trigger with no dispatch that
    /// counts gets a `precompute_or_failed` row instead, one each: the rows of the stream count too, so a
    /// run dropped at the hard stop writes none twice.
    fn pre_without_post(&mut self) {
        let s = self.s;
        let pre: Vec<&Row> = s
            .rows_of("precompact")
            .iter()
            .filter(|r| r.t.is_some())
            .collect();
        let mut paired = vec![false; pre.len()];
        for p in s.rows_of("postcompact") {
            let Some(t) = p.t else { continue };
            let q =
                (0..pre.len()).rfind(|i| !paired[*i] && pre[*i].t.is_some_and(|q| q <= t + 1.0));
            if let Some(q) = q {
                paired[q] = true;
            }
        }
        let mut told: BTreeSet<Vec<u8>> = items(self.sess.get("pof"))
            .iter()
            .map(io::text_of)
            .collect();
        let rows = s.rows_of("precompute_or_failed").iter();
        told.extend(rows.filter_map(|r| part(&r.v, &["precompact_ts"])));
        for (i, q) in pre.iter().enumerate() {
            let later = paired[i + 1..].contains(&true);
            if paired[i] || !(later || q.t.is_some_and(|t| self.ctx.now - t > WAIT_S)) {
                continue;
            }
            // a record the hook wrote itself says no more than the hook's own trigger; the mod's says what
            // it is for
            let own = text(&q.v, "rec_nonce").filter(|n| s.disp.get(n).is_some_and(is_mod));
            let n = at(&q.v, "ci_nonce")
                .cloned()
                .or_else(|| own.map(|n| io::bstr(&n)));
            let d = n.as_ref().and_then(|n| s.disp.get(&io::text_of(n)));
            if is(&q.v, "trigger", "manual") || d.is_some_and(|d| !excluded(d)) {
                let evidence = vec![
                    ("failed", jsonc::s("no-post")),
                    ("trigger", get(&q.v, "trigger")),
                ];
                self.raise("A-17", "critical", parts(&[b"no-post", &ts(q)]), evidence);
            } else if told.insert(ts(q)) {
                let fields = vec![
                    ("trigger", get(&q.v, "trigger")),
                    ("precompact_ts", get(&q.v, "ts")),
                    ("ci_nonce", n.unwrap_or(Val::Null)),
                    ("join", jsonc::s("none")),
                ];
                self.ctx
                    .log_row("precompute_or_failed", fields, by("unknown"));
            }
        }
        let mut told: Vec<Vec<u8>> = told.into_iter().collect();
        last(&mut told, PRE_MAX);
        let told = told.iter().map(|t| io::bstr(t)).collect();
        io::set(self.sess, "pof", Val::Arr(told));
    }

    /// A-17 (d), a StopFailure within a minute of a dispatch, and (f), three rejected calls in one turn.
    fn failures(&mut self) {
        let s = self.s;
        for r in s.rows_of("stop_failure") {
            let Some(t) = r.t else { continue };
            let near = |d: &Row| d.t.is_some_and(|d| (0.0..=60.0).contains(&(t - d)));
            if s.disp_list.iter().any(|d| !excluded(d) && near(d)) {
                let class = part(&r.v, &["error_class"]).unwrap_or_else(|| b"other".to_vec());
                let failed = io::bstr(&util::join(&[b"api-error:", &class]));
                let id = parts(&[b"stop-failure", &ts(r)]);
                self.raise("A-17", "critical", id, vec![("failed", failed)]);
            }
        }
        let since = at(self.sess, "last_stop_ts").map(io::number);
        let new = |r: &&Row| since.is_none_or(|s| r.t.unwrap_or(0.0) > s);
        let rejected: Vec<&Row> = s.rows_of("compact_rejected").iter().filter(new).collect();
        if rejected.len() >= 3 {
            let evidence = vec![
                ("failed", jsonc::s("rejected")),
                ("count", int(rejected.len() as i64)),
            ];
            let id = parts(&[b"rejected", &ts(rejected[0])]);
            self.raise("A-17", "critical", id, evidence);
        }
    }

    /// A-18: a continue a halt stopped, and no handoff written in that turn or in the handoff turn opened
    /// for it. Nothing is raised while that is still open.
    fn halted_without_handoff(&mut self) {
        let s = self.s;
        let on = !self.ctx.settings.handoff_turn.eq_ignore_ascii_case(b"off");
        let since = at(self.sess, "last_stop_ts").map(io::number);
        let mut turns = None;
        for r in s.rows_of("continue") {
            let result = io::word_at(&r.v, "result");
            let (true, Some(rt)) = (result.starts_with(b"halt:"), r.t) else {
                continue;
            };
            let from = since.filter(|s| *s < rt).unwrap_or(rt - 3600.0);
            let turns = turns.get_or_insert_with(|| Turns::load(self.ctx));
            let turn = turns.opened_after(Some(rt));
            let of_turn = |p: &Row, k: &str| turn.is_some_and(|t| is(&p.v, k, &t.ht));
            let wrote = |p: &Row| {
                io::word_at(&p.v, "result").starts_with(b"wrote")
                    && (p.t.is_some_and(|t| t >= from) || of_turn(p, "ht"))
            };
            if turn.is_some_and(|t| t.published) || s.rows_of("handoff_publish").iter().any(wrote) {
                continue;
            }
            let skipped = s.rows_of("handoff_skipped");
            let settled = if let Some(turn) = turn {
                let seen = own(self.sess, "ht_seen", Val::Map(Vec::new()));
                has(seen, &turn.ht)
                    || s.rows_of("handoff_user_interjected")
                        .iter()
                        .chain(skipped)
                        .any(|p| of_turn(p, "ht"))
            } else {
                // the skip of an optional turn says nothing about the last-cycle one
                let own = |p: &Row| {
                    let near = |t: f64| t >= rt - SKEW_S && t <= rt + OPEN_AFTER_ROW_S;
                    let optional = is(&p.v, "why", "again")
                        || is(&p.v, "reason", "idle")
                        || is(&p.v, "reason", "precompact");
                    p.t.is_some_and(near) && !optional
                };
                !on || self.ctx.now - rt >= OPEN_AFTER_ROW_S || skipped.iter().any(own)
            };
            if settled {
                let evidence = vec![("result", get(&r.v, "result"))];
                self.raise("A-18", "warn", parts(&[&ts(r)]), evidence);
            }
        }
    }

    /// A-14's part of a manual resume, A-15 of the canary rows, and A-24 of the quota rows.
    fn receipts_and_canaries(&mut self) {
        let s = self.s;
        for r in s.rows_of("resume_receipt") {
            if let Some(n) = digits(r.v.get("calls")).filter(|n| *n > 20.0) {
                let id = parts(&[b"receipt", &ts(r)]);
                self.raise("A-14", "warn", id, vec![("calls", num(n))]);
            }
        }
        for ev in [
            "keyset_change",
            "version_change",
            "trigger_unknown",
            "order_anomaly",
        ] {
            for r in s.rows_of(ev) {
                let version = io::word_at(&r.v, "cc_version");
                let same =
                    |o: &Val| is(o, "rule", "A-15") && io::word_at(o, "cc_version") == version;
                let severity = if self.ex.open.iter().any(same) {
                    "info"
                } else {
                    "warn"
                };
                let id = parts(&[ev.as_bytes(), &ts(r)]);
                self.raise("A-15", severity, id, vec![("canary", jsonc::s(ev))]);
            }
        }
    }

    /// A-24: the quota rows, and the watch folder over `watch_quota_mb` (0: off). One alert an episode: its
    /// id has the day the folder was first found over (session state `watch_ep`); a walk that finds it
    /// under again closes the open one.
    fn watch_size(&mut self) {
        let s = self.s;
        for r in s.rows_of("warn_quota") {
            let evidence = vec![("mb", get(&r.v, "mb"))];
            self.raise("A-24", "warn", parts(&[b"quota", &ts(r)]), evidence);
        }
        let own_row = |r: &&Val| {
            let evidence = r.get("evidence").filter(|e| util::is_hash(e));
            is(r, "rule", "A-24") && evidence.is_some_and(|e| has(e, "watch_dir"))
        };
        let open: Vec<Val> = self.ex.open.iter().filter(own_row).cloned().collect();
        let Some(size) = watch_mb(self.ctx, self.sess) else {
            return;
        };
        let quota = self.ctx.settings.watch_quota_mb.min(10_000.0);
        if quota > 0.0 && (size.over || size.mb > quota) {
            if at(self.sess, "watch_ep").is_none() {
                io::set(self.sess, "watch_ep", jsonc::s(&utc_date(self.ctx.now)));
            }
            if open.is_empty() {
                let mb = task_dirs::whole_mb(size);
                let mut evidence = vec![("watch_dir", Val::Bool(true))];
                if size.over {
                    evidence.extend([("mb_at_least", mb), ("entries_over", int(WATCH_MB_CAP))]);
                } else {
                    evidence.push(("mb", mb));
                }
                let day = io::word_at(self.sess, "watch_ep");
                self.raise("A-24", "warn", parts(&[b"watch-size", &day]), evidence);
            }
        } else {
            io::delete(self.sess, "watch_ep");
            for r in &open {
                alerts::close_alert(self.ctx, self.ex, r, BELOW_QUOTA);
            }
        }
    }

    /// A-25: five or more `watch_error` or `sweep_partial` rows in a day.
    fn errors_a_day(&mut self) {
        let mut days: BTreeMap<Vec<u8>, i64> = BTreeMap::new();
        for ev in ["watch_error", "sweep_partial"] {
            for r in self.s.rows_of(ev) {
                let mut day = ts(r);
                day.truncate(10);
                let shape = |(i, c): (usize, &u8)| match i {
                    4 | 7 => *c == b'-',
                    _ => c.is_ascii_digit(),
                };
                if day.len() == 10 && day.iter().enumerate().all(shape) {
                    *days.entry(day).or_default() += 1;
                }
            }
        }
        for (day, n) in days.into_iter().filter(|(_, n)| *n >= 5) {
            let evidence = vec![("rows", int(n)), ("date", io::bstr(&day))];
            self.raise("A-25", "warn", parts(&[&day]), evidence);
        }
    }

    /// A-11: an item listed running for `stall_min` or longer whose output has not moved. Only an item
    /// with an output the watcher can see is checked; a derived path is kept in the session state
    /// (`task_out`) when the item is first seen.
    fn stalled_items(&mut self) {
        let (s, now) = (self.s, self.ctx.now);
        let runs = self.sess.get("task_runs").cloned();
        let outputs = own(self.sess, "task_out", Val::Map(Vec::new()));
        let Some(newest) = s.bg.last() else {
            return;
        };
        let places = Places::new(self.ctx);
        for t in &newest.tasks {
            let Some(id) = text(t, "id") else { continue };
            if key(outputs, &id).is_none_or(|p| *p == Val::Null)
                && let Some(p) = places.task_output(t, runs.as_ref())
            {
                put(outputs, &id, io::bstr(&p));
            }
        }
        let all = || {
            s.bg.iter()
                .flat_map(|s| s.tasks.iter().map(move |t| (s, t)))
        };
        let listed: HashSet<Vec<u8>> = all().filter_map(|(_, t)| text(t, "id")).collect();
        if let Val::Map(kv) = &mut *outputs {
            let mut gone: Vec<Vec<u8>> = kv.iter().map(|(k, _)| k.b.clone()).collect();
            gone.retain(|k| !listed.contains(k));
            gone.sort();
            gone.truncate(gone.len().saturating_sub(TASK_OUT_MAX));
            kv.retain(|(k, _)| !gone.contains(&k.b));
        }
        let outputs = outputs.clone();
        let mut first: HashMap<Vec<u8>, f64> = HashMap::new();
        for (slot, t) in all() {
            if let Some(id) = part(t, &["id"]) {
                first.entry(id).or_insert(slot.ts.unwrap_or(slot.mtime));
            }
        }
        let stall = 60.0 * self.ctx.settings.stall_min;
        for t in &newest.tasks {
            let Some(id) = part(t, &["id"]) else { continue };
            let status = part(t, &["status"]);
            let since = now - first.get(&id).copied().unwrap_or(now);
            if !matches!(status.as_deref(), None | Some(b"running" | b"pending")) || since < stall {
                continue;
            }
            let told = ["output_path", "outputFilePath"]
                .iter()
                .find_map(|k| at(t, k));
            let told = told
                .and_then(util::plain)
                .map(|p| p.b)
                .filter(|p| !p.is_empty());
            let derived = told.is_none();
            let kept = || {
                key(&outputs, &id)
                    .filter(|p| **p != Val::Null)
                    .map(io::text_of)
            };
            let Some(moved) = told.or_else(kept).map(|p| progress_mtime(&p)) else {
                continue;
            };
            // a derived output that is gone cannot be checked
            if moved.map_or(derived, |m| now - m < WAIT_S) {
                continue;
            }
            let mut evidence = vec![
                ("output_known", Val::Bool(true)),
                ("minutes", int_of(since / 60.0)),
            ];
            if derived {
                evidence.push(("source", jsonc::s("derived")));
            }
            self.raise("A-11", "warn", vec![Some(id)], evidence);
        }
    }
}
