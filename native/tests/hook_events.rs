//! The hook's events other than a compaction's, against their Perl twins (plugin/helper/cmd/hook.pl):
//! whole `hook <Event>` calls through both helpers over the same files (common/twin.rs): exit code,
//! stdout, stderr and every file left.
#![cfg(unix)]

mod common;

use common::twin::{Case, SID, Step, Who, World, text};
use std::path::Path;

/// A hook call with these payload fields after the session id.
fn hook(words: &[&str], fields: &str) -> Step {
    let more = if fields.is_empty() { "" } else { "," };
    raw(words, format!("{{\"session_id\":\"{SID}\"{more}{fields}}}"))
}

fn raw(words: &[&str], stdin: impl Into<Vec<u8>>) -> Step {
    let mut args = vec!["hook".to_string()];
    args.extend(words.iter().map(|w| w.to_string()));
    Step {
        args,
        stdin: stdin.into(),
        ..Step::default()
    }
}

fn env(mut s: Step, k: &'static str, v: &str) -> Step {
    s.env.push((k, v.into()));
    s
}

const WATCH: &str = "home/.local/state/afk-compact/handoffs/.watch";

fn at(p: &str) -> String {
    format!("{WATCH}/{SID}{p}")
}

const CLASSIC: &str = ".classic.jsonl";

/// Rows whose time is this many seconds after 14:00 on the test's day.
fn row(ev: &str, s: u32, more: &str) -> String {
    let (m, s) = (s / 60, s % 60);
    format!("{{\"v\":1,\"ts\":\"2026-10-21T14:{m:02}:{s:02}.000+03:00\",\"ev\":\"{ev}\"{more}}}\n")
}

const EVENTS: [&str; 9] = [
    "PreCompact",
    "PostCompact",
    "SessionStart",
    "SessionEnd",
    "Stop",
    "SubagentStop",
    "StopFailure",
    "PermissionDenied",
    "UserPromptSubmit",
];

/// The events whose frame is native.
fn ported(event: &str) -> bool {
    matches!(
        event,
        "PreCompact"
            | "PostCompact"
            | "SessionStart"
            | "SessionEnd"
            | "Stop"
            | "SubagentStop"
            | "StopFailure"
            | "PermissionDenied"
            | "UserPromptSubmit"
    )
}

#[test]
fn payloads_that_are_none() {
    let w = World::new("hookbad");
    let mut all = Vec::new();
    for ev in EVENTS.into_iter().filter(|e| ported(e)) {
        for (i, body) in [
            "",
            " \n",
            "{",
            "[]",
            "null",
            "\"x\"",
            "{}",
            "{\"session_id\":null}",
            "{\"session_id\":\"\"}",
            "{\"session_id\":\"-x\"}",
            "{\"session_id\":[\"a\"]}",
            "{\"session_id\":\"a/b\"}",
            "{\"session_id\":\"caf\u{e9}\"}",
        ]
        .into_iter()
        .enumerate()
        {
            all.push(Case::new(&format!("{ev} {i}")).step(raw(&[ev], body)));
        }
    }
    for words in [&["NoSuchEvent"][..], &[], &["stop"], &["--page"]] {
        all.push(Case::new(&format!("{words:?}")).step(hook(words, "")));
    }
    let ran = w.same(&all);
    let rows = ran
        .iter()
        .filter(|r| text(&r[0].1, CLASSIC).contains("\"payload\""));
    assert_eq!(rows.count(), 117);
}

