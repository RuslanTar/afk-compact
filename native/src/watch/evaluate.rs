//! watch/evaluate: the rules of a Stop over the session's compactions (plugin/helper/lib/watch/rules.pm
//! `evaluate`, and A-23's and A-01's parts: `_a23`, `_a23_held`, `_block_waits`, `_idle_dispatch`,
//! `_stash_waits`). event_rules.rs and session_rules.rs have the other rules.
//!
//! The session state (`sess`) is the JSON value it is on disk, so a key of another version stays in it.

use super::alerts::{self, Alert, Existing};
use super::compactions::{
    self, Compaction, history_boundary, idle_compaction, observed_from, pre_near, yes,
};
use super::ctx::Ctx;
use super::io::{self, Die};
use super::rules::{self, Session};
use super::spec::Spec;
use super::thresholds::Constants;
use super::transcript_scan::FileRes;
use super::values::{at, exact, get, has, int, is, items, keep_list, last, num, number, opt, own};
use super::values::{part, put, text};
use super::window::{self, Limits, band};
use super::{event_rules, session_rules};
use crate::corelib::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;
use std::collections::{BTreeMap, BTreeSet};

/// rules.pm's $A23_HELD_MAX and $BMETA_MAX.
const HELD_MAX: usize = 50;
const BMETA_MAX: usize = 50;
const VERDICTS_MAX: usize = 20;

/// What the rules read beside the session.
pub struct Facts<'a> {
    pub spec: &'a Spec,
    pub clamp: &'a Constants,
    /// A secret rule's class by its id.
    pub secrets: &'a BTreeMap<Vec<u8>, Vec<u8>>,
}

/// One evaluation.
pub struct Eval<'a> {
    pub ctx: &'a Ctx,
    pub spec: &'a Spec,
    pub s: &'a Session,
    pub ex: &'a mut Existing,
    pub sess: &'a mut Val,
    /// When observing the session began.
    pub observed: f64,
    /// The verdicts nothing warns about.
    pub healthy: BTreeSet<Vec<u8>>,
}

/// The id parts of an alert, all there.
pub fn parts(l: &[&[u8]]) -> Vec<Option<Vec<u8>>> {
    l.iter().map(|p| Some(p.to_vec())).collect()
}

