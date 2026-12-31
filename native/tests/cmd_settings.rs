//! `settings` against its Perl twin: what it shows, every key with values of every form, the writer over
//! settings files of every layout (each byte of the file, the backup and the modes compared), its
//! refusals, and the status line.
#![cfg(unix)]

mod common;

use common::fresh_dir;
use common::steps::{self, Rng, Scenario, Step, World, call, call_env, differs, file};
use std::sync::atomic::{AtomicUsize, Ordering};

const SETTINGS: &str = "home/.claude/settings.json";

/// The names of the settings keys, from the built manifest, and the hidden one.
fn keys(w: &World) -> Vec<String> {
    let m = std::fs::read_to_string(w.stage().join(".claude-plugin/plugin.json")).unwrap();
    let config = &m[m.find("\"userConfig\"").unwrap()..];
    let mut out: Vec<String> = Vec::new();
    for (i, _) in config.match_indices("\": {") {
        let name = config[..i].rsplit('"').next().unwrap();
        out.push(name.to_string());
    }
    out.retain(|n| n != "userConfig");
    out.push("otel_log_path".into());
    assert!(out.len() > 40, "{out:?}");
    out
}

/// A settings file with these options of the plugin.
fn options(w: &World, o: &str) -> String {
    let b = w.brand();
    format!(
        "{{\n  \"model\": \"x\",\n  \"pluginConfigs\": {{\n    \"{b}@m\": {{\n      \"options\": {{{o}}}\n    }}\n  }}\n}}\n"
    )
}

fn saved(w: &World, o: &str) -> Step {
    file(SETTINGS, options(w, o))
}

/// Values of every form a key can be given.
const VALUES: &[&str] = &[
    "",
    " ",
    "true",
    "FALSE",
    " Yes ",
    "off",
    "on",
    "auto",
    "allow",
    "confirm",
    "halt",
    "shadow",
    "native-plus",
    "Skip-Spend",
    "submit",
    "0",
    "007",
    "1",
    "2.5",
    "60",
    "99999",
    "100000",
    "200000",
    "600000",
    "700000",
    "1e3",
    "-1",
    "999999999999999",
    "1000000000000000",
    "0.1234567890123456789",
    "0.00000001",
    "~",
    "~/x/../y",
    "/a b",
    " /a",
    "rel/x",
    "C:/x",
    "/x;~/y;rel",
    "^npm test;^make",
    "npm;^x",
    "main;release/*;refs/heads/A",
    "a..b",
    "(",
    "HARD:abc;WARN:x+;NAME:*.pem",
    "NAME:a/b",
    "NAME:a\\x3bb",
    "FOO:x",
    "routing=foo.*;other = x",
    "secret=",
    "nope=x",
    "[A-Z]+-[0-9]+",
    "caf\u{e9}",
    "tab\there",
    "it's \"q\" $x",
];

