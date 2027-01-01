//! proc::run: util::run and util::which (step 7; plugin/helper/lib/util.pm).
//!
//! A child in a process group of its own (unix: std::process::Command with process_group(0),
//! never libc fork or exec, which the no-network gate refuses) or a Job Object (windows), a
//! timeout, an output cap, stderr to the null device. While it is waited for: take
//! `exit::child_wait()` right after the spawn and register `exit::Cleanup::KillGroup`, so TERM,
//! INT and HUP stop the group and exit 143 (util::run's `$reap`). Check: the non-hook 143 and
//! the `wait` 130/143 cases; their scenarios drive subcommands no R0b step ports, so this
//! step's own check is the `__test proc_run` builtin and native/tests/proc_run.rs (README
//! "Each step's check").
//!
//! The signatures below are the skeleton's cross-module API (proc::ident, sha and the R1 slices
//! call them): this step fills the bodies; a change of a signature is a change for every caller.
//!
//! What util::run does, step by step, and what this file does for it (unix):
//! - Perl forks; the child calls setpgrp, points stdout at a pipe, stderr at /dev/null, stdin
//!   at a pipe (option `stdin`, even empty) or /dev/null, applies `env` (undef unsets), chdirs
//!   to `cwd` (failure: `_exit(126)`) and calls `exec { argv[0] } @argv` (execvp: a name with
//!   no `/` is searched on the child's PATH, after `env`; failure: `_exit(127)`). Here: one
//!   `Command` with the same settings and `process_group(0)`; std's spawn answers a failed
//!   chdir or exec with an Err (no child status), mapped back to the codes: a `cwd` the child
//!   cannot enter (not a folder, or the kernel's search check fails: faccessat with the
//!   effective ids, so an ACL counts as it does for chdir) is 126, started true; any other
//!   start failure 127, started false; EMFILE, ENFILE, EAGAIN and ENOMEM, Perl's pipe or fork
//!   failing, -1 with started false.
//! - execvp details the static Linux (musl) build does itself, as glibc's execvp does them
//!   for Perl: a file with no `#!` line (ENOEXEC) runs through /bin/sh (glibc, macOS;
//!   musl's execvp does not), so after ENOEXEC the child is started again as `/bin/sh FILE
//!   ARGS...`. A name with no `/` is searched here from the start, once: each file of the
//!   child's PATH is started in turn (`begin`, `walk`), the errors glibc passes over are
//!   passed over (ESTALE, ENODEV and ETIMEDOUT too, where musl ends the search), and the
//!   file that gave ENOEXEC is the one /bin/sh gets. An empty part is the current folder, a
//!   relative one is relative to `cwd`; argv[0] is kept. A file of an empty part is started
//!   as `./name`, where glibc starts the bare name, so a script with a `#!` line reads
//!   `./name` as its `$0`: std searches the PATH for a name with no `/`, and an execve of
//!   our own is refused by the no-network gate (accepted). A part of 4,096 bytes or more is
//!   passed over. (glibc then also tries the current folder, as if an empty part came next,
//!   when another part follows: not copied, since that starts a program from a folder the
//!   PATH does not name.) With the child's PATH unset the search is glibc's default
//!   "/bin:/usr/bin" (musl's adds /usr/local/bin first). On macOS the system's own search
//!   does all of this.
//! - The deadline and the search: once `timeout_ms` has passed, no further file is started and the
//!   answer is the timeout's. Perl's child does the searching, so its parent ends the search itself
//!   at the deadline. Here one start is one call that cannot be left: when a single file's start
//!   blocks (a dead network mount) and then succeeds, the program has begun after the deadline. It
//!   gets no stdin and TERM at once, but it can have run for a moment, and the call lasts as long as
//!   that start; in Perl the program never runs and the call ends at the deadline.
//! - C strings: Perl's exec, %ENV and chdir cut an argument after argv[0], an env name, an env
//!   value and `cwd` at the first NUL; so does this file (std refuses a NUL). Only a NUL in
//!   argv[0] fails the start on both sides (127).
//! - Signal dispositions: Perl's child keeps the parent's; std's child gets SIGPIPE back at
//!   its default. So while this process ignores SIGPIPE (hook mode, as main.pl sets it; command
//!   mode has it at its default, exit::install), a `pre_exec` puts SIG_IGN back in the child
//!   (std's fork path). A
//!   SIGCHLD ignored at start (a parent that ignores it) is set back to its default before
//!   each spawn, as perl.c does when the interpreter starts: with it ignored the kernel reaps
//!   the child itself, so wait finds no status and std's fork path panics.
//! - The parent sets `local $SIG{TERM, HUP, INT} = $reap` after the fork: here
//!   `Cleanup::KillGroup(pid)` is registered right after the spawn, then `exit::child_wait()`
//!   taken (so a signal in between still stops the group, through the default rule); both are
//!   dropped and unregistered before `run` returns. The signal is handled on another thread
//!   while this one runs on, so the spawn and the registration sit inside exit.rs's spawn
//!   guard: an exit that begins there waits for the registration and stops the child, and none
//!   starts once an exit has begun (Perl, with no handler set yet, dies by the signal there).
//! - stdin: Perl writes it, without blocking and with SIGPIPE ignored, while it reads the output
//!   (one select over both). Here a thread writes it, without blocking too and with SIGPIPE blocked
//!   in that thread only, while this thread reads; both end at the deadline, and the thread closes
//!   the pipe then, also when a process outside the group still holds its other end. A run cut short
//!   waits for that before the TERM, as Perl closes its end before the TERM: nothing is written to
//!   the pipe once the run has answered. The thread is made before the child is started and waits for
//!   the pipe: when there can be none, which Perl does not need, no child is started and the answer
//!   is a failed fork's, -1 with started false. An empty stdin is closed at once, with no thread. A
//!   pipe that cannot be made non-blocking is closed unwritten, and the run counts as cut short.
//! - Differences left (to accept or refuse; none is reached by today's callers
//!   unless said):
//!   - std reports an exec-time ENOMEM or EAGAIN as it reports a fork failure, so that is -1
//!     here where Perl's child exits 127.
//!   - The child's environment when `env` is given (every git, ps and queue_cmd call): std
//!     sorts it by name, where Perl keeps the inherited order and adds new names in hash
//!     order; and std drops an inherited entry with no `=`, which Perl's child keeps.
//!   - Duplicate names in this process's environment: Perl's start-up keeps one entry, the
//!     first value (getenv's), for every child; here a child gets the last value when `env`
//!     is given and both entries when it is not. A fix (env_clear, then this process's
//!     environment re-added first-wins) could use `seams::whole_env_for_child` (the
//!     whole-environment read, which only Windows' own start uses so far): an open call.
//!   - Command mode with SIGPIPE ignored by this process's parent: Perl's children inherit
//!     the IGNORE, here they get the default (exit::install resets it before this file runs;
//!     the skeleton's).
//!   - A musl host (Alpine): Perl there uses musl's execvp (127 for a file with no `#!` line;
//!     with PATH unset it searches /usr/local/bin too), while this file always follows
//!     glibc's (above). Which side to follow there is open.
//! - stdout: Perl's select/sysread loop with `left = timeout - elapsed` (left <= 0: timed out,
//!   so timeout_ms 0 always times out), 65536-byte reads, a chunk kept whole while what is
//!   kept is under `max_out` (so `out` can pass the cap by up to one read), read on to EOF.
//!   Here the same loop with poll(2) on the pipe.
//! - After the output's end: the wait for stdin to be written and for the child's end, looked for
//!   every 2 ms, within the same `timeout_ms` (a child that closes stdout and runs on is stopped at
//!   the deadline). In time: exit = 128 + N for a death by signal N, else the code; started is
//!   false for 127.
//! - On a timeout, wherever it falls: TERM to the group and to the child, up to 300 ms in 20 ms
//!   steps until the child and its whole group are gone, then KILL to the group (and to the child
//!   when it still runs) and a blocking wait; exit -1, timed_out, started true, the output so far.
//! - Every wait is measured on the monotonic clock, so Perl's guards for a clock that is set back or
//!   counts whole seconds (util::poll, util::elapsed_ms) have no twin here.
//!
//! Windows (built, not run; W-PROC-4): the child is started suspended and in a
//! console process group of its own (CREATE_NEW_PROCESS_GROUP, as setpgrp), put in
//! a Job Object with kill-on-close, then resumed (its threads through Toolhelp, as std keeps
//! the main thread's handle); a thread reads stdout; a timeout terminates the job; TERM-like exits
//! come through a `Cleanup::Call` that terminates the job; after a normal end the
//! kill-on-close limit is cleared before the handle closes, so a leftover grandchild lives on
//! as on unix. A child that cannot be put in its job (none can be made, or this process runs in a
//! job that allows no other inside it) or cannot be resumed is terminated and waited for, still
//! suspended, so nothing of it has run: without the job a timeout would miss what the child
//! starts. The answer is -1 with started false, Perl's for a fork that failed: the system refused
//! the process, where 127 says that the program cannot be started (queue-add gives `error` for
//! both, git's callers and smoke count both as failed). The stdin writer's thread blocks in its
//! write there: it ends when the job's end closes the pipe's other end; one that a process outside
//! the job holds keeps the thread until that process or the helper ends (accepted: std's pipe end
//! has no write with a time limit), so a timeout does not wait for the writer there. `which` splits PATH on `;` and tries PATHEXT for a name with no extension
//! (a proposal for a Windows run).
//!
//! W-PROC-4's read-as-given clause on Windows (the file checked is the file started; std's
//! Command, as recalled, starts `<program>.exe` instead when one is there, for a program named
//! with a folder whose name does not end in `.exe`):
//! - A batch file named with a folder (`/` or `\`; its full path ending in `.bat` or `.cmd`, as
//!   std reads it) starts as std starts one, but by its own name: the program is
//!   GetSystemDirectoryW's `cmd.exe` and its command line a port of std's batch line
//!   (`bat_command_tail`: `/e:ON /v:OFF /d /c ""<script>" <args>"`, std's quoting; a `%` in the
//!   script's path protected as std protects one in an argument, so cmd.exe expands no variable
//!   there and starts the file that was checked), so no `<script>.exe` is looked for. An argument that quoting refuses (a CR, LF or NUL), or a
//!   script name holding `"` or ending in `\`, fails the start (127, nothing started), as std's
//!   own batch start does, with no quoting of this file's own. A bare name (`x.cmd`) is std's
//!   PATH search, as before.
//! - Any other program named with a folder whose name does not end in `.exe` (a `.com`, or a
//!   name with no extension; `std_appends_exe`) starts by its own name, whatever lies beside it
//!   (the own start): `sys::spawn_own` calls CreateProcessW with the program as
//!   lpApplicationName (no `.exe` added, no search), std's command line for it
//!   (`std_command_line`, so the child reads the argv std's start would give it), and the
//!   environment block std builds for a child with `env` entries (`env_block`: this process's
//!   whole environment through `seams::whole_env_for_child`, the only reader of it, with `env`
//!   applied, names compared and sorted without regard to letter case). It starts suspended
//!   and in a group of its own, its stdin a pipe (or the null device), stdout a pipe and stderr
//!   the null device, those three handles alone inherited (PROC_THREAD_ATTRIBUTE_HANDLE_LIST).
//!   Its pipes are std::io::pipe's (CreatePipe: synchronous handles), and the parent keeps its
//!   ends as `PipeReader` and `PipeWriter` (`sys::Stdout::Own`, `sys::Stdin::Own`: plain
//!   ReadFile and WriteFile). They are never turned into ChildStdout or ChildStdin: std reads
//!   and writes those with ReadFileEx and WriteFileEx and an alertable wait, and its
//!   `From<OwnedHandle>` for them asks for an asynchronous (overlapped) handle, as the parent
//!   ends of std's own children's pipes are. `Kid::Own` holds the child, so the job, the
//!   timeout and the wait are the same as for std's children, and `sys::read_out` and
//!   `sys::write_stdin` take either kind of pipe end. This start runs for every such program,
//!   not only when `<program>.exe` is there, so there is one start and no check-then-start race
//!   with std's own `.exe` check. So w_proc_4's `win-com-exe-beside` runs the `.com` (it was
//!   refused, 127, before this start existed). One start at a time (`STARTS`, both start paths):
//!   the inheritable copies of the three handles exist from DuplicateHandle until
//!   CreateProcessW returns, and std starts its children with bInheritHandles and no handle
//!   list, so a std start on another thread in that time would inherit them. Every child the
//!   helper starts goes through `start` (a later start site, skills::util::run or
//!   watch::export's _run_capture, calls `run`). Not run on Windows yet: the kit's native-test
//!   step (vectors-check over w_proc_4, and `run-own-start-args`, which compares the argv and
//!   environment a `.com` copy of the helper reads under this start with those an `.exe` copy
//!   reads under std's) is its first run there.
//!
//! `__test proc_run`'s `"start": "std"` hands the program to std's Command as it is (no batch
//! route, no own start), so tools/native-test-check's run-batch-args and run-own-start-args
//! lines compare this file's starts with std's on Windows.
//!
//! W-PROC-4's executable clause (a configured program, queue_cmd): `exec_rule`, pure over
//! `OsKind`, and `__test w_proc_4` (tests/vectors/w_proc_4.jsonl), which makes each line's
//! files for real and, under the host's rules, starts the program the clause picks through
//! `run` and reports the file that ran.
//!
//! W-PROC-4's cwd rule (Windows; platform.json W-PROC-4's
//! rule): every util::run child, queue_cmd's and git's alike, starts with
//! `NoDefaultCurrentDirectoryInExePath=1` in its environment (`exe_path_rule`). cmd.exe, which
//! runs a `.cmd` or `.bat` queue_cmd, otherwise looks for each bare command name of the batch
//! file in its current folder before PATH, and that folder is the hook's (the project), so a
//! repository could plant a `powershell.cmd` or `bash.bat` beside a user's wrapper; with the
//! variable set it searches PATH only (NeedCurrentDirectoryForExePathW, [I] from Microsoft's
//! documentation; checked first on the PC by tools/native-test-check's `run-cwd-exe`). The
//! value is always 1: a caller's entry for the name (any letter case, as Windows compares
//! names) is replaced, as PF-1 does for git. The child's cwd stays the caller's (`cwd`, else
//! this process's), as util::run's: queue_cmd and git need the project folder. The spec's
//! rule covers every child the helper starts, so skills::util::run's port (from R1) starts
//! its children here or applies `exe_path_rule` too. Unix is untouched (execvp and the shells
//! look in the current folder only where PATH names it). Since every Windows child now has an
//! `env` entry, std builds its environment block for each one (the inherited block plus the
//! entries, sorted case-insensitively, the hidden `=C:` entries kept [I]), where it passed
//! the parent's block as it was to a child with no `env`. std's own search for argv[0] does
//! not look in the current folder either (the child's PATH, the program's folder, the system
//! folders, then this process's PATH [I]).
//!
//! `__test proc_run` (native/tests/proc_run.rs runs it against Perl's util::run), one line:
//!   in:  {"argv": [byte value, ...], "timeout_ms"?: n, "stdin"?: byte value,
//!         "env"?: {"NAME": byte value or null, ...}, "cwd"?: byte value, "max_out"?: n,
//!         "sigpipe"?: "ignore", "start"?: "std"}
//!   out: {"exit": n, "out": text, "timed_out": bool, "started": bool}   (`ms` left out)
//!   `"sigpipe": "ignore"` runs it with this process's SIGPIPE ignored, as in hook mode
//!   (`__test` is command mode: SIGPIPE at its default), and puts the default back after.
//!   `"start": "std"` (a test knob): argv[0] goes to std's Command as it is, without this
//!   file's Windows batch route and own start (`sys::spawn_own`) (no effect on unix).
//!   in:  {"which": name}   out: {"which": text or null} (the PATH of the `store` process)
//! Byte values and texts as tests/vectors/README.md "Values" (testkit `Ctx::bytes`, `Tv::text`).
//! An unknown key in `in` is an error line.

use crate::testkit::{Builtin, Ctx, Tv};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// util::run's options.
#[derive(Clone, Debug)]
pub struct Opts {
    /// Default 5000.
    pub timeout_ms: u64,
    /// Bytes for the child's stdin; None: the null device.
    pub stdin: Option<Vec<u8>>,
    /// Set (Some) or unset (None) in the child's environment.
    pub env: Vec<(OsString, Option<OsString>)>,
    pub cwd: Option<PathBuf>,
    /// The stdout cap in bytes; default 4 MiB.
    pub max_out: usize,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            timeout_ms: 5000,
            stdin: None,
            env: Vec::new(),
            cwd: None,
            max_out: 4 * 1024 * 1024,
        }
    }
}

/// util::run's answer `{exit, out, timed_out, ms, started}` (util.pm `run`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The child's exit code, 128 + N for a child killed by signal N. -1 when the pipe or the
    /// child cannot be made (Perl's pipe or fork failing: started false; here a spawn error
    /// EMFILE, ENFILE, EAGAIN or ENOMEM, which std also gives for an exec-time ENOMEM or EAGAIN
    /// where Perl's child exits 127), when there can be no thread to write its stdin (started
    /// false) and on a timeout (started true). A program that cannot
    /// be started is 127 with started false (Perl's child `_exit(127)` after a failed exec),
    /// a `cwd` it cannot enter 126 with started true (`_exit(126)`): std's spawn() answers
    /// both with an Err, which `start_failure` maps to those codes. Perl's other 126, a dup2
    /// of stdout or stdin failing in the child, is 127 here (or -1 for EMFILE).
    pub exit: i32,
    pub out: Vec<u8>,
    pub timed_out: bool,
    pub ms: u64,
    /// false for exit -1 before the child (pipe, fork) and for exit 127 (Perl: `$exit == 127`,
    /// so a program that itself exits 127 counts as not started too).
    pub started: bool,
}

/// `env` entries that give a child the environment it has under the Perl helper: without what
/// src/launcher.tmpl unsets before it runs perl (store_perl), as a child can be a script that runs
/// a perl; with the PERL_BADLANG=0 it sets there; and without STORE_PLUGIN_ROOT,
/// STORE_LAUNCHER_PARENT and STORE_HOOK_LIMIT, which it sets for this helper alone (store_native, store_supervise; no
/// child needs them: a launcher that one starts finds its own).
/// For every child but queue_cmd's, which keeps the whole environment (tests/contract/env.json).
pub fn perl_route_env() -> Vec<(OsString, Option<OsString>)> {
    [
        ("PERL5OPT", None),
        ("PERL5LIB", None),
        ("PERLLIB", None),
        ("PERL5DB", None),
        ("PERL_UNICODE", None),
        ("PERLIO", None),
        ("PERL_BADLANG", Some("0")),
        ("STORE_PLUGIN_ROOT", None),
        ("STORE_LAUNCHER_PARENT", None),
        ("STORE_HOOK_LIMIT", None),
    ]
    .map(|(k, v)| (k.into(), v.map(OsString::from)))
    .into()
}

/// Perl's sysread size in util::run.
const READ_CHUNK: usize = 65536;
/// After a timeout's TERM: how long the child's whole group gets, polled every `REAP_STEP_MS`,
/// before KILL.
const REAP_WAIT_MS: u64 = 300;
const REAP_STEP_MS: u64 = 20;
/// How often the child's end is looked for once its output has ended.
const END_STEP_MS: u64 = 2;
/// The longest one wait of the stdin writer: one that begins late (the thread got no processor after
/// it had looked at the clock) goes past the deadline by no more, and the TERM waits for it.
#[cfg(unix)]
const FEED_STEP_MS: i128 = 50;

/// util::run: runs `argv` with no shell. argv[0] without a `/` is searched on PATH (Perl's
/// `exec { $argv->[0] } @$argv` is execvp; the PATH is the child's, after `env`); with a `/`
/// it is run as given.
pub fn run(argv: &[OsString], o: &Opts) -> Outcome {
    run_as(argv, o, false)
}

