//! The binary's own guard, run directly (not through the launcher, whose supervisor hides the
//! binary's stderr and exit code): the hook-mode guard (exit 0, empty stderr, the watchdog,
//! TERM), command-mode exits (panic 70, not ported 70, usage 64, signals), the exit routine's
//! clean-ups and their budget, and the test seam's refusal outside test mode. The seam
//! STORE_TEST_NATIVE_DO (src/seams.rs) plants each fault.
//!
//! STORE_GUARD_BIN runs them against another build of the same source: a shipped-profile binary
//! from tools/native-build (panic = "abort"), or a musl one with this test binary in a Linux
//! container.
#![cfg(unix)]

use std::io::Write;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

mod common;

fn bin() -> String {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let over = std::env::var("STORE_GUARD_BIN").ok();
    over.unwrap_or_else(|| env!("CARGO_BIN_EXE_store").to_string())
}

/// The repo folder above native/, read at run time, as in the other test files.
fn repo() -> std::path::PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    let dir = dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    std::path::PathBuf::from(dir).join("..")
}

struct Out {
    status: ExitStatus,
    stdout: String,
    stderr: String,
    took: Duration,
}

/// TERM, INT and HUP back at their defaults in the child before exec. A test started where one
/// of them is ignored (a `&` job of a non-interactive shell ignores INT, nohup HUP) would
/// otherwise hand that to the binary, which keeps a signal ignored at start (as Perl does), and
/// the signal tests would fail for a reason that has nothing to do with the change under test.
fn signals_at_default(c: &mut Command) {
    // SAFETY: the closure runs in the child between fork and exec and calls only signal(2),
    // which is async-signal-safe.
    unsafe {
        c.pre_exec(|| {
            for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
                libc::signal(sig, libc::SIG_DFL);
            }
            Ok(())
        });
    }
}

fn cmd(args: &[&str], test_mode: bool, native_do: Option<&str>) -> Command {
    let mut c = Command::new(bin());
    signals_at_default(&mut c);
    c.args(args).env_clear().env("PATH", "/usr/bin:/bin");
    if test_mode {
        c.env("STORE_TEST_MODE", "1");
    }
    if let Some(d) = native_do {
        c.env("STORE_TEST_NATIVE_DO", d);
    }
    c
}

fn run_cmd(mut c: Command, stdin: &[u8]) -> Out {
    let t0 = Instant::now();
    let mut ch = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the store binary");
    let mut i = ch.stdin.take().unwrap();
    let _ = i.write_all(stdin);
    drop(i);
    let o = ch.wait_with_output().unwrap();
    Out {
        status: o.status,
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        took: t0.elapsed(),
    }
}

fn run(args: &[&str], native_do: Option<&str>) -> Out {
    run_cmd(cmd(args, true, native_do), b"")
}

fn hook(event: &str, native_do: &str) -> Out {
    run_cmd(cmd(&["hook", event], true, Some(native_do)), b"{}\n")
}

fn assert_hook_clean(o: &Out, what: &str) {
    assert_eq!(o.status.code(), Some(0), "{what}: {:?}", o.status);
    assert_eq!(o.stderr, "", "{what}: stderr");
}

#[test]
fn hook_mode_exits_0_with_empty_stderr() {
    for (d, what) in [
        ("panic", "a panic"),
        ("stderr=planted", "a stderr write"),
        ("signal=TERM", "TERM"),
        ("signal=INT", "INT"),
        ("signal=HUP", "HUP"),
        (
            "exit=126",
            "exit 126 (the launcher would rerun the hook in Perl)",
        ),
        ("exit=127", "exit 127"),
        ("exit=2", "exit 2 (a hook's block)"),
        ("print=x,panic", "a panic after output"),
    ] {
        let o = hook("Stop", d);
        assert_hook_clean(&o, what);
    }
    let o = hook("Stop", "print=hello");
    assert_hook_clean(&o, "not ported");
    assert_eq!(o.stdout, "hello\n");
}

#[test]
fn hook_watchdog_ends_a_slow_hook() {
    let o = hook("StopFailure", "sleep=20");
    assert_hook_clean(&o, "the watchdog");
    assert!(o.took >= Duration::from_millis(1600), "{:?}", o.took);
    assert!(o.took < Duration::from_millis(4000), "{:?}", o.took);
}

