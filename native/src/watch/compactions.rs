//! watch/compactions: the session's compactions at a Stop: each swept boundary with its PostCompact row and
//! its dispatch, and the PostCompact rows no boundary came for (plugin/helper/lib/watch/rules.pm
//! `build_compactions`, `_derive`, `rollup_idle`, `idle_compaction`, `_pre_near`, `history_boundary`,
//! `observed_from`).
//!
//! Where Perl reads the uuids of the boundary and rollup rows in a hash's own order, they are read in nonce
//! order here.

use super::ctx::Ctx;
use super::io::{self, Die};
use super::rules::{JOIN_S, Row, Session, copy_bad, copy_of};
use super::transcript_scan::FileRes;
use super::values::{at, get, has, is, items, keep_list, last, num, number, opt, part, text};
use crate::corelib::{sessions, util};
use crate::jsonc::{self, Val};
use std::collections::{BTreeSet, HashMap};

/// The PostCompact-only records, and the keys of joined rows and dispatches, that are kept.
const PONLY_MAX: usize = 50;
const JOINED_MAX: usize = 300;

/// One compaction.
#[derive(Clone, Debug)]
pub struct Compaction<'a> {
    /// Its boundary: the file and the place in it, and the record with the fields joined to it.
    pub place: Option<(usize, usize)>,
    pub b: Option<Val>,
    pub p: Option<&'a Row>,
    pub d: Option<&'a Row>,
    pub join: Val,
    pub id: Vec<u8>,
    /// Its boundary joined a record of an earlier Stop.
    pub joined: bool,
    pub actor: Val,
    pub main: bool,
    pub precompute: bool,
    pub trigger: Val,
    pub nonce: Vec<u8>,
    pub channel: Val,
    pub verdict: Option<Vec<u8>>,
    pub key: Val,
    pub id6: Option<Vec<u8>>,
    pub pre: Val,
    pub idle: Option<&'static str>,
    pub ref_t: Option<f64>,
    pub copy: Vec<u8>,
    pub copy_bad: bool,
    pub bypass_suspected: bool,
    pub mod_off: bool,
}

/// `$r->{key}` as text when it is defined.
fn word(r: &Row, key: &str) -> Option<Vec<u8>> {
    part(&r.v, &[key])
}

/// rules.pm `_pkey`.
fn pkey(p: &Row) -> Vec<u8> {
    let (ts, nonce) = (io::word_at(&p.v, "ts"), io::word_at(&p.v, "nonce_found"));
    util::join(&[&ts, b"|", &nonce])
}

fn is_mod(d: &Row) -> bool {
    io::word_at(&d.v, "channel").starts_with(b"mod-")
}

fn epoch(b: &Val) -> Option<f64> {
    at(b, "ts_epoch").map(io::number)
}

/// The keys joined at earlier Stops, and at this one.
struct Joined {
    posts: BTreeSet<Vec<u8>>,
    dispatches: BTreeSet<Vec<u8>>,
}

fn known(sess: &Val, key: &str) -> BTreeSet<Vec<u8>> {
    items(sess.get(key)).iter().map(io::text_of).collect()
}

fn kept(set: BTreeSet<Vec<u8>>) -> Val {
    let mut l: Vec<Vec<u8>> = set.into_iter().collect();
    last(&mut l, JOINED_MAX);
    Val::Arr(l.iter().map(|k| io::bstr(k)).collect())
}