#[test]
fn every_key_with_values_of_every_form() {
    let mut w = World::new("set-values");
    w.to_perl = Some(AtomicUsize::new(0));
    let mut all: Vec<Scenario> = Vec::new();
    for (i, k) in keys(&w).iter().enumerate() {
        // each key meets a third of the values here, and those that suit it
        let own = VALUES.iter().enumerate().filter(|(j, _)| (i + j) % 3 == 0);
        let mut steps = vec![saved(&w, "\"triggers\": true")];
        steps.extend(own.map(|(_, v)| call(&["settings", "set", &format!("{k}={v}")])));
        all.push((k.clone(), steps));
    }
    for (keys, values) in [
        (
            &[
                "prod_patterns",
                "relaunch_allow",
                "secret_extra_rules",
                "deny_class_patterns",
            ][..],
            &[
                "^npm test;^make",
                "npm;^x",
                "(",
                "HARD:abc;WARN:x+;NAME:*.pem",
                "NAME:a/b",
                "FOO:x",
                "NAME:a\\x3bb",
                "routing=foo.*;other = x",
                "secret=",
                "nope=x",
                "HARD:(",
            ][..],
        ),
        (
            &["protected_branches", "repo_roots", "prune_protected_roots"],
            &[
                "main;release/*;refs/heads/A",
                "a..b",
                "/x;~/y;rel",
                "~/x",
                "C:/x",
            ],
        ),
        (
            &[
                "compact_target_tokens",
                "compact_soft_max_tokens",
                "native_window_tokens",
                "handoff_turn_max_tokens",
            ],
            &[
                "100000", "200000", "400000", "600000", "700000", "2.5", "99999", "007", "1e3",
            ],
        ),
        (
            &[
                "resume_proceed",
                "watcher",
                "summary_form",
                "idle_handoff_turn",
                "idle_digest",
            ],
            &[
                "true",
                "FALSE",
                "auto",
                "confirm",
                "shadow",
                "native-plus",
                "none",
                "submit",
            ],
        ),
        (
            &["handoff_root", "log_dir"],
            &["~", "~/x/../y", "/a b", " /a", "rel/x"],
        ),
        (
            &["ticket_pattern"],
            &["(", "[A-Z]+-[0-9]+", "[A-Z][A-Z0-9]+-[0-9]+"],
        ),
    ] {
        for k in keys {
            let mut steps = vec![saved(&w, "")];
            steps.extend(
                values
                    .iter()
                    .map(|v| call(&["settings", "set", &format!("{k}={v}")])),
            );
            all.push((format!("{k} suited"), steps));
        }
    }
    w.same(&all);
    let over = w.to_perl.as_ref().unwrap().load(Ordering::Relaxed);
    assert!((1..12).contains(&over), "{over} calls handed to Perl");
}

/// A pattern of the user's that this helper cannot judge: the whole call is Perl's, and nothing is
/// written before that.
#[test]
fn a_pattern_only_perl_can_judge_goes_to_perl() {
    let mut w = World::new("set-perl");
    let words = [
        "settings",
        "set",
        "prod_patterns=a.*b$;x",
        "stall_min=7",
        "--apply",
    ];
    let steps = [saved(&w, "\"stall_min\": 5"), call(&words)];
    let d = fresh_dir("set-perl-own");
    let ran = w.run(steps::Who::Native, &d, &steps);
    assert_eq!(ran[0].0.0, 3);
    let left: Vec<_> = ran[0].1.iter().filter(|f| f.2.is_some()).collect();
    assert_eq!(left.len(), 1);
    assert_eq!(
        left[0].2.as_deref(),
        Some(options(&w, "\"stall_min\": 5").as_bytes())
    );
    w.to_perl = Some(AtomicUsize::new(0));
    w.same(&[("handed over".into(), steps.to_vec())]);
    assert_eq!(w.to_perl.as_ref().unwrap().load(Ordering::Relaxed), 1);
}

