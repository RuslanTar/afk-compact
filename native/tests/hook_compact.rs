//! The hooks of a compaction against their Perl twins (plugin/helper/cmd/hook.pl on_PreCompact, on_PostCompact): whole calls
//! through both helpers over the same files (common/twin.rs), the nonces they draw named by their order.
#![cfg(unix)]

mod common;

use common::twin::{Case, Left, NOW_S, Ran, SID, STARTED, Step, World, text};

const WATCH: &str = "home/.local/state/afk-compact/handoffs/.watch";
const CLASSIC: &str = ".classic.jsonl";
const N1: &str = "aaaa0001";
const N2: &str = "aaaa0002";
const N3: &str = "aaaa0003";

fn at(p: &str) -> String {
    format!("{WATCH}/{SID}{p}")
}

fn world(tag: &str) -> World {
    let mut w = World::new(tag);
    w.drawn = true;
    w
}

fn hook(event: &str, fields: &str) -> Step {
    let more = if fields.is_empty() { "" } else { "," };
    Step {
        args: vec!["hook".into(), event.into()],
        stdin: format!("{{\"session_id\":\"{SID}\"{more}{fields}}}").into(),
        ..Step::default()
    }
}

fn env(mut s: Step, k: &'static str, v: &str) -> Step {
    s.env.push((k, v.into()));
    s
}

const FORM: &str = "CLAUDE_PLUGIN_OPTION_SUMMARY_FORM";

fn pre(fields: &str) -> Step {
    hook("PreCompact", fields)
}

