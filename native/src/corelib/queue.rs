//! Part of plugin/helper/lib/queue.pm: `add`, `lane` and what they ask of the caps cache (`caps_path`,
//! `_caps_key`, `caps_get`, `caps_put`, `add_supported`). The modes and `must_exist` belong to the
//! slices that show them.
//!
//! The cache `<watch>/queue-caps.json` is one object keyed by the program's path, mtime and size.
//! It is written whole by a rename, with no lock, as in Perl: of two writers at once the last one's
//! file stays, and what it says is only whether the program has an `add`.

use super::gsd::{Hash, cat};
use super::hook::limit;
use super::rc::RunCtx;
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::proc::run::{self, Opts, Outcome};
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
/// The contract's cap on a `list` reply.
const LIST_OUT_MAX: usize = 256 * 1024;
/// queue.pm's $SCHEMA: the tag a `list` reply must carry.
const LIST_SCHEMA: &str = "queue-stub/v1";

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
pub(super) fn mtime(m: &std::fs::Metadata) -> i64 {
    std::os::unix::fs::MetadataExt::mtime(m)
}

#[cfg(windows)]
pub(super) fn mtime(m: &std::fs::Metadata) -> i64 {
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

/// queue::caps_put: what the cache knows of this program with `new` in it; other programs' entries
/// go.
fn caps_put(rc: &RunCtx, cmd: &PStr, new: Vec<(&str, Val)>) -> Result<(), Died> {
    let Some((file, key)) = caps_path(rc).zip(caps_key(cmd)) else {
        return Ok(());
    };
    let mut e = Val::Map(caps_entry(&file, &key).unwrap_or_default());
    for (k, v) in new {
        e.set(k, v);
    }
    let mut b = jsonc::encode_bytes(&Val::Map(vec![(key, e)]));
    b.push(b'\n');
    util::write_atomic(&file, &b, 0o600)
}

/// caps_put of the verdict that the program has no `add`.
pub fn put_unsupported(rc: &RunCtx, cmd: &PStr) -> Result<(), Died> {
    let ts = timefmt::iso(timefmt::now(), false);
    let new = vec![("add", jsonc::s("unsupported")), ("add_ts", jsonc::s(&ts))];
    caps_put(rc, cmd, new)
}

/// queue::call: the queue program with the user's own PERL5LIB and PERLLIB, which the launcher took
/// out of the helper's environment.
pub fn call(argv: &[OsString], stdin: Option<Vec<u8>>, budget_ms: u64, max_out: usize) -> Outcome {
    util::trace("queue_cmd");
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
    let o = Opts {
        timeout_ms: budget_ms,
        stdin,
        env,
        max_out,
        ..Opts::default()
    };
    run::run(argv, &o)
}

/// queue::lane's answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Lane {
    /// No queue_cmd.
    Off,
    Timeout,
    /// Why there is no lane to name; `silent`: an auto lane with nothing in it.
    Unknown {
        why: &'static str,
        silent: bool,
    },
    Ok(Named),
}

/// A session's lane.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub lane: PStr,
    pub open: Num,
    pub ids: Vec<PStr>,
    pub label: PStr,
    /// The `Queued:` line, when something is open.
    pub queued_line: Option<PStr>,
}

impl Lane {
    pub fn named(&self) -> Option<&Named> {
        match self {
            Lane::Ok(n) => Some(n),
            _ => None,
        }
    }
}

/// queue::_contract: this session's last list outcome for this program; a break of the contract is
/// logged once a session.
fn contract(rc: &mut RunCtx, cmd: &PStr, why: Option<&'static str>) {
    if let Some(d) = rc.sid_dir() {
        let row = jsonc::obj(vec![
            ("v", Val::Num(Num::Iv(1))),
            ("key", caps_key(cmd).map_or(Val::Null, Val::Str)),
            ("why", jsonc::opt_str(why)),
            ("ts", jsonc::s(&timefmt::iso(timefmt::now(), false))),
        ]);
        let mut b = jsonc::encode_bytes(&row);
        b.push(b'\n');
        let _ = util::write_atomic(&util::join(&[&d, b"/queue-state.json"]), &b, 0o600);
    }
    if let Some(why) = why
        && rc.once(&format!("queue_contract-{why}"))
    {
        rc.emit("queue_contract", vec![("why", jsonc::s(why))]);
    }
}

