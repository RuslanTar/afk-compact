//! reconcile: the reconciler of one session (plugin/helper/lib/reconcile.pm, whose header gives the rules
//! and the reasons). What it keeps between runs is in reconcile_state.rs.
//!
//! A pool item and a boundary row point at each other in Perl; here an item holds the row's place in the
//! state's list. A text that ends the run in Perl (a spec that does not read) ends it here with an `Err`:
//! the counts so far stand and the state is not saved, as there.

use super::copies_save::{self as copies, Held, Save, Saved, Settled};
use super::detect::{self, Facts, Grammar, Scan};
use super::dispatch::{self, Dated};
use super::orphans::{id6_of, mod_nonce};
use super::rc::{Emit, RunCtx};
use super::reconcile_state::{
    self as state, State, Summary, epoch, first, has, is, key, number, on, one, same,
};
use super::rollup;
use super::sweep;
use super::transcript_rows::IdlePrefixes;
use super::transcript_tail::subagent_files;
use super::{postcompact, resume_waits, scope as counts, sessions, util};
use crate::args::Stop;
use crate::jsonc::{self, Num, PStr, Val};
use crate::lock::{LockErr, Owner};
use crate::plat::fs::{self, Died};
use crate::timefmt;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

/// reconcile.pm's times, in seconds; their reasons are there.
const SETTLE_S: f64 = 10.0;
const MAIN_WINDOW_S: f64 = 600.0;
const SUB_WINDOW_S: f64 = 120.0;
const TOL_S: f64 = 2.0;
const BESIDE_S: f64 = 5.0;
const CB_BEFORE_S: f64 = 10.0;
const CB_AFTER_S: f64 = 30.0;
/// The least of the budget a main save and its sweep start with, in ms.
pub const SWEEP_MIN_MS: i64 = 500;

/// What a run is asked.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The main transcript's path, or null.
    pub transcript: Val,
    pub cwd: Val,
    pub budget_ms: i64,
    /// Final mode: the session ended, nothing waits for a later row.
    pub last: bool,
    /// The order canary looks at rows from here on.
    pub cutoff: Option<f64>,
}

/// What a run did.
#[derive(Clone, Debug, Default)]
pub struct Counts {
    pub late: usize,
    pub unresolved: usize,
    pub precompute_not_reused: usize,
    pub order_anomaly: usize,
    pub undelivered: usize,
    pub saved: usize,
    pub kept: usize,
    pub dropped: usize,
    pub attributed: usize,
    pub waited: usize,
    /// The stashes left for a later run: `n:<nonce>` or `i:<id6>` => the file in pending/.
    pub waits: BTreeMap<Vec<u8>, Vec<u8>>,
    /// The lock was not taken: nothing ran.
    pub busy: bool,
    /// The lock's record could not be written (`busy` too).
    pub lock_error: Option<Died>,
}

impl Counts {
    /// reconcile::line.
    pub fn line(&self) -> String {
        format!(
            "reconciled late={} unresolved={} precompute_not_reused={} order_anomaly={} undelivered={}",
            self.late,
            self.unresolved,
            self.precompute_not_reused,
            self.order_anomaly,
            self.undelivered
        )
    }

    /// reconcile::_settle: a save that returned EXISTS sha-differs settles its stash once.
    fn settle(
        &mut self,
        rc: &mut RunCtx,
        g: &Grammar,
        path: &[u8],
        save: &Held,
        s: &Scan,
    ) -> Result<(), Stop> {
        match copies::settle_mismatch(rc, g, path, save, Some(s))? {
            Some(Settled::Kept) => self.kept += 1,
            Some(Settled::Dropped) => self.dropped += 1,
            None => {}
        }
        Ok(())
    }
}

/// reconcile::run: one reconciler a session at a time; the lock is waited for 300 ms.
pub fn run(rc: &mut RunCtx, ask: &Ask) -> Counts {
    run_sweeping(rc, ask, SWEEP_MIN_MS)
}

/// `run` with another least time for a sweep (`__test reconcile_run`).
pub fn run_sweeping(rc: &mut RunCtx, ask: &Ask, sweep_min_ms: i64) -> Counts {
    let mut n = Counts::default();
    let Some(sd) = rc.sid_dir() else { return n };
    let owner = Owner {
        sid: rc.sid().unwrap_or(b"").to_vec(),
        actor: b"reconcile".to_vec(),
    };
    let lock = util::join(&[&sd, b"/reconcile.lock"]);
    let got = rc.with_lock(&lock, &owner, 300, |rc| {
        let _ = run_in(rc, ask, &mut n, &sd, sweep_min_ms);
    });
    match got {
        Err(LockErr::Timeout) => n.busy = true,
        Err(LockErr::Write(e)) => {
            n.busy = true;
            n.lock_error = Some(e);
        }
        Ok(()) | Err(LockErr::Open(_)) => {}
    }
    n
}

/// reconcile::run_locked: the same for a caller that holds the session's reconcile.lock.
pub fn run_locked(rc: &mut RunCtx, ask: &Ask) -> Counts {
    let mut n = Counts::default();
    if let Some(sd) = rc.sid_dir() {
        let _ = run_in(rc, ask, &mut n, &sd, SWEEP_MIN_MS);
    }
    n
}

/// reconcile::cutoff: this session's first record.
pub fn cutoff(rc: &RunCtx) -> Option<f64> {
    let d = rc.sid_dir()?;
    let (classic, own) = (rc.stream_path(b"classic"), rc.stream_path(b"mod"));
    sessions::first_row(Some(&d), &[classic.as_deref(), own.as_deref()])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Main,
    Sub,
    Unknown,
    /// A word that is none of these (a damaged meta): neither main nor a subagent, and nothing proves it.
    Other,
}

impl Scope {
    /// A meta's word.
    fn of(v: Option<&Val>) -> Scope {
        match str_of(v) {
            Some(p) if util::is(&p, "main") => Scope::Main,
            Some(p) if util::is(&p, "sub") => Scope::Sub,
            Some(p) if !util::is(&p, "unknown") => Scope::Other,
            _ => Scope::Unknown,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Scope::Main => "main",
            Scope::Sub => "sub",
            Scope::Unknown => "unknown",
            Scope::Other => "other",
        }
    }

    /// The actor a row names.
    fn actor(self, agent: Option<&PStr>) -> PStr {
        match self {
            Scope::Main => PStr::ascii("main"),
            Scope::Sub => agent.cloned().unwrap_or_else(|| PStr::ascii("sub-unknown")),
            Scope::Unknown | Scope::Other => PStr::ascii("unattributed"),
        }
    }
}

/// A PostCompact that is not done yet: its meta in pending/, or a subagent copy with no agent.
#[derive(Clone, Debug)]
struct Item {
    id6: Vec<u8>,
    e: f64,
    scope: Scope,
    deferred: bool,
    stale: bool,
    /// The meta, `nonce`, `dispatch` and `join` as this run decided them.
    m: Val,
    /// Its boundary row's place in `bounds`, in `sbounds`.
    mb: Option<usize>,
    sb: Option<usize>,
    /// What the boundary rows prove.
    p3: Option<Scope>,
}

impl Item {
    /// reconcile::_fill_cand.
    fn fill_cand(&self) -> bool {
        !has(&self.m, "agent") && (self.scope == Scope::Sub || self.p3 == Some(Scope::Sub))
    }
}

/// `$v->{key}` when it is defined.
fn at<'a>(v: &'a Val, k: &str) -> Option<&'a Val> {
    v.get(k).filter(|v| **v != Val::Null)
}

fn val(v: &Val, k: &str) -> Val {
    at(v, k).cloned().unwrap_or(Val::Null)
}

/// `"$v"` when `$v` is defined.
fn str_of(v: Option<&Val>) -> Option<PStr> {
    v.and_then(state::text_of)
}

fn opt(p: Option<&PStr>) -> Val {
    p.map_or(Val::Null, |p| Val::Str(p.clone()))
}

fn bytes(b: &[u8]) -> Val {
    Val::Str(PStr::bytes(b))
}

/// A nonce as the copies' functions take it; one that is no nonce stays one that is none.
fn word_of(p: &PStr) -> String {
    String::from_utf8_lossy(&p.b).into_owned()
}

fn nkey(nonce: &PStr) -> Vec<u8> {
    util::join(&[b"n:", &nonce.key_form()])
}

fn ikey(id6: &[u8]) -> Vec<u8> {
    util::join(&[b"i:", id6])
}

/// A save that waits for the next run: its stash under each of its keys.
fn wait(n: &mut Counts, f: &[u8], keys: Vec<Vec<u8>>) {
    n.waited += 1;
    for k in keys.into_iter().filter(|k| is_wait_key(k)) {
        n.waits.insert(k, f.to_vec());
    }
}

/// The keys of a stash: its id6, and the nonces its meta names.
fn wait_keys(id6: &[u8], m: &Val, names: &[&str]) -> Vec<Vec<u8>> {
    let named = names.iter().filter_map(|k| util::plain_at(m, k));
    let id6 = std::iter::once(ikey(id6));
    id6.chain(named.map(|p| nkey(&p))).collect()
}

/// `/\A[ni]:[0-9a-z-]+\z/`.
fn is_wait_key(k: &[u8]) -> bool {
    let word = |c: &u8| c.is_ascii_digit() || c.is_ascii_lowercase() || *c == b'-';
    (k.starts_with(b"n:") || k.starts_with(b"i:")) && k.len() > 2 && k[2..].iter().all(word)
}

/// A place in a list of rows by time (`sort { $a->{e} <=> $b->{e} }`).
fn by_e(rows: &[Val], mut places: Vec<usize>) -> Vec<usize> {
    places.sort_by(|a, b| number(&rows[*a], "e").total_cmp(&number(&rows[*b], "e")));
    places
}

