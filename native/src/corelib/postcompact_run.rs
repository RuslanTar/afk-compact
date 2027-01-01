//! postcompact_run: the classic PostCompact, the primary saver (plugin/helper/lib/postcompact.pm run, with
//! scope.pm prove and orphans.pm mark): the stash, the dispatch record, the scope's proof, the defer rules,
//! the copy with its secret scan, the main session's sweep and the rows. What it cannot prove here waits
//! in `<watch>/<sid>/pending/` for the mod's after-step or for reconcile.

use super::compact_boundary::own_boundary;
use super::copies_lane::{lane_left, stub};
use super::copies_save::{self, Held, Save, copy_sha, id6, ours, stub_scan};
use super::detect::{self, Facts, Grammar, Scan};
use super::dispatch::{self, Dated, is_mod, is_native};
use super::dispatch_open::{is_precompute, nonce_of, open_record, text_at};
use super::postcompact::{seat_state, trigger};
use super::rc::{RunCtx, number};
use super::reconcile::SWEEP_MIN_MS;
use super::summary_form::native_form;
use super::{autorec, bucket, copies, queue, rollup, rollup_rows, sweep, util};
use crate::args::Stop;
use crate::jsonc::{self, Num, PStr, Val};
use crate::lock::write_excl;
use crate::plat::fs::{self, Died};
use crate::timefmt;
use std::collections::{HashMap, HashSet};

/// $LATE_WINDOW_S: how long a mod's record waits for its after-step.
const LATE_WINDOW_S: f64 = 600.0;
/// postcompact.pm's writer word.
const WRITER: &str = "postcompact";

/// What the hook's watcher part and its callers need of a run.
pub struct Ran {
    pub scan: Scan,
    pub verdict: String,
    pub rec_nonce: Option<String>,
}

/// A dispatch record, and its time when it has one.
#[derive(Clone)]
struct Rec {
    rec: Val,
    epoch: Option<f64>,
}

impl From<&Dated> for Rec {
    fn from(d: &Dated) -> Rec {
        Rec {
            rec: d.rec.clone(),
            epoch: Some(d.epoch),
        }
    }
}

impl Rec {
    fn nonce(&self) -> String {
        String::from_utf8_lossy(&nonce_of(&self.rec)).into_owned()
    }

    fn at(&self, key: &str) -> Val {
        self.rec.get(key).cloned().unwrap_or(Val::Null)
    }
}

type Nonces = HashSet<Vec<u8>>;

/// postcompact::_resolved's answer.
struct Resolved {
    /// The nonces this session compacted under already.
    done: Nonces,
    /// The copies its rows name for each, under the handoff root.
    copies: HashMap<Vec<u8>, Vec<PStr>>,
    /// Those a summary with a marker was filed under.
    marked: Nonces,
}

fn says(r: &Val, key: &str, word: &str) -> bool {
    text_at(r, key).is_some_and(|t| util::is(&t, word))
}

fn has_nonce(r: &Val) -> bool {
    r.get("nonce").is_some_and(|n| *n != Val::Null)
}

fn resolved(rc: &RunCtx, sid_dir: &[u8]) -> Resolved {
    let mut r = Resolved {
        done: HashSet::new(),
        copies: HashMap::new(),
        marked: HashSet::new(),
    };
    for row in rollup_rows::rows(sid_dir) {
        if has_nonce(&row) && !says(&row, "join", "newest") {
            r.done.insert(nonce_of(&row));
        }
    }
    let evs = ["copy", "copy_deferred", "verdict"];
    for row in rollup::stream_rows(rc.stream_path(b"classic").as_deref(), &evs) {
        if !has_nonce(&row) {
            continue;
        }
        let nonce = nonce_of(&row);
        if says(&row, "ev", "verdict") {
            if row.get("marker_line").is_some_and(|l| *l != Val::Null) {
                r.marked.insert(nonce);
            }
            continue;
        }
        let copy = says(&row, "ev", "copy");
        let failed = text_at(&row, "result").is_some_and(|t| t.b.starts_with(b"failed"));
        // why `actor`: the likeliest record, not a proven one: still open
        if (copy && failed) || says(&row, "why", "actor") {
            continue;
        }
        r.done.insert(nonce.clone());
        let rel = util::plain_at(&row, "rel_path").filter(|p| copy && !p.b.is_empty());
        if let Some(p) = rel {
            r.copies.entry(nonce).or_default().push(p);
        }
    }
    r
}

