//! `log` and `usage` against their Perl twins, whole calls through each helper's main: the same
//! arguments, stdin, files and environment on a test stage (a plugin copy with the marker, so both
//! sides have the same clock and Claude Code process), then stdout, stderr, the exit code and every
//! file left, with its mode, must be the same after each call. Of Perl's stderr only the warnings a
//! test names (`World::warns`) are left out; the native stderr is compared whole.
#![cfg(unix)]

mod common;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Seek, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

/// A call that takes longer is stopped, and the test fails.
const LIMIT: Duration = Duration::from_secs(120);
const NOW: &str = "2026-10-21T14:05:12.345+03:00";
/// NOW in epoch seconds.
const NOW_S: i64 = 1_792_580_712;
const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
const STARTED: &str = "Tue Oct 20 14:05:12 2026";

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Who {
    Perl,
    Native,
}

/// One call: its arguments and stdin.
type Step = (Vec<Vec<u8>>, Vec<u8>);
type Env = Vec<(&'static str, OsString)>;

/// Files made first (paths under the temp folder), then calls.
#[derive(Clone, Default)]
struct Scenario {
    name: String,
    files: Vec<(String, Vec<u8>)>,
    /// A link's path and what it holds, under the temp folder both.
    links: Vec<(String, String)>,
    env: Env,
    steps: Vec<Step>,
}

/// Exit code, stdout, stderr.
type Answer = (i32, Vec<u8>, Vec<u8>);
/// Path, mode, bytes (none for a folder).
type Left = Vec<(PathBuf, u32, Option<Vec<u8>>)>;
/// Each call's answer, and the files after each.
type Ran = (Vec<Answer>, Vec<Left>);

/// The files after the last call.
fn last(r: &Ran) -> &Left {
    r.1.last().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// What a call finds on its stdin, and what it may take.
#[derive(Clone, Copy, PartialEq)]
enum Stdin {
    Whole,
    /// The bytes, then a read error (EAGAIN), the pipe still open.
    Torn,
    /// The bytes, and 512 MB of address space where the system can limit it (not macOS).
    Small,
}

const SMALL: &str = "ulimit -v 524288 2>/dev/null; exec \"$@\"";

/// Reads fail once the pipe is empty, for the program that takes this one's place.
const TORN: &str = "use Fcntl; my $r = ''; vec($r, 0, 1) = 1; select $r, undef, undef, undef; \
                    fcntl(STDIN, F_SETFL, O_NONBLOCK) or die; exec @ARGV or die";

/// The child's output from another thread, so that a wait for it can end.
fn output_of(child: Child) -> mpsc::Receiver<Output> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(child.wait_with_output().unwrap()));
    rx
}

fn kill(pid: u32) {
    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
}

/// Perl's warnings that a test leaves out, and those that came.
#[derive(Default)]
struct Warnings {
    named: Vec<&'static str>,
    seen: Vec<String>,
    other: Vec<String>,
}

/// A temp folder with the test stage, a home and a handoff root `w`; removed at the end.
struct World {
    dir: PathBuf,
    warnings: Mutex<Warnings>,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        if !std::thread::panicking() {
            let w = self.warnings.lock().unwrap();
            let gone = |n: &&&str| !w.seen.iter().any(|s| s == **n);
            let gone: Vec<_> = w.named.iter().filter(gone).collect();
            assert!(gone.is_empty(), "warnings that never came: {gone:?}");
        }
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy(&p, &q);
        } else {
            std::fs::copy(&p, &q).unwrap();
        }
    }
}

fn put(p: &Path, data: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn remove(p: &Path) {
    if p.is_dir() && !p.is_symlink() {
        std::fs::remove_dir_all(p).unwrap();
    } else {
        let _ = std::fs::remove_file(p);
    }
}

fn left(d: &Path, out: &mut Left) {
    let Ok(l) = std::fs::read_dir(d) else { return };
    let mut l: Vec<PathBuf> = l.flatten().map(|e| e.path()).collect();
    l.sort();
    for p in l {
        let mode = std::fs::symlink_metadata(&p).unwrap().mode() & 0o7777;
        if p.is_dir() && !p.is_symlink() {
            out.push((p.clone(), mode, None));
            left(&p, out);
        } else {
            out.push((p.clone(), mode, Some(std::fs::read(&p).unwrap_or_default())));
        }
    }
}

impl World {
    fn new(tag: &str) -> World {
        let dir = common::fresh_dir(&format!("cmdlog-{tag}"));
        let w = World {
            dir: std::fs::canonicalize(&dir).unwrap(),
            warnings: Mutex::default(),
        };
        copy(&repo().join("plugin"), &w.stage());
        for mark in [".store-test-stage", ".test-consent-home"] {
            put(&w.stage().join(mark), b"");
        }
        w
    }

    /// Perl's warnings that are no difference here, each as `<text> at <file under helper/>`, with
    /// PID for this process's id. Each must come; any other line of Perl's stderr is compared.
    fn warns(self, named: &[&'static str]) -> World {
        self.warnings.lock().unwrap().named = named.to_vec();
        self
    }

    /// Perl's stderr without the lines that `warns` names.
    fn without_warnings(&self, err: &[u8]) -> Vec<u8> {
        let from = format!(" at {}/helper/", self.stage().display());
        let form = |l: &[u8]| {
            let l = std::str::from_utf8(l).ok()?;
            let (text, at) = l.trim_end_matches('\n').rsplit_once(from.as_str())?;
            let (file, line) = at.strip_suffix('.')?.split_once(" line ")?;
            let digits = !line.is_empty() && line.bytes().all(|c| c.is_ascii_digit());
            digits.then(|| format!("{text} at {file}"))
        };
        let mut w = self.warnings.lock().unwrap();
        let pid = std::process::id().to_string();
        let mut kept = Vec::new();
        for l in err.split_inclusive(|c| *c == b'\n') {
            let Some(f) = form(l) else {
                kept.extend(l);
                continue;
            };
            // the id goes into the names that ask for it: another number can hold its digits
            let name = w.named.iter().find(|n| n.replace("PID", &pid) == f);
            let name = name.map(|n| n.to_string());
            if name.is_none() {
                kept.extend(l);
            }
            let to = if name.is_some() {
                &mut w.seen
            } else {
                &mut w.other
            };
            let f = name.unwrap_or(f);
            if !to.contains(&f) {
                to.push(f);
            }
        }
        kept
    }

    fn stage(&self) -> PathBuf {
        self.dir.join("stage")
    }

    fn at(&self, p: &str) -> String {
        self.dir.join(p).to_str().unwrap().to_string()
    }

    fn brand(&self) -> String {
        let m = std::fs::read_to_string(self.stage().join(".claude-plugin/plugin.json")).unwrap();
        let rest = &m[m.find("\"name\"").unwrap() + 6..];
        rest.split('"').nth(1).unwrap().to_string()
    }

    /// `log --sid SID --root w` and these words.
    fn log(&self, more: &[&str], stdin: impl AsRef<[u8]>) -> Step {
        let w = self.at("w");
        let mut a = vec!["log", "--sid", SID, "--root", &w];
        a.extend(more);
        (
            a.iter().map(|x| x.as_bytes().to_vec()).collect(),
            stdin.as_ref().to_vec(),
        )
    }

    fn spawn(&self, who: Who, args: &[Vec<u8>], env: &Env, stdin: Stdin) -> Child {
        self.command(who, args, env, stdin).spawn().unwrap()
    }

    fn command(&self, who: Who, args: &[Vec<u8>], env: &Env, stdin: Stdin) -> Command {
        let mut words: Vec<OsString> = match who {
            Who::Native => vec![env!("CARGO_BIN_EXE_store").into()],
            Who::Perl => vec!["perl".into(), self.stage().join("helper/main.pl").into()],
        };
        if stdin == Stdin::Torn {
            words.splice(0..0, ["perl", "-e", TORN, "--"].map(OsString::from));
        }
        if stdin == Stdin::Small {
            words.splice(0..0, ["/bin/sh", "-c", SMALL, "sh"].map(OsString::from));
        }
        let mut c = Command::new(&words[0]);
        c.args(&words[1..])
            .args(args.iter().map(|a| OsStr::from_bytes(a)))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.dir.join("home"))
            .env("TZ", "Europe/Berlin")
            .env("STORE_PLUGIN_ROOT", self.stage())
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", NOW)
            .env(
                "STORE_TEST_CLAUDE_PID",
                format!("{}:{STARTED}", std::process::id()),
            )
            // with STORE_HELPER=perl a hand-over to Perl is refused, so it shows as a difference
            .envs((who == Who::Native).then_some(("STORE_HELPER", "perl")))
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, _) in env.iter().filter(|(_, v)| v == "-unset-") {
            c.env_remove(k);
        }
        c
    }

    fn answer(&self, who: Who, o: &Output) -> Answer {
        (
            o.status.code().unwrap_or(-1),
            o.stdout.clone(),
            match who {
                Who::Perl => self.without_warnings(&o.stderr),
                Who::Native => o.stderr.clone(),
            },
        )
    }

    fn call(&self, who: Who, step: &Step, env: &Env) -> Answer {
        self.call_with(who, step, env, Stdin::Whole)
    }

    fn call_with(&self, who: Who, (args, stdin): &Step, env: &Env, how: Stdin) -> Answer {
        let mut child = self.spawn(who, args, env, how);
        let (mut pipe, pid) = (child.stdin.take().unwrap(), child.id());
        let stdin = stdin.clone();
        // a child that ends without reading it closes the pipe
        let t = std::thread::spawn(move || {
            let _ = pipe.write_all(&stdin);
            (how == Stdin::Torn).then_some(pipe)
        });
        let o = output_of(child).recv_timeout(LIMIT);
        if o.is_err() {
            kill(pid);
        }
        drop(t.join().unwrap());
        // never an answer: two calls that both hang are no match
        let o = o.unwrap_or_else(|_| {
            let args: Vec<_> = args.iter().map(|a| text(a)).collect();
            panic!("{who:?} stopped after {LIMIT:?}: {args:?}")
        });
        self.answer(who, &o)
    }

    /// How much of its stdin, a file, the call took: the child shares this process's offset.
    fn taken(&self, who: Who, (args, stdin): &Step, env: &Env) -> u64 {
        let path = self.dir.join("stdin");
        put(&path, stdin);
        let mut file = File::open(path).unwrap();
        let mut c = self.command(who, args, env, Stdin::Whole);
        let child = c.stdin(file.try_clone().unwrap()).spawn().unwrap();
        let pid = child.id();
        let o = output_of(child).recv_timeout(LIMIT);
        if o.is_err() {
            kill(pid);
        }
        o.expect("it ends");
        file.stream_position().unwrap()
    }

    /// The call with an open stdin that gives nothing: whether it ended within `limit` all the
    /// same, and its answer; else the bytes come then, and the answer to them.
    fn unread(&self, who: Who, (args, stdin): &Step, env: &Env, limit: u64) -> (bool, Answer) {
        let mut child = self.spawn(who, args, env, Stdin::Whole);
        let (mut pipe, pid) = (child.stdin.take().unwrap(), child.id());
        let done = output_of(child);
        if let Ok(o) = done.recv_timeout(Duration::from_secs(limit)) {
            return (true, self.answer(who, &o));
        }
        let _ = pipe.write_all(stdin);
        drop(pipe);
        let o = done.recv_timeout(LIMIT);
        if o.is_err() {
            kill(pid);
        }
        (false, self.answer(who, &o.expect("it ends with its stdin")))
    }

    /// The scenario on one side.
    fn run(&self, who: Who, s: &Scenario) -> Ran {
        self.run_with(who, s, Stdin::Whole)
    }

    fn run_with(&self, who: Who, s: &Scenario, how: Stdin) -> Ran {
        self.start(s);
        let one = |x: &Step| (self.call_with(who, x, &s.env, how), self.files());
        s.steps.iter().map(one).unzip()
    }

    fn files(&self) -> Left {
        let mut files = Vec::new();
        for d in ["home", "w", "x"] {
            left(&self.dir.join(d), &mut files);
        }
        files
    }

    /// A clean home and root with the scenario's files.
    fn start(&self, s: &Scenario) {
        for d in ["home", "w", "x"] {
            remove(&self.dir.join(d));
        }
        std::fs::create_dir_all(self.dir.join("home")).unwrap();
        for (p, data) in &s.files {
            if data == b"-folder-" {
                std::fs::create_dir_all(self.dir.join(p)).unwrap();
            } else {
                put(&self.dir.join(p), data);
            }
        }
        for (p, to) in &s.links {
            let p = self.dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(self.dir.join(to), p).unwrap();
        }
    }

    /// The Perl answers and files, and where the native ones differ.
    fn compare(&self, s: &Scenario) -> (Ran, Option<String>) {
        let p = self.run(Who::Perl, s);
        let n = self.run(Who::Native, s);
        let d = differs(s, &n, &p);
        (p, d)
    }

    /// Every scenario must be the same on both sides; the Perl answers and files of each.
    fn same(&self, all: &[Scenario]) -> Vec<Ran> {
        let mut bad = Vec::new();
        let mut out = Vec::new();
        for s in all {
            let (p, d) = self.compare(s);
            bad.extend(d);
            out.push(p);
        }
        assert!(
            bad.is_empty(),
            "{} of {} scenarios differ\n{}\nPerl's warnings not named: {:#?}",
            bad.len(),
            all.len(),
            bad[..bad.len().min(12)].join("\n"),
            self.warnings.lock().unwrap().other
        );
        out
    }
}

