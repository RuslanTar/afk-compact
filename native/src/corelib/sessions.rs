//! sessions: the per-process records and the lineage (plugin/helper/lib/sessions.pm): where they are, and
//! what reads them. Every reader looks in the effective root, then in the legacy one. What writes them is
//! in live_records.rs.

use super::rc::RunCtx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
#[cfg(any(windows, test))]
use crate::proc::ident::Probe;
use crate::proc::ident::{self, Claude};
use std::io::BufRead;

/// sessions::by_pid: `<handoff root>/.sessions/by-pid`.
pub fn by_pid(root: &[u8]) -> Vec<u8> {
    util::join(&[root, b"/.sessions/by-pid"])
}

/// sessions::_pid_files: each record file of every read root: its folder and name.
pub fn pid_files(rc: &RunCtx) -> Vec<(Vec<u8>, Vec<u8>)> {
    let dirs = rc.read_roots().into_iter().map(by_pid);
    let files = |d: Vec<u8>| util::list_dir(&d).into_iter().map(move |n| (d.clone(), n));
    dirs.flat_map(files).collect()
}

/// sessions::_key: `<pid>-<start time in epoch seconds, or 0>`, the start of a record's name.
pub fn key(c: &Claude) -> String {
    let start = c.lstart.as_ref().and_then(util::scalar);
    let start = start.and_then(|l| ident::lstart_epoch(&String::from_utf8_lossy(&l.b)));
    format!("{}-{}", c.pid, start.unwrap_or(0))
}

pub(super) fn read_object(path: &[u8]) -> Option<Val> {
    let raw = fs::read_file(path, None)?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// sessions::lineage: `<sid>.lineage.json` of the first read root that has one; None when that one is
/// no object.
pub fn lineage(rc: &RunCtx, sid: &[u8]) -> Option<Val> {
    let file = |r: &[u8]| util::join(&[r, b"/.sessions/", sid, b".lineage.json"]);
    let mut roots = rc.read_roots().into_iter();
    let raw = roots.find_map(|r| fs::read_file(&file(r), None))?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// One live- record.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    /// Its name's `<pid>-<epoch>` (Perl's `_key`).
    pub key: Vec<u8>,
    pub rec: Val,
}

/// sessions::records_for's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Records {
    /// How many records the session has, ended- ones too.
    pub n: usize,
    /// The live- records with no ended- twin.
    pub live: Vec<Live>,
    /// Every live- record.
    pub all: Vec<Live>,
    /// The one of these with the last `ts`.
    pub newest: Option<Val>,
}

/// `<digits>-<digits>.<live|ended>-<sid8>.json`, a final newline allowed: the key and whether it ended.
fn record_name<'a>(name: &'a [u8], sid8: &[u8]) -> Option<(&'a [u8], bool)> {
    let body = name.strip_suffix(b"\n").unwrap_or(name);
    let (pid, rest) = util::digits(body);
    let (epoch, rest) = util::digits(rest.strip_prefix(b"-")?);
    if pid.is_empty() || epoch.is_empty() {
        return None;
    }
    let key = &body[..pid.len() + 1 + epoch.len()];
    let (ended, rest) = match rest.strip_prefix(b".live-") {
        Some(rest) => (false, rest),
        None => (true, rest.strip_prefix(b".ended-")?),
    };
    (rest.strip_prefix(sid8)? == b".json").then_some((key, ended))
}

/// sessions::records_for: the per-process records of one session, found by the names' sid8, the whole
/// id checked inside. A name that both roots have counts once.
pub fn records_for(rc: &RunCtx, sid: &[u8]) -> Records {
    let sid8 = &sid[..sid.len().min(8)];
    let mut out = Records::default();
    let (mut seen, mut ended) = (Vec::new(), Vec::new());
    let mut newest: Option<f64> = None;
    for (dir, name) in pid_files(rc) {
        let Some((key, is_end)) = record_name(&name, sid8) else {
            continue;
        };
        if seen.contains(&name) {
            continue;
        }
        let key = key.to_vec();
        let rec = read_object(&util::join(&[&dir, b"/", &name]));
        seen.push(name);
        let own = |r: &Val| {
            let id = r.get("session_id").and_then(util::scalar);
            util::eq(&id.unwrap_or_else(|| PStr::ascii("")), &PStr::bytes(sid))
        };
        let Some(rec) = rec.filter(own) else { continue };
        out.n += 1;
        if is_end {
            ended.push(key);
            continue;
        }
        let t = util::epoch_of(rec.get("ts")).unwrap_or(0.0);
        if newest.is_none_or(|n| t >= n) {
            (newest, out.newest) = (Some(t), Some(rec.clone()));
        }
        out.all.push(Live { key, rec });
    }
    let live = out.all.iter().filter(|l| !ended.contains(&l.key));
    out.live = live.cloned().collect();
    out
}

