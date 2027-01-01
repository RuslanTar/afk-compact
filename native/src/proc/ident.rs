//! proc::ident: process identity (step 5; plugin/helper/lib/identity.pm;
//! the spike's procid.rs: 1,088/1,088 pids against `ps`).
//!
//! What it copies from identity.pm, and where it differs:
//! - **start_time.** Linux: /proc/<pid>/stat plus /proc/stat's btime, formatted
//!   `%a %b %e %H:%M:%S %Y` in local time with double spaces collapsed. macOS: what
//!   `ps -o lstart=` prints (Perl runs ps in the C locale), read from sysctl KERN_PROC_PID
//!   (the field ps reads), so no child process and no PATH search. This is the spike's sysctl
//!   read, not a shell-out to
//!   `LC_ALL=C ps -o lstart=` (a recorded choice). Where the two differ: Perl gives
//!   undef when no `ps` is on PATH or it takes over 2 s (alive() then answers 1 for any
//!   running pid, 0.1.11's alive-unknown), this gives the time; pid 0 (kernel_task) has none in
//!   both (`ps -p 0` exits 1).
//!   Windows: GetProcessTimes' creation time in the same text (W-PROC-1; ran once,
//!   in the native-test step, `ident-start-time`, which is not R0b's proof).
//!   Cached per pid for the process, undef included, as `%START`.
//! - **Linux's start field: /proc field 22** (starttime, ticks; what `ps` shows), as
//!   identity.pm reads it since main's bfaccb3 (permanent;
//!   archive commit 05f8de8). Before
//!   it the pattern skipped 18 fields after the ppid and read field 23 (vsize, bytes), so a
//!   start time moved with the process's memory; this file no
//!   longer has a switch for that reading. The unit test `identity_pm_reads_field_22` reads
//!   identity.pm on every OS and fails if its pattern ever reads another field.
//! - **Day and month names.** English on every OS and under every LC_TIME. Perl's Linux branch
//!   formats with POSIX::strftime in the locale it inherits (`Di Okt 27 18:08:03 2026`), which this
//!   does not copy (tests/contract/files.json, strftime-locale). Both compare through
//!   `same_start_text`, which takes one time in two languages as the same; alive_verified wants the
//!   same text, and lstart_epoch of a localized one is Perl's undef (by-pid keys `<pid>-0`): until
//!   Perl writes English names too, mixed routing on such a host needs LC_TIME=C.
//! - **Linux, /proc/<pid>/stat unreadable.** Perl then runs `ps -o lstart=`, which reads the
//!   same file and prints nothing; this answers None without a child.
//! - **lstart_epoch.** identity.pm's pattern: an unknown month name is month -1, as in Perl
//!   (December of the year before, after mktime); a
//!   trailing newline matches (`$`). Accepted differences, none of which C-locale `ps` or
//!   strftime writes (the result names by-pid files, sessions.pm's `_key`):
//!   - `\w` here is Rust's alphanumeric or `_` over the decoded text, and the digits are ASCII.
//!     Perl's `\w` on a decoded string is Unicode's word class (marks, connector punctuation and
//!     other scripts' digits count: `Wé`, `W‿d`, combining marks and Arabic-Indic day digits
//!     give an epoch there, None here; `Mo²` and `Oc½` the other way round), and on bytes, how
//!     ps and /proc text reaches Perl, it is ASCII only (`Wéd`, `Mär` are undef there, epochs
//!     here).
//!   - Numbers: all-digit text past i64 is None here and a float in Perl
//!     (`99999999999999999999`: 1e+20); a day past a C int is None here, and POSIX::mktime
//!     truncates it to 32 bits in Perl (`Wed Oct 4294967297 14:05:12 2026` is October 1 there).
//!   - The epoch itself (`Thu Jan 1 00:00:00 1970` in UTC): 0 here, POSIX::mktime's
//!     `0 but true` in Perl, which `_key` writes into the by-pid name as `<pid>-0 but true`
//!     (`<pid>-0` here). No running process started then.
//! - **The parent walk (claude_pid).** Linux: /proc stat's ppid, comm from readlink
//!   /proc/<pid>/exe, else stat's comm. Under binary emulation (Rosetta or qemu-user, a
//!   linux/amd64 container on Apple Silicon) exe is the emulator (`/run/rosetta/rosetta`), so
//!   is_claude is false there, in Perl as here. macOS: sysctl's ppid and argv[0] from
//!   KERN_PROCARGS2 escaped as `ps -o comm=` prints it in the C locale (Apple's ps runs vis(3)
//!   with VIS_TAB, VIS_NL and VIS_NOSLASH: tab, newline and 0xa0 as `\011`, `\012`, `\240`,
//!   other control bytes as `^A`, high bytes as `M-C` or `M^?`; tests/timefmt.rs compares every
//!   byte with ps), `<defunct>` for a zombie and `(<p_comm>)` for a process whose arguments
//!   cannot be read, as ps prints them; pid 0 has none, as `ps -p 0`. ps is set-uid root and
//!   reads other users' arguments too, this does not (pid 1: `(launchd)` here, `/sbin/launchd`
//!   in ps; the walk is over the user's own parents up to launchd, and no root process is
//!   Claude Code). Windows (W-PROC-2): a Toolhelp32 snapshot's parent pid, kept only when that
//!   process was created no later than its child (GetProcessTimes: Windows reuses pids, so a
//!   parent pid can name an unrelated later process), else the walk ends there, also at the
//!   first step and wherever a creation time cannot be read; comm is the image's full path
//!   (QueryFullProcessImageNameW, else the snapshot's file name), so the versions rule can
//!   match. `_is_claude` as Perl's, `/` separators only; on Windows `\` too (W-PROC-2's rule).
//! - **The anchor and the executables (`_walk`, `_by_exe`).** The walk ends at the first process
//!   whose command is the binary or whose pid CLAUDE_PID names (that one before its parent is
//!   read). A background session's worker runs under a name that hides the binary, so the
//!   processes below the anchor are then checked by their executable, nearest first: at most 3
//!   reads, none for a shell or a wrapper (`NOT_CLAUDE`), and one that cannot be read ends the
//!   scan. The executable: Linux readlink /proc/<pid>/exe, as Perl; macOS proc_pidpath, where
//!   Perl runs lsof (its first `txt` file) with a 1 s limit: no child process and no limit here,
//!   and another user's process has none here either, as lsof cannot list it; Windows the image
//!   path the walk has already read. Not here: identity.pm's last step under MSYS and Cygwin (the
//!   CLAUDE_PID of a walk that cannot climb, through win_probe), as no native build is one.
//! - **Where the walk starts.** The parent; for a hook, whose parent is the launcher's shell, that
//!   shell's parent, as the launcher tells it in STORE_LAUNCHER_PARENT (main.pl gets the same text
//!   as an argument): `<the shell's pid>:<its parent>`, read only while that shell is still this
//!   process's parent, so a value from anywhere else counts for nothing. Not on Windows, where the
//!   launcher's pids are Git Bash's own and name other processes here.
//! - **The start time from classic-alive.json.** `claude_pid` takes the session's folder
//!   (rc::sid_dir) as an argument, None for no session; hook SessionStart, which writes that file,
//!   never reads it (`own_start`, Perl's `$OWN_START`). The record's value is passed on as it is, a number, bytes or
//!   characters: `ident` and `dispatch` print it, and its kind shows in the whole line (a character
//!   string among bytes makes Perl write them all as characters).
//! - **alive.** kill 0 (EPERM counts as running), then the start time, as identity.pm: a start
//!   time that cannot be read now counts as alive (alive-unknown); `alive_verified`, for a caller
//!   that acts on the process, answers false there. A pid above i32::MAX is not alive
//!   (Perl's kill would truncate it). Windows (W-PROC-3): OpenProcess with limited query rights
//!   and the exit code still active, then the start-time comparison; access denied counts as
//!   alive in both steps, so a recorded start time is not compared for a process that refuses
//!   the query (ran once on Windows in the native-test step: `ident-alive` and
//!   `ident-alive-denied`, a pid refusing the query; not R0b's Windows proof).
//! - STORE_TEST_CLAUDE_PID (`<pid>:<lstart>`, test mode) fixes claude_pid, puts that lstart in
//!   the start-time cache, and decides alive and alive_verified for that pid, as identity.pm;
//!   STORE_TEST_CLAUDE_FOUND=0 beside it answers `found` false. STORE_TEST_PPID stands for the
//!   parent the walk starts at, STORE_TEST_PROC names a file of `pid ppid command` lines read in
//!   place of the system's processes (executables stay the system's), and on Linux
//!   STORE_TEST_PROC_ROOT stands for /proc in the stat reads.
//!
//! `__test proc_ident` (this step's own builtin, for tests/timefmt.rs): `{fn, ...}` with fn
//! `start_time` (`pid`; not cached),
//! `lstart_epoch` (`lstart`, `tz`), `alive` and `alive_verified` (`pid`, `lstart`), `host`,
//! `claude_pid` (`sid_dir`, a path, optional; `chars`: its `lstart` is a character string), `exe`
//! (`pid`),
//! `parent_and_comm` (`pid`), `proc_stat` (`line`, a byte value), `is_claude`
//! (`comm`); answer `{"v": ...}`, null for undef.
//!
//! The signatures of start_time, lstart_epoch, alive, host, Claude and claude_pid are the
//! skeleton's cross-module API; a change is a change for every caller.

use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::testkit::{Builtin, Ctx, Tv};
use crate::timefmt;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

/// How long this process has been there, from its fork on, its program's load included; None where that
/// has no cheap answer (Windows).
pub fn own_age_ms() -> Option<i64> {
    os::age_ms(std::process::id())
}

/// The same of the launcher's shell, while STORE_LAUNCHER_PARENT names this process's parent and that still
/// runs; else None.
pub fn launcher_age_ms() -> Option<i64> {
    let parent = os::my_ppid();
    launcher_parent(parent)?;
    let age = os::age_ms(parent)?;
    // asked again: once the shell has ended its pid can be another process's
    (os::my_ppid() == parent).then_some(age)
}

