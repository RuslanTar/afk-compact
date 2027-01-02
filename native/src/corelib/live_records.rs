//! live_records: what the hooks write of a session's per-process records and lineage
//! (plugin/helper/lib/sessions.pm): `write_live`, `write_ended`, `close_gone`, `write_lineage` and the
//! daily `prune_records`. Every record is made exclusively, in the effective root alone.

use super::rc::RunCtx;
use super::sessions::{by_pid, key, lineage, pid_files, placed, read_object};
use super::start_times::{Starts, key_live, start_epochs};
use super::{spelled, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::proc::ident;
use crate::timefmt::{self, clock_ms};

/// $CLOSE_GONE_MS.
const CLOSE_GONE_MS: i64 = 300;
/// $RECORDS_AGE_S: a week.
const RECORDS_AGE_S: f64 = 7.0 * 86400.0;

fn text(b: &[u8]) -> Val {
    Val::Str(PStr::bytes(b))
}

fn opt(b: Option<&[u8]>) -> Val {
    b.map_or(Val::Null, text)
}

/// identity::host as Perl holds it: characters when it is UTF-8.
fn host() -> PStr {
    util::text(ident::host().as_bytes())
}

fn now_iso() -> Val {
    jsonc::s(&timefmt::iso(timefmt::now(), false))
}

/// A record's file and what it holds, made exclusively, 0600.
fn write(path: &[u8], rec: &Val) -> Result<bool, Died> {
    let mut line = jsonc::encode_bytes(rec);
    line.push(b'\n');
    crate::lock::write_excl(path, &line, 0o600)
}

/// `<handoff root>/.sessions/by-pid/<key>.<kind>-<sid8>.json`.
fn record_path(rc: &RunCtx, key: &str, kind: &str, sid: &[u8]) -> Vec<u8> {
    let dir = by_pid(rc.root().unwrap_or(b""));
    let sid8 = &sid[..sid.len().min(8)];
    util::join(&[&dir, b"/", key.as_bytes(), kind.as_bytes(), sid8, b".json"])
}

/// sessions::write_live. `ts` has milliseconds, so a row of the record's own second can be told apart
/// (sessions.rs `own_start`); STORE_TEST_NO_HIRES=1 leaves them out, as a Perl without Time::HiRes.
pub fn write_live(
    rc: &mut RunCtx,
    sid: &[u8],
    cwd: Option<&Val>,
    worktree: Option<&[u8]>,
    source: &str,
    head: Option<&[u8]>,
) -> Result<bool, Died> {
    let c = rc.claude().clone();
    let path = record_path(rc, &key(&c), ".live-", sid);
    let fine = crate::seams::get("STORE_TEST_NO_HIRES").is_none_or(|v| v != "1");
    let mut rec = Vec::new();
    // on Windows a record says that its pid is a Windows one: the Perl helper's may be an MSYS pid, and
    // sessions.rs takes no session for ended by a record that does not say it
    if cfg!(windows) {
        rec.push(("impl", jsonc::s(crate::lock::NATIVE_WIN)));
    }
    rec.extend([
        ("pid", Val::Num(Num::Iv(c.pid))),
        ("pid_lstart", c.lstart.unwrap_or(Val::Null)),
        ("host", Val::Str(host())),
        ("session_id", text(sid)),
        ("cwd", cwd.cloned().unwrap_or(Val::Null)),
        ("worktree", opt(worktree)),
        ("head", opt(head)),
        ("source", jsonc::s(source)),
        ("ts", jsonc::s(&timefmt::iso(timefmt::now(), fine))),
    ]);
    let mut rec = jsonc::obj(rec);
    spelled::turn(&mut rec, &["worktree"], spelled::To::Record);
    write(&path, &rec)
}

/// sessions::write_ended.
pub fn write_ended(rc: &mut RunCtx, sid: &[u8], reason: &str) -> Result<bool, Died> {
    let k = key(rc.claude());
    let path = record_path(rc, &k, ".ended-", sid);
    let rec = jsonc::obj(vec![
        ("session_id", text(sid)),
        ("reason", jsonc::s(reason)),
        ("ts", now_iso()),
    ]);
    write(&path, &rec)
}

/// sessions::_gone: the process surely ended: no such pid, or another start time than the recorded
/// one. A start time that cannot be read is no proof, nor is the same one in another time zone, nor is anything said of a pid that is not
/// `placed` (sessions.rs): it may be another process's number here.
fn gone(pid: Option<&Val>, lstart: Option<&Val>, placed: bool) -> bool {
    let Some(pid) = pid.filter(|_| placed).and_then(util::plain).map(|p| p.b) else {
        return false;
    };
    if pid.is_empty() || !pid.iter().all(u8::is_ascii_digit) || pid.iter().all(|c| *c == b'0') {
        return false;
    }
    if !crate::lock::alive(&pid, None) {
        return true;
    }
    let lstart = lstart.and_then(util::plain).filter(|l| !l.b.is_empty());
    let Some(lstart) = lstart else { return false };
    let pid = std::str::from_utf8(&pid).ok().and_then(|p| p.parse().ok());
    let now = pid.and_then(ident::start_time);
    now.is_some_and(|n| !ident::may_be_same_start(&n, &String::from_utf8_lossy(&lstart.b)))
}

/// `(<digits>-<digits>).<kind>-<rest>.json`, with a final newline when `newline`: the key and the rest.
fn split_name<'a>(name: &'a [u8], kind: &[u8], newline: bool) -> Option<(&'a [u8], &'a [u8])> {
    let name = match name.strip_suffix(b"\n") {
        Some(n) if newline => n,
        _ => name,
    };
    let (pid, rest) = util::digits(name);
    let (epoch, rest) = util::digits(rest.strip_prefix(b"-")?);
    if pid.is_empty() || epoch.is_empty() {
        return None;
    }
    let id = rest.strip_prefix(kind)?.strip_suffix(b".json")?;
    let ok = !id.is_empty() && !id.iter().any(|c| *c == b'.' || (!newline && *c == b'/'));
    ok.then(|| (&name[..pid.len() + 1 + epoch.len()], id))
}

