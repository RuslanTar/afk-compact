//! cachestate: the prompt cache's state file of a session (plugin/helper/lib/cachestate.pm), as far
//! as `log` writes it: `${XDG_STATE_HOME:-~/.local/state}/<plugin>/cache/<sid>.v1.json`, and the
//! fixed place itself (`base`, `put`), which the usage record shares.
//!
//! A write reads the file, changes it and renames a temp file over it; of two at once the last wins
//! and the next row heals it. Nothing is written inside a git work tree or a .planning folder.
//!
//! The reader is cache_report.rs, its renderer cache_bar.rs (`cache`). Not here: `on_start`, `on_end`
//! and the launcher shim's writer (cache_start.rs).

use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::rx::{Flags, Hay, Rx};
use crate::{args, secrets, sha, timefmt};
use std::io::Write;
use std::sync::OnceLock;

/// $MAX_BYTES: a larger state file is not read.
pub(super) const MAX_BYTES: usize = 65536;

/// %ROWS: the mod rows that change the state.
const ROWS: &[&str] = &[
    "keep_warm_start",
    "keep_warm_send",
    "keep_warm_ping",
    "keep_warm_wait",
    "keep_warm_stop",
    "compacted",
];

/// cachestate::base: `${XDG_STATE_HOME:-~/.local/state}/<plugin>`; None without an absolute home.
pub fn base(ctx: &Ctx) -> Option<Vec<u8>> {
    let root = match util::env("XDG_STATE_HOME").filter(|x| util::is_abs(x)) {
        Some(x) => x,
        None => {
            let h = fs::home();
            util::is_abs(&h).then(|| util::join(&[&h, b"/.local/state"]))?
        }
    };
    // Perl's join: a name outside ASCII makes the folder's bytes characters
    let dir = util::cat(&[&PStr::bytes(&root), &PStr::ascii("/"), &ctx.brand]);
    fs::clean_path(&dir.b, None)
}

/// cachestate::dir: the folder of the state files.
pub fn dir(ctx: &Ctx) -> Option<Vec<u8>> {
    Some(util::join(&[&base(ctx)?, b"/cache"]))
}

/// How long the state of a session that ended is kept.
pub const PRUNE_DAYS: i64 = 7;

/// A state file that `prune` may delete.
#[derive(Clone, Debug, PartialEq)]
pub struct Stale {
    pub path: Vec<u8>,
    pub bytes: u64,
    /// Whole seconds.
    pub mtime: i64,
}

/// `\A\..+\.v1\.json\.[0-9]+\.[0-9a-f]{4}\z`: a temp file of `put`.
fn is_temp(name: &[u8]) -> bool {
    let hex = |c: &u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
    let parts: Vec<&[u8]> = name.rsplitn(5, |&c| c == b'.').collect();
    let [end, pid, json, v1, head] = parts[..] else {
        return false;
    };
    let own = json == b"json" && v1 == b"v1" && head.len() > 1 && head[0] == b'.';
    let pid = !pid.is_empty() && pid.iter().all(u8::is_ascii_digit);
    own && pid && end.len() == 4 && end.iter().all(hex) && !head.contains(&b'\n')
}

/// cachestate::stale: the state files of sessions that ended more than [`PRUNE_DAYS`] days ago, or with no
/// end were not written for as long, and temp files as old.
pub fn stale(ctx: &Ctx, now: f64) -> Vec<Stale> {
    let Some(d) = dir(ctx) else { return Vec::new() };
    if !std::fs::symlink_metadata(fs::path(&d)).is_ok_and(|m| m.is_dir()) {
        return Vec::new();
    }
    let cut = now - PRUNE_DAYS as f64 * 86400.0;
    let one = |e: Vec<u8>| {
        let path = util::join(&[&d, b"/", &e]);
        let m = std::fs::symlink_metadata(fs::path(&path)).ok()?;
        let sid = e.strip_suffix(b".v1.json").filter(|s| sid_ok(s));
        if !m.is_file() || sid.is_none() && !is_temp(&e) {
            return None;
        }
        let p = PStr::bytes(&path);
        let mtime = crate::skills::sutil::mtime(&crate::skills::sutil::lstat(&p)?);
        let state = sid.and_then(|s| read_state(ctx, &path, s));
        let ended = state.and_then(|s| num(s.get("ended_at")));
        let bytes = m.len();
        (ended.unwrap_or(mtime as f64) < cut).then_some(Stale { path, bytes, mtime })
    };
    util::list_dir(&d).into_iter().filter_map(one).collect()
}