/// `run`; `std_start` (`__test proc_run`'s `"start": "std"`) hands argv[0] to std's Command
/// as it is on Windows (module text).
fn run_as(argv: &[OsString], o: &Opts, std_start: bool) -> Outcome {
    let t0 = Instant::now();
    let ms = |t0: Instant| t0.elapsed().as_millis() as u64;
    let late = || t0.elapsed() >= Duration::from_millis(o.timeout_ms);
    // Perl's fork writes what waits for stdout first; before the spawn guard, which an exit needs
    crate::exit::flush_out();
    let Some(prog) = argv.first() else {
        // Perl forks, `exec { undef } ()` fails, the child exits 127.
        return Outcome {
            exit: 127,
            out: Vec::new(),
            timed_out: false,
            ms: ms(t0),
            started: false,
        };
    };
    // Perl's exec, %ENV and chdir take C strings: `cwd`, env names and values end at their
    // first NUL (arguments below). PF-1: a git child gets GIT_OPTIONAL_LOCKS=0.
    // W-PROC-4's cwd rule: on Windows no child's command search starts in the current folder.
    let o = &exe_path_rule(git_optional_locks(prog, c_strings(o)), cfg!(windows));
    let failed = |e: std::io::Error| {
        let (exit, started) = start_failure(&e, o.cwd.as_deref());
        Outcome {
            exit,
            out: Vec::new(),
            timed_out: false,
            ms: ms(t0),
            started,
        }
    };
    let not_started = || Outcome {
        exit: -1,
        out: Vec::new(),
        timed_out: false,
        ms: ms(t0),
        started: false,
    };
    // before the child, as Perl's pipes: with nobody to write its stdin none is started. Every
    // return from here on drops `writer`, which ends a thread that still waits for its pipe.
    let writer = match &o.stdin {
        Some(data) if !data.is_empty() => match stdin_writer(data.clone(), t0, o.timeout_ms) {
            None => return not_started(),
            writer => writer,
        },
        _ => None,
    };
    // perl.c at the interpreter's start: a SIGCHLD ignored is forced back to its default.
    sys::sigchld_default();
    // Perl's exec takes C strings: each argument ends at its first NUL.
    let args: Vec<OsString> = argv[1..].iter().map(|a| sys::c_cut(a)).collect();
    // exit.rs's spawn guard, from before the start until the group's clean-up is registered (or
    // the child is ended): an exit (a signal or console event handled on another thread) waits
    // for it, so the child it may have started is stopped; once an exit has begun, this thread
    // parks here and starts nothing.
    let guard = crate::exit::spawn_guard();
    let mut child = match begin(prog, &args, o, std_start, &late) {
        Ok(ch) => ch,
        // the search ended for the deadline, or failed after it: Perl's parent has given up by then
        Err(_) if late() => {
            return Outcome {
                exit: -1,
                out: Vec::new(),
                timed_out: true,
                ms: ms(t0),
                started: true,
            };
        }
        Err(e) => return failed(e),
    };
    let Some(group) = sys::Group::start(&child) else {
        // Windows: no job for the suspended child, or it could not be resumed: it never ran, as
        // with a fork that failed.
        child.kill();
        let _ = child.wait();
        return not_started();
    };
    // util::run's `local $SIG{TERM, HUP, INT} = $reap`, set after the fork. The clean-up goes
    // first: a signal before the catch then takes the default rule, which still runs it.
    let token = crate::exit::register(group.cleanup());
    drop(guard);
    let catch = crate::exit::child_wait();

    // a program whose start took all the time gets nothing to act on (module text): its stdin is
    // closed here, as an empty one is
    let written = match (writer, child.take_stdin()) {
        (Some((pipe, written)), Some(w)) if !late() => {
            #[cfg(test)]
            GIVEN.set(true);
            let _ = pipe.send(w);
            Some(written)
        }
        _ => None,
    };
    let (out, cut) = match child.take_stdout() {
        Some(r) => sys::read_out(r, t0, o.timeout_ms, o.max_out),
        None => (Vec::new(), false),
    };
    // one limit for all of it: the output's end, stdin written (or read by nobody any more), and
    // the child's own end
    let left = || Duration::from_millis(o.timeout_ms).saturating_sub(t0.elapsed());
    let cut = cut
        || written
            .as_ref()
            .is_some_and(|w| w.recv_timeout(left()) != Ok(true));
    if cut && let Some(w) = &written {
        // Perl's `close $in_w`, before the TERM
        sys::await_closed(w);
    }
    let ended = if cut {
        None
    } else {
        end_in_time(
            o.timeout_ms,
            || t0.elapsed(),
            std::thread::sleep,
            || child.ended(),
        )
    };
    let timed_out = ended.is_none();
    let exit = ended.unwrap_or_else(|| {
        let begun = Instant::now();
        stop(&group, &mut child, || begun.elapsed(), std::thread::sleep);
        -1
    });
    // Windows: a console event that ended the child first is this process's too; let its
    // handler read the catch before it goes (plat::console_wait_more; a no-op on unix).
    crate::plat::await_console_event(exit);
    if crate::exit::unregister(token).is_none() {
        // An exit took the clean-up after the child ended and may be running it now: keep the
        // group (Windows: the job and process handles it uses) and wait for that exit to end
        // the process. On unix its TERM can then reach the reaped child's group id, as Perl's
        // `$reap` can between `waitpid` and the end of util::run's `local $SIG`.
        crate::exit::park_until_exit();
    }
    drop(catch);
    group.finish();
    Outcome {
        exit,
        out,
        timed_out,
        ms: ms(t0),
        started: timed_out || exit != 127,
    }
}

/// What a unit test makes of the stdin writer's thread, for the runs of the test's own thread.
#[cfg(test)]
#[derive(Clone, Copy)]
enum Writer {
    /// There can be no thread; the system takes this long to say so.
    None(Duration),
    /// It gets no processor for this long.
    Late(Duration),
}

#[cfg(test)]
thread_local! {
    static WRITER: std::cell::Cell<Option<Writer>> = const { std::cell::Cell::new(None) };
    /// A run of this thread has given its writer the pipe.
    static GIVEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A thread that waits for the child's stdin pipe, then writes all of `data` to it (`sys::feed`), and
/// where it says how that ended, once the pipe is closed. It ends when the first of the two is
/// dropped before it has the pipe. None when the system has no thread to give.
fn stdin_writer(
    data: Vec<u8>,
    t0: Instant,
    timeout_ms: u64,
) -> Option<(mpsc::Sender<sys::Stdin>, mpsc::Receiver<bool>)> {
    let (give, pipe) = mpsc::channel();
    let (done, written) = mpsc::channel();
    #[cfg(test)]
    let how = WRITER.get();
    #[cfg(test)]
    if let Some(Writer::None(d)) = how {
        std::thread::sleep(d);
        return None;
    }
    let write = move || {
        #[cfg(test)]
        if let Some(Writer::Late(d)) = how {
            std::thread::sleep(d);
        }
        if let Ok(w) = pipe.recv() {
            let _ = done.send(sys::feed(w, &data, || left_ms(t0, timeout_ms)));
        }
    };
    let thread = std::thread::Builder::new().name("run-stdin".into());
    thread.spawn(write).ok()?;
    Some((give, written))
}

/// What is left of the time limit, a part of a millisecond counted as one.
fn left_ms(t0: Instant, timeout_ms: u64) -> i128 {
    i128::from(timeout_ms) - t0.elapsed().as_millis() as i128
}

/// The child's end, looked for until the run's `elapsed` time comes to `timeout_ms` (not rounded: a
/// part of a millisecond left is time left), and once more then: a child that ended in the wait's
/// last sleep ended in time.
fn end_in_time<T>(
    timeout_ms: u64,
    elapsed: impl Fn() -> Duration,
    sleep: impl Fn(Duration),
    mut ended: impl FnMut() -> Option<T>,
) -> Option<T> {
    crate::timefmt::poll_on(timeout_ms, END_STEP_MS, elapsed, sleep, &mut ended).or_else(ended)
}

/// A timed-out child's end: TERM to its group, then KILL to the group unless all of it is found
/// ended within `REAP_WAIT_MS`: a process the child started may ignore TERM, also when the child
/// itself has ended. Once that time is over nobody is looked for again, on purpose: a child that
/// ended in the last sleep says nothing of the rest, and only the KILL ends that.
fn stop(
    group: &sys::Group,
    child: &mut Kid,
    elapsed: impl Fn() -> Duration,
    sleep: impl Fn(Duration),
) {
    group.term(child);
    let mut ended = false;
    let gone = crate::timefmt::poll_on(REAP_WAIT_MS, REAP_STEP_MS, elapsed, sleep, || {
        ended = ended || child.ended().is_some();
        (ended && !group.any_left()).then_some(())
    });
    if gone.is_none() {
        group.kill(child, ended);
        if !ended {
            let _ = child.wait();
        }
    }
}

/// PF-1 (tests/contract/cli.json port_fixes): every git child the native helper runs
/// gets GIT_OPTIONAL_LOCKS=0, whatever subcommand runs it, so no helper call takes
/// .git/index.lock or rewrites a stale index in the user's repository. A git child is one whose
/// argv[0] has the file name `git` (`git.exe` too on Windows, in any letter case), found on
/// PATH or given as a path. This is the single native runner, so lib/git.pm's runner and
/// skills::util::run's git calls (gitfacts, evidence) are covered alike. The value is always 0:
/// this process's own value does not win (Perl's lib/git.pm runner sets it over the inherited
/// one too), and neither does a caller's `env` entry for the name. A caller may pass `0`, as
/// lib/git.pm's runner does; any other entry (another value, or None to unset it) would weaken
/// PF-1, so it is a programming error (a debug assertion; a release build still sends 0).
fn git_optional_locks(prog: &std::ffi::OsStr, mut o: Opts) -> Opts {
    const NAME: &str = "GIT_OPTIONAL_LOCKS";
    if is_git(prog) {
        debug_assert!(
            o.env
                .iter()
                .all(|(k, v)| k != NAME || v.as_deref() == Some(std::ffi::OsStr::new("0"))),
            "PF-1: a git child's {NAME} is always 0"
        );
        o.env.retain(|(k, _)| k != NAME);
        o.env.push((NAME.into(), Some("0".into())));
    }
    o
}

/// The name of W-PROC-4's cwd rule's variable (module text).
const NO_CWD_EXE: &str = "NoDefaultCurrentDirectoryInExePath";

/// W-PROC-4's cwd rule (module text): under Windows rules (`windows`; `cfg!(windows)` in
/// `run`, a parameter so the unit test runs on any OS) the child's environment gets
/// `NoDefaultCurrentDirectoryInExePath=1`, replacing any entry of the caller's for that name
/// in any letter case; under unix rules `o` as it is.
fn exe_path_rule(mut o: Opts, windows: bool) -> Opts {
    if windows {
        o.env.retain(|(k, _)| {
            !k.as_encoded_bytes()
                .eq_ignore_ascii_case(NO_CWD_EXE.as_bytes())
        });
        o.env.push((NO_CWD_EXE.into(), Some("1".into())));
    }
    o
}

/// argv[0]'s file name is git's (`git`; on Windows also `git.exe`, any letter case).
fn is_git(prog: &std::ffi::OsStr) -> bool {
    let Some(name) = Path::new(prog).file_name() else {
        return false;
    };
    let name = name.as_encoded_bytes();
    if cfg!(windows) {
        name.eq_ignore_ascii_case(b"git") || name.eq_ignore_ascii_case(b"git.exe")
    } else {
        name == b"git"
    }
}

/// `o` as Perl's C-string calls see it: `cwd` (chdir), each env name and value (%ENV's
/// setenv and unsetenv) cut at the first NUL.
fn c_strings(o: &Opts) -> Opts {
    Opts {
        env: o
            .env
            .iter()
            .map(|(k, v)| (sys::c_cut(k), v.as_deref().map(sys::c_cut)))
            .collect(),
        cwd: o
            .cwd
            .as_deref()
            .map(|d| PathBuf::from(sys::c_cut(d.as_os_str()))),
        ..o.clone()
    }
}

/// A started child: std's `Child`, or on Windows one CreateProcessW started by its own name
/// (`sys::OwnChild`, the module text's own start). run_as handles both alike; their pipe
/// ends differ (std's overlapped ones, the own start's synchronous ones), so `take_stdin` and
/// `take_stdout` answer `sys::Stdin` and `sys::Stdout`, which hold either.
enum Kid {
    Std(std::process::Child),
    #[cfg(windows)]
    Own(sys::OwnChild),
}

impl Kid {
    fn id(&self) -> u32 {
        match self {
            Kid::Std(c) => c.id(),
            #[cfg(windows)]
            Kid::Own(c) => c.pid,
        }
    }

    /// Ends the child (std's kill; errors ignored, as for a child already gone).
    fn kill(&mut self) {
        match self {
            Kid::Std(c) => {
                let _ = c.kill();
            }
            #[cfg(windows)]
            Kid::Own(c) => c.kill(),
        }
    }

    fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        match self {
            Kid::Std(c) => c.try_wait(),
            #[cfg(windows)]
            Kid::Own(c) => c.wait_ms(0),
        }
    }

    /// The child's exit code once it has ended (`status_code`; -1 when its status is lost), else
    /// None.
    fn ended(&mut self) -> Option<i32> {
        match self.try_wait() {
            Ok(st) => st.map(status_code),
            Err(_) => Some(-1),
        }
    }

    fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        match self {
            Kid::Std(c) => c.wait(),
            #[cfg(windows)]
            Kid::Own(c) => c.wait(),
        }
    }

    /// The parent's end of the child's stdin pipe: std's ChildStdin, or the own start's
    /// `PipeWriter` (`sys::Stdin::Own`; module text).
    fn take_stdin(&mut self) -> Option<sys::Stdin> {
        match self {
            Kid::Std(c) => c.stdin.take().map(sys::std_stdin),
            #[cfg(windows)]
            Kid::Own(c) => c.stdin.take().map(sys::Stdin::Own),
        }
    }

    /// The parent's end of the child's stdout pipe: std's ChildStdout, or the own start's
    /// `PipeReader` (`sys::Stdout::Own`; module text).
    fn take_stdout(&mut self) -> Option<sys::Stdout> {
        match self {
            Kid::Std(c) => c.stdout.take().map(sys::std_stdout),
            #[cfg(windows)]
            Kid::Own(c) => c.stdout.take().map(sys::Stdout::Own),
        }
    }
}

/// Windows: one child start at a time (module text). `spawn_own`'s inheritable copies of the
/// child's three handles live from DuplicateHandle until CreateProcessW returns; std's Command
/// starts a child with bInheritHandles and no handle list, so a std start on another thread in
/// that time would inherit them (an inherited stdout write end, and the own start's reader
/// never sees EOF). std's own lock (CREATE_PROCESS_LOCK) is private, so both start paths take
/// this one. Every production child starts through `start` (util::run's port; a later start
/// site, skills::util::run or watch::export's _run_capture, goes through `run` too). Unix
/// takes no lock: std's pipes there are close-on-exec from the start.
#[cfg(windows)]
static STARTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Starts `prog` (argv[0] `arg0`) with `args` as `command` sets it up. Windows: a program named
/// with a folder that does not end in `.exe` and is no batch file starts by its own name
/// (`sys::names_itself`, `sys::spawn_own`: CreateProcessW with lpApplicationName), unless
/// `std_start`; everything else through std's Command; either under `STARTS`.
fn start(
    prog: &std::ffi::OsStr,
    arg0: &std::ffi::OsStr,
    args: &[OsString],
    o: &Opts,
    std_start: bool,
) -> std::io::Result<Kid> {
    #[cfg(windows)]
    let _one = STARTS.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(windows)]
    if !std_start && sys::names_itself(prog) {
        return sys::spawn_own(prog, args, o).map(Kid::Own);
    }
    command(prog, arg0, args, o, std_start)
        .and_then(|mut c| c.spawn())
        .map(Kid::Std)
}

/// The child started by execvp's rules (glibc, macOS): a file the kernel cannot run (no `#!` line)
/// is run by /bin/sh, and a name with no `/` is searched on the child's PATH. musl's exec family
/// has not the first and ends the second at errors glibc passes over, so the static Linux build
/// walks the PATH itself, as Perl on a glibc system does. Elsewhere the system searches, and the
/// walk is there only for a file it could not run. `late`: the deadline has passed; nothing more is
/// started then, and the error is no answer.
fn begin(
    prog: &std::ffi::OsStr,
    args: &[OsString],
    o: &Opts,
    std_start: bool,
    late: &dyn Fn() -> bool,
) -> std::io::Result<Kid> {
    let by_sh = |file: OsString| {
        let mut rest = vec![file];
        rest.extend_from_slice(args);
        let sh = std::ffi::OsStr::new("/bin/sh");
        start(sh, sh, &rest, o, std_start)
    };
    let files = sys::on_path(prog, o);
    if !cfg!(target_os = "linux") || files.is_none() {
        match start(prog, prog, args, o, std_start) {
            Err(e) if sys::no_format(&e) && !late() => {}
            r => return r,
        }
    }
    match files {
        Some(files) => walk(files, |f| start(f, prog, args, o, std_start), by_sh, late),
        None => by_sh(prog.to_os_string()),
    }
}

/// execvp's search, once over `files` (`sys::on_path`): the first that starts, the first the kernel
/// cannot run given to `by_sh`, or the first error that ends the search: any one once it is `late`.
fn walk<T>(
    files: Vec<(OsString, OsString)>,
    mut start: impl FnMut(&std::ffi::OsStr) -> std::io::Result<T>,
    by_sh: impl FnOnce(OsString) -> std::io::Result<T>,
    late: &dyn Fn() -> bool,
) -> std::io::Result<T> {
    let mut last = std::io::Error::from(std::io::ErrorKind::NotFound);
    for (file, written) in files {
        match start(&file) {
            Err(e) if late() => return Err(e),
            Err(e) if sys::no_format(&e) => return by_sh(written),
            Err(e) if sys::search_goes_on(&e) => last = e,
            r => return r,
        }
    }
    Err(last)
}

