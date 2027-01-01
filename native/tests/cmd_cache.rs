//! `cache` against its Perl twin: every form of its output over session states, status-line inputs and
//! transcripts drawn at random, then damaged files, the shared usage record and the usage errors.
#![cfg(unix)]

mod common;

use common::fresh_dir;
use common::steps::{
    self, NOW_S, Rng, SID, Scenario, Step, World, call, call_env, call_in, differs, file,
};
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};

fn state_path(w: &World) -> String {
    format!("home/.local/state/{}/cache/{SID}.v1.json", w.brand())
}

/// A state file with these fields besides its schema and session.
fn state(w: &World, fields: &str) -> String {
    let more = if fields.is_empty() { "" } else { "," };
    format!(
        "{{\"schema\":\"{}-cache-state/v1\",\"sid\":\"{SID}\"{more}{fields}}}\n",
        w.brand()
    )
}

/// One of these texts, `T` in it a time some seconds before now (or after it).
fn draw(r: &mut Rng, l: &[&str]) -> String {
    let t = r.pick(l).to_string();
    let ago = *r.pick(&[
        -90_000, -3700, -400, -30, -3, 0, 1, 4, 6, 59, 61, 140, 160, 299, 301, 700, 1500, 2990,
        3010, 3400, 3590, 3601, 3700, 7300, 90_000, 200_000,
    ]);
    let frac = *r.pick(&["", "", ".5", ".345", ".001"]);
    t.replace('T', &format!("{}{frac}", NOW_S - ago))
}

fn stamp(r: &mut Rng) -> String {
    let ago = *r.pick(&[
        -700, -4, 0, 5, 30, 299, 599, 601, 1500, 3500, 3599, 3601, 8000, 90_000,
    ]);
    let t = NOW_S - ago;
    let (h, m, s) = (t / 3600 % 24, t / 60 % 60, t % 60);
    let day = 21 + (t.div_euclid(86400) - NOW_S / 86400);
    let form = r.pick(&["Z", ".250Z", "+00:00", ""]);
    format!("2026-10-{day:02}T{h:02}:{m:02}:{s:02}{form}")
}

fn keep_warm(r: &mut Rng) -> String {
    let mut f = vec![
        draw(
            r,
            &[
                "\"started_at\":T",
                "\"started_at\":T",
                "\"started_at\":null",
                "\"x\":1",
            ],
        ),
        draw(
            r,
            &[
                "\"gap_start\":T",
                "\"gap_start\":T",
                "\"gap_start\":\"T\"",
                "\"y\":1",
            ],
        ),
        draw(r, &["\"warm_at\":T", "\"warm_at\":T", "\"warm_at\":null"]),
        draw(
            r,
            &[
                "\"n\":0",
                "\"n\":3",
                "\"n\":9",
                "\"n\":\"2\"",
                "\"n\":-1",
                "\"n\":null",
            ],
        ),
        draw(
            r,
            &[
                "\"hours\":6",
                "\"hours\":0.5",
                "\"hours\":24",
                "\"hours\":0",
                "\"hours\":null",
                "\"hours\":\"x\"",
            ],
        ),
        draw(r, &["\"last_at\":T", "\"last_at\":T", "\"z\":1"]),
    ];
    if r.next(3) == 0 {
        f.push(draw(
            r,
            &["\"ping_s\":600", "\"ping_s\":0.5", "\"ping_s\":3000"],
        ));
    }
    if r.next(3) == 0 {
        f.push(draw(r, &["\"next_at\":T"]));
    }
    if r.next(3) == 0 {
        f.push(draw(r, &["\"sent_at\":T"]));
    }
    if r.next(2) == 0 {
        f.push(draw(
            r,
            &[
                "\"warm_ping\":[T,1792580000]",
                "\"warm_ping\":[T]",
                "\"warm_ping\":[\"a\"]",
            ],
        ));
        f.push(draw(
            r,
            &["\"result\":\"warm\"", "\"result\":[]", "\"result\":5"],
        ));
    }
    if r.next(4) == 0 {
        f.push(draw(
            r,
            &["\"miss_ping\":[T,1792580500]", "\"miss_ping\":[T,null]"],
        ));
    }
    if r.next(3) == 0 {
        let why = r.pick(&[
            "no-jobs",
            "near-limit",
            "no-idle-path",
            "caf\u{e9}",
            "message",
        ]);
        let refused = r.pick(&["true", "false", "1", "null"]);
        let at = draw(r, &["T", "T", "null"]);
        f.push(format!(
            "\"stop\":{{\"why\":\"{why}\",\"pings\":2,\"at\":{at},\"refused\":{refused}}}"
        ));
    }
    format!("\"keep_warm\":{{{}}}", f.join(","))
}

