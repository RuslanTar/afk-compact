//! `checkpoint` against cmd/checkpoint.pl, whole calls (tests/common/world.rs): the normal path with
//! something in every part, each queue answer, the refusals and usage errors, damaged state files.
#![cfg(unix)]

mod common;

use common::world::{self, SID, Scenario, World, full, furnished, words};

const DIR: &str = "w/watch/0b5e7a10-1111-4222-8333-444455556666";

/// `checkpoint --sid SID --nonce N --root w --log-dir w/watch --disposable-root w/disp` and more.
fn call(nonce: &str, more: &[&str]) -> Vec<Vec<u8>> {
    let mut a = vec!["checkpoint", "--sid", SID, "--nonce", nonce];
    a.extend(["--root", "$W/w/root", "--log-dir", "$W/w/watch"]);
    a.extend(["--disposable-root", "$W/w/disp"]);
    a.extend(more);
    words(&a)
}

fn all(name: &'static str, more: &[&str]) -> Scenario {
    let mut m = vec!["--cwd", "$W/keep/repo", "--transcript", "$W/x/t.jsonl"];
    m.extend(more);
    Scenario {
        name,
        files: full(),
        calls: vec![call("1a2b3c4d", &m)],
        ..Scenario::default()
    }
}

#[test]
fn normal_paths_match_perl() {
    let w = furnished("ckpt");
    let mut l = vec![
        all("plain", &[]),
        all("measured", &["--measured"]),
        all("measured with a queue", &["--measured"]).queue("q-open"),
        all("settings", &["--measured"]).options(
            r#""driver_skills":"my-loop","unattended_prod_reads":"allow","secret_extra_rules":"HARD:result","auto_evidence":true"#,
        ),
        all("no sweep", &["--measured"]).options(r#""auto_evidence":false"#),
        Scenario {
            name: "nothing there",
            calls: vec![call("1a2b3c4d", &["--cwd", "$W/keep/plain", "--measured"])],
            ..Scenario::default()
        },
        Scenario {
            name: "a folder and a branch that are not ASCII",
            files: full(),
            calls: vec![call("1a2b3c4d", &["--cwd", "$W/keep/caf\u{e9}", "--measured"])],
            ..Scenario::default()
        },
        Scenario {
            name: "no such folder",
            calls: vec![call("1a2b3c4d", &["--cwd", "$W/none", "--measured"])],
            ..Scenario::default()
        },
    ];
    // the same nonce again, then another: the claim, the file that is there, the caches
    let mut again = all("again", &["--measured"]).queue("q-open");
    let c = again.calls[0].clone();
    let mut other = c.clone();
    other[4] = b"99999999".to_vec();
    again.calls.extend([c, other]);
    l.push(again);
    let out = w.same(&l);
    for part in [
        "Active driver: /gsd-autonomous --ws workstream-a --to 4",
        "Queued: 4 open in caf\u{e9} (i/1, i2, 7)",
        "Evidence (automatic copies):",
        "(exists)",
        "(missing)",
        "(+4 more)",
        "stamps.log",
    ] {
        assert!(out[2].contains(part), "{part}: {}", out[2]);
    }
    assert!(
        !out.concat()
            .contains(&["IOSFODNN7", "EXAMPLQ here\\n\""].concat())
    );
}

#[test]
fn queue_answers_match_perl() {
    let w = furnished("ckpt-q");
    let mut l = Vec::new();
    for q in [
        "q-many",
        "q-none",
        "q-auto",
        "q-nolane",
        "q-preview",
        "q-text",
        "q-untagged",
        "q-schema",
        "q-exit",
        "q-plain",
        "none",
        "",
    ] {
        let mut s = all("queue", &["--measured"]).queue(q);
        s.name = Box::leak(q.to_string().into_boxed_str());
        s.calls.push(s.calls[0].clone());
        l.push(s);
    }
    let mut damaged = all("damaged caps", &[]).queue("q-open");
    damaged
        .files
        .push(("w/watch/queue-caps.json", b"{x".to_vec()));
    l.push(damaged);
    let out = w.same(&l);
    for (i, part) in [
        (0, "Queued: 10 open in auto:x (1, 2, 3, 4, 5, 6, 7, 8, …)"),
        (3, "\"why\":\"no-lane\""),
        (4, "\"why\":\"preview\""),
        (5, "queue_contract"),
        (9, "not-executable"),
    ] {
        assert!(out[i].contains(part), "{part}: {}", out[i]);
    }
}

#[test]
fn budgets_refusals_and_usage_errors_match_perl() {
    let w = furnished("ckpt-u");
    let one = |name: &'static str, a: &[&str]| Scenario {
        name,
        calls: vec![words(a)],
        ..Scenario::default()
    };
    let mut l = vec![
        all("no time", &["--measured", "--budget-ms", "0"]).queue("q-open"),
        all(
            "a large budget",
            &["--budget-ms", "99999999999999999999999"],
        ),
        all("a bad budget", &["--budget-ms", "1x"]),
        all("an empty budget", &["--budget-ms", " "]),
        one("no arguments", &["checkpoint"]),
        one(
            "no nonce",
            &["checkpoint", "--sid", SID, "--root", "$W/w/root"],
        ),
        one(
            "a bad nonce",
            &[
                "checkpoint",
                "--sid",
                SID,
                "--nonce",
                "1A2B3C4D",
                "--root",
                "$W/w/root",
            ],
        ),
        one(
            "a bad sid",
            &["checkpoint", "--sid", "../x", "--nonce", "1a2b3c4d"],
        ),
        one(
            "an unknown flag",
            &["checkpoint", "--sid", SID, "--what", "x"],
        ),
        one(
            "every root in a repository",
            &[
                "checkpoint",
                "--sid",
                SID,
                "--nonce",
                "1a2b3c4d",
                "--measured",
                "--cwd",
                "$W/keep/plain",
                "--root",
                "$W/keep/repo/h",
                "--log-dir",
                "$W/keep/repo/l",
                "--disposable-root",
                "$W/keep/repo/d",
            ],
        ),
        one(
            "the default folders",
            &[
                "checkpoint",
                "--sid",
                SID,
                "--nonce",
                "1a2b3c4d",
                "--measured",
            ],
        ),
    ];
    let mut timed = all("a scan that stops", &["--measured"]);
    timed.env.push(("STORE_TEST_GSD_SCAN_ROWS", "1"));
    l.push(timed);
    let mut damaged = all("damaged state files", &["--measured"]);
    damaged.files.push((
        "w/watch/0b5e7a10-1111-4222-8333-444455556666/gsd-scan.json",
        b"{\"v\":18,".to_vec(),
    ));
    damaged.files.push((
        "w/watch/0b5e7a10-1111-4222-8333-444455556666/bg/slot-9.json",
        b"[1]".to_vec(),
    ));
    damaged.files.push((
        "w/watch/0b5e7a10-1111-4222-8333-444455556666/bg/slot-10.json",
        b"{\"seq\":9,\"ts\":\"x\",\"tasks\":[{\"id\":null},{\"output_path\":\"\"}]}".to_vec(),
    ));
    l.push(damaged);
    w.same(&l);
}