/// A call that is Perl's is the Perl call: the payload, which is read after that, reaches it.
#[test]
fn calls_handed_to_perl() {
    let w = World::new("hookhand");
    let on = |s: Step| env(s, "CLAUDE_PLUGIN_OPTION_RULINGS_PAGES", "true");
    let deny = denied("\"tool_name\":\"X\",\"reason\":\"a CAF b\"");
    let deny = env(
        deny,
        "CLAUDE_PLUGIN_OPTION_DENY_CLASS_PATTERNS",
        "routing=caf",
    );
    let page = hook(&["SessionStart", "--page", "1"], "\"source\":\"resume\"");
    let steps = [
        ("stop", on(hook(&["Stop"], "\"cwd\":\"/\""))),
        ("prompt", on(hook(&["UserPromptSubmit"], ""))),
        ("page", on(page)),
        ("patterns", deny),
    ];
    let case = |s: &Step| {
        let ok = env(s.clone(), "STORE_HELPER", "");
        Case::new("handed").step(ok)
    };
    let all: Vec<Case> = steps.iter().map(|(_, s)| case(s)).collect();
    let ran = w.same(&all);
    assert!(text(&ran[0][0].1, CLASSIC).contains("\"ev\":\"stop_timing\""));
    assert!(text(&ran[3][0].1, CLASSIC).contains("\"guard_class\":\"routing\""));
    // where Perl cannot be started (the harness refuses it): nothing at all, exit 0
    for (name, s) in &steps {
        let c = Case::new(name).step(s.clone());
        let (answer, left) = w.run(Who::Native, &c).remove(0);
        assert_eq!(answer, (0, Vec::new(), Vec::new()), "{name}");
        assert_eq!(left.len(), 0, "{name}: {left:?}");
    }
}

/// A hook through the launcher, its native helper beside its Perl one, where no parent is Claude Code
/// (Claude Code run by node, an emulated Linux): the session's process is the launcher's parent, on every
/// route, and never the launcher's shell, which ends with the hook. A STORE_LAUNCHER_PARENT from outside
/// changes nothing.
#[test]
fn a_walk_that_finds_nothing_starts_at_the_launchers_parent() {
    let mut w = World::new("hookwalk").launched();
    w.drawn = true;
    let me = std::process::id();
    std::fs::write(w.dir.join("procs"), format!("{me} 1 node\n")).unwrap();
    let who = w.at("answered");
    let start = hook(&["SessionStart"], "\"source\":\"startup\",\"cwd\":\"/\"");
    let compact = hook(&["PreCompact"], "\"trigger\":\"manual\",\"cwd\":\"/\"");
    let stop = hook(&["Stop"], "\"cwd\":\"/\"");
    let end = hook(&["SessionEnd"], "\"reason\":\"other\",\"cwd\":\"/\"");
    let shells = ["/bin/sh", "/bin/dash", "/bin/bash"];
    for sh in shells.into_iter().filter(|s| Path::new(s).exists()) {
        for (pages, outside) in [("false", ""), ("true", ""), ("false", "4242:4343")] {
            let name = format!("{sh}, rulings_pages {pages}, given {outside:?}");
            let through = |s: &Step| {
                let mut s = s.clone();
                s.launcher = Some(sh);
                for (k, v) in [
                    ("STORE_TEST_CLAUDE_PID", "none"),
                    ("STORE_TEST_PROC", &w.at("procs")),
                    ("CLAUDE_PLUGIN_OPTION_RULINGS_PAGES", pages),
                ] {
                    s = env(s, k, v);
                }
                if !outside.is_empty() {
                    s = env(s, "STORE_LAUNCHER_PARENT", outside);
                }
                s
            };
            let mut c = Case::new(&name);
            for s in [&start, &compact, &stop, &end] {
                c = c.step(through(s));
            }
            let ran = w.same(&[c]).remove(0);
            let left = &ran[3].1;
            let alive = text(left, "/classic-alive.json");
            assert!(alive.contains(&format!("\"pid\":{me},")), "{name}: {alive}");
            let by_pid = |mark: &str| {
                let start = format!("/by-pid/{me}");
                let of = |p: &str| p.contains(&start) && p.contains(mark);
                left.iter().any(|(p, _, _)| of(p.to_str().unwrap()))
            };
            assert!(by_pid(".live-") && by_pid(".ended-"), "{name}: {left:?}");
            for l in text(left, CLASSIC).lines() {
                assert!(l.contains(&format!("\"pid\":{me},")), "{name}: {l}");
            }
            // the native helper took the call, and handed over Stop alone of these with the pages on
            let one = env(through(&stop), "STORE_TEST_ANSWER_OUT", &who);
            w.run(Who::Native, &Case::new(&name).step(one));
            let said = std::fs::read_to_string(&who).unwrap();
            std::fs::remove_file(&who).unwrap();
            let handed = if pages == "true" {
                "to perl: rulings_pages\n"
            } else {
                ""
            };
            assert_eq!(said, format!("native\n{handed}"), "{name}");
        }
    }
}