fn start_cache() -> &'static Mutex<BTreeMap<u32, Option<String>>> {
    static START: OnceLock<Mutex<BTreeMap<u32, Option<String>>>> = OnceLock::new();
    START.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// identity::start_time: the `ps -o lstart=` form (`Tue Oct 21 14:05:12 2026`, runs of spaces
/// collapsed to one), None when the pid has none.
pub fn start_time(pid: u32) -> Option<String> {
    if let Some(hit) = start_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&pid)
    {
        return hit.clone();
    }
    let s = read_start_time(pid);
    start_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(pid, s.clone());
    s
}

/// start_time without the cache.
pub fn read_start_time(pid: u32) -> Option<String> {
    os::start_time(pid)
}

/// identity::start_epoch: the seconds of a process's start, not cached. Linux: as /proc has it, never through the
/// text in local time, which names two times in the hour a clock is set back.
pub fn read_start_epoch(pid: u32) -> Option<i64> {
    #[cfg(target_os = "linux")]
    return os::start_epoch(pid);
    #[cfg(not(target_os = "linux"))]
    read_start_time(pid).and_then(|s| lstart_epoch(&s))
}

/// identity::_proc_stat's pattern `^\d+ \((.*)\) (\S) (\d+)(?: \S+){17} (\d+)` with /s
/// (field 22): (comm, ppid, the start field). comm ends at the
/// last `)` after which the rest matches (the greedy `.*`), so it may hold spaces,
/// parentheses and newlines; the start field is the digits that begin that field.
pub fn proc_stat(raw: &[u8]) -> Option<(Vec<u8>, u64, u64)> {
    let skip = 17;
    let digits = raw.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || !raw[digits..].starts_with(b" (") {
        return None;
    }
    let open = digits + 2;
    let mut end = raw.len();
    while let Some(close) = raw[open..end].iter().rposition(|&b| b == b')') {
        let close = open + close;
        if let Some((ppid, start)) = after_comm(&raw[close..], skip) {
            return Some((raw[open..close].to_vec(), ppid, start));
        }
        end = close;
    }
    None
}

/// `\) (\S) (\d+)(?: \S+){skip} (\d+)` at the start of `s`.
fn after_comm(s: &[u8], skip: usize) -> Option<(u64, u64)> {
    let nonspace = |b: &u8| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c');
    let s = s.strip_prefix(b") ")?;
    if s.is_empty() || !nonspace(&s[0]) || s.get(1) != Some(&b' ') {
        return None;
    }
    let s = &s[2..];
    let n = s.iter().take_while(|b| b.is_ascii_digit()).count();
    if n == 0 || s.get(n) != Some(&b' ') {
        return None;
    }
    let ppid = ascii_u64(&s[..n])?;
    let mut s = &s[n..];
    for _ in 0..skip {
        let rest = s.strip_prefix(b" ")?;
        let k = rest.iter().take_while(|b| nonspace(b)).count();
        if k == 0 {
            return None;
        }
        s = &rest[k..];
    }
    let rest = s.strip_prefix(b" ")?;
    let k = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    if k == 0 {
        return None;
    }
    Some((ppid, ascii_u64(&rest[..k])?))
}

fn ascii_u64(d: &[u8]) -> Option<u64> {
    std::str::from_utf8(d).ok()?.parse().ok()
}

/// identity::lstart_epoch: epoch seconds of an lstart string (digits pass through).
pub fn lstart_epoch(lstart: &str) -> Option<i64> {
    let l = lstart.strip_suffix('\n').unwrap_or(lstart);
    if !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit()) {
        return l.parse().ok();
    }
    // `\w{3}` from byte `at`: the byte after it.
    let word3 = |at: usize| -> Option<usize> {
        let mut end = at;
        let mut chars = l.get(at..)?.chars();
        for _ in 0..3 {
            let c = chars.next()?;
            if !(c.is_alphanumeric() || c == '_') {
                return None;
            }
            end += c.len_utf8();
        }
        Some(end)
    };
    let day_end = word3(0)?;
    if l.as_bytes().get(day_end) != Some(&b' ') {
        return None;
    }
    let mon_from = day_end + 1;
    let mon_to = word3(mon_from)?;
    let mon = &l[mon_from..mon_to];
    let rest = &l[mon_to..];
    let spaces = rest.bytes().take_while(|&b| b == b' ').count();
    if spaces == 0 {
        return None;
    }
    let rest = &rest.as_bytes()[spaces..];
    let dn = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    if dn == 0 {
        return None;
    }
    let tail = &rest[dn..];
    // " HH:MM:SS YYYY"
    if tail.len() != 14
        || tail[0] != b' '
        || tail[3] != b':'
        || tail[6] != b':'
        || tail[9] != b' '
        || ![1, 2, 4, 5, 7, 8, 10, 11, 12, 13]
            .iter()
            .all(|&k| tail[k].is_ascii_digit())
    {
        return None;
    }
    let num = |x: &[u8]| -> Option<i64> { std::str::from_utf8(x).ok()?.parse().ok() };
    let mday = num(&rest[..dn])?;
    let (h, mi, se, y) = (
        num(&tail[1..3])?,
        num(&tail[4..6])?,
        num(&tail[7..9])?,
        num(&tail[10..14])?,
    );
    let m = timefmt::MONS
        .iter()
        .position(|&n| n == mon)
        .map(|k| k as i64 + 1)
        .unwrap_or(0);
    timefmt::mktime(se, mi, h, mday, m - 1, y - 1900)
}

/// What Windows says of a pid.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Runs,
    /// No process has it, or the one that had it ended.
    Gone,
    /// The question failed for any other reason: it may run.
    Unknown,
}

/// What Windows says of a pid now.
#[cfg(windows)]
pub fn probe(pid: u32) -> Probe {
    os::probe(pid)
}

/// STORE_TEST_CLAUDE_PID's `^(\d+):(.*)$` (test mode only).
fn seam_claude() -> Option<(i64, String)> {
    let v = crate::seams::get("STORE_TEST_CLAUDE_PID")?;
    let v = v.to_str()?;
    let v = v.strip_suffix('\n').unwrap_or(v);
    let (p, l) = v.split_once(':')?;
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) || l.contains('\n') {
        return None;
    }
    Some((p.parse().ok()?, l.to_string()))
}

/// identity::alive (0.1.11): the pid runs (kill 0, or EPERM) and, when `lstart` is given and
/// not empty, its start time is that one or cannot be read now (alive-unknown: a record with a
/// start time is never taken as ended on a time this call cannot read, so a lock holder's
/// record waits out lock-timeout; identity.pm:347-370).
pub fn alive(pid: Option<i64>, lstart: Option<&str>) -> bool {
    let Some(pid) = pid.filter(|&p| p > 0 && p <= i64::from(i32::MAX)) else {
        return false;
    };
    if !os::pid_runs(pid as u32) {
        return false;
    }
    let Some(lstart) = lstart.filter(|l| !l.is_empty()) else {
        return true;
    };
    if let Some((p, l)) = seam_claude()
        && p == pid
    {
        return same_start_text(&l, lstart);
    }
    let now = match start_time(pid as u32) {
        Some(t) => Now::Text(t),
        None if os::start_denied(pid as u32) => Now::Denied,
        None => Now::Unknown,
    };
    same_start(&now, lstart)
}

/// identity::alive_verified: the pid runs and its start time, read now, is `lstart`; a missing or
/// unreadable start time is never proof. For a caller that acts on the process.
pub fn alive_verified(pid: Option<i64>, lstart: Option<&str>) -> bool {
    let Some(pid) = pid.filter(|&p| p > 0 && p <= i64::from(i32::MAX)) else {
        return false;
    };
    let Some(lstart) = lstart.filter(|l| !l.is_empty()) else {
        return false;
    };
    if !os::pid_runs(pid as u32) {
        return false;
    }
    if let Some((p, l)) = seam_claude()
        && p == pid
    {
        return l == lstart;
    }
    start_time(pid as u32).is_some_and(|now| now == lstart)
}

/// A process's start time as alive() reads it now.
#[derive(Debug)]
enum Now {
    Text(String),
    /// None, and not for lack of access (Perl's undef: alive since 0.1.11, alive-unknown).
    Unknown,
    /// Windows: the process refuses the query (W-PROC-3: alive). Never on unix.
    Denied,
}

/// alive()'s last step: the start time read now against the recorded one.
fn same_start(now: &Now, lstart: &str) -> bool {
    match now {
        Now::Text(t) => same_start_text(t, lstart),
        Now::Unknown | Now::Denied => true,
    }
}

/// identity::same_start: two start times are the same time. Unless both have English day and month
/// names, their day of the month, time and year decide (the module text).
pub(crate) fn same_start_text(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    // a name may end in a space (Estonian `jaan `): runs of spaces count as one
    let words = |t| -> Vec<&str> { str::split(t, ' ').filter(|w| !w.is_empty()).collect() };
    let (a, b) = (words(a), words(b));
    let english = |w: &[&str]| matches!(w, [d, m, _, ..] if timefmt::DAYS.contains(d) && timefmt::MONS.contains(m));
    if english(&a) && english(&b) {
        return a == b;
    }
    start_tail(&a).is_some_and(|t| start_tail(&b) == Some(t))
}

/// Whether two start times may be one instant: they are the same, or they differ as the clocks of two
/// time zones do (whole quarters of an hour, 26 hours at most; of one with names in another language the
/// clock alone says it). A record written before the machine's time zone changed is such a one: its
/// process has not ended by that. A text of no such form is no start time, so another one.
pub(crate) fn may_be_same_start(a: &str, b: &str) -> bool {
    if same_start_text(a, b) {
        return true;
    }
    let words = |t| -> Vec<&str> { str::split_whitespace(t).collect() };
    let (a, b) = (words(a), words(b));
    let clocks = start_tail(&a).zip(start_tail(&b));
    let Some(([_, a_time, _], [_, b_time, _])) = clocks else {
        return false;
    };
    if let (Some(a), Some(b)) = (lstart_epoch(&a.join(" ")), lstart_epoch(&b.join(" "))) {
        let d = a.abs_diff(b);
        return d.is_multiple_of(900) && d <= 26 * 3600;
    }
    let seconds = |t: &str| {
        t.split(':')
            .fold(0i64, |n, p| n * 60 + p.parse().unwrap_or(0))
    };
    (seconds(a_time) - seconds(b_time)) % 900 == 0
}