/// Saved values of odd forms: what is shown, what a reset and a migrate make of them.
#[test]
fn saved_values_of_every_form() {
    let mut w = World::new("set-saved");
    w.to_perl = Some(AtomicUsize::new(0));
    let odd = [
        "\"\"",
        "true",
        "false",
        "null",
        "\"on\"",
        "\"Off\"",
        "\"auto\"",
        "\"none\"",
        "5",
        "0",
        "1.5",
        "\"250000\"",
        "\"0x10\"",
        "[\"a\",\"b\"]",
        "[]",
        "[1,null]",
        "\"~/x\"",
        "\"/x\"",
        "\"caf\\u00e9 and a text that is longer than forty characters by some\"",
        "\"^x;HARD:y;main\"",
        "\"${user_config.x}\"",
        "\"a\\u0001b\"",
    ];
    let names = keys(&w);
    let mut all: Vec<Scenario> = Vec::new();
    for seed in 0..70u64 {
        let mut r = Rng(seed * 31 + 5);
        let mut o = Vec::new();
        for k in &names {
            if r.next(4) == 0 {
                o.push(format!("\"{k}\": {}", r.pick(&odd)));
            }
        }
        o.push("\"unknown_key\": 1".into());
        let one = r.pick(&names).clone();
        let two = r.pick(&names).clone();
        let mut env: Vec<(String, String)> = Vec::new();
        if r.next(3) == 0 {
            let name = format!("CLAUDE_PLUGIN_OPTION_{}", one.to_uppercase());
            env.push((name, r.pick(VALUES).to_string()));
        }
        let env: Vec<(&str, &str)> = env.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let steps = vec![
            saved(&w, &o.join(", ")),
            call_env(&["settings", "show"], b"", &env),
            call_env(&["settings", "show", "--json"], b"", &env),
            call(&[
                "settings",
                "show",
                "--tier",
                r.pick(&["common", "advanced", "all"]),
            ]),
            call(&[
                "settings",
                "show",
                "--handoff-root",
                "/f",
                "--keep-days",
                "3",
            ]),
            call(&["settings", "reset", &one]),
            call(&["settings", "reset", "--all"]),
            call(&["settings", "migrate"]),
            call(&["settings", "set", &format!("{two}={}", r.pick(VALUES))]),
            call(&["settings", "migrate", "--apply"]),
            call(&["settings", "reset", "--all", "--apply"]),
        ];
        all.push((format!("seed {seed}"), steps));
    }
    let ran = w.same(&all);
    let done = ran
        .iter()
        .flatten()
        .filter(|r| r.0.1.windows(10).any(|w| w == b"  backup: "));
    assert!(done.count() > 30);
    let over = w.to_perl.as_ref().unwrap().load(Ordering::Relaxed);
    // those whose saved or given pattern is Perl's to judge, not the odd forms
    assert!((1..=12).contains(&over), "{over} calls handed to Perl");
}

/// Numbers outside a key's limits in every form a number is read in, saved and given: what each was
/// clamped from.
#[test]
fn a_clamped_number_says_what_it_was() {
    let w = World::new("set-clamped");
    let forms = [
        "1e20",
        "\"1e20\"",
        "123456789012345678901234567890",
        "1e15",
        "1000000000000000",
        "1000000000000000.5",
        "18446744073709551615",
        "\" 1000000000000000 \"",
        "\"0xFFFFFFFFFF\"",
        "\"0b11111111111111111111111\"",
        "\"+99999999\"",
        "\"99999999.\"",
        "\".5\"",
        "-1e20",
        "-0.5",
        "\"1e999\"",
        "\"1e-6\"",
    ];
    let names = [
        "relaunch_quiet_s",
        "evidence_total_max_mb",
        "handoff_turn_max_tokens",
        "handoff_reuse_window_min",
        "watch_quota_mb",
    ];
    let mut all: Vec<Scenario> = Vec::new();
    for v in forms {
        let o: Vec<String> = names.iter().map(|k| format!("\"{k}\": {v}")).collect();
        let given: Vec<(String, &str)> = names
            .iter()
            .map(|k| {
                let name = format!("CLAUDE_PLUGIN_OPTION_{}", k.to_uppercase());
                (name, v.trim_matches('"'))
            })
            .collect();
        let env: Vec<(&str, &str)> = given.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let steps = vec![
            saved(&w, &o.join(", ")),
            call(&["settings", "show"]),
            call(&["settings", "show", "--json"]),
            saved(&w, ""),
            call_env(&["settings", "show"], b"", &env),
        ];
        all.push((v.to_string(), steps));
    }
    let ran = w.same(&all);
    let text = String::from_utf8_lossy(&ran[0][0].0.1);
    let want = "evidence_total_max_mb 500, clamped from 1e+20 (your settings.json; default 50)";
    assert!(text.contains(want), "{text}");
}