/// cachestate::sid_ok: a session id that is no placeholder.
pub fn sid_ok(sid: &[u8]) -> bool {
    args::valid_sid(sid) && !args::reserved_sid(sid)
}

/// cachestate::dir: the state files' folder.
pub fn dir(ctx: &Ctx) -> Option<Vec<u8>> {
    Some(util::join(&[&base(ctx)?, b"/cache"]))
}

/// cachestate::shim_path: the launcher shim with a stable path.
pub fn shim_path(ctx: &Ctx) -> Option<PStr> {
    let base = PStr::bytes(&base(ctx)?);
    let name = [&PStr::ascii("/bin/"), &ctx.brand, &PStr::ascii("-store")];
    Some(util::cat(&[&base, &util::cat(&name)]))
}

pub(super) fn file(ctx: &Ctx, sid: &[u8]) -> Option<Vec<u8>> {
    if !sid_ok(sid) {
        return None;
    }
    Some(util::join(&[&dir(ctx)?, b"/", sid, b".v1.json"]))
}

/// cachestate::_num: the value of a plain number or of a text like one (no exponent).
pub(super) fn number(v: Option<&Val>) -> Option<Num> {
    decimal(v?, false)
}

/// `0 + $v` when `"$v"` is `-?[0-9]+(\.[0-9]+)?`, with `exp` also with an exponent.
pub(crate) fn decimal(v: &Val, exp: bool) -> Option<Num> {
    let text = util::plain(v)?;
    let t = std::str::from_utf8(&text.b).ok()?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let (mantissa, power) = match t.split_once(['e', 'E']) {
        Some((m, p)) if exp => (m, Some(p)),
        Some(_) => return None,
        None => (t, None),
    };
    let m = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let (whole, part) = match m.split_once('.') {
        Some((w, p)) => (w, Some(p)),
        None => (m, None),
    };
    let sign = |p: &str| p.strip_prefix(['+', '-']).map_or(digits(p), digits);
    if !digits(whole) || !part.is_none_or(digits) || !power.is_none_or(sign) {
        return None;
    }
    Some(match v {
        Val::Num(n) => *n,
        _ => jsonc::perl_num_from_literal(t),
    })
}

pub(crate) fn float(n: Num) -> f64 {
    match n {
        Num::Iv(i) => i as f64,
        Num::Uv(u) => u as f64,
        Num::Nv(f) => f,
    }
}

/// util::parse_iso of a text; in a character string every script's digits are digits.
pub(super) fn epoch(t: &PStr) -> Option<f64> {
    static DIGIT: OnceLock<Rx> = OnceLock::new();
    let digit = |c: char| {
        let rx = || Rx::new(&PStr::ascii(r"\d"), Flags::default()).expect("a class");
        let one = PStr::chars(c.encode_utf8(&mut [0; 4]));
        c.is_ascii_digit()
            || !c.is_ascii()
                && DIGIT
                    .get_or_init(rx)
                    .is_match(&Hay::new(&one))
                    .unwrap_or(false)
    };
    let s = std::str::from_utf8(&t.b).ok()?;
    if t.utf8 {
        timefmt::parse_iso_by(s, &digit)
    } else {
        timefmt::parse_iso(s)
    }
}

/// `_num` as a float.
fn num(v: Option<&Val>) -> Option<f64> {
    number(v).map(float)
}