/// A call that is Perl's by the settings or the spec asks git nothing before it is handed over: Perl's
/// budgets would not know of that time.
#[test]
fn a_call_handed_over_has_asked_git_nothing() {
    let w = World::new("hookgit");
    let trace = w.at("trace");
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .arg(w.at("repo"))
        .status();
    assert!(git.unwrap().success());
    let asked = |who: Who, s: &Step| {
        let s = env(s.clone(), "STORE_HELPER", "");
        let s = env(s, "STORE_TEST_TRACE", &trace);
        let s = env(s, "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", &w.at("repo/h"));
        w.run(who, &Case::new("git").step(s));
        let steps = std::fs::read_to_string(&trace).unwrap_or_default();
        let _ = std::fs::remove_file(&trace);
        steps.lines().filter(|l| *l == "git").count()
    };
    let stop = hook(&["Stop"], "\"cwd\":\"/\"");
    let deny = denied("\"tool_name\":\"X\",\"reason\":\"a CAF b\"");
    for (k, v, s) in [
        ("CLAUDE_PLUGIN_OPTION_RULINGS_PAGES", "true", stop),
        (
            "CLAUDE_PLUGIN_OPTION_DENY_CLASS_PATTERNS",
            "routing=caf",
            deny,
        ),
    ] {
        let s = env(s, k, v);
        let perl = asked(Who::Perl, &s);
        assert!(perl > 0, "{k}");
        assert_eq!(asked(Who::Native, &s), perl, "{k}");
    }
}

/// A pattern of the spec that only Perl takes and only the watcher matches: the events it has a part in go
/// to Perl before anything is written, Stop too, but for a watcher that is off.
#[test]
fn a_spec_only_perl_can_match() {
    let w = World::new("hookspec");
    let f = w.stage().join("assets/handoff-spec.json");
    let spec = std::fs::read_to_string(&f).unwrap();
    let key = "\"outward_classes\": [";
    assert_eq!(spec.matches(key).count(), 1);
    let odd = format!("{key}{{\"id\":\"odd\",\"re\":\"(a)(?(1)b|c)\"}},");
    std::fs::write(&f, spec.replace(key, &odd)).unwrap();
    for ev in ["Stop", "PreCompact", "PostCompact"] {
        let s = hook(&[ev], "\"cwd\":\"/\"");
        // Perl cannot be started here
        let (answer, left) = w.run(Who::Native, &Case::new(ev).step(s.clone())).remove(0);
        assert_eq!(answer, (0, Vec::new(), Vec::new()), "{ev}");
        assert_eq!(left.len(), 0, "{ev}: {left:?}");
    }
    let s = hook(&["Stop"], "\"cwd\":\"/\"");
    let handed = Case::new("handed").step(env(s.clone(), "STORE_HELPER", ""));
    let off = Case::new("off").step(env(s, "CLAUDE_PLUGIN_OPTION_WATCHER", "off"));
    let ran = w.same(&[handed, off]);
    assert!(text(&ran[0][0].1, CLASSIC).contains("\"ev\":\"stop_timing\""));
}