fn transcript(r: &mut Rng) -> String {
    let mut t = String::from("{\"type\":\"user\"}\n");
    for _ in 0..1 + r.next(3) {
        let source = r.pick(&[
            "repl_main_thread",
            "repl_main_thread:x",
            "repl_main_threads",
            "agent",
        ]);
        let cache = r.pick(&[
            ",\"cacheControl\":[{\"value\":{\"ttl\":\"5m\"}},{\"value\":{\"ttl\":\"1h\"}}]",
            ",\"cacheControl\":[{\"value\":{\"ttl\":\"5m\"}}]",
            ",\"cacheControl\":[{\"value\":{\"type\":\"ephemeral\"}}]",
            ",\"cacheControl\":[7]",
            ",\"cacheControl\":[]",
            "",
        ]);
        let at = stamp(r);
        t.push_str(&format!(
            "{{\"type\":\"api-request\",\"querySource\":\"{source}\",\"timestamp\":\"{at}\"{cache}}}\n"
        ));
        t.push_str(r.pick(&[
            "",
            "{\"text\":\"\\\"api-request\\\"\"}\n",
            "{\"type\":\"api-request\",\n",
            "[\"api-request\"]\n",
        ]));
    }
    t
}

/// The calls a status line makes with this input: the object, the line, the meter in every look.
fn forms(stdin: Option<&str>, r: &mut Rng) -> Vec<Step> {
    let mut out = Vec::new();
    let mut one = |more: &[&str], env: &[(&str, &str)]| {
        let mut words = vec!["cache", "--sid", SID];
        if stdin.is_some() {
            words.push("--stdin");
        }
        words.extend(more);
        out.push(call_env(&words, stdin.unwrap_or("").as_bytes(), env));
    };
    one(&["--json"], &[]);
    one(&[], &[]);
    one(&["--bar"], &[]);
    let looks = [
        &["--bar", "--ascii", "--color", "never"][..],
        &["--bar", "--left", "--color", "always"],
        &["--bar", "--short"],
        &["--bar", "--ascii", "--left", "--short"],
    ];
    let envs = [
        &[][..],
        &[("NO_COLOR", "1")],
        &[("NO_COLOR", "")],
        &[("TERM", "dumb")],
        &[("LANG", "de_DE.ISO8859-1")],
        &[("LANG", "C"), ("LC_ALL", "en_US.utf8")],
        &[("COLUMNS", "59")],
        &[("COLUMNS", "60")],
        &[("COLUMNS", "0")],
        &[("COLUMNS", "x")],
    ];
    one(r.pick(&looks), r.pick(&envs));
    out
}