/// A stash's text.
type Text = Vec<u8>;

struct Run<'a> {
    ask: &'a Ask,
    sid: Vec<u8>,
    sd: Vec<u8>,
    deadline: i64,
    sweep_min_ms: i64,
    now: f64,
    st: State,
    disp: Vec<Dated>,
    grammar: Option<Rc<Grammar>>,
    pool: Vec<Item>,
    /// The transcripts were read to their ends.
    main_end: bool,
    subs_end: bool,
}

/// How a deferred stash is saved.
struct Decided {
    scope: Scope,
    agent: Option<PStr>,
    proof: &'static str,
}

/// STORE_TEST_READ_MAX stands for the read limit in test mode.
fn read_max() -> u64 {
    let seam = crate::seams::get("STORE_TEST_READ_MAX").and_then(|v| v.into_string().ok());
    let seam = seam.filter(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()));
    seam.and_then(|v| v.parse().ok()).unwrap_or(state::READ_MAX)
}

fn run_in(
    rc: &mut RunCtx,
    ask: &Ask,
    n: &mut Counts,
    sd: &[u8],
    sweep_min_ms: i64,
) -> Result<(), Stop> {
    let deadline = timefmt::clock_ms() + ask.budget_ms;
    let mut run = Run {
        ask,
        sid: rc.sid().unwrap_or(b"").to_vec(),
        sd: sd.to_vec(),
        deadline,
        sweep_min_ms,
        now: timefmt::now(),
        st: State::load(sd),
        disp: Vec::new(),
        grammar: None,
        pool: Vec::new(),
        main_end: true,
        subs_end: true,
    };
    run.all(rc, n)
}