#[test]
fn stop_failure() {
    let w = World::new("hookfail");
    let mut all = Vec::new();
    for error in [
        "\"rate_limit\"",
        "\"Rate\"",
        "\"\"",
        "null",
        "[\"a\"]",
        "true",
        "\"ab\\n\"",
        "\"abcdefghijabcdefghijabcdefghijabcdefghij\"",
        "\"abcdefghijabcdefghijabcdefghijabcdefghijk\"",
    ] {
        let f = format!("\"error\":{error}");
        all.push(Case::new(error).step(hook(&["StopFailure"], &f)));
    }
    let one = hook(&["StopFailure"], "\"error\":\"x_y\",\"agent_id\":\"a1\"");
    all.push(Case::new("agent").step(one.clone()).step(one.clone()));
    for v in ["off", " OFF ", "shadow", "nonsense"] {
        let s = env(one.clone(), "CLAUDE_PLUGIN_OPTION_WATCHER", v);
        all.push(Case::new(&format!("watcher {v}")).step(s));
    }
    // no folder for the rows (a git work tree would need git, whose time is the hook's)
    let s = env(
        one.clone(),
        "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT",
        &w.at("x/.planning/r"),
    );
    all.push(Case::new("in planning").dir("x/.planning").step(s));
    let s = env(one, "CLAUDE_PLUGIN_OPTION_LOG_DIR", "relative/dir");
    all.push(Case::new("relative").step(s));
    let ran = w.same(&all);
    assert!(text(&ran[0][0].1, CLASSIC).contains("\"error_class\":\"rate_limit\""));
}

fn denied(fields: &str) -> Step {
    hook(&["PermissionDenied"], fields)
}

#[test]
fn denied_calls_classes() {
    let w = World::new("hookdeny");
    let reasons = [
        "",
        "The auto mode classifier is unavailable",
        "classifier timed out",
        "Error in the classifier",
        "blocked by policy",
        "The user denied it",
        "rejected by the user",
        "declined by user",
        "matches a rule",
        "permissions.deny",
        "permission.deny in Settings",
        "users denied",
        "\\bUSER\\n rejected",
        "outside the working dir",
        "do not poll; sleep 5",
        "wait loop",
        "API-KEY",
        "a .env file",
        "x.environment",
        "delegate to another MODEL",
        "read only",
        "read-only",
        "pol\u{131}cy",
        "\u{17f}leep",
        "to\u{212a}en caf\u{e9}",
        "nothing of it",
    ];
    let mut all = Vec::new();
    for r in reasons {
        let r = r.replace('\n', "\\n");
        for input in [
            "",
            ",\"tool_input\":{\"b\":\"path\",\"a\":[1,true,\"\u{e9}\"]}",
        ] {
            let f = format!("\"tool_name\":\"Bash\",\"reason\":\"{r}\"{input}");
            all.push(Case::new(&f).step(denied(&f)));
        }
    }
    for f in [
        "\"tool_name\":\"a b\"",
        "\"tool_name\":\"mcp__x.y:z-1\"",
        "\"tool_name\":12,\"tool_input\":7",
        "\"tool_name\":null,\"tool_input\":\"password\",\"reason\":3",
        "\"tool_name\":\"X\\n\",\"tool_input\":true,\"reason\":[\"user denied\"]",
        "\"tool_name\":\"X\",\"tool_input\":[],\"reason\":true,\"agent_id\":\"a\"",
    ] {
        all.push(Case::new(f).step(denied(f)));
    }
    let off = env(denied(""), "CLAUDE_PLUGIN_OPTION_WATCHER", "off");
    all.push(Case::new("off").step(off));
    let ran = w.same(&all);
    let class = |c: &str| {
        let c = format!("\"{c}\"");
        ran.iter()
            .filter(|r| text(&r[0].1, CLASSIC).contains(&c))
            .count()
    };
    for c in [
        "classifier-unavailable",
        "classifier-policy",
        "user",
        "rule",
        "secret",
        "scope",
    ] {
        assert!(class(c) > 0, "{c}");
    }
}