/// A checkpoint over 6 KB drops its lists' last entries.
#[test]
fn a_large_checkpoint_shrinks_as_perls() {
    let w = furnished("ckpt-l");
    let task = |i: usize| {
        let long = "x".repeat(60 + i);
        format!(
            r#"{{"id":"t{i}\u00e9{long}","type":"shell","status":"running","output_path":"/no/{long}"}}"#
        )
    };
    let l: Vec<Scenario> = [12, 40, 90]
        .map(|n| {
            let mut s = all("large", &["--measured"]);
            let tasks: Vec<String> = (0..n).map(task).collect();
            let slot = format!(
                r#"{{"seq":5,"ts":"2026-10-26T14:00:00Z","tasks":[{}]}}"#,
                tasks.join(",")
            );
            s.files.push((
                "w/watch/0b5e7a10-1111-4222-8333-444455556666/bg/slot-3.json",
                slot.into_bytes(),
            ));
            s
        })
        .into();
    w.same(&l);
}

/// The plugin line: another version's sessions since, and a copy that was replaced.
#[test]
fn the_plugin_line_matches_perl() {
    let w = furnished("ckpt-v");
    let load =
        r#"{"v":1,"plugin_version":"9.9.9","host":"h","machine":"MACHINE","session_id":"s"}"#;
    // this copy's scope and this machine, as plugver.pm names them
    let tag = world::sha(&format!("dir\n{}/stage", w.dir.display()), 8);
    let machine = world::sha("machine\n0123456789abcdef", 16);
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    let manifest = w.dir.join("stage/.claude-plugin/plugin.json");
    let f = std::fs::File::options().write(true).open(manifest).unwrap();
    f.set_modified(old).unwrap();
    let record = |at: u64, version: &str, tag: &str| -> &'static str {
        let name = format!("w/root/.sessions/loads/{at}_77-1792800000_{version}_{tag}.json");
        Box::leak(name.into_boxed_str())
    };
    let mut l = Vec::new();
    for (name, machine, tag) in [
        ("this machine", machine.as_str(), tag.as_str()),
        ("another machine", "0000000000000000", &tag),
        ("another copy", &machine, "0a0b0c0d"),
    ] {
        let mut s = all("skew", &["--measured"]);
        s.name = name;
        let rec = load.replace("MACHINE", machine).into_bytes();
        for at in [1_793_000_000, 1_792_990_000] {
            s.files.push((record(at, "9.9.9", tag), rec.clone()));
        }
        s.files
            .push((record(1_792_980_000, "0.0.1", tag), rec.clone()));
        l.push(s);
    }
    w.put("stage/.orphaned_at", b"1792900000000\n");
    l.push(all("replaced", &["--measured"]));
    let out = w.same(&l);
    assert!(
        out[0].contains(" run 9.9.9: /reload-plugins (tell the user)"),
        "{}",
        out[0]
    );
    assert!(!out[1].contains("9.9.9: /reload") && !out[2].contains("9.9.9: /reload"));
    assert!(out[3].contains("replaced by an install at 2026-"));
}