/// In a file that is not UTF-8 as a whole a value reads as Perl reads it: raw bytes beside an escape are
/// characters of their own. A program, a consent word and a protective entry are the same to both.
#[test]
fn a_file_that_is_not_utf8_reads_as_perl_reads_it() {
    let w = World::new("set-bytes");
    let of = |own: &[u8], more: &[u8]| {
        let t = options(&w, "@OWN@");
        let (a, b) = t.split_once("@OWN@").unwrap();
        let t = [a.as_bytes(), own, b.as_bytes()].concat();
        let x = b"\"model\": \"x";
        let at = t.windows(x.len()).position(|s| s == x).unwrap() + x.len();
        let t = [&t[..at], more, &t[at..]].concat();
        Step::File(SETTINGS.into(), t, 0o600)
    };
    let mut all: Vec<Scenario> = Vec::new();
    for (name, own, words) in [
        (
            "a program",
            &b"\"queue_cmd\": \"$D/caf\xc3\xa9\\u2603/q\""[..],
            &["set", "stall_min=7", "--apply"][..],
        ),
        (
            "a consent word",
            b"\"restart_on_update\": \"on\xc2\xa0\\u2003\", \"relaunch_auto\": \"on\xc2\xa0\\u2003\"",
            &["set", "summary_form=native", "--apply"],
        ),
        (
            "a protective entry",
            b"\"prune_protected_roots\": \"/tmp/x\xc2\xa0\\u2003\"",
            &["set", "prune_protected_roots=/tmp/x;/tmp/y", "--apply"],
        ),
        (
            "a member's name",
            b"\"k\xc3\xa9\\u2603\": 1, \"k\xe9\": 2, \"log_dir\": \"/l\xc3\xb6\\u00e9\"",
            &["reset", "log_dir", "--apply"],
        ),
    ] {
        for more in [&b"\xff"[..], b""] {
            let steps = vec![
                of(own, more),
                call(&["settings", "show"]),
                call(&["settings", "show", "--json"]),
                call(&["queue", "check"]),
                call(&[&["settings"][..], words].concat()),
                call(&["settings", "show"]),
            ];
            all.push((format!("{name} beside {more:?}"), steps));
        }
    }
    let ran = w.same(&all);
    let out = |i: usize, k: usize| String::from_utf8_lossy(&ran[i][k].0.1).into_owned();
    assert!(
        out(4, 3).contains("prune_protected_roots: looser, refused"),
        "{}",
        out(4, 3)
    );
    assert!(out(5, 3).contains("changed "), "{}", out(5, 3));
}

