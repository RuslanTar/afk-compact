//! `smoke` against plugin/helper/cmd/smoke.pl: the same call through the binary's `main` and through
//! main.pl, on one plugin stage in a temp folder. Exit code, stdout, stderr and every file left
//! (name, mode, bytes) must be the same, and so must what each program it started was given.
//! `claude` is always a stub made here; PATH holds the system folders alone.
//!
//! STORE_HELPER=perl is set for every call but the hand-over's own: a call the native helper would
//! hand to Perl is then refused, so none passes here as Perl's answer.
#![cfg(unix)]

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

mod common;

/// The repo folder above native/, read at run time, as in the other test files.
fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

const SID: &[u8] = b"0b5e7a10-1111-4222-8333-444455556666";

/// The declarations the test baseline knows.
const TYPES: &str = "// Written by Claude Code 2.1.999.
  /* one */ type Other = { a: 1 };
  export type Alpha = {
      a: string; // a note
      /* two
         lines */ b(x: [number]): void;
  };
  store: {
      get(k: string): void;
  };
  version: () => Promise<V>;
";
/// Its `store` as a later version writes it.
const LATER: &str = "// Written by Claude Code 2.2.0.
  export type Alpha = {
      a: string;
      b(x: [number]): void;
  };
  store: {
      get: Get;
  };
  version: () => Promise<V>;
  export type Get = {
      (k: string): void;
  };
";
const C8: &str = r#"{"counts":{"tok_rare":2,"tok_one":1,"tok_common":5},"rare_max":3}"#;
const C9: &str = r#"{"specs":[{"name":"Alpha","start_re":"^\\s*export type Alpha\\b"},
 {"name":"$.store","start_re":"^\\s*store: \\{\\s*$"},{"name":"version","start_re":"^\\s*version: \\(\\) => "}],
 "hashes":{"Alpha":"40db8809608f66b3","$.store":"25680a5b54275e4d","version":"27f7f41049451860"},
 "also":{"$.store":[{"specs":[{"name":"$.store","start_re":"^\\s*store: \\{\\s*$"},{"name":"Get","start_re":"^\\s*export type Get\\b"}],
  "hashes":{"$.store":"aaffe1e63d261729","Get":"f9dfa8fdb748edc4"}}]}}"#;

/// What the stub was given: its arguments, folder, stdin's length and environment.
const LOG: &str = "{ printf '<%s>\\n' \"$0\" \"$@\"; pwd; wc -c; env | LC_ALL=C sort | grep -v '^_='; } >> \"$STUB_LOG\"\n";
const STRINGS: &str =
    "# tok_rare tok_common tok_common\n# tok_rare tok_common\n# tok_one tok_common tok_common\n";

fn stub(does: &str) -> String {
    format!("#!/bin/sh\n{LOG}{does}\nexit 0\n{STRINGS}")
}