/// A command with no `RUN` yet, of the port's last package.
const UNPORTED: &str = "rulings";

#[test]
fn command_mode_codes() {
    let o = run(&["status"], Some("panic"));
    assert_eq!(o.status.code(), Some(70));
    assert!(
        o.stderr
            .starts_with("status: internal error: planted panic"),
        "{}",
        o.stderr
    );
    assert_eq!(o.stderr.lines().count(), 1);

    let o = run(&[UNPORTED], None);
    assert_eq!(o.status.code(), Some(70));
    assert_eq!(o.stderr, format!("{UNPORTED}: not yet ported\n"));

    for args in [&[][..], &["nosuch"][..]] {
        let o = run(args, None);
        assert_eq!(o.status.code(), Some(64), "{args:?}");
        assert_eq!(o.stderr, "usage: <subcommand> [args]\n");
    }
    let o = run(&["status"], Some("exit=3"));
    assert_eq!(o.status.code(), Some(3));
}

#[test]
fn the_seam_and_test_surface_are_off_outside_test_mode() {
    let o = run_cmd(cmd(&[UNPORTED], false, Some("exit=3")), b"");
    assert_eq!(o.status.code(), Some(70));
    assert_eq!(o.stderr, format!("{UNPORTED}: not yet ported\n"));
    let o = run_cmd(cmd(&["__test", "ping"], false, None), b"");
    assert_eq!(o.status.code(), Some(64));
    let o = run(&["__test", "ping"], None);
    assert_eq!((o.status.code(), o.stdout.as_str()), (Some(0), "ok\n"));
}