/// sessions::own_start's answer, in epoch seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnStart {
    pub since: f64,
    /// From here on a row is the session's own by its time alone.
    pub until: f64,
    /// The record names only the second: a row in [since, until) is own by the order rule alone.
    pub coarse: bool,
}

/// `/T\d\d:\d\d:\d\d\.\d/` of a text that reads as a time: a fraction of a second.
fn has_fraction(ts: &PStr) -> bool {
    ts.b.contains(&b'.') && ts.b.contains(&b'T')
}

/// sessions::own_start: from when a row of the session's transcript can be its own, by its live-
/// records; None without one that has a time.
pub fn own_start(rc: &RunCtx, sid: &[u8]) -> Option<OwnStart> {
    if sid.is_empty() {
        return None;
    }
    let (mut fine, mut coarse): (Option<f64>, Option<f64>) = (None, None);
    for l in records_for(rc, sid).all {
        let Some(ts) = util::plain_at(&l.rec, "ts") else {
            continue;
        };
        let Some(e) = util::epoch_of(l.rec.get("ts")) else {
            continue;
        };
        let (at, e) = match has_fraction(&ts) {
            true => (&mut fine, e),
            false => (&mut coarse, e.trunc()),
        };
        *at = Some(at.map_or(e, |a| a.min(e)));
    }
    let Some(c) = coarse.filter(|c| fine.is_none_or(|f| f > *c)) else {
        return fine.map(|f| OwnStart {
            since: f,
            until: f,
            coarse: false,
        });
    };
    let until = fine.map_or(c + 1.0, |f| f.min(c + 1.0));
    Some(OwnStart {
        since: c,
        until,
        coarse: true,
    })
}

/// `@OWN_STOP_ROWS`: the rows a Stop writes itself.
const OWN_STOP_ROWS: [&str; 5] = [
    "sweep",
    "sweep_partial",
    "watch_error",
    "precompute_or_failed",
    "stop_timing",
];
const FIRST_ROW_LINES: usize = 64;

/// `-f $p && !-l $p`.
fn own_file(p: &[u8]) -> bool {
    std::fs::symlink_metadata(fs::path(p)).is_ok_and(|m| m.is_file())
}

fn earlier(a: Option<f64>, b: f64) -> Option<f64> {
    Some(a.map_or(b, |a| a.min(b)))
}

/// sessions::first_row: the time of the session's first record: per stream the first of its first 64
/// lines that no Stop writes itself, the earliest of the streams'; else the earliest of a Stop's; else
/// that of classic-alive.json and mod-alive.json.
pub fn first_row(sid_dir: Option<&[u8]>, streams: &[Option<&[u8]>]) -> Option<f64> {
    let (mut best, mut own) = (None, None);
    for p in streams.iter().flatten().filter(|p| own_file(p)) {
        let Ok(f) = std::fs::File::open(fs::path(p)) else {
            continue;
        };
        for line in std::io::BufReader::new(f)
            .split(b'\n')
            .take(FIRST_ROW_LINES)
        {
            let Ok(mut line) = line else { break };
            while matches!(line.last(), Some(b'\r' | b'\n')) {
                line.pop();
            }
            let row = jsonc::decode(&line).ok().filter(util::is_hash);
            let Some(row) = row else { continue };
            let ts = row.get("ts").filter(|t| util::plain(t).is_some());
            let Some(t) = util::epoch_of(ts) else {
                continue;
            };
            let ev = util::plain_at(&row, "ev");
            if ev.is_some_and(|e| OWN_STOP_ROWS.iter().any(|w| util::is(&e, w))) {
                own = earlier(own, t);
                continue;
            }
            best = earlier(best, t);
            break;
        }
    }
    if best.or(own).is_some() {
        return best.or(own);
    }
    let mut alive = None;
    for name in ["/classic-alive.json", "/mod-alive.json"] {
        let f = util::join(&[sid_dir?, name.as_bytes()]);
        let rec = own_file(&f).then(|| read_object(&f)).flatten();
        let ts = rec.as_ref().and_then(|r| r.get("ts"));
        if let Some(t) = util::epoch_of(ts.filter(|t| util::plain(t).is_some())) {
            alive = earlier(alive, t);
        }
    }
    alive
}

/// Whether a record says that its pid is this helper's kind on Windows, with `impl` (`native-win`,
/// lock.rs): the Perl helper's may hold an MSYS pid, which is another process's number, or none, to
/// Windows.
pub(super) fn own_kind(rec: &Val) -> bool {
    util::plain_at(rec, "impl").is_some_and(|i| i.b.starts_with(b"native-win"))
}

/// Whether what this system says of a record's pid can prove that the recorded process ended: on
/// Windows only for a record of this helper's kind.
pub fn placed(rec: &Val) -> bool {
    !cfg!(windows) || own_kind(rec)
}

