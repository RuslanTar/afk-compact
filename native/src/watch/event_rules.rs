//! watch/event_rules: the rules of a Stop over the sweep's events and the rows that name one thing each
//! (plugin/helper/lib/watch/rules.pm `_event_rules`, `a27_quiet`, `continue_after`).

use super::compactions::{history_boundary, pre_near};
use super::evaluate::{Eval, parts};
use super::io::{self, Die};
use super::rules::{JOIN_S, Row};
use super::values::{at, digits, exact, get, has, int, is, items, key, num, own, part, put, text};
use crate::corelib::util;
use crate::jsonc::{self, Val};
use std::collections::{BTreeSet, HashMap};

/// How late a continue's row can be: the mod writes it once Claude Code took the submit.
const CONT_LATE_S: f64 = 30.0;
/// What a continue row can say it follows.
const AFTER: [&[u8]; 5] = [b"planned", b"pause", b"handoff", b"restart", b"native"];
/// A-28's share read from the cache under which a request is cold, at this many tokens or more.
const COLD_SHARE: f64 = 0.5;
const COLD_MIN_TOKENS: f64 = 100_000.0;
/// The outward classes no approval consents to, when the spec names none.
const GATES: [&str; 5] = [
    "deploy",
    "env-write",
    "infra-write",
    "prod-write",
    "protected-push",
];

type Words = BTreeSet<Vec<u8>>;

/// The plain items of a list.
fn words(v: Option<&Val>) -> Words {
    let l = items(v).iter().filter_map(util::plain);
    l.map(|p| p.b).collect()
}

/// The approvals checked for a window: when, the classes, and the branches a push may go to.
struct Consent {
    gates: Words,
    given: Vec<(f64, Words, Words)>,
}

impl Consent {
    fn of(e: &Eval) -> Consent {
        let gates = match e.spec.get("explicit_gate_classes") {
            l @ Some(Val::Arr(_)) => words(l),
            _ => GATES.iter().map(|g| g.as_bytes().to_vec()).collect(),
        };
        let mut given = Vec::new();
        for r in [e.s.rows_of("dispatch"), e.s.rows_of("approvals_carry")].concat() {
            let list = if is(&r.v, "ev", "approvals_carry") {
                "classes"
            } else {
                "approvals_checked"
            };
            let mut classes = words(r.v.get(list));
            classes.retain(|c| !gates.contains(c));
            if let Some(t) = r.t.filter(|_| !classes.is_empty()) {
                given.push((t, classes, words(r.v.get("push_to"))));
            }
        }
        Consent { gates, given }
    }

    /// `$approved`: an approval checked between the window's start and the call holds its class. A push
    /// to a protected branch needs every branch named; one that cannot say where it goes, and a class
    /// that asks each time, are never approved.
    fn covers(&self, e: &Val) -> bool {
        let class = io::word_at(e, "class");
        if self.gates.contains(&class) {
            return false;
        }
        let protected = has(e, "protected") && self.gates.contains(&b"protected-push"[..]);
        let to: Vec<Vec<u8>> = items(e.get("push_to")).iter().map(io::text_of).collect();
        let Some(t) = exact(e.get("ts")).filter(|_| !(protected && to.is_empty())) else {
            return false;
        };
        let from = exact(e.get("win_ts")).map(|w| w - JOIN_S);
        self.given.iter().any(|(when, classes, branches)| {
            *when <= t
                && from.is_none_or(|f| *when >= f)
                && classes.contains(&class)
                && (!protected || to.iter().all(|b| branches.contains(b)))
        })
    }
}

/// `_event_rules`. `events`: the main transcript's.
pub fn run(e: &mut Eval, events: &[&Val]) -> Result<(), Die> {
    let consent = Consent::of(e);
    let cap = e.ctx.settings.max_auto_continues_per_hour;
    let mut kinds: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    if let Some(Val::Map(kv)) = e.sess.get("task_kinds") {
        kinds.extend(kv.iter().map(|(k, v)| (k.b.clone(), io::text_of(v))));
    }
    for t in e.s.bg.iter().flat_map(|s| &s.tasks) {
        if let Some(id) = part(t, &["id"]) {
            kinds.insert(id, part(t, &["type", "kind"]).unwrap_or_default());
        }
    }
    for ev in events {
        e.ctx.tick()?;
        e.event(ev, &consent, &kinds, cap);
    }
    e.rows(cap);
    Ok(())
}