#[test]
fn command_mode_dies_by_the_signal_after_the_clean_ups() {
    let dir = common::fresh_dir("guard-tmp");
    for (sig, n) in [("TERM", 15), ("INT", 2), ("HUP", 1)] {
        let tmp = dir.join(sig);
        let d = format!("tmp={},signal={sig},sleep=5", tmp.display());
        let o = run(&["status"], Some(&d));
        assert_eq!(o.status.signal(), Some(n), "{sig}: {:?}", o.status);
        assert!(!tmp.exists(), "{sig}: the temp file was not removed");
        assert_eq!(o.stderr, "");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_signal_catch_maps_the_code() {
    // util::run's rule (child_wait) and wait's (INT 130, TERM 143; HUP left at the default).
    let o2 = run(
        &["status"],
        Some("catch=TERM:143/INT:130,signal=INT,sleep=5"),
    );
    assert_eq!(o2.status.code(), Some(130));
    let o3 = run(
        &["status"],
        Some("catch=TERM:143/INT:130,signal=HUP,sleep=5"),
    );
    assert_eq!(o3.status.signal(), Some(1));
    // The child= seam waits for the child before the signal action runs; send TERM from a
    // second thread instead: the group is stopped and the exit is 143.
    let mut c = cmd(&["status"], true, Some("child=30"));
    let mut ch = c
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    // libc's kill, not a `kill` program: a slim Linux image has none.
    // SAFETY: sends TERM to the child this test started and has not reaped yet.
    let sent = unsafe { libc::kill(ch.id() as libc::pid_t, libc::SIGTERM) };
    assert_eq!(sent, 0);
    let t0 = Instant::now();
    let st = ch.wait().unwrap();
    assert_eq!(st.code(), Some(143), "{st:?}");
    assert!(t0.elapsed() < Duration::from_secs(3));
}

/// The id util::run's child wrote (the seam's `pid=`), or None.
fn read_pid(p: &std::path::Path) -> Option<i32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

/// util::run's child, while it runs: its command line holds the path it wrote its id to.
fn child_of(p: &std::path::Path) -> Option<common::Known> {
    common::Known::find(read_pid(p)?, p.to_str().unwrap())
}

/// A TERM that arrives while util::run starts its child (the helper prints `ready`, then the
/// `child=` seam starts it) leaves no child running: the exit waits for the child's clean-up
/// (exit.rs's spawn guard) or starts none. Before the guard, about a third of these runs left
/// the child running on macOS and two thirds on Linux. The child writes its id (`pid=`) as it
/// starts. TERM goes out as soon as `ready` is read, as tools/native-console-check's os lines
/// did, which is when the child is being started. Such a run may start no child at all, so in the
/// last runs TERM waits until the child has written its id and is seen running: the test fails
/// when none is, and those children must be gone too.
#[test]
fn a_signal_as_util_run_starts_its_child_leaves_no_child() {
    use std::io::BufRead;
    let dir = common::fresh_dir("guard-spawn");
    let mut left = Vec::new();
    let mut started = 0;
    const RACES: u64 = 20;
    const RUNS: u64 = 25;
    for i in 0..RUNS {
        let pidf = dir.join(format!("child-{i}.pid"));
        let d = format!("print=ready,child=30;pid={}", pidf.display());
        let mut c = cmd(&["status"], true, Some(&d));
        c.process_group(0);
        let mut ch = c
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut line = String::new();
        let mut r = std::io::BufReader::new(ch.stdout.take().unwrap());
        r.read_line(&mut line).unwrap();
        assert_eq!(line, "ready\n", "run {i}");
        let mut seen = None;
        if i >= RACES {
            common::wait_until(30, || read_pid(&pidf).is_some());
            seen = child_of(&pidf);
            if seen.is_none() {
                let _ = ch.kill();
                let _ = ch.wait();
                panic!("run {i}: no child seen running: {:?}", read_pid(&pidf));
            }
        }
        // SAFETY: sends TERM to the helper this test started and has not reaped yet.
        assert_eq!(
            unsafe { libc::kill(ch.id() as libc::pid_t, libc::SIGTERM) },
            0
        );
        let st = ch.wait().unwrap();
        // 143 under util::run's catch, a death by TERM before it (a shell reads both as 143)
        assert!(
            st.code() == Some(143) || st.signal() == Some(15),
            "run {i}: {st:?}"
        );
        // a child that outlived the helper keeps running its seam, so it has written its id
        std::thread::sleep(Duration::from_millis(300));
        if read_pid(&pidf).is_some() {
            started += 1;
        }
        // a leftover child is ended as `k` is dropped
        if let Some(k) = seen.or_else(|| child_of(&pidf))
            && !k.ends_within(3)
        {
            left.push((i, k.pid));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        left.is_empty(),
        "util::run's child still ran after the helper's exit in {} of {RUNS} runs (run, pid): {left:?}; {started} children started",
        left.len()
    );
    assert!(
        started >= RUNS - RACES,
        "{started} children seen in {RUNS} runs"
    );
}

/// What `common::Known` goes by: a lookup that fails is not an end, and a process nobody could look
/// at until the time was over does not count as ended.
#[test]
fn a_lookup_that_fails_is_no_end() {
    use common::{Look, State, ps_state, seen_ended};
    use std::cell::Cell;
    let line = b"Ss    4242 Tue Oct 20 14:05:12 2026 sleep 30 /x\n";
    let runs = |start: &str| {
        State::Runs(Look {
            start: start.into(),
            pgid: 4242,
            line: String::from_utf8_lossy(line).into_owned(),
        })
    };
    let start = "Tue Oct 20 14:05:12 2026";
    assert_eq!(ps_state(Some(0), line, b""), runs(start));
    assert_eq!(ps_state(Some(1), b"", b""), State::Gone);
    let zombie = b"Z     4242 Tue Oct 20 14:05:12 2026 <defunct>\n";
    assert_eq!(ps_state(Some(0), zombie, b""), State::Gone);
    let failed = b"ps: fork: Resource temporarily unavailable\n";
    let odd: [(Option<i32>, &[u8], &[u8]); 7] = [
        // ended by a signal, and another code
        (None, b"", b""),
        (Some(2), b"", b""),
        (Some(1), b"", failed),
        (Some(0), b"", b""),
        (Some(0), b"Ss 4242 Tue\n", b""),
        (Some(1), line, b""),
        (None, line, b""),
    ];
    for (code, out, err) in odd {
        let state = ps_state(code, out, err);
        assert_eq!(state, State::Unknown, "{code:?} {out:?}");
    }
    // the answers in turn, the last one from then on; an end is seen long before its limit, also on a
    // busy machine
    let within = |ms: u64, said: &[&dyn Fn() -> State]| {
        let n = Cell::new(0);
        seen_ended(Duration::from_millis(ms), start, || {
            n.set(n.get() + 1);
            said[(n.get() - 1).min(said.len() - 1)]()
        })
    };
    let (unknown, gone) = (|| State::Unknown, || State::Gone);
    let (same, other) = (|| runs(start), || runs("Tue Oct 20 14:05:13 2026"));
    assert!(!within(200, &[&unknown]));
    assert!(!within(200, &[&unknown, &same]));
    assert!(within(60_000, &[&unknown, &gone]));
    assert!(within(60_000, &[&same, &unknown, &other]));
    // an answer that comes after the deadline
    let late = || {
        std::thread::sleep(Duration::from_millis(300));
        State::Gone
    };
    assert!(!within(200, &[&late]));
}

/// The seam's `eventmark=`: the first signal to reach the exit path writes its number, before
/// the clean-ups (tools/native-console-check reads it from util::run's child on Windows).
#[test]
fn the_event_mark_names_the_first_signal() {
    let dir = common::fresh_dir("guard-mark");
    let p = dir.join("mark");
    let o = run(
        &["status"],
        Some(&format!("eventmark={},signal=TERM,sleep=5", p.display())),
    );
    assert_eq!(o.status.signal(), Some(15), "{:?}", o.status);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "15\n");
    let _ = std::fs::remove_file(&p);
    let o = run(
        &["status"],
        Some(&format!("eventmark={},exit=0", p.display())),
    );
    assert_eq!(o.status.code(), Some(0));
    assert!(!p.exists(), "no signal, no mark");
    let _ = std::fs::remove_dir_all(&dir);
}

/// W-PROC-4's console half through the real binary: the seam's console names reach the exit
/// path as the signal each stands for (on Windows the console handler is the sender). The
/// codes are platform.json's rule: 143 for all three while util::run waits, 130 and 143 in
/// `wait` and anywhere else (here a death by INT or TERM, which a shell reads as 130 and 143;
/// on Windows an exit with that code), 0 in hook mode. tests/windows/WINDOWS-PC-RUNBOOK.md's
/// R0b row runs the same lines on the PC.
#[test]
fn console_events_follow_w_proc_4() {
    for (catch, want) in [
        (
            "catch=TERM:143/INT:143/HUP:143,",
            [Ok(143), Ok(143), Ok(143)],
        ),
        ("catch=TERM:143/INT:130,", [Ok(130), Ok(143), Ok(143)]),
        ("", [Err(2), Err(15), Err(15)]),
    ] {
        for (ev, w) in ["CTRL_C", "CTRL_BREAK", "CTRL_CLOSE"].iter().zip(want) {
            let o = run(&["status"], Some(&format!("{catch}signal={ev},sleep=5")));
            let got = match o.status.code() {
                Some(c) => Ok(c),
                None => Err(o.status.signal().unwrap_or(-1)),
            };
            assert_eq!(got, w, "{catch}{ev}: {:?}", o.status);
            assert!(o.took < Duration::from_secs(3), "{catch}{ev}: {:?}", o.took);
            let o = hook("Stop", &format!("{catch}signal={ev},sleep=5"));
            assert_hook_clean(&o, &format!("hook {catch}{ev}"));
        }
    }
    // shutdown stands for TERM; logoff goes on to the next handler (it reaches only services,
    // for any user's logoff), so the seam has no signal for it and panics (70)
    let o = run(&["status"], Some("signal=CTRL_SHUTDOWN,sleep=5"));
    assert_eq!(o.status.signal(), Some(15), "CTRL_SHUTDOWN: {:?}", o.status);
    let o = run(&["status"], Some("signal=CTRL_LOGOFF,sleep=5"));
    assert_eq!(o.status.code(), Some(70), "CTRL_LOGOFF: {:?}", o.status);
}

#[test]
fn a_signal_ignored_at_start_stays_ignored_unless_caught() {
    // sh's `trap '' INT` ignores INT, and exec keeps it ignored, as for a background job.
    let sh = |d: &str| {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "trap '' INT; exec \"$0\" status", &bin()])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NATIVE_DO", d);
        run_cmd(c, b"")
    };
    let o = sh("signal=INT,exit=5");
    assert_eq!(
        o.status.code(),
        Some(5),
        "INT ignored at start: {:?}",
        o.status
    );
    let o = sh("catch=INT:130,signal=INT,sleep=5");
    assert_eq!(
        o.status.code(),
        Some(130),
        "a catch takes it: {:?}",
        o.status
    );
}