fn call(s: u32, side: bool) -> String {
    format!(
        "{{\"type\":\"assistant\",\"isSidechain\":{side},\"timestamp\":\"2026-10-21T11:{:02}:{:02}.000Z\",\
         \"message\":{{\"content\":[{{\"type\":\"text\"}},{{\"type\":\"tool_use\",\"id\":\"t\"}}]}}}}\n",
        s / 60,
        s % 60
    )
}

fn boundary(s: u32, side: bool) -> String {
    format!(
        "{{\"type\":\"system\",\"subtype\":\"compact_boundary\",\"isSidechain\":{side},\
         \"timestamp\":\"2026-10-21T11:{:02}:{:02}.000Z\",\"compactMetadata\":{{}}}}\n",
        s / 60,
        s % 60
    )
}

fn pending(s: u32, more: &str) -> String {
    format!(
        "{{\"ts\":\"2026-10-21T14:{:02}:{:02}.000+03:00\"{more}}}\n",
        s / 60,
        s % 60
    )
}

#[test]
fn denied_calls_turns() {
    let w = World::new("hookturn");
    let t = w.at("x/t.jsonl");
    let ask = || {
        denied(&format!(
            "\"tool_name\":\"Bash\",\"transcript_path\":\"{t}\""
        ))
    };
    let base = |name: &str| {
        Case::new(name)
            .file(&at("/last-stop"), "2026-10-21T14:01:00.000+03:00\n")
            .file("x/t.jsonl", call(130, false))
    };
    let calls = |n: usize| call(200, false).repeat(n);
    let stream = |c: Case, end: &str, rows: &str| c.file(&at(end), rows);
    let roll = |s, actor: &str| row("compaction", s, &format!(",\"actor\":\"{actor}\""));
    let mut all = vec![
        base("nothing").step(ask()),
        Case::new("no files").step(ask()),
        stream(base("heal"), CLASSIC, &row("heal", 100, "")).step(ask()),
        stream(base("old heal"), CLASSIC, &row("heal", 50, "")).step(ask()),
        stream(base("receipt"), CLASSIC, &row("resume_receipt", 100, "")).step(ask()),
        stream(base("nudge"), ".jsonl", &row("nudge", 100, "")).step(ask()),
        stream(
            base("rollup"),
            "/compactions.jsonl",
            &(roll(90, "main") + &roll(110, "a1")),
        )
        .step(ask()),
        stream(
            base("rollup of an agent"),
            "/compactions.jsonl",
            &roll(100, "a1"),
        )
        .step(ask()),
        // a stream longer than its end that is read
        stream(
            base("long"),
            CLASSIC,
            &(row("resume_receipt", 100, "") + &row("x", 101, ",\"p\":\"x\"").repeat(6000)),
        )
        .step(ask()),
    ];
    for n in [9, 10, 11, 12] {
        let c = stream(
            base(&format!("{n} calls")),
            CLASSIC,
            &row("resume_receipt", 150, ""),
        );
        let side = call(200, true).repeat(5);
        all.push(
            c.file("x/t.jsonl", calls(n) + &side + "{\"tool_use\"")
                .step(ask()),
        );
    }
    let pend = |name: &str, rec: String, line: String| {
        base(name)
            .file(&at("/pending/abc123.post.json"), rec)
            .file("x/t.jsonl", line)
    };
    let ids = ",\"id6\":\"abc123\",\"nonce\":\"abc12345\"";
    let copy = |more: &str| row("copy", 105, more);
    all.extend([
        pend("pending", pending(100, ids), boundary(102, false)).step(ask()),
        pend("pending early", pending(100, ids), boundary(97, false)).step(ask()),
        pend("pending late", pending(100, ids), boundary(701, false)).step(ask()),
        pend("pending side", pending(100, ids), boundary(102, true)).step(ask()),
        pend("pending old", pending(30, ids), boundary(31, false)).step(ask()),
        pend("pending broken", "{".into(), boundary(102, false)).step(ask()),
        stream(
            pend("pending copied", pending(100, ids), boundary(102, false)),
            CLASSIC,
            &copy(",\"id6\":\"abc123\",\"result\":\"saved\""),
        )
        .step(ask()),
        stream(
            pend(
                "pending copied by nonce",
                pending(100, ids),
                boundary(102, false),
            ),
            CLASSIC,
            &copy(",\"nonce\":\"abc12345\""),
        )
        .step(ask()),
        stream(
            pend("pending failed", pending(100, ids), boundary(102, false)),
            CLASSIC,
            &copy(",\"id6\":\"abc123\",\"result\":\"failed-write\""),
        )
        .step(ask()),
        base("content names")
            .file(&at("/pending/habc12-3.post.json"), pending(100, ""))
            .file(&at("/pending/habc12-.post.json"), pending(120, ""))
            .file(&at("/pending/xabc12.post.json"), pending(120, ""))
            .file("x/t.jsonl", boundary(102, false))
            .step(ask()),
        base("no transcript").step(denied("\"tool_name\":\"Bash\"")),
        stream(
            base("no transcript, a receipt"),
            CLASSIC,
            &row("resume_receipt", 100, ""),
        )
        .step(denied(
            "\"tool_name\":\"Bash\",\"transcript_path\":\"/no/file\"",
        )),
        stream(base("an agent's"), CLASSIC, &row("resume_receipt", 100, "")).step(denied(
            &format!("\"agent_id\":\"a1\",\"transcript_path\":\"{t}\""),
        )),
    ]);
    let ran = w.same(&all);
    let kinds = |k: &str| {
        let k = format!("\"turn_kind\":\"{k}\"");
        ran.iter()
            .filter(|r| text(&r[0].1, CLASSIC).contains(&k))
            .count()
    };
    assert!(kinds("post-compaction") >= 4);
    assert!(kinds("resume") >= 5);
    assert!(kinds("nudge") == 1);
    let session = ran
        .iter()
        .filter(|r| text(&r[0].1, CLASSIC).contains("\"caused_by\":\"session\""));
    assert!(session.count() > 5);
}

