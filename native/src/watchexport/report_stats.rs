//! watchexport/report_stats: what `watch report` counts (plugin/helper/lib/watch/report.pm `load`,
//! `compactions`, `stats`; rules.pm `deny_counts`): the rows of every session, the compactions they tell
//! of, and the numbers the bars and the friction list are made from.
//!
//! A value that is a list or an object where a number or a word belongs prints as a memory address in
//! Perl; here it is one fixed text, and 0 as a number.

use super::content;
use super::transform::Transform;
use crate::corelib::util;
use crate::jsonc::{self, Num, Val};
use crate::plat::fs;
use crate::watch::spec::Spec;
use crate::watch::{io, rules};
use std::collections::{BTreeMap, BTreeSet};

/// One session's rows by time; each holds its time as `_t`.
pub type Sessions = BTreeMap<Vec<u8>, Vec<Val>>;

pub type Counts = BTreeMap<Vec<u8>, i64>;

/// Bytes of texts and values joined.
pub fn cat(parts: &[&dyn AsRef<[u8]>]) -> Vec<u8> {
    parts.iter().flat_map(|p| p.as_ref().to_vec()).collect()
}

/// A sum of a rows' field, as Perl's `+` keeps it: whole while both sides are and 64 bits hold it.
#[derive(Clone, Copy, Debug)]
pub struct Sum(Num);

impl Default for Sum {
    fn default() -> Sum {
        Sum(Num::Iv(0))
    }
}

impl Sum {
    /// `$r->{k} // 0`; a text's leading number.
    fn at(r: &Val, key: &str) -> Sum {
        let v = match r.get(key) {
            Some(Val::Num(n)) => return Sum(*n),
            Some(v) => v,
            None => return Sum::default(),
        };
        let t = util::plain(v).map(|p| p.b).unwrap_or_default();
        let t = t.trim_ascii_start();
        let sign = usize::from(t.starts_with(b"-") || t.starts_with(b"+"));
        let (d, rest) = util::digits(&t[sign..]);
        if d.is_empty() || rest.first().is_some_and(|c| b".eE".contains(c)) {
            return Sum(Num::Nv(io::number(v)));
        }
        let whole = String::from_utf8_lossy(&t[..sign + d.len()]);
        Sum(jsonc::perl_num_from_literal(whole.trim_start_matches('+')))
    }

    pub fn value(self) -> f64 {
        match self.0 {
            Num::Iv(i) => i as f64,
            Num::Uv(u) => u as f64,
            Num::Nv(f) => f,
        }
    }

    fn whole(self) -> Option<i128> {
        let n = match self.0 {
            Num::Nv(f) => jsonc::nv_add_zero(f),
            n => n,
        };
        match n {
            Num::Iv(i) => Some(i.into()),
            Num::Uv(u) => Some(u.into()),
            Num::Nv(_) => None,
        }
    }

    fn plus(self, o: Sum) -> Sum {
        let sum = self.whole().zip(o.whole()).map(|(a, b)| a + b);
        let int = sum.and_then(|n| {
            let iv = i64::try_from(n).map(Num::Iv);
            iv.or_else(|_| u64::try_from(n).map(Num::Uv)).ok()
        });
        Sum(int.unwrap_or(Num::Nv(self.value() + o.value())))
    }

    fn add(&mut self, r: &Val, key: &str) {
        *self = self.plus(Sum::at(r, key));
    }
}

impl std::fmt::Display for Sum {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&jsonc::fmt_num(self.0))
    }
}

/// `defined $v`.
pub fn defined(v: Option<&Val>) -> bool {
    !matches!(v, None | Some(Val::Null))
}

/// `$r->{k} // <other>` as text.
pub fn text_or(r: &Val, key: &str, other: &str) -> Vec<u8> {
    if defined(r.get(key)) {
        io::word_at(r, key)
    } else {
        other.into()
    }
}

/// `$r->{k} // 0` as a number.
fn number(r: &Val, key: &str) -> f64 {
    r.get(key).map_or(0.0, io::number)
}

/// `$r->{k} // ''` as a name; None for a list or an object, which is like no other in Perl.
fn name(r: &Val, key: &str) -> Option<Vec<u8>> {
    let own = !matches!(r.get(key), Some(Val::Arr(_) | Val::Obj(_) | Val::Map(_)));
    own.then(|| io::word_at(r, key))
}

