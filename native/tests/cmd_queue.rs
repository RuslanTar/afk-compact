//! `queue-add` and `notice` against the Perl helper: the same calls run through this binary's main
//! and through a copy of the plugin's helper/main.pl, from the same folder made anew for each side,
//! and after every call the exit code, stdout, stderr and every file with its mode and bytes must be
//! the same. The clock, the zone and the Claude Code process are fixed by the test seams; a row's
//! `ms` is the one thing left out.
#![cfg(unix)]

mod common;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Seek, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const STORE: &str = env!("CARGO_BIN_EXE_store");
const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
const NONCE: &str = "1a2b3c4d";
const LEDGER: &str = "h/.watch/0b5e7a10-1111-4222-8333-444455556666/queue-adds.jsonl";
const CAPS: &str = "h/.watch/queue-caps.json";
const ROWS: &str = "h/.watch/0b5e7a10-1111-4222-8333-444455556666.classic.jsonl";

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

fn put(p: &Path, data: impl AsRef<[u8]>) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn mode(p: &Path, mode: u32) {
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            copy(&e.path(), &to.join(e.file_name()));
        }
    } else {
        std::fs::copy(from, to).unwrap();
    }
}

/// The queue program: what it was started with, its two library variables and its stdin go to
/// $Q_DIR; it prints $Q_SAY and ends with $Q_EXIT.
const PROGRAM: &str = r#"#!/bin/sh
{
  printf '%s %s\n' "$0" "$#"
  for a in "$@"; do printf '<%s>\n' "$a"; done
  printf 'lib=%s|%s\n' "${PERL5LIB-unset}" "${PERLLIB-unset}"
} >> "$Q_DIR/calls"
cat >> "$Q_DIR/sent"
echo >> "$Q_DIR/sent"
[ -n "$Q_SLEEP" ] && exec sleep "$Q_SLEEP"
[ -n "$Q_KILL" ] && kill -TERM $$
printf '%s' "$Q_SAY"
exit "${Q_EXIT:-0}"
"#;

const QUEUED: &str = r#"{"schema":"queue-add/v1","status":"queued","id":"p/01"}"#;

/// A temp folder: `stage` the plugin's copy, `bin` the programs (made once, so both sides see one
/// mtime), `w` the folder the calls work in.
struct Bench {
    dir: PathBuf,
    /// The helper the Perl side runs: `stage`'s.
    perl: PathBuf,
    /// Whether a native call may hand itself to Perl. Else it is refused, and so a difference.
    hand_over: bool,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

type Before = Box<dyn Fn(&Path)>;

/// Reads fail once the pipe is empty, for the program that takes this one's place.
const TORN: &str = "use Fcntl; my $r = ''; vec($r, 0, 1) = 1; select $r, undef, undef, undef; \
                    fcntl(STDIN, F_SETFL, O_NONBLOCK) or die; exec @ARGV or die";

/// One call, and what is done to the folder before it.
struct Call {
    args: Vec<Vec<u8>>,
    stdin: Vec<u8>,
    /// After the bytes of `stdin` comes a read error (EAGAIN), not the end.
    torn: bool,
    env: Vec<(&'static str, OsString)>,
    before: Option<Before>,
}

fn call(args: &[&str]) -> Call {
    Call {
        args: args.iter().map(|a| a.as_bytes().to_vec()).collect(),
        stdin: Vec::new(),
        torn: false,
        env: Vec::new(),
        before: None,
    }
}

/// `queue-add` of a draft on stdin.
fn add(draft: impl AsRef<[u8]>) -> Call {
    let mut c = call(&[
        "queue-add",
        "--sid",
        SID,
        "--nonce",
        NONCE,
        "--root",
        "ROOT",
    ]);
    c.stdin = draft.as_ref().to_vec();
    c
}

impl Call {
    fn env(mut self, k: &'static str, v: impl AsRef<OsStr>) -> Call {
        self.env.push((k, v.as_ref().to_os_string()));
        self
    }

    fn says(self, text: impl AsRef<[u8]>, exit: i32) -> Call {
        let c = self.env("Q_SAY", OsStr::from_bytes(text.as_ref()));
        c.env("Q_EXIT", exit.to_string())
    }

    fn more(mut self, args: &[&[u8]]) -> Call {
        self.args.extend(args.iter().map(|a| a.to_vec()));
        self
    }

    fn before(mut self, f: impl Fn(&Path) + 'static) -> Call {
        self.before = Some(Box::new(f));
        self
    }
}

/// What one call left: exit code, stdout, stderr, each file's name, mode and bytes.
#[derive(Clone, Debug, PartialEq)]
struct Left {
    exit: i32,
    out: Vec<u8>,
    err: Vec<u8>,
    files: Vec<(String, u32, Vec<u8>)>,
}

impl Left {
    fn out(&self) -> String {
        String::from_utf8_lossy(&self.out).into_owned()
    }

    fn file(&self, name: &str) -> Option<String> {
        let f = self.files.iter().find(|(n, ..)| n == name)?;
        Some(String::from_utf8_lossy(&f.2).into_owned())
    }

    fn holds(&self, text: &str) -> bool {
        let t = text.as_bytes();
        let has = |b: &[u8]| b.windows(t.len()).any(|w| w == t);
        has(&self.out) || has(&self.err) || self.files.iter().any(|(_, _, b)| has(b))
    }
}

fn masked(b: &[u8]) -> Vec<u8> {
    let key = b"\"ms\":";
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(key) {
            out.extend_from_slice(b"\"ms\":N");
            i += key.len();
            i += b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn files(dir: &Path, top: &Path, out: &mut Vec<(String, u32, Vec<u8>)>) {
    let Ok(l) = std::fs::read_dir(dir) else {
        return;
    };
    for p in l.flatten().map(|e| e.path()) {
        let name = p.strip_prefix(top).unwrap().to_string_lossy().into_owned();
        let m = std::fs::symlink_metadata(&p).unwrap();
        let bits = m.permissions().mode() & 0o7777;
        if m.is_symlink() {
            let to = std::fs::read_link(&p).unwrap().into_os_string().into_vec();
            out.push((name, 0, to));
        } else if m.is_dir() {
            if p.ends_with(".git") {
                continue;
            }
            out.push((name, bits, b"(folder)".to_vec()));
            files(&p, top, out);
        } else {
            out.push((name, bits, masked(&std::fs::read(&p).unwrap_or_default())));
        }
    }
    out.sort();
}

fn git_init(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let ok = Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(ok.success());
}

/// The child's output from another thread, so that a wait for it can end.
fn output_of(child: Child) -> mpsc::Receiver<Output> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(child.wait_with_output().unwrap()));
    rx
}

/// A file with these bytes, opened once: this end, and the one a child gets as its stdin. Both
/// have one offset.
fn shared_file(path: &Path, data: &[u8]) -> (File, File) {
    put(path, data);
    let f = File::open(path).unwrap();
    (f.try_clone().unwrap(), f)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Perl,
    Native,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        let p = common::fresh_dir(&format!("queue-{tag}"));
        let dir = std::fs::canonicalize(&p).unwrap();
        let stage = dir.join("stage");
        std::fs::create_dir_all(&stage).unwrap();
        for part in [".claude-plugin", "assets", "helper", "scripts"] {
            copy(&repo().join("plugin").join(part), &stage.join(part));
        }
        put(&stage.join(".store-test-stage"), "");
        put(&stage.join(".test-consent-home"), "");
        let b = Bench {
            perl: stage.join("helper/main.pl"),
            hand_over: false,
            dir,
        };
        b.program("q", PROGRAM, 0o755);
        b
    }

    fn stage(&self) -> PathBuf {
        self.dir.join("stage")
    }

    fn program(&self, name: &str, text: &str, bits: u32) -> PathBuf {
        let p = self.dir.join("bin").join(name);
        put(&p, text);
        mode(&p, bits);
        p
    }

    fn brand(&self) -> String {
        let m = std::fs::read_to_string(self.stage().join(".claude-plugin/plugin.json")).unwrap();
        let rest = &m[m.find("\"name\"").unwrap() + 6..];
        rest.split('"').nth(1).unwrap().to_string()
    }

    /// The plugin's options in the settings file of `w/home`, JSON values.
    fn options(&self, kv: &[(&str, &str)]) {
        let kv: Vec<String> = kv.iter().map(|(k, v)| format!("\"{k}\":{v}")).collect();
        let json = format!(
            "{{\"pluginConfigs\":{{\"{}@m\":{{\"options\":{{{}}}}}}}}}",
            self.brand(),
            kv.join(",")
        );
        put(&self.dir.join("w").join("home/.claude/settings.json"), json);
    }

    /// `queue_cmd` is the program `q`, then `more`.
    fn with_q(&self, more: &[(&str, &str)]) {
        let q = format!("\"{}\"", self.dir.join("bin/q").display());
        let mut kv = vec![("queue_cmd", q.as_str())];
        kv.extend(more);
        self.options(&kv);
    }

    /// `w` anew, with the queue program set.
    fn fresh(&self) {
        let w = self.dir.join("w");
        let _ = std::fs::remove_dir_all(&w);
        std::fs::create_dir_all(w.join("home")).unwrap();
        self.with_q(&[]);
    }

