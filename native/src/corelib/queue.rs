//! Part of plugin/helper/lib/queue.pm: `add` and what it asks of the caps cache (`caps_path`,
//! `_caps_key`, `caps_get`, `caps_put` of an `add` verdict, `add_supported`). `call`, `lane`, the
//! modes, `must_exist` and caps_put's `commands` belong to the slices that list the queue.
//!
//! The cache `<watch>/queue-caps.json` is one object keyed by the program's path, mtime and size.
//! It is written whole by a rename, with no lock, as in Perl: of two writers at once the last one's
//! file stays, and what it says is only whether the program has an `add`.

use super::rc::RunCtx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::proc::run::{self, Opts};
use crate::timefmt;
use std::ffi::OsString;

/// queue.pm's $ADD_SCHEMA.
pub const ADD_SCHEMA: &str = "queue-add/v1";
/// queue.pm's $ADD_MAX: a draft's bytes, as read and as sent.
pub const ADD_MAX: usize = 4096;
/// queue.pm's $CAPS_TTL_S: how long a kept `add` verdict counts.
const CAPS_TTL_S: f64 = 24.0 * 3600.0;
/// `add`'s cap on what the program prints.
const ADD_OUT_MAX: usize = 64 * 1024;

pub(crate) fn caps_path(rc: &RunCtx) -> Option<Vec<u8>> {
    Some(util::join(&[rc.watch()?, b"/queue-caps.json"]))
}

/// queue::_caps_key: `<path>|<mtime>|<size>`, None for a program that is gone.
pub(crate) fn caps_key(cmd: &PStr) -> Option<PStr> {
    let m = std::fs::metadata(fs::path(&cmd.b)).ok()?;
    let end = PStr::ascii(&format!("|{}|{}", mtime(&m), m.len()));
    Some(util::cat(&[cmd, &end]))
}

/// `(stat)[9]`: whole seconds.
#[cfg(unix)]
fn mtime(m: &std::fs::Metadata) -> i64 {
    std::os::unix::fs::MetadataExt::mtime(m)
}

#[cfg(windows)]
fn mtime(m: &std::fs::Metadata) -> i64 {
    timefmt::filetime_to_epoch(std::os::windows::fs::MetadataExt::last_write_time(m))
}

/// The cache's object for this program, or None. A key is compared as characters: that of a path
/// with a byte past 0x7f was written as bytes and is read back as characters, so it is never found,
/// as in Perl.
pub(crate) fn caps_entry(file: &[u8], key: &PStr) -> Option<Vec<(PStr, Val)>> {
    let Val::Map(all) = jsonc::decode(&fs::read_file(file, None)?).ok()? else {
        return None;
    };
    let (_, v) = all.into_iter().find(|(k, _)| util::eq(k, key))?;
    match v {
        Val::Map(e) => Some(e),
        _ => None,
    }
}

/// Perl's truth of a decoded value.
pub fn truthy(v: &Val) -> bool {
    match v {
        Val::Null => false,
        Val::Bool(b) => *b,
        Val::Arr(_) | Val::Obj(_) | Val::Map(_) => true,
        _ => util::plain(v).is_some_and(|p| !p.b.is_empty() && p.b != b"0"),
    }
}

/// `($v // '') eq <literal>`.
pub(crate) fn says(v: Option<&Val>, lit: &str) -> bool {
    v.and_then(util::scalar).is_some_and(|p| util::is(&p, lit))
}

/// queue::add_supported over queue::caps_get: false when the cache says the program has no `add`: a
/// verdict of the last 24 hours, or a list reply without `add` among its commands.
pub fn add_supported(rc: &RunCtx, cmd: &PStr) -> bool {
    let entry = caps_path(rc)
        .zip(caps_key(cmd))
        .and_then(|(f, k)| caps_entry(&f, &k));
    let Some(e) = entry.map(Val::Map) else {
        return true;
    };
    let since = e
        .get("add_ts")
        .and_then(util::scalar)
        .and_then(|t| super::cachestate::epoch(&t))
        .unwrap_or(0.0);
    if says(e.get("add"), "unsupported") && timefmt::now() - since <= CAPS_TTL_S {
        return false;
    }
    let commands = match e.get("commands") {
        Some(Val::Arr(a)) => a.as_slice(),
        _ => &[],
    };
    !e.get("listed").is_some_and(truthy) || commands.iter().any(|c| says(Some(c), "add"))
}

