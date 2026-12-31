//! restart: what the parts of plugin/helper/lib/restart.pm share (the patterns of its values, its
//! files, the carry note `<watch>/<sid>/restart.json`) and what `ident` asks of it: the background
//! restarts that failed with nobody left in their session, read from the sessions' carry notes.
//!
//! The rest of restart.pm: `restart_launcher` (the launch folder), `restart_gate` (the gate),
//! `restart_note` (arm, set, claim, respawn-cancel). failed_bg's third argument, the notes reported
//! already, is `status`'s and is not here.

use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;

/// $PROTO: the launcher's file contract.
pub const PROTO: &str = "1";
/// $CLAIM_MAX_MS: a note still `sent` after this has failed.
pub const CLAIM_MAX_MS: i64 = 600_000;
/// $AFTERKILL_MS: a respawn's non-zero result counts once it is this old.
const AFTERKILL_MS: i64 = 60_000;
/// @MODES: the permission modes.
pub const MODES: [&str; 6] = [
    "acceptEdits",
    "auto",
    "bypassPermissions",
    "default",
    "dontAsk",
    "plan",
];
/// @EFFORTS.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
/// @C_KEYS: the carry note's keys, in the order they are written.
pub const C_KEYS: [&str; 13] = [
    "v",
    "route",
    "state",
    "sid",
    "nonce",
    "from",
    "to",
    "at",
    "exiting_at",
    "continue",
    "launch_token",
    "job_short",
    "load_id",
];

/// A failed restart as `ident` reports it: `to` is null when the note's is no version.
pub struct Failed {
    pub short: Val,
    pub to: Val,
    pub code: Val,
}

/// What failed_bg finds: the report, and what marks it.
pub struct Found {
    pub report: Failed,
    pub at: i64,
    dir: Vec<u8>,
    note: Val,
}

// ------------------------------------------------------------------ patterns (contract §4)

fn all(v: &[u8], len: std::ops::RangeInclusive<usize>, ok: impl Fn(u8) -> bool) -> bool {
    len.contains(&v.len()) && v.iter().all(|c| ok(*c))
}

fn hex(c: u8) -> bool {
    matches!(c, b'0'..=b'9' | b'a'..=b'f')
}

/// restart::is_sid: a UUID in lower case.
pub fn is_sid(v: &[u8]) -> bool {
    v.len() == 36
        && v.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => hex(*c),
        })
}

/// restart::is_hex16.
pub fn is_hex16(v: &[u8]) -> bool {
    all(v, 16..=16, hex)
}

/// A load's id: `\A[0-9a-f]{1,32}\z`.
pub fn is_load_id(v: &[u8]) -> bool {
    all(v, 1..=32, hex)
}

/// restart::is_ver: `N.N.N`, 32 characters at most.
pub fn is_ver(v: &[u8]) -> bool {
    let parts: Vec<&[u8]> = v.split(|&c| c == b'.').collect();
    let number = |p: &&[u8]| all(p, 1..=32, |c| c.is_ascii_digit());
    v.len() <= 32 && parts.len() == 3 && parts.iter().all(number)
}

/// restart::is_model: empty, or a name that cannot read as a flag.
pub fn is_model(v: &[u8]) -> bool {
    let ok = |c: u8| c.is_ascii_alphanumeric() || b"._:/[]-".contains(&c);
    v.is_empty() || (v[0] != b'-' && all(v, 1..=100, ok))
}

fn one_of(words: &[&str], v: &[u8]) -> bool {
    words.iter().any(|w| w.as_bytes() == v)
}

/// restart::is_effort: a level, or empty.
pub fn is_effort(v: &[u8]) -> bool {
    v.is_empty() || one_of(&EFFORTS, v)
}

/// restart::is_mode.
pub fn is_mode(v: &[u8]) -> bool {
    one_of(&MODES, v)
}