/// Both texts around their first difference.
fn around(n: &[u8], p: &[u8]) -> String {
    let at = n.iter().zip(p).take_while(|(a, b)| a == b).count();
    let cut = |s: &[u8]| {
        String::from_utf8_lossy(&s[at.saturating_sub(160)..(at + 160).min(s.len())]).into_owned()
    };
    format!("\n    native ..{:?}\n    perl   ..{:?}", cut(n), cut(p))
}

/// The first call that is not the same: its answer, else the files after it.
fn differs(s: &Scenario, n: &Ran, p: &Ran) -> Option<String> {
    (0..s.steps.len()).find_map(|i| {
        let args = s.steps[i].0.iter().skip(5);
        let args: Vec<_> = args.map(|a| String::from_utf8_lossy(a)).collect();
        let stdin = String::from_utf8_lossy(&s.steps[i].1);
        let stdin: String = stdin.chars().take(300).collect();
        let (a, b) = (&n.0[i], &p.0[i]);
        let what = if a != b {
            let show =
                |a: &Answer| format!("{} {} {}", a.0, a.1.escape_ascii(), a.2.escape_ascii());
            format!("\n    native {}\n    perl   {}", show(a), show(b))
        } else {
            files_differ(&n.1[i], &p.1[i])?
        };
        Some(format!("{} step {i} {args:?} {stdin:?}{what}", s.name))
    })
}

fn files_differ(n: &Left, p: &Left) -> Option<String> {
    let names =
        |l: &Left| -> Vec<(PathBuf, u32)> { l.iter().map(|(p, m, _)| (p.clone(), *m)).collect() };
    if names(n) != names(p) {
        let (a, b) = (names(n), names(p));
        let only = |x: &[(PathBuf, u32)], y: &[(PathBuf, u32)]| -> Vec<(PathBuf, u32)> {
            x.iter().filter(|e| !y.contains(e)).cloned().collect()
        };
        return Some(format!(
            " files\n    native only {:?}\n    perl only   {:?}",
            only(&a, &b),
            only(&b, &a)
        ));
    }
    let bad = n.iter().zip(p).find(|(a, b)| a.2 != b.2)?;
    Some(format!(
        " {}{}",
        bad.0.0.display(),
        around(
            bad.0.2.as_deref().unwrap_or(b""),
            bad.1.2.as_deref().unwrap_or(b"")
        )
    ))
}

fn scenario(name: &str, steps: Vec<Step>) -> Scenario {
    Scenario {
        name: name.into(),
        steps,
        ..Scenario::default()
    }
}

/// The file with this ending among those left.
fn file<'a>(l: &'a Left, end: &str) -> &'a [u8] {
    let f = l
        .iter()
        .find(|(p, _, _)| p.to_str().unwrap().ends_with(end));
    f.and_then(|(_, _, b)| b.as_deref()).unwrap_or(b"")
}

/// A small generator of repeatable numbers.
struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }

    fn pick<'a, T: ?Sized>(&mut self, l: &[&'a T]) -> &'a T {
        l[self.next(l.len())]
    }
}

// ------------------------------------------------------------------ log: rows

#[test]
fn a_difference_is_found() {
    let w = World::new("self");
    let row = |x: &str| scenario("self", vec![w.log(&["--json", x], "")]);
    let (a, b) = (row("{\"a\":1}"), row("{\"a\":2}"));
    let (p, d) = w.compare(&a);
    assert_eq!(d, None);
    assert_eq!(file(last(&p), &format!("{SID}.jsonl")), b"{\"a\":1}\n");
    let n = w.run(Who::Native, &b);
    assert!(differs(&a, &n, &p).unwrap().contains("jsonl"));
    // an answer, a mode and a missing file too
    let bad = scenario("self", vec![w.log(&["--json", "1"], "")]);
    assert!(
        differs(&a, &w.run(Who::Native, &bad), &p)
            .unwrap()
            .contains("step 0")
    );
    let mut n = w.run(Who::Native, &a);
    n.1[0][0].1 ^= 1;
    assert!(differs(&a, &n, &p).unwrap().contains("files"));
    n.1[0].remove(0);
    assert!(differs(&a, &n, &p).unwrap().contains("files"));
    // and a byte that is no UTF-8
    let (mut x, mut y) = (p.clone(), p.clone());
    x.0[0].2 = b"a\xffb".to_vec();
    y.0[0].2 = b"a\xfeb".to_vec();
    assert!(differs(&a, &x, &y).unwrap().contains("xff"));
    // a file that the next call puts right
    let two = |x: &str| {
        let (x, y) = (w.log(&["--json", x], ""), w.log(&["--json", "{}"], ""));
        scenario("self", vec![x, y])
    };
    let (n, p) = (
        w.run(Who::Native, &two("{\"a\":2}")),
        w.run(Who::Perl, &two("{\"a\":1}")),
    );
    let fixed = |r: &Ran| (r.0.clone(), vec![r.1[0].clone(), last(&p).clone()]);
    assert!(
        differs(&two("x"), &fixed(&n), &p)
            .unwrap()
            .contains("step 0")
    );
}

#[test]
fn arguments_and_refusals_match_perl() {
    let w = World::new("args");
    let row = "{\"a\":1}";
    let argvs: Vec<Vec<&str>> = vec![
        vec![],
        vec!["--json", row, "--stdin"],
        vec!["--json", "", "--stdin"],
        vec!["--json", "", "--stdin=0"],
        vec!["--json", ""],
        vec!["--json", row, "--stdin=0"],
        vec!["--stdin=1"],
        vec!["--stdin", "--stream", "x"],
        vec!["--stream", "x"],
        vec!["--stream", "x", "--json", row],
        vec!["--stream", "", "--json", row],
        vec!["--stream", "Mod", "--json", row],
        vec!["--stream", "jobs"],
        vec!["--stream", "jobs", "--json", row],
        vec!["--stream", "jobs", "--json", row, "--stdin"],
        vec!["--stream", "jobs", "--stdin"],
        vec!["--stream", "mod", "--json", row],
        vec!["--stream", "paths", "--json", row],
        vec!["--stream", "paths", "--stdin"],
        vec!["--stream", "compactions", "--json", row],
        vec!["--bogus", "1", "--json", row],
        vec!["--json"],
        vec!["--json", "{\"a\":1}\n\n{\"b\":1}"],
        vec!["--json", "[1]"],
        vec!["--json", "1"],
        vec!["--json", "{\"a\":1"],
        vec!["--json", " {\"a\" : 1}\t"],
        vec!["--json", "{\"a\":1}\r"],
        vec!["--json", "{\"a\":\"caf\u{e9}\u{2028}\"}"],
        vec!["--disposable-root", "/nowhere/x", "--json", row],
    ];
    let mut all: Vec<Scenario> = argvs
        .iter()
        .map(|a| scenario(&format!("argv {a:?}"), vec![w.log(a, format!("{row}\n"))]))
        .collect();
    // bytes that are no UTF-8, in the row and in an argument
    let mut s = w.log(&["--json"], "");
    s.0.push(b"{\"a\":\"\xff\xe9\",\"ts\":\"2026-10-21T14:05:12Z\"}".to_vec());
    all.push(scenario("latin-1 row", vec![s]));
    for sid in ["", " ", "$X", "a/b", "unknown", "anon-1", "a.b_c-d", "x"] {
        let mut s = w.log(&["--json", row], "");
        s.0[2] = sid.into();
        all.push(scenario(&format!("sid {sid:?}"), vec![s]));
    }
    // where the rows go
    let to = |root: &str, more: &[&str]| {
        let mut s = w.log(more, format!("{row}\n"));
        s.0[4] = root.into();
        s
    };
    let git = w.at("x/repo/w");
    for (name, root) in [
        ("relative root", "x/y".to_string()),
        ("root in git", git.clone()),
        ("root in planning", w.at("x/.planning/w")),
        ("odd root", w.at("x/caf\u{e9} dir")),
    ] {
        for stream in ["mod", "paths", "jobs"] {
            let mut s = scenario(
                &format!("{name} {stream}"),
                vec![to(&root, &["--stream", stream, "--stdin"])],
            );
            s.files = vec![
                (
                    "x/repo/.git/HEAD".into(),
                    b"ref: refs/heads/main\n".to_vec(),
                ),
                ("x/repo/.git/objects".into(), b"-folder-".to_vec()),
                ("x/repo/.git/refs".into(), b"-folder-".to_vec()),
                ("x/.planning/a".into(), b"".to_vec()),
            ];
            all.push(s);
            let mut s = all.last().unwrap().clone();
            s.name += " log-dir";
            s.steps = vec![w.log(
                &["--log-dir", &root, "--stream", stream, "--stdin"],
                format!("{row}\n"),
            )];
            all.push(s);
        }
    }
    // files that cannot be written
    for (name, f, data) in [
        ("a file for the watch folder", "w/.watch".to_string(), ""),
        (
            "a file for the session folder",
            format!("w/.watch/{SID}"),
            "",
        ),
        (
            "a folder for the log",
            format!("w/.watch/{SID}.jsonl"),
            "-folder-",
        ),
        (
            "a folder for the paths",
            format!("w/.watch/{SID}/paths.jsonl"),
            "-folder-",
        ),
    ] {
        for stream in ["mod", "paths", "jobs"] {
            let mut s = scenario(
                &format!("{name} {stream}"),
                vec![w.log(&["--stream", stream, "--stdin"], format!("{row}\n"))],
            );
            s.files = vec![(f.clone(), data.as_bytes().to_vec())];
            all.push(s);
        }
    }
    let p = w.same(&all);
    let codes: Vec<i32> = p.iter().map(|r| r.0[0].0).collect();
    for code in [0, 3, 64, 70] {
        assert!(codes.contains(&code), "no exit {code}: {codes:?}");
    }
}

#[test]
fn an_argument_that_ends_with_a_newline_is_refused() {
    // PF-2 and PF-3: the native helper's own answers
    let w = World::new("strict");
    let one = |more: &[&str]| w.call(Who::Native, &w.log(more, ""), &Vec::new());
    let newline = (
        64,
        Vec::new(),
        b"usage: an argument ends with a newline\n".to_vec(),
    );
    assert_eq!(one(&["--json", "{\"a\":1}\n"]), newline);
    assert_eq!(one(&["--stream", "mod\n", "--json", "{}"]), newline);
    let word = (64, Vec::new(), b"usage: unexpected argument x\n".to_vec());
    assert_eq!(one(&["--json", "{}", "x"]), word);
    assert!(!w.dir.join("w").exists());
}

#[test]
fn batches_match_perl() {
    // a row nested past 100 levels is valid, and Perl says this of its own reader
    let w = World::new("batch")
        .warns(&["Deep recursion on subroutine \"jsonc::_value\" at lib/jsonc.pm"]);
    let std = |name: &str, stdin: Vec<u8>| scenario(name, vec![w.log(&["--stdin"], stdin)]);
    let pad = |n: usize| [b"{\"a\":\"", &vec![b'x'; n - 8][..], b"\"}"].concat();
    let mut all = vec![
        std("empty", vec![]),
        std("blank lines", b"\n \t\n\r\n\x0b\x0c\n".to_vec()),
        std("no last newline", b"{\"a\":1}\n{\"b\":2}".to_vec()),
        std("crlf", b"{\"a\":1}\r\n\r\n{\"b\":2}\r\n".to_vec()),
        std("a bad third line", b"{\"a\":1}\n\nx\n{\"b\":2}\n".to_vec()),
        std("a list", b"{\"a\":1}\n[1]\n".to_vec()),
        std("a blank of latin-1", b"\xa0\n".to_vec()),
        std("a next line sign", b"\x85\n".to_vec()),
        std("trailing text", b"{\"a\":1} x\n".to_vec()),
        std("a nul", b"{\"a\":1}\0\n".to_vec()),
        std(
            "latin-1",
            b"{\"a\":\"\xe9\"}\n{\"b\":\"\xc3\xa9\"}\n".to_vec(),
        ),
        std(
            "keys twice",
            b"{\"ev\":\"a\",\"writer\":\"x\",\"writer\":\"y\",\"ev\":\"b\"}\n".to_vec(),
        ),
        std("large then bad", [&pad(4096)[..], b"\nx\n"].concat()),
        std("bad then large", [b"x\n", &pad(4096)[..], b"\n"].concat()),
        std(
            "deep",
            ["{\"a\":", &"[".repeat(511), &"]".repeat(511), "}\n"]
                .concat()
                .into(),
        ),
        std(
            "deep enough for a warning of Perl's",
            ["{\"a\":", &"[".repeat(105), &"]".repeat(105), "}\n"]
                .concat()
                .into(),
        ),
        std(
            "too deep",
            ["{\"a\":", &"[".repeat(513), &"]".repeat(513), "}\n"]
                .concat()
                .into(),
        ),
    ];
    for n in [4094, 4095, 4096, 4097] {
        all.push(std(&format!("a row of {n}"), [&pad(n)[..], b"\n"].concat()));
        let row = String::from_utf8(pad(n)).unwrap();
        all.push(scenario(
            &format!("json of {n}"),
            vec![w.log(&["--json", &row], "")],
        ));
        // the size is the written row's: an offset of another length counts
        let ts = format!("{{\"ts\":\"2026-10-21T11:05:12Z\",{}", &row[1..n - 36]);
        all.push(std(
            &format!("restamped of {n}"),
            format!("{ts}\"}}\n").into(),
        ));
    }
    // 1 MiB of stdin is the most
    let line = [&pad(1024)[..], b"\n"].concat();
    for (name, extra) in [("under", -1), ("at", 0), ("over", 1)] {
        let mut raw = line.repeat(1023);
        raw.resize((1024 * 1024 + extra) as usize, b' ');
        all.push(std(&format!("a batch {name} the limit"), raw.clone()));
        let s = w.log(&["--stream", "jobs", "--stdin"], raw);
        let mut s = scenario(&format!("jobs {name} the limit"), vec![s]);
        s.files = vec![live(SID, "")];
        all.push(s);
    }
    // rows follow what is there, a torn line included
    let mut s = std("append", b"{\"a\":1}\n".to_vec());
    s.files = vec![(
        format!("w/.watch/{SID}.jsonl"),
        b"{\"old\":1}\n{\"torn".to_vec(),
    )];
    s.steps
        .push(w.log(&["--stream", "paths", "--stdin"], "{\"p\":1}\n"));
    s.steps.push(w.log(&["--json", "{\"b\":1}"], ""));
    all.push(s);
    w.same(&all);
}