impl Eval<'_> {
    /// An alert of the session's own, by `main`.
    pub fn raise(
        &mut self,
        rule: &str,
        severity: &str,
        id_parts: Vec<Option<Vec<u8>>>,
        evidence: Vec<(&str, Val)>,
    ) {
        self.raise_for(rule, severity, id_parts, None, None, evidence);
    }

    pub fn raise_for(
        &mut self,
        rule: &str,
        severity: &str,
        id_parts: Vec<Option<Vec<u8>>>,
        key: Option<Val>,
        actor: Option<Vec<u8>>,
        evidence: Vec<(&str, Val)>,
    ) {
        let alert = Alert {
            rule,
            severity,
            id_parts,
            key: key.filter(crate::lock::perl_true),
            evidence: jsonc::map(evidence),
            actor,
        };
        alerts::raise(self.ctx, self.ex, alert);
    }

    /// `$once`: a rule with an open row is graded info.
    fn once(&self, rule: &str) -> &'static str {
        match self.ex.open_by_rule.get(rule.as_bytes()) {
            Some(n) if *n != 0 => "info",
            _ => "warn",
        }
    }

    fn healthy(&self, verdict: Option<&[u8]>) -> bool {
        verdict.is_some_and(|v| self.healthy.contains(v))
    }

    /// The `resume_inject` rows of a nonce.
    fn injects(&self, nonce: &[u8]) -> Vec<Val> {
        let rows = self.s.rows_of("resume_inject").iter().map(|r| &r.v);
        rows.filter(|r| io::word_at(r, "nonce") == nonce)
            .cloned()
            .collect()
    }

    /// rules.pm `_a23`: one alert a reason. `a`: `id`, `key`, `actor`, `verdict`.
    fn a23(&mut self, a: &Val, injects: &[Val]) {
        let verdict = part(a, &["verdict"]);
        let bad = verdict.is_some() && !self.healthy(verdict.as_deref());
        let silent = |r: &Val| at(r, "nonok_note").is_some() && !has(r, "nonok_note");
        let long = |r: &Val| number(r, "bytes") > 10_000.0;
        let n = injects.len();
        let why = [
            ("count", n != 1, int(n as i64)),
            (
                "nonok_note_missing",
                bad && injects.iter().any(silent),
                Val::Bool(true),
            ),
            ("resume_over_10k", injects.iter().any(long), Val::Bool(true)),
        ];
        for (name, _, v) in why.into_iter().filter(|w| w.1) {
            let id = vec![part(a, &["id"]), Some(name.into())];
            let (key, actor) = (Some(get(a, "key")), part(a, &["actor"]));
            self.raise_for("A-23", "warn", id, key, actor, vec![(name, v)]);
        }
    }

    /// rules.pm `_a23_held`: the idle compactions held at earlier Stops; each one decided now goes.
    fn a23_held(&mut self) -> Result<Vec<Val>, Die> {
        let mut keep = Vec::new();
        for h in items(self.sess.get("a23_held")).to_vec() {
            let Some(nonce) = Some(&h)
                .filter(|h| util::is_hash(h))
                .and_then(|h| text(h, "nonce"))
            else {
                continue;
            };
            self.ctx.tick()?;
            let injects = self.injects(&nonce);
            if injects.is_empty() && block_waits(self.ctx, &nonce) {
                keep.push(h);
            } else {
                self.a23(&h, &injects);
            }
        }
        Ok(keep)
    }
}

/// rules.pm `_idle_dispatch`: an idle dispatch whose block goes by `prompt.context`.
fn idle_dispatch(d: Option<&rules::Row>) -> bool {
    d.is_some_and(|d| yes(&d.v, "idle") && is(&d.v, "resume_pref", "prompt.context"))
}

fn is_link(p: &[u8]) -> bool {
    std::fs::symlink_metadata(fs::path(p)).is_ok_and(|m| m.file_type().is_symlink())
}

/// rules.pm `_block_waits`: nobody claimed the block of this nonce, and the mod's record of it is pending.
fn block_waits(ctx: &Ctx, nonce: &[u8]) -> bool {
    let claimed = ctx.in_dir(&util::join(&[b"resume-claimed/", nonce]));
    if fs::path(&claimed).exists() {
        return false;
    }
    [&b"resume-pending.json"[..], b"resume-armed.json"]
        .iter()
        .map(|f| ctx.in_dir(f))
        .filter(|p| !is_link(p))
        .filter_map(|p| io::read_json_file(&p).filter(util::is_hash))
        .any(|j| is(&j, "state", "pending") && io::word_at(&j, "nonce") == nonce)
}

/// rules.pm `_stash_waits`: the stash file in pending/ that reconcile left for a later run, or works on.
fn stash_waits(ctx: &Ctx, nonce: Option<&[u8]>, id6: Option<&[u8]>) -> Option<Vec<u8>> {
    let hex = |c: &u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
    let n6 = nonce
        .filter(|n| n.len() == 8 && n.iter().all(hex))
        .map(|n| &n[..6]);
    if ctx.waits.busy {
        let id = |i: &&[u8]| {
            let own = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-';
            (6..=12).contains(&i.len()) && i.iter().all(own)
        };
        let marked = nonce.filter(|_| n6.is_some());
        let marked = marked.map(|n| util::join(&[n, b".mod.md"]));
        let other = [id6, n6].into_iter().flatten().filter(id);
        let other = other.map(|i| util::join(&[i, b".post.md"]));
        let there = |f: &Vec<u8>| {
            let p = ctx.in_dir(&util::join(&[b"pending/", f]));
            fs::path(&p).is_file()
        };
        if let Some(f) = marked.into_iter().chain(other).find(there) {
            return Some(f);
        }
    }
    let by_nonce = nonce.map(|n| util::join(&[b"n:", n]));
    let by_id = [id6, n6].into_iter().flatten();
    let by_id = by_id.map(|i| util::join(&[b"i:", i]));
    let mut files = by_nonce
        .into_iter()
        .chain(by_id)
        .filter_map(|k| ctx.waits.files.get(&k));
    files
        .find(|f| rules::waits_on(ctx, Some(f.as_slice())))
        .cloned()
}