/// Settings files of every layout; NAME is the plugin's name.
const LAYOUTS: &[&str] = &[
    "{}",
    "{}\n",
    "{ }",
    "\n\t{\n\t}\n",
    "{\"a\":1}",
    "{\"a\": 1, \"b\": [1, {\"c\": \"}\"}]}\n",
    "{\n    \"a\": \"\\\"{\",\n    \"b\": 2\n}",
    "{\r\n  \"a\": 1\r\n}\r\n",
    "{\n\t\"pluginConfigs\": {}\n}\n",
    "{\n\t\"pluginConfigs\": {\n\t\t\"NAME@m\": {}\n\t}\n}\n",
    "{\"pluginConfigs\": {\"other@m\": {\"options\": {\"triggers\": 1}}}, \"z\": null}",
    "{\"pluginConfigs\":{\"NAME@m\":{\"options\":{}}}}",
    "{\"pluginConfigs\":{\"NAME@m\":{\"options\":{\"stall_min\":5}}}}",
    "{\"pluginConfigs\" :{\"NAME@m\" :{\"options\" :{ \"stall_min\" :5 , \"warn_ui\" :false }}}}",
    "{\n  \"pluginConfigs\": {\n    \"NAME@m\": {\n      \"options\": {\n        \"stall_min\": 5,\n        \"warn_ui\": false,\n        \"summary_form\": \"native\"\n      },\n      \"x\": 1\n    }\n  },\n  \"k\": \"caf\u{e9}\"\n}\n",
    "{\n  \"pluginConfigs\": {\r\n    \"NAME@m\": {\r\n      \"options\": {\r\n        \"warn_ui\": false\r\n      }\r\n    }\r\n  }\r\n}",
    "{\"pluginConfigs\":{\"NAME@m\":{\"options\":{\"warn_ui\":false,\"cooldown_ms\":1,\"stall_min\":9}}}}",
    "{\"pluginConfigs\":{\"NA\\u004dE@m\":{\"options\":{\"stall_min\":5}}}}",
    // refused ones
    "",
    "[]",
    "null",
    "{\"a\":1,}",
    "{\n  // a comment\n  \"a\": 1\n}",
    "{\"a\":1} x",
    "{\"pluginConfigs\":[]}",
    "{\"pluginConfigs\":null}",
    "{\"pluginConfigs\":{\"NAME@m\":[]}}",
    "{\"pluginConfigs\":{\"NAME@m\":{\"options\":[]}}}",
    "{\"pluginConfigs\":{\"NAME@m\":{\"options\":null}}}",
    "{\"pluginConfigs\":{},\"pluginConfigs\":{}}",
    "{\"pluginConfigs\":{\"NAME@m\":{},\"NAME@m\":{}}}",
    "{\"pluginConfigs\":{\"NAME@m\":{\"options\":{},\"options\":{}}}}",
    "{\"pluginConfigs\":{\"NAME@m\":{\"options\":{\"stall_min\":5,\"stall_min\":6}}}}",
    "{\"pluginConfigs\":{\"NAME@m\":{\"options\":{\"x\":5,\"x\":6}}}}",
    "{\"a\":1,\"a\":2}",
    "{\"pluginConfigs\":{\"NAME@m\":{},\"NAME@n\":{}}}",
    "{\"pluginConfigs\":{\"NAME\":{\"options\":{\"stall_min\":5}}}}",
];

fn layouts(w: &World) -> Vec<Vec<u8>> {
    let mut all: Vec<Vec<u8>> = Vec::new();
    for l in LAYOUTS {
        let l = l.replace("NAME", &w.brand()).replace("NA\\u004dE", &{
            let b = w.brand();
            format!("\\u00{:02x}{}", b.as_bytes()[0], &b[1..])
        });
        // the plugin's key is known from enabledPlugins where the file has none
        if l.starts_with('{') && l.ends_with('}') && !l.contains("pluginConfigs") && l.len() > 4 {
            let more = format!(
                "{},\"enabledPlugins\":{{\"{}@mk\":true}}}}",
                &l[..l.len() - 1],
                w.brand()
            );
            all.push(more.into_bytes());
        }
        all.push(l.into_bytes());
    }
    // bytes that are no UTF-8
    let odd = format!(
        "{{\"k\":\"\u{0}\",\"pluginConfigs\":{{\"{}@m\":{{}}}}}}",
        w.brand()
    );
    all.push(odd.bytes().map(|b| if b == 0 { 0xff } else { b }).collect());
    all
}

#[test]
fn the_writer_over_files_of_every_layout() {
    let w = World::new("set-layouts");
    let mut all: Vec<Scenario> = Vec::new();
    for (i, l) in layouts(&w).iter().enumerate() {
        for (name, words) in [
            (
                "set",
                &["set", "stall_min=7", "summary_form=native", "warn_ui=false"][..],
            ),
            (
                "back",
                &["set", "stall_min=60", "log_dir=/l\u{f6}g \"x\"", "warn_ui="],
            ),
            ("reset", &["reset", "stall_min", "warn_ui"]),
            ("all", &["reset", "--all"]),
            ("migrate", &["migrate"]),
        ] {
            let dry = [&["settings"][..], words].concat();
            let apply = [&dry[..], &["--apply"]].concat();
            let mode = [0o600, 0o644, 0o640][i % 3];
            let put = Step::File(SETTINGS.into(), l.clone(), mode);
            let steps = vec![
                put,
                call(&dry),
                call(&apply),
                call(&apply),
                call(&["settings", "show"]),
            ];
            all.push((format!("layout {i} {name}"), steps));
        }
    }
    let ran = w.same(&all);
    let wrote = ran.iter().filter(|r| {
        r[1].1
            .iter()
            .any(|(p, ..)| p.to_str().unwrap().ends_with(".bak"))
    });
    let refused = ran.iter().filter(|r| r[1].0.0 == 3);
    assert!(wrote.count() > 25 && refused.count() > 40);
}

