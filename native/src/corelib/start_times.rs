//! start_times: when many processes started, for the daily prunes (plugin/helper/lib/identity.pm
//! start_epochs, key_live).
//!
//! Where Perl lists every process with one `ps`, each pid is asked here (proc/ident.rs: sysctl, /proc or
//! the process's creation time), which starts no child.

use super::util;
use crate::plat::fs;
use crate::proc::ident;
use crate::timefmt;
use std::collections::BTreeMap;

/// Pid => when it started, in epoch seconds: 0 when it does not run, None when it runs (or may) but
/// its start cannot be read.
pub type Starts = BTreeMap<Vec<u8>, Option<i64>>;

/// `/\A[1-9][0-9]{0,9}\z/`.
fn is_pid(p: &[u8]) -> bool {
    p.len() <= 10 && p.first().is_some_and(|c| *c != b'0') && p.iter().all(u8::is_ascii_digit)
}

/// STORE_TEST_PROC_STARTS: a file of `<pid> <epoch>` lines (`?`: not known) in place of the system.
fn seam() -> Option<Starts> {
    let f = crate::seams::get("STORE_TEST_PROC_STARTS").filter(|f| !f.is_empty())?;
    let raw = fs::read_file(&fs::os_text(&f), None).unwrap_or_default();
    let mut out = Starts::new();
    for line in String::from_utf8_lossy(&raw).lines() {
        let words: Vec<&str> = line.split_ascii_whitespace().collect();
        let digits = |t: &str| t.bytes().all(|c| c.is_ascii_digit());
        match words[..] {
            [p, "?"] if digits(p) => out.insert(p.into(), None),
            [p, e] if digits(p) && digits(e) => out.insert(p.into(), Some(e.parse().unwrap_or(0))),
            _ => continue,
        };
    }
    Some(out)
}

fn start_of(pid: &[u8]) -> Option<i64> {
    let n: Option<u32> = std::str::from_utf8(pid).ok().and_then(|p| p.parse().ok());
    if let Some(s) = n.and_then(ident::read_start_time) {
        return ident::lstart_epoch(&s);
    }
    // no start time to read: it does not run, or it does and that is all that is known
    (!crate::lock::alive(pid, None)).then_some(0)
}

/// identity::start_epochs.
pub fn start_epochs<'a>(pids: impl Iterator<Item = &'a [u8]>) -> Starts {
    let known = seam();
    let mut out = Starts::new();
    for p in pids.filter(|p| is_pid(p)) {
        if out.contains_key(p) {
            continue;
        }
        let e = match &known {
            Some(k) => k.get(p).copied().unwrap_or(Some(0)),
            None => start_of(p),
        };
        out.insert(p.to_vec(), e);
    }
    out
}

/// identity::key_live: a record's key `<pid>-<start>` may name a process that still runs: its pid runs
/// with that start (2 s apart at most), with one that cannot be read, or the key holds none (0). A
/// start written in another language can be read as January's month before: that one counts too.
pub fn key_live(key: &[u8], starts: &Starts) -> bool {
    let (pid, rest) = util::digits(key);
    let (start, end) = util::digits(rest.strip_prefix(b"-").unwrap_or(b""));
    let number = |d: &[u8]| std::str::from_utf8(d).ok()?.parse::<i64>().ok();
    if pid.is_empty() || start.is_empty() || !end.is_empty() || number(pid).is_some_and(|p| p <= 1)
    {
        return false;
    }
    let e = number(start).unwrap_or(i64::MAX);
    let now = match starts.get(pid) {
        None | Some(None) => return true,
        Some(Some(0)) => return false,
        Some(Some(now)) => *now,
    };
    let near = |a: i64| a.abs_diff(e) <= 2;
    if e == 0 || near(now) {
        return true;
    }
    let other = timefmt::localtime(now).and_then(|t| {
        let [s, m, h, d] = [t.sec, t.min, t.hour, t.mday].map(i64::from);
        timefmt::mktime(s, m, h, d, -1, t.year - 1900)
    });
    other.is_some_and(near)
}