/// _ev.
pub fn ev(r: &Val) -> Vec<u8> {
    text_or(r, "ev", "compaction")
}

/// _b.
pub fn truth(v: Option<&Val>) -> bool {
    util::truthy(v)
}

/// `substr($v // $other, 0, $n)`.
pub fn cut(r: &Val, key: &str, other: &str, n: usize) -> Vec<u8> {
    let mut t = text_or(r, key, other);
    t.truncate(n);
    t
}

// ------------------------------------------------------------------ the rows

/// `<name>.jsonl` in an export's folder: the session's name.
fn input_name(f: &[u8]) -> Option<&[u8]> {
    let n = f.strip_suffix(b".jsonl")?;
    let more = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-');
    ((1..=80).contains(&n.len()) && n[0].is_ascii_alphanumeric() && n.iter().all(more)).then_some(n)
}

/// The rows of an export's folder, or of the `rows/` in it.
fn input_rows(dir: &[u8]) -> Vec<(Vec<u8>, Vec<Val>)> {
    let sub = util::join(&[dir, b"/rows"]);
    let mut dir = dir.to_vec();
    let own = |d: &[u8]| util::list_dir(d).iter().any(|f| f.ends_with(b".jsonl"));
    if fs::path(&sub).is_dir() && !own(&dir) {
        dir = sub;
    }
    let mut out = Vec::new();
    for f in util::list_dir(&dir) {
        let p = util::join(&[&dir, b"/", &f]);
        if let Some(name) = input_name(&f).filter(|_| content::plain_file(&p)) {
            out.push((name.to_vec(), io::read_jsonl(&p, None).0));
        }
    }
    out
}

/// load: the rows of the watch folder, or of `input`, since a time; through the export's transform when
/// one is given.
pub fn load(
    watch: &[u8],
    input: Option<&[u8]>,
    since: Option<f64>,
    mut export: Option<&mut Transform>,
) -> Sessions {
    let all = match input {
        Some(dir) => input_rows(dir),
        None => content::all_rows(watch),
    };
    let mut out = Sessions::new();
    for (sid, rows) in all {
        let mut kept: Vec<(f64, Val)> = Vec::new();
        for mut r in rows {
            let t = io::text_at(&r, "ts").and_then(|t| io::parse_iso(&t));
            if since.is_some_and(|s| t.is_none_or(|t| t < s)) {
                continue;
            }
            if let Some(x) = &mut export {
                let Some(new) = x.row(&r) else { continue };
                r = new;
            }
            io::set(&mut r, "_t", t.map_or(Val::Null, |t| Val::Num(Num::Nv(t))));
            kept.push((t.unwrap_or(0.0), r));
        }
        kept.sort_by(|a, b| a.0.total_cmp(&b.0));
        let hashed = export.as_ref().and_then(|x| x.hash(&sid));
        let name = hashed.map_or(sid, String::into_bytes);
        out.insert(name, kept.into_iter().map(|(_, r)| r).collect());
    }
    out
}

// ------------------------------------------------------------------ the compactions

/// One compaction, by the sweep's boundary record or by its rollup row.
pub struct Compaction {
    pub sweep: bool,
    pub main: bool,
    pub precomputed: bool,
    nudge_driven: bool,
    /// The record or row the other values are in; its size before is `pre`.
    of: Val,
    pre: Val,
}

/// _idle_word is `true`: core writes a JSON bool once reconcile settled it; older rows hold the word.
fn idle(v: &Val) -> bool {
    match v.get("idle") {
        Some(Val::Bool(b)) => *b,
        v => v
            .and_then(util::plain)
            .is_some_and(|w| w.b == b"1" || w.b == b"true"),
    }
}