#[test]
fn page_commands_with_the_setting_off() {
    let w = World::new("hookpages");
    let ended = |sid: &str| {
        let f = "home/.local/state/afk-compact/handoffs/.sessions/by-pid";
        let key = format!("{}-1792497912", std::process::id());
        let body = format!(
            "{{\"session_id\":\"{sid}\",\"reason\":\"clear\",\"ts\":\"2026-10-21T14:00:00+03:00\"}}"
        );
        (format!("{f}/{key}.ended-{}.json", &sid[..8]), body)
    };
    let mut all = vec![];
    for src in ["startup", "resume", "clear", "compact", "fork", "x"] {
        for sid in ["11111111-2222", SID] {
            let (f, body) = ended(sid);
            let s = hook(
                &["SessionStart", "--page", "1"],
                &format!("\"source\":\"{src}\""),
            );
            all.push(
                Case::new(&format!("page {src} {sid}"))
                    .file(&f, &body)
                    .step(s.clone())
                    .step(s),
            );
        }
    }
    let (f, body) = ended("11111111-2222");
    let clear = |more: &str| {
        hook(
            &["SessionStart", "--page", "3"],
            &format!("\"source\":\"clear\"{more}"),
        )
    };
    all.push(
        Case::new("agent")
            .file(&f, &body)
            .step(clear(",\"agent_id\":\"a1\"")),
    );
    all.push(
        Case::new("blank agent")
            .file(&f, &body)
            .step(clear(",\"agent_id\":\" \"")),
    );
    all.push(Case::new("no record").step(clear("")));
    all.push(
        Case::new("prompt")
            .file(&at("/rulings/pending.json"), "{}")
            .step(hook(&["UserPromptSubmit"], "\"prompt\":\"hi\"")),
    );
    let ran = w.same(&all);
    let wrote = ran
        .iter()
        .filter(|r| !text(&r[0].1, ".lineage.json").is_empty());
    assert_eq!(wrote.count(), 2);
}

