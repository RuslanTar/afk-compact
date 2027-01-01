//! lock: the helper's file lock and owner record (step 6; lib/lock.pm),
//! and the two file primitives the other portable scenarios ride on: util::append under the OS lock
//! (W-LOCK-2, `append-interleave`) and util::write_excl (`claim-race`). The step's check is the
//! portable lock scenarios (tests/scenarios), Perl against native, mixed; they drive `save-copy`, `log`,
//! `claim`, `checkpoint` and `wait`, which no step of R0b ports, so this step's own check is the
//! `__test lock_with` builtin and native/tests/lock.rs, which play each lock scenario with
//! these primitives (README "Each step's check").
//!
//! **with** (lock.pm `with`), in Perl's order:
//! 1. `take`: util::mkdir_p(dirname(path)), the lock file opened read-write, created 0600 (the
//!    umask applies: 077 from main.rs), the OS lock tried without blocking. While another holds it
//!    the file is closed, and after 10 ms all of this is done again: a prune may have removed the
//!    file or its folder, and the file under the name may be a new one. The wait (`Wait`): a new
//!    try starts only while less than `wait_ms` have passed since the call began, on the monotonic
//!    clock, and the sleep before it is cut to what is left; then lock-timeout. `wait_ms` 0 is one
//!    try. The OS lock on unix: flock(LOCK_EX | LOCK_NB), the call Perl's flock makes on Linux and
//!    macOS, so Perl and native callers keep each other out (tests/lock.rs, mixed). An error
//!    other than EWOULDBLOCK or EAGAIN means a file system without flock: records only, as
//!    lock.pm `_take`. Windows (W-LOCK-1; ran once on Windows, not R0b's proof: "Windows reachability"):
//!    the file opened with read, write and delete sharing, LockFileEx(EXCLUSIVE |
//!    FAIL_IMMEDIATELY) on one byte at 2^62, so the record from offset 0 stays readable;
//!    ERROR_LOCK_VIOLATION is busy, any other error records only. std's File::try_lock is not
//!    used there, so W-LOCK-1's open point (whether it locks from offset 0) does not arise.
//! 2. The owner record, made before the record loop as lock.pm makes `$me` (so `ts` is the
//!    time before any wait on a live record): a hash {sid, actor, pid, pid_lstart, host, ts},
//!    one jsonc::encode_bytes line (keys sorted) and `\n`; pid this process's,
//!    pid_lstart proc::ident::start_time (null when none), host proc::ident::host, ts
//!    timefmt::iso(now) in whole seconds; under Windows rules also `impl` (W-LOCK-4 (b)).
//! 3. The record loop, every 20 ms within the same wait (at its end the OS lock is let go:
//!    lock-timeout). The file is read from offset 0 and judged (`judge`):
//!    - it cannot be read: held, wait;
//!    - ASCII white space only (Perl's `\S` on bytes): no record, free;
//!    - not a JSON object: a native Windows helper's record cut short (`cut_native`) is held, wait
//!      (Windows rules: below); anything else is stale, reason `corrupt`;
//!    - unix rules: an `impl` that starts with `native-win`: a Windows pid, never broken, wait;
//!    - Windows rules: an `impl` that is not `native-win`, or none: wait (W-LOCK-4 (c), below);
//!    - a `host` that is not this host's (compared as Perl strings, by characters): wait;
//!    - this host's, this process's pid, and its start time or one that cannot be compared: our
//!      own, free, no row;
//!    - identity::alive_own(pid, pid_lstart) (proc::ident::alive): wait (a live holder's record is
//!      never broken);
//!    - else stale, reason `start-time` when the pid is digits alone and kill(pid, 0) succeeds or
//!      fails with EPERM, else `dead`.
//! 4. Free or stale: judging takes time (a `ps` call), so the lock's name must still lead to the open
//!    file and the file hold the bytes that were judged. Then our record is written (truncate,
//!    write), and the name looked at once more. Only then `on_stale(reason)` (lock.pm's rc::emit)
//!    and `f`. A name that leads elsewhere by then: our record cleared, the wait, and the name
//!    opened again (1.). A name that cannot be looked up is not opened again: the wait, then
//!    lock-timeout. A record that cannot be written: the file is emptied when it holds a first part
//!    of our bytes, and only then, and the answer is `lock write <path>: <reason>`.
//! 5. After `f` the file is emptied if it holds exactly our record, the OS lock
//!    let go, the file closed. A panic in `f` (dev and test builds unwind) clears the record as
//!    Perl's die does. An exit inside `f` (exit::exit, a signal) leaves the record and the
//!    kernel lets the flock go, as Perl's exit and _exit do. The flock goes at exit, before the
//!    holder's parent reaps it, so the next caller may read the record while the holder is a
//!    zombie, and both helpers answer alike: on macOS and Linux (/proc field 22) a zombie still
//!    has its pid and start time, so it counts as live and the caller waits until the reap,
//!    then writes lock_stale `dead`. No exit clean-up clears the record, so a TERM gives Perl's
//!    rows; a shipped build aborts on a panic (exit.rs), which leaves the record too, where
//!    Perl's die clears it.
//!
//! What no call here can do is compare and write in one step: a record another implementation (no
//! common OS lock) writes between the last read and our write is overwritten, as in Perl.
//!
//! lock.pm's `peek`, `state` and `blocker` (what begin, pin and publish say about a lock) come with
//! those commands; `parse`, `judge` and `cut_fields` are what they need.
//!
//! Record values are read as Perl scalars (lock.pm decodes with jsonc and tests them):
//! - pid: its Perl text (a number's %.15g form, a string's characters). "Our own" compares that
//!   text with this pid's. alive_own wants ASCII digits alone (identity::liveness, `\A\d+\z`), else
//!   the pid is gone; then proc::ident::alive for a pid up to i32::MAX. Above i32::MAX
//!   identity.pm's steps are copied here, since ident::alive answers false
//!   there: kill(0) on Perl's IV cut to a pid_t (4294967297 is pid 1; past the UV range it is
//!   -1, every process), then alive, pid_lstart or not (start_time of such a pid is undef,
//!   alive-unknown). The STORE_TEST_CLAUDE_PID seam is not asked about these two forms.
//! - pid, for the reason: digits alone, then Perl's kill(0, IV) cut to a pid_t: so 0 gives
//!   `start-time` (the caller's group); anything else, -1 and 1e20 included, gives `dead`.
//! - pid_lstart and host: Perl's string forms (`true`/`false` for booleans, %.15g numbers).
//!
//! Accepted differences (none in a record either helper writes):
//! - The owner: `sid` is bytes here, where Perl writes null for an undefined sid (files.json
//!   allows string or null); the caller passes `unknown` as the actor where Perl's is undef.
//! - A same-host record whose pid has leading zeros (`"0123"`) and a pid_lstart, on Linux:
//!   Perl's start_time finds no /proc/0123 (procfs refuses the form), so it asks
//!   `ps -o lstart= -p 0123`, and procps reads that pid list as octal (pid 83; measured with
//!   procps-ng 4.0.2 in node:20). Where that octal pid is another running process,
//!   Perl takes its start time and compares it with pid_lstart: stale `start-time` when that
//!   process started at another second, wait when it started in the same second (seen once in
//!   the measurement). Where it runs nothing, has an 8 or a 9 (ps refuses the list), or there is
//!   no ps, the start is unknown, which counts as live: wait, as here. Here the pid is 123 and /proc/123 is read (wait). macOS's ps reads 0123 as 123: the
//!   same. (tests/lock.rs: record_forms holds the wait case on every host,
//!   a_leading_zero_pid_gives_perl_what_ps_names both cases with a stand-in ps.)
//! - W-LOCK-4 (b) and (c)'s wait half (platform.json W-LOCK-4), checked at R0b's
//!   Windows run through `__test lock_with`: under Windows rules (`plat::OsKind`, the
//!   host's unless a `__test` line picks them) the owner record also carries
//!   `"impl":"native-win"`, and a record without that `impl` is another implementation's (an
//!   MSYS Perl's: an MSYS pid, no start time), so the record loop waits on it as on another
//!   host's (then lock-timeout, no stale), even when its pid equals this one's (another pid
//!   space). A native record is judged by its pid as a record of this helper's is on unix, so a
//!   crashed native holder's record is still taken over; one cut short (`cut_native`) by its whole
//!   fields: it waits while its pid is whole and runs, else it is stale, `corrupt`. Any record cut
//!   short whose `impl` is whole and another's waits, as its whole record does. Empty and
//!   unreadable files, and other corrupt ones, go as on unix. Rule (c)'s foreign-age
//!   exception (such a record whose `ts` is over 15 minutes old is stale, `foreign-age`)
//!   waits for RW's security and correctness review; until then a crashed MSYS Perl holder's
//!   record blocks native callers on Windows (Windows routing is off until RW, rule (a)).
//!   The unit test `w_lock_4_record_rules` and tests/lock.rs run both rule sets on every OS.
//! - Unlike a native Windows Perl, which has no file identities, the look at the lock's name uses
//!   dev_ino's ids on Windows too (`sys::named`, `same_file`; compile only until the next run
//!   there). A file system with no ids shows only a missing name; an id that cannot be read for
//!   another reason is no answer, so the wait goes on.
//! - Windows reachability: every Windows path into this module goes through plat::fs::path
//!   (W-ENC's byte-path form, plat/fs.rs), so the release store.exe links the lock code.
//!   tests/lock.rs is unix only; on Windows the kit's `native-test` step checks W-LOCK-1 to
//!   -4 and W-PATH-6's lock file between processes through tools/native-test-check, over these
//!   `__test lock_with` ops (`trylock` is its OS-lock probe). It ran once on Windows (r0b
//!   5bebe640: the lock lines passed in both variants); that run is
//!   not R0b's Windows proof.
//!
//! **append** (util::append; W-LOCK-2): mkdir_p(dirname), opened write-only for append,
//! created 0600 (Windows: read and append, as W-LOCK-2 asks, since LockFileEx needs read or
//! write access), the OS lock blocking (none where the system has none: written unlocked, as
//! Perl), the whole buffer in writes until done, the lock let go, closed. Errors are Perl's die
//! texts: `mkdir <dir>: <reason>`, `open <path>: <reason>`, `write: <reason>`,
//! `close <path>: <reason>`.
//!
//! **write_excl** (util::write_excl; claim-race): mkdir_p(dirname), Ok(false) at once when the
//! path names anything (Perl's create meets EEXIST before it writes, so a full disk or a quota
//! cannot turn a claim that is held into an error), then the whole file before the path names
//! it. On unix the call makes a file of its own name beside the path, `.<name>.tmp-<pid>-<4
//! hex>` (a leading dot: every reader of a folder that matches a name from its start, copies.pm's
//! `_seq` too, passes over it), exclusively, with `mode` (the umask applies),
//! and opens it a second time read-only (`pin`: the same device and inode, held open so the
//! inode is not reused), writes the data, sets `mode` through the open handle (fchmod), closes
//! it, checks that its own name still names the pinned file, links it to the path (link(2)
//! fails on a path that exists: Ok(false)), checks that the path names the pinned file, and
//! removes its own name (while it still names that file). So a contender never sees a file
//! without its data, a mode that cannot be set (some FUSE and SMB mounts) is Perl's chmod, its
//! result ignored: the file keeps the mode it was made with, never wider than `mode`; and a
//! creator that fails (write, close; when a contender holds the path by then: Ok(false)) takes
//! away no claim a contender read as held: the path never named its file, and a contender in
//! that window makes the claim and holds it (the test
//! write_excl_creator_past_a_contender_takes_nothing_away; before, it got Ok(false) for a file
//! the creator then removed). A link that reports an error but took (NFS's lost reply) is the
//! call's claim: the path names the pinned file. A file another writer put under the call's own
//! name is never the call's claim: put there before the check, it is not linked and the call
//! fails (`create <path>: <own name> is no longer the file this call made`); put there between
//! the check and the link, the path names it and the call fails (`create <path>: the file
//! linked to the path is not the one this call made (<own name> was replaced)`), leaving it,
//! since the path is then that writer's claim (the tests
//! write_excl_own_name_replaced_before_the_link and _at_the_link). A call that dies between
//! making its own name and removing it (a hook's TERM, then KILL, at its timeout) leaves that
//! file beside the path, as a write_atomic that dies leaves its temp (PORT-DEBT.md, Native
//! helper residuals, says what reads it). Perl creates at the path, writes, closes and chmods
//! by path, its result ignored: a contender can see the file before its data, its chmod could
//! reach a file another writer put at the path, and a write or close that fails leaves the file
//! (a claim held by nobody, every later call 0). This way returns those two failures and leaves
//! no file.
//! Where the call's own name cannot be made or linked (a file system without hard links, a name
//! too long for the suffix) and on Windows, the file is made at the path as Perl makes it: an
//! exclusive create with `mode` (the umask applies), Ok(false) when the file exists, the data
//! written, `mode` set through the handle (nothing on Windows), closed. The path names the file
//! from its create, and a contender that runs then gets Ok(false), so the claim is the call's
//! from there: a mode that cannot be set is Perl's chmod, its result ignored (Ok(true); the file
//! keeps the mode it was created with, never wider than `mode`; the tests
//! write_excl_contender_at_the_path_meets_a_claim_that_stays and
//! write_excl_mode_that_fails_makes_the_claim). Before, the call removed the file and returned
//! the error, and a contender that had run in between had Ok(false) for a winner that never was.
//! The window Perl's way has stays there (PORT-DEBT.md, Native helper residuals): a write or
//! close that fails leaves the file, a claim held by nobody, as Perl's.
//! Errors: `mkdir ...`, `create <path>: <reason>`, `write: <reason>`, `close <path>: <reason>`.
//!
//! **publish** (watch/export.pm `_write_new`): a report's file, which its reader opens by name, so
//! nothing partial may stand there. As write_excl, but where the call's own name cannot be linked, and
//! on Windows, Perl's way: the name taken by an exclusive create, the data written to a file beside it,
//! renamed over it. A failure takes both away and is an error; so is a name too long for the file
//! beside it. The folder is not made.
//!
//! **os_lock, os_unlock**: the OS lock alone, blocking or not, for the R1 lock users without
//! an owner record (sidecar.pm's blocking slot.lock, watch/io.pm's non-blocking open_locked,
//! the appends of watch::io and skills::util). Their ports keep Perl's handling, not
//! lock::with's: watch/io.pm's open_locked counts any flock failure as busy
//! (`unless (flock(...LOCK_NB)) { ...; return (undef, 'busy') }`), so its port maps both
//! Os::Busy and Os::Unsupported to busy (going on without the lock, as lock::with does, would
//! let two watchers run together on a file system without flock, where Perl skips); sidecar.pm
//! ignores the result of its blocking flock.
//!
//! `__test lock_with` (tests/lock.rs): one call per line, `in` an object with `op` (default
//! `with`); `path` and the other paths are byte values; `at_ms` (any op) waits until
//! timefmt::clock_ms reaches it first (a start line for callers in several processes).
//! - `os` (`with`, `record`): `"unix"` or `"windows"`, the record rules (W-LOCK-4 above);
//!   default this host's. The OS lock is always this host's.
//! - `with`: lock::with on `path` with the owner {`sid` (default
//!   `11111111-2222-4333-8444-555555555555`), `actor` (default `unknown`)}, `wait_ms` (5000).
//!   Before it, `preset` (a byte value) is written into `path` without the lock, each `$SELF`
//!   in it replaced by this process's pid (a record a test plants). Inside the lock: `ready`
//!   (a path) gets `<pid>\n` (written beside it, then renamed), `peek` true reads the lock file
//!   as another open would (`record`), `seq` (a path) is a counter: its leading digits (none:
//!   0) plus 1, written back after `hold_ms`; without `seq` it sleeps `hold_ms` (0). Answer
//!   `{"acquired_after_ms", "stale": [reasons], "record"?, "seq"?}`; error `lock-timeout`, or
//!   Perl's die text (`mkdir ...`, `lock open ...`, `lock write ...`).
//! - `record`: the owner record lock::with writes, written into `path` with no OS lock, then
//!   `ready`, then `hold_ms`: lock-record-live's holder that let go of its lock. Answer
//!   `{"record"}`.
//! - `flock`: `path` opened as lock::with opens it, the OS lock blocking, `ready`, `hold_ms`,
//!   unlocked: lock-held-no-record's holder. Answer `{"locked": bool}` (false: no OS lock).
//! - `trylock`: `path` opened as lock::with opens it, the OS lock tried once without blocking,
//!   let go at once when taken: whether another open file holds it (a holder inside lock::with
//!   keeps it while `f` runs). Answer `{"busy": bool}`; error `trylock: no OS lock` where the
//!   OS lock is unsupported.
//! - `append`: `ready` first (when given), then util::append of each of `rows` (byte values)
//!   to `path`. Answer `{"rows": n, "elapsed_ms"}`, the time from before the first append to
//!   after the last (a writer kept waiting on the log's lock shows it; `ready` lets a test
//!   time the wait from when the writer began, not from its process start).
//! - `claim`: resumeblock::claim's file part: write_excl(`path`, `data`, `mode` (384, 0600));
//!   when it exists, the first `\S+` of the file, waited for up to 500 ms (resumeblock's
//!   claimed_by). Answer `{"created": true}` or `{"created": false, "who": text or null}`.
//! - `parse`: what a lock file that holds `data` is (`path` is not read): `{"kind"}`, `empty`,
//!   `corrupt`, `record` or `cut` (a native Windows helper's record cut short), and for the last
//!   `fields`, its whole fields as JSON.
//!
//! The signatures of Owner, LockErr and with are the skeleton's cross-module API (the R1
//! slices call them); a change is a change for every slice that calls them. append, write_excl, os_lock, os_unlock,
//! Os and owner_record are this step's additions.

