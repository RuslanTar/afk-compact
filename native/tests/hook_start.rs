//! SessionStart against its Perl twin (plugin/helper/cmd/hook.pl on_SessionStart, session_compact): whole
//! calls through both helpers over the same files (common/twin.rs).
#![cfg(unix)]

mod common;

use common::twin::{Case, NOW_S, SID, STARTED, Step, Who, World, text};

const WAITS: &str = "home/.local/state/afk-compact/handoffs/.watch";
const PIDS: &str = "home/.local/state/afk-compact/handoffs/.sessions/by-pid";
const LOADS: &str = "home/.local/state/afk-compact/handoffs/.sessions/loads";
const CLASSIC: &str = ".classic.jsonl";
const N1: &str = "aaaa0001";
const N2: &str = "aaaa0002";

fn at(p: &str) -> String {
    format!("{WAITS}/{SID}{p}")
}

fn start(source: &str, more: &str) -> Step {
    let mut s = Step {
        args: vec!["hook".into(), "SessionStart".into()],
        stdin: format!("{{\"session_id\":\"{SID}\",\"source\":{source}{more}}}").into(),
        ..Step::default()
    };
    s.env
        .push(("STORE_TEST_MACHINE_ID", "TESTMACHINE01".into()));
    s
}

fn env(mut s: Step, k: &'static str, v: &str) -> Step {
    s.env.push((k, v.into()));
    s
}

fn world(tag: &str) -> World {
    let mut w = World::new(tag);
    w.drawn = true;
    w
}