/// restart::is_short: a background job's short id.
pub fn is_short(v: &[u8]) -> bool {
    let ok = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-');
    v.first().is_some_and(u8::is_ascii_alphanumeric) && all(v, 1..=64, ok)
}

/// restart::is_ms: a time in milliseconds (`[1-9][0-9]{0,15}`), as its value.
pub fn ms(v: &[u8]) -> Option<i64> {
    let ok = v.first()? != &b'0' && all(v, 1..=16, |c| c.is_ascii_digit());
    ok.then(|| std::str::from_utf8(v).ok()?.parse().ok())?
}

/// `ms` of a decoded value.
pub fn ms_at(note: &Val, key: &str) -> Option<i64> {
    ms(&util::plain_at(note, key)?.b)
}

/// One of the patterns on a decoded value, which is no reference (`defined $v && !ref $v`).
pub fn fits(v: Option<&Val>, ok: fn(&[u8]) -> bool) -> bool {
    v.and_then(util::plain).is_some_and(|s| ok(&s.b))
}

/// restart::now_ms.
pub fn now_ms() -> i64 {
    (timefmt::now() * 1000.0) as i64
}

// ------------------------------------------------------------------ names and files

/// `s{(?<=.)/+\z}{}`: a path without the slashes at its end; the first character stays, and what
/// follows a newline.
pub fn no_slash(p: &[u8]) -> &[u8] {
    let n = p.iter().rposition(|c| *c != b'/').map_or(0, |i| i + 1);
    if n == p.len() {
        return p;
    }
    let kept = usize::from(n == 0 || p[n - 1] == b'\n');
    &p[..n + kept]
}

/// `$dir/<name>`.
pub fn in_dir(dir: &[u8], name: &str) -> Vec<u8> {
    util::join(&[dir, b"/", name.as_bytes()])
}

pub fn carry_path(dir: &[u8]) -> Vec<u8> {
    in_dir(dir, "restart.json")
}