/// cachestate::_t: epoch seconds kept to the millisecond, `0 + sprintf('%.3f', $v)`.
pub(super) fn ms(v: f64) -> Num {
    jsonc::nv_add_zero(format!("{v:.3}").parse().unwrap_or(f64::NAN))
}

pub(super) fn time(v: f64) -> Val {
    Val::Num(ms(v))
}

/// cachestate::_safe: false when the folder, as given or through its links, lies in a git work tree
/// or a .planning folder (an entry `.git` or `.planning` at or above it).
fn safe(dir: &[u8]) -> bool {
    let forms = [Some(dir.to_vec()), fs::real_path(dir)];
    forms.into_iter().flatten().all(|p| {
        if !util::is_abs(&p) {
            return true;
        }
        let low = util::join(&[&p, b"/"]).to_ascii_lowercase();
        if low.windows(11).any(|w| w == b"/.planning/") {
            return false;
        }
        let has = |t: &[u8], name: &[u8]| fs::path(&util::join(&[t, name])).exists();
        let mut t = p;
        for _ in 0..64 {
            if has(&t, b"/.git") || has(&t, b"/.planning") {
                return false;
            }
            if t == b"/" || t.is_empty() {
                break;
            }
            t = fs::dirname(&t);
        }
        true
    })
}

/// cachestate::_put: a temp file in the same folder renamed over the path; true when written.
pub fn put(path: &[u8], bytes: &[u8], mode: u32) -> bool {
    let dir = fs::dirname(path);
    if !safe(&dir) || fs::mkdir_p(&dir).is_err() {
        return false;
    }
    let own = format!(".{}.{}", std::process::id(), sha::rand_hex(4));
    let tmp = util::join(&[&dir, b"/.", &fs::basename(path), own.as_bytes()]);
    let (tmp, dst) = (fs::path(&tmp), fs::path(path));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode);
    }
    let Ok(mut f) = o.open(&tmp) else {
        return false;
    };
    let token = crate::exit::register(crate::exit::Cleanup::RemoveFile(tmp.clone()));
    let wrote = f.write_all(bytes).is_ok();
    // a write the system reports only now failed too
    let wrote = crate::lock::close(f).is_ok() && wrote;
    let done = wrote && {
        util::set_mode(&tmp, mode);
        let mv = || std::fs::rename(&tmp, &dst).is_ok();
        // a rename over a file fails on some systems: the old one goes first
        mv() || (!dst.is_dir() && std::fs::remove_file(&dst).is_ok() && mv())
    };
    if !done {
        let _ = std::fs::remove_file(&tmp);
    }
    let _ = crate::exit::unregister(token);
    done
}

// ------------------------------------------------------------------ a Perl hash

pub(super) fn get<'a>(h: &'a Val, key: &str) -> Option<&'a Val> {
    h.get(key).filter(|v| **v != Val::Null)
}

pub(super) fn set(h: &mut Val, key: &str, v: Val) {
    if let Val::Map(kv) = h {
        match kv.iter_mut().find(|(k, _)| util::is(k, key)) {
            Some(slot) => slot.1 = v,
            None => kv.push((PStr::ascii(key), v)),
        }
    }
}

pub(super) fn delete(h: &mut Val, key: &str) {
    if let Val::Map(kv) = h {
        kv.retain(|(k, _)| !util::is(k, key));
    }
}

/// A text that Perl compares as a number is printed as one after that (jsonc.rs `Val::NumStr`).
fn compared(h: &mut Val, key: &str) {
    if let Some(Val::Str(p)) = h.get(key) {
        let p = p.clone();
        set(h, key, Val::NumStr(p));
    }
}

/// `_num($h->{key})`, for a comparison with the value itself.
fn stamp(h: &mut Val, key: &str) -> Option<f64> {
    let n = num(h.get(key))?;
    compared(h, key);
    Some(n)
}

// ------------------------------------------------------------------ the state

