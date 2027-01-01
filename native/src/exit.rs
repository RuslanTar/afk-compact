//! The one exit routine (native/README.md, "Panic strategy"). Every way out of the
//! process runs the registered clean-ups once (newest first), then leaves as below:
//!
//! | way out                    | command mode                         | hook mode |
//! |----------------------------|--------------------------------------|-----------|
//! | `exit(code)`               | code                                 | 0 (any code: after another one the launcher takes the file for one that cannot run) |
//! | a panic (any thread)       | 70, one stderr line                  | 0, after `on_hook_panic`'s row |
//! | TERM, INT, HUP (unix); a Windows console event as INT or TERM (`plat::console_event_signal`) | the signal again at its default, so the process dies by it as Perl does (a shell shows 143, 130, 129); while a `SignalCatch` lives, the code it maps the signal to (`child_wait`: 143 for all three, util::run's rule; `wait`'s 130 and 143), with no stdout flush | 0 |
//! | the hook watchdog          | -                                    | 0         |
//!
//! The clean-ups have a budget: `CLEANUP_GRACE` from the first exit (`WATCHDOG_GRACE` when the
//! watchdog is first). A clean-up that panics, or one still running at the end of the budget,
//! ends the process at once with the first caller's code (`plat::hard_exit`, no more clean-ups,
//! no stdout flush). A second caller (a signal or a panic on another thread during the
//! clean-ups) waits for that end; the hook watchdog as second caller ends the process at once
//! with 0.
//! panic = "abort" in the release profile: the panic hook exits before the abort happens.
//! Clean-ups: temp files (`RemoveFile`), child process groups (`KillGroup`: TERM to the group
//! and to its leader, as util::run's `$reap` does) and closures. A clean-up registered after
//! an exit has taken the list runs at once, on the registering thread.
//!
//! The spawn guard (`spawn_guard`): proc::run holds it from just before it starts a child until
//! the child's clean-up is registered (or the child is ended). An exit takes it before it takes
//! the clean-ups and keeps it, so a signal or console event that arrives while util::run starts
//! its child (on unix the signal thread, on Windows the system's handler thread, while the main
//! thread runs on) still finds that child's clean-up on the list, and no child starts once an
//! exit has begun (proc::run parks its thread instead; so it does when an exit took its
//! clean-up after the child ended, `unregister` giving None). Perl has no such window: with no
//! handler set it dies at once by the default action and starts no child.
//!
//! A caught signal (a live `SignalCatch`) stands for Perl's `local $SIG{...}` handlers that end
//! in `POSIX::_exit(128 + n)` (util::run's `$reap`, skills/wait.pm). After the clean-ups it
//! leaves through `plat::hard_exit`, so, as with `_exit`, what waits for stdout is not written.
//! One difference from Perl stays, decided here (README "Decisions"): the registered clean-ups run
//! (Perl's `_exit` runs none: a temp file is removed here and left there; `KillGroup` is how
//! the TERM reaches the group at all). Windows (W-PROC-4's console half): plat/windows.rs's console handler
//! feeds the same path, so Ctrl-C, Ctrl-Break and close give 143 while util::run waits, 130 and
//! 143 in `wait` and anywhere else (no signal to die by: `plat::die_by_signal` ends the process
//! with 128 + n, unflushed); child groups are proc::run's Job Objects. Built, unit-tested on
//! unix (the `console_events_give_w_proc_4_codes` table). On Windows it ran once, in the
//! native-console step (r0b 5bebe640: 24 of 24 in both variants); that
//! run is not R0b's Windows proof.
//!
//! A command's stdout (`out`, `flush_out`) waits in a buffer as Perl's STDOUT does, so a pipe that
//! nobody reads any more ends the process (SIGPIPE) where it ends Perl's: after the files a command
//! writes last, not at its first line. It is written when `OUT_SIZE` bytes are full, at every line on
//! a terminal, before a child starts or another program takes this process's place (Perl's fork and
//! exec flush too), and in `exit`, before the clean-ups. A process that a signal (or the hook
//! watchdog) ends loses what waits, as Perl's. What a write could not take is gone; only when that
//! is the write in `exit` does the call say so, as perl_destruct: `Unable to flush stdout: ...` on
//! stderr, and 1 in place of 0.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Any subcommand but `hook` (and `__test`).
    Command,
    /// `hook <event>`: never writes stderr, always exits 0.
    Hook,
}