/// What the writer never does: a consent key, a looser protective one, a changed or a shared file,
/// another folder's file; and a write that fails leaves the file as it was.
#[test]
fn refusals_leave_the_file_as_it_was() {
    let w = World::new("set-refusals");
    let own = "\"stall_min\": 5, \"prod_patterns\": \"live;eu\", \"resume_proceed\": \"false\", \"protected_branches\": \"\"";
    let base = || saved(&w, own);
    let set = ["settings", "set", "stall_min=7"];
    let apply = ["settings", "set", "stall_min=7", "--apply"];
    let mut all: Vec<Scenario> = Vec::new();
    let mut add = |name: &str, steps: Vec<Step>| all.push((name.into(), steps));
    let sha = {
        let d = fresh_dir("set-sha");
        let ran = w.run(steps::Who::Perl, &d, &[base(), call(&set)]);
        let out = String::from_utf8(ran[0].0.1.clone()).unwrap();
        let at = out.find("--plan ").unwrap() + 7;
        out[at..at + 12].to_string()
    };
    let plan = [&apply[..], &["--plan", &sha]].concat();
    add("the plan's hash", vec![base(), call(&plan)]);
    add(
        "a changed file",
        vec![
            base(),
            Step::More(SETTINGS.into(), b"\n".to_vec()),
            call(&plan),
        ],
    );
    add(
        "no hash",
        vec![base(), call(&[&apply[..], &["--plan", ""]].concat())],
    );
    for (name, value) in [
        ("RACE", "{\"other\":1}"),
        ("RACE", ""),
        ("FAIL", "write"),
        ("FAIL", "backup"),
        ("FAIL", "x"),
    ] {
        let env = [(&format!("STORE_TEST_SETTINGS_{name}")[..], value)];
        add(
            &format!("{name} {value}"),
            vec![base(), call_env(&apply, b"", &env)],
        );
    }
    for words in [
        &["set", "relaunch_auto=off", "stall_min=7"][..],
        &[
            "set",
            "queue_cmd=~/bin/q's",
            "repo_roots=x",
            "restart_on_update=",
        ],
        &["set", "unattended_prod_reads=true"],
        &["reset", "relaunch_allow", "stall_min"],
        &["set", "prod_patterns=live"],
        &["set", "prod_patterns=eu;live;us"],
        &["set", "prod_patterns="],
        &["reset", "prod_patterns"],
        &["reset", "protected_branches"],
        &["set", "resume_proceed=true"],
        &["set", "resume_proceed=auto", "stall_min=1"],
        &["set", "resume_proceed=confirm"],
        &["reset", "resume_proceed"],
        &["set", "stall_min=x", "cooldown_ms=-1", "prod_patterns=x"],
    ] {
        let words = [&["settings"][..], words, &["--apply"]].concat();
        add(&words.join(" "), vec![base(), call(&words)]);
    }
    let words = ["settings", "reset", "--all", "--apply"];
    add(
        "consent saved",
        vec![
            saved(&w, "\"relaunch_auto\": \"On\", \"watcher\": \"shadow\""),
            call(&["settings", "migrate"]),
            call(&["settings", "migrate", "--apply"]),
            call(&words),
        ],
    );
    add(
        "consent alone",
        vec![
            saved(&w, "\"unattended_prod_reads\": \"allow\""),
            call(&["settings", "migrate", "--apply"]),
        ],
    );
    // where the file is, and what it is
    add(
        "no file",
        vec![
            call(&apply),
            call(&words),
            call(&["settings", "reset", "stall_min"]),
            call(&["settings", "show"]),
        ],
    );
    add(
        "a folder",
        vec![
            Step::Dir(SETTINGS.into(), 0o700),
            call(&apply),
            call(&["settings", "show"]),
        ],
    );
    add(
        "unreadable",
        vec![
            Step::File(SETTINGS.into(), options(&w, own).into(), 0),
            call(&apply),
            call(&["settings", "show", "--json"]),
        ],
    );
    add(
        "a dangling link",
        vec![Step::Link(SETTINGS.into(), "$D/none".into()), call(&apply)],
    );
    add(
        "a link",
        vec![
            file("x/real.json", options(&w, own)),
            Step::Link(SETTINGS.into(), "$D/x/real.json".into()),
            call(&apply),
        ],
    );
    add(
        "a hard link",
        vec![
            base(),
            Step::Hard("home/second.json".into(), SETTINGS.into()),
            call(&set),
            call(&apply),
        ],
    );
    add(
        "a folder that cannot be written",
        vec![
            base(),
            Step::Dir("home/.claude".into(), 0o500),
            call(&apply),
        ],
    );
    let other = options(&w, own);
    for env in [
        &[("CLAUDE_CONFIG_DIR", "$D/cfg")][..],
        &[("CLAUDE_CONFIG_DIR", concat!("$D/", "home/.claude"))],
        &[("CLAUDE_CONFIG_DIR", "~/.claude/")],
        &[
            ("CLAUDE_PLUGIN_ROOT", "$D/loaded"),
            ("CLAUDE_PLUGIN_DATA", ""),
        ],
    ] {
        let steps = vec![
            base(),
            file("cfg/settings.json", &other),
            call_env(&apply, b"", env),
            call_env(&["settings", "show"], b"", env),
            call_env(&["settings", "show", "--json"], b"", env),
        ];
        add(&format!("{env:?}"), steps);
    }
    // two backups in one second: the second gets a number
    add(
        "twice",
        vec![
            base(),
            call(&apply),
            call(&["settings", "set", "stall_min=8", "--apply"]),
        ],
    );
    // the clamp's notes
    for words in [
        &["set", "native_window_tokens=200000"][..],
        &["set", "compact_target_tokens=700000", "--apply"],
        &["set", "compact_soft_max_tokens=300000"],
        &[
            "set",
            "native_window_tokens=1000000",
            "compact_target_tokens=950000",
        ],
        &["set", "triggers=false", "compact_target_tokens=700000"],
        &["set", "handoff_turn=false", "native_window_tokens=250000"],
        &["reset", "compact_target_tokens"],
    ] {
        let own = "\"compact_target_tokens\": 650000";
        add(
            &words.join(" "),
            vec![saved(&w, own), call(&[&["settings"][..], words].concat())],
        );
    }
    w.same(&all);
}