/// The end of a start time behind its day and month names, each of one or more words (Vietnamese
/// `Thg 1`): `D`, `HH:MM:SS`, `YYYY`; None in any other form.
fn start_tail<'a>(words: &[&'a str]) -> Option<[&'a str; 3]> {
    let &[ref names @ .., day, time, year] = words else {
        return None;
    };
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    let clock = time.len() == 8
        && time.bytes().enumerate().all(|(i, b)| match i {
            2 | 5 => b == b':',
            _ => b.is_ascii_digit(),
        });
    let whole = names.len() >= 2 && clock && year.len() == 4 && digits(year);
    (whole && matches!(day.len(), 1 | 2) && digits(day)).then_some([day, time, year])
}

/// Perl's `getppid`, with no test seam (jobrec::caller_ok). Windows: 0 when the parent is not kept
/// (W-PROC-2).
pub fn parent() -> i64 {
    i64::from(os::my_ppid())
}

/// identity::host: uname's node name, `unknown` when there is none.
pub fn host() -> String {
    os::host().unwrap_or_else(|| "unknown".to_string())
}

/// identity::claude_pid's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Claude {
    pub pid: i64,
    /// The start time: a plain value as its record holds it, else a byte string read now.
    pub lstart: Option<Val>,
    pub found: bool,
}

/// identity::_is_claude: trailing white space off, then the base name is `claude` or
/// `claude.exe`, or the path ends in `/claude/versions/<one part>`.
pub fn is_claude(comm: &[u8]) -> bool {
    is_claude_for(comm, cfg!(windows))
}

/// `is_claude` under Windows rules (`windows`: `\` is a separator too, W-PROC-2) or unix
/// rules, so the Windows rule runs on any OS (`__test w_proc_2`).
fn is_claude_for(comm: &[u8], windows: bool) -> bool {
    let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c');
    let end = comm.len() - comm.iter().rev().take_while(|b| ws(b)).count();
    let c = &comm[..end];
    let sep = |b: &u8| *b == b'/' || (windows && *b == b'\\');
    // util::basename: s{/+$}{}, then s{^.*/}{} (`.` stops at a newline: only the first line's
    // last separator counts).
    let t = &c[..c.len() - c.iter().rev().take_while(|b| sep(b)).count()];
    let first_line = t.iter().position(|&b| b == b'\n').unwrap_or(t.len());
    let base = match t[..first_line].iter().rposition(sep) {
        Some(i) => &t[i + 1..],
        None => t,
    };
    if base == b"claude" || base == b"claude.exe" {
        return true;
    }
    // m{/claude/versions/[^/]+$}
    let needle: &[&[u8]] = if windows {
        &[b"/claude/versions/", b"\\claude\\versions\\"]
    } else {
        &[b"/claude/versions/"]
    };
    needle.iter().any(|n| {
        c.windows(n.len()).rposition(|w| w == *n).is_some_and(|i| {
            let tail = &c[i + n.len()..];
            !tail.is_empty() && !tail.iter().any(sep)
        })
    })
}

/// identity::_parent_and_comm: (ppid, comm) of a pid, None when it has none; from
/// STORE_TEST_PROC's table when that is set.
pub fn parent_and_comm(pid: u32) -> Option<(u32, Vec<u8>)> {
    match crate::seams::get("STORE_TEST_PROC").filter(|v| !v.is_empty()) {
        Some(p) => fake_proc(&fs::read_file(&fs::os_text(&p), None)?, pid),
        None => os::parent_and_comm(pid),
    }
}

/// Perl's `\s` over bytes.
fn is_ws(b: &u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c')
}

/// `^\s*(\d+)\s+` at the start of `s`: the digits and what follows them.
fn number_field(s: &[u8]) -> Option<(&[u8], &[u8])> {
    let s = &s[s.iter().take_while(|b| is_ws(b)).count()..];
    let n = s.iter().take_while(|b| b.is_ascii_digit()).count();
    let w = s[n..].iter().take_while(|b| is_ws(b)).count();
    (n > 0 && w > 0).then(|| (&s[..n], &s[n + w..]))
}

/// identity::_fake_proc: the first `^\s*(\d+)\s+(\d+)\s+(.*?)\s*$` line of the table whose pid is
/// `pid`.
fn fake_proc(table: &[u8], pid: u32) -> Option<(u32, Vec<u8>)> {
    table.split(|&b| b == b'\n').find_map(|line| {
        let (p, rest) = number_field(line)?;
        let (ppid, comm) = number_field(rest)?;
        if ascii_u64(p) != Some(u64::from(pid)) {
            return None;
        }
        let end = comm.len() - comm.iter().rev().take_while(|b| is_ws(b)).count();
        Some((u32::try_from(ascii_u64(ppid)?).ok()?, comm[..end].to_vec()))
    })
}

/// identity::_exe: the path of a process's executable, None when it cannot be read.
pub fn exe(pid: u32) -> Option<Vec<u8>> {
    os::exe(pid)
}

/// Command names that are never the Claude Code binary: no executable is read for them.
const NOT_CLAUDE: &[&[u8]] = &[
    b"sh",
    b"bash",
    b"zsh",
    b"dash",
    b"ash",
    b"ksh",
    b"mksh",
    b"fish",
    b"env",
    b"perl",
    b"sudo",
    b"timeout",
    b"gtimeout",
    b"nice",
    b"nohup",
];

/// identity::_never_claude: no command, or one whose first word is a `NOT_CLAUDE` name (a login
/// shell's leading `-` taken off).
fn never_claude(comm: &[u8]) -> bool {
    if comm.is_empty() {
        return true;
    }
    let word = &comm[..comm.iter().position(is_ws).unwrap_or(comm.len())];
    let base = fs::basename(word);
    NOT_CLAUDE.contains(&base.strip_prefix(b"-").unwrap_or(&base))
}

/// The most executables one walk reads (`$EXE_PROBES`).
const EXE_PROBES: usize = 3;

/// identity::_by_exe: the first of the processes (nearest first) whose executable is the Claude
/// Code binary. One that cannot be read ends the scan: a process past it (a background worker's
/// pty host, which runs the binary too) is never taken in its place.
fn by_exe(
    below: &[(u32, Vec<u8>)],
    exe: impl Fn(u32) -> Option<Vec<u8>>,
    claude: impl Fn(&[u8]) -> bool,
) -> Option<u32> {
    below
        .iter()
        .filter(|(_, comm)| !never_claude(comm))
        .take(EXE_PROBES)
        .map_while(|&(pid, _)| exe(pid).map(|x| (pid, x)))
        .find(|(_, x)| claude(x))
        .map(|(pid, _)| pid)
}

/// identity::claude_pid: the nearest Claude Code process among the parents (12 steps at most),
/// else the parent (found false). `sid_dir` is rc::sid_dir, the session's folder, whose
/// classic-alive.json gives the start time when it names the same pid; None without a session.
/// After `own_start` that file is not read. Cached for the process, whatever a later call passes.
pub fn claude_pid(sid_dir: Option<&[u8]>) -> Claude {
    static CACHED: OnceLock<Claude> = OnceLock::new();
    let sid_dir = sid_dir.filter(|_| OWN_START.get().is_none());
    CACHED.get_or_init(|| walk(sid_dir)).clone()
}

static OWN_START: OnceLock<()> = OnceLock::new();

/// This process is hook SessionStart, the writer of classic-alive.json: a new Claude Code may have the pid of
/// the session's earlier one, whose start time that record holds, so `claude_pid` reads the time itself.
pub fn own_start() {
    let _ = OWN_START.set(());
}

/// The pid_lstart of `<sid_dir>/classic-alive.json` when that record names this pid.
fn recorded_start(sid_dir: &[u8], pid: i64) -> Option<Val> {
    let path = [sid_dir, b"/classic-alive.json"].concat();
    let rec = jsonc::decode(&fs::read_file(&path, Some(4096))?).ok()?;
    if !util::is_hash(&rec) || all_digits_pid(&util::plain_at(&rec, "pid")?.b) != Some(pid) {
        return None;
    }
    let l = rec.get("pid_lstart")?;
    util::has_nonspace(&util::plain(l)?).then(|| l.clone())
}

/// A start time read from the system, as Perl holds it.
fn start_val(text: &str) -> Val {
    Val::Str(PStr::bytes(text.as_bytes()))
}

/// `\A[1-9][0-9]*\z` as a number; None past i64, where Perl has a float (no pid is that large).
fn all_digits_pid(v: &[u8]) -> Option<i64> {
    if v.first().is_none_or(|&c| c == b'0') || !v.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(v).ok()?.parse().ok()
}

/// STORE_TEST_PPID's `\A[0-9]+\z` (test mode only).
fn seam_ppid() -> Option<u32> {
    let v = crate::seams::get("STORE_TEST_PPID")?;
    let v = v.to_str()?;
    v.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| v.parse().ok())?
}

/// The launcher's parent, when STORE_LAUNCHER_PARENT is of the shell `parent`.
fn launcher_parent(parent: u32) -> Option<u32> {
    if cfg!(windows) {
        return None;
    }
    let v = fs::os_text(&crate::seams::env("STORE_LAUNCHER_PARENT")?);
    let colon = v.iter().position(|&b| b == b':')?;
    let shell = all_digits_pid(&v[..colon])?;
    let from = all_digits_pid(&v[colon + 1..])?;
    (shell == i64::from(parent)).then(|| u32::try_from(from).ok())?
}