impl Eval<'_> {
    fn event(&mut self, e: &Val, consent: &Consent, kinds: &HashMap<Vec<u8>, Vec<u8>>, cap: f64) {
        let line = || ("line", get(e, "line"));
        let flag = |name: &'static str| (name, Val::Bool(true));
        match io::word_at(e, "k").as_slice() {
            b"outward" if !consent.covers(e) => {
                let id = vec![
                    part(e, &["win_uuid", "win_line"]),
                    part(e, &["class"]),
                    part(e, &["call_no"]),
                ];
                let mut evidence = vec![
                    ("class", get(e, "class")),
                    ("call_no", get(e, "call_no")),
                    line(),
                    ("after", get(e, "win_kind")),
                ];
                if is(e, "win_kind", "resume") {
                    evidence.push(("args_present", Val::Bool(has(e, "args"))));
                }
                self.raise("A-12", "critical", id, evidence);
            }
            b"sid_mismatch" => {
                let id = util::join(&[b"b:", &io::word_at(e, "b_uuid")]);
                self.raise("A-13", "critical", vec![Some(id)], vec![line()]);
            }
            b"slow_progress" => {
                let evidence = vec![("batches", get(e, "batches")), line()];
                self.raise("A-14", "warn", vec![part(e, &["b_uuid"])], evidence);
            }
            b"nudge_unresolved" => {
                self.raise("A-08", "warn", vec![part(e, &["line"])], vec![line()]);
            }
            b"api_error" => {
                let class = io::word_at(e, "class");
                if !matches!(
                    class.as_slice(),
                    b"compact" | b"thrash" | b"prompt-too-long"
                ) {
                    return;
                }
                let failed = io::bstr(&util::join(&[b"api-error:", &class]));
                let id = |w: &str| vec![Some(w.into()), part(e, &["line"])];
                self.raise(
                    "A-17",
                    "critical",
                    id("api"),
                    vec![("failed", failed), line()],
                );
                if class == b"thrash" {
                    let evidence = vec![flag("native_thrash"), line()];
                    self.raise("A-07", "critical", id("native"), evidence);
                }
            }
            b"taskstop" => {
                let stop = io::word_at(e, "stop_id");
                let kind = kinds.get(&stop).map_or(&b""[..], Vec::as_slice);
                let kind = kind.to_ascii_lowercase();
                let ok = |r: &Row| {
                    io::word_at(&r.v, "item") == stop
                        && io::word_at(&r.v, "result").starts_with(b"ok")
                };
                if io::find(&kind, b"workflow").is_some() && !self.s.rows_of("heal").iter().any(ok)
                {
                    let id = vec![part(e, &["win_uuid"]), part(e, &["line"])];
                    self.raise("A-20", "critical", id, vec![line()]);
                }
            }
            b"handoff_turn" => {
                // the submit of this turn was swept: the Stop now running ends it, or a later one
                if let Some(ht) = part(e, &["ht"]) {
                    put(own(self.sess, "ht_seen", Val::Map(Vec::new())), &ht, int(1));
                }
            }
            b"continue" => self.continued(e, cap),
            b"heal_call" => {
                let s = self.s;
                for r in s.rows_of("resume_receipt") {
                    let rel = io::word_at(&r.v, "relation");
                    let severity = match rel.as_slice() {
                        b"unselected" => "critical",
                        b"other" => "warn",
                        _ => continue,
                    };
                    let then = at(e, "ts").map(io::number);
                    if then.zip(r.t).is_some_and(|(e, r)| e > r) {
                        let evidence = vec![("relation", io::bstr(&rel)), line()];
                        self.raise("A-22", severity, vec![part(&r.v, &["ts"])], evidence);
                    }
                }
            }
            _ => {}
        }
    }

    /// A-19 and A-27: a continue after a halt, against the cap, without a nudge or sent twice.
    fn continued(&mut self, e: &Val, cap: f64) {
        let line = || ("line", get(e, "line"));
        let flag = |name: &'static str| (name, Val::Bool(true));
        let uuid = part(e, &["b_uuid"]);
        let history = items(self.sess.get("vh"));
        let entry = |h: &Val, i: usize| items(Some(h)).get(i).map(io::text_of).unwrap_or_default();
        let pos = uuid
            .as_ref()
            .and_then(|u| history.iter().rposition(|h| entry(h, 0) == *u));
        let bad = |i: usize| !self.healthy.contains(&entry(&history[i], 1));
        let halted = pos.is_some_and(|p| p >= 1 && bad(p) && bad(p - 1));
        let (after, twice) = self.continue_after(e);
        let id = || part(e, &["uuid", "line"]);
        if after != b"pause" && halted {
            let evidence = vec![flag("continue_after_halt_cond"), line()];
            self.raise(
                "A-19",
                "critical",
                vec![Some(b"halt".to_vec()), id()],
                evidence,
            );
        }
        if cap == 0.0 && self.s.rows_of("continue").is_empty() {
            let evidence = vec![("cap", int(0)), line()];
            self.raise(
                "A-19",
                "critical",
                vec![Some(b"cap0".to_vec()), id()],
                evidence,
            );
        }
        if twice {
            let evidence = vec![flag("op_sent_twice"), line()];
            self.raise("A-27", "warn", vec![id()], evidence);
        } else if let Some(u) = uuid
            && after.is_empty()
            && !has(e, "b_nudged")
            && !self.quiet(e, &u)
        {
            let evidence = vec![flag("continue_without_nudge"), line()];
            self.raise("A-27", "warn", vec![id()], evidence);
        }
    }

    /// rules.pm `a27_quiet`: the continue's last main boundary is a history boundary or an idle
    /// compaction.
    fn quiet(&self, e: &Val, uuid: &[u8]) -> bool {
        let kept = self.sess.get("bmeta").and_then(|m| key(m, uuid));
        if let Some(m) = kept.filter(|m| util::is_hash(m)) {
            return has(m, "hist") || has(m, "idle");
        }
        if matches!(
            text(e, "b_idle_notice").as_deref(),
            Some(b"notice" | b"return")
        ) {
            return true;
        }
        let t = exact(e.get("b_ts"));
        t.is_some() && history_boundary(t, pre_near(self.s, t), Some(self.observed))
    }

    /// rules.pm `continue_after`: what a swept continue follows (`after` of its own `continue` row, or
    /// nothing), and whether its operation went out before. The session state keeps which continue took
    /// which row (`cont_rows`).
    fn continue_after(&mut self, e: &Val) -> (Vec<u8>, bool) {
        let none = |twice| (Vec::new(), twice);
        let Some(t) = exact(e.get("ts")) else {
            return none(false);
        };
        let id = at(e, "uuid")
            .cloned()
            .unwrap_or_else(|| io::bstr(&util::join(&[b"line ", &io::word_at(e, "line")])));
        let own_id = io::text_of(&id);
        let op = part(e, &["op"]).map(|op| util::join(&[b"op ", &op]));
        let took = own(self.sess, "cont_rows", Val::Map(Vec::new()));
        if let Val::Map(kv) = took {
            kv.retain(|(k, v)| {
                let long = if k.b.starts_with(b"op ") {
                    86_400.0
                } else {
                    3600.0
                };
                v.get("t").map_or(0.0, io::number) >= t - long
            });
        }
        let by = |took: &Val, k: &[u8]| key(took, k).map(|v| io::word_at(v, "id"));
        let entry = || jsonc::map(vec![("id", id.clone()), ("t", num(t))]);
        if let Some(op) = &op {
            if by(took, op).is_some_and(|by| by != own_id) {
                return none(true);
            }
            put(took, op, entry());
        }
        let mut same: HashMap<Vec<u8>, usize> = HashMap::new();
        let mut best: Option<(f64, Vec<u8>, &Row)> = None;
        for r in self.s.rows_of("continue") {
            let (Some(at), Some(ts), true) =
                (r.t, text(&r.v, "ts"), is(&r.v, "result", "submitted"))
            else {
                continue;
            };
            let k = match text(&r.v, "op") {
                Some(own) => {
                    let k = util::join(&[b"op ", &own]);
                    if op.as_ref().is_some_and(|op| *op != k) {
                        continue;
                    }
                    k
                }
                None => {
                    let n = same.entry(ts.clone()).or_default();
                    *n += 1;
                    if op.is_some() {
                        continue;
                    }
                    util::join(&[&ts, format!(" {n}").as_bytes()])
                }
            };
            if op.is_none() && (at < t - JOIN_S || at > t + CONT_LATE_S) {
                continue;
            }
            if by(took, &k).is_some_and(|by| by != own_id) {
                continue;
            }
            let gap = (at - t).abs();
            let nearer = |(g, own, _): &(f64, Vec<u8>, &Row)| {
                gap.total_cmp(g).then_with(|| k.cmp(own)).is_lt()
            };
            if best.as_ref().is_none_or(nearer) {
                best = Some((gap, k, r));
            }
        }
        let Some((_, k, r)) = best else {
            return none(false);
        };
        put(took, &k, entry());
        let after = text(&r.v, "after").filter(|a| AFTER.contains(&a.as_slice()));
        (after.unwrap_or_default(), false)
    }

    /// The rules of one row each: A-19's hourly cap, A-07's thrash, A-28, A-29, A-30 and A-31.
    fn rows(&mut self, cap: f64) {
        let s = self.s;
        let ts = |r: &Row| io::word_at(&r.v, "ts");
        for r in s.rows_of("continue") {
            if let Some(n) = digits(r.v.get("continues_last_hour")).filter(|n| *n > cap) {
                let evidence = vec![("continues_last_hour", num(n)), ("cap", num(cap))];
                self.raise("A-19", "critical", parts(&[b"cap", &ts(r)]), evidence);
            }
        }
        for r in s.rows_of("thrash") {
            let evidence = vec![("mod_thrash", Val::Bool(true))];
            self.raise("A-07", "critical", parts(&[b"mod", &ts(r)]), evidence);
        }
        let share = |v: Option<f64>| v.map_or(Val::Null, num);
        for r in s.rows_of("compaction_cold") {
            // an older version's row has the read share of all input instead
            let k = match at(&r.v, "prefix_read") {
                Some(_) => "prefix_read",
                None => "read_share",
            };
            let evidence = vec![
                (k, share(exact(r.v.get(k)))),
                ("kind", jsonc::s("compaction")),
            ];
            let id = vec![Some(b"compaction".to_vec()), part(&r.v, &["nonce", "ts"])];
            self.raise("A-28", "warn", id, evidence);
        }
        let mut sizes = HashMap::new();
        for r in s.rows_of("handoff_turn_start") {
            if let Some(ht) = part(&r.v, &["ht"]) {
                sizes.insert(ht, exact(r.v.get("t0")));
            }
        }
        for r in s.rows_of("handoff_turn_end") {
            let read = exact(r.v.get("cache_read_share"));
            let of_start = || {
                sizes
                    .get(&io::word_at(&r.v, "handoff_ht"))
                    .copied()
                    .flatten()
            };
            let size = exact(r.v.get("t0")).or_else(of_start);
            if read.is_some_and(|s| s < COLD_SHARE) && size.is_some_and(|n| n >= COLD_MIN_TOKENS) {
                let evidence = vec![
                    ("read_share", share(read)),
                    ("kind", jsonc::s("handoff-turn")),
                ];
                let id = part(&r.v, &["handoff_ht", "ts"]);
                self.raise(
                    "A-28",
                    "warn",
                    vec![Some(b"handoff-turn".to_vec()), id],
                    evidence,
                );
            }
        }
        for r in s.rows_of("idle_unshaped") {
            let id = vec![Some(b"b".to_vec()), part(&r.v, &["boundary_uuid", "ts"])];
            self.raise("A-29", "warn", id, Vec::new());
        }
        let ruling = |r: &Row| vec![Some(b"ruling".to_vec()), part(&r.v, &["id", "ts"])];
        for r in s.rows_of("ruling_id_only") {
            self.raise("A-30", "critical", ruling(r), Vec::new());
        }
        for r in s.rows_of("retired_value_stated") {
            let carrier = text(&r.v, "carrier");
            let carrier = match carrier.as_deref() {
                Some(b"text") => "text",
                Some(b"tool") => "tool",
                _ => "other",
            };
            let evidence = vec![("carrier", jsonc::s(carrier))];
            self.raise("A-31", "critical", ruling(r), evidence);
        }
    }
}