/// rules.pm `evaluate`: every rule, over the sweep's new boundaries and events. The boundaries get the
/// fields joined to them; `sess` is the session state to keep.
pub fn evaluate(
    ctx: &Ctx,
    facts: &Facts,
    s: &Session,
    ex: &mut Existing,
    sess: &mut Val,
    files: &mut [FileRes],
) -> Result<(), Die> {
    let all = compactions::build(ctx, s, sess, files)?;
    for b in files.iter().flat_map(|f| &f.boundaries) {
        let pre = exact(b.get("pre")).filter(|_| is(b, "actor", "main"));
        if let Some(pre) = pre.filter(|p| *p > number(sess, "ctx_seen")) {
            io::set(sess, "ctx_seen", num(pre.trunc()));
        }
    }
    let limits = window::limits(ctx, s, facts.clamp, number(sess, "ctx_seen"));
    own(sess, "vh", Val::Arr(Vec::new()));
    own(sess, "prev_chars", Val::Map(Vec::new()));
    let mut e = Eval {
        ctx,
        spec: facts.spec,
        s,
        ex,
        sess,
        observed: ctx.now,
        healthy: facts.spec.healthy_verdicts(),
    };
    // those held at earlier Stops, before this Stop's own
    let mut a23 = e.a23_held()?;
    let mut a01 = rules::a01_held(ctx, s, e.sess, e.ex)?;
    // a session with no row yet: this Stop is the plugin's first hook in it
    e.observed = observed_from(ctx).unwrap_or(ctx.now);
    for c in &all {
        ctx.tick()?;
        let position = e.compaction(c, limits.as_ref(), facts.secrets, &mut a23, &mut a01);
        if let (Some(v), Some((i, j))) = (position, c.place) {
            io::set(&mut files[i].boundaries[j], "band_position", v);
        }
    }
    if let Some(Val::Map(kv)) = io::get_mut(e.sess, "bmeta")
        && kv.len() > BMETA_MAX
    {
        kv.sort_by(|a, b| number(&a.1, "t").total_cmp(&number(&b.1, "t")));
        last(kv, BMETA_MAX);
    }
    last(&mut a23, HELD_MAX);
    keep_list(e.sess, "a23_held", a23);
    last(&mut a01, HELD_MAX);
    keep_list(e.sess, "a01_held", a01);
    rules::a01_resolved(ctx, s, e.ex)?;
    ctx.tick()?;
    let main = files.iter().filter(|f| f.actor == b"main");
    let events: Vec<&Val> = main.flat_map(|f| &f.events).collect();
    event_rules::run(&mut e, &events)?;
    ctx.tick()?;
    session_rules::run(&mut e)
}