fn ago(s: f64) -> String {
    let t = ((NOW_S - s) as i64 % 86400 + 3 * 3600) % 86400;
    format!(
        "2026-10-21T{:02}:{:02}:{:02}+03:00",
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

/// The cross-session pass has looked at every folder already: it has nothing to do.
fn scanned(c: Case) -> Case {
    let plugin = common::twin::repo().join("plugin/.claude-plugin/plugin.json");
    let plugin = std::fs::read_to_string(plugin).unwrap();
    let at = plugin.split("\"version\"").nth(1).unwrap();
    let version = at.split('"').nth(1).unwrap();
    let body = format!("{{\"v\":1,\"plugin_version\":\"{version}\",\"done\":true}}\n");
    c.file(&format!("{WAITS}/.orphans/.fullscan"), body)
}

fn own_key() -> String {
    format!("{}-1792497912", std::process::id())
}

#[test]
fn starts() {
    let w = world("startev");
    let c = Case::new;
    let mut all = Vec::new();
    for src in [
        "\"startup\"",
        "\"resume\"",
        "\"clear\"",
        "\"fork\"",
        "\"x\"",
        "null",
        "[\"clear\"]",
        "\"clear\\n\"",
    ] {
        let s = start(src, ",\"cwd\":\"/\",\"transcript_path\":\"/a/t.jsonl\"");
        all.push(c(src).step(s.clone()).step(s.clone()));
        let ended = format!("{PIDS}/{}.ended-11111111.json", own_key());
        let body = "{\"session_id\":\"11111111-2222\",\"reason\":\"clear\",\"ts\":\"2026-10-21T14:00:00+03:00\"}";
        all.push(
            c(&format!("{src} after a clear"))
                .file(&ended, body)
                .step(s),
        );
    }
    for (n, more) in [
        (
            "temp pad",
            ",\"scratchpad_dir\":\"/private/tmp/claude/x\"".to_string(),
        ),
        ("other pad", ",\"scratchpad_dir\":\"/opt/x/../y\"".into()),
        ("dotted pad", ",\"scratchpad_dir\":\"/tmp/../etc\"".into()),
        ("relative pad", ",\"scratchpad_dir\":\"tmp/x\"".into()),
        ("agent", ",\"agent_id\":\"a1\"".into()),
        ("cwd", format!(",\"cwd\":\"{}\"", w.at("x"))),
        ("odd cwd", ",\"cwd\":[1]".into()),
    ] {
        all.push(c(n).dir("x").step(start("\"startup\"", &more)));
    }
    // the version seen last, in this plugin's data folder beside another's
    let data = |d: &str| w.at(&format!("home/.claude/plugins/data/{d}"));
    let last = "home/.claude/plugins/data/afk-compact-inline/last-version";
    for (n, d, old, exec) in [
        (
            "version new",
            data("codex"),
            Some("2.1.299\n"),
            "/v/2.1.300",
        ),
        (
            "version same",
            data("codex"),
            Some(" 2.1.300 \n"),
            "/v/2.1.300",
        ),
        (
            "version first",
            data("afk-compact-inline"),
            None,
            "/v/2.1.300",
        ),
        ("version empty", data("codex/"), Some(""), "/v/2.1.300"),
        ("version none", data("codex"), Some("2.1.299"), "/v/claude"),
        ("version elsewhere", w.at("x/data"), None, "/v/2.1.300"),
        ("version dots", data("../data/codex"), None, "/v/2.1.300"),
    ] {
        let s = env(start("\"startup\"", ""), "CLAUDE_PLUGIN_DATA", &d);
        let s = env(s, "CLAUDE_CODE_EXECPATH", exec);
        let k = old.iter().fold(c(n), |k, o| k.file(last, o));
        all.push(k.step(s));
    }
    // what waits for a resumed session, and the records of its earlier processes
    all.push(
        c("resumed")
            .file(
                &at("/resume-pending.json"),
                format!("{{\"v\":1,\"nonce\":\"{N1}\",\"sid\":\"{SID}\"}}\n"),
            )
            .file(&at("/mod-alive.json"), "{}")
            .file(
                &format!("{PIDS}/999999-1792400000.live-{}.json", &SID[..8]),
                format!(
                    "{{\"session_id\":\"{SID}\",\"host\":\"h\",\"ts\":\"{}\"}}",
                    ago(900.0)
                ),
            )
            .step(start("\"resume\"", "")),
    );
    let s = env(
        start("\"startup\"", ""),
        "CLAUDE_PLUGIN_OPTION_LOG_DIR",
        "relative/dir",
    );
    all.push(c("relative").step(s));
    let s = env(
        start("\"startup\"", ""),
        "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT",
        &w.at("x/.planning/r"),
    );
    all.push(c("in planning").dir("x/.planning").step(s));
    let s = env(
        start("\"startup\"", ""),
        "CLAUDE_PLUGIN_OPTION_RULINGS_PAGES",
        "true",
    );
    all.push(c("pages on").step(s));
    let all: Vec<Case> = all.into_iter().map(scanned).collect();
    let ran = w.same(&all);
    let hints = ran
        .iter()
        .filter(|r| text(&r[0].1, CLASSIC).contains("version_hint"));
    assert_eq!(hints.count(), 1);
    assert!(text(&ran[0][0].1, "/.sessions/loads/").is_empty());
    let load = |r: &common::twin::Ran| {
        let l = r[0]
            .1
            .iter()
            .filter(|f| f.0.to_str().unwrap().contains("/loads/1792580712_"));
        l.count()
    };
    assert_eq!(load(&ran[0]), 1);
}

/// The start time of Claude Code's process, read through the real walk: a start reads it itself, for the
/// session's record may be an earlier process's with the same pid; every other event takes the record's.
#[test]
fn the_start_time_of_the_process() {
    let w = world("startpid");
    let real = |s: Step| {
        let s = env(s, "STORE_TEST_CLAUDE_PID", "");
        env(s, "CLAUDE_PID", &std::process::id().to_string())
    };
    let old = format!(
        "{{\"pid\":{},\"pid_lstart\":\"Mon Jan 5 10:00:00 2026\",\"source\":\"startup\",\"ts\":\"2026-01-05T10:00:00+03:00\"}}\n",
        std::process::id()
    );
    let alive = at("/classic-alive.json");
    let c = |n: &str| scanned(Case::new(n)).file(&alive, &old);
    let mut stop = by_perl("Stop", "");
    stop.perl = false;
    let stop = env(stop, "STORE_TEST_STOP_BUDGET_MS", "60000");
    let all = [
        c("resume").step(real(start("\"resume\"", ""))),
        c("a page").step(real(Step {
            args: ["hook", "SessionStart", "--page", "1"]
                .map(String::from)
                .into(),
            ..start("\"clear\"", "")
        })),
        c("a Stop").step(real(env(stop, "STORE_TEST_WATCH_MIN_MS", "60000"))),
    ];
    let ran = w.same(&all);
    let record = text(&ran[0][0].1, "/classic-alive.json");
    assert!(
        record.contains("\"pid_lstart\"") && !record.contains("Jan 5"),
        "{record}"
    );
}

/// The folder of load records: kept, pruned, moved aside and drained.
#[test]
fn load_records() {
    let w = world("startload");
    let now = NOW_S as i64;
    let me = std::process::id();
    let rec = |c: Case, dir: &str, age: i64, pid: u32, v: &str, tag: &str, machine: &str| {
        let host = "{\"v\":1,\"host\":\"h\",\"machine\":\"";
        c.file(
            &format!("{dir}/{}_{pid}-1792400000_{v}_{tag}.json", now - age),
            format!("{host}{machine}\"}}\n"),
        )
    };
    const OWN: &str = "aaaaaaaaaaaaaaaa";
    let many = |mut c: Case, dir: &str| {
        for i in 0..12u32 {
            let v = format!("0.1.{}", i / 4);
            let tag = if i % 2 == 0 { "0000000a" } else { "0000000b" };
            c = rec(
                c,
                dir,
                i64::from(i) * 86400,
                900_000 + i,
                &v,
                tag,
                if i % 3 == 0 { OWN } else { "bb" },
            );
        }
        c = rec(c, dir, -5000, 900_100, "0.9.0", "0000000a", OWN);
        c = rec(c, dir, 20 * 86400, me, "0.0.9", "0000000c", OWN);
        c.file(&format!("{dir}/odd_name.json"), "{}")
    };
    let go = || start("\"startup\"", ",\"cwd\":\"/\"");
    let small = |s: Step| {
        let s = env(s, "STORE_TEST_LOADS_GROUPS", "2");
        env(s, "STORE_TEST_LOADS_KEEP", "3")
    };
    let mut all = vec![
        many(Case::new("many"), LOADS).step(go()),
        many(Case::new("small"), LOADS).step(small(go())),
        many(Case::new("few reads"), LOADS).step(env(small(go()), "STORE_TEST_LOADS_READS", "2")),
        many(Case::new("one unlink"), LOADS).step(env(
            small(go()),
            "STORE_TEST_LOADS_BATCH",
            "500",
        )),
    ];
    let aside = format!("{LOADS}-drop/{}-77", now - 86400);
    let drained = |n: &str| many(Case::new(n), &aside);
    all.push(drained("drain").step(go()));
    all.push(drained("drain in parts").step(env(small(go()), "STORE_TEST_LOADS_BATCH", "20")));
    all.push(many(drained("drain and prune"), LOADS).step(small(go())));
    all.push(
        drained("locked")
            .file(&format!("{LOADS}-drop/.lock"), "1\n")
            .step(go()),
    );
    // the process records of two sessions that ended long ago, one with a stash
    let host = std::process::Command::new("hostname").output().unwrap();
    let host = String::from_utf8(host.stdout).unwrap();
    let mut live = Case::new("process records");
    for (sid8, s) in [("33333333", "33333333-1111"), ("44444444", "44444444-1111")] {
        for i in 0..5 {
            let ms = if i % 2 == 0 { ".123" } else { "" };
            let ts = format!("2026-10-{:02}T14:00:00{ms}+03:00", 3 + i);
            let h = host.trim();
            let body = format!("{{\"session_id\":\"{s}\",\"host\":\"{h}\",\"ts\":\"{ts}\"}}");
            let f = format!("{PIDS}/99999{i}-179000000{i}");
            live = live.file(&format!("{f}.live-{sid8}.json"), &body);
            live = live.file(&format!("{f}.ended-{sid8}.json"), &body);
        }
    }
    let stash = format!("{WAITS}/44444444-1111/pending/abcdef.post.md");
    all.push(live.file(&stash, "x").step(go()));
    let all: Vec<Case> = all.into_iter().map(scanned).collect();
    let ran = w.same(&all);
    let records = |sid8: &str| {
        let l = &ran.last().unwrap()[0].1;
        let end = format!("{sid8}.json");
        l.iter()
            .filter(|f| f.0.to_str().unwrap().ends_with(&end))
            .count()
    };
    assert_eq!(records("44444444"), 10);
    assert!(records("33333333") < 10, "{}", records("33333333"));
    let left = |i: usize| {
        let l = ran[i][0]
            .1
            .iter()
            .filter(|f| f.0.to_str().unwrap().contains("/loads/"));
        l.count()
    };
    assert!(
        left(1) < left(0) && left(2) >= left(1),
        "{} {} {}",
        left(0),
        left(1),
        left(2)
    );
}

/// A dispatch record of the session.
fn rec(c: Case, nonce: &str, s_ago: f64, more: &str) -> Case {
    let body = format!(
        "{{\"v\":1,\"nonce\":\"{nonce}\",\"session_id\":\"{SID}\",\"cc_version\":\"2.1.300\",\"pid\":{},\"pid_lstart\":\"{STARTED}\",\
         \"ts\":\"{}\",{more}}}\n",
        std::process::id(),
        ago(s_ago)
    );
    c.file(&at(&format!("/dispatch/{nonce}.json")), body)
}

const CLASSIC_REC: &str = "\"agent_id\":null,\"channel\":\"classic\",\"trigger\":\"auto\",\"resume_pref\":\"sessionstart\",\"midturn\":false,\"tags\":[]";

#[test]
fn after_a_compaction() {
    let w = world("startcomp");
    let c = Case::new;
    let go = |more: &str| start("\"compact\"", &format!(",\"cwd\":\"{}\"{more}", w.at("x")));
    let base = |n: &str| c(n).dir("x");
    let of = |a: &str, b: &str| CLASSIC_REC.replace(a, b);
    let mut all = vec![
        base("no record").step(go("")).step(go("")),
        base("no record, auto").step(go(",\"trigger\":\"auto\"")),
        rec(base("classic"), N1, 5.0, CLASSIC_REC)
            .step(go(""))
            .step(go("")),
        rec(base("manual"), N1, 5.0, &of("auto", "manual")).step(go("")),
        rec(
            base("midturn"),
            N1,
            5.0,
            &of("\"midturn\":false", "\"midturn\":true"),
        )
        .step(go("")),
        rec(
            base("mod"),
            N1,
            5.0,
            &of(
                "\"resume_pref\":\"sessionstart\"",
                "\"resume_pref\":\"prompt.context\"",
            ),
        )
        .step(go("")),
        rec(
            base("agent's"),
            N1,
            5.0,
            &of("\"agent_id\":null", "\"agent_id\":\"a1\""),
        )
        .step(go("")),
        rec(base("agent payload"), N1, 5.0, CLASSIC_REC).step(go(",\"agent_id\":\"a1\"")),
        rec(base("old"), N1, 700.0, CLASSIC_REC).step(go("")),
        rec(base("precompute"), N1, 5.0, &of("auto", "precompute")).step(go("")),
        rec(
            rec(base("two"), N1, 50.0, CLASSIC_REC),
            N2,
            5.0,
            CLASSIC_REC,
        )
        .step(go(""))
        .step(go("")),
        rec(base("claimed"), N1, 5.0, CLASSIC_REC)
            .file(&at(&format!("/resume-claimed/{N1}")), "prompt.context\n")
            .step(go("")),
    ];
    let one = |n: &str| rec(base(n), N1, 5.0, CLASSIC_REC);
    let slot = |n: usize| {
        let t: Vec<String> = (0..n)
            .map(|i| format!("{{\"id\":\"b{i}\",\"type\":\"shell\",\"status\":\"running\",\"output_path\":\"/tmp/caf\u{e9}/{i}\"}}"))
            .collect();
        format!(
            "{{\"v\":1,\"ts\":\"{}\",\"seq\":1,\"tasks\":[{}],\"crons\":[]}}\n",
            ago(60.0),
            t.join(",")
        )
    };
    all.extend([
        one("tasks")
            .file(&at("/bg/slot-0.json"), slot(3))
            .step(go("")),
        one("many tasks")
            .file(&at("/bg/slot-0.json"), slot(300))
            .step(go("")),
        one("auto mode")
            .file(
                &at("/restart-mode.json"),
                "{\"v\":1,\"stop_mode\":\"auto\"}",
            )
            .step(go("")),
        one("a script reads").step(env(go(""), "CLAUDE_CODE_ENTRYPOINT", "sdk-cli")),
        one("a person reads").step(env(go(""), "CLAUDE_CODE_ENTRYPOINT", "cli")),
        one("headless")
            .file(&at(".jsonl"), "{\"ev\":\"headless\"}\n")
            .step(go("")),
        one("prod").step(env(
            go(""),
            "CLAUDE_PLUGIN_OPTION_UNATTENDED_PROD_READS",
            "allow",
        )),
    ]);
    for (n, note) in [
        ("pages", None),
        ("pages, unknown", Some("{\"unknown\":true}")),
        ("pages, own", Some("{\"own\":true}")),
        ("pages, a parent", Some("{\"parent\":\"11111111-2222\"}")),
    ] {
        let s = env(go(""), "CLAUDE_PLUGIN_OPTION_RULINGS_PAGES", "true");
        let k = one(n).file(&at("/bg/slot-0.json"), slot(300));
        let k = note
            .iter()
            .fold(k, |k, b| k.file(&at("/rulings/parent.json"), b));
        all.push(k.clone().step(s.clone()));
        let fork = "{\"previous_session_id\":\"unknown\",\"lineage_reason\":\"fork\"}";
        let f = format!("home/.local/state/afk-compact/handoffs/.sessions/{SID}.lineage.json");
        all.push(k.file(&f, fork).step(s));
    }
    // Claude Code's own form
    let native = of("\"tags\":[]", "\"tags\":[\"native\"]");
    let nat = |n: &str| rec(base(n), N1, 5.0, &native).file(&at("/bg/slot-0.json"), slot(8));
    let copy = "home/.local/state/afk-compact/handoffs/general/general/compact/2026-10-21_13-00-00_0b5e7a10_c1-bbbb00.md";
    let front = |more: &str| {
        format!(
            "---\nsession_id: {SID}\nactor: main\ndate: 2026-10-21 13:00 +0300\nnonce: bbbb0001\n{more}---\nText.\n"
        )
    };
    all.extend([
        nat("native").step(go("")).step(go("")),
        rec(
            base("native, nothing to say"),
            N1,
            5.0,
            &native.replace("auto", "manual"),
        )
        .step(go("")),
        nat("native, a copy").file(copy, front("")).step(go("")),
        nat("native, a pointer")
            .file(
                copy,
                front("summary_text: not saved\ntranscript_path: /a/t.jsonl\n"),
            )
            .step(go("")),
        nat("native agent").step(go(",\"agent_id\":\"a1\"")),
        rec(
            base("native mod"),
            N1,
            5.0,
            &native
                .replace("classic", "mod-hook")
                .replace("sessionstart", "prompt.context"),
        )
        .step(go("")),
        rec(
            base("native precompute"),
            N1,
            5.0,
            &native.replace("auto", "precompute"),
        )
        .step(go("")),
        rec(
            nat("native two"),
            N2,
            3.0,
            &native.replace("\"agent_id\":null", "\"agent_id\":\"a1\""),
        )
        .step(go("")),
        rec(base("native old"), N1, 900.0, &native).step(go("")),
    ]);
    for form in ["native", "native-plus"] {
        let s = env(
            go(",\"trigger\":\"auto\""),
            "CLAUDE_PLUGIN_OPTION_SUMMARY_FORM",
            form,
        );
        all.push(base(form).step(s.clone()));
        all.push(one(&format!("{form}, own record")).step(s));
    }
    let all: Vec<Case> = all.into_iter().map(scanned).collect();
    let ran = w.same(&all);
    let said = |r: &common::twin::Ran| String::from_utf8_lossy(&r[0].0.1).into_owned();
    let blocks = ran
        .iter()
        .filter(|r| said(r).contains("hookSpecificOutput"))
        .count();
    let facts = ran
        .iter()
        .filter(|r| said(r).contains("facts only"))
        .count();
    assert!(blocks > 20 && facts > 3, "{blocks} {facts}");
    let of = |n: &str| all.iter().position(|c| c.name == n).unwrap();
    assert!(said(&ran[of("native")]).contains("more"));
    assert!(ran[of("classic")][1].0.1.is_empty());
}

/// A step Perl makes on both sides, for the next one.
fn by_perl(event: &str, fields: &str) -> Step {
    let mut s = start("\"x\"", "");
    s.args = vec!["hook".into(), event.into()];
    s.stdin = format!("{{\"session_id\":\"{SID}\"{fields}}}").into();
    s.perl = true;
    s
}

fn compacted(w: &World, nonce: &str, sid: &str) -> Step {
    let text = format!(
        "\u{27ea}afk-compact v1 n={nonce} s=main\u{27eb}\\n# X\\n## Resume here\\nStatus: in-progress\\n## User constraints\\nnone\\n\
         ## Next steps\\n1. Go \u{b7} todo\\n\u{27ea}/afk-compact n={nonce}\u{27eb}\\n"
    );
    let mut s = by_perl("PostCompact", "");
    s.stdin = format!(
        "{{\"session_id\":\"{sid}\",\"trigger\":\"auto\",\"cwd\":\"{}\",\"transcript_path\":\"{}\",\"compact_summary\":\"{text}\"}}",
        w.at("x"),
        w.at("x/p/s.jsonl")
    )
    .into();
    s
}

fn boundary(s_ago: f64) -> Vec<u8> {
    format!(
        "{{\"type\":\"system\",\"subtype\":\"compact_boundary\",\"uuid\":\"u1\",\"isSidechain\":false,\"timestamp\":\"{}\",\
         \"compactMetadata\":{{\"trigger\":\"auto\",\"preTokens\":1000,\"postTokens\":90}}}}\n",
        ago(s_ago)
    )
    .into()
}

/// Another session that ended with a stash.
fn others(w: &World, c: Case) -> Case {
    const B: &str = "22222222-1111-4222-8333-444455556666";
    let body = format!(
        "{{\"v\":1,\"nonce\":\"{N1}\",\"session_id\":\"{B}\",\"cc_version\":\"2.1.300\",\"pid\":7,\"ts\":\"{}\",{CLASSIC_REC}}}\n",
        ago(5.0)
    );
    let f = format!("{PIDS}/999999-1792400000");
    let live = format!(
        "{{\"session_id\":\"{B}\",\"reason\":\"logout\",\"ts\":\"{}\"}}",
        ago(1.0)
    );
    c.file(&format!("{WAITS}/{B}/dispatch/{N1}.json"), body)
        .file(&format!("{f}.live-22222222.json"), &live)
        .file(&format!("{f}.ended-22222222.json"), &live)
        .step(compacted(w, N1, B))
}

/// How many copies there are.
fn copies(l: &common::twin::Left) -> usize {
    let copy = |p: &std::path::Path| p.to_str().unwrap().contains("/compact/");
    l.iter().filter(|f| copy(&f.0) && f.2.is_some()).count()
}

#[test]
fn ends() {
    let w = world("endev");
    let end = |more: &str| {
        let t = w.at("x/p/s.jsonl");
        let mut s = by_perl(
            "SessionEnd",
            &format!(
                ",\"cwd\":\"{}\",\"transcript_path\":\"{t}\"{more}",
                w.at("x")
            ),
        );
        s.perl = false;
        s
    };
    let c = |n: &str| Case::new(n).file("x/p/s.jsonl", "{\"type\":\"user\"}\n");
    let mut all = Vec::new();
    for r in [
        "\"clear\"",
        "\"resume\"",
        "\"logout\"",
        "\"prompt_input_exit\"",
        "\"other\"",
        "\"x\"",
        "null",
        "7",
        "\"clear\\n\"",
    ] {
        let first = start("\"startup\"", "");
        let own = end(&format!(",\"reason\":{r}"));
        all.push(c(r).step(own.clone()).step(own.clone()));
        all.push(
            c(&format!("{r} after a start"))
                .step(Step {
                    perl: true,
                    ..first
                })
                .step(own),
        );
    }
    // a summary whose scope waits for its boundary row, which has landed by now, or has not
    let mut landed = end("");
    landed.more.push(("x/p/s.jsonl".into(), boundary(-1.0)));
    let classic = |n: &str| rec(c(n), N1, 5.0, CLASSIC_REC);
    all.push(
        classic("deferred, a boundary")
            .step(compacted(&w, N1, SID))
            .step(landed.clone()),
    );
    all.push(
        classic("deferred, no boundary")
            .step(compacted(&w, N1, SID))
            .step(end("")),
    );
    let off = env(landed.clone(), "CLAUDE_PLUGIN_OPTION_WATCHER", "off");
    all.push(
        classic("deferred, watcher off")
            .step(compacted(&w, N1, SID))
            .step(off),
    );
    // a start so slow that nothing is left for the reconcile
    let slow = env(landed, "STORE_TEST_HOOK_START_AGO_MS", "4100");
    all.push(
        classic("a slow start")
            .step(compacted(&w, N1, SID))
            .step(slow),
    );
    let s = env(
        end(""),
        "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT",
        &w.at("x/.planning/r"),
    );
    all.push(c("in planning").dir("x/.planning").step(s));
    all.push(c("relative").step(env(end(""), "CLAUDE_PLUGIN_OPTION_LOG_DIR", "relative/dir")));
    // another session that ended with a stash: this end and a new start finish it
    all.push(others(&w, c("another's, an end")).step(end("")));
    all.push(others(&w, c("another's, a start")).step(start("\"startup\"", "")));
    let all: Vec<Case> = all
        .into_iter()
        .map(|c| {
            if c.name.starts_with("another") {
                c
            } else {
                scanned(c)
            }
        })
        .collect();
    let ran = w.same(&all);
    let of = |n: &str| &ran[all.iter().position(|c| c.name == n).unwrap()];
    let saved = |n: &str| copies(&of(n).last().unwrap().1);
    assert_eq!(
        (saved("deferred, a boundary"), saved("a slow start")),
        (1, 0)
    );
    assert_eq!(
        (saved("another's, an end"), saved("another's, a start")),
        (1, 1)
    );
}

#[test]
fn stops_with_the_watcher_off() {
    stops("stopoff", "off");
}

/// The default setting: the watcher's sweep and rules, and the `stop_timing` row at the end.
#[test]
fn stops_with_the_watcher_on() {
    stops("stopon", "shadow");
}

/// A Stop with room for every phase on a busy host.
fn stop(w: &World, more: &str) -> Step {
    let (x, t) = (w.at("x"), w.at("x/p/s.jsonl"));
    let mut s = by_perl(
        "Stop",
        &format!(",\"cwd\":\"{x}\",\"transcript_path\":\"{t}\"{more}"),
    );
    s.perl = false;
    let s = env(s, "STORE_TEST_STOP_BUDGET_MS", "60000");
    env(s, "STORE_TEST_WATCH_MIN_MS", "60000")
}

/// Runs the helper with a pipe in the place of the GSD scan cache, and takes it away if it is still there.
const PIPE: &str =
    "d=$HOME/.local/state/afk-compact/handoffs/.watch/0b5e7a10-1111-4222-8333-444455556666
mkfifo \"$d/gsd-scan.json\" && \"$@\"
s=$?
[ ! -p \"$d/gsd-scan.json\" ] || rm \"$d/gsd-scan.json\"
exit $s";

/// This key's options in the settings file.
fn options(kv: &str) -> String {
    format!("{{\"pluginConfigs\":{{\"afk-compact@m\":{{\"options\":{{{kv}}}}}}}}}")
}

const SETTINGS: &str = "home/.claude/settings.json";

/// The step with a payload longer than a pipe holds, and `data` put at `path` while the helper reads it.
fn meanwhile(mut s: Step, path: &str, data: &str) -> Step {
    let end = s.stdin.pop();
    assert_eq!(end, Some(b'}'));
    s.stdin.extend(b",\"pad\":\"");
    s.stdin.extend(vec![b'y'; 300_000]);
    s.stdin.extend(b"\"}");
    s.meanwhile.push((path.into(), data.into()));
    s
}

/// The settings and the roots as they are when stdin has ended: a queue command taken back by then is not
/// run, a folder that git no longer ignores is not written.
#[test]
fn what_changes_while_the_payload_is_open() {
    let w = world("startlate");
    let tool = w.dir.join("queue");
    std::fs::write(&tool, "#!/bin/sh\necho \"$1\" >>\"$HOME/ran\"\n").unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&tool, mode).unwrap();
    let queue = format!("\"queue_cmd\":\"{}\"", tool.display());
    let with = |n: &str| scanned(Case::new(n).file(SETTINGS, options(&queue)));
    let go = start("\"compact\"", ",\"cwd\":\"/\",\"trigger\":\"auto\"");
    let repo = |c: Case| {
        c.file("w/.gitignore", "h/\n")
            .file("w/.git/HEAD", "ref: refs/heads/main\n")
            .file("w/.git/config", "[core]\n\trepositoryformatversion = 0\n")
            .dir("w/.git/objects")
            .dir("w/.git/refs")
    };
    let root = env(
        start("\"startup\"", ",\"cwd\":\"/\""),
        "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT",
        &w.at("w/h"),
    );
    let all = [
        with("a queue").step(meanwhile(go.clone(), SETTINGS, &options(&queue))),
        with("a queue taken back").step(meanwhile(go.clone(), SETTINGS, &options(""))),
        repo(Case::new("a root no longer ignored")).step(meanwhile(root, "w/.gitignore", "\n")),
    ];
    let ran = w.same(&all);
    let called = |r: &common::twin::Ran| text(&r[0].1, "home/ran");
    assert_eq!(
        (called(&ran[0]).as_str(), called(&ran[1]).as_str()),
        ("list\n", "")
    );
    let wrote = |r: &common::twin::Ran, d: &str| {
        let mut l = r[0].1.iter().map(|f| f.0.to_str().unwrap());
        l.any(|p| p.starts_with(d))
    };
    assert!(!wrote(&ran[2], "w/h"));

    // settings that would have made the call Perl's come too late for that: it ends here, runs nothing
    // and uses no such pattern
    for late in [
        "\"rulings_pages\":true",
        "\"prod_patterns\":\"(a)(?(1)b|c)\"",
        "\"ticket_pattern\":\"(a)(?(1)b|c)\"",
    ] {
        let now = options(&format!("{queue},{late}"));
        let starts = !late.contains("rulings_pages");
        let s = if starts { go.clone() } else { stop(&w, "") };
        let c = with(late).file("x/p/s.jsonl", "{\"type\":\"user\"}\n");
        let c = c.step(meanwhile(s, SETTINGS, &now));
        let (answer, left) = w.run(Who::Native, &c).remove(0);
        assert_eq!((answer.0, answer.2.len()), (0, 0), "{late}");
        assert_eq!(answer.1.is_empty(), !starts, "{late}");
        assert_eq!(text(&left, "home/ran"), "", "{late}");
        assert!(!text(&left, CLASSIC).is_empty(), "{late}");
    }
}

fn stops(tag: &str, watcher: &str) {
    let w = world(tag);
    let stop = |more: &str| env(stop(&w, more), "CLAUDE_PLUGIN_OPTION_WATCHER", watcher);
    let c = |n: &str| scanned(Case::new(n).file("x/p/s.jsonl", "{\"type\":\"user\"}\n"));
    let mut all = Vec::new();
    for more in [
        "",
        ",\"permission_mode\":\"plan\",\"effort\":{\"level\":\"high\"}",
        ",\"permission_mode\":\"x\",\"effort\":\"high\",\"agent_id\":\"a1\"",
        ",\"background_tasks\":[{\"id\":\"b1\",\"type\":\"shell\",\"status\":\"running\"}],\"session_crons\":[{\"id\":\"c1\"}]",
        ",\"transcript_path\":null",
        ",\"transcript_path\":\"/no/file\"",
        ",\"stop_hook_active\":true",
    ] {
        all.push(c(more).step(stop(more)).step(stop(more)));
    }
    let gsd = "{\"type\":\"user\",\"timestamp\":\"2026-10-21T11:00:00.000Z\",\"message\":{\"content\":\"<command-name>/gsd-autonomous</command-name>\"}}\n";
    // over 1 MiB, in fewer rows than the scan reads between two looks at the clock
    let far = format!("{{\"type\":\"x\",\"p\":\"{}\"}}\n", "y".repeat(6000));
    let long = gsd.to_string() + &far.repeat(200);
    let mut more = stop("");
    more.more
        .push(("x/p/s.jsonl".into(), b"{\"type\":\"y\"}\n".to_vec()));
    let mut much = stop("");
    much.more
        .push(("x/p/s.jsonl".into(), long.clone().into_bytes()));
    all.push(
        c("a loop")
            .file("x/p/s.jsonl", gsd)
            .step(stop(""))
            .step(more)
            .step(much),
    );
    all.push(
        c("an odd cache")
            .file(&at("/gsd-scan.json"), "{\"offset\":5,\"v\":18}")
            .step(stop("")),
    );
    // a pipe where the cache is: reading it would wait for a writer
    let mut pipe = stop("");
    pipe.shell = Some(PIPE);
    all.push(c("a pipe").dir(&at("")).step(pipe));
    // a relaunch no job took, a block armed for the first turn
    let sha = "ab".repeat(32);
    let pend = |id: &str| {
        format!(
            "{{\"ev\":\"relaunch_pending\",\"sha256\":\"{sha}\",\"task_id\":\"{id}\",\"origin_sid\":\"o\",\"epoch\":1}}\n"
        )
    };
    let job = format!("{{\"ev\":\"job\",\"relaunch_of\":\"b2\",\"command_sha256\":\"{sha}\"}}\n");
    all.push(
        c("relaunches")
            .file(
                &at("/jobs-pending.jsonl"),
                pend("b1") + &pend("b2") + &pend("b1"),
            )
            .file(&at("/jobs.jsonl"), job)
            .step(stop(""))
            .step(stop("")),
    );
    all.push(
        c("armed")
            .file(
                &at("/resume-armed.json"),
                format!("{{\"v\":1,\"nonce\":\"{N1}\",\"sid\":\"{SID}\"}}\n"),
            )
            .step(stop("")),
    );
    // a deferred summary and its boundary row
    let classic = |n: &str| rec(c(n), N1, 5.0, CLASSIC_REC);
    let mut landed = stop("");
    landed.more.push(("x/p/s.jsonl".into(), boundary(-1.0)));
    all.push(
        classic("deferred, a boundary")
            .step(compacted(&w, N1, SID))
            .step(landed.clone())
            .step(stop("")),
    );
    all.push(
        classic("deferred, no boundary")
            .step(compacted(&w, N1, SID))
            .step(stop("")),
    );
    let slow = |mut s: Step, ms: &str| {
        s.env.retain(|(k, _)| *k != "STORE_TEST_STOP_BUDGET_MS");
        env(s, "STORE_TEST_HOOK_START_AGO_MS", ms)
    };
    all.push(
        classic("a slow start")
            .step(compacted(&w, N1, SID))
            .step(slow(landed, "3400")),
    );
    all.push(c("relative").step(env(
        stop(""),
        "CLAUDE_PLUGIN_OPTION_LOG_DIR",
        "relative/dir",
    )));
    let ran = w.same(&all);
    let of = |n: &str| &ran[all.iter().position(|c| c.name == n).unwrap()];
    let last = |n: &str| of(n).last().unwrap();
    assert_eq!(
        text(&last("relaunches").1, CLASSIC)
            .matches("relaunch_unmatched")
            .count(),
        1
    );
    assert!(text(&last("a loop").1, "/gsd-scan.json").contains("\"offset\""));
    let copy = |n: &str| {
        last(n)
            .1
            .iter()
            .filter(|f| f.0.to_str().unwrap().contains("/compact/") && f.2.is_some())
            .count()
    };
    assert_eq!((copy("deferred, a boundary"), copy("a slow start")), (1, 0));
    // one row a Stop, the last thing written, with what the budget cut
    let rows = |n: &str| text(&last(n).1, CLASSIC);
    let on = usize::from(watcher != "off");
    assert_eq!(rows("a loop").matches("stop_timing").count(), 3 * on);
    let cut = |n: &str, what: &str| {
        let l = rows(n);
        let l = l.lines().last().unwrap_or("");
        l.contains("stop_timing") && l.contains(&format!("\"cut\":[{what}]"))
    };
    assert_eq!(cut("a slow start", "\"reconcile\",\"gsd\""), on == 1);
    assert_eq!(cut("deferred, a boundary", ""), on == 1);
}

/// The watcher goes by the spec the call was routed by: another one put there meanwhile, with a pattern only
/// Perl can match or with no class at all, takes no rule away.
#[test]
fn a_spec_replaced_under_a_stop() {
    let w = world("stopspec");
    let file = "stage/assets/handoff-spec.json";
    let own = std::fs::read_to_string(w.dir.join(file)).unwrap();
    let push = ["git push --force origin", " main"].concat();
    let call = format!(
        "{{\"type\":\"assistant\",\"uuid\":\"u2\",\"sessionId\":\"{SID}\",\"timestamp\":\"{}\",\"cwd\":\"/w\",\
         \"message\":{{\"id\":\"m\",\"content\":[{{\"type\":\"tool_use\",\"id\":\"t\",\"name\":\"Bash\",\
         \"input\":{{\"command\":\"{push}\"}}}}]}}}}\n",
        ago(40.0)
    );
    let talk = String::from_utf8(boundary(50.0)).unwrap() + &call;
    let key = "\"outward_classes\": [";
    assert_eq!(own.matches(key).count(), 1);
    let odd = own.replace(
        key,
        &format!("{key}{{\"id\":\"odd\",\"re\":\"(a)(?(1)b|c)\"}},"),
    );
    let none = own.replace(key, "\"outward_classes\": [], \"was\": [");
    for (name, spec) in [("the same", &own), ("odd", &odd), ("none", &none)] {
        let c = scanned(Case::new(name).file("x/p/s.jsonl", &talk));
        let c = c.step(meanwhile(stop(&w, ""), file, spec));
        let left = w.run(Who::Native, &c).remove(0).1;
        std::fs::write(w.dir.join(file), &own).unwrap();
        let alerts = text(&left, ".alerts.jsonl");
        assert!(alerts.contains("\"A-12\""), "{name}: {alerts}");
    }
}

/// What the watcher does with a Stop's own facts, and what of it the hook prints.
#[test]
fn stops_and_the_watcher() {
    let w = world("stopwatch");
    let stop = |more: &str| stop(&w, more);
    let row = |ev: &str, more: &str| {
        let ts = ago(60.0);
        format!("{{\"v\":1,\"ts\":\"{ts}\",\"ev\":\"{ev}\",\"sid\":\"{SID}\"{more}}}\n")
    };
    let c = |n: &str| scanned(Case::new(n).file("x/p/s.jsonl", boundary(50.0)));
    // the two notices that are shown: a ruling only as an id, a retired value
    let told = row("session_start", "")
        + &row("ruling_id_only", ",\"id\":\"U-1\"")
        + &row(
            "retired_value_stated",
            ",\"id\":\"U-2\",\"carrier\":\"tool\"",
        );
    let told = |n: &str| c(n).file(&at(CLASSIC), &told);
    let watcher = |v: &str| env(stop(""), "CLAUDE_PLUGIN_OPTION_WATCHER", v);
    let host = std::process::Command::new("hostname").output().unwrap();
    let host = String::from_utf8(host.stdout).unwrap();
    let lock = format!(
        "{{\"pid\":{},\"pid_lstart\":\"{STARTED}\",\"host\":\"{}\",\"sid\":\"{SID}\",\"actor\":\"main\",\"ts\":\"{}\"}}\n",
        std::process::id(),
        host.trim(),
        common::twin::NOW
    );
    let mut swept = stop("");
    swept.held = Some(at("/offsets/s.jsonl.off"));
    let classic = |n: &str| rec(told(n), N1, 5.0, CLASSIC_REC);
    let mut landed = stop("");
    landed.more.push(("x/p/s.jsonl".into(), boundary(-1.0)));
    let all = [
        told("delivered, then nothing new")
            .step(stop(""))
            .step(stop("")),
        c("nothing to deliver").step(stop("")).step(stop("")),
        told("a script reads").step(env(stop(""), "CLAUDE_CODE_ENTRYPOINT", "sdk-cli")),
        told("a person reads").step(env(stop(""), "CLAUDE_CODE_ENTRYPOINT", "cli")),
        told("headless")
            .file(&at(".jsonl"), "{\"ev\":\"headless\"}\n")
            .step(stop("")),
        told("a subagent's").step(stop(",\"agent_id\":\"a1\"")),
        told("stop_hook_active").step(stop(",\"stop_hook_active\":true")),
        told("reconcile's lock is held")
            .file(&at("/reconcile.lock"), lock)
            .step(stop(""))
            .step(stop("")),
        told("the sweep's lock is held").step(swept).step(stop("")),
        told("off").step(watcher("off")),
        told("false").step(watcher("false")),
        told("OFF with blanks").step(watcher(" OFF ")),
        told("no known value").step(watcher("shadow2")),
        // the summary waits for its boundary row, and so does its alert
        classic("a stash waits")
            .step(compacted(&w, N1, SID))
            .step(stop(""))
            .step(landed)
            .step(stop("")),
        told("a relative log folder").step(env(
            stop(""),
            "CLAUDE_PLUGIN_OPTION_LOG_DIR",
            "relative/dir",
        )),
        told("logs under planning").step(env(
            stop(""),
            "CLAUDE_PLUGIN_OPTION_LOG_DIR",
            &w.at("x/.planning/logs"),
        )),
        told("handoffs under planning").step(env(
            stop(""),
            "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT",
            &w.at("x/.planning/r"),
        )),
        told("logs in a git work tree").dir("x/r/.git").step(env(
            stop(""),
            "CLAUDE_PLUGIN_OPTION_LOG_DIR",
            &w.at("x/r/logs"),
        )),
        told("damaged state")
            .file(&at("/watch-cache/state.json"), "{\"v\":2,")
            .file(&at("/offsets/s.jsonl.off"), "{\"v\"")
            .step(stop("")),
        told("the markers' folder is a file")
            .file(&at("/delivered"), "x")
            .step(stop("")),
        told("odd fields").step(stop(
            ",\"agent_id\":null,\"stop_hook_active\":\"x\",\"background_tasks\":7",
        )),
        told("no transcript").step(stop(",\"transcript_path\":null")),
    ];
    let ran = w.same(&all);
    let of = |n: &str| &ran[all.iter().position(|c| c.name == n).unwrap()];
    let said = |n: &str, i: usize| String::from_utf8_lossy(&of(n)[i].0.1).into_owned();
    let first = said("delivered, then nothing new", 0);
    assert!(first.starts_with("{\"systemMessage\":\""), "{first}");
    assert_eq!(first.matches(" watcher: ").count(), 2, "{first}");
    for n in [
        "a person reads",
        "stop_hook_active",
        "reconcile's lock is held",
        "no known value",
        "no transcript",
    ] {
        assert_eq!(said(n, 0), first, "{n}");
    }
    for n in [
        "nothing to deliver",
        "a script reads",
        "headless",
        "a subagent's",
        "the sweep's lock is held",
        "off",
        "false",
        "OFF with blanks",
        "a relative log folder",
        "logs under planning",
        "logs in a git work tree",
    ] {
        assert_eq!(said(n, 0), "", "{n}");
    }
    assert_eq!(said("delivered, then nothing new", 1), "");
    assert_eq!(said("the sweep's lock is held", 1), first);
}

/// A call ended from outside `$ENDS` seconds after its fork, as the launcher ends the helper and Claude Code
/// the launcher. Its file takes `$LATE` seconds to start, which the process's own age holds. Nothing it
/// started is left: the timer's sleep, and a queue program that outlives a helper that was ended.
const SUPERVISED: &str = "exec 3<&0
(sleep \"$LATE\"; exec \"$@\") <&3 3<&- &
c=$!
(trap 'kill -KILL $s; exit 0' TERM
sleep \"$ENDS\" & s=$!
wait $s
kill -TERM $c; sleep 0.2; kill -KILL $c) >/dev/null 2>&1 3<&- &
t=$!
wait $c
kill $t
wait $t
[ ! -s \"$HOME/queue.pid\" ] || kill -KILL \"$(cat \"$HOME/queue.pid\")\" 2>/dev/null
exit 0";

/// The helper as the launcher starts it after the slowest good probe, for 4.0 s. The slow programs are first
/// on its PATH.
fn supervised(w: &World, late: &str, s: Step) -> Step {
    let s = env(s, "STORE_HOOK_LIMIT", "4.0");
    let s = env(env(s, "LATE", late), "ENDS", "4");
    let mut s = env(s, "PATH", &format!("{}:/usr/bin:/bin", w.at("bin")));
    s.shell = Some(SUPERVISED);
    s
}

/// The step ended after so many seconds, which nobody told it.
fn ended_after(mut s: Step, secs: &str) -> Step {
    s.env.retain(|(k, _)| *k != "ENDS");
    env(s, "ENDS", secs)
}

/// A program in the folder that is first on a supervised call's PATH.
fn program(w: &World, name: &str, script: &str) {
    let p = w.dir.join("bin").join(name);
    std::fs::create_dir_all(w.dir.join("bin")).unwrap();
    std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&p, mode).unwrap();
}

/// One of three runs must be good (None): a busy machine can take the time that is kept.
fn in_time(w: &World, c: &Case, bad: impl Fn(&common::twin::Ran) -> Option<String>) {
    let mut all = Vec::new();
    for _ in 0..3 {
        let t0 = std::time::Instant::now();
        match bad(&w.run(Who::Native, c)) {
            None => return,
            Some(why) => all.push(format!("after {} ms: {why}", t0.elapsed().as_millis())),
        }
    }
    panic!("{}: {}", c.name, all.join("\n"));
}

const SLOW_GIT: &str = "echo >\"$HOME/asked-git\"
sleep \"$GIT_S\"
case \" $* \" in
*' --show-toplevel HEAD '*) printf '/r/.git\\n/r\\n%040d\\n' 7 ;;
*' symbolic-ref '*) echo main ;;
*' status '*) echo '## main' ;;
*' --short=12 '*) echo 000000000007 ;;
*) printf '/r/.git\\n/r\\n' ;;
esac";