/// Whether the two sides may write another offset for this instant. macOS's strftime, and so Perl,
/// prints a zone's offset of today for one from before the zone's last change; the bundled zone
/// database prints the instant's own (src/timefmt.rs, "macOS's `%z` for an instant before a zone
/// changed its rules"). Only a macOS build with `tzdb-host` has both, and none is shipped.
fn other_offset(tz: &str, ts: &str) -> bool {
    let changed = match tz {
        "Europe/Berlin" => "1893-04-01",
        "Asia/Kathmandu" => "1986-01-01",
        "Pacific/Apia" => "2011-12-30",
        _ => return false,
    };
    let both = cfg!(all(target_os = "macos", feature = "tzdb-host"));
    both && ts.starts_with(|c: char| c.is_ascii_digit()) && ts < changed
}

#[test]
fn stamps_match_perl() {
    let w = World::new("stamps");
    let mut stamped = Vec::new();
    for ts in [
        "2026-10-21T14:05:12.345+03:00",
        "2026-10-21T14:05:12+03:00",
        "2026-10-21T13:05:12.345+02:00",
        "2026-10-21T11:05:12Z",
        "2026-10-21T11:05:12.999Z",
        "2026-12-31T23:59:59.001-11:30",
        "2026-03-29T00:59:59.500Z",
        "2026-03-29T01:00:00.500Z",
        "2026-10-25T00:30:00Z",
        "2026-10-25T01:30:00Z",
        "2026-13-45T25:61:61Z",
        "1969-12-31T23:59:59Z",
        "1900-01-01T00:00:00Z",
        "1000-06-01T00:00:00Z",
        "0999-12-31T12:00:00Z",
        "0999-12-31T12:00:00.345Z",
        "0012-01-15T00:00:00.345Z",
        "0001-01-01T00:00:00Z",
        "0001-01-01T00:00:00.345Z",
        "0000-06-01T00:00:00Z",
        "9998-12-31T23:59:59-05:00",
        "2026-10-21T14:05:12+99:99",
        "2026-10-21T14:05:12.3Z",
        "2026-10-21T14:05:12",
        "2026-10-21 14:05:12Z",
        "2026-10-21T14:05:12+0300",
        "2026-10-21T14:05:12Z ",
        "",
        "caf\u{e9}",
    ] {
        let plain = format!("{{\"v\":1,\"ts\":\"{ts}\",\"ev\":\"x\"}}");
        let twice = format!("{{\"a\":{{\"ts\" : \"{ts}\"}},\"ts\"\t:\"{ts}\",\"ts\":\"{ts}\"}}");
        stamped.push((ts, [plain, twice]));
    }
    let z = "2026-10-21T11:05:12Z";
    let rows = [
        format!("{{\"ts\":\"{z}\",\"b\":\"caf\u{e9}\"}}"),
        "{\"ts\":\"2026-10-21T11:05:12\\u005a\"}".to_string(),
        format!("{{\"a\":\"\\\"ts\\\":\\\"{z}\\\"\",\"ts\":\"{z}\"}}"),
        format!("{{\"ts\":\"x\",\"ts\":\"{z}\"}}"),
        format!("{{\"ts\":\"{z}\",\"ts\":\"x\"}}"),
        format!("{{\"ts\":[\"{z}\"]}}"),
        "{\"ts\":1792580712}".to_string(),
        "{\"ts\":null}".to_string(),
        format!("{{\"\\u0074s\":\"{z}\"}}"),
    ];
    let mut all = Vec::new();
    for tz in [
        "Europe/Berlin",
        "UTC",
        "America/St_Johns",
        "Asia/Kathmandu",
        "Pacific/Apia",
        "XYZ3:30",
        "No/Such",
        "",
        "-unset-",
    ] {
        let same = stamped.iter().filter(|(ts, _)| !other_offset(tz, ts));
        let mut lines: Vec<&str> = same.flat_map(|(_, l)| l).map(String::as_str).collect();
        lines.extend(rows.iter().map(String::as_str));
        let stdin = lines.join("\n") + "\n";
        let mut s = scenario(&format!("TZ {tz}"), vec![w.log(&["--stdin"], stdin)]);
        s.env = vec![("TZ", tz.into())];
        all.push(s);
    }
    // the size is the written row's: a C library that prints year 1 as `1` leaves room
    for n in 4088..=4096 {
        let ts = "{\"ts\":\"0001-01-01T00:00:00Z\",\"a\":\"";
        let row = format!("{ts}{}\"}}\n", "x".repeat(n - ts.len() - 2));
        let mut s = scenario(&format!("year 1 in {n}"), vec![w.log(&["--stdin"], row)]);
        s.env = vec![("TZ", "UTC".into())];
        all.push(s);
    }
    let p = w.same(&all);
    let berlin = String::from_utf8_lossy(file(last(&p[0]), &format!("{SID}.jsonl"))).into_owned();
    assert!(berlin.contains("\"ts\":\"2026-10-21T13:05:12.345+02:00\""));
}

// ------------------------------------------------------------------ log: the cache state

/// Rows of keep-warm and compaction in every order, over states that are whole, damaged or
/// another session's.
#[test]
fn the_cache_state_matches_perl() {
    let w = World::new("cache")
        .warns(&["Argument \"x1\" isn't numeric in subtraction (-) at lib/cachestate.pm"]);
    let b = w.brand();
    let state = |body: &str| {
        format!("{{\"schema\":\"{b}-cache-state/v1\",\"sid\":\"{SID}\"{body}}}\n").into_bytes()
    };
    let t = NOW_S;
    let gap = |more: &str| {
        let g = t - 3000;
        state(&format!(
            ",\"keep_warm\":{{\"started_at\":{t},\"gap_start\":{g},\"hours\":4,\"n\":1,\"warm_at\":{g},\"last_at\":{t}{more}}}"
        ))
    };
    let states: Vec<Option<Vec<u8>>> = vec![
        None,
        Some(b"".to_vec()),
        Some(b"{\"schema\":".to_vec()),
        Some(b"[]".to_vec()),
        Some(state("")),
        Some(state(&format!(
            ",\"ended_at\":{t},\"transcript\":\"/caf\u{e9}\""
        ))),
        Some(state(&format!(
            ",\"ended_at\":\"{}\",\"compacted_at\":\"{t}.250\"",
            t + 900
        ))),
        Some(state(
            ",\"ended_at\":\"x\",\"compacted_at\":[1],\"keep_warm\":[1]",
        )),
        Some(state(
            ",\"keep_warm\":{},\"other\":{\"b\":[1.50,true,null],\"a\":\"\\u0001\"}",
        )),
        Some(gap("")),
        Some(gap(
            ",\"warm_ping\":[1,2],\"miss_ping\":[3,4],\"next_at\":5,\"sent_at\":6",
        )),
        Some(gap(",\"warm_ping\":1,\"n\":\"0\",\"stop\":{\"why\":\"x\"}")),
        Some(
            String::from_utf8(gap(""))
                .unwrap()
                .replace(&format!(":{},", t - 3000), &format!(":\"{}\",", t - 3000))
                .into(),
        ),
        Some(
            String::from_utf8(gap(""))
                .unwrap()
                .replace(
                    &format!("\"gap_start\":{}", t - 3000),
                    "\"gap_start\":\"x1\"",
                )
                .into(),
        ),
        Some(
            String::from_utf8(state(""))
                .unwrap()
                .replace(SID, "another-session")
                .into(),
        ),
        Some(
            String::from_utf8(state(""))
                .unwrap()
                .replace("/v1", "/v2")
                .into(),
        ),
        Some([&state("")[..], &vec![b' '; 65536][..]].concat()),
    ];
    let mut r = Rng(7);
    let row = |r: &mut Rng| -> String {
        let ev = r.pick(&[
            "keep_warm_start",
            "keep_warm_start",
            "keep_warm_send",
            "keep_warm_send",
            "keep_warm_ping",
            "keep_warm_ping",
            "keep_warm_ping",
            "keep_warm_wait",
            "keep_warm_wait",
            "keep_warm_stop",
            "keep_warm_stop",
            "keep_warm_stop",
            "compacted",
            "keep_warm_other",
        ]);
        let at = t - 3000 + r.next(7000) as i64;
        let (h, m, s) = (at % 86400 / 3600, at % 3600 / 60, at % 60);
        let ts = r.pick(&["", "", "", ".000", ".345", ".999", ".5"]);
        let ts = format!("2026-10-21T{h:02}:{m:02}:{s:02}{ts}Z");
        let ts = if r.next(30) == 0 { "x".into() } else { ts };
        let near = (at - (t - 3000)).to_string();
        let gap = match r.next(12) {
            0 => r
                .pick(&[
                    "null",
                    "-5",
                    "true",
                    "[]",
                    "\"x\"",
                    "1e2",
                    "1e20",
                    "\"12.25\"",
                    "0.5",
                ])
                .to_string(),
            1 => format!("\"{near}\""),
            2 => format!("{near}.4"),
            3 => (r.next(3000)).to_string(),
            4 => (at - (t - 3000) + 3).to_string(),
            _ => near,
        };
        let mut f = vec![format!("\"ts\":\"{ts}\",\"ev\":\"{ev}\",\"gap_s\":{gap}")];
        let mut some = |r: &mut Rng, k: &str, l: &[&str]| {
            if r.next(3) > 0 {
                f.push(format!("\"{k}\":{}", r.pick(l)));
            }
        };
        let odd: &[&str] = &[
            "1", "2", "0", "2.5", "\"3\"", "null", "\"x\"", "true", "[1]", "-1",
        ];
        some(r, "n", odd);
        some(r, "pings", odd);
        some(r, "hours", odd);
        some(
            r,
            "ping_s",
            &["60", "0.5", "1", "90.7", "\"45\"", "null", "{}"],
        );
        some(r, "ms", &["1200", "0", "\"350.5\"", "null", "[]"]);
        some(r, "next_s", &["600", "0", "-1", "0.25", "\"7\"", "null"]);
        some(
            r,
            "result",
            &[
                "\"warm\"",
                "\"warm\"",
                "\"warm\"",
                "\"fork-miss\"",
                "\"api-error\"",
                "\"A\"",
                "5",
                "[]",
            ],
        );
        some(
            r,
            "why",
            &[
                "\"no-idle-path\"",
                "\"no-idle-path\"",
                "\"cutoff\"",
                "\"a b\"",
                "7",
                "null",
                "{}",
            ],
        );
        some(r, "refused", &["true", "false", "1", "null"]);
        if r.next(6) == 0 {
            let actor = r.pick(&["\"main\"", "\"subagent\"", "null", "1", "[]"]);
            f.push(format!("\"actor\":{actor}"));
        }
        if r.next(6) == 0 {
            f.push(format!(
                "\"skip\":{}",
                r.pick(&["null", "\"hook\"", "false"])
            ));
        }
        format!("{{{}}}", f.join(","))
    };
    let path = format!("home/.local/state/{b}/cache/{SID}.v1.json");
    let mut all = Vec::new();
    for i in 0..68 {
        let steps = (0..3)
            .map(|k| {
                let rows: Vec<String> = (0..=[0, 2, 4][k]).map(|_| row(&mut r)).collect();
                w.log(&["--stdin"], rows.join("\n"))
            })
            .collect();
        let mut s = scenario(&format!("state {i}"), steps);
        if let Some(st) = &states[i % states.len()] {
            s.files = vec![(path.clone(), st.clone())];
        }
        all.push(s);
    }
    let p = w.same(&all);
    let made = p.iter().filter(|r| !file(last(r), "v1.json").is_empty());
    assert!(made.count() > 60);
}