/// A time this many seconds before the calls' now.
fn ago(s: f64) -> String {
    let t = (NOW_S - s) as i64 % 86400;
    // the zone of the helper's time is +03:00
    let t = (t + 3 * 3600) % 86400;
    format!(
        "2026-10-21T{:02}:{:02}:{:02}+03:00",
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

/// A dispatch record's fields.
#[derive(Clone)]
struct Rec {
    nonce: &'static str,
    ago: f64,
    channel: &'static str,
    trigger: &'static str,
    agent: Option<&'static str>,
    tags: &'static str,
    pid: Option<u32>,
    start: Option<&'static str>,
}

const MOD: Rec = Rec {
    nonce: N1,
    ago: 5.0,
    channel: "mod-hook",
    trigger: "manual",
    agent: None,
    tags: "",
    pid: Some(0),
    start: Some(STARTED),
};
const NATIVE: Rec = Rec {
    tags: "\"native\"",
    ..MOD
};
const PLUS: Rec = Rec {
    tags: "\"native\",\"native-plus\"",
    ..MOD
};

fn with(c: Case, r: &Rec) -> Case {
    let quoted = |v: Option<&str>| v.map_or("null".to_string(), |v| format!("\"{v}\""));
    // 0: the calls' own Claude Code process
    let pid = r.pid.map(|p| if p == 0 { std::process::id() } else { p });
    let pid = pid.map_or("null".into(), |p| p.to_string());
    let body = format!(
        "{{\"v\":1,\"nonce\":\"{}\",\"session_id\":\"{SID}\",\"agent_id\":{},\"trigger\":\"{}\",\"channel\":\"{}\",\
         \"resume_pref\":\"prompt.context\",\"midturn\":false,\"tags\":[{}],\"cc_version\":\"2.1.300\",\
         \"pid\":{pid},\"pid_lstart\":{},\"ts\":\"{}\"}}\n",
        r.nonce,
        quoted(r.agent),
        r.trigger,
        r.channel,
        r.tags,
        quoted(r.start),
        ago(r.ago)
    );
    c.file(&at(&format!("/dispatch/{}.json", r.nonce)), body)
}

fn printed(r: &Ran) -> String {
    String::from_utf8_lossy(&r[0].0.1).into_owned()
}

fn rows(l: &Left, ev: &str) -> usize {
    let ev = format!("\"ev\":\"{ev}\"");
    text(l, CLASSIC).lines().filter(|l| l.contains(&ev)).count()
}

/// A saved main copy of this session's.
fn copy(name: &str, date: &str, more: &str) -> (String, String) {
    let path = format!("home/.local/state/afk-compact/handoffs/general/general/compact/{name}.md");
    let body = format!(
        "---\ntype: compact-summary\nsession_id: {SID}\nactor: main\ndate: {date}\nnonce: bbbb0001\n{more}---\nText.\n"
    );
    (path, body)
}

#[test]
fn precompact_fallback() {
    let w = world("preplain");
    let c = Case::new;
    let mut all = Vec::new();
    for f in [
        "",
        "\"trigger\":\"manual\"",
        "\"trigger\":\"auto\"",
        "\"trigger\":\"auto\\n\"",
        "\"trigger\":\"x\"",
        "\"trigger\":[\"auto\"]",
        "\"trigger\":null,\"custom_instructions\":null",
        "\"trigger\":\"auto\",\"custom_instructions\":\"keep caf\u{e9}\",\"agent_id\":\"a1\"",
        "\"custom_instructions\":[\"x\"]",
    ] {
        all.push(c(f).step(pre(f)).step(pre(f)));
    }
    let one = || pre("\"trigger\":\"auto\"");
    let q = |v: &str| env(one(), "CLAUDE_PLUGIN_OPTION_QUEUE_CMD", v);
    all.push(c("queue").step(q("/x/queue")).step(q("")));
    let set = |c: Case, more: &str| {
        let of = format!("{{\"options\":{{{more}}}}}");
        let body = format!("{{\"pluginConfigs\":{{\"afk-compact@m\":{of}}}}}");
        c.file("home/.claude/settings.json", body)
    };
    all.push(set(c("queue set"), "\"queue_cmd\":\"/x/queue\"").step(one()));
    for v in ["off", " Off ", "nonsense", "on"] {
        all.push(c(v).step(env(one(), "CLAUDE_PLUGIN_OPTION_WATCHER", v)));
    }
    let (p, body) = copy(
        "2026-10-21_13-00-00_0b5e7a10_c1-bbbb00",
        "2026-10-21 13:00 +0300",
        "",
    );
    all.push(c("a copy").file(&p, &body).step(one()));
    let (p2, body2) = copy(
        "2026-10-21_13-30-00_0b5e7a10_c2-bbbb01",
        "2026-10-21 13:30 +0300",
        "summary_text: not saved\n",
    );
    all.push(
        c("a pointer last")
            .file(&p, &body)
            .file(&p2, &body2)
            .step(one()),
    );
    // nowhere to write
    let s = env(
        one(),
        "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT",
        &w.at("x/.planning/r"),
    );
    all.push(c("in planning").dir("x/.planning").step(s));
    all.push(c("relative").step(env(one(), "CLAUDE_PLUGIN_OPTION_LOG_DIR", "relative/dir")));
    all.push(
        c("a file for the records")
            .file(&at("/dispatch"), "x")
            .step(one()),
    );
    let ran = w.same(&all);
    assert!(printed(&ran[0]).contains("n=drawn-01"));
    assert_eq!(rows(&ran[0][1].1, "precompact_fallback"), 2);
    assert!(
        text(&ran[2][0].1, "/dispatch/drawn-01.json")
            .contains("\"instructions_sha8\":\"the text\"")
    );
    assert_eq!(rows(&ran.last().unwrap()[0].1, "watch_error"), 1);
    let chained = ran
        .iter()
        .filter(|r| text(&r[0].1, CLASSIC).contains("\"chain\":true"));
    assert_eq!(chained.count(), 1);
}

#[test]
fn precompact_with_a_marker() {
    let w = world("premark");
    let mark = |n: &str, s: &str| format!("\u{27ea}afk-compact v1 n={n} s={s}\u{27eb}");
    let ci = |t: &str| {
        pre(&format!(
            "\"trigger\":\"manual\",\"custom_instructions\":\"{t}\""
        ))
    };
    let mut all = Vec::new();
    for (name, t) in [
        ("one", mark(N1, "main")),
        ("the last", mark(N2, "main") + " x\\n" + &mark(N1, "sub")),
        ("not the last", mark(N1, "main") + &mark(N2, "main")),
        ("broken", mark("AAAA0001", "main") + &mark(N1, "other")),
        (
            "in a text",
            format!("# Compact \u{e9}\\n{} tail", mark(N1, "main")),
        ),
    ] {
        all.push(Case::new(name).step(ci(&t)));
        all.push(with(Case::new(&format!("{name}, a record")), &MOD).step(ci(&t)));
        all.push(with(Case::new(&format!("{name}, native")), &NATIVE).step(ci(&t)));
    }
    let ran = w.same(&all);
    let count = |ev: &str| ran.iter().map(|r| rows(&r[0].1, ev)).sum::<usize>();
    assert!(
        count("precompact_shaped") >= 5,
        "{}",
        count("precompact_shaped")
    );
    assert!(count("precompact_marker_orphan") >= 5);
    assert_eq!(printed(&ran[1]), "");
}

#[test]
fn precompact_that_keeps_the_native_form() {
    let w = world("prenative");
    let t = w.at("x/t.jsonl");
    let agent = w.at("x/p/s/subagents/agent-a1.jsonl");
    let payloads = [
        ("plain", "\"trigger\":\"auto\"".to_string()),
        (
            "a note",
            "\"trigger\":\"manual\",\"custom_instructions\":\"keep it\"".into(),
        ),
        ("blank note", "\"custom_instructions\":\" \\n\"".into()),
        ("agent", "\"agent_id\":\"a1\"".into()),
        ("odd agent", "\"agent_id\":\"a 1\"".into()),
        ("sidechain", format!("\"transcript_path\":\"{t}\"")),
        ("agent file", format!("\"transcript_path\":\"{agent}\"")),
    ];
    let c = |name: &str| {
        let side = "{\"type\":\"user\",\"isSidechain\":true}\n";
        Case::new(name).file("x/t.jsonl", side)
    };
    let mut all = Vec::new();
    for form in ["native", "native-plus", "plugin"] {
        for (name, p) in &payloads {
            let name = format!("{form} {name}");
            all.push(c(&name).step(env(pre(p), FORM, form)));
        }
    }
    let ends = |ev: &str, more: &str| {
        format!(
            "{{\"v\":1,\"ts\":\"{}\",\"ev\":\"{ev}\",\"nonce\":\"{N1}\"{more}}}\n",
            ago(1.0)
        )
    };
    let agents = Rec {
        nonce: N2,
        agent: Some("a1"),
        ago: 3.0,
        ..NATIVE
    };
    let sets: Vec<(&str, Vec<Rec>, &str, String)> = vec![
        ("native", vec![NATIVE], "", String::new()),
        ("plus", vec![PLUS], "", String::new()),
        ("own form", vec![MOD], "", String::new()),
        (
            "plus old",
            vec![Rec { ago: 121.0, ..PLUS }],
            "",
            String::new(),
        ),
        (
            "plus at the edge",
            vec![Rec { ago: 119.0, ..PLUS }],
            "",
            String::new(),
        ),
        (
            "plus of another process",
            vec![Rec {
                pid: Some(7),
                ..PLUS
            }],
            "",
            String::new(),
        ),
        (
            "plus of no process",
            vec![Rec {
                pid: None,
                start: None,
                ..PLUS
            }],
            "",
            String::new(),
        ),
        (
            "plus, another start",
            vec![Rec {
                start: Some("Mon Jan 5 00:00:00 2026"),
                ..PLUS
            }],
            "",
            String::new(),
        ),
        (
            "plus, a classic one",
            vec![Rec {
                channel: "classic",
                ..PLUS
            }],
            "",
            String::new(),
        ),
        (
            "plus and an agent's",
            vec![PLUS, agents.clone()],
            "",
            String::new(),
        ),
        ("an agent's", vec![agents.clone()], "", String::new()),
        (
            "an agent's, plus before",
            vec![
                Rec {
                    nonce: N3,
                    ago: 500.0,
                    ..PLUS
                },
                agents,
            ],
            "",
            String::new(),
        ),
        ("plus ended", vec![PLUS], ".jsonl", ends("compacted", "")),
        (
            "plus rejected",
            vec![PLUS],
            ".jsonl",
            ends("compact_rejected", ""),
        ),
        ("plus, another row", vec![PLUS], ".jsonl", ends("nudge", "")),
        (
            "plus ended in a file",
            vec![PLUS],
            "/events/1792580711000-ab12.json",
            ends("compact_command", ""),
        ),
        (
            "plus, an old file",
            vec![PLUS],
            "/events/1792580600000-ab12.json",
            ends("compacted", ""),
        ),
        (
            "plus, an odd file",
            vec![PLUS],
            "/events/1792580711000-xy.json",
            ends("compacted", ""),
        ),
    ];
    for (name, recs, file, body) in &sets {
        for (p, fields) in &payloads {
            let mut k = recs.iter().fold(c(&format!("{name}: {p}")), with);
            if !file.is_empty() {
                k = k.file(&at(file), body);
            }
            all.push(k.step(pre(fields)));
        }
    }
    let ran = w.same(&all);
    let texts = ran.iter().filter(|r| !printed(r).is_empty()).count();
    let count = |ev: &str| ran.iter().map(|r| rows(&r[0].1, ev)).sum::<usize>();
    let (shaped, own) = (count("precompact_shaped"), count("precompact_fallback"));
    assert!(
        texts > 10 && shaped > 10 && own > 30,
        "{texts} {shaped} {own}"
    );
}

// ------------------------------------------------------------------ PostCompact

/// A summary in the plugin's form.
fn summary(nonce: &str, scope: &str, resume: &str, next: &str) -> String {
    format!(
        "\u{27ea}afk-compact v1 n={nonce} s={scope}\u{27eb}\n# LAB-1 \u{2014} caf\u{e9}\n## Resume here\n{resume}\n\
         ## User constraints\n- U-1: \"keep tests fast\" \u{2014} scope all\n## Approvals\nnone\n\
         ## Decisions and do-not-re-raise\n- D-1: use jobs \u{2014} because cron is off\n## In flight\nnone\n\
         ## Live state\nnone\n## Open questions\nnone\n## Next steps\n{next}\n\u{27ea}/afk-compact n={nonce}\u{27eb}\n"
    )
}

const RESUME: &str =
    "Status: in-progress \u{b7} State: x\nStep 1: `ls` \u{2014} for \"it\"\nGate: none";

fn main_form(nonce: &str) -> String {
    summary(
        nonce,
        "main",
        RESUME,
        "1. Push it \u{b7} todo\n2. Wait \u{b7} waits: job \u{b7} todo",
    )
}

fn sub_form(nonce: &str) -> String {
    format!(
        "\u{27ea}afk-compact v1 n={nonce} s=sub\u{27eb}\n## Task as assigned\nread it\n## Constraints from the parent\n\
         none\n## Report\nchecked 12:01\n\u{27ea}/afk-compact n={nonce}\u{27eb}\n"
    )
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out + "\""
}

fn post_with(w: &World, text: &str, more: &str) -> Step {
    let t = w.at("x/p/s.jsonl");
    hook(
        "PostCompact",
        &format!(
            "\"trigger\":\"manual\",\"cwd\":\"{}\",\"transcript_path\":\"{t}\",\"compact_summary\":{}{more}",
            w.at("x"),
            json(text)
        ),
    )
}

fn boundary(s_ago: f64, side: bool, more: &str) -> String {
    format!(
        "{{\"type\":\"system\",\"subtype\":\"compact_boundary\",\"uuid\":\"u1\",\"isSidechain\":{side},\"version\":\"2.1.299\",\
         \"timestamp\":\"{}\",\"compactMetadata\":{{\"trigger\":\"manual\",\"preTokens\":1000,\"postTokens\":90,\"durationMs\":1234{more}}}}}\n",
        ago(s_ago)
    )
}

fn typed(s_ago: f64) -> String {
    format!(
        "{{\"type\":\"user\",\"timestamp\":\"{}\",\"message\":{{\"content\":\"go on\"}}}}\n",
        ago(s_ago)
    )
}

const SUB: Rec = Rec {
    agent: Some("a1"),
    ..MOD
};
const SELF: Rec = Rec {
    channel: "mod-self",
    ..MOD
};
const CLASSIC_REC: Rec = Rec {
    channel: "classic",
    trigger: "auto",
    ..MOD
};

fn of_verdict(all: &[Ran], v: &str) -> usize {
    let v = format!("\"verdict\":\"{v}\"");
    let has = |r: &&Ran| text(&r.last().unwrap().1, "/compactions.jsonl").contains(&v);
    all.iter().filter(has).count()
}

fn copies(r: &Ran) -> usize {
    let l = &r.last().unwrap().1;
    let md = |p: &str| p.contains("/compact/") && p.ends_with(".md");
    l.iter().filter(|(p, _, _)| md(p.to_str().unwrap())).count()
}

#[test]
fn postcompact_texts() {
    let w = World::new("posttexts");
    let own = main_form(N1);
    let texts: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("prose", "Just some words, caf\u{e9}.\n".into()),
        (
            "numbered",
            "1. Primary Request:\n   do it\n2. Key Concepts:\n   x\n".into(),
        ),
        ("main", own.clone()),
        ("sub", sub_form(N1)),
        (
            "wrapped",
            format!("<analysis>x</analysis>\n<summary>\n{own}</summary>\n"),
        ),
        (
            "after the close",
            format!("<summary>\n{own}</summary>\nmore words\n"),
        ),
        ("trailer", format!("{own}\nIf you need details, read it.\n")),
        ("cut", own[..own.len() - 60].to_string()),
        (
            "no end",
            own.replace(&format!("\u{27ea}/afk-compact n={N1}\u{27eb}\n"), ""),
        ),
        ("no scope", own.replace(" s=main", "")),
        ("manual", own.replace("s=main", "s=manual")),
        ("another marker", main_form(N2)),
        (
            "another end",
            own.replace(
                &format!("/afk-compact n={N1}"),
                &format!("/afk-compact n={N2}"),
            ),
        ),
        (
            "a secret",
            own.replace("LAB-1", &format!("AK{}", "IAQWERTYUIOPASDFGH")),
        ),
        (
            "measured",
            own.replace(
                "keep tests fast",
                "Acuity: watch [verified 12:00] checked 11:59",
            ),
        ),
    ];
    let recs: Vec<(&str, Vec<Rec>)> = vec![
        ("no record", vec![]),
        ("main", vec![MOD]),
        ("sub", vec![SUB]),
        ("self", vec![SELF]),
        ("classic", vec![CLASSIC_REC]),
        ("native", vec![NATIVE]),
    ];
    let mut all = Vec::new();
    for (rn, recs) in &recs {
        for (tn, t) in &texts {
            let c = Case::new(&format!("{rn}: {tn}")).file("x/p/s.jsonl", typed(60.0));
            all.push(recs.iter().fold(c, with).step(post_with(&w, t, "")));
        }
    }
    let ran = w.same(&all);
    for v in [
        "ok",
        "stale",
        "scope-leak",
        "truncated",
        "ok-trailer",
        "ok-unclosed",
        "unshaped",
        "native",
    ] {
        println!("{v} {}", of_verdict(&ran, v));
    }
    let of = |n: &str| all.iter().position(|c| c.name == n).unwrap();
    assert_eq!(copies(&ran[of("main: main")]), 1);
    assert_eq!(copies(&ran[of("sub: sub")]), 1);
    assert_eq!(copies(&ran[of("no record: main")]), 0);
    assert!(of_verdict(&ran, "ok") > 2 && of_verdict(&ran, "native") > 2);
    assert!(of_verdict(&ran, "scope-leak") > 0 && of_verdict(&ran, "unshaped") > 2);
    // no text that is not the plugin's, and no secret, is on disk
    for (c, r) in all.iter().zip(&ran) {
        for (p, _, data) in &r[0].1 {
            let data = String::from_utf8_lossy(data.as_deref().unwrap_or(b"")).into_owned();
            assert!(!data.contains("Primary Request"), "{}: {p:?}", c.name);
            let pending = p.to_str().unwrap().contains("/pending/");
            assert!(
                pending || !data.contains("QWERTYUIOPASDFGH"),
                "{}: {p:?}",
                c.name
            );
        }
    }
}

#[test]
fn postcompact_records() {
    let w = World::new("postrecs");
    let agent = w.at("x/p/s/subagents/agent-a1.jsonl");
    let payloads = [
        ("plain", String::new()),
        ("agent", ",\"agent_id\":\"a1\"".to_string()),
        ("agent file", format!(",\"transcript_path\":\"{agent}\"")),
        ("auto", ",\"trigger\":\"auto\"".into()),
    ];
    let row = |ev: &str, more: &str| {
        format!(
            "{{\"v\":1,\"ts\":\"{}\",\"ev\":\"{ev}\",\"nonce\":\"{N1}\"{more}}}\n",
            ago(1.0)
        )
    };
    let a1 = Rec {
        nonce: N2,
        agent: Some("a1"),
        ago: 3.0,
        ..NATIVE
    };
    let old = |r: Rec| Rec { ago: 700.0, ..r };
    let none = String::new;
    let sets: Vec<(&str, Vec<Rec>, &str, String)> = vec![
        ("mod", vec![MOD], "", none()),
        ("mod old", vec![old(MOD)], "", none()),
        (
            "mod of a minute",
            vec![Rec { ago: 130.0, ..MOD }],
            "",
            none(),
        ),
        ("agent", vec![SUB], "", none()),
        (
            "mod and agent",
            vec![MOD, Rec { nonce: N2, ..SUB }],
            "",
            none(),
        ),
        (
            "classic after mod",
            vec![
                Rec { ago: 50.0, ..MOD },
                Rec {
                    nonce: N2,
                    ..CLASSIC_REC
                },
            ],
            "",
            none(),
        ),
        (
            "precompute",
            vec![Rec {
                trigger: "precompute",
                ..MOD
            }],
            "",
            none(),
        ),
        ("rejected", vec![MOD], ".jsonl", row("compact_rejected", "")),
        (
            "skipped",
            vec![MOD],
            ".jsonl",
            row("compacted", ",\"skip\":\"busy\""),
        ),
        ("compacted", vec![MOD], ".jsonl", row("compacted", "")),
        (
            "saved",
            vec![MOD],
            CLASSIC,
            row("copy", ",\"result\":\"saved\""),
        ),
        (
            "save failed",
            vec![MOD],
            CLASSIC,
            row("copy", ",\"result\":\"failed:x\""),
        ),
        (
            "deferred",
            vec![MOD],
            CLASSIC,
            row("copy_deferred", ",\"why\":\"actor\""),
        ),
        ("native", vec![NATIVE], "", none()),
        ("native plus", vec![PLUS], "", none()),
        (
            "native classic",
            vec![Rec {
                channel: "classic",
                ..NATIVE
            }],
            "",
            none(),
        ),
        ("native agent's", vec![a1.clone()], "", none()),
        ("native both", vec![NATIVE, a1.clone()], "", none()),
        (
            "native both classic",
            vec![
                Rec {
                    channel: "classic",
                    ..NATIVE
                },
                Rec {
                    channel: "classic",
                    ..a1
                },
            ],
            "",
            none(),
        ),
        ("native old", vec![old(NATIVE)], "", none()),
        (
            "native precompute",
            vec![Rec {
                trigger: "precompute",
                ..NATIVE
            }],
            "",
            none(),
        ),
        (
            "native, mod after",
            vec![
                Rec {
                    ago: 90.0,
                    ..NATIVE
                },
                Rec { nonce: N2, ..MOD },
            ],
            "",
            none(),
        ),
    ];
    let mut all = Vec::new();
    for (name, recs, file, body) in &sets {
        for (p, more) in &payloads {
            let c = Case::new(&format!("{name}: {p}"))
                .file("x/p/s.jsonl", typed(60.0) + &boundary(2.0, false, ""))
                .file(
                    "x/p/s/subagents/agent-a1.jsonl",
                    boundary(1.0, true, ",\"precomputed\":true"),
                );
            let mut c = recs.iter().fold(c, with);
            if !file.is_empty() {
                c = c.file(&at(file), body);
            }
            all.push(c.step(post_with(&w, "Words.\n1. x\n", more)));
        }
    }
    for form in ["native", "native-plus"] {
        for (name, recs) in [
            ("none", vec![]),
            ("mod", vec![MOD]),
            ("old", vec![old(MOD)]),
        ] {
            for t in ["Words.\n".to_string(), main_form(N1)] {
                let c = Case::new(&format!("{form} {name} {}", t.len()));
                all.push(
                    recs.iter()
                        .fold(c, with)
                        .step(env(post_with(&w, &t, ""), FORM, form)),
                );
            }
        }
    }
    let ran = w.same(&all);
    let count = |ev: &str| ran.iter().map(|r| rows(&r[0].1, ev)).sum::<usize>();
    assert!(
        count("copy_deferred") > 30 && count("copy") > 5,
        "{} {}",
        count("copy_deferred"),
        count("copy")
    );
    let joins = |j: &str| {
        let j = format!("\"join\":\"{j}\"");
        let has = |r: &&Ran| {
            r[0].1.iter().any(|(p, _, d)| {
                p.to_str().unwrap().ends_with(".post.json")
                    && String::from_utf8_lossy(d.as_deref().unwrap_or(b"")).contains(&j)
            })
        };
        ran.iter().filter(has).count()
    };
    for j in ["newest", "record", "time"] {
        assert!(joins(j) > 0, "{j}");
    }
}

#[test]
fn postcompact_facts() {
    let w = World::new("postfacts");
    let own = main_form(N1);
    let base = |name: &str| with(Case::new(name).file("x/p/s.jsonl", typed(60.0)), &MOD);
    let go = |t: &str| post_with(&w, t, "");
    let mut all = Vec::new();
    // the same compaction twice, and another text under the same marker
    let other = own.replace("Push it", "Push that");
    all.push(
        base("twice")
            .step(go(&own))
            .step(go(&own))
            .step(go(&other))
            .step(go(&main_form(N2))),
    );
    all.push(
        base("other text, the copy gone")
            .step(go(&other))
            .step(go(&own))
            .step(go("Words")),
    );
    // the boundary row
    for (name, rows) in [
        ("boundary", boundary(1.0, false, "")),
        (
            "boundary precomputed",
            boundary(1.0, false, ",\"precomputed\":true"),
        ),
        ("boundary before", boundary(20.0, false, "")),
        ("boundary odd", boundary(1.0, false, ",\"preTokens\":null")),
        (
            "two boundaries",
            boundary(1.0, false, ",\"n\":1") + &boundary(3.0, false, ",\"postTokens\":7"),
        ),
    ] {
        all.push(base(name).file("x/p/s.jsonl", rows).step(go(&own)));
    }
    // the checkpoint, and what the record says
    let cp = at(&format!("/checkpoint/{N1}.json"));
    for body in [
        "{\"lane\":\"build\",\"checkpoint_ms\":321,\"evidence_map\":[1,2],\"acuity_floor\":\"watch\",\"measured_block\":\"x\\nActive driver: gsd\\n\"}",
        "{\"lane\":null,\"evidence_map\":{},\"git\":{\"in_progress\":[\"merge\"]}}",
        "[1]",
        "{",
    ] {
        all.push(base(body).file(&cp, body).step(go(&own)));
    }
    let tagged = Rec {
        tags: "\"measured\"",
        ..MOD
    };
    all.push(with(base("measured"), &tagged).step(go(&own.replace("x\n", "x checked 11:59\n"))));
    for q in [
        "/bin/echo",
        "/usr/bin/false",
        "/no/such/program",
        "relative",
    ] {
        let s = env(go(&own), "CLAUDE_PLUGIN_OPTION_QUEUE_CMD", q);
        all.push(base(q).step(s));
        let set = format!(
            "{{\"pluginConfigs\":{{\"afk-compact@m\":{{\"options\":{{\"queue_cmd\":\"{q}\"}}}}}}}}"
        );
        all.push(
            base(&format!("set {q}"))
                .file("home/.claude/settings.json", set)
                .step(go(&own)),
        );
    }
    // the mod that may have been there
    for (name, more) in [
        ("alive", ago(5.0)),
        ("alive before", ago(500.0)),
        ("alive, no time", "x".into()),
    ] {
        let pid = std::process::id();
        let alive = format!("{{\"pid\":{pid},\"pid_lstart\":\"{STARTED}\",\"ts\":\"{more}\"}}");
        let c = with(
            Case::new(name).file("x/p/s.jsonl", typed(60.0)),
            &CLASSIC_REC,
        );
        let c = c.file(&at("/mod-alive.json"), alive);
        all.push(c.step(go(&own)).step(go("Words")));
    }
    // the claimed resume block, the owed pages, the noted modes
    all.push(
        base("claimed")
            .file(&at(&format!("/resume-claimed/{N1}")), "prompt.context x\n")
            .file(&at("/rulings/start-owed"), "2026-10-21T14:05:00+03:00\n")
            .file(
                &at("/restart-mode.json"),
                "{\"v\":1,\"stop_mode\":\"plan\",\"stop_at\":5}",
            )
            .step(go(&own)),
    );
    all.push(
        base("owed, an agent's")
            .file(&at("/rulings/start-owed"), "x\n")
            .step(post_with(&w, &own, ",\"agent_id\":\"a1\"")),
    );
    // evidence the transcript names
    all.push(
        base("evidence")
            .file(
                &at("/paths.jsonl"),
                format!("{{\"path\":\"{}\"}}\n", w.at("x/run.log")),
            )
            .file("x/run.log", "a log\n")
            .step(go(&own)),
    );
    // an odd payload
    for more in [
        ",\"trigger\":[\"auto\"]",
        ",\"trigger\":null",
        ",\"cwd\":null",
        ",\"transcript_path\":7",
        ",\"compact_summary\":[\"x\"]",
        ",\"compact_summary\":12",
    ] {
        all.push(base(more).step(post_with(&w, &own, more)));
    }
    // nowhere to write
    let r = w.at("x/.planning/r");
    let s = env(go(&own), "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", &r);
    all.push(base("in planning").dir("x/.planning").step(s));
    all.push(base("relative").step(env(
        go(&own),
        "CLAUDE_PLUGIN_OPTION_LOG_DIR",
        "relative/dir",
    )));
    all.push(
        base("pending a file")
            .file(&at("/pending"), "x")
            .step(go(&own)),
    );
    all.push(base("watcher off").step(env(go(&own), "CLAUDE_PLUGIN_OPTION_WATCHER", "off")));
    let ran = w.same(&all);
    let of = |n: &str| all.iter().position(|c| c.name == n).unwrap();
    let twice = &ran[of("twice")];
    assert_eq!(copies(twice), 1);
    assert!(text(&ran[of("boundary")][0].1, "/compactions.jsonl").contains("\"pre_tokens\":1000"));
    assert!(text(&ran[of("claimed")][0].1, "/start-owed").ends_with("done\n"));
    assert!(!text(&ran[of("owed, an agent's")][0].1, "/start-owed").contains("done"));
    assert_eq!(rows(&ran[of("alive")][0].1, "bypass_suspected"), 1);
    assert_eq!(rows(&ran[of("alive before")][0].1, "mod_off"), 1);
}

/// The continue that waits for the compaction's end is due, with what the summary leaves to it.
#[test]
fn postcompact_lets_the_work_go_on() {
    let w = World::new("postgo");
    let auto = |asks: u32| {
        format!(
            "{{\"v\":2,\"rev\":1,\"gen\":1,\"acted\":0,\"actor\":null,\"procs\":[],\"op\":{{\"id\":\"c-{N1}\",\"kind\":\"continue\",\
             \"state\":\"pending\",\"asks\":{asks},\"due\":9999999999999,\"seen\":1,\"early\":1}},\"turn\":null,\"halt\":null,\
             \"nonok\":0,\"refills\":[],\"sends\":[],\"noted\":0,\"floor\":0,\"lost\":0}}\n"
        )
    };
    let r = |status: &str, step: &str, gate: &str| {
        format!("Status: {status} \u{b7} State: x\nStep 1: {step}\nGate: {gate}")
    };
    let resumes = [
        r("in-progress", "`ls`", "none"),
        r("finished", "none", "none"),
        r("finished", "x | proposed", "none"),
        r("hard-blocked: Step 1", "`ls`", "ask the user"),
        r("soft-blocked", "wait for CI \u{b7} waits: job", "none"),
        r("in-progress", "none", ""),
        r("in-progress \u{b7} Acuity: unstable", "`ls`", "Step 1"),
    ];
    let nexts = [
        "1. Push it \u{b7} todo",
        "1. Push it \u{b7} done",
        "1. Push it \u{b7} done\n2. Ask the owner \u{b7} waits: user \u{b7} todo",
        "1. Wait \u{b7} waits: job \u{b7} todo 2. Push \u{b7} todo",
        "none",
        "see handoff",
        "1. `rm x` needs a yes \u{b7} todo\n2. no mark",
    ];
    let mut all = Vec::new();
    for (i, res) in resumes.iter().enumerate() {
        for (j, next) in nexts.iter().enumerate() {
            let c = with(Case::new(&format!("{i} {j}")), &MOD);
            let c = c.file(&at("/auto.json"), auto((i + j) as u32 % 3));
            all.push(c.step(post_with(&w, &summary(N1, "main", res, next), "")));
        }
    }
    let one = |name: &str, body: &str| with(Case::new(name), &MOD).file(&at("/auto.json"), body);
    let go = || post_with(&w, &main_form(N1), "");
    all.push(one("broken", &format!("{{\"id\":\"c-{N1}\"")).step(go()));
    all.push(one("another", &auto(1).replace(N1, N2)).step(go()));
    all.push(one("cut", &auto(1)).step(post_with(&w, &main_form(N1)[..200], "")));
    let ran = w.same(&all);
    let left = |v: &str| {
        let v = format!("\"left\":{v}");
        let has = |r: &&Ran| text(&r[0].1, "/auto.json").contains(&v);
        ran.iter().filter(has).count()
    };
    let (f, a, n) = (left("\"finished\""), left("\"asks-user\""), left("null"));
    assert!(f > 0 && a > 0 && n > 5, "{f} {a} {n}");
}