/// The record of a block that waits for the session's next start, in the shape the mod takes it back in
/// (plugin/hooks/lib/resume.ts `restorePending`; AT-RP-04 has the same).
fn waiting() -> String {
    format!(
        "{{\"v\":1,\"state\":\"pending\",\"session_id\":\"{SID}\",\"nonce\":\"{N1}\",\"built_at\":1792580700000,\
         \"measured_at\":1792580700000,\"load_id\":\"0a1b2c3d\",\"args\":{{\"nonce\":\"{N1}\",\"midturn\":false,\
         \"nonok\":false,\"savedCopy\":null,\"prodAllow\":false}},\"remeasure\":\"git: branch main\",\
         \"outcome\":{{\"nudged\":false,\"continued\":false,\"halt\":false}}}}\n"
    )
}

fn pending(c: Case) -> Case {
    c.file(&at("/resume-pending.json"), waiting())
}

/// What is wrong when the waiting block is not laid ready, whole, or `asked` was never run.
fn not_armed(r: &common::twin::Ran, asked: &str) -> Option<String> {
    let left = &r[0].1;
    let there = |f: &str| !text(left, f).is_empty();
    let armed = text(left, "/resume-armed.json") == waiting();
    let (waits, ran) = (there("/resume-pending.json"), there(asked));
    (!armed || waits || !ran).then(|| format!("armed: {armed}, waits: {waits}, {asked}: {ran}"))
}