/// The child as util::run's fork sets it up: stdout to a pipe, stderr to the null device,
/// stdin a pipe or the null device, `env`, `cwd` (both already cut by `c_strings`), its own
/// group (or job), argv[0] `arg0` when `prog` is the path it was found at. Windows: a batch
/// file named with a folder starts through cmd.exe by its own name (`sys::new_command`, module
/// text), an Err when its arguments cannot be quoted.
fn command(
    prog: &std::ffi::OsStr,
    arg0: &std::ffi::OsStr,
    args: &[OsString],
    o: &Opts,
    std_start: bool,
) -> std::io::Result<Command> {
    let mut c = sys::new_command(prog, args, std_start)?;
    c.stdout(Stdio::piped()).stderr(Stdio::null());
    c.stdin(if o.stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    for (k, v) in &o.env {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    if let Some(d) = &o.cwd {
        c.current_dir(d);
    }
    sys::prepare(&mut c, prog, arg0);
    Ok(c)
}

/// Perl's `($st & 127) ? 128 + ($st & 127) : ($st >> 8)`.
fn status_code(st: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = st.signal() {
            return 128 + sig;
        }
    }
    st.code().unwrap_or(-1)
}

/// A failed spawn as util::run's child would have ended: (exit, started).
fn start_failure(e: &std::io::Error, cwd: Option<&Path>) -> (i32, bool) {
    if e.raw_os_error().is_some_and(sys::is_resource_error) {
        return (-1, false);
    }
    if let Some(d) = cwd
        && !sys::can_enter(d)
    {
        return (126, true);
    }
    (127, false)
}

/// util::which: the first executable `name` on PATH.
pub fn which(name: &str) -> Option<PathBuf> {
    sys::which(name, crate::seams::env("PATH"))
}

/// Perl's `-x $path` (a folder may pass); Windows asks only that it is there.
pub fn executable(p: &Path) -> bool {
    p.exists() && sys::may_exec(p)
}

#[cfg(unix)]
mod sys {
    use std::ffi::{OsStr, OsString};
    use std::io::{Read, Write};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::io::AsRawFd;
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{ChildStdin, ChildStdout, Command};
    use std::sync::mpsc;
    use std::time::Instant;

    /// The parent's end of a child's stdin (unix: every child is std's).
    pub type Stdin = ChildStdin;
    /// The parent's end of a child's stdout (unix: every child is std's).
    pub type Stdout = ChildStdout;

    /// std's stdin end as `Stdin` (the same type on unix).
    pub fn std_stdin(w: ChildStdin) -> Stdin {
        w
    }

    /// std's stdout end as `Stdout` (the same type on unix).
    pub fn std_stdout(r: ChildStdout) -> Stdout {
        r
    }

    /// `prog` with `args` (unix has no batch route).
    pub fn new_command(
        prog: &OsStr,
        args: &[OsString],
        _std_start: bool,
    ) -> std::io::Result<Command> {
        let mut c = Command::new(prog);
        c.args(args);
        Ok(c)
    }

    pub fn prepare(c: &mut Command, prog: &OsStr, arg0: &OsStr) {
        c.process_group(0);
        if prog != arg0 {
            c.arg0(arg0);
        }
        if sigpipe_ignored() {
            // SAFETY: the closure runs in the child between fork and exec, after std set
            // SIGPIPE back to its default, and calls only signal(2) (async-signal-safe).
            unsafe {
                c.pre_exec(|| {
                    libc::signal(libc::SIGPIPE, libc::SIG_IGN);
                    Ok(())
                });
            }
        }
    }

    fn ignored(sig: libc::c_int) -> bool {
        // SAFETY: sigaction is plain data; a null new action only reads the old one.
        unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            libc::sigaction(sig, std::ptr::null(), &mut old) == 0
                && old.sa_sigaction == libc::SIG_IGN
        }
    }

    /// This process ignores SIGPIPE now (hook mode; `__test proc_run`'s `"sigpipe"`).
    pub fn sigpipe_ignored() -> bool {
        ignored(libc::SIGPIPE)
    }

    /// `__test proc_run`'s `"sigpipe": "ignore"`: SIGPIPE ignored (true) or back at its
    /// default, command mode's (false).
    pub fn set_sigpipe_ignored(on: bool) {
        // SAFETY: sets the disposition of one signal.
        unsafe {
            libc::signal(
                libc::SIGPIPE,
                if on { libc::SIG_IGN } else { libc::SIG_DFL },
            );
        }
    }

    /// perl.c: "Can't ignore signal CHLD, forcing to default". With SIGCHLD ignored the
    /// kernel reaps an ended child itself, so waitpid finds no status (std: exit -1, and a
    /// panic on its fork path when the exec fails).
    pub fn sigchld_default() {
        if ignored(libc::SIGCHLD) {
            // SAFETY: sets the disposition of one signal.
            unsafe {
                libc::signal(libc::SIGCHLD, libc::SIG_DFL);
            }
        }
    }

    /// A C string's view of an argument, env name or value, or `cwd`: the bytes before the
    /// first NUL.
    pub fn c_cut(s: &OsStr) -> OsString {
        let b = s.as_bytes();
        match b.iter().position(|x| *x == 0) {
            Some(n) => OsStr::from_bytes(&b[..n]).to_os_string(),
            None => s.to_os_string(),
        }
    }

    /// The child's PATH: the last `env` entry for it (None: unset), else this process's.
    /// `o` is `c_strings`' copy, so a name or value with a NUL is already cut.
    fn child_path(o: &super::Opts) -> Option<OsString> {
        match o.env.iter().rev().find(|(k, _)| k == "PATH") {
            Some((_, v)) => v.clone(),
            None => crate::seams::env("PATH"),
        }
    }

    /// glibc's execvp search path when PATH is unset (Perl on Linux).
    const GLIBC_DEFAULT_PATH: &[u8] = b"/bin:/usr/bin";
    /// Linux's, the NUL counted.
    const PATH_MAX: usize = 4096;

    /// The child's own group: its pgid is its pid (`process_group(0)`).
    pub struct Group(i32);

    #[cfg(test)]
    thread_local! {
        /// How many times this thread has called `Group::kill`: a KILL to a group that is gone
        /// leaves no other trace.
        pub static KILLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    impl Group {
        /// Always Some on unix (the child already runs in its group).
        pub fn start(child: &super::Kid) -> Option<Group> {
            Some(Group(child.id() as i32))
        }

        pub fn cleanup(&self) -> crate::exit::Cleanup {
            crate::exit::Cleanup::KillGroup(self.0)
        }

        /// TERM to the group, then to the child (`kill 'TERM', -$pid; kill 'TERM', $pid`).
        pub fn term(&self, _child: &mut super::Kid) {
            crate::plat::term_group(self.0);
        }

        /// A process of the group that may be signalled is left (`kill(0, -$pid)`).
        pub fn any_left(&self) -> bool {
            // SAFETY: signal 0 only checks that the group has such a process.
            self.0 > 1 && unsafe { libc::kill(-(self.0 as libc::pid_t), 0) } == 0
        }

        /// KILL to the group, then to the child unless it has `ended` (its pid may be another's).
        pub fn kill(&self, _child: &mut super::Kid, ended: bool) {
            #[cfg(test)]
            KILLS.set(KILLS.get() + 1);
            if self.0 > 1 {
                // SAFETY: sends signals; a group or process that is gone gives ESRCH, ignored.
                unsafe {
                    libc::kill(-(self.0 as libc::pid_t), libc::SIGKILL);
                    if !ended {
                        libc::kill(self.0 as libc::pid_t, libc::SIGKILL);
                    }
                }
            }
        }

        pub fn finish(self) {}
    }

    pub fn is_resource_error(errno: i32) -> bool {
        matches!(
            errno,
            libc::EMFILE | libc::ENFILE | libc::EAGAIN | libc::ENOMEM
        )
    }

    /// The kernel cannot run the file: no `#!` line and no format it knows.
    pub fn no_format(e: &std::io::Error) -> bool {
        e.raw_os_error() == Some(libc::ENOEXEC)
    }

    /// execvp tries the PATH's next part after this error (glibc's list).
    pub fn search_goes_on(e: &std::io::Error) -> bool {
        matches!(
            e.raw_os_error(),
            Some(
                libc::ENOENT
                    | libc::EACCES
                    | libc::ENOTDIR
                    | libc::ESTALE
                    | libc::ENODEV
                    | libc::ETIMEDOUT
            )
        )
    }

    /// The files execvp tries for `prog`, in order: `d/prog` for each part `d` of the child's PATH
    /// (after `env`; glibc's "/bin:/usr/bin" when it is unset), `prog` alone for an empty part (the
    /// current folder); a part of PATH_MAX bytes or more is left out, as glibc does. Each as it is
    /// started (`./prog` for an empty part: std would search for a bare name) and as execvp hands it to
    /// /bin/sh. None for a name with a `/`, which is not searched.
    pub fn on_path(prog: &OsStr, o: &super::Opts) -> Option<Vec<(OsString, OsString)>> {
        if prog.as_bytes().contains(&b'/') {
            return None;
        }
        let path = child_path(o)
            .map(OsString::into_vec)
            .unwrap_or_else(|| GLIBC_DEFAULT_PATH.to_vec());
        let file = |d: &[u8]| {
            let name = prog.as_bytes();
            let at = |d: &[u8]| OsString::from_vec([d, b"/", name].concat());
            match d {
                b"" => (at(b"."), prog.to_os_string()),
                d => (at(d), at(d)),
            }
        };
        let parts = path.split(|b| *b == b':').filter(|d| d.len() < PATH_MAX);
        Some(parts.map(file).collect())
    }

    /// The kernel's own answer to "may this process run (a file) or search (a folder) `p`"
    /// with its effective ids (faccessat AT_EACCESS), so an ACL counts as it does for exec and
    /// chdir. False for a path with a NUL.
    fn kernel_x(p: &Path) -> bool {
        let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: a NUL-terminated path that lives across the call.
        unsafe { libc::faccessat(libc::AT_FDCWD, c.as_ptr(), libc::X_OK, libc::AT_EACCESS) == 0 }
    }

    /// The stdin writer's work, on its own thread: all of `data` to the pipe, `left` the milliseconds
    /// until the deadline. With no SIGPIPE (Perl: `local $SIG{PIPE} = 'IGNORE'` around its syswrite
    /// loop), so a child that ends or closes its stdin first gives EPIPE. Linux sends that SIGPIPE to
    /// the writing thread, where it is blocked and stays pending until the thread ends; macOS sends it
    /// to the process (probed: blocking it in the thread still ended the process with 141), so there
    /// the pipe is marked F_SETNOSIGPIPE first.
    /// The pipe's end is made non-blocking, as Perl's, and is closed when this returns: true when all
    /// is written or nobody reads it any more, false at the deadline or when it stays blocking.
    pub fn feed(mut w: impl Write + AsRawFd, mut data: &[u8], left: impl Fn() -> i128) -> bool {
        use std::io::ErrorKind::{Interrupted, WouldBlock};
        block_sigpipe();
        let fd = w.as_raw_fd();
        if !unblock(fd) {
            return false;
        }
        #[cfg(target_vendor = "apple")]
        // SAFETY: sets one flag on the pipe's write end, which `w` owns.
        unsafe {
            libc::fcntl(fd, libc::F_SETNOSIGPIPE, 1);
        }
        while !data.is_empty() {
            let ms = left();
            if ms <= 0 {
                return false;
            }
            match ready(fd, libc::POLLOUT, ms.min(super::FEED_STEP_MS)) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(_) => return true,
            }
            // the wait may have ended late
            if left() <= 0 {
                return false;
            }
            match w.write(data) {
                Ok(n) => data = &data[n..],
                Err(e) if matches!(e.kind(), Interrupted | WouldBlock) => {}
                Err(_) => return true,
            }
        }
        true
    }

    /// Waits until the stdin writer has closed the pipe: it never blocks in a write and looks
    /// at the deadline, which has passed, before each one.
    pub fn await_closed(written: &mpsc::Receiver<bool>) {
        // (an Err: it has answered already, or is gone, and the pipe with it)
        let _ = written.recv();
    }

    /// Makes writes to a pipe's end this process owns non-blocking; false when it stays as it is.
    fn unblock(fd: libc::c_int) -> bool {
        // SAFETY: reads and sets the flags of one descriptor (the child has the pipe's other end,
        // with flags of its own).
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) >= 0
        }
    }

    /// poll(2) for `events` on `fd`, for `left` ms at most: whether there is something to do. A signal
    /// ends the wait early.
    fn ready(fd: libc::c_int, events: i16, left: i128) -> std::io::Result<bool> {
        let mut p = libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        let wait = left.min(i32::MAX as i128) as libc::c_int;
        // SAFETY: one pollfd on the stack, for an fd the caller has open.
        let n = unsafe { libc::poll(&mut p, 1, wait) };
        if n >= 0 {
            return Ok(n > 0);
        }
        match std::io::Error::last_os_error() {
            e if e.kind() == std::io::ErrorKind::Interrupted => Ok(false),
            e => Err(e),
        }
    }

    fn block_sigpipe() {
        // SAFETY: sigset_t is plain data, filled by sigemptyset before use; pthread_sigmask
        // changes this thread's mask only.
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, libc::SIGPIPE);
            libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        }
    }

    /// util::run's select/sysread loop: (out, timed_out).
    pub fn read_out(
        mut r: ChildStdout,
        t0: Instant,
        timeout_ms: u64,
        max: usize,
    ) -> (Vec<u8>, bool) {
        let fd = r.as_raw_fd();
        let mut out = Vec::new();
        let mut buf = vec![0u8; super::READ_CHUNK];
        loop {
            let left = super::left_ms(t0, timeout_ms);
            if left <= 0 {
                return (out, true);
            }
            match ready(fd, libc::POLLIN, left) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(_) => return (out, false),
            }
            match r.read(&mut buf) {
                Ok(0) => return (out, false),
                Ok(k) => {
                    if out.len() < max {
                        out.extend_from_slice(&buf[..k]);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return (out, false),
            }
        }
    }

    /// Perl's `-x` (pp_ftrexec's cando with the effective ids): root needs one x bit or a
    /// folder; else the owner, group or other bits that apply.
    fn perl_x(m: &std::fs::Metadata) -> bool {
        let mode = m.mode();
        // SAFETY: plain id getters.
        let (euid, egid) = unsafe { (libc::geteuid(), libc::getegid()) };
        if euid == 0 {
            return mode & 0o111 != 0 || m.is_dir();
        }
        if m.uid() == euid {
            mode & 0o100 != 0
        } else if in_group(m.gid(), egid) {
            mode & 0o010 != 0
        } else {
            mode & 0o001 != 0
        }
    }

    fn in_group(gid: u32, egid: u32) -> bool {
        if gid == egid {
            return true;
        }
        let mut groups = vec![0 as libc::gid_t; 256];
        // SAFETY: getgroups writes at most `len` ids into the buffer.
        let n = unsafe { libc::getgroups(groups.len() as libc::c_int, groups.as_mut_ptr()) };
        if n < 0 {
            // More than 256 groups: ask for the count, then fetch them.
            // SAFETY: a size query (len 0) writes nothing.
            let need = unsafe { libc::getgroups(0, std::ptr::null_mut()) };
            if need <= 0 {
                return false;
            }
            groups = vec![0 as libc::gid_t; need as usize];
            // SAFETY: as above, with a buffer of the size asked for.
            let n2 = unsafe { libc::getgroups(need, groups.as_mut_ptr()) };
            if n2 < 0 {
                return false;
            }
            groups.truncate(n2 as usize);
        } else {
            groups.truncate(n as usize);
        }
        groups.contains(&(gid as libc::gid_t))
    }

    /// W-PROC-4's unix clause (`exec_rule`'s `exec`): Perl's `-x`, as queue.pm checks it.
    pub fn may_exec(p: &Path) -> bool {
        std::fs::metadata(p).is_ok_and(|m| perl_x(&m))
    }

    /// chdir would succeed: a folder (symlinks followed) the kernel lets this process search.
    pub fn can_enter(d: &Path) -> bool {
        std::fs::metadata(d).is_ok_and(|m| m.is_dir()) && kernel_x(d)
    }

    /// util::which: a name with `/` is itself when it is `-x` (Perl's rule, so a folder
    /// passes); otherwise, `/` or not, each non-empty PATH part `d` (split on `:`) gives
    /// `d/name`, the first that is a file (`-f`) and `-x`.
    pub fn which(name: &str, path: Option<OsString>) -> Option<PathBuf> {
        if name.contains('/') && std::fs::metadata(name).is_ok_and(|m| perl_x(&m)) {
            return Some(PathBuf::from(name));
        }
        let path = path.unwrap_or_default();
        for d in path.as_bytes().split(|b| *b == b':') {
            if d.is_empty() {
                continue;
            }
            let mut p = d.to_vec();
            p.push(b'/');
            p.extend_from_slice(name.as_bytes());
            let p = PathBuf::from(OsString::from_vec(p));
            if std::fs::metadata(&p).is_ok_and(|m| m.is_file() && perl_x(&m)) {
                return Some(p);
            }
        }
        None
    }

    pub fn os_from_bytes(b: Vec<u8>) -> Result<OsString, String> {
        Ok(OsString::from_vec(b))
    }

    pub fn os_bytes(s: &OsStr) -> Vec<u8> {
        s.as_bytes().to_vec()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A writer whose wait ends after the deadline (the reader made room, or the thread got no
        /// processor) writes no more.
        #[test]
        fn nothing_is_written_after_the_deadline() {
            let fed = |times: &[i128]| {
                let (mut r, w) = std::io::pipe().unwrap();
                let at = std::cell::Cell::new(0);
                let left = || {
                    at.set(at.get() + 1);
                    times[at.get() - 1]
                };
                let all = feed(w, b"abc", left);
                let mut got = Vec::new();
                r.read_to_end(&mut got).unwrap();
                (all, got)
            };
            assert_eq!(fed(&[1000, 1000]), (true, b"abc".to_vec()));
            assert_eq!(fed(&[1000, 0]), (false, Vec::new()));
            assert_eq!(fed(&[0]), (false, Vec::new()));
        }

        /// A wait that begins late does not last until the deadline it was told of: a full pipe is
        /// looked at again soon.
        #[test]
        fn one_wait_for_a_full_pipe_is_short() {
            let (_r, w) = std::io::pipe().unwrap();
            let t0 = Instant::now();
            // a clock that jumps to the deadline
            let left = || match t0.elapsed().as_millis() {
                0..200 => 20_000,
                _ => 0,
            };
            assert!(!feed(w, &vec![0; 4 << 20], left));
            assert!(t0.elapsed().as_secs() < 10, "{:?}", t0.elapsed());
        }

        #[test]
        fn a_pipe_that_cannot_be_unblocked_is_not_written() {
            /// With no descriptor.
            struct Not;
            impl AsRawFd for Not {
                fn as_raw_fd(&self) -> libc::c_int {
                    -1
                }
            }
            impl Write for Not {
                fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                    panic!("written");
                }
                fn flush(&mut self) -> std::io::Result<()> {
                    Ok(())
                }
            }
            assert!(!feed(Not, b"abc", || 1000));
        }
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::{OsStr, OsString};
    use std::io::{PipeReader, PipeWriter, Read, Write};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{ChildStdin, ChildStdout, Command, ExitStatus};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::GetFullPathNameW;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
        DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
        GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
        LPPROC_THREAD_ATTRIBUTE_LIST, OpenThread, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW,
        THREAD_SUSPEND_RESUME, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    };

    /// Suspended (Group::start resumes it inside its job) and in a console process group of
    /// its own, as unix's setpgrp: a Ctrl-C at the console (disabled in the new group) and a
    /// Ctrl-Break sent to this process's group do not reach the child (W-PROC-4).
    pub fn prepare(c: &mut Command, _prog: &OsStr, _arg0: &OsStr) {
        c.creation_flags(CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP);
    }

    /// No SIGCHLD on Windows.
    pub fn sigchld_default() {}

    /// No SIGPIPE on Windows.
    pub fn set_sigpipe_ignored(_on: bool) {}

    /// A C string's view of an argument, env name or value, or `cwd`: the text before the
    /// first NUL.
    pub fn c_cut(s: &OsStr) -> OsString {
        match s.to_str() {
            Some(t) => OsString::from(t.split('\0').next().unwrap_or("")),
            None => s.to_os_string(),
        }
    }

    /// A program std's Command would start as `<prog>.exe` when that file is there
    /// (`super::std_appends_exe`: named with a folder, its name not ending in `.exe`) and that
    /// is no batch file (`batch_script`, which starts through cmd.exe by its own name): it
    /// starts by its own name through `spawn_own`, whatever lies beside it (one start, no
    /// check-then-start race with std's own `.exe` check).
    pub fn names_itself(prog: &OsStr) -> bool {
        super::std_appends_exe(&crate::plat::fs::os_text(prog)) && batch_script(prog).is_none()
    }

    /// The parent's end of a child's stdin: std's ChildStdin (std's start; std writes it with
    /// WriteFileEx, its handle overlapped) or the own start's PipeWriter (a CreatePipe end,
    /// synchronous: plain WriteFile). Module text.
    pub enum Stdin {
        Std(ChildStdin),
        Own(PipeWriter),
    }

    /// std's stdin end as `Stdin`.
    pub fn std_stdin(w: ChildStdin) -> Stdin {
        Stdin::Std(w)
    }

    impl Write for Stdin {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            match self {
                Stdin::Std(w) => w.write(buf),
                Stdin::Own(w) => w.write(buf),
            }
        }

        fn flush(&mut self) -> std::io::Result<()> {
            match self {
                Stdin::Std(w) => w.flush(),
                Stdin::Own(w) => w.flush(),
            }
        }
    }

    /// The parent's end of a child's stdout: std's ChildStdout (std's start; read with
    /// ReadFileEx, its handle overlapped) or the own start's PipeReader (a CreatePipe end,
    /// synchronous: plain ReadFile). Module text.
    pub enum Stdout {
        Std(ChildStdout),
        Own(PipeReader),
    }

    /// std's stdout end as `Stdout`.
    pub fn std_stdout(r: ChildStdout) -> Stdout {
        Stdout::Std(r)
    }

    impl Read for Stdout {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self {
                Stdout::Std(r) => r.read(buf),
                Stdout::Own(r) => r.read(buf),
            }
        }
    }

    /// A child `spawn_own` started (own start): its process handle, pid and the parent's pipe ends,
    /// kept as std::io::pipe made them (synchronous; never ChildStdin or ChildStdout, whose
    /// reads and writes need an overlapped handle).
    pub struct OwnChild {
        proc: OwnedHandle,
        pub pid: u32,
        pub stdin: Option<PipeWriter>,
        pub stdout: Option<PipeReader>,
    }

    impl OwnChild {
        pub fn handle(&self) -> HANDLE {
            self.proc.as_raw_handle() as HANDLE
        }

        /// TerminateProcess with exit code 1, as std's kill (an ended child's refusal ignored).
        pub fn kill(&mut self) {
            // SAFETY: the handle is this child's and stays open while `self` lives.
            unsafe { TerminateProcess(self.handle(), 1) };
        }

        /// The child's status once it has ended within `ms` milliseconds (0: a poll), else None.
        pub fn wait_ms(&mut self, ms: u32) -> std::io::Result<Option<ExitStatus>> {
            use std::os::windows::process::ExitStatusExt;
            // SAFETY: the handle is this child's and stays open while `self` lives.
            match unsafe { WaitForSingleObject(self.handle(), ms) } {
                WAIT_OBJECT_0 => {
                    let mut code = 0u32;
                    // SAFETY: as above; `code` is a writable u32.
                    if unsafe { GetExitCodeProcess(self.handle(), &mut code) } == 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(Some(ExitStatus::from_raw(code)))
                }
                WAIT_TIMEOUT => Ok(None),
                _ => Err(std::io::Error::last_os_error()),
            }
        }

        pub fn wait(&mut self) -> std::io::Result<ExitStatus> {
            self.wait_ms(INFINITE)?
                .ok_or_else(|| std::io::Error::other("WaitForSingleObject ended early"))
        }
    }

    /// `h` again as a handle a child may inherit (DuplicateHandle, same access).
    fn inheritable(h: &OwnedHandle) -> std::io::Result<OwnedHandle> {
        let mut dup: HANDLE = std::ptr::null_mut();
        // SAFETY: duplicates a live handle of this process into this process; `dup` is
        // checked and then owned.
        let ok = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                h.as_raw_handle() as HANDLE,
                GetCurrentProcess(),
                &mut dup,
                0,
                1,
                DUPLICATE_SAME_ACCESS,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: `dup` is a new handle that nothing else owns.
        Ok(unsafe { OwnedHandle::from_raw_handle(dup.cast()) })
    }

    /// The null device, opened for reading and writing (not inheritable, as std opens files).
    fn null_device() -> std::io::Result<OwnedHandle> {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("NUL")
            .map(OwnedHandle::from)
    }

    /// lpApplicationName for `prog` (no NUL): a verbatim path (`\\?\`) as it is; any other
    /// through GetFullPathNameW (read against this process's folder, as CreateProcessW reads
    /// a relative name), in the verbatim form when it is 260 units or longer (MAX_PATH).
    fn app_name(prog: &[u16]) -> Option<Vec<u16>> {
        let pre: Vec<u16> = r"\\?\".encode_utf16().collect();
        if prog.starts_with(&pre) {
            return Some(prog.to_vec());
        }
        let full = full_path(prog)?;
        if full.len() < 260 {
            return Some(full);
        }
        let mut v = pre;
        let unc: Vec<u16> = r"\\".encode_utf16().collect();
        if full.starts_with(&unc) {
            v.extend("UNC\\".encode_utf16());
            v.extend_from_slice(&full[2..]);
        } else {
            v.extend_from_slice(&full);
        }
        Some(v)
    }

    /// DeleteProcThreadAttributeList when dropped.
    struct AttrList(LPPROC_THREAD_ATTRIBUTE_LIST);

    impl Drop for AttrList {
        fn drop(&mut self) {
            // SAFETY: the list was initialized by InitializeProcThreadAttributeList and its
            // buffer outlives this guard (`spawn_own` drops the guard first).
            unsafe { DeleteProcThreadAttributeList(self.0) };
        }
    }

    /// The own start: starts `prog` by its own name. CreateProcessW gets `prog` as lpApplicationName
    /// (`app_name`), so no `<prog>.exe` is looked for, and std's command line for it
    /// (`super::std_command_line`: argv[0] the program as given, quoted; the arguments
    /// quoted as std quotes them) as lpCommandLine. The environment block is the one std's
    /// Command builds for a child with `env` entries (`super::env_block`: this process's whole
    /// environment, read through `seams::whole_env_for_child`, with `o.env` applied, names
    /// compared and sorted without regard to letter case), `o.cwd` the current folder. stdin is
    /// a pipe (`o.stdin`) or the null device, stdout a pipe, stderr the null device; these
    /// three handles alone are inherited (PROC_THREAD_ATTRIBUTE_HANDLE_LIST). Suspended and in a
    /// process group of its own, as `prepare` sets std's children up (Group::start resumes it
    /// inside its job). An Err as std's spawn gives one: a quoting or NUL refusal is
    /// InvalidInput, a CreateProcessW failure its OS error (start_failure maps both).
    pub fn spawn_own(
        prog: &OsStr,
        args: &[OsString],
        o: &super::Opts,
    ) -> std::io::Result<OwnChild> {
        use std::os::windows::ffi::OsStrExt;
        let invalid = |m: &'static str| std::io::Error::new(std::io::ErrorKind::InvalidInput, m);
        let wide: Vec<u16> = prog.encode_wide().collect();
        if wide.contains(&0) {
            return Err(invalid("nul byte found in provided data"));
        }
        let mut app = app_name(&wide).ok_or_else(std::io::Error::last_os_error)?;
        app.push(0);
        let wargs: Vec<Vec<u16>> = args.iter().map(|a| a.encode_wide().collect()).collect();
        let mut line = super::std_command_line(&wide, &wargs).map_err(invalid)?;
        line.push(0);
        let inherited: Vec<(Vec<u16>, Vec<u16>)> = crate::seams::whole_env_for_child()
            .iter()
            .map(|(k, v)| (k.encode_wide().collect(), v.encode_wide().collect()))
            .collect();
        let changes: Vec<(Vec<u16>, Option<Vec<u16>>)> = o
            .env
            .iter()
            .map(|(k, v)| {
                (
                    k.encode_wide().collect(),
                    v.as_ref().map(|v| v.encode_wide().collect()),
                )
            })
            .collect();
        let env = super::env_block(inherited, &changes).map_err(invalid)?;
        let cwd: Option<Vec<u16>> = match &o.cwd {
            Some(d) => {
                let w: Vec<u16> = d.as_os_str().encode_wide().collect();
                if w.contains(&0) {
                    return Err(invalid("nul byte found in provided data"));
                }
                Some(w.into_iter().chain(Some(0)).collect())
            }
            None => None,
        };
        let (out_r, out_w) = std::io::pipe()?;
        let (in_child, in_w) = if o.stdin.is_some() {
            let (r, w) = std::io::pipe()?;
            (OwnedHandle::from(r), Some(w))
        } else {
            (null_device()?, None)
        };
        let out_child = OwnedHandle::from(out_w);
        let err_child = null_device()?;
        let kids = [
            inheritable(&in_child)?,
            inheritable(&out_child)?,
            inheritable(&err_child)?,
        ];
        drop((in_child, out_child, err_child));
        let raw: [HANDLE; 3] = [
            kids[0].as_raw_handle() as HANDLE,
            kids[1].as_raw_handle() as HANDLE,
            kids[2].as_raw_handle() as HANDLE,
        ];
        let mut size = 0usize;
        // SAFETY: a null list asks for the size only (the call fails with
        // ERROR_INSUFFICIENT_BUFFER and sets `size`).
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
        let mut buf = vec![0usize; size.div_ceil(std::mem::size_of::<usize>()).max(1)];
        let list: LPPROC_THREAD_ATTRIBUTE_LIST = buf.as_mut_ptr().cast();
        // SAFETY: `buf` holds at least `size` bytes, aligned for a pointer, and outlives `guard`.
        if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let guard = AttrList(list);
        // SAFETY: `raw` outlives the list's use in CreateProcessW below; its size is given.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                raw.as_ptr().cast(),
                std::mem::size_of_val(&raw),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: plain data; zeroed is a valid empty value, the fields set below.
        let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.StartupInfo.hStdInput = raw[0];
        si.StartupInfo.hStdOutput = raw[1];
        si.StartupInfo.hStdError = raw[2];
        si.lpAttributeList = list;
        // SAFETY: plain data the call fills.
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: every pointer is NUL-terminated (app, line, cwd) or a whole block (env, two
        // NULs at its end) that outlives the call; `line` is writable, as the call may write
        // into it; the startup info and its attribute list are initialized above.
        let ok = unsafe {
            CreateProcessW(
                app.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                CREATE_SUSPENDED
                    | CREATE_NEW_PROCESS_GROUP
                    | CREATE_UNICODE_ENVIRONMENT
                    | EXTENDED_STARTUPINFO_PRESENT,
                env.as_ptr().cast(),
                cwd.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                &si.StartupInfo,
                &mut pi,
            )
        };
        let failed = (ok == 0).then(std::io::Error::last_os_error);
        drop(guard);
        drop(buf);
        drop(kids);
        if let Some(e) = failed {
            return Err(e);
        }
        // SAFETY: CreateProcessW gave both handles to this process; the thread's is not kept
        // (Group::start resumes the child's threads through a snapshot), the process's is.
        let proc = unsafe {
            CloseHandle(pi.hThread);
            OwnedHandle::from_raw_handle(pi.hProcess.cast())
        };
        Ok(OwnChild {
            proc,
            pid: pi.dwProcessId,
            stdin: in_w,
            stdout: Some(out_r),
        })
    }

    /// The command for `prog` with `args`: a batch file named with a folder (`batch_script`)
    /// as GetSystemDirectoryW's cmd.exe with std's batch command line for it
    /// (`super::bat_command_tail`, passed as one raw argument, so std quotes nothing more);
    /// an Err (InvalidInput) when that line refuses an argument or the script's name. Any
    /// other program, or any with `std_start`: std's Command as it is.
    pub fn new_command(
        prog: &OsStr,
        args: &[OsString],
        std_start: bool,
    ) -> std::io::Result<Command> {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        if !std_start && let Some(script) = batch_script(prog) {
            let wargs: Vec<Vec<u16>> = args.iter().map(|a| a.encode_wide().collect()).collect();
            let tail = super::bat_command_tail(&script, &wargs)
                .map_err(|m| std::io::Error::new(std::io::ErrorKind::InvalidInput, m))?;
            let mut c = Command::new(cmd_exe()?);
            c.raw_arg(OsString::from_wide(&tail));
            return Ok(c);
        }
        let mut c = Command::new(prog);
        c.args(args);
        Ok(c)
    }

    /// A Win32 call that fills a UTF-16 buffer and answers the length it wrote (or, when the
    /// buffer is too small, the length it needs, NUL included); None on 0 (a failure).
    fn wide_call(f: impl Fn(*mut u16, u32) -> u32) -> Option<Vec<u16>> {
        let mut buf = vec![0u16; 512];
        loop {
            let n = f(buf.as_mut_ptr(), buf.len() as u32) as usize;
            if n == 0 {
                return None;
            }
            if n < buf.len() {
                buf.truncate(n);
                return Some(buf);
            }
            buf = vec![0u16; n + 1];
        }
    }

    /// GetFullPathNameW of `p` (no NUL).
    fn full_path(p: &[u16]) -> Option<Vec<u16>> {
        let mut z = p.to_vec();
        z.push(0);
        // SAFETY: `z` is NUL-terminated and outlives the call; the buffer is `n` units long.
        wide_call(|b, n| unsafe { GetFullPathNameW(z.as_ptr(), n, b, std::ptr::null_mut()) })
    }

    /// std's `cmd.exe` for a batch file: GetSystemDirectoryW's folder, `\cmd.exe`.
    fn cmd_exe() -> std::io::Result<OsString> {
        use std::os::windows::ffi::OsStringExt;
        // SAFETY: the buffer is `n` units long.
        let mut dir = wide_call(|b, n| unsafe { GetSystemDirectoryW(b, n) })
            .ok_or_else(std::io::Error::last_os_error)?;
        dir.extend("\\cmd.exe".encode_utf16());
        Ok(OsString::from_wide(&dir))
    }

    /// The script a batch start names, as std's batch start reads `prog`: named with a folder
    /// (`/` or `\`: std searches a bare name itself), in std's user form (`\\?\X:\...` and
    /// `\\?\UNC\...` lose the prefix when the path, its NUL included, is at most 260 units and
    /// GetFullPathNameW reads the rest as the same path), and a batch file by the end of its
    /// full path (a verbatim one: its own end), `.bat` or `.cmd` in any letter case. None
    /// otherwise.
    fn batch_script(prog: &OsStr) -> Option<Vec<u16>> {
        use std::os::windows::ffi::OsStrExt;
        const BS: u16 = b'\\' as u16;
        let wide: Vec<u16> = prog.encode_wide().collect();
        if !wide.iter().any(|&c| c == BS || c == b'/' as u16) {
            return None;
        }
        let mut user = wide.clone();
        let pre: Vec<u16> = r"\\?\".encode_utf16().collect();
        let unc: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
        if wide.len() < 260 && wide.starts_with(&pre) {
            let rest: Option<Vec<u16>> = if wide.starts_with(&unc) {
                let mut r = vec![BS, BS];
                r.extend_from_slice(&wide[unc.len()..]);
                Some(r)
            } else if wide.len() >= 7 && wide[5] == b':' as u16 && wide[6] == BS {
                Some(wide[4..].to_vec())
            } else {
                None
            };
            if let Some(r) = rest
                && full_path(&r).as_deref() == Some(r.as_slice())
            {
                user = r;
            }
        }
        let end = if user.starts_with(&pre) {
            user.clone()
        } else {
            full_path(&user)?
        };
        let tail = end.get(end.len().checked_sub(4)?..)?;
        let ext: Vec<u8> = tail
            .iter()
            .map(|&c| (c as u8).to_ascii_lowercase())
            .collect();
        (tail.iter().all(|&c| c < 0x80) && (ext == b".bat" || ext == b".cmd")).then_some(user)
    }

    /// W-PROC-4's Windows clause does not ask for an execute permission.
    pub fn may_exec(_p: &Path) -> bool {
        true
    }

    /// The child's Job Object (its handle, as a number: the exit clean-up runs on another thread).
    pub struct Group {
        job: usize,
    }

    fn set_kill_on_close(job: HANDLE, on: bool) -> bool {
        // SAFETY: a zeroed limit structure is valid; the call reads it for its size.
        unsafe {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            if on {
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            }
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) != 0
        }
    }

    impl Group {
        /// Puts the suspended child into a new job with kill-on-close, then resumes it. None
        /// when there is no such job for it or no thread of it could be resumed: it has not run
        /// then, and the caller ends it.
        pub fn start(child: &super::Kid) -> Option<Group> {
            let child_h = match child {
                super::Kid::Std(c) => c.as_raw_handle() as HANDLE,
                super::Kid::Own(c) => c.handle(),
            };
            // SAFETY: a new unnamed job with default security; checked for null below.
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if job.is_null() {
                return None;
            }
            let g = Group { job: job as usize };
            // SAFETY: the job handle is ours; the process handle is the child's, live.
            let inside = set_kill_on_close(job, true)
                && unsafe { AssignProcessToJobObject(job, child_h) } != 0;
            if !inside || !resume_threads(child.id()) {
                g.finish();
                return None;
            }
            Some(g)
        }

        /// The exit routine's clean-up (TERM-like exits, 143): terminate the job.
        pub fn cleanup(&self) -> crate::exit::Cleanup {
            let job = self.job;
            crate::exit::Cleanup::Call(Box::new(move || {
                // SAFETY: the handle stays open until `finish`, which proc::run calls only
                // after `unregister` took this clean-up back; when an exit took it instead,
                // proc::run parks and never calls `finish`.
                unsafe { TerminateJobObject(job as HANDLE, 143) };
            }))
        }

        /// A timeout: the whole job ends (no TERM on Windows).
        pub fn term(&self, _child: &mut super::Kid) {
            // SAFETY: the job handle stays open until `finish`.
            unsafe { TerminateJobObject(self.job as HANDLE, 1) };
        }

        /// `term` has ended the whole job already.
        pub fn any_left(&self) -> bool {
            false
        }

        pub fn kill(&self, child: &mut super::Kid, ended: bool) {
            self.term(child);
            if !ended {
                child.kill();
            }
        }

        /// After the child ended: kill-on-close cleared, then the handle closed, so a
        /// leftover grandchild lives on as one does on unix.
        pub fn finish(self) {
            let job = self.job as HANDLE;
            set_kill_on_close(job, false);
            // SAFETY: closes the job handle `start` made.
            unsafe { CloseHandle(job) };
        }
    }

    /// std keeps the child's main-thread handle to itself: resume every thread of the child
    /// found through a Toolhelp snapshot. False when none was resumed (no snapshot, or no
    /// thread of the child could be opened and resumed).
    fn resume_threads(pid: u32) -> bool {
        let mut resumed = false;
        // SAFETY: Toolhelp snapshot of all threads; each entry is plain data with dwSize set;
        // every handle opened here is closed here.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snap == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut te: THREADENTRY32 = std::mem::zeroed();
            te.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            let mut more = Thread32First(snap, &mut te) != 0;
            while more {
                if te.th32OwnerProcessID == pid {
                    let th = OpenThread(THREAD_SUSPEND_RESUME, 0, te.th32ThreadID);
                    if !th.is_null() {
                        if ResumeThread(th) != u32::MAX {
                            resumed = true;
                        }
                        CloseHandle(th);
                    }
                }
                more = Thread32Next(snap, &mut te) != 0;
            }
            CloseHandle(snap);
        }
        resumed
    }

    /// No ENOEXEC rule on Windows, and no search of ours.
    pub fn no_format(_e: &std::io::Error) -> bool {
        false
    }

    pub fn search_goes_on(_e: &std::io::Error) -> bool {
        false
    }

    pub fn on_path(_prog: &OsStr, _o: &super::Opts) -> Option<Vec<(OsString, OsString)>> {
        None
    }

    pub fn is_resource_error(errno: i32) -> bool {
        // ERROR_NOT_ENOUGH_MEMORY, ERROR_OUTOFMEMORY, ERROR_TOO_MANY_OPEN_FILES.
        matches!(errno, 8 | 14 | 4)
    }

    /// The stdin writer's work, on its own thread: all of `data` to the pipe (std's or the own
    /// start's), which blocks in the write (module text). True once all is written or nobody reads it
    /// any more; the pipe's end is closed then.
    pub fn feed(mut w: Stdin, data: &[u8], _left: impl Fn() -> i128) -> bool {
        let _ = w.write_all(data);
        true
    }

    /// No wait here: the writer blocks in its write until the job's end closes the pipe's other end
    /// (module text).
    pub fn await_closed(_written: &mpsc::Receiver<bool>) {}

    /// A reader thread and a channel stand in for select on the pipe (std's or the own
    /// start's).
    pub fn read_out(mut r: Stdout, t0: Instant, timeout_ms: u64, max: usize) -> (Vec<u8>, bool) {
        let (tx, rx) = mpsc::channel::<Option<Vec<u8>>>();
        let spawned = std::thread::Builder::new()
            .name("run-stdout".into())
            .spawn(move || {
                let mut buf = vec![0u8; super::READ_CHUNK];
                loop {
                    match r.read(&mut buf) {
                        Ok(0) | Err(_) => {
                            let _ = tx.send(None);
                            return;
                        }
                        Ok(k) => {
                            if tx.send(Some(buf[..k].to_vec())).is_err() {
                                return;
                            }
                        }
                    }
                }
            });
        if spawned.is_err() {
            return (Vec::new(), false);
        }
        let mut out = Vec::new();
        loop {
            let left = super::left_ms(t0, timeout_ms);
            if left <= 0 {
                return (out, true);
            }
            match rx.recv_timeout(Duration::from_millis(left as u64)) {
                Ok(Some(chunk)) => {
                    if out.len() < max {
                        out.extend_from_slice(&chunk);
                    }
                }
                Ok(None) => return (out, false),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return (out, false),
            }
        }
    }

    pub fn can_enter(d: &Path) -> bool {
        std::fs::metadata(d).is_ok_and(|m| m.is_dir())
    }

    /// A proposal for a Windows run: PATH split on `;`, PATHEXT tried for a name with
    /// no extension; a name with a separator is itself when it is a file.
    pub fn which(name: &str, path: Option<OsString>) -> Option<PathBuf> {
        if name.contains('/') || name.contains('\\') {
            return Path::new(name).is_file().then(|| PathBuf::from(name));
        }
        let exts: Vec<String> = if Path::new(name).extension().is_some() {
            vec![String::new()]
        } else {
            let pe = crate::seams::env("PATHEXT")
                .and_then(|v| v.into_string().ok())
                .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into());
            let mut v = vec![String::new()];
            v.extend(pe.split(';').filter(|e| !e.is_empty()).map(str::to_string));
            v
        };
        let path = path.unwrap_or_default();
        for d in std::env::split_paths(&path) {
            if d.as_os_str().is_empty() {
                continue;
            }
            for e in &exts {
                let p = d.join(format!("{name}{e}"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    }

    pub fn os_from_bytes(b: Vec<u8>) -> Result<OsString, String> {
        String::from_utf8(b)
            .map(OsString::from)
            .map_err(|_| "not UTF-8 (a Windows argument)".to_string())
    }

    pub fn os_bytes(s: &OsStr) -> Vec<u8> {
        s.to_string_lossy().into_owned().into_bytes()
    }
}

// --------------------------------------------------------------------- W-PROC-4's executable clause

/// How W-PROC-4's executable clause starts a configured program (queue_cmd; platform.json).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// The file itself (unix: an executable file; Windows: `.exe`, `.com`).
    Direct,
    /// Windows `.bat`, `.cmd`: through cmd.exe with the runtime's batch-argument quoting.
    Batch,
    /// Not executable.
    None,
}

impl Start {
    fn name(self) -> &'static str {
        match self {
            Start::Direct => "direct",
            Start::Batch => "batch",
            Start::None => "none",
        }
    }
}

