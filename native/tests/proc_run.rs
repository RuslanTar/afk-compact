//! proc::run's own check (step 7; native/README.md "Each step's check"):
//! `store __test proc_run` (line format in src/proc/run.rs) and Perl's util::run, driven by the
//! same lines through a small `perl -e` driver over plugin/helper/lib, give the same answers:
//! the PATH search (the child's PATH after `env`), exits 126 and 127 and their `started`, a
//! death by signal, -1 on a timeout (and KILL 300 ms after an ignored TERM), the output cap,
//! stdin (also to a child that never reads it), env set and unset, util::which. Then TERM, INT
//! and HUP to a `store __test proc_run` (and to the Perl driver) waiting on a sleeper exit
//! 143 with the sleeper's process group gone, while it reads the child's stdout and in the
//! final wait after the child closed it; INT ignored at the start of the process too. After a
//! finished line the signals are the process's own again: TERM kills it, an INT ignored at
//! start stays ignored (and the child sees it ignored).
//!
//! Load: this runs on a busy shared machine. A case with no timeout of its own gets 60 s, so
//! only the timeout cases depend on time. Those separate the precondition (the child got going
//! within its budget: its first line, or its pid file) from the property: a missed
//! precondition reruns with 4 times the budget and, missed again, is reported INCONCLUSIVE on
//! stderr, not failed; the fields that do not depend on time (exit, timed_out, started) are
//! checked exactly, a time-dependent `out` by rule. A property that is itself a time window
//! (TERM seen before the KILL 300 ms later, the TERM-to-KILL gap) fails only when it is missed
//! in each of three runs. Each side has its own attempts and its own verdict (`each_side`).
//!
//! The scenarios that hold the plan's cases (tests/scenarios: slow-child-term, slow-child-hup,
//! checkpoint-queue-term, wait-term, wait-int) drive subcommands no R0b step ports; they run
//! when their slices land.
//!
//! STORE_GUARD_BIN runs these against another build of the same source (as tests/guard.rs):
//! a shipped-profile binary, or a musl one with this test binary in a Linux container.
#![cfg(unix)]

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod common;

fn bin() -> String {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let over = std::env::var("STORE_GUARD_BIN").ok();
    over.unwrap_or_else(|| env!("CARGO_BIN_EXE_store").to_string())
}

/// The repo folder above native/, read at run time: cargo test sets CARGO_MANIFEST_DIR when it
/// runs this binary (tools/native-linux sets it in its container), so a binary reused from
/// another checkout that shares the target folder still reads this checkout's files.
fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// The Perl side: one util::run (or util::which) per line, the answer printed as the native
/// builtin prints it (Tv's JSON: keys in this order, UTF-8 kept, `{"$b64"}` when not UTF-8).
const DRIVER: &str = r#"
use strict; use warnings; use util; use jsonc;
# The process state main.pl sets up before any subcommand (main.pl: umask 077).
umask 077;
my $root = shift @ARGV;
# Base64 by hand: perl-base (a slim image's only Perl) has no MIME::Base64.
my @B64 = ('A' .. 'Z', 'a' .. 'z', 0 .. 9, '+', '/');
my %B64 = map { $B64[$_] => $_ } 0 .. 63;
sub b64e {
    my ($b) = @_;
    my $o = '';
    for (my $i = 0; $i < length $b; $i += 3) {
        my $c = substr($b, $i, 3);
        my $n = length $c;
        my $v = unpack('N', $c . ("\0" x (4 - $n)));
        $o .= join '', map { $B64[($v >> (26 - 6 * $_)) & 63] } 0 .. $n;
        $o .= '=' x (3 - $n);
    }
    return $o;
}
sub b64d {
    my ($s) = @_;
    $s =~ s/=+$//;
    my $bits = join '', map { sprintf('%06b', $B64{$_}) } split //, $s;
    $bits = substr($bits, 0, length($bits) - length($bits) % 8);
    return pack('B*', $bits);
}
sub bytes_of {
    my ($v) = @_;
    return util::to_bytes($v) unless ref $v;
    return b64d($v->{'$b64'}) if exists $v->{'$b64'};
    open(my $fh, '<:raw', "$root/$v->{'$file'}") or die "open: $!";
    local $/; my $d = <$fh>; close $fh; return $d;
}
sub jstr {
    my ($b) = @_;
    my $c = $b;
    if (!utf8::decode($c)) { return '{"$b64":"' . b64e($b) . '"}' }
    my $o = '"';
    for my $ch (split //, $c) {
        my $n = ord $ch;
        if ($ch eq '"') { $o .= '\\"' }
        elsif ($ch eq "\\") { $o .= '\\\\' }
        elsif ($ch eq "\n") { $o .= '\\n' }
        elsif ($ch eq "\r") { $o .= '\\r' }
        elsif ($ch eq "\t") { $o .= '\\t' }
        elsif ($n < 0x20 || $n == 0x7f || $n == 0x2028 || $n == 0x2029) { $o .= sprintf('\\u%04x', $n) }
        else { my $e = $ch; utf8::encode($e); $o .= $e }
    }
    return $o . '"';
}
$| = 1;
while (my $line = <STDIN>) {
    next unless $line =~ /\S/;
    my $d = jsonc::decode($line);
    my $in = $d->{in};
    my $id = jstr(util::to_bytes($d->{id}));
    if (exists $in->{which}) {
        my $p = util::which(util::to_bytes($in->{which}));
        print '{"id":', $id, ',"out":{"which":', (defined $p ? jstr($p) : 'null'), "}}\n";
        next;
    }
    my %o;
    $o{timeout_ms} = $in->{timeout_ms} if exists $in->{timeout_ms};
    $o{max_out} = $in->{max_out} if exists $in->{max_out};
    $o{stdin} = bytes_of($in->{stdin}) if exists $in->{stdin};
    $o{cwd} = bytes_of($in->{cwd}) if exists $in->{cwd};
    if (exists $in->{env}) {
        $o{env} = { map { $_ => (defined $in->{env}{$_} ? bytes_of($in->{env}{$_}) : undef) } keys %{ $in->{env} } };
    }
    my @argv = map { bytes_of($_) } @{ $in->{argv} };
    my $r;
    # "sigpipe": "ignore" as hook mode has it (main.pl: $SIG{PIPE} = 'IGNORE').
    if ($in->{sigpipe}) { local $SIG{PIPE} = 'IGNORE'; $r = util::run(\@argv, %o) }
    else { $r = util::run(\@argv, %o) }
    print '{"id":', $id, ',"out":{"exit":', $r->{exit}, ',"out":', jstr($r->{out}),
        ',"timed_out":', ($r->{timed_out} ? 'true' : 'false'),
        ',"started":', ($r->{started} ? 'true' : 'false'), "}}\n";
}
"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Native,
    Perl,
}

/// TERM, INT and HUP at their defaults in the child (see tests/guard.rs), INT ignored when
/// `ignore_int` (a background job's start).
fn dispositions(c: &mut Command, ignore_int: bool) {
    // SAFETY: the closure runs in the child between fork and exec and calls only signal(2),
    // which is async-signal-safe.
    unsafe {
        c.pre_exec(move || {
            for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
                libc::signal(sig, libc::SIG_DFL);
            }
            if ignore_int {
                libc::signal(libc::SIGINT, libc::SIG_IGN);
            }
            Ok(())
        });
    }
}

fn command(side: Side, path: &str, extra: &[(&str, &str)]) -> Command {
    let mut c = match side {
        Side::Native => {
            let mut c = Command::new(bin());
            c.args(["__test", "proc_run", "--root"]).arg(repo());
            c
        }
        Side::Perl => {
            let mut c = Command::new("perl");
            c.arg("-I")
                .arg(repo().join("plugin/helper/lib"))
                .arg("-e")
                .arg(DRIVER)
                .arg(repo());
            c
        }
    };
    c.env_clear()
        .env("PATH", path)
        .env("STORE_TEST_MODE", "1")
        .env("LC_ALL", "C");
    for (k, v) in extra {
        c.env(k, v);
    }
    c
}