/// Texts that Perl reads as numbers: ASCII blanks and digits count, other ones end the number.
#[test]
fn odd_numbers_in_the_cache_state_match_perl() {
    let w = World::new("numbers").warns(&["Argument \"\\x{2003}1792577712\" isn't numeric in subtraction (-) at lib/cachestate.pm", "Argument \"\\x{2003}1792577712\" isn't numeric in numeric eq (==) at lib/cachestate.pm", "Argument \"\\x{a0}1792577712\\x{2003}\" isn't numeric in subtraction (-) at lib/cachestate.pm", "Argument \"\\x{a0}1792577712\\x{2003}\" isn't numeric in numeric eq (==) at lib/cachestate.pm", "Argument \"1792577712\\x{661}\" isn't numeric in subtraction (-) at lib/cachestate.pm", "Argument \"1792577712\\x{661}\" isn't numeric in numeric eq (==) at lib/cachestate.pm", "Argument \"+1792577712.9x\" isn't numeric in subtraction (-) at lib/cachestate.pm", "Argument \"+1792577712.9x\" isn't numeric in numeric eq (==) at lib/cachestate.pm", "Argument \"\\x{661}\" isn't numeric in subtraction (-) at lib/cachestate.pm", "Argument \"\\x{661}\" isn't numeric in numeric eq (==) at lib/cachestate.pm", "Argument \"nanx\" isn't numeric in subtraction (-) at lib/cachestate.pm", "Argument \"nanx\" isn't numeric in numeric eq (==) at lib/cachestate.pm", "Argument \"0\\x{661}\" isn't numeric in addition (+) at lib/util.pm", "Argument \"1\\x{661}\" isn't numeric in addition (+) at lib/util.pm", "Argument \"2\\x{660}\\x{662}\\x{666}\" isn't numeric in subtraction (-) at lib/util.pm", "Argument \".\\x{661}\" isn't numeric in addition (+) at lib/util.pm", "Argument \".5\\x{661}\" isn't numeric in addition (+) at lib/util.pm", "Argument \"0\\x{663}\" isn't numeric in multiplication (*) at lib/util.pm", "Argument \"\\x{660}3\" isn't numeric in multiplication (*) at lib/util.pm", "Argument \"\\x{663}0\" isn't numeric in multiplication (*) at lib/util.pm", "Argument \"0\\x{ff11}\" isn't numeric in addition (+) at lib/util.pm", "Argument \"0\\x{661}\" isn't numeric in subroutine entry at lib/util.pm"]);
    let (b, g) = (w.brand(), NOW_S - 3000);
    let path = format!("home/.local/state/{b}/cache/{SID}.v1.json");
    let row = |ev: &str, more: &str| {
        format!("{{\"ts\":\"2026-10-21T11:05:12Z\",\"ev\":\"{ev}\",\"gap_s\":3000{more}}}")
    };
    let state = |kw: &str| {
        let head = format!("\"schema\":\"{b}-cache-state/v1\",\"sid\":\"{SID}\"");
        format!("{{{head},\"keep_warm\":{{{kw}}}}}\n").into_bytes()
    };
    let nines = "9".repeat(400);
    let mut all = Vec::new();
    for v in [
        format!("\\u2003{g}"),
        format!("\u{a0}{g}\u{2003}"),
        format!(" \\t\\n\\u000b\\f\\r{g}"),
        format!("{g}\u{661}"),
        format!("+{g}.9x"),
        "\\u0661".into(),
        "nanx".into(),
        "qNaN".into(),
        "1.#IND".into(),
        "-Infinity".into(),
        nines.clone(),
    ] {
        let mut s = scenario(
            &format!("gap_start {v}"),
            vec![w.log(&["--stdin"], row("keep_warm_send", ""))],
        );
        s.files = vec![(path.clone(), state(&format!("\"gap_start\":\"{v}\"")))];
        all.push(s);
        // a gap refused before any ping: its count is 0
        let why = row("keep_warm_stop", ",\"why\":\"no-idle-path\"");
        let mut s = scenario(&format!("n {v}"), vec![w.log(&["--stdin"], why)]);
        let kw = format!("\"gap_start\":{g},\"warm_ping\":[1,2],\"n\":\"{v}\"");
        s.files = vec![(path.clone(), state(&kw))];
        all.push(s);
    }
    for gap in [&nines, "-1", "1e2"] {
        let r = row("keep_warm_start", ",\"ping_s\":\"10000000000000000.0\"")
            .replace("3000", &format!("\"{gap}\""));
        all.push(scenario(
            &format!("gap_s {gap}"),
            vec![w.log(&["--stdin"], r)],
        ));
    }
    // a row's own time, its digits of any script; a text of bytes has ASCII ones alone
    let ts = |ts: &str| row("compacted", "").replace("2026-10-21T11:05:12Z", ts);
    for v in [
        "2026-01-01T00:00:0\\u0661Z",
        "2026-01-01T00:00:1\u{661}Z",
        "2\u{660}\u{662}\u{666}-01-01T00:00:00Z",
        "2026-01-01T00:00:00.\u{661}Z",
        "2026-01-01T00:00:00.5\u{661}Z",
        "2026-01-01T00:00:00+0\u{663}:30",
        "2026-01-01T00:00:00-\u{660}3\u{663}0",
        "2026-01-01T00:00:0\u{ff11}Z\\n",
        "2026-01-01T00:00:0\u{661}",
        "2026-01-01T00:00:0\u{b2}Z",
        "2026-01-01T00:00:0\u{2160}Z",
        "2026-01-01T00:00:0\u{2003}Z",
    ] {
        all.push(scenario(
            &format!("ts {v}"),
            vec![w.log(&["--stdin"], ts(v))],
        ));
    }
    let mut bytes = ts("2026-01-01T00:00:0\u{661}Z").into_bytes();
    bytes.splice(1..1, *b"\"x\":\"\xff\",");
    all.push(scenario("ts in bytes", vec![w.log(&["--stdin"], bytes)]));
    w.same(&all);
}

#[test]
fn where_the_cache_state_goes_matches_perl() {
    let w = World::new("place");
    let at = |s: u8| {
        format!("{{\"ts\":\"2026-10-21T11:05:{s:02}Z\",\"ev\":\"compacted\",\"actor\":\"main\"}}")
    };
    let refused = w.at("x/.planning/w");
    let one = |name: &str, env: Env, files: &[(&str, &str)], links: &[(&str, &str)]| {
        let mut s = scenario(
            name,
            vec![
                w.log(&["--stdin"], at(12)),
                // the other stream does not reach it
                w.log(&["--stream", "paths", "--stdin"], at(13)),
                // nor does a refused log folder stop it (refused in the last scenario alone: else
                // the rows go to the default root)
                w.log(
                    &["--log-dir", &refused, "--root", &refused, "--stdin"],
                    at(14),
                ),
            ],
        );
        s.env = env;
        s.files = files
            .iter()
            .chain(&[("x/.planning/w/a", "")])
            .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
            .collect();
        s.links = links
            .iter()
            .map(|(p, d)| (p.to_string(), d.to_string()))
            .collect();
        s
    };
    let xdg = |v: String| vec![("XDG_STATE_HOME", OsString::from(v))];
    let b = w.brand();
    let own = format!("home/.local/state/{b}");
    let cache = format!("{own}/cache");
    let state = format!("{own}/cache/{SID}.v1.json");
    let handoffs = format!("{own}/handoffs");
    let all = [
        one("home", vec![], &[], &[]),
        one("xdg", xdg(w.at("x/st/../state/")), &[], &[]),
        one("xdg relative", xdg("x/state".into()), &[], &[]),
        one("xdg empty", xdg(String::new()), &[], &[]),
        one("home relative", vec![("HOME", "home".into())], &[], &[]),
        one("home in git", vec![], &[("home/.git", "gitdir: x")], &[]),
        one("home in planning", vec![], &[("home/.planning/a", "")], &[]),
        one("under planning", xdg(w.at("x/.Planning/s")), &[], &[]),
        one(
            "linked into git",
            vec![],
            &[("x/r/.git", ""), ("x/r/a/b", "")],
            &[(&own, "x/r/a")],
        ),
        one("linked", vec![], &[("x/r/a/b", "")], &[(&own, "x/r/a")]),
        one("a dangling .git", vec![], &[], &[("home/.git", "x/none")]),
        one("a file for the folder", vec![], &[(&cache, "")], &[]),
        one(
            "a folder for the file",
            vec![],
            &[(&state, "-folder-")],
            &[],
        ),
        one(
            "a link for the file",
            vec![],
            &[("x/real", "")],
            &[(&state, "x/real")],
        ),
        one(
            "a refused log folder",
            vec![],
            &[],
            &[(&handoffs, "x/.planning/w")],
        ),
    ];
    let p = w.same(&all);
    // NOW_S is 11:05:12Z
    for (step, s) in [(0, 0), (1, 0), (2, 2)] {
        let state =
            String::from_utf8_lossy(file(&p.last().unwrap().1[step], "v1.json")).into_owned();
        let want = format!("\"compacted_at\":{},", NOW_S + s);
        assert!(state.contains(&want), "step {step}: {state}");
    }
    assert!(!file(last(&p[0]), "v1.json").is_empty());
    let said = &p.last().unwrap().0[2];
    assert!(
        said.0 == 3 && said.1 == b"REFUSED: root-in-planning\n",
        "{said:?}"
    );
    assert!(file(last(&p[5]), "v1.json").is_empty());
}

/// A name outside ASCII joined to a state folder outside ASCII: Perl writes the folder's bytes as
/// characters, so its name is encoded twice.
#[test]
fn a_state_folder_and_name_outside_ascii_match_perl() {
    let w = World::new("names");
    let manifest = w.stage().join(".claude-plugin/plugin.json");
    let row = "{\"ts\":\"2026-10-21T11:05:12Z\",\"ev\":\"compacted\"}";
    let note = format!(
        "{{\"at\":{NOW_S},\"windows\":[{{\"kind\":\"seven_day\",\"pct\":7,\"resets_at\":null}}]}}"
    );
    let mut seen = Vec::new();
    for name in ["\u{3a3}x", "caf\\u00e9", "plain"] {
        put(
            &manifest,
            format!("{{\"name\":\"{name}\",\"version\":\"1.0.0\"}}").as_bytes(),
        );
        for (k, dir) in [
            ("XDG_STATE_HOME", "x/caf\u{e9}"),
            ("XDG_STATE_HOME", "x/st"),
            ("HOME", "home/caf\u{e9}"),
        ] {
            let steps = vec![
                w.log(&["--stdin"], row),
                usage(&["--sid", SID, "--stdin"], &note),
                usage(&[], ""),
            ];
            let mut s = scenario(&format!("{name} in {dir}"), steps);
            s.env = vec![(k, w.at(dir).into())];
            let p = w.same(std::slice::from_ref(&s));
            let f = last(&p[0])
                .iter()
                .find(|(f, ..)| f.ends_with("usage.v1.json"));
            seen.extend(f.map(|(f, ..)| f.display().to_string()));
        }
    }
    let twice = |f: &String| f.contains("caf\u{c3}\u{a9}/");
    assert_eq!(seen.iter().filter(|f| twice(f)).count(), 2, "{seen:?}");
}

// ------------------------------------------------------------------ log: jobs

/// Calls that are refused, or need no stdin, end while it is open and gives nothing.
#[test]
fn a_refused_call_does_not_wait_for_its_stdin() {
    let w = World::new("unread");
    let job = "{\"task_id\":\"b1\",\"command\":\"ls\"}\n";
    let jobs = w.log(&["--stream", "jobs", "--stdin"], job);
    let refused = w.at("x/.planning/w");
    let words = [
        "--log-dir",
        &refused,
        "--root",
        &refused,
        "--stream",
        "jobs",
        "--stdin",
    ];
    let mut in_planning = scenario("jobs, a refused log folder", vec![w.log(&words, job)]);
    in_planning.files = vec![("x/.planning/w/a".into(), Vec::new())];
    let handoffs = format!("home/.local/state/{}/handoffs", w.brand());
    in_planning.links = vec![(handoffs, "x/.planning/w".into())];
    let mut perls = scenario("Perl's, and no Perl", vec![w.log(&["--stdin"], "{}\n")]);
    perls.files = vec![options(&w, "\"secret_extra_rules\":\"HARD:a\\\\Kb\"")];
    let one = |name: &str, step: Step| scenario(name, vec![step]);
    let all = [
        one("jobs, no live record", jobs.clone()),
        in_planning,
        one("two sources", w.log(&["--json", "{}", "--stdin"], "")),
        one(
            "an unknown stream",
            w.log(&["--stream", "x", "--stdin"], ""),
        ),
        one("--json", w.log(&["--json", "{}"], "")),
        one("usage", usage(&["--sid", SID], "")),
        one("usage, a wrong word", usage(&["--stdin", "x"], "")),
        perls,
    ];
    let codes = all.iter().map(|s| {
        let ask = |who| {
            w.start(s);
            let (ended, a) = w.unread(who, &s.steps[0], &s.env, 60);
            assert!(ended, "{who:?} waits: {}", s.name);
            (a, w.files())
        };
        let n = ask(Who::Native);
        if s.name.starts_with("jobs, a refused") {
            assert_eq!(n.0.1, b"REFUSED: root-in-planning\n");
        }
        if s.name.starts_with("Perl's") {
            assert_eq!(n.0.1, b"REFUSED: helper-runtime\n");
        } else {
            let p = ask(Who::Perl);
            assert_eq!(n.0, p.0, "{}", s.name);
            assert_eq!(files_differ(&n.1, &p.1), None, "{}", s.name);
        }
        // nor does it take bytes that are there
        let full = (s.steps[0].0.clone(), job.as_bytes().to_vec());
        let taken = |who| {
            w.start(s);
            w.taken(who, &full, &s.env)
        };
        assert_eq!(taken(Who::Native), 0, "{}", s.name);
        assert!(s.name.starts_with("Perl's") || taken(Who::Perl) == 0);
        n.0.0
    });
    assert_eq!(codes.collect::<Vec<_>>(), [3, 3, 64, 64, 0, 0, 0, 3]);
    // the wait tells: an accepted caller's call does not end before its stdin comes
    let mut s = one("accepted", jobs);
    s.files = vec![live(SID, "")];
    for who in [Who::Perl, Who::Native] {
        w.start(&s);
        let (ended, a) = w.unread(who, &s.steps[0], &s.env, 2);
        assert_eq!((ended, a.0), (false, 0), "{who:?} {a:?}");
        assert!(!file(&w.files(), "jobs.jsonl").is_empty());
        w.start(&s);
        assert!(w.taken(who, &s.steps[0], &s.env) > 0, "{who:?}");
    }
}