/// sessions::close_gone: every live- record of `sid` on this host with no ended- twin whose process is
/// gone gets one, reason `gone`, for 300 ms at most.
pub fn close_gone(rc: &mut RunCtx, sid: &[u8]) -> Result<usize, Died> {
    if util::length(&util::text(sid)) < 8 {
        return Ok(0);
    }
    let sid8 = &sid[..8];
    let end = clock_ms() + CLOSE_GONE_MS;
    let files = pid_files(rc);
    let mut ended: Vec<Vec<u8>> = files
        .iter()
        .filter_map(|(_, f)| split_name(f, b".ended-", true))
        .filter(|(_, id)| *id == sid8)
        .map(|(k, _)| k.to_vec())
        .collect();
    let host = host();
    let me = rc.claude().pid;
    let mut n = 0;
    for (dir, name) in files {
        if clock_ms() > end {
            break;
        }
        let Some((key, id)) = split_name(&name, b".live-", true) else {
            continue;
        };
        let pid = std::str::from_utf8(util::digits(key).0).unwrap_or("");
        if id != sid8 || ended.iter().any(|e| e == key) || pid.parse() == Ok(me) {
            continue;
        }
        let Some(j) = read_object(&util::join(&[&dir, b"/", &name])) else {
            continue;
        };
        let id = j.get("session_id").and_then(util::scalar);
        if !id.is_some_and(|i| util::eq(&i, &PStr::bytes(sid)))
            || !util::plain_at(&j, "host").is_some_and(|h| util::eq(&h, &host))
            || !gone(j.get("pid"), j.get("pid_lstart"), placed(&j))
        {
            continue;
        }
        let rec = jsonc::obj(vec![
            (
                "session_id",
                j.get("session_id").cloned().unwrap_or(Val::Null),
            ),
            ("reason", jsonc::s("gone")),
            ("ts", now_iso()),
        ]);
        let path = record_path(rc, &String::from_utf8_lossy(key), ".ended-", sid);
        ended.push(key.to_vec());
        n += usize::from(write(&path, &rec)?);
    }
    Ok(n)
}

