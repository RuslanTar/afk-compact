//! `watch prune`, `watch report` and `watch audit` against the Perl helper (tests/common/pair.rs): whole
//! folder trees after a prune, the page and the audit over drawn rows, every refusal and usage error.
#![cfg(unix)]

mod common;

use common::pair::{self, Case, SID, Seen, Side, Stage, case, same};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

const ROOT: &str = "acct/.local/state/afk-compact/handoffs";
const W: &str = "acct/.local/state/afk-compact/handoffs/.watch";
/// 30 days before pair::NOW, in whole seconds.
const CUT: i64 = pair::NOW_MS / 1000 - 30 * 86400;
const USAGE: &str = "64 usage: watch prune --days N [--sid S]\n       watch report";

fn watch(want: &str, args: &[&str]) -> Case {
    case(want, &["watch"]).args(args)
}

// ------------------------------------------------------------------ prune

fn prune() -> Case {
    watch("0 pruned files=", &["prune", "--days", "30"])
}

/// A session id whose last digits are `n`.
fn sid(n: u32) -> String {
    format!("5e55a001-0c0f-4f1e-9a00-{n:012x}")
}

/// A file of the watch folder, last written at `at`.
fn old(c: Case, path: &str, data: &str, at: i64) -> Case {
    let p = format!("{W}/{path}");
    c.file(&p, data).time(&p, at, at)
}

/// Session `n` with its three logs and a folder, all long past the cut.
fn session(c: Case, n: u32) -> Case {
    let (s, t) = (sid(n), CUT - 1000);
    let c = old(c, &format!("{s}.jsonl"), "{}\n", t);
    let c = old(c, &format!("{s}.classic.jsonl"), "{\"a\":1}\n", t);
    let c = old(c, &format!("{s}.alerts.jsonl"), "", t - 5000);
    let c = old(c, &format!("{s}/state.json"), "{}", t);
    let c = old(c, &format!("{s}/a/b/deep.txt"), "deep", t);
    c.dir(&format!("{W}/{s}/a/empty"))
}

/// What is no session's and is never touched.
fn others(mut c: Case) -> Case {
    for f in [
        "version.json",
        "evidence-index.tsv",
        "heal/x.json",
        "fingerprints/a",
        "unknown.classic.jsonl",
        "smoke.jsonl",
        "5e55a001-0c0f-4f1e-9a00-0000000000zz.jsonl",
        "5e55a001-0c0f-4f1e-9a00-0000000000011.jsonl",
        "5e55a001-0c0f-4f1e-9a00-000000000099.jsonl.bak",
        "5e55a001-0c0f-4f1e-9a00-000000000099.paths.jsonl",
        "x5e55a001-0c0f-4f1e-9a00-000000000099.jsonl",
    ] {
        c = old(c, f, "kept", CUT - 90_000);
    }
    c
}

fn held(host: &str, pid: &str, start: &str) -> String {
    format!("{{\"host\":\"{host}\",\"pid\":{pid},\"pid_lstart\":{start},\"ts\":\"2026-01-01\"}}\n")
}