/// The live record of this session for the test's own process.
fn live(sid: &str, more: &str) -> (String, Vec<u8>) {
    let pid = std::process::id();
    (
        format!("w/.sessions/by-pid/{pid}-1.live-{}.json", &sid[..8]),
        format!("{{\"pid\":{pid},\"pid_lstart\":\"{STARTED}\",\"session_id\":\"{sid}\"{more}}}\n")
            .into_bytes(),
    )
}

#[test]
fn the_jobs_caller_check_matches_perl() {
    let w = World::new("caller").warns(&[
        "Argument \" PIDx\" isn't numeric in addition (+) at lib/jobrec.pm",
        "Argument \"\\x{2003}PID\" isn't numeric in addition (+) at lib/jobrec.pm",
        "Argument \"\\x{a0}PID\" isn't numeric in addition (+) at lib/jobrec.pm",
        "Use of uninitialized value in addition (+) at lib/jobrec.pm",
    ]);
    let job = "{\"task_id\":\"b1\",\"command\":\"ls\"}\n";
    let pid = std::process::id();
    let (name, good) = live(SID, ",\"cwd\":\"/w\"");
    let good = String::from_utf8(good).unwrap();
    let ended = name.replace(".live-", ".ended-");
    let other = |a: &str, b: &str| good.replace(a, b);
    let pids = format!("\"pid\":{pid}");
    let cases: Vec<(&str, Vec<(String, String)>)> = vec![
        ("none", vec![]),
        ("good", vec![(name.clone(), good.clone())]),
        (
            "ended",
            vec![(name.clone(), good.clone()), (ended.clone(), "{}".into())],
        ),
        (
            "ended, another",
            vec![
                (name.clone(), good.clone()),
                (ended.replace("0b5e", "0b5f"), "{}".into()),
            ],
        ),
        (
            "session",
            vec![(name.clone(), other(SID, "0b5e7a10-other"))],
        ),
        ("start", vec![(name.clone(), other("14:05:12", "14:05:13"))]),
        ("no start", vec![(name.clone(), other("pid_lstart", "x"))]),
        (
            "pid as text",
            vec![(name.clone(), other(&pids, &format!("\"pid\":\" {pid}x\"")))],
        ),
        (
            "pid after ASCII blanks",
            vec![(
                name.clone(),
                other(&pids, &format!("\"pid\":\"\\t\\n\\u000b\\f\\r +{pid}.0\"")),
            )],
        ),
        (
            "pid after an em space",
            vec![(
                name.clone(),
                other(&pids, &format!("\"pid\":\"\\u2003{pid}\"")),
            )],
        ),
        (
            "pid after a no-break space",
            vec![(
                name.clone(),
                other(&pids, &format!("\"pid\":\"\u{a0}{pid}\"")),
            )],
        ),
        ("pid", vec![(name.clone(), other(&pids, "\"pid\":1"))]),
        ("no pid", vec![(name.clone(), other("\"pid\"", "\"x\""))]),
        ("damaged", vec![(name.clone(), "{\"pid\":".into())]),
        ("a list", vec![(name.clone(), "[]".into())]),
        (
            "a relative cwd",
            vec![(name.clone(), other("\"/w\"", "\"w\""))],
        ),
        (
            "another name",
            vec![(name.replace(".json", ".jsonx"), good.clone())],
        ),
        (
            "two, the later damaged",
            vec![
                (name.clone(), good.clone()),
                (name.replace("-1.", "-2."), "x".into()),
            ],
        ),
        (
            "two, the later first",
            vec![
                (name.clone(), good.clone()),
                (name.replace("-1.", "-2."), other("/w", "/v")),
            ],
        ),
    ];
    let mut all: Vec<Scenario> = cases
        .into_iter()
        .map(|(n, files)| {
            let stdin = "{\"task_id\":\"b1\",\"command\":\"ls\",\"cwd\":\"/z\"}\nx\n";
            let steps = vec![
                w.log(&["--stream", "jobs", "--stdin"], job),
                // a refusal comes before the batch is checked
                w.log(&["--stream", "jobs", "--stdin"], stdin),
            ];
            let mut s = scenario(&format!("caller {n}"), steps);
            s.files = files
                .into_iter()
                .map(|(p, d)| (p, d.into_bytes()))
                .collect();
            s
        })
        .collect();
    // another process than the parent is the recorded one: init runs, this one is not its child
    let mut s = all[1].clone();
    s.name = "caller parent".into();
    s.env = vec![("STORE_TEST_CLAUDE_PID", format!("1:{STARTED}").into())];
    s.files = vec![(
        name.replace(&format!("/{pid}-"), "/1-"),
        other(&pids, "\"pid\":1").into_bytes(),
    )];
    all.push(s);
    // no seam for the process: its start time is read
    let start = Command::new("perl")
        .arg("-I")
        .arg(repo().join("plugin/helper/lib"))
        .args(["-e", "require \"$_.pm\" for qw(util jsonc rc identity); print identity::start_time($ARGV[0])"])
        .arg(pid.to_string())
        .env("TZ", "Europe/Berlin")
        .output()
        .unwrap();
    let start = String::from_utf8(start.stdout).unwrap();
    assert!(start.contains(':'), "{start}");
    for (n, start) in [("read", start.as_str()), ("read, another", STARTED)] {
        let mut s = all[1].clone();
        s.name = format!("caller {n}");
        s.env = vec![
            ("STORE_TEST_CLAUDE_PID", "-unset-".into()),
            ("CLAUDE_PID", pid.to_string().into()),
        ];
        s.files = vec![(name.clone(), good.replace(STARTED, start).into_bytes())];
        all.push(s);
    }
    let p = w.same(&all);
    let code = |n: &str| p[all.iter().position(|s| s.name == n).unwrap()].0[0].0;
    for (n, want) in [
        ("caller none", 3),
        ("caller good", 0),
        ("caller ended", 3),
        ("caller pid after ASCII blanks", 0),
        ("caller pid after an em space", 3),
        ("caller pid after a no-break space", 3),
        ("caller parent", 3),
        ("caller read", 0),
        ("caller read, another", 3),
    ] {
        assert_eq!(code(n), want, "{n}");
    }
}

#[test]
fn job_rows_match_perl() {
    let w = World::new("jobs")
        .warns(&["Argument \"0\\x{661}\" isn't numeric in addition (+) at lib/util.pm"]);
    let uid = std::fs::metadata(&w.dir).unwrap().uid();
    let base = if cfg!(target_os = "macos") {
        "/private/tmp"
    } else {
        "/tmp"
    };
    let out =
        |slug: &str, task: &str| format!("{base}/claude-{uid}/{slug}/{SID}/tasks/{task}.output");
    let real = w.at("x/tasks/b1.output");
    let long = "/d".repeat(700);
    // every line is a job of its own: the fields after its task and command
    let good: Vec<String> = [
        String::new(),
        ",\"kind\":\"job\"".into(),
        ",\"kind\":\"job\\n\"".into(),
        ",\"kind\":null".into(),
        ",\"cwd\":\"/w\"".into(),
        ",\"cwd\":\"w\"".into(),
        ",\"cwd\":\"/caf\u{e9}/\u{4e2d}/a b\"".into(),
        ",\"cwd\":[1]".into(),
        ",\"launched_at\":\"2026-10-21T14:05:00+03:00\"".into(),
        ",\"launched_at\":\"2026-10-21 14:05:00\"".into(),
        ",\"launched_at\":\"2026-10-21T14:05:00Z\\n\"".into(),
        ",\"launched_at\":\"yesterday\"".into(),
        ",\"launched_at\":\"2026-10-21T14:05:0\u{661}Z\"".into(),
        ",\"launched_at\":\"2026-10-21T14:05:0\u{b2}Z\"".into(),
        ",\"launched_at\":17".into(),
        format!(",\"launched_at\":\"2026-10-21T14:05:00.{}Z\"", "1".repeat(43)),
        format!(",\"launched_at\":\"2026-10-21T14:05:00.{}Z\"", "1".repeat(44)),
        ",\"is_read_only\":true,\"sandbox_disabled\":true,\"backgrounded\":\"flag\"".into(),
        ",\"is_read_only\":1,\"sandbox_disabled\":\"true\",\"backgrounded\":\"user\"".into(),
        ",\"is_read_only\":\"1\\n\",\"sandbox_disabled\":\"yes\",\"backgrounded\":\"timeout\"".into(),
        ",\"is_read_only\":false,\"sandbox_disabled\":[1],\"backgrounded\":[\"flag\"]".into(),
        ",\"is_read_only\":1.0,\"sandbox_disabled\":0,\"backgrounded\":\"\"".into(),
        ",\"result_text\":\"\"".into(),
        ",\"result_text\":7".into(),
        ",\"result_text\":\"Command running in background with ID: b1.\"".into(),
        format!(",\"cwd\":\"/w\",\"result_text\":\"Output is being written to: {}\"", out("-w", "b1")),
        format!(",\"cwd\":\"/w\",\"result_text\":\"Output is being written to: {}.\"", out("-w", "b1")),
        format!(",\"cwd\":\"/w/sub\",\"result_text\":\"to: {}\"", out("-start-caf-", "b1")),
        format!(",\"cwd\":\"/start/caf\u{e9}\",\"result_text\":\"{}\"", out("-start-caf-", "b1")),
        format!(",\"cwd\":\"/w\",\"result_text\":\"{} and {}\"", out("-w", "b0"), out("-w", "b1")),
        format!(",\"cwd\":\"/w\",\"result_text\":\"{}x {}\"", out("-w", "b1"), out("-w", "b9")),
        ",\"result_text\":\"/a/tasks/b.output.output-x /a\u{e9}/tasks/c.output\u{e9} /z/tasks/d.output_\"".into(),
        ",\"result_text\":\"output written to /var/x;y\"".into(),
        ",\"result_text\":\"output written to:\\n /var/caf\u{e9}\u{a0}z\"".into(),
        ",\"result_text\":\"Output written to: /var/x\"".into(),
        ",\"result_text\":\"the output is being written to: var/x\"".into(),
        format!(",\"result_text\":\"{} /a/tasks/b1.output\"", "\u{e9}".repeat(3980)),
        format!(",\"result_text\":\"{} /a/tasks/b1.output\"", "\u{e9}".repeat(3985)),
        format!(",\"result_text\":\"see {real}\""),
        ",\"background_output_path\":\"/var/o\"".into(),
        ",\"background_output_path\":\"/var/o\\n\"".into(),
        ",\"background_output_path\":\"/\"".into(),
        ",\"background_output_path\":\"/\\n\"".into(),
        ",\"background_output_path\":\"/a\\nb\"".into(),
        ",\"background_output_path\":\"o\"".into(),
        ",\"background_output_path\":{}".into(),
        format!(",\"background_output_path\":\"/{}\"", "\u{e9}".repeat(1024)),
        format!(",\"background_output_path\":\"/{}\"", "\u{e9}".repeat(1025)),
        format!(",\"cwd\":\"{long}\""),
        format!(",\"cwd\":\"{long}\",\"result_text\":\"{long}/tasks/b1.output\""),
        format!(",\"cwd\":\"{long}{long}{long}\""),
        ",\"extra\":{\"a\":1},\"epoch\":9,\"command_sha256\":\"x\"".into(),
    ]
    .iter()
    .map(|f| format!("{{\"task_id\":\"b1\",\"command\":\"ls\"{f}}}"))
    .collect();
    let mut lines = good;
    // the task and the command
    let text = |c: &str, n: usize| format!("\"{}\"", c.repeat(n));
    let (c5, c6, c7, t8) = (
        text("c", 3300),
        text("c", 4200),
        text("\u{e9}", 1700),
        text("t", 128),
    );
    for (task, cmd) in [
        ("\"a.b_c:d-e\"", "\"x\""),
        ("7", "5"),
        ("1.50", "1.50"),
        ("-3", "\"0\""),
        ("\"b2\"", "\" \""),
        (
            "\"b3\"",
            "\"caf\u{e9} \u{1f600} \\u0001 \\\" \\\\ \\n\\u2028\"",
        ),
        ("\"b4\"", "\"\\u00e9\""),
        ("\"b5\"", c5.as_str()),
        ("\"b6\"", c6.as_str()),
        ("\"b7\"", c7.as_str()),
        (t8.as_str(), "\"x\""),
    ] {
        lines.push(format!(
            "{{\"task_id\":{task},\"command\":{cmd},\"cwd\":\"/w\"}}"
        ));
        lines.push(format!(
            "{{\"task_id\":{task},\"kind\":\"stop\",\"command\":{cmd}}}"
        ));
    }
    let record = live(SID, ",\"cwd\":\"/start/caf\u{e9}\"");
    let jobs = |stdin: &[u8]| w.log(&["--stream", "jobs", "--stdin"], stdin);
    let one = |name: &str, stdin: &[u8]| {
        let mut s = scenario(
            name,
            vec![jobs(stdin), jobs(b"{\"task_id\":\"z\",\"command\":\"z\"}")],
        );
        s.files = vec![record.clone(), ("x/tasks/b1.output".into(), b"x".to_vec())];
        s
    };
    let mut all = vec![
        one("good", (lines.join("\n\n") + "\n").as_bytes()),
        one("latin-1", b"{\"task_id\":\"b1\",\"command\":\"\xe9\",\"cwd\":\"/\xe9\xe9\",\"result_text\":\"/\xe9/tasks/b1.output\"}\n"),
        one("empty", b""),
        one("crlf", b"\r\n{\"task_id\":\"b1\",\"command\":\"ls\"}\r\n"),
    ];
    for bad in [
        "x",
        "[]",
        "{}",
        "{\"kind\":\"jobs\"}",
        "{\"kind\":\"\"}",
        "{\"kind\":[1]}",
        "{\"kind\":\"stop\"}",
        "{\"kind\":\"stop\\n\",\"task_id\":\"b1\"}",
        "{\"task_id\":\"\"}",
        "{\"task_id\":\"b 4\"}",
        "{\"task_id\":\"b1\\n\",\"command\":\"x\"}",
        "{\"task_id\":\"\u{e9}\",\"command\":\"x\"}",
        "{\"task_id\":[1],\"command\":\"x\"}",
        "{\"task_id\":true,\"command\":\"x\"}",
        "{\"task_id\":\"b1\"}",
        "{\"task_id\":\"b1\",\"command\":\"\"}",
        "{\"task_id\":\"b1\",\"command\":null}",
        "{\"task_id\":\"b1\",\"command\":[\"x\"]}",
    ] {
        // the good line before it is not written either
        let stdin = format!("\n{}\n{bad}\n", lines[0]);
        all.push(one(&format!("bad {bad}"), stdin.as_bytes()));
    }
    let long = format!("{{\"task_id\":\"{}\",\"command\":\"x\"}}", "t".repeat(129));
    all.push(one("a long task", long.as_bytes()));
    // a session whose record has no folder
    let mut s = all[0].clone();
    s.name = "no session folder".into();
    s.files[0] = live(SID, "");
    all.push(s);
    let p = w.same(&all);
    let rows = String::from_utf8_lossy(file(last(&p[0]), "jobs.jsonl")).into_owned();
    assert_eq!(rows.lines().count(), lines.len() + 1);
    let rows = rows + &String::from_utf8_lossy(file(last(p.last().unwrap()), "jobs.jsonl"));
    for part in [
        "\"output_path_check\":\"agrees\"",
        "\"output_path_check\":\"differs\"",
        "\"output_path_check\":\"no-layout\"",
        "\"output_path_check\":\"no-path\"",
        "\"command_withheld\":[\"row-too-large\"]",
        "\"output_path_candidates\":null",
        "\"exists\":true",
        "\"ev\":\"stop\"",
    ] {
        assert!(rows.contains(part), "no {part}");
    }
}

