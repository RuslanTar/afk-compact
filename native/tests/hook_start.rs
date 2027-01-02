//! SessionStart against its Perl twin (plugin/helper/cmd/hook.pl on_SessionStart, session_compact): whole
//! calls through both helpers over the same files (common/twin.rs).
#![cfg(unix)]

mod common;

use common::twin::{Case, NOW_S, SID, STARTED, Step, Who, World, first_difference, text};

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
    let (path, body) = record(nonce, s_ago, more);
    c.file(&path, body)
}

/// Its path and text.
fn record(nonce: &str, s_ago: f64, more: &str) -> (String, String) {
    let body = format!(
        "{{\"v\":1,\"nonce\":\"{nonce}\",\"session_id\":\"{SID}\",\"cc_version\":\"2.1.300\",\"pid\":{},\"pid_lstart\":\"{STARTED}\",\
         \"ts\":\"{}\",{more}}}\n",
        std::process::id(),
        ago(s_ago)
    );
    (at(&format!("/dispatch/{nonce}.json")), body)
}

const CLASSIC_REC: &str = "\"agent_id\":null,\"channel\":\"classic\",\"trigger\":\"auto\",\"resume_pref\":\"sessionstart\",\"midturn\":false,\"tags\":[]";

/// The record of a summary that Claude Code makes ahead, as the mod writes it (plugin/hooks/lib/compact.ts).
fn precompute(more: &str) -> String {
    let more = more.replace("classic", "mod-hook");
    let more = more.replace("\"sessionstart\"", "\"prompt.context\"");
    let more = more.replace("\"midturn\":false", "\"midturn\":true");
    more.replace("\"auto\"", "\"precompute\"")
}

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
        rec(base("precompute"), N1, 5.0, &precompute(CLASSIC_REC)).step(go("")),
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
        rec(base("native precompute"), N1, 5.0, &precompute(&native)).step(go("")),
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

/// The summary of `compacted` with a marker that has no `s=` field.
fn no_scope(mut s: Step) -> Step {
    let text = String::from_utf8(s.stdin).unwrap();
    assert_eq!(text.matches(" s=main").count(), 1);
    s.stdin = text.replace(" s=main", "").into();
    s
}