/// A resume whose git calls are slow, each inside its own limit: the waiting block is laid ready before the
/// launcher ends the hook, and the live record still holds what git's first call said.
#[test]
fn a_resume_arms_its_block_in_time() {
    let w = world("startgit");
    program(&w, "git", SLOW_GIT);
    let s = start("\"resume\"", ",\"cwd\":\"/\"");
    for (name, late, git) in [("quick", "0", "0"), ("slow git", "0.25", "1.7")] {
        let s = env(supervised(&w, late, s.clone()), "GIT_S", git);
        let c = pending(scanned(Case::new(name))).step(s);
        in_time(&w, &c, |r| {
            let live = text(&r[0].1, &format!(".live-{}.json", &SID[..8]));
            not_armed(r, "asked-git").or_else(|| (!live.contains("\"/r\"")).then_some(live))
        });
    }
}

/// A resume that is ended while it waits for git, by an end nobody told it: the block was laid ready first.
#[test]
fn a_resume_arms_its_block_before_it_waits() {
    let w = world("startarm");
    program(&w, "git", SLOW_GIT);
    let s = supervised(&w, "0", start("\"resume\"", ",\"cwd\":\"/\""));
    let s = env(ended_after(s, "1.5"), "GIT_S", "1.7");
    let c = pending(scanned(Case::new("ended at git"))).step(s);
    in_time(&w, &c, |r| not_armed(r, "asked-git"));
}