use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::Died;
use crate::plat::{OsKind, fs};
use crate::proc::ident;
use crate::testkit::{Builtin, Ctx, Tv};
use crate::timefmt;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::time::{Duration, Instant};

/// lock::with's owner (`{sid, actor}`; Perl's actor defaults to `unknown`).
#[derive(Clone, Debug)]
pub struct Owner {
    pub sid: Vec<u8>,
    pub actor: Vec<u8>,
}

/// Why lock::with gave up, `f` not run: `lock-timeout` (a live holder past `wait_ms`), the lock
/// file could not be opened (`lock open <path>: <reason>`, Perl's die text; also mkdir_p's
/// `mkdir <dir>: <reason>`, which Perl dies with first), or our record could not be written
/// (`lock write <path>: <reason>`; watchcall.pm's error_class counts it as `io`, as `lock open`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockErr {
    Timeout,
    Open(Died),
    Write(Died),
}

/// What the OS lock answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Locked,
    /// Another open file holds it (only when not waiting).
    Busy,
    /// No OS lock here (a file system without flock, or another error): records only.
    Unsupported,
}

/// The OS lock on an open file: flock(LOCK_EX), with LOCK_NB unless `wait` (unix);
/// LockFileEx on one byte at 2^62 (Windows, W-LOCK-1). Unsupported is any error but busy:
/// open_locked's port counts it as busy, as Perl's does (module text).
/// STORE_TEST_NO_FLOCK=1 (test mode): this file system has none.
pub fn os_lock(f: &File, wait: bool) -> Os {
    if crate::seams::get("STORE_TEST_NO_FLOCK").is_some_and(|v| v == "1") {
        return Os::Unsupported;
    }
    sys::lock(f, wait)
}

/// Lets go of os_lock's lock.
pub fn os_unlock(f: &File) {
    sys::unlock(f)
}

/// lock.pm `_named`, for a lock of the OS alone (corelib::autorec): `sys::named`.
pub(crate) fn named(f: &File, path: &[u8]) -> Option<bool> {
    sys::named(f, path)
}

/// W-LOCK-1's byte: 2^62 as LockFileEx's (Offset, OffsetHigh).
const LOCK_AT: u64 = 1 << 62;

fn lock_offset() -> (u32, u32) {
    (LOCK_AT as u32, (LOCK_AT >> 32) as u32)
}

fn lossy(p: &[u8]) -> String {
    String::from_utf8_lossy(p).into_owned()
}

/// lock.pm's sysopen(O_RDWR | O_CREAT, 0600).
pub(crate) fn open_rw(path: &[u8]) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    sys::opts(&mut o, 0o600);
    o.open(fs::path(path))
}

/// The owner record lock::with writes (lock.pm `with`): a hash, so its keys print sorted.
/// Under Windows rules it also carries `"impl":"native-win"` (W-LOCK-4 (b)).
pub fn owner_record(owner: &Owner) -> Val {
    owner_record_for(owner, OsKind::HOST)
}

fn owner_record_for(owner: &Owner, os: OsKind) -> Val {
    let pid = std::process::id();
    let lstart = match ident::start_time(pid) {
        Some(s) => Val::Str(PStr::bytes(s.as_bytes())),
        None => Val::Null,
    };
    let mut keys = vec![
        ("sid", Val::Str(PStr::bytes(&owner.sid))),
        ("actor", Val::Str(PStr::bytes(&owner.actor))),
        ("pid", Val::Num(Num::Iv(i64::from(pid)))),
        ("pid_lstart", lstart),
        // characters, as in a decoded record: a name outside ASCII then equals itself
        ("host", Val::Str(PStr::chars(&ident::host()))),
        ("ts", jsonc::s(&timefmt::iso(timefmt::now(), false))),
    ];
    if os == OsKind::Windows {
        keys.push(("impl", jsonc::s(NATIVE_WIN)));
    }
    jsonc::map(keys)
}

/// W-LOCK-4 (b): the `impl` value of a native Windows record.
pub const NATIVE_WIN: &str = "native-win";

/// What the lock file holds (lock.pm `_parse`).
#[derive(Debug)]
pub(crate) enum Rec {
    /// Empty or white space only.
    Empty,
    /// The file could not be read: held, as nothing can be judged.
    Unreadable,
    /// No record: not a JSON object, and no native one cut short. What can be read of its fields.
    Corrupt(Val),
    /// A native Windows helper's record cut short (`cut_native`): its whole fields (a Val::Map).
    Cut(Val),
    /// A decoded object (Val::Map).
    Obj(Val),
}

/// lock.pm `_raw`: the lock file's bytes from offset 0, or None when they cannot be read.
pub(crate) fn read_raw(f: &mut File) -> Option<Vec<u8>> {
    let mut raw = Vec::new();
    f.seek(SeekFrom::Start(0)).ok()?;
    f.read_to_end(&mut raw).ok()?;
    Some(raw)
}

/// lock.pm `_parse`.
pub(crate) fn parse(raw: Option<&[u8]>) -> Rec {
    let Some(raw) = raw else {
        return Rec::Unreadable;
    };
    // `$raw =~ /\S/` on bytes: ASCII white space only, \v included (Perl 5.18 on).
    if raw.iter().all(|&b| is_space(b)) {
        return Rec::Empty;
    }
    match jsonc::decode(raw) {
        Ok(v @ Val::Map(_)) => Rec::Obj(v),
        _ if cut_native(raw) => Rec::Cut(cut_fields(raw)),
        _ => Rec::Corrupt(cut_fields(raw)),
    }
}

/// A cursor over the bytes of a record that does not decode.
struct Cur<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Cur<'a> {
    /// `\G\s+`: whether there was any white space.
    fn ws(&mut self) -> bool {
        let from = self.i;
        self.i = blanks(self.b, self.i);
        self.i > from
    }

    fn end(&self) -> bool {
        self.i >= self.b.len()
    }

    fn eat(&mut self, c: u8) -> bool {
        let hit = self.b.get(self.i) == Some(&c);
        self.i += usize::from(hit);
        hit
    }

    /// A JSON string from its opening quote: the bytes inside, and whether its closing quote is
    /// there (else the text ends in it). None when no string starts here.
    fn string(&mut self) -> Option<(&'a [u8], bool)> {
        if !self.eat(b'"') {
            return None;
        }
        let from = self.i;
        while let Some(&c) = self.b.get(self.i) {
            match c {
                b'"' => {
                    self.i += 1;
                    return Some((&self.b[from..self.i - 1], true));
                }
                b'\\' if self.i + 1 < self.b.len() => self.i += 2,
                // a lone backslash at the very end is no part of the text
                b'\\' => {
                    self.i += 1;
                    return Some((&self.b[from..self.i - 1], false));
                }
                _ => self.i += 1,
            }
        }
        Some((&self.b[from..], false))
    }

    /// `[-+.0-9A-Za-z]+`: a number or a bare word; empty when there is none.
    fn word(&mut self) -> &'a [u8] {
        let from = self.i;
        let more = |c: &&u8| matches!(c, b'-' | b'+' | b'.') || c.is_ascii_alphanumeric();
        self.i += self.b[from..].iter().take_while(more).count();
        &self.b[from..self.i]
    }

    /// A whole list or object, whatever it holds: any closing mark ends any opening one.
    fn boxed(&mut self) -> bool {
        let from = self.i;
        let mut depth = 0usize;
        while let Some(&c) = self.b.get(self.i) {
            match c {
                b'"' => {
                    if !self.string().is_some_and(|(_, whole)| whole) {
                        break;
                    }
                    continue;
                }
                b'[' | b'{' => depth += 1,
                b']' | b'}' => depth -= 1,
                _ => {}
            }
            self.i += 1;
            if depth == 0 {
                return true;
            }
        }
        self.i = from;
        false
    }
}

/// lock.pm `_text`: the inside of a JSON string, maybe cut short, as its text; an escape that was
/// cut is left out.
fn cut_text(s: &[u8]) -> PStr {
    let mut n = 0;
    while n < s.len() {
        n += match (s[n], s.get(n + 1)) {
            (b'\\', None) => break,
            (b'\\', Some(b'u')) => {
                let hex = s.get(n + 2..n + 6);
                if !hex.is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) {
                    break;
                }
                6
            }
            (b'\\', Some(_)) => 2,
            _ => 1,
        };
    }
    let s = &s[..n];
    let text = match jsonc::decode(&[&b"[\""[..], s, &b"\"]"[..]].concat()) {
        Ok(Val::Arr(a)) => a.first().and_then(perl_str),
        _ => None,
    };
    text.unwrap_or_else(|| PStr::bytes(s))
}

/// The keys of a record as Perl's helper writes them, in its order.
const OURS: [&[u8]; 6] = [b"actor", b"host", b"pid", b"pid_lstart", b"sid", b"ts"];

/// lock.pm `_cut_native`: the bytes, which do not decode, are a native Windows helper's record cut
/// short: by its `impl` field, or an object cut short that Perl's helper cannot have written (its
/// keys in the order of OURS, no white space, the pid a number) and whose `impl` is not there to
/// read.
fn cut_native(raw: &[u8]) -> bool {
    let mut c = Cur { b: raw, i: 0 };
    let mut ours = !c.ws();
    if !c.eat(b'{') {
        return false;
    }
    let native = NATIVE_WIN.as_bytes();
    for k in 0.. {
        ours &= !c.ws();
        if c.end() {
            return !ours;
        }
        // no string here: no object, nobody's record
        let Some((key, whole)) = c.string() else {
            return false;
        };
        let key = cut_text(key).b;
        let want = OURS.get(k).copied().unwrap_or_default();
        ours &= if whole {
            key == want
        } else {
            !want.is_empty() && want.starts_with(&key)
        };
        if !whole {
            return !ours;
        }
        let is_impl = key == b"impl";
        let is_pid = key == b"pid";
        ours &= !c.ws();
        if c.end() {
            return is_impl || !ours;
        }
        if !c.eat(b':') {
            return false;
        }
        ours &= !c.ws();
        if c.end() {
            return is_impl || !ours;
        }
        if let Some((v, whole)) = c.string() {
            if is_impl {
                let v = cut_text(v).b;
                return v.starts_with(native) || (!whole && native.starts_with(&v));
            }
            ours &= !is_pid;
            if !whole {
                return !ours;
            }
        } else if is_impl {
            return false;
        } else if matches!(c.b.get(c.i), Some(b'[' | b'{')) {
            return true; // Perl's helper writes no list or object
        } else {
            let w = c.word();
            if w.is_empty() {
                return false;
            }
            // null, false: Perl's helper always writes a number
            ours &= !(is_pid && w.iter().any(|b| !b.is_ascii_digit()));
        }
        ours &= !c.ws();
        if c.end() {
            return !ours;
        }
        if !c.eat(b',') {
            return false;
        }
    }
    false
}

/// lock.pm `_fields`: the fields in front of the cut that are whole, a string with its closing
/// quote, a number with the comma after it (its text; null is none); a whole list or object is
/// passed over. A key that comes again replaces its value, as in a Perl hash; each key's place is
/// found through a hash (as jsonc does), so the time is linear in the text.
fn cut_fields(raw: &[u8]) -> Val {
    let mut c = Cur { b: raw, i: 0 };
    let mut out: Vec<(PStr, Val)> = Vec::new();
    let mut at: HashMap<Vec<u8>, usize> = HashMap::new();
    c.ws();
    if c.eat(b'{') {
        while let Some((k, v)) = cut_field(&mut c) {
            let Some(v) = v else { continue };
            let k = cut_text(k);
            match at.entry(k.key_form().into_owned()) {
                Entry::Occupied(e) => out[*e.get()] = (k, v),
                Entry::Vacant(e) => {
                    e.insert(out.len());
                    out.push((k, v));
                }
            }
        }
    }
    Val::Map(out)
}

/// One field of `cut_fields` with the comma behind it: its key, and None for a list or object.
fn cut_field<'a>(c: &mut Cur<'a>) -> Option<(&'a [u8], Option<Val>)> {
    c.ws();
    let (key, true) = c.string()? else {
        return None;
    };
    c.ws();
    if !c.eat(b':') {
        return None;
    }
    c.ws();
    if let Some((v, whole)) = c.string() {
        c.ws();
        return (whole && (c.eat(b',') || c.end())).then(|| (key, Some(Val::Str(cut_text(v)))));
    }
    let v = if matches!(c.b.get(c.i), Some(b'[' | b'{')) {
        if !c.boxed() {
            return None;
        }
        None
    } else {
        match c.word() {
            b"" => return None,
            b"null" => Some(Val::Null),
            w => Some(Val::Str(PStr::bytes(w))),
        }
    };
    c.ws();
    c.eat(b',').then_some((key, v))
}