/// sessions::last_cleared: the newest `ended-` record of this process whose reason is `clear`.
fn last_cleared(rc: &mut RunCtx) -> Option<Val> {
    let start = format!("{}.ended-", key(rc.claude()));
    let mut best: Option<(f64, Val)> = None;
    for (dir, name) in pid_files(rc) {
        if !name.starts_with(start.as_bytes()) {
            continue;
        }
        let rec = read_object(&util::join(&[&dir, b"/", &name]));
        let clear = |r: &Val| {
            let why = r.get("reason").and_then(util::scalar);
            why.is_some_and(|w| util::is(&w, "clear"))
        };
        let Some(rec) = rec.filter(clear) else {
            continue;
        };
        let t = util::epoch_of(rec.get("ts")).unwrap_or(0.0);
        if best.as_ref().is_none_or(|(b, _)| t >= *b) {
            best = Some((t, rec));
        }
    }
    best.map(|(_, r)| r)
}

/// sessions::write_lineage for a `clear` or a `fork`: the lineage written, None when there is none to
/// write. `Err(())`: one exists already (Perl's `{exists => 1}`), so the caller reads that.
fn new_lineage(rc: &mut RunCtx, sid: &[u8], source: &str) -> Result<Option<Val>, Died> {
    let e = last_cleared(rc);
    let prev = e.as_ref().and_then(|e| e.get("session_id"));
    let prev = prev.filter(|p| util::scalar(p).is_some_and(|p| !util::eq(&p, &PStr::bytes(sid))));
    let prev = match prev {
        Some(p) => p.clone(),
        None if source == "fork" => jsonc::s("unknown"),
        None => return Ok(None),
    };
    let rec = vec![
        ("previous_session_id", prev),
        ("lineage_reason", jsonc::s(source)),
    ];
    let root = rc.root().unwrap_or(b"");
    let path = util::join(&[root, b"/.sessions/", sid, b".lineage.json"]);
    write(&path, &jsonc::obj(rec.clone()))?;
    Ok(Some(jsonc::map(rec)))
}

/// The session's lineage at a start: for a `clear` or a `fork` under a safe root write_lineage's when
/// it writes one, else what the file says.
pub fn at_start(rc: &mut RunCtx, sid: &[u8], source: &str) -> Option<Val> {
    if matches!(source, "clear" | "fork") && rc.root_ok("handoff_root") {
        let there = rc.read_roots().into_iter().any(|r| {
            let f = util::join(&[r, b"/.sessions/", sid, b".lineage.json"]);
            fs::path(&f).exists()
        });
        // an error is Perl's eval: no lineage of its own
        if !there && let Ok(Some(l)) = new_lineage(rc, sid, source) {
            return Some(l);
        }
    }
    lineage(rc, sid)
}

/// One live- record of the daily prune.
struct Old {
    key: Vec<u8>,
    name: Vec<u8>,
    sid8: Vec<u8>,
    t: Option<f64>,
    host: Option<PStr>,
    fine: bool,
    /// Its pid can be asked for here (sessions.rs).
    placed: bool,
}

/// `/T\d\d:\d\d:\d\d\.\d/`.
fn is_fine(ts: &PStr) -> bool {
    let d = |c: u8| c.is_ascii_digit();
    ts.b.windows(11).any(|w| {
        w[0] == b'T'
            && [1, 2, 4, 5, 7, 8, 10].iter().all(|i| d(w[*i]))
            && (w[3], w[6], w[9]) == (b':', b':', b'.')
    })
}