pub(super) fn schema(ctx: &Ctx) -> PStr {
    util::cat(&[&ctx.brand, &PStr::ascii("-cache-state/v1")])
}

/// `($j->{key} // '') eq $text`
pub(super) fn says(j: &Val, key: &str, text: &PStr) -> bool {
    let have = get(j, key).map_or(Some(PStr::ascii("")), util::scalar);
    have.is_some_and(|h| util::eq(&h, text))
}

/// A file of at most `max` bytes as a JSON object.
pub(super) fn read_object(path: &[u8], max: usize) -> Option<Val> {
    let raw = fs::read_file(path, Some(max + 1)).filter(|r| r.len() <= max)?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// cachestate::read_state: None for a file that is missing, torn, or another schema's or session's.
pub(super) fn read_state(ctx: &Ctx, path: &[u8], sid: &[u8]) -> Option<Val> {
    let j = read_object(path, MAX_BYTES)?;
    (says(&j, "schema", &schema(ctx)) && says(&j, "sid", &PStr::bytes(sid))).then_some(j)
}

/// The session's state; None as for `read_state`, or when it has no place.
pub(super) fn state_of(ctx: &Ctx, sid: &[u8]) -> Option<Val> {
    read_state(ctx, &file(ctx, sid)?, sid)
}

/// $PRUNE_DAYS.
const PRUNE_DAYS: f64 = 7.0;

/// A file `stale` names.
#[derive(Clone, Debug, PartialEq)]
pub struct Stale {
    pub path: Vec<u8>,
    pub bytes: u64,
    pub mtime: i64,
}

/// cachestate::stale: the state files of sessions that ended more than PRUNE_DAYS ago, those with no
/// end not written for as long, unreadable ones and temp files by the same age (`prune`).
pub fn stale(ctx: &Ctx, now: f64) -> Vec<Stale> {
    let Some(d) = dir(ctx) else { return Vec::new() };
    let at = fs::path(&d);
    if at.is_symlink() || !at.is_dir() {
        return Vec::new();
    }
    let cut = now - PRUNE_DAYS * 86400.0;
    let one = |e: Vec<u8>| {
        let path = util::join(&[&d, b"/", &e]);
        let st = std::fs::symlink_metadata(fs::path(&path)).ok()?;
        if !st.is_file() {
            return None;
        }
        let mtime = match st.modified().ok()?.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            // a time before 1970, rounded down as stat has it
            Err(e) => -(e.duration().as_secs_f64().ceil() as i64),
        };
        let when = match e.strip_suffix(b".v1.json").filter(|s| sid_ok(s)) {
            Some(sid) => {
                let end = read_state(ctx, &path, sid).and_then(|s| num(s.get("ended_at")));
                end.unwrap_or(mtime as f64)
            }
            None if is_temp(&e) => mtime as f64,
            None => return None,
        };
        let bytes = st.len();
        (when < cut).then_some(Stale { path, bytes, mtime })
    };
    util::list_dir(&d).into_iter().filter_map(one).collect()
}