fn walk(sid_dir: Option<&[u8]>) -> Claude {
    if let Some((pid, lstart)) = seam_claude() {
        if let Ok(p) = u32::try_from(pid) {
            start_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(p, Some(lstart.clone()));
        }
        return Claude {
            pid,
            lstart: Some(start_val(&lstart)),
            found: crate::seams::get("STORE_TEST_CLAUDE_FOUND").is_none_or(|v| v != "0"),
        };
    }
    let env = crate::seams::env("CLAUDE_PID").map(|v| crate::plat::fs::os_text(&v));
    let parent = seam_ppid().unwrap_or_else(os::my_ppid);
    let (pid, found) = walk_from(
        launcher_parent(parent).unwrap_or(parent),
        env.as_deref(),
        UTIL_OS,
        parent_and_comm,
        exe,
        is_claude,
    );
    Claude {
        pid,
        lstart: sid_dir.and_then(|d| recorded_start(d, pid)).or_else(|| {
            let now = u32::try_from(pid).ok().and_then(start_time)?;
            Some(start_val(&now))
        }),
        found,
    }
}

/// util::os's answer for this build (Perl's `$^O`: `MSWin32` for a native Windows perl, as the
/// native helper is; Git Bash's perl answers `msys`, Cygwin's `cygwin`, which no native build
/// is). Only E-5's OS test (`e5_anchor`) reads it.
const UTIL_OS: &str = if cfg!(windows) {
    "MSWin32"
} else if cfg!(target_os = "macos") {
    "darwin"
} else if cfg!(target_os = "linux") {
    "linux"
} else {
    "unknown"
};

/// identity::claude_pid's walk from `first` (the parent this process starts from; Windows:
/// 0 when the snapshot's parent is not kept, W-PROC-2): (the Claude Code pid, true), else
/// (`first`, false). `step` is `parent_and_comm`, `exe` is `exe`, `claude` is `is_claude` (all
/// passed in, so `__test w_proc_2` runs the walk on a canned table under either OS's rules). E-5
/// first (`e5_anchor`, `claude_pid` the CLAUDE_PID variable's bytes, `util_os` util::os's
/// answer); then up to 12 processes, ending at a pid <= 1 or one with no parent and command. The
/// anchor is the first that CLAUDE_PID names (before its parent is read) or whose command
/// `claude` takes; a process below it whose executable `claude` takes (`by_exe`) wins over it.
fn walk_from(
    first: u32,
    claude_pid: Option<&[u8]>,
    util_os: &str,
    step: impl Fn(u32) -> Option<(u32, Vec<u8>)>,
    exe: impl Fn(u32) -> Option<Vec<u8>>,
    claude: impl Fn(&[u8]) -> bool,
) -> (i64, bool) {
    if let Some(pid) = e5_anchor(first, claude_pid, util_os) {
        return (pid, true);
    }
    let named = claude_pid.and_then(env_pid);
    let mut below: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut pid = first;
    for _ in 0..12 {
        if pid <= 1 {
            break;
        }
        let next = if named == Some(i64::from(pid)) {
            None
        } else {
            let Some((ppid, comm)) = step(pid) else {
                break;
            };
            (!claude(&comm)).then_some((ppid, comm))
        };
        let Some((ppid, comm)) = next else {
            let w = by_exe(&below, exe, claude).unwrap_or(pid);
            return (i64::from(w), true);
        };
        below.push((pid, comm));
        pid = ppid;
    }
    (i64::from(first), false)
}

/// The CLAUDE_PID variable's `^[1-9][0-9]*$` (Perl's `$` also takes one trailing newline). A
/// value past i64 is None (Perl's `0 + $v` makes it a float; no pid is that large).
fn env_pid(v: &[u8]) -> Option<i64> {
    all_digits_pid(v.strip_suffix(b"\n").unwrap_or(v))
}

/// E-5, as the release's 0.1.11 identity.pm `_walk` rules it: a walk that starts at pid <= 1
/// under MSYS or Cygwin (`util_os`, util::os: Git Bash's perl sees getppid() = 1 in a hook, so
/// it has no parent chain to read) anchors on CLAUDE_PID, which Claude Code sets to its own pid
/// for hooks (`env_pid`). Anywhere else (a native build, whose util::os is never msys or cygwin;
/// a unix orphan, whose CLAUDE_PID may name an ended process) None: the walk stays degraded.
fn e5_anchor(first: u32, claude_pid: Option<&[u8]>, util_os: &str) -> Option<i64> {
    if first > 1 || !matches!(util_os, "msys" | "cygwin") {
        return None;
    }
    claude_pid.and_then(env_pid)
}

#[cfg(target_os = "linux")]
mod os {
    use crate::timefmt;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    /// identity::_proc: /proc, or STORE_TEST_PROC_ROOT's absolute path in test mode.
    fn proc_root() -> PathBuf {
        crate::seams::get("STORE_TEST_PROC_ROOT")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from("/proc"))
    }

    fn stat(pid: u32) -> Option<Vec<u8>> {
        std::fs::read(proc_root().join(format!("{pid}/stat"))).ok()
    }

    /// identity::_btime: /proc/stat's `^btime (\d+)` (multi-line), else 0; cached.
    fn btime() -> i64 {
        static BTIME: OnceLock<i64> = OnceLock::new();
        *BTIME.get_or_init(|| {
            let raw = std::fs::read(proc_root().join("stat")).unwrap_or_default();
            raw.split(|&b| b == b'\n')
                .find_map(|line| {
                    let d = line.strip_prefix(b"btime ")?;
                    let n = d.iter().take_while(|b| b.is_ascii_digit()).count();
                    std::str::from_utf8(&d[..n]).ok()?.parse().ok()
                })
                .unwrap_or(0)
        })
    }

    fn hz() -> u64 {
        // SAFETY: sysconf takes a constant and returns a number.
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        if hz > 0 { hz as u64 } else { 100 }
    }

    pub fn start_epoch(pid: u32) -> Option<i64> {
        let (_, _, ticks) = super::proc_stat(&stat(pid)?)?;
        btime().checked_add(i64::try_from(ticks / hz()).ok()?)
    }

    /// The system's own /proc; its ticks and CLOCK_BOOTTIME count from the same moment.
    pub fn age_ms(pid: u32) -> Option<i64> {
        let (_, _, ticks) = super::proc_stat(&std::fs::read(format!("/proc/{pid}/stat")).ok()?)?;
        let start = i64::try_from(ticks.checked_mul(1000)? / hz()).ok()?;
        let mut t = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: t is writable.
        let r = unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) };
        #[allow(clippy::unnecessary_cast)] // 32 bits on some targets
        let now = t.tv_sec as i64 * 1000 + t.tv_nsec as i64 / 1_000_000;
        (r == 0 && start > 0).then_some(now - start)
    }

    pub fn start_time(pid: u32) -> Option<String> {
        let epoch = start_epoch(pid)?;
        let t = timefmt::localtime(epoch)?;
        let day = timefmt::DAYS[t.wday as usize % 7];
        let mon = timefmt::MONS[(t.mon as usize + 11) % 12];
        Some(timefmt::lstart_text(&t, day, mon).replace("  ", " "))
    }

    pub fn parent_and_comm(pid: u32) -> Option<(u32, Vec<u8>)> {
        let (comm, ppid, _) = super::proc_stat(&stat(pid)?)?;
        Some((u32::try_from(ppid).ok()?, exe(pid).unwrap_or(comm)))
    }

    /// readlink /proc/<pid>/exe (the system's, whatever STORE_TEST_PROC_ROOT says, as Perl).
    pub fn exe(pid: u32) -> Option<Vec<u8>> {
        std::fs::read_link(format!("/proc/{pid}/exe"))
            .ok()
            .map(|p| p.into_os_string().into_encoded_bytes())
    }

    pub fn pid_runs(pid: u32) -> bool {
        super::unix_pid_runs(pid)
    }

    pub fn start_denied(_pid: u32) -> bool {
        false
    }

    pub fn host() -> Option<String> {
        super::unix_host()
    }

    pub fn my_ppid() -> u32 {
        std::os::unix::process::parent_id()
    }
}

#[cfg(target_os = "macos")]
mod os {
    use crate::timefmt;

    /// struct kinfo_proc (sys/sysctl.h, 64-bit): 648 bytes; kp_proc.p_un.__p_starttime.tv_sec
    /// at 0 (what `ps -o lstart` prints), kp_proc.p_stat at 36, kp_proc.p_comm[17] at 243,
    /// kp_eproc.e_ucred.cr_uid at 420, kp_eproc.e_ppid at 560. tests/timefmt.rs checks them
    /// against ps for every process, tests/ident.rs the uid's use.
    const KINFO_SIZE: usize = 648;
    const P_STAT: usize = 36;
    const SZOMB: u8 = 5;
    const P_COMM: usize = 243;
    const CR_UID: usize = 420;
    const E_PPID: usize = 560;

    fn kinfo(pid: u32) -> Option<Vec<u8>> {
        let pid = libc::c_int::try_from(pid).ok()?;
        let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
        let mut buf = vec![0u8; KINFO_SIZE];
        let mut len: libc::size_t = buf.len();
        // SAFETY: mib has 4 names; buf and len describe a writable buffer.
        let r = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                4,
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        (r == 0 && len == KINFO_SIZE).then_some(buf)
    }

    /// From __p_starttime, whose tv_usec is an i32 at 8.
    pub fn age_ms(pid: u32) -> Option<i64> {
        let k = kinfo(pid)?;
        let sec = i64::from_ne_bytes(k[0..8].try_into().ok()?);
        let usec = i32::from_ne_bytes(k[8..12].try_into().ok()?);
        let start = sec.checked_mul(1000)? + i64::from(usec) / 1000;
        (sec > 0).then(|| timefmt::clock_ms() - start)
    }

    pub fn start_time(pid: u32) -> Option<String> {
        // `ps -p 0` exits 1: kernel_task has no ps line
        if pid == 0 {
            return None;
        }
        let k = kinfo(pid)?;
        let sec = i64::from_ne_bytes(k[0..8].try_into().ok()?);
        if sec <= 0 {
            return None;
        }
        timefmt::lstart(sec)
    }