fn host() -> String {
    let o = Command::new("uname").arg("-n").output().unwrap();
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

#[test]
fn old_sessions_go_whole_and_the_rest_stays() {
    let stage = Stage::new("watch-prune");
    let s = sid(1);
    let one = |c: Case| others(session(session(c, 1), 2));
    let mut all = vec![
        prune().holds("pruned files=0 bytes=0"),
        // the log folder alone, empty, and no session in it
        prune().dir(W).holds("files=0 "),
        others(prune()).holds("files=0 "),
        // two sessions, and what is no session's
        one(prune()).holds("files=10 "),
        one(prune()).args(&["--sid", SID]).holds("files=10 "),
        // the session named is itself deleted, and its log made anew for the row
        one(prune()).args(&["--sid", &s]).holds("files=10 "),
        one(watch("0 pruned files=", &["prune"])).holds("files=10 "),
        one(watch("0 pruned files=", &["prune", "--days=29"])).holds("files=10 "),
        one(watch(
            "0 pruned files=",
            &["prune", "--days=1", "--days", "99999"],
        ))
        .holds("files=0 "),
        // ids by any case are one session
        old(
            old(
                prune(),
                &format!("{}.jsonl", s.to_uppercase()),
                "a",
                CUT - 9,
            ),
            &format!("{s}/new"),
            "b",
            CUT + 9,
        )
        .holds("files=0 "),
        // a plain file in the place of the folder
        old(prune(), &s, "file", CUT - 9).holds("files=1 bytes=4"),
        // a folder in the place of a log
        old(prune(), &format!("{s}.jsonl/x"), "in", CUT - 9).holds("files=1 bytes=2"),
        // an empty folder: gone, and no session counted
        prune().dir(&format!("{W}/{s}/a/b")).holds("files=0 "),
    ];
    // one file of the set at the cut, before and after it
    for (d, n) in [(-1, 10), (0, 10), (1, 5), (2, 5), (86_400, 5)] {
        for f in ["state.json", "a/b/deep.txt"] {
            let p = format!("{W}/{s}/{f}");
            let at = CUT + d;
            // NOW has a part of a second, so a file at the cut's whole second is before it
            all.push(one(prune()).time(&p, at, at).holds(&format!("files={n} ")));
        }
        let p = format!("{W}/{s}.alerts.jsonl");
        let at = CUT + d;
        all.push(one(prune()).time(&p, at, at).holds(&format!("files={n} ")));
    }
    same(&stage, &all);
}

#[test]
fn a_set_with_a_stash_a_link_or_an_odd_file_is_kept_whole() {
    let stage = Stage::new("watch-keep");
    let s = sid(1);
    let t = CUT - 1000;
    let of = |n: usize| {
        let c = others(session(session(prune(), 1), 2));
        c.holds(&format!("files={n} "))
    };
    let one = || of(5);
    let in_1 = |rest: &str| format!("{W}/{s}/{rest}");
    let mut all = vec![
        old(one(), &format!("{s}/pending/raw.md"), "stash", t),
        old(one(), &format!("{s}/pending/a/raw.md"), "stash", t),
        // only `<sid>/pending/` itself is the stash's folder
        old(of(11), &format!("{s}/a/pending/raw.md"), "x", t),
        old(of(11), &format!("{s}/pending"), "a file", t),
        old(of(11), &format!("{s}/pendings/x"), "x", t),
        of(10).dir(&in_1("pending")),
        // links: to a file, a folder outside, nothing; in the place of a log and of the folder
        one().link(&in_1("l"), "state.json"),
        one().link(&in_1("a/l"), "@D/kept").file("kept/x", "x"),
        one().link(&in_1("l"), "nosuch"),
        one().fifo(&in_1("pipe")),
        one().mode(&format!("{W}/{s}/a"), 0),
        others(session(session(prune(), 1), 2)).mode(&format!("{W}/{s}/a"), 0o500),
        of(10).mode(&in_1("state.json"), 0),
    ];
    for end in ["", ".jsonl", ".classic.jsonl", ".alerts.jsonl"] {
        let to = format!("{W}/{}{end}", sid(3));
        let c = old(others(prune()), &format!("{}/x", sid(3)), "x", t);
        let c = match end {
            "" => others(prune()),
            _ => c,
        };
        all.push(
            c.link(&to, "@D/kept/f")
                .file("kept/f", "x")
                .holds("files=0 "),
        );
    }
    // the log folder is itself a link: nothing under it goes, the row is written through it
    let linked = others(session(prune(), 1)).option("log_dir", "\"@D/link\"");
    all.push(linked.link("link", &format!("@D/{W}")).holds("files=0 "));
    let own = old(prune(), "x", "", t).option("log_dir", "\"@D/logs/\"");
    let f = format!("logs/{s}.jsonl");
    all.push(own.file(&f, "x").time(&f, t, t).holds("files=1 bytes=1"));
    same(&stage, &all);
}

#[test]
fn a_lock_that_is_held_or_new_keeps_its_session() {
    let stage = Stage::new("watch-locks");
    let s = sid(1);
    let t = CUT - 1000;
    let with = |n: usize, data: &str, at: i64| {
        let c = others(session(session(prune(), 1), 2));
        let c = old(c, &format!("{s}/reconcile.lock"), data, at);
        c.holds(&format!("files={n} "))
    };
    let me = Command::new("ps")
        .args(["-o", "lstart=", "-p", &std::process::id().to_string()])
        .env("LC_ALL", "C")
        .env("TZ", "Europe/Berlin")
        .output()
        .unwrap();
    let me = String::from_utf8(me.stdout).unwrap().trim().to_string();
    let here = host();
    let mut all = vec![
        with(11, "", t),
        with(5, "", CUT + 5),
        with(11, "no record", t),
        with(11, &held(&here, "99999999", "null"), t),
        with(5, &held(&here, "@PID", "null"), t),
        with(5, &held(&here, "@PID", &format!("\"{me}\"")), t),
        // another process has that number now
        with(11, &held(&here, "@PID", "\"Tue Oct 20 14:05:12 2020\""), t),
        with(5, "", t).mode(&format!("{W}/{s}/reconcile.lock"), 0),
        with(5, "", t).mode(&format!("{W}/{s}/reconcile.lock"), 0o400),
    ];
    // a record of another computer: whatever Perl makes of it
    all.push(with(0, &held("elsewhere", "1", "null"), t).wants(""));
    let last = all.len() - 1;
    all[last] = {
        let c = others(session(session(prune(), 1), 2));
        old(
            c,
            &format!("{s}/a/x.lock"),
            &held("elsewhere", "1", "null"),
            t,
        )
    };
    // a lock file deeper down, two locks of which one is held, a name that only ends so
    let c = with(5, "", t);
    all.push(old(
        c,
        &format!("{s}/a/b.lock"),
        &held(&here, "@PID", "null"),
        t,
    ));
    all.push(old(with(12, "", t), &format!("{s}/a/.lock"), "", t));
    all.push(old(with(12, "", t), &format!("{s}/a/x.lock.old"), "", t));
    same(&stage, &all);
}

/// The lock of the OS alone, with nothing in the file: this test holds it while each side runs.
#[test]
fn a_lock_only_the_os_knows_of_keeps_its_session() {
    let stage = Stage::new("watch-flock");
    let ran = [Side::Perl, Side::Native].map(|side| {
        let dir = stage.dir.join("x");
        let _ = std::fs::remove_dir_all(&dir);
        let logs = dir.join("w/.watch");
        let mut locks = Vec::new();
        for n in 1..=3 {
            let d = logs.join(sid(n));
            std::fs::create_dir_all(&d).unwrap();
            for f in ["a", "b.lock", "z"] {
                let f = std::fs::File::create(d.join(f)).unwrap();
                let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(CUT as u64 - 50);
                f.set_modified(at).unwrap();
                locks.push(f);
            }
        }
        // session 2's lock; the others' files are only open
        locks[4].lock().unwrap();
        let mut c = match side {
            Side::Native => Command::new(env!("CARGO_BIN_EXE_store")),
            Side::Perl => {
                let mut c = Command::new("perl");
                c.arg(stage.plugin.join("helper/main.pl"));
                c
            }
        };
        let o = c
            .args(["watch", "prune"])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", dir.join("home"))
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", pair::NOW)
            .env("STORE_PLUGIN_ROOT", &stage.plugin)
            .env("CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", dir.join("w"))
            .output()
            .unwrap();
        let left: Vec<bool> = (1..=3).map(|n| logs.join(sid(n)).exists()).collect();
        let whole = ["a", "b.lock", "z"].map(|f| logs.join(sid(2)).join(f).exists());
        let out = String::from_utf8(o.stdout).unwrap();
        (o.status.code(), out, o.stderr, left, whole)
    });
    assert_eq!(ran[0].1, "pruned files=6 bytes=0\n");
    assert_eq!(ran[0].3, [false, true, false]);
    assert_eq!(ran[0].4, [true; 3]);
    assert_eq!(ran[0], ran[1]);
}

/// A repository whose folder `sub` git does not ignore, and `ignored` it does.
fn work_tree(stage: &Stage) -> PathBuf {
    let dir = stage.dir.join("tree");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join(".gitignore"), "ignored/\n").unwrap();
    let st = Command::new("git").args(["init", "-q"]).arg(&dir).status();
    assert!(st.unwrap().success());
    dir
}