/// queue::caps_put of the verdict that the program has no `add`: what the cache knows of this
/// program stays, other programs' entries go.
pub fn put_unsupported(rc: &RunCtx, cmd: &PStr) -> Result<(), Died> {
    let Some((file, key)) = caps_path(rc).zip(caps_key(cmd)) else {
        return Ok(());
    };
    let mut e = caps_entry(&file, &key).unwrap_or_default();
    e.retain(|(k, _)| !util::is(k, "add") && !util::is(k, "add_ts"));
    let ts = timefmt::iso(timefmt::now(), false);
    e.push((PStr::ascii("add"), jsonc::s("unsupported")));
    e.push((PStr::ascii("add_ts"), jsonc::s(&ts)));
    let mut b = jsonc::encode_bytes(&Val::Map(vec![(key, Val::Map(e))]));
    b.push(b'\n');
    util::write_atomic(&file, &b, 0o600)
}

/// queue::add's answer: `queued`, `exists`, `unsupported`, `held`, `no-lane`, `invalid`, `error` or
/// `timeout`; the id for the first two.
#[derive(Clone, Debug, PartialEq)]
pub struct Added {
    pub result: &'static str,
    pub id: Option<Val>,
    pub exit: i32,
}

/// `[A-Za-z0-9._:\/-]{1,128}`.
fn id_ok(id: &PStr) -> bool {
    (1..=128).contains(&id.b.len())
        && id
            .b
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || b"._:/-".contains(c))
}

/// queue::add: `<cmd> add --json --session <sid> --client-id <cid> [--lane-name <name>]` with the
/// draft on stdin. `prog`: the word that starts the program (`run::configured`).
pub fn add(
    prog: OsString,
    sid: &[u8],
    cid: &str,
    lane_name: Option<&str>,
    json: Vec<u8>,
    budget_ms: u64,
) -> Added {
    let mut argv: Vec<OsString> = vec![
        prog,
        "add".into(),
        "--json".into(),
        "--session".into(),
        util::os_word(sid),
        "--client-id".into(),
        cid.into(),
    ];
    if let Some(n) = lane_name.filter(|n| !n.is_empty()) {
        argv.push("--lane-name".into());
        argv.push(n.into());
    }
    util::trace("queue_cmd");
    // the user's own values, which the launcher took out of the helper's environment
    let own = [
        ("PERL5LIB", "STORE_ORIG_PERL5LIB"),
        ("PERLLIB", "STORE_ORIG_PERLLIB"),
    ];
    let env: Vec<(OsString, Option<OsString>)> = own
        .into_iter()
        .filter_map(|(name, kept)| {
            let v = crate::seams::env(kept).filter(|v| !v.is_empty())?;
            Some((name.into(), Some(v)))
        })
        .collect();
    let r = run::run(
        &argv,
        &Opts {
            timeout_ms: budget_ms,
            stdin: Some(json),
            env,
            max_out: ADD_OUT_MAX,
            ..Opts::default()
        },
    );
    if r.timed_out {
        return Added {
            result: "timeout",
            id: None,
            exit: r.exit,
        };
    }
    let (result, id) = read_add(r.exit, &util::text(&r.out));
    Added {
        result,
        id,
        exit: r.exit,
    }
}

/// What `add` makes of the program's exit code and output.
fn read_add(exit: i32, out: &PStr) -> (&'static str, Option<Val>) {
    let lines = || {
        util::split(&out.b, b'\n').into_iter().map(|l| PStr {
            b: l.to_vec(),
            utf8: out.utf8,
        })
    };
    match exit {
        0 => {
            let line = lines().find(util::has_nonspace);
            let j = line.and_then(|l| jsonc::decode_str(&l).ok());
            let j = j.filter(util::is_hash).unwrap_or(Val::Null);
            let st = ["queued", "exists"]
                .into_iter()
                .find(|s| says(j.get("status"), s));
            let id = j
                .get("id")
                .filter(|v| util::plain(v).is_some_and(|p| id_ok(&p)));
            match (st, id) {
                (Some(st), Some(id)) => (st, Some(id.clone())),
                _ => ("error", None),
            }
        }
        2 if !lines().any(|l| l.b.starts_with(b"REFUSED:")) => ("unsupported", None),
        3 => ("held", None),
        4 => ("no-lane", None),
        5 => ("invalid", None),
        _ => ("error", None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adds_reply_is_read_as_queue_pm_reads_it() {
        let r = |exit, out: &[u8]| {
            let (st, id) = read_add(exit, &util::text(out));
            (st, id.and_then(|v| util::plain(&v)).map(|p| p.b))
        };
        let ok = br#"{"status":"queued","id":"p/1"}"#;
        assert_eq!(r(0, ok), ("queued", Some(b"p/1".to_vec())));
        assert_eq!(r(1, ok), ("error", None));
        assert_eq!(r(2, b""), ("unsupported", None));
        assert_eq!(r(2, b"x\nREFUSED: y"), ("error", None));
        assert_eq!(r(2, b"x REFUSED: y"), ("unsupported", None));
        assert_eq!(r(6, b""), ("error", None));
        assert_eq!(r(-1, b""), ("error", None));
    }
}