    /// argv[0] from KERN_PROCARGS2 (argc, the exec path, NUL padding, then argv).
    fn argv0(pid: libc::c_int) -> Option<Vec<u8>> {
        let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
        let mut argmax: libc::c_int = 0;
        let mut len: libc::size_t = std::mem::size_of::<libc::c_int>();
        // SAFETY: two names; argmax and len describe a writable c_int.
        let r = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                2,
                (&mut argmax as *mut libc::c_int).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if r != 0 || argmax <= 4 {
            return None;
        }
        let mut buf = vec![0u8; argmax as usize];
        let mut len: libc::size_t = buf.len();
        let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        // SAFETY: three names; buf and len describe a writable buffer.
        let r = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                3,
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if r != 0 || len < 4 {
            return None;
        }
        let buf = &buf[..len.min(buf.len())];
        let argc = i32::from_ne_bytes(buf[0..4].try_into().ok()?);
        if argc < 1 {
            return None;
        }
        let rest = &buf[4..];
        let exec_end = rest.iter().position(|&b| b == 0)?;
        let rest = &rest[exec_end..];
        let start = rest.iter().position(|&b| b != 0)?;
        let rest = &rest[start..];
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        Some(rest[..end].to_vec())
    }

    pub fn parent_and_comm(pid: u32) -> Option<(u32, Vec<u8>)> {
        if pid == 0 {
            return None;
        }
        let k = kinfo(pid)?;
        let ppid = i32::from_ne_bytes(k[E_PPID..E_PPID + 4].try_into().ok()?);
        let comm = match argv0(pid as libc::c_int) {
            _ if k[P_STAT] == SZOMB => b"<defunct>".to_vec(),
            Some(a) => a,
            None => {
                let c = &k[P_COMM..P_COMM + 17];
                let n = c.iter().position(|&b| b == 0).unwrap_or(c.len());
                [b"(".as_slice(), &c[..n], b")"].concat()
            }
        };
        let comm = ps_vis(&comm);
        // ps -o ppid=,comm= read by `^\s*(\d+)\s+(.*?)\s*$`: comm without its outer white space
        // (after ps's escaping only spaces are left)
        let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c');
        let lead = comm.iter().take_while(|b| ws(b)).count();
        let trail = comm[lead..].iter().rev().take_while(|b| ws(b)).count();
        Some((
            u32::try_from(ppid).ok()?,
            comm[lead..comm.len() - trail].to_vec(),
        ))
    }

    /// The executable's path (proc_pidpath), None for another user's process, whose files lsof,
    /// Perl's reader, does not list.
    pub fn exe(pid: u32) -> Option<Vec<u8>> {
        let k = kinfo(pid)?;
        let uid = libc::uid_t::from_ne_bytes(k[CR_UID..CR_UID + 4].try_into().ok()?);
        // SAFETY: no arguments.
        let me = unsafe { libc::geteuid() };
        if me != 0 && uid != me {
            return None;
        }
        let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: buf's length is passed; proc_pidpath writes at most that.
        let n = unsafe {
            libc::proc_pidpath(
                pid as libc::c_int,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
            )
        };
        let n = usize::try_from(n).ok().filter(|&n| n > 0)?;
        buf.truncate(n);
        Some(buf)
    }

    /// What Apple's ps prints for comm in the C locale: vis(3) with VIS_TAB | VIS_NL |
    /// VIS_NOSLASH, byte by byte. Printable ASCII and space as they are; tab, newline and
    /// 0xa0 (a high-bit space) as 3-digit octal; any other byte as `M` for the high bit, then
    /// `^X` for a control character (`^?` for DEL) or `-X`.
    pub fn ps_vis(s: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len());
        for &b in s {
            match b {
                b' '..=b'~' => out.push(b),
                b'\t' | b'\n' | 0xa0 => {
                    out.extend_from_slice(format!("\\{:03o}", b).as_bytes());
                }
                _ => {
                    if b & 0x80 != 0 {
                        out.push(b'M');
                    }
                    let c = b & 0x7f;
                    match c {
                        0x7f => out.extend_from_slice(b"^?"),
                        0..=0x1f => out.extend_from_slice(&[b'^', c + b'@']),
                        _ => out.extend_from_slice(&[b'-', c]),
                    }
                }
            }
        }
        out
    }

    pub fn pid_runs(pid: u32) -> bool {
        super::unix_pid_runs(pid)
    }

    pub fn start_denied(_pid: u32) -> bool {
        false
    }

    pub fn host() -> Option<String> {
        super::unix_host()
    }

    pub fn my_ppid() -> u32 {
        std::os::unix::process::parent_id()
    }
}

/// W-PROC-2 (Windows walk): a parent is followed only when both creation times are known and
/// the parent's is not later than the child's (`__test w_proc_2` runs it on every OS).
fn parent_kept(child_created: Option<u64>, parent_created: Option<u64>) -> bool {
    matches!((child_created, parent_created), (Some(c), Some(p)) if p <= c)
}

#[cfg(unix)]
fn unix_pid_runs(pid: u32) -> bool {
    let Ok(p) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the pid exists and may be signalled.
    let r = unsafe { libc::kill(p, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(unix)]
fn unix_host() -> Option<String> {
    // SAFETY: utsname is plain data that uname fills.
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut u) } != 0 {
        return None;
    }
    let n: Vec<u8> = u
        .nodename
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c.to_ne_bytes()[0])
        .collect();
    Some(host_text(n))
}

/// identity::host's characters: the name read as UTF-8, else each byte as Latin-1.
#[cfg(unix)]
fn host_text(name: Vec<u8>) -> String {
    String::from_utf8(name)
        .unwrap_or_else(|e| e.as_bytes().iter().map(|&b| char::from(b)).collect())
}

#[cfg(windows)]
mod os {
    use crate::timefmt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, GetLastError,
        INVALID_HANDLE_VALUE, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::SystemInformation::{
        ComputerNameDnsHostname, GetComputerNameExW,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    fn zero_ft() -> FILETIME {
        FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        }
    }

    /// GetProcessTimes' creation time (FILETIME ticks), None when the process cannot be opened
    /// with limited query rights or the call fails.
    fn created(pid: u32) -> Option<u64> {
        // SAFETY: a handle opened here is closed here; the FILETIMEs are plain data.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let (mut c, mut e, mut k, mut u) = (zero_ft(), zero_ft(), zero_ft(), zero_ft());
            let ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
            CloseHandle(h);
            if ok == 0 {
                return None;
            }
            Some((u64::from(c.dwHighDateTime) << 32) | u64::from(c.dwLowDateTime))
        }
    }

    pub fn start_time(pid: u32) -> Option<String> {
        timefmt::lstart(timefmt::filetime_to_epoch(created(pid)?))
    }

    /// W-PROC-3: the process exists but refuses a limited query (access denied).
    pub fn start_denied(pid: u32) -> bool {
        // SAFETY: a handle opened here is closed here.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            CloseHandle(h);
            false
        }
    }

    /// The image's full Win32 path (`C:\...\claude.exe`), None when it cannot be read.
    fn image_path(pid: u32) -> Option<Vec<u8>> {
        // SAFETY: a handle opened here is closed here; buf and n describe a writable UTF-16
        // buffer, n in characters.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = vec![0u16; 32768];
            let mut n = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n);
            CloseHandle(h);
            if ok == 0 || n == 0 {
                return None;
            }
            Some(String::from_utf16_lossy(&buf[..n as usize]).into_bytes())
        }
    }

    pub fn exe(pid: u32) -> Option<Vec<u8>> {
        image_path(pid)
    }

    /// W-PROC-2: `ppid` when that process was created no later than `child` (Windows reuses
    /// pids, so a snapshot's parent pid can name a later, unrelated process); else 0, which
    /// ends the walk, also when either creation time cannot be read.
    fn older_parent(child: u32, ppid: u32) -> u32 {
        if super::parent_kept(created(child), created(ppid)) {
            ppid
        } else {
            0
        }
    }

    fn snapshot_entry(pid: u32) -> Option<(u32, Vec<u8>)> {
        // SAFETY: the snapshot handle is closed here; the entry is plain data with its size set.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut found = None;
            if Process32FirstW(snap, &mut e) != 0 {
                loop {
                    if e.th32ProcessID == pid {
                        let n = e
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(e.szExeFile.len());
                        let name = String::from_utf16_lossy(&e.szExeFile[..n]);
                        found = Some((e.th32ParentProcessID, name.into_bytes()));
                        break;
                    }
                    if Process32NextW(snap, &mut e) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
            found
        }
    }

    pub fn parent_and_comm(pid: u32) -> Option<(u32, Vec<u8>)> {
        let (ppid, exe) = snapshot_entry(pid)?;
        Some((older_parent(pid, ppid), image_path(pid).unwrap_or(exe)))
    }

    /// A question that fails is no answer: only ERROR_INVALID_PARAMETER (no process has the pid) and an
    /// exit code say that it ended.
    pub fn probe(pid: u32) -> super::Probe {
        use super::Probe::{Gone, Runs, Unknown};
        // SAFETY: a handle opened here is closed here.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return match GetLastError() {
                    ERROR_INVALID_PARAMETER => Gone,
                    ERROR_ACCESS_DENIED => Runs,
                    _ => Unknown,
                };
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            match ok {
                0 => Unknown,
                _ if code == STILL_ACTIVE as u32 => Runs,
                _ => Gone,
            }
        }
    }

    pub fn pid_runs(pid: u32) -> bool {
        probe(pid) != super::Probe::Gone
    }

    pub fn host() -> Option<String> {
        let mut buf = [0u16; 256];
        let mut n = buf.len() as u32;
        // SAFETY: buf and n describe a writable UTF-16 buffer.
        let ok = unsafe { GetComputerNameExW(ComputerNameDnsHostname, buf.as_mut_ptr(), &mut n) };
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }

    pub fn age_ms(_pid: u32) -> Option<i64> {
        None
    }

    pub fn my_ppid() -> u32 {
        // SAFETY: no arguments.
        let me = unsafe { GetCurrentProcessId() };
        snapshot_entry(me)
            .map(|(ppid, _)| older_parent(me, ppid))
            .unwrap_or(0)
    }
}

// ---------------------------------------------------------------- __test builtin

/// This file's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[
        Builtin {
            name: "proc_ident",
            run: proc_ident,
        },
        Builtin {
            name: "w_proc_2",
            run: w_proc_2,
        },
    ]
}