/// Relaunches that wait, and those that a job row fulfilled already.
#[test]
fn pending_relaunches_match_perl() {
    let w = World::new("pending").warns(&[
        "Use of uninitialized value in addition (+) at lib/jobrec.pm",
        "Argument \"\\x{663}\" isn't numeric in addition (+) at lib/jobrec.pm",
        "Argument \"12\\x{663}\\x{a}\" isn't numeric in addition (+) at lib/jobrec.pm",
        "Argument \"18446744073709551614\\x{663}\" isn't numeric in addition (+) at lib/jobrec.pm",
    ]);
    // printf 'make lint' | shasum -a 256, read from a first run's row
    let job = |t: &str| format!("{{\"task_id\":\"{t}\",\"command\":\"make lint\"}}\n");
    let step = |s: String| w.log(&["--stream", "jobs", "--stdin"], s);
    let mut first = scenario("first", vec![step(job("a"))]);
    first.files = vec![live(SID, "")];
    let p = w.same(std::slice::from_ref(&first));
    let row = String::from_utf8_lossy(file(last(&p[0]), "jobs.jsonl")).into_owned();
    let sha = row.split("\"command_sha256\":\"").nth(1).unwrap()[..64].to_string();
    let pend = |more: &str| format!("{{\"ev\":\"relaunch_pending\",\"sha256\":\"{sha}\"{more}}}\n");
    let done = |of: &str| {
        format!("{{\"ev\":\"job\",\"relaunch_of\":{of},\"command_sha256\":\"{sha}\"}}\n")
    };
    let mut all = Vec::new();
    for (i, (pending, jobs)) in [
        (pend(",\"task_id\":\"p1\",\"epoch\":1"), String::new()),
        (pend(",\"task_id\":\"p1\",\"epoch\":3"), done("\"p1\"")),
        (
            pend(",\"task_id\":\"p1\"") + &pend(",\"task_id\":\"p2\",\"epoch\":\"4\""),
            done("\"p2\""),
        ),
        (
            pend(",\"task_id\":\"p1\"") + &pend(",\"task_id\":\"p2\",\"epoch\":7"),
            String::new(),
        ),
        (pend(",\"epoch\":1.5"), String::new()),
        (pend(",\"epoch\":\"x\""), done("null")),
        (pend(",\"task_id\":12,\"epoch\":\"007\""), done("\"12x\"")),
        (pend(",\"task_id\":12,\"epoch\":-1"), done("12")),
        (
            pend(",\"task_id\":\"caf\u{e9}\",\"epoch\":1e3"),
            done("\"caf\\u00e9\""),
        ),
        (
            pend(",\"task_id\":true,\"epoch\":true"),
            done("\"true\"").replace("job", "stop"),
        ),
        (pend(",\"epoch\":18446744073709551615"), "x\n[]\n\n".into()),
        (pend(",\"epoch\":\"\\u0663\""), String::new()),
        (pend(",\"epoch\":\"12\u{663}\\n\""), String::new()),
        (
            pend(",\"epoch\":\"18446744073709551614\u{663}\""),
            String::new(),
        ),
        (pend(",\"epoch\":\"\u{b2}\""), String::new()),
        // the two parts are compared joined by a tab, wherever it came from
        (
            pend(",\"task_id\":\"a\\tb\",\"epoch\":3"),
            done("\"a\"").replace(&sha, &format!("b\\t{sha}")),
        ),
        (
            pend(",\"task_id\":\"\\u00e9\\tb\",\"epoch\":3"),
            done("\"\u{e9}\"").replace(&sha, &format!("b\\t{sha}")),
        ),
        ("x\n[]\n{\"sha256\":null}\n".into(), String::new()),
        (String::new(), done("\"p1\"")),
        (pend("").replace(&sha, "0"), String::new()),
    ]
    .into_iter()
    .enumerate()
    {
        // two of the command in one batch, then one more call
        let steps = vec![step(job("b") + &job("c")), step(job("d"))];
        let mut s = scenario(&format!("pending {i}"), steps);
        s.files = vec![
            live(SID, ""),
            (format!("w/.watch/{SID}/jobs-pending.jsonl"), pending.into()),
            (format!("w/.watch/{SID}/jobs.jsonl"), jobs.into()),
        ];
        all.push(s);
    }
    let p = w.same(&all);
    let rows = String::from_utf8_lossy(file(last(&p[3]), "jobs.jsonl")).into_owned();
    assert!(
        rows.contains("\"relaunch_of\":\"p2\",\"epoch\":8"),
        "{rows}"
    );
    assert!(
        rows.contains("\"relaunch_of\":\"p1\",\"epoch\":1"),
        "{rows}"
    );
}

/// The plugin's options in the settings file.
fn options(w: &World, kv: &str) -> (String, Vec<u8>) {
    let json = format!(
        "{{\"pluginConfigs\":{{\"{}@m\":{{\"options\":{{{kv}}}}}}}}}",
        w.brand()
    );
    ("home/.claude/settings.json".into(), json.into_bytes())
}

/// A secret in a command, by a shipped rule or the user's own, is in no file; the ids are.
#[test]
fn secrets_in_a_command_are_withheld_as_in_perl() {
    let w = World::new("secrets");
    let token = ["gh", "p_", &"A1b2C3d4E5".repeat(4)[..36]].concat();
    let key = ["AK", "IA", "QWERTYUIOPASDFGH"].concat();
    let cmds = [
        format!("curl -H 'Authorization: token {token}' https://example.invalid"),
        format!("A={key} B={key} C={token} D={token} ls"),
        "echo zebra42 giraffe".to_string(),
        format!("echo caf\u{e9} zebra1 {token}"),
        "echo giraffe".to_string(),
        format!("echo {token} {}", "x".repeat(4200)),
    ];
    let stdin: String = cmds
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{{\"task_id\":\"b{i}\",\"command\":\"{c}\",\"cwd\":\"/w\"}}\n"))
        .collect();
    let mut all = Vec::new();
    for rules in ["", "HARD:zebra[0-9]+;WARN:giraffe", "WARN:zebra;HARD:caf"] {
        let mut s = scenario(
            &format!("rules {rules:?}"),
            vec![w.log(&["--stream", "jobs", "--stdin"], &stdin)],
        );
        let kv = format!("\"secret_extra_rules\":\"{rules}\"");
        s.files = vec![live(SID, ""), options(&w, &kv)];
        all.push(s);
    }
    let p = w.same(&all);
    let n = w.run(Who::Native, &all[1]);
    let (theirs, ours) = (last(&p[1]), last(&n));
    for (secret, left) in [(token.as_str(), theirs), (&token, ours), ("zebra42", ours)] {
        let held = |b: &Vec<u8>| b.windows(secret.len()).any(|x| x == secret.as_bytes());
        let l = left
            .iter()
            .filter(|(p, _, _)| p.to_str().unwrap().contains(".watch"));
        assert!(!l.filter_map(|(_, _, b)| b.as_ref()).any(held), "{secret}");
    }
    let rows = String::from_utf8_lossy(file(last(&n), "jobs.jsonl")).into_owned();
    assert_eq!(rows.matches("\"command\":null").count(), 5, "{rows}");
}

/// The shipped spec on the stage, with these rules before its own.
fn spec_with(w: &World, rules: &str) {
    let f = w.stage().join("assets/handoff-spec.json");
    let spec = std::fs::read_to_string(repo().join("plugin/assets/handoff-spec.json")).unwrap();
    let key = "\"secret_rules\": [";
    assert_eq!(spec.matches(key).count(), 1);
    put(&f, spec.replace(key, &format!("{key}{rules},")).as_bytes());
}

/// A rule of a damaged spec holds whatever its id is.
#[test]
fn a_rule_holds_whatever_its_id_is() {
    let w = World::new("ids")
        .warns(&["Argument \"\\x{2003}9\" isn't numeric in numeric lt (<) at lib/secrets.pm"]);
    let ids = [
        "[]",
        "[]",
        "[1,[\"\u{e9}\"]]",
        "{}",
        "{\"b\":null,\"a\":1}",
        "true",
        "false",
        "\"true\"",
        "5",
        "\"5\"",
        "1.50",
        "0",
        "\"\"",
        "\"\u{e9}\"",
        "\"\\u00e9\"",
        "\"\\u2603\"",
        "1e400",
    ];
    let mut rules: Vec<String> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| format!("{{\"id\":{id},\"class\":\"hard\",\"re\":\"zebra{i}z|quagga\"}}"))
        .collect();
    // the em space ends the number before it starts: no entropy is asked for
    rules.push(
        "{\"id\":\"e\",\"class\":\"HARD\",\"re\":\"okapi+\",\"min_entropy\":\"\\u20039\"}".into(),
    );
    // nor is any for a threshold that is no number, however it is spelled
    rules.push(
        "{\"id\":\"n\",\"class\":\"HARD\",\"re\":\"ooo+\",\"min_entropy\":\"1.#QNAN\"}".into(),
    );
    // Perl leaves a WARN rule without an id out
    rules.push("{\"class\":\"WARN\",\"re\":\"gnu\"}".into());
    spec_with(&w, &rules.join(","));
    let words = (0..ids.len()).map(|i| format!("zebra{i}z"));
    let words: Vec<String> = words
        .chain(["quagga", "okapi", "ooooo", "gnu"].map(String::from))
        .collect();
    let jobs: String = words
        .iter()
        .enumerate()
        .map(|(i, x)| format!("{{\"task_id\":\"b{i}\",\"command\":\"echo {x}\"}}\n"))
        .collect();
    let mut s = scenario("ids", vec![w.log(&["--stream", "jobs", "--stdin"], jobs)]);
    s.files = vec![live(SID, "")];
    w.same(std::slice::from_ref(&s));
    let n = w.run(Who::Native, &s);
    let rows = String::from_utf8_lossy(file(last(&n), "jobs.jsonl")).into_owned();
    assert_eq!(
        rows.matches("\"command\":null").count(),
        words.len() - 1,
        "{rows}"
    );
    assert!(rows.contains("\"command_withheld\":[[]]"), "{rows}");

    // stricter than Perl, which leaves this rule out too: a HARD rule is never dropped
    for id in ["", "\"id\":null,"] {
        spec_with(&w, &format!("{{{id}\"class\":\"HARD\",\"re\":\"zebra\"}}"));
        let n = w.run(Who::Native, &s);
        let rows = String::from_utf8_lossy(file(last(&n), "jobs.jsonl")).into_owned();
        assert!(!rows.contains("zebra"), "{rows}");
        assert!(rows.contains("\"command_withheld\":[\"no-id\"]"), "{rows}");
    }
}

