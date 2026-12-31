//! proc::ident's Claude Code walk and process checks against plugin/helper/lib/identity.pm: the
//! same calls, one process a side with the same environment (claude_pid is cached per process),
//! over process tables in STORE_TEST_PROC and over real processes. The walk alone, with canned
//! executables, is a unit test of src/proc/ident.rs; the start times are tests/timefmt.rs.
#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

mod common;

/// The repo folder above native/, read at run time, as in the other test files.
fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// The Perl side: tab-separated calls in, the native side's `out` text out. Every child gets 60 s
/// in place of 1 or 2: a slow machine is not a process that cannot be read.
const REF: &str = r#"
BEGIN { no warnings 'once'; $testgate::IN_PROCESS = 1 }
use strict; use warnings;
$SIG{__WARN__} = sub { };
require $_ for qw(util.pm jsonc.pm identity.pm);
{
    no warnings 'redefine';
    my $run = \&util::run;
    *util::run = sub { my ($argv, %o) = @_; $o{timeout_ms} = 60000; return $run->($argv, %o) };
}
our $SID;
# a hook's main.pl has the launcher's text as an argument, the native helper in its environment
$main::STORE_LAUNCHER_PARENT = $ENV{STORE_LAUNCHER_PARENT};
sub rc::sid_dir { return $SID }
sub text {
    my ($s) = @_;
    return 'null' unless defined $s;
    utf8::encode($s) if utf8::is_utf8($s);
    $s =~ s/([\\"])/\\$1/g;
    return "\"$s\"";
}
# a recorded value: its JSON (a number stays one), and whether a text is a character string
sub start {
    my ($v) = @_;
    return '"lstart":null,"chars":false' unless defined $v;
    my $j = jsonc::encode_bytes([$v]);
    return '"lstart":' . substr($j, 1, -1) . ',"chars":' . (utf8::is_utf8($v) ? 'true' : 'false');
}
sub bool { return $_[0] ? 'true' : 'false' }
while (my $l = <STDIN>) {
    chomp $l;
    my ($fn, @a) = split /\t/, $l, -1;
    my $v;
    if ($fn eq 'claude_pid') {
        $SID = $a[0];
        my $c = identity::claude_pid();
        $v = sprintf '{"pid":%s,%s,"found":%s}', $c->{pid}, start($c->{lstart}), bool($c->{found});
    }
    elsif ($fn eq 'alive') { $v = bool(identity::alive(@a)) }
    elsif ($fn eq 'alive_verified') { $v = bool(identity::alive_verified(@a)) }
    elsif ($fn eq 'start_time') { $v = text(identity::start_time($a[0])) }
    elsif ($fn eq 'exe') { $v = text(identity::_exe($a[0])) }
    elsif ($fn eq 'parent_and_comm') {
        my ($p, $c) = identity::_parent_and_comm($a[0]);
        $v = defined $p ? sprintf('{"ppid":%s,"comm":%s}', $p, text($c)) : 'null';
    }
    else { die "fn $fn" }
    print "{\"v\":$v}\n";
}
"#;

/// A temp folder, removed at the end.
struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = common::fresh_dir(&format!("ident-{tag}"));
        Tmp(std::fs::canonicalize(&p).unwrap())
    }

    fn file(&self, rel: &str, data: &[u8]) -> String {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
        p.display().to_string()
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A process that waits on its stdin, killed at the end.
struct Waiter(Child);

impl Waiter {
    /// The helper copied to `exe`, so its executable has that path.
    fn copy(exe: &Path) -> Waiter {
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::copy(env!("CARGO_BIN_EXE_store"), exe).unwrap();
        let mut c = Command::new(exe);
        c.args(["__test", "proc_ident", "--root"])
            .arg(repo())
            .env("STORE_TEST_MODE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // a fork of another test can hold the copy open for writing until its exec
        for _ in 0..200 {
            match c.spawn() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                r => return Waiter(r.unwrap()),
            }
        }
        panic!("{}: still busy", exe.display());
    }

    fn pid(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(mut c: Command, input: String, env: &[(&str, &str)]) -> String {
    c.env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .env("STORE_TEST_MODE", "1")
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let w = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let o = child.wait_with_output().unwrap();
    w.join().unwrap().unwrap();
    assert!(
        o.status.success(),
        "{}\n{}{}",
        o.status,
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// Runs the calls (a function name, then its arguments) on both sides, compares them, and gives
/// the answers (the text of `out`).
fn same(what: &str, calls: &[Vec<String>], env: &[(&str, &str)]) -> Vec<String> {
    let mut lines = String::new();
    let mut feed = String::new();
    for c in calls {
        let args = match (c[0].as_str(), &c[1..]) {
            ("claude_pid", [dir]) => format!(",\"sid_dir\":\"{dir}\""),
            (_, []) => String::new(),
            (_, [pid]) => format!(",\"pid\":{pid}"),
            (_, [pid, l, ..]) => format!(",\"pid\":{pid},\"lstart\":\"{l}\""),
        };
        lines.push_str(&format!(
            "{{\"id\":0,\"in\":{{\"fn\":\"{}\"{args}}}}}\n",
            c[0]
        ));
        feed.push_str(&format!("{}\n", c.join("\t")));
    }
    let mut n = Command::new(env!("CARGO_BIN_EXE_store"));
    n.args(["__test", "proc_ident", "--root"]).arg(repo());
    let mut p = Command::new("perl");
    p.arg("-I").arg(repo().join("plugin/helper/lib"));
    p.args(["-e", REF]);
    let native: Vec<String> = run(n, lines, env)
        .lines()
        .map(|l| {
            l.strip_prefix("{\"id\":0,\"out\":")
                .and_then(|l| l.strip_suffix('}'))
                .unwrap_or_else(|| panic!("{what}: {l}"))
                .to_string()
        })
        .collect();
    let perl: Vec<String> = run(p, feed, env).lines().map(String::from).collect();
    assert_eq!(native.len(), calls.len(), "{what}: native answers");
    assert_eq!(perl.len(), calls.len(), "{what}: perl answers");
    for (i, c) in calls.iter().enumerate() {
        assert_eq!(native[i], perl[i], "{what}: {c:?} {env:?}");
    }
    native
}

fn call(f: &str, args: &[&str]) -> Vec<String> {
    std::iter::once(f)
        .chain(args.iter().copied())
        .map(String::from)
        .collect()
}

/// claude_pid's answer has this pid and verdict.
fn names(answer: &str, pid: u32, found: bool) -> bool {
    answer.starts_with(&format!("{{\"v\":{{\"pid\":{pid},\"lstart\":"))
        && answer.ends_with(&format!("\"found\":{found}}}}}"))
}

#[test]
fn claude_pid_matches_perl_on_a_process_table() {
    let t = Tmp::new("walk");
    let me = std::process::id();
    let worker = Waiter::copy(&t.0.join("claude/versions/9.9.9"));
    let plain = Waiter::copy(&t.0.join("bin/node"));
    let (w, p) = (worker.pid(), plain.pid());
    // no process has these pids: past every system's limit
    let (a, b) = (5_000_001u32, 5_000_002u32);
    let (ws, ps, ms) = (w.to_string(), p.to_string(), me.to_string());
    let go = |what: &str, table: &str, env: &[(&str, &str)]| {
        let f = t.file("table", table.as_bytes());
        let mut e = vec![("STORE_TEST_PROC", f.as_str())];
        e.extend_from_slice(env);
        same(what, &[call("claude_pid", &[])], &e).remove(0)
    };
    let from_w = ("STORE_TEST_PPID", ws.as_str());
    let from_p = ("STORE_TEST_PPID", ps.as_str());
    let from_a = ("STORE_TEST_PPID", "5000001");

    // a background session's worker under its pty host and the supervisor
    let bg = format!("{w} {p} claude-bg-worker\n{p} {me} claude bg-pty-host\n{me} 1 claude\n");
    let got = go("the worker by its executable", &bg, &[from_w]);
    assert!(names(&got, w, true), "{got}");
    let got = go("a process that is not it", &bg, &[from_p]);
    assert!(names(&got, me, true), "{got}");
    // the first executable cannot be read: the anchor, never the worker past it
    let gone = format!("{a} {w} node\n{w} {me} claude-bg-worker\n{me} 1 claude\n");
    let got = go("an unreadable executable", &gone, &[from_a]);
    assert!(names(&got, me, true), "{got}");

    // CLAUDE_PID names a process of the chain (it need not have a parent to read), or none
    let chain = format!("{p} {me} node\n{me} {b} zsh\n");
    for (v, pid, found) in [
        (ms.as_str(), me, true),
        (ps.as_str(), p, true),
        ("5000002", b, true),
        ("5000001", p, false),
        ("junk", p, false),
        ("", p, false),
    ] {
        let got = go("CLAUDE_PID", &chain, &[from_p, ("CLAUDE_PID", v)]);
        assert!(names(&got, pid, found), "CLAUDE_PID={v}: {got}");
    }

    // an orphan's walk finds nothing, whatever CLAUDE_PID says
    for ppid in [0, 1] {
        let v = ppid.to_string();
        let e = [("STORE_TEST_PPID", v.as_str()), ("CLAUDE_PID", ms.as_str())];
        let got = go("an orphan", &chain, &e);
        assert!(names(&got, ppid, false), "{got}");
    }
    // a value that is no number: the real parent
    let claude = format!("{me} 1 claude\n");
    let got = go("a bad ppid", &claude, &[("STORE_TEST_PPID", "1x")]);
    assert!(names(&got, me, true), "{got}");

    // 12 processes at most, over the real seam
    for n in [11, 12] {
        let mut long = String::new();
        for i in 0..n {
            let next = if i + 1 == n { me } else { b + i + 1 };
            long.push_str(&format!("{} {next} sh\n", b + i));
        }
        long.push_str(&claude);
        let got = go("a long chain", &long, &[("STORE_TEST_PPID", "5000002")]);
        assert!(names(&got, if n == 11 { me } else { b }, n == 11), "{got}");
    }
    // the launcher's shell is the parent: its own parent is the start, unless the text is another's
    let sh = format!("{b} {p} sh\n{p} 1 node\n");
    for (v, pid) in [
        (format!("{b}:{p}"), p),
        (format!("{b}:1"), 1),
        (format!("{a}:{p}"), b),
        (format!("{p}:{b}"), b),
        (format!("{b}:"), b),
        (format!("{b}:0"), b),
        (format!("{b}:0{p}"), b),
        (format!("0{b}:{p}"), b),
        (format!("{b}:{p}\n"), b),
        (format!("{b}:{p}:{p}"), b),
        (format!(" {b}:{p}"), b),
        (format!("{b}"), b),
        (String::new(), b),
    ] {
        let e = [
            ("STORE_TEST_PPID", "5000002"),
            ("STORE_LAUNCHER_PARENT", v.as_str()),
        ];
        let got = go("the launcher's parent", &sh, &e);
        assert!(names(&got, pid, false), "{v:?}: {got}");
    }
    // no table, lines that are none
    let none = ("STORE_TEST_PROC", "/nonexistent/table");
    let got = go("a missing table", "", &[from_p, none]);
    assert!(names(&got, p, false), "{got}");
    let odd = format!("x\n {p}\t{me}  node  \r\n{me} 1\n");
    let got = go("odd lines", &odd, &[from_p]);
    assert!(names(&got, p, false), "{got}");

    // the fixed answer, and its verdict
    for v in ["0", "1", ""] {
        let e = [
            ("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026"),
            ("STORE_TEST_CLAUDE_FOUND", v),
        ];
        let got = go("the fixed pid", "", &e);
        assert!(names(&got, 4242, v != "0"), "{got}");
    }
}

#[test]
fn the_start_time_of_classic_alive_json_matches_perl() {
    let t = Tmp::new("alive");
    let me = std::process::id().to_string();
    let table = t.file("table", format!("{me} 1 claude\n").as_bytes());
    let env = [
        ("STORE_TEST_PROC", table.as_str()),
        ("STORE_TEST_PPID", me.as_str()),
    ];
    let rec = |pid: &str, l: &str| format!("{{\"pid\":{pid},\"pid_lstart\":{l}}}").into_bytes();
    let day = "\"Tue Oct 20 14:05:12 2026\"";
    let good = || rec(&me, day);
    let time = |l: &str| rec(&me, l);
    let sized = |n: usize| {
        let mut v = good();
        v.pop();
        v.extend_from_slice(b",\"x\":\"");
        v.resize(n - 2, b'a');
        v.extend_from_slice(b"\"}");
        v
    };
    // the file, and whether its time is the answer
    let files: Vec<(&str, Option<Vec<u8>>, bool)> = vec![
        ("no file", None, false),
        ("the record", Some(good()), true),
        ("text pid", Some(rec(&format!("\"{me}\""), day)), true),
        ("another pid", Some(rec("4242", day)), false),
        ("pid 0", Some(rec("0", day)), false),
        ("a leading 0", Some(rec(&format!("\"0{me}\""), day)), false),
        ("a float", Some(rec(&format!("{me}.5"), day)), false),
        ("a round float", Some(rec(&format!("{me}.0"), day)), true),
        ("a true pid", Some(rec("true", day)), false),
        ("a pid list", Some(rec(&format!("[{me}]"), day)), false),
        ("no pid", Some(b"{\"pid_lstart\":\"x\"}".to_vec()), false),
        ("no time", Some(format!("{{\"pid\":{me}}}").into()), false),
        ("a null time", Some(time("null")), false),
        ("an empty time", Some(time("\"\"")), false),
        ("a blank time", Some(time("\" \\t\"")), false),
        ("a wide blank time", Some(time("\"\\u3000\"")), false),
        ("a number as time", Some(time("17")), true),
        ("a fraction as time", Some(time("17.50")), true),
        ("a number past the range", Some(time("1e400")), true),
        ("digits as time", Some(time("\"17\"")), true),
        (
            "a byte that is no text",
            Some(
                [
                    &b"{\"pid\":"[..],
                    me.as_bytes(),
                    b",\"pid_lstart\":\"M\xffr\"}",
                ]
                .concat(),
            ),
            true,
        ),
        ("an escaped letter", Some(time("\"M\\u00e4r\"")), true),
        ("a true time", Some(time("true")), false),
        ("another language", Some(time("\"Di Mär 3 2026\"")), true),
        ("a list", Some(b"[1]".to_vec()), false),
        ("cut off", Some(good()[..30].to_vec()), false),
        ("not JSON", Some(b"\xff\x00{".to_vec()), false),
        ("empty", Some(Vec::new()), false),
        ("4096 bytes", Some(sized(4096)), true),
        ("4097 bytes", Some(sized(4097)), false),
    ];
    let own = same("no session", &[call("claude_pid", &[])], &env).remove(0);
    for (i, (what, data, used)) in files.iter().enumerate() {
        let dir = t.0.join(format!("s{i}"));
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(d) = data {
            std::fs::write(dir.join("classic-alive.json"), d).unwrap();
        }
        let dir = dir.display().to_string();
        let got = same(what, &[call("claude_pid", &[&dir])], &env);
        assert_eq!(got[0] != own, *used, "{what}: {}", got[0]);
        let has = |s: &str| got[0].contains(s);
        match *what {
            "a number as time" => assert!(has("\"lstart\":17,"), "{}", got[0]),
            "digits as time" => assert!(has("\"lstart\":\"17\","), "{}", got[0]),
            "another language" => assert!(has("\"chars\":true"), "{}", got[0]),
            _ => assert!(has("\"chars\":false"), "{}", got[0]),
        }
    }
    // a folder in the file's place
    let dir = t.0.join("folder");
    std::fs::create_dir_all(dir.join("classic-alive.json")).unwrap();
    let dir = dir.display().to_string();
    let got = same("a folder", &[call("claude_pid", &[&dir])], &env);
    assert_eq!(got[0], own);
}

#[test]
fn process_checks_match_perl() {
    let t = Tmp::new("checks");
    let copy = t.0.join("claude/versions/9.9.9");
    let worker = Waiter::copy(&copy);
    let dead = {
        let gone = Waiter::copy(&t.0.join("bin/gone"));
        gone.pid().to_string()
    };
    let (w, me) = (worker.pid().to_string(), std::process::id().to_string());
    let start = same("the start", &[call("start_time", &[&w])], &[]).remove(0);
    let start = start
        .strip_prefix("{\"v\":\"")
        .and_then(|l| l.strip_suffix("\"}"))
        .expect("a start time");
    let mut calls = Vec::new();
    for pid in [w.as_str(), &me, &dead, "1", "0", "5000001"] {
        // its own start (the worker's), another one (a reused pid's record), none
        for lstart in [start, "Tue Oct 20 14:05:12 2026", ""] {
            calls.push(call("alive", &[pid, lstart]));
            calls.push(call("alive_verified", &[pid, lstart]));
        }
        calls.push(call("exe", &[pid]));
    }
    let got = same("checks", &calls, &[]);
    let v = |b: bool| format!("{{\"v\":{b}}}");
    let want = [true, true, false, false, true, false].map(v);
    assert_eq!(got[..6], want);
    assert_eq!(got[6], format!("{{\"v\":\"{}\"}}", copy.display()));
    // the ended one
    assert!(got[14..20].iter().all(|x| *x == v(false)), "{got:?}");
    assert_eq!(got[20], "{\"v\":null}");
    // the seam decides for its pid alone
    let seam = format!("{w}:Tue Oct 20 14:05:12 2026");
    let env = [("STORE_TEST_CLAUDE_PID", seam.as_str())];
    let got = same("the seam", &calls[..13], &env);
    let want = [false, false, true, true, true, false].map(v);
    assert_eq!(got[..6], want);
}

/// Linux with a stand-in /proc: malformed and unreadable entries, and the walk over it.
#[cfg(target_os = "linux")]
#[test]
fn a_stand_in_proc_matches_perl() {
    let t = Tmp::new("proc");
    let tail = "1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0 2955934 76136448 17344\n";
    t.file("stat", b"cpu 1 2\nbtime 1767225600\nprocesses 5\n");
    let entry = |pid: &str, text: String| t.file(&format!("{pid}/stat"), text.as_bytes());
    entry("5000001", format!("5000001 (my (p) rog) S 5000002 {tail}"));
    entry("5000002", format!("5000002 (claude) S 1 {tail}"));
    entry("5000003", "5000003 (cut) S 1 1 1\n".into());
    entry("5000004", String::new());
    std::fs::create_dir_all(t.0.join("5000005/stat")).unwrap();
    let mut calls = Vec::new();
    for pid in 5_000_001..=5_000_006 {
        for f in ["start_time", "parent_and_comm"] {
            calls.push(call(f, &[&pid.to_string()]));
        }
    }
    let root = t.0.display().to_string();
    let env = [("STORE_TEST_PROC_ROOT", root.as_str())];
    let got = same("a stand-in /proc", &calls, &env);
    assert_eq!(got[0], "{\"v\":\"Thu Jan 1 08:12:39 2026\"}");
    assert_eq!(got[1], "{\"v\":{\"ppid\":5000002,\"comm\":\"my (p) rog\"}}");
    assert!(got[4..].iter().all(|v| v == "{\"v\":null}"), "{got:?}");
    let env = [env[0], ("STORE_TEST_PPID", "5000001")];
    let got = same("the walk", &[call("claude_pid", &[])], &env);
    assert!(names(&got[0], 5_000_002, true), "{}", got[0]);
}