pub enum Cleanup {
    /// Remove this file (a temp file not yet renamed into place).
    RemoveFile(PathBuf),
    /// Send TERM to this process group (a child started in a group of its own).
    KillGroup(i32),
    /// Anything else; runs at most once. It must not block for long: the clean-ups together
    /// get `CLEANUP_GRACE`, and a panic here ends the process with no further clean-ups.
    Call(Box<dyn FnOnce() + Send>),
}

/// What `register` hands back; give it to `unregister` once the clean-up is no longer needed.
#[derive(Debug, PartialEq, Eq)]
pub struct Token(u64);

/// The budget of the clean-ups from the first exit on; then `plat::hard_exit`.
pub const CLEANUP_GRACE: Duration = Duration::from_millis(2000);
/// The budget when the hook watchdog is the first caller (it fires 0.3 s before the hook's
/// hooks.json timeout, so the clean-ups get part of that margin).
pub const WATCHDOG_GRACE: Duration = Duration::from_millis(200);

static CLEANUPS: Mutex<Vec<(u64, Cleanup)>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);
static HOOK: AtomicBool = AtomicBool::new(false);
static EXITING: AtomicBool = AtomicBool::new(false);
static EXIT_CODE: AtomicI32 = AtomicI32::new(0);
static EXIT_THREAD: OnceLock<std::thread::ThreadId> = OnceLock::new();
static EXIT_DEADLINE: OnceLock<Instant> = OnceLock::new();
static SUB: OnceLock<&'static str> = OnceLock::new();
/// Set once `run_cleanups` has taken the list (under its lock).
static TAKEN: AtomicBool = AtomicBool::new(false);

/// Queues `c` for the exit; if an exit has already taken the list, runs it now instead.
pub fn register(c: Cleanup) -> Token {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut list = lock_cleanups();
    if TAKEN.load(Ordering::SeqCst) {
        drop(list);
        run_one(c);
    } else {
        list.push((id, c));
    }
    Token(id)
}

/// Takes a clean-up off the list without running it (the temp file was renamed, the child
/// was reaped). None when it is not there: an exit has taken it (or it ran at `register`).
pub fn unregister(t: Token) -> Option<Cleanup> {
    let mut list = lock_cleanups();
    let at = list.iter().position(|(id, _)| *id == t.0)?;
    Some(list.remove(at).1)
}

fn lock_cleanups() -> std::sync::MutexGuard<'static, Vec<(u64, Cleanup)>> {
    CLEANUPS.lock().unwrap_or_else(|e| e.into_inner())
}

// ----------------------------------------------------------------------- stdout

/// PerlIO's buffer.
const OUT_SIZE: usize = 8192;

static OUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Adds `b` to what waits for stdout (module text). A failed write is ignored, as Perl's print is.
pub fn out(b: &[u8]) {
    use std::io::IsTerminal;
    let lines = std::io::stdout().is_terminal();
    let mut held = OUT.lock().unwrap_or_else(|e| e.into_inner());
    hold(&mut held, b, lines, |b| write_out(b).is_ok());
}

/// PerlIOBuf_write: `held` filled to the brim, written, and so on; with `lines` (a terminal) all of
/// it is written once `b` holds a newline. A failed write ends it: that part is gone and so is the
/// rest of `b`.
fn hold(held: &mut Vec<u8>, b: &[u8], lines: bool, mut write: impl FnMut(&[u8]) -> bool) {
    let mut rest = b;
    while !rest.is_empty() {
        let (now, more) = rest.split_at(rest.len().min(OUT_SIZE - held.len()));
        held.extend_from_slice(now);
        rest = more;
        if held.len() == OUT_SIZE {
            let wrote = write(held);
            held.clear();
            if !wrote {
                return;
            }
        }
    }
    if lines && b.contains(&b'\n') {
        write(held);
        held.clear();
    }
}