/// `$find_disp`: the dispatch of a compaction and how it was found.
fn find_dispatch<'a>(
    s: &'a Session,
    done: &BTreeSet<Vec<u8>>,
    p: Option<&Row>,
    ref_t: Option<f64>,
    b: Option<&Val>,
) -> Option<(&'a Row, &'static str)> {
    let by_nonce = |n: Option<Vec<u8>>| s.disp.get_key_value(&n?);
    let free = |d: &Row| !done.contains(&io::word_at(&d.v, "nonce"));
    if let Some(p) = p {
        if let Some((_, d)) = by_nonce(word(p, "nonce_found")) {
            return Some((d, "nonce"));
        }
        // the record core named; with two under way and no actor in the payload only the likeliest: a
        // boundary of another actor takes that actor's newest free record, or none
        if let Some((_, d)) = by_nonce(text(&p.v, "rec_nonce")) {
            let of = |d: &Row| {
                b.is_none_or(|b| {
                    let agent = word(d, "agent_id").unwrap_or_else(|| b"main".to_vec());
                    at(b, "actor").is_none()
                        || is(&d.v, "actor", "unknown")
                        || agent == io::word_at(b, "actor")
                })
            };
            if of(d) {
                return Some((d, "record"));
            }
            let until = ref_t.or(p.t).unwrap_or(0.0) + 1.0;
            // the newest; of two at one time the first in the list
            let mut own: Option<&Row> = None;
            for d in &s.disp_list {
                let fits = of(d) && free(d) && d.t.is_some_and(|t| t <= until);
                if fits && own.is_none_or(|o| d.t > o.t) {
                    own = Some(d);
                }
            }
            return own.map(|d| (d, "record"));
        }
        if let Some(tp) = p.t {
            for q in s.rows_of("precompact").iter().rev() {
                if !q.t.is_some_and(|t| t <= tp + 1.0 && tp - t <= JOIN_S) {
                    continue;
                }
                if let Some((_, d)) = by_nonce(word(q, "ci_nonce")).filter(|(_, d)| free(d)) {
                    return Some((d, "ci"));
                }
            }
        }
    }
    let ref_t = ref_t?;
    let precomputed = b.is_some_and(|b| has(b, "precomputed"));
    let mut best: Option<(&Row, f64)> = None;
    for d in &s.disp_list {
        let Some(t) =
            d.t.filter(|t| *t <= ref_t + 1.0 && ref_t - t <= JOIN_S && free(d))
        else {
            continue;
        };
        let gap = ref_t - t;
        if is(&d.v, "trigger", "precompute") == precomputed && best.is_none_or(|(_, g)| gap < g) {
            best = Some((d, gap));
        }
    }
    best.map(|(d, _)| (d, "time"))
}

/// The PostCompact-only records of earlier Stops (session state `ponly`): when the sweep lags behind the
/// hooks, the boundary of such a compaction is swept later and joins its record.
struct Earlier<'a> {
    list: Vec<(Val, bool)>,
    /// The nonce a boundary's uuid has in core's rows.
    nonces: HashMap<Vec<u8>, Vec<u8>>,
    posts: HashMap<Vec<u8>, &'a Row>,
}

impl<'a> Earlier<'a> {
    fn new(s: &'a Session, sess: &Val) -> Earlier<'a> {
        let whole = |r: &&Val| util::is_hash(r) && at(r, "k").is_some() && at(r, "id").is_some();
        let list = items(sess.get("ponly")).iter().filter(whole);
        let mut nonces = HashMap::new();
        for r in s.boundary.values().chain(s.rollup.values()) {
            if let (Some(uuid), Some(nonce)) = (text(r, "boundary_uuid"), text(r, "nonce")) {
                nonces.entry(uuid).or_insert(nonce);
            }
        }
        let posts = s.rows_of("postcompact").iter();
        Earlier {
            list: list.map(|r| (r.clone(), false)).collect(),
            nonces,
            posts: posts.map(|p| (pkey(p), p)).collect(),
        }
    }

    fn post(&self, record: &Val) -> Option<&'a Row> {
        self.posts.get(&io::word_at(record, "k")).copied()
    }

    /// `$find_ponly`: the record that is this boundary's; it is taken.
    fn find(&mut self, b: &Val) -> Option<Val> {
        let main = at(b, "actor").is_none_or(|a| io::text_of(a) == b"main");
        let own = |r: &Val| match part(r, &["a"]).as_deref() {
            None | Some(b"unattributed" | b"unknown") => true,
            Some(a) => (a == b"main") == main,
        };
        let c: Vec<usize> = (0..self.list.len())
            .filter(|i| {
                let (r, used) = &self.list[*i];
                !used && self.post(r).is_some() && own(r)
            })
            .collect();
        let nonce = text(b, "uuid").and_then(|u| self.nonces.get(&u));
        let by_nonce = nonce.and_then(|n| {
            let mut c = c.iter();
            c.find(|i| io::word_at(&self.list[**i].0, "n") == *n)
                .copied()
        });
        let found = by_nonce.or_else(|| {
            let t = epoch(b)?;
            let mut best: Option<(usize, f64)> = None;
            for i in c {
                let Some(at) = at(&self.list[i].0, "t").map(io::number) else {
                    continue;
                };
                let d = at - t;
                if (-1.0..=JOIN_S).contains(&d) && best.is_none_or(|(_, b)| d.abs() < b) {
                    best = Some((i, d.abs()));
                }
            }
            best.map(|(i, _)| i)
        })?;
        self.list[found].1 = true;
        Some(self.list[found].0.clone())
    }
}

