//! `begin`, `stamp`, `evidence`, `verify`, `restore-evidence`, `stash`, `locate`, `lane`, `receipt` and
//! `project` against the Perl helper, whole calls (tests/common/pair.rs).
#![cfg(unix)]

mod common;

use common::pair::{self, Case, SID, Seen, Stage, case, same_but};
use std::path::{Path, PathBuf};
use std::process::Command;

const SID8: &str = "5e55a001";
/// The session before this one, and a stranger's.
const PREV: &str = "9999aaaa-0c0f-4f1e-9a00-00000000b002";
const OTHER: &str = "7777bbbb-0c0f-4f1e-9a00-00000000c003";
const ROOT: &str = "acct/.local/state/afk-compact/handoffs";
const DISP: &str = "acct/.local/state/afk-compact/disposable";

fn replace(b: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// The nonces drawn in a call: `<sid8>-<8 hex digits>`.
fn drawn(seen: &Seen) -> Vec<Vec<u8>> {
    let mut all = seen.out.clone();
    all.extend(seen.left.join("\n").into_bytes());
    let mut l: Vec<Vec<u8>> = Vec::new();
    // a session without an id is `anon-<16 digits>`, its sid8 `anon<4 digits>`
    for i in 0..all.len() {
        let id = all[i..].strip_prefix(b"anon-").and_then(|r| r.get(..16));
        let id = id.filter(|n| n.iter().all(u8::is_ascii_hexdigit));
        if let Some(n) = id.filter(|n| !l.iter().any(|x| x == n)) {
            l.push(n.to_vec());
            l.push([b"anon", &n[..4]].concat());
        }
    }
    let heads: Vec<Vec<u8>> = l
        .iter()
        .filter(|n| n.starts_with(b"anon"))
        .chain([&SID8.as_bytes().to_vec(), &OTHER.as_bytes()[..8].to_vec()])
        .map(|n| [&n[..], b"-"].concat())
        .collect();
    for i in 0..all.len() {
        let after = heads.iter().find_map(|h| all[i..].strip_prefix(&h[..]));
        let Some(n) = after.and_then(|r| r.get(..8)) else {
            continue;
        };
        let hex = n.iter().all(u8::is_ascii_hexdigit);
        // the test's own ids and stages stay as they are
        let own = n.starts_with(b"00") && n[4..].starts_with(b"00");
        if hex && !own && !l.iter().any(|x| x == n) {
            l.push(n.to_vec());
        }
    }
    l
}

/// Takes out the drawn nonces, the helper's process number in the log's rows, and git's own files (a copied
/// index is written anew by `git status`).
fn mask(seen: &mut Seen) {
    let nonces = drawn(seen);
    let clean = |b: &[u8]| {
        nonces
            .iter()
            .fold(b.to_vec(), |b, n| replace(&b, n, b"NNNNNNNN"))
    };
    seen.out = clean(&seen.out);
    seen.err = clean(&seen.err);
    let mut left = std::mem::take(&mut seen.left);
    left.retain(|l| !l.contains("/.git/"));
    seen.left = left
        .iter()
        .map(|l| {
            let mut l = String::from_utf8(clean(l.as_bytes())).unwrap();
            let head = "\\\"pid\\\":";
            if !l.contains(".jsonl\"") {
                return l;
            }
            let at: Vec<usize> = l.match_indices(head).map(|(i, h)| i + h.len()).collect();
            for i in at.into_iter().rev() {
                let n = l[i..].bytes().take_while(u8::is_ascii_digit).count();
                l.replace_range(i..i + n, "N");
            }
            l
        })
        .collect();
    seen.left.sort();
}

fn check(stage: &Stage, cases: &[Case]) {
    same_but(stage, cases, mask);
}

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", "2026-10-20T10:00:00+0000")
        .env("GIT_COMMITTER_DATE", "2026-10-20T10:00:00+0000")
        .output()
        .unwrap();
    assert!(
        st.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&st.stderr)
    );
}

fn head(dir: &Path) -> String {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output();
    String::from_utf8(o.unwrap().stdout)
        .unwrap()
        .trim()
        .to_string()
}

/// A repository on branch `feat/PAY-12-x` with two commits, a changed file and two new ones; the commits.
fn repo(stage: &Stage) -> (PathBuf, String, String) {
    let d = stage.dir.join("made/shop");
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "feat/PAY-12-x"]);
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    std::fs::write(d.join(".gitignore"), "*.log\n").unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-q", "-m", "first"]);
    let first = head(&d);
    std::fs::write(d.join("a.txt"), "two\n").unwrap();
    git(&d, &["commit", "-q", "-am", "second"]);
    let second = head(&d);
    std::fs::write(d.join("a.txt"), "three\n").unwrap();
    std::fs::write(d.join("new.txt"), "new\n").unwrap();
    std::fs::write(d.join("n\u{e9} w.txt"), "").unwrap();
    (d, first, second)
}

/// A handoff's text.
fn doc(sid: &str, date: &str, more: &str, body: &str) -> String {
    let nonce = "00aa00aa";
    format!(
        "---\nkind: handoff\nsession_id: {sid}\ndate: {date}\nnonce: {nonce}\n{more}---\n\
         # A title\n\n## In flight\n- U-3, D-12 and X-001; not AU-9 nor U-1234567\n{body}\n"
    )
}

/// A handoff with its marker and its closing line.
fn marked(brand: &str, sid: &str, date: &str, more: &str) -> String {
    let (open, close, nonce) = ('\u{27ea}', '\u{27eb}', "n=00aa00aa");
    let version = "v1";
    format!(
        "---\nkind: handoff\nsession_id: {sid}\ndate: {date}\nnonce: 00aa00aa\n{more}---\n\
         {open}{brand} {version} {nonce} s=main{close}\n# T\ntext\n{open}/{brand} {nonce}{close}\n"
    )
}

fn begin() -> Case {
    case("0 {\"ahead\":", &["begin", "--sid", SID])
}

fn record(pid: &str, sid: &str, state: &str, more: &str) -> (String, String) {
    let sid8 = &sid[..8];
    (
        format!("{ROOT}/.sessions/by-pid/{pid}-1.{state}-{sid8}.json"),
        format!(
            "{{\"session_id\":\"{sid}\",\"pid\":{pid},\"pid_lstart\":\"Tue Oct 20 14:05:12 2026\",\
             \"ts\":\"2026-10-21T10:00:00+03:00\"{more}}}"
        ),
    )
}

#[test]
fn begin_outside_git() {
    let s = Stage::new("d3-begin");
    let b = "acct/.local/state/afk-compact/handoffs/cwd/general";
    let mine = doc(SID, "2026-10-21T10:00:00+03:00", "", "U-7");
    let prev = doc(PREV, "2026-10-21T09:00:00+03:00", "", "D-40");
    let other = |t: &str| doc(OTHER, t, "", "X-5");
    let late = "2026-10-21T12:00:00+03:00";
    let lineage = format!("{{\"previous_session_id\":\"{PREV}\",\"lineage_reason\":\"clear\"}}");
    let lineage_file = format!("{ROOT}/.sessions/{SID}.lineage.json");
    let (rec, rec_text) = record("4242", SID, "live", "");
    let usage = |w: &str, a: &[&str]| case(w, a);
    let many = |n: usize| {
        (0..n).fold(begin(), |c, i| {
            let t = format!("2026-10-21T12:{i:02}:00+03:00");
            c.file(format!("{b}/o{i}.md"), other(&t))
        })
    };
    let last = |more: &str| format!("{{\"last_handoff\":{{\"path\":\"@D/{b}/m.md\"{more}}}}}");
    let pin = format!("{ROOT}/.sessions/{SID}.json");
    let cases = [
        begin(),
        begin().args(&["--topic", "Fix the Émile_thing!"]),
        begin().args(&["--topic", "--"]).wants("0 {"),
        begin().args(&["--topic", &"long word ".repeat(12)]),
        begin().args(&["--topic", "pay", "--topic-explicit"]),
        begin().args(&["--topic", "general", "--topic-explicit"]),
        begin()
            .args(&["--topic", "0", "--topic-explicit"])
            .file(
                &pin,
                format!("{{\"bucket\":\"cwd/pay\",\"bucket_path\":\"@D/{ROOT}/cwd/pay\"}}"),
            )
            .holds("cwd/pay/"),
        begin().args(&["--topic", "0", "--topic-explicit"]),
        begin().args(&["--topic-explicit"]),
        begin().args(&["--cwd", "@D/cwd/none"]),
        begin().args(&["--cwd", "@D/acct"]).file("acct/x", ""),
        begin().args(&["--root", "@D/acct/store"]),
        begin().args(&["--root", "~/store", "--disposable-root", "~/disp"]),
        begin().args(&[
            "--root",
            "",
            "--keep-days",
            "${user_config.x}",
            "--quota-mb",
            "7",
        ]),
        begin().args(&["--keep-days", "3", "--queue-cmd", "@D/none"]),
        begin().args(&["--root", "@D/acct"]),
        begin()
            .args(&["--root", "@D/cwd/r"])
            .file("cwd/.git/HEAD", "ref: refs/heads/x\n")
            .wants("3 REFUSED: "),
        begin()
            .args(&["--disposable-root", "@D/closed/r"])
            .dir("closed")
            .mode("closed", 0o777),
        case("0 {", &["begin"]),
        case("0 {", &["begin", "--sid", "short"]),
        case("0 {", &["begin", "--sid", "anon-12345678"]),
        case("0 {", &["begin"]).file(&rec, &rec_text),
        begin().file(&rec, &rec_text),
        case("0 {", &["begin", "--sid", OTHER]).file(&rec, &rec_text),
        usage("64 begin: usage: unexpected argument x", &["begin", "x"]),
        usage("64 begin: usage: ", &["begin", "--nope"]),
        usage("64 begin: usage: ", &["begin", "--sid"]),
        // the carry base
        begin().file(format!("{b}/m.md"), &mine),
        begin()
            .file(format!("{b}/m.md"), &mine)
            .file(format!("{b}/o.md"), other(late)),
        begin()
            .file(format!("{b}/m.md"), &mine)
            .file(&pin, last("")),
        begin()
            .file(format!("{b}/m.md"), &mine)
            .file(&pin, last(",\"head\":\"x\"")),
        begin().file(format!("{b}/m.md"), &mine).file(&pin, "[1]"),
        begin()
            .file(&lineage_file, &lineage)
            .file(format!("{b}/p.md"), &prev),
        begin()
            .file(&lineage_file, &lineage)
            .file(format!("{b}/p.md"), &prev)
            .file(format!("{b}/o.md"), other(late)),
        begin().file(format!("{b}/o.md"), other(late)),
        begin().file(format!("{b}/o.md"), other("yesterday")),
        begin().file(
            format!("{b}/o.md"),
            other(late).replace("kind: handoff", "kind: note"),
        ),
        begin().file(
            format!("{b}/o.md"),
            other(late).replace("nonce", "imported_from: repo:x\nnonce"),
        ),
        begin().file(
            format!("{b}/o.md"),
            other(late).replace("session_id", "sid"),
        ),
        begin()
            .file(format!("{b}/a.md"), other(late))
            .file(format!("{b}/b.md"), other(late)),
        many(5),
        many(40).file(format!("{b}/m.md"), &mine),
        begin().file(format!("{b}/\u{e9}.md"), other(late)),
        // a pin names the bucket
        begin().file(&pin, "{\"bucket\":\"cwd/pinned\"}"),
        begin().file(&pin, "{\"bucket\":\"../out\"}"),
        // the old default root is read
        begin().file("acct/.claude/handoffs/cwd/general/o.md", other(late)),
        // log_dir elsewhere
        begin().option("log_dir", "\"@D/acct/logs\""),
        begin().option("log_dir", "\"/\""),
        begin()
            .option("disposable_keep_days", "5")
            .option("evidence_quota_mb", "\"9\""),
        begin().option("handoff_reuse_window_min", "33"),
        begin().option("handoff_reuse_window_min", "\"99999\""),
        begin().option("ticket_pattern", "\"x(\""),
    ];
    check(&s, &cases);
}