#[test]
fn what_it_shows_is_the_same() {
    let w = World::new("cache-shows");
    let mut all: Vec<Scenario> = Vec::new();
    for seed in 0..130u64 {
        let mut r = Rng(seed * 104_729 + 7);
        let mut steps = Vec::new();
        let mut fields = Vec::new();
        if r.next(4) > 0 {
            if r.next(3) > 0 {
                fields.push(keep_warm(&mut r));
            }
            if r.next(4) == 0 {
                fields.push(draw(&mut r, &["\"ended_at\":T", "\"ended_at\":null"]));
            }
            if r.next(3) == 0 {
                fields.push(draw(&mut r, &["\"compacted_at\":T"]));
            }
            if r.next(2) == 0 {
                fields.push("\"transcript\":\"$D/t.jsonl\"".into());
            }
            steps.push(file(&state_path(&w), state(&w, &fields.join(","))));
        }
        if r.next(3) > 0 {
            steps.push(file("t.jsonl", transcript(&mut r)));
        }
        let mut input = None;
        if r.next(3) > 0 {
            let mut f = vec![format!("\"session_id\":\"{SID}\"")];
            if r.next(4) > 0 {
                let ttl = r.pick(&["\"1h\"", "\"1h\"", "\"5m\"", "null", "\"2h\"", "60"]);
                let seen = r.pick(&["true", "true", "true", "false", "null", "0"]);
                let exp = draw(&mut r, &["T", "T", "T", "T", "\"T\"", "null"]);
                f.push(format!(
                    "\"prompt_cache\":{{\"ttl\":{ttl},\"caching_observed\":{seen},\"expires_at\":{exp}}}"
                ));
            }
            if r.next(2) == 0 {
                f.push("\"transcript_path\":\"$D/t.jsonl\"".into());
            }
            input = Some(format!("{{{}}}", f.join(",")));
        }
        steps.extend(forms(input.as_deref(), &mut r));
        all.push((format!("seed {seed}"), steps));
    }
    let ran = w.same(&all);
    let mut seen = BTreeSet::new();
    for r in &ran {
        let j = String::from_utf8_lossy(&r[0].0.1).into_owned();
        for key in ["state", "why", "source", "label"] {
            let from = j.find(&format!("\"{key}\":")).unwrap() + key.len() + 3;
            let word = j[from..].split([',', '}']).next().unwrap();
            seen.insert(format!("{key} {word}"));
        }
        for part in [
            "\"active\":true",
            "\"pending\":true",
            "\"optimistic\":true",
            "\"off\":\"",
        ] {
            if j.contains(part) {
                seen.insert(part.into());
            }
        }
    }
    for want in [
        "state \"warm\"",
        "state \"unknown\"",
        "why \"expired\"",
        "why \"compacted\"",
        "why \"fork-miss\"",
        "why \"caching-off\"",
        "why \"no-data\"",
        "source \"plugin\"",
        "source \"transcript\"",
        "source \"claude-code\"",
        "label \"compacted\"",
        "\"active\":true",
        "\"pending\":true",
        "\"optimistic\":true",
        "\"off\":\"",
    ] {
        assert!(seen.contains(want), "no case shows {want}: {seen:?}");
    }
}

/// A keep-warm ping that missed, and a compaction before, at and after it: only one after it makes the
/// state compacted.
#[test]
fn a_miss_from_before_a_compaction() {
    let w = World::new("cache-miss");
    let mut all: Vec<Scenario> = Vec::new();
    for at in [1, 0, -1] {
        let f = format!(
            "\"compacted_at\":{},\"keep_warm\":{{\"miss_ping\":[{},null]}}",
            NOW_S - 100 - at,
            NOW_S - 100
        );
        let steps = vec![
            file(&state_path(&w), state(&w, &f)),
            call(&["cache", "--sid", SID, "--json"]),
            call(&["cache", "--sid", SID]),
        ];
        all.push((format!("{at} s before the ping"), steps));
    }
    // whole numbers that one float stands for
    for (ping, at) in [(9_007_199_254_740_992_i64, 1), (9_007_199_254_740_993, -1)] {
        let f = format!(
            "\"compacted_at\":{},\"keep_warm\":{{\"miss_ping\":[{ping},null]}}",
            ping + at
        );
        let steps = vec![
            file(&state_path(&w), state(&w, &f)),
            call(&["cache", "--sid", SID, "--json"]),
        ];
        all.push((format!("{at} beside {ping}"), steps));
    }
    // an unsigned whole number: the request started at ...2209, after the compaction
    {
        let f = "\"compacted_at\":\"9223372036854772000\"";
        let input = format!(
            "{{\"session_id\":\"{SID}\",\"prompt_cache\":{{\"ttl\":\"1h\",\"expires_at\":\"9223372036854775809\"}}}}"
        );
        let steps = vec![
            file(&state_path(&w), state(&w, f)),
            call_in(
                &["cache", "--sid", SID, "--stdin", "--json"],
                input.as_bytes(),
            ),
        ];
        all.push(("past the signed numbers".into(), steps));
    }
    let why: Vec<bool> = w
        .same(&all)
        .iter()
        .map(|r| String::from_utf8_lossy(&r[0].0.1).contains("\"why\":\"compacted\""))
        .collect();
    assert_eq!(why, [false, false, true, true, false, false]);
}