/// `xcode-select` with so many seconds of sleep.
#[cfg(target_os = "macos")]
fn slow_xcode(w: &World, secs: &str) {
    let script = format!("echo >\"$HOME/asked-xcode\"\nsleep {secs}");
    program(w, "xcode-select", &script);
}

/// The same where macOS's own git is found and `xcode-select` is slow.
#[cfg(target_os = "macos")]
#[test]
fn a_resume_arms_its_block_in_time_with_a_slow_xcode_select() {
    let w = world("startxcode");
    slow_xcode(&w, "1.9");
    let s = start("\"resume\"", ",\"cwd\":\"/\"");
    let c = pending(scanned(Case::new("slow xcode-select"))).step(supervised(&w, "2.2", s));
    in_time(&w, &c, |r| not_armed(r, "asked-xcode"));
}

/// The root check asks git first: a slow `xcode-select` there keeps its own time, so a good root in a work
/// tree is no refused one, and the block that waits under it is laid ready.
#[cfg(target_os = "macos")]
#[test]
fn a_late_start_refuses_no_root() {
    let w = world("startroot");
    slow_xcode(&w, "1");
    // told 4.0 s and left running: this is about the refusal. The roots have 1.5 s in all, as ever
    let s = supervised(&w, "2.6", start("\"resume\"", ",\"cwd\":\"/\""));
    let s = ended_after(s, "8");
    let s = env(s, "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", &w.at("w/h"));
    let c = Case::new("a root in a work tree")
        .file("w/.gitignore", "h/\n")
        .file("w/.git/HEAD", "ref: refs/heads/main\n")
        .file("w/.git/config", "[core]\n\trepositoryformatversion = 0\n")
        .dir("w/.git/objects")
        .dir("w/.git/refs")
        .file(&format!("w/h/.watch/{SID}/resume-pending.json"), waiting())
        .step(s);
    in_time(&w, &c, |r| not_armed(r, "asked-xcode"));
}