/// What came before a failed read counts, for each command that reads its stdin.
#[test]
fn a_read_error_keeps_what_came_before_it() {
    let w = World::new("torn");
    let plain = format!(
        "{{\"at\":{NOW_S},\"windows\":[{{\"kind\":\"seven_day\",\"pct\":7,\"resets_at\":null}}]}}"
    );
    let mod_rows = format!("/{SID}.jsonl");
    for (name, step, end, rows) in [
        (
            "log",
            w.log(&["--stdin"], "{\"a\":1}\n{\"b\":2}"),
            mod_rows.as_str(),
            &["{\"a\":1}\n", "{\"b\":2}\n"][..],
        ),
        (
            "jobs",
            w.log(
                &["--stream", "jobs", "--stdin"],
                "{\"task_id\":\"b1\",\"command\":\"ls\"}",
            ),
            "/jobs.jsonl",
            &["\"task_id\":\"b1\""],
        ),
        (
            "usage",
            usage(&["--sid", SID, "--stdin"], &plain),
            "/usage.v1.json",
            &["\"seven_day\""],
        ),
    ] {
        let mut s = scenario(name, vec![step]);
        s.files = vec![live(SID, "")];
        let [p, n] = [Who::Perl, Who::Native].map(|who| w.run_with(who, &s, Stdin::Torn));
        assert_eq!(differs(&s, &n, &p), None);
        assert_eq!(p.0[0].0, 0, "{:?}", p.0);
        let left = text(file(last(&p), end));
        assert!(rows.iter().all(|r| left.contains(r)), "{name}: {left}");
    }
}

/// A HARD rule that gives no answer: the command is withheld, with the rule's row.
#[test]
fn a_stopped_rule_withholds_the_command() {
    let w = World::new("stopped");
    let job = "{\"task_id\":\"b1\",\"command\":\"echo plain\"}\n";
    let mut s = scenario(
        "stopped",
        vec![w.log(&["--stream", "jobs", "--stdin"], job)],
    );
    s.files = vec![
        live(SID, ""),
        options(&w, "\"secret_extra_rules\":\"HARD:plain\""),
        // this session has seen the rule run past its limit: neither helper runs it again. The name
        // holds 16 digits of the sha256 of `(?^:plain)`
        (
            format!("w/.watch/{SID}/once/regex_slow.secret_extra_rules.a17a6490af69631d"),
            b"0 999999\n".to_vec(),
        ),
    ];
    w.same(std::slice::from_ref(&s));
    let n = w.run(Who::Native, &s);
    let text = |end: &str| String::from_utf8_lossy(file(last(&n), end)).into_owned();
    let want = "\"command_withheld\":[\"regex-timeout\"]";
    let rows = text("jobs.jsonl");
    assert!(rows.contains(want) && !rows.contains("plain"), "{rows}");
    assert!(text("classic.jsonl").contains("\"ev\":\"regex_timeout\""));
}

/// Settings with a pattern only Perl takes: the call is Perl's, its stdin whole, before a row is
/// written.
#[test]
fn a_call_that_belongs_to_perl_keeps_its_stdin() {
    let w = World::new("handover");
    let rows = "{\"ts\":\"2026-10-21T11:05:12Z\",\"ev\":\"compacted\",\"t\":\"caf\u{e9}\"}\n\n{\"v\":1}\r\n";
    let job = "{\"task_id\":\"b1\",\"command\":\"echo aab\"}\n";
    let note = w.dir.join("note");
    for kv in [
        "\"secret_extra_rules\":\"HARD:a\\\\Kb\"",
        "\"ticket_pattern\":\"\\\\GABC-\\\\d+\"",
    ] {
        let mut s = scenario(
            kv,
            vec![
                w.log(&["--stdin"], rows),
                w.log(&["--stream", "jobs", "--stdin"], job),
                w.log(&["--stdin"], "x\n"),
                w.log(&["--stream", "x", "--stdin"], "{}"),
            ],
        );
        s.files = vec![live(SID, ""), options(&w, kv)];
        let p = w.run(Who::Perl, &s);
        // refused where STORE_HELPER=perl is there already
        assert_eq!(w.run(Who::Native, &s).0[0].1, b"REFUSED: helper-runtime\n");
        s.env = vec![
            ("STORE_RECORD_NOTE", note.clone().into()),
            ("STORE_HELPER", "-unset-".into()),
        ];
        let n = w.run(Who::Native, &s);
        assert_eq!(differs(&s, &n, &p), None);
        let codes: Vec<i32> = n.0.iter().map(|a| a.0).collect();
        assert_eq!(codes, [0, 0, 64, 64]);
        // the launcher's note: Perl ran it
        let said = std::fs::read_to_string(&note).unwrap();
        assert!(said.starts_with("helper=perl"), "{said}");
        std::fs::remove_file(&note).unwrap();
        // a usage error of the arguments is found before the settings are read
        let bad = (vec![b"log".to_vec(), b"--sid".to_vec()], Vec::new());
        assert_eq!(w.call(Who::Native, &bad, &s.env).0, 64);
        assert!(!note.exists());
    }
}

/// Batches of rows of up to 4 KB from Perl and native `log` calls at the same time in one file:
/// every batch is whole and in one piece, and none is lost.
#[test]
fn batches_of_both_helpers_at_once_stay_whole() {
    const CALLS: usize = 20;
    const ROWS: usize = 24;
    let w = World::new("both");
    let row = |who: &str, call: usize, i: usize| {
        let body = who[..1].repeat([10, 700, 4000][i % 3]);
        format!("{{\"w\":\"{who}\",\"c\":{call},\"i\":{i},\"b\":\"{body}\"}}")
    };
    std::thread::scope(|s| {
        for name in ["n0", "p1", "n2", "p3"] {
            let (w, row) = (&w, &row);
            s.spawn(move || {
                let who = if name.starts_with('n') {
                    Who::Native
                } else {
                    Who::Perl
                };
                for c in 0..CALLS {
                    let rows: Vec<String> = (0..ROWS).map(|i| row(name, c, i)).collect();
                    let a = w.call(who, &w.log(&["--stdin"], rows.join("\n")), &Vec::new());
                    assert_eq!(a, (0, Vec::new(), Vec::new()));
                }
            });
        }
    });
    let f = w.dir.join(format!("w/.watch/{SID}.jsonl"));
    let text = std::fs::read_to_string(&f).unwrap();
    assert_eq!(
        std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4 * CALLS * ROWS);
    let mut next = std::collections::HashMap::new();
    let mut turns = 0;
    let mut last = String::new();
    for batch in lines.chunks(ROWS) {
        let who = batch[0].split('"').nth(3).unwrap().to_string();
        let c = next.entry(who.clone()).or_insert(0);
        for (i, l) in batch.iter().enumerate() {
            assert_eq!(*l, row(&who, *c, i));
        }
        *c += 1;
        turns += usize::from(who != last);
        last = who;
    }
    assert!(
        next.len() == 4 && next.values().all(|&n| n == CALLS),
        "{next:?}"
    );
    // they did run at the same time
    assert!(turns > 8, "{turns}");
}

// ------------------------------------------------------------------ usage

fn usage(more: &[&str], stdin: &str) -> Step {
    let mut a = vec![b"usage".to_vec()];
    a.extend(more.iter().map(|x| x.as_bytes().to_vec()));
    (a, stdin.as_bytes().to_vec())
}

#[test]
fn usage_matches_perl() {
    let w = World::new("usage");
    let own = format!("home/.local/state/{}/usage.v1.json", w.brand());
    let schema = format!("{}-usage/v1", w.brand());
    let t = NOW_S;
    let stdin = |at: &str, windows: &str| format!("{{\"at\":{at},\"windows\":{windows}}}");
    let win = |kind: &str, pct: &str, resets: &str| {
        format!("{{\"kind\":{kind},\"pct\":{pct},\"resets_at\":{resets}}}")
    };
    let five = win("\"five_hour\"", "41.5", &(t + 900).to_string());
    let now = t.to_string();
    let plain = stdin(&now, &format!("[{five}]"));
    let add = ["--sid", SID, "--stdin"];
    let argvs: Vec<Vec<&str>> = vec![
        vec![],
        vec!["--sid", SID],
        vec!["--stdin"],
        vec!["--stdin=0", "--sid", SID],
        vec!["--sid=", "--stdin"],
        vec!["--sid", "", "--stdin"],
        vec!["--sid", "unknown", "--stdin"],
        vec!["--sid", "a/b", "--stdin"],
        vec!["--sid", "a1", "--stdin"],
        vec!["--sid", "a.b_c-d.e", "--stdin"],
        vec!["--sid"],
        vec!["x"],
        vec!["--", "x"],
        vec!["--"],
        vec!["--root", "/x"],
        vec!["--bogus", "1"],
    ];
    let mut all: Vec<Scenario> = argvs
        .iter()
        .map(|a| {
            scenario(
                &format!("usage {a:?}"),
                vec![usage(a, &plain), usage(&[], "")],
            )
        })
        .collect();
    let reset = (t + 7000).to_string();
    let many: Vec<String> = [
        ("\"five_hour\"", "0", "null"),
        ("\"seven_day\"", "\"12.5\"", reset.as_str()),
        ("\"spend_limit\"", "1000", "\"1792590000\""),
        ("\"spend_limit_2\"", "1000.5", "null"),
        ("\"Five\"", "1", "null"),
        ("\"\"", "1", "null"),
        ("5", "1", "null"),
        ("null", "1", "null"),
        ("\"a\"", "-1", "null"),
        ("\"b\"", "\"1e1\"", "1792590000.9"),
        ("\"c\"", "null", "null"),
        ("\"d\"", "true", "null"),
        ("\"e\"", "3", "0"),
        ("\"f\"", "3", "0.5"),
        ("\"g\"", "3", "-5"),
        ("\"h\"", "33.333333333333333", "1e10"),
        ("\"i\"", "3", "[]"),
    ]
    .iter()
    .map(|(k, p, r)| win(k, p, r))
    .collect();
    let inputs: Vec<String> = vec![
        String::new(),
        "x".into(),
        "[]".into(),
        "{}".into(),
        stdin(&now, "{}"),
        stdin(&now, "[]"),
        stdin(&now, "[1,null,[],\"x\"]"),
        stdin("null", &format!("[{five}]")),
        stdin("0", &format!("[{five}]")),
        stdin("\"x\"", &format!("[{five}]")),
        stdin(&format!("\"{now}.1239\""), &format!("[{five}]")),
        stdin(&format!("{now}.5"), &format!("[{five}]")),
        stdin(&(t + 300).to_string(), &format!("[{five}]")),
        stdin(&(t + 302).to_string(), &format!("[{five}]")),
        stdin(
            &(t - 601).to_string(),
            &format!("[{}]", win("\"a\"", "1", "null")),
        ),
        stdin(&now, &format!("[{}]", many.join(","))),
        stdin(&now, &format!("[{five},{}]", five.replace("41.5", "2"))),
        stdin(
            &now,
            &format!("[{}]", win("\"five_hour\"", "1", &(t + 18600).to_string())),
        ),
        stdin(
            &now,
            &format!("[{}]", win("\"five_hour\"", "1", &(t + 18602).to_string())),
        ),
        stdin(
            &now,
            &format!("[{}]", win("\"seven_day\"", "1", "9999999999")),
        ),
        format!("{plain}{}", " ".repeat(65536 - plain.len())),
        format!("{plain}{}", " ".repeat(65537 - plain.len())),
    ];
    // resets past every number, more windows than the record holds
    let mut inputs = inputs;
    let ends = |l: &[&str]| -> String {
        let l: Vec<String> = (0..65)
            .map(|i| {
                win(
                    &format!("\"k{i}\""),
                    "1",
                    l.get(i).copied().unwrap_or("null"),
                )
            })
            .collect();
        stdin(&now, &format!("[{}]", l.join(",")))
    };
    let nines = format!("\"{}\"", "9".repeat(400));
    inputs.push(ends(&["\"1e400\""]));
    inputs.push(ends(&["\"1e400\"", &nines, "\"-1e400\"", "1e400"]));
    // a whole number with a point stays a whole number
    inputs.push(ends(&[
        "10000000000000000.0",
        "9007199254740993.0",
        "4503599627370497.5",
        "18446744073709549568.0",
        "18446744073709551615.0",
        "18446744073709551616.0",
        "15e18",
        "\"10000000000000000.0\"",
        "\"1e16\"",
        "10000000000000000",
    ]));
    for (i, input) in inputs.iter().enumerate() {
        let name = format!("input {i}");
        all.push(scenario(&name, vec![usage(&add, input), usage(&[], "")]));
    }
    // the record as it is found
    let entry = |sid: &str, src: &str, at: i64, more: &str| {
        format!(
            "{{\"kind\":\"five_hour\",\"pct\":10,\"at\":{at},\"src\":\"{src}\",\"sid8\":\"{sid}\"{more}}}"
        )
    };
    let record = |schema: &str, l: &[String]| {
        format!("{{\"schema\":\"{schema}\",\"readings\":[{}]}}", l.join(","))
    };
    let kept = [
        entry(
            "aaaaaaaa",
            "plugin",
            t - 5000,
            &format!(",\"resets_at\":{}", t + 60),
        ),
        entry(
            "0b5e7a10",
            "statusline",
            t - 50,
            &format!(",\"resets_at\":{},\"seen\":{}", t + 60, t - 5),
        ),
        entry("bbbbbbbb", "plugin", t - 601, ""),
        entry(
            "cccccccc",
            "plugin",
            t - 900,
            &format!(",\"seen\":{}", t - 600),
        ),
        entry("dddddddd", "plugin", t, &format!(",\"resets_at\":{t}")),
        entry("eeeeeeeee", "plugin", t, ""),
        entry("ffffffff", "other", t, ""),
        entry("0b5e7a10", "plugin", t + 10, ""),
        "7".into(),
        "null".into(),
    ];
    let full: Vec<String> = (0..80)
        .map(|i| {
            let r = format!(",\"resets_at\":{}", t + 600 + i * 45);
            entry(&format!("s{i:07}"), "plugin", t - i, &r)
        })
        .collect();
    // one window whose reset never comes, of more sessions than the record holds
    let endless: Vec<String> = (0..80)
        .map(|i| {
            let e = entry(
                &format!("s{i:07}"),
                "plugin",
                t - i,
                ",\"resets_at\":\"1e400\"",
            );
            e.replace("five_hour", "spend_limit")
        })
        .collect();
    let mut found = vec![
        record(&schema, &kept),
        record(&schema, &kept[..2]),
        record("other/v1", &kept),
        record(&schema, &full),
        record(&schema, &[&full[..], &full[..10]].concat()),
        record(&schema, &endless),
        "{\"schema\":".into(),
        "[]".into(),
        String::new(),
        format!("{{\"schema\":\"{schema}\",\"readings\":{{}}}}"),
        "-folder-".into(),
    ];
    for n in [65536, 65537] {
        let r = record(&schema, &kept);
        found.push(format!("{r}{}", " ".repeat(n - r.len())));
    }
    for (i, f) in found.iter().enumerate() {
        for (what, steps) in [
            ("read", vec![usage(&[], "")]),
            (
                "add",
                vec![usage(&add, &plain), usage(&add, &plain), usage(&[], "")],
            ),
        ] {
            let mut s = scenario(&format!("record {i} {what}"), steps);
            s.files = vec![(own.clone(), f.clone().into_bytes())];
            all.push(s);
        }
    }
    // where it is
    for (name, k, v) in [
        ("xdg", "XDG_STATE_HOME", w.at("x/state")),
        ("xdg in planning", "XDG_STATE_HOME", w.at("x/.planning/s")),
        ("xdg relative", "XDG_STATE_HOME", "x".into()),
        ("no home", "HOME", "x".into()),
    ] {
        let mut s = scenario(name, vec![usage(&add, &plain), usage(&[], "")]);
        s.env = vec![(k, v.into())];
        all.push(s);
    }
    let p = w.same(&all);
    // it writes nothing but its record
    let l = last(&p[all.iter().position(|s| s.name == "input 11").unwrap()]);
    let files: Vec<_> = l.iter().filter(|(_, _, b)| b.is_some()).collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].1, 0o600);
    // PF-2, in this command's way
    let a = w.call(Who::Native, &usage(&["--sid", "a1\n"], ""), &Vec::new());
    assert_eq!(
        a,
        (
            0,
            Vec::new(),
            b"usage: usage [--sid <id>] [--stdin]\n".to_vec()
        )
    );
}