#[test]
fn a_difference_is_found() {
    let w = World::new("cache-self");
    let steps = |n: u8| {
        let s = state(
            &w,
            &format!("\"compacted_at\":{NOW_S},\"keep_warm\":{{\"n\":{n}}}"),
        );
        vec![
            file(&state_path(&w), s),
            call(&["cache", "--sid", SID, "--json"]),
        ]
    };
    let (p, n) = w.both(0, &steps(1));
    assert_eq!(differs(&steps(1), &n, &p), None);
    let (_, n) = w.both(0, &steps(2));
    assert!(differs(&steps(1), &n, &p).unwrap().contains("\\\"n\\\":2"));
}

/// States, inputs and transcripts that cannot be read as such, and ids that do not agree.
#[test]
fn damaged_files_and_inputs() {
    let w = World::new("cache-damaged");
    let own = state_path(&w);
    let good = state(&w, &format!("\"compacted_at\":{NOW_S}"));
    let json = ["cache", "--sid", SID, "--json"];
    let big = format!("{}{}", good.trim_end(), " ".repeat(65536));
    let states: Vec<Vec<u8>> = vec![
        good.clone().into(),
        good.replace(SID, "0b5e7a10-1111-4222-8333-000000000000")
            .into(),
        good.replace("state/v1", "state/v2").into(),
        good.replace("\"sid\":", "\"id\":").into(),
        big.into(),
        b"{".to_vec(),
        b"[]".to_vec(),
        Vec::new(),
        b"\xff".to_vec(),
        state(&w, "\"keep_warm\":[],\"ended_at\":[1]").into(),
        state(&w, "\"keep_warm\":{},\"ended_at\":\"1792580000\"").into(),
        state(&w, "\"transcript\":\"t.jsonl\"").into(),
        state(&w, "\"transcript\":[]").into(),
        state(&w, "\"transcript\":\"$D\"").into(),
    ];
    let mut all: Vec<Scenario> = Vec::new();
    for (i, s) in states.iter().enumerate() {
        all.push((format!("state {i}"), vec![file(&own, s), call(&json)]));
    }
    all.push((
        "a folder".into(),
        vec![Step::Dir(own.clone(), 0o700), call(&json)],
    ));
    all.push((
        "unreadable".into(),
        vec![Step::File(own.clone(), good.clone().into(), 0), call(&json)],
    ));
    let xdg = [("XDG_STATE_HOME", "$D/xdg")];
    let there = own.replace("home/.local/state", "xdg");
    for env in [
        &xdg[..],
        &[("XDG_STATE_HOME", "xdg")],
        &[("HOME", "-unset-")],
        &[("HOME", "x")],
    ] {
        let steps = vec![file(&there, &good), call_env(&json, b"", env)];
        all.push((format!("{env:?}"), steps));
    }
    let inputs: Vec<Vec<u8>> = vec![
        b"{}".to_vec(),
        b"[]".to_vec(),
        b"".to_vec(),
        b"{".to_vec(),
        b"\xff{}".to_vec(),
        format!("{{\"session_id\":\"{SID}\"}}").into(),
        b"{\"session_id\":\"other\"}".to_vec(),
        b"{\"session_id\":12345}".to_vec(),
        b"{\"session_id\":null}".to_vec(),
        b"{\"session_id\":[1]}".to_vec(),
        b"{\"session_id\":true}".to_vec(),
        b"{\"session_id\":\"unknown\"}".to_vec(),
        // (an id that ends with a newline is no id here: PF-2; Perl's `$` takes it)
        b"{\"session_id\":\"caf\\u00e9\"}".to_vec(),
        format!("{{\"session_id\":\"{SID}\",\"prompt_cache\":[]}}").into(),
        format!("{{\"session_id\":\"{SID}\",\"prompt_cache\":{{\"expires_at\":1e30,\"ttl\":\"1h\"}}}}").into(),
        format!("{{\"session_id\":\"{SID}\",\"prompt_cache\":{{\"expires_at\":99999999999999999999,\"ttl\":\"1h\"}}}}").into(),
        format!("{{\"session_id\":\"{SID}\"}}{}", " ".repeat(1024 * 1024)).into(),
        format!("{{\"session_id\":\"{SID}\",\"x\":\"{}\"}}", "a".repeat(1_000_000)).into(),
    ];
    for (i, s) in inputs.iter().enumerate() {
        let sid = ["cache", "--sid", SID, "--stdin", "--json"];
        let none = ["cache", "--stdin", "--json"];
        let steps = vec![file(&own, &good), call_in(&sid, s), call_in(&none, s)];
        all.push((format!("input {i}"), steps));
    }
    // a transcript whose last main request is before the first part that is read, or before the second
    let row = "{\"type\":\"api-request\",\"querySource\":\"repl_main_thread\",\"timestamp\":\
               \"2026-10-21T11:00:00Z\",\"cacheControl\":[{\"value\":{\"ttl\":\"1h\"}}]}\n";
    for size in [100_000, 262_100, 300_000, 2_097_000, 2_200_000] {
        let t = format!("{row}{{\"x\":\"{}\"}}\n", "y".repeat(size));
        let s = state(&w, "\"transcript\":\"$D/t.jsonl\"");
        all.push((
            format!("transcript of {size}"),
            vec![file("t.jsonl", t), file(&own, s), call(&json)],
        ));
    }
    w.same(&all);
}