/// Writes what waits, before a child or another program starts. A failure is not told, as in Perl.
pub fn flush_out() {
    let _ = flush();
}

/// Writes what waits. Nothing once an exit has begun: that exit decides (a caught signal writes
/// nothing). Not waited for when another thread writes just now.
fn flush() -> std::io::Result<()> {
    if EXITING.load(Ordering::SeqCst) {
        return Ok(());
    }
    let held = match OUT.try_lock() {
        Ok(mut held) => std::mem::take(&mut *held),
        Err(std::sync::TryLockError::Poisoned(e)) => std::mem::take(&mut *e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => return Ok(()),
    };
    write_out(&held)
}

fn write_out(b: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if b.is_empty() {
        return Ok(());
    }
    let mut o = std::io::stdout().lock();
    // std takes a write to a descriptor not open for writing (EBADF) as done; a File tells it
    #[cfg(unix)]
    if let Ok(fd) = std::os::fd::AsFd::as_fd(&o).try_clone_to_owned() {
        let _ = o.flush();
        return std::fs::File::from(fd).write_all(b);
    }
    o.write_all(b)?;
    o.flush()
}

// ----------------------------------------------------------------------- the spawn guard

static SPAWN: Mutex<()> = Mutex::new(());

thread_local! {
    /// This thread holds the spawn guard (a panic in proc::run's start must not wait for it).
    static SPAWNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// proc::run's guard around a child's start; see the module text.
pub struct SpawnGuard {
    _held: std::sync::MutexGuard<'static, ()>,
}

/// Takes the spawn guard. Once an exit has begun this never returns: the thread parks until
/// that exit ends the process.
pub fn spawn_guard() -> SpawnGuard {
    let held = SPAWN.lock().unwrap_or_else(|e| e.into_inner());
    if EXITING.load(Ordering::SeqCst) {
        drop(held);
        park_until_exit();
    }
    SPAWNING.with(|s| s.set(true));
    SpawnGuard { _held: held }
}

impl Drop for SpawnGuard {
    fn drop(&mut self) {
        SPAWNING.with(|s| s.set(false));
    }
}

/// An exit has begun on another thread: wait for it to end the process (its deadline thread
/// ends it at the latest).
pub fn park_until_exit() -> ! {
    debug_assert!(
        EXITING.load(Ordering::SeqCst),
        "park_until_exit with no exit begun"
    );
    loop {
        std::thread::park();
    }
}

// ----------------------------------------------------------------------- signal catches

/// TERM, INT and HUP by their unix numbers, in the order of `SignalCatch`'s codes.
pub const SIGNALS: [i32; 3] = [15, 2, 1];

/// While one lives (command mode), the signals it names exit with its code after the
/// clean-ups (a normal exit, as Perl's `POSIX::_exit(128 + n)` in a `local $SIG` handler), and
/// those of them that were ignored at start are caught too. The newest live one decides. A
/// signal it does not name keeps the default rule (die by the signal after the clean-ups).
pub struct SignalCatch(u64);

static CATCHES: Mutex<Vec<(u64, [Option<i32>; 3])>> = Mutex::new(Vec::new());

/// The unit tests' own: read while one runs a child (a catch of its own), written while the catch
/// list itself is tested.
#[cfg(test)]
pub static CATCHES_IN_USE: std::sync::RwLock<()> = std::sync::RwLock::new(());

fn lock_catches() -> std::sync::MutexGuard<'static, Vec<(u64, [Option<i32>; 3])>> {
    CATCHES.lock().unwrap_or_else(|e| e.into_inner())
}

/// util::run's codes while it waits on a child (`child_wait`): TERM, INT and HUP all 143.
pub const CHILD_WAIT_CODES: [Option<i32>; 3] = [Some(143), Some(143), Some(143)];
/// `wait`'s codes (skills/wait.pm: `local $SIG{INT}` 130, `local $SIG{TERM}` 143, HUP not set).
pub const WAIT_CODES: [Option<i32>; 3] = [Some(143), Some(130), None];

/// Exit codes for TERM, INT and HUP while the returned guard lives (None: not caught here).
/// `wait`'s rule: `catch_signals(WAIT_CODES)`.
pub fn catch_signals(codes: [Option<i32>; 3]) -> SignalCatch {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut list = lock_catches();
    list.push((id, codes));
    crate::plat::catch_ignored_exit_signals(caught_mask(&list));
    SignalCatch(id)
}

impl Drop for SignalCatch {
    fn drop(&mut self) {
        let mut list = lock_catches();
        list.retain(|(id, _)| *id != self.0);
        crate::plat::catch_ignored_exit_signals(caught_mask(&list));
    }
}

/// Bit i set: SIGNALS[i] is named by a live catch.
fn caught_mask(list: &[(u64, [Option<i32>; 3])]) -> u32 {
    let mut m = 0;
    for (_, codes) in list {
        for (i, c) in codes.iter().enumerate() {
            if c.is_some() {
                m |= 1 << i;
            }
        }
    }
    m
}

/// util::run's rule while a child is waited for: TERM, INT and HUP exit 143 (after
/// `Cleanup::KillGroup` sends TERM to the child's group), also when ignored at start. Take it
/// right after the child is started, as util::run sets its `local $SIG` after the fork: a
/// child started while INT is caught gets INT at its default after exec, while Perl's child
/// keeps an INT ignored at start.
pub fn child_wait() -> SignalCatch {
    catch_signals(CHILD_WAIT_CODES)
}

/// The older name of `child_wait`'s guard.
pub type ChildWait = SignalCatch;

pub fn hook_mode() -> bool {
    HOOK.load(Ordering::SeqCst)
}

/// The subcommand name used in stderr lines (`<sub>: ...`).
pub fn sub_name() -> &'static str {
    SUB.get().copied().unwrap_or("store")
}