#[test]
fn a_refused_root_deletes_and_writes_nothing() {
    let stage = Stage::new("watch-refused");
    let tree = work_tree(&stage);
    let t = CUT - 1000;
    let mut all = Vec::new();
    for args in [
        &["prune", "--days", "1"][..],
        &["report"],
        &["report", "--export"],
    ] {
        let no = |why: &str| {
            let f = format!("repo/sub/{}.jsonl", sid(1));
            let c = watch(&format!("3 REFUSED: {why}"), args).tree(&tree, "repo");
            c.file(&f, "{}\n").time(&f, t, t)
        };
        all.extend([
            no("log_dir: ").option("log_dir", "\"@D/repo/sub\""),
            no("log_dir: ").option("handoff_root", "\"@D/repo/sub\""),
            no("handoff_root: ")
                .option("handoff_root", "\"@D/repo/sub\"")
                .option("log_dir", "\"@D/logs\""),
            no("log_dir: root-invalid").option("log_dir", "\"relative\""),
            no("handoff_root: root-invalid")
                .option("handoff_root", "\"relative\"")
                .option("log_dir", "\"@D/logs\""),
            no("log_dir: ").option("log_dir", "\"@D/repo/.planning/x\""),
            // through a link into the repository
            no("log_dir: ")
                .option("log_dir", "\"@D/way/sub\"")
                .link("way", "@D/repo"),
        ]);
        if args[0] == "prune" {
            // a folder that git ignores is taken
            let f = format!("repo/ignored/{}.jsonl", sid(1));
            all.push(
                no("")
                    .wants("0 pruned files=1 ")
                    .option("log_dir", "\"@D/repo/ignored\"")
                    .file(&f, "{}\n")
                    .time(&f, t, t),
            );
        }
    }
    // what writes elsewhere is not refused
    let out = watch(
        "0 WATCH-REPORT @D/out.md",
        &["report", "--out", "@D/out.md"],
    );
    let sub = |c: Case| c.tree(&tree, "repo").option("log_dir", "\"@D/repo/sub\"");
    all.push(sub(out));
    all.push(sub(watch("0 AUDIT: PASS (0 sessions)", &["audit"])));
    all.push(sub(watch("0 # Watch report", &["report", "--input", "@D"])));
    same(&stage, &all);
}