/// The Claude Code version of a row, from the payload's transcript (the third source).
#[test]
fn version_from_the_transcript() {
    let w = World::new("hookver");
    let t = w.at("x/t \u{e9}.jsonl");
    let v = |v: &str| format!("{{\"type\":\"user\",\"version\":{v}}}\n");
    let far = "{\"type\":\"x\"}\n".repeat(6000);
    let ask = |path: &str| {
        let f = format!("\"error\":\"x\",\"transcript_path\":{path}");
        hook(&["StopFailure"], &f)
    };
    let here = ask(&format!("\"{t}\""));
    let bodies = [
        ("one", v("\"2.1.300\"")),
        ("newest", v("\"2.1.300\"") + &v("\"2.1.301-beta.1\"")),
        (
            "odd ones last",
            v("\"2.1.300\"") + &v("\"2.1\"") + &v("null") + &v("7") + "{\"version\"",
        ),
        ("a final newline", v("\"2.1.300\\n\"")),
        ("too far back", v("\"2.1.300\"") + &far),
        ("none", far.clone()),
        ("empty", String::new()),
    ];
    let mirror = format!("{WATCH}/version.json");
    let mut all = Vec::new();
    for (name, body) in &bodies {
        let c = Case::new(name).file("x/t \u{e9}.jsonl", body);
        all.push(c.clone().step(here.clone()));
        let c = c.file(&mirror, "{\"lastVersion\":\"2.0.9\"}");
        let exec = env(here.clone(), "CLAUDE_CODE_EXECPATH", "/a/versions/2.2.0");
        all.push(c.step(here.clone()).step(exec));
    }
    for path in ["\"\"", "null", "[\"a\"]", "\"/no/file\"", "\"/\""] {
        all.push(Case::new(path).step(ask(path)));
    }
    let ran = w.same(&all);
    let has = |i: usize, v: &str| {
        text(&ran[i][0].1, CLASSIC).contains(&format!("\"cc_version\":\"{v}\""))
    };
    assert!(
        has(0, "2.1.300") && has(1, "2.1.300") && has(2, "2.1.301-beta.1") && has(4, "2.1.300")
    );
    assert!(has(9, "2.0.9") && !has(8, "2.1.300"));
}