/// What `exec_rule` asks the file system about one path: a regular file (symlinks followed),
/// and one the caller may execute (unix's `-x`; the Windows rules do not ask).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub file: bool,
    pub exec: bool,
}

/// What a W-PROC-4 start hands the OS (`exec_rule`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    /// This file, in W-PATH-1 form: the file checked is the file started.
    File(Vec<u8>),
    /// Unix today, kept: a bare name (no `/`) is checked as `<cwd>/<name>` (queue.pm's -f and
    /// -x, relative to the cwd) but started by that bare name, which execvp looks up on the
    /// child's PATH (util.pm:414), so the file started can be another than the file checked.
    /// platform.json W-PROC-4 leaves narrowing this split open (a port-fix question; no
    /// vector pins it), so the port keeps it until it is decided.
    PathSearch(Vec<u8>),
}

/// W-PROC-4's executable clause (platform.json W-PROC-4; tests/vectors/w_proc_4.jsonl) for a
/// configured program `path` (after `~` expansion), with the caller's `cwd` (W-PATH-1 form):
/// how it starts and what the start runs. Under Windows rules only an absolute path (W-PATH-3:
/// `X:/` or `//`, the verbatim forms included) naming a regular file whose last extension, in
/// any letter case, is `.exe` or `.com` (direct) or `.bat` or `.cmd` (batch), read as given: no
/// PATH search, no extension added, never read against `cwd`, and neither the content nor
/// PATHEXT counts; `Runs::File` in W-PATH-1 form. Under unix rules (queue.pm's -f and -x) a
/// regular file the caller may execute; the name and content do not count. An absolute path
/// is checked and started as it is (`Runs::File`), a relative one with a `/` read against an
/// absolute `cwd` (`Runs::File(<cwd>/<path>)`: execvp runs a name with a `/` as it is), and a
/// bare name keeps today's split (`Runs::PathSearch`, above). A relative path with no absolute
/// `cwd` is not executable. `facts` reads the file system for a path. Pure: unix tests run the
/// Windows rules.
pub fn exec_rule(
    path: &[u8],
    cwd: &[u8],
    os: crate::plat::OsKind,
    facts: impl Fn(&[u8]) -> Facts,
) -> (Start, Option<Runs>) {
    use crate::plat::OsKind;
    match os {
        OsKind::Windows => {
            let q = crate::plat::output_form(path, os);
            if !crate::plat::is_absolute(&q, os) {
                return (Start::None, None);
            }
            let name = q.rsplit(|&c| c == b'/').next().unwrap_or_default();
            let Some(dot) = name.iter().rposition(|&c| c == b'.') else {
                return (Start::None, None);
            };
            let start = match name[dot + 1..].to_ascii_lowercase().as_slice() {
                b"exe" | b"com" => Start::Direct,
                b"bat" | b"cmd" => Start::Batch,
                _ => return (Start::None, None),
            };
            if facts(&q).file {
                (start, Some(Runs::File(q)))
            } else {
                (Start::None, None)
            }
        }
        OsKind::Unix => {
            if path.is_empty() {
                return (Start::None, None);
            }
            let cwd_ok = cwd.starts_with(b"/");
            let at = |rel: &[u8]| {
                let mut r = cwd.to_vec();
                if !r.ends_with(b"/") {
                    r.push(b'/');
                }
                r.extend_from_slice(rel);
                r
            };
            let (checked, runs) = if path.starts_with(b"/") {
                (path.to_vec(), Runs::File(path.to_vec()))
            } else if !cwd_ok {
                return (Start::None, None);
            } else if path.contains(&b'/') {
                (at(path), Runs::File(at(path)))
            } else {
                (at(path), Runs::PathSearch(path.to_vec()))
            };
            let f = facts(&checked);
            if f.file && f.exec {
                (Start::Direct, Some(runs))
            } else {
                (Start::None, None)
            }
        }
    }
}