/// Two resets that are one float and two whole numbers: 61 seconds apart, two windows, each with a
/// reading that stays in a full record.
#[test]
fn a_window_told_apart_by_whole_resets_keeps_its_reading() {
    let w = World::new("resets");
    let own = format!("home/.local/state/{}/usage.v1.json", w.brand());
    let old: Vec<String> = (1..=64)
        .map(|i| {
            let reset = if i == 64 { "9007199254741053" } else { "null" };
            format!(
                "{{\"kind\":\"x\",\"pct\":1,\"at\":{},\"src\":\"plugin\",\"sid8\":\"s{i:02}\",\"resets_at\":{reset}}}",
                NOW_S - i
            )
        })
        .collect();
    let new = format!(
        "{{\"at\":{NOW_S},\"windows\":[{{\"kind\":\"x\",\"pct\":1,\"resets_at\":9007199254740992}}]}}"
    );
    let mut s = scenario("resets", vec![usage(&["--sid", "s00", "--stdin"], &new)]);
    let (schema, old) = (format!("{}-usage/v1", w.brand()), old.join(","));
    let record = format!("{{\"schema\":\"{schema}\",\"readings\":[{old}]}}");
    s.files = vec![(own, record.into_bytes())];
    let p = w.same(std::slice::from_ref(&s));
    let kept = text(file(last(&p[0]), "usage.v1.json"));
    assert!(kept.contains("\"s00\"") && kept.contains("\"s64\""));
    assert!(!kept.contains("\"s63\""), "{kept}");
}

/// A whole reset and the float one past it are equal in Perl: one window, which keeps the reading that
/// comes first.
#[test]
fn a_whole_reset_and_a_float_compare_as_floats() {
    let w = World::new("floats");
    let own = format!("home/.local/state/{}/usage.v1.json", w.brand());
    let old: Vec<String> = (1..=64)
        .map(|i| {
            let (at, reset) = match i {
                63 => (NOW_S - 100, "\"18446744073709551616\""),
                64 => (NOW_S - 100, "\"18446744073709551615\""),
                i => (NOW_S - i, "null"),
            };
            format!(
                "{{\"kind\":\"x\",\"pct\":1,\"at\":{at},\"src\":\"plugin\",\"sid8\":\"s{i:02}\",\"resets_at\":{reset}}}"
            )
        })
        .collect();
    let new =
        format!("{{\"at\":{NOW_S},\"windows\":[{{\"kind\":\"x\",\"pct\":1,\"resets_at\":null}}]}}");
    let mut s = scenario("floats", vec![usage(&["--sid", "s00", "--stdin"], &new)]);
    let (schema, old) = (format!("{}-usage/v1", w.brand()), old.join(","));
    let record = format!("{{\"schema\":\"{schema}\",\"readings\":[{old}]}}");
    s.files = vec![(own, record.into_bytes())];
    let p = w.same(std::slice::from_ref(&s));
    let kept = text(file(last(&p[0]), "usage.v1.json"));
    assert!(
        kept.contains("\"s63\"") && !kept.contains("\"s64\""),
        "{kept}"
    );
}

/// Many windows under one long `at` that is no time: none is a reading, no copy of it is made for
/// each, and what no longer counts still goes.
#[test]
fn a_long_time_is_read_once_for_many_windows() {
    let w = World::new("shared");
    let own = format!("home/.local/state/{}/usage.v1.json", w.brand());
    let (zeros, empty) = (vec!["0"; 16_000].join(","), vec!["{}"; 10_000].join(","));
    let input = format!("{{\"at\":[{zeros}],\"windows\":[{empty}]}}");
    assert!(input.len() < 65536);
    let mut s = scenario("shared", vec![usage(&["--sid", SID, "--stdin"], &input)]);
    let entry = |sid: &str, at: i64| {
        format!(
            "{{\"kind\":\"x\",\"pct\":1,\"at\":{at},\"src\":\"plugin\",\"sid8\":\"{sid}\",\"resets_at\":null}}"
        )
    };
    let (new, old) = (entry("new", NOW_S), entry("old", NOW_S - 700));
    let schema = format!("{}-usage/v1", w.brand());
    let record = format!("{{\"schema\":\"{schema}\",\"readings\":[{new},{old}]}}");
    s.files = vec![(own, record.into_bytes())];
    let p = w.same(std::slice::from_ref(&s));
    let kept = text(file(last(&p[0]), "usage.v1.json"));
    assert!(
        kept.contains("\"new\"") && !kept.contains("\"old\""),
        "{kept}"
    );
    // a copy for each window would take gigabytes
    let small = w.run_with(Who::Native, &s, Stdin::Small);
    assert_eq!(differs(&s, &small, &p[0]), None);
}

/// usagerec::note over many random merges, status-line entries included, into a full record.
#[test]
fn the_records_merge_matches_perl() {
    let w = World::new("merge");
    let mut r = Rng(11);
    let mut now = NOW_S as f64;
    let mut lines = String::new();
    for id in 0..240 {
        now += r.next(90) as f64 + 0.25;
        let n = 1 + r.next(24);
        let l: Vec<String> = (0..n)
            .map(|_| {
                let kind = r.pick(&["five_hour", "seven_day", "spend_limit", "x_1"]);
                let src = r.pick(&["plugin", "plugin", "statusline"]);
                let at = now + r.pick(&["0", "0", "-30", "-61", "-300", "70", "290", "301"])
                    .parse::<f64>()
                    .unwrap();
                let reset = match r.next(5) {
                    0 => "null".to_string(),
                    1 => format!("{}", (now + 30.0) as i64),
                    2 => format!("{}", (now + 400_000.0) as i64),
                    _ => format!("{}", (now as i64 / 9000 + 1) * 9000 + r.next(80) as i64),
                };
                let pct = r.pick(&["10", "20.5", "33", "90"]);
                format!(
                    "{{\"kind\":\"{kind}\",\"src\":\"{src}\",\"sid8\":\"s{}\",\"at\":{at},\"pct\":{pct},\"resets_at\":{reset}}}",
                    r.next(60)
                )
            })
            .collect();
        let json = format!("[{}]", l.join(",")).replace('"', "\\\"");
        lines += &format!(
            "{{\"id\":\"{id}\",\"in\":{{\"fn\":\"usage_note\",\"args\":[\"{}\",\"{json}\",\"{now}\"]}}}}\n",
            w.stage().display()
        );
    }
    let script = r#"
        use strict; use warnings;
        require "$_.pm" for qw(util jsonc ctx args cachestate usagerec);
        while (my $l = <STDIN>) {
            my ($root, $new, $now) = @{ jsonc::decode($l)->{in}{args} };
            ctx::init("$root/helper");
            print unpack('H*', jsonc::encode_bytes(usagerec::note(jsonc::decode($new), 0 + $now))), "\n";
        }
    "#;
    let run = |mut c: Command| -> (Vec<String>, Vec<u8>) {
        remove(&w.dir.join("home"));
        c.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", w.dir.join("home"))
            .env("STORE_TEST_MODE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = c.spawn().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let text = lines.clone();
        let t = std::thread::spawn(move || pipe.write_all(text.as_bytes()));
        let o = child.wait_with_output().unwrap();
        t.join().unwrap().unwrap();
        assert!(o.status.success());
        let mut files = Vec::new();
        left(&w.dir.join("home"), &mut files);
        let out = String::from_utf8(o.stdout).unwrap();
        let hex = |l: &str| match l.split("\"b:").nth(1) {
            Some(x) => x.split('"').next().unwrap().to_string(),
            None => l.to_string(),
        };
        (
            out.lines().map(hex).collect(),
            file(&files, "usage.v1.json").to_vec(),
        )
    };
    let mut c = Command::new("perl");
    c.arg("-I")
        .arg(repo().join("plugin/helper/lib"))
        .args(["-e", script]);
    let p = run(c);
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "corelib", "--root"]).arg(repo());
    let n = run(c);
    assert_eq!(p.0.len(), 240);
    let text = |h: &str| -> Vec<u8> {
        let b = h.as_bytes().chunks(2);
        b.filter_map(|x| u8::from_str_radix(std::str::from_utf8(x).ok()?, 16).ok())
            .collect()
    };
    for (i, (a, b)) in n.0.iter().zip(&p.0).enumerate() {
        assert!(a == b, "call {i}{}", around(&text(a), &text(b)));
    }
    assert_eq!(n.0.len(), p.0.len());
    assert!(!p.1.is_empty() && n.1 == p.1, "{}", around(&n.1, &p.1));
    // the record was full
    let most =
        p.0.iter()
            .map(|h| text(h).windows(6).filter(|x| x == b"\"kind\"").count());
    assert_eq!(most.max(), Some(64));
}

/// The helper suite's cases that call `log` or `usage`, with those two run natively and every other
/// call in Perl. Not U-06, most of whose steps time Perl's own patterns: the whole suite in mixed mode
/// runs it (.github/workflows/ci.yml, job `suite`), and `a_stopped_rule_withholds_the_command` has a
/// rule that both helpers stop.
#[test]
fn the_suites_cases_pass_with_these_commands_native() {
    let cases = "AT-C-05|CT-01 |Dev-1-jobs|F2-6-log|V012-log-tz|USAGE-0[13-8]\
                 |CACHE-(02|03|07-reset|10|11)";
    let o = Command::new("perl")
        .arg(repo().join("tests/helper/run.pl"))
        .args(["--mode", "mixed", "--native-subs", "log usage"])
        .args(["--native-bin", env!("CARGO_BIN_EXE_store")])
        .args(["--filter", &format!("({cases})")])
        .arg(repo().join("tests/helper/cases"))
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        // on a CI runner it lies in the account's home, where the cases' roots are refused
        .env_remove("TMPDIR")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let bad: Vec<&str> = text.lines().filter(|l| !l.starts_with("ok ")).collect();
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(o.status.success(), "{}\n{err}", bad.join("\n"));
    let ran = text
        .lines()
        .filter(|l| l.starts_with("ok ") && !l.contains("# SKIP"));
    assert!(ran.count() >= 16, "{text}");
}