/// One process of a `w_proc_2` line's table: as a Toolhelp32 snapshot (pid, parent pid) and
/// QueryFullProcessImageNameW (image) give it, with GetProcessTimes' creation time (FILETIME
/// ticks; None: it cannot be read). Under unix rules the image is what `ps -o comm=` prints and
/// the creation time is not read.
struct Proc {
    pid: u32,
    ppid: u32,
    image: Vec<u8>,
    created: Option<u64>,
}

/// The keys a `w_proc_2` line's `in` may hold (tests/vectors/README.md, w_proc_2's row).
const W_PROC_2_KEYS: &[&str] = &["os", "self", "procs", "claude_pid", "util_os"];

/// `__test w_proc_2` (tests/vectors/README.md, w_proc_2's row): claude_pid's walk (`walk_from`,
/// the code the real walk runs) on a canned process table, under the line's OS rules: `self`
/// is this helper's pid in the table; under Windows rules a parent is followed only when both
/// creation times are known and the parent's is not later than its child's (`parent_kept`,
/// W-PROC-2), so the walk starts at 0 when this helper's own parent is not kept, and `\`
/// separates in the image (`is_claude_for`); under unix rules the parent pid as it is. A pid
/// with no row has no parent and command. `claude_pid` is the CLAUDE_PID variable's text
/// (absent: unset), `util_os` util::os's answer (default `MSWin32` on a windows line, `linux`
/// on a unix one; E-5's OS test). Out: `{"pid", "found"}` (claude_pid's, without lstart).
fn w_proc_2(_ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    use crate::plat::OsKind;
    let Tv::Obj(kv) = input else {
        return Err("in: not an object".into());
    };
    if let Some((k, _)) = kv
        .iter()
        .find(|(k, _)| !W_PROC_2_KEYS.contains(&k.as_str()))
    {
        return Err(format!("in: unknown key {k:?}"));
    }
    let os = input
        .get("os")
        .and_then(Tv::as_str)
        .and_then(OsKind::parse)
        .ok_or("in.os: not \"unix\" or \"windows\"")?;
    let windows = os == OsKind::Windows;
    let pid_of = |v: Option<&Tv>, what: &str| -> Result<u32, String> {
        v.and_then(Tv::as_i64)
            .and_then(|p| u32::try_from(p).ok())
            .ok_or_else(|| format!("{what}: not a pid"))
    };
    let me = pid_of(input.get("self"), "in.self")?;
    let mut procs: Vec<Proc> = Vec::new();
    for (i, p) in input
        .get("procs")
        .and_then(Tv::as_arr)
        .ok_or("in.procs: not an array")?
        .iter()
        .enumerate()
    {
        let Tv::Obj(pk) = p else {
            return Err(format!("in.procs[{i}]: not an object"));
        };
        if let Some((k, _)) = pk
            .iter()
            .find(|(k, _)| !["pid", "ppid", "image", "created"].contains(&k.as_str()))
        {
            return Err(format!("in.procs[{i}]: unknown key {k:?}"));
        }
        let created = match p.get("created") {
            None => None,
            Some(v) => Some(
                v.as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .ok_or_else(|| format!("in.procs[{i}].created: not a decimal string"))?,
            ),
        };
        let row = Proc {
            pid: pid_of(p.get("pid"), &format!("in.procs[{i}].pid"))?,
            ppid: pid_of(p.get("ppid"), &format!("in.procs[{i}].ppid"))?,
            image: p
                .get("image")
                .and_then(Tv::as_str)
                .ok_or_else(|| format!("in.procs[{i}].image: not a string"))?
                .as_bytes()
                .to_vec(),
            created,
        };
        if procs.iter().any(|q| q.pid == row.pid) {
            return Err(format!("in.procs[{i}]: pid {} twice", row.pid));
        }
        procs.push(row);
    }
    let claude_pid = match input.get("claude_pid") {
        None => None,
        Some(v) => Some(
            v.as_str()
                .ok_or("in.claude_pid: not a string")?
                .as_bytes()
                .to_vec(),
        ),
    };
    let util_os = match input.get("util_os") {
        None if windows => "MSWin32",
        None => "linux",
        Some(v) => v.as_str().ok_or("in.util_os: not a string")?,
    };
    let row = |pid: u32| procs.iter().find(|p| p.pid == pid);
    let parent = |child: &Proc| {
        if !windows || parent_kept(child.created, row(child.ppid).and_then(|p| p.created)) {
            child.ppid
        } else {
            0
        }
    };
    let first = parent(row(me).ok_or("in.self: not in in.procs")?);
    let (pid, found) = walk_from(
        first,
        claude_pid.as_deref(),
        util_os,
        |pid| row(pid).map(|p| (parent(p), p.image.clone())),
        |pid| row(pid).map(|p| p.image.clone()),
        |comm| is_claude_for(comm, windows),
    );
    Ok(obj(vec![("pid", Tv::num(pid)), ("found", Tv::Bool(found))]))
}