/// `--note-usage`: the shared record after each of a row of status lines.
#[test]
fn the_shared_usage_record() {
    let w = World::new("cache-usage");
    let limits = |l: &str| format!("{{\"session_id\":\"{SID}\",\"rate_limits\":{l}}}");
    let soon = NOW_S + 9000;
    let inputs = [
        limits(&format!(
            "{{\"five_hour\":{{\"used_percentage\":12.5,\"resets_at\":{soon}}},\"seven_day\":{{\"used_percentage\":3,\"resets_at\":{}}}}}",
            NOW_S + 86400
        )),
        limits(&format!(
            "{{\"five_hour\":{{\"used_percentage\":12.5,\"resets_at\":{soon}.7}}}}"
        )),
        limits(&format!(
            "{{\"five_hour\":{{\"used_percentage\":13,\"resets_at\":{soon}}},\"spend_limit\":{{\"used_percentage\":1}}}}"
        )),
        limits(
            "{\"five_hour\":{\"used_percentage\":\"x\"},\"Bad\":{\"used_percentage\":1},\"b\":[],\"seven_day\":{\"used_percentage\":1001}}",
        ),
        limits("{\"five_hour\":{\"used_percentage\":50,\"resets_at\":1892580712}}"),
        limits("[]"),
        limits("{}"),
        "{\"session_id\":\"unknown\",\"rate_limits\":{\"a\":{\"used_percentage\":1}}}".into(),
        "{\"session_id\":123456789012,\"rate_limits\":{\"a\":{\"used_percentage\":1}}}".into(),
        "{\"rate_limits\":{\"a\":{\"used_percentage\":1}}}".into(),
    ];
    let one = |i: &String, now: &str| {
        let words = ["cache", "--stdin", "--note-usage"];
        call_env(&words, i.as_bytes(), &[("STORE_TEST_NOW", now)])
    };
    let mut all: Vec<Scenario> = Vec::new();
    for (i, x) in inputs.iter().enumerate() {
        all.push((format!("one {i}"), vec![one(x, steps::NOW)]));
        for y in &inputs[..4] {
            let steps = vec![
                one(x, steps::NOW),
                one(y, "2026-10-21T14:05:40+03:00"),
                one(y, "2026-10-21T14:07:12+03:00"),
                one(x, "2026-10-21T17:07:12+03:00"),
                call(&["usage"]),
            ];
            all.push((format!("row {i}"), steps));
        }
    }
    // without the flag nothing is written, and nothing inside a git work tree is
    all.push((
        "no flag".into(),
        vec![call_in(&["cache", "--stdin"], inputs[0].as_bytes())],
    ));
    all.push((
        "a work tree".into(),
        vec![
            Step::Dir("home/.git".into(), 0o700),
            one(&inputs[0], steps::NOW),
        ],
    ));
    let ran = w.same(&all);
    let record = steps::left_file(&ran[0].last().unwrap().1, "/usage.v1.json");
    assert!(String::from_utf8_lossy(record).contains("statusline"));
}

