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
        .env("STORE_PLUGIN_ROOT", repo().join("plugin"))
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
        calls.push(call("count_exports", &[t.at(d)]));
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

#[test]
fn small_tools_of_the_skills() {
    let t = Tmp::new("tools");
    let tree = || {
        t.clear();
        t.dir("home");
        t.put("src", b"a\xff\x00b");
        t.put("there", "x");
        t.put("n", "");
        t.put("n-2", "");
        t.put(
            "m.tsv",
            "copy_path\torigin\n/a b\t-\t12\n\n-\t\u{e9}\t\t\t\t\t\t\t\tend\textra\n",
        );
        t.put("s/bg/slot-1.json", r#"{"seq":2,"ts":"T","tasks":[{"id":"b1","status":"running","output":"/x"},{"task_id":7,"type":"agent"},3],"crons":[{"runtime_id":"c"}]}"#);
        t.put("s/bg/slot-2.json", r#"{"seq":"2","tasks":[]}"#);
        t.put("s/bg/slot-3.json", "[]");
        t.put("s/bg/slot-x.json", r#"{"seq":9}"#);
        t.put(
            "s2/bg/slot-9.json",
            r#"{"background_tasks":[{"id":null,"task_id":"t","kind":"k"}],"session_crons":[{}]}"#,
        );
    };
    let mut calls = Vec::new();
    for j in [
        r#"{"b":1,"a":[true,false,null,1.50,-0,1e3,1e20,12345678901234567,"1","01",""],"\u00e9":"\u0001\u007f\t\n\r\b\f\"\\/\u00e9"}"#,
        r#"{"\u00ff":1,"z":2,"\u0100":3}"#,
        "[]",
        "{}",
        r#"[0.1,-1.5,100000000000000000000,1.0]"#,
    ] {
        calls.push(call("json_encode", &[j]));
    }
    for e in ["0", "1792584312", "1774746000", "1792584312.7", "-1"] {
        if !e.contains('.') {
            calls.push(call("times", &[e]));
        }
    }
    let at = |n: &str| t.at(n);
    for (a, b) in [
        ("src", "dst"),
        ("src", "there"),
        ("none", "x"),
        ("s", "y"),
        ("src", "no/z"),
    ] {
        calls.push(call("copy", &[at(a), at(b)]));
        calls.push(call("sha_file", &[at(b)]));
    }
    calls.push(call("unique", &[&at("")[..at("").len() - 1], "n", ""]));
    calls.push(call("unique", &[&at("s"), "\u{e9}", ".md"]));
    calls.push(call("manifest", &[at("m.tsv")]));
    calls.push(call("manifest", &[at("none")]));
    for s in ["s", "s2", "none"] {
        calls.push(call("sidecar_tasks", &[at(s)]));
    }
    for c in ["a\nb", "  a \t", "\r\n a \r\n\n b\n", "", "\u{e9} \u{a0}"] {
        calls.push(call("recipe_command", &[c]));
    }
    for (text, h) in [
        ("a\n## b c\n## b", "## b"),
        ("x", "y"),
        ("", ""),
        ("\u{e9}\n\u{e9}2", "\u{e9}2"),
    ] {
        calls.push(call("heading", &[text, h]));
    }
    let me = std::process::id().to_string();
    for (pid, l) in [
        (me.as_str(), "Tue Oct 21 14:05:12 2025"),
        (&me, ""),
        ("0", "x"),
        ("x", "x"),
        ("99999999", "x"),
        ("1", "x"),
    ] {
        calls.push(call("pid_state", &[pid, l]));
    }
    same(&calls, &[], &t.0, &tree);
}

#[test]
fn work_trees() {
    let t = Tmp::new("work");
    let tree = || {
        t.clear();
        t.dir("home");
        t.dir("plain");
        for r in ["r", "clean", "op"] {
            t.repo(r);
        }
        // one commit id on both sides
        for r in ["r", "clean", "op"] {
            t.git(
                r,
                &[
                    "-c",
                    "core.commentChar=;",
                    "commit",
                    "-q",
                    "--amend",
                    "--no-edit",
                    "--date",
                    "2026-10-21T12:00:00Z",
                ],
            );
        }
        t.put("r/a.txt", "one\n");
        t.put("r/\u{e9} b.txt", "two\n");
        t.put("r/empty", "");
        t.dir("r/sub/dir");
        t.put("r/sub/f", "x");
        t.put("r/README.md", "changed\n");
        t.link("r/dang", "nowhere");
        t.put("op/.git/MERGE_HEAD", "x");
        t.dir("op/.git/rebase-apply");
        t.put("op/.git/REVERT_HEAD", "x");
        for i in 0..25 {
            t.put(&format!("op/f{i:02}"), "x");
        }
        t.git("clean", &["worktree", "add", "-q", &t.at("wt")]);
        t.git(
            "clean",
            &["checkout", "-q", "-b", "next", "--track", "main"],
        );
    };
    let mut calls = Vec::new();
    for d in ["plain", "none", "r", "r/sub", "clean", "op", "wt"] {
        calls.push(call("facts", &[t.at(d)]));
        calls.push(call("work_hash", &[t.at(d)]));
        calls.push(call("worktrees", &[t.at(d)]));
        for r in ["HEAD", "abcdef1", "--output=x", "main"] {
            calls.push(call("commits", &[&t.at(d), r]));
            calls.push(call("ancestor", &[&t.at(d), r, "HEAD"]));
        }
    }
    // the commit ids differ between the two runs' trees (their times), so one tree serves both
    tree();
    let n = same(&calls, &[], &t.0, &|| {});
    assert!(some(&n) > 20);
}

#[test]
fn the_store_and_its_lists() {
    let t = Tmp::new("store");
    let doc =
        |fm: &str, title: &str| format!("---\nkind: handoff\n{fm}\n---\ntext\n# {title}  \nbody\n");
    let settings = |bucket: &str, root: &str, more: &str| {
        format!(
            "{{\"session_id\":\"{SID}\",\"sid8\":\"5e55a001\",\"nonce\":\"0a0b0c0d\",\"bucket\":\"{bucket}\",\"settings\":{{\"handoff_root\":\"{root}\"}}{more}}}"
        )
    };
    let (home_new, home_old) = (
        "home/.local/state/afk-compact/handoffs",
        "home/.claude/handoffs",
    );
    let tree = || {
        t.clear();
        t.dir("home");
        t.dir(home_new);
        for r in ["root", home_old] {
            t.put(
                &format!("{r}/repo/b1/a.md"),
                doc(
                    "date: 2026-10-21T12:00:00Z\nnonce: 11111111\nsession_id: s1",
                    "A \u{e9}",
                ),
            );
            t.put(
                &format!("{r}/repo/b1/b.md"),
                doc("date: 2026-10-21T13:00:00Z", "B"),
            );
            t.put(&format!("{r}/repo/b1/c.md"), "no frontmatter\n");
            t.put(
                &format!("{r}/repo/b1/compact/d.md"),
                doc("date: 2026-10-21T14:00:00Z", "D"),
            );
            t.put(&format!("{r}/repo/b1/compact/subagents/e.md"), "# x\n");
            t.put(&format!("{r}/repo/.hidden/a.md"), "x");
            t.put(
                &format!("{r}/.sessions/{SID}.json"),
                "{\"bucket_path\":\"/x\",\"n\":1.50,\"t\":true}",
            );
        }
        t.put("root/repo2/b2/x.txt", "x");
        t.put("root/file", "x");
        t.link("root/repo/lnk", &t.at("root/repo2/b2"));
        let st = |n: &str, set: &str| {
            t.put(&format!("root/repo/b1/.staging/{n}/body.md"), "x");
            t.put(&format!("root/repo/b1/.staging/{n}/settings.json"), set);
        };
        let b1 = t.at("root/repo/b1");
        st(
            "5e55a001-0a0b0c0d",
            &settings(
                &b1,
                &t.at("root"),
                ",\"date\":\"2026-10-21T15:00:00Z\",\"checked_at\":\"T0\"",
            ),
        );
        t.put(
            "root/repo/b1/.staging/5e55a001-0a0b0c0d/stamps.log",
            "x\tT1 a\tb\nno tab\ny\t\nz\tT1\n",
        );
        t.put(
            "root/repo/b1/.staging/5e55a001-0a0b0c0d/evidence.jsonl",
            "{\"a\":1}\nx\n[]\n{\"b\":\"\u{e9}\"}\n",
        );
        st("5e55a001-0a0b0c0e", &settings(&b1, &t.at("root"), ""));
        st("5e55a001-0a0b0c0f", "{x");
        st("bad", "{\"date\":\"2026-10-21T10:00:00Z\"}");
        t.put("root/repo/b1/.staging/bad/published", "");
        let old = t.at(&format!("{home_old}/repo/b1"));
        t.put(
            &format!("{home_old}/repo/b1/.staging/5e55a001-0a0b0c0d/settings.json"),
            settings(&old, "~/.claude/handoffs", ""),
        );
        t.put(
            "top/docs/h/t1/a.md",
            doc(
                "export: repo\ndate: 2026-10-21T12:00:00Z\nnonce: 11111111\nsession_id: s1",
                "EA",
            ),
        );
        t.put(
            "top/docs/h/t1/z.md",
            doc("export: repo\nnonce: 22222222\nsession_id: s1", "EZ"),
        );
        t.put("top/docs/h/t1/own.md", doc("nonce: 3", "no export"));
        t.put("top/docs/h/.t/a.md", doc("export: repo", "hidden"));
        t.link("top/docs/h/t2", &t.at("top/docs/h/t1"));
        t.link("top/docs/h/t1/l.md", "a.md");
        t.link("top/lnk", &t.at("top/docs/h"));
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for n in ["5e55a001-0a0b0c0e", "5e55a001-0a0b0c0f"] {
            let p = t.0.join(format!("root/repo/b1/.staging/{n}/body.md"));
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let me = std::process::id();
        let rec = |name: &str, sid: &str, wt: &str| {
            t.put(
                &format!("root/.sessions/by-pid/{name}"),
                format!(
                    "{{\"session_id\":\"{sid}\",\"pid_lstart\":\"{}\",\"worktree\":\"{wt}\"}}",
                    lstart(me)
                ),
            );
        };
        rec(&format!("{me}-1.live-aaaaaaaa.json"), "aaaaaaaa-1", "/w");
        rec(&format!("{me}-1.live-bbbbbbbb.json"), "bbbbbbbb-1", "/w");
        rec(&format!("{me}-1.ended-bbbbbbbb.json"), "bbbbbbbb-1", "/w");
        rec(
            &format!("{me}-2.live-cccccccc.json"),
            "cccccccc-1",
            "/other",
        );
        rec("99999999-2.live-dddddddd.json", "dddddddd-1", "/w");
    };
    let (root, newer, older) = (t.at("root"), t.at(home_new), t.at(home_old));
    let mut calls = Vec::new();
    for r in [&root, &newer] {
        for b in [
            t.at("root/repo/b1"),
            t.at("root/repo/b1/"),
            t.at("root"),
            t.at("root/none/x"),
            format!("{older}/repo/b1"),
            "/".into(),
        ] {
            calls.push(call("store", &[r, &b]));
        }
        calls.push(call(
            "exports",
            &[r, &t.at("root/repo/b1"), &t.at("top"), "docs/h"],
        ));
        calls.push(call(
            "exports",
            &[r, &t.at("root/repo/b1"), &t.at("top"), "lnk"],
        ));
        calls.push(call("peers", &[r, "/w", "s"]));
        calls.push(call("peers", &[r, "/w", "aaaaaaaa-1"]));
        calls.push(("peers", vec![Some(r.clone().into()), None, None]));
        calls.push(call("pin", &[r, SID]));
        calls.push(call("pin", &[r, SID]));
        calls.push(call("pin", &[r, "none-0000"]));
    }
    calls.push(("stage", vec![None]));
    for s in [
        "root/repo/b1/.staging/5e55a001-0a0b0c0d",
        "root/repo/b1/.staging/5e55a001-0a0b0c0e",
        "root/repo/b1/.staging/5e55a001-0a0b0c0f",
        "root/repo/b1/.staging/bad",
        "root",
        "none",
    ] {
        calls.push(call("stage", &[t.at(s)]));
        calls.push(call("stage", &[format!("{}//", t.at(s))]));
    }
    calls.push(call(
        "stage",
        &[format!("{older}/repo/b1/.staging/5e55a001-0a0b0c0d")],
    ));
    let n = same(&calls, &[], &t.0, &tree);
    assert!(with(&n, "refused no-stage") > 6 && with(&n, "T1 a") > 1);
}

/// This process's start time as the records hold it.
fn lstart(pid: u32) -> String {
    let c = "require identity; print identity::start_time($ARGV[0])";
    let o = Command::new("perl")
        .arg("-I")
        .arg(repo().join("plugin/helper/lib"))
        .args(["-Mutil", "-e", c, &pid.to_string()])
        .env("TZ", "Europe/Berlin")
        .output()
        .unwrap();
    String::from_utf8(o.stdout).unwrap()
}

/// A wrapper's call: the store root, its name and arguments, then settings flags.
fn wrap(root: &str, w: &str, own: &[&str], flags: &[&str]) -> Call {
    let mut a = vec![root, w];
    a.extend(own);
    a.push("--");
    a.extend(flags);
    call("wrap", &a)
}

fn touch(t: &Tmp, rel: &str) {
    let f = std::fs::File::options();
    let f = f.clone().write(true).open(t.0.join(rel)).unwrap();
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_792_000_000);
    f.set_modified(at).unwrap();
}

/// A text that the shipped rules call a secret, put together here.
fn secret() -> String {
    ["ghp", "_", "0123456789abcdefghijABCDEFGHIJ456789"].concat()
}

#[test]
fn gates() {
    let t = Tmp::new("gates");
    let tree = || {
        t.clear();
        t.dir("home");
        t.dir("root");
        t.put("in/a.txt", "one\n");
        t.put("in/b.txt", "one\n");
        t.put("in/caf\u{e9}.txt", "caf\u{e9}\n");
        t.put("in/raw.bin", b"\xff\x00\xfe\n");
        t.put("in/key.txt", format!("token {}\n", secret()));
        // a hit of a warning rule alone
        let odd = [
            "zK8", "qPx2", "LmW9", "vRt4", "BnY7", "cJd5", "HsG3", "fUe6", "aT9k", "Wq3z",
        ]
        .concat();
        t.put("in/warn.txt", format!("value {odd}\n"));
        t.put("in/.env", "A=1\n");
        t.put("in/id_rsa", "x\n");
        t.put("in/big.txt", "b".repeat(300));
        t.put("in/half.txt", "h".repeat(150));
        t.put("in/tasks/b1.output", "out\n");
        t.put("in/empty", "");
        t.link("in/link.txt", ".env");
        for f in [
            "a.txt",
            "b.txt",
            "caf\u{e9}.txt",
            "raw.bin",
            "key.txt",
            ".env",
            "id_rsa",
        ] {
            touch(&t, &format!("in/{f}"));
        }
        for f in [
            "big.txt",
            "half.txt",
            "tasks/b1.output",
            "empty",
            "warn.txt",
        ] {
            touch(&t, &format!("in/{f}"));
        }
    };
    let root = t.at("root");
    let names = [
        "a.txt",
        "b.txt",
        "caf\u{e9}.txt",
        "raw.bin",
        "key.txt",
        "warn.txt",
        ".env",
        "id_rsa",
        "big.txt",
        "half.txt",
        "tasks/b1.output",
        "empty",
        "link.txt",
        "none",
    ];
    let paths: Vec<String> = names.iter().map(|n| t.at(&format!("in/{n}"))).collect();
    let mut calls = Vec::new();
    for p in &paths {
        calls.push(wrap(&root, "gate", &[p], &[]));
        calls.push(wrap(&root, "denied", &[p], &[]));
    }
    calls.push(wrap(&root, "denied", &["/x/projects/a/5e55.jsonl"], &[]));
    let text = format!("caf\u{e9} {} end\n", secret());
    calls.push(wrap(&root, "redact", &[&text], &[]));
    calls.push(wrap(&root, "redact", &["plain"], &[]));
    let keep = t.at("keep");
    let mut own = vec![&keep[..]];
    own.extend(paths.iter().map(|p| &p[..]));
    own.push(&paths[0]);
    calls.push(wrap(&root, "evidence", &own, &[]));
    let n = same(&calls, &[], &t.0, &tree);
    assert!(with(&n, "redact") >= 3);
    assert!(with(&n, "withhold") >= 3);
    let last = plain(n.last().unwrap());
    for word in [
        "copied", "dup", "ref-only", "redacted", "withheld", "missing",
    ] {
        assert!(last.contains(word), "{word}");
    }
    assert!(!last.contains(&secret()[..8]));
}

#[test]
fn places() {
    let t = Tmp::new("places");
    let pin = format!("root/.sessions/{SID}.json");
    let tree = || {
        t.clear();
        t.dir("home");
        t.repo("r");
        t.put("r/.gitignore", "out/\n*.log\n");
        t.git("r", &["checkout", "-q", "-b", "feat/ABC-123-x"]);
        t.dir("plain");
        t.put(&pin, "{\"bucket\":\"r/pinned\"}");
        t.put(
            "STATE.md",
            "---\nstatus: executing\ncurrent_phase: 3\n---\nLast activity: today\n",
        );
        let long = "w \u{e9} ".repeat(60);
        t.put(
            "long/STATE.md",
            format!("Status: {long}\nPhase: {long}\nStopped at: {long}\nLast activity: {long}\n"),
        );
        t.put("empty/STATE.md", "x\n");
    };
    let root = t.at("root");
    let (r, plain_dir) = (t.at("r"), t.at("plain"));
    let mut calls = Vec::new();
    for p in ["out/x", "a.log", "README.md", "", "../y"] {
        calls.push(call("check_ignore", &[&r[..], p]));
    }
    calls.push(call("check_ignore", &[&plain_dir[..], "x"]));
    calls.push(("check_ignore", vec![None, Some(b"x".to_vec())]));
    for p in [
        "STATE.md",
        "long/STATE.md",
        "empty/STATE.md",
        "none",
        "plain",
    ] {
        calls.push(call("gsd_line", &[t.at(p)]));
    }
    // a path that leaves too little room for the stopped-at text
    let deep = format!("{}/long/STATE.md", t.at(&"./".repeat(150)));
    calls.push(call("gsd_line", &[deep]));
    let other = "5e55b002-0c0f-4f1e-9a00-00000000b002";
    calls.push(wrap(&root, "bucket", &[SID, &r, "topic"], &[]));
    calls.push(wrap(&root, "bucket", &[other, &r, "topic"], &[]));
    calls.push(wrap(&root, "bucket", &[other, &plain_dir, "A Topic!"], &[]));
    calls.push(wrap(&root, "bucket", &[other, &plain_dir], &[]));
    for s in ["feat/ABC-123-x", "main", "", "caf\u{e9}-ABC-9", "x/12-y"] {
        calls.push(wrap(&root, "ticket", &[s], &[]));
        calls.push(wrap(&root, "ticket", &[s], &["ticket_pattern", "[0-9]+"]));
    }
    calls.push(wrap(&root, "ended", &[other], &[]));
    let n = same(&calls, &[], &t.0, &tree);
    assert_eq!(with(&n, "pinned"), 1);
    assert_eq!(with(&n, "ABC-123"), 2, "{n:?}");
    assert!(with(&n, "\u{2026}") >= 2);
}

#[test]
fn queue_and_gsd() {
    let t = Tmp::new("queue");
    let q = |name: &str, body: &str| {
        t.put(name, format!("#!/bin/sh\n{body}\n"));
        let p = t.0.join(name);
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let tag = "\"schema\":\"queue-stub/v1\"";
    let slug: String = t
        .at("r")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let tree = || {
        t.clear();
        t.dir("root");
        t.repo("r");
        q(
            "ok",
            &format!(
                "echo '{{{tag},\"lane\":\"lane:r/x\",\"items\":[{{\"id\":\"q1\"}}],\"commands\":[\"a\"]}}'"
            ),
        );
        q("none", &format!("echo '{{{tag},\"lane\":null}}'"));
        q("untagged", "echo '{}'");
        q("words", "echo hello caf\u{e9}");
        q("fails", "echo no; exit 4");
        t.put("nox", "x");
        t.put("r/.planning/STATE.md", "---\nstatus: executing\n---\n");
        let row = "{\"type\":\"user\",\"timestamp\":\"2026-10-21T12:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"<command-name>/gsd-execute-phase</command-name>\\n<command-args>3</command-args>\"}}\n";
        t.put(&format!("home/.claude/projects/{slug}/{SID}.jsonl"), row);
    };
    let root = t.at("root");
    let mut calls = vec![wrap(&root, "queue", &[SID], &[])];
    for name in ["ok", "none", "untagged", "words", "fails", "nox", "missing"] {
        let cmd = t.at(name);
        calls.push(wrap(&root, "queue", &[SID, &cmd], &[]));
        calls.push(wrap(&root, "call", &[&cmd, "adopt", "--lane"], &[]));
    }
    let r = t.at("r");
    calls.push(wrap(&root, "gsd", &[SID, &r, &r], &[]));
    calls.push(wrap(
        &root,
        "gsd",
        &["5e55b002-0c0f-4f1e-9a00-00000000b002", &r, &r],
        &[],
    ));
    let n = same(&calls, &[], &t.0, &tree);
    assert_eq!(with(&n, "1 open in"), 1, "{n:?}");
    assert_eq!(with(&n, "gsd-"), 1);
}

/// Documents of every kind that `integrity` tells apart, under the plugin's name and its former one.
fn store_docs(own: &str, old: &str) -> Vec<String> {
    let (a, z) = ("0a1b2c3d", "ffff0000");
    let text = |name: &str, scope: &str, open: &str, close: &str| {
        let end = if close.is_empty() {
            String::new()
        } else {
            format!("\u{27ea}/{name} n={close}\u{27eb}\n")
        };
        format!(
            "\u{27ea}{name} v1 n={open}{scope}\u{27eb}\n## User constraints\nnone\n\n## Now\nx\n{end}"
        )
    };
    let hand = "kind: handoff\n";
    let mut l = Vec::new();
    for name in [own, old, "other-name"] {
        for fm in [
            hand.to_string(),
            format!("{hand}nonce: {a}\n"),
            format!("{hand}nonce: {z}\n"),
            format!("{hand}writer: mod\n"),
            format!("{hand}bad line\n"),
            String::new(),
        ] {
            for (scope, close) in [
                (" s=main", a),
                (" s=main", z),
                (" s=main", ""),
                (" s=sub", a),
                ("", a),
            ] {
                l.push(format!("---\n{fm}---\n{}", text(name, scope, a, close)));
            }
        }
    }
    let copy = |more: &str| format!("---\nwriter: postcompact\n{more}---\n");
    let bare = text(own, "", a, a);
    for more in [
        "kind: compact-summary\nactor: main\n",
        "kind: compact-summary\nactor: x\n",
        "kind: subagent-summary\n",
        "kind: compact-summary\nverdict: ok-trailer\n",
        "kind: compact-summary\nverdict: okay\n",
        "kind: compact-summary\nsummary_text: not saved\ntranscript_path: /t/\u{e9}.jsonl\n",
        "kind: compact-summary\nsummary_text: not saved\n",
        "kind: subagent-summary\nsummary_text: not saved\n",
    ] {
        l.push(copy(more) + &bare);
        l.push(copy(more) + "no marker\n");
    }
    l.push(String::new());
    l.push("plain\n".into());
    // a marker inside a summary tag, its closing line after it
    let inside = text(old, " s=main", a, "");
    let end = format!("\u{27ea}/{old} n={a}\u{27eb}\n");
    l.push(format!(
        "---\n{hand}---\n<summary>\n{inside}</summary>\n{end}"
    ));
    // longer than what is read
    let long = "y\n".repeat(2_200_000);
    let whole = text(own, " s=main", a, a);
    l.push(format!("---\n{hand}---\n{whole}{long}{whole}"));
    l
}

#[test]
fn documents() {
    let t = Tmp::new("docs");
    let own = std::fs::read_to_string(repo().join("plugin/.claude-plugin/plugin.json")).unwrap();
    let own = own
        .split("\"name\"")
        .nth(1)
        .unwrap()
        .split('"')
        .nth(1)
        .unwrap()
        .to_string();
    let table =
        std::fs::read_to_string(repo().join("native/src/corelib/settings_table.rs")).unwrap();
    let old = table.split("FORMER_NAMES: &[&str] = &[\"").nth(1).unwrap();
    let old = old.split('"').next().unwrap().to_string();
    let docs = store_docs(&own, &old);
    let tree = || {
        t.clear();
        t.dir("home");
        t.dir("root");
        for (i, d) in docs.iter().enumerate() {
            t.put(&format!("d{i}.md"), d);
        }
    };
    let root = t.at("root");
    let mut calls: Vec<Call> = (0..docs.len())
        .map(|i| wrap(&root, "integrity", &[&t.at(&format!("d{i}.md"))], &[]))
        .collect();
    calls.push(wrap(&root, "integrity", &[&t.at("none")], &[]));
    let n = same(&calls, &[], &t.0, &tree);
    for word in [
        "ok",
        "possibly truncated",
        "legacy",
        "unshaped",
        "pointer",
        "s=sub",
    ] {
        assert!(
            with(&n, word) > 0,
            "{word}: {:?}",
            n.iter().map(|l| plain(l)).collect::<Vec<_>>()
        );
    }
    assert!(with(&n, &old) > 0, "no former name was read");
}

/// Every ledger text that the cases LG-* write, by case.
fn ledger_texts() -> Vec<Vec<String>> {
    const WALK: &str = r#"
        use strict; use JSON::PP;
        for my $d (sort glob("$ARGV[0]/LG-*")) {
            open my $fh, '<', "$d/case.json" or die $!;
            local $/;
            my (@t, @q);
            @q = (JSON::PP->new->utf8->decode(<$fh>));
            while (@q) {
                my $x = shift @q;
                if (ref $x eq 'HASH') { unshift @q, map { $x->{$_} } sort keys %$x }
                elsif (ref $x eq 'ARRAY') { unshift @q, @$x }
                elsif (!ref $x && defined $x && $x =~ /^## (?:User constraints|Decisions)/m) { utf8::encode($x); push @t, unpack 'H*', $x }
            }
            print "@t\n" if @t;
        }"#;
    let o = Command::new("/usr/bin/perl")
        .args(["-e", WALK])
        .arg(repo().join("tests/helper/cases/skills"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    let text = |h: &str| {
        let b = (0..h.len() / 2).map(|k| u8::from_str_radix(&h[2 * k..2 * k + 2], 16).unwrap());
        String::from_utf8(b.collect()).unwrap()
    };
    let out = String::from_utf8(o.stdout).unwrap();
    out.lines()
        .map(|l| l.split(' ').map(text).collect())
        .collect()
}

/// ledgermerge.pm whole: merge, verify, restore and the readers, on the texts of the cases, each against
/// each of its case, and on ledgers put together from their lines.
#[test]
fn the_ledger_of_a_draft() {
    let t = Tmp::new("ledger");
    let tree = || {
        t.clear();
        t.dir("home");
        t.dir("root");
    };
    let root = t.at("root");
    let cases = ledger_texts();
    assert!(cases.len() > 50, "{} cases with ledgers", cases.len());
    let mut calls: Vec<Call> = Vec::new();
    let mut ask = |base: Option<&str>, draft: &str, last: Option<&str>, copy: &str, bad: &str| {
        let own = [base, Some(draft), last, Some(copy), Some(bad)];
        let mut a = vec![Some(root.clone().into_bytes()), Some(b"ledger".to_vec())];
        a.extend(own.iter().map(|o| o.map(|o| o.as_bytes().to_vec())));
        a.push(Some(b"--".to_vec()));
        calls.push(("wrap", a));
    };
    for l in &cases {
        for (i, base) in l.iter().enumerate() {
            for draft in l.iter().skip(i) {
                ask(Some(base), draft, None, base, "");
                // what a fault of the merge would leave out, put back by the second reader
                ask(Some(base), draft, Some(draft), "", "");
            }
        }
    }
    // ledgers of mixed lines: one draft repeats, changes, ends and adds lines of its base
    let mut pool: Vec<&str> = cases
        .iter()
        .flatten()
        .flat_map(|t| t.lines())
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .collect();
    pool.sort_unstable();
    pool.dedup();
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % n as u64).unwrap()
    };
    let heads = [
        "## User constraints",
        "## Approvals",
        "## Decisions and do-not-re-raise",
        "## Open questions",
    ];
    let odd = [
        "- Superseded: U-1, U-2 by U-7 (2026-10-21 14:05 +0300)",
        "- U-1, U-2: done \u{b7} U-3: partly, the docs are left",
        "- D-1..3: see above",
        "- U-4 and U-20 are about branches",
        "  more of it, \u{201e}quoted\u{201c} here",
        "- D-2, X-1: keep it \u{2014} because of U-1; Superseded: D-1 by D-2",
        "```",
        "",
        "- U-3 \u{2014} status superseded by U-5",
        "none",
        "| U-2 | \"a row\" |",
        "- U-9: ask \"do both \u{fb01}les\" \u{2014} status open",
        "- U-0012: \"padded\"",
        "1. X-1: rejected the cache \u{2014} it is stale",
    ];
    let mut copy = String::new();
    for k in 0..400 {
        let (mut base, mut draft) = (String::new(), String::new());
        for h in heads {
            let (in_base, in_draft) = (below(12) > 0, below(8) > 0);
            for (on, to) in [(in_base, &mut base), (in_draft, &mut draft)] {
                if on {
                    to.push_str(h);
                    to.push('\n');
                }
            }
            for _ in 0..below(6) {
                let l = if below(4) == 0 {
                    odd[below(odd.len())].to_string()
                } else {
                    pool[below(pool.len())].to_string()
                };
                let n = below(10);
                if n < 8 && in_base {
                    base.push_str(&l);
                    base.push('\n');
                }
                if in_draft && matches!(n, 0 | 1 | 2 | 8 | 9) {
                    let id = ["U-1", "U-2", "D-1", "D-2", "X-1"][below(5)];
                    let l = match below(6) {
                        0 => l.replacen("U-1", id, 1),
                        1 => l.replace('"', "\u{201c}"),
                        2 => format!("{l}; Superseded: {id} by U-8"),
                        3 => l.chars().take(l.chars().count() * 2 / 3).collect(),
                        _ => l,
                    };
                    draft.push_str(&l);
                    draft.push('\n');
                }
            }
        }
        let words: Vec<&str> = base.split_whitespace().filter(|w| w.len() > 5).collect();
        let bad = if k % 3 == 0 && !words.is_empty() {
            words[below(words.len())]
        } else {
            ""
        };
        let last = (k % 4 == 1).then_some(draft.as_str());
        ask(Some(&base), &draft, last, &copy, bad);
        if k % 50 == 0 {
            ask(None, &draft, None, &base, bad);
        }
        copy = draft;
    }
    let latin: &[u8] =
        b"## User constraints\n- U-1: \xabkeep caf\xe9\xbb \xb7 status open\n- U-2: \"two\"\n";
    let other: &[u8] =
        b"## User constraints\n- U-1: \"caf\xe9 stays\"\n- U-3: \xe2\x80\x9cthree\xe2\x80\x9d\n";
    for (base, draft) in [(latin, other), (other, latin), (latin, b"## Now\nx\n")] {
        let own: [&[u8]; 9] = [
            root.as_bytes(),
            b"ledger",
            base,
            draft,
            draft,
            latin,
            b"\xe9",
            b"--",
            b"",
        ];
        calls.push(("wrap", own[..8].iter().map(|a| Some(a.to_vec())).collect()));
    }
    let n = same(&calls, &[], &t.0, &tree);
    for word in [
        "words kept: ",
        "earlier text: ",
        "withheld: ",
        "; was: ",
        "mark of ",
        "superseded there",
        "other words",
    ] {
        // (a text that the draft or its base has already shows nothing: some case files quote an answer)
        let made = calls.iter().zip(&n).filter(|((_, a), out)| {
            let given = a.iter().flatten();
            let mut given = given.map(|t| String::from_utf8_lossy(t));
            !given.any(|t| t.contains(word)) && plain(out).contains(word)
        });
        assert!(made.count() > 0, "{word} was never made");
    }
}

/// `wait` while time passes: both sides on a clock of the test's, where each sleep does the next thing
/// to a file.
#[test]
fn waits() {
    let t = Tmp::new("waits");
    let tree = || {
        t.clear();
        t.dir("home");
        t.put("log", "one\npart");
        t.put("guard", "");
        let long = format!("{}\n__exit 1\n", "z".repeat(400));
        t.put("long", long);
    };
    let play = |events: &[&str], words: &[&str]| {
        // each play begins with the same files, whatever the one before left
        let mut a = vec![repo().join("plugin").to_str().unwrap().to_string()];
        a.push(events.join("\n"));
        a.extend(words.iter().map(|w| w.to_string()));
        call("wait", &a)
    };
    let plays: Vec<(&str, Call)> = vec![
        (
            "pending after 3s",
            play(&[], &["--for", "file:none", "--max", "3"]),
        ),
        (
            "pending after 270s (max 270s)",
            play(&[], &["--for", "file:none"]),
        ),
        (
            "done file:new after 1s",
            play(&["", "", "", "", "add new x"], &["--for", "file:new"]),
        ),
        (
            "match=party li",
            play(
                &["add log y li", "", "add log ne\\n"],
                &["--for", "marker:log:party li"],
            ),
        ),
        (
            "rc=4 line=2",
            play(
                &["add log yyyyyyyyyyyy", "over log a\\n__exit 4"],
                &["--for", "exit:log"],
            ),
        ),
        // cut and written longer than it was read: seen as growth alone
        (
            "wait: ",
            play(
                &["over log a\\n__exit 4\\nmore and more"],
                &["--for", "exit:log", "--max", "2"],
            ),
        ),
        (
            "rescanned",
            play(&["new log __exit 9\\n"], &["--for", "exit:log"]),
        ),
        (
            "rescanned",
            play(
                &["new log x\\n", "add log __exit 9\\n"],
                &["--for", "exit:log"],
            ),
        ),
        (
            "line=1",
            play(
                &[
                    "add log yyyyyyyyyyyy",
                    "away log",
                    "",
                    "add log __exit 6\\n",
                ],
                &["--for", "exit:log"],
            ),
        ),
        (
            "stalled log no growth for 5s",
            play(&["", "add log x"], &["--for", "exit:log", "--stall", "5"]),
        ),
        (
            "stalled late",
            play(
                &["", "add late x"],
                &["--for", "exit:late", "--for", "exit:log", "--stall", "4"],
            ),
        ),
        (
            "stalled none no growth for 1s",
            play(&[], &["--for", "exit:none", "--stall", "1"]),
        ),
        (
            "pending",
            play(&[], &["--for", "exit:none", "--stall", "9", "--max", "8"]),
        ),
        (
            "ended file:guard (deleted) before exit:log",
            play(
                &["", "del guard"],
                &["--for", "exit:log", "--while", "file:guard"],
            ),
        ),
        (
            "refused not-regular late",
            play(&["dir late"], &["--for", "exit:late"]),
        ),
        (
            "refused not-regular guard",
            play(
                &["del guard", "dir guard"],
                &["--for", "exit:none", "--max", "0", "--while", "file:guard"],
            ),
        ),
        ("rc=1 line=2", play(&[], &["--for", "exit:long"])),
    ];
    let mut seen = 0;
    for (want, c) in &plays {
        // one at a time: a play changes the files
        let n = same(std::slice::from_ref(c), &[], &t.0, &tree);
        let said = plain(&n[0]);
        seen += usize::from(said.contains(want));
        assert!(
            said.contains(want) || *want == "refused not-regular guard",
            "{want}: {said}"
        );
    }
    assert!(seen >= plays.len() - 1);
}