/// `exec_rule` on this host for a configured program (queue_cmd): the word that starts it, or None
/// when it is not executable (Perl: `-f $cmd && -x _`). Unix: the path as configured, which is the
/// program's `$0` too; a bare name keeps `Runs::PathSearch`'s split.
pub fn configured(path: &[u8]) -> Option<OsString> {
    let facts = |p: &[u8]| {
        let p = crate::plat::fs::path(p);
        Facts {
            file: std::fs::metadata(&p).is_ok_and(|m| m.is_file()),
            exec: sys::may_exec(&p),
        }
    };
    let word = |p: &[u8]| crate::plat::fs::path(p).into_os_string();
    if cfg!(windows) {
        return match exec_rule(path, b"", crate::plat::OsKind::HOST, facts) {
            (_, Some(Runs::File(p) | Runs::PathSearch(p))) => Some(word(&p)),
            (_, None) => None,
        };
    }
    let f = facts(path);
    (f.file && f.exec).then(|| word(path))
}

/// Rust std's Command on Windows, as platform.json W-PROC-4 recalls it (resolve_exe): a
/// program named with a folder (a `/` or `\`: std's is_file_name, as recalled, looks at no
/// other character, so `C:x.com` is a file name std searches, not extends) whose name does not
/// end in `.exe` (any letter case) is started as `<program>.exe` when that names anything, so
/// the start would run another file than the one checked. True for such a program: Windows'
/// `start` then starts it by its own name (`sys::spawn_own`; a batch file through cmd.exe), so
/// `<program>.exe` never runs (W-PROC-4's read-as-given clause). Pure, so unix tests check it.
#[cfg(any(windows, test))]
fn std_appends_exe(prog: &[u8]) -> bool {
    let with_folder = prog.iter().any(|&c| matches!(c, b'/' | b'\\'));
    let exe = prog.len() >= 4 && prog[prog.len() - 4..].eq_ignore_ascii_case(b".exe");
    with_folder && !exe
}

/// Rust std's command line for a program on Windows (library/std/src/sys/.../windows/args.rs
/// `make_command_line` with `Quote::Auto`, as recalled; the toolchain has no std source):
/// argv[0] (`arg0`, the program as given) in quotes, never escaped (a Windows file name holds
/// no `"`, so one there is refused here), then each argument after a space, quoted when it is
/// empty or holds a space or tab; a `"` inside gets a `\` before it and the backslashes before
/// it doubled, the backslashes before a closing quote doubled. Err for a NUL anywhere (std's
/// "nul byte found in provided data"). `sys::spawn_own` passes it as lpCommandLine, so a child
/// reads the argv std's own start would give it (W-ENC's split). Pure, so unix tests check it.
#[cfg(any(windows, test))]
fn std_command_line(arg0: &[u16], args: &[Vec<u16>]) -> Result<Vec<u16>, &'static str> {
    const Q: u16 = b'"' as u16;
    const BS: u16 = b'\\' as u16;
    if arg0.contains(&0) || args.iter().any(|a| a.contains(&0)) {
        return Err("nul byte found in provided data");
    }
    if arg0.contains(&Q) {
        return Err("Windows file names may not contain `\"`");
    }
    let mut cmd = vec![Q];
    cmd.extend_from_slice(arg0);
    cmd.push(Q);
    for a in args {
        cmd.push(b' ' as u16);
        let quote = a.is_empty() || a.iter().any(|&c| c == b' ' as u16 || c == b'\t' as u16);
        if quote {
            cmd.push(Q);
        }
        let mut backslashes = 0usize;
        for &x in a {
            if x == BS {
                backslashes += 1;
            } else {
                if x == Q {
                    cmd.extend(std::iter::repeat_n(BS, backslashes + 1));
                }
                backslashes = 0;
            }
            cmd.push(x);
        }
        if quote {
            cmd.extend(std::iter::repeat_n(BS, backslashes));
            cmd.push(Q);
        }
    }
    Ok(cmd)
}

/// An environment name as std's Command on Windows orders and matches them (EnvKey:
/// CompareStringOrdinal with ignore case): each UTF-16 unit by its one-unit upper case (a
/// unit whose upper case is not one BMP character, and a surrogate, kept as it is), then
/// compared unit by unit. Windows' own upper-case table is [I] the same for every name the
/// helper sets.
#[cfg(any(windows, test))]
#[derive(Clone, Debug)]
struct EnvKey(Vec<u16>);

#[cfg(any(windows, test))]
impl EnvKey {
    fn folded(&self) -> impl Iterator<Item = u16> + '_ {
        self.0.iter().map(|&u| {
            let Some(c) = char::from_u32(u32::from(u)) else {
                return u;
            };
            let mut up = c.to_uppercase();
            match (up.next(), up.next()) {
                (Some(x), None) => u16::try_from(u32::from(x)).unwrap_or(u),
                _ => u,
            }
        })
    }
}

#[cfg(any(windows, test))]
impl PartialEq for EnvKey {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == std::cmp::Ordering::Equal
    }
}

#[cfg(any(windows, test))]
impl Eq for EnvKey {}

#[cfg(any(windows, test))]
impl PartialOrd for EnvKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(any(windows, test))]
impl Ord for EnvKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.folded().cmp(other.folded())
    }
}

/// The environment block std's Command on Windows gives a child that has `env` entries (as
/// recalled: capture_env, then make_envp): `inherited` (this process's whole environment, in
/// the order the OS lists it; `sys::spawn_own` reads it through `seams::whole_env_for_child`,
/// and the unit tests pass a made-up one) into a map whose names compare without regard to
/// letter case (`EnvKey`; a later entry's value replaces an earlier one's, the first spelling
/// of the name stays), then `changes` (`Opts::env`, in order: Some sets, None removes; a name
/// already there keeps that spelling), then `NAME=VALUE` and a NUL per entry in that order,
/// and a closing NUL (two NULs for an empty map). The hidden `=C:` entries are inherited like
/// any other. Err for a NUL in a name or value. Pure, so unix tests check it.
#[cfg(any(windows, test))]
fn env_block(
    inherited: Vec<(Vec<u16>, Vec<u16>)>,
    changes: &[(Vec<u16>, Option<Vec<u16>>)],
) -> Result<Vec<u16>, &'static str> {
    use std::collections::BTreeMap;
    let mut vars: BTreeMap<EnvKey, Option<Vec<u16>>> = BTreeMap::new();
    for (k, v) in changes {
        vars.insert(EnvKey(k.clone()), v.clone());
    }
    let mut env: BTreeMap<EnvKey, Vec<u16>> = BTreeMap::new();
    for (k, v) in inherited {
        env.insert(EnvKey(k), v);
    }
    for (k, v) in vars {
        match v {
            Some(v) => {
                env.insert(k, v);
            }
            None => {
                env.remove(&k);
            }
        }
    }
    let mut blk = Vec::new();
    if env.is_empty() {
        blk.push(0);
    }
    for (k, v) in env {
        if k.0.contains(&0) || v.contains(&0) {
            return Err("nul byte found in provided data");
        }
        blk.extend_from_slice(&k.0);
        blk.push(b'=' as u16);
        blk.extend_from_slice(&v);
        blk.push(0);
    }
    blk.push(0);
    Ok(blk)
}

/// Rust std's batch command line on Windows (library/std/src/sys/.../windows/args.rs
/// `make_bat_command_line` and `append_bat_arg`, from CVE-2024-24576's fix in 1.77.2 on, as
/// recalled: the port toolchain has no std source; its x86_64-pc-windows-gnu libstd holds the
/// texts `cmd.exe /e:ON /v:OFF /d /c "`, `batch file arguments are invalid` and "Windows file
/// names may not contain `"` or end with `\`"): what follows `cmd.exe ` on the line std gives
/// cmd.exe for the batch file `script` with the arguments `args` (UTF-16, argv[0] not among
/// them): `/e:ON /v:OFF /d /c "`, the script in quotes, each argument after a space, then a
/// closing `"`. An argument is quoted when it is empty, ends in `\`, or holds an ASCII
/// character other than a letter, a digit and `#$*+-./:?@\_`, or a control character; inside,
/// a `"` is doubled and the backslashes before it doubled, the backslashes before the closing
/// quote doubled, and each `%` written `%%cd:~,%` (so cmd.exe expands no variable). One change
/// from std: a `%` in the script's own path is written `%%cd:~,%` too (std copies the path as
/// it is), as cmd.exe expands `%NAME%` anywhere on its line, so a script in a folder literally
/// named `%USERNAME%` would start another file than the one checked (W-PROC-4). Err for an
/// argument holding a CR, LF or NUL and for a script name holding `"` or ending in `\`. Pure,
/// so unix tests check it (tools/native-test-check's run-batch-args compares it with std's own
/// start on Windows, and run-batch-percent starts a script in a `%NAME%` folder).
#[cfg(any(windows, test))]
fn bat_command_tail(script: &[u16], args: &[Vec<u16>]) -> Result<Vec<u16>, &'static str> {
    const Q: u16 = b'"' as u16;
    const BS: u16 = b'\\' as u16;
    let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    if script.contains(&Q) || script.last() == Some(&BS) {
        return Err("Windows file names may not contain `\"` or end with `\\`");
    }
    let mut cmd = w("/e:ON /v:OFF /d /c \"");
    cmd.push(Q);
    for &x in script {
        if x == b'%' as u16 {
            cmd.extend(w("%%cd:~,"));
        }
        cmd.push(x);
    }
    cmd.push(Q);
    for a in args {
        cmd.push(b' ' as u16);
        if a.iter()
            .any(|&c| c == b'\r' as u16 || c == b'\n' as u16 || c == 0)
        {
            return Err("batch file arguments are invalid");
        }
        let mut quote = a.is_empty() || a.last() == Some(&BS);
        for c in char::decode_utf16(a.iter().copied()).flatten() {
            let ascii = c.is_ascii() && !(c.is_ascii_alphanumeric() || r"#$*+-./:?@\_".contains(c));
            if ascii || c.is_control() {
                quote = true;
            }
        }
        if quote {
            cmd.push(Q);
        }
        let mut backslashes = 0usize;
        for &x in a {
            if x == BS {
                backslashes += 1;
            } else {
                if x == Q {
                    cmd.extend(std::iter::repeat_n(BS, backslashes));
                    cmd.push(Q);
                } else if x == b'%' as u16 {
                    cmd.extend(w("%%cd:~,"));
                }
                backslashes = 0;
            }
            cmd.push(x);
        }
        if quote {
            cmd.extend(std::iter::repeat_n(BS, backslashes));
            cmd.push(Q);
        }
    }
    cmd.push(Q);
    Ok(cmd)
}

// --------------------------------------------------------------------- __test w_proc_4

/// The keys a `w_proc_4` line's `in` may hold (tests/vectors/README.md, w_proc_4's row).
const W_PROC_4_KEYS: &[&str] = &[
    "os", "path", "kind", "mode", "head", "pathext", "cwd", "beside", "on_path",
];

/// One file `__test w_proc_4` made: its path as the line names it (W-PATH-1), where it is,
/// and the number its stub prints (`stub:<n>`).
struct Made {
    line: Vec<u8>,
    real: PathBuf,
}

/// The temp folder that stands for a line's root (`C:/` and `//` under Windows rules as
/// `<tmp>/C/...` and `<tmp>/UNC/...`, `/` under unix rules as `<tmp>/...`), removed when done
/// or by the exit routine's clean-ups.
struct Tree {
    root: Vec<u8>,
    token: Option<crate::exit::Token>,
    made: Vec<Made>,
}

impl Tree {
    fn new() -> Result<Tree, String> {
        let dir = crate::testkit::fresh_dir("w-proc-4").map_err(|e| format!("temp folder: {e}"))?;
        let d = dir.clone();
        let token = crate::exit::register(crate::exit::Cleanup::Call(Box::new(move || {
            let _ = std::fs::remove_dir_all(&d);
        })));
        Ok(Tree {
            root: crate::plat::fs::os_text(dir.as_os_str()),
            token: Some(token),
            made: Vec::new(),
        })
    }

    /// Where an absolute path of the line (W-PATH-1 form, under `os`'s rules) lies here.
    fn place(&self, p: &[u8], os: crate::plat::OsKind) -> PathBuf {
        let mut out = self.root.clone();
        match os {
            crate::plat::OsKind::Windows if p.starts_with(b"//") => {
                out.extend_from_slice(b"/UNC/");
                out.extend_from_slice(&p[2..]);
            }
            crate::plat::OsKind::Windows => {
                out.push(b'/');
                out.push(p[0].to_ascii_uppercase());
                out.extend_from_slice(&p[2..]);
            }
            crate::plat::OsKind::Unix => out.extend_from_slice(p),
        }
        crate::plat::fs::path(&out)
    }

    /// Writes the file the line names `line` at `real`: under the host's rules a stub that
    /// prints `stub:<n>` when run (a `.exe` or `.com` under Windows rules is a copy of this
    /// helper, which answers `{"self": true}` with its own path, on a test stage `mark` makes
    /// for it), after `head` when given; under the other OS's rules `head` alone. `mode` (unix)
    /// when given, else `default_mode`.
    fn file(
        &mut self,
        line: Vec<u8>,
        real: PathBuf,
        host: bool,
        head: Option<&[u8]>,
        mode: Option<u32>,
        default_mode: u32,
    ) -> Result<(), String> {
        use crate::plat::OsKind;
        let n = self.made.len();
        if let Some(dir) = real.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
        }
        let name = line.rsplit(|&c| c == b'/').next().unwrap_or_default();
        let ext = name
            .iter()
            .rposition(|&c| c == b'.')
            .map(|i| name[i + 1..].to_ascii_lowercase())
            .unwrap_or_default();
        let mut body = head.unwrap_or_default().to_vec();
        if host && OsKind::HOST == OsKind::Windows && matches!(ext.as_slice(), b"exe" | b"com") {
            let me = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
            std::fs::copy(&me, &real).map_err(|e| format!("copy to {}: {e}", real.display()))?;
            self.mark(&real)?;
        } else {
            if host && OsKind::HOST == OsKind::Windows && matches!(ext.as_slice(), b"bat" | b"cmd")
            {
                if !body.is_empty() && !body.ends_with(b"\n") {
                    body.extend_from_slice(b"\r\n");
                }
                body.extend_from_slice(format!("@echo off\r\necho stub:{n}\r\n").as_bytes());
            } else if host && OsKind::HOST == OsKind::Unix {
                if body.is_empty() {
                    body.extend_from_slice(b"#!/bin/sh\n");
                } else if !body.ends_with(b"\n") {
                    body.push(b'\n');
                }
                body.extend_from_slice(format!("echo stub:{n}\n").as_bytes());
            }
            std::fs::write(&real, &body).map_err(|e| format!("write {}: {e}", real.display()))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = mode.unwrap_or(default_mode);
            std::fs::set_permissions(&real, std::fs::Permissions::from_mode(m))
                .map_err(|e| format!("chmod {}: {e}", real.display()))?;
        }
        #[cfg(not(unix))]
        let _ = (mode, default_mode);
        self.made.push(Made { line, real });
        Ok(())
    }

    /// Writes the test-stage marker (`seams::MARK`) three folders above the helper copy at
    /// `real`, the root the copy reads it in (`seams::exe_root`): a release build answers
    /// `__test` only on a test stage (`seams::test_mode`), and the copy lies in this temp
    /// tree, not in a plugin root. Only inside the tree: a copy fewer than three folders below
    /// the tree's root gets no marker (no vectors line has one), so no marker lands outside
    /// the folder `remove` deletes. A dev build is a test stage without it.
    fn mark(&self, real: &Path) -> Result<(), String> {
        let root = crate::plat::fs::path(&self.root);
        let Some(at) = real.ancestors().nth(3) else {
            return Ok(());
        };
        if !at.starts_with(&root) {
            return Ok(());
        }
        let m = at.join(crate::seams::MARK);
        std::fs::write(&m, b"w_proc_4 test stage\n")
            .map_err(|e| format!("write {}: {e}", m.display()))
    }

    /// The line's path of the file a start ran, from the start's stdout: a stub's
    /// `stub:<n>`, or a helper copy's `{"out": {"exe": ...}}`.
    fn ran(&self, out: &[u8]) -> Option<Vec<u8>> {
        let text = String::from_utf8_lossy(out);
        if let Some(i) = text.find("stub:") {
            let digits: String = text[i + 5..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            return self
                .made
                .get(digits.parse::<usize>().ok()?)
                .map(|m| m.line.clone());
        }
        let doc = Tv::parse(text.lines().next()?.as_bytes()).ok()?;
        let exe = doc.get("out")?.get("exe")?.as_str()?;
        let exe = std::fs::canonicalize(crate::plat::fs::path(exe.as_bytes())).ok()?;
        self.made
            .iter()
            .find(|m| std::fs::canonicalize(&m.real).is_ok_and(|r| r == exe))
            .map(|m| m.line.clone())
    }

    fn remove(mut self) {
        if let Some(t) = self.token.take()
            && let Some(crate::exit::Cleanup::Call(done)) = crate::exit::unregister(t)
        {
            done();
        }
    }
}