/// rules.pm `build_compactions`. The boundaries get the joined fields, which their sweep rows keep.
pub fn build<'a>(
    ctx: &Ctx,
    s: &'a Session,
    sess: &mut Val,
    files: &mut [FileRes],
) -> Result<Vec<Compaction<'a>>, Die> {
    let mut done = Joined {
        posts: known(sess, "jp"),
        dispatches: known(sess, "jd"),
    };
    let mut earlier = Earlier::new(s, sess);
    let posts = s.rows_of("postcompact");
    let mut order: Vec<(usize, usize)> = files
        .iter()
        .enumerate()
        .flat_map(|(i, f)| (0..f.boundaries.len()).map(move |j| (i, j)))
        .collect();
    let when = |f: &[FileRes], (i, j): (usize, usize)| number(&f[i].boundaries[j], "ts_epoch");
    order.sort_by(|a, b| when(files, *a).total_cmp(&when(files, *b)));
    let mut out = Vec::new();
    for (i, j) in order {
        ctx.tick()?;
        let b = &mut files[i].boundaries[j];
        let mut p: Option<(&Row, f64)> = None;
        if let Some(t) = epoch(b) {
            for q in posts.iter().filter(|q| !done.posts.contains(&pkey(q))) {
                let Some(d) = q.t.map(|q| (q - t).abs()).filter(|d| *d <= JOIN_S) else {
                    continue;
                };
                if p.is_none_or(|(_, best)| d < best) {
                    p = Some((q, d));
                }
            }
        }
        let mut p = p.map(|(p, _)| p);
        let record = if p.is_none() { earlier.find(b) } else { None };
        if let Some(r) = &record {
            p = earlier.post(r);
        }
        let mut c = join(ctx, s, &mut done, Some(b), p, record.as_ref());
        c.place = Some((i, j));
        out.push(c);
    }
    let mut only = Vec::new();
    for p in posts {
        if done.posts.contains(&pkey(p)) || p.t.is_none_or(|t| ctx.now - t <= JOIN_S) {
            continue;
        }
        ctx.tick()?;
        let c = join(ctx, s, &mut done, None, Some(p), None);
        only.push(jsonc::map(vec![
            ("k", io::bstr(&pkey(p))),
            ("n", opt(c.d.and_then(|d| word(d, "nonce")).as_deref())),
            ("j", c.join.clone()),
            ("t", p.t.map_or(Val::Null, num)),
            ("a", c.actor.clone()),
            ("id", io::bstr(&c.id)),
        ]));
        out.push(c);
    }
    let unused = earlier.list.into_iter().filter(|(_, used)| !used);
    let mut keep: Vec<Val> = unused.map(|(r, _)| r).chain(only).collect();
    keep.iter_mut().for_each(|r| io::delete(r, "used"));
    last(&mut keep, PONLY_MAX);
    keep_list(sess, "ponly", keep);
    io::set(sess, "jp", kept(done.posts));
    io::set(sess, "jd", kept(done.dispatches));
    Ok(out)
}

/// `$mk`: one compaction of a boundary, a PostCompact row and perhaps an earlier Stop's record.
fn join<'a>(
    ctx: &Ctx,
    s: &'a Session,
    done: &mut Joined,
    b: Option<&mut Val>,
    p: Option<&'a Row>,
    record: Option<&Val>,
) -> Compaction<'a> {
    let (d, how) = match record {
        Some(r) => {
            let d = part(r, &["n"]).and_then(|n| s.disp.get(&n));
            (d, d.map_or(Val::Null, |_| get(r, "j")))
        }
        None => {
            let ref_t = match &b {
                Some(b) => epoch(b),
                None => p.and_then(|p| p.t),
            };
            let found = find_dispatch(s, &done.dispatches, p, ref_t, b.as_deref());
            if let Some((d, _)) = found {
                done.dispatches.insert(io::word_at(&d.v, "nonce"));
            }
            let how = found.map(|(_, how)| how);
            (found.map(|(d, _)| d), jsonc::opt_str(how))
        }
    };
    if let Some(p) = p {
        done.posts.insert(pkey(p));
    }
    let mut c = derive(ctx, s, b, p, d, how);
    if let Some(r) = record {
        c.id = io::word_at(r, "id");
        c.joined = true;
    }
    c
}