/// On Windows, whether the process of a record may still run. Only one that this helper can place
/// ([`own_kind`]), and that surely ended, does not. A record with no pid, and a question that failed,
/// count as live.
#[cfg(any(windows, test))]
fn live_on_windows(
    rec: &Val,
    probe: impl Fn(u32) -> Probe,
    start: impl Fn(u32) -> Option<String>,
) -> bool {
    let pid = util::plain_at(rec, "pid").filter(|_| own_kind(rec));
    let pid = pid.and_then(|p| std::str::from_utf8(&p.b).ok()?.parse().ok());
    let Some(pid) = pid.filter(|p| *p > 0) else {
        return true;
    };
    match probe(pid) {
        Probe::Gone => false,
        Probe::Unknown => true,
        Probe::Runs => {
            let then = util::plain_at(rec, "pid_lstart").filter(|l| !l.b.is_empty());
            let then = then.map(|l| String::from_utf8_lossy(&l.b).into_owned());
            let both = then.zip(start(pid));
            both.is_none_or(|(then, now)| ident::may_be_same_start(&now, &then))
        }
    }
}

/// identity::alive for a per-process record: whether its process may still run. One whose start is the
/// recorded one in another time zone does (ident.rs `may_be_same_start`; Perl takes it for ended).
pub fn process_live(rec: &Val) -> bool {
    #[cfg(windows)]
    return live_on_windows(rec, ident::probe, ident::read_start_time);
    #[cfg(unix)]
    {
        let text = |k: &str| rec.get(k).and_then(util::scalar);
        let Some(pid) =
            text("pid").filter(|p| !p.b.is_empty() && p.b.iter().all(u8::is_ascii_digit))
        else {
            return false;
        };
        let start = text("pid_lstart").map(|l| String::from_utf8_lossy(&l.b).into_owned());
        crate::lock::alive(&pid.b, start.as_deref())
            || crate::lock::alive(&pid.b, None) && {
                let n = std::str::from_utf8(&pid.b)
                    .ok()
                    .and_then(|p| p.parse().ok());
                let now = n.and_then(ident::start_time);
                now.zip(start)
                    .is_none_or(|(now, then)| ident::may_be_same_start(&now, &then))
            }
    }
}

/// sessions::record_live: a live- record with no ended- twin still counts as live: one of another host,
/// or with none, always; one of this host while its process runs.
pub fn record_live(rec: &Val) -> bool {
    let host = util::plain_at(rec, "host").filter(|h| !h.b.is_empty());
    let here = util::text(ident::host().as_bytes());
    if host.is_none_or(|h| !util::eq(&h, &here)) {
        return true;
    }
    process_live(rec)
}

/// sessions::ended: another session may finish this one's stashes: it has a record, and none is live.
pub fn ended(rc: &RunCtx, sid: &[u8]) -> bool {
    let r = records_for(rc, sid);
    r.n > 0 && !r.live.iter().any(|l| record_live(&l.rec))
}

#[cfg(test)]
mod windows_tests {
    use super::*;

    /// Windows: only a process that this very helper could place, and that surely ended, is not live.
    #[test]
    fn a_process_that_cannot_be_placed_is_live() {
        const T: &str = "Tue Oct 20 14:05:12 2026";
        let live = |rec: &str, p: Probe, now: Option<&str>| {
            let rec = jsonc::decode(rec.as_bytes()).unwrap();
            live_on_windows(&rec, |_| p, |_| now.map(String::from))
        };
        let own = |more: &str| format!("{{\"impl\":\"native-win\"{more}}}");
        let mine = own(&format!(",\"pid\":12044,\"pid_lstart\":\"{T}\""));
        // the Perl helper's record: an MSYS pid perhaps, whatever a process of that number says
        let msys = format!("{{\"pid\":772,\"pid_lstart\":\"{T}\"}}");
        for p in [Probe::Gone, Probe::Runs, Probe::Unknown] {
            assert!(live(&msys, p, Some("Tue Oct 20 15:00:00 2026")), "{p:?}");
        }
        // this helper's own
        assert!(!live(&mine, Probe::Gone, None));
        assert!(live(&mine, Probe::Unknown, None));
        assert!(live(&mine, Probe::Runs, Some(T)));
        assert!(
            live(&mine, Probe::Runs, None),
            "a start that cannot be read"
        );
        assert!(
            !live(&mine, Probe::Runs, Some("Tue Oct 20 15:00:00 2026")),
            "the pid is another's now"
        );
        // a record that names no pid, or no start
        for rec in [
            own(""),
            own(",\"pid\":\"x\""),
            own(",\"pid\":0"),
            own(",\"pid\":[1]"),
        ] {
            assert!(live(&rec, Probe::Gone, None), "{rec}");
        }
        assert!(live(&own(",\"pid\":12044"), Probe::Runs, Some(T)));
    }
}