/// postcompact::_mod_closed: the mod's dispatches that get no after-step.
fn mod_closed(rc: &RunCtx) -> Nonces {
    let evs = ["compact_rejected", "compacted", "compact_command"];
    let rows = rollup::stream_rows(rc.stream_path(b"mod").as_deref(), &evs).into_iter();
    let ended = |r: &Val| {
        util::plain_at(r, "nonce").is_some()
            && (says(r, "ev", "compact_rejected")
                || (says(r, "ev", "compacted") && r.get("skip").is_some_and(|s| *s != Val::Null))
                || (says(r, "ev", "compact_command") && !says(r, "result", "compacted")))
    };
    rows.filter(ended).map(|r| nonce_of(&r)).collect()
}

fn text_err(e: impl std::fmt::Display) -> Died {
    e.to_string().into()
}

/// postcompact::stale_marker: the summary repeats the marker of an earlier compaction of this session: that
/// one's unsaved stash or its copy holds another body, or its copy is gone.
fn stale_marker(
    rc: &mut RunCtx,
    g: &Grammar,
    s: &Scan,
    has_record: bool,
    seen: &Resolved,
    cwd: Option<&[u8]>,
) -> Result<bool, Died> {
    let (Some(n), Some(sid_dir)) = (s.nonce.as_deref(), rc.sid_dir()) else {
        return Ok(false);
    };
    let short = &n.as_bytes()[..6];
    let stash = util::join(&[&sid_dir, b"/pending/", short, b".post.md"]);
    if let Some(raw) = fs::read_file(&stash, None) {
        let sha = match stub_scan(&raw) {
            Some(x) => x.sha256,
            None => detect::scan(g, &PStr::bytes(&raw), true)?.sha256,
        };
        return Ok(sha != s.sha256);
    }
    let key = n.as_bytes();
    if !has_record || !seen.done.contains(key) || !seen.marked.contains(key) {
        return Ok(false);
    }
    // the bucket can change between two compactions: first the copies this session's rows name
    let root = PStr::bytes(&util::join(&[rc.root().unwrap_or(b""), b"/"]));
    let named = seen.copies.get(key).into_iter().flatten();
    let mut all: Vec<PStr> = named.map(|r| util::cat(&[&root, r])).collect();
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let bk = bucket::resolve(rc, &sid, cwd, None, None);
    let bk = bk.map_err(|_| text_err("bucket: ticket_pattern"))?;
    all.extend(copies::find(&bk.path, short));
    for p in all.iter().filter(|p| fs::path(&p.b).is_file()) {
        let (sha, front) = copy_sha(&p.b);
        let own = text_at(&front, "session_id").is_some_and(|v| v.b == sid);
        if sha.is_some_and(|h| util::is(&h, &s.sha256)) && own && says(&front, "nonce", n) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// scope::prove by the dispatch record and the marker: `main`, `sub` or `unknown`, and a subagent's id.
fn prove(rec: Option<&Rec>, marker: Option<&str>) -> (&'static str, Option<PStr>) {
    let agent = rec.and_then(|r| text_at(&r.rec, "agent_id"));
    let main = agent.is_none() && rec.is_some_and(|r| is_mod(Some(&r.rec)));
    match (main, agent.is_some() || marker == Some("sub")) {
        (true, false) => ("main", None),
        (false, true) => ("sub", agent),
        _ => ("unknown", None),
    }
}

/// orphans::mark: the index marker by which the cross-session finish finds a session with a stash.
fn mark(rc: &RunCtx, sid: &[u8]) {
    if let Some(w) = rc.watch().filter(|_| crate::args::valid_sid(sid)) {
        let _ = write_excl(&util::join(&[w, b"/.orphans/", sid]), b"", 0o600);
    }
}

/// postcompact::_go_on: the continue the session's record of automatic work holds for this compaction is
/// due now, with what the summary leaves to it.
fn go_on(rc: &RunCtx, nonce: &str, text: &PStr, nonok: bool, driver: bool) {
    let (Some(watch), Some(sid)) = (rc.watch(), rc.sid()) else {
        return;
    };
    let raw = fs::read_file(&autorec::path(watch, sid), None).unwrap_or_default();
    let id = format!("c-{nonce}");
    if crate::watch::io::find(&raw, format!("\"{id}\"").as_bytes()).is_none() {
        return;
    }
    let left = lane_left(text, nonok, driver);
    let on = |b: bool| number(usize::from(b));
    let o = jsonc::map(vec![
        ("load", jsonc::s("hook")),
        ("pid", jsonc::s("")),
        ("start", jsonc::s("")),
        ("born", number(0)),
        (
            "now",
            Val::Num(Num::Iv((timefmt::now() * 1000.0).trunc() as i64)),
        ),
        ("max", number(0)),
        ("rnd", jsonc::s("")),
        ("id", jsonc::s(&id)),
        ("finished", on(left.finished)),
        ("free", on(left.free)),
        ("user", on(left.user)),
    ]);
    let _ = autorec::run(watch, sid, "compacted", &o);
}

/// `/^Active driver: /m` in the checkpoint's measured block.
fn has_driver(cp: Option<&Val>) -> bool {
    let block = cp.and_then(|c| text_at(c, "measured_block"));
    block.is_some_and(|b| {
        b.b.split(|c| *c == b'\n')
            .any(|l| l.starts_with(b"Active driver: "))
    })
}

fn opt(v: Option<&str>) -> Val {
    jsonc::opt_str(v)
}

/// The queue's lane for a main summary whose checkpoint has none.
fn asked_lane(rc: &mut RunCtx, sid: &[u8]) -> Val {
    let cmd = util::plain(rc.settings.value("queue_cmd")).filter(|c| !c.b.is_empty());
    let Some(cmd) = cmd else { return Val::Null };
    let why = match queue::lane(rc, sid, &cmd, 3000, false) {
        queue::Lane::Ok(n) => return Val::Str(n.lane),
        queue::Lane::Unknown { silent: true, .. } => return Val::Null,
        queue::Lane::Unknown { why, .. } => why,
        queue::Lane::Timeout => "timeout",
        queue::Lane::Off => "off",
    };
    rc.emit("lane_unknown", vec![("why", jsonc::s(why))]);
    Val::Null
}

/// postcompact::run. None: no watch folder.
pub fn run(rc: &mut RunCtx, p: &Val) -> Result<Option<Ran>, Died> {
    let (Some(sid_dir), Some(watch)) = (rc.sid_dir(), rc.watch().map(<[u8]>::to_vec)) else {
        return Ok(None);
    };
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let given = |k: &str| p.get(k).cloned().unwrap_or(Val::Null);
    let text = util::plain_at(p, "compact_summary").unwrap_or_else(|| PStr::ascii(""));
    let transcript = util::plain_at(p, "transcript_path");
    let tp = transcript.as_ref().map(|t| t.b.as_slice());
    let cwd = util::plain_at(p, "cwd");
    let now = timefmt::now();
    let g = Grammar::of(rc)?;
    let mut s = detect::scan(&g, &text, true)?;
    let mut mn = s.nonce.clone();
    let rec = mn.as_ref().and_then(|n| {
        let rec = dispatch::read(Some(&watch), &sid, Some(n.as_bytes()))?;
        let epoch = util::epoch_of(rec.get("ts"));
        Some(Rec { rec, epoch })
    });
    let mut rec = rec;
    let all = dispatch::all(&watch, &sid);
    let seen = resolved(rc, &sid_dir);
    let closed = mod_closed(rc);
    let open = |r: &Dated| {
        let n = nonce_of(&r.rec);
        !seen.done.contains(&n) && !closed.contains(&n)
    };
    let who = super::hook::actor::who(p);
    let find = |l: &[Dated], native: bool| {
        let done = |n: &[u8]| seen.done.contains(n);
        let o = open_record(l, who.as_ref(), done, |n| closed.contains(n), native);
        (o.rec.map(Rec::from), o.sure, o.main.map(Rec::from))
    };

    // A compaction that kept Claude Code's own form is known by its record, never by a marker its summary
    // may repeat: the actor's open record, else the session's newest or, with none of this compaction, this
    // helper's setting. `unsure`: that record is only the likeliest: it proves no scope.
    let nset = native_form(&rc.settings);
    let (mut unsure, mut nmain, mut nrec) = (false, None, None);
    if nset || all.iter().any(|r| is_native(Some(&r.rec))) {
        let (r, sure, main) = find(&all, true);
        nrec = r;
        if nrec.is_some() && !sure {
            (unsure, nmain) = (true, main);
        }
        let near = all
            .iter()
            .any(|r| open(r) && r.epoch >= now - LATE_WINDOW_S);
        let own = rec
            .as_ref()
            .is_some_and(|r| !seen.done.contains(&nonce_of(&r.rec)));
        if nrec.is_some() || is_native(all.last().map(|r| &r.rec)) || (nset && !near && !own) {
            s = detect::scan_native(&g, &text)?;
            mn = None;
            rec = nrec.clone().filter(|_| !unsure);
        }
    }

    // a stale marker counts as none for the name, the dispatch and the proof
    let stale = match mn {
        Some(_) => stale_marker(
            rc,
            &g,
            &s,
            rec.is_some(),
            &seen,
            cwd.as_ref().map(|c| c.b.as_slice()),
        )?,
        None => false,
    };
    let emn = match &nrec {
        _ if stale || unsure => None,
        Some(n) => Some(n.nonce()),
        None => mn.clone(),
    };
    let erec = rec.clone().filter(|_| !stale);

    // a summary of the plugin's own form without a marker of its own is known by its record too
    let mut orec = None;
    if !s.native && emn.is_none() {
        let near = |r: &&Dated| !is_precompute(&r.rec) && r.epoch >= now - LATE_WINDOW_S;
        let near: Vec<Dated> = all.iter().filter(near).cloned().collect();
        let (r, sure, main) = find(&near, false);
        orec = r;
        if orec.is_some() && !sure {
            (unsure, nmain) = (true, main);
        }
    }
    let id6 = id6(emn.as_deref(), &s.sha256);

    // 1. the stash: the text when it is ours, else a stub, so no other text is ever on disk here; the
    // orphan index's marker first
    mark(rc, &sid);
    let own_text = !stale && ours(rc, &sid, &s, emn.as_deref());
    let pending = |end: &str| util::join(&[&sid_dir, b"/pending/", id6.as_bytes(), end.as_bytes()]);
    let stash = pending(".post.md");
    let body = if own_text { text.b.clone() } else { stub(&s) };
    let _ = write_excl(&stash, &body, 0o600);

    // 2. the dispatch; a join by time names the seat, channel and trigger, never the scope
    let by_time = |r: &&Dated| {
        !is_precompute(&r.rec) && open(r) && r.epoch >= now - 120.0 && r.epoch <= now + 5.0
    };
    let tjoin = all.iter().rev().find(by_time).map(Rec::from);
    let tjoin = tjoin.filter(|_| !s.native && !unsure);
    let likely = orec.clone().filter(|_| unsure);
    let drec = (erec.clone())
        .or_else(|| tjoin.clone())
        .or_else(|| nrec.clone())
        .or(likely);
    if let Some(d) = &drec {
        rc.note_dispatch(Some(&d.rec));
    }
    let join = match () {
        _ if unsure => Some("newest"),
        _ if nrec.is_some() => Some("record"),
        _ if erec.is_some() => Some("nonce"),
        _ if tjoin.is_some() => Some("time"),
        _ => None,
    };

    // the scope, from the record and the marker: the boundary row is not written yet
    let marker_scope = s.scope.clone().filter(|_| !stale);
    let (scope, agent) = prove(erec.as_ref(), marker_scope.as_deref());
    let agent_val = agent.clone().map_or(Val::Null, Val::Str);
    let since = drec.as_ref().and_then(|d| d.epoch);
    let agent_id = agent.as_ref().map_or(&b""[..], |a| &a.b);
    let boundary = since.and_then(|t| own_boundary(scope, agent_id, tp, &sid, t));
    let precompute = |r: &Option<Rec>| r.as_ref().is_some_and(|r| is_precompute(&r.rec));
    let precomputed = boundary.as_ref().is_some_and(|b| b.precomputed) || precompute(&drec);
    let tokens = boundary.as_ref().map(|b| (b.pre.clone(), b.post.clone()));

    // the defer rule: the open mod record of the summary's actor still gets its after-step
    let by_mod = |r: &Option<Rec>| r.as_ref().is_some_and(|r| is_mod(Some(&r.rec)));
    let deferred = if s.native {
        nrec.clone().filter(|_| by_mod(&nrec) && !precompute(&nrec))
    } else {
        orec.clone().filter(|_| emn.is_none() && by_mod(&orec))
    };
    // nothing proves the scope: no save and no sweep now; reconcile proves it at the next Stop
    let scope_deferred = deferred.is_none() && scope == "unknown";
    let nonce_at = |r: &Option<Rec>| r.as_ref().map_or(Val::Null, |r| r.at("nonce"));
    let mut meta = vec![
        ("id6", jsonc::s(&id6)),
        ("nonce", opt(emn.as_deref())),
        ("scope", jsonc::s(scope)),
        ("agent", agent_val.clone()),
        ("trigger", given("trigger")),
        ("cwd", given("cwd")),
        ("transcript", given("transcript_path")),
        (
            "tokens",
            tokens
                .clone()
                .map_or(Val::Null, |(a, b)| Val::Arr(vec![a, b])),
        ),
        ("precomputed", Val::Bool(precomputed)),
        ("ts", jsonc::s(&timefmt::iso(now, true))),
        ("dispatch", nonce_at(&drec)),
        ("deferred", nonce_at(&deferred)),
        ("scope_deferred", Val::Bool(scope_deferred)),
        ("stale", Val::Bool(stale)),
        ("marker", opt(mn.as_deref())),
        ("join", opt(join)),
    ];
    if s.native {
        meta.push(("native", Val::Bool(true)));
    }
    if unsure {
        meta.push(("unsure", Val::Bool(true)));
        meta.push(("main_nonce", nonce_at(&nmain)));
    }
    let mut line = jsonc::encode_bytes(&jsonc::obj(meta));
    line.push(b'\n');
    let _ = write_excl(&pending(".post.json"), &line, 0o600);

    let facts = Facts {
        precomputed,
        scope: Some(scope.to_string()),
        dispatch_nonce: None,
        marker_has_record: mn.as_ref().map(|_| rec.is_some()),
        marker_earlier: stale,
    };
    let verdict = detect::verdict(&g, &mut s, &facts)?;
    let (seat, escalation) = seat_state(rc, drec.as_ref().map(|d| &d.rec), tp);
    let channel = match &drec {
        Some(d) => d.at("channel"),
        None => jsonc::s("none"),
    };
    let trigger = trigger(drec.as_ref().map(|d| &d.rec), p.get("trigger"));
    let checkpoint = drec.as_ref().and_then(|d| {
        let file = util::join(&[&sid_dir, b"/checkpoint/", d.nonce().as_bytes(), b".json"]);
        let j = jsonc::decode(&fs::read_file(&file, None)?).ok()?;
        util::is_hash(&j).then_some(j)
    });
    let cp = checkpoint.as_ref();

    // deferred to the mod's after-step: the row carries that dispatch's actor and nonce
    let mut actor = match (scope, agent.clone()) {
        ("main", _) => PStr::ascii("main"),
        ("sub", a) => a.unwrap_or_else(|| PStr::ascii("sub-unknown")),
        _ => PStr::ascii("unattributed"),
    };
    let mut drec = drec;
    if let Some(d) = &deferred {
        let own = text_at(&d.rec, "agent_id");
        actor = own.unwrap_or_else(|| PStr::ascii("main"));
        drec = deferred.clone();
    }
    let main = util::is(&actor, "main");
    // a record that is only the likeliest says nothing of the main compaction: it may still run. Told before
    // the save, where Perl does it last: a hook that is ended in the save or the sweep has told it
    let own = drec.as_ref().filter(|d| has_nonce(&d.rec)).map(Rec::nonce);
    if let Some(n) = emn.clone().or(own).filter(|_| main && !unsure) {
        let ok = matches!(verdict.as_str(), "ok" | "ok-trailer" | "ok-unclosed");
        go_on(rc, &n, &text, !ok, has_driver(cp));
    }

    let why = |other: &str| jsonc::s(if unsure { "actor" } else { other });
    let (mut saved, mut swept) = (None, None);
    if deferred.is_some() {
        let row = vec![
            ("nonce", nonce_at(&deferred)),
            ("id6", jsonc::s(&id6)),
            ("why", why("mod")),
        ];
        rc.emit("copy_deferred", row);
        let row = vec![
            ("nonce", Val::Null),
            ("verdict", jsonc::s(&verdict)),
            ("verdict_source", jsonc::s(WRITER)),
            ("marker_line", s.marker_line.clone()),
            ("sentinel_from_end", s.sentinel_from_end.clone()),
        ];
        rc.emit("verdict", row);
    } else if scope_deferred {
        let nonce = match &drec {
            Some(d) => d.at("nonce"),
            None => opt(emn.as_deref()),
        };
        let row = vec![
            ("nonce", nonce),
            ("id6", jsonc::s(&id6)),
            ("why", why("scope")),
        ];
        rc.emit("copy_deferred", row);
    } else {
        let lane = cp.and_then(|c| c.get("lane")).filter(|l| **l != Val::Null);
        let lane = match lane {
            Some(l) => l.clone(),
            None if scope == "main" => asked_lane(rc, &sid),
            None => Val::Null,
        };
        let evidence = match cp.and_then(|c| c.get("evidence_map")) {
            Some(Val::Arr(l)) => jsonc::map(vec![
                ("source", jsonc::s("checkpoint")),
                ("rows", number(l.len())),
            ]),
            _ => Val::Null,
        };
        let ask = Save {
            nonce: emn.clone(),
            agent: agent.clone(),
            tokens: tokens.clone().unwrap_or((Val::Null, Val::Null)),
            cwd: cwd.clone(),
            transcript: transcript.clone(),
            trigger: trigger.clone(),
            dispatch: erec.as_ref().map(|r| r.rec.clone()),
            seat_state: jsonc::s(seat),
            channel: channel.clone(),
            verdict: Some(verdict.clone()),
            facts: Facts {
                precomputed,
                ..Facts::default()
            },
            queue_lane: lane,
            evidence,
            content_name: stale,
            // as a late save in reconcile, which then takes it
            after_ms: if scope == "main" { SWEEP_MIN_MS } else { 0 },
            ..Save::new(&sid, WRITER, scope)
        };
        let save = copies_save::save(rc, &g, &mut s, &ask).map_err(|e| match e {
            Stop::Die(t) => Died(t.b),
            Stop::Perl => text_err("spec: a pattern of Perl's"),
        })?;
        if save.result == copies_save::WAITS {
            let row = vec![
                ("nonce", opt(emn.as_deref())),
                ("id6", jsonc::s(&id6)),
                ("why", jsonc::s("time")),
            ];
            rc.emit("copy_deferred", row);
        }
        let held = Held::from(&save);
        copies_save::drop_stash(rc, &g, &stash, &save.result, &held)?;
        if save.result == "mismatch" {
            copies_save::settle_mismatch(rc, &g, &stash, &held, Some(&s))?;
        }
        // main-proven: sweep whatever the save's outcome, but for one that waits: its save sweeps
        if scope == "main" && save.result != copies_save::WAITS {
            let name = save
                .path
                .as_ref()
                .map_or(Vec::new(), |p| fs::basename(&p.b));
            let mut stem = name.strip_suffix(b".md").unwrap_or(&name).to_vec();
            if stem.is_empty() {
                let at = timefmt::file_stamp(now);
                let sid8 = &sid[..sid.len().min(8)];
                stem = util::join(&[at.as_bytes(), b"_", sid8, b"-", id6.as_bytes()]);
            }
            let ask = sweep::Ask {
                id6: id6.as_bytes(),
                nonce: emn.as_deref().map(str::as_bytes),
                stem: util::text(&stem),
                transcript: tp,
                budget_ms: Some(8000),
                bucket: save.bucket.as_ref().map(|b| &b.path),
            };
            swept = Some(sweep::run(rc, &ask).totals);
        }
        saved = Some(save).filter(|s| s.result != copies_save::WAITS);
    }

    if !scope_deferred {
        let kind = match () {
            _ if main => "main",
            _ if util::is(&actor, "unattributed") => "unknown",
            _ => "sub",
        };
        let word = util::scalar(&channel).map_or(Vec::new(), |c| c.b);
        let dn = drec.as_ref().filter(|d| has_nonce(&d.rec)).map(Rec::nonce);
        let dn_bytes = dn.as_deref().map(str::as_bytes);
        let resume = rollup::resume_state(&sid_dir, dn_bytes, kind, &word);
        let of = |k: &str| drec.as_ref().map_or(Val::Null, |d| d.at(k));
        let tagged = |t: &Val| util::scalar(t).is_some_and(|t| util::is(&t, "measured"));
        let measured = matches!(of("tags"), Val::Arr(l) if l.iter().any(tagged));
        let evidence = swept.map_or(Val::Null, |t| {
            jsonc::map(vec![
                ("copied", number(t.copied)),
                ("dup", number(t.dup)),
                ("ref_only", number(t.ref_only)),
                ("redacted", number(t.redacted)),
                ("withheld", number(t.withheld)),
            ])
        });
        let of_row = |f: fn(&super::transcript_rows::Boundary) -> &Val| {
            boundary.as_ref().map_or(Val::Null, |b| f(b).clone())
        };
        let lag = boundary.as_ref().filter(|_| deferred.is_none()).map(|b| {
            let half = if b.epoch >= now { 0.5 } else { -0.5 };
            Val::Num(Num::Iv(((b.epoch - now) * 1000.0 + half).trunc() as i64))
        });
        let seq = saved.as_ref().and_then(|s| s.seq);
        let fields = vec![
            ("session_id", Val::Str(PStr::bytes(&sid))),
            ("actor", Val::Str(actor)),
            ("compaction_seq", seq.map_or(Val::Null, number)),
            (
                "nonce",
                match &drec {
                    Some(d) => d.at("nonce"),
                    None => opt(emn.as_deref()),
                },
            ),
            ("id6", jsonc::s(&id6)),
            ("join", opt(join)),
            ("trigger", trigger.clone()),
            ("midturn", of("midturn")),
            // until reconcile reads the native idle row after the boundary
            ("idle", jsonc::s("unknown")),
            ("idle_gap_s", of("idle_gap_s")),
            ("channel", channel),
            ("seat_state", jsonc::s(seat)),
            ("verdict", jsonc::s(&verdict)),
            ("verdict_source", jsonc::s(WRITER)),
            ("marker_line", s.marker_line.clone()),
            ("sentinel_from_end", s.sentinel_from_end.clone()),
            ("sentinel_place", opt(s.sentinel_place.as_deref())),
            (
                "fabricated_check_tokens",
                if measured {
                    number(0)
                } else {
                    detect::check_tokens(&s)
                },
            ),
            ("instructions_bytes", of("instructions_bytes")),
            ("summary_chars", number(s.chars)),
            ("shape_class", jsonc::s(&detect::shape_class(&s))),
            ("pre_tokens", of_row(|b| &b.pre)),
            ("post_tokens", of_row(|b| &b.post)),
            ("duration_ms", of_row(|b| &b.duration_ms)),
            ("precomputed", Val::Bool(precomputed)),
            ("copy", opt(saved.as_ref().map(|s| s.result.as_str()))),
            (
                "copy_path",
                saved
                    .as_ref()
                    .and_then(|s| s.rel.clone())
                    .map_or(Val::Null, Val::Str),
            ),
            ("resume", resume),
            (
                "checkpoint_ms",
                cp.and_then(|c| c.get("checkpoint_ms"))
                    .cloned()
                    .unwrap_or(Val::Null),
            ),
            ("evidence", evidence),
            (
                "proof",
                jsonc::s(if deferred.is_some() { "none" } else { "P1" }),
            ),
            ("proof_lag_ms", lag.unwrap_or(Val::Null)),
            ("acuity", jsonc::s(&detect::acuity(&g, &s)?)),
            (
                "acuity_floor",
                jsonc::s(&rollup::acuity_floor(&sid_dir, dn_bytes)),
            ),
        ];
        rollup::write(rc, Val::Null, fields);
    }
    if verdict == "scope-leak" {
        let row = vec![
            ("nonce", opt(mn.as_deref())),
            ("scope", jsonc::s(scope)),
            ("marker_scope", opt(s.scope.as_deref())),
        ];
        rc.emit("scope_leak", row);
    }
    if seat == "none" && scope != "sub" {
        rc.emit(
            "layers_missing",
            vec![("id6", jsonc::s(&id6)), ("trigger", trigger)],
        );
    }
    if let Some(e) = escalation.filter(|e| rc.once(e)) {
        let mut row = vec![("nonce", nonce_at(&drec))];
        if e == "bypass_suspected" {
            let causes = ["seat", "rollout-switch", "unload"].map(jsonc::s);
            row.push(("causes", Val::Arr(causes.into())));
        }
        rc.emit(e, row);
    }
    Ok(Some(Ran {
        scan: s,
        verdict,
        rec_nonce: nrec.map(|r| r.nonce()),
    }))
}