/// A summary whose marker has no `s=` field is the plugin's own at a late save as in its hook: the file
/// holds its text. A pointer there would be the end of it, for the stash goes.
#[test]
fn a_summary_without_its_scope_is_filed_late() {
    let w = world("noscope");
    let c = |n: &str| Case::new(n).file("x/p/s.jsonl", "{\"type\":\"user\"}\n");
    let classic = |n: &str| rec(c(n), N1, 5.0, CLASSIC_REC);
    let post = no_scope(compacted(&w, N1, SID));
    let own = Step {
        perl: false,
        ..post.clone()
    };
    let end = || {
        let more = format!(
            ",\"cwd\":\"{}\",\"transcript_path\":\"{}\"",
            w.at("x"),
            w.at("x/p/s.jsonl")
        );
        let mut s = by_perl("SessionEnd", &more);
        s.perl = false;
        s
    };
    let landed = |mut s: Step| {
        s.more.push(("x/p/s.jsonl".into(), boundary(-1.0)));
        s
    };
    let theirs = |n: &str| {
        let mut k = others(&w, c(n));
        k.steps = k.steps.into_iter().map(no_scope).collect();
        k
    };
    // the mod's stash, under its nonce
    let text = String::from_utf8(post.stdin.clone()).unwrap();
    let (_, text) = text.split_once("\"compact_summary\":\"").unwrap();
    let text = text.trim_end_matches("\"}").replace("\\n", "\n");
    let of_mod = CLASSIC_REC.replace("classic", "mod-hook");
    let of_mod = |n: &str| {
        let c = rec(c(n), N1, 5.0, &of_mod);
        c.file(&at(&format!("/pending/{N1}.mod.md")), &text)
    };
    let all = [
        scanned(classic("a Stop"))
            .step(post.clone())
            .step(landed(stop(&w, "")))
            .step(stop(&w, "")),
        scanned(classic("a Stop, its own hook"))
            .step(own.clone())
            .step(landed(stop(&w, ""))),
        scanned(classic("an end"))
            .step(post.clone())
            .step(landed(end())),
        scanned(classic("an end, no boundary"))
            .step(post)
            .step(end()),
        scanned(classic("an end, its own hook"))
            .step(own)
            .step(landed(end())),
        scanned(of_mod("the mod's, a Stop")).step(stop(&w, "")),
        scanned(of_mod("the mod's, an end")).step(end()),
        theirs("another session's, an end").step(end()),
        theirs("another session's, a start").step(start("\"startup\"", "")),
    ];
    let ran = w.same(&all);
    for (c, r) in all.iter().zip(&ran) {
        let left = &r.last().unwrap().1;
        let file = |p: &str| p.contains("/compact/") && p.ends_with(".md");
        let files = left.iter().filter(|f| file(f.0.to_str().unwrap()));
        let files: Vec<_> = files.filter_map(|f| f.2.as_deref()).collect();
        assert_eq!(files.len(), 1, "{}", c.name);
        let text = String::from_utf8_lossy(files[0]);
        assert!(
            text.contains("## Resume here\nStatus: in-progress"),
            "{}: {text}",
            c.name
        );
        assert!(
            !text.contains("summary_text: not saved"),
            "{}: {text}",
            c.name
        );
        let stash = |p: &str| p.contains("/pending/") && p.ends_with(".md");
        let waits = left.iter().filter(|f| stash(f.0.to_str().unwrap())).count();
        assert_eq!(waits, 0, "{}", c.name);
    }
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
/// started is left: the timer's sleep, and a queue program that outlives a helper that was ended, while its
/// number is still its own.
const SUPERVISED: &str = "exec 3<&0
(sleep \"$LATE\"; exec \"$@\") <&3 3<&- &
c=$!
(s=
trap '[ -z \"$s\" ] || kill -KILL $s; exit 0' TERM
sleep \"$ENDS\" & s=$!
wait $s
s=
kill -TERM $c; sleep 0.2; kill -KILL $c) >/dev/null 2>&1 3<&- &
t=$!
wait $c
kill $t
wait $t
q=$(cat \"$HOME/queue.pid\" 2>/dev/null)
[ -z \"$q\" ] || case \"$(ps -o args= -p \"$q\")\" in 'sleep 30') kill -KILL \"$q\" ;; esac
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

/// A resume looks at the waiting block once more when git has answered, in Perl's place, whatever it found at
/// first. While it waits, the session's earlier process ends, or writes its block and ends, or a newer block
/// comes after the first was laid ready. While the earlier process lives the block stays its own.
#[test]
fn a_resume_looks_again_after_git() {
    let w = world("startleaves");
    let moved = |from: &str, to: &str| {
        format!("[ ! -e \"$HOME/{from}\" ] || mv \"$HOME/{from}\" \"${to}\"")
    };
    let meanwhile = [moved("writes", "WAITS"), moved("leaves", "LEFT")].join("\n");
    program(&w, "git", &format!("{meanwhile}\n{SLOW_GIT}"));
    let own = |kind: &str| format!("{PIDS}/999999-1792400000.{kind}-{}.json", &SID[..8]);
    let body = |more: &str| {
        format!(
            "{{\"session_id\":\"{SID}\",{more},\"ts\":\"{}\"}}\n",
            ago(60.0)
        )
    };
    let file = at("/resume-pending.json");
    let path = format!("{}:/usr/bin:/bin", w.at("bin"));
    let s = env(start("\"resume\"", ",\"cwd\":\"/\""), "PATH", &path);
    let s = env(env(s, "GIT_S", "0"), "LEFT", &w.at(&own("ended")));
    let s = env(s, "WAITS", &w.at(&file));
    let c = |n: &str| scanned(Case::new(n)).step(s.clone());
    // with no host: such a record is live on every machine until its `ended-` twin is there
    let lives = |c: Case| c.file(&own("live"), body("\"source\":\"startup\""));
    let ends = |c: Case| lives(c).file("home/leaves", body("\"reason\":\"logout\""));
    let writes = |c: Case, n: &str| c.file("home/writes", waiting().replace(N1, n));
    let settled = waiting().replace("\"pending\"", "\"settled\"");
    let writes_first = c("it writes its first block and ends").dir(&at(""));
    let writes_anew = c("it writes a block after a settled one and ends").file(&file, settled);
    let ran = w.same(&[
        ends(pending(c("it ends"))),
        writes(ends(writes_first), N1),
        writes(ends(writes_anew), N1),
        lives(pending(c("it lives"))),
        writes(pending(c("a newer block")), N2),
    ]);
    for r in &ran[..3] {
        assert_eq!(not_armed(r, "asked-git"), None);
    }
    assert_eq!(text(&ran[3][0].1, "/resume-pending.json"), waiting());
    let newer = text(&ran[4][0].1, "/resume-armed.json");
    assert_eq!(newer, waiting().replace(N1, N2));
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
    // arming waits for nothing; that `xcode-select` was cut shows in the row at the start's end
    in_time(&w, &c, |r| {
        let end = || text(&r[0].1, CLASSIC).contains("\"ev\":\"session\"");
        not_armed(r, "asked-xcode").or_else(|| (!end()).then(|| "no session row".into()))
    });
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

/// A queue program that takes all its time and ignores TERM.
const SLOW_QUEUE: &str = "echo $$ >\"$HOME/queue.pid\"
trap '' TERM
exec sleep 30";

/// A compaction's start that asks that program, over its record.
fn compaction(w: &World, name: &str, s: Step) -> Case {
    program(w, "git", SLOW_GIT);
    program(w, "queue", SLOW_QUEUE);
    let queue = options(&format!("\"queue_cmd\":\"{}\"", w.at("bin/queue")));
    let c = scanned(Case::new(name).file(SETTINGS, queue));
    rec(c, N1, 5.0, CLASSIC_REC).step(s)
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

/// What is wrong with the block: it is whole, both marks are taken, the queue was asked, and the program is
/// not written down as one that timed out.
fn block_lost(r: &common::twin::Ran) -> Option<String> {
    let (answer, left) = &r[0];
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
    let c = compaction(&w, "slow queue", s);
    in_time(&w, &c, block_lost);
}

/// Starts beside each other, by the words of `$PLAN`: `N1` and `P1` make start 1, native or Perl's, and go on
/// once it waits in git or has ended; `g1` lets its git go on and waits for its end; `k1` ends it where it
/// waits, and its git, which would write into a later run's folder; `L` lays a later compaction's record. Each
/// start's answer is in a file of its own.
const STARTS: &str = "cat >\"$HOME/in\"
ended() { until [ -e \"$HOME/end$i\" ]; do sleep 0.05; done; }
for w in $PLAN; do
  i=${w#?}
  export START=$i
  case $w in
  N*) (\"$@\" <\"$HOME/in\" >\"$HOME/out$i\" & echo $! >\"$HOME/pid$i\"; wait $!; : >\"$HOME/end$i\") 2>/dev/null & ;;
  P*) (env -u STORE_HELPER perl \"$STORE_PLUGIN_ROOT/helper/main.pl\" hook SessionStart <\"$HOME/in\" >\"$HOME/out$i\" &
    echo $! >\"$HOME/pid$i\"; wait $!; : >\"$HOME/end$i\") 2>/dev/null & ;;
  g*) : >\"$HOME/go$i\"; ended ;;
  k*) kill -KILL \"$(cat \"$HOME/pid$i\")\" \"$(cat \"$HOME/pid-git$i\")\"; ended ;;
  L) mv \"$HOME/later\" \"$LATER\" ;;
  esac
  case $w in [NP]*) until [ -e \"$HOME/at$i\" ] || [ -e \"$HOME/end$i\" ]; do sleep 0.05; done ;; esac
done
wait
rm -f \"$HOME\"/pid*
exit 0";

/// Git's side of it: a start's first call waits for its word, inside git's own 2 s, and says when it gave up.
const WAITING_GIT: &str = "case \" $* \" in *' status '*)
  echo $$ >\"$HOME/pid-git$START\"
  : >\"$HOME/at$START\"
  n=0
  until [ -e \"$HOME/go$START\" ] || [ $n -gt 16 ]; do sleep 0.1; n=$((n+1)); done
  [ -e \"$HOME/go$START\" ] || : >\"$HOME/gave-up$START\" ;;
esac";

/// The records of a compaction that kept Claude Code's own form.
fn native_rec() -> String {
    CLASSIC_REC.replace("\"tags\":[]", "\"tags\":[\"native\"]")
}

/// A subagent's record: its start prints nothing.
fn agents(more: &str) -> String {
    let r = more.replace("\"agent_id\":null", "\"agent_id\":\"a1\"");
    r.replace(
        "\"resume_pref\":\"sessionstart\"",
        "\"resume_pref\":\"none\"",
    )
}

/// A nonce, its age in seconds, the record's other fields.
type Made = (&'static str, f64, String);

/// Some starts beside each other, and what Perl's own do.
struct Beside {
    name: &'static str,
    recs: Vec<Made>,
    /// `$PLAN`, with `s` for `N` or `P`.
    plan: &'static str,
    /// For each start words of its block; none: it prints nothing.
    says: &'static [&'static str],
    /// The records that a start took, and the blocks that were claimed.
    seen: &'static [&'static str],
    claimed: &'static [&'static str],
}

/// The names of the files in the session's folder `dir`.
fn names(l: &common::twin::Left, dir: &str) -> Vec<String> {
    let dir = at(&format!("/{dir}/"));
    let l = l.iter().filter_map(|f| f.0.to_str()?.strip_prefix(&dir));
    l.map(String::from).collect()
}

/// The same starts, all Perl's, all native and mixed in both orders, end the same: each prints what Perl's
/// prints, and every file is as Perl leaves it. Each record has evidence of its own, which its block names.
fn beside(tag: &str, cases: &[Beside]) {
    let w = world(tag);
    program(&w, "git", &format!("{WAITING_GIT}\n{SLOW_GIT}"));
    let path = format!("{}:/usr/bin:/bin", w.at("bin"));
    let (later, body) = record(N2, 1.0, &precompute(&native_rec()));
    let slot = format!(
        "{{\"v\":1,\"ts\":\"{}\",\"seq\":1,\"tasks\":[{{\"id\":\"b1\",\"type\":\"shell\",\"status\":\"running\"}}],\"crons\":[]}}\n",
        ago(60.0)
    );
    let mut bad = Vec::new();
    for b in cases {
        let c = scanned(Case::new(b.name)).file(&at("/bg/slot-0.json"), &slot);
        let mut c = b.recs.iter().fold(c, |c, (n, s, more)| rec(c, n, *s, more));
        for n in [N1, N2] {
            let row = format!("{{\"origin\":\"/e/of-{n}\",\"copy\":null,\"status\":\"ref-only\"}}");
            let row = format!("{{\"v\":1,\"evidence_rows\":[{row}]}}\n");
            c = c.file(&at(&format!("/checkpoint/{n}.json")), row);
        }
        if b.plan.contains('L') {
            c = c.file("home/later", &body);
        }
        // the starts of `who`, made again when a git gave up waiting or was too late for its own 2 s
        let run = |who: &str| {
            let mut plan = b.plan.to_string();
            for (i, h) in who.chars().enumerate() {
                plan = plan.replace(&format!("s{}", i + 1), &format!("{h}{}", i + 1));
            }
            let s = env(env(compact_start(), "PATH", &path), "PLAN", &plan);
            let mut s = env(s, "LATER", &w.at(&later));
            s.shell = Some(STARTS);
            let c = c.clone().step(s);
            let outs = |r: &common::twin::Ran| -> Vec<String> {
                let all = 1..=b.says.len();
                all.map(|i| text(&r[0].1, &format!("home/out{i}")))
                    .collect()
            };
            let all = (0..5).map(|_| w.run(Who::Native, &c));
            let mut all = all.map(|r| (outs(&r), r));
            let gave_up = |f: &str| f.starts_with("home/gave-up");
            let quick = all.find(|(o, r)| {
                !o.iter().any(|o| o.contains("ot measured ("))
                    && !r[0].1.iter().any(|f| gave_up(f.0.to_str().unwrap()))
            });
            quick.unwrap_or_else(|| panic!("{}, {who}: the machine is too slow", b.name))
        };
        let n = b.says.len();
        let (said, perl) = run(&"P".repeat(n));
        for (out, words) in said.iter().zip(b.says) {
            let good = out.contains(words) && out.is_empty() == words.is_empty();
            assert!(good, "{}, Perl: {said:?}", b.name);
        }
        assert_eq!(names(&perl[0].1, "ss-seen"), b.seen, "{}", b.name);
        assert_eq!(names(&perl[0].1, "resume-claimed"), b.claimed, "{}", b.name);
        let mixed: &[&str] = match n {
            2 => &["NN", "NP", "PN"],
            _ => &["NNN", "NPN", "PNP"],
        };
        for who in mixed {
            let (own, r) = run(who);
            let print = |l: &[String]| -> Vec<bool> { l.iter().map(|o| !o.is_empty()).collect() };
            if own != said {
                let (a, b) = (print(&own), print(&said));
                bad.push(format!("{}, {who}: who prints {a:?}, Perl {b:?}", c.name));
            }
            bad.extend(first_difference(&r, &perl).map(|d| format!("{}, {who}: {d}", c.name)));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Two starts at once, one of them perhaps a subagent's, whose payload is the main session's own: the second
/// leaves the record that the first measures for.
#[test]
fn a_second_start_leaves_the_record_of_one_that_waits() {
    let plan = "s1 s2 g2 g1";
    let main = || (N2, 3.0, CLASSIC_REC.to_string());
    beside(
        "startbeside",
        &[
            Beside {
                name: "a subagent's",
                recs: vec![(N1, 5.0, agents(CLASSIC_REC)), main()],
                plan,
                says: &["of-aaaa0002", ""],
                seen: &[N1, N2],
                claimed: &[N2],
            },
            Beside {
                name: "one record",
                recs: vec![main()],
                plan,
                says: &["of-aaaa0002", ""],
                seen: &[N2],
                claimed: &[N2],
            },
            Beside {
                name: "two records",
                recs: vec![(N1, 5.0, CLASSIC_REC.into()), main()],
                plan,
                says: &["of-aaaa0002", "of-aaaa0001"],
                seen: &[N1, N2],
                claimed: &[N1, N2],
            },
        ],
    );
}

/// The same after compactions that kept Claude Code's own form. What Perl does with the second start there is
/// no rule to keep: after a precompute's record it prints the block for a compaction nobody shaped, after two
/// of one actor the older one's whole block.
#[test]
fn a_second_start_after_a_native_compaction_is_as_perls() {
    let plan = "s1 s2 g2 g1";
    let main = || (N2, 3.0, native_rec());
    beside(
        "startnative",
        &[
            Beside {
                name: "one record",
                recs: vec![main()],
                plan,
                says: &["facts only", ""],
                seen: &[N2],
                claimed: &[N2],
            },
            Beside {
                name: "two records",
                recs: vec![(N1, 5.0, native_rec()), main()],
                plan,
                says: &["facts only", "of-aaaa0001"],
                seen: &[N1, N2],
                claimed: &[N1, N2],
            },
            Beside {
                name: "a subagent's",
                recs: vec![(N1, 5.0, agents(&native_rec())), main()],
                plan,
                says: &["facts only", ""],
                seen: &[N1, N2],
                claimed: &[N2],
            },
            Beside {
                name: "a precompute's",
                recs: vec![(N2, 3.0, precompute(&native_rec()))],
                plan,
                says: &["facts only", "hookSpecificOutput"],
                seen: &[N2],
                claimed: &[N2, "drawn-01"],
            },
        ],
    );
}

/// A start that is ended while it waits for git has its record's mark: no later start takes that record, and
/// a later compaction's start takes the later one.
#[test]
fn the_record_of_an_ended_start_is_no_later_ones() {
    let main = || (N2, 3.0, CLASSIC_REC.to_string());
    beside(
        "startended",
        &[
            Beside {
                name: "the older record's",
                recs: vec![(N1, 5.0, CLASSIC_REC.into()), main()],
                plan: "s1 s2 k2 g1 s3 g3",
                says: &["of-aaaa0002", "", ""],
                seen: &[N1, N2],
                claimed: &[N2],
            },
            Beside {
                name: "one beside it",
                recs: vec![main()],
                plan: "s1 s2 g2 k1 s3 g3",
                says: &["", "", ""],
                seen: &[N2],
                claimed: &[],
            },
            Beside {
                name: "a later compaction's",
                recs: vec![(N1, 5.0, native_rec())],
                plan: "s1 k1 L s2 g2",
                says: &["", "facts only"],
                seen: &[N1, N2],
                claimed: &[N2],
            },
        ],
    );
}

/// A start whose stdout is a full pipe: what the session's logs hold while it waits to print is put aside,
/// then the pipe is read.
const STUCK: &str = "exec 5<&0
p=\"$HOME/pipe\"
mkfifo \"$p\" && [ -p \"$p\" ] || exit 1
exec 3<>\"$p\"
perl -MFcntl -e 'sysopen(F, $ARGV[0], O_WRONLY | O_NONBLOCK) or die; for my $n (4096, 1) { 1 while syswrite(F, \"x\" x $n) }' \"$p\"
\"$@\" <&5 >\"$p\" 3>&- &
n=0
until [ -e \"$S/resume-claimed/$N\" ] || [ $n -gt 80 ]; do sleep 0.05; n=$((n+1)); done
sleep 0.5
cat \"$S.classic.jsonl\" >\"$HOME/rows-then\"
[ ! -e \"$S/stamps.log\" ] || echo >\"$HOME/stamps-then\"
exec 4<\"$p\"
cat <&4 3>&- &
exec 3>&- 4<&-
wait
rm \"$p\"
exit 0";

/// Once a block is claimed nobody else gives it: it is printed before both of its rows, which can wait for a
/// log's lock.
#[test]
fn a_block_is_printed_before_its_rows() {
    let w = world("startrows");
    program(&w, "git", SLOW_GIT);
    let path = format!("{}:/usr/bin:/bin", w.at("bin"));
    for (name, more) in [("ours", CLASSIC_REC.to_string()), ("native", native_rec())] {
        let s = env(env(compact_start(), "PATH", &path), "S", &w.at(&at("")));
        let mut s = env(s, "N", N1);
        s.shell = Some(STUCK);
        let c = rec(scanned(Case::new(name)), N1, 5.0, &more).step(s);
        in_time(&w, &c, |r| {
            let (out, left) = (String::from_utf8_lossy(&r[0].0.1), &r[0].1);
            let row = "\"ev\":\"resume_inject\"";
            let then = text(left, "home/rows-then");
            // no slow machine writes a row too early
            assert!(!then.contains(row), "{name}: {then}");
            assert!(text(left, "home/stamps-then").is_empty(), "{name}");
            let good = marks(left) == (true, true)
                && out.starts_with('x')
                && out.ends_with("}}\n")
                && then.contains("\"ev\":\"measure\"")
                && text(left, CLASSIC).contains(row)
                && !text(left, "/stamps.log").is_empty();
            let out = out.trim_start_matches('x');
            (!good).then(|| {
                format!(
                    "marks: {:?}, rows then: {then}, printed: {out}",
                    marks(left)
                )
            })
        });
    }
}

/// A git whose last call, the one that says whether a merge is under way, takes `$LAST_S` seconds.
const SLOW_LAST_GIT: &str = "case \" $* \" in
*' status '*) echo '## main' ;;
*' --short=12 '*) echo 000000000007 ;;
*' --git-common-dir '*) printf '/r/.git\\n/r\\n%040d\\n' 7 ;;
*) echo >\"$HOME/asked-last\"; sleep \"$LAST_S\"; printf '%s\\n/r\\n' \"$HOME/g\" ;;
esac";

/// A merge is never left out in silence because the hook's limit cut that call. One that got less time and
/// still answered is no cut one. One that took all of git's own time says nothing, as in Perl.
#[test]
fn a_cut_look_for_a_merge_is_told() {
    let w = world("startmerge");
    program(&w, "git", SLOW_LAST_GIT);
    let path = format!("{}:/usr/bin:/bin", w.at("bin"));
    let ours = CLASSIC_REC.to_string();
    let c = |n: &str, more: &str| {
        let c = scanned(Case::new(n)).file("home/g/MERGE_HEAD", "7\n");
        rec(c, N1, 5.0, more)
    };
    for (name, more, secs, words) in [
        ("ours", &ours, "1.6", "git: not measured (timeout)"),
        ("an answer in less time", &ours, "0", "merge in"),
        (
            "native",
            &native_rec(),
            "1.6",
            "Not measured (out of time): whether a merge or rebase is in progress.",
        ),
    ] {
        // 1.2 s are left for the waits, less than git's own 2
        let s = env(supervised(&w, "2.2", compact_start()), "LAST_S", secs);
        in_time(&w, &c(name, more).step(s), |r| {
            let out = String::from_utf8_lossy(&r[0].0.1);
            let asked = !text(&r[0].1, "home/asked-last").is_empty();
            (!asked || !out.contains(words)).then(|| format!("asked: {asked}, printed: [{out}]"))
        });
    }
    let free = |n: &str, secs: &str| {
        let s = env(env(compact_start(), "PATH", &path), "LAST_S", secs);
        c(n, &ours).step(s)
    };
    let ran = w.same(&[free("quick", "0"), free("git's own time", "2.5")]);
    let said = |i: usize| String::from_utf8_lossy(&ran[i][0].0.1).into_owned();
    let both = [said(0), said(1)].map(|s| (s.contains("git: branch main"), s.contains("merge in")));
    assert_eq!(
        both,
        [(true, true), (true, false)],
        "{} {}",
        said(0),
        said(1)
    );
}

/// A queue program that had all of its own time and did not answer has timed out, also when the time its end
/// took was the last of the hook's.
#[test]
fn a_queue_that_had_its_time_is_told_of() {
    let w = world("startblame");
    let mut s = ended_after(supervised(&w, "0", compact_start()), "8");
    // git takes 0.6 s, so the queue's own time ends 3.5 s after the helper's start, however slow git is. The
    // limit's ends 3.9 s after the fork: later, and before a program that ignores TERM is ended, 0.3 s on
    s.env
        .retain(|(k, _)| !matches!(*k, "STORE_HOOK_LIMIT" | "LATE" | "GIT_S"));
    let s = env(env(s, "STORE_HOOK_LIMIT", "4.5"), "LATE", "0.15");
    let c = compaction(&w, "slow queue", env(s, "GIT_S", "0.2"));
    in_time(&w, &c, |r| {
        let said = text(&r[0].1, "/queue-state.json");
        (!said.contains("\"why\":\"timeout\"")).then_some(said)
    });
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
    let c = compaction(&w, "slow launcher", s);
    in_time(&w, &c, |r| {
        let note = text(&r[0].1, "home/note");
        let native = note.contains("helper=native");
        block_lost(r)
            .or_else(|| (!native).then(|| "not native".into()))
            .map(|why| format!("{note} {why}"))
    });
}