#[test]
fn usage_errors_are_perls() {
    let stage = Stage::new("watch-usage");
    let mut all = Vec::new();
    for args in [
        &[][..],
        &["backfill"],
        &["backfill", "--days", "3"],
        &["Prune"],
        &["", "prune"],
        &["prune", "x"],
        &["prune", "--days"],
        &["prune", "--days", "0"],
        &["prune", "--days", "007"],
        &["prune", "--days", "-1"],
        &["prune", "--days", "1.5"],
        &["prune", "--days", "123456"],
        &["prune", "--days", "3\n"],
        &["prune", "--days", ""],
        &["prune", "--days="],
        &["prune", "--days=x"],
        &["prune", "--days=3\n"],
        &["prune", "--sid"],
        &["prune", "--sid", "short"],
        &["prune", "--sid", "../../../../x"],
        &["prune", "--sid", "5e55a001_0c0f"],
        &["prune", "--sid=5e55a001-0c0f"],
        &["prune", "--dry-run"],
        &["prune", "--"],
        &["report", "x"],
        &["report", "--since"],
        &["report", "--since", ""],
        &["report", "--since", "x"],
        &["report", "--since", "2026-02-30"],
        &["report", "--since", "0d"],
        &["report", "--since="],
        &["report", "--since=3d\n"],
        &["report", "--input"],
        &["report", "--input", "@D/nosuch"],
        &["report", "--input="],
        &["report", "--input=@D/nosuch"],
        &["report", "--out"],
        &["report", "--out", ""],
        &["report", "--out=@D/x"],
        &["report", "--export", "--input", "@D"],
        &["report", "--export=1"],
        &["audit", "--out", "@D/x"],
        &["audit", "--export"],
        &["audit", "--since", "2026-13-01"],
        &["audit", "--input", "@D/nosuch"],
    ] {
        all.push(watch(USAGE, args).file(format!("{W}/{SID}.jsonl"), "{}\n"));
    }
    same(&stage, &all);
}

// ------------------------------------------------------------------ report, audit

/// Numbers in turn, the same each time.
struct Draw(u64);

impl Draw {
    fn n(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }

    fn of<'a>(&mut self, l: &[&'a str]) -> &'a str {
        l[self.n(l.len())]
    }

    /// `"key":value` when it is drawn; now and then a value of another kind.
    fn field(&mut self, row: &mut String, key: &str, l: &[&str]) {
        let odd = [
            "null", "\"\"", "0", "\"0\"", "\"x y\"", "1.5", "true", "false",
        ];
        let v = match self.n(14) {
            0 => return,
            1 => self.of(&odd),
            _ => self.of(l),
        };
        let _ = write!(row, ",\"{key}\":{v}");
    }

    fn ts(&mut self) -> String {
        if self.n(25) == 0 {
            return self
                .of(&["null", "\"never\"", "\"2026-10-21\"", "7"])
                .into();
        }
        let zone = self.of(&["Z", "+03:00", "-03:30"]);
        let (d, h) = (15 + self.n(7), self.n(24));
        let (m, s) = (self.n(60), self.n(60));
        format!(
            "\"2026-10-{d:02}T{h:02}:{m:02}:{s:02}.{:03}{zone}\"",
            self.n(1000)
        )
    }

    fn row(&mut self) -> String {
        const EVENTS: [&str; 22] = [
            "compaction",
            "compaction",
            "compaction_boundary",
            "sweep",
            "sweep",
            "alert",
            "alert",
            "alert_closed",
            "postcompact",
            "postcompact",
            "resume_inject",
            "resume_receipt",
            "continue",
            "skip",
            "permission_denied",
            "handoff_publish",
            "heal",
            "watch_error",
            "sweep_partial",
            "config_effective",
            "dispatch",
            "compacted",
        ];
        let ev = EVENTS[self.n(EVENTS.len())];
        let ts = self.ts();
        let mut r = match self.n(30) {
            0 => format!("{{\"ts\":{ts}"),
            _ => format!("{{\"ts\":{ts},\"ev\":\"{ev}\""),
        };
        let nonce = [
            "\"0a1b2c3d\"",
            "\"0a1b2c3e\"",
            "\"ffffffff\"",
            "\"none\"",
            "\"0A1b2c3d\"",
            "\"12345678\"",
        ];
        self.field(&mut r, "nonce", &nonce);
        self.field(&mut r, "cc_version", &["\"2.1.300\"", "\"2.1.99\""]);
        self.field(&mut r, "plugin_version", &["\"0.1.27\"", "\"0.1.9\""]);
        let verdicts = [
            "\"ok\"",
            "\"ok-trailer\"",
            "\"native\"",
            "\"scope-leak\"",
            "\"cut\"",
        ];
        let triggers = ["\"auto\"", "\"manual\"", "\"precompute\""];
        let channels = ["\"mod-hook\"", "\"mod-self\"", "\"classic\"", "\"none\""];
        let copies = [
            "\"saved\"",
            "\"missing\"",
            "\"not-found:x\"",
            "\"failed\"",
            "\"exists\"",
        ];
        let sizes = [
            "401000",
            "250000",
            "49999",
            "50000",
            "\"650000\"",
            "812345",
            "399999",
            "1.2e5",
        ];
        let bools = ["true", "false", "1", "0"];
        let idles = ["true", "false", "\"unknown\"", "\"true\"", "1", "null"];
        match ev {
            "compaction" => {
                self.field(
                    &mut r,
                    "actor",
                    &["\"main\"", "\"main\"", "\"main\"", "\"sub\""],
                );
                self.field(&mut r, "trigger", &triggers);
                self.field(&mut r, "verdict", &verdicts);
                self.field(&mut r, "channel", &channels);
                self.field(&mut r, "copy", &copies);
                self.field(&mut r, "pre_tokens", &sizes);
                self.field(
                    &mut r,
                    "duration_ms",
                    &["1200", "900", "\"1200\"", "30000.5", "7"],
                );
                self.field(&mut r, "precomputed", &bools);
                self.field(&mut r, "nudged", &bools);
                self.field(&mut r, "idle", &idles);
            }
            "compaction_boundary" => {
                self.field(&mut r, "pre", &sizes);
                self.field(&mut r, "pre_tokens", &sizes);
                self.field(&mut r, "post", &["1000", "2000"]);
                self.field(&mut r, "duration_ms", &["1200", "900"]);
                self.field(&mut r, "precomputed", &bools);
                self.field(&mut r, "idle", &idles);
            }
            "sweep" if self.n(3) > 0 => {
                self.field(&mut r, "file", &["\"main\"", "\"sub-1\""]);
                r.push_str(",\"boundaries\":[");
                for i in 0..self.n(4) {
                    if i > 0 {
                        r.push(',');
                    }
                    r.push_str("{\"b\":1");
                    self.field(
                        &mut r,
                        "uuid",
                        &["\"u1\"", "\"u2\"", "\"u3\"", "\"u4\"", "\"u5\"", "null"],
                    );
                    self.field(&mut r, "line", &["1", "2", "3"]);
                    self.field(&mut r, "attributed", &["\"main\"", "\"main\"", "\"sub\""]);
                    self.field(&mut r, "trigger", &triggers);
                    self.field(&mut r, "pre", &sizes);
                    self.field(&mut r, "duration_ms", &["1200", "900", "15"]);
                    self.field(&mut r, "precomputed", &["false", "false", "true"]);
                    self.field(&mut r, "verdict", &verdicts);
                    self.field(&mut r, "channel", &channels);
                    self.field(&mut r, "copy", &copies);
                    self.field(&mut r, "nonce", &nonce);
                    self.field(&mut r, "warm_gap_s", &["12", "300", "300.5", "4000"]);
                    self.field(&mut r, "nudge_driven", &bools);
                    self.field(&mut r, "idle", &idles);
                    let ts = self.ts();
                    let _ = write!(r, ",\"ts\":{ts}}}");
                }
                r.push(']');
            }
            "sweep" => self.field(
                &mut r,
                "turns",
                &["{\"tool_calls\":40}", "{\"tool_calls\":7}", "{}", "[1]"],
            ),
            "alert" | "alert_closed" => {
                self.field(
                    &mut r,
                    "alert_id",
                    &["\"a1\"", "\"a2\"", "\"a3\"", "\"a4\"", "\"a5\""],
                );
                self.field(
                    &mut r,
                    "rule",
                    &["\"A-07\"", "\"A-12\"", "\"A-17\"", "\"A-19\"", "\"A-01\""],
                );
                self.field(&mut r, "severity", &["\"warn\"", "\"info\""]);
                let keys = [
                    "{\"session_id\":\"0b5e7a10-1111-4222\",\"actor\":\"main\",\"nonce\":\"0a1b2c3d\"}",
                    "{\"session_id\":\"s\"}",
                    "[]",
                ];
                self.field(&mut r, "key", &keys);
                self.field(
                    &mut r,
                    "evidence",
                    &["{\"line\":12}", "{\"line\":null}", "{}", "3"],
                );
            }
            "postcompact" => {
                self.field(&mut r, "form", &["\"main\"", "\"sub\""]);
                self.field(&mut r, "verdict", &verdicts);
                self.field(
                    &mut r,
                    "summary_chars",
                    &["7000", "8000", "12000", "12001", "15000", "5999"],
                );
                self.field(&mut r, "fabricated_check_tokens", &["0", "0", "0", "2"]);
                self.field(&mut r, "untimed_check_marks", &["0", "0", "1"]);
                let ledgers = [
                    "{\"lost_U\":0,\"lost_D\":0,\"lost_X\":0}",
                    "{\"lost_U\":1,\"lost_D\":2}",
                    "{\"lost_X\":0.5}",
                    "{}",
                    "[]",
                ];
                self.field(&mut r, "ledger", &ledgers);
            }
            "resume_receipt" => self.field(
                &mut r,
                "relation",
                &["\"unselected\"", "\"same\"", "\"same\""],
            ),
            "continue" => {
                let l = [
                    "\"submitted\"",
                    "\"halt:cap\"",
                    "\"skipped:user-first\"",
                    "\"skipped:x\"",
                ];
                self.field(&mut r, "result", &l);
                if self.n(3) == 0 {
                    self.field(&mut r, "after", &["\"restart\"", "\"pause\"", "null"]);
                }
            }
            "skip" => {
                self.field(
                    &mut r,
                    "why",
                    &["\"finished\"", "\"asks-user\"", "\"asks-user2\"", "\"cap\""],
                );
                if self.n(3) == 0 {
                    self.field(&mut r, "after", &["\"restart\"", "\"pause\""]);
                }
            }
            "permission_denied" => {
                self.field(&mut r, "turn_kind", &["\"post-compaction\"", "\"user\""]);
                self.field(&mut r, "caused_by", &["\"plugin\"", "\"user\""]);
                self.field(&mut r, "guard_class", &["\"push\"", "\"rm\""]);
                self.field(
                    &mut r,
                    "reason_class",
                    &["\"classifier-unavailable\"", "\"rule\""],
                );
            }
            "handoff_publish" => self.field(
                &mut r,
                "lint_rules",
                &["[\"HT-1\",\"HT-2\"]", "[\"HT-1\"]", "[]", "{}"],
            ),
            "heal" => self.field(
                &mut r,
                "result",
                &["\"REFUSED:sha\"", "\"REFUSED:sha-x\"", "\"ok\""],
            ),
            "watch_error" => self.field(
                &mut r,
                "error_class",
                &["\"write-failed\"", "\"hard-stop\""],
            ),
            "config_effective" => {
                self.field(&mut r, "target", &["400000", "\"250000\"", "\"4e5\""]);
                self.field(&mut r, "soft_max", &["600000", "599999"]);
                self.field(&mut r, "native_trigger", &["900000", "-5"]);
            }
            "dispatch" => self.field(&mut r, "trigger", &triggers),
            _ => {}
        }
        r.push('}');
        r
    }

    /// The rows of one file, a few lines that are none among them.
    fn rows(&mut self, n: usize) -> String {
        let mut out = String::new();
        for _ in 0..n {
            let l = match self.n(60) {
                0 => "[1]".into(),
                1 => "not json".into(),
                2 => String::new(),
                _ => self.row(),
            };
            out.push_str(&l);
            out.push('\n');
        }
        out
    }
}

