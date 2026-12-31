//! `measure --compact` against cmd/measure.pl, whole calls (tests/common/world.rs): the block, its cap and
//! `--all`, the one-line and facts forms, the usage errors. `--copy` waits for skills::approvals, so the
//! command's RUN is None and these tests are ignored: set it to `Some(run)` to run them (`--ignored`).
#![cfg(unix)]

mod common;

use common::world::{SID, Scenario, full, furnished, words};

fn call(more: &[&str]) -> Vec<Vec<u8>> {
    let mut a = vec!["measure", "--sid", SID, "--compact"];
    a.extend(["--root", "$W/w/root", "--log-dir", "$W/w/watch"]);
    a.extend(more);
    words(&a)
}

const HERE: [&str; 4] = ["--cwd", "$W/keep/repo", "--transcript", "$W/x/t.jsonl"];

fn all(name: &'static str, more: &[&str]) -> Scenario {
    let mut m = HERE.to_vec();
    m.extend(more);
    Scenario {
        name,
        files: full(),
        calls: vec![call(&m)],
        ..Scenario::default()
    }
}

/// A checkpoint of this session, then the measure of its nonce and of none.
fn after_checkpoint() -> Scenario {
    let mut s = all("after a checkpoint", &["--nonce", "1a2b3c4d"]);
    let mut c = vec!["checkpoint", "--sid", SID, "--nonce", "1a2b3c4d"];
    c.extend(["--root", "$W/w/root", "--log-dir", "$W/w/watch"]);
    c.extend(["--disposable-root", "$W/w/disp"]);
    c.extend(HERE);
    s.calls.insert(0, words(&c));
    s.calls.push(call(&HERE));
    let mut m = HERE.to_vec();
    m.extend(["--nonce", "99999999"]);
    s.calls.push(call(&m));
    s
}

fn many_tasks(name: &'static str, more: &[&str]) -> Scenario {
    let task = |i: usize| {
        let long = "y".repeat(70);
        format!(
            r#"{{"id":"t{i}{long}","type":"shell","status":"running","output_path":"/no/{i}"}}"#
        )
    };
    let tasks: Vec<String> = (0..30).map(task).collect();
    let slot = format!(
        r#"{{"seq":5,"ts":"2026-10-26T14:00:00Z","tasks":[{}]}}"#,
        tasks.join(",")
    );
    let mut s = all(name, more);
    s.files.push((
        "w/watch/0b5e7a10-1111-4222-8333-444455556666/bg/slot-3.json",
        slot.into_bytes(),
    ));
    s
}

/// A saved copy of an earlier compaction of this session.
fn copies() -> Vec<(&'static str, Vec<u8>)> {
    let front = |date: &str, nonce: &str, more: &str| {
        let own = format!(
            "---\nsession_id: {SID}\nactor: main\nnonce: {nonce}\ndate: {date}\n{more}---\nbody\n"
        );
        own.into_bytes()
    };
    let pointer = "summary_text: not saved\ntranscript_path: $W/home/.claude/projects/x/t.jsonl\n";
    vec![
        (
            "w/root/repo/main/compact/2026-10-25_10-00-00_0b5e7a10_c1-a.md",
            front("2026-10-25T10:00:00+03:00", "aaaaaaaa", ""),
        ),
        (
            "w/root/repo/main/compact/2026-10-25_11-00-00_0b5e7a10_c2-b.md",
            front("2026-10-25T11:00:00+03:00", "bbbbbbbb", ""),
        ),
        (
            "w/root/repo/main/compact/2026-10-25_12-00-00_0b5e7a10_c3-c.md",
            front("2026-10-25T12:00:00+03:00", "cccccccc", pointer),
        ),
    ]
}

#[test]
#[ignore = "measure's RUN is None until --copy is in"]
fn the_block_matches_perl() {
    let w = furnished("meas");
    let mut l = vec![
        all("plain", &[]),
        all("with a queue", &[]).queue("q-open"),
        after_checkpoint(),
        many_tasks("cut", &[]),
        many_tasks("cut, named", &[]).options(r#""rulings_pages":true"#),
        many_tasks("whole", &["--all"]).options(r#""rulings_pages":true"#),
        Scenario {
            name: "nothing there",
            calls: vec![call(&["--cwd", "$W/keep/plain"])],
            ..Scenario::default()
        },
        Scenario {
            name: "a folder that is not ASCII",
            calls: vec![call(&["--cwd", "$W/keep/caf\u{e9}"])],
            ..Scenario::default()
        },
        all("a small budget", &["--budget-ms", "1"]),
        all("a budget of 0", &["--budget-ms", "0"]),
        all("a long budget", &["--budget-ms", "1000000"]),
        all("a bad nonce", &["--nonce", "x"]),
    ];
    let mut s = all("no log folder", &[]);
    s.calls = vec![words(&[
        "measure",
        "--sid",
        SID,
        "--compact",
        "--cwd",
        "$W/keep/plain",
        "--log-dir",
        "$W/keep/repo/l",
        "--root",
        "$W/keep/repo/h",
    ])];
    l.push(s);
    let out = w.same(&l);
    assert!(
        out[2].contains("Evidence (automatic copies):"),
        "{}",
        out[2]
    );
    assert!(
        out[4].contains(" --compact --all` prints them)"),
        "{}",
        out[4]
    );
}

#[test]
#[ignore = "measure's RUN is None until --copy is in"]
fn the_line_and_the_facts_match_perl() {
    let w = furnished("meas-f");
    let mut l = vec![
        all("brief", &["--brief"]),
        all("facts", &["--facts"]),
        all("facts, no time", &["--facts", "--budget-ms", "1"]),
        all("facts and copy", &["--facts", "--copy", "x"]),
        all("brief and copy", &["--brief", "--copy", "x"]),
        Scenario {
            name: "nothing to say",
            calls: vec![
                call(&["--cwd", "$W/keep/plain", "--facts"]),
                call(&["--cwd", "$W/keep/plain", "--brief"]),
            ],
            ..Scenario::default()
        },
    ];
    for (name, nonce) in [("copies", "bbbbbbbb"), ("the pointer's own", "cccccccc")] {
        let mut s = all(name, &["--facts", "--nonce", nonce]);
        s.files.extend(copies());
        l.push(s);
    }
    let out = w.same(&l);
    assert!(
        out[1].contains("Active driver: /gsd-autonomous"),
        "{}",
        out[1]
    );
    assert!(out[6].contains("1 is only in Claude Code"), "{}", out[6]);
    assert!(
        out[7].contains("(read-only, 2 files from before"),
        "{}",
        out[7]
    );
}