#[test]
fn begin_in_git() {
    let s = Stage::new("d3-git");
    let (from, first, second) = repo(&s);
    let b = format!("{ROOT}/shop/PAY-12");
    let git = || begin().tree(&from, "shop").args(&["--cwd", "@D/shop"]);
    let at = |c: &str| {
        let more = format!("git_commit: {c}\n");
        doc(SID, "2026-10-21T10:00:00+03:00", &more, "")
    };
    let peer = |pid: &str, wt: &str| {
        let (f, t) = record(pid, OTHER, "live", &format!(",\"worktree\":\"@D/{wt}\""));
        // the test's own process has another start time
        (f, t)
    };
    let (pf, pt) = peer("4243", "shop");
    // the test's own process as another session's
    let pid = std::process::id().to_string();
    let ps = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid])
        .env("LC_ALL", "C")
        .env("TZ", "Europe/Berlin")
        .output();
    let started = String::from_utf8(ps.unwrap().stdout).unwrap();
    let live = |wt: &str| {
        let (f, t) = peer(&pid, wt);
        git().file(f, t.replace("Tue Oct 20 14:05:12 2026", started.trim()))
    };
    let held = format!("{ROOT}/.sessions/{OTHER}.json");
    let decl = "{\"version\":1,\"mode\":\"repo\",\"root\":\"docs/handoffs\"}";
    let slot = |n: usize| {
        let one = |i: usize| format!("{{\"id\":\"t{i}\",\"output\":\"@D/shop/{i}.log\"}}");
        let l: Vec<String> = (0..n).map(one).collect();
        format!(
            "{{\"seq\":3,\"ts\":\"2026-10-21T10:00:00Z\",\"tasks\":[{}],\"crons\":[{{\"task_id\":\"c\",\
             \"status\":\"on\"}},5]}}",
            l.join(",")
        )
    };
    let bg = |f: &str| format!("{ROOT}/.watch/{SID}/bg/{f}");
    let long: String = (0..60).fold(String::new(), |t, i| {
        t + &format!("{{\"path\":\"/tmp/afk-none/some/longer/name-{i}.txt\"}}\n")
    });
    let paths = format!("{ROOT}/.watch/{SID}/paths.jsonl");
    let odd = "{\"p\":\"F=@D/cwd\"}\n{\"path\":\"exit:/tmp/none.x\"}\n{\"path\":\"$S/x\"}\nno\n\
               {\"path\":\"/tmp/$S\"}\n{\"path\":\"/a/.../b\"}\n{\"path\":\"/tmp/x-\"}\n\
               {\"path\":\"/tmp/c-%03d\"}\n{\"path\":\"/tmp/*\"}\n{\"path\":[1]}\n[2]\n\
               {\"path\":\"@D/shop/a.txt\"}\n{\"path\":\"@D/shop/a.txt\"}\n{\"path\":\"/tmp/n\\u00e9\"}\n\n";
    let long_doc = |i: usize| {
        let t = format!("2026-10-21T12:{i:02}:00+03:00");
        doc(OTHER, &t, "", "")
    };
    let full = (0..6).fold(git().file(&paths, &long), |c, i| {
        c.file(format!("{b}/{}-{i}.md", "n".repeat(120)), long_doc(i))
    });
    let cases = [
        git(),
        git().args(&["--topic", "Other", "--topic-explicit"]),
        git().file(format!("{b}/m.md"), at(&first)),
        git().file(format!("{b}/m.md"), at(&second)),
        git().file(
            format!("{b}/m.md"),
            at(&first).replace("# A", &format!("{} # A", &second[..7])),
        ),
        git().file(format!("{b}/m.md"), at("HEAD~1")),
        git().file(format!("{b}/m.md"), at("--output=x")),
        git().file(&pf, &pt),
        live("shop").holds("\"live_peers\":[{"),
        live("else"),
        live("else")
            .file(&held, "{\"bucket\":\"shop/other\"}")
            .args(&["--topic", "other", "--topic-explicit"])
            .holds("\"held_by\":\"7777bbbb\""),
        live("shop")
            .file(
                &held,
                format!("{{\"bucket_path\":\"@D/{ROOT}/shop/other\"}}"),
            )
            .args(&["--topic", "other", "--topic-explicit"])
            .holds("\"held_by\":\"7777bbbb\""),
        git().file("shop/.git/MERGE_HEAD", ""),
        git()
            .dir("shop/.git/rebase-merge")
            .file("shop/.git/REVERT_HEAD", ""),
        git().file("shop/.claude/handoffs.json", decl),
        git()
            .file("shop/.claude/handoffs.json", decl)
            .option("repo_roots", "\"@D/shop\""),
        git().file(bg("slot-1.json"), slot(2)),
        git()
            .file(bg("slot-1.json"), slot(12))
            .file(bg("slot-2.json"), "{\"seq\":2}"),
        git().file(&paths, odd),
        git().file(&paths, &long),
        git().file(&paths, &long).env("STORE_TEST_PATHS_MAX", "500"),
        git()
            .file(&paths, &long)
            .env("STORE_TEST_PATHS_MAX", "0500"),
        full.clone(),
        full.clone().file(bg("slot-1.json"), slot(12)),
        full.args(&["--root", "@D/acct/store"]),
        git().option("ticket_pattern", "\"feat\""),
        git().args(&["--cwd", "@D/shop/.git"]).wants("0 {"),
    ];
    check(&s, &cases);
}

const QUEUE: &str = "#!/bin/sh\necho \"$@\" >> @D/calls\n";

fn queue(c: Case, body: &str) -> Case {
    c.aged()
        .option("queue_cmd", "\"@D/q\"")
        .file("q", format!("{QUEUE}{body}\n"))
        .mode("q", 0o755)
}