/// A command's stdout waits as Perl's does: each line of actions, and a Perl script that does the
/// same, leave the same text and end the same way. Without a reader the process dies of the write,
/// after what it did in between.
#[test]
fn a_commands_stdout_waits_as_perls_does() {
    let big = "x".repeat(5000);
    let twice = format!("say={big},say={big},signal=KILL");
    let left = format!("{big}\n{}", &big[..8192 - 5001]);
    // (the actions, the Perl script, what stands on stdout, the signal or else the code)
    for (does, perl, out, end) in [
        (
            "say=a,signal=KILL",
            "print qq(a\n); kill KILL => $$",
            "",
            Err(9),
        ),
        (
            "say=a,signal=TERM,sleep=5",
            "print qq(a\n); kill TERM => $$; sleep 5",
            "",
            Err(15),
        ),
        (
            "say=a,catch=TERM:143,signal=TERM,sleep=5",
            "use POSIX (); $SIG{TERM} = sub { POSIX::_exit(143) }; print qq(a\n); kill TERM => $$; sleep 5",
            "",
            Ok(143),
        ),
        ("say=a,exit=3", "print qq(a\n); exit 3", "a\n", Ok(3)),
        (
            "say=a,panic",
            "print qq(a\n); $! = 70; die qq(x\n)",
            "a\n",
            Ok(70),
        ),
        // a child: what waits is written before it starts
        (
            "say=a,child=0,say=b,signal=KILL",
            "print qq(a\n); system 'true'; print qq(b\n); kill KILL => $$",
            "a\n",
            Err(9),
        ),
        (
            twice.as_str(),
            "print 'x' x 5000, qq(\n) for 1, 2; kill KILL => $$",
            left.as_str(),
            Err(9),
        ),
    ] {
        let mut p = Command::new("perl");
        signals_at_default(&mut p);
        p.args(["-e", perl]);
        for (who, o) in [
            ("perl", run_cmd(p, b"")),
            ("native", run(&["status"], Some(does))),
        ] {
            let got = o.status.code().ok_or(o.status.signal().unwrap_or(-1));
            assert_eq!((o.stdout.as_str(), got), (out, end), "{who}: {does:.60}");
        }
    }

    // nobody reads: the action after the line is done, then SIGPIPE
    let dir = common::fresh_dir("guard-closed");
    let done = dir.join("done");
    let mut c = cmd(
        &["status"],
        true,
        Some(&format!("say=a,pid={},exit=0", done.display())),
    );
    let (r, w) = std::io::pipe().unwrap();
    drop(r);
    let st = c.stdin(Stdio::null()).stdout(w).status().unwrap();
    assert_eq!(st.signal(), Some(13), "{st:?}");
    assert!(done.exists(), "the process ended at its first line");

    // another program in this process's place: what waits is written before it starts
    let root = dir.join("p");
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    // no manifest: the brand is `plugin` (corelib::ctx)
    let launcher = root.join("scripts").join(["plugin", "-store"].concat());
    std::fs::write(launcher, "echo launcher\n").unwrap();
    let mut c = cmd(&["status"], true, Some("say=a,perl"));
    c.env("STORE_PLUGIN_ROOT", &root);
    let o = run_cmd(c, b"");
    assert_eq!(
        (o.stdout.as_str(), o.status.code()),
        ("a\nlauncher\n", Some(0))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A stdout that takes no byte (open for reading alone; a full device where there is one): the write
/// at the exit is told, with 1 in place of 0; one before a child starts is not.
#[test]
fn a_stdout_that_takes_nothing_ends_as_in_perl() {
    let end = |mut c: Command, full: bool| {
        let to = if full {
            std::fs::File::options().write(true).open("/dev/full")
        } else {
            std::fs::File::open("/dev/null")
        };
        let o = c.stdin(Stdio::null()).stdout(to.unwrap()).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        (o.status.code(), err)
    };
    let big = "x".repeat(5000);
    let twice = format!("say={big},say={big},exit=0");
    let kinds = [false, true];
    let kinds = &kinds[..1 + usize::from(std::path::Path::new("/dev/full").exists())];
    for &full in kinds {
        let told = if full {
            "Unable to flush stdout: No space left on device\n"
        } else {
            "Unable to flush stdout: Bad file descriptor\n"
        };
        for (does, perl, code, err) in [
            ("exit=0", "exit 0", 0, ""),
            ("say=a,exit=0", "print qq(a\n); exit 0", 1, told),
            ("say=a,exit=3", "print qq(a\n); exit 3", 3, told),
            (
                "say=a,child=0,exit=0",
                "print qq(a\n); system 'true'; exit 0",
                0,
                "",
            ),
            (
                "say=a,child=0,say=b,exit=0",
                "print qq(a\n); system 'true'; print qq(b\n); exit 0",
                1,
                told,
            ),
            (
                twice.as_str(),
                "print 'x' x 5000, qq(\n) for 1, 2; exit 0",
                0,
                "",
            ),
        ] {
            let mut p = Command::new("perl");
            p.args(["-e", perl]).env("LC_ALL", "C");
            let want = (Some(code), err.to_string());
            assert_eq!(end(p, full), want, "perl: {does:.60}");
            let c = cmd(&["status"], true, Some(does));
            assert_eq!(end(c, full), want, "native: {does:.60}");
        }

        // a whole command, whose file is written first
        let plugin = repo().join("plugin");
        let side = |native: bool| {
            let home = common::fresh_dir("guard-usage");
            let mut c = if native {
                cmd(&["usage"], false, None)
            } else {
                let mut c = Command::new("perl");
                c.arg(plugin.join("helper/main.pl")).arg("usage");
                c.env_clear().env("PATH", "/usr/bin:/bin");
                c
            };
            c.env("STORE_PLUGIN_ROOT", &plugin).env("HOME", &home);
            let r = end(c, full);
            let _ = std::fs::remove_dir_all(&home);
            r
        };
        assert_eq!(side(false), (Some(1), told.to_string()), "perl: usage");
        assert_eq!(side(true), side(false), "native: usage");
    }
}

#[test]
fn clean_ups_run_once_and_a_panicking_one_ends_the_exit() {
    let o = run(&["status"], Some("cleanup=print,exit=0"));
    assert_eq!(
        (o.status.code(), o.stdout.as_str()),
        (Some(0), "cleanup ran\n")
    );

    let o = run(&["status"], Some("cleanup=print,cleanup=panic,exit=3"));
    assert_eq!(o.status.code(), Some(3), "{:?} {}", o.status, o.stderr);
    assert_eq!(
        o.stdout, "",
        "the clean-ups after the panicking one are skipped"
    );
    assert!(o.stderr.contains("planted clean-up panic"), "{}", o.stderr);
    assert!(o.took < Duration::from_millis(1500), "{:?}", o.took);

    let o = hook("StopFailure", "cleanup=panic,exit=0");
    assert_hook_clean(&o, "a clean-up panic in hook mode");
    assert!(o.took < Duration::from_millis(1500), "{:?}", o.took);

    // The signal thread is the first caller; the clean-up panics in it: 128 + 15 at once.
    let o = run(&["status"], Some("cleanup=panic,signal=TERM,sleep=5"));
    assert_eq!(o.status.code(), Some(143), "{:?}", o.status);
    assert!(o.took < Duration::from_millis(1500), "{:?}", o.took);
}

#[test]
fn a_hanging_clean_up_gets_a_budget() {
    let o = run(&["status"], Some("cleanup=hang,exit=3"));
    assert_eq!(o.status.code(), Some(3), "{:?}", o.status);
    assert!(o.took >= Duration::from_millis(1900), "{:?}", o.took);
    assert!(o.took < Duration::from_millis(5000), "{:?}", o.took);

    // Hook mode: the watchdog ends it at the deadline, whichever caller came first.
    for d in [
        "cleanup=hang,exit=0",
        "cleanup=hang,sleep=20",
        "cleanup=hang,signal=TERM,sleep=20",
    ] {
        let o = hook("StopFailure", d);
        assert_hook_clean(&o, d);
        assert!(o.took < Duration::from_millis(3000), "{d}: {:?}", o.took);
    }
}