fn doc(c8: &str, c9: &str) -> String {
    format!(r#"{{"cc_version":"2.1.300","c8":{c8},"c9":{c9}}}"#)
}

#[derive(PartialEq)]
struct Answer {
    signal: Option<i32>,
    code: Option<i32>,
    out: Vec<u8>,
    err: String,
    files: Vec<(PathBuf, u32, Vec<u8>)>,
}

impl Answer {
    fn text(&self) -> String {
        let mut t = match self.signal {
            Some(n) => format!("signal {n}\n"),
            None => format!("exit {:?}\n", self.code),
        };
        t += &String::from_utf8_lossy(&self.out);
        t += &format!("--stderr\n{}--files\n", self.err);
        for (p, mode, b) in &self.files {
            let b = String::from_utf8_lossy(b);
            t += &format!("{} {mode:o}: {b}\n", p.display());
        }
        t
    }
}

/// A temp folder with a plugin stage (`p`), a home, the handoff root `w` and the stub's log.
struct World(PathBuf);

impl Drop for World {
    fn drop(&mut self) {
        self.open();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Args<'a> = &'a [&'a [u8]];
type Env<'a> = &'a [(&'a str, &'a OsStr)];

impl World {
    fn new(tag: &str) -> World {
        let p = common::fresh_dir(&format!("smoke-{tag}"));
        std::fs::create_dir(p.join("p")).unwrap();
        let w = World(std::fs::canonicalize(&p).unwrap());
        let plugin = repo().join("plugin");
        let st = Command::new("/bin/cp")
            .arg("-Rp")
            .args([".claude-plugin", "assets", "helper", "scripts"].map(|d| plugin.join(d)))
            .arg(w.0.join("p"))
            .status()
            .unwrap();
        assert!(st.success());
        // a test stage, whose settings are read under HOME
        w.put("p/.store-test-stage", b"");
        w.put("p/.test-consent-home", b"");
        std::fs::create_dir_all(w.0.join("home")).unwrap();
        w.baseline(&doc(C8, C9));
        w.put("types.d.ts", TYPES.as_bytes());
        w.exec("bin/2.1.999", stub("").as_bytes());
        w
    }

    fn at(&self, rel: &str) -> Vec<u8> {
        self.0.join(rel).into_os_string().into_vec()
    }

    fn put(&self, rel: &str, data: &[u8]) {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
    }

    fn mode(&self, rel: &str, mode: u32) {
        let m = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(self.0.join(rel), m).unwrap();
    }

    fn exec(&self, rel: &str, data: &[u8]) {
        self.put(rel, data);
        self.mode(rel, 0o755);
    }

    fn baseline(&self, doc: &str) {
        self.put("p/assets/canary-baseline.json", doc.as_bytes());
    }

    /// A watch folder a case closed is open again.
    fn open(&self) {
        let d = self.0.join("w/.watch");
        if d.is_dir() {
            self.mode("w/.watch", 0o755);
        }
    }

    /// One side's answer; `before` makes the files the call finds.
    fn run(&self, native: bool, args: Args, env: Env, before: &dyn Fn()) -> Answer {
        self.run_to(native, args, env, before, true)
    }

    /// `run`; without a `reader` stdout is a pipe nobody reads any more.
    fn run_to(
        &self,
        native: bool,
        args: Args,
        env: Env,
        before: &dyn Fn(),
        reader: bool,
    ) -> Answer {
        self.open();
        for d in ["w", "logs"] {
            let _ = std::fs::remove_dir_all(self.0.join(d));
        }
        let _ = std::fs::remove_file(self.0.join("log"));
        before();
        let c = if native {
            Command::new(env!("CARGO_BIN_EXE_store"))
        } else {
            let mut c = Command::new("perl");
            c.arg(self.0.join("p/helper/main.pl"));
            c
        };
        self.answer(c, args, env, reader)
    }

    /// The answer of `smoke` through this program (`reader`: `run_to`).
    fn answer(&self, mut c: Command, args: Args, env: Env, reader: bool) -> Answer {
        // what the launcher gives each helper; a launcher does so itself
        let own = match c.get_program() {
            p if p == env!("CARGO_BIN_EXE_store") => Some(("STORE_PLUGIN_ROOT", self.at("p"))),
            p if p == "perl" => Some(("PERL_BADLANG", b"0".to_vec())),
            _ => None,
        };
        c.arg("smoke")
            .args(args.iter().map(|a| OsStr::from_bytes(a)))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.0.join("home"))
            .env("TZ", "Europe/Berlin")
            .env("STORE_HELPER", "perl")
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", "2026-10-21T14:05:12.345+03:00")
            .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026")
            .env("CLAUDE_CODE_TMPDIR", self.0.join("cc"))
            .env("STUB_LOG", self.0.join("log"))
            .envs(own.map(|(k, v)| (k, OsString::from_vec(v))))
            .envs(env.iter().copied())
            .current_dir(self.0.join("home"))
            .stdin(Stdio::null());
        if reader {
            c.stdout(Stdio::piped());
        } else {
            let (r, w) = std::io::pipe().unwrap();
            drop(r);
            c.stdout(w);
        }
        let child = c.stderr(Stdio::piped()).spawn().unwrap();
        let o = child.wait_with_output().unwrap();
        let mut files = Vec::new();
        for d in ["w", "logs", "log", "home", "wt"] {
            tree(&self.0.join(d), &mut files);
        }
        Answer {
            signal: o.status.signal(),
            code: o.status.code(),
            out: o.stdout,
            err: mask(&String::from_utf8_lossy(&o.stderr)),
            files,
        }
    }

    /// Both sides' answer, which must be one and hold each of `needs`.
    fn check_with(&self, args: Args, env: Env, before: &dyn Fn(), needs: &[&str]) -> String {
        let perl = self.run(false, args, env, before);
        let native = self.run(true, args, env, before);
        let said: Vec<_> = args.iter().map(|a| String::from_utf8_lossy(a)).collect();
        let (n, p) = (native.text(), perl.text());
        assert!(
            native == perl,
            "{said:?} {env:?}\n== native\n{n}\n== perl\n{p}"
        );
        for need in needs {
            assert!(p.contains(need), "{said:?} {env:?}: no {need:?} in\n{p}");
        }
        p
    }

    fn check(&self, args: Args, needs: &[&str]) -> String {
        self.check_with(args, &[], &|| {}, needs)
    }

    /// The arguments of a whole run of the stub `bin`, then `more`.
    fn whole(&self, bin: &str) -> [Vec<u8>; 6] {
        [
            b"--root".to_vec(),
            self.at("w"),
            b"--claude".to_vec(),
            self.at(bin),
            b"--types".to_vec(),
            self.at("types.d.ts"),
        ]
    }
}

fn words(l: &[Vec<u8>]) -> Vec<&[u8]> {
    l.iter().map(Vec::as_slice).collect()
}

/// Every file and folder under `p`, links as their targets.
fn tree(p: &Path, out: &mut Vec<(PathBuf, u32, Vec<u8>)>) {
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return;
    };
    let mode = m.permissions().mode() & 0o7777;
    if p.ends_with(".git") {
        return;
    }
    if !m.is_dir() {
        out.push((p.to_path_buf(), mode, std::fs::read(p).unwrap_or_default()));
        return;
    }
    out.push((p.to_path_buf(), mode, Vec::new()));
    let mut l: Vec<PathBuf> = std::fs::read_dir(p)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    l.sort();
    l.iter().for_each(|p| tree(p, out));
}

/// write_atomic's temp name holds the process id and a random number.
fn mask(err: &str) -> String {
    let Some(at) = err.find(".tmp-") else {
        return err.to_string();
    };
    let end = err[at..].find(": ").map_or(err.len(), |n| at + n);
    format!("{}.tmp-X{}", &err[..at], &err[end..])
}

#[test]
fn a_pass_clears_smoke_due_as_perl_does() {
    let w = World::new("pass \u{e9}");
    let base = w.whole("bin/2.1.999");
    let mut args = words(&base);
    let pass = [
        "exit Some(0)",
        "ok baseline (Claude Code 2.1.300)\nok validate (exit 0)\nok test (exit 0)\n\
         ok c8 (2 rare strings found; 1 common word not compared)\n\
         ok c9 (3 declarations; Claude Code 2.1.999 types)\nSMOKE PASS 2.1.999\n",
        "smoke.classic.jsonl 600",
        "\"ev\":\"smoke_pass\"",
        "<plugin>\n<validate>\n",
        "<--strict>\n",
    ];
    let t = w.check(&args, &pass);
    assert!(!t.contains("test_mode"), "no preamble: {t}");
    let files: [(&str, &[u8], &str); 9] = [
        (
            "due",
            "{\"smokeDue\":\"2.1.9\",\"lastVersion\":\"2.1.9\",\"n\":1.50,\"b\":true,\"\u{e9}\":[\"\u{3b1}\"]}\n"
                .as_bytes(),
            "\"lastSmokePass\":\"2.1.999\"",
        ),
        (
            "null",
            br#"{"smokeDue":null,"lastSmokePass":"1.0.0"}"#,
            "{\"lastSmokePass\":\"2.1.999\"}",
        ),
        ("not due", br#"{ "lastVersion" : "2.1.9" }"#, "{ \"lastVersion\" : "),
        ("broken", br#"{"smokeDue":"#, "{\"smokeDue\":"),
        ("a list", br#"["smokeDue"]"#, "[\"smokeDue\"]"),
        ("empty", b"", "version.json"),
        ("not UTF-8", b"{\"smokeDue\":1,\"x\":\"\xff\"}", "lastSmokePass"),
        ("twice", br#"{"smokeDue":1,"smokeDue":2}"#, "lastSmokePass"),
        ("none", b"{}", "{}"),
    ];
    for sid in [None, Some(SID), Some(&b"unknown"[..])] {
        if let Some(s) = sid {
            args.truncate(6);
            args.extend([&b"--sid"[..], s]);
        }
        for (what, data, need) in files {
            let before = || {
                w.put("w/.watch/version.json", data);
                w.mode("w/.watch/version.json", 0o644);
            };
            let t = w.check_with(&args, &[], &before, &[need, "SMOKE PASS 2.1.999\n"]);
            let kept = t.contains("version.json 644");
            assert_eq!(kept, !t.contains("lastSmokePass"), "{what}");
        }
    }
    // the shipped baseline, with the declarations missing
    let ship = std::fs::read(repo().join("plugin/assets/canary-baseline.json")).unwrap();
    w.put("p/assets/canary-baseline.json", &ship);
    args.truncate(4);
    args.push(b"--skip-cli");
    w.check(
        &args,
        &[
            "skip validate (skipped by flag)\nskip test (skipped by flag)\nskip c8 (skipped by flag)\n",
            "FAIL c9 (no type declarations for Claude Code 2.1.999: type /plugin-authoring once in",
            "\"check\":\"c9\",\"version\":\"2.1.999\"",
            "SMOKE FAIL c9\n",
        ],
    );
}

/// Nobody reads stdout any more. Perl's report waits in its buffer until the end, so the files are
/// as after any other run, and then the process dies of the write.
#[test]
fn a_closed_stdout_leaves_the_same_files() {
    let w = World::new("closed");
    let base = w.whole("bin/2.1.999");
    let due = || w.put("w/.watch/version.json", b"{\"smokeDue\":\"2.1.9\"}\n");
    let both = |needs: &[&str]| {
        let side = |native| w.run_to(native, &words(&base), &[], &due, false).text();
        let (perl, native) = (side(false), side(true));
        assert_eq!(native, perl);
        for need in needs {
            assert!(perl.contains(need), "no {need:?} in\n{perl}");
        }
        perl
    };
    let t = both(&[
        "signal 13\n--stderr\n--files\n",
        "{\"lastSmokePass\":\"2.1.999\"}",
        "\"ev\":\"smoke_pass\"",
    ]);
    assert!(!t.contains("smokeDue"), "{t}");
    w.exec(
        "bin/2.1.999",
        stub("[ \"$2\" != test ] || exit 1").as_bytes(),
    );
    both(&[
        "signal 13\n",
        "{\"smokeDue\":\"2.1.9\"}",
        "\"ev\":\"smoke_fail\",",
    ]);
}

#[test]
fn usage_errors_and_flag_forms_match_perl() {
    let w = World::new("usage");
    let r = w.at("w");
    let long = [b'a'; 129];
    for sid in [
        &b""[..],
        b"a b",
        b"-x",
        b"../x",
        b"caf\xc3\xa9",
        b"\xff",
        &long,
    ] {
        let args: Args = &[b"--root", &r, b"--sid", sid];
        w.check(
            args,
            &["exit Some(64)", "usage: --sid is not a session id\n"],
        );
    }
    w.check(&[b"--nosuch", b"x"], &["usage: unknown flag --nosuch\n"]);
    w.check(&[b"--types"], &["usage: --types needs a value\n"]);
    let bin = w.at("bin/2.1.999");
    let types = w.at("types.d.ts");
    let forms: &[(&[u8], &str)] = &[
        (b"--skip-cli", "skip c8"),
        (b"--skip-cli=1", "skip c8"),
        (b"--skip-cli=false", "skip c8"),
        (b"--skip-cli=0", "ok c8"),
    ];
    for &(flag, need) in forms {
        let args: Args = &[b"--root", &r, b"--claude", &bin, b"--types", &types, flag];
        w.check(args, &[need, "SMOKE PASS"]);
    }
    let args: Args = &[
        b"--root",
        &r,
        b"--claude",
        &bin,
        b"--types",
        b"",
        b"--skip-cli",
    ];
    w.check(args, &["FAIL c9 (no type declarations at )\n"]);
}

#[test]
fn the_binary_is_found_as_perl_finds_it() {
    let w = World::new("bin");
    let (r, types) = (w.at("w"), w.at("types.d.ts"));
    let tail: [&[u8]; 4] = [b"--root", &r, b"--types", &types];
    let with = |more: &[&[u8]], env: Env, needs: &[&str]| {
        let args: Vec<&[u8]> = more.iter().chain(&tail).copied().collect();
        w.check_with(&args, env, &|| {}, needs)
    };
    let none = [
        "FAIL validate (claude binary not found)\nFAIL c8 (claude binary not found)\n",
        "SMOKE FAIL validate\n",
        "\"version\":\"unknown\"",
    ];
    with(&[], &[], &none);
    with(
        &[b"--skip-cli"],
        &[],
        &["skip c8", "ok c9", "SMOKE PASS unknown\n"],
    );
    // on PATH, by the environment, empty values
    w.exec("path/claude", stub("echo 2.1.998 x").as_bytes());
    w.exec("env/claude", stub("echo 2.1.997 x").as_bytes());
    let path = OsString::from_vec([&w.at("path")[..], b":/usr/bin:/bin"].concat());
    let exec = OsString::from_vec(w.at("env/claude"));
    let path: (&str, &OsStr) = ("PATH", &path);
    let exec: (&str, &OsStr) = ("CLAUDE_CODE_EXECPATH", &exec);
    let empty: (&str, &OsStr) = ("CLAUDE_CODE_EXECPATH", OsStr::new(""));
    with(
        &[],
        &[path],
        &["SMOKE PASS 2.1.998\n", "path/claude>\n<--version>\n"],
    );
    with(&[], &[path, exec], &["SMOKE PASS 2.1.997\n"]);
    with(&[], &[path, empty], &["SMOKE PASS 2.1.998\n"]);
    with(
        &[b"--claude", b""],
        &[path, exec],
        &["SMOKE PASS 2.1.998\n"],
    );
    with(
        &[b"--claude", b"", b"--skip-cli"],
        &[path],
        &["<--version>", "SMOKE PASS 2.1.998\n"],
    );
    // links, folders, relative names, a name that is not UTF-8 or starts as a version
    let link = |to: &str, from: &str| {
        let from = w.0.join(from);
        std::fs::create_dir_all(from.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(to, from).unwrap();
    };
    link("../bin/2.1.999", "l/claude");
    link("nowhere", "l/broken");
    link("../bin", "l/dir");
    link("../path/claude", "l/9.9.9");
    std::fs::create_dir_all(w.0.join("3.3.3")).unwrap();
    w.exec("home/own/2.2.2 x", stub("").as_bytes());
    w.put("plain/2.1.996", stub("").as_bytes());
    std::fs::create_dir_all(w.0.join("odd")).unwrap();
    let odd = [&w.at("odd")[..], b"/2.0.0\xff\xc3\xa9"].concat();
    let p = PathBuf::from(OsString::from_vec(odd.clone()));
    // macOS takes no such name
    let odd_made = std::fs::write(&p, stub("")).is_ok();
    if odd_made {
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let names: &[(Vec<u8>, &[&str])] = &[
        (w.at("l/claude"), &["bin/2.1.999>", "SMOKE PASS 2.1.999\n"]),
        (w.at("l/broken"), &none),
        (w.at("l/9.9.9"), &["path/claude>", "SMOKE PASS 2.1.998\n"]),
        // `..` after a link: a link's target is read as the system does, any other name is folded
        // first, which gives a file that is not there
        (
            w.at("l/dir/../l/claude"),
            &["bin/2.1.999>", "SMOKE PASS 2.1.999\n"],
        ),
        (
            w.at("l/dir/../bin/2.1.999"),
            &[
                "FAIL validate (exit 127)",
                "l/bin/2.1.999)\n",
                "\"version\":\"2.1.999\"",
            ],
        ),
        (
            w.at("l/dir/2.1.999"),
            &["bin/2.1.999>", "SMOKE PASS 2.1.999\n"],
        ),
        (w.at("bin//./2.1.999"), &["SMOKE PASS 2.1.999\n"]),
        (w.at("nosuch"), &none),
        (w.at("plain/2.1.996"), &none),
        (
            w.at("3.3.3"),
            &[
                "FAIL validate (exit 127)\nFAIL test (exit 127)\nFAIL c8 (gone: \"tok_one\" 1 -> 0, \"tok_rare\" 2 -> 0)",
            ],
        ),
        (b"own/2.2.2 x".to_vec(), &["SMOKE PASS 2.2.2 x\n"]),
        (b"~/own/2.2.2 x".to_vec(), &none),
        (
            odd,
            if odd_made {
                &["SMOKE PASS 2.0.0"]
            } else {
                &none
            },
        ),
    ];
    for (name, needs) in names {
        with(&[b"--claude", name], &[], needs);
    }
    // a file that may be run and not read
    w.mode("bin/2.1.999", 0o111);
    let name = w.at("bin/2.1.999");
    with(
        &[b"--claude", &name],
        &[],
        &["FAIL validate (exit ", "FAIL c8 (cannot read "],
    );
}

#[test]
fn what_the_children_answer_counts_as_in_perl() {
    let w = World::new("child");
    // made at run time: no key-like text in this file
    let key = ["AKIA", "IOSFODNN7", "EXAMPLE"].concat();
    let secret = format!("echo 1.2.3-{key}");
    let big = "i=0; while [ $i -lt 3000 ]; do echo 1111111111111111111111111111111111111111; i=$((i+1)); done; echo 4.5.6";
    let odd = r#"printf 'v\377 7.8.9-\303\251\377\205x\240y z'"#;
    let cases: &[(&str, &[&str])] = &[
        (
            r#"[ "$2" != validate ] || exit 3"#,
            &[
                "FAIL validate (exit 3)\nok test (exit 0)\n",
                "SMOKE FAIL validate\n",
            ],
        ),
        (
            r#"[ "$2" != test ] || exit 1"#,
            &["FAIL test (exit 1)\n", "SMOKE FAIL test\n"],
        ),
        (
            r#"[ "$2" != test ] || kill -KILL $$"#,
            &["FAIL test (exit 137)\n"],
        ),
        (
            r#"[ "$2" != test ] || exit 127"#,
            &["FAIL test (exit 127)\n"],
        ),
        (
            "echo 2.1.5; exit 9",
            &[
                "FAIL validate (exit 9)\nFAIL test (exit 9)\n",
                "\"version\":\"2.1.5\"",
            ],
        ),
        ("echo no version", &["SMOKE PASS unknown\n"]),
        ("echo 2.1.5 >&2", &["SMOKE PASS unknown\n"]),
        (
            "printf 'a 1.2 v10.20.30/x\\ty'",
            &["SMOKE PASS 10.20.30/x\n"],
        ),
        (odd, &["\"version\":\"7.8.9-"]),
        (big, &["SMOKE PASS 4.5.6\n"]),
        (&secret, &["SMOKE PASS 1.2.3-"]),
    ];
    for (does, needs) in cases {
        w.exec("bin/cc", stub(does).as_bytes());
        w.check(&words(&w.whole("bin/cc")), needs);
    }
    // no `#!` line: a shell runs it; one that names no program does not start
    w.exec(
        "bin/cc",
        format!("{LOG}echo 5.5.5\nexit 0\n{STRINGS}").as_bytes(),
    );
    w.check(&words(&w.whole("bin/cc")), &["SMOKE PASS 5.5.5\n"]);
    w.exec("bin/cc", b"#!/no/such/program\ntok_rare tok_rare tok_one\n");
    let needs = [
        "FAIL validate (exit 127)\n",
        "info c8 \"tok_common\" 5 -> 0 (a common word: information only)\n",
        "\"version\":\"unknown\"",
    ];
    w.check(&words(&w.whole("bin/cc")), &needs);
    // without --types an unknown version has no declarations to read
    let base = w.whole("bin/cc");
    w.check(
        &words(&base[..4]),
        &["(no type declarations for Claude Code unknown: type "],
    );
}

/// Whether a process of this group is left, a zombie too.
fn group_left(pgid: i32) -> bool {
    // SAFETY: signal 0 to a group only checks that one of its processes is there.
    pgid > 1 && unsafe { libc::kill(-(pgid as libc::pid_t), 0) == 0 }
}

/// The helper ended by TERM while `claude` runs takes the whole group of that child with it. The
/// stub starts a process of its own, writes both ids and sends the TERM once the test has seen both
/// (`seen`; after 30 s it goes out all the same, so the run ends), to the parent it still has: a
/// helper that ended before is not signalled by its number. Each is in the group the stub leads,
/// and each held by more than its number. Whether one is left is asked of the two themselves, and of
/// the group, not through what the helper waits on.
#[test]
fn a_signal_while_a_child_runs_takes_its_group_along() {
    let w = World::new("term");
    let does = r#"echo 1.1.1; [ "$2" != validate ] || {
perl -e 'sleep 60' "$0" & echo $$ $! > "$STUB_LOG.ids.new"; mv "$STUB_LOG.ids.new" "$STUB_LOG.ids"
n=0; while [ ! -e "$STUB_LOG.seen" ] && [ $n -lt 600 ]; do sleep 0.05; n=$((n + 1)); done
exec perl -e 'kill TERM => $ARGV[0] if getppid() == $ARGV[0]; sleep 60' $PPID "$0"; }"#;
    w.exec("bin/cc", stub(does).as_bytes());
    let base = w.whole("bin/cc");
    // both command lines hold the stub's path
    let word = String::from_utf8(w.at("bin/cc")).unwrap();
    let (ids, seen) = (w.0.join("log.ids"), w.0.join("log.seen"));
    let look = || {
        common::wait_until(30, || ids.exists());
        let said = std::fs::read_to_string(&ids).unwrap_or_default();
        let found: Vec<Option<common::Known>> = said
            .split_whitespace()
            .map(|p| common::Known::find(p.parse().unwrap(), &word))
            .collect();
        std::fs::write(&seen, b"").unwrap();
        (said, found, std::time::Instant::now())
    };
    let side = |native: bool| {
        let (a, end, (said, found, sent)) = std::thread::scope(|s| {
            let look = s.spawn(look);
            let a = w.run(native, &words(&base), &[], &|| {});
            let end = std::time::Instant::now();
            (a, end, look.join().unwrap())
        });
        for f in [&ids, &seen] {
            let _ = std::fs::remove_file(f);
        }
        let (Some(Some(leader)), Some(Some(sleeper)), 2) =
            (found.first(), found.get(1), found.len())
        else {
            panic!("native {native}: not both seen running: {said:?}");
        };
        let group = leader.pid;
        assert_eq!(
            (leader.pgid, sleeper.pgid),
            (group, group),
            "native {native}: the child does not lead its group"
        );
        let left: Vec<i32> = [leader, sleeper]
            .iter()
            .filter(|k| !k.ends_within(10))
            .map(|k| k.pid)
            .collect();
        assert!(
            left.is_empty(),
            "native {native}: {left:?} of {said:?} outlived the helper"
        );
        assert!(
            common::wait_until(10, || !group_left(group)),
            "native {native}: the group {group} is left"
        );
        let took = end.saturating_duration_since(sent);
        assert!(took < Duration::from_secs(25), "native {native}: {took:?}");
        a
    };
    let (perl, native) = (side(false), side(true));
    assert!(
        native == perl,
        "== native\n{}\n== perl\n{}",
        native.text(),
        perl.text()
    );
    let t = perl.text();
    assert!(t.starts_with("exit Some(143)\n--stderr"), "{t}");
    assert!(!t.contains("smoke_"), "{t}");
}

/// What the test above looks at does see a process that outlives the child: the same two, of which
/// the leader alone is ended.
#[test]
fn a_group_that_is_left_is_seen() {
    let dir = common::fresh_dir("smoke-left");
    let ids = dir.join("ids");
    let child = r#"perl -e 'sleep 60' "$1" & echo $! > "$1.new"; mv "$1.new" "$1"; wait"#;
    let mut led = common::Led::start(
        Command::new("/bin/sh")
            .args(["-c", child, "left"])
            .arg(&ids)
            .stdout(Stdio::null()),
    );
    assert!(common::wait_until(30, || ids.exists()), "no {ids:?}");
    let said = std::fs::read_to_string(&ids).unwrap();
    let sleeper = common::Known::find(said.trim().parse().unwrap(), ids.to_str().unwrap());
    let sleeper = sleeper.expect("the sleeper does not run");
    let group = led.id();
    assert_eq!(sleeper.pgid, group);
    led.end_leader();
    let seen = (sleeper.runs(), group_left(group));
    sleeper.end();
    let gone = sleeper.ends_within(10) && common::wait_until(10, || !group_left(group));
    assert!(seen == (true, true) && gone, "seen {seen:?}, gone {gone}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A `--version` that never ends and takes no TERM: stopped at 20 s, and what it said counts.
#[test]
fn a_binary_that_hangs_is_stopped_as_in_perl() {
    let w = World::new("hang");
    w.exec(
        "bin/cc",
        stub("trap '' TERM; echo partial 3.2.1-x; sleep 90").as_bytes(),
    );
    let base = w.whole("bin/cc");
    let mut args = words(&base);
    args.push(b"--skip-cli");
    let t0 = std::time::Instant::now();
    w.check(&args, &["skip c8", "SMOKE PASS 3.2.1-x\n"]);
    let took = t0.elapsed().as_secs();
    assert!((40..88).contains(&took), "{took} s for both");
}

#[test]
fn the_string_counts_match_perl() {
    let w = World::new("c8");
    let base = w.whole("bin/2.1.999");
    let args = words(&base);
    let bad = "FAIL c8 (the baseline has ";
    // the C8 part, and what its line says
    for (c8, need) in [
        ("null", "no c8 part, so C8 cannot compare)"),
        ("[]", "no c8 part,"),
        ("{}", "no c8 counts,"),
        (r#"{"counts":{}}"#, "no c8 counts,"),
        (r#"{"counts":[1]}"#, "no c8 counts,"),
        (
            r#"{"counts":{"":1,"tok_rare":0}}"#,
            "a c8 count for an empty string (\"\"), which ",
        ),
        (
            r#"{"counts":{"z":"4x","b":true,"c":null,"d":{},"a":-1,"e":1.5,"f":1e20,"g":"","tok_rare":2}}"#,
            "a c8 count that is not a whole number (\"a\", \"b\", \"c\", \"d\", \"e\", \"f\", \"g\", \"z\")",
        ),
        (
            "{\"counts\":{\"\u{e9}\":\"x\",\"\u{3b1}\":\"\u{663}\",\"b\":\"1\\n\"}}",
            "not a whole number (\"b\", \"\u{e9}\", \"\u{3b1}\")",
        ),
        (
            r#"{"counts":{"tok_rare":0,"a":1}}"#,
            "a c8 count of 0 (\"tok_rare\"), which ",
        ),
        (
            r#"{"counts":{"tok_rare":0,"a":"00"}}"#,
            "c8 counts of 0 (\"a\", \"tok_rare\"), which ",
        ),
        (
            r#"{"counts":{"tok_rare":2},"rare_max":0}"#,
            "no rare string: c8.rare_max is 0,",
        ),
        (
            r#"{"counts":{"tok_rare":2},"rare_max":"00"}"#,
            "no rare string: c8.rare_max is 0,",
        ),
        (
            r#"{"counts":{"tok_rare":2},"rare_max":"01"}"#,
            "every c8 count is above c8.rare_max 1,",
        ),
        (
            r#"{"counts":{"tok_rare":"99999999999999999999999"},"rare_max":"99999999999999999999"}"#,
            "every c8 count is above c8.rare_max 1e+20,",
        ),
    ] {
        w.baseline(&doc(c8, C9));
        let needs = [bad, need, "SMOKE FAIL c8\n"];
        w.check(&args, &needs);
        let mut skip = args.clone();
        skip.push(b"--skip-cli");
        w.check(&skip, &needs);
    }
    // the file holds tok_rare 2, tok_one 1, tok_common 5
    let all = "ok c8 (3 rare strings found; 0 common words not compared)";
    for (max, need) in [
        ("", all),
        (r#","rare_max":null"#, all),
        (r#","rare_max":true"#, all),
        (r#","rare_max":[3]"#, all),
        (r#","rare_max":3.5"#, all),
        (r#","rare_max":-1"#, all),
        (r#","rare_max":"3 ""#, all),
        (r#","rare_max":"99999999999999999999""#, all),
        (r#","rare_max":1e1"#, all),
        (r#","rare_max":5"#, all),
        (
            r#","rare_max":2.0"#,
            "2 rare strings found; 1 common word not",
        ),
        (
            r#","rare_max":"002""#,
            "2 rare strings found; 1 common word not",
        ),
        (
            r#","rare_max":1"#,
            "1 rare string found; 2 common words not",
        ),
    ] {
        let c8 = format!(r#"{{"counts":{{"tok_rare":2,"tok_one":"01","tok_common":5.0}}{max}}}"#);
        w.baseline(&doc(&c8, C9));
        w.check(&args, &[need, "SMOKE PASS"]);
    }
    for (counts, need) in [
        (
            r#""tok_rare":1"#,
            "info c8 \"tok_rare\" 1 -> 2 (still there: information only)\n",
        ),
        (
            r#""tok_rare":"3""#,
            "info c8 \"tok_rare\" 3 -> 2 (still there",
        ),
        (
            r#""tok_common":9"#,
            "info c8 \"tok_common\" 9 -> 5 (a common word",
        ),
        (
            r#""no such":9"#,
            "info c8 \"no such\" 9 -> 0 (a common word",
        ),
        (
            r#""no such":1"#,
            "FAIL c8 (gone: \"no such\" 1 -> 0)\nok c9",
        ),
        (
            r#""no such":1,"not one":2,"tok_common":9"#,
            "(gone: \"no such\" 1 -> 0, \"not one\" 2 -> 0)\ninfo c8 \"tok_common\" 9 -> 5",
        ),
        (r#""tok_":3"#, "info c8 \"tok_\" 3 -> 8 (still"),
    ] {
        let c8 = format!(r#"{{"counts":{{{counts},"tok_one":1}},"rare_max":3}}"#);
        w.baseline(&doc(&c8, C9));
        w.check(&args, &[need]);
    }
    // names outside ASCII: characters are looked for as Latin-1 bytes; a broken text's are bytes
    let mut file = stub("").into_bytes();
    file.extend_from_slice(b"# \xe9t\xe9 \xc3\xa9 \xce\xb1 \xff\n");
    w.exec("bin/2.1.999", &file);
    let c8 =
        "{\"counts\":{\"\u{e9}\":3,\"\u{c3}\u{a9}\":1,\"\u{3b1}\":2,\"\\u00ff\":1,\"tok_one\":7}}";
    w.baseline(&doc(c8, C9));
    let needs = [
        "\"\u{e9}\" 3 -> 2 (still there",
        "(gone: \"\u{3b1}\" 2 -> 0)",
        "\"tok_one\" 7 -> 1",
    ];
    w.check(&args, &needs);
    let raw = [
        &br#"{"cc_version":""#[..],
        b"\xe9",
        br#"","c8":{"counts":{""#,
        b"\xff",
        br#"":2,"tok_one":1}}}"#,
    ];
    w.put("p/assets/canary-baseline.json", &raw.concat());
    w.check(&args, &["info c8 \"", " 2 -> 1 (still there", "SMOKE PASS"]);
}

/// Strings on both sides of the 8 MB border Perl reads to, and a run of one letter across it.
#[test]
fn a_big_binary_is_counted_as_in_perl() {
    let w = World::new("c8-big");
    let base = w.whole("bin/2.1.999");
    let round = 8 * 1024 * 1024;
    let c8 = r#"{"counts":{"tok_border":3,"aa":100,"aaa":1,"b":9}}"#;
    w.baseline(&doc(c8, C9));
    for shift in [1, 5, 9, 10] {
        let mut file = b"#!/bin/sh\nexit 0\n#".to_vec();
        file.resize(round - shift, b'x');
        file.extend_from_slice(b"tok_border");
        file.resize(2 * round - shift - 3000, b'y');
        file.resize(2 * round - shift, b'a');
        file.extend_from_slice(b"aaaaaaab tok_bordertok_border");
        w.exec("bin/2.1.999", &file);
        w.check(
            &words(&base),
            &["ok c8 (4 rare strings", "\"aa\" 100 -> 15"],
        );
    }
}

#[test]
fn the_declarations_hash_as_in_perl() {
    let w = World::new("c9");
    let mut base = w.whole("bin/2.1.999").to_vec();
    base.push(b"--skip-cli".to_vec());
    let args = words(&base);
    let ok = "ok c9 (3 declarations; Claude Code 2.1.999 types)\n";
    let edit = |from: &str, to: &str| {
        assert!(TYPES.contains(from), "{from}");
        TYPES.replacen(from, to, 1).into_bytes()
    };
    let head = "// Written by Claude Code 2.1.999.";
    let crlf = TYPES.replace('\n', "\r\n").into_bytes();
    let files: Vec<(Vec<u8>, &str)> = vec![
        (
            LATER.into(),
            "ok c9 (3 declarations; Claude Code 2.2.0 types)\n",
        ),
        (
            LATER.replace("(k: string)", "(k: number)").into(),
            "FAIL c9 (changed: $.store)\n",
        ),
        (
            LATER.replace("export type Get ", "type Get ").into(),
            "FAIL c9 (changed: $.store)\n",
        ),
        (crlf, ok),
        (
            edit("a: string;", "a:  string;"),
            "FAIL c9 (changed: Alpha)\nSMOKE",
        ),
        (edit("a: string;", "\ta: string; \x0b"), ok),
        (edit("a: string;", "\u{a0}a: string;"), "changed: Alpha"),
        (edit("// a note", "/* a */ /* b */ // c"), ok),
        (edit("// a note", "/* a // */"), ok),
        (edit("// a note", "/*/ a */"), ok),
        (edit("// a note", "/* a */ */"), "changed: Alpha"),
        (edit("// a note", "/* a\n b */ /* c"), ok),
        (edit("// a note", "/* a\n b */ c"), "changed: Alpha)"),
        (edit("lines */ b", "lines b"), "changed: Alpha)"),
        (edit("// a note", "//* a"), "changed: Alpha)"),
        (edit("// a note", "//* a */"), "changed: Alpha"),
        (edit("a: string;", "a:/*x*/ string;"), ok),
        (edit("a: string;", "a: string;/{*}/*/"), "changed: Alpha"),
        (edit("  };\n  store", "  }; ;\n  store"), "changed: Alpha"),
        (edit("  };\n  store", "  }\n  store"), "changed: Alpha"),
        (edit("  };\n  store", "  ]);\n  store"), "changed: Alpha"),
        (
            edit("  export type Alpha = {", "  export type Alpha = 1; {"),
            "changed: Alpha",
        ),
        (
            edit(
                "  export type Alpha",
                "  export type Alpha: x;\n  export type Alpha",
            ),
            "changed: Alpha",
        ),
        (
            edit("export type Alpha", "/* */ export type Alpha"),
            "changed: Alpha",
        ),
        (
            edit("version: () => Promise<V>;", "version: () => Promise<V>"),
            "changed: version",
        ),
        (edit(head, "// Written by Claude Code 2.1.999"), ok),
        (
            edit(head, "// Written by Claude Code x..\r"),
            "Claude Code x. types",
        ),
        (
            edit(head, "// Written by Claude Code 2 1."),
            "ok c9 (3 declarations)\n",
        ),
        (
            edit(head, " // Written by Claude Code 2.1.999."),
            "ok c9 (3 declarations)\n",
        ),
        (edit(head, ""), "ok c9 (3 declarations)\n"),
        (
            [
                &b"// Written by Claude Code \xff\xc3\xa9.\n"[..],
                TYPES.as_bytes(),
            ]
            .concat(),
            "Claude Code \u{fffd}\u{e9} types",
        ),
        (b"".to_vec(), "FAIL c9 (changed: Alpha, $.store, version)\n"),
        (
            b"\n\n\n".to_vec(),
            "FAIL c9 (changed: Alpha, $.store, version)\n",
        ),
    ];
    for (file, need) in files {
        w.put("types.d.ts", &file);
        w.check(&args, &[need]);
    }
    w.put("types.d.ts", TYPES.as_bytes());
    // the baseline's own forms
    let one = r#"{"name":"version","start_re":"^\\s*version: "}"#;
    let v = r#""version":"27f7f41049451860""#;
    let forms: &[(&str, &str)] = &[
        ("null", "skip c8 (skipped by flag)\nSMOKE PASS"),
        ("[]", "skip c8 (skipped by flag)\nSMOKE PASS"),
        ("{}", "ok c9 (0 declarations; "),
        (
            r#"{"specs":[],"hashes":null,"also":null}"#,
            "ok c9 (0 declarations; ",
        ),
        (&format!(r#"{{"specs":[{one}]}}"#), "changed: version"),
        (
            &format!(r#"{{"specs":[{one}],"hashes":{{{v}}}}}"#),
            "ok c9 (1 declarations; ",
        ),
        (
            &format!(r#"{{"specs":[{one}],"hashes":{{"version":[]}}}}"#),
            "changed: version",
        ),
        (
            &format!(
                r#"{{"specs":[{one}],"hashes":{{"version":null}},"also":{{"version":[{{}}]}}}}"#
            ),
            "changed: version",
        ),
        (
            &format!(
                r#"{{"specs":[{one}],"also":{{"version":[{{}},{{"specs":[{one}],"hashes":{{{v}}}}}]}}}}"#
            ),
            "ok c9 (1 decl",
        ),
        (
            &format!(
                r#"{{"specs":[{one}],"also":{{"other":[{{"specs":[{one}],"hashes":{{{v}}}}}]}}}}"#
            ),
            "changed: version",
        ),
        // a pattern that takes every line starts at the first, which is a comment
        (
            r#"{"specs":[{"name":"x","start_re":""}],"hashes":{"x":"e3b0c44298fc1c14"}}"#,
            "changed: x",
        ),
        (
            r#"{"specs":[{"name":1,"start_re":"^\\s*version: "}],"hashes":{"1":"27f7f41049451860"}}"#,
            "ok c9 (1 decl",
        ),
        (
            "{\"specs\":[{\"name\":\"\u{e9}\",\"start_re\":\"\u{e9}|version: \"},{\"name\":\"\u{3b1}\",\"start_re\":\"no\"}],\"hashes\":{\"\u{e9}\":\"27f7f41049451860\"}}",
            "FAIL c9 (changed: \u{3b1})",
        ),
    ];
    for (c9, need) in forms {
        w.baseline(&doc(C8, c9));
        w.check(&args, &[need]);
    }
    w.baseline(&doc(C8, C9));
    // files that are none
    std::fs::create_dir_all(w.0.join("dir")).unwrap();
    let (r, bin) = (w.at("w"), w.at("bin/2.1.999"));
    w.put("shut.d.ts", TYPES.as_bytes());
    w.mode("shut.d.ts", 0);
    for (name, need) in [
        (w.at("dir"), "FAIL c9 (no type declarations at "),
        (w.at("nosuch"), "FAIL c9 (no type declarations at "),
        (w.at("shut.d.ts"), "FAIL c9 (no type declarations at "),
        (
            b"no\xff\xc3\xa9".to_vec(),
            "FAIL c9 (no type declarations at no",
        ),
        (b"../types.d.ts".to_vec(), ok),
        (
            b"~/../types.d.ts".to_vec(),
            "FAIL c9 (no type declarations at ~/",
        ),
    ] {
        let args: Args = &[
            b"--root",
            &r,
            b"--claude",
            &bin,
            b"--skip-cli",
            b"--types",
            &name,
        ];
        w.check(args, &[need]);
    }
}

#[test]
fn the_bundled_declarations_are_found_as_perl_finds_them() {
    let w = World::new("bundled");
    let (r, bin) = (w.at("w"), w.at("bin/2.1.999"));
    let args: Args = &[b"--root", &r, b"--claude", &bin, b"--skip-cli"];
    let uid = {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(&w.0).unwrap().uid()
    };
    let end = "plugin-authoring/types/claude-code.d.ts";
    // one per-process folder: its declarations, a mark that tells which file was read, its time
    let put = |root: &str, name: &str, first: &str, body: &str, at: u64| {
        let f = format!("{root}/claude-{uid}/bundled-skills/2.1.999/{name}/{end}");
        w.put(&f, format!("{first}{body}").as_bytes());
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(at);
        let file = std::fs::File::options().write(true).open(w.0.join(&f));
        file.unwrap().set_modified(t).unwrap();
    };
    let gone = |d: &str| std::fs::remove_dir_all(w.0.join(d)).unwrap();
    let body = TYPES.split_once('\n').unwrap().1;
    let without = |name: &str| body.replace(name, "gone");
    let (no_a, no_s, no_v) = (without("Alpha"), without("store"), without("version"));
    let head = "// Written by Claude Code 2.1.999.\n";
    let none = "FAIL c9 (no type declarations for Claude Code 2.1.999: type ";
    w.check(args, &[none]);
    put("cc", "b", head, body, 1000);
    w.check(args, &["ok c9 (3 declarations; Claude Code 2.1.999 types)"]);
    put("cc", "a", head, &no_a, 1001);
    w.check(args, &["changed: Alpha"]);
    put("cc", "c", head, &no_s, 1001);
    w.check(args, &["changed: $.store"]);
    put("cc", "0", head, &no_v, 1002);
    w.check(args, &["changed: version"]);
    // newer files that do not count: another version, no header, empty, a folder, a link
    put(
        "cc",
        "d",
        "// Written by Claude Code 2.1.998.\n",
        body,
        2000,
    );
    put("cc", "e", "// Written by Claude Code 2.1.999\n", body, 2000);
    put("cc", "f", "", body, 2000);
    put("cc", "g", "", "", 2000);
    let skills = format!("cc/claude-{uid}/bundled-skills/2.1.999");
    w.put(&format!("{skills}/file"), b"x");
    std::fs::create_dir_all(w.0.join(format!("{skills}/h/{end}"))).unwrap();
    std::fs::create_dir_all(w.0.join(format!("{skills}/i/plugin-authoring/types"))).unwrap();
    let to = w.0.join("types.d.ts");
    std::os::unix::fs::symlink(&to, w.0.join(format!("{skills}/i/{end}"))).unwrap();
    w.check(args, &["changed: version"]);
    // header forms that count
    put("cc", "j", &head.replace('\n', "\r\n"), &no_a, 3000);
    w.check(args, &["changed: Alpha"]);
    put("cc", "k", head.trim_end(), "", 3001);
    w.check(args, &["changed: Alpha, $.store, version"]);
    // --types wins; a version with a `/` has none; the folder's own spellings
    let types = w.at("types.d.ts");
    let with: Vec<&[u8]> = args
        .iter()
        .copied()
        .chain([&b"--types"[..], &types])
        .collect();
    w.check(&with, &["ok c9"]);
    w.exec("bin/cc", stub("echo 2.1.999/x").as_bytes());
    let cc = w.at("bin/cc");
    let slash: Args = &[b"--root", &r, b"--claude", &cc, b"--skip-cli"];
    w.check(slash, &["no type declarations for Claude Code 2.1.999/x: "]);
    gone("cc");
    put("sp c [x]*", "a", head, body, 1000);
    std::os::unix::fs::symlink("sp c [x]*", w.0.join("cc")).unwrap();
    w.check(args, &["ok c9"]);
    let rel = OsStr::new("../sp c [x]*");
    w.check_with(args, &[("CLAUDE_CODE_TMPDIR", rel)], &|| {}, &["ok c9"]);
    let slashes = OsString::from_vec([&w.at("cc")[..], b"//"].concat());
    w.check_with(
        args,
        &[("CLAUDE_CODE_TMPDIR", &slashes)],
        &|| {},
        &["ok c9"],
    );
}

#[test]
fn where_the_rows_go_matches_perl() {
    let w = World::new("rows \u{e9}");
    let (bin, types) = (w.at("bin/2.1.999"), w.at("types.d.ts"));
    let tail: [&[u8]; 5] = [b"--claude", &bin, b"--types", &types, b"--skip-cli"];
    let with =
        |more: &[&[u8]]| -> Vec<Vec<u8>> { more.iter().chain(&tail).map(|a| a.to_vec()).collect() };
    // the default root, a folder of the settings, one of the environment, one of the flag
    let empty_home = || {
        std::fs::remove_dir_all(w.0.join("home")).unwrap();
        std::fs::create_dir_all(w.0.join("home")).unwrap();
    };
    w.check_with(
        &words(&with(&[])),
        &[],
        &empty_home,
        &["home/", "smoke.classic.jsonl 600"],
    );
    empty_home();
    let logs = OsString::from_vec(w.at("logs"));
    let env = [("CLAUDE_PLUGIN_OPTION_LOG_DIR", logs.as_os_str())];
    let r = w.at("w");
    w.check_with(
        &words(&with(&[b"--root", &r])),
        &env,
        &|| {},
        &["logs/smoke.classic.jsonl"],
    );
    let l = w.at("logs");
    let args = with(&[b"--root", &r, b"--log-dir", &l, b"--sid", SID]);
    w.check(
        &words(&args),
        &["logs/0b5e7a10-1111-4222-8333-444455556666.classic.jsonl 600"],
    );
    let name = w.0.join("p/.claude-plugin/plugin.json");
    let m = std::fs::read_to_string(name).unwrap();
    let brand = m[m.find("\"name\"").unwrap() + 6..]
        .split('"')
        .nth(1)
        .unwrap()
        .to_string();
    let set = format!(
        r#"{{"pluginConfigs":{{"{brand}@m":{{"options":{{"log_dir":"{}"}}}}}}}}"#,
        w.0.join("logs").display()
    );
    w.put("home/.claude/settings.json", set.as_bytes());
    w.check(
        &words(&with(&[b"--root", &r])),
        &["logs/smoke.classic.jsonl"],
    );
    w.put("home/.claude/settings.json", b"{}");
    // a refused folder: the default root's; that one refused too: the answer alone
    let st = Command::new("git")
        .args(["init", "-q"])
        .arg(w.0.join("wt"))
        .status();
    assert!(st.unwrap().success());
    let (root, log) = (w.at("wt/h"), w.at("wt/l"));
    let args = with(&[b"--root", &root, b"--log-dir", &log]);
    let args = words(&args);
    let needs = ["exit Some(0)", "SMOKE PASS 2.1.999\n"];
    let t = w.check_with(&args, &[], &empty_home, &needs);
    assert!(t.contains("/.watch/smoke.classic.jsonl 600"), "{t}");
    let state = OsString::from_vec(w.at("wt/state"));
    let env = [("XDG_STATE_HOME", state.as_os_str())];
    let t = w.check_with(&args, &env, &empty_home, &needs);
    assert!(!t.contains("smoke_pass"), "{t}");
    // a watch folder that cannot be written: no row; with a due mark to clear, an error
    let args = with(&[b"--root", &r]);
    let shut = |data: &'static [u8]| {
        let w = &w;
        move || {
            w.put("w/.watch/version.json", data);
            w.mode("w/.watch", 0o555);
        }
    };
    w.check_with(
        &words(&args),
        &[],
        &shut(b"{}"),
        &["exit Some(0)", "SMOKE PASS"],
    );
    let due = shut(br#"{"smokeDue":"1"}"#);
    let needs = [
        "exit Some(70)",
        "ok c9",
        "--stderr\nerror: create ",
        ".tmp-X: ",
    ];
    let t = w.check_with(&words(&args), &[], &due, &needs);
    assert!(!t.contains("SMOKE"), "{t}");
}

#[test]
fn a_missing_baseline_fails_as_in_perl() {
    let w = World::new("base");
    let base = w.whole("bin/2.1.999");
    let missing = "FAIL baseline (assets/canary-baseline.json missing)\nok validate (exit 0)\nok test (exit 0)\nSMOKE FAIL baseline\n";
    for doc in ["", "{", "[]", "1", "null", "\"x\"", "{} x"] {
        w.baseline(doc);
        w.check(&words(&base), &[missing]);
    }
    std::fs::remove_file(w.0.join("p/assets/canary-baseline.json")).unwrap();
    w.check(&words(&base), &[missing]);
    for (v, need) in [
        ("2.10", "(Claude Code 2.1)"),
        ("true", "(Claude Code true)"),
        ("\"\u{e9} \u{3b1}\"", "(Claude Code \u{e9} \u{3b1})"),
    ] {
        w.baseline(&format!(r#"{{"cc_version":{v}}}"#));
        w.check(
            &words(&base),
            &[need, "FAIL c8 (the baseline has no c8 part"],
        );
    }
}

/// A baseline Perl warns about or dies on, one with a pattern only Perl takes, and a user's
/// pattern of that kind: the call is Perl's, found before any child starts.
#[test]
fn a_call_that_is_perls_gets_perls_answer() {
    let w = World::new("perl");
    let base = w.whole("bin/2.1.999");
    let args = words(&base);
    let spec = |re: &str| format!(r#"{{"specs":[{{"name":"x","start_re":"{re}"}}]}}"#);
    let docs = [
        (r#"{"c8":null}"#.to_string(), "Use of uninitialized value"),
        (
            r#"{"cc_version":null}"#.into(),
            "Use of uninitialized value",
        ),
        (doc(C8, r#"{"specs":"x"}"#), "error: Can't use string"),
        (doc(C8, r#"{"specs":["x"]}"#), "error: Can't use string"),
        (
            doc(C8, r#"{"specs":[{"start_re":"x"}]}"#),
            "Use of uninitialized value",
        ),
        (doc(C8, r#"{"also":[1]}"#), "ok c9 (0 declarations"),
        (doc(C8, &spec("(")), "error: Unmatched ( in regex"),
        (doc(C8, &spec("\\\\Gversion")), "FAIL c9 (changed: x)"),
        (doc(C8, &spec("a\\\\Kb")), "FAIL c9 (changed: x)"),
    ];
    let quiet = format!("#!/bin/sh\necho ran >> \"$STUB_LOG\"\nexit 0\n{STRINGS}");
    w.exec("bin/2.1.999", quiet.as_bytes());
    let both = |need: &str| {
        let refused = w.run(true, &args, &[], &|| {});
        let want = "exit Some(3)\nREFUSED: helper-runtime\n--stderr\n--files\n";
        let got = refused.text();
        assert!(got.starts_with(want), "{got}");
        assert!(
            !w.0.join("log").exists() && !w.0.join("w").exists(),
            "{got}"
        );
        // STORE_HELPER is the hand-over's own now
        let native = w.run(true, &args, &[("STORE_HELPER", OsStr::new(""))], &|| {});
        let perl = w.run(false, &args, &[], &|| {});
        let (n, p) = (native.text(), perl.text());
        assert!(native == perl, "== native\n{n}\n== perl\n{p}");
        assert!(p.contains(need), "no {need:?} in\n{p}");
        assert_eq!(p.matches("ran\n").count(), 2, "{p}");
    };
    for (d, need) in &docs {
        w.baseline(d);
        both(need);
    }
    w.baseline(&doc(C8, C9));
    let name = std::fs::read_to_string(w.0.join("p/.claude-plugin/plugin.json")).unwrap();
    let brand = name[name.find("\"name\"").unwrap() + 6..]
        .split('"')
        .nth(1)
        .unwrap()
        .to_string();
    let set = format!(
        r#"{{"pluginConfigs":{{"{brand}@m":{{"options":{{"ticket_pattern":"\\GAB-\\d+"}}}}}}}}"#
    );
    w.put("home/.claude/settings.json", set.as_bytes());
    both("SMOKE PASS 2.1.999\n");
}

/// The hand-over comes before the root checks, which ask git: git runs once a check, as in Perl.
#[test]
fn the_hand_over_asks_git_nothing() {
    let w = World::new("before-git");
    let _ = std::fs::remove_dir_all(w.0.join("wt"));
    std::fs::create_dir_all(w.0.join("wt/h")).unwrap();
    w.put("wt/.gitignore", b"h/\n");
    let git = |args: &[&str]| {
        let mut c = Command::new("git");
        let c = c.arg("-C").arg(w.0.join("wt")).args(args);
        assert!(c.output().unwrap().status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    w.baseline(&doc(
        C8,
        r#"{"specs":[{"name":"x","start_re":"\\Gversion"}]}"#,
    ));
    let mut args = w.whole("bin/2.1.999");
    args[1] = w.at("wt/h");
    let trace = w.0.join("logs/trace");
    let env = [
        ("STORE_HELPER", OsStr::new("")),
        ("STORE_TEST_TRACE", trace.as_os_str()),
    ];
    let steps = |native: bool| {
        let a = w.run(native, &words(&args), &env, &|| {});
        let _ = std::fs::remove_dir_all(w.0.join("wt/h/.watch"));
        let t = std::fs::read_to_string(&trace).unwrap();
        assert!(a.text().contains("FAIL c9 (changed: x)"), "{}", a.text());
        t
    };
    let perl = steps(false);
    assert!(perl.contains("git"), "{perl}");
    assert_eq!(steps(true), perl);
}

/// For a stub: its whole environment into the log, but for what a shell or a perl in between adds.
const SHOW_ENV: &str = "{ env | LC_ALL=C sort | grep -v -e '^_=' -e '^SHLVL=' -e '^VERSIONER_'; echo ran; } >> \"$STUB_LOG\"\n";

impl World {
    /// What the stubs logged under the launcher's Perl route, which this helper's own run must log
    /// too; how often one ran.
    fn same_child_env(&self, path: &[u8], args: Args, make: &dyn Fn()) -> usize {
        let caller = [
            ("PATH", OsStr::from_bytes(path)),
            ("PERL5OPT", OsStr::new("-Mstrict")),
            ("PERL5LIB", OsStr::new("/x/lib")),
            ("PERLLIB", OsStr::new("/y/lib")),
            ("PERL5DB", OsStr::new("1")),
            ("PERL_UNICODE", OsStr::new("0")),
            ("PERLIO", OsStr::new(":unix")),
            ("KEPT", OsStr::new("yes")),
        ];
        let log = || std::fs::read_to_string(self.0.join("log")).unwrap();
        let name = std::fs::read_dir(self.0.join("p/scripts"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_str().unwrap().ends_with("-store"))
            .unwrap();
        let _ = std::fs::remove_file(self.0.join("log"));
        make();
        // STORE_HELPER=perl is in the environment: the launcher runs the Perl helper
        let mut c = Command::new("/bin/sh");
        c.arg(&name);
        let perl = (self.answer(c, args, &caller, true).code, log());
        // the launcher keeps these two for either helper
        let mut env = caller.to_vec();
        env.push(("STORE_ORIG_PERL5LIB", OsStr::new("/x/lib")));
        env.push(("STORE_ORIG_PERLLIB", OsStr::new("/y/lib")));
        let native = (self.run(true, args, &env, make).code, log());
        assert_eq!(native, perl);
        let count = |l: &str| native.1.lines().filter(|x| *x == l).count();
        let ran = count("ran");
        assert_eq!((count("KEPT=yes"), count("PERL_BADLANG=0")), (ran, ran));
        for gone in ["PERL5OPT=", "PERL5LIB=", "PERLIO=", "STORE_PLUGIN_ROOT="] {
            assert!(!native.1.lines().any(|l| l.starts_with(gone)), "{gone}");
        }
        ran
    }

    /// A work tree `wt` whose `h`, for a root there, git ignores.
    fn work_tree(&self) {
        let _ = std::fs::remove_dir_all(self.0.join("wt"));
        std::fs::create_dir_all(self.0.join("wt/h")).unwrap();
        self.put("wt/.gitignore", b"h/\n");
        let mut c = Command::new("git");
        c.arg("-C").arg(self.0.join("wt")).args(["init", "-q"]);
        assert!(c.output().unwrap().status.success());
    }

    /// A PATH whose git does this first.
    fn git_that(&self, does: &str) -> Vec<u8> {
        let stub = format!("#!/bin/sh\n{does}PATH=/usr/bin:/bin\nexec git \"$@\"\n");
        self.exec("git/git", stub.as_bytes());
        [&self.at("git")[..], b":/usr/bin:/bin"].concat()
    }
}

/// Claude's own children and git, which the root checks ask, get what the launcher gives them on
/// the Perl route: either can be a script that runs a perl.
#[test]
fn the_children_get_the_environment_of_the_perl_route() {
    let w = World::new("perl-vars");
    let stub = format!("#!/bin/sh\n{SHOW_ENV}exit 0\n{STRINGS}");
    w.exec("bin/2.1.999", stub.as_bytes());
    let mut base = w.whole("bin/2.1.999");
    assert_eq!(w.same_child_env(b"/usr/bin:/bin", &words(&base), &|| {}), 2);
    let path = w.git_that(SHOW_ENV);
    base[1] = w.at("wt/h");
    let mut args = words(&base);
    args.push(b"--skip-cli");
    assert!(w.same_child_env(&path, &args, &|| w.work_tree()) > 0);
}

/// A baseline that another one replaces during the root checks: the one that is there after them
/// counts, as in Perl, and one only Perl takes is Perl's still.
#[test]
fn the_baseline_after_the_root_checks_counts() {
    let w = World::new("late-baseline");
    // a shell's word, whatever the temp folder is called
    let at = |rel: &str| {
        let p = w.0.join(rel).to_str().unwrap().replace('\'', r"'\''");
        format!("'{p}'")
    };
    let path = w.git_that(&format!(
        "[ ! -f {0} ] || mv {0} {1}\n",
        at("next.json"),
        at("p/assets/canary-baseline.json")
    ));
    let mut base = w.whole("bin/2.1.999");
    base[1] = w.at("wt/h");
    let mut args = words(&base);
    args.push(b"--skip-cli");
    let perls = r#"{"specs":[{"name":"x","start_re":"\\Gversion"}]}"#;
    for (next, says, handed) in [
        (doc(C8, C9), "SMOKE PASS 2.1.999\n", false),
        (doc(r#"{"counts":{}}"#, C9), "SMOKE FAIL c8\n", false),
        (doc(C8, perls), "SMOKE FAIL c9\n", true),
    ] {
        let before = || {
            w.work_tree();
            w.baseline(&doc(C8, C9));
            w.put("next.json", next.as_bytes());
            w.put("wt/h/.watch/version.json", b"{\"smokeDue\":\"2.1.9\"}\n");
        };
        let path = ("PATH", OsStr::from_bytes(&path));
        let routed = [path, ("STORE_HELPER", OsStr::new(""))];
        let perl = w.run(false, &args, &routed, &before);
        let native = w.run(true, &args, &routed, &before);
        assert!(perl.text().contains(says), "{}", perl.text());
        assert!(
            native == perl,
            "== native\n{}\n== perl\n{}",
            native.text(),
            perl.text()
        );
        // with no Perl to take it, it is no pass
        let alone = w.run(true, &args, &[path], &before);
        assert_eq!(alone.code == Some(3), handed, "{}", alone.text());
        let due = alone.text().contains("smokeDue");
        assert_eq!(due, says != "SMOKE PASS 2.1.999\n", "{}", alone.text());
    }
}

/// The comparison can fail: another file, a changed row, one more line on stdout.
#[test]
fn a_difference_shows() {
    let w = World::new("red");
    let base = w.whole("bin/2.1.999");
    let args = words(&base);
    let perl = w.run(false, &args, &[], &|| {});
    assert!(w.run(true, &args, &[], &|| {}) == perl);
    let more = || w.put("w/.watch/x", b"");
    assert!(w.run(true, &args, &[], &more) != perl);
    let now = [(
        "STORE_TEST_NOW",
        OsStr::new("2026-10-21T14:05:13.345+03:00"),
    )];
    assert!(w.run(true, &args, &now, &|| {}) != perl);
    w.put("types.d.ts", LATER.as_bytes());
    assert!(w.run(true, &args, &[], &|| {}) != perl);
}