/// rules.pm `_derive`: what the compaction was: whose, by what, how it ended.
fn derive<'a>(
    ctx: &Ctx,
    s: &'a Session,
    b: Option<&mut Val>,
    p: Option<&'a Row>,
    d: Option<&'a Row>,
    join: Val,
) -> Compaction<'a> {
    let boundary = b.as_deref();
    let of_b = |k: &str| boundary.and_then(|b| at(b, k));
    let of_d = |k: &str| d.and_then(|d| at(&d.v, k));
    let d_is = |k: &str, w: &str| d.is_some_and(|d| is(&d.v, k, w));
    let p_is = |k: &str, w: &str| p.is_some_and(|p| is(&p.v, k, w));
    let found = p.and_then(|p| word(p, "nonce_found"));
    let agent = of_d("agent_id");
    // whose
    let mut actor = match (agent, boundary) {
        (Some(a), _) if p_is("scope_found", "sub") => a.clone(),
        (_, Some(b)) => get(b, "actor"),
        (Some(a), None) => a.clone(),
        _ if d_is("actor", "main") && d.is_some_and(is_mod) => jsonc::s("main"),
        _ => jsonc::s("unattributed"),
    };
    let own = match d {
        Some(d) => word(d, "nonce"),
        None => found.clone(),
    };
    let roll = own.as_ref().and_then(|n| s.rollup.get(n));
    // a reconcile's copy_attributed names the agent of a copy saved as `sub-unknown`; it never turns a
    // main compaction into a subagent's
    let id6 = roll.and_then(|r| part(r, &["id6"]));
    let id6 = id6.or_else(|| of_d("id6").map(io::text_of));
    let moved = id6.as_ref().and_then(|i| s.attributed.get(i));
    if let Some(a) = moved.and_then(|m| at(&m.v, "actor").filter(|a| util::plain(a).is_some()))
        && io::text_of(&actor) != b"main"
    {
        actor = a.clone();
    }
    let who = io::text_of(&actor);
    let main = who == b"main";
    let b_pre = boundary.is_some_and(|b| has(b, "precomputed"));
    let mut precompute = b_pre || d_is("trigger", "precompute");
    // by what
    let (trigger, source) = if d_is("channel", "mod-self") {
        (jsonc::s("plugin"), "dispatch")
    } else if let Some(t) = of_d("trigger").filter(|_| !d_is("channel", "classic")) {
        (t.clone(), "dispatch")
    } else if let Some(t) = of_b("boundary_trigger") {
        (t.clone(), "boundary")
    } else {
        (p.map_or(Val::Null, |p| get(&p.v, "trigger")), "postcompact")
    };
    let source = match trigger {
        Val::Null => Val::Null,
        _ => jsonc::s(source),
    };
    let nonce_match = d.is_some() && found.is_some() && found == own;
    let nonce = match d {
        Some(_) => own.clone().unwrap_or_default(),
        None => found
            .clone()
            .filter(|n| !n.is_empty() && n != b"0")
            .unwrap_or_else(|| b"none".to_vec()),
    };
    let channel = match (d, p) {
        (Some(d), _) => get(&d.v, "channel"),
        (None, Some(_)) => jsonc::s("none"),
        _ => Val::Null,
    };
    // how it ended: PostCompact's verdict, with what the sweep adds
    let mut verdict = p.and_then(|p| word(p, "verdict"));
    if verdict.as_deref() == Some(b"native") {
        // not the plugin's form: nothing in it to read again
    } else if b_pre {
        verdict = Some(b"stale".to_vec());
    } else if let Some(p) = p {
        let sub = p_is("scope_found", "sub");
        let leak = match who.as_slice() {
            b"main" => sub,
            b"unattributed" => false,
            _ => p_is("scope_found", "main") || number(&p.v, "main_headings") > 0.0 && !sub,
        };
        if leak {
            verdict = Some(b"scope-leak".to_vec());
        }
    }
    let key = jsonc::map(vec![
        ("session_id", opt(ctx.sid.as_deref())),
        ("actor", actor.clone()),
        ("compaction_seq", of_b("seq").cloned().unwrap_or(Val::Null)),
        ("nonce", io::bstr(&nonce)),
    ]);
    let id = match (boundary, p) {
        (Some(b), _) => util::join(&[b"b:", &part(b, &["uuid", "line"]).unwrap_or_default()]),
        (None, Some(p)) => util::join(&[b"p:", &pkey(p)]),
        _ => b"p:|".to_vec(),
    };
    // sizes: the swept boundary's, else the rollup row's
    let b_size = of_b("pre").cloned();
    let pre = b_size.or_else(|| roll.map(|r| get(r, "pre_tokens")));
    let pre = pre.unwrap_or(Val::Null);
    precompute |= boundary.is_none() && roll.is_some_and(|r| has(r, "precomputed"));
    let idle = roll.and_then(rollup_idle);
    let idle_source = roll.and_then(|r| at(r, "idle_source").filter(|v| util::plain(v).is_some()));
    let ref_t = match p {
        Some(p) => p.t,
        None => boundary.and_then(epoch),
    };
    let copy = copy_of(s, own.as_deref(), ref_t);
    // whether the mod was there
    let (mut bypass_suspected, mut mod_off) = (false, false);
    if let Some(p) = p {
        let near = |r: &Row| {
            let gap = p.t.zip(r.t).map(|(p, r)| p - r);
            is(&r.v, "channel", "mod-self") && gap.is_some_and(|g| (0.0..=JOIN_S).contains(&g))
        };
        if !d.is_some_and(is_mod) && !s.disp_list.iter().any(near) {
            let alive = has(&p.v, "mod_alive_this_turn");
            (bypass_suspected, mod_off) = (alive, !alive);
        }
    }
    let idle_source = idle_source.cloned().unwrap_or(Val::Null);
    let boundary_after = b.map(|b| {
        for (k, v) in [
            ("trigger", trigger.clone()),
            ("trigger_src", source),
            ("verdict", opt(verdict.as_deref())),
            ("nonce", io::bstr(&nonce)),
            ("nonce_match", Val::Bool(nonce_match)),
            ("channel", channel.clone()),
            ("join", join.clone()),
            ("attributed", actor.clone()),
            ("copy", io::bstr(&copy)),
            ("bypass_suspected", Val::Bool(bypass_suspected)),
            ("mod_off", Val::Bool(mod_off)),
            ("postcompact", Val::Bool(p.is_some())),
            ("idle", jsonc::opt_str(idle)),
            ("idle_source", idle_source),
        ] {
            io::set(b, k, v);
        }
        b.clone()
    });
    Compaction {
        place: None,
        b: boundary_after,
        p,
        d,
        join,
        id,
        joined: false,
        actor,
        main,
        precompute,
        trigger,
        nonce,
        channel,
        verdict,
        key,
        id6,
        pre,
        idle,
        ref_t,
        copy_bad: copy_bad(&copy),
        copy,
        bypass_suspected,
        mod_off,
    }
}