#[test]
fn usage_errors() {
    let w = World::new("cache-args");
    let words: &[&[&str]] = &[
        &["cache"],
        &["cache", "x"],
        &["cache", "--"],
        &["cache", "--", "x"],
        &["cache", "--none"],
        &["cache", "--none", "1"],
        &["cache", "--root", "/x"],
        &["cache", "--bar", "--root", "/x"],
        &["cache", "--sid"],
        &["cache", "--sid", ""],
        &["cache", "--sid", "a/b", "--json"],
        &["cache", "--sid", "smoke", "--json"],
        &["cache", "--sid", "abc12345", "--color", "sometimes"],
        &["cache", "--sid", "abc12345", "--color", ""],
        &["cache", "--sid", "abc12345", "--color", "Always", "--bar"],
        &["cache", "--sid", "abc12345", "--color", "never", "--bar"],
        &["cache", "--sid", "abc12345", "--json=0"],
        &["cache", "--sid", "abc12345", "--json="],
        &["cache", "--sid", "abc12345", "--json=1", "--bar"],
        &["cache", "--bar=0", "x"],
        &["cache", "--bar", "x"],
    ];
    let all: Vec<Scenario> = words.iter().map(|x| (x.join(" "), vec![call(x)])).collect();
    w.same(&all);
}

/// A status line that closed its end: the meter ends without a word, in either helper.
#[test]
fn a_reader_that_is_gone() {
    let w = World::new("cache-pipe");
    let d = fresh_dir("cache-pipe");
    let input = format!(
        "{{\"session_id\":\"{SID}\",\"prompt_cache\":{{\"expires_at\":{},\"ttl\":\"1h\"}}}}",
        NOW_S + 900
    );
    let end = |native: bool, more: &[&str]| {
        let mut c = if native {
            Command::new(env!("CARGO_BIN_EXE_store"))
        } else {
            let mut c = Command::new("perl");
            c.arg(w.stage().join("helper/main.pl"));
            c
        };
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        c.args(["cache", "--stdin"])
            .args(more)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &d)
            .env("STORE_PLUGIN_ROOT", w.stage())
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", steps::NOW)
            .stdin(Stdio::piped())
            .stdout(writer)
            .stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        pipe.write_all(input.as_bytes()).unwrap();
        drop(pipe);
        let o = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        (o.status.code(), o.status.signal(), err)
    };
    for more in [&["--bar"][..], &["--json"], &[]] {
        assert_eq!(end(true, more), end(false, more), "{more:?}: native, perl");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