/// The absolute path (W-PATH-1 form) of the file a line's `path` names on the file system,
/// with the caller's `cwd`: how the OS would read it (Windows: a rooted path on the cwd's
/// drive or share, a drive-relative one against the cwd on its drive, else that drive's root),
/// so a planted file sits where a start that reads the path against the cwd would find it.
fn named_at(path: &[u8], cwd: &[u8], os: crate::plat::OsKind) -> Result<Vec<u8>, String> {
    use crate::plat::{OsKind, is_absolute, is_root, output_form, parent};
    let p = output_form(path, os);
    if is_absolute(&p, os) {
        return Ok(p);
    }
    if !is_absolute(cwd, os) {
        return Err("in.cwd: an absolute folder is needed for a relative path".into());
    }
    let join = |base: &[u8], rest: &[u8]| {
        let mut b = base.to_vec();
        while b.ends_with(b"/") {
            b.pop();
        }
        b.push(b'/');
        b.extend_from_slice(rest.strip_prefix(b"/").unwrap_or(rest));
        b
    };
    if os == OsKind::Windows {
        if p.starts_with(b"/") {
            let mut root = cwd.to_vec();
            while !is_root(&root, os) {
                root = parent(&root, os);
            }
            return Ok(join(&root, &p));
        }
        if p.len() >= 2 && p[0].is_ascii_alphabetic() && p[1] == b':' {
            if cwd[0].eq_ignore_ascii_case(&p[0]) {
                return Ok(join(cwd, &p[2..]));
            }
            return Ok(join(&[p[0].to_ascii_uppercase(), b':', b'/'], &p[2..]));
        }
    }
    Ok(join(cwd, &p))
}

/// `__test w_proc_4` (tests/vectors/README.md, w_proc_4's row): W-PROC-4's executable clause
/// on files made for real under a temp folder that stands for the line's root (`Tree`).
/// Under the host's rules the start the clause picks runs (proc::run, with PATH set to the
/// `on_path` folders when there are any, and the line's cwd), each `beside` and `on_path`
/// file a stub too, and `runs` is the file that ran; under the other OS's rules (Windows lines
/// on macOS and Linux, unix lines on Windows) nothing can start, and `runs` is the clause's
/// answer over the same files (unix `mode` read from the line there). Out: `{"executable",
/// "start", "runs"}`. `{"self": true}` alone answers `{"exe": <this program's path>}` (what a
/// `.exe` or `.com` stub, a copy of this helper, prints when it runs). Such a copy of a
/// release build answers only on a test stage, so `Tree::mark` writes the marker three
/// folders above it, inside the temp tree; without it the copy exits 64 with no stdout.
fn w_proc_4(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    use crate::plat::{OsKind, is_absolute, output_form};
    let Tv::Obj(kv) = input else {
        return Err("in: not an object".into());
    };
    if input.get("self").is_some() {
        if kv.len() != 1 {
            return Err("in: `self` goes alone".into());
        }
        let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
        return Ok(Tv::Obj(vec![(
            "exe".into(),
            Tv::text(&crate::plat::fs::os_text(exe.as_os_str())),
        )]));
    }
    if let Some((k, _)) = kv
        .iter()
        .find(|(k, _)| !W_PROC_4_KEYS.contains(&k.as_str()))
    {
        return Err(format!("in: unknown key {k:?}"));
    }
    let os = input
        .get("os")
        .and_then(Tv::as_str)
        .and_then(OsKind::parse)
        .ok_or("in.os: not \"unix\" or \"windows\"")?;
    let host = os == OsKind::HOST;
    let path = ctx.bytes(input.get("path").ok_or("in: no path")?)?;
    let kind = input
        .get("kind")
        .and_then(Tv::as_str)
        .ok_or("in: no kind")?;
    if !matches!(kind, "file" | "dir" | "missing") {
        return Err("in.kind: not file, dir or missing".into());
    }
    let mode = match input.get("mode") {
        Some(v) => Some(
            u32::from_str_radix(v.as_str().ok_or("in.mode: not a string")?, 8)
                .map_err(|_| "in.mode: not octal")?,
        ),
        None => None,
    };
    let head = input.get("head").map(|v| ctx.bytes(v)).transpose()?;
    if let Some(v) = input.get("pathext") {
        v.as_str().ok_or("in.pathext: not a string")?;
    }
    let cwd = match input.get("cwd") {
        Some(v) => output_form(&ctx.bytes(v)?, os),
        None => Vec::new(),
    };
    let names = |k: &str| -> Result<Vec<Vec<u8>>, String> {
        match input.get(k) {
            None => Ok(Vec::new()),
            Some(v) => v
                .as_arr()
                .ok_or_else(|| format!("in.{k}: not an array"))?
                .iter()
                .map(|x| ctx.bytes(x))
                .collect(),
        }
    };
    let beside = names("beside")?;
    let on_path: Vec<Vec<u8>> = names("on_path")?
        .iter()
        .map(|p| output_form(p, os))
        .collect();
    if let Some(p) = on_path.iter().find(|p| !is_absolute(p, os)) {
        return Err(format!(
            "in.on_path: not absolute: {}",
            String::from_utf8_lossy(p)
        ));
    }
    // Every file stays inside the line's temp root (tests/vectors/README.md: a file-system
    // builtin works in a temp folder of its own): a `..` part, which could climb out of it,
    // is an error line.
    let up = |p: &[u8]| p.split(|&c| c == b'/' || c == b'\\').any(|x| x == b"..");
    for (k, v) in [("path", &path), ("cwd", &cwd)]
        .into_iter()
        .chain(beside.iter().map(|b| ("beside", b)))
        .chain(on_path.iter().map(|p| ("on_path", p)))
    {
        if up(v) {
            return Err(format!(
                "in.{k}: a `..` part: {}",
                String::from_utf8_lossy(v)
            ));
        }
    }
    let mut tree = Tree::new()?;
    let res = w_proc_4_in(
        ctx,
        &mut tree,
        W4Line {
            os,
            host,
            path: &path,
            kind,
            mode,
            head: head.as_deref(),
            cwd: &cwd,
            beside: &beside,
            on_path: &on_path,
        },
    );
    tree.remove();
    res
}

/// One `w_proc_4` line, read (`w_proc_4`).
struct W4Line<'a> {
    os: crate::plat::OsKind,
    host: bool,
    path: &'a [u8],
    kind: &'a str,
    mode: Option<u32>,
    head: Option<&'a [u8]>,
    cwd: &'a [u8],
    beside: &'a [Vec<u8>],
    on_path: &'a [Vec<u8>],
}

fn w_proc_4_in(ctx: &Ctx, tree: &mut Tree, l: W4Line) -> Result<Tv, String> {
    let os = l.os;
    if !l.cwd.is_empty() {
        let d = tree.place(l.cwd, os);
        std::fs::create_dir_all(&d).map_err(|e| format!("mkdir {}: {e}", d.display()))?;
    }
    let at = named_at(l.path, l.cwd, os)?;
    let real = tree.place(&at, os);
    match l.kind {
        "file" => tree.file(at.clone(), real, l.host, l.head, l.mode, 0o644)?,
        "dir" => {
            std::fs::create_dir_all(&real).map_err(|e| format!("mkdir {}: {e}", real.display()))?;
        }
        _ => {}
    }
    let folder = crate::plat::parent(&at, os);
    for name in l.beside {
        let mut line = folder.clone();
        if !line.ends_with(b"/") {
            line.push(b'/');
        }
        line.extend_from_slice(name);
        let real = tree.place(&line, os);
        tree.file(line, real, l.host, None, None, 0o755)?;
    }
    let mut path_dirs = Vec::new();
    for p in l.on_path {
        let real = tree.place(p, os);
        if let Some(d) = real.parent() {
            path_dirs.push(d.to_path_buf());
        }
        tree.file(p.clone(), real, l.host, None, None, 0o755)?;
    }
    // The clause over the files just made: this host's own answer for a host line, the line's
    // mode (unix) for a line of the other OS.
    let facts = |p: &[u8]| {
        let real = tree.place(p, os);
        let file = std::fs::metadata(&real).is_ok_and(|m| m.is_file());
        let exec = if l.host {
            sys::may_exec(&real)
        } else {
            l.mode.is_some_and(|m| m & 0o100 != 0)
        };
        Facts { file, exec }
    };
    let (start, runs) = exec_rule(l.path, l.cwd, os, facts);
    let runs = match (runs, l.host) {
        (Some(runs), true) => {
            // What the start hands the OS: the file (where it is here), or today's unix bare
            // name, which execvp looks up on the PATH below.
            let (prog, shown) = match &runs {
                Runs::File(line) => (tree.place(line, os).into_os_string(), line.clone()),
                Runs::PathSearch(name) => (sys::os_from_bytes(name.clone())?, name.clone()),
            };
            let mut o = Opts {
                timeout_ms: 20_000,
                stdin: Some(b"{\"id\":0,\"in\":{\"self\":true}}\n".to_vec()),
                ..Opts::default()
            };
            if !l.cwd.is_empty() {
                o.cwd = Some(tree.place(l.cwd, os));
            }
            if !path_dirs.is_empty() {
                let joined = std::env::join_paths(&path_dirs).map_err(|e| format!("PATH: {e}"))?;
                o.env.push(("PATH".into(), Some(joined)));
            }
            let argv = vec![
                prog.clone(),
                "__test".into(),
                "w_proc_4".into(),
                "--root".into(),
                ctx.root.clone().into_os_string(),
            ];
            let r = run(&argv, &o);
            if !r.started {
                return Err(format!(
                    "the start of {} started nothing (exit {})",
                    String::from_utf8_lossy(&shown),
                    r.exit
                ));
            }
            match tree.ran(&r.out) {
                Some(p) => Some(p),
                None => {
                    return Err(format!(
                        "the start of {} ran (exit {}) but no stub answered: {:?}",
                        String::from_utf8_lossy(&shown),
                        r.exit,
                        String::from_utf8_lossy(&r.out)
                    ));
                }
            }
        }
        // A line of the other OS: the clause's answer; a bare name as execvp would find it
        // among the line's PATH files (each made with an execute bit).
        (Some(Runs::File(p)), false) => Some(p),
        (Some(Runs::PathSearch(name)), false) => l
            .on_path
            .iter()
            .find(|p| p.rsplit(|&c| c == b'/').next() == Some(name.as_slice()))
            .cloned(),
        (None, _) => None,
    };
    Ok(Tv::Obj(vec![
        ("executable".into(), Tv::Bool(start != Start::None)),
        ("start".into(), Tv::Str(start.name().into())),
        ("runs".into(), runs.map_or(Tv::Null, |p| Tv::text(&p))),
    ]))
}

// --------------------------------------------------------------------- __test proc_run

fn num_u64(v: &Tv, what: &str) -> Result<u64, String> {
    match v {
        Tv::Num(n) => n
            .parse::<u64>()
            .map_err(|_| format!("{what}: not a whole number >= 0")),
        _ => Err(format!("{what}: not a number")),
    }
}

fn proc_run(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let Tv::Obj(kv) = input else {
        return Err("in: not an object".into());
    };
    if let Some(name) = input.get("which") {
        if kv.len() != 1 {
            return Err("in: `which` goes alone".into());
        }
        let name = name.as_str().ok_or("in.which: not a string")?;
        let p = which(name);
        let v = match p {
            Some(p) => Tv::text(&sys::os_bytes(p.as_os_str())),
            None => Tv::Null,
        };
        return Ok(Tv::Obj(vec![("which".into(), v)]));
    }
    let mut argv = None;
    let mut sigpipe = false;
    let mut std_start = false;
    let mut o = Opts::default();
    for (k, v) in kv {
        match k.as_str() {
            "argv" => {
                let a = v.as_arr().ok_or("in.argv: not an array")?;
                let mut list = Vec::with_capacity(a.len());
                for x in a {
                    list.push(sys::os_from_bytes(ctx.bytes(x)?)?);
                }
                argv = Some(list);
            }
            "timeout_ms" => o.timeout_ms = num_u64(v, "in.timeout_ms")?,
            "max_out" => o.max_out = num_u64(v, "in.max_out")? as usize,
            "stdin" => o.stdin = Some(ctx.bytes(v)?),
            "cwd" => o.cwd = Some(PathBuf::from(sys::os_from_bytes(ctx.bytes(v)?)?)),
            "env" => {
                let Tv::Obj(pairs) = v else {
                    return Err("in.env: not an object".into());
                };
                for (name, val) in pairs {
                    let val = match val {
                        Tv::Null => None,
                        other => Some(sys::os_from_bytes(ctx.bytes(other)?)?),
                    };
                    o.env.push((OsString::from(name), val));
                }
            }
            "sigpipe" => {
                if v.as_str() != Some("ignore") {
                    return Err("in.sigpipe: only \"ignore\"".into());
                }
                sigpipe = true;
            }
            "start" => {
                if v.as_str() != Some("std") {
                    return Err("in.start: only \"std\"".into());
                }
                std_start = true;
            }
            other => return Err(format!("in: unknown key {other:?}")),
        }
    }
    let argv = argv.ok_or("in: no argv")?;
    if sigpipe {
        sys::set_sigpipe_ignored(true);
    }
    let r = run_as(&argv, &o, std_start);
    if sigpipe {
        sys::set_sigpipe_ignored(false);
    }
    Ok(Tv::Obj(vec![
        ("exit".into(), Tv::num(r.exit)),
        ("out".into(), Tv::text(&r.out)),
        ("timed_out".into(), Tv::Bool(r.timed_out)),
        ("started".into(), Tv::Bool(r.started)),
    ]))
}

/// This file's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[
        Builtin {
            name: "proc_run",
            run: proc_run,
        },
        Builtin {
            name: "w_proc_4",
            run: w_proc_4,
        },
    ]
}

#[cfg(test)]
mod tests {
    // run() itself is tested through the binary (tests/proc_run.rs): it takes a
    // `exit::child_wait()`, and exit.rs's own test of the catch list runs in this process.
    use super::*;

    /// The few that a unit test needs, while exit.rs's test of the catch list does not run.
    #[cfg(unix)]
    fn run(argv: &[OsString], o: &Opts) -> Outcome {
        let lock = &crate::exit::CATCHES_IN_USE;
        let _mine = lock.read().unwrap_or_else(|e| e.into_inner());
        super::run(argv, o)
    }

