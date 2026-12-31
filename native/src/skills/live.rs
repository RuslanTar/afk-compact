//! live: the processes behind the per-process records (plugin/helper/lib/skills/ctx.pm): does a pid run,
//! is it the recorded process, which other sessions are live here; and the lock the skills take
//! (lib/skills/core.pm `with_lock`).
//!
//! The rules for MSYS and Cygwin perls (`_cyg`) have no twin: the native helper is never one.

use super::sctx::{self, Record, Sctx};
use super::sutil::str_at;
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::lock::{self, LockErr, Owner};
use crate::plat::fs;
use crate::proc::ident;

/// skills::core::host.
pub fn host() -> String {
    ident::host()
}

/// identity::start_epoch: when a pid's process started, read now, so a reused pid shows its new
/// start.
pub fn start_epoch(pid: u32) -> Option<i64> {
    ident::read_start_time(pid).and_then(|s| ident::lstart_epoch(&s))
}

/// skills::core::lstart: a pid's start time as the records hold it.
pub fn lstart(pid: &[u8]) -> Option<String> {
    let digits = !pid.is_empty() && pid.iter().all(u8::is_ascii_digit);
    let n = std::str::from_utf8(pid).ok().filter(|_| digits)?;
    ident::start_time(n.parse().ok()?).filter(|s| !s.is_empty())
}

/// skills::ctx::liveness: whether a pid runs, its start time aside.
pub fn runs(pid: &[u8]) -> bool {
    let digits = !pid.is_empty() && pid.iter().all(u8::is_ascii_digit);
    // Perl's kill 0 of pid 0 asks for its own process group, which always runs
    digits && (pid.iter().all(|c| *c == b'0') || lock::alive(pid, None))
}

/// skills::ctx::pid_state's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PidState {
    /// The pid runs with the recorded start time.
    Match,
    /// No such pid, or its start time differs: the recorded process ended.
    Gone,
    /// It runs, but a start time is missing.
    Unverified,
}

impl PidState {
    pub fn label(self) -> &'static str {
        match self {
            PidState::Match => "match",
            PidState::Gone => "gone",
            PidState::Unverified => "unverified",
        }
    }
}

/// skills::ctx::_norm_ls: runs of blanks as one space, none at the ends.
fn norm(s: &PStr) -> String {
    let t = String::from_utf8_lossy(&s.key_form()).into_owned();
    let mut out = String::new();
    for w in t.split(char::is_whitespace).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// identity::same_start of two start times, their blanks folded.
pub fn same_start(a: &PStr, b: &PStr) -> bool {
    ident::same_start_text(&norm(a), &norm(b))
}

/// skills::ctx::pid_state: a recorded pid and start time against what runs now.
pub fn pid_state(pid: &[u8], recorded: Option<&PStr>) -> PidState {
    let zero = pid.iter().all(|c| *c == b'0');
    if zero || !runs(pid) {
        return PidState::Gone;
    }
    let Some(rec) = recorded.filter(|r| !r.b.is_empty()) else {
        return PidState::Unverified;
    };
    match lstart(pid) {
        None => PidState::Unverified,
        Some(now) if same_start(&PStr::bytes(now.as_bytes()), rec) => PidState::Match,
        Some(_) => PidState::Gone,
    }
}

/// `$r->{data}{session_id} // ''`.
pub fn sid_of(r: &Record) -> PStr {
    str_at(&r.data, "session_id").unwrap_or_else(|| PStr::ascii(""))
}

/// skills::ctx::record_live: the recorded process runs and has no `ended-` record.
pub fn record_live(rec: &Record, all: &[Record]) -> bool {
    let sid = sid_of(rec);
    let ended = all.iter().any(|o| {
        !o.live
            && o.pid == rec.pid
            && o.epoch == rec.epoch
            && (util::eq(&sid_of(o), &sid) || o.sid8 == rec.sid8)
    });
    if ended {
        return false;
    }
    // Windows: a process that cannot be placed counts as live (corelib::sessions)
    #[cfg(windows)]
    return crate::corelib::sessions::process_live(&rec.data);
    #[cfg(unix)]
    {
        let started = str_at(&rec.data, "pid_lstart");
        pid_state(&rec.pid, started.as_ref()) == PidState::Match
    }
}

/// A live session beside this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub sid8: String,
    pub pid: i64,
    pub session_id: PStr,
}

/// skills::ctx::live_peers: other sessions with a live record on this worktree.
pub fn live_peers(c: &Sctx, worktree: Option<&PStr>, sid: Option<&PStr>) -> Vec<Peer> {
    let all = c.records(None);
    let mut seen: Vec<PStr> = Vec::new();
    let mut out = Vec::new();
    for r in all.iter().filter(|r| r.live) {
        let rs = sid_of(r);
        let own = sid.map_or(rs.b.is_empty(), |s| util::eq(s, &rs));
        if own || seen.iter().any(|s| util::eq(s, &rs)) {
            continue;
        }
        seen.push(rs.clone());
        let place = ["worktree", "cwd"]
            .iter()
            .find_map(|k| str_at(&r.data, k))
            .unwrap_or_else(|| PStr::ascii(""));
        if worktree.is_some_and(|w| !util::eq(w, &place)) || !record_live(r, &all) {
            continue;
        }
        out.push(Peer {
            sid8: sctx::sid8(&rs),
            pid: String::from_utf8_lossy(&r.pid).parse().unwrap_or(i64::MAX),
            session_id: rs,
        });
    }
    out
}

/// skills::core::with_lock's wait (lock::with's own).
const WAIT_MS: u64 = 5000;

/// skills::core::with_lock over skills::core::lock_owner: `f` under the lock. Err: why it did not run.
pub fn with_lock<T>(
    c: &mut Sctx,
    path: &PStr,
    sid: &PStr,
    f: impl FnOnce(&mut Sctx) -> T,
) -> Result<T, PStr> {
    let owner = Owner {
        sid: sid.b.clone(),
        actor: c.actor.as_bytes().to_vec(),
    };
    let name = Val::Str(PStr::bytes(&fs::basename(&path.b)));
    let stale = |c: &mut Sctx, why: &str| {
        let row = vec![("lock", name.clone()), ("reason", jsonc::s(why))];
        c.rc.emit("lock_stale", row);
    };
    lock::with_ctx(c, &path.b, &owner, WAIT_MS, stale, f).map_err(|e| match e {
        LockErr::Timeout => PStr::ascii("lock-timeout"),
        LockErr::Open(e) | LockErr::Write(e) => PStr::bytes(&e.0),
    })
}