/// After an `xcode-select` that was cut nobody knows a folder's repository: another session's summary is not
/// filed then, it waits.
#[cfg(target_os = "macos")]
#[test]
fn a_late_start_files_nothing_in_a_wrong_folder() {
    let w = world("startpass");
    slow_xcode(&w, "1.9");
    let s = supervised(&w, "2.2", start("\"startup\"", ",\"cwd\":\"/\""));
    let c = others(&w, Case::new("another's summary")).step(s);
    in_time(&w, &c, |r| {
        let l = &r[1].1;
        let waits = text(l, "/pending/aaaa00.post.md").contains("Resume here");
        let row = text(l, &format!("{SID}{CLASSIC}")).contains("\"session\"");
        let (n, ran) = (copies(l), !text(l, "asked-xcode").is_empty());
        (!waits || !row || !ran || n > 0)
            .then(|| format!("waits: {waits}, row: {row}, asked: {ran}, copies: {n}"))
    });
}

/// A queue program that takes all its time and ignores TERM; with `$QUICK` one that fails at once.
const SLOW_QUEUE: &str = "[ -z \"${QUICK-}\" ] || exit 1
trap '' TERM
echo $$ >\"$HOME/queue.pid\"
exec sleep 30";

/// A compaction's start that asks that program, over its record.
fn compaction(w: &World, name: &str, steps: impl IntoIterator<Item = Step>) -> Case {
    program(w, "git", SLOW_GIT);
    program(w, "queue", SLOW_QUEUE);
    let queue = options(&format!("\"queue_cmd\":\"{}\"", w.at("bin/queue")));
    let c = rec(
        scanned(Case::new(name).file(SETTINGS, queue)),
        N1,
        5.0,
        CLASSIC_REC,
    );
    steps.into_iter().fold(c, Case::step)
}