#[test]
fn a_difference_is_found() {
    let w = World::new("set-self");
    let steps = |n: u8| {
        let v = format!("stall_min={n}");
        vec![saved(&w, ""), call(&["settings", "set", &v, "--apply"])]
    };
    let (p, n) = w.both(0, &steps(5));
    assert_eq!(differs(&steps(5), &n, &p), None);
    let (_, n) = w.both(0, &steps(6));
    assert!(differs(&steps(5), &n, &p).is_some());
}

#[test]
fn usage_errors() {
    let w = World::new("set-usage");
    let words: &[&[&str]] = &[
        &[],
        &["none"],
        &["show", "x"],
        &["show", "--tier", "some"],
        &["show", "--tier", ""],
        &["show", "--none", "1"],
        &["show", "--ticket-pattern", "x"],
        &["set"],
        &["set", "--all"],
        &["set", "stall_min"],
        &["set", "=5"],
        &["set", "stall-min=5"],
        &["set", "none=5"],
        &["set", "stall_min=5", "stall_min=6"],
        &["reset"],
        &["reset", "--all", "stall_min"],
        &["reset", "none"],
        &["reset", "stall_min", "stall_min"],
        &["reset", "stall_min=5"],
        &["migrate", "x"],
        &["migrate", "--all"],
        &["statusline"],
        &["statusline", "x"],
        &["statusline", "show", "x"],
        &["statusline", "show", "--none", "1"],
        &["statusline", "show", "--sid"],
        &["set", "stall_min=5", "--plan"],
    ];
    let of = |x: &&[&str]| {
        let words = [&["settings"][..], x].concat();
        (words.join(" "), vec![call(&words)])
    };
    w.same(&words.iter().map(of).collect::<Vec<_>>());
}