/// lock.pm `_write_record`: the file emptied, then the whole of `line` written into it.
fn write_record(f: &mut File, line: &[u8]) -> std::io::Result<()> {
    f.seek(SeekFrom::Start(0))?;
    f.set_len(0)?;
    let mut off = 0;
    while off < line.len() {
        match f.write(&line[off..]) {
            Ok(0) => return Err(sys::no_space()),
            Ok(n) => off += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// lock.pm `_clear`: the file emptied when it holds exactly `line`, our own record.
fn clear(f: &mut File, line: &[u8]) {
    if read_raw(f).is_some_and(|left| left == line) {
        let _ = write_record(f, b"");
    }
}

/// The record loop's answer for one read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// No record, or this process's own: take the lock, no row.
    Go,
    /// Take it over with one lock_stale row.
    Stale(&'static str),
    /// A live holder's record, or one that cannot be checked here: wait.
    Wait,
}

/// lock.pm `_judge` for one read of the record, under `os`'s rules.
///
/// Unix: a native Windows helper's record (its `impl` starts with `native-win`, or it is one cut
/// short) is never broken: its pid is a Windows pid, which says nothing here.
/// Windows (W-LOCK-4 (c)): a record whose `impl` is not `native-win` is another implementation's
/// (an MSYS Perl's, whose pid is an MSYS pid and whose start time is absent): cannot check, so
/// wait, whatever its pid, as for another host's record. A native one is judged by its pid as a
/// record of this helper's is on unix, one cut short by the fields that are whole; a record cut
/// short whose whole `impl` is another's waits as a whole one does. The foreign-age
/// exception (a foreign record whose `ts` is over 15 minutes old is stale) waits for RW's review.
/// Empty and unreadable files, and other corrupt ones, are the same under both.
pub(crate) fn judge(rec: &Rec, me_pid: u32, me_host: &PStr, os: OsKind) -> Verdict {
    let windows = os == OsKind::Windows;
    let native = NATIVE_WIN.as_bytes();
    let imp = |v: &Val| v.get("impl").and_then(perl_str).map(|i| i.b);
    let r = match rec {
        Rec::Empty => return Verdict::Go,
        Rec::Unreadable => return Verdict::Wait,
        Rec::Cut(v) | Rec::Corrupt(v) if windows && imp(v).is_some_and(|i| i != native) => {
            return Verdict::Wait;
        }
        Rec::Corrupt(_) => return Verdict::Stale("corrupt"),
        Rec::Cut(v) => {
            return match windows.then(|| judge_pid(v, me_pid, me_host)) {
                None | Some(Verdict::Wait) => Verdict::Wait,
                Some(_) => Verdict::Stale("corrupt"),
            };
        }
        Rec::Obj(v) => v,
    };
    let unchecked = match imp(r) {
        Some(i) if windows => i != native,
        Some(i) => i.starts_with(native),
        None => windows,
    };
    if unchecked {
        return Verdict::Wait;
    }
    judge_pid(r, me_pid, me_host)
}

/// `_judge`'s answer for a record whose pid is one of this system's.
fn judge_pid(r: &Val, me_pid: u32, me_host: &PStr) -> Verdict {
    let host = r.get("host").and_then(perl_str);
    if host
        .as_ref()
        .is_some_and(|h| h.key_form() != me_host.key_form())
    {
        return Verdict::Wait; // another host's pid: cannot check
    }
    let pid = r.get("pid").and_then(perl_str).map(|p| p.b);
    let lstart = r.get("pid_lstart").and_then(perl_str).map(|p| lossy(&p.b));
    // our own record: the pid alone does not say so (another host has the same numbers)
    if host.is_some() && pid.as_deref() == Some(me_pid.to_string().as_bytes()) {
        let start = lstart.as_deref().zip(ident::start_time(me_pid));
        if start.is_none_or(|(rec, now)| ident::same_start_text(&now, rec)) {
            return Verdict::Go;
        }
    }
    let Some(pid) = pid.filter(|p| !p.is_empty() && p.iter().all(u8::is_ascii_digit)) else {
        return Verdict::Stale("dead");
    };
    if alive(&pid, lstart.as_deref()) {
        return Verdict::Wait;
    }
    let runs = grok_iv(&pid).is_some_and(sys::kill0);
    Verdict::Stale(if runs { "start-time" } else { "dead" })
}

/// identity::alive_own($pid, $ps) for a pid of ASCII digits alone (identity::liveness: `\A\d+\z`,
/// so any other text is `gone`; module text).
pub(crate) fn alive(pid: &[u8], lstart: Option<&str>) -> bool {
    match std::str::from_utf8(pid)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
    {
        Some(n) if n <= i64::from(i32::MAX) => ident::alive(Some(n), lstart),
        // Past a pid_t: Perl's kill on the cut IV, then undef start times (module text).
        _ => grok_iv(pid).is_some_and(sys::kill0),
    }
}

/// identity::alive_verified for a pid as [`alive`] takes it.
pub(crate) fn alive_verified(pid: &[u8], lstart: &str) -> bool {
    let n = std::str::from_utf8(pid).ok().and_then(|s| s.parse().ok());
    ident::alive_verified(n, Some(lstart))
}

/// Perl's string form of a decoded value; None for undef. A list or object never equals a
/// host or a start time (Perl's `ARRAY(0x...)`).
fn perl_str(v: &Val) -> Option<PStr> {
    Some(match v {
        Val::Null => return None,
        Val::Bool(b) => PStr::ascii(if *b { "true" } else { "false" }),
        Val::Num(n) => PStr::ascii(&jsonc::fmt_num(*n)),
        Val::Str(p) | Val::NumStr(p) => p.clone(),
        Val::Arr(_) => PStr::ascii("\0ARRAY"),
        Val::Obj(_) | Val::Map(_) => PStr::ascii("\0HASH"),
    })
}

/// Perl's truth of a decoded value.
pub(crate) fn perl_true(v: &Val) -> bool {
    match v {
        Val::Null => false,
        Val::Bool(b) => *b,
        Val::Num(Num::Iv(i)) => *i != 0,
        Val::Num(Num::Uv(u)) => *u != 0,
        // NaN is true in Perl, and NaN != 0.0.
        Val::Num(Num::Nv(f)) => *f != 0.0,
        Val::Str(p) | Val::NumStr(p) => !(p.b.is_empty() || p.b == b"0"),
        Val::Arr(_) | Val::Obj(_) | Val::Map(_) => true,
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// The end of a decimal number's text from `i` (digits, `.`, digits, an exponent with
/// digits), or None when there is no digit in the mantissa.
fn number_end(b: &[u8], mut i: usize) -> Option<(usize, bool)> {
    let digits = |b: &[u8], i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int = digits(b, i);
    i += int;
    let mut integer = true;
    if b.get(i) == Some(&b'.') {
        let frac = digits(b, i + 1);
        if int == 0 && frac == 0 {
            return None;
        }
        i += 1 + frac;
        integer = false;
    } else if int == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let e = digits(b, j);
        if e > 0 {
            i = j + e;
            integer = false;
        }
    }
    Some((i, integer))
}

fn blanks(b: &[u8], i: usize) -> usize {
    i + b[i..].iter().take_while(|&&c| is_space(c)).count()
}

/// The place after a sign at `i`, and whether it is a minus.
fn sign_at(b: &[u8], i: usize) -> (usize, Option<bool>) {
    match b.get(i) {
        Some(b'-') => (i + 1, Some(true)),
        Some(b'+') => (i + 1, Some(false)),
        _ => (i, None),
    }
}

/// One of Perl's special numbers in a text.
struct Special {
    value: f64,
    /// Its end, where nothing but white space may follow in a text that looks like a number. None:
    /// the text does not look like one, and has the value all the same.
    end: Option<usize>,
    /// Perl's reader moved past it, so it counts after a plus and a second sign too.
    moved: bool,
}

/// What Perl's grok_infnan (numeric.c) takes at `i`, in any case: `inf`, `infinity`, `nan` with
/// `q` or `s` on either side and a payload in parentheses, and Visual C's `1.#INF`, `1.#IND` and
/// `1.#QNAN`, whose point may be missing. What follows does not matter, but for a payload that is
/// a fraction. number_tests.rs has Perl's own answers.
fn special_at(b: &[u8], i: usize) -> Option<Special> {
    if !matches!(
        b.get(i)?.to_ascii_lowercase(),
        b'1' | b'i' | b'n' | b'q' | b's'
    ) {
        return None;
    }
    // to Perl's reader a NUL is the end here
    let mut low = b[i..].to_ascii_lowercase();
    let nul = low.iter().position(|&c| c == 0);
    low.truncate(nul.unwrap_or(low.len()));
    let at = |k: usize| low.get(k).copied();
    let found = |value: f64, end: Option<usize>, moved: bool| {
        let end = end.map(|e| i + e);
        Some(Special { value, end, moved })
    };
    let zeros = |k: usize| k + low[k..].iter().take_while(|&&c| c == b'0').count();
    let mut k = 0;
    let hash = at(0) == Some(b'1');
    if hash {
        k = 1 + usize::from(at(1) == Some(b'.'));
        if at(k) != Some(b'#') {
            return None;
        }
        k += 1;
    }
    let name = &low[k..];
    if name.starts_with(b"infinity") {
        return found(f64::INFINITY, Some(k + 8), true);
    }
    if name.starts_with(b"infi") {
        return found(f64::INFINITY, None, false);
    }
    if name.starts_with(b"inf") {
        let end = if hash { zeros(k + 3) } else { k + 3 };
        return found(f64::INFINITY, Some(end), true);
    }
    if hash && name.starts_with(b"ind") {
        let end = Some(zeros(k + 3)).filter(|e| *e == low.len());
        return found(f64::NAN, end, true);
    }
    let marked = matches!(at(k), Some(b'q' | b's'));
    k += usize::from(marked);
    if !low[k..].starts_with(b"nan") {
        return None;
    }
    k += 3;
    k += usize::from(matches!(at(k), Some(b'q' | b's')));
    match at(k) {
        None => found(f64::NAN, Some(k), false),
        Some(b'(') => {
            // the payload has one character at least
            let close = (k + 2..low.len()).find(|&n| low[n] == b')');
            let Some(close) = close else {
                return found(f64::NAN, None, false);
            };
            match payload(&low[k + 1..close]) {
                Some(clean) => found(f64::NAN, clean.then_some(low.len()), true),
                // the C library still reads a plain `nan`
                None if hash || marked => None,
                None => found(f64::NAN, None, false),
            }
        }
        Some(_) => found(f64::NAN, Some(k), true),
    }
}

/// The text between the parentheses of a `nan(...)`, in lower case: None where grok_infnan gives
/// up (a fraction, a number past a UV in `0x` or `0b` form, a blank or a sign alone, a word like
/// another special number), else whether it is a whole number and nothing more.
fn payload(p: &[u8]) -> Option<bool> {
    let radix = |mark: &[u8], most: usize, digit: fn(&u8) -> bool| {
        let d = p.strip_prefix(mark)?;
        // the place after the last digit, and the digits from the first that is not 0; one `_` may
        // stand between two
        let (mut n, mut count) = (0, 0);
        loop {
            let k = n + usize::from(n > 0 && d.get(n) == Some(&b'_'));
            if !d.get(k).is_some_and(digit) {
                break;
            }
            count += usize::from(count > 0 || d[k] != b'0');
            n = k + 1;
        }
        (n > 0).then_some((count <= most, n == d.len()))
    };
    let hex = radix(b"0x", 16, u8::is_ascii_hexdigit);
    if let Some((fits, all)) = hex.or_else(|| radix(b"0b", 64, |c| matches!(c, b'0' | b'1'))) {
        return fits.then_some(all);
    }
    let (start, sign) = sign_at(p, blanks(p, 0));
    let digits = p[start..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut end = start + digits;
    match p.get(end) {
        None if digits == 0 => return None,
        Some(b'.') => return None,
        Some(b'e') if digits > 0 => {
            let (e, _) = sign_at(p, end + 1);
            let power = p.get(e).is_some_and(u8::is_ascii_digit);
            return (!power).then_some(false);
        }
        None => return Some(start == 0),
        Some(_) => {}
    }
    end = blanks(p, end);
    if end == p.len() {
        return (digits > 0 || sign == Some(true)).then_some(false);
    }
    let special = matches!(p[end], b'i' | b'n' | b'q' | b's' | b'#');
    (!special || p.len() - end < 3).then_some(false)
}

/// The decimal number at `i`, without a sign.
fn decimal_at(b: &[u8], i: usize) -> Option<f64> {
    let (end, _) = number_end(b, i)?;
    std::str::from_utf8(&b[i..end]).ok()?.parse().ok()
}

/// A string's numeric value as Perl's `==` reads it: leading white space, a sign, then the
/// longest number (`special_at`'s too); 0 when there is none. After a sign with no number right
/// behind it Perl asks the C library, which takes white space and a sign of its own (`--5` is 5);
/// the one form of the library's not read here is a `0x` number there.
pub(crate) fn perl_numify(b: &[u8]) -> f64 {
    let signed = |v: f64, minus: bool| if minus { -v } else { v };
    let (i, first) = sign_at(b, blanks(b, 0));
    let minus = first == Some(true);
    if let Some(v) = special_at(b, i)
        .map(|s| s.value)
        .or_else(|| decimal_at(b, i))
    {
        return signed(v, minus);
    }
    if first.is_none() {
        return 0.0;
    }
    if !minus
        && let (j, Some(second)) = sign_at(b, i)
        && let Some(s) = special_at(b, j).filter(|s| s.moved)
    {
        return signed(s.value, second);
    }
    let (j, second) = sign_at(b, blanks(b, i));
    let word = |w: &[u8]| b[j..].len() >= 3 && b[j..j + 3].eq_ignore_ascii_case(w);
    let v = if word(b"inf") {
        f64::INFINITY
    } else if word(b"nan") {
        f64::NAN
    } else {
        decimal_at(b, j).unwrap_or(0.0)
    };
    signed(v, minus != (second == Some(true)))
}

#[cfg(test)]
mod number_tests;

/// Perl's I_V: an NV to an IV as `SvIV` casts it.
fn perl_i_v(n: f64) -> i64 {
    const IV_MAX_P1: f64 = 9_223_372_036_854_775_808.0;
    const UV_MAX_P1: f64 = 18_446_744_073_709_551_616.0;
    if n < IV_MAX_P1 {
        if n < i64::MIN as f64 {
            i64::MIN
        } else {
            n as i64
        }
    } else if n < UV_MAX_P1 {
        (n as u64) as i64
    } else if n > 0.0 {
        -1
    } else {
        0
    }
}

/// A string's IV for kill(0, ...): None where looks_like_number is false (Perl's kill dies
/// there): white space around one number, nothing else.
fn grok_iv(b: &[u8]) -> Option<i64> {
    let mut i = b.iter().take_while(|&&c| is_space(c)).count();
    let neg = b.get(i) == Some(&b'-');
    if matches!(b.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let body = i;
    let signed = |v: f64| if neg { -v } else { v };
    if let Some(s) = special_at(b, i) {
        let rest = b.get(blanks(b, s.end?));
        return matches!(rest, None | Some(0)).then(|| perl_i_v(signed(s.value)));
    }
    let (end, integer) = number_end(b, i)?;
    if blanks(b, end) < b.len() {
        return None;
    }
    let text = std::str::from_utf8(&b[body..end]).ok()?;
    if integer {
        // An IV or UV when it fits (a UV past IV_MAX wraps, as SvIV), else an NV.
        match text.parse::<u64>() {
            Ok(u) if !neg => return Some(u as i64),
            Ok(u) if u <= 1 << 63 => return Some((u as i64).wrapping_neg()),
            _ => {}
        }
    }
    Some(perl_i_v(signed(text.parse::<f64>().ok()?)))
}

/// The open lock file, the OS lock on it let go when this drops.
struct Taken {
    fh: File,
    have_os: bool,
}

impl Drop for Taken {
    fn drop(&mut self) {
        if self.have_os {
            os_unlock(&self.fh);
        }
    }
}

/// While held: our record is cleared, then the OS lock let go, when this drops (normal end, or a
/// panic unwinding out of `f`, as Perl's eval clears it on a die). A record that cannot be read or
/// cleared stays: once this process has ended, its pid shows that it is stale.
struct Held {
    lock: Taken,
    line: Vec<u8>,
}

impl Drop for Held {
    fn drop(&mut self) {
        clear(&mut self.lock.fh, &self.line);
    }
}

/// One call's wait: a limit on when a new try may start, on the monotonic clock.
struct Wait {
    t0: Instant,
    ms: u64,
}

impl Wait {
    /// lock.pm `_pause`: how long to sleep before the next try, `ms` or what is left of the wait;
    /// None when it is over (with a wait of 0 there is no second try).
    fn next(&self, now: Duration, ms: u64) -> Option<Duration> {
        let left = Duration::from_millis(self.ms).saturating_sub(now);
        (!left.is_zero()).then(|| left.min(Duration::from_millis(ms)))
    }

    /// false when the wait is over, else true after the sleep.
    fn pause(&self, ms: u64) -> bool {
        let next = self.next(self.t0.elapsed(), ms);
        next.inspect(|d| std::thread::sleep(*d)).is_some()
    }
}

/// How often `open_made` tries (lock.pm `$OPEN_TRIES`).
const OPEN_TRIES: u32 = 10;

/// The open of lock.pm `_take`: the lock file open, it and its folder made when they are missing. A prune may
/// remove the folder again right before the open, which then answers ENOENT (on macOS EINVAL too):
/// both are done again, OPEN_TRIES times at most, as the same answer may be there to stay.
fn open_made(path: &[u8], step: &mut impl FnMut(Step)) -> Result<File, LockErr> {
    let mut n = 1;
    loop {
        let (err, again) = match fs::mkdir_p(&fs::dirname(path)) {
            Err(e) => (e, true),
            Ok(()) => {
                step(Step::Open);
                match open_rw(path) {
                    Ok(fh) => return Ok(fh),
                    Err(e) => {
                        let gone = e.kind() == std::io::ErrorKind::NotFound
                            || e.kind() == std::io::ErrorKind::InvalidInput;
                        (Died::at("lock open", path, &e), gone)
                    }
                }
            }
        };
        if n >= OPEN_TRIES || !again {
            return Err(LockErr::Open(err));
        }
        n += 1;
    }
}

#[cfg(test)]
thread_local! {
    /// Set: this thread's `take` finds no OS lock, as on a file system without flock.
    static NO_OS_LOCK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// lock.pm `_flock`: an error that is not a busy lock counts as "no OS lock here" only after it came
/// LOCK_TRIES times in a row, so that a passing one does not leave a caller with records only beside
/// others that hold the lock.
fn try_os_lock(fh: &File) -> Os {
    const LOCK_TRIES: u32 = 3;
    #[cfg(test)]
    if NO_OS_LOCK.get() {
        return Os::Unsupported;
    }
    for _ in 1..LOCK_TRIES {
        match os_lock(fh, false) {
            Os::Unsupported => std::thread::sleep(Duration::from_millis(10)),
            got => return got,
        }
    }
    os_lock(fh, false)
}

/// How long a caller without the OS lock waits before it reads its record again (lock.pm
/// `$SETTLE_MS`).
const SETTLE: Duration = Duration::from_millis(30);

/// lock.pm `_settled`: the file still holds our record SETTLE after it was written. Without the OS
/// lock two callers can both read a free lock and both write; the later record stands, and the one
/// it replaced waits for it. Both still go on when the later one stops for longer than that between
/// its last read and its write.
fn settled(f: &mut File, line: &[u8], step: &mut impl FnMut(Step)) -> bool {
    std::thread::sleep(SETTLE);
    step(Step::Settled);
    read_raw(f).is_some_and(|now| now == line)
}

/// lock.pm `_take`: the lock file open and the OS lock had (`have_os` false: none here, records
/// only). Each try makes the folder and opens the name again: a prune may have removed them, and the
/// file under the name may be a new one.
fn take(path: &[u8], wait: &Wait, step: &mut impl FnMut(Step)) -> Result<Taken, LockErr> {
    loop {
        let fh = open_made(path, step)?;
        match try_os_lock(&fh) {
            Os::Locked => return Ok(Taken { fh, have_os: true }),
            Os::Unsupported => return Ok(Taken { fh, have_os: false }),
            Os::Busy => drop(fh),
        }
        step(Step::Busy);
        if !wait.pause(10) {
            return Err(LockErr::Timeout);
        }
    }
}

/// Where `with_steps` is in a call: its tests change the lock file there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The lock's folder is there; the file is opened next.
    Open,
    /// Another holds the OS lock of the file that was opened; it is closed, the wait comes next.
    Busy,
    /// The lock file is open and the OS lock had.
    Taken,
    /// The record was judged, and may be taken over.
    Judged,
    /// All was looked at again: our record is written next.
    Write,
    /// Our record is written; the name is looked at again next.
    Written,
    /// Without the OS lock: SETTLE has passed; our record is read again next.
    Settled,
}

/// lock::with(path, owner, fn, wait_ms => 5000): runs `f` holding the lock and the owner
/// record, and returns its value. `wait_ms` limits when a new try may start: 0 is one try.
/// `on_stale(reason)` is called once when a stale record is
/// taken over, reason `corrupt`, `start-time` or `dead`: it stands in for lock.pm's
/// `rc::emit('lock_stale', [lock => basename(path), reason => $why])`, which needs the rc
/// module of the core slice (R1). A caller with Perl's `log => 0` passes a closure that does
/// nothing.
pub fn with<T>(
    path: &[u8],
    owner: &Owner,
    wait_ms: u64,
    on_stale: impl FnMut(&str),
    f: impl FnOnce() -> T,
) -> Result<T, LockErr> {
    with_rules(path, owner, wait_ms, OsKind::HOST, on_stale, f)
}

/// `with` that lends `ctx` to both closures, one after the other: a caller's run context writes the
/// `lock_stale` row and then does the work (corelib::rc `RunCtx::with_lock`).
pub fn with_ctx<C, T>(
    ctx: &mut C,
    path: &[u8],
    owner: &Owner,
    wait_ms: u64,
    mut on_stale: impl FnMut(&mut C, &str),
    f: impl FnOnce(&mut C) -> T,
) -> Result<T, LockErr> {
    let ctx = std::cell::RefCell::new(ctx);
    with(
        path,
        owner,
        wait_ms,
        |why| on_stale(&mut ctx.borrow_mut(), why),
        || f(&mut ctx.borrow_mut()),
    )
}

/// `with` under `os`'s record rules (owner_record_for, judge); the OS lock is this host's.
/// `__test lock_with`'s `os` picks them, so the Windows rule runs on unix too.
fn with_rules<T>(
    path: &[u8],
    owner: &Owner,
    wait_ms: u64,
    os: OsKind,
    on_stale: impl FnMut(&str),
    f: impl FnOnce() -> T,
) -> Result<T, LockErr> {
    with_steps(path, owner, wait_ms, os, |_| {}, on_stale, f)
}

/// `with_rules`, telling `step` where the call is (tests).
fn with_steps<T>(
    path: &[u8],
    owner: &Owner,
    wait_ms: u64,
    os: OsKind,
    mut step: impl FnMut(Step),
    mut on_stale: impl FnMut(&str),
    f: impl FnOnce() -> T,
) -> Result<T, LockErr> {
    let t0 = Instant::now();
    let wait = Wait { t0, ms: wait_ms };
    let mut lock = take(path, &wait, &mut step)?;
    let me = owner_record_for(owner, os);
    let me_pid = std::process::id();
    let me_host = match me.get("host") {
        Some(Val::Str(h)) => h.clone(),
        _ => PStr::ascii("unknown"),
    };
    let mut line = jsonc::encode_bytes(&me);
    line.push(b'\n');
    step(Step::Taken);
    loop {
        let raw = read_raw(&mut lock.fh);
        let verdict = judge(&parse(raw.as_deref()), me_pid, &me_host, os);
        step(Step::Judged);
        // the last look before the write: the same file, and the bytes that were judged
        let mut named = sys::named(&lock.fh, path);
        if named == Some(true)
            && verdict != Verdict::Wait
            && raw.is_some()
            && read_raw(&mut lock.fh) == raw
        {
            step(Step::Write);
            if let Err(e) = write_record(&mut lock.fh, &line) {
                drop_first_part(&mut lock.fh, &line);
                return Err(LockErr::Write(Died::at("lock write", path, &e)));
            }
            step(Step::Written);
            let ours = lock.have_os || settled(&mut lock.fh, &line, &mut step);
            named = sys::named(&lock.fh, path);
            if named == Some(true) && ours {
                if let Verdict::Stale(why) = verdict {
                    on_stale(why);
                }
                break;
            }
            // the name was taken away meanwhile (the next caller locks another file), or another's
            // record is there
            clear(&mut lock.fh, &line);
        }
        // a live holder without the OS lock, or one that cannot be checked: never broken
        if !wait.pause(20) {
            return Err(LockErr::Timeout);
        }
        if named == Some(false) {
            drop(lock);
            lock = take(path, &wait, &mut step)?;
        }
    }
    let held = Held { lock, line };
    let r = f();
    drop(held);
    Ok(r)
}

/// After a write of our record that failed: the file emptied when it holds a first part of `line`
/// (a full disk still takes that; should it stay, a later call takes it over). Anything else is
/// another writer's.
fn drop_first_part(f: &mut File, line: &[u8]) {
    if read_raw(f).is_some_and(|left| !left.is_empty() && line.starts_with(&left)) {
        let _ = f.set_len(0);
    }
}

/// util::_write_all: syswrite until the whole buffer is written.
pub(crate) fn write_all(f: &mut File, data: &[u8]) -> Result<(), Died> {
    let mut off = 0;
    while off < data.len() {
        match f.write(&data[off..]) {
            Ok(0) => return Err("write: wrote nothing".to_string().into()),
            Ok(n) => off += n,
            Err(e) => return Err(format!("write: {}", fs::os_reason(&e)).into()),
        }
    }
    Ok(())
}

/// util::append: one O_APPEND write of the whole buffer under the OS lock where the system
/// has it (W-LOCK-2; module text).
pub fn append(path: &[u8], data: &[u8]) -> Result<(), Died> {
    fs::mkdir_p(&fs::dirname(path))?;
    let (f, w) = append_open(path, data).map_err(|e| Died::at("open", path, &e))?;
    w?;
    sys::close(f).map_err(|e| Died::at("close", path, &e))
}

/// skills::util::append_line: `append` in a folder that must be there, each failure with the path, and
/// none for the close.
pub fn append_line(path: &[u8], data: &[u8]) -> Result<(), Died> {
    let (_, w) = append_open(path, data).map_err(|e| Died::at("append", path, &e))?;
    w.map_err(|e| match e.0.strip_prefix(b"write") {
        Some(why) => Died([b"write ", path, why].concat()),
        None => e,
    })
}

/// The open file and how the write went, its lock let go.
fn append_open(path: &[u8], data: &[u8]) -> std::io::Result<(File, Result<(), Died>)> {
    let mut o = OpenOptions::new();
    sys::append_opts(&mut o);
    o.create(true);
    sys::opts(&mut o, 0o600);
    let mut f = o.open(fs::path(path))?;
    let locked = os_lock(&f, true) == Os::Locked;
    let w = write_all(&mut f, data);
    if locked {
        os_unlock(&f);
    }
    Ok((f, w))
}

/// close(2) with its error (Windows: none is reported).
pub fn close(f: File) -> std::io::Result<()> {
    sys::close(f)
}

/// util::write_excl: an exclusive create; Ok(false) when the file already exists (module
/// text).
pub fn write_excl(path: &[u8], data: &[u8], mode: u32) -> Result<bool, Died> {
    write_excl_then(path, data, mode, || {})
}

/// write_excl with `between` run after the data is written and before the mode is set (tests
/// change the file system there: the mode must reach the file this call created, through its
/// handle).
fn write_excl_then(
    path: &[u8],
    data: &[u8],
    mode: u32,
    between: impl FnOnce(),
) -> Result<bool, Died> {
    write_excl_with(path, data, mode, between, sys::set_mode)
}

/// write_excl_then with `set` setting the mode (tests make it fail).
fn write_excl_with(
    path: &[u8],
    data: &[u8],
    mode: u32,
    between: impl FnOnce(),
    set: impl Fn(&File, u32) -> std::io::Result<()>,
) -> Result<bool, Died> {
    let link = |a: &std::path::Path, b: &std::path::Path| std::fs::hard_link(a, b);
    write_excl_via(path, data, mode, between, set, Some(link))
}

/// write_excl_with with `link` putting the whole file of the call's own name at the path (tests
/// make it fail, as a file system without hard links does, or report an error for a link that
/// took); None makes the file at the path at once (the tests of that way). `between` runs once,
/// after the data is written and before the mode is set, on the way that first makes the file.
fn write_excl_via(
    path: &[u8],
    data: &[u8],
    mode: u32,
    between: impl FnOnce(),
    set: impl Fn(&File, u32) -> std::io::Result<()>,
    link: Option<impl FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>>,
) -> Result<bool, Died> {
    fs::mkdir_p(&fs::dirname(path))?;
    let dst = fs::path(path);
    // a claim that is there needs no file of this call's, which a full disk may refuse
    let held = || std::fs::symlink_metadata(&dst).is_ok();
    if held() {
        return Ok(false);
    }
    let mut between = Some(between);
    if let Some(done) = linked(path, data, mode, &mut between, &set, link) {
        return done;
    }
    // made at the path: Windows, and a folder where this call's own name cannot be made or linked
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    sys::opts(&mut o, mode);
    let mut f = match o.open(&dst) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(Died::at("create", path, &e)),
    };
    write_all(&mut f, data)?;
    if let Some(b) = between.take() {
        b();
    }
    // The path names this call's file now, and a contender may have read it as held: the claim is
    // this call's. A mode that cannot be set is Perl's chmod, its result ignored: the file keeps the
    // mode it was created with (`mode` with the umask applied, never wider than `mode`).
    let _ = set(&f, mode);
    sys::close(f).map_err(|e| Died::at("close", path, &e))?;
    Ok(true)
}

/// The whole file under this call's own name, linked to the path (module text, write_excl); None: that
/// name cannot be made or linked here, and the path is as it was.
fn linked(
    path: &[u8],
    data: &[u8],
    mode: u32,
    between: &mut Option<impl FnOnce()>,
    set: &impl Fn(&File, u32) -> std::io::Result<()>,
    link: Option<impl FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>>,
) -> Option<Result<bool, Died>> {
    let dst = fs::path(path);
    let held = || std::fs::symlink_metadata(&dst).is_ok();
    let close_err = |e: std::io::Error| Died::at("close", path, &e);
    let staged = link.and_then(|l| sys::stage(path, mode).map(|s| (l, s)));
    if let Some((link, (own, mut f, pin))) = staged {
        // the whole file under this call's own name first: data, mode, closed
        let made = write_all(&mut f, data);
        if made.is_ok() {
            if let Some(b) = between.take() {
                b();
            }
            // as Perl's chmod, its result not read: the file keeps the mode it was made with
            let _ = set(&f, mode);
        }
        let made = made.and_then(|()| sys::close(f).map_err(close_err));
        if let Err(e) = made {
            // the path never named it: no contender read it as a claim
            sys::remove_own(&pin, &own);
            // another's claim made meanwhile is all that Perl's create would have met
            return Some(if held() { Ok(false) } else { Err(e) });
        }
        // `pin`, a second open of the file made with it, holds the file's identity (and keeps its
        // inode from being reused): the own name must still name it when it is linked, and the
        // path must name it after, or the claim is not this call's file
        if !sys::names(&pin, &own) {
            return Some(Err(format!(
                "create {}: {} is no longer the file this call made",
                lossy(path),
                own.display()
            )
            .into()));
        }
        let linked = link(&own, &dst);
        // a link that reports an error but took (NFS's lost reply) still made the claim
        let took = sys::names(&pin, &dst);
        sys::remove_own(&pin, &own);
        match linked {
            _ if took => return Some(Ok(true)),
            Ok(()) => {
                return Some(Err(format!(
                    "create {}: the file linked to the path is not the one this call made ({} was replaced)",
                    lossy(path),
                    own.display()
                )
                .into()));
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Some(Ok(false)),
            // no hard link here
            _ => {}
        }
    }
    None
}

/// watch/export.pm `_write_new` (module text): the whole file at the path, 0600, or nothing there;
/// Ok(false) when the path names anything already.
pub fn publish(path: &[u8], data: &[u8]) -> Result<bool, Died> {
    let link = |a: &std::path::Path, b: &std::path::Path| std::fs::hard_link(a, b);
    publish_via(path, data, Some(link), write_all)
}

/// publish with `link` (None: Perl's way at once) and `write`, which writes the data (tests make each
/// fail).
fn publish_via(
    path: &[u8],
    data: &[u8],
    link: Option<impl FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>>,
    write: impl FnOnce(&mut File, &[u8]) -> Result<(), Died>,
) -> Result<bool, Died> {
    const MODE: u32 = 0o600;
    let dst = fs::path(path);
    if std::fs::symlink_metadata(&dst).is_ok() {
        return Ok(false);
    }
    let none: &mut Option<fn()> = &mut None;
    if let Some(done) = linked(path, data, MODE, none, &sys::set_mode, link) {
        return done;
    }
    let make = |p: &std::path::Path| {
        let mut o = OpenOptions::new();
        o.write(true).create_new(true);
        sys::opts(&mut o, MODE);
        o.open(p)
    };
    match make(&dst) {
        Ok(f) => drop(f),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(Died::at("create", path, &e)),
    }
    let own = own_name(path);
    let beside = fs::path(&own);
    let done = match make(&beside) {
        Err(e) => Err(Died::at("create", &own, &e)),
        Ok(mut f) => write(&mut f, data)
            .and_then(|()| {
                let _ = sys::set_mode(&f, MODE);
                sys::close(f).map_err(|e| Died::at("close", &own, &e))
            })
            .and_then(|()| fs::rename(&beside, &dst).map_err(|e| Died::at("rename", path, &e)))
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&beside);
            }),
    };
    if done.is_err() {
        // this call's own claim, an empty file
        let _ = std::fs::remove_file(&dst);
    }
    done.map(|()| true)
}

/// The call's own name beside `path`: `.<name>.tmp-<pid>-<4 hex>`.
fn own_name(path: &[u8]) -> Vec<u8> {
    let at = path.iter().rposition(|c| *c == b'/').map_or(0, |i| i + 1);
    let end = format!(".tmp-{}-{}", std::process::id(), crate::sha::rand_hex(4));
    [&path[..at], b".", &path[at..], end.as_bytes()].concat()
}

/// `sys::named`'s answer on Windows, from the id of the file the name leads to and the open file's.
/// A file system without ids refuses the question (ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED,
/// ERROR_INVALID_PARAMETER, ERROR_CALL_NOT_IMPLEMENTED) for both: Some(true), as only a missing name
/// shows there. Any other error, or ids for one of the two alone, does not say which file it is: None. (Error numbers, not io::ErrorKind, so
/// the unit test reads them on every OS.)
#[cfg(any(windows, test))]
fn same_file(name: std::io::Result<String>, open: std::io::Result<String>) -> Option<bool> {
    let no_ids = |e: &std::io::Error| matches!(e.raw_os_error(), Some(1 | 50 | 87 | 120));
    match (name, open) {
        (Ok(name), Ok(open)) => Some(name == open),
        // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND: gone since the look at its metadata
        (Err(e), _) if matches!(e.raw_os_error(), Some(2 | 3)) => Some(false),
        (Err(name), Err(open)) if no_ids(&name) && no_ids(&open) => Some(true),
        _ => None,
    }
}

#[cfg(unix)]
mod sys {
    use super::Os;
    use std::fs::{File, OpenOptions};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::os::unix::io::{AsRawFd, IntoRawFd};

    pub fn opts(o: &mut OpenOptions, mode: u32) {
        o.mode(mode);
    }

    /// O_WRONLY | O_APPEND.
    pub fn append_opts(o: &mut OpenOptions) {
        o.append(true);
    }

    pub fn lock(f: &File, wait: bool) -> Os {
        let op = if wait {
            libc::LOCK_EX
        } else {
            libc::LOCK_EX | libc::LOCK_NB
        };
        // SAFETY: flock on the descriptor this File owns.
        if unsafe { libc::flock(f.as_raw_fd(), op) } == 0 {
            return Os::Locked;
        }
        let e = std::io::Error::last_os_error().raw_os_error();
        if !wait && (e == Some(libc::EWOULDBLOCK) || e == Some(libc::EAGAIN)) {
            Os::Busy
        } else {
            Os::Unsupported
        }
    }

    pub fn unlock(f: &File) {
        // SAFETY: flock on the descriptor this File owns.
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) };
    }

    /// Perl's `$! = ENOSPC` for a write that takes nothing.
    pub fn no_space() -> std::io::Error {
        std::io::Error::from_raw_os_error(libc::ENOSPC)
    }

    /// lock.pm `_named`: whether the lock's name leads to the open file; Some(false) when it is
    /// gone or leads to another one, None when that cannot be told.
    pub fn named(f: &File, path: &[u8]) -> Option<bool> {
        use std::os::unix::fs::MetadataExt;
        match std::fs::metadata(crate::plat::fs::path(path)) {
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) => Some(false),
            Err(_) => None,
            Ok(p) if p.ino() == 0 => Some(true), // no file identities here
            Ok(p) => {
                let f = f.metadata().ok()?;
                Some(p.dev() == f.dev() && p.ino() == f.ino())
            }
        }
    }

    /// Perl's `kill(0, $iv) || $!{EPERM}`: the IV cut to a pid_t as Perl's Pid_t cast does.
    pub fn kill0(iv: i64) -> bool {
        let pid = iv as libc::pid_t;
        // SAFETY: signal 0 checks that the pid (or group) exists and may be signalled.
        if unsafe { libc::kill(pid, 0) } == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }

    /// close(2) with its error, as Perl's `close($fh) or die`.
    pub fn close(f: File) -> std::io::Result<()> {
        let fd = f.into_raw_fd();
        // SAFETY: the descriptor is this File's, released by into_raw_fd, closed once here.
        if unsafe { libc::close(fd) } == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }

    /// fchmod through the handle the file was created with (not its path, which another
    /// writer may have replaced by now), with its error.
    pub fn set_mode(f: &File, mode: u32) -> std::io::Result<()> {
        f.set_permissions(std::fs::Permissions::from_mode(mode))
    }

    /// write_excl's own name beside `path` for the whole file (`own_name`), created exclusively,
    /// write-only, with `mode` (the umask
    /// applies; write_excl then sets it through the handle), and a second, read-only open of it (not following a link nor
    /// waiting at a FIFO) that holds its identity (the same device and inode as the first); a name
    /// taken is tried again, up to 8 names. None when none can be made (a name too long for the
    /// suffix, a folder this user cannot write into) or the second open fails or reaches another
    /// file (the made one is then removed while its name still names it): the caller makes the
    /// file at the path instead.
    pub fn stage(path: &[u8], mode: u32) -> Option<(std::path::PathBuf, File, File)> {
        use std::os::unix::fs::MetadataExt;
        for _ in 0..8 {
            let own = crate::plat::fs::path(&super::own_name(path));
            let mut o = OpenOptions::new();
            o.write(true).create_new(true);
            opts(&mut o, mode);
            let f = match o.open(&own) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return None,
            };
            // not following a link, nor waiting at a FIFO, put under the name meanwhile
            let pin = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&own);
            let same = match (&pin, f.metadata()) {
                (Ok(pin), Ok(a)) => pin
                    .metadata()
                    .is_ok_and(|b| a.dev() == b.dev() && a.ino() == b.ino()),
                _ => false,
            };
            match pin {
                Ok(pin) if same => return Some((own, f, pin)),
                _ => {
                    remove_own(&f, &own);
                    return None;
                }
            }
        }
        None
    }

    /// `p` (read without following a link) names the file `f` has open: the same device and inode.
    pub fn names(f: &File, p: &std::path::Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        match (f.metadata(), std::fs::symlink_metadata(p)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }

    /// Remove the call's own name `p` while it still names the file `f` has open: a file another
    /// writer put under that name stays. A removal that fails (an immutable file) leaves it.
    pub fn remove_own(f: &File, p: &std::path::Path) {
        if names(f, p) {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(windows)]
mod sys {
    use super::Os;
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, IntoRawHandle};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_DISK_FULL, ERROR_LOCK_VIOLATION, GetLastError, HANDLE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, LOCKFILE_EXCLUSIVE_LOCK,
        LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, UnlockFileEx,
    };
    use windows_sys::Win32::System::IO::{OVERLAPPED, OVERLAPPED_0, OVERLAPPED_0_0};

    /// Read, write and delete sharing (W-LOCK-1, W-FS-2); the mode has no Windows form
    /// (W-FS-1's ACLs are RW's).
    pub fn opts(o: &mut OpenOptions, _mode: u32) {
        o.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE);
    }

    /// Read and append (W-LOCK-2: LockFileEx needs read or write access).
    pub fn append_opts(o: &mut OpenOptions) {
        o.read(true).append(true);
    }

    fn at() -> OVERLAPPED {
        let (lo, hi) = super::lock_offset();
        OVERLAPPED {
            Internal: 0,
            InternalHigh: 0,
            Anonymous: OVERLAPPED_0 {
                Anonymous: OVERLAPPED_0_0 {
                    Offset: lo,
                    OffsetHigh: hi,
                },
            },
            hEvent: std::ptr::null_mut(),
        }
    }

    pub fn lock(f: &File, wait: bool) -> Os {
        let mut ov = at();
        let flags = if wait {
            LOCKFILE_EXCLUSIVE_LOCK
        } else {
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY
        };
        // SAFETY: the handle is this File's (opened synchronous, so the call completes before
        // it returns); ov lives across the call.
        let ok = unsafe { LockFileEx(f.as_raw_handle() as HANDLE, flags, 0, 1, 0, &mut ov) };
        if ok != 0 {
            return Os::Locked;
        }
        // SAFETY: reads this thread's last error.
        let e = unsafe { GetLastError() };
        if !wait && e == ERROR_LOCK_VIOLATION {
            Os::Busy
        } else {
            Os::Unsupported
        }
    }

    pub fn unlock(f: &File) {
        let mut ov = at();
        // SAFETY: as in lock.
        unsafe { UnlockFileEx(f.as_raw_handle() as HANDLE, 0, 1, 0, &mut ov) };
    }

    /// Perl's `$! = ENOSPC` for a write that takes nothing.
    pub fn no_space() -> std::io::Error {
        std::io::Error::from_raw_os_error(ERROR_DISK_FULL as i32)
    }

    /// lock.pm `_named`: whether the lock's name leads to the open file, by the ids of dev_ino
    /// (`same_file`); None when that cannot be told (a file whose removal waits for its last handle
    /// refuses the look).
    pub fn named(f: &File, path: &[u8]) -> Option<bool> {
        match std::fs::metadata(crate::plat::fs::path(path)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
            Err(_) => None,
            Ok(_) => super::same_file(crate::plat::fs::name_id(path), crate::plat::fs::open_id(f)),
        }
    }

    /// Windows has no kill(0): a pid that runs (proc::ident::alive with no start time, W-PROC-3).
    pub fn kill0(iv: i64) -> bool {
        iv > 0 && crate::proc::ident::alive(Some(iv), None)
    }

    /// CloseHandle with its error, as Perl's `close($fh) or die`.
    pub fn close(f: File) -> std::io::Result<()> {
        let h = f.into_raw_handle();
        // SAFETY: the handle is this File's, released by into_raw_handle, closed once here.
        if unsafe { CloseHandle(h as HANDLE) } != 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }

    /// The mode has no Windows form (W-FS-1's ACLs are RW's): nothing to set.
    pub fn set_mode(_f: &File, _mode: u32) -> std::io::Result<()> {
        Ok(())
    }

    /// write_excl makes the file at the path on Windows (Perl's way): there is no mode to set,
    /// so only a write or a close can fail after the create, and those leave the file as Perl's
    /// do; a second name could be held open by a scanner past its removal.
    pub fn stage(_path: &[u8], _mode: u32) -> Option<(std::path::PathBuf, File, File)> {
        None
    }

    /// Not asked on Windows (stage gives no own name).
    pub fn names(_f: &File, _p: &std::path::Path) -> bool {
        false
    }

    /// Not asked on Windows (stage gives no own name).
    pub fn remove_own(_f: &File, _p: &std::path::Path) {}
}