/// Runs the lines through one side: its stdout lines and its stderr. `ignore_chld`: the side
/// starts with SIGCHLD ignored (a parent that ignores it, inherited across exec).
fn run_side(
    side: Side,
    lines: &[String],
    path: &str,
    extra: &[(&str, &str)],
    ignore_chld: bool,
) -> (Vec<String>, String) {
    let mut c = command(side, path, extra);
    dispositions(&mut c, false);
    if ignore_chld {
        // SAFETY: as in `dispositions`: only signal(2) between fork and exec.
        unsafe {
            c.pre_exec(|| {
                libc::signal(libc::SIGCHLD, libc::SIG_IGN);
                Ok(())
            });
        }
    }
    let mut ch = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{side:?}: {e}"));
    let mut i = ch.stdin.take().unwrap();
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let feeder = std::thread::spawn(move || {
        let _ = i.write_all(text.as_bytes());
    });
    let o = ch.wait_with_output().unwrap();
    feeder.join().unwrap();
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        o.status.success(),
        "{side:?}: {:?}; stderr: {err}",
        o.status
    );
    let out = String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    (out, err)
}

/// Runs the lines through one side: its stdout lines. The side's own stderr stays empty (a
/// child's stderr goes to the null device, never to the helper's).
fn answers(side: Side, lines: &[String], path: &str, extra: &[(&str, &str)]) -> Vec<String> {
    let (out, err) = run_side(side, lines, path, extra, false);
    assert_eq!(err, "", "{side:?}: the helper's stderr");
    out
}

/// Both sides at once (each answer takes its own time): (native, perl).
fn both<T: Send>(f: impl Fn(Side) -> T + Sync) -> (T, T) {
    std::thread::scope(|s| {
        let n = s.spawn(|| f(Side::Native));
        let p = s.spawn(|| f(Side::Perl));
        (n.join().unwrap(), p.join().unwrap())
    })
}

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        Tmp(common::fresh_dir(&format!("proc-run-{tag}")))
    }

    fn file(&self, name: &str, text: &str, mode: u32) -> String {
        use std::os::unix::fs::PermissionsExt;
        let p = self.0.join(name);
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        p.to_str().unwrap().to_string()
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_string()
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn line(id: &str, input: &str) -> String {
    format!("{{\"id\":{},\"in\":{input}}}", q(id))
}

const PATH: &str = "/usr/bin:/bin";

/// The argv (JSON) of a shell script and its arguments. A path goes to a script as an argument and
/// stands there in double quotes, never in the script's text: a folder's name may hold a space.
fn sh(script: &str, args: &[&str]) -> String {
    let words = [&["sh", "-c", script, "sh"], args].concat();
    let words: Vec<String> = words.iter().map(|w| q(w)).collect();
    format!("[{}]", words.join(","))
}

// Each script below writes `x`, then the file `$1`: with that file there, an answer without `x` has
// lost it (`lost`), and is no slow start.

/// A sleeper in the background, both ids in `$1`, another sleep.
const GROUP: &str =
    r#"echo x; sleep 30 & echo $! > "$1.tmp"; echo $$ >> "$1.tmp"; mv "$1.tmp" "$1"; sleep 30"#;

/// The same with TERM ignored by both: the sleeper's id in `$1.sleeper`, the shell's own in `$1`.
const DEAF: &str = r#"trap '' TERM; echo x; sleep 30 & echo $! > "$1.tmp"; mv "$1.tmp" "$1.sleeper"
    echo $$ > "$1.tmp"; mv "$1.tmp" "$1"; wait"#;

/// Writes `x`, then its id to `$1`, then does `then`. A TERM makes `$1.term`.
fn stopped(then: &str) -> String {
    format!(
        r#"trap ': > "$1.term"; exit 0' TERM; echo x; echo $$ > "$1.tmp"; mv "$1.tmp" "$1"; {then}"#
    )
}

/// Late when the answer has not the `x` its child has written: once that can be the deadline between
/// the two, three times it is a loss.
fn lost(a: &str) -> Result<(), Miss> {
    match out_of(a) {
        r#""x\n""# => Ok(()),
        r#""""# => Err(Miss::Late(format!("x is lost: {a}"))),
        _ => panic!("{a}"),
    }
}

#[test]
fn the_scripts_take_a_path_with_a_space() {
    let t = Tmp::new("names");
    std::fs::create_dir(t.0.join("Build Logs")).unwrap();
    // what an unquoted path would write to
    let other = t.file("Build", "mine", 0o644);
    // (no pattern character: with the quotes lost, `mv` would take whatever it matches)
    let f = t.path("Build Logs/ids of it");
    let there = |end: &str| common::wait_until(30, || Path::new(&format!("{f}{end}")).exists());
    for (script, ids) in [
        (GROUP.to_string(), 2),
        (DEAF.to_string(), 1),
        (stopped("sleep 30"), 1),
    ] {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", &script, "sh", &f])
            .current_dir(&t.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let led = common::Led::start(&mut c);
        let made = there("");
        let left = std::fs::read_to_string(&other).unwrap_or_default();
        assert_eq!(left, "mine", "{script}");
        assert!(made, "no id of {script}");
        assert_eq!(read_pids(&f).len(), ids, "{script}");
        if script == DEAF {
            assert!(there(".sleeper"));
        }
        if script.contains(".term") {
            // SAFETY: TERM to the group of a child that is not waited for yet.
            unsafe { libc::kill(-(led.id() as libc::pid_t), libc::SIGTERM) };
            // a TERM between the shell's fork and the start of its `sleep` misses the sleep: the shell
            // then takes its trap only when the 30 s are over
            let marked = common::wait_until(60, || Path::new(&format!("{f}.term")).exists());
            assert!(marked, "no mark of {script}");
        }
        drop(led);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "mine", "{script}");
    }
}

/// A run line with no `timeout_ms` of its own gets 60 s: its answer then does not depend on
/// how loaded the machine is (util::run's default, 5 s, is not what these cases check).
fn long(input: &str) -> String {
    if input.starts_with(r#"{"argv""#) && !input.contains(r#""timeout_ms""#) {
        format!(r#"{{"timeout_ms":60000,{}"#, &input[1..])
    } else {
        input.to_string()
    }
}

/// The JSON text of an answer's `out` (as printed, quotes included).
fn out_of(answer: &str) -> &str {
    let at = answer.find(r#""exit":"#).expect("an exit field");
    let start = answer[at..].find(r#","out":"#).expect("an out field") + at + 7;
    let end = answer[start..]
        .find(r#","timed_out":"#)
        .expect("a timed_out field")
        + start;
    &answer[start..end]
}

/// The text of a JSON string (`out_of`), as both sides write one (DRIVER's jstr).
fn unquoted(json: &str) -> String {
    let inside = json.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
    let mut s = inside.expect("a JSON string").chars();
    let mut o = String::new();
    while let Some(c) = s.next() {
        o.push(match c {
            '\\' => match s.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some('u') => {
                    let hex: String = s.by_ref().take(4).collect();
                    u32::from_str_radix(&hex, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .unwrap_or_else(|| panic!("\\u{hex}"))
                }
                Some(c @ ('"' | '\\')) => c,
                c => panic!("the escape {c:?}"),
            },
            c => c,
        });
    }
    o
}

/// Why a timed attempt did not count: the child did not get going within its budget (the
/// machine, not the helper), or the property's own time window was missed.
enum Miss {
    NotGoing(String),
    Late(String),
}

/// Runs `attempt(scale)` with budget scale 1, then up to twice more with 4 while it misses.
/// Missed three times on its time window: a failure. Otherwise (the child did not get going in
/// some run): INCONCLUSIVE on stderr. A property check inside `attempt` is an assert.
fn timed(what: &str, attempt: impl Fn(u64) -> Result<(), Miss>) {
    // Straight to fd 2: libtest captures eprintln! of a passing test, and a rerun or an
    // INCONCLUSIVE should show in the gate's log.
    let note = |s: String| {
        let _ = writeln!(std::io::stderr(), "{s}");
    };
    let mut late = Vec::new();
    for scale in [1, 4, 4] {
        match attempt(scale) {
            Ok(()) => return,
            Err(Miss::NotGoing(why)) => note(format!("{what} (budget x{scale}): not going: {why}")),
            Err(Miss::Late(why)) => {
                note(format!("{what} (budget x{scale}): late: {why}"));
                late.push(why);
            }
        }
    }
    assert!(late.len() < 3, "{what}: missed in each of 3 runs: {late:?}");
    note(format!(
        "INCONCLUSIVE {what}: the child did not get going within its budget"
    ));
}

/// `timed` for each side by itself: its own attempts and its own verdict, so what one side misses
/// hides nothing of the other's. Each attempt gets a new folder, so none finds an earlier one's files.
fn each_side(what: &str, attempt: impl Fn(Side, u64, &Tmp) -> Result<(), Miss> + Sync) {
    both(|side| {
        timed(&format!("{what}, {side:?}"), |scale| {
            attempt(side, scale, &Tmp::new("try"))
        })
    });
}

#[test]
fn a_side_that_is_late_three_times_fails_whatever_the_other_does() {
    use std::sync::atomic::{AtomicU64, Ordering};
    let says = |late: Side, times: u64| {
        let (lates, others) = (AtomicU64::new(0), AtomicU64::new(0));
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            each_side("(a made-up case)", |side, _, _| {
                if side == late {
                    match lates.fetch_add(1, Ordering::Relaxed) {
                        n if n < times => Err(Miss::Late("made up".into())),
                        _ => Ok(()),
                    }
                } else {
                    match others.fetch_add(1, Ordering::Relaxed) {
                        0 => Err(Miss::NotGoing("made up".into())),
                        _ => Ok(()),
                    }
                }
            })
        }))
        .is_ok()
    };
    for side in [Side::Native, Side::Perl] {
        assert!(!says(side, 3), "{side:?}: three late attempts passed");
        assert!(says(side, 2), "{side:?}: the third attempt was in time");
    }
}

/// One long-lived `store __test proc_run` (or Perl driver): lines in, answers out, its stdin
/// kept open in between (so the process waits on it, outside util::run).
struct Session {
    side: Side,
    ch: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    answers: std::sync::mpsc::Receiver<String>,
    stderr: Option<std::thread::JoinHandle<String>>,
}

impl Session {
    fn start(side: Side, ignore_int: bool) -> Session {
        use std::io::{BufRead, Read};
        let mut c = command(side, PATH, &[]);
        dispositions(&mut c, ignore_int);
        let mut ch = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("{side:?}: {e}"));
        let stdin = ch.stdin.take();
        let out = ch.stdout.take().unwrap();
        let mut err = ch.stderr.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(out).lines() {
                let Ok(l) = l else { return };
                if tx.send(l).is_err() {
                    return;
                }
            }
        });
        let stderr = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            s
        });
        Session {
            side,
            ch,
            stdin,
            answers: rx,
            stderr: Some(stderr),
        }
    }

    /// Sends one line; its answer, and the time from the write to the answer.
    fn ask(&mut self, id: &str, input: &str) -> (String, Duration) {
        let w = self.stdin.as_mut().expect("stdin open");
        let t0 = Instant::now();
        w.write_all(format!("{}\n", line(id, input)).as_bytes())
            .unwrap();
        w.flush().unwrap();
        let a = self
            .answers
            .recv_timeout(Duration::from_secs(120))
            .unwrap_or_else(|e| panic!("{:?}: no answer to {id}: {e}", self.side));
        (a, t0.elapsed())
    }

    fn signal(&self, sig: libc::c_int) {
        // SAFETY: sends a signal to the process this session started and has not reaped.
        assert_eq!(unsafe { libc::kill(self.ch.id() as libc::pid_t, sig) }, 0);
    }

    fn running(&mut self) -> bool {
        self.ch.try_wait().unwrap().is_none()
    }

    /// Closes stdin (unless `keep_stdin`) and waits up to `secs` for the end; KILL after
    /// that. (status, ended by itself in time, stderr).
    fn end(mut self, keep_stdin: bool, secs: u64) -> (std::process::ExitStatus, bool, String) {
        if !keep_stdin {
            drop(self.stdin.take());
        }
        let t0 = Instant::now();
        while self.running() && t0.elapsed() < Duration::from_secs(secs) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let in_time = !self.running();
        if !in_time {
            let _ = self.ch.kill();
        }
        drop(self.stdin.take());
        let st = self.ch.wait().unwrap();
        let err = self.stderr.take().unwrap().join().unwrap();
        (st, in_time, err)
    }
}