/// The watch folder of a few sessions with drawn rows.
fn drawn(seed: u64) -> Vec<(String, String)> {
    let mut d = Draw(seed * 7919 + 1);
    let mut out = Vec::new();
    for n in 0..1 + d.n(5) as u32 {
        let s = format!("{:x}b5e7a10-1111-4222-8333-444455556666", n + 1);
        for end in [
            ".jsonl",
            ".classic.jsonl",
            ".alerts.jsonl",
            "/compactions.jsonl",
        ] {
            if d.n(5) > 0 {
                let n = d.n(30);
                out.push((format!("{s}{end}"), d.rows(n)));
            }
        }
        if d.n(3) == 0 {
            out.push((format!("{s}/events/e.json"), d.row()));
        }
    }
    out
}

fn laid(mut c: Case, at: &str, files: &[(String, String)]) -> Case {
    for (f, data) in files {
        c = c.file(format!("{at}/{f}"), data);
    }
    c
}

const PAGE: &str = "0 WATCH-REPORT @D/acct/";

#[test]
fn the_page_and_the_audit_of_drawn_rows_are_perls() {
    let stage = Stage::new("watch-report");
    let mut all = Vec::new();
    for seed in 0..60 {
        let files = drawn(seed);
        let of = |want: &str, args: &[&str]| laid(watch(want, args), W, &files);
        all.push(of(PAGE, &["report"]));
        all.push(of("", &["audit"]));
        let since = ["3d", "2026-10-18", "all", "1d"][seed as usize % 4];
        all.push(of(PAGE, &["report", "--since", since]));
        all.push(of("", &["audit", &format!("--since={since}")]));
        // the logs of a folder: the ones by name alone, `<sid>/` is not looked into
        let input = |want: &str, args: &[&str], at: &str| laid(watch(want, args), at, &files);
        all.push(input(
            "0 # Watch report",
            &["report", "--input", "@D/in"],
            "in/rows",
        ));
        all.push(input("", &["audit", "--input=@D/in"], "in").dir("in"));
    }
    same(&stage, &all);
}

/// Rows with every event and field of the export's schema, and keep-warm gaps.
fn every_field(stage: &Stage) -> PathBuf {
    let dir = stage.dir.join("rows");
    let st = Command::new("perl")
        .arg(pair::repo().join("native/tests/export_rows.pl"))
        .arg(stage.plugin.join("helper/lib"))
        .arg(stage.plugin.join("assets/handoff-spec.json"))
        .arg(&dir)
        .status();
    assert!(st.unwrap().success());
    // left out: a list or an object that Perl prints or adds up as its address in memory, and a number that
    // is added and that 53 bits do not hold, whose sum Perl prints in one of two forms
    let summed = [
        "lost_U",
        "lost_D",
        "lost_X",
        "fabricated_check_tokens",
        "untimed_check_marks",
        "tool_calls",
        "summary_chars",
    ];
    let shown = [
        "rule",
        "ts",
        "severity",
        "alert_id",
        "session_id",
        "actor",
        "nonce",
        "line",
        "error_class",
    ];
    let after = |l: &str, k: &str| {
        let key = format!("\"{k}\":");
        l.match_indices(&key)
            .map(|(i, _)| l[i + key.len()..].to_string())
            .collect::<Vec<_>>()
    };
    let address = |l: &&str| {
        let is_ref = |v: &String| v.starts_with(['[', '{']);
        let large = |v: &String| {
            let own = v.split([',', '}']).next().unwrap_or("");
            own.contains(['e', 'E']) || own.bytes().filter(u8::is_ascii_digit).count() > 15
        };
        summed
            .iter()
            .flat_map(|k| after(l, k))
            .any(|v| is_ref(&v) || large(&v))
            || shown.iter().flat_map(|k| after(l, k)).any(|v| is_ref(&v))
            || after(l, "lint_rules")
                .iter()
                .any(|v| v[1..].contains(['[', '{']))
    };
    for e in std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file())
    {
        let t = std::fs::read_to_string(e.path()).unwrap();
        let kept: Vec<&str> = t.lines().filter(|l| !address(l)).collect();
        std::fs::write(e.path(), kept.join("\n") + "\n").unwrap();
    }
    dir
}