/// compactions: the sweep's boundary records, each uuid once; else the rollup rows, each joined by nonce
/// with core's first `compaction_boundary` row. Also how many rollup rows disagree with that row.
pub fn compactions(rows: &[Val]) -> (Vec<Compaction>, i64) {
    let mut bound: BTreeMap<Vec<u8>, &Val> = BTreeMap::new();
    let of = |name: &'static [u8]| rows.iter().filter(move |r| ev(r) == name);
    for r in of(b"compaction_boundary") {
        if let Some(n) = io::text_at(r, "nonce") {
            bound.entry(n).or_insert(r);
        }
    }
    let joined = |r: &Val| {
        let b = io::text_at(r, "nonce").and_then(|n| bound.get(&n).copied());
        b.map_or_else(|| r.clone(), |b| rules::join_row(r, b))
    };
    let roll: Vec<Val> = of(b"compaction").map(joined).collect();
    let differ = |r: &&Val| truth(r.get("_join_conflict"));
    let conflicts = roll.iter().filter(differ).count() as i64;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let at = |r: &Val, k: &str| r.get(k).cloned().unwrap_or(Val::Null);
    for r in of(b"sweep") {
        let Some(Val::Arr(l)) = r.get("boundaries") else {
            continue;
        };
        for b in l.iter().filter(|b| util::is_hash(b)) {
            let id = if defined(b.get("uuid")) {
                name(b, "uuid")
            } else {
                let place = name(r, "file").zip(name(b, "line"));
                place.map(|(f, l)| cat(&[&f, &"|", &l]))
            };
            if id.is_none_or(|id| seen.insert(id)) {
                out.push(Compaction {
                    sweep: true,
                    main: io::word_at(b, "attributed") == b"main",
                    precomputed: truth(b.get("precomputed")),
                    nudge_driven: truth(b.get("nudge_driven")),
                    pre: at(b, "pre"),
                    of: b.clone(),
                });
            }
        }
    }
    if out.is_empty() {
        out.extend(roll.into_iter().map(|mut r| {
            io::delete(&mut r, "warm_gap_s");
            Compaction {
                sweep: false,
                main: io::word_at(&r, "actor") == b"main",
                precomputed: truth(r.get("precomputed")),
                nudge_driven: truth(r.get("nudged")),
                pre: at(&r, "pre_tokens"),
                of: r,
            }
        }));
    }
    (out, conflicts)
}

// ------------------------------------------------------------------ the numbers

/// deny_counts: the `permission_denied` rows. A row whose reason is `classifier-unavailable` is the
/// control, and in no guard class.
#[derive(Default)]
pub struct Denials {
    pub total: i64,
    pub control: i64,
    pub turn_kind: Counts,
    pub caused_by: Counts,
    pub guard_class: Counts,
    pub post_compaction_plugin: i64,
}

impl Denials {
    fn add(&mut self, r: &Val) {
        let of = |k: &str| {
            let v = io::text_at(r, k).filter(|v| !v.is_empty());
            v.unwrap_or_else(|| b"unknown".to_vec())
        };
        let (turn, cause) = (of("turn_kind"), of("caused_by"));
        self.total += 1;
        if io::word_at(r, "reason_class") == b"classifier-unavailable" {
            self.control += 1;
        } else {
            one(&mut self.guard_class, of("guard_class"));
        }
        self.post_compaction_plugin += i64::from(turn == b"post-compaction" && cause == b"plugin");
        one(&mut self.turn_kind, turn);
        one(&mut self.caused_by, cause);
    }
}

#[derive(Default)]
pub struct Day {
    pub compactions: i64,
    pub alerts: i64,
}

/// stats.
#[derive(Default)]
pub struct Stats {
    pub sessions: i64,
    pub rows: i64,
    pub days: BTreeMap<Vec<u8>, Day>,
    pub alerts: Counts,
    pub alert_rows: Vec<Val>,
    pub verdicts: Counts,
    /// By trigger, the values as the rows have them.
    pub durations: BTreeMap<Vec<u8>, Vec<Val>>,
    /// The sizes before the main compactions.
    pub bands: Vec<f64>,
    pub chains: i64,
    pub nudge_driven: i64,
    pub receipts: i64,
    pub receipts_unselected: i64,
    pub lost_u: Sum,
    pub lost_dx: Sum,
    pub chain_steps: i64,
    pub fabricated: Sum,
    pub untimed: Sum,
    pub summary: Vec<f64>,
    pub over12k: i64,
    pub resume_once: i64,
    pub resume_bad: i64,
    pub main: i64,
    pub idle: i64,
    pub save_gap: i64,
    pub shaped: i64,
    pub shaped_ok: i64,
    pub scope_leak: i64,
    pub cont_submitted: i64,
    pub cont_halt: i64,
    pub cont_none: i64,
    pub cont_due: i64,
    pub deny: Denials,
    pub tool_calls: Sum,
    pub publishes: i64,
    pub lint: Counts,
    pub heal_sha: i64,
    pub watch_errors: Counts,
    pub sweep_partial: i64,
    pub cold_large: i64,
    pub warm_large: i64,
    pub cc: BTreeSet<Vec<u8>>,
    pub plugin_versions: BTreeSet<Vec<u8>>,
    /// The last `config_effective` row.
    pub config: Option<Val>,
    pub join_conflict: i64,
}