fn compact_start() -> Step {
    let s = start("\"compact\"", ",\"cwd\":\"/\",\"trigger\":\"auto\"");
    env(s, "GIT_S", "0")
}

/// The one-time marks of the record's block: the start's own, and the claim.
fn marks(left: &common::twin::Left) -> (bool, bool) {
    let has = |p: &str| left.iter().any(|f| f.0.ends_with(format!("{p}/{N1}")));
    (has("ss-seen"), has("resume-claimed"))
}

/// What is wrong with a call's block: it is whole, both marks are taken, the queue was asked, and the
/// program is not written down as one that timed out.
fn block_lost(call: &(common::twin::Answer, common::twin::Left)) -> Option<String> {
    let (answer, left) = call;
    let marks = marks(left);
    let out = String::from_utf8_lossy(&answer.1);
    let whole = out.contains("git: branch main") && out.ends_with("}}\n");
    let asked = !text(left, "home/queue.pid").is_empty();
    let blamed = text(left, "/queue-state.json") + &text(left, CLASSIC);
    let blamed = blamed.contains("\"why\":\"timeout\"");
    (!whole || marks != (true, true) || !asked || blamed).then(|| {
        format!("marks taken: {marks:?}, asked: {asked}, queue blamed: {blamed}, printed: [{out}]")
    })
}

/// A compaction's start with a file that is slow to start and that queue program: the block arrives whole.
#[test]
fn a_compaction_gives_its_block_in_time() {
    let w = world("startqueue");
    let s = supervised(&w, "0.9", compact_start());
    let c = compaction(&w, "slow queue", [s]);
    in_time(&w, &c, |r| block_lost(&r[0]));
}

/// One that is ended while it waits for the queue, by an end nobody told it, has taken no mark: the block
/// is there for another start.
#[test]
fn a_compaction_takes_its_marks_after_it_waited() {
    let w = world("startmark");
    let ended = ended_after(supervised(&w, "0", compact_start()), "1.5");
    let next = env(compact_start(), "QUICK", "1");
    let path = format!("{}:/usr/bin:/bin", w.at("bin"));
    let c = compaction(&w, "ended at the queue", [ended, env(next, "PATH", &path)]);
    in_time(&w, &c, |r| {
        let (out, first) = (&r[0].0.1, marks(&r[0].1));
        let asked = !text(&r[0].1, "home/queue.pid").is_empty();
        let bad = !out.is_empty() || first != (false, false) || !asked;
        let bad = bad.then(|| format!("marks taken: {first:?}, asked: {asked}, out: {out:?}"));
        bad.or_else(|| block_lost(&r[1]))
    });
}

/// A late save that used up its Stop's time in git: the sweep of the cited files is not claimed then, and the
/// next Stop with time does it, once. Perl up to 0.1.29 claims it with no time and copies nothing, ever.
#[test]
fn a_sweep_with_no_time_waits_for_the_next_stop() {
    let w = world("stopsweep");
    program(&w, "git", SLOW_GIT);
    let path = format!("{}:/usr/bin:/bin", w.at("bin"));
    let stop = |git: &str| {
        let s = stop(&w, "");
        env(env(s, "PATH", &path), "GIT_S", git)
    };
    let mut landed = stop("1.1");
    landed.more.push(("x/p/s.jsonl".into(), boundary(-1.0)));
    let cited = format!("{{\"paths\":[\"{}\"]}}\n", w.at("x/cited.txt"));
    let c = scanned(Case::new("a slow save"))
        .file("x/p/s.jsonl", "{\"type\":\"user\"}\n")
        .file("x/cited.txt", "evidence\n")
        .file(&at("/paths.jsonl"), cited);
    let c = rec(c, N1, 5.0, CLASSIC_REC)
        .step(compacted(&w, N1, SID))
        .step(landed)
        .step(stop("0"))
        .step(stop("0"));
    let ran = w.run(Who::Native, &c);
    let of = |i: usize| {
        let l = &ran[i].1;
        let claimed = l.iter().any(|f| f.0.ends_with("swept/aaaa00"));
        let swept = text(l, CLASSIC).matches("\"sweep_evidence\"").count();
        let held = l.iter().filter(|f| {
            f.0.to_str().unwrap().contains("-evidence/") && f.2.as_deref() == Some(b"evidence\n")
        });
        (copies(l), claimed, swept, held.count())
    };
    assert_eq!(of(1), (1, false, 0, 0), "{}", text(&ran[1].1, CLASSIC));
    assert!(text(&ran[1].1, "/reconcile.json").contains("\"unswept\":{\"aaaa00\""));
    assert_eq!(of(2), (1, true, 1, 1), "{}", text(&ran[2].1, CLASSIC));
    assert!(!text(&ran[2].1, "/reconcile.json").contains("unswept"));
    assert_eq!(of(3), (1, true, 1, 1));
}