/// restart::_json_file: a JSON object in a file of at most `max` bytes that is not a link.
pub fn json_file(path: &[u8], max: usize) -> Option<Val> {
    if fs::path(path).is_symlink() {
        return None;
    }
    let raw = fs::read_file(path, Some(max))?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// `$note->{key} // ''` as a string; None for a list or an object, which equals nothing.
pub fn text_at(note: &Val, key: &str) -> Option<PStr> {
    match note.get(key) {
        None | Some(Val::Null) => Some(PStr::ascii("")),
        Some(v) => util::scalar(v),
    }
}

/// `($note->{key} // '') eq <bytes>`.
pub fn is_at(note: &Val, key: &str, lit: &[u8]) -> bool {
    text_at(note, key).is_some_and(|s| util::eq(&s, &PStr::bytes(lit)))
}

/// restart::read_c: the carry note.
pub fn read_c(dir: &[u8]) -> Option<Val> {
    json_file(&carry_path(dir), 65536)
}

/// `$note->{key} = $v`.
pub fn put(note: &mut Val, key: &str, v: Val) {
    if let Val::Map(kv) = note {
        kv.retain(|(k, _)| !util::is(k, key));
        kv.push((PStr::ascii(key), v));
    }
}

/// A note's `state` and `at`, as every change writes them.
pub fn move_to(note: &mut Val, state: Val, at: i64) {
    put(note, "state", state);
    put(note, "at", Val::Num(Num::Iv(at)));
}

/// restart::write_c: the carry note, its keys alone, each as it was read.
pub fn write_c(dir: &[u8], note: &Val) -> Result<(), Died> {
    let value = |key: &str| match key {
        "v" => Val::Num(Num::Iv(1)),
        "continue" => Val::Bool(util::truthy(note.get(key))),
        _ => note.get(key).cloned().unwrap_or(Val::Null),
    };
    let o = jsonc::obj(C_KEYS.iter().map(|k| (*k, value(k))).collect());
    let mut line = jsonc::encode_bytes(&o);
    line.push(b'\n');
    util::write_atomic(&carry_path(dir), &line, 0o600)
}

// ------------------------------------------------------------------ after-kill scan

/// `($res->{rc} // 0) != 0`.
fn failed_rc(res: &Val) -> bool {
    match res.get("rc") {
        None | Some(Val::Null) => false,
        Some(Val::Str(s) | Val::NumStr(s)) => crate::lock::perl_numify(&s.b) != 0.0,
        Some(v) => crate::lock::perl_true(v),
    }
}

/// `$res->{code}` when it reads `[a-z_]{1,40}` (a JSON true or false does), else `not-confirmed`.
fn code_of(res: Option<&Val>) -> Val {
    let word = |v: &&Val| {
        util::scalar(v).is_some_and(|s| all(&s.b, 1..=40, |c| c.is_ascii_lowercase() || c == b'_'))
    };
    let code = res.and_then(|r| r.get("code")).filter(word);
    code.cloned().unwrap_or_else(|| jsonc::s("not-confirmed"))
}

/// restart::failed_bg: the background carry notes still `sent` past CLAIM_MAX_MS, or with a respawn
/// result of theirs that is not 0 and older than AFTERKILL_MS; the newest first. `reported` (`status`):
/// those reported already too, within REPORT_MS.
pub fn failed_bg(watch: Option<&[u8]>, now: i64, reported: bool) -> Vec<Found> {
    let Some(w) = watch.filter(|w| fs::path(w).is_dir()) else {
        return Vec::new();
    };
    let one = |sid: Vec<u8>| -> Option<Found> {
        let dir = util::join(&[w, b"/", &sid]);
        if !fs::path(&carry_path(&dir)).is_file() {
            return None;
        }
        let note = read_c(&dir)?;
        let own = text_at(&note, "sid").is_some_and(|s| s.b == sid);
        let told = reported && is_at(&note, "state", b"reported");
        if !own || !is_at(&note, "route", b"bg") || !(told || is_at(&note, "state", b"sent")) {
            return None;
        }
        let at = ms_at(&note, "at").unwrap_or(0);
        let same_nonce = |r: &Val| {
            let (a, b) = (text_at(r, "nonce"), text_at(&note, "nonce"));
            a.zip(b).is_some_and(|(a, b)| util::eq(&a, &b))
        };
        let res = json_file(&in_dir(&dir, "restart-respawn.json"), 4096).filter(same_nonce);
        let res_at = res.as_ref().and_then(|r| ms_at(r, "at"));
        let bad =
            res.as_ref().is_some_and(failed_rc) && res_at.is_some_and(|t| now - t >= AFTERKILL_MS);
        let counts = if told {
            now - at < super::restart_launcher::REPORT_MS
        } else {
            bad || now - at >= CLAIM_MAX_MS
        };
        if !counts {
            return None;
        }
        let kept =
            |key: &str, ok: fn(&[u8]) -> bool| note.get(key).filter(|v| fits(Some(v), ok)).cloned();
        let report = Failed {
            short: kept("job_short", is_short).unwrap_or_else(|| jsonc::s("job-unknown")),
            to: kept("to", is_ver).unwrap_or(Val::Null),
            code: code_of(res.as_ref()),
        };
        Some(Found {
            report,
            at: res_at.unwrap_or(at),
            dir,
            note,
        })
    };
    let sids = util::list_dir(w).into_iter().filter(|e| is_sid(e));
    let mut out: Vec<Found> = sids.filter_map(one).collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.at));
    out
}

/// restart::report_failed: the failures failed_bg finds, each marked `reported` in its note, so one
/// load reports it once. One whose note cannot be written is left out.
pub fn report_failed(watch: Option<&[u8]>, now: i64) -> Vec<Failed> {
    let mark = |mut f: Found| {
        move_to(&mut f.note, jsonc::s("reported"), now);
        write_c(&f.dir, &f.note).is_ok().then_some(f.report)
    };
    failed_bg(watch, now, false)
        .into_iter()
        .filter_map(mark)
        .collect()
}