impl Run<'_> {
    fn left(&self) -> i64 {
        (self.deadline - timefmt::clock_ms()).max(0)
    }

    fn late(&self) -> bool {
        self.left() == 0
    }

    fn grammar(&mut self, rc: &RunCtx) -> Result<Rc<Grammar>, String> {
        if self.grammar.is_none() {
            self.grammar = Some(Rc::new(Grammar::of(rc)?));
        }
        Ok(self.grammar.clone().expect("set above"))
    }

    fn pending(&self, f: &[u8]) -> Vec<u8> {
        util::join(&[&self.sd, b"/pending/", f])
    }

    /// The record of a nonce.
    fn record(&self, nonce: Option<&PStr>) -> Option<&Val> {
        let nonce = nonce?;
        let own = |d: &&Dated| str_of(d.rec.get("nonce")).is_some_and(|n| same(&n, nonce));
        self.disp.iter().rev().find(own).map(|d| &d.rec)
    }

    /// Whether a run may decide without a boundary row that could still come.
    fn settled(&self, e: f64) -> bool {
        self.main_end && self.subs_end && (self.ask.last || self.now - e >= SETTLE_S)
    }

    fn copied(&self, nonce: Option<&PStr>) -> Option<&Val> {
        self.st.copied.get(&nkey(nonce?))
    }

    /// A main save waits for the next run when its sweep would not have the time: the stash is named in
    /// `waits`.
    fn sweep_waits(
        &self,
        rc: &RunCtx,
        n: &mut Counts,
        scope: Scope,
        f: &[u8],
        keys: Vec<Vec<u8>>,
    ) -> bool {
        if scope != Scope::Main
            || self.left() >= self.sweep_min_ms
            || !util::truthy(Some(rc.settings.value("auto_evidence")))
        {
            return false;
        }
        wait(n, f, keys);
        true
    }

    fn all(&mut self, rc: &mut RunCtx, n: &mut Counts) -> Result<(), Stop> {
        self.read(rc)?;
        let root_ok = rc.root_ok("handoff_root");
        self.pool = self.read_pool();
        let subc = self.unnamed_copies();
        let open = |it: &Item| {
            (it.sb.is_none() && it.scope != Scope::Main)
                || (it.fill_cand() && !on(&self.st.fill, &it.id6))
        };
        if !subc.is_empty() || self.pool.iter().any(open) {
            self.read_subagents(rc)?;
        }
        self.match_rows()?;
        // the items the boundary rows proved, as they are now
        let p3: BTreeMap<Vec<u8>, Item> = self
            .pool
            .iter()
            .filter(|it| it.p3.is_some())
            .map(|it| (it.id6.clone(), it.clone()))
            .collect();
        for i in 0..self.pool.len() {
            if !self.pool[i].deferred {
                continue;
            }
            if self.late() {
                break;
            }
            if root_ok {
                self.deferred(rc, n, i)?;
            }
        }
        if root_ok {
            self.stashes(rc, n, &p3)?;
            self.sweep_left(rc);
        }
        self.boundary_rows(rc)?;
        if root_ok && !self.late() {
            self.fill(rc, n, subc)?;
        }
        self.close_items();
        if !self.late() {
            self.unresolved(rc, n)?;
        }
        if let Some(cutoff) = self.ask.cutoff.filter(|_| !self.late()) {
            self.order(rc, n, cutoff)?;
        }
        self.undelivered(rc, n)?;
        let acc = self.st.bounds.iter().filter(|b| has(b, "by")).count();
        if acc as f64 != counts::stored_count(&self.sd) {
            let owner = Owner {
                sid: self.sid.clone(),
                actor: b"main".to_vec(),
            };
            counts::set_count(rc, &self.sd, acc, &owner);
        }
        let swept = self.st.unswept.is_empty();
        std::mem::take(&mut self.st).save(&self.sd);
        // the marker brings an ended session back here, for its stashes and for its sweeps
        if swept {
            super::orphans::unmark(rc, &self.sid, &self.sd);
        }
        Ok(())
    }

    /// What is new since the last run, and the dispatch records.
    fn read(&mut self, rc: &RunCtx) -> Result<(), Stop> {
        let max = read_max();
        self.st
            .ingest_classic(rc.stream_path(b"classic").as_deref(), max);
        self.st
            .ingest_rolls(&util::join(&[&self.sd, b"/compactions.jsonl"]), max);
        if let Some(tp) = util::plain(&self.ask.transcript).filter(|t| !t.b.is_empty()) {
            state::rows(&self.st.bounds)?;
            let known = str_of(self.st.main.0.get("path"))
                .is_some_and(|p| same(&p, &tp) || state::same_windows_path(&p.b, &tp.b));
            if !known {
                self.st.main.0 = jsonc::map(vec![("path", self.ask.transcript.clone())]);
            }
            self.main_end = state::ingest_bounds(
                &mut self.st.main.0,
                &tp.b,
                max,
                &mut self.st.bounds,
                None,
                &mut || IdlePrefixes::load(&rc.ctx),
                &mut |_| unreachable!("a main transcript"),
            );
        }
        self.disp = rc
            .watch()
            .map_or(Vec::new(), |w| dispatch::all(w, &self.sid));
        Ok(())
    }

    fn read_subagents(&mut self, rc: &RunCtx) -> Result<(), Stop> {
        let max = read_max();
        let tp = util::plain(&self.ask.transcript).map(|t| t.b);
        for f in subagent_files(tp.as_deref(), Some(&self.sid)) {
            let g = self.grammar(rc);
            let mut failed = None;
            let agent = PStr::bytes(&f.agent_id);
            let mut entry = std::mem::replace(self.st.sub_at(&f.path)?, Val::Null);
            let to_end = state::ingest_bounds(
                &mut entry,
                &f.path,
                max,
                &mut self.st.sbounds,
                Some(&agent),
                &mut || unreachable!("a subagent's transcript"),
                &mut |text| match g
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|g| detect::scan(g, text, false))
                {
                    Ok(s) => Summary {
                        nonce: s.nonce.as_deref().map_or(Val::Null, jsonc::s),
                        sha256: s.sha256,
                    },
                    Err(e) => {
                        failed = Some(e);
                        Summary {
                            nonce: Val::Null,
                            sha256: String::new(),
                        }
                    }
                },
            );
            *self.st.sub_at(&f.path)? = entry;
            if let Some(e) = failed {
                return Err(e.into());
            }
            self.subs_end &= to_end;
        }
        Ok(())
    }

    /// reconcile::_pool: the metas of the PostCompacts not done, the oldest first.
    fn read_pool(&self) -> Vec<Item> {
        let mut pool = Vec::new();
        for f in util::list_dir(&util::join(&[&self.sd, b"/pending"])) {
            let Some(id6) = id6_of(&f, b".post.json").filter(|i| !on(&self.st.done, i)) else {
                continue;
            };
            let Some(m) = self.object(&f) else { continue };
            let Some(e) = util::epoch_of(m.get("ts")) else {
                continue;
            };
            pool.push(Item {
                id6: id6.to_vec(),
                e,
                scope: Scope::of(m.get("scope")),
                deferred: util::truthy(m.get("scope_deferred")),
                stale: util::truthy(m.get("stale")),
                m,
                mb: None,
                sb: None,
                p3: None,
            });
        }
        pool.sort_by(|a, b| a.e.total_cmp(&b.e).then_with(|| a.id6.cmp(&b.id6)));
        pool
    }

    /// A JSON object in pending/.
    fn object(&self, f: &[u8]) -> Option<Val> {
        let raw = fs::read_file(&self.pending(f), None)?;
        jsonc::decode(&raw).ok().filter(util::is_hash)
    }

    /// The subagent copies with no agent whose PostCompact is not in the pool: kept until decided or
    /// too old.
    fn unnamed_copies(&mut self) -> Vec<Item> {
        let now = self.now;
        let fill = &self.st.fill;
        self.st.subc.retain(|id6, c| {
            !on(fill, id6)
                && util::is_hash(c)
                && has(c, "e")
                && now - number(c, "e") <= MAIN_WINDOW_S
        });
        let pool: HashSet<&[u8]> = self.pool.iter().map(|it| it.id6.as_slice()).collect();
        let new = self
            .st
            .subc
            .iter()
            .filter(|(id6, _)| !pool.contains(id6.as_slice()));
        new.map(|(id6, c)| Item {
            id6: id6.clone(),
            e: number(c, "e"),
            scope: Scope::Sub,
            deferred: false,
            stale: false,
            m: jsonc::map(vec![("nonce", val(c, "nonce"))]),
            mb: None,
            sb: None,
            p3: None,
        })
        .collect()
    }

    /// reconcile::_match: boundary rows to PostCompacts.
    fn match_rows(&mut self) -> Result<(), Stop> {
        state::rows(&self.st.bounds)?;
        state::rows(&self.st.sbounds)?;
        let (pool, st) = (&mut self.pool, &mut self.st);
        let place = |pool: &[Item], b: &Val| {
            let by = key(b, "by")?;
            pool.iter().rposition(|it| it.id6 == by)
        };
        for (i, b) in st.bounds.iter().enumerate() {
            if let Some(p) = place(pool, b) {
                pool[p].mb = Some(i);
            }
        }
        for (i, b) in st.sbounds.iter().enumerate() {
            if let Some(p) = place(pool, b) {
                pool[p].sb = Some(i);
            }
        }
        let free = |rows: &[Val]| {
            let l = (0..rows.len()).filter(|i| !has(&rows[*i], "by")).collect();
            by_e(rows, l)
        };
        for b in free(&st.bounds) {
            let be = number(&st.bounds[b], "e");
            let fits = |it: &Item| {
                it.mb.is_none()
                    && it.sb.is_none()
                    && it.scope != Scope::Sub
                    && it.e <= be
                    && be - it.e <= MAIN_WINDOW_S
            };
            let c: Vec<usize> = (0..pool.len()).filter(|i| fits(&pool[*i])).collect();
            let proven = |i: &&usize| pool[**i].scope == Scope::Main;
            let any = c.iter().any(|i| proven(&i));
            // the newest one; of one time the first
            let mut best: Option<usize> = None;
            for i in c.iter().filter(|i| !any || proven(i)) {
                if best.is_none_or(|b| pool[*i].e > pool[b].e) {
                    best = Some(*i);
                }
            }
            if let Some(i) = best {
                pool[i].mb = Some(b);
                io_set(&mut st.bounds[b], "by", bytes(&pool[i].id6));
            }
        }
        let subs = free(&st.sbounds);
        for pass in [Scope::Sub, Scope::Unknown] {
            for it in pool.iter_mut() {
                if it.mb.is_some() || it.sb.is_some() || it.scope != pass {
                    continue;
                }
                let agent = str_of(it.m.get("agent"));
                let hit = subs.iter().copied().find(|i| {
                    let b = &st.sbounds[*i];
                    let e = number(b, "e");
                    let own = |a: &PStr| {
                        let got = str_of(b.get("a")).unwrap_or_else(|| PStr::ascii(""));
                        same(&got, a)
                    };
                    !has(b, "by")
                        && e >= it.e - TOL_S
                        && e - it.e <= SUB_WINDOW_S
                        && agent.as_ref().is_none_or(own)
                });
                if let Some(i) = hit {
                    it.sb = Some(i);
                    io_set(&mut st.sbounds[i], "by", bytes(&it.id6));
                }
            }
        }
        for it in pool.iter_mut() {
            if it.sb.is_some() {
                it.p3 = Some(Scope::Sub);
            } else if it.mb.is_some() {
                // a subagent's row beside it: both, so neither
                let beside = subs.iter().any(|i| {
                    let b = &st.sbounds[*i];
                    let e = number(b, "e");
                    !has(b, "by") && e >= it.e - TOL_S && e <= it.e + TOL_S + BESIDE_S
                });
                it.p3 = (!beside).then_some(Scope::Main);
            }
        }
        Ok(())
    }

    /// `$scan_of`: a stub's scan, else its text's in the form its meta or its dispatch record names.
    fn scan_of(&mut self, rc: &RunCtx, f: &[u8], text: &[u8]) -> Result<Scan, Stop> {
        if let Some(s) = copies::stub_scan(text) {
            return Ok(s);
        }
        let g = self.grammar(rc)?;
        let native = match mod_nonce(f) {
            Some(n) => dispatch::is_native(self.record(Some(&PStr::bytes(n)))),
            None => {
                let side = util::join(&[f.strip_suffix(b".md").unwrap_or(f), b".json"]);
                let j = self.object(&side);
                util::truthy(j.as_ref().and_then(|j| j.get("native")))
            }
        };
        let text = PStr::bytes(text);
        Ok(if native {
            detect::scan_native(&g, &text)?
        } else {
            detect::scan(&g, &text, false)?
        })
    }

    /// `rc::root() . "/$rel"`.
    fn under_root(rc: &RunCtx, rel: &PStr) -> PStr {
        let root = PStr::bytes(rc.root().unwrap_or(b""));
        util::cat(&[&root, &PStr::ascii("/"), rel])
    }

    /// `$drop_if_saved`: a summary whose scope nothing proved goes when a file of this session is of that
    /// very text, unless both have a nonce and these differ.
    fn drop_if_saved(
        &mut self,
        rc: &mut RunCtx,
        f: &[u8],
        text: &[u8],
        own: Option<&PStr>,
    ) -> Result<bool, Stop> {
        let s = self.scan_of(rc, f, text)?;
        let mut rels: BTreeMap<Vec<u8>, PStr> = BTreeMap::new();
        for rel in self.st.copied.values().filter_map(state::text_of) {
            if !rel.b.is_empty() {
                rels.entry(rel.key_form().into_owned()).or_insert(rel);
            }
        }
        for rel in rels.into_values() {
            let path = Self::under_root(rc, &rel);
            let (sha, fm) = copies::copy_sha(&path.b);
            let other =
                own.is_some_and(|own| str_of(fm.get("nonce")).is_some_and(|n| !same(&n, own)));
            if sha.is_some_and(|sha| util::is(&sha, &s.sha256)) && !other {
                let save = Held {
                    rel: Some(rel),
                    path: Some(path),
                    not_ours: true,
                    ..Held::default()
                };
                let g = self.grammar(rc)?;
                return Ok(copies::drop_stash(
                    rc,
                    &g,
                    &self.pending(f),
                    "exists",
                    &save,
                )?);
            }
        }
        Ok(false)
    }

    /// `$proven_nonce`: the nonce of the record an `unsure` summary belongs to once its boundary row
    /// proved the scope.
    fn proven_nonce(&self, m: &Val, scope: Scope, sb: Option<usize>) -> Option<PStr> {
        if scope == Scope::Main {
            return str_of(m.get("main_nonce"));
        }
        let agent = str_of(self.st.sbounds.get(sb?)?.get("a")).filter(|_| scope == Scope::Sub)?;
        let e = util::epoch_of(m.get("ts"))?;
        let native = util::truthy(m.get("native"));
        let guess = self.record(str_of(m.get("deferred")).as_ref());
        let newest = self.disp.iter().rev().filter(|d| {
            !is(&d.rec, "trigger", "precompute")
                && d.epoch <= e + 1.0
                && dispatch::is_native(Some(&d.rec)) == native
        });
        let own = |r: &&Val| str_of(r.get("agent_id")).is_some_and(|a| same(&a, &agent));
        let r = guess.into_iter().chain(newest.map(|d| &d.rec)).find(own)?;
        str_of(r.get("nonce"))
    }

    /// `$drop_if_held`: a stash whose summary a copy already holds goes; one that no file holds is settled
    /// once. False when that file is another compaction's: still to save.
    fn drop_if_held(
        &mut self,
        rc: &mut RunCtx,
        n: &mut Counts,
        f: &[u8],
        rel: Option<PStr>,
        text: Option<&[u8]>,
    ) -> Result<bool, Stop> {
        let Some(text) = text else { return Ok(true) };
        let mut s = self.scan_of(rc, f, text)?;
        let g = self.grammar(rc)?;
        let nonce = mod_nonce(f).map(|n| word_of(&PStr::bytes(n)));
        let nonce = nonce.as_deref();
        let mut rel = rel.filter(|r| !r.b.is_empty());
        if let Some(rel) = &rel
            && copies::others(rc, &g, &Self::under_root(rc, rel).b, &s, nonce)?
        {
            return Ok(false);
        }
        let stash = self.pending(f);
        // a file of the same compaction is there, and this text is not ours: nothing to add or keep
        if !copies::ours(rc, &self.sid, &s, nonce) {
            let save = Held {
                rel,
                not_ours: true,
                ..Held::default()
            };
            copies::drop_stash(rc, &g, &stash, "exists", &save)?;
            return Ok(true);
        }
        if rel.is_none() {
            let stem = f
                .strip_suffix(b".post.md")
                .or_else(|| f.strip_suffix(b".mod.md"));
            let Some(stem) = stem.filter(|s| !s.is_empty()) else {
                return Ok(true);
            };
            let named = [
                stem.to_vec(),
                stem[..stem.len().min(6)].to_vec(),
                nkey(&PStr::bytes(stem)),
            ];
            let hit = named
                .iter()
                .find_map(|k| self.st.mism.get(k).and_then(state::text_of));
            rel = hit.filter(|r| !r.b.is_empty());
        }
        let path = rel.as_ref().map(|r| Self::under_root(rc, r));
        let sha = path.as_ref().and_then(|p| copies::copy_sha(&p.b).0);
        let same = sha.is_some_and(|sha| util::is(&sha, &s.sha256));
        let mut save = Held {
            rel,
            path,
            ..Held::default()
        };
        if same {
            copies::drop_stash(rc, &g, &stash, "exists", &save)?;
            return Ok(true);
        }
        save.verdict = Some(detect::verdict(&g, &mut s, &Facts::default())?);
        n.settle(rc, &g, &stash, &save, &s)?;
        Ok(true)
    }

    /// `$held`: the copy of an item's summary.
    fn held(&self, it: &Item) -> Option<PStr> {
        let by_id6 = self.st.copied.get(&it.id6);
        let rel = by_id6.or_else(|| self.copied(str_of(it.m.get("nonce")).as_ref()))?;
        state::text_of(rel)
    }

    /// Step 0: a stash its PostCompact deferred for want of a scope proof.
    fn deferred(&mut self, rc: &mut RunCtx, n: &mut Counts, i: usize) -> Result<(), Stop> {
        let it = self.pool[i].clone();
        let f = util::join(&[&it.id6, b".post.md"]);
        let text = fs::read_file(&self.pending(&f), None);
        if let Some(rel) = self.held(&it)
            && self.drop_if_held(rc, n, &f, Some(rel), text.as_deref())?
        {
            return Ok(());
        }
        let Some(text) = text else { return Ok(()) };
        let unsure = util::truthy(it.m.get("unsure"));
        if (util::truthy(it.m.get("native")) || unsure)
            && self.drop_if_saved(rc, &f, &text, str_of(it.m.get("nonce")).as_ref())?
        {
            return Ok(());
        }
        let mut how = match it.p3 {
            Some(Scope::Main) => Decided {
                scope: Scope::Main,
                agent: None,
                proof: "p3-main",
            },
            // the agent only from the meta: a match by time names none
            Some(_) => Decided {
                scope: Scope::Sub,
                agent: str_of(it.m.get("agent")),
                proof: "p3-sub",
            },
            None if self.settled(it.e) => Decided {
                scope: Scope::Unknown,
                agent: None,
                proof: "none",
            },
            // its boundary row may still come
            None => return Ok(()),
        };
        let mut nonce = None;
        if unsure {
            nonce = self.proven_nonce(&it.m, how.scope, it.sb);
            if self.copied(nonce.as_ref()).is_some() {
                if !self.settled(it.e) {
                    return Ok(());
                }
                nonce = None;
                how = Decided {
                    scope: Scope::Unknown,
                    agent: None,
                    proof: "none",
                };
            }
        }
        let keys = wait_keys(&it.id6, &it.m, &["nonce", "dispatch", "deferred"]);
        if self.sweep_waits(rc, n, how.scope, &f, keys) {
            return Ok(());
        }
        if unsure {
            let m = &mut self.pool[i].m;
            io_set(m, "nonce", opt(nonce.as_ref()));
            io_set(m, "dispatch", opt(nonce.as_ref()));
            io_set(m, "join", nonce.map_or(Val::Null, |_| jsonc::s("record")));
        }
        self.save_deferred(rc, n, i, &f, &text, &how)
    }

    /// reconcile::_save_deferred.
    fn save_deferred(
        &mut self,
        rc: &mut RunCtx,
        n: &mut Counts,
        i: usize,
        f: &[u8],
        text: &[u8],
        how: &Decided,
    ) -> Result<(), Stop> {
        let mut s = self.scan_of(rc, f, text)?;
        let g = self.grammar(rc)?;
        let it = self.pool[i].clone();
        let mn = str_of(it.m.get("nonce")).filter(|_| !it.stale);
        let own = |rc: &RunCtx, nonce: Option<&PStr>| {
            dispatch::read(rc.watch(), &self.sid, nonce.map(|n| n.b.as_slice()))
        };
        let drec = own(rc, str_of(it.m.get("dispatch")).as_ref());
        let marked = s.nonce.as_deref().map(PStr::ascii);
        let rec = own(rc, marked.as_ref());
        let mb = it.mb.map(|b| self.st.bounds[b].clone());
        let precomputed = mb.as_ref().is_some_and(|b| util::truthy(b.get("pc")))
            || util::truthy(it.m.get("precomputed"));
        let tokens = match &mb {
            Some(b) => (val(b, "pre"), val(b, "post")),
            None => two(it.m.get("tokens")),
        };
        let facts = Facts {
            precomputed,
            scope: Some(how.scope.word().into()),
            marker_has_record: marked.as_ref().map(|_| rec.is_some()),
            marker_earlier: marked.is_some() && it.stale,
            ..Facts::default()
        };
        let verdict = detect::verdict(&g, &mut s, &facts)?;
        let transcript = at(&it.m, "transcript")
            .cloned()
            .unwrap_or_else(|| self.ask.transcript.clone());
        let tp = util::scalar(&transcript);
        let seat =
            postcompact::seat_state(rc, drec.as_ref(), tp.as_ref().map(|t| t.b.as_slice())).0;
        let channel = drec
            .as_ref()
            .map_or(jsonc::s("none"), |d| val(d, "channel"));
        let trigger = postcompact::trigger(drec.as_ref(), it.m.get("trigger"));
        let how_saved = Save {
            nonce: mn.as_ref().map(word_of),
            content_name: it.stale,
            agent: how.agent.clone(),
            tokens,
            cwd: state::text_of(at(&it.m, "cwd").unwrap_or(&self.ask.cwd)),
            transcript: tp,
            trigger: trigger.clone(),
            dispatch: rec.clone().filter(|_| mn.is_some()),
            seat_state: jsonc::s(seat),
            channel: channel.clone(),
            verdict: Some(verdict.clone()),
            facts: Facts {
                precomputed,
                ..Facts::default()
            },
            proof: jsonc::s(how.proof),
            ..Save::new(&self.sid, copies::POSTCOMPACT, how.scope.word())
        };
        let save = copies::save(rc, &g, &mut s, &how_saved)?;
        if save.result == copies::WAITS {
            let names = ["nonce", "dispatch", "deferred"];
            wait(n, f, wait_keys(&it.id6, &it.m, &names));
        }
        if save.exit != 0 {
            return Ok(());
        }
        let stash = self.pending(f);
        let held = Held::from(&save);
        copies::drop_stash(rc, &g, &stash, &save.result, &held)?;
        if save.result == "mismatch" {
            n.settle(rc, &g, &stash, &held, &s)?;
        }
        let rel = opt(save.rel.as_ref());
        if matches!(save.result.as_str(), "saved" | "unattributed" | "late") {
            n.saved += 1;
        }
        // final mode saved it without the wait: the session ended first
        if self.ask.last && matches!(save.result.as_str(), "saved" | "unattributed") {
            let row = vec![
                ("nonce", opt(mn.as_ref())),
                ("id6", jsonc::s(&save.id6)),
                ("rel_path", rel.clone()),
            ];
            rc.emit("copy_late", row);
            n.late += 1;
        }
        self.st.copied.insert(it.id6.clone(), rel.clone());
        if let Some(mn) = &mn {
            self.st.copied.insert(nkey(mn), rel.clone());
        }
        let evidence = self.sweep(rc, how.scope, &it.id6, &save, &transcript, mn.as_ref());
        let nonce = match &drec {
            Some(d) => str_of(d.get("nonce")),
            None => mn.clone(),
        };
        let tags = drec.as_ref().and_then(|d| d.get("tags"));
        if util::truthy(tags) && !matches!(tags, Some(Val::Arr(_))) {
            return Err(Stop::die("a dispatch record's tags are no list"));
        }
        let measured = drec.as_ref().is_some_and(|d| match d.get("tags") {
            Some(Val::Arr(t)) => t
                .iter()
                .filter_map(util::scalar)
                .any(|t| util::is(&t, "measured")),
            _ => false,
        });
        let mut row = vec![
            ("session_id", bytes(&self.sid)),
            ("actor", Val::Str(how.scope.actor(how.agent.as_ref()))),
            (
                "compaction_seq",
                save.seq.map_or(Val::Null, super::rc::number),
            ),
            ("nonce", opt(nonce.as_ref())),
            ("id6", bytes(&it.id6)),
            ("join", val(&it.m, "join")),
            ("trigger", trigger),
            (
                "midturn",
                drec.as_ref().map_or(Val::Null, |d| val(d, "midturn")),
            ),
        ];
        match &mb {
            Some(b) if how.scope == Scope::Main => {
                let mod_rec = rec.as_ref().filter(|r| dispatch::is_mod(Some(r)));
                row.extend(self.idle(rc, mod_rec.or(drec.as_ref()), b, nonce.as_ref()));
            }
            _ => row.push(("idle", jsonc::s("unknown"))),
        }
        let nonce_b = nonce.as_ref().map(|n| n.b.as_slice());
        let channel_b = util::scalar(&channel).map_or(Vec::new(), |c| c.b);
        let sizes = |k: &str| mb.as_ref().map_or(Val::Null, |b| val(b, k));
        row.extend([
            ("channel", channel),
            ("seat_state", jsonc::s(seat)),
            ("verdict", jsonc::s(&verdict)),
            ("verdict_source", jsonc::s("postcompact")),
            ("marker_line", s.marker_line.clone()),
            ("sentinel_from_end", s.sentinel_from_end.clone()),
            (
                "sentinel_place",
                jsonc::opt_str(s.sentinel_place.as_deref()),
            ),
            (
                "fabricated_check_tokens",
                if measured {
                    Val::Num(Num::Iv(0))
                } else {
                    detect::check_tokens(&s)
                },
            ),
            (
                "instructions_bytes",
                drec.as_ref()
                    .map_or(Val::Null, |d| val(d, "instructions_bytes")),
            ),
            ("summary_chars", super::rc::number(s.chars)),
            ("shape_class", jsonc::s(&detect::shape_class(&s))),
            ("pre_tokens", sizes("pre")),
            ("post_tokens", sizes("post")),
            ("duration_ms", sizes("ms")),
            ("precomputed", Val::Bool(precomputed)),
            ("copy", jsonc::s(&save.result)),
            ("copy_path", rel),
            (
                "resume",
                rollup::resume_state(&self.sd, nonce_b, how.scope.word(), &channel_b),
            ),
            ("evidence", evidence),
        ]);
        let proof = if how.proof.starts_with("p3-") {
            "P3"
        } else {
            "none"
        };
        let bound = self.bound_of(&it);
        row.extend(windows(proof, bound, Some(it.e), timefmt::now()));
        row.push(("acuity", jsonc::s(&detect::acuity(&g, &s)?)));
        row.push((
            "acuity_floor",
            jsonc::s(&rollup::acuity_floor(&self.sd, nonce_b)),
        ));
        rollup::write(rc, jsonc::s(&timefmt::iso(it.e, false)), row);
        if verdict == "scope-leak" {
            let row = vec![
                ("nonce", jsonc::opt_str(s.nonce.as_deref())),
                ("scope", jsonc::s(how.scope.word())),
                ("marker_scope", jsonc::opt_str(s.scope.as_deref())),
            ];
            rc.emit("scope_leak", row);
        }
        Ok(())
    }

    /// The boundary row matched to an item, the main one first.
    fn bound_of(&self, it: &Item) -> Option<f64> {
        let main = it.mb.map(|b| &self.st.bounds[b]);
        let b = main.or_else(|| it.sb.map(|b| &self.st.sbounds[b]))?;
        Some(number(b, "e"))
    }

    /// The sweep of a main compaction, and the counts its row gets.
    fn sweep(
        &mut self,
        rc: &mut RunCtx,
        scope: Scope,
        id6: &[u8],
        save: &Saved,
        transcript: &Val,
        nonce: Option<&PStr>,
    ) -> Val {
        if scope != Scope::Main {
            return Val::Null;
        }
        let path = save.path.clone().unwrap_or_else(|| PStr::ascii(""));
        let mut stem = fs::basename(&path.b);
        if stem.ends_with(b".md") {
            stem.truncate(stem.len() - 3);
        }
        let stem = PStr {
            b: stem,
            utf8: path.utf8,
        };
        let what = jsonc::map(vec![
            ("nonce", opt(nonce)),
            ("stem", Val::Str(stem)),
            ("transcript", opt(util::scalar(transcript).as_ref())),
            ("bucket", opt(save.bucket.as_ref().map(|b| &b.path))),
        ]);
        // a refused or skipped sweep has its totals too, all 0
        let t = self.sweep_of(rc, id6, what);
        let n = super::rc::number;
        jsonc::map(vec![
            ("copied", n(t.copied)),
            ("dup", n(t.dup)),
            ("ref_only", n(t.ref_only)),
            ("redacted", n(t.redacted)),
            ("withheld", n(t.withheld)),
        ])
    }

    /// One sweep; with no time left it is kept for a later run, in the state.
    fn sweep_of(&mut self, rc: &mut RunCtx, id6: &[u8], what: Val) -> sweep::Totals {
        let (nonce, transcript) = (str_of(what.get("nonce")), str_of(what.get("transcript")));
        let bucket = str_of(what.get("bucket"));
        let ask = sweep::Ask {
            id6,
            nonce: nonce.as_ref().map(|n| n.b.as_slice()),
            stem: str_of(what.get("stem")).unwrap_or_else(|| PStr::ascii("")),
            transcript: transcript.as_ref().map(|t| t.b.as_slice()),
            budget_ms: Some(self.left()),
            bucket: bucket.as_ref(),
        };
        let t = sweep::run(rc, &ask);
        if t.skipped == Some(sweep::NO_TIME) {
            self.st.unswept.insert(id6.to_vec(), what);
        }
        t.totals
    }

    /// The sweeps an earlier run had no time for, each with at least what a save's sweep starts with. Perl
    /// up to 0.1.29 never comes back to one.
    fn sweep_left(&mut self, rc: &mut RunCtx) {
        let ids: Vec<Vec<u8>> = self.st.unswept.keys().cloned().collect();
        for id6 in ids {
            if self.left() < self.sweep_min_ms {
                return;
            }
            if let Some(what) = self.st.unswept.remove(&id6).filter(util::is_hash) {
                self.sweep_of(rc, &id6, what);
            }
        }
    }

    /// Step 1: the stashes without a copy.
    fn stashes(
        &mut self,
        rc: &mut RunCtx,
        n: &mut Counts,
        p3: &BTreeMap<Vec<u8>, Item>,
    ) -> Result<(), Stop> {
        let files = util::list_dir(&util::join(&[&self.sd, b"/pending"]));
        for (i, f) in files.iter().enumerate() {
            if self.late() {
                budget_waits(n, &files[i..]);
                break;
            }
            self.stash(rc, n, f, p3)?;
        }
        Ok(())
    }

    fn stash(
        &mut self,
        rc: &mut RunCtx,
        n: &mut Counts,
        f: &[u8],
        p3: &BTreeMap<Vec<u8>, Item>,
    ) -> Result<(), Stop> {
        let post = id6_of(f, b".post.md");
        let nonce = mod_nonce(f).map(PStr::bytes);
        let id6 = match (post, &nonce) {
            (Some(id6), _) => id6.to_vec(),
            (None, Some(nonce)) => nonce.b[..6].to_vec(),
            (None, None) => return Ok(()),
        };
        let Some(text): Option<Text> = fs::read_file(&self.pending(f), None) else {
            return Ok(());
        };
        let word = |v: &Val| state::text_of(v).unwrap_or_else(|| PStr::ascii(""));
        let kept = self
            .st
            .copied
            .get(&id6)
            .or_else(|| self.copied(nonce.as_ref()));
        if let Some(rel) = kept.map(word)
            && self.drop_if_held(rc, n, f, Some(rel), Some(&text))?
        {
            return Ok(());
        }
        let mut m = Val::Map(Vec::new());
        let mut unsure = false;
        if post.is_some() {
            m = self
                .object(&util::join(&[&id6, b".post.json"]))
                .unwrap_or(m);
            if util::truthy(m.get("scope_deferred")) {
                return Ok(()); // step 0's
            }
            unsure = util::truthy(m.get("unsure"));
            if unsure && self.drop_if_saved(rc, f, &text, None)? {
                return Ok(());
            }
            // a deferred unmarked summary: the after-step's nonce, if it ever saved, is copied under it.
            // When that copy has another text and another hook can be the nonce's, this is not its summary
            let deferred = str_of(m.get("deferred")).filter(|_| !unsure && !has(&m, "nonce"));
            if let Some(rel) = self.copied(deferred.as_ref()).map(word) {
                let path = Self::under_root(rc, &rel);
                let (sha, fm) = if rel.b.is_empty() {
                    (None, Val::Null)
                } else {
                    copies::copy_sha(&path.b)
                };
                let same = match &sha {
                    None => true,
                    Some(sha) => {
                        util::is(sha, &self.scan_of(rc, f, &text)?.sha256)
                            || copies::one_hook(rc, deferred.as_ref().map(word_of).as_deref(), &fm)
                    }
                };
                if same && self.drop_if_held(rc, n, f, Some(rel), Some(&text))? {
                    return Ok(());
                }
                unsure = true;
            }
        }
        let mut s = self.scan_of(rc, f, &text)?;
        let own_p3 = p3.get(&id6);
        let mut p3 = own_p3;
        let mut m_nonce = str_of(m.get("nonce"));
        if unsure {
            if let Some(it) = p3 {
                m_nonce = self.proven_nonce(&m, it.p3.unwrap_or(Scope::Unknown), it.sb);
            }
            if self.copied(m_nonce.as_ref()).is_some() {
                (m_nonce, p3) = (None, None);
            }
        }
        let stale = util::truthy(m.get("stale"));
        let marked = s.nonce.as_deref().map(PStr::ascii);
        let mut mn = nonce
            .clone()
            .or(m_nonce)
            .or_else(|| marked.filter(|_| !stale));
        // P1: the record of the nonce in the stash's name or the summary's marker
        let p1 = self.record(mn.as_ref()).cloned();
        let deferred = str_of(m.get("deferred")).filter(|_| !unsure);
        let drec = p1
            .clone()
            .or_else(|| self.record(deferred.as_ref()).cloned());
        // named under its pending mod dispatch, which is no proof of the scope
        if mn.is_none() && dispatch::is_mod(drec.as_ref()) {
            mn = drec.as_ref().and_then(|d| str_of(d.get("nonce")));
        }
        let given = Scope::of(m.get("scope"));
        let mut scope = given;
        let mut agent = str_of(m.get("agent"));
        if let Some(it) = p3.filter(|_| scope == Scope::Unknown) {
            scope = it.p3.unwrap_or(Scope::Unknown);
        }
        let p1_mod = dispatch::is_mod(p1.as_ref());
        let p1_agent = p1.as_ref().and_then(|r| str_of(r.get("agent_id")));
        if p1_mod {
            scope = if p1_agent.is_some() {
                Scope::Sub
            } else {
                Scope::Main
            };
        }
        agent = agent.or(p1_agent);
        // unproven: its boundary row may still come
        if scope == Scope::Unknown
            && post.is_some()
            && !self.settled(util::epoch_of(m.get("ts")).unwrap_or(0.0))
        {
            return Ok(());
        }
        if let Some(rel) = self.copied(mn.as_ref()).map(word)
            && self.drop_if_held(rc, n, f, Some(rel), Some(&text))?
        {
            return Ok(());
        }
        let mut keys = wait_keys(&id6, &m, &["dispatch", "deferred"]);
        keys.extend(mn.as_ref().map(nkey));
        if self.sweep_waits(rc, n, scope, f, keys.clone()) {
            return Ok(());
        }
        let g = self.grammar(rc)?;
        let or_ask = |k: &str, ask: &Val| at(&m, k).cloned().unwrap_or_else(|| ask.clone());
        let transcript = or_ask("transcript", &self.ask.transcript);
        let trigger = match &drec {
            Some(d) => val(d, "trigger"),
            None => val(&m, "trigger"),
        };
        let channel = drec
            .as_ref()
            .map_or(jsonc::s("none"), |d| val(d, "channel"));
        let writer = if post.is_some() {
            copies::POSTCOMPACT
        } else {
            "mod"
        };
        let how_saved = Save {
            nonce: mn.as_ref().map(word_of),
            content_name: stale,
            agent: agent.clone(),
            tokens: two(m.get("tokens")),
            cwd: state::text_of(&or_ask("cwd", &self.ask.cwd)),
            transcript: util::scalar(&transcript),
            trigger: trigger.clone(),
            dispatch: drec.clone(),
            channel: channel.clone(),
            facts: Facts {
                precomputed: util::truthy(m.get("precomputed")),
                dispatch_nonce: drec
                    .as_ref()
                    .and_then(|d| str_of(d.get("nonce")))
                    .map(|n| word_of(&n)),
                marker_earlier: stale,
                ..Facts::default()
            },
            late: true,
            ..Save::new(&self.sid, writer, scope.word())
        };
        let save = copies::save(rc, &g, &mut s, &how_saved)?;
        if save.result == copies::WAITS {
            wait(n, f, keys);
        }
        if save.exit != 0 {
            return Ok(());
        }
        let stash = self.pending(f);
        let held = Held::from(&save);
        copies::drop_stash(rc, &g, &stash, &save.result, &held)?;
        if save.result == "mismatch" {
            n.settle(rc, &g, &stash, &held, &s)?;
        }
        if save.result != "late" {
            return Ok(());
        }
        n.late += 1;
        n.saved += 1;
        let rel = opt(save.rel.as_ref());
        self.st
            .copied
            .insert(save.id6.clone().into_bytes(), rel.clone());
        if let Some(mn) = &mn {
            self.st.copied.insert(nkey(mn), rel.clone());
        }
        let row = vec![
            ("nonce", opt(mn.as_ref())),
            ("id6", jsonc::s(&save.id6)),
            ("rel_path", rel.clone()),
        ];
        rc.emit("copy_late", row);
        let name = mn
            .as_ref()
            .map_or(save.id6.clone().into_bytes(), |n| n.key_form().into_owned());
        self.st
            .logged
            .insert(util::join(&[b"copy_late:", &name]), one());
        let evidence = self.sweep(
            rc,
            scope,
            save.id6.as_bytes(),
            &save,
            &transcript,
            mn.as_ref(),
        );
        let actor = scope.actor(agent.as_ref());
        state::rows(&self.st.rolls_l)?;
        let rolled = self.st.rolls_l.iter().find(|r| {
            key(r, "id6").is_some_and(|i| i == id6)
                || mn
                    .as_ref()
                    .is_some_and(|mn| str_of(r.get("nonce")).is_some_and(|n| same(&n, mn)))
        });
        if let Some(r) = rolled {
            // the rollup row names the deferred dispatch's actor: when the slot differs, a row says whose
            // the copy is
            let same = str_of(r.get("actor")).is_some_and(|a| same(&a, &actor));
            let r_id6 = at(r, "id6").cloned().unwrap_or_else(|| bytes(&id6));
            if !same
                && first(
                    &mut self.st.logged,
                    util::join(&[b"copy_attributed:", &id6]),
                )
            {
                let tokens = |i: usize| match m.get("tokens") {
                    Some(Val::Arr(t)) => t.get(i).cloned().unwrap_or(Val::Null),
                    _ => Val::Null,
                };
                let row = vec![
                    ("id6", r_id6),
                    ("nonce", opt(mn.as_ref())),
                    ("from_rel", Val::Null),
                    ("rel_path", rel),
                    ("actor", Val::Str(actor)),
                    ("proof", jsonc::s("slot")),
                    ("seq", save.seq.map_or(Val::Null, super::rc::number)),
                    ("pre_tokens", tokens(0)),
                    ("post_tokens", tokens(1)),
                ];
                rc.emit("copy_attributed", row);
            }
            return Ok(());
        }
        let mut row = vec![
            ("session_id", bytes(&self.sid)),
            ("actor", Val::Str(actor.clone())),
            (
                "compaction_seq",
                save.seq.map_or(Val::Null, super::rc::number),
            ),
            ("nonce", opt(mn.as_ref())),
            ("id6", jsonc::s(&save.id6)),
            ("join", jsonc::s("reconcile")),
            ("trigger", trigger),
        ];
        let mb = own_p3
            .and_then(|it| it.mb)
            .map(|b| self.st.bounds[b].clone());
        match &mb {
            Some(b) if scope == Scope::Main => {
                row.extend(self.idle(rc, drec.as_ref(), b, mn.as_ref()));
            }
            _ => row.push(("idle", jsonc::s("unknown"))),
        }
        let ask_tp = util::scalar(&self.ask.transcript);
        let seat =
            postcompact::seat_state(rc, drec.as_ref(), ask_tp.as_ref().map(|t| t.b.as_slice())).0;
        let mn_b = mn.as_ref().map(|n| n.b.as_slice());
        let channel_b = util::scalar(&channel).map_or(Vec::new(), |c| c.b);
        let source = if post.is_some() {
            "postcompact"
        } else {
            "after-step"
        };
        row.extend([
            ("channel", channel),
            ("seat_state", jsonc::s(seat)),
            ("verdict", jsonc::s(&save.verdict)),
            ("verdict_source", jsonc::s(source)),
            ("marker_line", s.marker_line.clone()),
            ("sentinel_from_end", s.sentinel_from_end.clone()),
            (
                "sentinel_place",
                jsonc::opt_str(s.sentinel_place.as_deref()),
            ),
            ("summary_chars", super::rc::number(s.chars)),
            ("shape_class", jsonc::s(&detect::shape_class(&s))),
            ("copy", jsonc::s("late")),
            ("copy_path", rel),
            (
                "resume",
                rollup::resume_state(&self.sd, mn_b, scope.word(), &channel_b),
            ),
            ("evidence", evidence),
        ]);
        let proof = if p1_mod || given != Scope::Unknown {
            "P1"
        } else if own_p3.is_some() && scope != Scope::Unknown {
            "P3"
        } else {
            "none"
        };
        let bound = own_p3.and_then(|it| self.bound_of(it));
        row.extend(windows(proof, bound, util::epoch_of(m.get("ts")), self.now));
        row.push(("acuity", jsonc::s(&detect::acuity(&g, &s)?)));
        let floor = match &drec {
            Some(d) => str_of(d.get("nonce")),
            None => mn.clone(),
        };
        let floor = rollup::acuity_floor(&self.sd, floor.as_ref().map(|n| n.b.as_slice()));
        row.push(("acuity_floor", jsonc::s(&floor)));
        rollup::write(rc, Val::Null, row);
        self.st.rolls_l.push(jsonc::map(vec![
            ("id6", jsonc::s(&save.id6)),
            ("nonce", opt(mn.as_ref())),
            ("e", epoch(self.now)),
            ("actor", Val::Str(actor)),
            ("pc", Val::Num(Num::Iv(0))),
            ("join", jsonc::s("reconcile")),
        ]));
        Ok(())
    }

    /// reconcile::_idle: the idle fields of a main compaction whose boundary row was read, and the rows
    /// of a disagreement and of an idle compaction no dispatch shaped, each once.
    fn idle(
        &mut self,
        rc: &mut RunCtx,
        rec: Option<&Val>,
        bound: &Val,
        nonce: Option<&PStr>,
    ) -> [(&'static str, Val); 3] {
        let native = match key(bound, "ni").as_deref() {
            Some(b"notice") => Some("notice"),
            Some(_) => Some("return"),
            None => None,
        };
        let f = rollup::idle_facts(rec, native);
        let uuid = key(bound, "u");
        let own = nonce.map(|n| n.key_form().into_owned()).or(uuid.clone());
        let mark = util::join(&[b"idle_mismatch:", &own.unwrap_or_default()]);
        if f.mismatch && first(&mut self.st.logged, mark) {
            rc.emit("idle_mismatch", vec![("nonce", opt(nonce))]);
        }
        if let Some(u) = uuid.filter(|_| native.is_some() && rec.is_none())
            && first(&mut self.st.logged, util::join(&[b"idle_unshaped:", &u]))
        {
            rc.emit("idle_unshaped", vec![("boundary_uuid", val(bound, "u"))]);
        }
        [
            ("idle", Val::Bool(f.idle)),
            ("idle_source", jsonc::s(f.source)),
            ("idle_gap_s", f.gap_s),
        ]
    }

    /// reconcile::_idle_settled.
    fn idle_settled(&self, b: usize) -> bool {
        let rows = &self.st.bounds;
        has(&rows[b], "ni")
            || b + 1 != rows.len()
            || (self.main_end && (self.ask.last || self.now - number(&rows[b], "e") >= SETTLE_S))
    }

    /// One compaction_boundary row a nonce: a main boundary row's sizes beside its rollup row.
    fn boundary_rows(&mut self, rc: &mut RunCtx) -> Result<(), Stop> {
        /// A boundary row to place: its pool item, its nonce, its rollup row.
        struct Todo {
            bound: usize,
            item: Option<usize>,
            nonce: Option<Val>,
            roll: Option<usize>,
        }
        let mut taken: BTreeSet<Vec<u8>> = self.st.cbn.keys().cloned().collect();
        let mut todo = Vec::new();
        let rolls = &self.st.rolls_l;
        for (bound, b) in self.st.bounds.iter().enumerate() {
            if util::truthy(b.get("cb")) {
                continue;
            }
            let by = key(b, "by").filter(|by| by != b"-");
            let item = by.and_then(|by| self.pool.iter().rposition(|it| it.id6 == by));
            let nonce = item.and_then(|i| {
                let m = &self.pool[i].m;
                let names: &[&str] = if util::truthy(m.get("unsure")) {
                    &["main_nonce"]
                } else {
                    &["nonce", "dispatch", "deferred"]
                };
                names.iter().find_map(|k| at(m, k)).cloned()
            });
            if nonce.is_some() {
                state::rows(rolls)?;
            }
            let nk = nonce.as_ref().map(of_key);
            let roll = nk.as_ref().and_then(|nk| {
                let own = |r: &Val| {
                    key(r, "nonce").unwrap_or_default() == *nk && !is(r, "join", "reconcile")
                };
                rolls.iter().position(own)
            });
            taken.extend(nk);
            todo.push(Todo {
                bound,
                item,
                nonce,
                roll,
            });
        }
        let mut near: Vec<(usize, usize, f64)> = Vec::new();
        for (t, d) in todo.iter().enumerate().filter(|(_, d)| d.item.is_none()) {
            let b = &self.st.bounds[d.bound];
            if !has(b, "e") {
                continue;
            }
            state::rows(rolls)?;
            for (i, r) in rolls.iter().enumerate() {
                let free = key(r, "nonce").is_some_and(|n| !taken.contains(&n));
                let main =
                    !has(r, "actor") || is(r, "actor", "main") || is(r, "actor", "unattributed");
                let pc = |v: &Val| util::truthy(v.get("pc"));
                let gap = number(r, "e") - number(b, "e");
                if free
                    && main
                    && !is(r, "join", "reconcile")
                    && pc(r) == pc(b)
                    && (-CB_BEFORE_S..=CB_AFTER_S).contains(&gap)
                {
                    near.push((t, i, gap.abs()));
                }
            }
        }
        near.sort_by(|a, b| a.2.total_cmp(&b.2));
        for (t, i, _) in near {
            let nk = key(&rolls[i], "nonce").unwrap_or_default();
            if todo[t].roll.is_none() && taken.insert(nk) {
                todo[t].roll = Some(i);
                todo[t].nonce = rolls[i].get("nonce").cloned();
            }
        }
        for d in todo {
            let e = match d.item {
                Some(i) => self.pool[i].e,
                None => number(&self.st.bounds[d.bound], "e"),
            };
            // the rollup row may come at the next Stop, and the native idle row just after this one
            if d.roll.is_none() && self.now - e <= MAIN_WINDOW_S
                || d.roll.is_some() && !self.idle_settled(d.bound)
            {
                continue;
            }
            io_set(&mut self.st.bounds[d.bound], "cb", one());
            let (Some(roll), Some(nonce)) = (d.roll, d.nonce) else {
                continue;
            };
            let nk = of_key(&nonce);
            if on(&self.st.cbn, &nk) {
                continue;
            }
            let text = util::scalar(&nonce);
            let b = self.st.bounds[d.bound].clone();
            let rec = self.record(text.as_ref()).cloned();
            let idle = self.idle(rc, rec.as_ref(), &b, text.as_ref());
            let id6 = at(&self.st.rolls_l[roll], "id6").cloned();
            let id6 = id6.or_else(|| d.item.map(|i| bytes(&self.pool[i].id6)));
            let mut row = vec![
                ("nonce", nonce),
                ("id6", id6.unwrap_or(Val::Null)),
                ("boundary_uuid", val(&b, "u")),
                ("pre_tokens", val(&b, "pre")),
                ("post_tokens", val(&b, "post")),
                ("duration_ms", val(&b, "ms")),
                ("precomputed", Val::Bool(util::truthy(b.get("pc")))),
            ];
            row.extend(idle);
            let how = Emit {
                stream: b"compactions",
                actor: Some(PStr::ascii("main")),
                writer: Some(PStr::ascii("helper")),
                cc_version: Some(val(&b, "v")),
                ..Emit::default()
            };
            rc.emit_with("compaction_boundary", row, &how);
            self.st.cbn.insert(nk, one());
        }
        Ok(())
    }

    /// reconcile::_fill: a subagent copy that names no agent gets it from a subagent's boundary row: by
    /// the summary's nonce (a), by its body's sha (b), or by time when one agent alone has a row (c).
    fn fill(&mut self, rc: &mut RunCtx, n: &mut Counts, subc: Vec<Item>) -> Result<(), Stop> {
        let items: Vec<Item> = self
            .pool
            .iter()
            .cloned()
            .chain(subc)
            .filter(Item::fill_cand)
            .collect();
        for it in items {
            if self.late() {
                break;
            }
            if on(&self.st.fill, &it.id6) {
                continue;
            }
            let rel = self.st.copied.get(&it.id6).and_then(state::text_of);
            let Some(rel) = rel.filter(|r| !r.b.is_empty()) else {
                continue; // not saved yet
            };
            let path = Self::under_root(rc, &rel);
            let (sha, fm) = if fs::path(&path.b).is_file() {
                copies::copy_sha(&path.b)
            } else {
                (None, Val::Null)
            };
            if !is(&fm, "actor", "sub-unknown")
                || !in_subagents(&rel.b)
                || state::names_agent(&fs::basename(&rel.b))
            {
                self.st.fill.insert(it.id6, jsonc::s("n/a"));
                continue;
            }
            let nonce = str_of(fm.get("nonce")).filter(|n| !n.b.is_empty());
            let free = |b: &&usize| !has(&self.st.sbounds[**b], "f");
            let all: Vec<usize> = (0..self.st.sbounds.len()).collect();
            let same = |k: &str, want: Option<&PStr>| {
                let own = |b: &&usize| {
                    let got = str_of(self.st.sbounds[**b].get(k));
                    got.zip(want).is_some_and(|(g, w)| same(&g, w))
                };
                all.iter().filter(free).find(own).copied()
            };
            let mut hit = same("n", nonce.as_ref()).map(|b| (b, "a"));
            hit = hit.or_else(|| same("h", sha.as_ref()).map(|b| (b, "b")));
            if hit.is_none() {
                if !self.subs_end {
                    continue; // a file not read to its end may still hold the row
                }
                let near = |b: &&usize| {
                    let b = &self.st.sbounds[**b];
                    let e = number(b, "e");
                    has(b, "a") && e >= it.e - TOL_S && e - it.e <= SUB_WINDOW_S
                };
                let near: Vec<usize> = all.iter().filter(free).filter(near).copied().collect();
                let agents: BTreeMap<Vec<u8>, Val> = near
                    .iter()
                    .filter_map(|b| {
                        Some((
                            key(&self.st.sbounds[*b], "a")?,
                            val(&self.st.sbounds[*b], "a"),
                        ))
                    })
                    .collect();
                if agents.len() > 1 {
                    self.st.fill.insert(it.id6.clone(), jsonc::s("ambiguous"));
                    let mark = util::join(&[b"copy_attribution_ambiguous:", &it.id6]);
                    if first(&mut self.st.logged, mark) {
                        let row = vec![
                            ("id6", bytes(&it.id6)),
                            ("candidates", Val::Arr(agents.into_values().collect())),
                        ];
                        rc.emit("copy_attribution_ambiguous", row);
                    }
                    continue;
                }
                hit = by_e(&self.st.sbounds, near).first().map(|b| (*b, "c"));
            }
            let Some((b, proof)) = hit else { continue };
            let bound = self.st.sbounds[b].clone();
            let agent = str_of(bound.get("a"));
            let done = match copies::attribute(rc, &path.b, agent.as_ref(), proof) {
                Ok(done) => done,
                Err(why) => {
                    self.st.fill.insert(it.id6.clone(), jsonc::s("failed"));
                    let row = vec![("id6", bytes(&it.id6)), ("why", jsonc::s(why))];
                    rc.emit("copy_attribution_failed", row);
                    continue;
                }
            };
            let new = Val::Str(done.rel);
            io_set(&mut self.st.sbounds[b], "f", bytes(&it.id6));
            self.st.fill.insert(it.id6.clone(), jsonc::s("done"));
            self.st.copied.insert(it.id6.clone(), new.clone());
            if let Some(nonce) = &nonce {
                self.st.copied.insert(nkey(nonce), new.clone());
            }
            let row = vec![
                ("id6", bytes(&it.id6)),
                ("nonce", val(&fm, "nonce")),
                ("from_rel", Val::Str(rel)),
                ("rel_path", new),
                ("actor", val(&bound, "a")),
                ("proof", jsonc::s(proof)),
                ("seq", super::rc::number(done.seq)),
                ("pre_tokens", val(&bound, "pre")),
                ("post_tokens", val(&bound, "post")),
            ];
            rc.emit("copy_attributed", row);
            n.attributed += 1;
        }
        Ok(())
    }

    /// The PostCompacts whose summary is copied and whose rows are matched, or too old to be.
    fn close_items(&mut self) {
        for it in &self.pool {
            let stash = self.pending(&util::join(&[&it.id6, b".post.md"]));
            let copied = self.held(it).is_some() || !fs::path(&stash).exists();
            let old = self.now - it.e > MAIN_WINDOW_S;
            let fill_open = it.fill_cand() && !on(&self.st.fill, &it.id6) && !old;
            if copied && !fill_open && (it.mb.is_some() || it.sb.is_some() || old) {
                self.st.done.insert(it.id6.clone(), one());
            }
        }
    }

    /// Step 2: dispatches older than ten minutes with no outcome.
    fn unresolved(&mut self, rc: &mut RunCtx, n: &mut Counts) -> Result<(), Stop> {
        let mut post: HashSet<Vec<u8>> = HashSet::new();
        for it in &self.pool {
            post.extend(
                ["nonce", "dispatch", "deferred"]
                    .iter()
                    .filter_map(|k| key(&it.m, k)),
            );
        }
        let mut native = None;
        // the records are read again in step 4, so this step works on a copy
        for d in self.disp.clone() {
            if self.late() {
                break;
            }
            let age = self.now - d.epoch;
            if d.epoch == 0.0 || age <= 600.0 || age >= 7.0 * 86400.0 {
                continue;
            }
            let nonce = val(&d.rec, "nonce");
            let nk = of_key(&nonce);
            let mark = |ev: &[u8]| util::join(&[ev, b":", &nk]);
            if is(&d.rec, "trigger", "precompute") {
                let used = |b: &Val| util::truthy(b.get("pc")) && number(b, "e") >= d.epoch;
                let mark = mark(b"precompute_not_reused");
                if on(&self.st.logged, &mark) || self.st.bounds.iter().any(used) {
                    continue;
                }
                rc.emit("precompute_not_reused", vec![("nonce", nonce)]);
                self.st.logged.insert(mark, one());
                n.precompute_not_reused += 1;
                continue;
            }
            let mark = mark(b"compaction_unresolved");
            if on(&self.st.logged, &mark)
                || self.st.copied.contains_key(&util::join(&[b"n:", &nk]))
                || post.contains(&nk)
            {
                continue;
            }
            // closed by the mod: an outcome, not an unresolved compaction
            let native = native.get_or_insert_with(|| native_ran(rc));
            if native.contains(&nk) {
                continue;
            }
            state::rows(&self.st.rolls_l)?;
            let rolled = |r: &Val| key(r, "nonce").unwrap_or_default() == nk;
            if self.st.rolls_l.iter().any(rolled)
                || fs::path(&self.pending(&util::join(&[&nk, b".mod.md"]))).exists()
            {
                continue;
            }
            let row = vec![
                ("nonce", nonce),
                ("trigger", val(&d.rec, "trigger")),
                ("channel", val(&d.rec, "channel")),
            ];
            rc.emit("compaction_unresolved", row);
            self.st.logged.insert(mark, one());
            n.unresolved += 1;
        }
        Ok(())
    }

    /// Step 3: the order canary, for rows after this session's first record.
    fn order(&mut self, rc: &mut RunCtx, n: &mut Counts, cutoff: f64) -> Result<(), Stop> {
        for b in &mut self.st.bounds {
            let e = number(b, "e");
            if has(b, "by") || e < cutoff || self.now - e <= 15.0 {
                continue;
            }
            let mark = util::join(&[b"order_anomaly:", &key(b, "u").unwrap_or_default()]);
            let near = |r: &Val| (number(r, "e") - e).abs() <= 120.0;
            if on(&self.st.logged, &mark) {
                continue;
            }
            state::rows(&self.st.rolls_l)?;
            if self.st.rolls_l.iter().any(near) {
                continue;
            }
            let row = vec![
                ("uuid", val(b, "u")),
                ("kind", jsonc::s("boundary-without-postcompact")),
            ];
            rc.emit("order_anomaly", row);
            self.st.logged.insert(mark, one());
            io_set(b, "by", jsonc::s("-"));
            n.order_anomaly += 1;
        }
        state::rows(&self.st.rolls_l)?;
        for r in &mut self.st.rolls_l {
            let e = number(r, "e");
            if util::truthy(r.get("ck"))
                || util::truthy(r.get("pc"))
                || is(r, "join", "reconcile")
                || e < cutoff
            {
                continue;
            }
            let mark = util::join(&[b"order_anomaly:", &key(r, "id6").unwrap_or_default()]);
            io_set(r, "ck", one());
            let before = |p: &Val| {
                let p = util::number_of(Some(p));
                p <= e + 1.0 && p >= e - 900.0
            };
            if on(&self.st.logged, &mark) || self.st.pre.iter().any(before) {
                continue;
            }
            let row = vec![
                ("id6", val(r, "id6")),
                ("nonce", val(r, "nonce")),
                ("kind", jsonc::s("postcompact-without-precompact")),
            ];
            rc.emit("order_anomaly", row);
            self.st.logged.insert(mark, one());
            n.order_anomaly += 1;
        }
        Ok(())
    }

    /// Step 4: main resume blocks that no turn got. An idle compaction's block that still waits on disk is
    /// looked at again.
    fn undelivered(&mut self, rc: &mut RunCtx, n: &mut Counts) -> Result<(), Stop> {
        state::rows(&self.st.rolls_l)?;
        for i in 0..self.st.rolls_l.len() {
            let r = &self.st.rolls_l[i];
            let nonce = str_of(r.get("nonce")).filter(|_| {
                !util::truthy(r.get("rd"))
                    && is(r, "actor", "main")
                    && self.now - number(r, "e") > 30.0
            });
            let Some(nonce) = nonce else { continue };
            let waits = self.record(Some(&nonce)).is_some_and(|d| {
                dispatch::is_mod(Some(d))
                    && util::truthy(d.get("idle"))
                    && is(d, "resume_pref", "prompt.context")
                    && resume_waits::waits(&self.sd, &nonce.b)
            });
            if waits {
                continue;
            }
            let value = val(r, "nonce");
            io_set(&mut self.st.rolls_l[i], "rd", one());
            let claim = util::join(&[&self.sd, b"/resume-claimed/", &nonce.b]);
            let mark = util::join(&[b"resume_undelivered:", &nonce.key_form()]);
            if fs::path(&claim).exists() || on(&self.st.logged, &mark) {
                continue;
            }
            rc.emit("resume_undelivered", vec![("nonce", value)]);
            self.st.logged.insert(mark, one());
            n.undelivered += 1;
        }
        Ok(())
    }
}