/// Whether the one copy is in the folder of the repository git names, and no stash is left.
fn filed(l: &common::twin::Left) -> bool {
    let there = l.iter().any(|f| {
        let p = f.0.to_str().unwrap();
        p.contains("/handoffs/r/general/compact/") && p.ends_with(".md")
    });
    copies(l) == 1 && there && text(l, "/pending/aaaa00.post.md").is_empty()
}

/// A late save whose git is slow, in a Stop and a SessionEnd that the launcher ends: the summary waits whole
/// for a later hook, which files it where git says, and the rest of the hook is done.
#[test]
fn a_hook_ends_in_time_when_its_save_waits_for_git() {
    let w = world("savegit");
    program(&w, "git", SLOW_GIT);
    let path = format!("{}:/usr/bin:/bin", w.at("bin"));
    for event in ["Stop", "SessionEnd"] {
        let mut s = stop(&w, "");
        s.args[1] = event.into();
        s.more.push(("x/p/s.jsonl".into(), boundary(-1.0)));
        let s = env(supervised(&w, "0.5", s), "GIT_S", "1.9");
        let next = env(env(stop(&w, ""), "PATH", &path), "GIT_S", "0");
        let c = scanned(Case::new(event).file("x/p/s.jsonl", "{\"type\":\"user\"}\n"));
        let c = rec(c, N1, 5.0, CLASSIC_REC)
            .step(compacted(&w, N1, SID))
            .step(s)
            .step(next);
        in_time(&w, &c, |r| {
            let (cut, then) = (&r[1].1, &r[2].1);
            let waits = text(cut, "/pending/aaaa00.post.md").contains("Resume here");
            let rows = text(cut, CLASSIC);
            let told = event != "Stop"
                || (rows.contains("\"stop_timing\"") && rows.contains("\"cut\":[\"reconcile\""));
            let state = !text(cut, "/reconcile.json").is_empty();
            let asked = !text(cut, "asked-git").is_empty();
            let ok = copies(cut) == 0 && !rows.contains("\"failed:");
            (!waits || !told || !state || !asked || !ok || !filed(then)).then(|| {
                let n = copies(cut);
                let then = filed(then);
                format!("waits: {waits}, rows: {told}, state: {state}, asked: {asked}, copies: {n}, filed then: {then}\n{rows}")
            })
        });
    }
}

/// PostCompact of a main compaction that the mod shaped.
fn post(w: &World, name: &str) -> (Case, Step) {
    program(w, "git", SLOW_GIT);
    let mut s = compacted(w, N1, SID);
    s.perl = false;
    let c = scanned(Case::new(name).file("x/p/s.jsonl", "{\"type\":\"user\"}\n"));
    let c = rec(c, N1, 5.0, &CLASSIC_REC.replace("classic", "mod-hook"));
    (c, env(supervised(w, "0.5", s), "GIT_S", "1.9"))
}

/// The same for the save of a PostCompact: the compaction's row is written, nothing is claimed, and the next
/// Stop files and sweeps.
#[test]
fn a_postcompact_ends_in_time_when_its_save_waits_for_git() {
    let w = world("postgit");
    let (c, s) = post(&w, "slow git");
    let path = format!("{}:/usr/bin:/bin", w.at("bin"));
    let next = env(env(stop(&w, ""), "PATH", &path), "GIT_S", "0");
    let c = c.step(s).step(next);
    in_time(&w, &c, |r| {
        let (cut, then) = (&r[0].1, &r[1].1);
        let waits = text(cut, "/pending/aaaa00.post.md").contains("Resume here");
        let row = text(cut, "/compactions.jsonl").contains("\"aaaa0001\"");
        let why = text(cut, CLASSIC).contains("\"why\":\"time\"");
        let claimed = |l: &common::twin::Left| l.iter().any(|f| f.0.ends_with("swept/aaaa00"));
        let (early, late) = (claimed(cut), claimed(then));
        let (n, then) = (copies(cut), filed(then));
        (!waits || !row || !why || early || !late || n > 0 || !then).then(|| {
            format!("waits: {waits}, row: {row}, why: {why}, claimed: {early} then {late}, copies: {n}, filed then: {then}")
        })
    });
}

/// What the summary leaves to the session's automatic continue is written down before the save: a PostCompact
/// that is ended while it waits for git has told it.
#[test]
fn a_postcompact_tells_the_continue_before_it_saves() {
    let w = world("postauto");
    let (c, s) = post(&w, "ended at git");
    let auto = format!(
        "{{\"v\":2,\"rev\":1,\"gen\":1,\"acted\":0,\"actor\":null,\"procs\":[],\"op\":{{\"id\":\"c-{N1}\",\"kind\":\"continue\",\
         \"state\":\"pending\",\"asks\":0,\"due\":9999999999999,\"seen\":1,\"early\":1}},\"turn\":null,\"halt\":null,\
         \"nonok\":0,\"refills\":[],\"sends\":[],\"noted\":0,\"floor\":0,\"lost\":0}}\n"
    );
    let c = c.file(&at("/auto.json"), auto).step(ended_after(s, "2"));
    in_time(&w, &c, |r| {
        let l = &r[0].1;
        let asked = !text(l, "asked-git").is_empty();
        let told = text(l, "/auto.json");
        let ok = asked && copies(l) == 0 && told.contains("\"left\":");
        (!ok).then(|| format!("asked: {asked}, {told}"))
    });
}

/// The helper twice at once over one payload, each answer in a file of its own.
const TWICE: &str = "cat >\"$HOME/in\"
\"$@\" <\"$HOME/in\" >\"$HOME/out1\" &
\"$@\" <\"$HOME/in\" >\"$HOME/out2\" &
wait
exit 0";

/// Two starts at once, both past the look at the marks before either takes one: a record gives its block
/// once, and with two records each start gives one.
#[test]
fn two_starts_at_once_give_a_block_once() {
    let w = world("starttwice");
    let mut s = env(compact_start(), "GIT_S", "0.2");
    s = env(s, "QUICK", "1");
    s = env(s, "PATH", &format!("{}:/usr/bin:/bin", w.at("bin")));
    s.shell = Some(TWICE);
    for two in [false, true] {
        let c = compaction(
            &w,
            if two { "two records" } else { "one record" },
            [s.clone()],
        );
        let c = if two { rec(c, N2, 3.0, CLASSIC_REC) } else { c };
        let left = w.run(Who::Native, &c).remove(0).1;
        let outs = ["home/out1", "home/out2"].map(|f| text(&left, f));
        let whole = |t: &&String| t.contains("git: branch main") && t.ends_with("}}\n");
        let claims = text(&left, CLASSIC).matches("\"resume_inject\"").count();
        let n = 1 + usize::from(two);
        assert_eq!(
            (outs.iter().filter(whole).count(), claims),
            (n, n),
            "{outs:?}"
        );
        assert!(outs.iter().all(|t| t.is_empty() || whole(&t)), "{outs:?}");
    }
}

/// The same block through the launcher, ended 5 s after the launcher's start as Claude Code does. It starts
/// `uname` and perl before the helper, both slow, and so is the helper's file: the time before the helper's
/// fork counts too.
#[test]
fn a_compaction_gives_its_block_in_time_after_a_slow_launcher() {
    let w = world("startlaunch").launched();
    program(&w, "uname", "sleep 0.7\nexec /usr/bin/uname \"$@\"");
    program(&w, "perl", "sleep 0.5\nexec /usr/bin/perl \"$@\"");
    // in the place of the link that `launched` made
    let native = w.stage().join("scripts/native/store");
    std::fs::remove_file(&native).unwrap();
    let own = env!("CARGO_BIN_EXE_store");
    program(&w, "late", &format!("sleep 0.25\nexec '{own}' \"$@\""));
    std::fs::rename(w.dir.join("bin/late"), &native).unwrap();
    // as the plugin routes it, with its probe
    let s = env(compact_start(), "STORE_HELPER", "");
    let s = env(env(s, "LATE", "0"), "ENDS", "5");
    let s = env(s, "STORE_RECORD_NOTE", &w.at("home/note"));
    let mut s = env(s, "PATH", &format!("{}:/usr/bin:/bin", w.at("bin")));
    (s.launcher, s.shell) = (Some("/bin/sh"), Some(SUPERVISED));
    let c = compaction(&w, "slow launcher", [s]);
    in_time(&w, &c, |r| {
        let note = text(&r[0].1, "home/note");
        let native = note.contains("helper=native");
        block_lost(&r[0])
            .or_else(|| (!native).then(|| "not native".into()))
            .map(|why| format!("{note} {why}"))
    });
}