fn one(c: &mut Counts, k: Vec<u8>) {
    *c.entry(k).or_default() += 1;
}

/// `[0-9a-f]{8}`.
fn nonce(b: &[u8]) -> bool {
    b.len() == 8 && b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// What one session's rows say of its cycles.
#[derive(Default)]
struct Cycles {
    /// How often each nonce's resume block was given.
    inject: Counts,
    /// Compactions a nudge drove, and cycles with no continue due.
    nudged: i64,
    undue: i64,
}

impl Stats {
    pub fn of(all: &Sessions, spec: &Spec) -> Stats {
        let ok = spec.ok_verdicts();
        let mut s = Stats::default();
        for rows in all.values().filter(|r| !r.is_empty()) {
            s.sessions += 1;
            s.rows += rows.len() as i64;
            let (c, conflicts) = compactions(rows);
            s.join_conflict += conflicts;
            let main: Vec<_> = c.iter().filter(|c| c.main && !c.precomputed).collect();
            let n = main.len() as i64;
            s.main += n;
            s.chains += i64::from(n >= 3);
            s.chain_steps += (n - 1).max(0);
            // an alert that a later row closed is not counted
            let closed = rows.iter().filter(|r| ev(r) == b"alert_closed");
            let closed: BTreeSet<Vec<u8>> = closed.filter_map(|r| name(r, "alert_id")).collect();
            let mut own = Cycles::default();
            for r in rows {
                s.row(r, &closed, &mut own);
            }
            for c in main {
                s.compaction(c, &ok, &mut own);
            }
            // one session's halts say nothing about another's cycles
            s.cont_due += (own.nudged - own.undue).max(0);
        }
        s
    }

    fn day(&mut self, r: &Val) -> &mut Day {
        let day = cut(r, "ts", "????-??-??", 10);
        self.days.entry(day).or_default()
    }

    fn row(&mut self, r: &Val, closed: &BTreeSet<Vec<u8>>, own: &mut Cycles) {
        self.cc.extend(io::text_at(r, "cc_version"));
        self.plugin_versions
            .extend(io::text_at(r, "plugin_version"));
        // set when the compaction this row follows was not a nudged one
        let after = defined(r.get("after"));
        match ev(r).as_slice() {
            b"alert" if name(r, "alert_id").is_none_or(|id| !closed.contains(&id)) => {
                one(&mut self.alerts, text_or(r, "rule", "?"));
                self.alert_rows.push(r.clone());
                self.day(r).alerts += 1;
            }
            b"postcompact" => {
                if let Some(l) = r.get("ledger").filter(|l| util::is_hash(l)) {
                    self.lost_u.add(l, "lost_U");
                    let both = Sum::at(l, "lost_D").plus(Sum::at(l, "lost_X"));
                    self.lost_dx = self.lost_dx.plus(both);
                }
                self.fabricated.add(r, "fabricated_check_tokens");
                self.untimed.add(r, "untimed_check_marks");
                // the bars are the plugin's own form's: no native summary counts there
                if text_or(r, "form", "main") == b"main"
                    && defined(r.get("summary_chars"))
                    && io::word_at(r, "verdict") != b"native"
                {
                    let n = number(r, "summary_chars");
                    self.summary.push(n);
                    self.over12k += i64::from(n > 12000.0);
                }
            }
            b"resume_inject" => one(&mut own.inject, io::word_at(r, "nonce")),
            b"resume_receipt" => {
                self.receipts += 1;
                self.receipts_unselected += i64::from(io::word_at(r, "relation") == b"unselected");
            }
            b"continue" => {
                let res = io::word_at(r, "result");
                // a planned compaction's continue (a pause's end) was driven by no nudge
                let restart = text_or(r, "after", "restart") == b"restart";
                self.cont_submitted += i64::from(res == b"submitted" && restart);
                if res.starts_with(b"halt:") && !after {
                    self.cont_halt += 1;
                    own.undue += 1;
                }
                if res == b"skipped:user-first" && !after {
                    self.cont_none += 1;
                    own.undue += 1;
                }
            }
            b"skip" => {
                // a nudged cycle that rightly got none: its work is done, or the user's answer is missing
                let why = io::word_at(r, "why");
                if (why == b"finished" || why == b"asks-user") && !after {
                    self.cont_none += 1;
                    own.undue += 1;
                }
            }
            b"permission_denied" => self.deny.add(r),
            b"sweep" => {
                if let Some(t) = r.get("turns").filter(|t| util::is_hash(t)) {
                    self.tool_calls.add(t, "tool_calls");
                }
            }
            b"handoff_publish" => {
                self.publishes += 1;
                if let Some(Val::Arr(l)) = r.get("lint_rules") {
                    l.iter().for_each(|x| one(&mut self.lint, io::text_of(x)));
                }
            }
            b"heal" => {
                let sha = io::word_at(r, "result").starts_with(b"REFUSED:sha");
                self.heal_sha += i64::from(sha);
            }
            b"watch_error" => one(&mut self.watch_errors, text_or(r, "error_class", "(none)")),
            b"sweep_partial" => self.sweep_partial += 1,
            b"config_effective" => self.config = Some(r.clone()),
            _ => {}
        }
    }

    fn compaction(&mut self, c: &Compaction, ok: &BTreeSet<Vec<u8>>, own: &mut Cycles) {
        let verdict = io::word_at(&c.of, "verdict");
        one(&mut self.verdicts, text_or(&c.of, "verdict", "none"));
        if let Some(d) = c.of.get("duration_ms").filter(|d| defined(Some(d))) {
            let trigger = text_or(&c.of, "trigger", "unknown");
            self.durations.entry(trigger).or_default().push(d.clone());
        }
        if defined(Some(&c.pre)) {
            self.bands.push(io::number(&c.pre));
        }
        if c.nudge_driven {
            self.nudge_driven += 1;
            own.nudged += 1;
        }
        self.idle += i64::from(idle(&c.of));
        let copy = io::word_at(&c.of, "copy");
        let bad = ["missing", "not-found", "failed"];
        let bad = bad.iter().any(|w| copy.starts_with(w.as_bytes()));
        self.save_gap += i64::from(bad || !defined(c.of.get("copy")));
        let shaped = [&b"mod-hook"[..], b"mod-self", b"classic"];
        if shaped.contains(&io::word_at(&c.of, "channel").as_slice()) && verdict != b"native" {
            self.shaped += 1;
            self.shaped_ok += i64::from(ok.contains(&verdict));
        }
        self.scope_leak += i64::from(verdict == b"scope-leak");
        self.day(&c.of).compactions += 1;
        let id = io::word_at(&c.of, "nonce");
        if nonce(&id) {
            match own.inject.get(&id) {
                Some(1) => self.resume_once += 1,
                _ => self.resume_bad += 1,
            }
        }
        let gap = c.of.get("warm_gap_s").filter(|g| defined(Some(g)));
        if let Some(gap) = gap.filter(|_| io::number(&c.pre) >= 400_000.0) {
            if io::number(gap) > 300.0 {
                self.cold_large += 1;
            } else {
                self.warm_large += 1;
            }
        }
    }

    pub fn alerts_of(&self, rule: &str) -> i64 {
        self.alerts.get(rule.as_bytes()).copied().unwrap_or(0)
    }
}

/// _pct: the value at a percentage of a sorted list.
pub fn at_percent<T>(sorted: &[T], p: f64) -> Option<&T> {
    let last = sorted.len().checked_sub(1)?;
    sorted.get(((p / 100.0) * last as f64 + 0.5) as usize)
}

/// Values by number, equal ones in their order.
pub fn sorted(mut l: Vec<Val>) -> Vec<Val> {
    l.sort_by(|a, b| io::number(a).total_cmp(&io::number(b)));
    l
}