/// A process that has ended and is not reaped yet (its parent did not wait for it).
fn zombie(pid: i32) -> bool {
    if Path::new("/proc/self/stat").exists() {
        // Linux (a slim image has no ps): "pid (comm) S ...", the state after the last `)`;
        // no file: the process is gone (reaped).
        return std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            stat.rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'))
        });
    }
    let o = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().starts_with('Z')
}

#[test]
fn same_answers_as_perl() {
    let t = Tmp::new("same");
    let bin = t.path("bin");
    std::fs::create_dir_all(&bin).unwrap();
    t.file("bin/onpath", "#!/bin/sh\necho \"on path: $0 $1\"\n", 0o755);
    t.file("bin/noshebang", "echo no shebang line\n", 0o755);
    t.file("bin/notexec", "#!/bin/sh\necho never\n", 0o644);
    std::fs::create_dir_all(t.0.join("bin/adir")).unwrap();
    // bin2 is on no PATH of the process: a retry that read the process's PATH finds nothing.
    let bin2 = t.path("bin2");
    std::fs::create_dir_all(&bin2).unwrap();
    t.file("bin2/noshebang2", "echo \"ns2 $0 $1\"\n", 0o755);
    let afile = t.file("afile", "x", 0o644);
    let notexec = t.path("bin/notexec");
    let noshebang = t.path("bin/noshebang");
    let root = t.0.to_str().unwrap().to_string();
    // macOS: a folder whose mode bits allow search and whose ACL denies it (chdir fails).
    let acl_dir = t.path("acl");
    std::fs::create_dir_all(&acl_dir).unwrap();
    let acl = cfg!(target_os = "macos")
        && Command::new("/bin/chmod")
            .args(["+a", "everyone deny search"])
            .arg(&acl_dir)
            .status()
            .is_ok_and(|s| s.success());
    let mut cases: Vec<(&str, String)> = vec![
        ("echo", r#"{"argv":["echo","hello"]}"#.into()),
        ("abs", r#"{"argv":["/bin/sh","-c","echo abs; exit 3"]}"#.into()),
        ("exit-127-itself", r#"{"argv":["sh","-c","exit 127"]}"#.into()),
        ("killed-term", r#"{"argv":["sh","-c","kill -TERM $$"]}"#.into()),
        ("killed-kill", r#"{"argv":["sh","-c","kill -KILL $$"]}"#.into()),
        ("not-found", r#"{"argv":["no-such-program-store-test"]}"#.into()),
        ("abs-not-found", r#"{"argv":["/nonexistent-store-test/x"]}"#.into()),
        ("empty-argv", r#"{"argv":[]}"#.into()),
        ("not-executable", format!(r#"{{"argv":[{}]}}"#, q(&notexec))),
        ("a-folder", format!(r#"{{"argv":[{}]}}"#, q(&format!("{bin}/adir")))),
        ("no-shebang", format!(r#"{{"argv":[{}]}}"#, q(&noshebang))),
        (
            "no-shebang-on-path",
            format!(
                r#"{{"argv":["noshebang2","a1"],"env":{{"PATH":{}}}}}"#,
                q(&bin2)
            ),
        ),
        (
            "no-shebang-rel-path-from-cwd",
            format!(
                r#"{{"argv":["noshebang2","a1"],"env":{{"PATH":"bin2"}},"cwd":{}}}"#,
                q(&root)
            ),
        ),
        (
            "no-shebang-empty-path-part",
            format!(
                r#"{{"argv":["noshebang2","a1"],"env":{{"PATH":"/nonexistent-store-test::/bin"}},"cwd":{}}}"#,
                q(&bin2)
            ),
        ),
        (
            "rel-prog-cwd",
            format!(r#"{{"argv":["./noshebang2","a1"],"cwd":{}}}"#, q(&bin2)),
        ),
        // Only in /usr/local/bin where the Linux container run puts it (musl's default PATH
        // has it, glibc's has not): 127 on both sides everywhere.
        (
            "path-unset-local-only",
            r#"{"argv":["store-proc-run-onlylocal"],"env":{"PATH":null}}"#.into(),
        ),
        ("nul-in-argv", r#"{"argv":["printf","%s|","a\u0000b","c"]}"#.into()),
        (
            "nul-in-env-value",
            r#"{"argv":["sh","-c","echo \"[$A]\""],"env":{"A":"a\u0000b"}}"#.into(),
        ),
        ("nul-in-argv0", r#"{"argv":["s\u0000h","-c","echo no"]}"#.into()),
        // chdir and %ENV take C strings too: the part before the NUL is used, the run goes on.
        ("nul-in-cwd", r#"{"argv":["pwd"],"cwd":"/\u0000tmp"}"#.into()),
        (
            "nul-in-env-name",
            r#"{"argv":["sh","-c","echo \"[$A]\""],"env":{"A\u0000B":"x"}}"#.into(),
        ),
        (
            "nul-in-env-name-unset",
            r#"{"argv":["sh","-c","echo \"[${B-unset}]\""],"env":{"B\u0000x":null}}"#.into(),
        ),
        // The helper's own umask (main.pl and main.rs: 077) is the child's.
        ("umask", r#"{"argv":["sh","-c","umask"]}"#.into()),
        (
            "sigpipe-default",
            r#"{"argv":["sh","-c","kill -PIPE $$; echo after"]}"#.into(),
        ),
        (
            "sigpipe-ignored-kept",
            r#"{"argv":["sh","-c","kill -PIPE $$; echo after"],"sigpipe":"ignore"}"#.into(),
        ),
        (
            "sigpipe-ignored-perl-sees",
            r#"{"argv":["perl","-e","print $SIG{PIPE} // q(DEFAULT)"],"sigpipe":"ignore"}"#.into(),
        ),
        (
            "sigpipe-default-perl-sees",
            r#"{"argv":["perl","-e","print $SIG{PIPE} // q(DEFAULT)"]}"#.into(),
        ),
        (
            "path-from-env",
            format!(
                r#"{{"argv":["onpath","arg1"],"env":{{"PATH":{}}}}}"#,
                q(&format!("{bin}:{PATH}"))
            ),
        ),
        (
            "path-unset",
            r#"{"argv":["sh","-c","echo ${PATH-unset}"],"env":{"PATH":null}}"#.into(),
        ),
        (
            "env-set-unset",
            r#"{"argv":["sh","-c","echo \"$A|${KEEP-gone}|${B-unset}\""],"env":{"A":"one","B":null}}"#.into(),
        ),
        ("cwd", r#"{"argv":["pwd"],"cwd":"/"}"#.into()),
        (
            "cwd-missing",
            r#"{"argv":["pwd"],"cwd":"/nonexistent-store-test"}"#.into(),
        ),
        ("cwd-a-file", format!(r#"{{"argv":["pwd"],"cwd":{}}}"#, q(&afile))),
        (
            "cwd-missing-and-not-found",
            r#"{"argv":["no-such-program-store-test"],"cwd":"/nonexistent-store-test"}"#.into(),
        ),
        ("stdin", r#"{"argv":["cat"],"stdin":"abc\ndef"}"#.into()),
        ("stdin-empty", r#"{"argv":["cat"],"stdin":""}"#.into()),
        ("stdin-bytes", r#"{"argv":["cat"],"stdin":{"$b64":"/wABAn8="}}"#.into()),
        ("no-stdin", r#"{"argv":["cat"]}"#.into()),
        (
            "stdin-never-read",
            r#"{"argv":["true"],"stdin":{"$file":"tests/vectors/json_roundtrip.jsonl"}}"#.into(),
        ),
        (
            "stdin-closed-early",
            r#"{"argv":["sh","-c","exec 0<&-; sleep 0.2; echo done"],"stdin":{"$file":"tests/vectors/json_roundtrip.jsonl"}}"#.into(),
        ),
        ("out-bytes", r#"{"argv":["printf","\\377\\376"]}"#.into()),
        ("out-utf8", r#"{"argv":["printf","caf\\303\\251 \\342\\200\\250"]}"#.into()),
        ("stderr-dropped", r#"{"argv":["sh","-c","echo err >&2; echo out"]}"#.into()),
        ("max-out-0", r#"{"argv":["echo","hello"],"max_out":0}"#.into()),
        ("max-out-1", r#"{"argv":["echo","hello"],"max_out":1}"#.into()),
        // Always timed out, before any read: the one timeout case that does not depend on time.
        ("timeout-0", r#"{"argv":["true"],"timeout_ms":0}"#.into()),
        (
            "timeout-0-not-found",
            r#"{"argv":["no-such-program-store-test"],"timeout_ms":0}"#.into(),
        ),
        (
            "path-part-too-long",
            format!(
                r#"{{"argv":["onpath","a1"],"env":{{"PATH":{}}}}}"#,
                q(&format!("{}:{bin}:/bin", "x".repeat(4096)))
            ),
        ),
        // More stdin than a pipe holds to a child that answers while it reads.
        (
            "stdin-large",
            r#"{"argv":["cat"],"stdin":{"$file":"tests/vectors/detect_tsv.jsonl"}}"#.into(),
        ),
        // The child closes stdout and runs on: the answer waits for its exit (within 60 s).
        (
            "stdout-closed-child-runs-on",
            r#"{"argv":["sh","-c","echo a; exec >&-; sleep 0.4; exit 4"]}"#.into(),
        ),
        ("which-sh", r#"{"which":"sh"}"#.into()),
        ("which-missing", r#"{"which":"no-such-program-store-test"}"#.into()),
        ("which-adir", r#"{"which":"adir"}"#.into()),
        ("which-slash", r#"{"which":"/bin/sh"}"#.into()),
        ("which-folder", r#"{"which":"/bin"}"#.into()),
        ("which-not-exec", format!(r#"{{"which":{}}}"#, q(&notexec))),
        // A name with `/` that is not -x goes on to the PATH loop ("$d/$name").
        ("which-slash-not-x", r#"{"which":"/sh"}"#.into()),
        ("which-rel-slash", r#"{"which":"bin/sh"}"#.into()),
    ];
    if acl {
        cases.push((
            "cwd-acl-denied",
            format!(r#"{{"argv":["pwd"],"cwd":{}}}"#, q(&acl_dir)),
        ));
    }
    let lines: Vec<String> = cases.iter().map(|(id, i)| line(id, &long(i))).collect();
    // The `which` lines read the process's PATH: bin first, with an empty part and a folder
    // named like a program in it, `/` last.
    let path = format!("{bin}/adir::{bin}:{PATH}:/");
    let extra = [("KEEP", "kept"), ("B", "set-in-parent")];
    let (n, p) = both(|side| answers(side, &lines, &path, &extra));
    if acl {
        let _ = Command::new("/bin/chmod").arg("-N").arg(&acl_dir).status();
    }
    assert_eq!(n.len(), cases.len(), "{n:#?}");
    assert_eq!(p.len(), cases.len(), "{p:#?}");
    let mut diffs = Vec::new();
    for ((id, _), (a, b)) in cases.iter().zip(n.iter().zip(p.iter())) {
        if a != b {
            diffs.push(format!("{id}:\n  native {a}\n  perl   {b}"));
        }
    }
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
    // The answers say what the cases mean (so a shared mistake does not pass).
    let get = |id: &str| n[cases.iter().position(|(c, _)| *c == id).unwrap()].clone();
    let has = |id: &str, part: &str| {
        let a = get(id);
        assert!(a.contains(part), "{id}: {a} lacks {part}");
    };
    has(
        "echo",
        r#""exit":0,"out":"hello\n","timed_out":false,"started":true"#,
    );
    has(
        "exit-127-itself",
        r#""exit":127,"out":"","timed_out":false,"started":false"#,
    );
    has("killed-term", r#""exit":143"#);
    has("killed-kill", r#""exit":137"#);
    has(
        "not-found",
        r#""exit":127,"out":"","timed_out":false,"started":false"#,
    );
    has("empty-argv", r#""exit":127"#);
    has("not-executable", r#""exit":127"#);
    has(
        "cwd-missing",
        r#""exit":126,"out":"","timed_out":false,"started":true"#,
    );
    has("cwd-a-file", r#""exit":126"#);
    has("cwd-missing-and-not-found", r#""exit":126"#);
    has("path-from-env", r#""out":"on path: "#);
    has("no-shebang", r#""exit":0,"out":"no shebang line\n""#);
    has("env-set-unset", r#""out":"one|kept|unset\n""#);
    has("stdin-bytes", r#""out":{"$b64":"/wABAn8="}"#);
    has("stdin-never-read", r#""exit":0"#);
    has("stdin-large", r#""exit":0"#);
    // more than a pipe holds, back to the last byte
    let sent = std::fs::read_to_string(repo().join("tests/vectors/detect_tsv.jsonl")).unwrap();
    let back = unquoted(out_of(&get("stdin-large")));
    assert!(
        back == sent,
        "stdin-large: {} bytes of {}",
        back.len(),
        sent.len()
    );
    has("max-out-0", r#""out":"","#);
    has("max-out-1", r#""out":"hello\n""#);
    has(
        "timeout-0",
        r#""exit":-1,"out":"","timed_out":true,"started":true"#,
    );
    has(
        "stdout-closed-child-runs-on",
        r#""exit":4,"out":"a\n","timed_out":false"#,
    );
    has("which-sh", r#"/sh"}"#);
    has("which-adir", r#"{"which":null}"#);
    has("which-missing", r#"{"which":null}"#);
    has("which-folder", r#"{"which":"/bin"}"#);
    has("which-not-exec", r#"{"which":null}"#);
    has("which-slash-not-x", r#"//sh"}"#);
    has("which-rel-slash", r#"{"which":"//bin/sh"}"#);
    has("no-shebang-on-path", r#""exit":0,"out":"ns2 "#);
    has("no-shebang-rel-path-from-cwd", r#""exit":0,"out":"ns2 "#);
    has("no-shebang-empty-path-part", r#""exit":0,"out":"ns2 "#);
    has("rel-prog-cwd", r#""exit":0,"out":"ns2 ./noshebang2 a1\n""#);
    has(
        "path-unset-local-only",
        r#""exit":127,"out":"","timed_out":false,"started":false"#,
    );
    has("nul-in-argv", r#""exit":0,"out":"a|c|""#);
    has("nul-in-env-value", r#""exit":0,"out":"[a]\n""#);
    has("nul-in-argv0", r#""exit":127"#);
    has("nul-in-cwd", r#""exit":0,"out":"/\n""#);
    has("nul-in-env-name", r#""exit":0,"out":"[x]\n""#);
    has("nul-in-env-name-unset", r#""exit":0,"out":"[unset]\n""#);
    has("umask", r#""exit":0,"out":"0077\n""#);
    has("sigpipe-default", r#""exit":141,"out":"""#);
    has("sigpipe-ignored-kept", r#""exit":0,"out":"after\n""#);
    has("sigpipe-ignored-perl-sees", r#""out":"IGNORE""#);
    has("sigpipe-default-perl-sees", r#""out":"DEFAULT""#);
    if acl {
        has(
            "cwd-acl-denied",
            r#""exit":126,"out":"","timed_out":false,"started":true"#,
        );
    }
}

/// PF-1: every git child the native helper runs gets GIT_OPTIONAL_LOCKS=0,
/// over this process's own value, found on PATH or given as a path; a caller's `env` entry of 0
/// (lib/git.pm's runner form) changes nothing, and any other entry is a programming error (the
/// unit test `git_children_refuse_another_optional_locks_value`: a debug assertion, so here
/// the line answers a panic and no git starts); another program keeps the inherited value. Native only: Perl's util::run passes the
/// caller's environment (only lib/git.pm's runner sets the variable), which is what PF-1
/// changes. The scenario pf-git-optional-locks checks it end to end once begin, locate and
/// evidence are native (R3).
#[test]
fn git_children_get_optional_locks_off() {
    let t = Tmp::new("pf1");
    let bin = t.path("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let show = "#!/bin/sh\nprintf '%s' \"${GIT_OPTIONAL_LOCKS-unset}\"\n";
    let git = t.file("bin/git", show, 0o755);
    t.file("bin/notgit", show, 0o755);
    let path = format!("{bin}:{PATH}");
    let lines = vec![
        line("on-path", &long(r#"{"argv":["git","status"]}"#)),
        line("by-path", &long(&format!(r#"{{"argv":[{}]}}"#, q(&git)))),
        line(
            "caller-zero",
            &long(r#"{"argv":["git"],"env":{"GIT_OPTIONAL_LOCKS":"0","LC_ALL":"C"}}"#),
        ),
        line("not-git", &long(r#"{"argv":["notgit"]}"#)),
        line(
            "not-git-caller",
            &long(r#"{"argv":["notgit"],"env":{"GIT_OPTIONAL_LOCKS":"2"}}"#),
        ),
    ];
    let a = answers(Side::Native, &lines, &path, &[("GIT_OPTIONAL_LOCKS", "1")]);
    let outs: Vec<&str> = a.iter().map(|x| out_of(x)).collect();
    assert_eq!(
        outs,
        [r#""0""#, r#""0""#, r#""0""#, r#""1""#, r#""2""#],
        "{a:?}"
    );
}

#[test]
fn the_cap_keeps_whole_reads_under_max_out() {
    // A burst: the reads' sizes depend on the scheduler, so both sides are checked against
    // the rule, not each other: the kept part is a prefix, at least max_out long (the burst is
    // longer), and under max_out plus one 65536-byte read.
    let lines = vec![line(
        "burst",
        &long(r#"{"argv":["sh","-c","head -c 1000000 /dev/zero | tr '\\0' a"],"max_out":1000}"#),
    )];
    for side in [Side::Native, Side::Perl] {
        let a = answers(side, &lines, PATH, &[]);
        let s = &a[0];
        let start = s.find(r#""out":""#).unwrap() + 7;
        let end = s[start..].find('"').unwrap() + start;
        let out = &s[start..end];
        assert!(out.bytes().all(|b| b == b'a'), "{side:?}");
        assert!(
            out.len() >= 1000 && out.len() < 1000 + 65536,
            "{side:?}: {}",
            out.len()
        );
        assert!(s.contains(r#""exit":0"#), "{side:?}: {s}");
    }
}

#[test]
fn staged_output_is_kept_in_whole_reads() {
    // Three writes 0.5 s apart under a cap of 6: "aaaa" is under the cap, so the next read is
    // kept whole and the rest is read and dropped. On a loaded machine a read can take two
    // writes at once, so the rule: a prefix of "aaaabbbbcccc", at least "aaaabbbb".
    let staged = "printf aaaa; sleep 0.5; printf bbbb; sleep 0.5; printf cccc";
    let lines = vec![line(
        "staged",
        &long(&format!(
            r#"{{"argv":["sh","-c",{}],"max_out":6}}"#,
            q(staged)
        )),
    )];
    let (n, p) = both(|side| answers(side, &lines, PATH, &[]));
    for (side, a) in [(Side::Native, &n[0]), (Side::Perl, &p[0])] {
        assert!(
            a.contains(r#""exit":0,"#) && a.contains(r#""timed_out":false,"started":true"#),
            "{side:?}: {a}"
        );
        let out = out_of(a).trim_matches('"');
        assert!(
            out.len() >= 8 && "aaaabbbbcccc".starts_with(out),
            "{side:?}: {a}"
        );
    }
}

#[test]
fn timed_out_runs_keep_what_was_read() {
    // The child prints a line, leaves its mark, then sleeps past the timeout (TERM ends it, or it
    // ignores TERM and the KILL 300 ms later does). Exact on both sides: exit -1, timed_out,
    // started; `out` is the line, unless the child did not get to print it in time (no mark).
    each_side("timeout cases", |side, scale, t| {
        let s = 5 * scale;
        let cases = [("timeout", ""), ("timeout-term-ignored", "trap '' TERM; ")];
        let lines: Vec<String> = cases
            .iter()
            .map(|(id, first)| {
                let script = format!(r#"{first}echo x; : > "$1"; sleep {s}"#);
                let argv = sh(&script, &[&t.path(id)]);
                line(
                    id,
                    &format!(r#"{{"argv":{argv},"timeout_ms":{}}}"#, 1500 * scale),
                )
            })
            .collect();
        let got = answers(side, &lines, PATH, &[]);
        assert_eq!(got.len(), cases.len(), "{side:?}: {got:?}");
        for a in &got {
            assert!(
                a.contains(r#""exit":-1,"#) && a.contains(r#""timed_out":true,"started":true"#),
                "{side:?}: {a}"
            );
        }
        // a loss counts also when the other child did not get going
        let there = |id: &str| Path::new(&t.path(id)).exists();
        for ((id, _), a) in cases.iter().zip(&got) {
            if there(id) {
                lost(a)?;
            }
        }
        match cases.iter().find(|(id, _)| !there(id)) {
            Some((id, _)) => Err(Miss::NotGoing(format!("no mark of {id}"))),
            None => Ok(()),
        }
    });
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

fn group_alive(pgid: i32) -> bool {
    // SAFETY: signal 0 to a group only checks that one of its processes exists.
    unsafe { libc::kill(-(pgid as libc::pid_t), 0) == 0 }
}

fn wait_gone(f: impl Fn() -> bool, ms: u64) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(ms) {
        if !f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    !f()
}

fn read_pids(f: &str) -> Vec<i32> {
    std::fs::read_to_string(f)
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect()
}

#[test]
fn a_timeout_takes_the_group_along() {
    // sh starts a background sleeper (same group, same stdout pipe) and sleeps; at the
    // timeout both get TERM through the group, and neither is left. Precondition: the pid
    // file is written before the timeout.
    each_side("group timeout", |side, scale, t| {
        let pids = t.path("pids");
        let lines = vec![line(
            "group",
            &format!(
                r#"{{"argv":{},"timeout_ms":{}}}"#,
                sh(GROUP, &[&pids]),
                1500 * scale
            ),
        )];
        let t0 = Instant::now();
        let a = answers(side, &lines, PATH, &[]);
        assert!(
            a[0].contains(r#""exit":-1,"#) && a[0].contains(r#""timed_out":true"#),
            "{side:?}: {}",
            a[0]
        );
        // Far less than the 30 s the sleepers would take: the answer does not wait on them.
        assert!(t0.elapsed() < Duration::from_secs(25), "{side:?}");
        let p = read_pids(&pids);
        if p.len() != 2 {
            return Err(Miss::NotGoing(format!("pid file {p:?}")));
        }
        for pid in p {
            assert!(
                wait_gone(|| alive(pid), 10000),
                "{side:?}: {pid} still runs"
            );
        }
        lost(&a[0])
    });
}

#[test]
fn an_ignored_term_gets_kill_after_300_ms() {
    // sh and a background sleeper both ignore TERM (the sleeper inherits `trap ''`), so only
    // the KILL to the group ends them. Each side is a session that answered a line already,
    // so the time from writing the line to its answer is the timeout, the TERM-to-KILL wait
    // and little else: at least timeout + 300 ms always; more than timeout + 900 ms in each of
    // three runs only when the wait is longer than 300 ms. While the session waits
    // on its stdin after the answer, the timed-out leader is reaped (no zombie) and the
    // sleeper is gone.
    each_side("TERM-to-KILL wait", |side, scale, t| {
        let lp = t.path("leader");
        let timeout = 1500 * scale;
        let mut s = Session::start(side, false);
        let (warm, _) = s.ask("warm", &long(r#"{"argv":["true"]}"#));
        assert!(warm.contains(r#""exit":0,"#), "{side:?}: {warm}");
        let (a, took) = s.ask(
            "kill",
            &format!(r#"{{"argv":{},"timeout_ms":{timeout}}}"#, sh(DEAF, &[&lp])),
        );
        assert!(
            a.contains(r#""exit":-1,"#) && a.contains(r#""timed_out":true,"started":true"#),
            "{side:?}: {a}"
        );
        let (sleeper, leader) = (read_pids(&format!("{lp}.sleeper")), read_pids(&lp));
        for pid in &leader {
            assert!(
                !zombie(*pid),
                "{side:?}: the timed-out leader {pid} is not reaped"
            );
        }
        for pid in &sleeper {
            assert!(
                wait_gone(|| alive(*pid), 5000),
                "{side:?}: the sleeper {pid} outlived the KILL"
            );
        }
        let (st, in_time, _) = s.end(false, 30);
        assert!(in_time && st.success(), "{side:?}: {st:?}");
        if sleeper.len() != 1 || leader.len() != 1 {
            return Err(Miss::NotGoing(a));
        }
        let ms = took.as_millis() as u64;
        assert!(ms >= timeout + 290, "{side:?}: {ms} ms");
        if ms > timeout + 900 {
            return Err(Miss::Late(format!("{ms} ms for a {timeout} ms timeout")));
        }
        lost(&a)
    });
}

#[test]
fn a_timeout_sends_term_before_kill() {
    // A child that traps TERM leaves a mark and exits: the mark is there, so TERM came (KILL
    // cannot be trapped), within the 300 ms before KILL. Precondition: its id, written once the trap is set.
    each_side("TERM before KILL", |side, scale, t| {
        let f = t.path("term");
        let lines = vec![line(
            "term",
            &format!(
                r#"{{"argv":{},"timeout_ms":{}}}"#,
                sh(&stopped("sleep 30 & wait"), &[&f]),
                1500 * scale
            ),
        )];
        let a = answers(side, &lines, PATH, &[]);
        assert!(
            a[0].contains(r#""exit":-1,"#) && a[0].contains(r#""timed_out":true"#),
            "{side:?}: {}",
            a[0]
        );
        if read_pids(&f).len() != 1 {
            return Err(Miss::NotGoing(a[0].clone()));
        }
        if !Path::new(&format!("{f}.term")).exists() {
            return Err(Miss::Late("no TERM mark before the KILL".into()));
        }
        lost(&a[0])
    });
}

/// A child that writes `x` and then its pid file, then does `then` for 30 s, is stopped at the
/// deadline on both sides, and not before it: the first line kept, the answer long before 30 s, the
/// group gone.
///
/// The TERM's time is the child's own: the mark it makes then. It is compared with a file made before
/// the line goes to a helper that runs already, so neither the helper's start nor what it does after
/// the TERM makes a stop that came too early look late enough. The helper has read the stdin (`more`)
/// once by then.
fn stopped_at_the_deadline(name: &str, then: &str, more: &str) {
    let made = |f: &str| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    // a file's time can be this much old (Linux: the kernel's last tick)
    let tick = Duration::from_millis(10);
    each_side(name, |side, scale, t| {
        let pf = t.path("pid");
        let timeout = 1500 * scale;
        let mut s = Session::start(side, false);
        let (warm, _) = s.ask(
            "warm",
            &format!(r#"{{"argv":["true"],{more}"timeout_ms":60000}}"#),
        );
        assert!(warm.contains(r#""exit":0,"#), "{side:?}: {warm}");
        let sent = made(&t.file("sent", "", 0o600)).unwrap();
        let (a, took) = s.ask(
            name,
            &format!(
                r#"{{"argv":{},{more}"timeout_ms":{timeout}}}"#,
                sh(&stopped(then), &[&pf])
            ),
        );
        let (st, in_time, err) = s.end(false, 30);
        assert!(in_time && st.success(), "{side:?}: {st:?}");
        assert_eq!(err, "", "{side:?}: the helper's stderr");
        assert!(
            a.contains(r#""exit":-1,"#) && a.contains(r#""timed_out":true,"started":true"#),
            "{side:?}: {a}"
        );
        assert!(took < Duration::from_secs(25), "{side:?}");
        let term = made(&format!("{pf}.term"));
        if let Some(term) = term {
            let ran = term.duration_since(sent).unwrap_or_default();
            assert!(
                ran + tick >= Duration::from_millis(timeout),
                "{side:?}: TERM after {ran:?} of {timeout} ms"
            );
        }
        let pid = read_pids(&pf);
        if pid.len() != 1 {
            return Err(Miss::NotGoing(a));
        }
        assert!(
            wait_gone(|| group_alive(pid[0]), 10000),
            "{side:?}: the group {pid:?} is left"
        );
        if term.is_none() {
            return Err(Miss::Late("no TERM mark before the KILL".into()));
        }
        lost(&a)
    });
}

#[test]
fn stdin_is_closed_at_the_deadline() {
    // A process that left the group holds the stdin pipe and reads it only after the answer: it gets
    // what the pipe held at the answer (FIONREAD) and then the end, not one byte from a writer that
    // still waits for room. Each side is a session, so the helper runs on meanwhile.
    let file = "tests/vectors/json_roundtrip.jsonl";
    let sent = std::fs::metadata(repo().join(file)).unwrap().len();
    // (it ends by itself in 60 s, or with the test's folder)
    let holder = r#"use POSIX (); POSIX::setsid(); my $d = $ARGV[0]; my $t = time;
        my $put = sub { open(my $f, '>', "$d.tmp"); print $f $_[1]; close $f; rename("$d.tmp", "$d.$_[0]") };
        $put->('ready', '');
        until (-e "$d.go") { exit 1 if time - $t > 60 || !-e "$d.ready"; select(undef, undef, undef, 0.01) }
        my ($n, $k, $b, $held) = (0, 0, '', pack('i', 0));
        ioctl(STDIN, $^O eq 'darwin' ? 0x4004667f : 0x541b, $held) or $held = pack('i', -1);
        $n += $k while $k = sysread(STDIN, $b, 65536);
        $put->('got', unpack('i', $held) . " $n\n");"#;
    let script = r#"exec 3<&0; perl -e "$1" "$2" <&3 >/dev/null 2>&1 3<&- & exit 0"#;
    each_side("stdin closed at the deadline", |side, scale, t| {
        let at = t.path("holder");
        let mut s = Session::start(side, false);
        let (a, _) = s.ask(
            "closed",
            &format!(
                r#"{{"argv":{},"stdin":{{"$file":{}}},"timeout_ms":{}}}"#,
                sh(script, &[holder, &at]),
                q(file),
                1500 * scale
            ),
        );
        assert!(
            a.contains(r#""exit":-1,"out":"","timed_out":true,"started":true"#),
            "{side:?}: {a}"
        );
        let going = Path::new(&format!("{at}.ready")).exists();
        std::fs::write(format!("{at}.go"), "").unwrap();
        if !going {
            drop(s.end(false, 30));
            return Err(Miss::NotGoing(a));
        }
        let got = format!("{at}.got");
        assert!(
            wait_gone(|| !Path::new(&got).exists(), 30_000),
            "{side:?}: stdin has no end"
        );
        let got = std::fs::read_to_string(&got).unwrap();
        let got: Vec<i64> = got.split_whitespace().map(|n| n.parse().unwrap()).collect();
        assert!(
            got[1] == got[0] && got[1] < sent as i64,
            "{side:?}: {got:?} bytes (held, read) of {sent}"
        );
        let (st, in_time, _) = s.end(false, 30);
        assert!(in_time && st.success(), "{side:?}: {st:?}");
        if got[1] == 0 {
            return Err(Miss::NotGoing("nothing was written by the deadline".into()));
        }
        Ok(())
    });
}

#[test]
fn the_deadline_holds_while_stdin_is_unread() {
    // more stdin than a pipe holds (1 MiB where Linux has pages of 64 KiB), to a child that never
    // reads it
    let stdin = r#""stdin":{"$file":"tests/vectors/json_roundtrip.jsonl"},"#;
    stopped_at_the_deadline("stdin-deadline", "sleep 30", stdin);
}

#[test]
fn the_deadline_holds_after_stdout_is_closed() {
    stopped_at_the_deadline("closed-deadline", "exec >&-; sleep 30", "");
}

#[test]
fn the_deadline_holds_for_stdin_after_the_child_has_ended() {
    // a process the child leaves behind holds the stdin pipe open and never reads it: writing it is
    // part of the run, so the run lasts until the deadline
    let stdin = r#""stdin":{"$file":"tests/vectors/json_roundtrip.jsonl"},"#;
    let then = r#"exec 3<&0; (trap ': > "$1.term"; exit 0' TERM; sleep 30) <&3 3<&- >/dev/null 2>&1 & exit 0"#;
    stopped_at_the_deadline("stdin-left", then, stdin);
}

#[test]
fn a_leftover_grandchild_outlives_a_normal_run() {
    // util::run's clean-up is only for a run that is cut short: after a normal end the
    // helper's exit does not signal the child's (now empty of its leader) group, so a
    // grandchild that left the pipe lives on (Perl has no clean-up list at all).
    let t = Tmp::new("grandchild");
    // the folder's path in the grandchild's command line: no other process has it
    let word = t.path("");
    let script = "perl -e 'sleep 30' \"$1\" >/dev/null 2>&1 & echo $!";
    let input = long(&format!(
        r#"{{"argv":["sh","-c",{},"sh",{}]}}"#,
        q(script),
        q(&word)
    ));
    let (n, p) = both(|side| {
        let a = answers(side, &[line("gc", &input)], PATH, &[]);
        let start = a[0].find(r#""out":""#).unwrap() + 7;
        let end = a[0][start..].find('\\').unwrap() + start;
        common::Known::find(a[0][start..end].parse().unwrap(), &word)
    });
    std::thread::sleep(Duration::from_millis(300));
    let runs = |k: &Option<common::Known>| k.as_ref().is_some_and(|k| k.runs());
    assert!(runs(&p), "Perl: the grandchild was stopped");
    assert!(
        runs(&n),
        "native: the grandchild was stopped at the helper's exit"
    );
}

#[test]
fn sigchld_ignored_at_start_changes_nothing() {
    // A parent that ignores SIGCHLD (a daemon) passes that on across exec. Perl forces it
    // back to its default when it starts (with a warning); the native side does the same
    // before it spawns, so each child's status is still there to wait for.
    let t = Tmp::new("chld");
    t.file("ns", "echo \"ns $1\"\n", 0o755);
    // a file the search of the PATH passes over: its interpreter is not there
    std::fs::create_dir(t.0.join("bad")).unwrap();
    t.file("bad/ns", "#!/nonexistent/interpreter\n", 0o755);
    let dir = t.0.to_str().unwrap().to_string();
    let cases: Vec<(&str, String)> = vec![
        ("echo", r#"{"argv":["echo","hello"]}"#.into()),
        ("exit-3", r#"{"argv":["sh","-c","exit 3"]}"#.into()),
        (
            "killed-term",
            r#"{"argv":["sh","-c","kill -TERM $$"]}"#.into(),
        ),
        (
            "rel-prog-cwd",
            format!(r#"{{"argv":["./ns","a"],"cwd":{}}}"#, q(&dir)),
        ),
        // env PATH set: std's fork path; no `#!` line: ENOEXEC there.
        (
            "no-shebang-env-path",
            format!(
                r#"{{"argv":["ns","b"],"env":{{"PATH":{}}}}}"#,
                q(&format!("{dir}:{PATH}"))
            ),
        ),
        (
            "no-shebang-behind-a-bad-one",
            format!(
                r#"{{"argv":["ns","c"],"env":{{"PATH":{}}}}}"#,
                q(&format!("{dir}/bad:{dir}:{PATH}"))
            ),
        ),
        (
            "not-found",
            r#"{"argv":["no-such-program-store-test"]}"#.into(),
        ),
        ("after", r#"{"argv":["echo","after"]}"#.into()),
    ];
    let lines: Vec<String> = cases.iter().map(|(id, i)| line(id, &long(i))).collect();
    let ((n, n_err), (p, p_err)) = both(|side| run_side(side, &lines, PATH, &[], true));
    assert_eq!(n_err, "", "native stderr");
    assert!(
        p_err.is_empty() || p_err == "Can't ignore signal CHLD, forcing to default.\n",
        "perl stderr: {p_err}"
    );
    assert_eq!(n.len(), cases.len(), "{n:#?}");
    assert_eq!(n, p);
    let want = [
        r#""exit":0,"out":"hello\n""#,
        r#""exit":3,"#,
        r#""exit":143,"#,
        r#""exit":0,"out":"ns a\n""#,
        r#""exit":0,"out":"ns b\n""#,
        r#""exit":0,"out":"ns c\n""#,
        r#""exit":127,"#,
        r#""exit":0,"out":"after\n""#,
    ];
    for ((id, _), (a, w)) in cases.iter().zip(n.iter().zip(want)) {
        assert!(a.contains(w), "{id}: {a} lacks {w}");
    }
}

/// `store __test proc_run` (or the Perl driver) waiting on a 30 s sleeper in its own group: the
/// signal gives exit 143 and no process of the group is left. `closed`: the child closes its
/// stdout first, so the signal lands in util::run's final wait (after the read loop's EOF)
/// rather than in the read.
fn signal_while_waiting(side: Side, sig: libc::c_int, ignore_int: bool, closed: bool) {
    let t = Tmp::new(&format!("sig-{side:?}-{sig}-{ignore_int}-{closed}"));
    let pidf = t.path("pid");
    let close = if closed { "exec >&-; " } else { "" };
    // util::run sets its handlers after the fork and feeds stdin after that: a child that has read
    // stdin to its end before it writes its id shows that the signal finds them set
    let script = format!(
        r#"cat > "$1.in"; echo $$ > "$1.tmp"; mv "$1.tmp" "$1"; {close}exec perl -e 'sleep 30' "$1""#
    );
    let input = line(
        "wait",
        &format!(
            r#"{{"argv":["sh","-c",{},"sh",{}],"stdin":"go","timeout_ms":60000}}"#,
            q(&script),
            q(&pidf)
        ),
    );
    let mut c = command(side, PATH, &[]);
    dispositions(&mut c, ignore_int);
    let mut ch = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut i = ch.stdin.take().unwrap();
    i.write_all(format!("{input}\n").as_bytes()).unwrap();
    // stdin stays open until the end, so the line loop is inside util::run at the signal.
    let t0 = Instant::now();
    let mut child_pid = Vec::new();
    while t0.elapsed() < Duration::from_secs(30) {
        child_pid = read_pids(&pidf);
        if !child_pid.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // held by its number, its start time and the pid file's path in its command line; ended with
    // this function, whichever way that goes
    let sleeper = match child_pid[..] {
        [pid] => common::Known::find(pid, &pidf),
        _ => None,
    };
    let Some(sleeper) = sleeper else {
        let _ = ch.kill();
        let _ = ch.wait();
        panic!("{side:?}: no child seen running in 30 s: {child_pid:?}");
    };
    let pgid = sleeper.pid;
    if sleeper.pgid != pgid {
        let _ = ch.kill();
        let _ = ch.wait();
        panic!(
            "{side:?}: the child {pgid} is in the group {}",
            sleeper.pgid
        );
    }
    if closed {
        // Time for the child's `exec >&-` and the helper's EOF. Signalled earlier, the case
        // is the read one above; the answer is the same either way.
        std::thread::sleep(Duration::from_millis(500));
    }
    // SAFETY: sends the signal to the process this test started and has not reaped yet.
    assert_eq!(unsafe { libc::kill(ch.id() as libc::pid_t, sig) }, 0);
    let t1 = Instant::now();
    // Bounded: a process that ignores the signal would otherwise wait on its open stdin.
    while ch.try_wait().unwrap().is_none() && t1.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if ch.try_wait().unwrap().is_none() {
        let _ = ch.kill();
    }
    drop(i);
    let o = ch.wait_with_output().unwrap();
    assert_eq!(
        o.status.code(),
        Some(143),
        "{side:?} signal {sig} (INT ignored at start: {ignore_int}, stdout closed: {closed}): {:?}",
        o.status
    );
    assert_eq!(String::from_utf8_lossy(&o.stderr), "", "{side:?}");
    assert!(
        sleeper.ends_within(10) && wait_gone(|| group_alive(pgid), 10000),
        "{side:?} signal {sig}: the group {pgid} is still there 10 s later"
    );
}

#[test]
fn term_int_hup_while_waiting_exit_143_and_stop_the_group() {
    std::thread::scope(|s| {
        for side in [Side::Native, Side::Perl] {
            for closed in [false, true] {
                for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
                    s.spawn(move || signal_while_waiting(side, sig, false, closed));
                }
                // INT ignored at start (a background job): util::run's local $SIG{INT} takes it.
                s.spawn(move || signal_while_waiting(side, libc::SIGINT, true, closed));
            }
        }
    });
}

#[test]
fn after_a_finished_line_term_is_the_processs_own() {
    // util::run's catch ends with the run: TERM to a process that answered a line and waits
    // on its stdin kills it by the signal (TERM at its default here), on both sides.
    both(|side| {
        let mut s = Session::start(side, false);
        let (a, _) = s.ask("line", &long(r#"{"argv":["echo","done"]}"#));
        assert!(a.contains(r#""exit":0,"out":"done\n""#), "{side:?}: {a}");
        s.signal(libc::SIGTERM);
        let (st, in_time, err) = s.end(true, 20);
        use std::os::unix::process::ExitStatusExt;
        assert!(in_time, "{side:?}: still running 20 s after TERM");
        assert_eq!(st.signal(), Some(libc::SIGTERM), "{side:?}: {st:?}");
        assert_eq!(err, "", "{side:?}");
    });
}

#[test]
fn an_int_ignored_at_start_stays_ignored() {
    // A background job starts with INT ignored. util::run takes INT only while it waits: the
    // child inherits the IGNORE (the catch is set after the spawn), and after the line an INT
    // to the process changes nothing; it answers the next line and ends at EOF with 0. With
    // INT at its default the child sees DEFAULT.
    let sees = r#"{"argv":["perl","-e","print $SIG{INT} // q(DEFAULT)"]}"#;
    both(|side| {
        for (ignore_int, want) in [(true, "IGNORE"), (false, "DEFAULT")] {
            let mut s = Session::start(side, ignore_int);
            let (a, _) = s.ask("sees", &long(sees));
            assert!(
                a.contains(&format!(r#""exit":0,"out":"{want}""#)),
                "{side:?} (INT ignored: {ignore_int}): {a}"
            );
            if ignore_int {
                s.signal(libc::SIGINT);
                std::thread::sleep(Duration::from_millis(500));
                assert!(s.running(), "{side:?}: ended by an ignored INT");
                let (b, _) = s.ask("after", &long(r#"{"argv":["echo","after"]}"#));
                assert!(b.contains(r#""exit":0,"out":"after\n""#), "{side:?}: {b}");
            }
            let (st, in_time, err) = s.end(false, 30);
            assert!(in_time && st.success(), "{side:?}: {st:?}");
            assert_eq!(err, "", "{side:?}");
        }
    });
}
