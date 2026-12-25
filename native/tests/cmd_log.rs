//! `log` and `usage` against their Perl twins, whole calls through each helper's main: the same
//! arguments, stdin, files and environment on a test stage (a plugin copy with the marker, so both
//! sides have the same clock and Claude Code process), then stdout, stderr, the exit code and every
//! file left, with its mode, must be the same.
#![cfg(unix)]

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
type Answer = (i32, String, String);
/// Path, mode, bytes (none for a folder).
type Left = Vec<(PathBuf, u32, Option<Vec<u8>>)>;

/// A temp folder with the test stage, a home and a handoff root `w`; removed at the end.
struct World {
    dir: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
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

/// Stderr without Perl's own warnings (a number expected and a text found), which are not copied.
fn no_warnings(err: &[u8]) -> String {
    let warning = |l: &&str| l.contains(" at /") && l.contains(" line ") && l.ends_with('.');
    let text = String::from_utf8_lossy(err).into_owned();
    let kept: Vec<&str> = text.lines().filter(|l| !warning(l)).collect();
    kept.iter().map(|l| format!("{l}\n")).collect()
}

impl World {
    fn new(tag: &str) -> World {
        let dir = std::env::temp_dir().join(format!("store-cmdlog-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let w = World {
            dir: std::fs::canonicalize(&dir).unwrap(),
        };
        copy(&repo().join("plugin"), &w.stage());
        for mark in [".store-test-stage", ".test-consent-home"] {
            put(&w.stage().join(mark), b"");
        }
        w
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

    fn call(&self, who: Who, (args, stdin): &Step, env: &Env) -> Answer {
        let mut c = match who {
            // with STORE_HELPER=perl a hand-over to Perl is refused, so it shows as a difference
            Who::Native => {
                let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
                c.env_clear().env("STORE_HELPER", "perl");
                c
            }
            Who::Perl => {
                let mut c = Command::new("perl");
                c.env_clear().arg(self.stage().join("helper/main.pl"));
                c
            }
        };
        c.args(args.iter().map(|a| OsStr::from_bytes(a)))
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
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, _) in env.iter().filter(|(_, v)| v == "-unset-") {
            c.env_remove(k);
        }
        let mut child = c.spawn().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let stdin = stdin.clone();
        // a child that ends without reading it closes the pipe
        let t = std::thread::spawn(move || drop(pipe.write_all(&stdin)));
        let o = child.wait_with_output().unwrap();
        t.join().unwrap();
        (
            o.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            no_warnings(&o.stderr),
        )
    }

    /// The scenario on one side, on a clean home and root.
    fn run(&self, who: Who, s: &Scenario) -> (Vec<Answer>, Left) {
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
        let answers = s.steps.iter().map(|x| self.call(who, x, &s.env)).collect();
        let mut files = Vec::new();
        for d in ["home", "w", "x"] {
            left(&self.dir.join(d), &mut files);
        }
        (answers, files)
    }

    /// The Perl answers and files, and where the native ones differ.
    fn compare(&self, s: &Scenario) -> ((Vec<Answer>, Left), Option<String>) {
        let p = self.run(Who::Perl, s);
        let n = self.run(Who::Native, s);
        let d = differs(s, &n, &p);
        (p, d)
    }

    /// Every scenario must be the same on both sides; the Perl answers and files of each.
    fn same(&self, all: &[Scenario]) -> Vec<(Vec<Answer>, Left)> {
        let mut bad = Vec::new();
        let mut out = Vec::new();
        for s in all {
            let (p, d) = self.compare(s);
            bad.extend(d);
            out.push(p);
        }
        assert!(
            bad.is_empty(),
            "{} of {} scenarios differ\n{}",
            bad.len(),
            all.len(),
            bad[..bad.len().min(12)].join("\n")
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

fn differs(s: &Scenario, n: &(Vec<Answer>, Left), p: &(Vec<Answer>, Left)) -> Option<String> {
    for (i, (a, b)) in n.0.iter().zip(&p.0).enumerate() {
        if a != b {
            let args = s.steps[i].0.iter().skip(5);
            let args: Vec<_> = args.map(|a| String::from_utf8_lossy(a)).collect();
            let stdin = String::from_utf8_lossy(&s.steps[i].1);
            let stdin: String = stdin.chars().take(300).collect();
            return Some(format!(
                "{} step {i} {args:?} {stdin:?}\n    native {a:?}\n    perl   {b:?}",
                s.name
            ));
        }
    }
    let names =
        |l: &Left| -> Vec<(PathBuf, u32)> { l.iter().map(|(p, m, _)| (p.clone(), *m)).collect() };
    if names(&n.1) != names(&p.1) {
        let (a, b) = (names(&n.1), names(&p.1));
        let only = |x: &[(PathBuf, u32)], y: &[(PathBuf, u32)]| -> Vec<(PathBuf, u32)> {
            x.iter().filter(|e| !y.contains(e)).cloned().collect()
        };
        return Some(format!(
            "{} files\n    native only {:?}\n    perl only   {:?}",
            s.name,
            only(&a, &b),
            only(&b, &a)
        ));
    }
    let bad = n.1.iter().zip(&p.1).find(|(a, b)| a.2 != b.2)?;
    Some(format!(
        "{} {}{}",
        s.name,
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
    assert_eq!(file(&p.1, &format!("{SID}.jsonl")), b"{\"a\":1}\n");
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
    n.1[0].1 ^= 1;
    assert!(differs(&a, &n, &p).unwrap().contains("files"));
    n.1.remove(0);
    assert!(differs(&a, &n, &p).unwrap().contains("files"));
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
    let codes: Vec<i32> = p.iter().map(|(a, _)| a[0].0).collect();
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
        String::new(),
        "usage: an argument ends with a newline\n".into(),
    );
    assert_eq!(one(&["--json", "{\"a\":1}\n"]), newline);
    assert_eq!(one(&["--stream", "mod\n", "--json", "{}"]), newline);
    let word = (64, String::new(), "usage: unexpected argument x\n".into());
    assert_eq!(one(&["--json", "{}", "x"]), word);
    assert!(!w.dir.join("w").exists());
}

#[test]
fn batches_match_perl() {
    let w = World::new("batch");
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

#[test]
fn stamps_match_perl() {
    let w = World::new("stamps");
    let mut rows = Vec::new();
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
        rows.push(format!("{{\"v\":1,\"ts\":\"{ts}\",\"ev\":\"x\"}}"));
        rows.push(format!(
            "{{\"a\":{{\"ts\" : \"{ts}\"}},\"ts\"\t:\"{ts}\",\"ts\":\"{ts}\"}}"
        ));
    }
    let z = "2026-10-21T11:05:12Z";
    rows.extend([
        format!("{{\"ts\":\"{z}\",\"b\":\"caf\u{e9}\"}}"),
        "{\"ts\":\"2026-10-21T11:05:12\\u005a\"}".to_string(),
        format!("{{\"a\":\"\\\"ts\\\":\\\"{z}\\\"\",\"ts\":\"{z}\"}}"),
        format!("{{\"ts\":\"x\",\"ts\":\"{z}\"}}"),
        format!("{{\"ts\":\"{z}\",\"ts\":\"x\"}}"),
        format!("{{\"ts\":[\"{z}\"]}}"),
        "{\"ts\":1792580712}".to_string(),
        "{\"ts\":null}".to_string(),
        format!("{{\"\\u0074s\":\"{z}\"}}"),
    ]);
    let stdin = rows.join("\n") + "\n";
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
        let mut s = scenario(&format!("TZ {tz}"), vec![w.log(&["--stdin"], &stdin)]);
        s.env = vec![("TZ", tz.into())];
        all.push(s);
    }
    let p = w.same(&all);
    let berlin = String::from_utf8_lossy(file(&p[0].1, &format!("{SID}.jsonl"))).into_owned();
    assert!(berlin.contains("\"ts\":\"2026-10-21T13:05:12.345+02:00\""));
}

// ------------------------------------------------------------------ log: the cache state

/// Rows of keep-warm and compaction in every order, over states that are whole, damaged or
/// another session's.
#[test]
fn the_cache_state_matches_perl() {
    let w = World::new("cache");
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
    let made = p.iter().filter(|(_, l)| !file(l, "v1.json").is_empty());
    assert!(made.count() > 60);
}

#[test]
fn where_the_cache_state_goes_matches_perl() {
    let w = World::new("place");
    let row = "{\"ts\":\"2026-10-21T11:05:12Z\",\"ev\":\"compacted\",\"actor\":\"main\"}";
    let one = |name: &str, env: Env, files: &[(&str, &str)], links: &[(&str, &str)]| {
        let mut s = scenario(
            name,
            vec![
                w.log(&["--stdin"], row),
                w.log(&["--stream", "paths", "--stdin"], row),
                // a refused log folder does not stop it
                w.log(&["--log-dir", "rel", "--root", "rel", "--stdin"], row),
            ],
        );
        s.env = env;
        s.files = files
            .iter()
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
    ];
    let p = w.same(&all);
    assert!(!file(&p[0].1, "v1.json").is_empty());
    assert!(file(&p[5].1, "v1.json").is_empty());
}

// ------------------------------------------------------------------ log: jobs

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
    let w = World::new("caller");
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
                // a refused caller's stdin is not read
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
        ("caller parent", 3),
        ("caller read", 0),
        ("caller read, another", 3),
    ] {
        assert_eq!(code(n), want, "{n}");
    }
}

#[test]
fn job_rows_match_perl() {
    let w = World::new("jobs");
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
    let rows = String::from_utf8_lossy(file(&p[0].1, "jobs.jsonl")).into_owned();
    assert_eq!(rows.lines().count(), lines.len() + 1);
    let rows = rows + &String::from_utf8_lossy(file(&p.last().unwrap().1, "jobs.jsonl"));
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
    let w = World::new("pending");
    // printf 'make lint' | shasum -a 256, read from a first run's row
    let job = |t: &str| format!("{{\"task_id\":\"{t}\",\"command\":\"make lint\"}}\n");
    let step = |s: String| w.log(&["--stream", "jobs", "--stdin"], s);
    let mut first = scenario("first", vec![step(job("a"))]);
    first.files = vec![live(SID, "")];
    let p = w.same(std::slice::from_ref(&first));
    let row = String::from_utf8_lossy(file(&p[0].1, "jobs.jsonl")).into_owned();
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
    let rows = String::from_utf8_lossy(file(&p[3].1, "jobs.jsonl")).into_owned();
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
    for rules in [
        "",
        "HARD:zebra[0-9]+;WARN:giraffe",
        "WARN:zebra;HARD:\u{e9}",
    ] {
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
    for (secret, left) in [(token.as_str(), &p[1].1), (&token, &n.1), ("zebra42", &n.1)] {
        let held = |b: &Vec<u8>| b.windows(secret.len()).any(|x| x == secret.as_bytes());
        let l = left
            .iter()
            .filter(|(p, _, _)| p.to_str().unwrap().contains(".watch"));
        assert!(!l.filter_map(|(_, _, b)| b.as_ref()).any(held), "{secret}");
    }
    let rows = String::from_utf8_lossy(file(&n.1, "jobs.jsonl")).into_owned();
    assert_eq!(rows.matches("\"command\":null").count(), 5, "{rows}");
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
    let (_, l) = w.run(Who::Native, &s);
    let text = |end: &str| String::from_utf8_lossy(file(&l, end)).into_owned();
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
        assert_eq!(w.run(Who::Native, &s).0[0].1, "REFUSED: helper-runtime\n");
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
                    assert_eq!(a, (0, String::new(), String::new()));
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
    let mut found = vec![
        record(&schema, &kept),
        record(&schema, &kept[..2]),
        record("other/v1", &kept),
        record(&schema, &full),
        record(&schema, &[&full[..], &full[..10]].concat()),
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
    let l = &p[all.iter().position(|s| s.name == "input 11").unwrap()].1;
    let files: Vec<_> = l.iter().filter(|(_, _, b)| b.is_some()).collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].1, 0o600);
    // PF-2, in this command's way
    let a = w.call(Who::Native, &usage(&["--sid", "a1\n"], ""), &Vec::new());
    assert_eq!(
        a,
        (
            0,
            String::new(),
            "usage: usage [--sid <id>] [--stdin]\n".into()
        )
    );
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
/// call in Perl. Not USAGE-01-record: it holds the set of Perl libraries `usage` loads, and a native
/// call loads none. Not U-06: its jobs step wants Perl's stop of `(a+)+$` at the time limit, a pattern
/// this helper answers in time (native/README.md, the user's patterns);
/// `a_stopped_rule_withholds_the_command` has a rule that both helpers stop.
#[test]
fn the_suites_cases_pass_with_these_commands_native() {
    let cases = "AT-C-05|CT-01 |Dev-1-jobs|F2-6-log|V012-log-tz|USAGE-0[3-8]\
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