#[test]
fn begin_with_a_queue_a_turn_and_gsd() {
    let s = Stage::new("d3-turn");
    let list = |more: &str| {
        format!(
            "cat <<'E'\n{{\"schema\":\"queue-stub/v1\",\"commands\":[\"adopt\",\"adopt:must-exist\"]{more}}}\nE"
        )
    };
    let ht = "00bb00bb";
    let turn = |more: &str| {
        format!(
            "{{\"v\":1,\"ht\":\"{ht}\",\"opened_at\":\"2026-10-21T14:00:00+03:00\",\"max_calls\":12{more}}}"
        )
    };
    let at = format!("{ROOT}/.watch/{SID}/handoff-turn/{ht}");
    let old = format!("{ROOT}/cwd/old");
    let stage = format!("{old}/.staging/{SID8}-00cc00cc");
    let set = format!(
        "{{\"nonce\":\"00cc00cc\",\"stem\":\"st\",\"bucket\":\"@D/{old}\",\"bucket_source\":\"pin\"}}"
    );
    let bound = begin()
        .file(format!("{at}.json"), turn(""))
        .file(format!("{at}.stage"), format!("@D/{stage}\n"));
    let state = "---\nstatus: executing\nstopped_at: Phase 2\nlast_activity: 2026-10-21\n---\n";
    let row = |cmd: &str| {
        format!(
            "{{\"type\":\"user\",\"sessionId\":\"{SID}\",\"uuid\":\"u1\",\"timestamp\":\"2026-10-21T10:00:00Z\",\
             \"message\":{{\"role\":\"user\",\"content\":\"<command-name>{cmd}</command-name>\\n\
             <command-args>2</command-args>\"}}}}\n"
        )
    };
    // the transcript's folder is named for the call's: each byte that is no letter or digit a dash
    let transcript = |n: usize, cmd: &str| {
        let cwd = s.dir.join(format!("c{n}/cwd"));
        let dash = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
        let slug: String = cwd.to_str().unwrap().chars().map(dash).collect();
        let c = begin().holds("\"gsd\":{\"");
        // one of the same session in another folder: only the folder's name tells which is meant
        c.file(
            format!("acct/.claude/projects/{slug}/{SID}.jsonl"),
            row(cmd),
        )
        .file(
            format!("acct/.claude/projects/-elsewhere/{SID}.jsonl"),
            row("/help"),
        )
    };
    let bound_to = |set: String| {
        bound
            .clone()
            .file(format!("{stage}/settings.json"), set)
            .handed()
    };
    // what no begin writes: the whole call is Perl's, before the ticket pattern that ran too long is noted
    // (the name holds 16 digits of the sha256 of `(?^:[A-Z]+-[0-9]+)`)
    let (from, ..) = repo(&s);
    let perls = [
        bound_to(set.replace("\"pin\"", "[]")),
        bound_to(set.replace("\"00cc00cc\"", "0")),
        bound_to(set.replace("\"pin\"", "true")),
        bound_to(set.replace("\"pin\"", "[]"))
            .tree(&from, "shop")
            .args(&["--cwd", "@D/shop"])
            .option("ticket_pattern", "\"[A-Z]+-[0-9]+\"")
            .file(
                format!("{ROOT}/.watch/{SID}/once/regex_slow.ticket_pattern.b9ee9f80635f03ea"),
                "0 999999\n",
            ),
    ];
    for c in &perls {
        pair::hands_over(&s, &s.dir.join("alone"), c);
    }
    let mut cases = vec![
        queue(
            begin(),
            &list(",\"lane\":\"lane:a/b\",\"open\":2,\"items\":[{\"id\":\"q1\"},{\"id\":\"q2\"}]"),
        ),
        queue(begin(), &list(",\"lane\":\"auto:x\",\"open\":0")),
        queue(begin(), &list(",\"lane\":\"b\u{e9}d\",\"open\":1")),
        queue(begin(), &list("")),
        queue(begin(), "echo no"),
        queue(begin(), "echo '{\"schema\":\"x\"}'"),
        queue(begin(), "exit 3"),
        begin().option("queue_cmd", "\"@D/q\"").file("q", "x"),
        begin().file(format!("{at}.json"), turn("")),
        bound.clone(),
        bound.clone().file(format!("{stage}/settings.json"), &set),
        bound
            .clone()
            .file(format!("{stage}/settings.json"), "{\"nonce\":\"x\"}"),
        bound.clone().file(format!("{at}.closed"), "x\n"),
        begin().file(format!("{at}.json"), turn("").replace("T14:", "T12:")),
        begin()
            .file(format!("{at}.json"), turn(""))
            .file(format!("{at}.published"), "x"),
    ];
    cases.extend(perls);
    for (cmd, planned) in [
        ("/gsd-execute-phase", true),
        ("/gsd-execute-phase", false),
        ("/gsd-autonomous", true),
    ] {
        // (`check` runs a case in the folder of its place)
        let c = transcript(cases.len() + 1, cmd);
        cases.push(if planned {
            c.file("cwd/.planning/STATE.md", state)
        } else {
            c
        });
    }
    check(&s, &cases);
}