const SALT: [u8; 32] = *b"0123456789abcdef0123456789abcdef";

fn salted(c: Case) -> Case {
    c.file(format!("{W}/export-salt"), SALT)
        .file(format!("{W}/install-id"), "0011223344556677\n")
        .env("STORE_TEST_NO_GIT", "1")
}

/// Gaps of one session, each with a warm answer and what came next.
fn gaps(n: usize) -> String {
    let mut out = String::new();
    for i in 0..n {
        let t = |s: usize| {
            let s = i * 100 + s;
            format!(
                "2026-10-20T{:02}:{:02}:{:02}Z",
                s / 3600 % 24,
                s / 60 % 60,
                s % 60
            )
        };
        let why = ["user-turn", "cap", "no-idle-path"][i % 3];
        let _ = write!(
            out,
            "{{\"ev\":\"keep_warm_start\",\"ts\":\"{}\"}}\n{{\"ev\":\"keep_warm_send\",\"ts\":\"{}\"}}\n\
             {{\"ev\":\"keep_warm_ping\",\"ts\":\"{}\",\"result\":\"warm\"}}\n\
             {{\"ev\":\"keep_warm_stop\",\"ts\":\"{}\",\"why\":\"{why}\",\"gap_s\":{},\"handover\":{}}}\n\
             {{\"ev\":\"cache_after_gap\",\"ts\":\"{}\",\"result\":\"{}\",\"cache_read\":{},\"cache_creation\":{},\"gap_s\":9}}\n",
            t(1),
            t(2),
            t(3),
            t(4),
            i * 3,
            i % 2 == 0,
            t(5),
            ["hit", "miss", "none", "odd"][i % 4],
            i * 7,
            (n - i) * 5,
        );
    }
    out
}

#[test]
fn every_field_and_the_keep_warm_table_are_perls() {
    let stage = Stage::new("watch-fields");
    let rows = every_field(&stage);
    let live = |want: &str, args: &[&str]| watch(want, args).tree(&rows, W);
    let mut all = vec![
        live(PAGE, &["report"]),
        live("1 AUDIT FAIL ", &["audit"]),
        live(PAGE, &["report", "--since", "1d"]),
        salted(live(PAGE, &["report", "--export"])),
        salted(live(PAGE, &["report", "--export", "--since", "2026-10-21"])),
        watch("0 # Watch report", &["report", "--input", "@D/in"]).tree(&rows, "in"),
    ];
    for n in [0, 1, 49, 50, 51, 1003] {
        let f = format!("{W}/{SID}.jsonl");
        all.push(watch(PAGE, &["report"]).file(&f, gaps(n)));
        all.push(salted(watch(PAGE, &["report", "--export"])).file(&f, gaps(n)));
    }
    for seed in 0..20 {
        let c = laid(watch(PAGE, &["report", "--export"]), W, &drawn(1000 + seed));
        all.push(salted(c));
    }
    same(&stage, &all);
}

/// One text out of an answer: a salt that a run draws.
fn no_salt(s: &mut Seen) {
    s.left
        .retain(|l| !l.contains("/export-salt\"") && !l.contains("/install-id\""));
}