fn obj(pairs: Vec<(&str, Tv)>) -> Tv {
    Tv::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn opt_str(v: Option<String>) -> Tv {
    v.map(Tv::Str).unwrap_or(Tv::Null)
}

fn pid_in(input: &Tv) -> Result<u32, String> {
    input
        .get("pid")
        .and_then(Tv::as_i64)
        .and_then(|p| u32::try_from(p).ok())
        .ok_or_else(|| "in.pid: not a pid".to_string())
}

fn proc_ident(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let f = input
        .get("fn")
        .and_then(Tv::as_str)
        .ok_or("in.fn: not a string")?;
    let v = match f {
        "start_time" => opt_str(read_start_time(pid_in(input)?)),
        "lstart_epoch" => {
            let l = input
                .get("lstart")
                .and_then(Tv::as_str)
                .ok_or("in.lstart: not a string")?;
            let tz = input.get("tz").and_then(Tv::as_str);
            timefmt::with_tz(tz, || lstart_epoch(l))
                .map(Tv::num)
                .unwrap_or(Tv::Null)
        }
        "alive" => {
            let pid = input.get("pid").and_then(Tv::as_i64);
            let lstart = input.get("lstart").and_then(Tv::as_str);
            Tv::Bool(alive(pid, lstart))
        }
        "alive_verified" => {
            let pid = input.get("pid").and_then(Tv::as_i64);
            let lstart = input.get("lstart").and_then(Tv::as_str);
            Tv::Bool(alive_verified(pid, lstart))
        }
        "exe" => exe(pid_in(input)?).map_or(Tv::Null, |x| Tv::text(&x)),
        "host" => Tv::Str(host()),
        "claude_pid" => {
            let dir = input.get("sid_dir").map(|d| ctx.bytes(d)).transpose()?;
            let c = claude_pid(dir.as_deref());
            let l = c.lstart.unwrap_or(Val::Null);
            obj(vec![
                ("pid", Tv::num(c.pid)),
                // its JSON, and whether a text is a character string
                ("lstart", Tv::parse(&jsonc::encode_bytes(&l))?),
                ("chars", Tv::Bool(matches!(&l, Val::Str(p) if p.utf8))),
                ("found", Tv::Bool(c.found)),
            ])
        }
        "parent_and_comm" => match parent_and_comm(pid_in(input)?) {
            Some((ppid, comm)) => obj(vec![("ppid", Tv::num(ppid)), ("comm", Tv::text(&comm))]),
            None => Tv::Null,
        },
        "proc_stat" => {
            let line = ctx.bytes(input.get("line").ok_or("in.line: missing")?)?;
            match proc_stat(&line) {
                Some((comm, ppid, start)) => obj(vec![
                    ("comm", Tv::text(&comm)),
                    ("ppid", Tv::num(ppid)),
                    ("start", Tv::num(start)),
                ]),
                None => Tv::Null,
            }
        }
        "is_claude" => {
            let comm = ctx.bytes(input.get("comm").ok_or("in.comm: missing")?)?;
            Tv::Bool(is_claude(&comm))
        }
        other => return Err(format!("proc_ident: unknown fn {other}")),
    };
    Ok(obj(vec![("v", v)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_localized_start_time_is_the_same_time() {
        let now = "Thu Oct 1 04:05:12 2026";
        for rec in [
            now,
            "Do Okt 1 04:05:12 2026",
            "Do. Okt. 1 04:05:12 2026",
            "jeu. août 1 04:05:12 2026",
            "Th 5 Thg 10 1 04:05:12 2026",
            "N okt  1 04:05:12 2026",
            "C\u{a0} okt 1 04:05:12 2026",
            "Thu Oct  1 04:05:12 2026",
            "الخميس تشرين الأول 1 04:05:12 2026",
        ] {
            assert!(same_start_text(now, rec), "{rec}");
            assert!(same_start_text(rec, now), "{rec}");
        }
        for rec in [
            "Fri Oct 1 04:05:12 2026",
            "Thu Sep 1 04:05:12 2026",
            "Do Okt 2 04:05:12 2026",
            "Do Okt 1 04:05:13 2026",
            "Do Okt 1 04:05:12 2025",
            "Th 5 Thg 1 2 04:05:12 2026",
            "1 04:05:12 2026",
            "x 1 04:05:12 2026",
            "x",
            "",
        ] {
            assert!(!same_start_text(now, rec), "{rec}");
            assert!(!same_start_text(rec, now), "{rec}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_host_name_is_read_as_characters() {
        assert_eq!(host_text("München".as_bytes().to_vec()), "München");
        assert_eq!(host_text(b"M\xfcnchen".to_vec()), "München");
    }

    /// Real /proc/<pid>/stat lines recorded on Linux (aarch64, Docker), as the fix for
    /// field 22 recorded them: (line, comm, ppid, field 22 starttime, field 23 vsize).
    const STAT_LINES: &[(&str, &str, u64, u64, u64)] = &[
        (
            "9 (sleep) S 1 1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0 2955934 76136448 17344 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 5 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            "sleep",
            1,
            2955934,
            76136448,
        ),
        (
            "10 (my prog) S 1 1 1 0 -1 4194368 8891 0 0 0 0 2 0 0 20 0 1 0 2955941 143249408 33730 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 0 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            "my prog",
            1,
            2955941,
            143249408,
        ),
        (
            "11 (x) R 1 2 (y) S 1 1 1 0 -1 4194368 94 0 0 0 0 0 0 0 20 0 1 0 2955948 76136448 17344 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 4 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            "x) R 1 2 (y",
            1,
            2955948,
            76136448,
        ),
        (
            "12 (((()))) S 1 1 1 0 -1 4194368 93 0 0 0 0 0 0 0 20 0 1 0 2955956 76136448 17344 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 2 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            "((()))",
            1,
            2955956,
            76136448,
        ),
        (
            "13 ()) S 1 1 1 0 -1 4194368 92 0 0 0 0 0 0 0 20 0 1 0 2955963 76136448 17344 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 5 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            ")",
            1,
            2955963,
            76136448,
        ),
        (
            "14 (a\nb) S 1 1 1 0 -1 4194368 91 0 0 0 0 0 0 0 20 0 1 0 2955971 76136448 17344 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 4 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            "a\nb",
            1,
            2955971,
            76136448,
        ),
        (
            "15 (averyveryverylo) S 1 1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0 2955978 76136448 17344 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 0 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            "averyveryverylo",
            1,
            2955978,
            76136448,
        ),
        (
            "16 (tab\tin) S 1 1 1 0 -1 4194368 94 0 0 0 0 0 0 0 20 0 1 0 2955985 76136448 17344 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 2 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            "tab\tin",
            1,
            2955985,
            76136448,
        ),
        (
            "17 () S 9 9 9 9 9) S 1 1 1 0 -1 4194368 97 0 0 0 0 0 0 0 20 0 1 0 2955993 76136448 17344 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 1 0 0 17 3 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            ") S 9 9 9 9 9",
            1,
            2955993,
            76136448,
        ),
        (
            "18 (zomb ie) Z 1 1 1 0 -1 4227148 76 0 0 0 0 0 0 0 20 0 1 0 2956000 0 0 18446744073709551615 0 0 0 0 0 0 0 128 0 1 0 0 17 1 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            "zomb ie",
            1,
            2956000,
            0,
        ),
        (
            "1 (perl) R 0 1 1 0 -1 4194560 3244 5742 0 0 2 1 0 1 20 0 1 0 2955931 76136448 17914 18446744073709551615 187650565079040 187650568673544 281474514248352 0 0 0 0 128 0 0 0 0 17 3 0 0 0 0 0 187650568687336 187650568758628 187650898374656 281474514251576 281474514251591 281474514251591 281474514251754 0\n",
            "perl",
            0,
            2955931,
            76136448,
        ),
    ];

    #[test]
    fn proc_stat_reads_field_22() {
        for &(line, comm, ppid, start22, vsize23) in STAT_LINES {
            let got = proc_stat(line.as_bytes()).expect(line);
            assert_eq!(got, (comm.as_bytes().to_vec(), ppid, start22), "{line:?}");
            // never the vsize next to it (identity.pm's reading before bfaccb3)
            assert_ne!(got.2, vsize23, "{line:?}");
        }
    }

    #[test]
    fn proc_stat_refuses_what_perl_refuses() {
        for bad in [
            "",
            "x (a) S 1 2",
            "9 sleep S 1",
            "9 (sleep) S 1 1 1",
            "9 (sleep)  S 1 1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0 2955934 76136448 17344",
            "9 (sleep) S x 1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0 2955934 76136448 17344",
        ] {
            assert_eq!(proc_stat(bad.as_bytes()), None, "{bad:?}");
        }
        // field 22 is enough: a line that ends there is read
        let short = "9 (s) S 1 1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0 2955934";
        assert_eq!(proc_stat(short.as_bytes()).map(|x| x.2), Some(2955934));
        // one field short is refused
        let shorter = "9 (s) S 1 1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0";
        assert_eq!(proc_stat(shorter.as_bytes()), None);
        // the field is the digits that begin it
        let tail = "9 (s) S 1 1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0 12ab";
        assert_eq!(proc_stat(tail.as_bytes()).map(|x| x.2), Some(12));
    }

    #[test]
    fn identity_pm_reads_field_22() {
        // Runs on every OS: identity.pm and proc_stat read the same /proc field, field 22
        // since bfaccb3 (permanent).
        let path = crate::testkit::repo_dir().join("plugin/helper/lib/identity.pm");
        let pm = std::fs::read_to_string(path).expect("identity.pm");
        assert!(
            pm.contains(r"(\d+)(?: \S+){17} (\d+)/s"),
            "identity.pm's field-22 /proc pattern not found"
        );
        assert!(!pm.contains(r"(\d+)(?: \S+){18} (\d+)/s"));
    }

    #[test]
    fn a_refused_start_time_counts_as_alive() {
        // W-PROC-3 (Windows): access denied is alive; so is an unreadable time (Perl's undef,
        // alive-unknown since 0.1.11)
        assert!(same_start(&Now::Denied, "Tue Oct 21 14:05:12 2026"));
        assert!(same_start(&Now::Unknown, "Tue Oct 21 14:05:12 2026"));
        assert!(same_start(&Now::Text("a b".into()), "a b"));
        assert!(!same_start(&Now::Text("a b".into()), "a  b"));
        // never on unix
        #[cfg(unix)]
        assert!(!os::start_denied(std::process::id()) && !os::start_denied(999_999));
    }

    #[test]
    fn a_parent_must_be_older_than_its_child() {
        // W-PROC-2 (Windows walk)
        assert!(parent_kept(Some(10), Some(5)));
        assert!(parent_kept(Some(10), Some(10)));
        assert!(!parent_kept(Some(10), Some(11)));
        assert!(!parent_kept(None, Some(5)));
        assert!(!parent_kept(Some(10), None));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ps_vis_as_apples_ps() {
        // tests/timefmt.rs compares all 255 bytes with ps itself
        assert_eq!(os::ps_vis(b"/usr/bin/claude"), b"/usr/bin/claude");
        assert_eq!(os::ps_vis(b"a b\\c"), b"a b\\c");
        assert_eq!(os::ps_vis(b"sl\neep\t"), b"sl\\012eep\\011");
        assert_eq!(os::ps_vis("café".as_bytes()), b"cafM-CM-)");
        assert_eq!(
            os::ps_vis(b"\xff\xfe\x01\x7f\x80\x89\xa0"),
            b"M^?M-~^A^?M^@M^I\\240"
        );
    }

    #[test]
    fn lstart_epoch_digits_and_refusals() {
        // TZ-free cases only (tests/timefmt.rs runs the zones through the binary).
        assert_eq!(lstart_epoch("1792580712"), Some(1_792_580_712));
        assert_eq!(lstart_epoch("0"), Some(0));
        assert_eq!(lstart_epoch("12\n"), Some(12));
        for bad in [
            "",
            "Wed Oct 21 11:05:12",
            "Wed  Oct 21 11:05:12 2026",
            "Wed Oct 21 11:05:12 2026 ",
            "Wed Oct 21 1:05:12 2026",
            "Di. Okt. 21 11:05:12 2026",
            "Wed Octo 21 11:05:12 2026",
            "Wed Oct x 11:05:12 2026",
            "Wed Oct 21 11:05:12 26",
            "Wed Oct21 11:05:12 2026",
            // accepted differences (the module text): Perl gives 1e+20, 9223372036854775808
            // and October 1
            "99999999999999999999",
            "9223372036854775808",
            "Wed Oct 4294967297 14:05:12 2026",
        ] {
            assert_eq!(lstart_epoch(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_start_in_another_zone_may_be_the_same() {
        const NOW: &str = "Tue Oct 20 14:05:12 2026";
        for same in [
            NOW,
            "Tue Oct 20 12:05:12 2026",
            "Tue Oct 20 19:35:12 2026",
            "Wed Oct 21 01:05:12 2026",
            "di. okt. 21 01:05:12 2026",
        ] {
            assert!(may_be_same_start(same, NOW), "{same}");
        }
        for other in [
            "Tue Oct 20 14:05:13 2026",
            "Tue Oct 20 14:06:12 2026",
            "Sun Oct 18 14:05:12 2026",
            "Tue Oct 20 14:05:12 2025",
            "di. okt. 20 14:06:12 2026",
            "x",
            "",
        ] {
            assert!(!may_be_same_start(other, NOW), "{other}");
        }
    }

    #[test]
    fn is_claude_as_perl() {
        for yes in [
            "claude",
            "/usr/local/bin/claude",
            "/opt/x/bin/claude  \n",
            "claude.exe",
            "/x/.local/share/claude/versions/2.1.99",
            "/x/claude/versions/2.1.99 (deleted)",
            "/a/claude/",
        ] {
            assert!(is_claude(yes.as_bytes()), "{yes:?}");
        }
        for no in [
            "",
            "claude-code",
            "node",
            "/x/claude/versions/",
            "/x/claude/versions/2.1/bin",
            "-claude",
            "(claude)",
            "x/claude\ny/z",
        ] {
            assert!(!is_claude(no.as_bytes()), "{no:?}");
        }
        // s{^.*/}{} stops at the first newline: the base name keeps the second line
        assert!(!is_claude(b"a/claude\nb"));
        assert_eq!(is_claude(b"C:\\x\\claude.exe"), cfg!(windows));
    }

    #[test]
    fn alive_refuses_bad_pids() {
        assert!(!alive(None, None));
        assert!(!alive(Some(0), None));
        assert!(!alive(Some(-5), None));
        assert!(!alive(Some(i64::from(i32::MAX) + 1), None));
        assert!(alive(Some(i64::from(std::process::id())), None));
        assert!(alive(Some(i64::from(std::process::id())), Some("")));
    }

    #[test]
    fn own_start_time_is_alive() {
        let me = std::process::id();
        let s = start_time(me).expect("own start time");
        assert!(alive(Some(i64::from(me)), Some(&s)));
        assert!(!alive(Some(i64::from(me)), Some("Thu Jan 1 00:00:00 1970")));
        assert_eq!(start_time(me), Some(s));
    }

    #[test]
    fn host_is_not_empty() {
        assert!(!host().is_empty());
    }
    /// E-5 (the release's 0.1.11 `_walk`): both sides of util::os's test. Under MSYS and
    /// Cygwin a walk that starts at pid <= 1 anchors on CLAUDE_PID; any other util::os (this
    /// native build's included) and any start above 1 stay as before.
    #[test]
    fn e5_anchors_only_under_msys_and_cygwin() {
        let a = |first, v: Option<&str>, os| e5_anchor(first, v.map(str::as_bytes), os);
        assert_eq!(a(1, Some("28461"), "msys"), Some(28461));
        assert_eq!(a(0, Some("28461"), "cygwin"), Some(28461));
        assert_eq!(a(1, Some("28461\n"), "msys"), Some(28461));
        for os in ["MSWin32", "linux", "darwin", "MSYS", ""] {
            assert_eq!(a(1, Some("28461"), os), None, "{os}");
        }
        assert_eq!(
            a(1, Some("28461"), UTIL_OS),
            None,
            "a native build is never msys"
        );
        assert_eq!(
            a(2, Some("28461"), "msys"),
            None,
            "a walk above pid 1 reads parents"
        );
        for bad in [
            "",
            "0",
            "012",
            "-5",
            "12a",
            " 12",
            "12\n\n",
            "99999999999999999999",
        ] {
            assert_eq!(a(1, Some(bad), "msys"), None, "{bad:?}");
        }
        assert_eq!(a(1, None, "msys"), None);
    }

    /// The walk itself on a table, with E-5 in front: degraded answers keep the first pid.
    #[test]
    fn walk_from_finds_the_nearest_claude() {
        let t = |pid: u32| match pid {
            40 => Some((30, b"bash".to_vec())),
            30 => Some((20, b"/u/.local/share/claude/versions/2.1.4".to_vec())),
            20 => Some((1, b"claude".to_vec())),
            _ => None,
        };
        let c = |comm: &[u8]| is_claude_for(comm, false);
        const X: fn(u32) -> Option<Vec<u8>> = |_| None;
        assert_eq!(walk_from(40, None, "linux", t, X, c), (30, true));
        assert_eq!(walk_from(50, None, "linux", t, X, c), (50, false));
        assert_eq!(walk_from(1, Some(b"20"), "linux", t, X, c), (1, false));
        assert_eq!(walk_from(1, Some(b"20"), "msys", t, X, c), (20, true));
        assert_eq!(walk_from(0, Some(b"77"), "MSWin32", t, X, c), (0, false));
        // E-5 only where the walk cannot start: from pid 40 the walk reads parents, CLAUDE_PID
        // or not
        assert_eq!(walk_from(40, Some(b"77"), "msys", t, X, c), (30, true));
        // at most 12 processes: a chain of 13 never reaches the claude at its top
        let long = |pid: u32| match pid {
            100..=111 => Some((pid + 1, b"sh".to_vec())),
            112 => Some((1, b"claude".to_vec())),
            _ => None,
        };
        assert_eq!(walk_from(101, None, "linux", long, X, c), (112, true));
        assert_eq!(walk_from(100, None, "linux", long, X, c), (100, false));
    }

    /// The walk against identity.pm's `_walk` over canned process tables: a chain per line, with
    /// CLAUDE_PID, and the executables both sides read, in order.
    #[test]
    fn the_walk_matches_perl_on_canned_tables() {
        const V: &str = "/u/.local/share/claude/versions/2.1.311";
        // pid, ppid, command, executable (`-`: it cannot be read)
        type Row<'a> = (u32, u32, &'a str, &'a str);
        let worker = |exe| -> Vec<Row> {
            vec![
                (72, 71, "claude-bg-worker", exe),
                (71, 70, "claude bg-pty-host", V),
                (70, 1, "/u/.local/bin/claude", V),
            ]
        };
        let named = |comms: &[&'static str], exe: &'static str| -> Vec<Row<'static>> {
            let n = comms.len() as u32;
            let mut v: Vec<Row> = (0..n)
                .map(|i| (100 + i, 101 + i, comms[i as usize], "/usr/bin/x"))
                .collect();
            v.push((100 + n, 101 + n, "node", exe));
            v.push((101 + n, 1, "claude", V));
            v
        };
        let long = |n: u32| -> Vec<Row<'static>> {
            let mut v: Vec<Row> = (0..n).map(|i| (200 + i, 201 + i, "sh", "-")).collect();
            v.push((200 + n, 1, "claude", V));
            v
        };
        let mut cases: Vec<(u32, &str, Vec<Row>)> = Vec::new();
        for env in ["", "72", "71", "70", "99", "072", "72\n", "72x", "1", "0"] {
            for exe in [V, "-", "/usr/bin/node"] {
                cases.push((72, env, worker(exe)));
            }
        }
        // the parent itself, a pid with no row, an orphan, a chain with a hole or a loop
        for first in [0, 1, 5, 70] {
            for env in ["", "5", "70", "1"] {
                cases.push((first, env, worker(V)));
            }
        }
        cases.push((9, "", vec![(9, 8, "node", V), (7, 1, "claude", V)]));
        cases.push((9, "", vec![(9, 8, "node", V), (8, 9, "sh", V)]));
        cases.push((9, "8", vec![(9, 8, "node", V)]));
        // shells and wrappers read no executable; at most 3 are read
        for comms in [
            &["sh", "-bash", "/bin/zsh -l", "", "/usr/bin/env x", "nohup"][..],
            &["a", "b"],
            &["a", "sh", "b", "perl", "c"],
            &["bash5", " sh", "sh/", "--sh", "Sh"],
            &["(sudo)", "timeout\tx"],
        ] {
            for exe in [V, "-", "/x/claude/versions/", "/x/claude.exe"] {
                cases.push((100, "", named(comms, exe)));
                cases.push((100, "101", named(comms, exe)));
            }
        }
        // 12 processes at most
        for n in [10, 11, 12, 13] {
            cases.push((200, "", long(n)));
            cases.push((200, "211", long(n)));
            cases.push((200, "212", long(n)));
        }
        let mut feed = Vec::new();
        for (first, env, rows) in &cases {
            let t: Vec<String> = rows
                .iter()
                .map(|(p, pp, c, x)| format!("{p}\x02{pp}\x02{c}\x02{x}"))
                .collect();
            feed.extend_from_slice(format!("{first}\x01{env}\x01{}\0", t.join("\x01")).as_bytes());
        }
        let script = r#"
            use strict; use warnings; $/ = "\0"; my $lib = shift; unshift @INC, $lib;
            require util; require identity; no warnings 'redefine';
            my (%T, @X);
            *identity::_parent_and_comm = sub { my $r = $T{$_[0]} or return; return @$r[0, 1] };
            *identity::_exe = sub { my $r = $T{$_[0]}; push @X, $_[0]; return $r && $r->[2] ne '-' ? $r->[2] : undef };
            while (my $l = <STDIN>) {
                chomp $l;
                my ($first, $env, @t) = split /\x01/, $l, -1;
                %T = (); @X = ();
                for (@t) { my ($p, @r) = split /\x02/, $_, -1; $T{$p} = \@r }
                if ($env eq '') { delete $ENV{CLAUDE_PID} } else { $ENV{CLAUDE_PID} = $env }
                my ($pid, $found) = identity::_walk($first);
                print join(' ', $pid // $first, $found, @X), "\n";
            }
        "#;
        let lib = crate::testkit::repo_dir().join("plugin/helper/lib");
        let Some(out) = crate::rx::perl_run(script, &[lib.as_os_str()], feed) else {
            return;
        };
        let out = String::from_utf8(out).unwrap();
        let perl: Vec<&str> = out.lines().collect();
        assert_eq!(perl.len(), cases.len());
        let mut found = [0, 0];
        for ((first, env, rows), want) in cases.iter().zip(perl) {
            let row = |pid: u32| rows.iter().rev().find(|r| r.0 == pid);
            let read = std::cell::RefCell::new(String::new());
            let (pid, ok) = walk_from(
                *first,
                Some(env.as_bytes()).filter(|e| !e.is_empty()),
                "linux",
                |pid| row(pid).map(|r| (r.1, r.2.as_bytes().to_vec())),
                |pid| {
                    read.borrow_mut().push_str(&format!(" {pid}"));
                    row(pid).filter(|r| r.3 != "-").map(|r| r.3.into())
                },
                |c| is_claude_for(c, false),
            );
            let got = format!("{pid} {}{}", u8::from(ok), read.borrow());
            assert_eq!(got, want, "from {first}, CLAUDE_PID {env:?}, {rows:?}");
            found[usize::from(ok)] += 1;
        }
        assert!(found[0] > 5 && found[1] > 40, "{found:?}");
    }

    #[test]
    fn a_table_line_is_read_as_perl_reads_it() {
        let t =
            b"  12  7   my prog  \r\n13 7\n14 7 \nx 1 a\n0012 9 second\n15\t7\t-zsh\n16 7 a\x0bb";
        let at = |pid| fake_proc(t, pid).map(|(p, c)| (p, String::from_utf8(c).unwrap()));
        assert_eq!(at(12), Some((7, "my prog".into())));
        assert_eq!(at(13), None);
        assert_eq!(at(14), Some((7, "".into())));
        assert_eq!(at(15), Some((7, "-zsh".into())));
        assert_eq!(at(16), Some((7, "a\x0bb".into())));
        assert_eq!(at(17), None);
    }

    #[test]
    fn alive_verified_needs_the_start_time() {
        let me = i64::from(std::process::id());
        let s = start_time(me as u32).expect("own start time");
        assert!(alive_verified(Some(me), Some(&s)));
        for l in [None, Some(""), Some("Thu Jan 1 00:00:00 1970")] {
            assert!(!alive_verified(Some(me), l), "{l:?}");
        }
        for pid in [None, Some(0), Some(-1), Some(i64::from(i32::MAX) + 1)] {
            assert!(!alive_verified(pid, Some(&s)), "{pid:?}");
        }
    }

    #[test]
    fn is_claude_for_takes_backslashes_under_windows_rules_only() {
        assert!(is_claude_for(b"C:\\x\\claude.exe", true));
        assert!(!is_claude_for(b"C:\\x\\claude.exe", false));
        assert!(is_claude_for(b"C:\\u\\claude\\versions\\2.1.4.exe", true));
        assert!(is_claude_for(b"C:/u/claude/versions/2.1.4.exe", false));
    }
}