/// Another begin binds the turn while this one makes its stage, and its settings are what no begin writes: the call
/// is Perl's, and this one's stage is gone again.
#[test]
fn a_damaged_stage_that_was_bound_first() {
    let s = Stage::new("d3-first");
    let dir = s.dir.join("first");
    let at = format!("{ROOT}/.watch/{SID}/handoff-turn/00bb00bb");
    let other = format!("{ROOT}/cwd/general/.staging/{SID8}-00cc00cc");
    let c = begin()
        .file(
            format!("{at}.json"),
            "{\"v\":1,\"ht\":\"00bb00bb\",\"opened_at\":\"2026-10-21T14:00:00+03:00\",\"max_calls\":12}",
        )
        .fifo(&format!("{at}.stage"))
        .fifo("next")
        .file("last", format!("@D/{other}\n"))
        .file(
            format!("{other}/settings.json"),
            format!("{{\"nonce\":0,\"stem\":\"st\",\"bucket\":\"@D/{ROOT}/cwd/general\"}}"),
        );
    pair::lay(&s, &dir, &c);
    // the two looks for a stage before this one's is made find none; the third is the one after it
    let (bound, d) = (dir.join(format!("{at}.stage")), dir.clone());
    let other_begin = std::thread::spawn(move || {
        use std::io::Write;
        for then in ["next", "last"] {
            let mut w = std::fs::OpenOptions::new()
                .write(true)
                .open(&bound)
                .unwrap();
            std::fs::rename(d.join(then), &bound).unwrap();
            w.write_all(b"/none\n").unwrap();
        }
    });
    let o = pair::next(&s, &dir, &c, pair::Side::Native);
    let out = String::from_utf8_lossy(&o.out);
    assert_eq!((o.code, &*out), (Some(3), "REFUSED: helper-runtime\n"));
    other_begin.join().unwrap();
    let stages: Vec<_> = std::fs::read_dir(dir.join(&other).parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(stages, [&*format!("{SID8}-00cc00cc")]);
}

/// A stage of this session as `begin` makes it, its nonce fixed.
fn staged(c: Case) -> Case {
    let (b, st) = (format!("{ROOT}/cwd/general"), stage_dir());
    c.file(
        format!("{st}/settings.json"),
        format!(
            "{{\"session_id\":\"{SID}\",\"sid8\":\"{SID8}\",\"nonce\":\"00dd00dd\",\"stem\":\"2026_x\",\
             \"bucket\":\"@D/{b}\",\"checked_at\":\"2026-10-21 13:00 +0200\",\"settings\":{{}}}}"
        ),
    )
}

fn stage_dir() -> String {
    format!("{ROOT}/cwd/general/.staging/{SID8}-00dd00dd")
}

#[test]
fn stamp() {
    let s = Stage::new("d3-stamp");
    let st = stage_dir();
    let call = |w: &str| staged(case(w, &["stamp", "--stage", &format!("@D/{st}")]));
    let cases = [
        call("0 2026-10-21 "),
        call("0 2026-10-21 ").file(format!("{st}/stamps.log"), "x"),
        call("70 stamp: append ").dir(&format!("{st}/stamps.log")),
        call("3 REFUSED: no-stage").file(format!("{st}/settings.json"), "{}"),
        call("3 REFUSED: no-stage").with("--stage", "@D/none"),
        call("64 stamp: usage: unexpected argument x").arg("x"),
        case("64 stamp: usage: --stage is required", &["stamp"]),
    ];
    check(&s, &cases);
}

/// A full disk: the message names the file.
#[cfg(target_os = "linux")]
#[test]
fn stamp_on_a_full_disk() {
    let s = Stage::new("d3-full");
    let st = stage_dir();
    let c = staged(case(
        &format!("70 stamp: write @D/{st}/stamps.log: "),
        &["stamp", "--stage", &format!("@D/{st}")],
    ));
    check(&s, &[c.link(&format!("{st}/stamps.log"), "/dev/full")]);
}

/// A text with a hard hit of the secret rules, and one with a soft hit.
fn secrets() -> (String, String) {
    let key = format!("{}{}", "AKIA", "ABCDEFGHIJKLMNOP");
    let word = format!("{}{}", "Zk9Qw3Lm", "8Xv2Tb7R");
    (format!("a\n{key}\n"), format!("password={word}\n"))
}

#[test]
fn evidence_of_files() {
    let s = Stage::new("d3-ev");
    let st = stage_dir();
    let (hard, soft) = secrets();
    let call = |a: &[&str]| {
        staged(case("0 ", &["evidence", "--stage", &format!("@D/{st}")]))
            .args(a)
            .aged()
            .file("cwd/a.txt", "one\n")
            .file("cwd/b.txt", "two\n")
    };
    let keep = |f: &str| call(&["--keep", &format!("@D/cwd/{f}")]);
    let many = (0..104).fold(call(&["--keep", "d"]), |c, i| {
        c.file(format!("cwd/d/f{i:03}"), format!("{i}"))
    });
    let row = "{\"status\":\"copied\",\"bytes\":1048570,\"where\":\"keep\",\"copy\":\"x\"}\n";
    let big = "x".repeat(10 * 1024 * 1024 + 1);
    let cases = [
        keep("a.txt"),
        call(&["--keep", "a.txt", "b.txt", "--dispose", "a.txt"]),
        call(&["--keep", "a.txt", "--keep", "a.txt"]),
        call(&["--dispose", "none", "a.txt"]),
        call(&["--dispose", "a.txt"]).option("disposable_keep_days", "0"),
        call(&["--keep", "d"])
            .file("cwd/d/1", "1")
            .file("cwd/d/e/2", "2")
            .file("cwd/d/.git/x", "x")
            .link("cwd/d/l", "1"),
        call(&["--keep", "d"]).dir("cwd/d").wants("0 "),
        many,
        keep("n\u{e9} w.x.log").file("cwd/n\u{e9} w.x.log", "\u{e9}"),
        keep("new\nline").file("cwd/new\nline", "x"),
        keep("bytes").file("cwd/bytes", b"\xff\x00\xfe".as_slice()),
        keep("hard").file("cwd/hard", &hard),
        keep("soft").file("cwd/soft", &soft),
        keep(".netrc").file("cwd/.netrc", "x"),
        keep(".env").file("cwd/.env", "A=1"),
        keep("a.txt").link("cwd/l", "a.txt").arg("l"),
        keep("big").file("cwd/big", &big),
        keep("a.txt")
            .file(format!("{st}/evidence.jsonl"), row)
            .option("evidence_total_max_mb", "1"),
        keep("a.txt")
            .file(format!("{st}/evidence.jsonl"), row)
            .option("evidence_total_max_mb", "1")
            .file("cwd/b.txt", "x".repeat(9))
            .arg("b.txt"),
        keep("a.txt")
            .file(
                format!("{ROOT}/cwd/general/compact/x"),
                "x".repeat(1_700_000),
            )
            .option("evidence_quota_mb", "1"),
        keep("a.txt").option("secret_extra_rules", "\"NAME:a.*\""),
        keep("a.txt").option("secret_extra_rules", "\"WARN:one\""),
        keep("a.txt")
            .option("disposable_root", "\"@D/cwd/r\"")
            .file("cwd/.git/HEAD", "ref: refs/heads/x\n")
            .wants("3 REFUSED: "),
        staged(case("64 evidence: usage: nothing to do", &["evidence"])),
        case(
            "64 evidence: usage: --stage is required",
            &["evidence", "--keep", "a"],
        ),
        call(&["--keep"]).wants("64 evidence: usage: "),
        call(&["--keep", "a.txt"])
            .with("--stage", "@D/none")
            .wants("3 REFUSED: no-stage"),
    ];
    check(&s, &cases);
}

#[test]
fn evidence_of_a_clone() {
    let s = Stage::new("d3-clone");
    let (from, ..) = repo(&s);
    let (hard, soft) = secrets();
    let made = |name: &str, steps: &dyn Fn(&Path)| {
        let to = s.dir.join(format!("made/{name}"));
        let st = Command::new("cp").arg("-Rp").arg(&from).arg(&to).status();
        assert!(st.unwrap().success());
        steps(&to);
        to
    };
    let put = |d: &Path, f: &str, t: &str| std::fs::write(d.join(f), t).unwrap();
    let commit = |d: &Path, m: &str| {
        git(d, &["add", "-A", "-f"]);
        git(d, &["commit", "-q", "-m", m]);
    };
    let denied = made("denied", &|d| {
        put(d, ".netrc", "x\n");
        put(d, "\u{e9}.txt", "x\n");
        commit(d, "third");
        put(d, ".netrc", "y\n");
        put(d, "a.txt", "four\n");
    });
    let only = made("only", &|d| {
        commit(d, "third");
        put(d, ".netrc", "x\n");
        commit(d, "fourth");
    });
    let moved = made("moved", &|d| {
        put(d, ".netrc", &"some lines\n".repeat(9));
        commit(d, "third");
        git(d, &["mv", ".netrc", "plain.txt"]);
        put(d, "a.txt", "five\n");
        commit(d, "fourth");
    });
    let leak = made("leak", &|d| {
        put(d, "h.txt", &hard);
        commit(d, "third");
        put(d, "s.txt", &soft);
        commit(d, "fourth");
    });
    let st = stage_dir();
    let call = |d: &Path| {
        let c = staged(case("0 ", &["evidence", "--stage", &format!("@D/{st}")]));
        c.args(&["--clone", "@D/clone"]).tree(d, "clone")
    };
    let cases = [
        call(&from),
        call(&denied),
        call(&only),
        call(&moved),
        call(&leak),
        call(&from).option("secret_extra_rules", "\"NAME:*.txt\""),
        call(&from).with("--clone", "@D/cwd"),
        call(&from).with("--clone", "@D/none"),
    ];
    check(&s, &cases);
}

#[test]
fn verify_and_restore() {
    let s = Stage::new("d3-verify");
    let b = format!("{ROOT}/cwd/general");
    let sha = "2c8b08da5ce60398e1f19af0e5dccc744df274b826abe585eaba68c525434806";
    let head =
        "copy_path\torigin\tbytes\tsha256\tmtime\tcopied_at\tmode\tscan\tregen_cmd\tmeaning\n";
    let rows = format!(
        "{head}@D/{b}/evidence/h/one.txt\t/o/one\t4\t{sha}\t-\t-\t-\tfull\t-\t-\n\
         @D/{b}/evidence/h/two.x.log\t/o/two\t4\tffff\t-\t-\t-\tfull\t-\t-\n\
         @D/none\t/o/three\t4\t-\t-\t-\t-\tfull\t-\t-\n-\t/o/four\t-\t-\t-\t-\t-\twithheld\t-\t-\n\
         -\t/o/five\t-\t-\t-\t-\t-\tpruned\t-\t-\n@D/x\t/o/six\t-\t-\t-\t-\t-\tpruned\t-\t-\n\
         -\t@D/cwd/r\t2\t-\t-\t-\t-\tref-only\t-\t-\n-\t@D/cwd/r\t3\t-\t-\t-\t-\tref-only\t-\t-\n\
         -\t@D/cwd/r\t-\t-\t-\t-\t-\tref-only\t-\t-\n-\t@D/cwd/e\t0\t-\t-\t-\t-\tref-only\t-\t-\n\
         @D/{b}/evidence/h/one.txt\t/o/one\t4\t{sha}\t-\t-\t-\tredacted\t-\t-\n\
         @D/acct/.claude/trash-staging/d/old.txt\t/o/old\t4\t{sha}\t-\t-\t-\tfull\t-\t-\n"
    );
    let with = |c: Case| {
        c.file(format!("{b}/h.md"), "x")
            .file(format!("{b}/evidence/h/MANIFEST.tsv"), &rows)
            .file(format!("{b}/evidence/h/one.txt"), "one\n")
            .file(format!("{b}/evidence/h/two.x.log"), "two\n")
            .file(format!("{DISP}/d/old.txt"), "one\n")
            .file("cwd/r", "rr")
            .file("cwd/e", "")
    };
    let h = format!("@D/{b}/h.md");
    let verify = |w: &str| with(case(w, &["verify", &h]));
    let restore = |w: &str| with(case(w, &["restore-evidence", &h, "--to", "@D/to"]));
    let cases = [
        verify("0 ok @D/"),
        case("0 no manifest", &["verify", "x.md"]).file("cwd/x.md", "x"),
        case("3 REFUSED: not-found", &["verify", "x.md"]),
        case("64 verify: usage: verify <handoff>", &["verify"]),
        case("64 verify: usage: ", &["verify", "a", "b"]),
        case("64 verify: usage: ", &["verify", "--x"]),
        restore("0 @D/to/one.txt"),
        restore("0 @D/to/one-2.txt").file("to/one.txt", "x"),
        restore("0 @D/cwd/new/one.txt").with("--to", "new"),
        restore("70 restore-evidence: ").file("to", "x"),
        // a folder made below one with the set-group-ID bit has it too on Linux, until its mode is set
        restore("0 @D/cwd/new/a/one.txt")
            .with("--to", "new/a")
            .mode("cwd", 0o2700),
        restore("64 restore-evidence: usage: --to DIR").without("--to"),
        restore("64 restore-evidence: usage: --to DIR").with("--to", ""),
        case(
            "3 REFUSED: no-manifest",
            &["restore-evidence", "x.md", "--to", "y"],
        )
        .file("cwd/x.md", ""),
        case(
            "64 restore-evidence: usage: restore-evidence <h",
            &["restore-evidence"],
        ),
    ];
    check(&s, &cases);
}

#[test]
fn stash() {
    let s = Stage::new("d3-stash");
    let (hard, soft) = secrets();
    let day = format!("{DISP}/2026-10-21/stash");
    let call = |w: &str, f: &str, t: &str| case(w, &["stash", f]).file(format!("cwd/{f}"), t);
    let ok = format!("0 @D/{day}/2026-10-21_");
    let cases = [
        call(&ok, "a.txt", "one\n"),
        call(&ok, "a", ""),
        call(&ok, "n\u{e9}.tar.gz", "\u{e9}"),
        call(&ok, ".hidden", "x"),
        call(&ok, "b", "").file("cwd/b", b"\xff\x00".as_slice()),
        call("0 ADVISORY secret-", "soft", &soft),
        call("", "hard", &hard),
        call("3 REFUSED: withheld", ".netrc", "x"),
        call("0 ADVISORY secret-warn rules=user-warn-1", "u", "tests")
            .option("secret_extra_rules", "\"WARN:tests\""),
        call("3 REFUSED: ", "a", "x")
            .option("disposable_root", "\"@D/cwd/r\"")
            .file("cwd/.git/HEAD", "ref: refs/heads/x\n"),
        case("3 REFUSED: not-found", &["stash", "none"]),
        case("3 REFUSED: not-found", &["stash", "@D/cwd"]),
        case("64 stash: usage: stash <path>", &["stash"]),
        case("64 stash: usage: stash <path>", &["stash", "a", "b"]),
    ];
    check(&s, &cases);
}

#[test]
fn lane() {
    let s = Stage::new("d3-lane");
    let call = |w: &str| case(w, &["lane", "adopt", "--lane", "lane:a/b"]);
    let caps = "cat <<'E'\nlane:a/b bound\nE";
    let cases = [
        call("0 queue: off"),
        queue(call("0 lane: lane:a/b"), caps),
        queue(call("0 lane: lane:a/b"), caps).arg("--if-free"),
        queue(
            call("0 lane: lane:c\nmismatch: asked for lane:a/b"),
            "printf '\\n \\n\\033now lane:c\\n'",
        ),
        queue(call("0 lane: auto:x"), "printf '{\\n\"lane\":\"auto:x\"}'"),
        queue(call("3 REFUSED: queue answer names no lane"), "echo hi"),
        queue(call("3 REFUSED: queue answer names no lane"), "true"),
        queue(
            call("3 REFUSED: held holder=ab.c kind=process"),
            "echo 'held holder=ab.c kind=process'; exit 3",
        ),
        queue(
            call("3 REFUSED: held"),
            "echo 'held holder=a/b kind=other'; exit 3",
        ),
        queue(call("3 REFUSED: no-lane"), "exit 4"),
        queue(call("3 REFUSED: error"), "exit 6"),
        queue(call("3 REFUSED: unsupported"), "exit 2"),
        queue(call("3 REFUSED: queue exit 9"), "exit 9"),
        queue(call("3 REFUSED: lane-id (only"), "").with("--lane", "auto:x"),
        queue(call("3 REFUSED: lane-id (only"), "").with("--lane", "lane:\u{e9}"),
        queue(call("64 lane: usage: --lane ID"), "").without("--lane"),
        call("3 REFUSED: queue degraded (not-executable)").option("queue_cmd", "\"@D/none\""),
        case("64 lane: usage: lane adopt", &["lane"]),
        case("64 lane: usage: lane adopt", &["lane", "drop"]),
    ];
    check(&s, &cases);
}

#[test]
fn receipt() {
    let s = Stage::new("d3-receipt");
    let ok = || {
        let a = [
            "receipt",
            "--relation",
            "other",
            "--tier",
            "T2",
            "--calls",
            "3",
            "--questions",
            "0",
        ];
        case("0 ", &a)
    };
    let bad = |w: &str| ok().wants(&format!("64 receipt: usage: {w}"));
    let (rec, text) = record("4242", SID, "live", "");
    let cases = [
        ok(),
        ok().file(&rec, &text),
        ok().args(&["--handoff", &format!("@D/{ROOT}/a/b/c.md")])
            .file(format!("{ROOT}/a/b/c.md"), ""),
        ok().args(&["--handoff", "@D/acct/.claude/handoffs/a/c.md"])
            .file("acct/.claude/handoffs/a/c.md", ""),
        ok().args(&["--handoff", "@D/x.md"]),
        ok().args(&[
            "--handoff",
            "none",
            "--adopt",
            "Held, x",
            "--drift",
            " a:b ,none,-,C_d,,",
        ]),
        ok().args(&[
            "--bg",
            "dead=2,Live=1,none,dead=3",
            "--cmds-asked",
            "007",
            "--cmds-run",
            "0",
        ]),
        ok().args(&["--approvals", "carried=2,asked=1"]),
        ok().args(&["--approvals", "none"]),
        ok().args(&["--approvals", ""]),
        ok().args(&["--approvals", ","]),
        bad("--approvals carried=n").args(&["--approvals", "used=1,used=1"]),
        bad("--approvals carried=n").args(&["--approvals", "used=12345"]),
        bad("--bg status=count,\u{2026}").args(&["--bg", "a b=1"]),
        bad("bad token 'x y'").args(&["--drift", "x y"]),
        bad("bad token '\u{e9}'").args(&["--adopt", "\u{e9}"]),
        bad("--relation same-session|").with("--relation", "x"),
        bad("--tier T1|T2|T3").with("--tier", "T4"),
        bad("--calls N").with("--calls", "x"),
        bad("--questions N").with("--questions", "12345"),
        bad("--cmds-run N").args(&["--cmds-run", "-1"]),
        bad("unexpected argument x").arg("x"),
    ];
    check(&s, &cases);
}

/// PF-4: a count in another script's digits is refused, where Perl warns and writes 0.
#[test]
fn receipt_takes_ascii_digits() {
    let s = Stage::new("d3-digits");
    let two = "\u{661}\u{662}";
    let ok = [
        ("--relation", "other"),
        ("--tier", "T1"),
        ("--calls", "3"),
        ("--questions", "0"),
    ];
    let base = ok
        .iter()
        .fold(case("", &["receipt"]), |c, (k, v)| c.with(k, v));
    for (flag, value, usage) in [
        ("--calls", two.to_string(), "--calls N"),
        ("--questions", two.to_string(), "--questions N"),
        ("--cmds-asked", two.to_string(), "--cmds-asked N"),
        ("--cmds-run", two.to_string(), "--cmds-run N"),
        ("--bg", format!("dead={two}"), "--bg status=count,\u{2026}"),
        (
            "--approvals",
            format!("used={two}"),
            "--approvals carried=n,used=n,asked=n",
        ),
    ] {
        let c = base.clone().with(flag, &value);
        let seen = pair::run(&s, &s.dir.join("c"), &c, pair::Side::Native);
        let err = String::from_utf8_lossy(&seen.err).into_owned();
        assert_eq!(seen.code, Some(64), "{flag}: {err}");
        assert_eq!(err, format!("receipt: usage: {usage}\n"));
        assert!(!seen.left.iter().any(|l| l.contains(".jsonl")), "{flag}");
    }
}

#[test]
fn locate() {
    let s = Stage::new("d3-locate");
    let (from, ..) = repo(&s);
    let b = format!("{ROOT}/cwd/pay-12");
    let call = |w: &str| case(w, &["locate", "--sid", SID]);
    let t = |d: u32, h: u32| format!("2026-10-{d:02}T{h:02}:00:00+03:00");
    let own = doc(SID, &t(21, 10), "", "");
    let other = doc(OTHER, &t(21, 12), "", "");
    let copy = |sid: &str, kind: &str, at: &str, more: &str| {
        format!(
            "---\nkind: {kind}\nsession_id: {sid}\ndate: {at}\nwriter: mod\nactor: main\n{more}---\nsome text\n"
        )
    };
    let lineage = format!("{{\"previous_session_id\":\"{PREV}\",\"lineage_reason\":\"clear\"}}");
    let lineage_file = format!("{ROOT}/.sessions/{SID}.lineage.json");
    let shaped = |sid: &str, at: &str| marked(&s.brand, sid, at, "");
    let decl = "{\"version\":1,\"mode\":\"repo\",\"root\":\"docs/h\"}";
    let export = |sid: &str, n: &str| {
        doc(sid, &t(20, 9), "export: repo\nticket: PAY-12\n", "").replace("00aa00aa", n)
    };
    let shop = |w: &str| {
        call(w)
            .args(&["--cwd", "@D/shop"])
            .tree(&from, "shop")
            .file("shop/.claude/handoffs.json", decl)
            .file("shop/docs/h/PAY-12/x.md", export(OTHER, "00ee00ee"))
    };
    let accepted = |w: &str| shop(w).option("repo_roots", "\"@D/shop\"");
    let long = format!(
        "{own}## B\n{}\n## C\n{}\n",
        "word ".repeat(7000),
        "word ".repeat(7000)
    );
    let stage = |n: &str, more: &str| {
        (
            format!("{b}/.staging/{SID8}-{n}/body.md"),
            format!("{b}/.staging/{SID8}-{n}/settings.json"),
            format!("{{\"session_id\":\"{SID}\"{more}}}"),
        )
    };
    let (b1, s1, t1) = stage("00000001", ",\"date\":\"2026-10-21T09:00:00+03:00\"");
    let (b2, s2, t2) = stage("00000002", "");
    let cases = [
        call("0 tier: none\npick: none"),
        call("0 tier: 3").file(format!("{b}/m.md"), &own),
        // an argument that is there but cannot be read: no other file takes its place
        call("0 tier: 1\npick: \n")
            .args(&["--arg", "@D/cwd/u.md"])
            .file("cwd/u.md", &other)
            .mode("cwd/u.md", 0)
            .file(format!("{b}/m.md"), &own)
            .warns(),
        call("0 tier: 1\npick: \n")
            .args(&["--arg", &format!("@D/{b}/compact/u.md")])
            .file(format!("{b}/compact/u.md"), &own)
            .mode(&format!("{b}/compact/u.md"), 0)
            .file(format!("{b}/m.md"), &own)
            .warns(),
        call("0 tier: 3")
            .file(format!("{b}/m.md"), &own)
            .file(format!("{b}/o.md"), &other),
        call("0 tier: 3").file(format!("{b}/m.md"), shaped(SID, &t(21, 9))),
        call("0 tier: 3").file(format!("{b}/m.md"), &long),
        call("0 tier: 3").file(format!("{b}/m.md"), doc(SID, "never", "", "")),
        call("0 tier: 3").file(format!("{b}/m.md"), doc(SID, &t(15, 9), "", "")),
        call("0 tier: 3").file(format!("{b}/m.md"), doc(SID, &t(1, 9), "", "")),
        call("0 tier: 3").file(format!("{b}/m.md"), doc(SID, &t(30, 9), "", "")),
        call("0 tier: 4")
            .file(&lineage_file, &lineage)
            .file(format!("{b}/p.md"), doc(PREV, &t(20, 1), "", "")),
        call("0 tier: 3")
            .file(
                format!("{b}/compact/m.md"),
                copy(SID, "compact-summary", &t(21, 11), "verdict: ok\n"),
            )
            .file(
                format!("{b}/compact/subagents/s.md"),
                copy(SID, "subagent-summary", &t(21, 12), ""),
            ),
        call("0 tier: 3")
            .file(
                format!("{b}/compact/m.md"),
                copy(
                    SID,
                    "compact-summary",
                    &t(21, 11),
                    "summary_text: not saved\ntranscript_path: /t.jsonl\n",
                ),
            )
            .file(format!("{b}/m.md"), &own),
        call("0 tier: 6").file(format!("{b}/o.md"), &other),
        call("0 tier: 5")
            .file(format!("{b}/o.md"), &other)
            .args(&["--arg", " PAY-12 "]),
        call("0 tier: 6")
            .file(format!("{b}/o.md"), &other)
            .args(&["--arg", "pay"]),
        call("0 tier: 6")
            .file(format!("{b}/o.md"), &other)
            .args(&["--arg", " "]),
        call("0 tier: 1")
            .file(format!("{b}/o.md"), &other)
            .args(&["--arg", &format!("@D/{b}/o.md")]),
        call("0 tier: 1")
            .file("cwd/o.md", &own)
            .args(&["--arg", "o.md"]),
        call("0 tier: 1")
            .file(format!("{b}/o.md"), &other)
            .file(format!("{b}/p.md"), doc(OTHER, &t(21, 13), "", ""))
            .args(&["--arg", &format!("@D/{b}/o.md")]),
        call("0 tier: 2")
            .file(
                format!("{b}/compact/m.md"),
                copy(SID, "compact-summary", &t(21, 11), ""),
            )
            .args(&["--arg", &format!("@D/{b}/compact/m.md")]),
        call("0 tier: 1")
            .file(
                format!("{b}/compact/subagents/m.md"),
                copy(OTHER, "subagent-summary", &t(21, 11), ""),
            )
            .args(&["--arg", &format!("@D/{b}/compact/subagents/m.md")]),
        call("0 tier: none").args(&["--arg", "@D/none.md"]),
        call("0 tier: 3").file("acct/.claude/handoffs/cwd/x/m.md", &own),
        call("0 tier: 3")
            .file(
                format!("{ROOT}/.sessions/{SID}.json"),
                format!("{{\"bucket_path\":\"@D/{ROOT}/else/x\"}}"),
            )
            .file(format!("{ROOT}/else/x/m.md"), &own),
        call("0 tier: none")
            .file(&b1, "x")
            .file(&s1, &t1)
            .file(&b2, "x")
            .file(&s2, &t2)
            .time(b2.as_str(), 1_600_000_000, 1_600_000_000),
        call("0 tier: none")
            .option("resume_proceed", "\"confirm\"")
            .option("prod_patterns", "\"live\"")
            .option("queue_cmd", "\"@D/none\""),
        shop("0 tier: none"),
        accepted("0 tier: 6"),
        accepted("0 tier: 5").args(&["--arg", "pay-12"]),
        accepted("0 tier: 6")
            .file("shop/.continue-here.md", "")
            .file("shop/.planning/HANDOFF.json", "")
            .file("shop/.planning/.continue-here-2", ""),
        accepted("0 tier: 6").file(
            format!("{ROOT}/shop/PAY-12/x.md"),
            export(OTHER, "00ee00ee").replace("export: repo\n", ""),
        ),
        accepted("0 tier: 1")
            .args(&["--arg", "@D/shop/docs/h/PAY-12/y.md"])
            .file("shop/docs/h/PAY-12/y.md", export(SID, "00ef00ef")),
        call("0 ")
            .tree(&from, "shop")
            .args(&["--cwd", "@D/shop"])
            .file(format!("{ROOT}/shop/PAY-12/o.md"), &other)
            .file(format!("{ROOT}/shop/z/o.md"), doc(PREV, &t(21, 13), "", ""))
            .option("ticket_pattern", "\"feat\""),
        case("0 tier: none", &["locate"]),
        case(
            "0 tier: none",
            &["locate", "--sid", "", "--cwd", "", "--arg", ""],
        ),
        case("64 locate: usage: unexpected argument x", &["locate", "x"]),
    ];
    check(&s, &cases);
}

#[test]
fn project() {
    let s = Stage::new("d3-project");
    let (from, ..) = repo(&s);
    let decl = |t: &str| format!("{{\"version\":1,\"mode\":\"repo\"{t}}}");
    let call =
        |w: &str, verb: &str| case(w, &["project", verb, "--cwd", "@D/shop"]).tree(&from, "shop");
    let status = |w: &str| call(w, "status");
    let init = |w: &str| call(w, "init");
    let file = "shop/.claude/handoffs.json";
    let mode = "0 handoff mode: ";
    let cases = [
        status(mode),
        status("0 {").arg("--json"),
        status("0 {")
            .arg("--json")
            .file(file, decl(""))
            .option("repo_roots", "\"@D/shop\""),
        status("0 {")
            .arg("--json")
            .file(file, decl(",\"root\":\"../x\"")),
        status(mode).file(file, decl("")),
        status(mode).file(file, "[]"),
        status(mode)
            .file(file, decl(""))
            .option("repo_roots", "\"@D/shop\"")
            .file("shop/.claude/handoffs/.gitignore", "x\n")
            .file("shop/.claude/handoffs/t/a.md", "x"),
        status(mode)
            .file(file, decl(",\"root\":\"x.log\""))
            .option("repo_roots", "\"@D/shop\""),
        status(mode).with("--cwd", "@D/cwd"),
        status("64 project: usage: --cwd @D/none is not").with("--cwd", "@D/none"),
        status("64 project: usage: unexpected argument x").arg("x"),
        init("0 created .claude/handoffs.json"),
        init("0 exists .claude/handoffs.json")
            .file(file, decl(",\"root\":\"docs/h\""))
            .file("shop/docs/h/README.md", "x"),
        init("0 exists .claude/handoffs.json")
            .file(file, decl(""))
            .option("repo_roots", "\"@D/shop\"")
            .link("shop/.claude/handoffs/README.md", "none"),
        init("3 REFUSED: repo-decl-invalid").file(file, "x"),
        init("3 REFUSED: not-in-git").with("--cwd", "@D/cwd"),
        init("3 REFUSED: ").link("shop/.claude/handoffs", "@D/cwd"),
        case("64 project: usage: project status|init|copy", &["project"]),
        case(
            "64 project: usage: project status|init|copy",
            &["project", "x"],
        ),
        case(
            "64 project: usage: --from private|repo",
            &["project", "copy"],
        ),
    ];
    check(&s, &cases);
}

#[test]
fn pin() {
    let s = Stage::new("d3-pin");
    let (from, ..) = repo(&s);
    let b = format!("{ROOT}/cwd/pay-12");
    let h = format!("@D/{b}/h.md");
    let call = |w: &str| case(w, &["pin", "--sid", SID, "--resumed-from", &h]);
    let shaped = |sid: &str, at: &str, more: &str| marked(&s.brand, sid, at, more);
    let day = |d: u32| format!("2026-10-{d:02}T10:00:00+03:00");
    let ok = "0 pinned cwd/pay-12\nrelation: other (not linked: ";
    let other = |why: &str| {
        call(&format!("{ok}{why})")).file(format!("{b}/h.md"), shaped(OTHER, &day(20), ""))
    };
    let start = |c: Case, source: &str| {
        let (f, t) = record("4242", SID, "live", &format!(",\"source\":\"{source}\""));
        c.file(f, t)
    };
    let ended = |c: Case, more: &str| {
        let (f, t) = record("4243", OTHER, "live", "");
        let (g, u) = record("4243", OTHER, "ended", more);
        c.file(f, t).file(g, u)
    };
    let all = |c: Case| ended(start(c, "startup"), "");
    let own = |w: &str| call(w).file(format!("{b}/h.md"), shaped(SID, &day(20), ""));
    let pin = format!("{ROOT}/.sessions/{SID}.json");
    let lineage = format!("{ROOT}/.sessions/{SID}.lineage.json");
    let link =
        |sid: &str| format!("{{\"previous_session_id\":\"{sid}\",\"lineage_reason\":\"clear\"}}");
    let long = shaped(OTHER, &day(21), &format!("x: {}\n", "y".repeat(5000)));
    let claim = format!("{ROOT}/.sessions/successors/{OTHER}.json");
    let claimed =
        |by: &str| format!("{{\"session_id\":\"{by}\",\"ts\":\"2026-10-21T10:00:00+03:00\"}}");
    let cases = [
        own("0 pinned cwd/pay-12"),
        own("0 pinned cwd/pay-12").args(&["--lane", "lane:a/b"]).file(&pin, "{\"last_handoff\":{\"path\":\"x\"},\"lane\":\"lane:c\"}"),
        own("0 pinned cwd/pay-12").args(&["--lane", ""]).file(&pin, "no json"),
        own("3 REFUSED: lane-id").args(&["--lane", "auto:x"]),
        own("0 pinned cwd/pay-12").file(&lineage, link(PREV)),
        own("0 pinned cwd/pay-12").file(format!("{b}/compact/c.md"), "x").with("--resumed-from", format!("@D/{b}/compact/c.md")).wants("0 pinned cwd/pay-12\nrelation: other (not linked: no session id)"),
        call("0 pinned cwd/old").with("--resumed-from", "@D/acct/.claude/handoffs/cwd/old/h.md").file("acct/.claude/handoffs/cwd/old/h.md", shaped(SID, &day(20), "")),
        call("3 REFUSED: not-found"),
        call("3 REFUSED: not-under-root").with("--resumed-from", "@D/cwd/h.md").file("cwd/h.md", "x"),
        case("3 REFUSED: no-session", &["pin", "--resumed-from", "x"]),
        case("64 pin: usage: --resumed-from PATH", &["pin", "--sid", SID]),
        case("64 pin: usage: unexpected argument x", &["pin", "x"]),
        other("no start record"),
        other("no start record").file(format!("{b}/h.md"), shaped(OTHER, &day(20), "")).tree(&from, "cwd/r").wants(ok),
        other("not a handoff").file(format!("{b}/h.md"), doc(OTHER, &day(20), "", "").replace("kind: handoff", "kind: x")),
        other("a repository export").file(format!("{b}/h.md"), shaped(OTHER, &day(20), "export: repo\n")),
        other("an imported copy").file(format!("{b}/h.md"), shaped(OTHER, &day(20), "imported_from: x\n")),
        other("integrity legacy").file(format!("{b}/h.md"), doc(OTHER, &day(20), "", "")),
        other("this session has a lineage link").file(&lineage, link(PREV)),
        start(other("started as clear"), "clear"),
        start(other("started as unknown"), "A b"),
        start(other("predecessor not ended"), "resume"),
        ended(start(other("predecessor cleared"), "startup"), ",\"reason\":\"clear\""),
        all(other("predecessor cleared")).file(
            format!("{ROOT}/.sessions/by-pid/4244-1.ended-{}.json", &OTHER[..8]),
            record("4244", OTHER, "ended", ",\"reason\":\"clear\",\"x\":\"a raw\ttab\"").1,
        ),
        all(other("not the newest")).file(format!("{ROOT}/else/x/n.md"), shaped(OTHER, &day(21), "")),
        all(other("not the newest")).file(format!("{ROOT}/else/x/n.md"), long),
        all(other("not the newest")).file(format!("{ROOT}/else/x/n.md"), shaped(OTHER, "none", "")),
        all(other("not the newest")).file(format!("{b}/h.md"), shaped(OTHER, "none", "")),
        // the claim on the session, by another one, by this one, and one that does not read
        all(other("claimed by another session")).file(&claim, claimed(PREV)),
        all(other("")).file(&claim, claimed(SID)).wants("0 pinned cwd/pay-12\nrelation: successor"),
        all(other("claimed by another session")).file(&claim, "x"),
        all(other("claimed by another session")).link(&claim, "@D/none"),
        all(other("claim failed")).file(format!("{ROOT}/.sessions/successors"), "x"),
        all(other("")).wants("0 pinned cwd/pay-12\nrelation: successor (handoff-resume)"),
        all(other("")).file(format!("{ROOT}/else/x/n.md"), shaped(OTHER, &day(19), "")).wants("0 pinned cwd/pay-12\nrelation: successor"),
        own("3 REFUSED: pin-locked").file(format!("{pin}.lock"), "{\"v\":1,\"sid\":\"x\",\"actor\":\"main\",\"pid\":@PID,\"host\":\"elsewhere\",\"ts\":\"2026-10-21T14:05:00+03:00\"}"),
    ];
    check(&s, &cases);
}

/// A Mac's file system takes no name that is no UTF-8.
const NOT_UTF8: &str = if cfg!(target_os = "macos") {
    "70 begin: mkdir @D/"
} else {
    "0 {\"ahead\":"
};

#[test]
fn begin_with_odd_files() {
    let s = Stage::new("d3-odd");
    let watch = format!("{ROOT}/.watch/{SID}");
    let b = format!("{ROOT}/cwd/general");
    let slot = "{\"seq\":1,\"ts\":5,\"tasks\":[{\"id\":\"7\",\"kind\":\"2.5\",\"status\":\"\",\"output\":\"~/x\"},\
                {\"id\":null,\"runtime_id\":\"r\",\"output_file\":\"@D/cwd/caf\u{e9}\",\"status\":null}]}";
    let pin = format!("{ROOT}/.sessions/{SID}.json");
    let lock = |more: &str| {
        format!(
            "{{\"v\":1,\"sid\":\"x\",\"actor\":\"main\",\"pid\":@PID,\"ts\":\"2026-10-21T14:05:00+03:00\"{more}}}"
        )
    };
    let lineage = format!("{ROOT}/.sessions/{SID}.lineage.json");
    let late = "2026-10-21T12:00:00+03:00";
    let paths = format!("{watch}/paths.jsonl");
    let odd: &[u8] = b"---\nkind: handoff\nsession_id: 'q'\ndate: 2026-10-21T12:00\n---\n\xff U-8\n## In flight\n";
    let cases = [
        begin().dir("cwd/n\u{e9} w").args(&["--cwd", "n\u{e9} w"]),
        begin()
            .arg("--cwd")
            .arg(b"@D/\xff".as_slice())
            .wants(NOT_UTF8),
        begin().arg("--topic").arg(b"\xff\xc3\xa9x".as_slice()),
        begin().arg("--root").arg("@D/acct/st\u{f6}re"),
        begin().file(format!("{watch}/bg/slot-01.json"), slot),
        begin().file(format!("{watch}/bg/slot-1.json"), "[]"),
        begin().file(&paths, "{\"path\":\"/tmp/none.a\"}\r\n{\"path\":5}\n{\"path\":\"\"}\n{\"path\":\"/tmp/a\\tb\"}"),
        begin().file(&paths, b"{\"path\":\"/tmp/\xff\"}\n{\"path\":\"/tmp/\xc3\xa9\"}\n".as_slice()),
        begin().dir(&paths),
        begin().file(format!("{pin}.lock"), lock("")),
        begin().file(format!("{pin}.lock"), lock(",\"host\":\"elsewhere\"")),
        begin().file(format!("{pin}.lock"), "x"),
        begin().file(&lineage, "{\"previous_session_id\":5,\"lineage_reason\":[1]}"),
        begin().file(&lineage, "{\"lineage_reason\":\"clear\"}"),
        begin().file(format!("{b}/o.md"), odd),
        begin().file(format!("{b}/a\nb.md"), doc(OTHER, late, "", "")),
        begin().file(format!("{b}/o.md"), doc(OTHER, late, "", "").replace("## In", " ## In")),
        begin().file(format!("{b}/o.md"), "no frontmatter U-5\n"),
        begin().dir(&format!("{b}/o.md")),
        begin().env("XDG_STATE_HOME", "@D/xdg"),
        begin().env("XDG_STATE_HOME", "rel"),
        begin().file("acct/.claude/settings.json", "{"),
        begin().no_env("HOME").args(&["--root", "@D/r", "--disposable-root", "@D/d"]).wants(""),
        begin().dir(&b).mode(&b, 0o555).wants("70 begin: mkdir @D/"),
        begin().env("STORE_TEST_CLAUDE_PID", "0:"),
    ];
    check(&s, &cases);
}

#[test]
fn a_damaged_plugin() {
    let old = Stage::new("d3-orphan");
    std::fs::write(old.plugin.join(".orphaned_at"), "1792500000").unwrap();
    check(&old, &[begin().holds("replaced by an install at")]);
    let spec = Stage::new("d3-spec");
    std::fs::write(spec.plugin.join("assets/handoff-spec.json"), "{").unwrap();
    let b = format!("{ROOT}/cwd/general");
    let (hard, _) = secrets();
    let o = doc(OTHER, "2026-10-21T12:00:00+03:00", "", "");
    let cases = [
        begin().file(format!("{b}/o.md"), &o).wants("").handed(),
        case("", &["stash", "a"]).file("cwd/a", &hard),
        staged(case(
            "",
            &[
                "evidence",
                "--stage",
                &format!("@D/{}", stage_dir()),
                "--keep",
                "a",
            ],
        ))
        .file("cwd/a", &hard),
        case("", &["locate", "--sid", SID]).file(format!("{b}/o.md"), &o),
        case("", &["locate", "--sid", OTHER]).file(format!("{b}/o.md"), &o),
    ];
    check(&spec, &cases);
}

#[test]
fn measure_of_a_handoff() {
    let s = Stage::new("d3-measure");
    let call = |w: &str, a: &[&str]| case(w, &["measure"]).args(a);
    let cases = [
        call(
            "0 Measured facts (2026-10-21 13:05 +0200)\nhandoff: not found x.md",
            &["x.md"],
        ),
        call("0 Measured facts", &["n\u{e9}/x"]),
        call("0 Measured facts", &["@D/cwd"]),
        call("0 Measured facts", &["", "--sid", SID]),
        call("64 ", &[]),
        call("64 ", &["a", "b"]),
        call("64 ", &["a", "--copy", "x"]),
        call("64 ", &["a", "--all"]),
        call("0 Measured facts", &["h.md", "--sid", SID]).file("cwd/h.md", "x"),
    ];
    check(&s, &cases);
}

/// A spec without the secret rules ends the last scan; the row of the approvals is written before it.
#[test]
fn measure_with_no_secret_rules() {
    let s = Stage::new("d3-no-rules");
    let spec = s.plugin.join("assets/handoff-spec.json");
    let text = std::fs::read_to_string(&spec).unwrap();
    let cut = text.replacen("\"secret_rules\"", "\"no_secret_rules\"", 1);
    assert_ne!(cut, text);
    std::fs::write(&spec, cut).unwrap();
    let h = format!("{ROOT}/cwd/general/h.md");
    let at = "2026-10-21T10:00:00+03:00";
    let c = case("70 ", &["measure", &format!("@D/{h}"), "--sid", SID]);
    let c = c.file(
        &h,
        marked(&s.brand, OTHER, at, "").replace("text\n", "## In flight\n`ls`\n"),
    );
    check(&s, std::slice::from_ref(&c));
    let seen = pair::run(&s, &s.dir.join("c"), &c, pair::Side::Native);
    assert!(
        seen.left.iter().any(|l| l.contains("approvals_carry")),
        "{seen:?}"
    );
}

#[test]
fn facts_of_a_handoff() {
    let s = Stage::new("d3-facts");
    let main = pair::repo().join("native/tests/handoff_facts_ref.pl");
    std::fs::copy(main, s.plugin.join("helper/main.pl")).unwrap();
    let (from, first, second) = repo(&s);
    let b = format!("{ROOT}/shop/PAY-12");
    let ask = |cwd: &str, own: &str| {
        let line = format!(
            "{{\"in\":{{\"handoff\":\"@D/{b}/h.md\",\"sid\":\"{SID}\",\"cwd\":\"@D/{cwd}\",\"own\":\"{own}\"}}}}\n"
        );
        case("0 {", &["__test", "handoff_facts", "--root", "@P"]).stdin(line)
    };
    let at = "2026-10-21T10:00:00+03:00";
    let write = |more: &str, body: &str| doc(OTHER, at, more, body);
    let h = format!("{b}/h.md");
    let git = |own: &str, text: String| ask("shop", own).tree(&from, "shop").file(&h, text);
    let commit = |c: &str| write(&format!("git_commit: {c}\n"), "");
    // a third commit on another line of the repository
    let side = s.dir.join("made/side");
    std::fs::create_dir_all(&side).unwrap();
    let st = Command::new("cp")
        .arg("-Rp")
        .arg(from.join(".git"))
        .arg(&side)
        .status();
    assert!(st.unwrap().success());
    crate::git(&side, &["checkout", "-q", "-f", "-b", "side", &first]);
    std::fs::write(side.join("z.txt"), "z\n").unwrap();
    crate::git(&side, &["add", "z.txt"]);
    crate::git(&side, &["commit", "-q", "-m", "third"]);
    let third = head(&side);
    let state = "---\nstatus: executing\nstopped_at: Phase 2\nlast_activity: 2026-10-21\n---\n";
    let planned = |own: &str, p: &str| {
        let c = git(own, write(&format!("gsd: {p}\n"), ""));
        c.file("shop/.planning/STATE.md", state)
            .file("else/.planning/STATE.md", state)
    };
    let quoted = |cmd: &str| {
        write(
            "",
            &format!("- run `ls` and `{cmd}`\n### x\n`git push`\n## Decisions\n`git push`\n"),
        )
    };
    let (hard, _) = secrets();
    let driver = |sid: &str| doc(sid, at, "", "  > - `Active driver: /gsd-autonomous`");
    let hop = |sid: &str, commit: &str, prev: &str| {
        doc(
            sid,
            at,
            &format!("git_commit: {commit}\nprevious_handoff: @D/{b}/{prev}\n"),
            "",
        )
    };
    let pid = std::process::id().to_string();
    let ps = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid])
        .env("LC_ALL", "C")
        .env("TZ", "Europe/Berlin")
        .output();
    let started = String::from_utf8(ps.unwrap().stdout).unwrap();
    let (live, live_text) = record(&pid, OTHER, "live", ",\"worktree\":\"@D/shop\"");
    let live_text = live_text.replace("Tue Oct 20 14:05:12 2026", started.trim());
    let cases = [
        ask("cwd", "0").file(&h, write("", "")),
        ask("cwd", "0").file(&h, write("worktree: @D/cwd\ngsd: rel/STATE.md\n", "")),
        git("0", write("", "")),
        git("0", commit(&first)).holds("(ours 0)"),
        git(
            "0",
            commit(&first).replace("# A", &format!("{} # A", &second[..7])),
        )
        .holds("(ours 1)"),
        git("0", commit(&second)).holds("same as git_commit"),
        git("0", commit(&second[..9])).holds("same as git_commit"),
        git("0", commit("abcdef1234")).holds("not found here"),
        git("0", commit("--help")),
        ask("shop", "0")
            .tree(&side, "shop")
            .file(&h, commit(&second))
            .holds("diverged from git_commit"),
        ask("shop", "0")
            .tree(&side, "shop")
            .file(&h, commit(&first))
            .holds("ahead of git_commit"),
        git("0", hop(OTHER, &first, "p.md")).file(format!("{b}/p.md"), hop(OTHER, &first, "h.md")),
        git("0", hop(OTHER, &second, "p.md"))
            .file(format!("{b}/p.md"), hop(PREV, &first, "none.md"))
            .holds("(foreign 9999aaaa)"),
        ask("shop", "0")
            .tree(&side, "shop")
            .file(&h, hop(OTHER, &third, "p.md").replace(&third, &first))
            .file(format!("{b}/p.md"), hop(OTHER, &third, "q.md")),
        planned("0", ".planning/STATE.md").holds("Phase 2"),
        planned("0", "@D/else/.planning/STATE.md").holds("outside this worktree"),
        planned("1", "@D/else/.planning/STATE.md").holds("another checkout"),
        planned("1", "@D/else/.planning/none.md").holds("not a GSD STATE.md path"),
        planned("1", "../else/.planning/STATE.md").holds("not a GSD STATE.md path"),
        planned("1", ".planning/workstreams/a-b/STATE.md").holds("missing"),
        planned("0", "in/.planning/STATE.md")
            .file("shop/in/.git", "x")
            .file("shop/in/.planning/STATE.md", state)
            .holds("outside"),
        git("0", quoted("git push --force")).holds("needs-ask"),
        git("0", quoted(hard.trim_start_matches("a\n").trim())).holds("needs-ask secret line"),
        git("0", driver(OTHER)).holds("transcript not found"),
        git("0", driver("q")).holds("no session id"),
        git("0", write("", ""))
            .file(&live, &live_text)
            .holds("handoff session live in another process"),
        git("0", format!("{}\u{e9}", write("worktree: /n\u{e9}\n", ""))),
    ];
    check(&s, &cases);
}