impl Eval<'_> {
    /// The rules of one compaction. The answer: its boundary's `band_position`, when it gets one.
    fn compaction(
        &mut self,
        c: &Compaction,
        limits: Option<&Limits>,
        secrets: &BTreeMap<Vec<u8>, Vec<u8>>,
        a23: &mut Vec<Val>,
        a01: &mut Vec<Val>,
    ) -> Option<Val> {
        let (b, p) = (c.b.as_ref(), c.p.map(|p| &p.v));
        let of_b = |k: &str| b.map_or(Val::Null, |b| get(b, k));
        let of_p = |k: &str| p.map_or(Val::Null, |p| get(p, k));
        let time = b.and_then(|b| at(b, "ts_epoch")).map(io::number);
        let uuid = b.and_then(|b| part(b, &["uuid"]));
        let actor = Some(io::text_of(&c.actor));
        let id = || vec![Some(c.id.clone())];
        let own_part = |w: &str| vec![Some(c.id.clone()), Some(w.into())];
        let key = || Some(c.key.clone());
        let hooks = c.p.is_some() || c.d.is_some();
        let hist = b.is_some() && history_boundary(time, hooks, Some(self.observed));
        let place = b.map(|b| (time, b.get("idle_notice")));
        let idle = idle_compaction(self.s, c.idle.map(str::as_bytes), place, c.d);
        let main = c.main && !c.precompute;
        if let Some(u) = b.filter(|_| c.main).and_then(|b| text(b, "uuid")) {
            let kept = jsonc::map(vec![
                ("t", of_b("ts_epoch")),
                ("hist", int(i64::from(hist))),
                ("idle", int(i64::from(idle))),
            ]);
            put(own(self.sess, "bmeta", Val::Map(Vec::new())), &u, kept);
        }
        // the nonce of its record: `none` stands for no dispatch and no marker
        let own_nonce = match c.d {
            Some(d) => part(&d.v, &["nonce"]),
            None => p.and_then(|p| part(p, &["nonce_found"])),
        };
        if main && c.copy_bad && !hist {
            let mut a = jsonc::map(vec![
                ("id", io::bstr(&c.id)),
                ("key", c.key.clone()),
                ("actor", c.actor.clone()),
                ("nonce", opt(own_nonce.as_deref())),
                ("t", c.ref_t.map_or(Val::Null, num)),
                ("line", of_b("line")),
            ]);
            let missing = c.copy == b"missing";
            let id6 = c.id6.as_deref();
            let stash = missing.then(|| stash_waits(self.ctx, own_nonce.as_deref(), id6));
            match stash.flatten() {
                Some(f) => {
                    io::set(&mut a, "stash", io::bstr(&f));
                    a01.push(a);
                }
                None => rules::a01(self.ctx, self.ex, &a, &c.copy),
            }
        }
        if c.main && c.verdict.is_some() {
            self.verdict(c, uuid.as_deref());
        }
        if c.verdict.as_deref() == Some(b"scope-leak") {
            let evidence = vec![
                ("scope_found", of_p("scope_found")),
                ("line", of_b("line")),
                ("file", of_b("file")),
            ];
            self.raise_for("A-03", "critical", id(), key(), actor.clone(), evidence);
        }
        if p.is_some_and(|p| number(p, "fabricated_check_tokens") > 0.0) {
            let evidence = vec![
                ("fabricated_check_tokens", of_p("fabricated_check_tokens")),
                ("measured", of_p("measured")),
            ];
            self.raise_for("A-04", "warn", id(), key(), actor.clone(), evidence);
        }
        // A-05: not for an idle compaction, which runs on the idle timer and not at a size
        let mut position = None;
        if main {
            // a boundary's own size alone
            let pre = if b.is_some() {
                of_b("pre")
            } else {
                c.pre.clone()
            };
            let at_band = band(limits, &pre);
            let auto = io::text_of(&c.trigger) == b"auto";
            let out = |b: &str| matches!(b, "above-softmax" | "at-native" | "below-target");
            if at_band.is_some_and(out) && auto && !idle && !hist {
                let of = |f: fn(&Limits) -> Val| limits.map_or(Val::Null, f);
                let mut evidence = vec![
                    ("band_position", jsonc::opt_str(at_band)),
                    ("tokens_before", pre),
                    ("target", of(Limits::target)),
                    ("soft_max", of(Limits::soft_max)),
                    ("native_trigger", of(Limits::native)),
                ];
                if b.is_none() {
                    evidence.push(("source", jsonc::s("rollup")));
                }
                self.raise_for("A-05", "warn", id(), key(), actor.clone(), evidence);
            }
            if b.is_some() {
                position = Some(jsonc::opt_str(at_band));
            }
        }
        if let Some(b) = b.filter(|_| main) {
            self.boundary(c, b, actor.as_deref());
        }
        if let Some(l) = p.and_then(|p| p.get("ledger")).filter(|l| util::is_hash(l)) {
            let u = number(l, "lost_U");
            if u > 0.0 || number(l, "lost_D") + number(l, "lost_X") > 0.0 {
                let severity = if u > 0.0 { "critical" } else { "warn" };
                let names = [
                    "lost_U",
                    "lost_D",
                    "lost_X",
                    "renumbered",
                    "carried",
                    "ledger_src",
                ];
                let evidence = names.map(|k| (k, get(l, k))).into();
                self.raise_for("A-09", severity, id(), key(), actor.clone(), evidence);
            }
        }
        if let Some(size) = p.and_then(|p| at(p, "summary_chars")) {
            let slot = if c.main { "main" } else { "sub" };
            let kept = own(self.sess, "prev_chars", Val::Map(Vec::new()));
            let prev = Some(number(kept, slot)).filter(|n| *n != 0.0);
            io::set(kept, slot, size.clone());
            let n = io::number(size);
            if let Some(prev) = prev.filter(|p| n / p > 1.5 && n > 10_000.0) {
                let ratio = (100.0 * n / prev).trunc() / 100.0;
                let evidence = vec![
                    ("growth_ratio", num(ratio)),
                    ("summary_chars", size.clone()),
                ];
                self.raise_for("A-10", "warn", id(), key(), actor.clone(), evidence);
            }
        }
        if b.is_some() && !hist && p.is_none() && !pre_near(self.s, time) {
            let evidence = vec![
                ("hookless_boundary", Val::Bool(true)),
                ("line", of_b("line")),
            ];
            let id = own_part("hookless");
            self.raise_for(
                "A-15",
                self.once("A-15"),
                id,
                key(),
                actor.clone(),
                evidence,
            );
        }
        let by = b.and_then(|b| part(b, &["boundary_trigger"]));
        if by.is_some_and(|t| t != b"auto" && t != b"manual") {
            let evidence = vec![("trigger_unknown", Val::Bool(true)), ("line", of_b("line"))];
            let id = own_part("trigger");
            self.raise_for(
                "A-15",
                self.once("A-15"),
                id,
                key(),
                actor.clone(),
                evidence,
            );
        }
        if p.is_some_and(|p| has(p, "arm_new")) {
            let evidence = vec![("arm_fp", of_p("arm_fp"))];
            let id = own_part("arm");
            self.raise_for(
                "A-15",
                self.once("A-15"),
                id,
                key(),
                actor.clone(),
                evidence,
            );
        }
        if c.bypass_suspected && !c.precompute {
            // classic payloads carry no agent id: one not proven main has no known actor
            let who = if c.main { "main" } else { "unknown" };
            let evidence = vec![
                ("bypass_suspected", Val::Bool(true)),
                ("channel", c.channel.clone()),
                ("main", Val::Bool(c.main)),
            ];
            let severity = self.once("A-16");
            self.raise_for("A-16", severity, id(), key(), Some(who.into()), evidence);
        }
        let hard = |r: &&Val| secrets.get(&io::text_of(r)).is_some_and(|c| c == b"HARD");
        let hits = items(p.and_then(|p| p.get("secret_hits"))).iter();
        let hits: Vec<Val> = hits.filter(hard).cloned().collect();
        if !hits.is_empty() {
            let evidence = vec![("rules", Val::Arr(hits))];
            self.raise_for("A-21", "critical", id(), key(), actor.clone(), evidence);
        }
        if main && c.nonce != b"none" {
            let a = jsonc::map(vec![
                ("nonce", io::bstr(&c.nonce)),
                ("id", io::bstr(&c.id)),
                ("key", c.key.clone()),
                ("actor", c.actor.clone()),
                ("verdict", opt(c.verdict.as_deref())),
            ]);
            let injects = self.injects(&c.nonce);
            if injects.is_empty() && idle_dispatch(c.d) && block_waits(self.ctx, &c.nonce) {
                if !a23.iter().any(|h| io::word_at(h, "nonce") == c.nonce) {
                    a23.push(a);
                }
            } else {
                self.a23(&a, &injects);
            }
        }
        if c.main && (c.mod_off || p.is_some() && io::text_of(&c.channel) == b"none") {
            let evidence = vec![
                ("mod_off", Val::Bool(c.mod_off)),
                ("channel", c.channel.clone()),
            ];
            self.raise_for("A-26", self.once("A-26"), id(), key(), actor, evidence);
        }
        position
    }

    /// A-02, and the history of the main verdicts (session state `vh`: `[boundary uuid, verdict]`).
    fn verdict(&mut self, c: &Compaction, uuid: Option<&[u8]>) {
        let bad = |v: &[u8]| matches!(v, b"unshaped" | b"truncated" | b"stale");
        let verdict = c.verdict.as_deref().unwrap_or(b"");
        let shaped = matches!(
            io::text_of(&c.channel).as_slice(),
            b"mod-hook" | b"mod-self" | b"classic"
        );
        if bad(verdict) && shaped {
            let before = items(self.sess.get("vh")).last().map(second);
            let severity = match before {
                Some(v) if bad(&v) => "critical",
                _ => "warn",
            };
            let evidence = vec![
                ("verdict", io::bstr(verdict)),
                ("channel", c.channel.clone()),
                ("join", c.join.clone()),
            ];
            let (id, actor) = (vec![Some(c.id.clone())], io::text_of(&c.actor));
            self.raise_for(
                "A-02",
                severity,
                id,
                Some(c.key.clone()),
                Some(actor),
                evidence,
            );
        }
        let Val::Arr(l) = own(self.sess, "vh", Val::Arr(Vec::new())) else {
            return;
        };
        if c.joined {
            // its record of an earlier Stop is the same history entry
            for h in l {
                if let (Val::Arr(h), Some(u)) = (h, uuid)
                    && h.first().map(io::text_of).unwrap_or_default() == c.id
                {
                    h[0] = io::bstr(u);
                }
            }
        } else if !c.precompute {
            let who = match &c.b {
                Some(_) => opt(uuid),
                None => io::bstr(&c.id),
            };
            l.push(Val::Arr(vec![who, io::bstr(verdict)]));
            last(l, VERDICTS_MAX);
        }
    }

    /// The rules of a swept main boundary: A-06, A-07 and A-13.
    fn boundary(&mut self, c: &Compaction, b: &Val, actor: Option<&[u8]>) {
        let ttl = self.ctx.settings.cache_ttl_s;
        let mut raise = |rule: &str, severity: &str, names: &[(&'static str, &str)]| {
            let evidence = names.iter().map(|(k, of)| (*k, get(b, of))).collect();
            let (id, key) = (vec![Some(c.id.clone())], Some(c.key.clone()));
            let actor = actor.map(<[u8]>::to_vec);
            self.raise_for(rule, severity, id, key, actor, evidence);
        };
        let long = at(b, "warm_gap_s").is_some_and(|g| io::number(g) > ttl);
        if long && number(b, "pre") >= 400_000.0 {
            let names = [("warm_gap_s", "warm_gap_s"), ("tokens_before", "pre")];
            raise("A-06", "warn", &names);
        }
        if number(b, "rapid_refill_run") >= 3.0 {
            let names = [
                ("rapid_refill_run", "rapid_refill_run"),
                ("turns_since_prev", "turns_since_prev"),
            ];
            raise("A-07", "critical", &names);
        }
        if b.get("sid_canary") == Some(&Val::Bool(false)) {
            raise("A-13", "critical", &[("line", "line")]);
        }
    }
}

/// `$h->[1]` as text.
fn second(h: &Val) -> Vec<u8> {
    items(Some(h)).get(1).map(io::text_of).unwrap_or_default()
}