fn read_small(path: &[u8]) -> Option<Val> {
    let raw = fs::read_file(path, Some(64 * 1024))?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

fn time_of(j: &Val) -> Option<f64> {
    util::epoch_of(j.get("ts").filter(|t| util::plain(t).is_some()))
}

/// sessions::prune_records: a session's later live- records of ended processes over a week old, and
/// their ended- twins, oldest first, `max` files at most. `stashed` says whether a session's folder
/// holds a stash (orphans::stash_files): it keeps every record.
pub fn prune_records(rc: &RunCtx, now: f64, max: usize, stashed: &dyn Fn(&[u8]) -> bool) -> usize {
    let dir = by_pid(rc.root().unwrap_or(b""));
    let at = |n: &[u8]| util::join(&[&dir, b"/", n]);
    let names = util::list_dir(&dir);
    let mut live: Vec<(Vec<u8>, Vec<Vec<u8>>)> = Vec::new();
    for n in &names {
        if let Some((_, id)) = split_name(n, b".live-", false) {
            match live.iter_mut().find(|(s, _)| s == id) {
                Some((_, l)) => l.push(n.clone()),
                None => live.push((id.to_vec(), vec![n.clone()])),
            }
        }
    }
    live.sort();
    let host = host();
    let mut out: Vec<Old> = Vec::new();
    for (sid8, files) in live.iter().filter(|(_, f)| f.len() > 1) {
        let mut sess: Vec<(PStr, Vec<Old>)> = Vec::new();
        for name in files {
            let Some(j) = read_small(&at(name)) else {
                continue;
            };
            let Some(sid) = util::plain_at(&j, "session_id") else {
                continue;
            };
            let key = split_name(name, b".live-", false).map_or(b"".as_slice(), |(k, _)| k);
            let old = Old {
                key: key.to_vec(),
                name: name.clone(),
                sid8: sid8.clone(),
                t: time_of(&j),
                host: util::plain_at(&j, "host"),
                fine: util::plain_at(&j, "ts").is_some_and(|t| is_fine(&t)),
                placed: placed(&j),
            };
            match sess.iter_mut().find(|(s, _)| util::eq(s, &sid)) {
                Some((_, l)) => l.push(old),
                None => sess.push((sid, vec![old])),
            }
        }
        sess.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
        for (sid, l) in sess.into_iter().filter(|(_, l)| l.len() > 1) {
            let folder = rc.watch().filter(|_| crate::args::valid_sid(&sid.b));
            if folder.is_some_and(|w| stashed(&util::join(&[w, b"/", &sid.b]))) {
                continue;
            }
            // the earliest with milliseconds and the earliest without stay; the first of equals
            let first = |fine: bool| {
                let mut best: Option<(usize, f64)> = None;
                for (i, r) in l.iter().enumerate().filter(|(_, r)| r.fine == fine) {
                    let Some(t) = r.t.map(|t| if fine { t } else { t.trunc() }) else {
                        continue;
                    };
                    if best.is_none_or(|(_, b)| t < b) {
                        best = Some((i, t));
                    }
                }
                best.map(|(i, _)| i)
            };
            let keep = [first(true), first(false)];
            out.extend(l.into_iter().enumerate().filter_map(|(i, r)| {
                let old = r.t.is_some_and(|t| now - t > RECORDS_AGE_S);
                let here = r.host.as_ref().is_some_and(|h| util::eq(h, &host));
                (!keep.contains(&Some(i)) && old && here).then_some(r)
            }));
        }
    }
    if out.is_empty() {
        return 0;
    }
    let starts: Starts = start_epochs(out.iter().map(|r| util::digits(&r.key).0));
    out.sort_by(|a, b| {
        let t = |r: &Old| r.t.unwrap_or(0.0);
        t(a).total_cmp(&t(b)).then_with(|| a.name.cmp(&b.name))
    });
    let mut n = 0;
    for r in out {
        if !r.placed || key_live(&r.key, &starts) {
            continue;
        }
        let mut go = vec![r.name];
        let twin = util::join(&[&r.key, b".ended-", &r.sid8, b".json"]);
        if names.contains(&twin) {
            let t = read_small(&at(&twin)).as_ref().and_then(time_of);
            if t.is_none_or(|t| now - t <= RECORDS_AGE_S) {
                continue;
            }
            go.push(twin);
        }
        if n + go.len() > max {
            break;
        }
        let gone = |f: &&Vec<u8>| std::fs::remove_file(fs::path(&at(f))).is_ok();
        n += go.iter().filter(gone).count();
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pid that this system cannot be asked about (an MSYS pid on Windows) is never one that ended,
    /// whatever the process of that number says.
    #[test]
    fn only_a_placed_process_is_gone() {
        const THEN: &str = "Sat Jan 6 00:00:00 2001";
        let me = i64::from(std::process::id());
        let start = jsonc::s(THEN);
        for pid in [me, 999_999_999] {
            let pid = Val::Num(Num::Iv(pid));
            assert!(gone(Some(&pid), Some(&start), true));
            assert!(!gone(Some(&pid), Some(&start), false));
        }
        assert!(!gone(Some(&Val::Num(Num::Iv(me))), None, true));
    }
}