/// One line on stderr, never in hook mode (and never more than one line).
pub fn err_line(text: &str) {
    if hook_mode() {
        return;
    }
    use std::io::Write;
    let one: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let mut e = std::io::stderr().lock();
    let _ = e.write_all(one.as_bytes());
    let _ = e.write_all(b"\n");
}

/// Sets the mode, then: hook mode sends stderr to the null device and ignores SIGPIPE;
/// command mode puts SIGPIPE back to its default. Both install the panic hook and (unix) the
/// TERM/INT/HUP handler with its thread. Call once, from main, before any other thread starts.
pub fn install(mode: Mode, sub: &'static str) {
    let _ = SUB.set(sub);
    if mode == Mode::Hook {
        HOOK.store(true, Ordering::SeqCst);
        crate::plat::stderr_to_null();
        crate::plat::sigpipe_ignore();
    } else {
        crate::plat::sigpipe_default();
    }
    std::panic::set_hook(Box::new(|info| {
        if CATCHING.with(|c| c.get()) && cfg!(panic = "unwind") {
            // testcmd's catch_unwind answers this input with an error line.
            let msg = panic_text(info.payload());
            CAUGHT.with(|c| *c.borrow_mut() = Some(msg));
            return;
        }
        if !hook_mode() {
            let msg = panic_text(info.payload());
            match info.location() {
                Some(l) => err_line(&format!(
                    "{}: internal error: {} at {}:{}",
                    sub_name(),
                    msg,
                    l.file(),
                    l.line()
                )),
                None => err_line(&format!("{}: internal error: {}", sub_name(), msg)),
            }
        }
        if hook_mode() {
            tell_panic();
        }
        exit(70);
    }));
    crate::plat::signal_thread(on_signal);
}