#[test]
fn subagent_stop() {
    let w = World::new("hooksub");
    let ask = |f: &str| hook(&["SubagentStop"], f);
    let tasks = [
        "",
        "\"background_tasks\":[]",
        "\"background_tasks\":{\"id\":\"b1\"},\"session_crons\":\"x\"",
        "\"background_tasks\":[{\"id\":\"b1\"}]",
        "\"background_tasks\":[{\"id\":\"b2\",\"type\":\"shell\",\"status\":\"running\",\"command\":\"sleep 5 # caf\u{e9}\"},\
          {\"id\":\"b1\",\"type\":\"a/b\",\"status\":\"\",\"command\":\"\"},{\"id\":\"b2\",\"type\":\"twice\"},\
          {\"id\":\"a b\"},{\"id\":7,\"command\":12},{\"id\":null},7,{\"id\":\"n\\n\",\"type\":\"t\\n\"}]",
        "\"session_crons\":[{\"id\":\"c2\"},{\"id\":\"c1\"},{\"id\":\"c2\"},{\"id\":true},{\"id\":[1]},3]",
        "\"background_tasks\":[{\"id\":\"b1\",\"type\":1,\"status\":true},{\"id\":\"b9\"}],\"session_crons\":[{\"id\":9}]",
    ];
    let jobs = |c: Case| {
        let job = |id: &str, more: &str| {
            format!("{{\"v\":1,\"ev\":\"job\",\"task_id\":\"{id}\"{more}}}\n")
        };
        let rows = job("b1", ",\"output_path\":\"/old\"")
            + &job(
                "b1",
                ",\"output_path\":\"/tmp/caf\u{e9}\",\"output_path_source\":\"tool\"",
            )
            + &job(
                "b2",
                ",\"output_path\":\"relative\",\"output_path_source\":null",
            )
            + "{\"ev\":\"job\"\n";
        c.file(&at("/jobs.jsonl"), rows)
    };
    let mut all = Vec::new();
    for f in tasks {
        all.push(Case::new(f).step(ask(f)).step(ask(f)));
        all.push(jobs(Case::new(&format!("jobs {f}"))).step(ask(f)));
    }
    let mut many = Case::new("22 sets");
    for i in 0..22 {
        many = many.step(ask(&format!("\"background_tasks\":[{{\"id\":\"b{i}\"}}]")));
    }
    all.push(many);
    let lock = |name: &str, body: &str| {
        Case::new(name)
            .file(&at("/bg/slot.lock"), body)
            .step(ask(tasks[3]))
    };
    all.extend([
        lock("lock empty", ""),
        lock("lock broken", "{"),
        lock("lock a list", "[1]"),
        lock("lock a text", "\"x\""),
        lock("lock n text", "{\"n\":\"41\",\"last\":7}"),
        lock(
            "lock long",
            &format!("{{\"n\":39,\"x\":\"{}\"}}\n", "y".repeat(500)),
        ),
        Case::new("bg a file")
            .file(&at("/bg"), "x")
            .step(ask(tasks[3])),
        Case::new("watcher off").step(env(ask(tasks[3]), "CLAUDE_PLUGIN_OPTION_WATCHER", "off")),
        Case::new("relative").step(env(
            ask(tasks[3]),
            "CLAUDE_PLUGIN_OPTION_LOG_DIR",
            "relative/dir",
        )),
    ]);
    let ran = w.same(&all);
    let slot = |n: usize, k: &str| text(&ran[n][0].1, &format!("/bg/slot-{k}.json"));
    assert!(slot(6, "0").contains("\"id\":\"b1\""));
    assert!(slot(9, "0").contains("\"output_path_source\":\"tool\""));
    let bad = ran
        .iter()
        .filter(|r| text(&r[0].1, CLASSIC).contains("hook.SubagentStop"));
    assert!(bad.count() >= 1);
}

/// A panic inside an event: exit 0, nothing printed, and the row Perl writes for an event that dies; a row
/// that hangs or panics itself only costs its time.
#[test]
fn a_panic_in_an_event() {
    let w = World::new("hookpanic");
    let ask = |what: &str| {
        let s = hook(&["StopFailure"], "\"error\":\"rate_limit\"");
        Case::new(what).step(env(s, "STORE_TEST_NATIVE_DO", &format!("later={what}")))
    };
    for (what, rows) in [("panic", 1), ("hang", 0), ("again", 0)] {
        let since = std::time::Instant::now();
        let (answer, left) = w.run(Who::Native, &ask(what)).remove(0);
        assert_eq!(answer, (0, Vec::new(), Vec::new()), "{what}");
        // the watchdog of this event is at 1.7 s, the planted hang at 100 s
        assert!(since.elapsed().as_secs() < 60, "{what}");
        let said = text(&left, CLASSIC);
        assert_eq!(said.lines().count(), rows, "{what}: {said}");
        if rows == 1 {
            let row = "\"stage\":\"hook.StopFailure\",\"error_class\":\"internal\"";
            assert!(
                said.contains("\"ev\":\"watch_error\"") && said.contains(row),
                "{said}"
            );
            assert!(said.contains(SID), "{said}");
        }
    }
}
