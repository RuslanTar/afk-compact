//! The hook's events other than a compaction's, against their Perl twins (plugin/helper/cmd/hook.pl):
//! whole `hook <Event>` calls through both helpers over the same files (common/twin.rs): exit code,
//! stdout, stderr and every file left.
#![cfg(unix)]

mod common;

use common::twin::{Case, SID, Step, Who, World, text};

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
        env: Vec::new(),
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
        "StopFailure" | "PermissionDenied" | "UserPromptSubmit"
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
    assert_eq!(rows.count(), 39);
}

/// A call that is Perl's is the Perl call: the payload, which is read after that, reaches it.
#[test]
fn calls_handed_to_perl() {
    let w = World::new("hookhand");
    let on = |s: Step| env(s, "CLAUDE_PLUGIN_OPTION_RULINGS_PAGES", "true");
    let start = hook(&["SessionStart"], "\"source\":\"startup\",\"cwd\":\"/\"");
    let deny = denied("\"tool_name\":\"X\",\"reason\":\"a CAF b\"");
    let deny = env(
        deny,
        "CLAUDE_PLUGIN_OPTION_DENY_CLASS_PATTERNS",
        "routing=caf",
    );
    let page = hook(&["SessionStart", "--page", "1"], "\"source\":\"resume\"");
    let steps = [
        ("start", start),
        ("end", hook(&["SessionEnd"], "\"reason\":\"logout\"")),
        (
            "agent",
            hook(&["SubagentStop"], "\"background_tasks\":[{\"id\":\"b1\"}]"),
        ),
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
    assert!(text(&ran[0][0].1, CLASSIC).contains("\"phase\":\"start\""));
    assert!(text(&ran[5][0].1, CLASSIC).contains("\"guard_class\":\"routing\""));
    // where Perl cannot be started (the harness refuses it): nothing at all, exit 0
    for (name, s) in &steps {
        let c = Case::new(name).step(s.clone());
        let (answer, left) = w.run(Who::Native, &c).remove(0);
        assert_eq!(answer, (0, Vec::new(), Vec::new()), "{name}");
        assert_eq!(left.len(), 0, "{name}: {left:?}");
    }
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
