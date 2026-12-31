//! restart: what `ident` needs of plugin/helper/lib/restart.pm: the background restarts that failed
//! with nobody left in their session, read from the sessions' carry notes
//! (`<watch>/<sid>/restart.json`), and the note's own write.
//!
//! The rest of restart.pm (the launch folder, arming, the respawn) comes with the `restart` command.
//! failed_bg's third argument, the notes reported already, is `status`'s and is not here.

use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;

/// $CLAIM_MAX_MS: a note still `sent` after this has failed.
const CLAIM_MAX_MS: i64 = 600_000;
/// $AFTERKILL_MS: a respawn's non-zero result counts once it is this old.
const AFTERKILL_MS: i64 = 60_000;
/// @C_KEYS: the carry note's keys, in the order they are written.
const C_KEYS: [&str; 13] = [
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
struct Found {
    report: Failed,
    at: i64,
    dir: Vec<u8>,
    note: Val,
}

/// restart::is_sid: a UUID in lower case.
fn is_sid(v: &[u8]) -> bool {
    v.len() == 36
        && v.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => matches!(c, b'0'..=b'9' | b'a'..=b'f'),
        })
}

/// restart::is_ver: `N.N.N`, 32 characters at most.
fn is_ver(v: &Val) -> bool {
    util::plain(v).is_some_and(|s| {
        let parts: Vec<&[u8]> = s.b.split(|&c| c == b'.').collect();
        s.b.len() <= 32
            && parts.len() == 3
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.iter().all(u8::is_ascii_digit))
    })
}

/// restart::is_short: a background job's short id.
fn is_short(v: &Val) -> bool {
    util::plain(v).is_some_and(|s| {
        s.b.first().is_some_and(u8::is_ascii_alphanumeric)
            && s.b.len() <= 64
            && s.b
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
    })
}

/// restart::is_ms: a time in milliseconds (`[1-9][0-9]{0,15}`), and its value.
fn ms(v: Option<&Val>) -> Option<i64> {
    let s = util::plain(v?)?;
    let digits = s.b.first()? != &b'0' && s.b.len() <= 16 && s.b.iter().all(u8::is_ascii_digit);
    digits.then(|| std::str::from_utf8(&s.b).ok()?.parse().ok())?
}

/// restart::now_ms.
pub fn now_ms() -> i64 {
    (timefmt::now() * 1000.0) as i64
}

fn carry_path(dir: &[u8]) -> Vec<u8> {
    util::join(&[dir, b"/restart.json"])
}

/// restart::_json_file: a JSON object in a file of at most `max` bytes that is not a link.
pub(super) fn json_file(path: &[u8], max: usize) -> Option<Val> {
    if fs::path(path).is_symlink() {
        return None;
    }
    let raw = fs::read_file(path, Some(max))?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// `$note->{key} // ''` as a string; None for a list or an object, which equals nothing.
fn text_at(note: &Val, key: &str) -> Option<PStr> {
    match note.get(key) {
        None | Some(Val::Null) => Some(PStr::ascii("")),
        Some(v) => util::scalar(v),
    }
}

fn is_at(note: &Val, key: &str, lit: &str) -> bool {
    text_at(note, key).is_some_and(|s| util::is(&s, lit))
}

/// restart::write_c: the carry note with `state` and `at` new and every other key as it was read.
fn write_c(dir: &[u8], note: &Val, state: &str, at: i64) -> Result<(), Died> {
    let value = |key: &str| match key {
        "v" => Val::Num(Num::Iv(1)),
        "state" => jsonc::s(state),
        "at" => Val::Num(Num::Iv(at)),
        "continue" => Val::Bool(note.get(key).is_some_and(crate::lock::perl_true)),
        _ => note.get(key).cloned().unwrap_or(Val::Null),
    };
    let o = jsonc::obj(C_KEYS.iter().map(|k| (*k, value(k))).collect());
    let mut line = jsonc::encode_bytes(&o);
    line.push(b'\n');
    util::write_atomic(&carry_path(dir), &line, 0o600)
}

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
        util::scalar(v).is_some_and(|s| {
            (1..=40).contains(&s.b.len())
                && s.b.iter().all(|c| c.is_ascii_lowercase() || *c == b'_')
        })
    };
    let code = res.and_then(|r| r.get("code")).filter(word);
    code.cloned().unwrap_or_else(|| jsonc::s("not-confirmed"))
}

/// restart::failed_bg: the background carry notes still `sent` past CLAIM_MAX_MS, or with a respawn
/// result of theirs that is not 0 and older than AFTERKILL_MS; the newest first.
fn failed_bg(watch: Option<&[u8]>, now: i64) -> Vec<Found> {
    let Some(w) = watch.filter(|w| fs::path(w).is_dir()) else {
        return Vec::new();
    };
    let one = |sid: Vec<u8>| -> Option<Found> {
        let dir = util::join(&[w, b"/", &sid]);
        if !fs::path(&carry_path(&dir)).is_file() {
            return None;
        }
        let note = json_file(&carry_path(&dir), 65536)?;
        let own = text_at(&note, "sid").is_some_and(|s| s.b == sid);
        if !own || !is_at(&note, "route", "bg") || !is_at(&note, "state", "sent") {
            return None;
        }
        let at = ms(note.get("at")).unwrap_or(0);
        let same_nonce = |r: &Val| {
            let (a, b) = (text_at(r, "nonce"), text_at(&note, "nonce"));
            a.zip(b).is_some_and(|(a, b)| util::eq(&a, &b))
        };
        let res =
            json_file(&util::join(&[&dir, b"/restart-respawn.json"]), 4096).filter(same_nonce);
        let res_at = res.as_ref().and_then(|r| ms(r.get("at")));
        let bad =
            res.as_ref().is_some_and(failed_rc) && res_at.is_some_and(|t| now - t >= AFTERKILL_MS);
        if !bad && now - at < CLAIM_MAX_MS {
            return None;
        }
        let kept = |key: &str, ok: fn(&Val) -> bool| note.get(key).filter(|v| ok(v)).cloned();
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
    failed_bg(watch, now)
        .into_iter()
        .filter(|f| write_c(&f.dir, &f.note, "reported", now).is_ok())
        .map(|f| f.report)
        .collect()
}