/// What `on_hook_panic` was given.
type PanicRow = Box<dyn FnOnce() + Send>;
static PANIC_ROW: Mutex<Option<PanicRow>> = Mutex::new(None);
/// The most the row of a panic may hold the hook's end up.
const PANIC_ROW_GRACE: Duration = Duration::from_millis(500);

/// What a panic in hook mode runs before the exit: the event's one `watch_error` row.
pub fn on_hook_panic(f: PanicRow) {
    *PANIC_ROW.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
}

/// Runs it once, on a thread of its own: a panic there is no panic inside this panic (which would
/// abort) but one more way to the exit, and one that waits for what the panicking thread holds is left
/// after `PANIC_ROW_GRACE`. Never once an exit has begun.
fn tell_panic() {
    if EXITING.load(Ordering::SeqCst) {
        return;
    }
    let f = match PANIC_ROW.try_lock() {
        Ok(mut f) => f.take(),
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner().take(),
        Err(std::sync::TryLockError::WouldBlock) => None,
    };
    let Some(f) = f else { return };
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let row = move || {
        f();
        drop(done);
    };
    let started = std::thread::Builder::new()
        .name("panic-row".into())
        .spawn(row);
    if started.is_ok() {
        let _ = wait.recv_timeout(PANIC_ROW_GRACE);
    }
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

thread_local! {
    static CATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CAUGHT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f`, turning a panic into Err(message) where the build unwinds (tests, debug); with
/// panic = "abort" (release, fastrel) a panic still ends the process through the exit routine
/// (exit 70), so a `__test` run that should answer a panic per line uses a dev build.
pub fn catch<T>(f: impl FnOnce() -> T + std::panic::UnwindSafe) -> Result<T, String> {
    CATCHING.with(|c| c.set(true));
    let r = std::panic::catch_unwind(f);
    CATCHING.with(|c| c.set(false));
    r.map_err(|p| {
        CAUGHT
            .with(|c| c.borrow_mut().take())
            .unwrap_or_else(|| panic_text(p.as_ref()))
    })
}

/// How a signal (unix number) leaves: (exit code, die by the signal after the clean-ups).
/// `caught`: the code of the newest live `SignalCatch` naming it.
pub fn signal_exit(sig: i32, hook: bool, caught: Option<i32>) -> (i32, bool) {
    if hook {
        return (0, false);
    }
    match caught {
        Some(code) => (code, false),
        None => (128 + sig, true),
    }
}

fn caught_code(sig: i32) -> Option<i32> {
    newest_code(&lock_catches(), sig)
}

/// The code the newest catch in `list` that names `sig` gives it.
fn newest_code(list: &[(u64, [Option<i32>; 3])], sig: i32) -> Option<i32> {
    let at = SIGNALS.iter().position(|s| *s == sig)?;
    list.iter().rev().find_map(|(_, codes)| codes[at])
}

/// The test seam's `eventmark=PATH` (seams.rs): `on_signal` first writes the signal's number
/// there (the first signal only), so a test can tell that a signal or console event reached
/// this process's handler.
static SIGNAL_MARK: OnceLock<PathBuf> = OnceLock::new();

pub fn mark_signals_at(p: PathBuf) {
    let _ = SIGNAL_MARK.set(p);
}

fn on_signal(sig: i32) {
    if let Some(p) = SIGNAL_MARK.get() {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
        {
            let _ = writeln!(f, "{sig}");
        }
    }
    let hook = hook_mode();
    let caught = caught_code(sig);
    let (code, die) = signal_exit(sig, hook, caught);
    let end = if die {
        End::DieBy(sig)
    } else if caught.is_some() && !hook {
        End::NoFlush
    } else {
        End::Exit
    };
    leave(code, end, CLEANUP_GRACE, Caller::Other);
}

/// The hook watchdog's deadline for an event: its src/hooks.json timeout minus 0.3 s, as the
/// launcher's own watchdog (tools/build hook_watchdog); 1.7 s for an event not listed.
pub fn hook_deadline(event: &[u8]) -> Duration {
    let ms = match event {
        b"PermissionDenied" => 1700,
        b"PostCompact" => 14700,
        b"PreCompact" => 4700,
        b"SessionEnd" => 4700,
        b"SessionStart" => 4700,
        b"Stop" => 7700,
        b"StopFailure" => 1700,
        b"SubagentStop" => 2700,
        b"UserPromptSubmit" => 4700,
        _ => 1700,
    };
    Duration::from_millis(ms)
}

/// Hook mode: exit 0 at the deadline, whatever the main thread or a running exit is doing
/// (hook mode).
pub fn watchdog(after: Duration) {
    let _ = std::thread::Builder::new()
        .name("watchdog".into())
        .spawn(move || {
            std::thread::sleep(after);
            leave(0, End::Exit, WATCHDOG_GRACE, Caller::Watchdog);
        });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Caller {
    Watchdog,
    Other,
}

/// How the process leaves after the clean-ups.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// std's exit: stdout flushed.
    Exit,
    /// `plat::hard_exit`: no flush (a caught signal, as Perl's `POSIX::_exit`).
    NoFlush,
    /// The signal again at its default (command mode, no catch).
    DieBy(i32),
}

/// The one way out: what waits for stdout written, clean-ups (once, newest first, within
/// `CLEANUP_GRACE`), then exit with `code` (0 in hook mode). See the module text for a second caller.
pub fn exit(code: i32) -> ! {
    // before the clean-ups' budget starts: a slow reader gets all of it
    let code = match flush() {
        Ok(()) => code,
        Err(e) => {
            let why = crate::plat::fs::os_reason(&e);
            err_line(&format!("Unable to flush stdout: {why}"));
            if code == 0 { 1 } else { code }
        }
    };
    leave(code, End::Exit, CLEANUP_GRACE, Caller::Other)
}

fn leave(code: i32, end: End, grace: Duration, who: Caller) -> ! {
    let hook = hook_mode();
    let code = if hook { 0 } else { code };
    let end = if hook { End::Exit } else { end };
    if EXITING.swap(true, Ordering::SeqCst) {
        second_caller(who);
    }
    EXIT_CODE.store(code, Ordering::SeqCst);
    let _ = EXIT_THREAD.set(std::thread::current().id());
    let _ = EXIT_DEADLINE.set(Instant::now() + grace);
    // An exit inside `catch` (a builtin) must not hide a clean-up's panic from the hook.
    CATCHING.with(|c| c.set(false));
    let _ = std::thread::Builder::new()
        .name("exit-deadline".into())
        .spawn(move || {
            std::thread::sleep(grace);
            crate::plat::hard_exit(code);
        });
    // Wait for a child being started (its clean-up is then on the list) and keep the guard,
    // so none starts after; not on the thread that holds it (a panic while it starts one).
    let _spawn = if SPAWNING.with(|s| s.get()) {
        None
    } else {
        Some(SPAWN.lock().unwrap_or_else(|e| e.into_inner()))
    };
    run_cleanups();
    match end {
        End::DieBy(sig) => crate::plat::die_by_signal(sig),
        End::NoFlush => crate::plat::hard_exit(code),
        End::Exit => {}
    }
    // std's exit flushes stdout without blocking on a lock another thread holds.
    #[allow(clippy::disallowed_methods)] // the one exit
    std::process::exit(code);
}

/// plat/windows.rs's `hard_exit` only, if TerminateProcess on this process returns: abort
/// (clippy.toml refuses `std::process::abort` outside this file and seams.rs).
#[cfg(windows)]
pub fn abort_after_terminate() -> ! {
    #[allow(clippy::disallowed_methods)] // the last resort's last resort
    std::process::abort()
}

/// A caller after the first: a clean-up that panicked or called exit (the same thread) ends
/// the process now; the watchdog ends it now with 0; any other thread waits for the first
/// caller's deadline.
fn second_caller(who: Caller) -> ! {
    // The first caller sets these right after EXITING; wait for them a moment.
    let mut deadline = EXIT_DEADLINE.get().copied();
    for _ in 0..1000 {
        if deadline.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
        deadline = EXIT_DEADLINE.get().copied();
    }
    let code = EXIT_CODE.load(Ordering::SeqCst);
    if who == Caller::Watchdog {
        crate::plat::hard_exit(0);
    }
    if EXIT_THREAD.get() == Some(&std::thread::current().id()) {
        crate::plat::hard_exit(code);
    }
    if let Some(d) = deadline {
        let now = Instant::now();
        if d > now {
            std::thread::sleep(d - now);
        }
    }
    crate::plat::hard_exit(code)
}

fn run_cleanups() {
    // try_lock: a panic or signal can arrive while this thread or another holds the list.
    let mut taken = Vec::new();
    for _ in 0..200 {
        match CLEANUPS.try_lock() {
            Ok(mut list) => {
                taken = std::mem::take(&mut *list);
                TAKEN.store(true, Ordering::SeqCst);
                break;
            }
            Err(std::sync::TryLockError::Poisoned(e)) => {
                let mut list = e.into_inner();
                taken = std::mem::take(&mut *list);
                TAKEN.store(true, Ordering::SeqCst);
                break;
            }
            Err(std::sync::TryLockError::WouldBlock) => {
                std::thread::sleep(Duration::from_millis(1))
            }
        }
    }
    // Not taken within 200 ms (another thread holds the list): later ones run at `register`.
    TAKEN.store(true, Ordering::SeqCst);
    while let Some((_, c)) = taken.pop() {
        run_one(c);
    }
}

fn run_one(c: Cleanup) {
    match c {
        Cleanup::RemoveFile(p) => {
            let _ = std::fs::remove_file(p);
        }
        Cleanup::KillGroup(g) => crate::plat::term_group(g),
        Cleanup::Call(f) => f(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_exits() {
        assert_eq!(signal_exit(15, false, None), (143, true));
        assert_eq!(signal_exit(2, false, None), (130, true));
        assert_eq!(signal_exit(1, false, None), (129, true));
        for s in SIGNALS {
            assert_eq!(signal_exit(s, false, Some(143)), (143, false));
            assert_eq!(signal_exit(s, true, None), (0, false));
            assert_eq!(signal_exit(s, true, Some(143)), (0, false));
        }
        assert_eq!(signal_exit(2, false, Some(130)), (130, false));
    }

    /// The writes to stdout, and what waits after them (tests/guard.rs compares with Perl).
    #[test]
    fn stdout_waits_as_perls_does() {
        let held = |prints: &[&[u8]], lines: bool| {
            let (mut held, mut wrote) = (Vec::new(), Vec::new());
            for p in prints {
                hold(&mut held, p, lines, |b| {
                    wrote.push(b.len());
                    true
                });
            }
            (wrote, held.len())
        };
        assert_eq!(held(&[b"a\n", b"b\n"], false), (vec![], 4));
        assert_eq!(held(&[b"a\n", b"", b"b"], true), (vec![2], 1));
        let (x, y) = (vec![b'x'; 5000], vec![b'y'; 20_000]);
        assert_eq!(held(&[&x, &x], false), (vec![8192], 1808));
        assert_eq!(held(&[&x, &y], false), (vec![8192, 8192, 8192], 424));
        assert_eq!(held(&[&y[..8192]], false), (vec![8192], 0));
        // a write that fails takes the rest of its text along
        let mut left = x.clone();
        hold(&mut left, &y, false, |_| false);
        assert!(left.is_empty());
    }

    #[test]
    fn deadlines_follow_hooks_json() {
        // src/hooks.json is the one source: every event's timeout minus 0.3 s.
        let p = crate::testkit::repo_dir().join("src/hooks.json");
        let text = std::fs::read_to_string(p).unwrap();
        let doc = crate::testkit::Tv::parse(text.as_bytes()).unwrap();
        let hooks = doc.get("hooks").unwrap();
        let mut n = 0;
        for ev in hooks.keys() {
            let groups = hooks.get(ev).unwrap().as_arr().unwrap();
            let t = groups[0].get("hooks").unwrap().as_arr().unwrap()[0]
                .get("timeout")
                .unwrap()
                .as_f64()
                .unwrap();
            let want = Duration::from_millis(((t - 0.3) * 1000.0).round() as u64);
            assert_eq!(hook_deadline(ev.as_bytes()), want, "{ev}");
            n += 1;
        }
        assert_eq!(n, 9);
        assert_eq!(hook_deadline(b"NoSuchEvent"), Duration::from_millis(1700));
        assert!(WATCHDOG_GRACE < Duration::from_millis(300));
    }

    #[test]
    fn register_and_unregister() {
        let t = register(Cleanup::RemoveFile(PathBuf::from("/nonexistent/x")));
        assert!(matches!(unregister(t), Some(Cleanup::RemoveFile(_))));
        let t2 = register(Cleanup::Call(Box::new(|| {})));
        let id = t2.0;
        assert!(unregister(t2).is_some());
        assert!(unregister(Token(id)).is_none());
    }

    #[test]
    fn signal_catches_nest() {
        // no other test's catch comes in between
        let _alone = CATCHES_IN_USE.write().unwrap_or_else(|e| e.into_inner());
        assert_eq!(caught_code(15), None);
        {
            let _run = child_wait();
            assert_eq!(caught_code(2), Some(143));
            {
                let _wait = catch_signals([Some(143), Some(130), None]);
                assert_eq!(caught_code(2), Some(130));
                assert_eq!(
                    caught_code(1),
                    Some(143),
                    "HUP falls through to the older catch"
                );
                assert_eq!(caught_mask(&lock_catches()), 0b111);
            }
            assert_eq!(caught_code(2), Some(143));
        }
        assert_eq!(caught_code(15), None);
        assert_eq!(caught_code(9), None);
        assert_eq!(caught_mask(&lock_catches()), 0);
    }

    /// W-PROC-4's console rule (tests/contract/platform.json), event by event: while util::run
    /// waits, Ctrl-C, Ctrl-Break and close give 143; in `wait`, Ctrl-C 130 and the others 143;
    /// anywhere else 130 and 143 (the death by INT or TERM a shell reads on unix); 0 in hook
    /// mode. Pure, so it runs on every OS; plat/windows.rs feeds the same two functions.
    #[test]
    fn console_events_give_w_proc_4_codes() {
        use crate::plat::console::{CTRL_BREAK, CTRL_C, CTRL_CLOSE};
        let events = [CTRL_C, CTRL_BREAK, CTRL_CLOSE];
        for (what, list, want) in [
            ("util::run", vec![(1, CHILD_WAIT_CODES)], [143, 143, 143]),
            ("wait", vec![(1, WAIT_CODES)], [130, 143, 143]),
            ("anywhere else", vec![], [130, 143, 143]),
        ] {
            for (ev, w) in events.iter().zip(want) {
                let sig = crate::plat::console_event_signal(*ev).unwrap();
                let caught = newest_code(&list, sig);
                assert_eq!(signal_exit(sig, false, caught).0, w, "{what}, event {ev}");
                assert_eq!(signal_exit(sig, true, caught), (0, false), "{what}, hook");
            }
        }
        // `wait` started inside util::run's wait (newest decides; close falls to TERM's 143)
        let both = [(1, CHILD_WAIT_CODES), (2, WAIT_CODES)];
        let codes: Vec<i32> = events
            .iter()
            .map(|e| {
                let sig = crate::plat::console_event_signal(*e).unwrap();
                signal_exit(sig, false, newest_code(&both, sig)).0
            })
            .collect();
        assert_eq!(codes, [130, 143, 143]);
    }

    #[test]
    fn catch_turns_a_panic_into_an_error() {
        // No hook is installed in unit tests; the default hook prints the panic, catch keeps it.
        let r: Result<(), String> = catch(|| panic!("planted"));
        assert_eq!(r.unwrap_err(), "planted");
        assert_eq!(catch(|| 5).unwrap(), 5);
    }
}
