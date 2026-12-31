//! Package D1's functions against their Perl twins, as tests/cmd_sweep.rs does it: the same calls go to
//! `store __test corelib` (src/skills/testrest.rs) and to plugin/helper/lib (tests/skills_rest_ref.pl)
//! over the same files, and every answer must be the same, a string's kind included.
#![cfg(unix)]

mod common;

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    let dir = dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    std::fs::canonicalize(PathBuf::from(dir).join("..")).unwrap()
}

/// A temp folder, removed at the end.
struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = common::fresh_dir(&format!("d1-{tag}"));
        Tmp(std::fs::canonicalize(&p).unwrap())
    }

    /// A path below it, as text.
    fn at(&self, rel: &str) -> String {
        self.0.join(rel).to_str().unwrap().to_string()
    }

    /// A file below it, its folders made.
    fn put(&self, rel: &str, text: impl AsRef<[u8]>) {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn dir(&self, rel: &str) {
        std::fs::create_dir_all(self.0.join(rel)).unwrap();
    }

    fn link(&self, rel: &str, to: &str) {
        std::os::unix::fs::symlink(to, self.0.join(rel)).unwrap();
    }

    fn clear(&self) {
        std::fs::remove_dir_all(&self.0).unwrap();
        std::fs::create_dir(&self.0).unwrap();
    }

    fn git(&self, dir: &str, args: &[&str]) {
        let o = Command::new("git")
            .args([
                "-C",
                &self.at(dir),
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
            ])
            .args(args)
            .env("HOME", &self.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("XDG_CONFIG_HOME", &self.0)
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
    }

    /// A repository with one commit.
    fn repo(&self, dir: &str) {
        self.put(&format!("{dir}/README.md"), "r\n");
        self.git(dir, &["init", "-q", "-b", "main"]);
        self.git(dir, &["add", "-A"]);
        self.git(dir, &["commit", "-q", "-m", "fixture"]);
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One call: the function and its arguments (None: undef).
type Call = (&'static str, Vec<Option<Vec<u8>>>);

fn call<A: AsRef<[u8]>>(f: &'static str, args: &[A]) -> Call {
    (f, args.iter().map(|a| Some(a.as_ref().to_vec())).collect())
}

/// A call that needs a run context: its own arguments, then settings flags.
fn run_call(f: &'static str, sid: &str, own: &[Option<&[u8]>], flags: &[&str]) -> Call {
    let root = repo().join("plugin").to_str().unwrap().to_string();
    let mut a = vec![Some(root.into_bytes()), Some(sid.into())];
    a.extend(own.iter().map(|o| o.map(<[u8]>::to_vec)));
    a.push(Some(b"--".to_vec()));
    a.extend(flags.iter().map(|f| Some(f.as_bytes().to_vec())));
    (f, a)
}

fn line(id: usize, (f, args): &Call) -> String {
    let a: Vec<String> = args
        .iter()
        .map(|a| match a {
            Some(a) => format!("{{\"$b64\":\"{}\"}}", b64(a)),
            None => "null".into(),
        })
        .collect();
    let a = a.join(",");
    format!("{{\"id\":\"{id}\",\"in\":{{\"fn\":\"{f}\",\"args\":[{a}]}}}}\n")
}

type Env<'a> = [(&'a str, OsString)];

fn side(mut c: Command, lines: &str, env: &Env, cwd: &Path) -> Vec<String> {
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TZ", "Europe/Berlin")
        .env("HOME", cwd.join("home"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("STORE_TEST_MODE", "1")
        .env("STORE_TEST_NOW", NOW)
        .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 21 14:05:12 2026")
        .envs(env.iter().map(|(k, v)| (k, v)))
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let text = lines.to_string();
    let w = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let o = child.wait_with_output().unwrap();
    w.join().unwrap().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    // the native side answers a line it cannot take with an error of its own
    let wrong: Vec<&str> = out.lines().filter(|l| !l.contains("\"out\"")).collect();
    let err = String::from_utf8_lossy(&o.stderr);
    let first = &wrong[..wrong.len().min(3)];
    assert!(o.status.success(), "{:?}: {err} {first:?}", o.status);
    out.lines().map(String::from).collect()
}

/// The test clock.
const NOW: &str = "2026-10-21T14:05:12+02:00";

/// Runs the calls on both sides and compares each answer; `tree` makes the files the calls read and
/// write, anew before each side. The native answers.
fn same(calls: &[Call], env: &Env, cwd: &Path, tree: &dyn Fn()) -> Vec<String> {
    let lines: Vec<String> = calls.iter().enumerate().map(|(i, c)| line(i, c)).collect();
    let lines = lines.concat();
    // a git call that ran out of its 2 s on a busy host is no answer: ask again
    let settled = |start: &dyn Fn() -> Command| {
        let mut l = Vec::new();
        for _ in 0..10 {
            tree();
            l = side(start(), &lines, env, cwd);
            if with(&l, "repo-root-unchecked") == 0 {
                break;
            }
        }
        l
    };
    let p = settled(&|| {
        let mut c = Command::new("perl");
        c.arg("-I").arg(repo().join("plugin/helper/lib"));
        c.arg(repo().join("native/tests/skills_rest_ref.pl"));
        c
    });
    let n = settled(&|| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
        c.args(["__test", "corelib", "--root"].map(OsStr::new));
        c.arg(repo());
        c
    });
    assert_eq!((n.len(), p.len()), (calls.len(), calls.len()), "answers");
    let bad: Vec<String> = (0..calls.len())
        .filter(|&i| n[i] != p[i])
        .map(|i| differs(&calls[i], &n[i], &p[i]))
        .collect();
    assert!(
        bad.is_empty(),
        "{} of {} answers differ\n{}",
        bad.len(),
        calls.len(),
        bad[..bad.len().min(4)].join("\n")
    );
    n
}

/// `b:<hex>` and `c:<hex>` as text, for a reader.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("\"b:").or_else(|| rest.find("\"c:")) {
        out.push_str(&rest[..i + 3]);
        rest = &rest[i + 3..];
        let end = rest.find('"').unwrap_or(rest.len());
        let hex: Vec<u8> = (0..end / 2)
            .filter_map(|k| u8::from_str_radix(&rest[2 * k..2 * k + 2], 16).ok())
            .collect();
        out.push_str(&String::from_utf8_lossy(&hex));
        rest = &rest[end..];
    }
    out + rest
}

/// The call and both answers around the first difference.
fn differs(c: &Call, n: &str, p: &str) -> String {
    let (n, p) = (plain(n), plain(p));
    let same = n.chars().zip(p.chars()).take_while(|(a, b)| a == b).count();
    let cut = |s: &str| -> String {
        let from = same.saturating_sub(120);
        s.chars().skip(from).take(300).collect()
    };
    let show = |a: &Option<Vec<u8>>| -> String {
        let t = a.as_deref().map_or("undef".into(), String::from_utf8_lossy);
        t.chars().take(300).collect()
    };
    let args: Vec<String> = c.1.iter().map(show).collect();
    format!(
        "{} {args:?}\n  native ..{}\n  perl   ..{}",
        c.0,
        cut(&n),
        cut(&p)
    )
}

/// How many answers are not null.
fn some(answers: &[String]) -> usize {
    answers.iter().filter(|a| !a.contains("\"v\":null")).count()
}

/// How many answers hold a text.
fn with(answers: &[String], text: &str) -> usize {
    answers.iter().filter(|a| plain(a).contains(text)).count()
}

const SID: &str = "5e55a001-0c0f-4f1e-9a00-00000000a001";

#[test]
fn small_readers() {
    let t = Tmp::new("small");
    let tree = || {
        t.clear();
        t.dir("home");
        t.dir("list/sub");
        t.put("list/one", "");
        t.put("w/s/dispatch/x.json", "{}");
        let row = |v: &str| format!("{{\"type\":\"user\",\"version\":{v}}}\n");
        t.put(
            "v1",
            row("\"2.1.9\"") + &row("\"2.1.10-beta.1\"") + &row("null"),
        );
        t.put(
            "v2",
            "{\"version\":\"2.1.9\"}\n{\"version\":\"x\"}\n{\"version\":[1]}\nnot\"version\"\n",
        );
        t.put("v3", format!("{}{}", row("\"1.0.0\""), "x".repeat(70_000)));
        t.put(
            "v4",
            format!(
                "{}{}\n{}",
                row("\"1.0.0\""),
                "x".repeat(70_000),
                row("\"1.2.3\"")
            ),
        );
        t.put("v5", "");
        t.put("v6", "{\"version\":2.1}\n{\"version\":\"3.4.5\\n\"}\n");
    };
    let mut calls = vec![
        call("nonce_draw", &["s", &t.at("w")]),
        ("nonce_draw", vec![None, None]),
        call("gitignore_text", &[""; 0]),
    ];
    for max in ["0", "1", "9"] {
        calls.push(call("list_dir_max", &[&t.at("list"), max]));
    }
    calls.push(call("list_dir_max", &[&t.at("none"), "9"]));
    for v in ["v1", "v2", "v3", "v4", "v5", "v6", "none", "list"] {
        calls.push(call("version", &[t.at(v)]));
    }
    let n = same(&calls, &[], &t.0, &tree);
    assert_eq!(some(&n), 10);
}

#[test]
fn lock_views() {
    let t = Tmp::new("lock");
    let host = Command::new("uname").arg("-n").output().unwrap().stdout;
    let host = String::from_utf8(host).unwrap().trim().to_string();
    let me = std::process::id();
    let recs: Vec<String> = [
        "",
        " \n",
        "{}",
        "x",
        "{\"pid\":1",
        "[1]",
        "{\"actor\":\"m\",\"host\":\"h\",\"impl\":\"native-win\",\"pid\":77,\"sid",
        "{\"impl\":\"nat",
        "{\"pid\":999999}",
        "{\"pid\":\"999999\",\"host\":null}",
        "{\"pid\":0}",
        "{\"pid\":\"x\"}",
        "{\"pid\":ME}",
        "{\"pid\":ME,\"host\":\"HOST\"}",
        "{\"pid\":ME,\"pid_lstart\":\"Tue Oct 21 14:05:12 2025\"}",
        "{\"pid\":7,\"host\":\"other\"}",
        "{\"pid\":7,\"host\":\"ot her\"}",
        "{\"pid\":\"7x\",\"host\":\"\u{e9}\"}",
        "{\"host\":\"other\"}",
        "{\"host\":\"\"}",
        "{\"impl\":\"native-win\",\"pid\":7}",
        "{\"impl\":\"native-win\",\"pid\":7,\"host\":\"HOST\"}",
        "{\"impl\":\"native-win\",\"pid\":7,\"host\":\"PC\"}",
        "{\"impl\":\"native-win\",\"host\":\"PC\"}",
        "{\"impl\":\"native-win\"}",
        "{\"impl\":\"native-win\",\"pid\":12345678901}",
    ]
    .map(|r| r.replace("ME", &me.to_string()).replace("HOST", &host))
    .to_vec();
    let tree = || {
        t.clear();
        for (i, r) in recs.iter().enumerate() {
            t.put(&format!("l{i}"), r);
        }
        t.dir("folder");
        t.put("ro", "{}");
        std::fs::set_permissions(t.0.join("ro"), std::fs::Permissions::from_mode(0o400)).unwrap();
        t.put("\u{e9}", "{\"pid\":7,\"host\":\"other\"}");
    };
    let mut calls = Vec::new();
    let names = (0..recs.len()).map(|i| format!("l{i}"));
    for n in names.chain(["folder", "ro", "none", "\u{e9}"].map(String::from)) {
        calls.push(call("lock_state", &[t.at(&n)]));
        calls.push(call("lock_blocker", &[t.at(&n)]));
    }
    let n = same(&calls, &[], &t.0, &tree);
    assert!(with(&n, "free") > 3 && with(&n, "held") > 3 && with(&n, "stale") > 1);
    assert!(with(&n, "computer named other") == 3 && with(&n, "Task Manager") == 2);
}

#[test]
fn handoff_turns() {
    let t = Tmp::new("turn");
    let rec = |at: &str| format!("{{\"v\":1,\"reason\":\"cap\",\"opened_at\":{at}}}");
    let tree = || {
        t.clear();
        let f = |d: &str, n: &str, s: &str| t.put(&format!("{d}/handoff-turn/{n}"), s);
        f("a", "00000001.json", &rec("\"2026-10-21T14:00:00+02:00\""));
        f("a", "00000002.json", &rec("\"2026-10-21T14:01:00+02:00\""));
        f("a", "00000002.superseded", "abcdef01 \n");
        f("a", "00000003.json", &rec("\"2026-10-21T14:02:00+02:00\""));
        f("a", "00000003.closed", "ended\n");
        f("a", "00000004.json", &rec("\"2026-10-21T14:03:00+02:00\""));
        f("a", "00000004.published", "/x/\u{e9}.md\n");
        f("a", "00000005.json", "[]");
        f("a", "00000006.json", &rec("null"));
        f("a", "00000007.json", &rec("\"2026-10-21T14:07:00+02:00\""));
        f(
            "a",
            "00000008.json.x",
            &rec("\"2026-10-21T14:04:00+02:00\""),
        );
        f("b", "00000001.json", &rec("\"2026-10-21T13:05:12+02:00\""));
        f("c", "00000001.json", &rec("\"2026-10-21T13:05:11+02:00\""));
        f("d", "00000001.stage", " \n");
    };
    let mut calls = Vec::new();
    for d in ["a", "b", "c", "d", "none"] {
        calls.push(call("ht_open", &[t.at(d)]));
        for ht in [
            "00000001", "00000002", "00000004", "00000005", "0000000x", "x",
        ] {
            calls.push(call("ht_record", &[&t.at(d), ht]));
            calls.push(call("ht_bind", &[&t.at(d), ht, "/new/\u{e9}"]));
            calls.push(call("ht_mark", &[&t.at(d), ht, "/new/h.md"]));
            calls.push(call("ht_mark", &[&t.at(d), ht, "/new/h2.md"]));
            calls.push(call("ht_lines", &[&t.at(d), ht]));
        }
    }
    let n = same(&calls, &[], &t.0, &tree);
    assert!(with(&n, "bad ht") > 10 && with(&n, "superseded_by") > 4);
}

#[test]
fn job_rows() {
    let t = Tmp::new("jobs");
    let rows = [
        "{\"ev\":\"job\",\"task_id\":\"b1\",\"n\":1}",
        "{\"ev\":\"stop\",\"task_id\":\"b1\"}",
        "{\"ev\":\"job\",\"task_id\":\"b2\",\"n\":2}",
        "{\"ev\":\"job\",\"task_id\":\"b\\u0032\",\"n\":3}",
        "{\"ev\":\"job\",\"task\\u005fid\":\"b3\",\"n\":4}",
        "{\"ev\":\"job\",\"task_id\" : \"b4\",\"x\":{\"task_id\":\"b9\"}}",
        "{\"ev\":\"job\",\"task_id\":7}",
        "{\"ev\":\"job\",\"task_id\":[\"b5\"]}",
        "{\"ev\":\"job\",\"n\":5}",
        "{\"ev\":\"job\",\"task_id\":null}",
        "{\"ev\":\"job\",\"task_id\":\"a\\/b\"}",
        "{\"ev\":\"job\",\"task_id\":\"\u{e9}\"}",
        "{\"ev\":\"job\",\"task_id\":\"b1\",\"n\":6}",
        "{\"ev\":\"job\",\"task_id\":\"b1\",\"n\":7",
        "",
        "x",
    ];
    let tree = || {
        t.clear();
        t.put("s/jobs.jsonl", rows.join("\n"));
    };
    let s = t.at("s");
    let mut calls: Vec<Call> = [
        &["b1"][..],
        &["b1", "b2", "b3"],
        &["b4"],
        &["b9"],
        &["7"],
        &["b5"],
        &[""],
        &["", "b1"],
        &["a/b"],
        &["\u{e9}", "b4"],
        &["b1", "none"],
        &[],
    ]
    .iter()
    .map(|ids| {
        let mut a = vec![s.as_str()];
        a.extend(ids.iter());
        call("records_of", &a)
    })
    .collect();
    calls.push(("records_of", vec![None, Some(b"b1".to_vec())]));
    calls.push(call("records_of", &[&t.at("none"), "b1"]));
    let root = t.at("root");
    let sha = "0123456789abcdef".repeat(4);
    for p in [
        format!("{{\"sha256\":\"{sha}\",\"origin_sid\":\"o\",\"task_id\":\"b1\",\"epoch\":2}}"),
        format!("{{\"sha256\":\"{sha}\",\"epoch\":\"3\"}}"),
        format!("{{\"sha256\":\"{sha}\\n\"}}"),
        format!("{{\"sha256\":\"{sha}\",\"task_id\":\"\u{e9}\"}}"),
        "{}".to_string(),
    ] {
        let own = [Some(p.as_bytes())];
        let c = run_call("add_pending", SID, &own, &["handoff-root", &root]);
        calls.push(c);
    }
    let n = same(&calls, &[], &t.0, &tree);
    assert!(with(&n, "relaunch_pending") == 3 && with(&n, "needs sha256") == 2);
}

/// The repository-root check, over the ways a root can be refused.
#[test]
fn repo_checks() {
    let t = Tmp::new("repo");
    let tree = || {
        t.clear();
        t.repo("r");
        t.put("r/.gitignore", "ign/\n");
        t.dir("r/a/b");
        t.dir("r/ign");
        t.dir("out");
        t.link("r/lnk", "a");
        t.link("r/dang", "nowhere");
        t.link("r/a/out", &t.at("out"));
        t.repo("r/a/nested");
        t.put("r/file", "x");
        t.link("rl", &t.at("r"));
    };
    let roots = [
        ".claude/handoffs",
        "a",
        "a/b/c",
        "a//b/./c",
        "a/",
        "ign",
        "ign/x",
        "lnk",
        "lnk/x",
        "dang",
        "a/out/x",
        "a/nested",
        "a/nested/x",
        "file",
        "file/x",
        ".",
        "..",
        "a/../b",
        "/abs",
        "",
        ".git",
        "a/.GitX",
        "a/.Planning",
        "\u{e9}/x",
        ".gi",
        "a\nb",
    ];
    let mut calls = Vec::new();
    for top in ["r", "rl", "out", "none", "r/file"] {
        for r in roots {
            calls.push(call("repo_check", &[&t.at(top), r]));
        }
    }
    calls.push(("repo_check", vec![None, Some(b"a".to_vec())]));
    calls.push(("repo_check", vec![Some(b"".to_vec()), Some(b"a".to_vec())]));
    calls.push(("repo_check", vec![Some(t.at("r").into()), None]));
    let n = same(&calls, &[], &t.0, &tree);
    for why in ["escape", "symlink", "in-git-dir", "in-planning", "nested"] {
        assert!(with(&n, &format!("repo-root-{why}")) > 1, "{why}");
    }
    assert!(with(&n, "\"ignored\":\"n:1\"") > 1);
}

#[test]
fn declarations_and_exports() {
    let t = Tmp::new("decl");
    let decls = [
        "{\"version\":1,\"mode\":\"repo\"}",
        "{\"version\":\"1\",\"mode\":\"repo\",\"root\":\"docs/h\"}",
        "{\"version\":1.0,\"mode\":\"repo\"}",
        "{\"version\":true,\"mode\":\"repo\"}",
        "{\"version\":2,\"mode\":\"repo\",\"zz\":1,\"aa\":2,\"\u{e9}\":3}",
        "{\"version\":1}",
        "{\"version\":1,\"mode\":\"Repo\"}",
        "{\"version\":1,\"mode\":\"repo\",\"root\":null}",
        "{\"version\":1,\"mode\":\"repo\",\"root\":\"../x\",\"b\":1}",
        "{\"version\":1,\"mode\":\"repo\",\"root\":[]}",
        "[]",
        "{",
        "",
    ];
    let tree = || {
        t.clear();
        for (i, d) in decls.iter().enumerate() {
            t.put(&format!("d{i}/.claude/handoffs.json"), d);
        }
        t.put("big/.claude/handoffs.json", "x".repeat(4097));
        t.dir("folder/.claude/handoffs.json");
        t.dir("link/.claude");
        t.link(
            "link/.claude/handoffs.json",
            &t.at("d0/.claude/handoffs.json"),
        );
        t.put("e/README.md", "");
        t.put("e/t/a.md", "");
        t.put("e/t/.b.md", "");
        t.put("e/t/c.txt", "");
        t.put("e/t/1/2/3/4/5/deep.md", "");
        t.put("e/t/1/2/3/4/5/6/deeper.md", "");
        t.put("e/.staging/x.md", "");
        t.link("e/t/l.md", "a.md");
        t.link("e/lt", "t");
        t.put(
            "g0/.gitignore",
            ".staging/\ncompact/  \nevidence/\r\n*.tmp-*\n*.lock",
        );
        t.put("g1/.gitignore", ".staging/\n");
        t.dir("g2");
    };
    let mut calls = Vec::new();
    for i in 0..decls.len() {
        calls.push(call("declaration", &[t.at(&format!("d{i}"))]));
    }
    for d in ["big", "folder", "link", "none"] {
        calls.push(call("declaration", &[t.at(d)]));
    }
    for r in [
        "a",
        "a/b/c/d",
        "a/b/c/d/e",
        "",
        "/a",
        "a/",
        "a//b",
        ".",
        "a/..",
        ".git",
        ".GITx",
        ".Planning",
        "a b",
        "\u{e9}",
        "a\n",
        ".gi",
        "-",
        "a/.gitignore",
    ] {
        calls.push(call("valid_root", &[r]));
    }
    for d in ["e", "e/t", "e/lt", "none", "e/README.md"] {
        calls.push(call("exports", &[t.at(d)]));
    }
    for d in ["g0", "g1", "g2"] {
        calls.push(call("drift", &[t.at(d)]));
    }
    same(&calls, &[], &t.0, &tree);
}

/// repomode::decide and rc::mode over real repositories, worktrees and borrowed git dirs.
#[test]
fn modes() {
    let t = Tmp::new("mode");
    let decl = "{\"version\":1,\"mode\":\"repo\",\"root\":\"docs/h\",\"extra\":1}";
    let tree = || {
        t.clear();
        t.dir("home");
        t.dir("plain");
        for r in ["r", "bad", "ign", "nodecl", "esc"] {
            t.repo(r);
        }
        t.put("r/.claude/handoffs.json", decl);
        t.put("r/docs/h/topic/a.md", "x");
        t.put("r/docs/h/.gitignore", "compact/\n");
        t.put("bad/.claude/handoffs.json", "{}");
        t.put("ign/.claude/handoffs.json", decl);
        t.put("ign/.gitignore", "docs/\n");
        t.put("esc/.claude/handoffs.json", decl);
        t.link("esc/docs", &t.at("plain"));
        t.git("r", &["worktree", "add", "-q", &t.at("wt")]);
        t.put("wt/.claude/handoffs.json", decl);
        // a folder whose .git file points at the accepted clone, which did not make it
        t.put("fake/.git", format!("gitdir: {}\n", t.at("r/.git")));
        t.put("fake/.claude/handoffs.json", decl);
        t.put(
            "fake2/.git",
            format!("gitdir: {}\r\n", t.at("r/.git/worktrees/wt")),
        );
        t.put("fake2/.claude/handoffs.json", decl);
    };
    let mut calls = Vec::new();
    let ok = format!("{};{};{};rel", t.at("r"), t.at("ign"), t.at("gone"));
    let more = format!("{ok};{}", t.at("esc"));
    let mut k = 0;
    for roots in ["", ok.as_str(), more.as_str(), &t.at("wt")] {
        for d in [
            "r", "r/docs/h", "bad", "ign", "nodecl", "esc", "wt", "wt/docs", "fake", "fake2",
            "plain", "none",
        ] {
            k += 1;
            let root = t.at(&format!("root{k}"));
            let flags = ["handoff-root", root.as_str(), "repo-roots", roots];
            let flags = if roots.is_empty() {
                &flags[..2]
            } else {
                &flags[..]
            };
            calls.push(run_call("mode", SID, &[Some(t.at(d).as_bytes())], flags));
        }
    }
    // the settings file alone holds repo_roots, so the flag may count for nothing: files with it
    for (dir, roots) in [("in", t.at("r")), ("out", ok.clone())] {
        let root = t.at(&format!("r/{dir}"));
        let flags = ["handoff-root", root.as_str(), "repo-roots", roots.as_str()];
        calls.push(run_call("mode", SID, &[Some(t.at("r").as_bytes())], &flags));
    }
    for (top, cd) in [
        ("wt", "r/.git"),
        ("wt", "r/.git/"),
        ("r", "r/.git"),
        ("fake", "r/.git"),
        ("fake2", "r/.git"),
        ("fake2", "r/.git/worktrees/wt"),
        ("wt", "r"),
        ("none", "r/.git"),
    ] {
        calls.push(call("linked", &[t.at(top), t.at(cd)]));
        let (p, cd) = (t.at(top), t.at(cd));
        let own = [&p, &p, &cd].map(|x| Some(x.as_bytes()));
        let root = t.at("rootd");
        calls.push(run_call("decide", SID, &own, &["handoff-root", &root]));
    }
    let n = with_options(&t, &format!("\"repo_roots\":\"{more};~/x\""), &calls, &tree);
    assert!(with(&n, "\"reason\":\"b:accepted") > 3);
    for why in [
        "not-declared",
        "not-accepted",
        "repo-decl-invalid",
        "repo-root-symlink",
    ] {
        assert!(with(&n, &format!("\"reason\":\"b:{why}")) > 0, "{why}");
    }
}

/// `same` with a settings file that gives this plugin's options, for a copy of the plugin whose
/// consent folder is HOME's.
fn with_options(t: &Tmp, options: &str, calls: &[Call], tree: &dyn Fn()) -> Vec<String> {
    let own = repo().join("plugin");
    let manifest = std::fs::read_to_string(own.join(".claude-plugin/plugin.json")).unwrap();
    let at = manifest.find("\"name\"").unwrap();
    let brand = manifest[at..].split('"').nth(3).unwrap().to_string();
    let both = || {
        tree();
        t.put("plug/.claude-plugin/plugin.json", &manifest);
        let spec = std::fs::read(own.join("assets/handoff-spec.json")).unwrap();
        t.put("plug/assets/handoff-spec.json", spec);
        t.put("plug/.test-consent-home", "");
        t.put(
            "home/.claude/settings.json",
            format!("{{\"pluginConfigs\":{{\"{brand}@m\":{{\"options\":{{{options}}}}}}}}}"),
        );
    };
    let own = own.to_str().unwrap().as_bytes().to_vec();
    let mut calls = calls.to_vec();
    for a in calls.iter_mut().flat_map(|(_, a)| a.iter_mut()) {
        if a.as_ref() == Some(&own) {
            *a = Some(t.at("plug").into_bytes());
        }
    }
    same(&calls, &[], &t.0, &both)
}

#[test]
fn relaunch_settings() {
    let mut yes = 0;
    let t = Tmp::new("relaunch");
    let root = t.at("root");
    let sets = [
        "",
        "\"relaunch_auto\":\"shadow\"",
        "\"relaunch_auto\":\" OFF \"",
        "\"relaunch_auto\":\"x\"",
        "\"relaunch_auto\":true",
        "\"relaunch_quiet_s\":10",
        "\"relaunch_quiet_s\":\"4000\"",
        "\"relaunch_quiet_s\":45.5",
        "\"relaunch_quiet_s\":\"x\"",
        "\"relaunch_allow\":\"^npm run [a-z]+\\\\z;bad;^(;^make\\\\z;^(?{1})\"",
        "\"repo_roots\":\"~;~/x;rel;/;/usr;/usr/\"",
    ];
    let long = format!(
        "\"relaunch_allow\":\"{}\"",
        "^a;".repeat(34) + "^" + &"b".repeat(201)
    );
    for s in sets.iter().copied().chain([long.as_str()]) {
        let mut calls = vec![
            run_call("relaunch", SID, &[], &["handoff-root", &root]),
            run_call("repo_roots", SID, &[], &["handoff-root", &root]),
        ];
        for c in [
            "npm run dev",
            "npm run dev && x",
            "make",
            "makes",
            "\u{e9}",
            "",
            "a",
        ] {
            let own = [Some(c.as_bytes())];
            calls.push(run_call(
                "relaunch_allowed",
                SID,
                &own,
                &["handoff-root", &root],
            ));
        }
        let tree = || {
            t.clear();
            t.dir("home");
        };
        let n = with_options(&t, s, &calls, &tree);
        yes += with(&n[2..], "n:1");
        assert!(!s.contains("shadow") || with(&n[..1], "shadow") == 1);
    }
    assert!(yes >= 3, "{yes}");
}

#[test]
fn queue_modes() {
    let t = Tmp::new("queue");
    let (root, tool, plain) = (t.at("root"), t.at("tool"), t.at("plain"));
    let tree = || {
        t.clear();
        t.dir("home");
        t.put("tool", "#!/bin/sh\n");
        t.put("plain", "x");
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let f = std::fs::File::options().write(true).open(&tool).unwrap();
        f.set_modified(old).unwrap();
        let key = format!("{tool}|1700000000|10");
        let state = |sid: &str, why: &str, key: &str| {
            t.put(
                &format!("root/.watch/{sid}/queue-state.json"),
                format!("{{\"v\":1,\"key\":\"{key}\",\"why\":{why}}}"),
            );
        };
        state(SID, "\"schema\"", &key);
        state("odd", "\"other\"", &key);
        state("old", "\"exit\"", "x");
        state("fine", "null", &key);
        t.put("root/.watch/bad/queue-state.json", "x");
        t.put(
            "root/.watch/queue-caps.json",
            format!("{{\"{key}\":{{\"commands\":[null,\"list\",\"adopt:must-exist\"]}}}}"),
        );
    };
    let flags = ["handoff-root", root.as_str(), "queue-cmd", tool.as_str()];
    let mut calls = Vec::new();
    for sid in [
        None,
        Some(SID),
        Some("odd"),
        Some("old"),
        Some("fine"),
        Some("bad"),
        Some("../x"),
        Some(""),
    ] {
        for cmd in [
            None,
            Some(""),
            Some(&tool[..]),
            Some(&plain[..]),
            Some("/none"),
            Some("/usr"),
        ] {
            let own = [sid.map(str::as_bytes), cmd.map(str::as_bytes)];
            calls.push(run_call("queue_mode", SID, &own, &flags));
            calls.push(run_call("queue_mode", SID, &own, &flags[..2]));
        }
    }
    for cmd in [&tool, &plain, "/none"] {
        calls.push(run_call(
            "queue_must_exist",
            SID,
            &[Some(cmd.as_bytes())],
            &flags,
        ));
    }
    let n = same(&calls, &[], &t.0, &tree);
    assert!(with(&n, "degraded (schema)") > 1 && with(&n, "not-executable") > 3);
}