    fn command(&self, side: Side, c: &Call) -> Command {
        let w = self.dir.join("w");
        let mut words: Vec<OsString> = match side {
            Side::Native => vec![STORE.into()],
            Side::Perl => vec!["perl".into(), self.perl.clone().into()],
        };
        if c.torn {
            words.splice(0..0, ["perl", "-e", TORN, "--"].map(OsString::from));
        }
        let mut cmd = Command::new(&words[0]);
        cmd.args(&words[1..]);
        for a in &c.args {
            // ROOT and LOG stand for folders of `w`
            let word = match (a.strip_prefix(b"ROOT"), a.as_slice()) {
                (Some(end), _) => [w.join("h").as_os_str().as_bytes(), end].concat(),
                (_, b"LOG") => w.join("logs").into_os_string().into_vec(),
                _ => a.clone(),
            };
            cmd.arg(OsString::from_vec(word));
        }
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", w.join("home"))
            .env("TZ", "Europe/Berlin")
            .env("STORE_PLUGIN_ROOT", self.stage())
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", "2026-10-21T14:05:12.345+03:00")
            .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026")
            .env("STORE_TEST_TRACE", w.join("trace"))
            .env("Q_DIR", &w)
            .envs((side == Side::Native && !self.hand_over).then_some(("STORE_HELPER", "perl")))
            .envs(c.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&w)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    fn run(&self, side: Side, c: &Call) -> Left {
        let w = self.dir.join("w");
        if let Some(f) = &c.before {
            f(&w);
        }
        let mut child = self.command(side, c).spawn().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let (stdin, torn) = (c.stdin.clone(), c.torn);
        // a call that ends without reading it closes the pipe
        let t = std::thread::spawn(move || {
            let _ = pipe.write_all(&stdin);
            torn.then_some(pipe)
        });
        let o = child.wait_with_output().unwrap();
        drop(t.join().unwrap());
        self.left(o)
    }

    /// How much of its stdin, a file, the call took: the child shares this process's offset.
    fn taken(&self, side: Side, c: &Call) -> u64 {
        let (mut file, same) = shared_file(&self.dir.join("stdin"), &c.stdin);
        let mut cmd = self.command(side, c);
        let o = cmd.stdin(same).spawn().unwrap().wait_with_output();
        o.unwrap();
        file.stream_position().unwrap()
    }

    /// The call with an open stdin that gives nothing: what it left when it ended within `limit`
    /// seconds all the same. Else the bytes come then, and it is None.
    fn unread(&self, side: Side, c: &Call, limit: u64) -> Option<Left> {
        let mut child = self.command(side, c).spawn().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let done = output_of(child);
        let o = done.recv_timeout(Duration::from_secs(limit)).ok();
        if o.is_none() {
            let _ = pipe.write_all(&c.stdin);
            drop(pipe);
            done.recv_timeout(Duration::from_secs(120))
                .expect("it ends with its stdin");
        }
        o.map(|o| self.left(o))
    }

    fn left(&self, o: Output) -> Left {
        let w = self.dir.join("w");
        let mut left = Vec::new();
        files(&w, &w, &mut left);
        Left {
            exit: o.status.code().unwrap_or(-1),
            out: o.stdout,
            err: o.stderr,
            files: left,
        }
    }

    fn all(&self, side: Side, calls: &[Call], tree: &dyn Fn(&Bench)) -> Vec<Left> {
        self.fresh();
        tree(self);
        calls.iter().map(|c| self.run(side, c)).collect()
    }

    /// The calls that differ, and the native side's answers.
    fn compare(&self, calls: &[Call], tree: &dyn Fn(&Bench)) -> (Vec<String>, Vec<Left>) {
        let p = self.all(Side::Perl, calls, tree);
        let n = self.all(Side::Native, calls, tree);
        let mut bad = Vec::new();
        for (i, (n, p)) in n.iter().zip(&p).enumerate() {
            if n != p {
                bad.push(differs(i, &calls[i], n, p));
            }
        }
        (bad, n)
    }

    fn same(&self, calls: &[Call], tree: &dyn Fn(&Bench)) -> Vec<Left> {
        let (bad, n) = self.compare(calls, tree);
        assert!(
            bad.is_empty(),
            "{} of {} calls differ\n{}",
            bad.len(),
            calls.len(),
            bad[..bad.len().min(6)].join("\n")
        );
        n
    }
}

fn differs(i: usize, c: &Call, n: &Left, p: &Left) -> String {
    let show = |b: &[u8]| -> String { String::from_utf8_lossy(b).chars().take(500).collect() };
    let mut s = format!(
        "call {i}: {:?} < {}\n",
        c.args.iter().map(|a| show(a)).collect::<Vec<_>>(),
        show(&c.stdin)
    );
    for (what, n, p) in [("stdout", &n.out, &p.out), ("stderr", &n.err, &p.err)] {
        if n != p {
            s.push_str(&format!(
                "  {what}\n    native {}\n    perl   {}\n",
                show(n),
                show(p)
            ));
        }
    }
    if n.exit != p.exit {
        s.push_str(&format!("  exit native {} perl {}\n", n.exit, p.exit));
    }
    for (who, a, b) in [("native", n, p), ("perl", p, n)] {
        for f in a.files.iter().filter(|f| !b.files.contains(f)).take(4) {
            let end = &f.2[f.2.len().saturating_sub(500)..];
            s.push_str(&format!(
                "  {who} alone: {} {:o} ..{}\n",
                f.0,
                f.1,
                show(end)
            ));
        }
    }
    s
}

fn none(_: &Bench) {}

/// A JSON text.
fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => o.extend(['\\', c]),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// An open question.
fn open(q: &str) -> String {
    format!(
        r#"{{"question":{},"kind":"open","blocks":"the fix"}}"#,
        js(q)
    )
}

/// A choice of two labels, the first recommended.
fn choose(q: &str, a: &str, b: &str) -> String {
    format!(
        r#"{{"question":{},"kind":"choice","blocks":"the fix","options":[{{"label":{},"description":"d1","recommended":true}},{{"label":{},"description":"d2"}}]}}"#,
        js(q),
        js(a),
        js(b)
    )
}

// ------------------------------------------------------------------ queue-add

#[test]
fn a_question_is_queued_and_found_again() {
    let b = Bench::new("normal");
    let q = choose("Should the window be 30 s or 60 s?", "30 s", "60 s");
    let pin = |to: &'static str| {
        move |w: &Path| {
            let f = format!("h/.sessions/{SID}.json");
            put(&w.join(f), format!("{{\"bucket\":{to}}}"));
        }
    };
    let mut calls = vec![
        add(&q).says(QUEUED, 0),
        // from the ledger: the program is not asked
        add(&q).says(QUEUED, 0),
        add(choose("should  the\twindow be 30 s or 60 s? ", "30 s", "60 s")).says(QUEUED, 0),
        // another label, another question
        add(choose("Should the window be 30 s or 60 s?", "30 s", "61 s")).says(QUEUED, 0),
        add(open("Q1?"))
            .says(r#"{"status":"exists","id":"p/02"}"#, 0)
            .env("STORE_ORIG_PERL5LIB", "/x/lib")
            .env("STORE_ORIG_PERLLIB", ""),
        // the lane's name from the session's pin
        add(open("Q2?")).says(QUEUED, 0).before(pin(r#""repo/LAB 123.x""#)),
        add(open("Q3?")).says(QUEUED, 0).before(pin("\"repo/caf\u{e9} \u{212a}\"")),
        add(open("Q4?")).says(QUEUED, 0).before(pin(r#"{"path":"repo/--"}"#)),
        add(open("Q5?")).says(QUEUED, 0).before(pin(r#""../x""#)),
        add(open("Q6?")).says(QUEUED, 0).before(pin("7")),
        // every field
        add(r#"{"question":"All?","kind":"approval","context":"some words","blocks":"b","extra":1,
            "recommendation_none_reason":"none is better","options":[{"label":"a","description":"b","long_term":true,"x":2},
            {"label":"c","description":"d","recommended":false},{"label":3,"description":4.50}]}"#)
        .says(QUEUED, 0),
        add("{\"question\":\"Numbers?\",\"kind\":\"open\",\"blocks\":12,\"context\":-0.5e-3,\"options\":[]}")
            .says(QUEUED, 0),
        // no settings flag moves it, the file form reads no stdin
        add("not read").says(QUEUED, 0).more(&[b"--file", b"draft.json"]).before(|w| {
            put(&w.join("draft.json"), open("From a file?"));
        }),
    ];
    // the question as Perl's lc and \s read it, and as its UTF-8 bytes
    for q in [
        "\u{c9}T\u{c9}\u{a0} or\u{3000}\u{2028}\u{130}STANBUL \u{3a3}\u{391}\u{3a3} \u{212a} \u{1e9e}?",
        "\u{a0}x?\u{a0}",
        "tab\there\nand there?\n",
        "\u{1f600} \u{10400}?",
        "del \u{7f} ls \u{2028} q\"b\\?",
    ] {
        calls.push(add(choose(q, "\u{e9}", "\u{3a3} x")).says(QUEUED, 0));
        calls.push(add(open(q)).says(QUEUED, 0));
    }
    // byte strings: escapes below U+0100 in an ASCII text, and a text that is not UTF-8
    for d in [
        &br#"{"question":"CAF\u00c9 \u00a0 X?","kind":"open","blocks":"\u00e9"}"#[..],
        br#"{"question":"CAF\u00c9 \u00a0 Y?","kind":"open","blocks":"\u2603 \ud83d\ude00 \ud800"}"#,
        br#"{"question":"caf\u00e9 y?","kind":"choice","blocks":"b","options":[{"label":"\u2603","description":"d","recommended":true},{"label":"\u00e9","description":"d"}]}"#,
        b"{\"question\":\"CAF\xc9 \xa0?\",\"kind\":\"open\",\"blocks\":\"\xe9\"}",
        b"{\"question\":\"\xc3\xa9 z?\",\"kind\":\"open\",\"blocks\":\"\xe9\"}",
    ] {
        calls.push(add(d).says(QUEUED, 0));
    }
    let n = b.same(&calls, &none);
    let said = |i: usize| n[i].out();
    assert_eq!(said(0), "QUEUED p/01\n");
    assert_eq!(
        (said(1), said(2)),
        ("EXISTS p/01\n".into(), "EXISTS p/01\n".into())
    );
    assert_eq!(
        (said(3), said(4)),
        ("QUEUED p/01\n".into(), "EXISTS p/02\n".into())
    );
    let last = n.last().unwrap();
    let calls_of = last.file("calls").unwrap();
    assert_eq!(
        calls_of.matches("<add>\n<--json>\n<--session>\n").count(),
        calls.len() - 2
    );
    assert!(calls_of.contains("<--lane-name>\n<lab-123-x>\nlib=unset|unset\n"));
    assert!(calls_of.contains("lib=/x/lib|unset\n"));
    assert!(calls_of.contains("<--lane-name>\n<caf>\n"));
    // content-free: neither the question nor the program's answer beyond the id
    assert!(!last.file(LEDGER).unwrap().contains("window"));
    assert!(!last.file(ROWS).unwrap().contains("window"));
    assert_eq!(
        last.file("trace").unwrap().matches("queue_cmd").count(),
        calls.len() - 2
    );
}

#[test]
fn a_usage_error_is_one_line_and_exit_0() {
    let b = Bench::new("usage");
    let head = ["queue-add", "--sid", SID, "--nonce", NONCE];
    let with = |more: &[&str]| {
        let mut c = call(&[&head[..], &["--root", "ROOT"], more].concat());
        c.stdin = open("Q?").into_bytes();
        c.says(QUEUED, 0)
    };
    let mut calls = vec![
        call(&["queue-add"]),
        call(&["queue-add", "--sid"]),
        call(&["queue-add", "--sid", SID]),
        call(&["queue-add", "--nonce", NONCE]),
        call(&["queue-add", "--sid", SID, "--nonce"]),
        with(&["--zz", "1"]),
        with(&["--file"]),
        with(&["--file", ""]),
        with(&["--file", "none"]),
        with(&["--file", "home"]),
        with(&["--queue-cmd", "/bin/echo"]),
    ];
    for sid in [
        "", " ", "a/b", "-x", "\u{e9}", "$X", "unknown", "smoke", "anon-1", "CLAUDE_X",
    ] {
        calls.push(call(&[
            "queue-add",
            "--root",
            "ROOT",
            "--sid",
            sid,
            "--nonce",
            NONCE,
        ]));
    }
    for nonce in ["", "1a2b3c4", "1a2b3c4dd", "1A2B3C4D", "1a2b3c4g"] {
        calls.push(call(&[
            "queue-add",
            "--root",
            "ROOT",
            "--sid",
            SID,
            "--nonce",
            nonce,
        ]));
    }
    calls.push(with(&[]).more(&[b"--file", b"no\xffutf"]).before(|w| {
        // where the file system takes no such name both sides miss it
        let _ = std::fs::write(w.join(OsStr::from_bytes(b"no\xffutf")), open("Bytes?"));
    }));
    let n = b.same(&calls, &none);
    assert!(n.iter().all(|l| l.exit == 0 && l.err.is_empty()));
    let usage = "NOT QUEUED (invalid): usage queue-add --sid S --nonce N [--file F]; keep it in Questions\n";
    assert_eq!(n[0].out(), usage);
    assert_eq!(n[17].out(), "NOT QUEUED (error): keep it in Questions\n");

    // PF-2 and PF-3: the native helper refuses what Perl takes, the same way, and writes nothing
    b.fresh();
    let line = format!("{SID}\n");
    let refused = [
        call(&[
            "queue-add",
            "--sid",
            &line,
            "--nonce",
            NONCE,
            "--root",
            "ROOT",
        ]),
        call(&[
            "queue-add",
            "--sid",
            SID,
            "--nonce",
            "1a2b3c4d\n",
            "--root",
            "ROOT",
        ]),
        with(&["later"]),
        with(&["--", "later"]),
        with(&["--file="]),
        with(&["--file", "x\n"]),
    ];
    for c in &refused {
        let l = b.run(Side::Native, c);
        assert_eq!(
            (l.exit, l.out(), l.err.as_slice()),
            (0, usage.to_string(), &b""[..])
        );
        assert!(!b.dir.join("w/h").exists() && !b.dir.join("w/calls").exists());
    }
}

#[test]
fn a_draft_is_bounded_as_perl_bounds_it() {
    let b = Bench::new("bounds");
    let opts =
        |l: &str| format!(r#"{{"question":"Q?","kind":"choice","blocks":"b","options":{l}}}"#);
    let two = |a: &str| {
        opts(&format!(
            r#"[{{"label":"a","description":"b",{a}}},{{"label":"c","description":"d"}}]"#
        ))
    };
    let field = |f: &str| format!(r#"{{"question":"Q?","kind":"open","blocks":"b",{f}}}"#);
    let pick = |f: &str| {
        format!(
            r#"{{"question":"Q?","kind":"choice","blocks":"b",{f},"options":[{{"label":"a","description":"b","recommended":true}},{{"label":"c","description":"d"}}]}}"#
        )
    };
    let no_pick = |f: &str| {
        format!(
            r#"{{"question":"Q?","kind":"choice","blocks":"b",{f},"options":[{{"label":"a","description":"b"}},{{"label":"c","description":"d"}}]}}"#
        )
    };
    let q = |v: &str| format!(r#"{{"question":{v},"kind":"open","blocks":"b"}}"#);
    let n = |c: &str, n: usize| js(&c.repeat(n));
    let mut drafts: Vec<String> = [
        "",
        " ",
        "x",
        "null",
        "true",
        "1",
        "[]",
        "{}",
        "\"Q?\"",
        "{\"question\":\"Q?\"",
        "{\"question\":\"Q?\"} x",
        r#"{"question":"Q?"}"#,
        r#"{"question":"Q?","kind":"open"}"#,
        r#"{"question":"Q?","kind":"Open","blocks":"b"}"#,
        r#"{"question":"Q?","kind":["open"],"blocks":"b"}"#,
        r#"{"question":"Q?","kind":true,"blocks":"b"}"#,
        r#"{"question":"Q?","kind":"open","blocks":" \t"}"#,
        r#"{"question":"Q?","kind":"open","blocks":{}}"#,
        r#"{"question":"Q?","kind":"open","blocks":false}"#,
        r#"{"question":"Q?","question":"no","kind":"open","blocks":"b"}"#,
    ]
    .map(String::from)
    .into();
    drafts.extend(
        [
            "null",
            "5",
            "true",
            "\"Q\"",
            "\"?x\"",
            "\" ? \\n\"",
            "[\"Q?\"]",
            "\"?\"",
            "\"?\\u00a0\"",
            "\"?\\u3000\"",
        ]
        .map(q),
    );
    // sizes: at the cap and one byte past it, by bytes and not characters
    for (c, len) in [("x", 599), ("x", 600), ("\u{e9}", 299), ("\u{e9}", 300)] {
        drafts.push(q(&js(&format!("{}?", c.repeat(len)))));
    }
    for (key, max) in [
        ("blocks", 200),
        ("context", 400),
        ("recommendation_none_reason", 200),
    ] {
        for (c, len) in [
            ("x", max),
            ("x", max + 1),
            ("\u{e9}", max / 2),
            ("\u{e9}", max / 2 + 1),
        ] {
            drafts.push(field(&format!("\"{key}\":{}", n(c, len))));
        }
    }
    for (l, d) in [(40, 300), (41, 1), (1, 301)] {
        drafts.push(opts(&format!(
            r#"[{{"label":"a","description":"b","recommended":true}},{{"label":{},"description":{}}}]"#,
            n("y", l),
            n("z", d)
        )));
    }
    for v in ["null", "\"\"", "\" \"", "5", "true", "{}", "\"c\""] {
        drafts.push(field(&format!("\"context\":{v}")));
        drafts.push(field(&format!("\"options\":{v}")));
        for form in [&field as &dyn Fn(&str) -> String, &pick, &no_pick] {
            drafts.push(form(&format!("\"recommendation_none_reason\":{v}")));
        }
    }
    drafts.push(field("\"options\":[1]"));
    drafts.push(opts("[]"));
    drafts.push(opts("null"));
    drafts.push(opts(r#"{"label":"a"}"#));
    drafts.push(opts(
        r#"[{"label":"a","description":"b","recommended":true}]"#,
    ));
    for k in [4, 5] {
        let one = r#"{"label":"a","description":"b"}"#;
        drafts.push(format!(
            r#"{{"question":"Q?","kind":"approval","blocks":"b","recommendation_none_reason":"r","options":[{}]}}"#,
            vec![one; k].join(",")
        ));
    }
    drafts.push(opts(r#"[1,{"label":"a","description":"b"}]"#));
    drafts.push(opts(r#"[{"label":"a"},{"label":"a","description":"b"}]"#));
    drafts.push(opts(
        r#"[{"label":["a"],"description":"b"},{"label":"a","description":"b"}]"#,
    ));
    drafts.push(opts(
        r#"[{"label":"a","description":" "},{"label":"a","description":"b"}]"#,
    ));
    drafts.push(opts(
        r#"[{"label":"a","description":"b","recommended":true},{"label":"a","description":"b","recommended":true}]"#,
    ));
    for v in ["1", "0", "\"true\"", "\"\"", "null", "[]", "false"] {
        drafts.push(two(&format!("\"recommended\":{v}")));
        drafts.push(two(&format!("\"recommended\":true,\"long_term\":{v}")));
        // a blank reason goes when Perl reads the flag as true, whatever check says of it next
        drafts.push(format!(
            r#"{{"question":"Q?","kind":"choice","blocks":"b","recommendation_none_reason":" ","options":[{{"label":"a","description":"b","recommended":{v}}},{{"label":"c","description":"d"}}]}}"#
        ));
    }
    // the draft's own size: as read, and as sent (an escape is longer than its character)
    let pad = open("Q?");
    for size in [4096, 4097, 9000] {
        drafts.push(format!("{pad}{}", " ".repeat(size - pad.len())));
    }
    let del = "\u{7f}".repeat(290);
    drafts.push(format!(
        r#"{{"question":"{del}{del}?","kind":"choice","blocks":"b","options":[{{"label":"a","description":"{del}","recommended":true}},{{"label":"c","description":"{del}"}}]}}"#
    ));
    let calls: Vec<Call> = drafts.iter().map(|d| add(d).says("", 3)).collect();
    let left = b.same(&calls, &none);
    let rules: std::collections::BTreeSet<String> = left
        .iter()
        .filter_map(|l| {
            l.out()
                .strip_prefix("NOT QUEUED (invalid): ")
                .map(String::from)
        })
        .map(|l| l.trim_end_matches("; keep it in Questions\n").to_string())
        .collect();
    let want = [
        "blocks",
        "blocks-size",
        "context",
        "draft-size",
        "kind",
        "not-an-object",
        "option",
        "option-flags",
        "option-size",
        "options",
        "options-on-open",
        "question",
        "question-size",
        "recommendation_none_reason",
        "recommended",
    ];
    assert_eq!(rules.iter().map(String::as_str).collect::<Vec<_>>(), want);
    assert_eq!(
        left.last().unwrap().out(),
        "NOT QUEUED (invalid): draft-size; keep it in Questions\n"
    );
}

/// Made at run time, so no file of the repo holds a token's shape.
fn token() -> String {
    ["gh", "p_", &"A1b2C3d4E5".repeat(4)].concat()
}

/// A draft with `t` in one of its texts.
fn placed(at: usize, t: &str) -> String {
    let p = |i: usize, own: &str| {
        js(&if i == at {
            format!("{own} {t}")
        } else {
            own.to_string()
        })
    };
    let q = if at == 0 {
        js(&format!("Is it {t} ?"))
    } else {
        js("Is it?")
    };
    format!(
        r#"{{"question":{q},"kind":"choice","blocks":{},"context":{},"recommendation_none_reason":{},"options":[{{"label":{},"description":{}}},{{"label":"n{at}","description":{}}}]}}"#,
        p(1, "b"),
        p(2, "c"),
        p(3, "r"),
        p(4, "l"),
        p(5, "d"),
        p(6, "e")
    )
}

#[test]
fn a_secret_never_leaves_the_draft() {
    let b = Bench::new("secret");
    let hard = token();
    let warn = "hunter2hunter2";
    let kv = format!("password={warn}");
    let mut calls = Vec::new();
    for at in 0..7 {
        // a label of 40 bytes cannot hold the token: the size refuses it first
        calls.push(add(placed(at, &hard)).says(QUEUED, 0));
        calls.push(add(placed(at, &kv)).says(QUEUED, 0));
    }
    // a mark that takes the closing `?`, one longer than its text's cap, and a whole-text one
    let ends = |q: &str| add(open(q)).says(QUEUED, 0);
    calls.push(ends("Keep SECRET=from_vault?"));
    calls.push(ends("Keep SECRET=from_vault? \u{a0}"));
    calls.push(ends(&format!("\u{e9} {kv}?")));
    calls.push(ends(&format!("{} {kv}?", "x".repeat(574))));
    calls.push(add(choose("Which?", "token=abcdefgh", "b")).says(QUEUED, 0));
    calls.push(add(choose("Which?", "a token=abcdefghijklmnopqr", "b")).says(QUEUED, 0));
    calls.push(ends(&format!("{hard} and {kv}?")));
    calls.push(add(open("Both?").replace("the fix", &format!("{kv} {hard}"))).says(QUEUED, 0));
    let n = b.same(&calls, &none);
    for (i, l) in n.iter().enumerate() {
        assert!(!l.holds(&hard) && !l.holds(warn), "call {i}");
        assert_eq!((l.exit, l.err.len()), (0, 0));
    }
    let refused = "NOT QUEUED (secret): github-token; keep it in Questions\n";
    let hits = n.iter().filter(|l| l.out() == refused).count();
    assert_eq!(hits, 8, "{:?}", n.iter().map(Left::out).collect::<Vec<_>>());
    let sent = n.last().unwrap().file("sent").unwrap();
    assert!(sent.contains("[redacted:key-value]?"), "{sent}");
}

/// The shipped spec on the stage, with these rules before its own.
fn spec_with(b: &Bench, rules: &str) {
    let spec = std::fs::read_to_string(repo().join("plugin/assets/handoff-spec.json")).unwrap();
    let key = "\"secret_rules\": [";
    assert_eq!(spec.matches(key).count(), 1);
    let f = b.stage().join("assets/handoff-spec.json");
    put(&f, spec.replace(key, &format!("{key}{rules},")));
}

/// A rule of a damaged spec holds for a draft whatever its id is.
#[test]
fn a_rule_holds_whatever_its_id_is() {
    let b = Bench::new("ids");
    let ids = [
        "true",
        "false",
        "5",
        "1.50",
        "0",
        "\"\"",
        "\"\u{e9}\"",
        "\"\\u00e9\"",
        "\"\\u2603\"",
    ];
    let rule = |id: &str, class: &str, re: &str| {
        format!("{{\"id\":{id},\"class\":\"{class}\",\"re\":\"{re}\"}}")
    };
    let rules: Vec<String> = ids
        .iter()
        .enumerate()
        .flat_map(|(i, id)| {
            let hard = rule(id, "HARD", &format!("zebra{i}"));
            [hard, rule(id, "WARN", &format!("okapi{i}"))]
        })
        .collect();
    spec_with(&b, &rules.join(","));
    let asks = |x: &str| add(open(&format!("Is \u{e9} {x} it?"))).says(QUEUED, 0);
    let calls: Vec<Call> = (0..ids.len())
        .flat_map(|i| [asks(&format!("zebra{i}")), asks(&format!("okapi{i}"))])
        .collect();
    let n = b.same(&calls, &none);
    for l in &n {
        assert!(!l.holds("zebra") && !l.holds("okapi"), "{l:?}");
    }
    assert_eq!(
        n[0].out(),
        "NOT QUEUED (secret): true; keep it in Questions\n"
    );
    // Perl leaves a rule with no id out: here a HARD one never is
    let rules = [rule("null", "HARD", "zebra"), rule("null", "WARN", "okapi")];
    spec_with(&b, &rules.join(","));
    let n = b.all(Side::Native, &[asks("zebra"), asks("okapi")], &none);
    assert!(!n[1].holds("zebra") && n[0].file("sent").is_none());
    assert_eq!(
        n[0].out(),
        "NOT QUEUED (secret): no-id; keep it in Questions\n"
    );
    assert!(!n[1].file("sent").unwrap().contains("[redacted:no-id]"));
}

/// A rule whose id is a list or an object has an address for a name in Perl, which can make a draft
/// too long: the call is Perl's, and with no Perl nothing is sent.
#[test]
fn a_rule_with_no_text_for_an_id_makes_the_call_perls() {
    let mut b = Bench::new("nameless");
    let long = |word: &str| add(open(&format!("{} {word}?", "a".repeat(577)))).says(QUEUED, 0);
    let big = "NOT QUEUED (invalid): question-size; keep it in Questions\n";
    for id in ["[]", "{\"a\":1}"] {
        // each class alone: either one is enough
        for (class, re, word) in [("WARN", "x", "x"), ("HARD", "zebra", "zebra")] {
            let rule = format!("{{\"id\":{id},\"class\":\"{class}\",\"re\":\"{re}\"}}");
            spec_with(&b, &rule);
            let calls = [long(word), long("y")];
            b.hand_over = false;
            for l in b.all(Side::Native, &calls, &none) {
                assert_eq!((l.exit, l.out()), (3, "REFUSED: helper-runtime\n".into()));
                assert!(l.file("calls").is_none() && l.file(ROWS).is_none());
            }
            b.hand_over = true;
            let n = b.all(Side::Native, &calls, &none);
            let out = n[0].out();
            if class == "WARN" {
                assert_eq!(out, big);
            } else {
                assert!(out.starts_with("NOT QUEUED (secret): "), "{out}");
                assert!(!out.contains("(0x0)"), "{out}");
            }
            assert!(n[0].file("calls").is_none());
            assert_eq!(n[1].out(), "QUEUED p/01\n");
        }
    }
    // the call is handed over before the roots are checked: git is asked once, by Perl
    spec_with(&b, r#"{"id":[],"class":"WARN","re":"zebra"}"#);
    let logs = b.dir.join("w/g/logs");
    let tree = |b: &Bench| {
        git_init(&b.dir.join("w/g"));
        put(&b.dir.join("w/g/.gitignore"), "logs/\n");
        std::fs::create_dir_all(b.dir.join("w/g/logs")).unwrap();
    };
    let ask = add(open("Q?")).says(QUEUED, 0);
    let n = b.same(
        &[ask.more(&[b"--log-dir", logs.as_os_str().as_bytes()])],
        &tree,
    );
    assert_eq!(n[0].out(), "QUEUED p/01\n");
    assert!(n[0].file("trace").unwrap().contains("git"));
}

/// A threshold that is no number, in any of Perl's spellings, asks for no entropy.
#[test]
fn a_threshold_that_is_no_number_holds_every_match() {
    let b = Bench::new("threshold");
    // each with a letter of its own, whose run has no entropy; past the last one no text has any
    let forms = [
        ("q", "1.#QNAN"),
        ("w", "1.#IND"),
        ("z", "qNaN"),
        ("k", "-sNaN"),
        ("j", "1#nan(7)"),
        ("v", "nanq"),
        ("y", "1.#INF"),
    ];
    let rule = |(c, form): (&str, &str)| {
        format!(
            "{{\"id\":\"r-{c}\",\"class\":\"HARD\",\"re\":\"{c}{c}+\",\"min_entropy\":\"{form}\"}}"
        )
    };
    spec_with(&b, &forms.map(rule).join(","));
    let ask = |(c, _): (&str, &str)| add(open(&format!("{}?", c.repeat(4)))).says(QUEUED, 0);
    let calls = forms.map(ask);
    let n = b.same(&calls, &none);
    let held = |l: &Left| l.out().starts_with("NOT QUEUED (secret)");
    let held: Vec<bool> = n.iter().map(held).collect();
    assert_eq!(held, [true, true, true, true, true, true, false]);
}

/// The user's own rules: a hit of each class, a rule that never answers, a number as a text.
#[test]
fn the_users_secret_rules_hold_for_a_draft() {
    let b = Bench::new("user-rules");
    let set = |rules: &'static str| {
        let q = b.dir.join("bin/q");
        let name = b.brand();
        move |w: &Path| {
            let json = format!(
                "{{\"pluginConfigs\":{{\"{name}@m\":{{\"options\":{{\"queue_cmd\":\"{}\",\"secret_extra_rules\":{}}}}}}}}}",
                q.display(),
                js(rules)
            );
            put(&w.join("home/.claude/settings.json"), json);
        }
    };
    let plain = "HARD:acme-[0-9]+;WARN:zed[a-z]+;WARN:^[0-9]+\\z";
    let calls = [
        add(open("Is acme-77 it?"))
            .says(QUEUED, 0)
            .before(set(plain)),
        add(open("Is zedword it?")).says(QUEUED, 0),
        add(r#"{"question":"Number?","kind":"open","blocks":4711}"#).says(QUEUED, 0),
        add(open("Clean?")).says(QUEUED, 0),
    ];
    let n = b.same(&calls, &none);
    let out: Vec<String> = n.iter().map(Left::out).collect();
    assert_eq!(
        out[0],
        "NOT QUEUED (secret): user-hard-1; keep it in Questions\n"
    );
    let sent = n[3].file("sent").unwrap();
    assert!(!sent.contains("4711") && !sent.contains("zedword"));
}

#[test]
fn the_programs_answers_match() {
    let b = Bench::new("replies");
    let long = |n: usize| format!(r#"{{"status":"queued","id":"{}"}}"#, "i".repeat(n));
    let replies: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"\n \n".to_vec(),
        b"no json".to_vec(),
        b"[]".to_vec(),
        b"{}".to_vec(),
        format!("\n  \n{QUEUED}\nmore").into_bytes(),
        format!("note\n{QUEUED}").into_bytes(),
        format!("\u{a0}\n{QUEUED}").into_bytes(),
        format!("{QUEUED} \u{e9}").into_bytes(),
        br#"{"status":"queued"}"#.to_vec(),
        br#"{"status":"queued","id":null}"#.to_vec(),
        br#"{"status":"queued","id":""}"#.to_vec(),
        br#"{"status":"queued","id":"a b"}"#.to_vec(),
        br#"{"status":"queued","id":"a\n"}"#.to_vec(),
        br#"{"status":"queued","id":true}"#.to_vec(),
        br#"{"status":"queued","id":["a"]}"#.to_vec(),
        br#"{"status":"queued","id":7}"#.to_vec(),
        br#"{"status":"queued","id":1.50}"#.to_vec(),
        br#"{"status":"queued","id":1e30}"#.to_vec(),
        br#"{"status":"queued","id":"\u00e9"}"#.to_vec(),
        br#"{"status":"queued\n","id":"a"}"#.to_vec(),
        br#"{"status":"held","id":"a"}"#.to_vec(),
        br#"{"status":["queued"],"id":"a"}"#.to_vec(),
        "{\"status\":\"exists\",\"id\":\"A.b_c:d/e-f\",\"x\":\"\u{e9}\"}".into(),
        b"{\"status\":\"exists\",\"id\":\"x\",\"x\":\"\xe9\"}".to_vec(),
        long(128).into_bytes(),
        long(129).into_bytes(),
    ];
    let mut calls = Vec::new();
    for (i, r) in replies.iter().enumerate() {
        calls.push(add(open(&format!("Reply {i}?"))).says(r, 0));
    }
    let ask = |i: usize| add(open(&format!("Exit {i}?")));
    for exit in [1, 3, 4, 5, 6, 7, 126, 127, 255] {
        calls.push(ask(exit as usize).says(QUEUED, exit));
    }
    calls.push(ask(1000).says("x\nREFUSED: y", 2));
    calls.push(ask(1001).says("REFUSED: y", 2));
    calls.push(ask(1002).env("Q_KILL", "1"));
    calls.push(ask(1003).env("Q_SLEEP", "30"));
    let n = b.same(&calls, &none);
    let out: Vec<String> = n.iter().map(Left::out).collect();
    assert_eq!(out[5], "QUEUED p/01\n");
    assert_eq!(out[16], "QUEUED 7\n");
    assert_eq!(
        out.last().unwrap(),
        "NOT QUEUED (timeout): keep it in Questions\n"
    );
    let words = ["held", "no-lane", "invalid", "error", "timeout"];
    for w in words {
        assert!(
            out.iter()
                .any(|o| *o == format!("NOT QUEUED ({w}): keep it in Questions\n")),
            "{w}"
        );
    }
}

/// The program itself: none, one that cannot run, one with no `#!` line, a path outside ASCII.
#[test]
fn the_configured_program_is_checked_as_perl_checks_it() {
    let b = Bench::new("program");
    b.program("plain", PROGRAM, 0o644);
    b.program("other", PROGRAM, 0o611);
    b.program("no-line", PROGRAM.split_once('\n').unwrap().1, 0o755);
    b.program("bad-line", "#!/none/such\n", 0o755);
    b.program("caf\u{e9} q", PROGRAM, 0o755);
    symlink(b.dir.join("bin/q"), b.dir.join("bin/link")).unwrap();
    symlink(b.dir.join("bin/none"), b.dir.join("bin/broken")).unwrap();
    let at = |name: &str| js(&b.dir.join("bin").join(name).display().to_string());
    let values = [
        "\"\"".to_string(),
        "null".into(),
        "5".into(),
        "\" \"".into(),
        at(""),
        at("none"),
        at("plain"),
        at("other"),
        at("no-line"),
        at("bad-line"),
        at("caf\u{e9} q"),
        at("link"),
        at("broken"),
        "\"q\"".into(),
        "\"rel/q\"".into(),
        "\"~/q\"".into(),
    ];
    let mut calls = Vec::new();
    for (i, v) in values.iter().enumerate() {
        let (v, name) = (v.clone(), b.brand());
        let set = move |w: &Path| {
            let json = format!(
                "{{\"pluginConfigs\":{{\"{name}@m\":{{\"options\":{{\"queue_cmd\":{v}}}}}}}}}"
            );
            put(&w.join("home/.claude/settings.json"), json);
            for to in ["q", "rel/q", "home/q"] {
                put(&w.join(to), PROGRAM);
                mode(&w.join(to), 0o755);
            }
        };
        calls.push(add(open(&format!("P {i}?"))).says(QUEUED, 0).before(set));
    }
    let n = b.same(&calls, &none);
    assert_eq!(n[0].out(), "NOT QUEUED (off): keep it in Questions\n");
    assert_eq!(n[6].out(), "NOT QUEUED (off): keep it in Questions\n");
    assert_eq!(n[8].out(), "QUEUED p/01\n");
    assert_eq!(n[9].out(), "NOT QUEUED (error): keep it in Questions\n");
    assert_eq!(n[10].out(), "QUEUED p/01\n");
}

/// Changes a file's text.
fn edit(name: &'static str, f: impl Fn(String) -> String + 'static) -> impl Fn(&Path) + 'static {
    move |w: &Path| {
        let p = w.join(name);
        let t = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, f(t)).unwrap();
    }
}

#[test]
fn a_damaged_or_old_ledger_reads_as_in_perl() {
    let b = Bench::new("ledger");
    let ask = || add(open("Same?")).says(QUEUED, 0);
    // the first row is this question's; `x` puts another id or result in its place
    let row = |from: &'static str, to: &'static str| edit(LEDGER, move |t| t.replace(from, to));
    let id = |to: &'static str| {
        edit(LEDGER, move |t| {
            let first = t.lines().next().unwrap();
            let from = first.find("\"id\":").unwrap() + 5;
            let end = from + first[from..].find(",\"ts\"").unwrap();
            format!("{}{to}{}\n", &first[..from], &first[end..])
        })
    };
    let mut calls = vec![ask(), ask()];
    for to in [
        "7",
        "1.50",
        "true",
        "\"\"",
        "\"a\\nb\"",
        "\"\u{e9}\"",
        "\"\\u00e9\"",
        "null",
        "\"p/01\"",
    ] {
        calls.push(ask().before(id(to)));
    }
    // the last matching row wins, one without an id too
    calls.push(ask().before(edit(LEDGER, |t| {
        let l = t.lines().next().unwrap().to_string();
        format!("{l}\n{}\n", l.replace("p/01", "p/09"))
    })));
    calls.push(ask().before(edit(LEDGER, |t| {
        let l = t.lines().next().unwrap().to_string();
        format!("{l}\n{}\n", l.replace("\"id\":\"p/01\",", ""))
    })));
    // lines that are none of ours, and a file cut in the middle of a line
    calls.push(ask().before(edit(LEDGER, |t| {
        let l = t.lines().next().unwrap().to_string();
        format!("\n\nnot json\n[]\n5\nnull\n{{\"client_id\":[1],\"result\":{{}}}}\n{l}\n{{\"client_id\":\"ck-")
    })));
    calls.push(ask().before(edit(LEDGER, |t| t[..40].to_string())));
    // the next row was joined to the cut line: neither is read
    calls.push(ask());
    calls.push(ask().before(row("\"queued\"", "\"queued\\n\"")));
    calls.push(ask().before(row("\"queued\\n\"", "\"held\"")));
    calls.push(ask().before(row("\"client_id\"", "\"client\"")));
    calls.push(ask().before(|w| {
        let p = w.join(LEDGER);
        let mut t = b"{\"x\":\"\xe9\"}\n".to_vec();
        t.extend(std::fs::read(&p).unwrap());
        for i in 0..1500 {
            t.extend(
                format!("{{\"client_id\":\"ck-{i:012}\",\"result\":\"queued\",\"id\":\"z\"}}\r\n")
                    .bytes(),
            );
        }
        std::fs::write(&p, t).unwrap();
    }));
    // a folder in its place, a file that cannot be read or written, a session folder that is a file
    calls.push(ask().before(|w| {
        std::fs::remove_file(w.join(LEDGER)).unwrap();
        std::fs::create_dir(w.join(LEDGER)).unwrap();
    }));
    calls.push(ask().before(|w| {
        std::fs::remove_dir(w.join(LEDGER)).unwrap();
        put(&w.join(LEDGER), "");
        mode(&w.join(LEDGER), 0o000);
    }));
    calls.push(ask().before(|w| {
        let d = w.join(LEDGER).parent().unwrap().to_path_buf();
        std::fs::remove_dir_all(&d).unwrap();
        put(&d, "");
    }));
    let n = b.same(&calls, &none);
    let out: Vec<String> = n.iter().map(Left::out).collect();
    assert_eq!(
        out[..5],
        [
            "QUEUED p/01\n",
            "EXISTS p/01\n",
            "EXISTS 7\n",
            "EXISTS 1.5\n",
            "EXISTS true\n"
        ]
    );
    assert_eq!(out[11], "EXISTS p/09\n");
    assert_eq!(out[12], "QUEUED p/01\n");
    assert!(
        out.iter()
            .all(|o| o.starts_with("QUEUED ") || o.starts_with("EXISTS ")),
        "{out:?}"
    );
}

#[test]
fn the_caps_cache_reads_as_in_perl() {
    let b = Bench::new("caps");
    // each asks anew: an `unsupported` row is no hit
    let ask = || add(open("Supported?")).says("usage", 2);
    let entry = |to: &'static str| {
        edit(CAPS, move |t| {
            let end = t[2..].find("\":").unwrap() + 4;
            format!("{}{to}}}\n", &t[..end])
        })
    };
    let mut calls = vec![ask(), ask()];
    for e in [
        // the fixed clock is 2026-10-21T14:05:12.345+03:00: a verdict holds for 24 hours
        r#"{"add":"unsupported","add_ts":"2026-10-20T14:05:13+03:00"}"#,
        r#"{"add":"unsupported","add_ts":"2026-10-20T14:05:12+03:00"}"#,
        r#"{"add":"unsupported","add_ts":"2026-10-20 11:05:13Z"}"#,
        r#"{"add":"unsupported","add_ts":"2026-10-21T12:00:00"}"#,
        r#"{"add":"unsupported","add_ts":"2027-01-01T00:00:00Z\n"}"#,
        r#"{"add":"unsupported"}"#,
        r#"{"add":"unsupported","add_ts":5}"#,
        r#"{"add":"unsupported","add_ts":{}}"#,
        r#"{"add":true,"add_ts":"2027-01-01T00:00:00Z"}"#,
        r#"{"add":["unsupported"],"add_ts":"2027-01-01T00:00:00Z"}"#,
        r#"{"listed":true,"commands":["list","adopt"]}"#,
        r#"{"listed":true,"commands":["list","add"],"other":{"b":1,"a":[1.50,"x",null]}}"#,
        r#"{"listed":true,"commands":null}"#,
        r#"{"listed":true,"commands":"add"}"#,
        r#"{"listed":true,"commands":[["add"],{},true]}"#,
        r#"{"listed":false,"commands":[]}"#,
        r#"{"listed":0}"#,
        r#"{"listed":"0"}"#,
        r#"{"listed":""}"#,
        r#"{"listed":"0.0"}"#,
        r#"{"listed":[]}"#,
        r#"{"commands":["list"]}"#,
        "5",
        "[]",
        "null",
        "{",
    ] {
        calls.push(ask().before(entry(e)));
    }
    for t in [
        "",
        "x",
        "[]",
        "{}",
        "{\"other|1|2\":{\"add\":\"unsupported\"}}",
    ] {
        calls.push(ask().before(move |w| put(&w.join(CAPS), t)));
    }
    // a folder in its place: the verdict cannot be kept
    calls.push(ask().before(|w| {
        std::fs::remove_file(w.join(CAPS)).unwrap();
        put(&w.join(CAPS).join("x"), "");
    }));
    calls.push(ask());
    let n = b.same(&calls, &none);
    assert!(
        n.iter()
            .all(|l| l.out() == "NOT QUEUED (unsupported): keep it in Questions\n")
    );
    let asked = |i: usize| n[i].file("calls").unwrap().matches("<add>").count();
    assert_eq!((asked(0), asked(1), asked(2), asked(3)), (1, 1, 1, 2));
    // no temp file is left beside it
    assert!(
        n.iter()
            .all(|l| l.files.iter().all(|f| !f.0.contains(".tmp-")))
    );

    // a null among the commands: one answer, and this one warning of Perl's own on its stderr
    let null = r#"{"listed":true,"commands":[null]}"#;
    let null = [ask(), ask().before(entry(null))];
    let [mut p, n] = [Side::Perl, Side::Native].map(|side| b.all(side, &null, &none));
    let err = String::from_utf8(std::mem::take(&mut p[1].err)).unwrap();
    let lib = b.stage().join("helper/lib/queue.pm");
    let warning = format!(
        "Use of uninitialized value $_ in string eq at {} line ",
        lib.display()
    );
    let line = err
        .strip_prefix(&warning)
        .and_then(|l| l.strip_suffix(".\n"));
    assert!(
        line.is_some_and(|l| l.bytes().all(|c| c.is_ascii_digit())),
        "{err}"
    );
    assert_eq!(n, p);

    // a path with a byte past 0x7f never finds its own entry
    b.program("\u{e9}", PROGRAM, 0o755);
    let cmd = js(&b.dir.join("bin/\u{e9}").display().to_string());
    let tree = |b: &Bench| b.options(&[("queue_cmd", cmd.as_str())]);
    let n = b.same(&[ask(), ask()], &tree);
    assert_eq!(n[1].file("calls").unwrap().matches("<add>").count(), 2);
}

/// Roots that may not be written: a store inside a work tree, and no place for logs at all.
#[test]
fn unsafe_roots_match() {
    let b = Bench::new("roots");
    let pin = format!("h/.sessions/{SID}.json");
    let calls = || {
        [
            add(open("In git?")).says(QUEUED, 0),
            add(open("In git?")).says(QUEUED, 0),
            call(&["notice", "claim", "--id", "watcher-1", "--root", "ROOT"]),
            call(&["notice", "text", "--root", "ROOT"]),
            // the default roots
            call(&["notice", "claim", "--id", "watcher-1"]),
            call(&["notice", "claim", "--id", "watcher-1", "--log-dir", "rel"]),
            call(&["notice", "claim", "--id", "watcher-1", "--log-dir", ""]),
        ]
    };
    let store = |b: &Bench| {
        git_init(&b.dir.join("w/h"));
        put(&b.dir.join("w").join(&pin), r#"{"bucket":"r/topic"}"#);
    };
    let n = b.same(&calls(), &store);
    assert_eq!(n[1].out(), "EXISTS p/01\n");
    assert!(!n[1].file("calls").unwrap().contains("--lane-name"));
    assert_eq!(n[2].out(), "show\n");
    let n = b.same(&calls(), &|b| git_init(&b.dir.join("w")));
    assert_eq!(
        (n[2].exit, n[2].out()),
        (3, "REFUSED: root-in-git\n".into())
    );
    // no ledger: the program is asked again
    assert_eq!(n[1].out(), "QUEUED p/01\n");
}

/// Perl and native calls in turn on one store: each finds what the other wrote.
#[test]
fn each_helper_reads_the_others_files() {
    let b = Bench::new("turns");
    for (first, then) in [(Side::Perl, Side::Native), (Side::Native, Side::Perl)] {
        b.fresh();
        let q = choose("\u{c9}t\u{e9} or hiver?", "\u{e9}", "b");
        let one = b.run(first, &add(&q).says(QUEUED, 0));
        assert_eq!(one.out(), "QUEUED p/01\n");
        let two = b.run(then, &add(&q).says(QUEUED, 0));
        assert_eq!(two.out(), "EXISTS p/01\n", "{then:?}");
        for side in [first, then, first] {
            let l = b.run(side, &add(open("Kept?")).says("usage", 2));
            assert_eq!(l.out(), "NOT QUEUED (unsupported): keep it in Questions\n");
            // one more call than the first question's
            assert_eq!(l.file("calls").unwrap().matches("<add>").count(), 2);
        }
        let claim = ["notice", "claim", "--id", "watcher-1", "--root", "ROOT"];
        assert_eq!(b.run(first, &call(&claim)).out(), "show\n");
        assert_eq!(b.run(then, &call(&claim)).out(), "seen\n");
    }
}

/// Six writers of each kind at once on one ledger and one session's rows: every line whole, none
/// lost, and each question then found by the other helper. One of twelve claims shows the notice.
#[test]
fn both_helpers_write_one_ledger_at_once() {
    const EACH: usize = 6;
    let b = Bench::new("at-once");
    b.fresh();
    let ask = |i: usize| {
        let say = format!(r#"{{"status":"queued","id":"p/{i:02}"}}"#);
        add(open(&format!("Question {i}?"))).says(say, 0)
    };
    let side = |i: usize| {
        if i.is_multiple_of(2) {
            Side::Native
        } else {
            Side::Perl
        }
    };
    let claim = call(&["notice", "claim", "--id", "watcher-1", "--root", "ROOT"]);
    let shows = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for i in 0..2 * EACH {
            let mut q = b.command(side(i), &ask(i));
            let mut c = b.command(side(i), &claim);
            let shows = &shows;
            s.spawn(move || {
                let mut kid = q.spawn().unwrap();
                let draft = open(&format!("Question {i}?"));
                kid.stdin
                    .take()
                    .unwrap()
                    .write_all(draft.as_bytes())
                    .unwrap();
                let o = kid.wait_with_output().unwrap();
                assert_eq!(
                    String::from_utf8_lossy(&o.stdout),
                    format!("QUEUED p/{i:02}\n")
                );
                let o = c.stdin(Stdio::null()).output().unwrap();
                match o.stdout.as_slice() {
                    b"show\n" => {
                        shows.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                    o => assert_eq!(String::from_utf8_lossy(o), "seen\n"),
                }
            });
        }
    });
    assert_eq!(shows.into_inner(), 1);
    let read = |f: &str| std::fs::read_to_string(b.dir.join("w").join(f)).unwrap();
    for (f, mark) in [
        (LEDGER, "\"client_id\":\"ck-"),
        (ROWS, "\"ev\":\"queue_add\""),
    ] {
        let t = read(f);
        let l: Vec<&str> = t.lines().filter(|l| l.contains(mark)).collect();
        assert_eq!(l.len(), 2 * EACH, "{f}");
        assert!(
            t.lines().all(|l| l.starts_with('{')
                && l.ends_with('}')
                && l.matches("\"ts\":").count() == 1)
        );
    }
    for i in 0..2 * EACH {
        let l = b.run(side(i + 1), &ask(i));
        assert_eq!(l.out(), format!("EXISTS p/{i:02}\n"));
    }
}

/// A pattern only Perl takes: the native call becomes the Perl call, its stdin unread until then.
#[test]
fn a_call_with_a_pattern_only_perl_takes_is_perls() {
    let mut b = Bench::new("hand-over");
    b.hand_over = true;
    let calls = [
        add(open("Is abc it?")).says(QUEUED, 0),
        add(open("Is xyz it?")).says(QUEUED, 0),
        add("no draft").says(QUEUED, 0),
        call(&["notice", "claim", "--id", "watcher-1", "--root", "ROOT"]),
        call(&["notice", "text"]),
    ];
    let tree = |b: &Bench| b.with_q(&[("secret_extra_rules", r#""HARD:a\\Kb""#)]);
    let n = b.same(&calls, &tree);
    assert_eq!(
        n[0].out(),
        "NOT QUEUED (secret): user-hard-1; keep it in Questions\n"
    );
    assert_eq!(n[1].out(), "QUEUED p/01\n");
    assert_eq!(n[3].out(), "show\n");
    // without the hand-over the same calls are refused, nothing sent or written
    b.hand_over = false;
    b.fresh();
    tree(&b);
    for c in &calls {
        let l = b.run(Side::Native, c);
        assert_eq!((l.exit, l.out()), (3, "REFUSED: helper-runtime\n".into()));
        assert!(l.file("calls").is_none() && !b.dir.join("w/h").exists());
    }
}

/// A rule of a changed spec that this helper does not run is no rule less: Perl gets the call.
#[test]
fn a_spec_rule_only_perl_takes_is_perls() {
    let mut b = Bench::new("spec-rule");
    let asks = [add(open("Is PIN it?")).says(QUEUED, 0)];
    let refused = "NOT QUEUED (secret): pin; keep it in Questions\n";
    let text = |re: &str| format!(r#"{{"id":"pin","class":"HARD","re":"{re}"}}"#);
    for (re, handed) in [
        ("PIN(?#comment)+", true),
        (r"\\bPIN\\b", true),
        ("[P]IN", false),
    ] {
        spec_with(&b, &text(re));
        b.hand_over = true;
        assert_eq!(b.same(&asks, &none)[0].out(), refused, "{re}");
        b.hand_over = false;
        b.fresh();
        let l = b.run(Side::Native, &asks[0]);
        let want = if handed {
            "REFUSED: helper-runtime\n"
        } else {
            refused
        };
        assert_eq!(l.out(), want, "{re}");
        assert!(l.file("calls").is_none());
        // a command that scans nothing is no business of the rules
        let l = b.run(
            Side::Native,
            &call(&["notice", "claim", "--id", "a", "--root", "ROOT"]),
        );
        assert_eq!(l.out(), "show\n", "{re}");
    }
}

/// A draft that came before a read error is the draft, as in Perl.
#[test]
fn a_draft_before_a_read_error_is_kept() {
    let b = Bench::new("torn");
    let torn = |draft: &str| {
        let mut c = add(draft).says(QUEUED, 0);
        c.torn = true;
        c
    };
    let whole = open("Whole?");
    let calls = [torn(&whole), torn(&whole[..whole.len() - 1]), torn(" ")];
    let n = b.same(&calls, &none);
    assert_eq!(n[0].out(), "QUEUED p/01\n");
    let refused = "NOT QUEUED (invalid): not-an-object; keep it in Questions\n";
    assert_eq!((n[1].out(), n[2].out()), (refused.into(), refused.into()));
}

/// Calls that are refused, or need no stdin, end while it is open and gives nothing.
#[test]
fn a_refused_call_does_not_wait_for_its_stdin() {
    let b = Bench::new("unread");
    let off = |b: &Bench| b.options(&[]);
    let perls = |b: &Bench| b.with_q(&[("secret_extra_rules", r#""HARD:a\\Kb""#)]);
    let filed = |b: &Bench| put(&b.dir.join("w/draft.json"), open("From a file?"));
    let from = add("").says(QUEUED, 0).more(&[b"--file", b"draft.json"]);
    type Case<'a> = (&'a str, Call, &'a dyn Fn(&Bench));
    let cases: [Case; 6] = [
        ("NOT QUEUED (invalid): usage", call(&["queue-add"]), &none),
        ("NOT QUEUED (off)", add(""), &off),
        ("QUEUED p/01", from, &filed),
        (
            "show",
            call(&["notice", "claim", "--id", "a", "--root", "ROOT"]),
            &none,
        ),
        ("", call(&["notice", "claim"]), &none),
        ("REFUSED: helper-runtime", add(""), &perls),
    ];
    for (i, (want, c, tree)) in cases.iter().enumerate() {
        let ask = |side| {
            b.fresh();
            tree(&b);
            let l = b.unread(side, c, 60);
            l.unwrap_or_else(|| panic!("{side:?} waits: call {i}"))
        };
        let n = ask(Side::Native);
        assert!(n.out().starts_with(want), "{}", n.out());
        // the last one is Perl's own call where there is one
        if i < 5 {
            assert_eq!(n, ask(Side::Perl), "call {i}");
        }
        // nor does it take bytes that are there
        let c = Call {
            args: c.args.clone(),
            env: c.env.clone(),
            ..add(open("Q?"))
        };
        let taken = |side| {
            b.fresh();
            tree(&b);
            b.taken(side, &c)
        };
        assert_eq!(taken(Side::Native), 0, "call {i}");
        assert!(i == 5 || taken(Side::Perl) == 0, "call {i}");
    }
    // the wait tells: a call that needs its draft does not end before it comes
    for side in [Side::Perl, Side::Native] {
        b.fresh();
        assert!(
            b.unread(side, &add(open("Q?")).says(QUEUED, 0), 2)
                .is_none()
        );
        assert!(b.dir.join("w/calls").exists(), "{side:?}");
        b.fresh();
        assert!(b.taken(side, &add(open("Q?")).says(QUEUED, 0)) > 0);
    }
}

/// A plugin without its spec: no text can be called clean, so nothing is sent.
#[test]
fn without_the_spec_nothing_is_sent() {
    let b = Bench::new("no-spec");
    let spec = b.stage().join("assets/handoff-spec.json");
    for broken in [Some(""), Some("[]"), Some("{}"), None] {
        match broken {
            Some(t) => put(&spec, t),
            None => std::fs::remove_file(&spec).unwrap(),
        }
        let calls = [
            add(open("Q?")).says(QUEUED, 0),
            call(&["notice", "text"]),
            call(&["notice", "claim", "--id", "a", "--root", "ROOT"]),
        ];
        let n = b.same(&calls, &none);
        assert_eq!(
            n[0].out(),
            "NOT QUEUED (error): keep it in Questions\n",
            "{broken:?}"
        );
        assert!(n[0].file("calls").is_none());
    }
}

// ------------------------------------------------------------------ notice

#[test]
fn notice_claims_match() {
    let b = Bench::new("claim");
    let claim = |id: &str| call(&["notice", "claim", "--id", id, "--root", "ROOT"]);
    let dir = "h/.watch/notice";
    let calls = [
        claim("watcher-1"),
        claim("watcher-1"),
        claim("watcher-1").more(&[b"--sid", b"s1"]),
        claim("watcher-2").more(&[b"--sid", b"unknown"]),
        // the folder's mode is set again
        claim("a").before(move |w| mode(&w.join(dir), 0o755)),
        // a folder, and a link to nothing, under the marker's name
        claim("b").before(move |w| std::fs::create_dir(w.join(dir).join("b.shown")).unwrap()),
        claim("c").before(move |w| symlink("none", w.join(dir).join("c.shown")).unwrap()),
        claim("d").before(move |w| {
            std::fs::remove_dir_all(w.join(dir)).unwrap();
            put(&w.join(dir), "");
        }),
        claim("e").before(move |w| {
            std::fs::remove_file(w.join(dir)).unwrap();
            mode(&w.join("h/.watch"), 0o500);
        }),
        claim("f").before(move |w| {
            mode(&w.join("h/.watch"), 0o700);
            symlink("none", w.join(dir)).unwrap();
        }),
        claim("g").before(move |w| {
            std::fs::remove_file(w.join(dir)).unwrap();
        }),
        // a log folder of its own, and one whose name is not UTF-8
        claim("h").more(&[b"--log-dir", b"LOG"]),
        call(&["notice", "claim", "--id", "i"]).more(&[b"--root", b"ROOT\xff"]),
        // usage
        call(&["notice"]),
        call(&["notice", ""]),
        call(&["notice", "show", "--id", "a"]),
        call(&["notice", "--id", "a"]),
        call(&["notice", "claim"]),
        call(&["notice", "claim", "--id"]),
        call(&["notice", "claim", "--id", ""]),
        call(&["notice", "claim", "--zz", "1", "--id", "a"]),
        call(&["notice", "show", "--zz", "1"]),
        call(&["notice", "claim", "--id", "a", "--sid", ""]),
        call(&["notice", "claim", "--id", "a", "--sid", "a/b"]),
        call(&["notice", "claim", "--id", "../x"]),
        call(&["notice", "claim", "--id", "A"]),
        call(&["notice", "claim", "--id", "\u{e9}"]),
        claim(&"x".repeat(41)),
        claim(&"x".repeat(42)),
        call(&["notice", "text"]),
        call(&["notice", "text", "--id", "watcher-1", "--sid", "s1"]),
        call(&["notice", "text", "--id", ""]),
        call(&["notice", "text", "--id", "A"]),
    ];
    let n = b.same(&calls, &none);
    let out: Vec<String> = n.iter().map(Left::out).collect();
    assert_eq!(
        out[..6],
        ["show\n", "seen\n", "seen\n", "show\n", "show\n", "seen\n"]
    );
    assert_eq!(
        (n[6].exit, out[6].as_str()),
        (3, "REFUSED: marker-unwritable\n")
    );
    assert_eq!(n[7].exit, 70);
    assert!(n[17].exit == 64 && !n[17].err.is_empty());
    // no session's rows
    assert!(
        n.iter()
            .all(|l| l.files.iter().all(|f| !f.0.contains(".jsonl")))
    );

    // PF-2 and PF-3
    let usage = |c: &Call| {
        let l = b.run(Side::Native, c);
        (
            l.exit,
            l.out(),
            String::from_utf8_lossy(&l.err).into_owned(),
        )
    };
    let line = "usage: an argument ends with a newline\n";
    for c in [
        call(&["notice", "claim\n", "--id", "z"]),
        call(&["notice", "claim", "--id", "z\n"]),
        call(&["notice", "claim", "--id", "z", "--sid", "s1\n"]),
    ] {
        assert_eq!(usage(&c), (64, String::new(), line.into()));
    }
    let c = call(&["notice", "claim", "--id", "z", "more"]);
    assert_eq!(
        usage(&c),
        (
            64,
            String::new(),
            "usage: unexpected argument more\n".into()
        )
    );
    let c = call(&["notice", "claim", "--id=", "--sid", "s1"]);
    assert_eq!(
        usage(&c),
        (64, String::new(), "usage: --id needs a value\n".into())
    );
}

#[test]
fn notice_follows_the_watcher_setting() {
    let b = Bench::new("watcher");
    let values = [
        "\"off\"",
        "\" OFF \"",
        "\"false\"",
        "false",
        "true",
        "\"shadow\"",
        "\"on\"",
        "\"\"",
        "null",
        "0",
        "1",
        "\"x\"",
        "[]",
    ];
    for (i, v) in values.into_iter().enumerate() {
        let id = format!("w{i}");
        let calls = [
            call(&["notice", "claim", "--id", &id, "--root", "ROOT"]),
            call(&[
                "notice",
                "claim",
                "--id",
                "flag",
                "--root",
                "ROOT",
                "--watcher",
                "off",
            ]),
        ];
        let n = b.same(&calls, &|b| b.with_q(&[("watcher", v)]));
        if i == 0 {
            assert_eq!(n[0].out(), "off\n");
            assert!(n[0].file("h/.watch/notice/w0.shown").is_none());
        }
    }
}

#[test]
fn notice_texts_match_for_any_spec_and_name() {
    let b = Bench::new("text");
    let spec = b.stage().join("assets/handoff-spec.json");
    let manifest = b.stage().join(".claude-plugin/plugin.json");
    let ph = concat!("{", "{plugin}", "}");
    let text = |t: &str| {
        format!(
            r#"{{"notice":{{"id":"watcher-1","version":1,"text":{}}}}}"#,
            js(t)
        )
    };
    let specs = [
        text(&format!("{ph}: hello from {ph}.")),
        text(&format!("{ph} caf\u{e9}")),
        text("\u{e9}").replace('\u{e9}', "\\u00e9 x"),
        text(&"y".repeat(200)),
        text(&"y".repeat(201)),
        text(&"\u{e9}".repeat(200)),
        text(&format!("{}{ph}", "y".repeat(190))),
        text("a {{b"),
        text("a }} b"),
        text("mail a@b_c@d"),
        text("mail a@B@d a@b"),
        text(""),
        text("two\nlines"),
        r#"{"notice":{"id":"watcher-1","text":5.10}}"#.into(),
        r#"{"notice":{"id":"watcher-1","text":true}}"#.into(),
        r#"{"notice":{"id":"watcher-1","text":null}}"#.into(),
        r#"{"notice":{"id":"Watcher","text":"t"}}"#.into(),
        r#"{"notice":{"id":7,"text":"t"}}"#.into(),
        r#"{"notice":{"text":"t"}}"#.into(),
        r#"{"notice":"t"}"#.into(),
        r#"{"notice":null}"#.into(),
    ];
    let mut seen = std::collections::BTreeSet::new();
    for name in [None, Some("caf\\u00e9"), Some("\u{3a3}x"), Some("x y")] {
        if let Some(name) = name {
            put(&manifest, format!(r#"{{"name":"{name}","version":"1"}}"#));
        }
        for s in &specs {
            put(&spec, s);
            let n = b.same(&[call(&["notice", "text"])], &none);
            assert_eq!(n[0].exit, 0);
            seen.insert(n[0].out());
        }
    }
    assert!(seen.len() > 12, "{seen:?}");
}

// ------------------------------------------------------------------ the suite's own cases

/// The helper suite's cases of the two commands, run by tests/helper/run.pl through the launcher:
/// these two answered here, every other call in Perl.
#[test]
fn the_suites_cases_pass_in_mixed_mode() {
    let d = common::fresh_dir("queue-suite");
    std::fs::create_dir_all(d.join("home")).unwrap();
    std::fs::create_dir_all(d.join("tmp")).unwrap();
    let d = std::fs::canonicalize(&d).unwrap();
    let repo = std::fs::canonicalize(repo()).unwrap();
    let cases = [
        "AT-Q-queue-add",
        "AT-QK-01-queue-check",
        "AT-WB-12-notice-claim",
    ];
    let o = Command::new("perl")
        .arg(repo.join("tests/helper/run.pl"))
        .arg("--repo-tmp")
        .arg(d.join("rt"))
        .args(["--mode", "mixed", "--native-subs", "notice queue-add"])
        .args(["--native-bin", STORE])
        .args(cases.map(|c| repo.join("tests/helper/cases/core").join(c)))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", d.join("home"))
        .env("TMPDIR", d.join("tmp"))
        .current_dir(&repo)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{:?}\n{out}\n{err}", o.status);
    assert!(!out.contains("# SKIP"), "{out}");
    let n: usize = out
        .lines()
        .find_map(|l| {
            l.strip_prefix("# mode mixed: ")?
                .split(' ')
                .next()?
                .parse()
                .ok()
        })
        .unwrap_or(0);
    assert!(n >= 25, "{n} native calls\n{out}");
}

// ------------------------------------------------------------------ the comparison itself

/// The comparison is red when the Perl helper says or writes something else.
#[test]
fn a_changed_perl_helper_is_a_difference() {
    let mut b = Bench::new("planted");
    let other = b.dir.join("other");
    copy(&b.stage(), &other);
    let cmd = other.join("helper/cmd/queue-add.pl");
    let text = std::fs::read_to_string(&cmd).unwrap();
    b.perl = other.join("helper/main.pl");
    let calls = [add(open("Q?")).says(QUEUED, 0)];
    for (from, to, want) in [
        ("\"QUEUED $what\"", "\"QUEUED  $what\"", "stdout"),
        (
            "(client_id => $cid, result",
            "(client => $cid, result",
            "queue-adds.jsonl",
        ),
        ("'ck-' . substr", "'cl-' . substr", "sent"),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        put(&cmd, text.replace(from, to));
        let (bad, _) = b.compare(&calls, &none);
        assert!(bad.len() == 1 && bad[0].contains(want), "{to}: {bad:?}");
    }
    put(&cmd, text);
    assert!(b.compare(&calls, &none).0.is_empty());
}