    /// The leader ends after the TERM, in the first sleep of the 300 ms (it is reaped then) or in the
    /// last (it is not reaped yet); its descendant ignores TERM. Both helpers go on to the end of the
    /// time and then KILL the group. The leader ends only when the test's sleep says so (`go`), so no
    /// timing decides.
    ///
    /// Both hold the write end of a pipe (`held`): it reads to its end once none of them is left, so
    /// no process is looked for, or signalled, by its number. Whatever fails, nothing stays and
    /// nothing waits for ever: every loop has a limit, the two end once the test's folder is gone,
    /// and Perl has an alarm.
    #[cfg(unix)]
    #[test]
    fn a_descendant_that_ignores_term_does_not_outlive_its_leader() {
        use std::io::Read;
        use std::os::unix::process::CommandExt;
        const LEADER: &str = "cd \"$1\" || exit 1\n\
            exec 3> held\n\
            n=0; more() { n=$((n + 1)); [ -e held ] && [ $n -lt 1200 ]; }\n\
            (trap '' TERM; : > deaf; while more; do sleep 0.05; done) &\n\
            trap 'n=0; while [ ! -e go ] && more; do sleep 0.05; done; : > done; exit 0' TERM\n\
            while [ ! -e deaf ] && more; do sleep 0.05; done\n\
            : > ready\n\
            while more; do sleep 0.05; done\n";
        // util::run with a clock that passes the timeout once the leader is ready, and the leader's
        // end in the sleep of that number (15 are 300 ms)
        const PERL: &str = r#"alarm 120; require 'util.pm'; no warnings; my $d = $ARGV[0]; my $n = 0; my $t0 = time;
            *util::clock_ms = sub { -e "$d/ready" || time - $t0 > 30 ? 1000 : 0 };
            *util::sleep_ms = sub {
                return 1 if ++$n != $ARGV[1];
                open(my $f, '>', "$d/go"); close $f;
                my $t = time;
                select(undef, undef, undef, 0.02) until -e "$d/done" || time - $t > 30;
                select(undef, undef, undef, 0.2);
                return 1;
            };
            my $r = util::run(['sh', "$d/leader", $d], timeout_ms => 100);
            print "$r->{exit} $r->{timed_out} $n";"#;
        /// The leader, waited for whichever way the test ends.
        struct Mine(Kid);
        impl Drop for Mine {
            fn drop(&mut self) {
                self.0.kill();
                let _ = self.0.wait();
            }
        }
        let wait_for = |p: &Path| {
            let t0 = Instant::now();
            while !p.exists() {
                assert!(t0.elapsed() < Duration::from_secs(30), "no {}", p.display());
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        for (native, end) in [(true, 1), (true, 15), (false, 1), (false, 15)] {
            let t = Tmp::new("deaf");
            let d = &t.0;
            std::fs::write(d.join("leader"), LEADER).unwrap();
            let held = d.join("held");
            let made = Command::new("mkfifo").arg(&held).status().unwrap();
            assert!(made.success(), "mkfifo");
            // open both ways, a pipe waits for nobody; `both` stays until the leader has its end
            let both = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&held)
                .unwrap();
            let mut read = std::fs::File::open(&held).unwrap();
            if native {
                let mut c = Command::new("sh");
                c.arg(d.join("leader")).arg(d).process_group(0);
                let mut child = Mine(Kid::Std(c.spawn().unwrap()));
                let group = sys::Group::start(&child.0).unwrap();
                wait_for(&d.join("ready"));
                let (sleeps, kills) = (std::cell::Cell::new(0), sys::KILLS.get());
                stop(
                    &group,
                    &mut child.0,
                    || Duration::from_millis(sleeps.get() * REAP_STEP_MS),
                    |_| {
                        sleeps.set(sleeps.get() + 1);
                        if sleeps.get() == end {
                            std::fs::write(d.join("go"), b"").unwrap();
                            wait_for(&d.join("done"));
                            std::thread::sleep(Duration::from_millis(200));
                        }
                    },
                );
                assert_eq!(sleeps.get(), 15, "KILL at the end of the time");
                assert_eq!(sys::KILLS.get(), kills + 1);
            } else {
                let o = Command::new("perl")
                    .arg("-I")
                    .arg(crate::testkit::repo_dir().join("plugin/helper/lib"))
                    .args(["-e", PERL])
                    .arg(d)
                    .arg(end.to_string())
                    .output()
                    .unwrap();
                assert_eq!(String::from_utf8_lossy(&o.stdout), "-1 1 15", "{o:?}");
            }
            assert!(d.join("ready").exists() && d.join("done").exists());
            drop(both);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut b = Vec::new();
                let _ = tx.send(read.read_to_end(&mut b).is_ok());
            });
            let ended = rx.recv_timeout(Duration::from_secs(10));
            assert_eq!(
                ended,
                Ok(true),
                "native {native}, {end}: the descendant is left"
            );
        }
    }

    /// The writer's thread gets no processor until long after the deadline: the run still waits for
    /// it to close the pipe, and only then sends TERM. The child looks at its stdin when the TERM
    /// comes: at its end with nothing in it, not still open.
    #[cfg(unix)]
    #[test]
    fn stdin_is_closed_before_the_term() {
        const CHILD: &str = r#"use Fcntl; my $d = $ARGV[0];
            my $put = sub { open(my $f, '>', "$d/$_[0].new"); print $f $_[1]; close $f; rename("$d/$_[0].new", "$d/$_[0]") };
            fcntl(STDIN, F_SETFL, O_NONBLOCK) or die;
            $SIG{TERM} = sub { my $n = sysread(STDIN, my $b, 9); $put->('saw', $n // 'open'); exit 0 };
            $put->('ready', '');
            select(undef, undef, undef, 0.05) for 1 .. 1200;"#;
        for scale in [1, 4, 16] {
            let t = Tmp::new("late-writer");
            let argv = [
                "perl".into(),
                "-e".into(),
                CHILD.into(),
                t.0.clone().into_os_string(),
            ];
            let o = Opts {
                timeout_ms: 1000 * scale,
                stdin: Some(b"input".to_vec()),
                ..Opts::default()
            };
            WRITER.set(Some(Writer::Late(Duration::from_millis(
                1000 * scale + 1500,
            ))));
            GIVEN.set(false);
            let r = run(&argv, &o);
            WRITER.set(None);
            assert_eq!((r.exit, r.timed_out, r.started), (-1, true, true));
            if !GIVEN.get() {
                eprintln!("budget x{scale}: the start took all the time, no writer had the pipe");
            } else if t.0.join("ready").exists() {
                // (no file: it was not done within the 300 ms before the KILL)
                match std::fs::read_to_string(t.0.join("saw")) {
                    Ok(saw) => return assert_eq!(saw, "0"),
                    Err(_) => eprintln!("budget x{scale}: the child did not answer the TERM"),
                }
            }
        }
        panic!("neither the child nor its writer got going within the budget");
    }

    /// With no thread to write its stdin the program is never started. (The system's answer takes a
    /// second here, time for one that was started to leave its mark.)
    #[cfg(unix)]
    #[test]
    fn a_program_whose_stdin_nobody_can_write_is_not_started() {
        let t = Tmp::new("no-writer");
        let mark = t.0.join("ran");
        let argv = [
            "sh".into(),
            "-c".into(),
            ": > \"$1\"; cat".into(),
            "sh".into(),
            mark.clone().into_os_string(),
        ];
        let mut o = Opts {
            timeout_ms: 60_000,
            stdin: Some(b"input".to_vec()),
            ..Opts::default()
        };
        WRITER.set(Some(Writer::None(Duration::from_secs(1))));
        let r = run(&argv, &o);
        let ran = mark.exists();
        // an empty stdin needs no thread
        o.stdin = Some(Vec::new());
        let empty = run(&argv, &o);
        WRITER.set(None);
        assert_eq!((r.exit, r.timed_out, r.started), (-1, false, false));
        assert!(!ran, "the program ran");
        assert_eq!((empty.exit, &empty.out[..]), (0, &b""[..]));
        // the next run has its writer
        o.stdin = Some(b"input".to_vec());
        let r = run(&argv, &o);
        assert_eq!((r.exit, &r.out[..]), (0, &b"input"[..]));
    }

    /// A part of a millisecond left is time left: a child that ends within it ended in time.
    #[test]
    fn the_last_part_of_a_millisecond_counts() {
        let now = std::cell::Cell::new(Duration::from_micros(99_300));
        let sleep = |d| now.set(now.get() + d);
        // the child ends 0.5 ms later
        let ended = || (now.get() >= Duration::from_micros(99_800)).then_some(0);
        assert_eq!(end_in_time(100, || now.get(), sleep, ended), Some(0));
        // at the limit there is the last look and no wait
        now.set(Duration::from_millis(100));
        let looks = std::cell::Cell::new(0);
        let look = || {
            looks.set(looks.get() + 1);
            None::<i32>
        };
        assert_eq!(end_in_time(100, || now.get(), sleep, look), None);
        assert_eq!((looks.get(), now.get()), (1, Duration::from_millis(100)));
    }

    /// A group that ends on TERM is not waited for longer, and gets no KILL.
    #[cfg(unix)]
    #[test]
    fn a_group_that_ends_on_term_is_let_go() {
        use std::os::unix::process::CommandExt;
        let mut c = Command::new("sleep");
        c.arg("60").process_group(0);
        let mut child = Kid::Std(c.spawn().unwrap());
        let group = sys::Group::start(&child).unwrap();
        let looks = std::cell::Cell::new(0);
        // the clock moves only here, so the 300 ms never pass
        let nap = |_| {
            looks.set(looks.get() + 1);
            assert!(looks.get() < 3000, "the ended group is still waited for");
            std::thread::sleep(Duration::from_millis(10));
        };
        let kills = sys::KILLS.get();
        stop(&group, &mut child, || Duration::ZERO, nap);
        assert_eq!(sys::KILLS.get(), kills, "a KILL after the group's end");
        assert!(!group.any_left());
        assert_eq!(child.ended(), Some(143));
    }

    #[cfg(unix)]
    #[test]
    fn status_codes_follow_perl() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status_code(std::process::ExitStatus::from_raw(3 << 8)), 3);
        assert_eq!(status_code(std::process::ExitStatus::from_raw(15)), 143);
        // A core dump flag (0x80) is not part of the number, as Perl's `$st & 127`.
        assert_eq!(
            status_code(std::process::ExitStatus::from_raw(0x80 | 6)),
            134
        );
    }

    #[cfg(unix)]
    #[test]
    fn start_failures_map_to_perls_codes() {
        let e = |n| std::io::Error::from_raw_os_error(n);
        assert_eq!(start_failure(&e(libc::ENOENT), None), (127, false));
        assert_eq!(start_failure(&e(libc::EACCES), None), (127, false));
        assert_eq!(start_failure(&e(libc::EMFILE), None), (-1, false));
        assert_eq!(start_failure(&e(libc::EAGAIN), None), (-1, false));
        let nowhere = Path::new("/nonexistent-store-test/x");
        assert_eq!(start_failure(&e(libc::ENOENT), Some(nowhere)), (126, true));
        assert_eq!(
            start_failure(&e(libc::ENOENT), Some(Path::new("/"))),
            (127, false)
        );
        let invalid = std::io::Error::new(std::io::ErrorKind::InvalidInput, "nul");
        assert_eq!(start_failure(&invalid, None), (127, false));
    }

    #[cfg(unix)]
    #[test]
    fn which_follows_util_pm() {
        let p = |s: &str| Some(OsString::from(s));
        assert_eq!(
            sys::which("sh", p("/nonexistent::/bin")),
            Some(PathBuf::from("/bin/sh"))
        );
        assert_eq!(sys::which("sh", p("")), None);
        assert_eq!(sys::which("sh", None), None);
        // A trailing `/` on a PATH part is kept: Perl joins "$d/$name".
        assert_eq!(
            sys::which("sh", p("/bin/")),
            Some(PathBuf::from("/bin//sh"))
        );
        // A name with `/` only needs -x: a folder passes, as in Perl.
        assert_eq!(sys::which("/bin", None), Some(PathBuf::from("/bin")));
        assert_eq!(sys::which("/nonexistent/sh", p("/nonexistent-dir")), None);
        // A name with `/` that is not -x falls through to the PATH loop ("$d/$name").
        assert_eq!(
            sys::which("/sh", p("/nonexistent-dir:/bin")),
            Some(PathBuf::from("/bin//sh"))
        );
        assert_eq!(
            sys::which("bin/sh", p("/")),
            Some(PathBuf::from("//bin/sh"))
        );
        // A folder on PATH named like the program is skipped (-f).
        assert_eq!(sys::which("bin", p("/")), None);
    }

    #[cfg(unix)]
    #[test]
    fn c_strings_end_at_the_first_nul() {
        assert_eq!(sys::c_cut(std::ffi::OsStr::new("a\0b\0c")), "a");
        assert_eq!(sys::c_cut(std::ffi::OsStr::new("\0")), "");
        assert_eq!(sys::c_cut(std::ffi::OsStr::new("abc")), "abc");
        let o = c_strings(&Opts {
            env: vec![("A\0B".into(), Some("x\0y".into())), ("C\0".into(), None)],
            cwd: Some(PathBuf::from("/\0tmp")),
            stdin: Some(b"a\0b".to_vec()),
            ..Opts::default()
        });
        assert_eq!(
            o.env,
            vec![("A".into(), Some("x".into())), ("C".into(), None)]
        );
        assert_eq!(o.cwd, Some(PathBuf::from("/")));
        // stdin is bytes on a pipe, not a C string.
        assert_eq!(o.stdin, Some(b"a\0b".to_vec()));
    }

    type EnvList = Vec<(OsString, Option<OsString>)>;

    fn git_env(prog: &str, env: EnvList) -> EnvList {
        git_optional_locks(
            std::ffi::OsStr::new(prog),
            Opts {
                env,
                ..Opts::default()
            },
        )
        .env
    }

    /// W-PROC-4's cwd rule: under Windows rules every child gets the variable at 1, a caller's
    /// entry for it in any letter case (set or unset) replaced; under unix rules the list stays
    /// as given.
    #[test]
    fn windows_children_skip_the_current_folder() {
        let rule = |env: EnvList, windows: bool| {
            exe_path_rule(
                Opts {
                    env,
                    ..Opts::default()
                },
                windows,
            )
            .env
        };
        let on: (OsString, Option<OsString>) = (NO_CWD_EXE.into(), Some("1".into()));
        let lc: (OsString, Option<OsString>) = ("LC_ALL".into(), Some("C".into()));
        assert_eq!(rule(vec![], true), vec![on.clone()]);
        assert_eq!(rule(vec![lc.clone()], true), vec![lc.clone(), on.clone()]);
        for other in [
            (NO_CWD_EXE.into(), Some("0".into())),
            ("NODEFAULTCURRENTDIRECTORYINEXEPATH".into(), Some("".into())),
            ("nodefaultcurrentdirectoryinexepath".into(), None),
        ] {
            assert_eq!(
                rule(vec![other.clone(), lc.clone()], true),
                vec![lc.clone(), on.clone()],
                "{other:?}"
            );
            assert_eq!(rule(vec![other.clone()], false), vec![other]);
        }
        assert_eq!(rule(vec![], false), vec![]);
        // `run` applies it after PF-1, so a git child gets both.
        let git = exe_path_rule(
            git_optional_locks(std::ffi::OsStr::new("git"), Opts::default()),
            true,
        );
        assert_eq!(
            git.env,
            vec![("GIT_OPTIONAL_LOCKS".into(), Some("0".into())), on]
        );
    }

    #[test]
    fn git_children_get_optional_locks_off() {
        let off = ("GIT_OPTIONAL_LOCKS".into(), Some("0".into()));
        assert_eq!(git_env("git", vec![]), vec![off.clone()]);
        assert_eq!(git_env("/usr/bin/git", vec![]), vec![off.clone()]);
        let lc: (OsString, Option<OsString>) = ("LC_ALL".into(), Some("C".into()));
        assert_eq!(
            git_env("git", vec![lc.clone()]),
            vec![lc.clone(), off.clone()]
        );
        // lib/git.pm's runner passes 0 itself: still one entry, 0
        assert_eq!(
            git_env("git", vec![off.clone(), lc.clone()]),
            vec![lc.clone(), off.clone()]
        );
        // not git: the caller's entries stay as given
        let two: (OsString, Option<OsString>) = ("GIT_OPTIONAL_LOCKS".into(), Some("2".into()));
        assert_eq!(git_env("sh", vec![two.clone()]), vec![two]);
        for p in ["gitk", "git-lfs", "/usr/bin/git/x", "sh", "mygit", ""] {
            assert_eq!(git_env(p, vec![]), vec![], "{p}");
        }
        assert_eq!(git_env("GIT.EXE", vec![]).len(), usize::from(cfg!(windows)));
        assert_eq!(git_env("git.exe", vec![]).len(), usize::from(cfg!(windows)));
    }

    /// PF-1 has no escape hatch: a caller's other value for a git child is a programming error
    /// (debug assertion), and a build without debug assertions still sends 0.
    #[test]
    fn git_children_refuse_another_optional_locks_value() {
        for v in [Some("2"), Some(""), None] {
            let entry: (OsString, Option<OsString>) =
                ("GIT_OPTIONAL_LOCKS".into(), v.map(OsString::from));
            let r = std::panic::catch_unwind(|| git_env("git", vec![entry]));
            if cfg!(debug_assertions) {
                assert!(r.is_err(), "{v:?} accepted");
            } else {
                assert_eq!(
                    r.unwrap(),
                    vec![("GIT_OPTIONAL_LOCKS".into(), Some("0".into()))]
                );
            }
        }
    }

    /// A folder of its own under the temp folder, removed at the end.
    #[cfg(unix)]
    struct Tmp(PathBuf);

    #[cfg(unix)]
    impl Tmp {
        fn new(tag: &str) -> Tmp {
            Tmp(crate::testkit::fresh_dir(&format!("run-{tag}")).unwrap())
        }
    }

    #[cfg(unix)]
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_bare_name_is_searched_as_execvp_does() {
        use std::os::unix::fs::PermissionsExt;
        let os = |s: &str| OsString::from(s);
        let with = |path: Option<&str>, cwd: Option<&Path>| Opts {
            env: vec![(os("PATH"), path.map(os))],
            cwd: cwd.map(Path::to_path_buf),
            ..Opts::default()
        };
        let prog = std::ffi::OsStr::new("ns");
        // as started, and as handed to /bin/sh: an empty part is the current folder
        assert_eq!(
            sys::on_path(prog, &with(Some("bin::/x"), None)),
            Some(vec![
                (os("bin/ns"), os("bin/ns")),
                (os("./ns"), os("ns")),
                (os("/x/ns"), os("/x/ns")),
            ])
        );
        // a part too long for any path is left out
        let long = |n| sys::on_path(prog, &with(Some(&format!("{}:/x", "y".repeat(n))), None));
        assert_eq!(long(4096), Some(vec![(os("/x/ns"), os("/x/ns"))]));
        assert_eq!(long(4095).unwrap().len(), 2);
        let unset = sys::on_path(prog, &with(None, None)).unwrap();
        assert_eq!(unset[1].0, os("/usr/bin/ns"));
        // a name with a `/` is not searched
        assert_eq!(
            sys::on_path(std::ffi::OsStr::new("./x"), &with(None, None)),
            None
        );

        // the search passes over a file whose interpreter is not there, one that may not be run
        // and a folder, and the script behind them is the one /bin/sh gets, not the first of them
        let t = Tmp::new("noexec");
        for (d, text, mode) in [
            ("a", "#!/nonexistent/interpreter\n", 0o755),
            ("b", "echo no\n", 0o644),
            ("d", "echo \"d $1\"\n", 0o755),
            ("e", "echo no\n", 0o755),
        ] {
            std::fs::create_dir_all(t.0.join(d)).unwrap();
            let f = t.0.join(d).join("ns");
            std::fs::write(&f, text).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        std::fs::create_dir_all(t.0.join("c/ns")).unwrap();
        let go = |path: &str| {
            let o = Opts {
                timeout_ms: 60_000,
                ..with(Some(path), Some(&t.0))
            };
            let r = run(&[os("ns"), os("x")], &o);
            (r.exit, String::from_utf8(r.out).unwrap())
        };
        assert_eq!(go("a:b:c:none:d:e"), (0, "d x\n".to_string()));
        assert_eq!(go("a:b:c"), (127, String::new()));
    }

    /// The search goes over the PATH once: what appears behind it is not seen, and the script that
    /// was reached is the one /bin/sh gets.
    #[cfg(unix)]
    #[test]
    fn the_search_goes_on_as_glibcs_does() {
        let os = |s: &str| OsString::from(s);
        let go = |errors: &[i32]| {
            let files = (0..errors.len())
                .map(|k| (os(&format!("at{k}")), os(&format!("written{k}"))))
                .collect();
            let mut tried = Vec::new();
            let r = walk(
                files,
                |f| {
                    let e = errors[tried.len()];
                    tried.push(f.to_os_string());
                    match e {
                        0 => Ok(f.to_os_string()),
                        e => Err(std::io::Error::from_raw_os_error(e)),
                    }
                },
                |f| Ok(os(&format!("sh {}", f.to_str().unwrap()))),
                &|| false,
            );
            (r.map_err(|e| e.raw_os_error()), tried.len())
        };
        let on = [
            libc::ENOENT,
            libc::EACCES,
            libc::ENOTDIR,
            libc::ESTALE,
            libc::ENODEV,
            libc::ETIMEDOUT,
        ];
        for e in on {
            assert_eq!(go(&[e, 0, 0]), (Ok(os("at1")), 2), "{e}");
            assert_eq!(go(&[e, libc::ENOEXEC, 0]), (Ok(os("sh written1")), 2));
            assert_eq!(go(&[e]), (Err(Some(e)), 1));
        }
        for e in [libc::EMFILE, libc::ENOMEM, libc::EAGAIN] {
            assert_eq!(go(&[e, 0]), (Err(Some(e)), 1), "{e}");
        }
    }

    /// A file whose start used the time up is the last one: neither the next file nor /bin/sh is
    /// started after the deadline.
    #[cfg(unix)]
    #[test]
    fn the_search_ends_at_the_deadline() {
        use std::cell::Cell;
        // each start takes 3 s of a clock of 5 s
        let go = |errors: &[i32]| {
            let clock = Cell::new(0);
            let mut tried = 0;
            let mut shell = false;
            let r = walk(
                vec![(OsString::from("f"), OsString::from("f")); errors.len()],
                |_| {
                    clock.set(clock.get() + 3);
                    tried += 1;
                    match errors[tried - 1] {
                        0 => Ok(()),
                        e => Err(std::io::Error::from_raw_os_error(e)),
                    }
                },
                |_| {
                    shell = true;
                    Ok(())
                },
                &|| clock.get() >= 5,
            );
            (r.is_ok(), tried, shell)
        };
        let (gone, text) = (libc::ETIMEDOUT, libc::ENOEXEC);
        assert_eq!(go(&[gone, 0]), (true, 2, false));
        assert_eq!(go(&[gone, gone, 0]), (false, 2, false));
        assert_eq!(go(&[text, 0]), (true, 1, true));
        assert_eq!(go(&[gone, text, 0]), (false, 2, false));
    }

    /// With no PATH: "/bin:/usr/bin", and argv[0] stays the name.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_unset_path_is_searched_as_glibc_does() {
        let os = |s: &str| OsString::from(s);
        let unset = Opts {
            env: vec![(os("PATH"), None)],
            timeout_ms: 60_000,
            ..Opts::default()
        };
        let r = run(&["sh", "-c", "echo $0"].map(os), &unset);
        assert_eq!((r.exit, &r.out[..]), (0, &b"sh\n"[..]));
        let r = run(&[os("no-such-program-store-test")], &unset);
        assert_eq!((r.exit, r.started), (127, false));
    }

    #[cfg(unix)]
    #[test]
    fn perl_x_matches_perl_on_system_files() {
        // Files this user does not own, so the group and other branches of Perl's rule are
        // reached (the temp files of perl_x_matches_perl are all the owner's): every entry of
        // a few system folders, against Perl's own -x in one perl run. As root (a container)
        // every entry: root's own branch of the rule.
        use std::os::unix::fs::MetadataExt;
        // SAFETY: a plain id getter.
        let me = unsafe { libc::geteuid() };
        let mut paths = Vec::new();
        for d in [
            "/bin",
            "/usr/bin",
            "/usr/sbin",
            "/etc",
            "/var",
            "/var/db",
            "/var/log",
            "/usr/libexec",
            "/usr/local",
            "/private/var/db",
            "/private/var/log",
            "/Library",
            "/Applications",
        ] {
            let Ok(rd) = std::fs::read_dir(d) else {
                continue;
            };
            for e in rd.flatten().take(200) {
                let p = e.path();
                if std::fs::metadata(&p).is_ok_and(|m| me == 0 || m.uid() != me)
                    && let Some(s) = p.to_str()
                    && !s.contains('\n')
                {
                    paths.push(s.to_string());
                }
            }
        }
        assert!(!paths.is_empty());
        let perl = std::process::Command::new("perl")
            .args(["-e", "print((-x $_) ? 1 : 0) for @ARGV"])
            .args(&paths)
            .output()
            .unwrap();
        let theirs = String::from_utf8(perl.stdout).unwrap();
        assert_eq!(theirs.len(), paths.len());
        for (p, want) in paths.iter().zip(theirs.chars()) {
            // A path that changed in between (a log file) answers no on both sides.
            let ours = sys::which(p, None).is_some();
            assert_eq!(ours, want == '1', "{p}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn perl_x_matches_perl() {
        // Mode bits against Perl's own -x for a temp file per mode (perl is on every unix
        // host this runs on: the helper needs it).
        let dir = crate::testkit::fresh_dir("run-x").unwrap();
        use std::os::unix::fs::PermissionsExt;
        for mode in [0o000, 0o100, 0o010, 0o001, 0o700, 0o644, 0o755, 0o711] {
            let f = dir.join(format!("m{mode:o}"));
            std::fs::write(&f, b"").unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(mode)).unwrap();
            let ours = std::fs::metadata(&f).is_ok_and(|m| m.is_file())
                && sys::which(f.to_str().unwrap(), None).is_some();
            let perl = std::process::Command::new("perl")
                .args(["-e", "print((-x $ARGV[0]) ? 1 : 0)"])
                .arg(&f)
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&perl.stdout),
                if ours { "1" } else { "0" },
                "mode {mode:o}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_builtin_refuses_bad_lines() {
        let ctx = Ctx {
            root: crate::testkit::repo_dir().to_path_buf(),
        };
        for bad in [
            r#"[]"#,
            r#"{}"#,
            r#"{"argv":"sh"}"#,
            r#"{"argv":["sh"],"timeout":1}"#,
            r#"{"argv":["sh"],"timeout_ms":-1}"#,
            r#"{"argv":["sh"],"env":[]}"#,
            r#"{"which":"sh","argv":[]}"#,
            r#"{"argv":["sh"],"sigpipe":"default"}"#,
            r#"{"argv":["sh"],"sigpipe":true}"#,
        ] {
            let v = Tv::parse(bad.as_bytes()).unwrap();
            assert!(proc_run(&ctx, &v).is_err(), "{bad}");
        }
    }

    /// W-PROC-4's executable clause under both rule sets, on any OS (the files as `facts`).
    #[test]
    fn exec_rule_reads_the_path_as_given() {
        use crate::plat::OsKind;
        let w = OsKind::Windows;
        let u = OsKind::Unix;
        let file = |_: &[u8]| Facts {
            file: true,
            exec: false,
        };
        let rule = |p: &str, os| {
            let (s, r) = exec_rule(p.as_bytes(), b"C:/w", os, file);
            let r = r.map(|v| match v {
                Runs::File(v) => String::from_utf8(v).unwrap(),
                Runs::PathSearch(v) => panic!("a Windows PATH search: {v:?}"),
            });
            (s, r)
        };
        let some = |s: &str| Some(s.to_string());
        assert_eq!(rule(r"C:\q\Q.CMD", w), (Start::Batch, some("C:/q/Q.CMD")));
        assert_eq!(rule("c:/q/q.Com", w), (Start::Direct, some("C:/q/q.Com")));
        assert_eq!(
            rule(r"\\?\C:\q\q.bat", w),
            (Start::Batch, some("C:/q/q.bat"))
        );
        assert_eq!(
            rule("//srv/s/q.exe", w),
            (Start::Direct, some("//srv/s/q.exe"))
        );
        for none in [
            "q.exe",
            r"bin\q.cmd",
            "C:q.exe",
            r"\q\q.exe",
            "/c/q/q.exe",
            "C:/q/q",
            "C:/q/q.ps1",
            "C:/q/q.exe.txt",
            "C:/q/q.exe.",
            "C:/q/q.py",
            "",
        ] {
            assert_eq!(rule(none, w), (Start::None, None), "{none:?}");
        }
        let missing = |_: &[u8]| Facts::default();
        assert_eq!(
            exec_rule(b"C:/q/q.exe", b"", w, missing),
            (Start::None, None)
        );
        // w_proc_4's win-com-exe-beside and win-cmd-exe-beside on every host: the clause names
        // the checked file, never `<file>.exe` beside it (on Windows `start` then starts that
        // file by its own name: sys::spawn_own, or cmd.exe for the batch file)
        let beside = |p: &[u8]| Facts {
            file: p.starts_with(b"C:/q/queue."),
            exec: false,
        };
        assert_eq!(
            exec_rule(b"C:/q/queue.com", b"", w, beside),
            (Start::Direct, Some(Runs::File(b"C:/q/queue.com".to_vec())))
        );
        assert_eq!(
            exec_rule(b"C:/q/queue.cmd", b"", w, beside),
            (Start::Batch, Some(Runs::File(b"C:/q/queue.cmd".to_vec())))
        );
        // unix: the execute bit, a relative path read against the cwd
        let x = |_: &[u8]| Facts {
            file: true,
            exec: true,
        };
        let f = |p: &[u8]| Runs::File(p.to_vec());
        assert_eq!(
            exec_rule(b"bin/q", b"/srv/w", u, x),
            (Start::Direct, Some(f(b"/srv/w/bin/q")))
        );
        assert_eq!(
            exec_rule(b"bin/q", b"/srv/w/", u, x),
            (Start::Direct, Some(f(b"/srv/w/bin/q")))
        );
        assert_eq!(
            exec_rule(b"/srv/q.exe", b"", u, x),
            (Start::Direct, Some(f(b"/srv/q.exe")))
        );
        assert_eq!(exec_rule(b"/srv/q", b"", u, file), (Start::None, None));
        assert_eq!(exec_rule(b"", b"/srv", u, x), (Start::None, None));
        // a relative path with no absolute cwd is not executable
        assert_eq!(exec_rule(b"bin/q", b"", u, x), (Start::None, None));
        assert_eq!(exec_rule(b"q", b"srv", u, x), (Start::None, None));
    }

    /// Unix keeps today's bare-name split (platform.json W-PROC-4;
    /// narrowing it is open): the check reads `<cwd>/<name>` (queue.pm's -f and -x), the start hands execvp the
    /// bare name, so PATH picks the file that runs, and a PATH copy alone is not executable.
    #[test]
    fn exec_rule_keeps_the_unix_bare_name_split() {
        use crate::plat::OsKind;
        let u = OsKind::Unix;
        let in_cwd = |p: &[u8]| Facts {
            file: p == b"/srv/w/queue",
            exec: p == b"/srv/w/queue",
        };
        assert_eq!(
            exec_rule(b"queue", b"/srv/w", u, in_cwd),
            (Start::Direct, Some(Runs::PathSearch(b"queue".to_vec())))
        );
        let only_on_path = |p: &[u8]| Facts {
            file: p == b"/srv/bin/queue",
            exec: p == b"/srv/bin/queue",
        };
        assert_eq!(
            exec_rule(b"queue", b"/srv/w", u, only_on_path),
            (Start::None, None)
        );
        // never `<cwd>/<name>` as the program
        let all = |_: &[u8]| Facts {
            file: true,
            exec: true,
        };
        assert_ne!(
            exec_rule(b"queue", b"/srv/w", u, all).1,
            Some(Runs::File(b"/srv/w/queue".to_vec()))
        );
    }

    /// std's `<program>.exe` preference, which Windows' `start` avoids (W-PROC-4).
    #[test]
    fn std_appends_exe_is_seen() {
        assert!(std_appends_exe(br"C:\q\queue.com"));
        assert!(std_appends_exe(br"C:\q\QUEUE.COM"));
        assert!(
            std_appends_exe(br"C:\q\queue.bat"),
            "std extends a batch file too"
        );
        assert!(std_appends_exe(br"C:\q\queue"));
        // a .exe program is started as named; a bare name is searched, not extended
        assert!(!std_appends_exe(br"C:\q\queue.com.exe"));
        assert!(!std_appends_exe(br"C:\q\queue.EXE"));
        assert!(!std_appends_exe(b"queue.com"));
        // std's is_file_name looks at `/` and `\` only: a drive-relative name is searched
        assert!(!std_appends_exe(b"C:queue.com"));
        assert!(std_appends_exe(b"C:/queue.com"));
        assert!(std_appends_exe(b"//srv/s/q.com"));
        assert!(std_appends_exe(br"\\?\C:\q\q.com"));
    }

    /// The own start's command line is std's (`std_command_line`; make_command_line).
    #[test]
    fn the_command_line_quotes_as_std() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let line = |prog: &str, args: &[&str]| {
            let a: Vec<Vec<u16>> = args.iter().map(|x| w(x)).collect();
            std_command_line(&w(prog), &a).map(|v| String::from_utf16(&v).unwrap())
        };
        assert_eq!(line(r"C:\q\queue.com", &[]).unwrap(), r#""C:\q\queue.com""#);
        assert_eq!(
            line(
                "C:/Program Files/q/q.com",
                &["__test", "w_proc_4", "--root", r"C:\r"]
            )
            .unwrap(),
            r#""C:/Program Files/q/q.com" __test w_proc_4 --root C:\r"#
        );
        for (arg, quoted) in [
            ("a b", r#""a b""#),
            ("", r#""""#),
            ("tab\tx", "\"tab\tx\""),
            (r"tail\", r"tail\"),
            (r"sp ace\", r#""sp ace\\""#),
            (r#"q"t"#, r#"q\"t"#),
            (r#"b\"q"#, r#"b\\\"q"#),
            (r#"b\\"q"#, r#"b\\\\\"q"#),
            (r"C:\x\y", r"C:\x\y"),
            ("100%", "100%"),
            ("a&b", "a&b"),
            ("caf\u{e9}", "caf\u{e9}"),
        ] {
            assert_eq!(
                line("C:/q/q.com", &[arg]).unwrap(),
                format!(r#""C:/q/q.com" {quoted}"#),
                "{arg:?}"
            );
        }
        assert!(line("C:/q/q.com", &["a\0b"]).is_err());
        assert!(line("C:/q/\0q.com", &[]).is_err());
        assert!(line(r#"C:/q/"q.com"#, &[]).is_err());
        // what a child reads back (W-ENC's split, the reading test_vectors.py checks w_enc
        // with) for a hard argument list: the arguments as given
        let args = ["", "a b", r#"x"y"#, r"c:\dir\", r#"\\"#, "\t"];
        let got = line("C:/q/q.com", &args).unwrap();
        assert_eq!(
            got,
            [r#""C:/q/q.com" "" "a b" x\"y c:\dir\ \\ ""#, "\t\""].concat()
        );
    }

    /// The own start's environment block, with the whole-environment seam faked: this
    /// process's environment is the made-up `inherited` list, never the real one.
    #[test]
    fn the_env_block_merges_as_std() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let inherited = |pairs: &[(&str, &str)]| -> Vec<(Vec<u16>, Vec<u16>)> {
            pairs.iter().map(|(k, v)| (w(k), w(v))).collect()
        };
        let block = |inh: Vec<(Vec<u16>, Vec<u16>)>, ch: &[(&str, Option<&str>)]| {
            let ch: Vec<(Vec<u16>, Option<Vec<u16>>)> =
                ch.iter().map(|(k, v)| (w(k), v.map(w))).collect();
            env_block(inh, &ch).map(|b| {
                assert_eq!(b.last(), Some(&0));
                String::from_utf16(&b[..b.len() - 1])
                    .unwrap()
                    .split('\0')
                    .filter(|e| !e.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
        };
        let got = block(
            inherited(&[
                ("Path", r"C:\w"),
                ("=C:", r"C:\x"),
                ("b", "1"),
                ("A", "2"),
                ("dup", "first"),
                ("DUP", "second"),
                ("STORE_TEST_MODE", "1"),
                ("caf\u{e9}", "x"),
            ]),
            &[
                ("PATH", Some(r"C:\new")),
                ("b", None),
                ("NoDefaultCurrentDirectoryInExePath", Some("1")),
                ("new", Some("v")),
                ("CAF\u{c9}", Some("y")),
            ],
        )
        .unwrap();
        assert_eq!(
            got,
            [
                r"=C:=C:\x",
                "A=2",
                "caf\u{e9}=y",
                "dup=second",
                "new=v",
                "NoDefaultCurrentDirectoryInExePath=1",
                r"Path=C:\new",
                "STORE_TEST_MODE=1",
            ]
        );
        // an empty environment is two NULs; a change alone fills it
        assert_eq!(env_block(Vec::new(), &[]).unwrap(), [0, 0]);
        assert_eq!(block(Vec::new(), &[("X", Some("1"))]).unwrap(), ["X=1"]);
        // a removal of a name that is not there, and a set then a removal of one name
        assert_eq!(
            block(inherited(&[("K", "v")]), &[("gone", None), ("k", None)]).unwrap(),
            Vec::<String>::new()
        );
        // NUL in a name or value
        assert!(block(inherited(&[("K", "v\0w")]), &[]).is_err());
        assert!(block(Vec::new(), &[("K\0", Some("v"))]).is_err());
        // the double NUL ends the block exactly once per entry list
        let b = env_block(inherited(&[("K", "v")]), &[]).unwrap();
        assert_eq!(b, [b'K' as u16, b'=' as u16, b'v' as u16, 0, 0]);
    }

    /// The port of std's batch command line (`bat_command_tail`; std's make_bat_command_line).
    #[test]
    fn the_batch_line_quotes_as_std() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let line = |script: &str, args: &[&str]| {
            let a: Vec<Vec<u16>> = args.iter().map(|x| w(x)).collect();
            bat_command_tail(&w(script), &a).map(|v| String::from_utf16(&v).unwrap())
        };
        assert_eq!(
            line(r"C:\q\queue.cmd", &[]).unwrap(),
            r#"/e:ON /v:OFF /d /c ""C:\q\queue.cmd"""#
        );
        assert_eq!(
            line("C:/q/a b.bat", &["list", "--json", "--session", "s-1"]).unwrap(),
            r#"/e:ON /v:OFF /d /c ""C:/q/a b.bat" list --json --session s-1""#
        );
        for (arg, quoted) in [
            ("a b", r#""a b""#),
            ("", r#""""#),
            (r"tail\", r#""tail\\""#),
            (r"C:\x\y", r"C:\x\y"),
            (r#"q"t"#, r#""q""t""#),
            (r#"b\"q"#, r#""b\\""q""#),
            ("100%", r#""100%%cd:~,%""#),
            ("%PATH%", r#""%%cd:~,%PATH%%cd:~,%""#),
            ("a&b", r#""a&b""#),
            ("^x", r#""^x""#),
            ("lane:auto/x-1_2.3", "lane:auto/x-1_2.3"),
            ("#$*+-./:?@_", "#$*+-./:?@_"),
            ("caf\u{e9}", "caf\u{e9}"),
            ("tab\tx", "\"tab\tx\""),
        ] {
            assert_eq!(
                line("C:/q/q.cmd", &[arg]).unwrap(),
                format!(r#"/e:ON /v:OFF /d /c ""C:/q/q.cmd" {quoted}""#),
                "{arg:?}"
            );
        }
        // the script's own path: a `%` there is protected as in an argument, so cmd.exe
        // expands no variable in it and starts the file that was checked (W-PROC-4)
        assert_eq!(
            line(r"C:\q\%USERNAME%\q.cmd", &["%x"]).unwrap(),
            r#"/e:ON /v:OFF /d /c ""C:\q\%%cd:~,%USERNAME%%cd:~,%\q.cmd" "%%cd:~,%x"""#
        );
        assert_eq!(
            line("C:/100%/q.cmd", &[]).unwrap(),
            r#"/e:ON /v:OFF /d /c ""C:/100%%cd:~,%/q.cmd"""#
        );
        // refused: CR, LF, NUL in an argument; a `"` in the script or a trailing `\`
        for bad in ["a\rb", "a\nb", "a\0b"] {
            assert!(line("C:/q/q.cmd", &["ok", bad]).is_err(), "{bad:?}");
        }
        assert!(line(r#"C:/q/"q.cmd"#, &[]).is_err());
        assert!(line(r"C:\q\", &[]).is_err());
        // a lone surrogate is kept as it is and asks for no quotes
        let mut lone = w("x");
        lone.push(0xD800);
        let got = bat_command_tail(&w("C:/q/q.cmd"), &[lone]).unwrap();
        assert_eq!(got[got.len() - 3..], [b'x' as u16, 0xD800, b'"' as u16]);
    }

    /// `__test w_proc_4` answers an error line for a `..` part in any path it would make, so no
    /// file lands outside the line's temp root.
    #[test]
    fn w_proc_4_refuses_climbing_out() {
        let ctx = Ctx {
            root: crate::testkit::repo_dir().to_path_buf(),
        };
        for bad in [
            r#"{"os":"unix","path":"/../escaped/queue","kind":"file","mode":"0755"}"#,
            r#"{"os":"unix","path":"q","cwd":"/srv/../..","kind":"file","mode":"0755"}"#,
            r#"{"os":"windows","path":"C:\\q\\..\\..\\x.cmd","kind":"file"}"#,
            r#"{"os":"windows","path":"C:/q/q.cmd","kind":"file","beside":["../x.exe"]}"#,
            r#"{"os":"unix","path":"/q/q","kind":"missing","on_path":["/b/../../q"]}"#,
        ] {
            let v = Tv::parse(bad.as_bytes()).unwrap();
            let e = w_proc_4(&ctx, &v).unwrap_err();
            assert!(e.contains("`..`"), "{bad}: {e}");
        }
    }

    /// `Tree::mark` puts the test-stage marker where a helper copy reads it (three folders
    /// above the copy, as `seams::exe_root`), for every depth the vectors' copies sit at, and
    /// never above the tree's root.
    #[test]
    fn w_proc_4_marks_copies_inside_the_tree() {
        use crate::plat::OsKind;
        let w = OsKind::Windows;
        let tree = Tree::new().unwrap();
        let root = crate::plat::fs::path(&tree.root);
        for (line, stage) in [
            ("C:/q/queue.exe", root.clone()),
            ("C:/tools/bin/queue.exe", root.join("C")),
            ("//srv/share/queue.exe", root.join("UNC")),
        ] {
            let real = tree.place(line.as_bytes(), w);
            std::fs::create_dir_all(real.parent().unwrap()).unwrap();
            assert_eq!(real.ancestors().nth(3), Some(stage.as_path()), "{line}");
            tree.mark(&real).unwrap();
            assert!(
                crate::seams::marked(&stage),
                "{line}: no marker at {}",
                stage.display()
            );
        }
        // a copy two folders below the root: its stage would be the root's parent, left alone
        let shallow = tree.place(b"C:/queue.exe", w);
        let above = root.parent().unwrap().to_path_buf();
        let had = above.join(crate::seams::MARK).exists();
        tree.mark(&shallow).unwrap();
        assert_eq!(above.join(crate::seams::MARK).exists(), had);
        tree.remove();
        assert!(!root.exists());
    }

    /// Where `__test w_proc_4` makes the file a line's path names (as the OS would read it).
    #[test]
    fn w_proc_4_places_planted_files() {
        use crate::plat::OsKind;
        let w = OsKind::Windows;
        let at = |p: &str, cwd: &str| {
            named_at(p.as_bytes(), cwd.as_bytes(), w).map(|v| String::from_utf8(v).unwrap())
        };
        assert_eq!(at(r"bin\q.cmd", "C:/w").unwrap(), "C:/w/bin/q.cmd");
        assert_eq!(at(r"\q\q.exe", "C:/w").unwrap(), "C:/q/q.exe");
        assert_eq!(at(r"\q\q.exe", "//srv/s/w").unwrap(), "//srv/s/q/q.exe");
        assert_eq!(at("C:q.exe", "C:/w").unwrap(), "C:/w/q.exe");
        assert_eq!(at("d:q.exe", "C:/w").unwrap(), "D:/q.exe");
        assert_eq!(at("C:/q/q.exe", "").unwrap(), "C:/q/q.exe");
        assert!(at("q.exe", "").is_err());
        assert_eq!(
            named_at(b"bin/q", b"/srv/w", OsKind::Unix).unwrap(),
            b"/srv/w/bin/q".to_vec()
        );
    }
}