/// A temp file of `put`: `.<name>.v1.json.<pid>.<4 hex>`.
fn is_temp(name: &[u8]) -> bool {
    let mut parts = name.rsplitn(3, |c| *c == b'.');
    let (Some(end), Some(pid), Some(lead)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let hex = |c: &u8| c.is_ascii_digit() || (b'a'..=b'f').contains(c);
    let lead = lead.strip_prefix(b".");
    let own = lead.and_then(|l| l.strip_suffix(b".v1.json"));
    end.len() == 4
        && end.iter().all(hex)
        && !pid.is_empty()
        && pid.iter().all(u8::is_ascii_digit)
        && own.is_some_and(|o| !o.is_empty() && !o.contains(&b'\n'))
}

/// cachestate::note_rows: the main rows of keep-warm and compaction of one `log` call. A row older
/// than what the state holds changes nothing in it.
pub fn note_rows(ctx: &Ctx, sid: &[u8], rows: &[Val]) {
    let counts = |r: &&Val| {
        let ev = util::plain_at(r, "ev");
        ev.is_some_and(|e| ROWS.iter().any(|n| util::is(&e, n)))
            && (get(r, "actor").is_none() || says(r, "actor", &PStr::ascii("main")))
    };
    let rows: Vec<&Val> = rows.iter().filter(counts).collect();
    if rows.is_empty() {
        return;
    }
    let Some(path) = file(ctx, sid) else { return };
    let mut s = read_state(ctx, &path, sid).unwrap_or_else(|| {
        jsonc::map(vec![
            ("schema", Val::Str(schema(ctx))),
            ("sid", Val::Str(PStr::bytes(sid))),
        ])
    });
    let mut changed = false;
    for r in rows {
        changed |= apply(&mut s, r);
    }
    if !changed {
        return;
    }
    set(&mut s, "updated_at", time(timefmt::now()));
    let mut line = jsonc::encode_bytes(&s);
    line.push(b'\n');
    put(&path, &line, 0o600);
}

/// cachestate::_same_gap: the row's gap starts where the state's does.
fn same_gap(kw: &mut Val, gs: f64) -> bool {
    let Some(at) = get(kw, "gap_start") else {
        return false;
    };
    if matches!(at, Val::Arr(_) | Val::Obj(_) | Val::Map(_)) {
        return false;
    }
    let at = secrets::numeric(at).unwrap_or(0.0);
    compared(kw, "gap_start");
    (at - gs).abs() <= 3.0
}

/// A word of the row as `[class]{1,40}`, else the default.
fn token(r: &Val, key: &str, digits: bool, default: &str) -> Val {
    let ok = |c: &u8| c.is_ascii_lowercase() || *c == b'-' || (digits && c.is_ascii_digit());
    let word = util::plain_at(r, key);
    if !word.is_some_and(|w| (1..=40).contains(&w.b.len()) && w.b.iter().all(ok)) {
        return jsonc::s(default);
    }
    r.get(key).cloned().unwrap_or(Val::Null)
}

/// cachestate::_apply: one row into the state; true when it changed.
fn apply(s: &mut Val, r: &Val) -> bool {
    let ts = util::plain_at(r, "ts").unwrap_or_else(|| PStr::ascii(""));
    let Some(t) = epoch(&ts) else { return false };
    let mut ch = false;
    // a row after the session's end: it runs again
    if stamp(s, "ended_at").is_some_and(|end| t > end) {
        delete(s, "ended_at");
        ch = true;
    }
    let ev = util::plain_at(r, "ev").map_or(Vec::new(), |e| e.b);
    if ev == b"compacted" {
        // one a hook skipped did not run
        if get(r, "skip").is_some() || stamp(s, "compacted_at").is_some_and(|c| t <= c) {
            return ch;
        }
        set(s, "compacted_at", time(t));
        return true;
    }
    let mut kw = s.get("keep_warm").filter(|k| util::is_hash(k)).cloned();
    if let Some(k) = &mut kw {
        // out of order (two writers): older than the gap's latest row
        let old = stamp(k, "last_at").is_some_and(|last| t < last);
        if old {
            set(s, "keep_warm", k.clone());
            return ch;
        }
    }
    let changed = gap(&mut kw, r, &ev, t);
    if let Some(k) = kw {
        set(s, "keep_warm", k);
    }
    ch || changed
}

/// The rows of a keep-warm gap; `kw`: the state's.
fn gap(kw: &mut Option<Val>, r: &Val, ev: &[u8], t: f64) -> bool {
    let gap = num(r.get("gap_s")).unwrap_or(0.0);
    let zero = || Val::Num(Num::Iv(0));
    let or_null = |n: Option<Num>| n.map_or(Val::Null, Val::Num);
    let mut same = |gs: f64| kw.as_mut().is_some_and(|k| same_gap(k, gs));
    match ev {
        b"keep_warm_start" => {
            let gs = t - gap;
            let mut k = jsonc::map(vec![
                ("started_at", time(t)),
                ("gap_start", time(gs)),
                ("hours", or_null(number(r.get("hours")))),
                ("n", zero()),
                ("warm_at", time(gs)),
                ("result", Val::Null),
                ("stop", Val::Null),
                ("last_at", time(t)),
            ]);
            if let Some(p) = number(r.get("ping_s")).filter(|p| float(*p) >= 1.0) {
                set(&mut k, "ping_s", Val::Num(whole(p)));
            }
            *kw = Some(k);
            true
        }
        b"keep_warm_ping" => {
            // the row is written after the fork: it started ms before
            let start = t - num(r.get("ms")).unwrap_or(0.0) / 1000.0;
            let gs = start - gap;
            if !same(gs) {
                *kw = Some(jsonc::map(vec![
                    ("started_at", Val::Null),
                    ("gap_start", time(gs)),
                    ("hours", Val::Null),
                    ("n", zero()),
                    ("warm_at", time(gs)),
                    ("stop", Val::Null),
                ]));
            }
            let Some(k) = kw else { return false };
            let res = token(r, "result", false, "error");
            let n = number(r.get("n")).map(Val::Num);
            let n = n.or_else(|| get(k, "n").cloned()).unwrap_or_else(zero);
            let is = |w: &str| matches!(&res, Val::Str(p) if util::is(p, w));
            let (warm, miss) = (is("warm"), is("fork-miss"));
            set(k, "n", n);
            set(k, "result", res);
            set(k, "last_at", time(t));
            delete(k, "sent_at");
            let ping = || Val::Arr(vec![time(start), time(t)]);
            if warm {
                set(k, "warm_at", time(start));
                delete(k, "next_at");
                set(k, "warm_ping", ping());
            }
            if miss {
                set(k, "miss_ping", ping());
            }
            true
        }
        b"keep_warm_send" => {
            if !same(t - gap) {
                return false;
            }
            let Some(k) = kw else { return false };
            set(k, "sent_at", time(t));
            set(k, "last_at", time(t));
            true
        }
        b"keep_warm_wait" => {
            let same = same(t - gap);
            let next = num(r.get("next_s")).filter(|n| same && *n >= 0.0);
            let (Some(n), Some(k)) = (next, kw) else {
                return false;
            };
            set(k, "next_at", time(t + n));
            set(k, "last_at", time(t));
            true
        }
        _ => {
            let same = same(t - gap);
            stop(kw, r, t, t - gap, same);
            true
        }
    }
}

/// A keep_warm_stop row; one with no start before it, a gap keep-warm refused, is a gap of its own.
fn stop(kw: &mut Option<Val>, r: &Val, t: f64, gs: f64, same: bool) {
    let old = kw.take();
    let ours = old.as_ref().filter(|_| same);
    let why = token(r, "why", true, "other");
    let kept = ours.and_then(|k| get(k, "n")).cloned();
    let mut pings = number(r.get("pings"))
        .map(Val::Num)
        .or(kept)
        .unwrap_or(Val::Num(Num::Iv(0)));
    let mut refused = get(r, "refused") == Some(&Val::Bool(true));
    let started = ours.is_some_and(|k| get(k, "started_at").is_some());
    if !refused && !started && matches!(&why, Val::Str(w) if util::is(w, "no-idle-path")) {
        refused = secrets::numeric(&pings) == Some(0.0)
            && !matches!(pings, Val::Arr(_) | Val::Obj(_) | Val::Map(_));
        if let Val::Str(p) = pings {
            pings = Val::NumStr(p);
        }
    }
    let mut k = match old {
        Some(k) if same => k,
        old => {
            let mut k = jsonc::map(vec![
                ("started_at", Val::Null),
                ("gap_start", time(gs)),
                ("hours", Val::Null),
                ("n", Val::Num(Num::Iv(0))),
                ("warm_at", time(gs)),
            ]);
            // a refused gap sent no ping: the cache is the one the earlier gap left
            for key in ["warm_ping", "miss_ping"] {
                let ping = old.as_ref().filter(|_| refused).and_then(|o| o.get(key));
                if let Some(p @ Val::Arr(_)) = ping {
                    set(&mut k, key, p.clone());
                }
            }
            k
        }
    };
    let mut end = jsonc::map(vec![("why", why), ("pings", pings), ("at", time(t))]);
    if refused {
        set(&mut end, "refused", Val::Bool(true));
    }
    set(&mut k, "stop", end);
    delete(&mut k, "sent_at");
    set(&mut k, "last_at", time(t));
    *kw = Some(k);
}

/// Perl's `int`: an integer wherever one holds the value.
pub(super) fn whole(n: Num) -> Num {
    const IV_END: f64 = 9_223_372_036_854_775_808.0;
    match n {
        Num::Nv(f) if f > -IV_END && f < IV_END => Num::Iv(f as i64),
        Num::Nv(f) if (IV_END..2.0 * IV_END).contains(&f) => Num::Uv(f as u64),
        Num::Nv(f) => Num::Nv(f.trunc()),
        n => n,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_reads_what_the_perl_patterns_read() {
        let d = |json: &str, exp: bool| {
            let v = jsonc::decode(json.as_bytes()).unwrap();
            decimal(&v, exp).map(jsonc::fmt_num)
        };
        for (json, plain, exp) in [
            ("12", Some("12"), Some("12")),
            ("-1.50", Some("-1.5"), Some("-1.5")),
            ("\"007\"", Some("7"), Some("7")),
            ("\"1.5e2\"", None, Some("150")),
            ("\"1e+2\"", None, Some("100")),
            ("1e30", None, Some("1e+30")),
            ("1e400", None, None),
            ("\"1.\"", None, None),
            ("\".5\"", None, None),
            ("\"+1\"", None, None),
            ("\"1\\n\"", None, None),
            ("\"\"", None, None),
            ("\"1e\"", None, None),
            ("true", None, None),
            ("[1]", None, None),
        ] {
            assert_eq!(d(json, false).as_deref(), plain, "{json}");
            assert_eq!(d(json, true).as_deref(), exp, "{json} exp");
        }
    }

    #[test]
    fn a_whole_number_is_an_integer_as_far_as_one_goes() {
        let w = |f: f64| jsonc::fmt_num(whole(Num::Nv(f)));
        for (f, want) in [
            (0.9, "0"),
            (-0.9, "0"),
            (-1.5, "-1"),
            (1e16, "10000000000000000"),
            (-1e16, "-10000000000000000"),
            (9.3e18, "9300000000000000000"),
            (1.5e19, "15000000000000000000"),
            (1.9e19, "1.9e+19"),
            (-9.3e18, "-9.3e+18"),
            (f64::INFINITY, "Inf"),
        ] {
            assert_eq!(w(f), want);
        }
    }

    #[test]
    fn temp_files_by_their_name() {
        for name in [".a.v1.json.1.00ff", "..v1.json.v1.json.12.abcd"] {
            assert!(is_temp(name.as_bytes()), "{name}");
        }
        for name in [
            "a.v1.json.1.00ff",
            "..v1.json.1.00ff",
            ".a.v1.json.1.00fg",
            ".a.v1.json.1.00f",
            ".a.v1.json..00ff",
            ".a.v1.json.1x.00ff",
            ".a.v2.json.1.00ff",
        ] {
            assert!(!is_temp(name.as_bytes()), "{name}");
        }
    }

    #[test]
    fn a_time_is_kept_to_the_millisecond() {
        let t = |v: f64| jsonc::fmt_num(ms(v));
        assert_eq!(t(1_792_584_312.345), "1792584312.345");
        assert_eq!(t(1_792_584_312.0), "1792584312");
        assert_eq!(t(1.0004), "1");
        assert_eq!(t(-0.0001), "0");
    }
}