// --------------------------------------------------------------------- __test lock_with

fn num_u64(v: &Tv, what: &str) -> Result<u64, String> {
    match v {
        Tv::Num(n) => n
            .parse::<u64>()
            .map_err(|_| format!("{what}: not a whole number >= 0")),
        _ => Err(format!("{what}: not a number")),
    }
}

fn obj(pairs: Vec<(&str, Tv)>) -> Tv {
    Tv::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn replace_all(hay: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hay.len());
    let mut i = 0;
    while i < hay.len() {
        if hay[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

/// `<pid>\n` into `<path>.tmp`, renamed to `path`: a test sees it whole or not at all.
fn mark_ready(path: &[u8]) -> Result<(), String> {
    let tmp = [path, b".tmp"].concat();
    std::fs::write(fs::path(&tmp), format!("{}\n", std::process::id()))
        .and_then(|()| std::fs::rename(fs::path(&tmp), fs::path(path)))
        .map_err(|e| format!("ready: {e}"))
}

/// The leading digits of a counter file (none: 0).
fn read_counter(path: &[u8]) -> u64 {
    let raw = fs::read_file(path, None).unwrap_or_default();
    let n = raw.iter().take_while(|b| b.is_ascii_digit()).count();
    std::str::from_utf8(&raw[..n])
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

#[derive(Default)]
struct Line {
    op: String,
    path: Vec<u8>,
    sid: Option<Vec<u8>>,
    actor: Option<Vec<u8>>,
    wait_ms: Option<u64>,
    hold_ms: u64,
    at_ms: Option<i64>,
    preset: Option<Vec<u8>>,
    ready: Option<Vec<u8>>,
    seq: Option<Vec<u8>>,
    peek: bool,
    rows: Vec<Vec<u8>>,
    data: Vec<u8>,
    mode: u32,
    /// The record rules (`with`, `record`); None: this host's.
    os: Option<OsKind>,
}

fn parse_line(ctx: &Ctx, input: &Tv) -> Result<Line, String> {
    let Tv::Obj(kv) = input else {
        return Err("in: not an object".into());
    };
    let mut l = Line {
        op: "with".into(),
        mode: 0o600,
        ..Line::default()
    };
    let mut path = None;
    for (k, v) in kv {
        match k.as_str() {
            "op" => l.op = v.as_str().ok_or("in.op: not a string")?.to_string(),
            "path" => path = Some(ctx.bytes(v)?),
            "sid" => l.sid = Some(ctx.bytes(v)?),
            "actor" => l.actor = Some(ctx.bytes(v)?),
            "wait_ms" => l.wait_ms = Some(num_u64(v, "in.wait_ms")?),
            "hold_ms" => l.hold_ms = num_u64(v, "in.hold_ms")?,
            "at_ms" => {
                l.at_ms = Some(i64::try_from(num_u64(v, "in.at_ms")?).map_err(|e| e.to_string())?)
            }
            "preset" => l.preset = Some(ctx.bytes(v)?),
            "ready" => l.ready = Some(ctx.bytes(v)?),
            "seq" => l.seq = Some(ctx.bytes(v)?),
            "peek" => l.peek = *v == Tv::Bool(true),
            "rows" => {
                let a = v.as_arr().ok_or("in.rows: not an array")?;
                l.rows = a.iter().map(|x| ctx.bytes(x)).collect::<Result<_, _>>()?;
            }
            "data" => l.data = ctx.bytes(v)?,
            "mode" => l.mode = u32::try_from(num_u64(v, "in.mode")?).map_err(|e| e.to_string())?,
            "os" => {
                let o = v.as_str().and_then(OsKind::parse);
                l.os = Some(o.ok_or("in.os: not \"unix\" or \"windows\"")?);
            }
            other => return Err(format!("in: unknown key {other:?}")),
        }
    }
    l.path = path.ok_or("in: no path")?;
    Ok(l)
}

fn lock_with_builtin(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let l = parse_line(ctx, input)?;
    if let Some(at) = l.at_ms {
        loop {
            let left = at - timefmt::clock_ms();
            if left <= 0 {
                break;
            }
            timefmt::sleep_ms(left.min(5) as u64);
        }
    }
    let owner = Owner {
        sid: l
            .sid
            .clone()
            .unwrap_or_else(|| b"11111111-2222-4333-8444-555555555555".to_vec()),
        actor: l.actor.clone().unwrap_or_else(|| b"unknown".to_vec()),
    };
    match l.op.as_str() {
        "with" => op_with(&l, &owner),
        "record" => {
            let os = l.os.unwrap_or(OsKind::HOST);
            let mut line = jsonc::encode_bytes(&owner_record_for(&owner, os));
            line.push(b'\n');
            fs::mkdir_p(&fs::dirname(&l.path))?;
            let mut f = open_rw(&l.path).map_err(|e| format!("record: {e}"))?;
            f.set_len(0)
                .and_then(|()| f.write_all(&line))
                .map_err(|e| format!("record: {e}"))?;
            if let Some(r) = &l.ready {
                mark_ready(r)?;
            }
            timefmt::sleep_ms(l.hold_ms);
            Ok(obj(vec![("record", Tv::text(&line))]))
        }
        "flock" => {
            fs::mkdir_p(&fs::dirname(&l.path))?;
            let f = open_rw(&l.path).map_err(|e| format!("flock: {e}"))?;
            let locked = os_lock(&f, true) == Os::Locked;
            if let Some(r) = &l.ready {
                mark_ready(r)?;
            }
            timefmt::sleep_ms(l.hold_ms);
            if locked {
                os_unlock(&f);
            }
            Ok(obj(vec![("locked", Tv::Bool(locked))]))
        }
        "trylock" => {
            fs::mkdir_p(&fs::dirname(&l.path))?;
            let f = open_rw(&l.path).map_err(|e| format!("trylock: {e}"))?;
            match os_lock(&f, false) {
                Os::Locked => {
                    os_unlock(&f);
                    Ok(obj(vec![("busy", Tv::Bool(false))]))
                }
                Os::Busy => Ok(obj(vec![("busy", Tv::Bool(true))])),
                Os::Unsupported => Err("trylock: no OS lock".into()),
            }
        }
        "append" => {
            if let Some(r) = &l.ready {
                mark_ready(r)?;
            }
            let t0 = std::time::Instant::now();
            for row in &l.rows {
                append(&l.path, row)?;
            }
            Ok(obj(vec![
                ("rows", Tv::num(l.rows.len())),
                ("elapsed_ms", Tv::num(t0.elapsed().as_millis())),
            ]))
        }
        "parse" => {
            let (kind, fields) = match parse(Some(&l.data)) {
                Rec::Empty => ("empty", None),
                Rec::Unreadable => ("unreadable", None),
                Rec::Corrupt(_) => ("corrupt", None),
                Rec::Cut(v) => ("cut", Some(jsonc::encode_bytes(&v))),
                Rec::Obj(_) => ("record", None),
            };
            let mut out = vec![("kind", Tv::Str(kind.into()))];
            out.extend(fields.map(|f| ("fields", Tv::text(&f))));
            Ok(obj(out))
        }
        "claim" => {
            if write_excl(&l.path, &l.data, l.mode)? {
                return Ok(obj(vec![("created", Tv::Bool(true))]));
            }
            let who = crate::corelib::resumeblock::claimed_by(&l.path);
            Ok(obj(vec![
                ("created", Tv::Bool(false)),
                ("who", who.map_or(Tv::Null, |w| Tv::text(&w))),
            ]))
        }
        other => Err(format!("in.op: unknown op {other:?}")),
    }
}

/// What a `with` line saw inside the lock.
struct Inside {
    after: u128,
    record: Option<Vec<u8>>,
    seq: Option<u64>,
}

fn op_with(l: &Line, owner: &Owner) -> Result<Tv, String> {
    if let Some(p) = &l.preset {
        let text = replace_all(p, b"$SELF", std::process::id().to_string().as_bytes());
        fs::mkdir_p(&fs::dirname(&l.path))?;
        std::fs::write(fs::path(&l.path), text).map_err(|e| format!("preset: {e}"))?;
    }
    let t0 = std::time::Instant::now();
    let mut stale: Vec<String> = Vec::new();
    let r = with_rules(
        &l.path,
        owner,
        l.wait_ms.unwrap_or(5000),
        l.os.unwrap_or(OsKind::HOST),
        |why| stale.push(why.to_string()),
        || -> Result<Inside, String> {
            let after = t0.elapsed().as_millis();
            if let Some(r) = &l.ready {
                mark_ready(r)?;
            }
            let record = l
                .peek
                .then(|| fs::read_file(&l.path, None).unwrap_or_default());
            let seq = match &l.seq {
                Some(s) => {
                    let n = read_counter(s) + 1;
                    timefmt::sleep_ms(l.hold_ms);
                    std::fs::write(fs::path(s), format!("{n}\n"))
                        .map_err(|e| format!("seq: {e}"))?;
                    Some(n)
                }
                None => {
                    timefmt::sleep_ms(l.hold_ms);
                    None
                }
            };
            Ok(Inside { after, record, seq })
        },
    );
    let Inside { after, record, seq } = match r {
        Err(LockErr::Timeout) => return Err("lock-timeout".into()),
        Err(LockErr::Open(e) | LockErr::Write(e)) => return Err(e.into()),
        Ok(inner) => inner?,
    };
    let mut out = vec![
        ("acquired_after_ms", Tv::num(after)),
        (
            "stale",
            Tv::Arr(stale.into_iter().map(Tv::Str).collect::<Vec<_>>()),
        ),
    ];
    if let Some(rec) = record {
        out.push(("record", Tv::text(&rec)));
    }
    if let Some(n) = seq {
        out.push(("seq", Tv::num(n)));
    }
    Ok(obj(out))
}

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[Builtin {
        name: "lock_with",
        run: lock_with_builtin,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_byte_is_2_to_the_62() {
        assert_eq!(lock_offset(), (0, 1 << 30));
        assert_eq!(
            (u64::from(lock_offset().1) << 32) | u64::from(lock_offset().0),
            1 << 62
        );
    }

    #[test]
    fn numbers_as_perls_eq_reads_them() {
        for (s, v) in [
            ("1234", 1234.0),
            ("1234abc", 1234.0),
            ("  +12", 12.0),
            ("-5", -5.0),
            ("1.5e3x", 1500.0),
            (".5", 0.5),
            ("1.", 1.0),
            ("1e", 1.0),
            ("0x10", 0.0),
            ("abc", 0.0),
            ("", 0.0),
            ("\n12\n", 12.0),
            ("1_000", 1.0),
        ] {
            assert_eq!(perl_numify(s.as_bytes()), v, "{s:?}");
        }
        assert!(perl_numify(b"Inf").is_infinite());
        assert!(perl_numify(b"nan").is_nan());
    }

    #[test]
    fn kill_ivs_as_perls_kill_reads_them() {
        // The probe of src/lock.rs's module text (perl 5.34): what kill(0, $x) gets.
        for (s, v) in [
            ("12", Some(12)),
            (" 12 ", Some(12)),
            ("12\n", Some(12)),
            ("0", Some(0)),
            ("-1", Some(-1)),
            ("1.9", Some(1)),
            ("-1.9", Some(-1)),
            ("1e20", Some(-1)),
            ("Inf", Some(-1)),
            ("-Inf", Some(i64::MIN)),
            ("nan", Some(0)),
            ("99999999999", Some(99_999_999_999)),
            ("18446744073709551615", Some(-1)),
            ("99999999999999999999", Some(-1)),
            ("-9223372036854775808", Some(i64::MIN)),
            ("-9223372036854775809", Some(i64::MIN)),
            ("abc", None),
            ("", None),
            (" ", None),
            ("123abc", None),
            ("0x10", None),
            (".", None),
            ("1e", None),
            ("1 2", None),
        ] {
            assert_eq!(grok_iv(s.as_bytes()), v, "{s:?}");
        }
        assert_eq!(perl_i_v(f64::NAN), 0);
        assert_eq!(perl_i_v(-1e30), i64::MIN);
        assert_eq!(perl_i_v(1e19), (1e19 as u64) as i64);
    }

    #[test]
    fn truth_and_strings_as_perls() {
        let st = |s: &str| Val::Str(PStr::ascii(s));
        for (v, t) in [
            (Val::Null, false),
            (Val::Bool(false), false),
            (Val::Bool(true), true),
            (Val::Num(Num::Iv(0)), false),
            (Val::Num(Num::Nv(0.0)), false),
            (Val::Num(Num::Nv(f64::NAN)), true),
            (st(""), false),
            (st("0"), false),
            (st("0.0"), true),
            (st("00"), true),
            (st(" 0"), true),
            (Val::Arr(vec![]), true),
        ] {
            assert_eq!(perl_true(&v), t, "{v:?}");
        }
        assert_eq!(perl_str(&Val::Num(Num::Nv(1.0))).unwrap().b, b"1");
        assert_eq!(perl_str(&Val::Num(Num::Nv(1e15))).unwrap().b, b"1e+15");
        assert_eq!(perl_str(&Val::Bool(true)).unwrap().b, b"true");
        assert!(perl_str(&Val::Null).is_none());
    }

    /// judge under unix rules (the OS calls behind them are this host's).
    fn judge_u(r: &Rec, me: u32, host: &PStr) -> Verdict {
        judge(r, me, host, OsKind::Unix)
    }

    fn rec(text: &str) -> Rec {
        parse(Some(text.as_bytes()))
    }

    #[test]
    fn verdicts() {
        let me = std::process::id();
        let host = PStr::chars(&ident::host());
        let h = ident::host();
        assert_eq!(judge_u(&Rec::Empty, me, &host), Verdict::Go);
        assert_eq!(judge_u(&Rec::Unreadable, me, &host), Verdict::Wait);
        assert_eq!(judge_u(&rec("{oops"), me, &host), Verdict::Stale("corrupt"));
        let start = ident::start_time(me).unwrap_or_default();
        for (text, want) in [
            // this host and pid, with this start time or none: ours
            (format!(r#"{{"pid":{me},"host":"{h}"}}"#), Verdict::Go),
            (format!(r#"{{"pid":"{me}","host":"{h}"}}"#), Verdict::Go),
            (
                format!(r#"{{"pid":{me},"pid_lstart":"{start}","host":"{h}"}}"#),
                Verdict::Go,
            ),
            // the pid alone does not say so: it runs, so it is held
            (format!(r#"{{"pid":{me}}}"#), Verdict::Wait),
            // another host has the same numbers
            (
                format!(r#"{{"pid":{me},"host":"elsewhere.invalid"}}"#),
                Verdict::Wait,
            ),
            (
                r#"{"pid":true,"host":"elsewhere.invalid"}"#.into(),
                Verdict::Wait,
            ),
            // this pid with another start time: a former process
            (
                format!(r#"{{"pid":{me},"pid_lstart":"x","host":"{h}"}}"#),
                Verdict::Stale("start-time"),
            ),
            // a key `corrupt` says nothing
            (
                format!(r#"{{"corrupt":1,"pid":{me},"host":"{h}"}}"#),
                Verdict::Go,
            ),
        ] {
            assert_eq!(judge_u(&rec(&text), me, &host), want, "{text}");
        }
        // no pid at all: not alive, and no pid to kill
        assert_eq!(judge_u(&rec("{}"), me, &host), Verdict::Stale("dead"));
        // pid 0: Perl's kill(0, 0) succeeds. Windows has no kill(0): no running process (`kill0`)
        let zero = if cfg!(windows) { "dead" } else { "start-time" };
        assert_eq!(
            judge_u(&rec(r#"{"pid":0}"#), me, &host),
            Verdict::Stale(zero)
        );
        // anything but digits is no pid
        for pid in ["-1", "1e20", "1.5", "true", "\"abc\"", "\" 1\"", "[1]"] {
            let text = format!(r#"{{"pid":{pid}}}"#);
            assert_eq!(
                judge_u(&rec(&text), me, &host),
                Verdict::Stale("dead"),
                "{pid}"
            );
        }
        // a native Windows helper's record, whatever its pid: never broken under unix rules
        for text in [
            r#"{"impl":"native-win","pid":999999999}"#,
            r#"{"impl":"native-win","pid":null,"corrupt":true}"#,
            r#"{"impl":"native-win-2"}"#,
            r#"{"impl":"native-win"#,
            r#"{"actor":"a","impl":"nat"#,
            r#"{"actor":"a","host":"h","pid":null,"#,
        ] {
            assert_eq!(judge_u(&rec(text), me, &host), Verdict::Wait, "{text}");
        }
        for text in [
            r#"{"impl":"native"}"#,
            r#"{"impl":"native","pid":999999999"#,
        ] {
            assert!(
                matches!(judge_u(&rec(text), me, &host), Verdict::Stale(_)),
                "{text}"
            );
        }
    }

    /// W-LOCK-4 (c) on every OS: platform.json's fixture record (no impl, no start time, an
    /// ended pid, a fresh ts) waits under Windows rules (then lock-timeout) and is stale
    /// `dead` under unix rules; a native Windows record (`impl` native-win) is judged as on
    /// unix, so a crashed native holder's record is still taken over (rule (b)).
    #[test]
    fn w_lock_4_record_rules() {
        let me = std::process::id();
        let host = PStr::chars(&ident::host());
        let h = ident::host();
        let ended = ended_pid();
        let ts = timefmt::iso(timefmt::now(), false);
        let fixture = rec(&format!(
            r#"{{"sid":"perl-holder","actor":"unknown","pid":{ended},"pid_lstart":null,"host":"{h}","ts":"{ts}"}}"#
        ));
        assert_eq!(judge(&fixture, me, &host, OsKind::Windows), Verdict::Wait);
        assert_eq!(
            judge(&fixture, me, &host, OsKind::Unix),
            Verdict::Stale("dead")
        );
        let native = |imp: &str| {
            rec(&format!(
                r#"{{"pid":{ended},"pid_lstart":null,"host":"{h}","ts":"{ts}","impl":{imp}}}"#
            ))
        };
        assert_eq!(
            judge(&native(r#""native-win""#), me, &host, OsKind::Windows),
            Verdict::Stale("dead")
        );
        // any other impl value, or none, is foreign: wait, even naming this pid
        for imp in [r#""native-winx""#, r#""perl""#, "null", "true", "1", "[]"] {
            assert_eq!(
                judge(&native(imp), me, &host, OsKind::Windows),
                Verdict::Wait,
                "{imp}"
            );
        }
        assert_eq!(
            judge(
                &rec(&format!(r#"{{"pid":{me}}}"#)),
                me,
                &host,
                OsKind::Windows
            ),
            Verdict::Wait
        );
        assert_eq!(
            judge(
                &rec(&format!(
                    r#"{{"pid":{me},"host":"{h}","impl":"native-win"}}"#
                )),
                me,
                &host,
                OsKind::Windows
            ),
            Verdict::Go
        );
        // a native record cut short: by its pid when that is whole and runs, else stale
        for (text, want) in [
            (
                format!(r#"{{"impl":"native-win","pid":{me},"ts":"2"#),
                Verdict::Wait,
            ),
            (
                r#"{"host":"elsewhere.invalid","impl":"native-win","ts":"2"#.to_string(),
                Verdict::Wait,
            ),
            (
                format!(r#"{{"impl":"native-win","pid":{ended},"ts":"2"#),
                Verdict::Stale("corrupt"),
            ),
            (
                format!(r#"{{"impl":"native-win","pid":{me}"#),
                Verdict::Stale("corrupt"),
            ),
        ] {
            let r = rec(&text);
            assert!(matches!(r, Rec::Cut(_)), "{text}: {r:?}");
            assert_eq!(judge(&r, me, &host, OsKind::Windows), want, "{text}");
            assert_eq!(judge(&r, me, &host, OsKind::Unix), Verdict::Wait, "{text}");
        }
        // cut short behind a whole `impl` that is another's: kept, as the whole record is
        for (text, unix) in [
            (
                format!(r#"{{"impl":"native-win-2","pid":{ended},"#),
                Verdict::Wait,
            ),
            (r#"{"pid":null,"impl":"native-win-2""#.into(), Verdict::Wait),
            (
                format!(r#"{{"impl":"perl","pid":{ended},"#),
                Verdict::Stale("corrupt"),
            ),
        ] {
            let r = rec(&text);
            assert_eq!(
                judge(&r, me, &host, OsKind::Windows),
                Verdict::Wait,
                "{text}"
            );
            assert_eq!(judge(&r, me, &host, OsKind::Unix), unix, "{text}");
        }
        // an `impl` that is itself cut says nothing
        let r = rec(&format!(
            r#"{{"pid":{ended},"host":"{h}","impl":"native-win-"#
        ));
        assert!(matches!(r, Rec::Cut(_)), "{r:?}");
        assert_eq!(
            judge(&r, me, &host, OsKind::Windows),
            Verdict::Stale("corrupt")
        );
        assert_eq!(
            judge(&Rec::Unreadable, me, &host, OsKind::Windows),
            Verdict::Wait
        );
        // empty and corrupt go as on unix
        assert_eq!(judge(&Rec::Empty, me, &host, OsKind::Windows), Verdict::Go);
        assert_eq!(
            judge(&rec("{oops"), me, &host, OsKind::Windows),
            Verdict::Stale("corrupt")
        );
        // the record each rule set writes
        let owner = Owner {
            sid: b"s".to_vec(),
            actor: b"a".to_vec(),
        };
        let line = |os| String::from_utf8(jsonc::encode_bytes(&owner_record_for(&owner, os)));
        assert!(
            line(OsKind::Windows)
                .unwrap()
                .contains(r#""impl":"native-win""#)
        );
        assert!(!line(OsKind::Unix).unwrap().contains("impl"));
        assert_eq!(
            OsKind::HOST == OsKind::Windows,
            String::from_utf8(jsonc::encode_bytes(&owner_record(&owner)))
                .unwrap()
                .contains("impl")
        );
    }

    /// Windows' look at the lock's name: a look-up that failed is no answer, a file system without ids
    /// is one.
    #[test]
    fn a_failed_id_look_up_is_not_the_same_file() {
        let id = |s: &str| Ok(s.to_string());
        let err = |n| Err(std::io::Error::from_raw_os_error(n));
        assert_eq!(same_file(id("1:2"), id("1:2")), Some(true));
        assert_eq!(same_file(id("1:2"), id("1:3")), Some(false));
        // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_NETNAME_DELETED
        for n in [5, 32, 64] {
            assert_eq!(same_file(err(n), id("1:2")), None, "{n}");
            assert_eq!(same_file(id("1:2"), err(n)), None, "{n}");
        }
        for n in [2, 3] {
            assert_eq!(same_file(err(n), id("1:2")), Some(false), "{n}");
        }
        for n in [1, 50, 87, 120] {
            assert_eq!(same_file(err(n), err(n)), Some(true), "{n}");
            // the other look-up failed for a reason of its own, or did give an id
            for other in [5, 32, 64] {
                assert_eq!(same_file(err(n), err(other)), None, "{n} {other}");
                assert_eq!(same_file(err(other), err(n)), None, "{other} {n}");
            }
            assert_eq!(same_file(err(n), id("1:2")), None, "{n}");
            assert_eq!(same_file(id("1:2"), err(n)), None, "{n}");
        }
    }

    /// A name with letters outside ASCII is the same name in our own record: a crashed holder's lock
    /// is taken over. `me_host` is what `with` takes from the record it writes.
    #[test]
    fn a_host_name_outside_ascii_is_this_host() {
        let me = std::process::id();
        let ended = ended_pid();
        for name in ["München", "ホスト", "naïve-ÿ"] {
            let here = PStr::chars(name);
            let own = |pid: u32| {
                let line = jsonc::encode_bytes(&jsonc::map(vec![
                    ("pid", Val::Num(Num::Iv(i64::from(pid)))),
                    ("host", Val::Str(here.clone())),
                ]));
                parse(Some(&line))
            };
            assert_eq!(
                judge_u(&own(ended), me, &here),
                Verdict::Stale("dead"),
                "{name}"
            );
            assert_eq!(judge_u(&own(me), me, &here), Verdict::Go, "{name}");
            assert_eq!(
                judge_u(&own(ended), me, &PStr::chars("Munchen")),
                Verdict::Wait,
                "{name}"
            );
        }
        let Some(Val::Str(h)) = owner_record(&Owner {
            sid: b"s".to_vec(),
            actor: b"a".to_vec(),
        })
        .get("host")
        .cloned() else {
            panic!("no host");
        };
        assert_eq!(h, PStr::chars(&ident::host()));
    }

    /// The lock's folder goes away between its mkdir and the open: both are done again, a few times.
    #[test]
    fn a_folder_that_goes_away_before_the_open_is_made_again() {
        let owner = Owner {
            sid: b"s".to_vec(),
            actor: b"a".to_vec(),
        };
        for (gone, want) in [(1, true), (9, true), (10, false)] {
            let d = scratch(&format!("open-again-{gone}"));
            let dir = d.join("locks");
            let mut opens = 0;
            let r = with_steps(
                &bytes(&dir.join("x.lock")),
                &owner,
                0,
                OsKind::HOST,
                |s| {
                    if s == Step::Open {
                        opens += 1;
                        if opens <= gone {
                            std::fs::remove_dir(&dir).unwrap();
                        }
                    }
                },
                |_| {},
                || (),
            );
            assert_eq!(r.is_ok(), want, "{gone}: {r:?}");
            assert!(want || matches!(r, Err(LockErr::Open(_))), "{r:?}");
            assert_eq!(opens, (gone + 1).min(10), "{gone}");
        }
    }

    /// Without the OS lock: another caller's record that replaces ours right after it was written
    /// stands, and ours is not run beside it.
    #[test]
    fn without_an_os_lock_a_replaced_record_waits() {
        struct Off;
        impl Drop for Off {
            fn drop(&mut self) {
                NO_OS_LOCK.set(false);
            }
        }
        let _off = Off;
        NO_OS_LOCK.set(true);
        let owner = Owner {
            sid: b"s".to_vec(),
            actor: b"a".to_vec(),
        };
        let mut other = std::process::Command::new(if cfg!(windows) { "ping" } else { "sleep" })
            .args(if cfg!(windows) {
                &["-n", "60", "127.0.0.1"][..]
            } else {
                &["60"][..]
            })
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let theirs = format!(
            "{{\"host\":{},\"pid\":{},\"impl\":\"{}\"}}\n",
            String::from_utf8(jsonc::encode_bytes(&Val::Str(PStr::chars(&ident::host())))).unwrap(),
            other.id(),
            if cfg!(windows) { NATIVE_WIN } else { "test" }
        );
        let p = scratch("no-os-lock").join("x.lock");
        // when the other's record comes: never, right after our write, at the end of the wait
        let call = |at: Option<Step>| {
            let mut times = Vec::new();
            let mut ran = false;
            let r = with_steps(
                &bytes(&p),
                &owner,
                100,
                OsKind::HOST,
                |s| {
                    if matches!(s, Step::Written | Step::Settled) {
                        times.push(Instant::now());
                    }
                    if at == Some(s) {
                        std::fs::write(&p, &theirs).unwrap();
                    }
                },
                |_| {},
                || ran = true,
            );
            assert_eq!(times.len(), 2);
            assert!(times[1] - times[0] >= SETTLE);
            (r, ran)
        };
        let alone = call(None);
        let replaced = call(Some(Step::Written));
        let left = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, "").unwrap();
        let later = call(Some(Step::Settled));
        other.kill().unwrap();
        other.wait().unwrap();
        assert!(matches!(alone, (Ok(()), true)), "{alone:?}");
        assert!(
            matches!(replaced, (Err(LockErr::Timeout), false)),
            "{replaced:?}"
        );
        assert_eq!(left, theirs);
        assert!(matches!(later, (Err(LockErr::Timeout), false)), "{later:?}");
    }

    /// A long text of many keys is read in the time its length asks for (each key looked for among
    /// all before it would be 450,000,000 comparisons, a minute or more).
    #[test]
    fn a_long_record_cut_short_is_read_in_linear_time() {
        let mut text = String::from("{");
        for k in 0..30_000 {
            text.push_str(&format!("\"k{k}\":{k},"));
        }
        text.push_str(r#""k7":"last","impl":"native-win","#);
        let t = Instant::now();
        let Rec::Cut(v) = rec(&text) else {
            panic!("no record cut short");
        };
        assert!(t.elapsed() < Duration::from_secs(15), "{:?}", t.elapsed());
        let Val::Map(kv) = &v else { panic!("{v:?}") };
        assert_eq!(kv.len(), 30_001);
        let text = |k| v.get(k).and_then(perl_str).map(|p| p.b);
        assert_eq!(text("k7").as_deref(), Some(&b"last"[..]));
        assert_eq!(text("k29999").as_deref(), Some(&b"29999"[..]));
    }

    /// A pid that has ended: a child reaped.
    fn ended_pid() -> u32 {
        let mut c = std::process::Command::new(if cfg!(windows) { "cmd" } else { "true" });
        if cfg!(windows) {
            c.args(["/c", "exit"]);
        }
        let mut ch = c.spawn().expect("spawn");
        let pid = ch.id();
        ch.wait().unwrap();
        pid
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        crate::testkit::fresh_dir(&format!("lock-{name}")).unwrap()
    }

    fn bytes(p: &std::path::Path) -> Vec<u8> {
        crate::plat::output_form(p.as_os_str().as_encoded_bytes(), OsKind::HOST)
    }

    #[test]
    fn with_writes_its_record_then_clears_it() {
        let d = scratch("roundtrip");
        let p = d.join("a/b/seq.lock");
        let owner = Owner {
            sid: b"s1".to_vec(),
            actor: b"main".to_vec(),
        };
        let mut stale = Vec::new();
        let inside = with(
            &bytes(&p),
            &owner,
            1000,
            |w| stale.push(w.to_string()),
            || std::fs::read(&p).unwrap(),
        )
        .unwrap();
        assert!(stale.is_empty());
        let text = String::from_utf8(inside).unwrap();
        let me = std::process::id();
        assert!(
            text.starts_with(&format!(
                "{{\"actor\":\"main\",\"host\":\"{}\",{}\"pid\":{me},\"pid_lstart\":",
                ident::host(),
                // (platform.json W-LOCK-4)
                if cfg!(windows) {
                    "\"impl\":\"native-win\","
                } else {
                    ""
                }
            )),
            "{text}"
        );
        assert!(
            text.contains(",\"sid\":\"s1\",\"ts\":\"") && text.ends_with("\"}\n"),
            "{text}"
        );
        assert_eq!(std::fs::read(&p).unwrap(), b"");
        // A corrupt record: one stale row, then taken over.
        std::fs::write(&p, b"{oops").unwrap();
        with(
            &bytes(&p),
            &owner,
            1000,
            |w| stale.push(w.to_string()),
            || (),
        )
        .unwrap();
        assert_eq!(stale, ["corrupt"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn another_open_files_lock_keeps_with_out() {
        let d = scratch("busy");
        let p = d.join("seq.lock");
        let holder = open_rw(&bytes(&p)).unwrap();
        assert_eq!(os_lock(&holder, false), Os::Locked);
        let owner = Owner {
            sid: b"s".to_vec(),
            actor: b"a".to_vec(),
        };
        let t = Instant::now();
        let r = with(&bytes(&p), &owner, 60, |_| {}, || ());
        assert_eq!(r, Err(LockErr::Timeout));
        assert!(t.elapsed() >= Duration::from_millis(60));
        // no wait: one try
        let r = with(&bytes(&p), &owner, 0, |_| {}, || ());
        assert_eq!(r, Err(LockErr::Timeout));
        os_unlock(&holder);
        assert_eq!(with(&bytes(&p), &owner, 60, |_| {}, || 7), Ok(7));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_wait_limits_the_start_of_a_try() {
        let ms = Duration::from_millis;
        let w = |ms| Wait {
            t0: Instant::now(),
            ms,
        };
        assert_eq!(w(50).next(ms(0), 20), Some(ms(20)));
        assert_eq!(w(50).next(ms(45), 20), Some(ms(5)));
        assert_eq!(w(50).next(ms(50), 20), None);
        assert_eq!(w(50).next(ms(700), 20), None);
        assert_eq!(w(0).next(ms(0), 20), None);
    }

    /// The lock file changed at one step of a call: what `with_steps` answers, the file's text while
    /// `f` ran, and the reasons of its lock_stale rows.
    #[cfg(unix)]
    struct Changed {
        d: std::path::PathBuf,
        answer: Result<Vec<u8>, LockErr>,
        stale: Vec<String>,
    }

    #[cfg(unix)]
    impl Changed {
        /// `change(n, lock file)` runs the n-th time (from 0) that the call comes to `at`.
        fn run(
            name: &str,
            first: &[u8],
            wait_ms: u64,
            at: Step,
            change: impl Fn(usize, &std::path::Path),
        ) -> Changed {
            let d = scratch(name);
            let p = d.join("in/a.lock");
            std::fs::create_dir(d.join("in")).unwrap();
            std::fs::write(&p, first).unwrap();
            let owner = Owner {
                sid: b"s".to_vec(),
                actor: b"a".to_vec(),
            };
            let (mut n, mut stale) = (0, Vec::new());
            let answer = with_steps(
                &bytes(&p),
                &owner,
                wait_ms,
                OsKind::Unix,
                |s| {
                    if s == at {
                        change(n, &p);
                        n += 1;
                    }
                },
                |w| stale.push(w.to_string()),
                || std::fs::read(&p).unwrap_or_default(),
            );
            Changed { d, answer, stale }
        }

        /// `f` ran, our record under the lock's name, and the lock is free after it.
        fn held(mut self) -> Vec<String> {
            let mine = format!("\"pid\":{},", std::process::id());
            let text = String::from_utf8(self.answer.clone().unwrap()).unwrap();
            assert!(text.contains(&mine), "{text}");
            assert_eq!(self.left(), b"");
            std::mem::take(&mut self.stale)
        }

        fn left(&self) -> Vec<u8> {
            std::fs::read(self.d.join("in/a.lock")).unwrap()
        }
    }

    #[cfg(unix)]
    impl Drop for Changed {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.d);
        }
    }

    #[cfg(unix)]
    const LONG: u64 = 60_000;

    #[cfg(unix)]
    #[test]
    fn a_lock_file_that_goes_away_is_opened_again() {
        let first = |n: usize, p: &std::path::Path| {
            if n == 0 {
                std::fs::remove_file(p).unwrap();
            }
        };
        // after the open, after the last look before the write, and after the write
        for at in [Step::Taken, Step::Judged, Step::Write, Step::Written] {
            let c = Changed::run(&format!("gone-{at:?}"), b"", LONG, at, first);
            assert_eq!(c.held(), [""; 0], "{at:?}");
        }
        // a stale record in the file that went away is not ours to report
        let c = Changed::run("gone-stale", b"{oops", LONG, Step::Written, first);
        assert_eq!(c.held(), [""; 0]);
        // its folder too
        let c = Changed::run("gone-folder", b"", LONG, Step::Taken, |n, p| {
            if n == 0 {
                std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
            }
        });
        assert_eq!(c.held(), [""; 0]);
        // no wait: no second try
        let c = Changed::run("gone-no-wait", b"", 0, Step::Taken, first);
        assert_eq!(c.answer, Err(LockErr::Timeout));
        // each time: the call gives up at the end of its wait
        let c = Changed::run("always-gone", b"", 100, Step::Judged, |_, p| {
            std::fs::remove_file(p).unwrap();
        });
        assert_eq!(c.answer, Err(LockErr::Timeout));
        // a name that cannot be looked up is not the lock
        let c = Changed::run("no-stat", b"", 100, Step::Taken, |_, p| {
            let d = p.parent().unwrap();
            std::fs::rename(d, d.with_extension("was")).unwrap();
            std::fs::write(d, b"a file").unwrap();
        });
        assert_eq!(c.answer, Err(LockErr::Timeout));
        assert_eq!(std::fs::read(c.d.join("in.was/a.lock")).unwrap(), b"");
    }

    #[cfg(unix)]
    #[test]
    fn a_record_that_appears_before_the_write_is_kept() {
        let native = br#"{"impl":"native-win","pid":4242}"#;
        let c = Changed::run("appears", b"", 100, Step::Judged, |_, p| {
            std::fs::write(p, native).unwrap();
        });
        assert_eq!(c.answer, Err(LockErr::Timeout));
        assert_eq!(c.left(), native);
        // over a stale one: the same, and no row
        let c = Changed::run("appears-stale", b"{oops", 100, Step::Judged, |_, p| {
            std::fs::write(p, native).unwrap();
        });
        assert_eq!(
            (c.answer.clone(), c.stale.len()),
            (Err(LockErr::Timeout), 0)
        );
        assert_eq!(c.left(), native);
        // one that another stale record took over is judged anew: one row, by the last
        let c = Changed::run("appears-dead", b"{oops", LONG, Step::Judged, |n, p| {
            if n == 0 {
                std::fs::write(p, b"{}").unwrap();
            }
        });
        assert_eq!(c.held(), ["dead"]);
    }

    #[test]
    fn only_our_own_record_is_cleared() {
        let d = scratch("clear");
        let p = d.join("a.lock");
        let owner = Owner {
            sid: b"s".to_vec(),
            actor: b"a".to_vec(),
        };
        let other = br#"{"impl":"native-win","pid":4242}"#;
        let put = || std::fs::write(&p, other).unwrap();
        assert_eq!(with(&bytes(&p), &owner, 100, |_| {}, put), Ok(()));
        assert_eq!(std::fs::read(&p).unwrap(), other);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Another open file holds the OS lock of the file that was opened, then a new file takes its name:
    /// the next try opens the new one.
    #[cfg(unix)]
    #[test]
    fn a_new_file_under_the_name_is_found_while_waiting() {
        let d = scratch("swapped");
        let p = d.join("a.lock");
        let holder = open_rw(&bytes(&p)).unwrap();
        assert_eq!(os_lock(&holder, false), Os::Locked);
        let owner = Owner {
            sid: b"s".to_vec(),
            actor: b"a".to_vec(),
        };
        let mut busy = 0;
        let swap = |s| {
            if s == Step::Busy {
                busy += 1;
                if busy == 1 {
                    std::fs::write(d.join("new"), b"").unwrap();
                    std::fs::rename(d.join("new"), &p).unwrap();
                }
            }
        };
        let r = with_steps(&bytes(&p), &owner, LONG, OsKind::Unix, swap, |_| {}, || 7);
        assert_eq!((r, busy), (Ok(7), 1));
        os_unlock(&holder);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failed_write_takes_back_only_our_first_part() {
        let d = scratch("part");
        let p = d.join("a.lock");
        let cases: [(&[u8], &[u8]); 5] = [
            (b"{\"act", b""),
            (b"", b""),
            (b"{\"actor\":\"a\"}\n", b""),
            (b"{\"impl", b"{\"impl"),
            (b"{\"actor\":\"a\"}\nx", b"{\"actor\":\"a\"}\nx"),
        ];
        for (left, want) in cases {
            std::fs::write(&p, left).unwrap();
            drop_first_part(&mut open_rw(&bytes(&p)).unwrap(), b"{\"actor\":\"a\"}\n");
            assert_eq!(std::fs::read(&p).unwrap(), want, "{left:?}");
        }
        let mut ro = File::open(&p).unwrap();
        assert!(write_record(&mut ro, b"x").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_panic_in_f_clears_the_record() {
        let d = scratch("panic");
        let p = d.join("seq.lock");
        let pb = bytes(&p);
        let owner = Owner {
            sid: b"s".to_vec(),
            actor: b"a".to_vec(),
        };
        let r = std::panic::catch_unwind(|| with(&pb, &owner, 100, |_| {}, || panic!("planted")));
        assert!(r.is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"");
        assert_eq!(with(&pb, &owner, 100, |_| {}, || 1), Ok(1));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn append_and_write_excl() {
        let d = scratch("files");
        let p = bytes(&d.join("x/y.jsonl"));
        append(&p, b"one\n").unwrap();
        append(&p, b"two\n").unwrap();
        assert_eq!(std::fs::read(d.join("x/y.jsonl")).unwrap(), b"one\ntwo\n");
        let c = bytes(&d.join("c/claim"));
        assert_eq!(write_excl(&c, b"a\n", 0o600), Ok(true));
        assert_eq!(write_excl(&c, b"b\n", 0o600), Ok(false));
        assert_eq!(std::fs::read(d.join("c/claim")).unwrap(), b"a\n");
        // no file of a call's own name is left beside the claim
        assert_eq!(names_in(&d.join("c")), vec!["claim".to_string()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(d.join("c/claim"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(m & 0o777, 0o600);
        }
        let dir = bytes(&d.join("x"));
        assert!(append(&dir, b"z").unwrap_err().starts_with("open "));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The names in a folder, sorted.
    fn names_in(d: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// A mode that cannot be set.
    #[cfg(unix)]
    fn eperm(_: &File, _: u32) -> std::io::Result<()> {
        Err(std::io::Error::from_raw_os_error(libc::EPERM))
    }

    /// A link refused as a file system without hard links refuses it (ENOTSUP).
    #[cfg(unix)]
    fn no_link(_: &std::path::Path, _: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }

    /// The file made at the path at once (no file of the call's own name first).
    #[cfg(unix)]
    const DIRECT: Option<fn(&std::path::Path, &std::path::Path) -> std::io::Result<()>> = None;

    #[cfg(unix)]
    fn mode_of(p: &std::path::Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    fn set_mode_of(p: &std::path::Path, m: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap()
    }

    /// publish: the whole file or none, however it is made; a write that fails and a name too long for
    /// the file beside it leave nothing; what is there stays.
    #[cfg(unix)]
    #[test]
    fn publish_leaves_a_whole_file_or_none() {
        let full = |f: &mut File, d: &[u8]| {
            f.write_all(&d[..1]).unwrap();
            Err(Died::from("write: full".to_string()))
        };
        for way in 0..3 {
            let d = scratch(&format!("publish-{way}"));
            std::fs::create_dir_all(&d).unwrap();
            let p = d.join("page.md");
            let to = bytes(&p);
            let put = |to: &[u8]| match way {
                0 => publish(to, b"whole"),
                1 => publish_via(to, b"whole", Some(no_link), write_all),
                _ => publish_via(to, b"whole", DIRECT, write_all),
            };
            if way > 0 {
                assert!(publish_via(&to, b"whole", DIRECT, full).is_err());
                assert_eq!(names_in(&d), Vec::<String>::new());
            }
            assert_eq!(put(&to), Ok(true));
            assert_eq!(std::fs::read(&p).unwrap(), b"whole");
            assert_eq!(mode_of(&p), 0o600);
            assert_eq!(put(&to), Ok(false));
            let long = bytes(&d.join("x".repeat(255)));
            assert!(put(&long).is_err());
            assert_eq!(names_in(&d), vec!["page.md".to_string()]);
            std::os::unix::fs::symlink(d.join("none"), d.join("l")).unwrap();
            assert_eq!(put(&bytes(&d.join("l"))), Ok(false));
            assert!(!d.join("none").exists());
            assert!(put(&bytes(&d.join("no/page.md"))).is_err());
            assert!(!d.join("no").exists());
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// The second review's window: a contender that runs while the creator stands between its data
    /// and its mode finds no file at the path, makes the claim and holds it; the creator, whose mode
    /// is refused, takes nothing away, answers that the claim is held and leaves no file of its own.
    #[cfg(unix)]
    #[test]
    fn write_excl_creator_past_a_contender_takes_nothing_away() {
        let d = scratch("excl-strand");
        let c = d.join("c/claim");
        let mut contender = None;
        let r = write_excl_with(
            &bytes(&c),
            b"a\n",
            0o600,
            || contender = Some(write_excl(&bytes(&c), b"b\n", 0o600)),
            eperm,
        );
        assert_eq!(r, Ok(false));
        assert_eq!(contender, Some(Ok(true)), "the contender holds the claim");
        assert_eq!(std::fs::read(&c).unwrap(), b"b\n");
        assert_eq!(mode_of(&c), 0o600);
        assert_eq!(names_in(&d.join("c")), vec!["claim".to_string()]);
        assert_eq!(write_excl(&bytes(&c), b"c\n", 0o600), Ok(false));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A claim that is there is answered before this call makes a file of its own, which a full
    /// disk could refuse: whatever the path names, a dangling link too, as O_EXCL reads it.
    #[cfg(unix)]
    #[test]
    fn write_excl_meets_a_held_claim_before_it_writes() {
        let d = scratch("excl-held");
        let c = d.join("claim");
        std::fs::create_dir_all(&d).unwrap();
        for link in [false, true] {
            if link {
                std::fs::remove_file(&c).unwrap();
                std::os::unix::fs::symlink(d.join("none"), &c).unwrap();
            } else {
                std::fs::write(&c, b"sessionstart\n").unwrap();
            }
            let staged = || panic!("a file was written beside a held claim");
            assert_eq!(
                write_excl_then(&bytes(&c), b"a\n", 0o600, staged),
                Ok(false)
            );
            assert_eq!(names_in(&d), vec!["claim".to_string()]);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The mode is set on the call's own file before the path names it: a file another writer
    /// puts at the path meanwhile keeps its data and its mode, the call gets Ok(false) and
    /// leaves no file of its own name.
    #[cfg(unix)]
    #[test]
    fn write_excl_meets_a_file_put_at_the_path_meanwhile() {
        let d = scratch("excl-meanwhile");
        let c = d.join("c/claim");
        let r = write_excl_then(&bytes(&c), b"a\n", 0o600, || {
            std::fs::write(&c, b"other\n").unwrap();
            set_mode_of(&c, 0o644);
        });
        assert_eq!(r, Ok(false));
        assert_eq!(std::fs::read(&c).unwrap(), b"other\n");
        assert_eq!(mode_of(&c), 0o644, "the file put at the path");
        assert_eq!(names_in(&d.join("c")), vec!["claim".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file system without hard links: the file is made at the path, as Perl makes it, with its
    /// data and mode (Ok(true)); the next call gets Ok(false); no file of a call's own name stays.
    #[cfg(unix)]
    #[test]
    fn write_excl_without_hard_links_makes_the_file_at_the_path() {
        let d = scratch("excl-nolink");
        let c = d.join("c/claim");
        let made = write_excl_via(
            &bytes(&c),
            b"a\n",
            0o600,
            || {},
            sys::set_mode,
            Some(no_link),
        );
        assert_eq!(made, Ok(true));
        let again = write_excl_via(
            &bytes(&c),
            b"b\n",
            0o600,
            || {},
            sys::set_mode,
            Some(no_link),
        );
        assert_eq!(again, Ok(false));
        assert_eq!(std::fs::read(&c).unwrap(), b"a\n");
        assert_eq!(mode_of(&c), 0o600);
        assert_eq!(names_in(&d.join("c")), vec!["claim".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A link that reports an error but took (NFS's lost reply, or its retry's EEXIST): the path
    /// names the call's own file, so the claim is the call's (Ok(true)), and its own name goes.
    #[cfg(unix)]
    #[test]
    fn write_excl_link_that_took_is_a_claim() {
        // EIO (an error of no kind write_excl reads) and EEXIST
        for kind in [std::io::ErrorKind::Other, std::io::ErrorKind::AlreadyExists] {
            let d = scratch(&format!("excl-took-{kind:?}"));
            let c = d.join("c/claim");
            let took = |a: &std::path::Path, b: &std::path::Path| {
                std::fs::hard_link(a, b)?;
                Err(std::io::Error::from(kind))
            };
            let r = write_excl_via(&bytes(&c), b"a\n", 0o600, || {}, sys::set_mode, Some(took));
            assert_eq!(r, Ok(true), "{kind:?}");
            assert_eq!(std::fs::read(&c).unwrap(), b"a\n");
            assert_eq!(names_in(&d.join("c")), vec!["claim".to_string()]);
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// Made at the path (no hard links), the mode goes through the handle the file was created
    /// with: a file another writer puts at the path once the data is written (the created one
    /// moved away) keeps its own mode, and the created file gets `mode`.
    #[cfg(unix)]
    #[test]
    fn write_excl_sets_the_mode_on_its_own_file() {
        let d = scratch("excl-mode");
        let c = d.join("c/claim");
        let moved = d.join("c/moved");
        let between = || {
            set_mode_of(&c, 0o400);
            std::fs::rename(&c, &moved).unwrap();
            std::fs::write(&c, b"other\n").unwrap();
            set_mode_of(&c, 0o644);
        };
        let r = write_excl_via(&bytes(&c), b"a\n", 0o600, between, sys::set_mode, DIRECT);
        assert_eq!(r, Ok(true));
        assert_eq!(std::fs::read(&moved).unwrap(), b"a\n");
        assert_eq!(mode_of(&moved), 0o600, "the created file");
        assert_eq!(mode_of(&c), 0o644, "the file put at the path later");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A mode write_excl cannot set is Perl's chmod, its result not read: macOS lets the owner make
    /// a file immutable (`chflags uchg`), after which fchmod fails, and link too, so the claim is
    /// made at the path. The flag goes on the call's own file, the one name beside the claim.
    #[cfg(target_os = "macos")]
    #[test]
    fn write_excl_makes_the_claim_when_the_mode_cannot_be_set() {
        let d = scratch("excl-mode-err");
        let c = d.join("c/claim");
        let chflags = |flags: &str, p: &std::path::Path| {
            std::process::Command::new("/usr/bin/chflags")
                .arg(flags)
                .arg(p)
                .status()
                .is_ok_and(|s| s.success())
        };
        let mut own = None;
        let r = write_excl_then(&bytes(&c), b"a\n", 0o600, || {
            if let [one] = names_in(&d.join("c")).as_slice() {
                let p = d.join("c").join(one);
                if one.starts_with(".claim.tmp-") && chflags("uchg", &p) {
                    own = Some(p);
                }
            }
        });
        // the flag cleared so the folder can go
        if let Some(p) = &own {
            chflags("nouchg", p);
        }
        let at_path = std::fs::read(&c);
        let _ = std::fs::remove_dir_all(&d);
        assert!(own.is_some(), "chflags uchg on the call's own file failed");
        assert_eq!(r, Ok(true));
        assert_eq!(at_path.unwrap(), b"a\n");
    }

    /// A mode write_excl cannot set is no failure, made under the call's own name first or at the
    /// path (no hard links): the claim is the call's (Ok(true), Perl's chmod with its result
    /// ignored), the file keeps its data and the mode it was created with, and the next call gets
    /// Ok(false).
    #[cfg(unix)]
    #[test]
    fn write_excl_mode_that_fails_makes_the_claim() {
        for linked in [true, false] {
            let d = scratch(if linked {
                "excl-mode-gone"
            } else {
                "excl-mode-kept-direct"
            });
            let c = d.join("c/claim");
            let r = if linked {
                write_excl_with(&bytes(&c), b"a\n", 0o600, || {}, eperm)
            } else {
                write_excl_via(&bytes(&c), b"a\n", 0o600, || {}, eperm, DIRECT)
            };
            assert_eq!(r, Ok(true));
            assert_eq!(std::fs::read(&c).unwrap(), b"a\n");
            assert_eq!(mode_of(&c) & !0o600, 0, "wider than the mode asked");
            assert_eq!(names_in(&d.join("c")), vec!["claim".to_string()]);
            assert_eq!(write_excl(&bytes(&c), b"b\n", 0o600), Ok(false));
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// Made at the path (no hard links), a mode that fails removes nothing: neither a file another
    /// writer put at the path once the data was written (the created one moved away) nor the
    /// created one; the call holds the claim it made (Ok(true)).
    #[cfg(unix)]
    #[test]
    fn write_excl_mode_that_fails_at_the_path_removes_nothing() {
        let d = scratch("excl-mode-other");
        let c = d.join("c/claim");
        let moved = d.join("c/moved");
        let between = || {
            std::fs::rename(&c, &moved).unwrap();
            std::fs::write(&c, b"other\n").unwrap();
        };
        let r = write_excl_via(&bytes(&c), b"a\n", 0o600, between, eperm, DIRECT);
        assert_eq!(r, Ok(true));
        assert_eq!(std::fs::read(&c).unwrap(), b"other\n");
        assert_eq!(std::fs::read(&moved).unwrap(), b"a\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The second review's window on the way that makes the file at the path (no hard links): a
    /// write_excl contender running between the create and a mode that fails gets Ok(false) and
    /// writes nothing. Before, the creator then removed its file and returned the error: a winner
    /// that never was, and no claim. Now the creator holds the claim the contender met (Ok(true),
    /// as Perl's write_excl, whose chmod result is ignored), the file stays with its data, and the
    /// next call gets Ok(false).
    #[cfg(unix)]
    #[test]
    fn write_excl_contender_at_the_path_meets_a_claim_that_stays() {
        let d = scratch("excl-mode-contender");
        let c = d.join("c/claim");
        let mut contender = None;
        let r = write_excl_via(
            &bytes(&c),
            b"a\n",
            0o600,
            || {
                contender = Some(write_excl_via(
                    &bytes(&c),
                    b"b\n",
                    0o600,
                    || {},
                    sys::set_mode,
                    DIRECT,
                ))
            },
            eperm,
            DIRECT,
        );
        assert_eq!(contender, Some(Ok(false)));
        assert_eq!(r, Ok(true), "the contender's Ok(false) met this claim");
        assert_eq!(std::fs::read(&c).unwrap(), b"a\n");
        assert_eq!(write_excl(&bytes(&c), b"c\n", 0o600), Ok(false));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The call's own name, made beside the path (".claim.tmp-..."), and the folder it is in.
    #[cfg(unix)]
    fn own_name(dir: &std::path::Path) -> std::path::PathBuf {
        let names = names_in(dir);
        let own: Vec<&String> = names
            .iter()
            .filter(|n| n.starts_with(".claim.tmp-"))
            .collect();
        assert_eq!(own.len(), 1, "{names:?}");
        dir.join(own[0])
    }

    /// A review: the own name was linked to the path by name, so a file another writer put under
    /// that name once the call had closed its own became the claim, and the call answered Ok(true)
    /// for contents it never wrote. The call holds its file open (device and inode) and checks the
    /// name before the link: a file put there before it is never linked, the call fails, and the
    /// file under the own name (not the call's) stays.
    #[cfg(unix)]
    #[test]
    fn write_excl_own_name_replaced_before_the_link() {
        let d = scratch("excl-own-replaced");
        let c = d.join("c/claim");
        let r = write_excl_then(&bytes(&c), b"a\n", 0o600, || {
            let own = own_name(&d.join("c"));
            std::fs::remove_file(&own).unwrap();
            std::fs::write(&own, b"other\n").unwrap();
        });
        let e = r.unwrap_err();
        assert!(
            e.starts_with(&format!("create {}: ", c.display()))
                && e.to_string()
                    .ends_with("is no longer the file this call made"),
            "{e}"
        );
        assert!(
            std::fs::symlink_metadata(&c).is_err(),
            "the path names a file"
        );
        assert_eq!(std::fs::read(own_name(&d.join("c"))).unwrap(), b"other\n");
        assert_eq!(write_excl(&bytes(&c), b"b\n", 0o600), Ok(true));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The same at the link itself (the name replaced between the check and the link): the path
    /// then names the other file and the call fails rather than answer Ok(true); it removes neither
    /// that file nor the path, which is not its own.
    #[cfg(unix)]
    #[test]
    fn write_excl_own_name_replaced_at_the_link() {
        let d = scratch("excl-own-at-link");
        let c = d.join("c/claim");
        let swap_then_link = |a: &std::path::Path, b: &std::path::Path| {
            std::fs::remove_file(a)?;
            std::fs::write(a, b"other\n")?;
            std::fs::hard_link(a, b)
        };
        let r = write_excl_via(
            &bytes(&c),
            b"a\n",
            0o600,
            || {},
            sys::set_mode,
            Some(swap_then_link),
        );
        let e = r.unwrap_err();
        assert!(
            e.starts_with(&format!(
                "create {}: the file linked to the path is not the one this call made",
                c.display()
            )),
            "{e}"
        );
        assert_eq!(std::fs::read(&c).unwrap(), b"other\n");
        assert_eq!(std::fs::read(own_name(&d.join("c"))).unwrap(), b"other\n");
        let _ = std::fs::remove_dir_all(&d);
    }
}