/// queue::lane: the one reader of a `list --json` reply. `quiet`: nothing is recorded.
pub fn lane(rc: &mut RunCtx, sid: &[u8], cmd: &PStr, budget_ms: u64, quiet: bool) -> Lane {
    let unknown = |why: &'static str| Lane::Unknown { why, silent: false };
    if cmd.b.is_empty() {
        return Lane::Off;
    }
    let Some(prog) = run::configured(&cmd.b) else {
        return unknown("not-executable");
    };
    let argv = [
        prog,
        "list".into(),
        "--json".into(),
        "--session".into(),
        util::os_word(sid),
    ];
    // asked for here: what came before the child's start counts at a session start (hook/limit.rs)
    let ms = match limit::for_child(budget_ms) {
        None if limit::over() => return Lane::Timeout,
        ms => ms.unwrap_or(0),
    };
    let r = call(&argv, None, ms, LIST_OUT_MAX);
    let j = jsonc::decode_str(&util::text(&r.out)).ok();
    let j = j.filter(util::is_hash).unwrap_or(Val::Null);
    let schema = j.at("schema");
    let why = if r.timed_out {
        Some("timeout")
    } else if r.exit != 0 {
        Some("exit")
    } else if !j.is_hash() {
        Some("not-json")
    } else if !schema.defined() {
        Some("untagged")
    } else if !schema.is(LIST_SCHEMA) {
        Some("schema")
    } else {
        None
    };
    // one that a late session start gave less time (hook/limit.rs) kept the contract
    let cut = r.timed_out && ms <= budget_ms && limit::over();
    if !quiet && !cut {
        contract(rc, cmd, why);
    }
    match why {
        Some("timeout") => return Lane::Timeout,
        Some(why) => return unknown(why),
        None => {}
    }
    if !quiet {
        let commands = match j.at("commands") {
            Val::Arr(l) => {
                let l = l.iter().filter(|c| c.plain().is_some());
                Val::Arr(l.cloned().collect())
            }
            _ => Val::Null,
        };
        let new = vec![("commands", commands), ("listed", Val::Bool(true))];
        let _ = caps_put(rc, cmd, new);
    }
    named(&j)
}

/// The lane a reply of the right schema names.
fn named(j: &Val) -> Lane {
    let unknown = |why: &'static str| Lane::Unknown { why, silent: false };
    let is_lane = |l: &PStr| {
        let id = l.b.strip_prefix(b"lane:").or(l.b.strip_prefix(b"auto:"));
        let ok = |c: &u8| c.is_ascii_alphanumeric() || b"._/-".contains(c);
        id.is_some_and(|i| !i.is_empty() && i.iter().all(ok))
    };
    let Some(lane) = j.at("lane").plain().filter(is_lane) else {
        return unknown("no-lane");
    };
    if j.at("preview").on() || j.at("minted").on() {
        return unknown("preview");
    }
    let number = |v: &Val| {
        let t = v.plain()?;
        let ok = !t.b.is_empty() && t.b.iter().all(u8::is_ascii_digit);
        ok.then(|| jsonc::perl_num_from_literal(&String::from_utf8_lossy(&t.b)))
    };
    let size = |n: Num| match n {
        Num::Iv(n) => n as f64,
        Num::Uv(n) => n as f64,
        Num::Nv(n) => n,
    };
    let mut ids = Vec::new();
    let mut open = Num::Iv(0);
    for k in ["items", "open", "pending"] {
        let v = j.at(k);
        let n = if let Val::Arr(l) = v {
            let one = |i: &Val| {
                if i.is_hash() {
                    i.at("id").plain()
                } else {
                    i.plain()
                }
            };
            ids.extend(
                l.iter()
                    .filter_map(one)
                    .filter(|i| i.b.len() <= 64 && id_ok(i)),
            );
            Some(Num::Iv(l.len() as i64))
        } else {
            number(v)
        };
        open = n.filter(|n| size(*n) > size(open)).unwrap_or(open);
        if size(open) > 0.0 {
            break;
        }
    }
    // "has something pending": v1's `pending` count when given, else the open count
    let pending = number(j.at("pending")).unwrap_or(open);
    let nothing = size(pending) == 0.0 && size(open) == 0.0;
    if !lane.b.starts_with(b"lane:") && nothing {
        return Lane::Unknown {
            why: "auto-empty",
            silent: true,
        };
    }
    let short = |l: &PStr| (1..=80).contains(&util::length(l)) && !l.b.contains(&b'\n');
    let label = j.at("label").plain().filter(short);
    let label = label.unwrap_or_else(|| lane.clone());
    let queued_line = (size(open) > 0.0).then(|| {
        let mut list = PStr::ascii("");
        if !ids.is_empty() {
            let first = super::gsd::join(", ", &ids[..ids.len().min(8)]);
            let more = if ids.len() > 8 { ", …" } else { "" };
            list = cat!(" (", first, more, ")");
        }
        let n = jsonc::fmt_num(open);
        let end = "; answered only via the queue; never re-ask.";
        cat!("Queued: ", n, " open in ", label, list, end)
    });
    Lane::Ok(Named {
        lane,
        open,
        ids,
        label,
        queued_line,
    })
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
    let r = call(&argv, Some(json), budget_ms, ADD_OUT_MAX);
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