#[test]
fn a_difference_is_found() {
    let w = World::new("ckpt-d");
    let s = |n: &str| Scenario {
        name: "self",
        calls: vec![call(n, &["--cwd", "$W"])],
        ..Scenario::default()
    };
    let l = [s("1a2b3c4d"), s("1a2b3c4e")];
    let out = w.same(&l);
    assert_ne!(out[0], out[1]);
    assert!(out[0].contains(&format!("{DIR}/checkpoint/1a2b3c4d.json")));
    let one = |t: &str| {
        (
            t.to_string(),
            vec![(fresh_name(), 0o600, t.as_bytes().to_vec())],
        )
    };
    assert!(world::differs(&one("a"), &one("b")).is_some());
    assert!(world::differs(&one("a"), &one("a")).is_none());
}

fn fresh_name() -> std::path::PathBuf {
    "f".into()
}

/// An inventory of the wrong shape ends the call before the queue program, the sweep or a write.
#[test]
fn odd_inventories_end_as_in_perl() {
    let w = furnished("ckpt-o");
    let mut l = Vec::new();
    for key in ["tasks", "crons"] {
        for v in world::ODD_LISTS {
            let mut s = all("odd", &["--measured"]).queue("q-open");
            s.name = Box::leak(format!("{key}: {v}").into_boxed_str());
            let slot = format!(r#"{{"seq":9,"ts":"2026-10-26T14:00:00Z","{key}":{v}}}"#);
            let at = "w/watch/0b5e7a10-1111-4222-8333-444455556666/bg/slot-3.json";
            s.files.push((at, slot.into_bytes()));
            l.push(s);
        }
    }
    let out = w.same(&l);
    let ran = |o: &String| o.contains("queue-state.json") || o.contains("/swept/");
    assert!(
        out[0].contains("exit Some(70)") && !ran(&out[0]),
        "{}",
        out[0]
    );
    assert!(
        out[13].contains("exit Some(0)") && ran(&out[13]),
        "{}",
        out[13]
    );
}