/// The exports of a sibling work tree: read under its own declaration and root check alone.
#[test]
fn locate_beside_a_work_tree() {
    let s = Stage::new("d3-sibling");
    let (from, first, _) = repo(&s);
    let decl = |root: &str| format!("{{\"version\":1,\"mode\":\"repo\",\"root\":\"{root}\"}}");
    let export = |n: &str| {
        let at = "2026-10-20T09:00:00+03:00";
        doc(OTHER, at, "export: repo\n", "").replace("00aa00aa", n)
    };
    // a linked work tree as `git worktree add` leaves it, at the case's own paths
    let call = |w: &str, root: &str| {
        let meta = "shop/.git/worktrees/w2";
        case(w, &["locate", "--sid", SID, "--cwd", "@D/shop"])
            .tree(&from, "shop")
            .option("repo_roots", "\"@D/shop\"")
            .file("shop/.claude/handoffs.json", decl("docs/h"))
            .file("shop/docs/h/PAY-12/x.md", export("00ee00ee"))
            .file(format!("{meta}/gitdir"), "@D/w2/.git\n")
            .file(format!("{meta}/commondir"), "../..\n")
            .file(format!("{meta}/HEAD"), format!("{first}\n"))
            .file("w2/.git", format!("gitdir: @D/{meta}\n"))
            .file("w2/.claude/handoffs.json", decl(root))
            .file(format!("w2/{root}/Z-1/y.md"), export("00ef00ef"))
    };
    let cases = [
        call("0 tier: 6", "docs/h").holds("repo:w2"),
        call("0 tier: 5", "docs/h")
            .args(&["--arg", "z-1"])
            .holds("source: repo:w2"),
        call("0 tier: 6", "docs/../h"),
        call("0 tier: 6", "docs/h").link("w2/docs/h/l", "@D/cwd"),
        call("0 tier: 6", "docs/h").file("w2/.claude/handoffs.json", "x"),
    ];
    check(&s, &cases);
}