/// rules.pm `rollup_idle`: the row's idle as `true`, `false` or `unknown`.
pub fn rollup_idle(r: &Val) -> Option<&'static str> {
    match text(r, "idle")?.as_slice() {
        b"true" | b"1" => Some("true"),
        b"false" | b"0" => Some("false"),
        b"unknown" => Some("unknown"),
        _ => None,
    }
}

/// A true value of a dispatch record: 1 or `true`.
pub fn yes(v: &Val, key: &str) -> bool {
    matches!(text(v, key).as_deref(), Some(b"1" | b"true"))
}

/// rules.pm `idle_compaction`: the rollup's settled idle, Claude Code's own notice at the boundary, or the
/// dispatch's; a boundary without a dispatch of its own takes a main mod dispatch marked idle near it.
/// `b`: the boundary's time and its `idle_notice`.
pub fn idle_compaction(
    s: &Session,
    idle: Option<&[u8]>,
    b: Option<(Option<f64>, Option<&Val>)>,
    d: Option<&Row>,
) -> bool {
    let notice = b.and_then(|(_, n)| n).and_then(util::plain);
    if idle == Some(b"true") || notice.is_some_and(|n| n.b == b"notice" || n.b == b"return") {
        return true;
    }
    if let Some(d) = d {
        return yes(&d.v, "idle");
    }
    let Some(t) = b.and_then(|(t, _)| t) else {
        return false;
    };
    s.disp_list.iter().any(|d| {
        d.t.is_some_and(|at| at <= t + 1.0 && t - at <= JOIN_S)
            && is_mod(d)
            && at(&d.v, "agent_id").is_none()
            && !is(&d.v, "trigger", "precompute")
            && yes(&d.v, "idle")
    })
}

/// rules.pm `_pre_near`: a PreCompact or PostCompact row near this time; true for no time.
pub fn pre_near(s: &Session, t: Option<f64>) -> bool {
    let near = |r: &Row| t.is_none_or(|t| r.t.is_some_and(|r| (r - t).abs() <= JOIN_S));
    let mut rows = s
        .rows_of("precompact")
        .iter()
        .chain(s.rows_of("postcompact"));
    t.is_none() || rows.any(near)
}

/// rules.pm `observed_from`: the time of the session's first hook row.
pub fn observed_from(ctx: &Ctx) -> Option<f64> {
    let logs = (ctx.classic_log(), ctx.mod_log());
    sessions::first_row(Some(&ctx.sid_dir()), &[Some(&logs.0), Some(&logs.1)])
}

/// rules.pm `history_boundary`: a boundary from before the session's first hook row with no hook row or
/// dispatch of its own (`own`): the plugin never observed it.
pub fn history_boundary(t: Option<f64>, own: bool, observed: Option<f64>) -> bool {
    !own && t.zip(observed).is_some_and(|(t, o)| t < o)
}