use crate::watch::io::set as io_set;

/// A meta's `tokens`: before and after.
fn two(v: Option<&Val>) -> (Val, Val) {
    let at = |i: usize| match v {
        Some(Val::Arr(t)) => t.get(i).cloned().unwrap_or(Val::Null),
        _ => Val::Null,
    };
    (at(0), at(1))
}

/// A value as a hash's key.
fn of_key(v: &Val) -> Vec<u8> {
    state::text_of(v).map_or(Vec::new(), |p| p.key_form().into_owned())
}

/// `m{(?:\A|/)compact/subagents/[^/]+\z}`.
fn in_subagents(rel: &[u8]) -> bool {
    let cut = rel.iter().rposition(|c| *c == b'/').unwrap_or(0);
    let (dir, name) = rel.split_at(cut);
    name.len() > 1 && (dir == b"compact/subagents" || dir.ends_with(b"/compact/subagents"))
}

/// The stashes a run out of budget did not reach, named by their files.
fn budget_waits(n: &mut Counts, files: &[Vec<u8>]) {
    let mut put = |k: Vec<u8>, f: &[u8]| {
        n.waits.entry(k).or_insert_with(|| f.to_vec());
    };
    for f in files {
        if let Some(id6) = id6_of(f, b".post.md") {
            put(ikey(id6), f);
        } else if let Some(nonce) = mod_nonce(f) {
            put(nkey(&PStr::bytes(nonce)), f);
            put(ikey(&nonce[..6]), f);
        }
    }
}

