//! `measure --compact` against cmd/measure.pl, whole calls (tests/common/world.rs): the block, its cap and
//! `--all`, the one-line and facts forms, the usage errors, and the
//! approvals of a saved copy as they stand in the block (what is approved: tests/approvals.rs).
#![cfg(unix)]

mod common;

use common::world::{self, SID, Scenario, full, furnished, words};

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
    let pointer = format!(
        "summary_text: not saved\ntranscript_path: $W/{}/.claude/projects/x/t.jsonl\n",
        "home"
    );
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
            front("2026-10-25T12:00:00+03:00", "cccccccc", &pointer),
        ),
    ]
}

#[test]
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

/// A summary's approvals, checked against what the user typed.
#[test]
fn a_copys_approvals_match_perl() {
    let w = furnished("meas-c");
    let typed = |t: &str| {
        let row = r#"{"cwd":"$W/keep/repo","isSidechain":false,"message":{"role":"user","content":"TEXT"},"origin":{"kind":"human"},"promptSource":"typed","timestamp":"2026-10-26T10:03:00.000Z","type":"user","uuid":"a4"}"#;
        format!("{}{}\n", common::world::TRANSCRIPT, row.replace("TEXT", t))
    };
    let copy = |approvals: &str| {
        let text = format!(
            "---\nsession_id: {SID}\nactor: main\nnonce: aaaaaaaa\n---\n## Goal\nx\n\n## Approvals\n{approvals}\n\n## Next steps\n1. y\n"
        );
        text.into_bytes()
    };
    let yes = "yes, push feature/x to origin and merge it to main";
    let mut l = Vec::new();
    for (name, said, line) in [
        (
            "held by a quote",
            yes,
            "- push feature/x to origin: \"yes, push feature/x to origin and merge it to main\" (2026-10-26 13:03 +0300)",
        ),
        (
            "a quote nobody typed",
            "hello",
            "- push feature/x to origin: \"yes, push feature/x to origin\"",
        ),
        (
            "production",
            "deploy v2 to production",
            "- deploy v2 to production: \"deploy v2 to production\"",
        ),
        ("none", yes, "none"),
        (
            "not ASCII",
            "oui, d\u{e9}ploie",
            "- d\u{e9}ploiement: \"oui, d\u{e9}ploie\"",
        ),
    ] {
        let mut s = all(name, &["--copy", "$W/x/copy.md"]);
        s.files.retain(|(p, _)| *p != "x/t.jsonl");
        s.files.push(("x/t.jsonl", typed(said).into_bytes()));
        s.files.push(("x/copy.md", copy(line)));
        l.push(s);
    }
    l.push(all("no copy yet", &["--copy", "$W/x/none.md"]));
    let mut s = all("a pointer", &["--copy", "~/p.md"]);
    s.files
        .push(("home/p.md", b"---\nsummary_text: not saved\n---\n".to_vec()));
    l.push(s);
    let mut s = l[0]
        .clone()
        .options(r#""protected_branches":"main;release/*""#);
    s.name = "protected branches";
    l.push(s);
    // a successor's claim: only what was typed after it counts, and a minute whose second digit is of another
    // script is its first digit
    // (a blank written as an escape is one to Perl's reader of a claim)
    for (name, at) in [
        (
            "claimed before, an escaped blank",
            "2026-10-26T10:01:00\\u00a0Z",
        ),
        ("claimed before", "2026-10-26T10:01:00Z"),
        ("claimed after", "2026-10-26T10:9\u{661}:00Z"),
    ] {
        let mut s = all(name, &["--copy", "$W/x/copy.md"]);
        s.files.retain(|(p, _)| *p != "x/t.jsonl");
        let said = typed("push feature/x to origin now please");
        s.files.push(("x/t.jsonl", said.into_bytes()));
        let line = "- U-1: approval \"push feature/x to origin\" \u{2014} action git push origin feature/x \u{b7} targets branch feature/x @ 1a2b3c4 \u{b7} once \u{b7} not yet used";
        s.files.push(("x/copy.md", copy(line)));
        s.files.push((
            "w/root/.sessions/by-pid/4194000-1072915200.live-0b5e7a10.json",
            format!(
                "{{\"pid\":4194000,\"pid_lstart\":\"Thu Jan 1 00:00:00 2004\",\"session_id\":\"{SID}\",\"source\":\"startup\",\"ts\":\"2026-10-26T12:50:00.000+03:00\"}}"
            )
            .into_bytes(),
        ));
        s.files.push((
            "w/root/.sessions/successors/0b5e7a10-1111-4222-8333-444455556666.json",
            format!("{{\"session_id\":\"77777777-1111-4222-8333-444455556666\",\"ts\":\"{at}\"}}")
                .into_bytes(),
        ));
        l.push(s);
    }
    let out = w.same(&l);
    let n = out.len();
    for before in &out[n - 3..n - 1] {
        assert!(before.contains("Approvals (checked): U-1"), "{before}");
    }
    assert!(
        out[n - 1].contains("Approvals (checked): none"),
        "{}",
        out[n - 1]
    );
    assert!(out[0].contains("Approvals (checked"), "{}", out[0]);
    assert!(out[5].contains("not checked (copy pending)"), "{}", out[5]);
    assert!(
        out[6].contains("not checked (no summary text saved)"),
        "{}",
        out[6]
    );
}

/// An approval that names production is gated by the built-in class where the spec has none.
#[test]
fn a_copys_approvals_without_production_classes() {
    let w = furnished("meas-np");
    common::no_prod_classes(&w.dir.join("stage"));
    let said = "push feature/prod to origin now please";
    let row = r#"{"cwd":"$W/keep/repo","isSidechain":false,"message":{"role":"user","content":"TEXT"},"origin":{"kind":"human"},"promptSource":"typed","timestamp":"2026-10-26T10:03:00.000Z","type":"user","uuid":"a4"}"#;
    let mut s = all("production", &["--copy", "$W/x/copy.md"]);
    s.files.retain(|(p, _)| *p != "x/t.jsonl");
    let t = format!(
        "{}{}\n",
        common::world::TRANSCRIPT,
        row.replace("TEXT", said)
    );
    s.files.push(("x/t.jsonl", t.into_bytes()));
    let copy = format!(
        "---\nsession_id: {SID}\nactor: main\nnonce: aaaaaaaa\n---\n## Goal\nx\n\n## Approvals\n\
         - U-1: approval \"push feature/prod to origin\" \u{2014} action git push origin feature/prod \u{b7} targets branch feature/prod @ 1a2b3c4 \u{b7} once \u{b7} not yet used\n\n\
         ## Next steps\n1. y\n"
    );
    s.files.push(("x/copy.md", copy.into_bytes()));
    // from when on the session's own rows count
    s.files.push((
        "w/root/.sessions/by-pid/4194000-1072915200.live-0b5e7a10.json",
        format!(
            "{{\"pid\":4194000,\"pid_lstart\":\"Thu Jan 1 00:00:00 2004\",\"session_id\":\"{SID}\",\"source\":\"startup\",\"ts\":\"2026-10-26T12:50:00.000+03:00\"}}"
        )
        .into_bytes(),
    ));
    let out = w.same(&[s]);
    assert!(out[0].contains("Approvals (gate, re-ask)"), "{}", out[0]);
}

/// Sidecars and checkpoints of the wrong shape: the call ends where Perl's does.
#[test]
fn odd_saved_state_ends_as_in_perl() {
    const DIR: &str = "w/watch/0b5e7a10-1111-4222-8333-444455556666";
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let w = furnished("meas-o");
    let forms: [&[&str]; 3] = [&[], &["--brief"], &["--facts"]];
    let mut l = Vec::new();
    for v in world::ODD_LISTS {
        for key in ["tasks", "crons"] {
            // a list or object as a cron's id prints as Perl's memory address, whose length the log's
            // `bytes` counts: cmd_checkpoint has these
            if key == "crons" && ["[[", "[{"].iter().any(|t| v.starts_with(t)) {
                continue;
            }
            let mut s = all(leak(format!("{key}: {v}")), &[]).queue("q-open");
            let slot = format!(r#"{{"seq":9,"ts":"2026-10-26T14:00:00Z","{key}":{v}}}"#);
            s.files
                .push((leak(format!("{DIR}/bg/slot-3.json")), slot.into_bytes()));
            for f in &forms[1..] {
                let mut m = HERE.to_vec();
                m.extend(*f);
                s.calls.push(call(&m));
            }
            l.push(s);
        }
        for key in ["evidence_map", "evidence_rows"] {
            let mut s = all(leak(format!("{key}: {v}")), &[]).queue("q-open");
            let doc = format!(r#"{{"{key}":{v}}}"#);
            s.files.push((
                leak(format!("{DIR}/checkpoint/1a2b3c4d.json")),
                doc.into_bytes(),
            ));
            l.push(s);
        }
    }
    let out = w.same(&l);
    assert!(out[0].contains("exit Some(70)"), "{}", out[0]);
}