#[test]
fn the_status_line() {
    let w = World::new("set-line");
    let store = w.brand() + "-store";
    let commands: Vec<String> = [
        "\"~/bin/line.sh --token s3cret\"",
        "\"npx -y ccstatusline@latest\"",
        "\"npx -y other-line\"",
        "\"A=1 yarn dlx thing\"",
        "\"bash -c 'python3 /x/y.py | cat'\"",
        "\"node -e 'x' secret\"",
        "\"sh '/p/STORE' cache --stdin --bar\"",
        "\"/p/STORE cache --stdin\"",
        "\"/p/STORE  cached\"",
        "\"/p/STORE\\\" cache --bar\"",
        "\"[ ! -f x ] || sh /p/STORE cache --bars\"",
        "\"  \"",
        "\"caf\\u00e9/l\\u00efne\\u00a0x\"",
        "5",
        "null",
        "[]",
    ]
    .iter()
    .map(|c| c.replace("STORE", &store))
    .collect();
    let mut all: Vec<Scenario> = Vec::new();
    let show = ["settings", "statusline", "show"];
    let json = ["settings", "statusline", "show", "--json"];
    for (i, c) in commands.iter().enumerate() {
        let line = format!("{{\"statusLine\":{{\"type\":\"command\",\"command\":{c}}}}}");
        let at = [
            SETTINGS,
            "p/.claude/settings.json",
            "p/.claude/settings.local.json",
        ][i % 3];
        let env = [("CLAUDE_PROJECT_DIR", "$D/p")];
        all.push((
            c.clone(),
            vec![
                file(at, line),
                call_env(&show, b"", &env),
                call_env(&json, b"", &env),
            ],
        ));
    }
    for text in [
        "{\"statusLine\":\"x\"}",
        "{\"statusLine\":{\"type\":\"x\",\"command\":\"y\"}}",
        "[]",
        "{",
        "{}",
    ] {
        all.push((
            text.into(),
            vec![file(SETTINGS, text), call(&show), call(&json)],
        ));
    }
    let sid = steps::SID;
    let state = format!(
        "{{\"schema\":\"{}-cache-state/v1\",\"sid\":\"{sid}\",\"keep_warm\":{{\"warm_ping\":[{},1]}}}}",
        w.brand(),
        steps::NOW_S - 600
    );
    let own = format!("home/.local/state/{}", w.brand());
    all.push((
        "a session".into(),
        vec![
            call(&[&show[..], &["--sid", sid]].concat()),
            file(&format!("{own}/cache/{sid}.v1.json"), state),
            file(&format!("{own}/bin/{store}"), "#!/bin/sh\n"),
            call(&[&show[..], &["--sid", sid]].concat()),
            call(&[&json[..], &["--sid", sid]].concat()),
            call(&[&json[..], &["--sid", "a/b"]].concat()),
            call(&[&show[..], &["--sid", ""]].concat()),
        ],
    ));
    all.push((
        "no home".into(),
        vec![call_env(&show, b"", &[("HOME", "x")])],
    ));
    w.same(&all);
}