/// reconcile::_bd3: the proof, how long after the PostCompact (`e`) the boundary row came, and how long
/// the stash waited, in ms.
fn windows(
    proof: &'static str,
    bound: Option<f64>,
    e: Option<f64>,
    now: f64,
) -> [(&'static str, Val); 3] {
    let int = |x: f64| Val::Num(jsonc::nv_add_zero(x.trunc()));
    let lag = bound.zip(e).filter(|_| proof != "none").map(|(b, e)| {
        let half = if b >= e { 0.5 } else { -0.5 };
        int((b - e) * 1000.0 + half)
    });
    let wait = e.map(|e| int(((now - e) * 1000.0 + 0.5).max(0.0)));
    [
        ("proof", jsonc::s(proof)),
        ("proof_lag_ms", lag.unwrap_or(Val::Null)),
        ("settle_waited_ms", wait.unwrap_or(Val::Null)),
    ]
}

/// reconcile::_native_ran: the nonces the mod closed with an outcome of its own.
fn native_ran(rc: &RunCtx) -> HashSet<Vec<u8>> {
    let rows = rollup::stream_rows(
        rc.stream_path(b"mod").as_deref(),
        &["compacted", "compact_rejected", "compact_command"],
    );
    let closed = |r: &&Val| {
        util::plain_at(r, "nonce").is_some()
            && match key(r, "ev").unwrap_or_default().as_slice() {
                b"compacted" => is(r, "skip", "native-ran") || is(r, "skip", "user-first"),
                b"compact_rejected" => is(r, "error_class", "headless"),
                b"compact_command" => {
                    is(r, "error_class", "no-command") || is(r, "error_class", "input-ended")
                }
                _ => false,
            }
    };
    rows.iter()
        .filter(closed)
        .filter_map(|r| key(r, "nonce"))
        .collect()
}