#[test]
fn where_the_page_goes_is_perls() {
    let stage = Stage::new("watch-out");
    let rows = |c: Case| laid(c, W, &drawn(3));
    let page = |n: &str| format!("{W}/reports/2026-10-21_watch-report{n}.md");
    let report = |want: &str, args: &[&str]| rows(watch(want, &["report"]).args(args));
    let all = vec![
        // no log folder at all
        watch(PAGE, &["report"]),
        watch("0 AUDIT: PASS (0 sessions)", &["audit"]),
        report(PAGE, &[]).file(page(""), "taken"),
        report(PAGE, &[])
            .file(page(""), "taken")
            .file(page("-2"), "too"),
        report(PAGE, &[]).link(&page(""), "@D/nosuch"),
        report(PAGE, &[]).dir(&page("")),
        report("73 REFUSED: output folder not writable", &[])
            .file(format!("{W}/reports"), "a file"),
        report("73 REFUSED: output folder not writable", &[])
            .dir(&format!("{W}/reports"))
            .mode(&format!("{W}/reports"), 0o500),
        report("0 WATCH-REPORT @D/o.md", &["--out", "@D/o.md"]),
        report("0 WATCH-REPORT o.md", &["--out", "o.md"]),
        report("73 REFUSED: output file exists", &["--out", "@D/o.md"]).file("o.md", "mine"),
        report("73 REFUSED: output file exists", &["--out", "@D/o.md"]).link("o.md", "@D/nosuch"),
        report("73 REFUSED: output file exists", &["--out", "@D"]),
        // the folder of --out is not made
        report(
            "73 REFUSED: output folder not writable",
            &["--out", "@D/no/o.md"],
        ),
        report(
            "73 REFUSED: output folder not writable",
            &["--out", "@D/shut/o.md"],
        )
        .dir("shut")
        .mode("shut", 0o500),
        report(
            "73 REFUSED: output folder not writable",
            &["--out", "@D/f/o.md"],
        )
        .file("f", "x"),
        // an export's folder: its rows/, or the files beside it
        watch("0 # Watch report", &["report", "--input=@D/in"]).dir("in"),
        watch("0 # Watch report", &["report", "--input", "@D/in"])
            .file("in/a.jsonl", Draw(5).rows(20))
            .file("in/rows/b.jsonl", Draw(6).rows(20)),
        watch("0 # Watch report", &["report", "--input", "@D/in"])
            .file("in/rows/b.jsonl", Draw(6).rows(20))
            .file("in/rows/.hidden.jsonl", Draw(7).rows(20))
            .file("in/rows/b c.jsonl", Draw(8).rows(20))
            .file(
                format!("in/rows/{}.jsonl", "a".repeat(80)),
                Draw(9).rows(20),
            )
            .file(
                format!("in/rows/{}.jsonl", "a".repeat(81)),
                Draw(9).rows(20),
            )
            .link("in/rows/l.jsonl", "b.jsonl"),
        watch(
            "0 WATCH-REPORT @D/p.md",
            &["report", "--out", "@D/p.md", "--input", "@D/in"],
        )
        .file("in/a.jsonl", Draw(5).rows(20)),
        // a name of the user's in an exported page: only its class words pass, so one is laid in a version
        salted(watch(
            "0 WATCH-REPORT",
            &["report", "--export", "--out", "@D/e.md"],
        ))
        .file(
            format!("{W}/{SID}.jsonl"),
            "{\"ev\":\"alert\",\"rule\":\"A-12\",\"severity\":\"/x\"}\n",
        ),
    ];
    same(&stage, &all);
    // the first export of a machine draws a salt: the ids differ, so no session is laid
    let first = watch(PAGE, &["report", "--export"]).env("STORE_TEST_NO_GIT", "1");
    pair::same_but(&stage, &[first], no_salt);
}

/// A page that holds one of the user's names is not written: the name is the folder of a repository
/// among the handoffs, and stands in the rows as a rule's id.
#[test]
fn a_name_in_an_exported_page_refuses_it() {
    let stage = Stage::new("watch-names");
    let row = "{\"ev\":\"handoff_publish\",\"lint_rules\":[\"zebra_farm\"]}\n";
    let c = |want: &str, repo: &str| {
        let c = salted(watch(want, &["report", "--export"]));
        c.file(format!("{W}/{SID}.jsonl"), row)
            .file(format!("{ROOT}/{repo}/general/x.md"), "x")
    };
    let no = "3 REFUSED: identity in the export";
    same(&stage, &[c(no, "zebra_farm"), c(PAGE, "other_farm")]);
}

/// The names of `repo_roots` count for `report`'s bundle alone: Perl's exported page is written with
/// them in it, and no git is asked for their remotes.
#[test]
fn repo_roots_are_no_names_of_an_exported_page() {
    let stage = Stage::new("watch-roots");
    let git = "[core]\n\trepositoryformatversion = 0\n[remote \"origin\"]\n\turl = \
               git@forge.example:zebra_farm/audit.git\n";
    let c = |root: &str| {
        let row = "{\"ev\":\"handoff_publish\",\"lint_rules\":[\"zebra_farm\"]}\n";
        let mut c = salted(watch(PAGE, &["report", "--export"]));
        c = c.env("STORE_TEST_NO_GIT", "0");
        c.file(format!("{W}/{SID}.jsonl"), row)
            .file(format!("{root}/.git/HEAD"), "ref: refs/heads/main\n")
            .file(format!("{root}/.git/config"), git)
            .dir(&format!("{root}/.git/objects"))
            .dir(&format!("{root}/.git/refs"))
            .option("repo_roots", &format!("\"@D/{root}\""))
    };
    same(
        &stage,
        &["zebra_farm", "claude", "audit", "elsewhere"].map(c),
    );
}

/// Two reports at once take two names.
#[test]
fn reports_at_once_never_share_a_name() {
    let stage = Stage::new("watch-once");
    let dir = stage.dir.join("x");
    let run = |dir: &Path| {
        Command::new(env!("CARGO_BIN_EXE_store"))
            .args(["watch", "report"])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", dir)
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", pair::NOW)
            .env("STORE_PLUGIN_ROOT", &stage.plugin)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    std::fs::create_dir_all(&dir).unwrap();
    let all: Vec<_> = (0..6).map(|_| run(&dir)).collect();
    let mut names: Vec<Vec<u8>> = Vec::new();
    for c in all {
        let o = c.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(0));
        names.push(o.stdout);
    }
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 6);
}
