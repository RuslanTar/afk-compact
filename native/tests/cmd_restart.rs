//! `restart` against the Perl helper (tests/common/pair.rs): each call of the mod on the normal path
//! of both routes, each refusal of the gate and of the launcher check, the notes in every state,
//! damaged files. The launcher of these cases is the test's own process, and the processes between it
//! and Claude Code are STORE_TEST_PROC's table.
#![cfg(unix)]

mod common;

use common::pair::{Case, NOW_MS, SID, Side, Stage, case, same};

const TOKEN: &str = "0123456789abcdef";
const NONCE: &str = "00112233445566aa";
const OTHER: &str = "5e55a001-0c0f-4f1e-9a00-00000000a002";
const LAUNCH: &str = "@D/rt/L-0123456789abcdef";

/// A file of the session's folder.
fn own(name: &str) -> String {
    format!("w/.watch/{SID}/{name}")
}

/// A file of the launch folder.
fn launch(name: &str) -> String {
    format!("rt/L-{TOKEN}/{name}")
}

/// `restart <sub>` with the setting at `setting`.
fn call(sub: &str, setting: &str) -> Case {
    case("", &["restart", sub, "--sid", SID, "--root", "@D/w"])
        .option("restart_on_update", &format!("{setting:?}"))
}

fn launcher_json(more: &str) -> String {
    format!("{{\"proto\":1,\"token\":\"{TOKEN}\",\"pid\":@PID{more}}}")
}

/// The launch folder as the launcher makes it, two processes above Claude Code.
fn with_launcher(c: Case) -> Case {
    c.args(&["--launch", LAUNCH])
        .file(launch("launcher.json"), launcher_json(""))
        .file("proc", "4242 4100 zsh\n4100 @PID /bin/bash\n")
        .env("STORE_TEST_PROC", "@D/proc")
}

fn mode_json(mode: &str, at: i64) -> String {
    format!(
        "{{\"v\":1,\"stop_mode\":{mode},\"stop_effort\":\"high\",\"stop_at\":{at},\
         \"transcript\":\"@D/t/{SID}.jsonl\"}}\n"
    )
}

/// The session's own files: the last Stop's mode, a transcript, Claude Code's own cache.
fn with_session(c: Case) -> Case {
    c.file(
        own("restart-mode.json"),
        mode_json("\"default\"", NOW_MS - 1000),
    )
    .file(format!("t/{SID}.jsonl"), "{}\n")
    .file("acct/.claude.json", "{\"cachedGrowthBookFeatures\":{}}")
    .args(&["--from", "2.1.336", "--to", "2.1.337"])
}

/// A gate call of the terminal route that passes.
fn fg(setting: &str) -> Case {
    with_session(with_launcher(call("gate", setting)))
        .args(&["--route", "fg"])
        .env("STORE_TEST_RESTART_FG", "1")
}

fn state_json(flags: &str) -> String {
    format!("{{\"sessionId\":\"{SID}\",\"respawnFlags\":{flags}}}")
}

/// A gate call of the background route that passes.
fn bg(setting: &str) -> Case {
    with_session(call("gate", setting))
        .args(&["--route", "bg", "--job-dir", "@D/jobs/a1b2"])
        .file("jobs/a1b2/state.json", state_json("[\"--model\",\"opus\"]"))
        .env("STORE_TEST_RESTART_BG", "1")
}

const PASS: &str = "0 {\"ok\":true,\"why\":null,";

/// The gate's refusal for `why`.
fn no(why: &str) -> String {
    format!("0 {{\"ok\":false,\"why\":\"{why}\",")
}

#[test]
fn the_gate_passes_and_ends_at_its_ship_gates() {
    let stage = Stage::new("rs-gate");
    let mut all = vec![
        fg("on").wants(PASS),
        fg("shadow").wants(PASS),
        bg("on").wants(PASS),
        bg("shadow").wants(PASS),
        fg("on")
            .no_env("STORE_TEST_RESTART_FG")
            .wants(&no("fg-not-shipped")),
        fg("on")
            .env("STORE_TEST_RESTART_FG", "yes")
            .wants(&no("fg-not-shipped")),
        fg("shadow").no_env("STORE_TEST_RESTART_FG").wants(PASS),
        bg("on")
            .no_env("STORE_TEST_RESTART_BG")
            .wants(&no("bg-not-shipped")),
        bg("shadow").no_env("STORE_TEST_RESTART_BG").wants(PASS),
        fg("off").wants(&no("off")),
        fg("sometimes").wants(&no("off")),
        call("gate", "off").wants(&no("off")),
        case(
            &no("off"),
            &["restart", "gate", "--sid", SID, "--root", "@D/w"],
        ),
        // the setting is read from the settings file alone
        fg("on").arg("--restart-on-update").arg("off").wants(PASS),
        fg("off")
            .arg("--restart-on-update")
            .arg("on")
            .wants(&no("off")),
        fg("on")
            .env("STORE_TEST_OS", "MSWin32")
            .wants(&no("unsupported-os")),
        fg("on").env("STORE_TEST_OS", "linux").wants(PASS),
        fg("on").env("STORE_TEST_OS", "").wants(PASS),
        // a route that is no word of ours is the terminal one
        fg("on").with("--route", "x").wants(PASS),
        fg("on").without("--route").wants(PASS),
        // no log folder
        fg("on")
            .with("--root", "@D/repo/w")
            .dir("repo/.git/objects")
            .dir("repo/.git/refs")
            .file("repo/.git/HEAD", "ref: refs/heads/main\n")
            .wants(""),
    ];
    for flag in ["--from", "--to"] {
        for v in ["", "2.1", "2.1.x", "2.1.337-b", &"1".repeat(40)] {
            all.push(fg("on").with(flag, v).wants(&no("note-pattern")));
        }
        all.push(fg("on").without(flag).wants(&no("note-pattern")));
    }
    for (model, ok) in [
        ("claude-opus-5[1m]", true),
        ("", true),
        ("-x", false),
        ("a b", false),
        ("us.anthropic/x:1", true),
    ] {
        let want = if ok {
            PASS.to_string()
        } else {
            no("note-pattern")
        };
        all.push(fg("on").args(&["--model", model]).wants(&want));
    }
    let long = "m".repeat(101);
    all.push(
        fg("on")
            .args(&["--model", &long])
            .wants(&no("note-pattern")),
    );
    same(&stage, &all);
}

#[test]
fn the_launcher_check_refuses_as_perls() {
    let stage = Stage::new("rs-launcher");
    let bad = |why: &str| no(&format!("launcher-invalid:{why}"));
    let l = |json: &str| fg("on").file(launch("launcher.json"), json);
    let mut all = vec![
        fg("on").without("--launch").wants(&no("no-launcher")),
        fg("on").with("--launch", "").wants(&no("no-launcher")),
        fg("on").with("--launch", "rt").wants(&bad("relative")),
        fg("on").with("--launch", format!("{LAUNCH}//")).wants(PASS),
        fg("on")
            .with("--launch", "@D/nosuch")
            .wants(&bad("missing")),
        fg("on").with("--launch", "/").wants("0 {\"ok\":false,"),
        fg("on").with("--launch", "//").wants("0 {\"ok\":false,"),
        fg("on")
            .with("--launch", "@D/link")
            .link("link", LAUNCH)
            .wants(&bad("symlink")),
        fg("on").mode(&launch(""), 0o755).wants(&bad("mode")),
        fg("on").mode(&launch(""), 0o1700).wants(&bad("mode")),
        fg("on").mode("rt", 0o750).wants(&bad("runtime-mode")),
        fg("on")
            .with("--launch", "@D/rl/L-0123456789abcdef")
            .link("rl", "@D/rt")
            .wants(&bad("runtime-symlink")),
        fg("on")
            .with("--launch", "@D/rt/x")
            .dir("rt/x")
            .wants(&bad("name")),
        fg("on")
            .no_file(&launch("launcher.json"))
            .dir("rt/L-0123456789abcdef")
            .wants(&bad("no-launcher-json")),
        l("[]").wants(&bad("no-launcher-json")),
        l("{").wants(&bad("no-launcher-json")),
        l("{}").wants(&bad("proto")),
        l("{\"proto\":2}").wants(&bad("proto")),
        l("{\"proto\":true}").wants(&bad("proto")),
        l("{\"proto\":\"1\"}").wants(&bad("token")),
        l("{\"proto\":1.0,\"token\":\"0123456789abcdee\"}").wants(&bad("token")),
        l(&format!("{{\"proto\":1,\"token\":\"{TOKEN}\"}}")).wants(&bad("pid")),
        l(&format!(
            "{{\"proto\":1,\"token\":\"{TOKEN}\",\"pid\":\"x1\"}}"
        ))
        .wants(&bad("pid")),
        l(&format!("{{\"proto\":1,\"token\":\"{TOKEN}\",\"pid\":0}}")).wants(&bad("pid")),
        l(&format!(
            "{{\"proto\":1,\"token\":\"{TOKEN}\",\"pid\":\"@PID\"}}"
        ))
        .wants(PASS),
        // no process has so high a number
        l(&format!(
            "{{\"proto\":1,\"token\":\"{TOKEN}\",\"pid\":99999998}}"
        ))
        .wants(&bad("dead")),
        // a process of another user runs, but is not above
        l(&format!("{{\"proto\":1,\"token\":\"{TOKEN}\",\"pid\":1}}")).wants(&bad("not-ancestor")),
        fg("on")
            .file("proc", "4242 4100 zsh\n4100 @PID /x/bin/claude\n")
            .wants(&bad("nested")),
        fg("on")
            .file(
                "proc",
                "4242 4100 zsh\n4100 @PID /x/claude/versions/2.1.3\n",
            )
            .wants(&bad("nested")),
        fg("on")
            .file("proc", "4242 4100 zsh\n4100 1 bash\n")
            .wants(&bad("not-ancestor")),
        fg("on")
            .file("proc", "4242 4100 zsh\n")
            .wants(&bad("not-ancestor")),
        fg("on").file("proc", "").wants(&bad("not-ancestor")),
        // the binding
        fg("on").file(launch("sid"), format!("{SID}\n")).wants(PASS),
        fg("on").file(launch("sid"), SID).wants(PASS),
        fg("on")
            .file(launch("sid"), format!("{OTHER}\n"))
            .wants(&bad("other-session")),
        fg("on")
            .file(launch("sid"), "")
            .wants(&bad("other-session")),
        fg("on")
            .link(&launch("sid"), "@D/proc")
            .wants(&bad("other-session")),
        fg("on").dir(&launch("sid")).wants(&bad("other-session")),
        fg("on")
            .file(launch("sid"), "s")
            .mode(&launch("sid"), 0)
            .wants(&bad("other-session")),
        fg("on")
            .file(
                launch("sid"),
                format!("{OTHER}\n4242 Tue Oct 20 14:05:12 2026\n"),
            )
            .wants(PASS),
        fg("on")
            .file(
                launch("sid"),
                format!("{OTHER}\n99999998 Tue Oct 20 14:05:12 2026\n"),
            )
            .wants(PASS),
        fg("on")
            .file(
                launch("sid"),
                format!("{OTHER}\n@PID Tue Oct 20 14:05:12 2020\n"),
            )
            .wants(PASS),
        fg("on")
            .file(launch("sid"), format!("{OTHER}\n4242 \n"))
            .wants(&bad("other-session")),
        fg("on")
            .file(launch("sid"), format!("{OTHER}\n04242 x\n"))
            .wants(&bad("other-session")),
        fg("on")
            .file(launch("sid"), format!("{OTHER}\n4242 x\nmore\n"))
            .wants(&bad("other-session")),
        // shadow notes what the launcher check says, and goes on
        fg("shadow").without("--launch").wants(PASS),
        fg("shadow").file(launch("sid"), "x").wants(PASS),
    ];
    // eight processes above, and one more
    for n in [8, 9] {
        let mut table = "4242 101 zsh\n".to_string();
        for i in 1..n {
            let up = if i == n - 1 {
                "@PID".to_string()
            } else {
                (101 + i).to_string()
            };
            table += &format!("{} {up} sh\n", 100 + i);
        }
        let want = if n == 8 {
            PASS.to_string()
        } else {
            bad("not-ancestor")
        };
        all.push(fg("on").file("proc", table).wants(&want));
    }
    // what the launch made available
    let mode = |m: &str| own_mode(fg("on"), m);
    all.extend([
        mode("bypassPermissions")
            .wants(&no("mode-unknown"))
            .file(own("restart-mode.json"), "{}"),
        with_turn(mode("bypassPermissions")).wants(&no("bypass-not-available")),
        with_turn(mode("bypassPermissions"))
            .file(
                launch("launcher.json"),
                launcher_json(",\"bypass_ok\":true"),
            )
            .wants(PASS),
        with_turn(mode("bypassPermissions"))
            .file(launch("launcher.json"), launcher_json(",\"bypass_ok\":1"))
            .wants(&no("bypass-not-available")),
    ]);
    let flags = |f: &str| l(&launcher_json(&format!(",\"file_flags\":{f}")));
    all.extend([
        flags("[\"@D/proc\"]").wants(PASS),
        flags("\"@D/none\"").wants(PASS),
        flags("[\"@D/proc\",\"@D/none\"]").wants(&no("launch-file")),
        flags("[\"proc\"]").wants(&no("launch-file")),
        flags("[null]").wants(&no("launch-file")),
        flags("[\"@D/rt\"]").wants(&no("launch-file")),
        flags("[\"@D/shut\"]")
            .file("shut", "")
            .mode("shut", 0)
            .wants(&no("launch-file")),
    ]);
    let s = NOW_MS / 1000;
    let stamps = |t: String| fg("on").file(launch("stamps"), t);
    all.extend([
        stamps(format!("{}\n{}\n", s - 1, s - 2)).wants(PASS),
        stamps(format!("{}\n{}\n{}\n", s - 1, s - 2, s - 3599)).wants(&no("launcher-cap")),
        stamps(format!("{}\n{}\n{}", s - 1, s - 2, s - 3600)).wants(PASS),
        stamps(format!("{}\n x\n0{}\n\n{}\n", s - 1, s - 2, s - 3)).wants(PASS),
    ]);
    same(&stage, &all);
}

fn own_mode(c: Case, mode: &str) -> Case {
    c.file(
        own("restart-mode.json"),
        mode_json(&format!("{mode:?}"), NOW_MS - 1000),
    )
}

/// The last turn began before the last Stop.
fn with_turn(c: Case) -> Case {
    c.args(&["--turn-at", &(NOW_MS - 5000).to_string()])
}

#[test]
fn the_mode_and_the_rest_of_the_gate_are_perls() {
    let stage = Stage::new("rs-mode");
    let modes = [
        "acceptEdits",
        "auto",
        "bypassPermissions",
        "default",
        "dontAsk",
        "plan",
    ];
    let mut all = Vec::new();
    // every mode read against every launch mode
    for read in modes {
        for launched in modes {
            let lj = launcher_json(&format!(
                ",\"bypass_ok\":true,\"launch_mode\":\"{launched}\""
            ));
            all.push(own_mode(fg("on"), read).file(launch("launcher.json"), lj));
        }
        all.push(with_turn(own_mode(bg("on"), read)));
        all.push(own_mode(bg("on"), read));
    }
    let seen =
        |mode: &str, at: i64| fg("on").args(&["--seen-mode", mode, "--seen-at", &at.to_string()]);
    all.extend([
        with_turn(seen("plan", NOW_MS)).wants("0 {\"ok\":true"),
        with_turn(seen("plan", NOW_MS - 1000)),
        with_turn(seen("plan", NOW_MS - 1001)),
        with_turn(seen("Plan", NOW_MS)),
        seen("plan", NOW_MS).with("--turn-at", (NOW_MS + 1000).to_string()),
        seen("acceptEdits", NOW_MS).with("--turn-at", (NOW_MS + 1001).to_string()),
        seen("plan", 0)
            .file(own("restart-mode.json"), "{}")
            .wants(&no("mode-unknown")),
        seen("plan", 5)
            .no_file(&own("restart-mode.json"))
            .wants(&no("transcript")),
        fg("on")
            .file(own("restart-mode.json"), "[1]")
            .wants(&no("mode-unknown")),
        fg("on")
            .file(own("restart-mode.json"), mode_json("[]", 5))
            .wants(&no("mode-unknown")),
        fg("on")
            .file(own("restart-mode.json"), mode_json("true", 5))
            .wants(&no("mode-unknown")),
    ]);
    let effort = |e: &str| {
        let j = mode_json("\"default\"", 5).replace("\"high\"", e);
        fg("on").file(own("restart-mode.json"), j)
    };
    all.extend(["\"max\"", "\"none\"", "\"\"", "null", "[]", "7"].map(effort));
    // background work
    let slot = |s: &str| fg("on").file(own("bg/slot-1.json"), s);
    let shadow = |s: &str| fg("shadow").file(own("bg/slot-1.json"), s);
    let tasks = "{\"seq\":3,\"tasks\":[{\"type\":\"shell\"},{\"type\":\"agent\"},{},7,{\"type\":\"shell\"}]}";
    all.extend([
        slot(tasks).wants(&no("background-work")),
        shadow(tasks).wants(PASS),
        slot("{\"seq\":3,\"tasks\":[{\"type\":\"\u{e9}\"},{\"type\":5}]}")
            .wants(&no("background-work")),
        slot("{\"seq\":3,\"tasks\":[],\"crons\":[1]}").wants(&no("crons")),
        shadow("{\"seq\":3,\"crons\":[1]}").wants(&no("crons")),
        slot("{\"seq\":3,\"tasks\":{},\"crons\":{}}").wants(PASS),
        slot(tasks)
            .file(own("bg/slot-2.json"), "{\"seq\":4}")
            .wants(PASS),
        slot("{").wants(PASS),
        // a `seq` that is no number is above every number
        slot("{\"seq\":4,\"tasks\":[]}")
            .file(own("bg/slot-2.json"), "{\"seq\":[],\"crons\":[\"a\"]}")
            .wants(&no("crons")),
        shadow("{\"seq\":{},\"crons\":[\"a\"]}")
            .file(own("bg/slot-2.json"), "{\"seq\":4,\"tasks\":[]}")
            .wants(&no("crons")),
        slot("{\"seq\":4,\"tasks\":[]}")
            .file(own("bg/slot-2.json"), "{\"seq\":true,\"crons\":[1]}")
            .wants(PASS),
    ]);
    // the transcript
    let t = format!("t/{SID}.jsonl");
    all.extend([
        fg("on").no_file(&t).wants(&no("transcript")),
        fg("on").file(&t, "").wants(&no("transcript")),
        fg("on").no_file(&t).dir(&t).wants(&no("transcript")),
        fg("on").no_file(&t).link(&t, "@D/proc").wants(PASS),
        fg("on")
            .file(
                own("restart-mode.json"),
                mode_json("\"default\"", 5).replace("/t/", "/t/x"),
            )
            .wants(&no("transcript")),
    ]);
    // a version that is held
    let held = |j: &str| fg("on").file("acct/.claude.json", j);
    let max = |v: &str| {
        let c = format!("{{\"tengu_max_version_config\":{{\"external\":{v}}}}}");
        held(&format!("{{\"cachedGrowthBookFeatures\":{c}}}"))
    };
    all.extend([
        max("\"2.1.336\"").wants(&no("on-hold")),
        max("\"2.1.337\"").wants(PASS),
        max("\"2.2.0\"").wants(PASS),
        max("\"2.1.99\"").wants(&no("on-hold")),
        // numbers past what a float holds
        max("\"2.1.9007199254740992\"")
            .with("--to", "2.1.9007199254740993")
            .wants(&no("on-hold")),
        max("\"2.1.9007199254740993\"")
            .with("--to", "2.1.9007199254740992")
            .wants(PASS),
        max("null").wants(PASS),
        max("\"\"").wants(&no("version-unknown")),
        max("\"soon\"").wants(&no("version-unknown")),
        max("[2]").wants(&no("version-unknown")),
        held("{}").wants(PASS),
        held("{\"cachedGrowthBookFeatures\":false}").wants(&no("version-unknown")),
        held("{\"cachedGrowthBookFeatures\":{\"tengu_max_version_config\":\"x\"}}")
            .wants(&no("version-unknown")),
        held("x").wants(&no("version-unknown")),
        held("[]").wants(&no("version-unknown")),
        fg("on").no_file("acct/.claude.json").wants(&no("version-unknown")),
        fg("on").no_file("acct/.claude.json").link("acct/.claude.json", "@D/proc")
            .wants(&no("version-unknown")),
        max("\"2.1.336\"").env("CLAUDE_CONFIG_DIR", "@D/cfg//").file("cfg/.claude.json", "{}"),
        max("\"2.1.336\"").env("CLAUDE_CONFIG_DIR", "").wants(""),
        // the background route takes a version it does not check
        bg("on").with("--to", "2.1.400").wants(PASS),
        bg("on").with("--to", "").wants(PASS),
        bg("on").with("--to", "3").file(
            "acct/.claude.json",
            "{\"cachedGrowthBookFeatures\":{\"tengu_max_version_config\":{\"external\":\"2.9.9\"}}}",
        ).wants(&no("on-hold")),
    ]);
    same(&stage, &all);
}

#[test]
fn a_jobs_flags_are_judged_as_perl_judges_them() {
    let stage = Stage::new("rs-job");
    let job = |j: &str| bg("on").file("jobs/a1b2/state.json", j);
    let flags = |f: &str| job(&state_json(f));
    let mut all = vec![
        bg("on").without("--job-dir").wants(&no("job-unknown")),
        bg("on")
            .with("--job-dir", "jobs/a1b2")
            .wants(&no("job-unknown")),
        bg("on")
            .with("--job-dir", "@D/jobs/none")
            .wants(&no("job-unknown")),
        bg("on").with("--job-dir", "@D/jobs/a1b2//").wants(PASS),
        bg("on")
            .with("--job-dir", "@D/jobs/.x")
            .file("jobs/.x/state.json", state_json("[]"))
            .wants(&no("job-unknown")),
        bg("on").with("--job-dir", "/").wants(&no("job-unknown")),
        bg("on")
            .no_file("jobs/a1b2/state.json")
            .dir("jobs/a1b2")
            .wants(&no("job-unknown")),
        job("{").wants(&no("job-unknown")),
        job("{\"respawnFlags\":[]}").wants(&no("job-unknown")),
        job(&state_json("[]").replace("a001\"", "a002\"")).wants(&no("job-unknown")),
        job(&format!("{{\"sessionId\":\"{SID}\"}}")).wants(&no("restriction-lost")),
        flags("null").wants(&no("restriction-lost")),
        flags("\"--model x\"").wants(&no("restriction-lost")),
        flags("[null]").wants(&no("restriction-lost")),
        flags("[\"--model\",[]]").wants(&no("restriction-lost")),
        flags("[true]").wants(&no("restriction-lost")),
        flags("[7,-7]").wants(&no("restriction-lost")),
    ];
    let mut lists: Vec<Vec<&str>> = vec![
        vec![],
        vec!["a prompt"],
        vec!["--model", "opus", "--effort", "high"],
        vec!["--model"],
        vec!["--model=opus"],
        vec!["-m", "opus"],
        vec!["-m=opus"],
        vec!["--allowed-tools", "Bash", "Read", "--verbose"],
        vec!["--allowed-tools", "--verbose"],
        vec!["--allowed-tools=Bash", "Read"],
        vec!["--allowed-tools"],
        vec!["--settings", "--odd"],
        vec!["--verbose=1"],
        vec!["--resume", "x", "y", "--model", "z"],
        vec!["--print"],
        vec!["--print", "--model", "x"],
        vec!["--", "x"],
        vec!["-"],
        vec!["--\u{e9}"],
        vec!["--dangerously-skip-permissions"],
        vec!["--allow-dangerously-skip-permissions"],
        vec!["--permission-mode", "plan"],
        vec!["--permission-mode", "default"],
        vec!["--permission-mode", "bypassPermissions"],
        vec!["--permission-mode=bypassPermissions"],
        vec!["--permission-mode=dontAsk"],
        vec!["--permission-mode"],
        vec!["--permission-mode=", "auto"],
        vec!["x", "--permission-mode", "auto", "--name", "--resume"],
    ];
    // each flag Perl knows, alone, with a value and with two
    let pm =
        std::fs::read_to_string(common::pair::repo().join("plugin/helper/lib/restart.pm")).unwrap();
    let known: Vec<String> = ["KEEP_VAL", "KEEP_BOOL", "DROP_OK"]
        .iter()
        .flat_map(|name| {
            let l = &pm[pm.find(&format!("our @{name} =")).unwrap()..];
            let l = &l[l.find("qw(").unwrap() + 3..];
            let l = l[..l.find(')').unwrap()].split_whitespace();
            l.map(str::to_string).collect::<Vec<_>>()
        })
        .collect();
    assert!(known.len() > 80, "{}", known.len());
    for f in &known {
        lists.push(vec![f, "one", "two"]);
    }
    for l in lists {
        let json = format!("{l:?}").replace("\\u{e9}", "\u{e9}");
        let c = flags(&json);
        // a version whose keep-set was checked, and one that was not
        all.push(c.clone());
        all.push(c.clone().with("--to", "2.1.400"));
        all.push(own_mode(with_turn(c), "bypassPermissions"));
    }
    same(&stage, &all);
}

fn arm(route: &str) -> Case {
    let c = call("arm", "on").args(&["--route", route, "--nonce", NONCE, "--from", "2.1.336"]);
    c.args(&["--to", "2.1.337", "--mode", "default"])
        .env("STORE_TEST_RESTART_FG", "1")
        .env("STORE_TEST_RESTART_BG", "1")
}

#[test]
fn arm_binds_and_writes_the_notes_perl_writes() {
    let stage = Stage::new("rs-arm");
    let ok = format!("0 {{\"ok\":true,\"why\":null,\"token\":\"{TOKEN}\"}}\n");
    let f = || with_launcher(arm("fg")).wants(&ok);
    let b = || {
        arm("bg")
            .args(&["--job-dir", "@D/jobs/a1b2/"])
            .wants("0 {\"ok\":true,\"why\":null,\"token\":null}\n")
    };
    let refused = |why: &str| format!("0 {{\"ok\":false,\"why\":\"{why}\",\"token\":null}}\n");
    let bound = |text: String| f().file(launch("sid"), text);
    let mut all = vec![
        f(),
        b(),
        f().args(&[
            "--continue",
            "1",
            "--effort",
            "xhigh",
            "--model",
            "opus",
            "--load-id",
            "ab12",
        ]),
        f().args(&["--continue", "yes", "--load-id", "XY"]),
        b().args(&["--load-id", &"f".repeat(33), "--continue", "1"]),
        f().args(&["--now-ms", "1792580712999"]),
        f().args(&["--now-ms", "soon"]),
        f().no_env("STORE_TEST_RESTART_FG")
            .wants(&refused("fg-not-shipped")),
        b().no_env("STORE_TEST_RESTART_BG")
            .wants(&refused("bg-not-shipped")),
        b().without("--job-dir").wants(&refused("job-unknown")),
        b().with("--job-dir", "@D/jobs/a b")
            .wants(&refused("job-unknown")),
        f().without("--launch").wants(&refused("no-launcher")),
        f().option("restart_on_update", "\"shadow\"")
            .wants(&refused("off")),
        // the binding
        bound(format!("{SID}\n4242 Tue Oct 20 14:05:12 2026\n")),
        bound(format!("{SID}\n")),
        bound(format!("{SID}\n99999998 Tue Oct 20 14:05:12 2026\n")),
        bound(format!("{OTHER}\n4242 Tue Oct 20 14:05:12 2026\n")),
        bound(format!("{OTHER}\n")).wants(&refused("launcher-invalid:other-session")),
        // a start time with no text, or of more than a line, is not written
        f().env("STORE_TEST_CLAUDE_PID", "4242:"),
        f().env("STORE_TEST_CLAUDE_PID", format!("4242:{}", "x".repeat(65))),
        f().env(
            "STORE_TEST_CLAUDE_PID",
            "4242:mar. 20 oct. 14:05:12 2026 \u{e9}",
        ),
        // files that are there
        f().file(launch("restart.note"), "old")
            .file(launch("restart.note.tmp"), "older")
            .file(own("restart.json"), "x"),
        f().link(&launch("restart.note.tmp"), "@D/proc"),
        f().dir(&launch("restart.note.tmp"))
            .wants("70 error: create restart.note: "),
        f().dir(&launch("restart.note/x"))
            .wants("70 error: rename restart.note: "),
        f().mode(&launch(""), 0o500).wants(""),
        b().dir(&own("restart.json/x")).wants("70 error: rename "),
    ];
    for (flag, v) in [
        ("--nonce", "00112233445566AA"),
        ("--nonce", ""),
        ("--from", "2.1"),
        ("--to", "x"),
        ("--mode", "Default"),
        ("--mode", ""),
        ("--effort", "huge"),
        ("--model", "-x"),
    ] {
        all.push(f().with(flag, v).wants(&refused("note-pattern")));
        all.push(b().with(flag, v).wants(&refused("note-pattern")));
    }
    for flag in ["--nonce", "--from", "--to", "--mode"] {
        all.push(f().without(flag).wants(&refused("note-pattern")));
    }
    // a session id that is no UUID
    all.push(b().with("--sid", "abc").wants(&refused("note-pattern")));
    same(&stage, &all);
}

/// A launch note with these values in place of the usual ones.
fn l_note(edit: &[(&str, &str)]) -> String {
    let kv = [
        ("proto", "1"),
        ("state", "armed"),
        ("token", TOKEN),
        ("sid", SID),
        ("nonce", NONCE),
        ("at", "1792580000"),
        ("exiting_at", ""),
        ("from", "2.1.336"),
        ("to", "2.1.337"),
        ("model", ""),
        ("effort", ""),
        ("mode", "plan"),
    ];
    let value = |k: &str, v: &str| {
        let new = edit.iter().find(|(n, _)| *n == k);
        new.map_or(v.to_string(), |(_, v)| v.to_string())
    };
    kv.iter()
        .map(|(k, v)| format!("{k}={}\n", value(k, v)))
        .collect()
}

/// A carry note with these JSON values in place of the usual ones.
fn c_note(route: &str, state: &str, at: i64, edit: &[(&str, &str)]) -> String {
    let (at, token) = (at.to_string(), format!("{TOKEN:?}"));
    let [sid, nonce, route, state] = [SID, NONCE, route, state].map(|v| format!("{v:?}"));
    let kv = [
        ("v", "1"),
        ("route", &route),
        ("state", &state),
        ("sid", &sid),
        ("nonce", &nonce),
        ("from", "\"2.1.336\""),
        ("to", "\"2.1.337\""),
        ("at", &at),
        ("exiting_at", "null"),
        ("continue", "true"),
        ("launch_token", &token),
        ("job_short", "\"a1b2\""),
        ("load_id", "null"),
    ];
    let value = |k: &str, v: &str| {
        let new = edit.iter().find(|(n, _)| *n == k);
        new.map_or(v.to_string(), |(_, v)| v.to_string())
    };
    let all: Vec<String> = kv
        .iter()
        .map(|(k, v)| format!("\"{k}\":{}", value(k, v)))
        .collect();
    format!("{{{}}}\n", all.join(","))
}

const STATES: [&str; 7] = [
    "armed",
    "exiting",
    "go",
    "sent",
    "cancelled",
    "failed",
    "reported",
];

#[test]
fn set_moves_both_notes_as_perl_does() {
    let stage = Stage::new("rs-set");
    let set = |state: &str| {
        call("set", "on")
            .args(&["--nonce", NONCE, "--state", state, "--launch", LAUNCH])
            .file(launch("restart.note"), l_note(&[]))
            .file(own("restart.json"), c_note("fg", "armed", NOW_MS - 9, &[]))
            .env("STORE_TEST_RESTART_FG", "1")
    };
    let mut all = Vec::new();
    for to in STATES {
        all.push(set(to).args(&["--exiting-at", "1792580712000"]));
        all.push(set(to).no_env("STORE_TEST_RESTART_FG"));
        all.push(set(to).option("restart_on_update", "\"off\""));
        for from in STATES {
            let c = set(to).file(own("restart.json"), c_note("fg", from, 5, &[]));
            all.push(c.file(launch("restart.note"), l_note(&[("state", from)])));
        }
    }
    let l = |edit: &[(&str, &str)]| set("cancelled").file(launch("restart.note"), l_note(edit));
    let raw = |t: &str| set("cancelled").file(launch("restart.note"), t);
    let c = |t: String| set("cancelled").file(own("restart.json"), t);
    let say =
        |l: &str, c: &str| format!("0 {{\"ok\":true,\"l\":\"{l}\",\"c\":\"{c}\",\"why\":null}}\n");
    let usage = "0 {\"ok\":false,\"l\":\"absent\",\"c\":\"absent\",\"why\":\"usage\"}\n";
    all.extend([
        set("done").wants(usage),
        set("").wants(usage),
        set("cancelled").without("--state").wants(usage),
        set("cancelled").with("--nonce", "x").wants(usage),
        set("cancelled").without("--nonce").wants(usage),
        set("cancelled").wants(&say("written", "written")),
        set("cancelled")
            .without("--launch")
            .wants(&say("absent", "written")),
        set("cancelled")
            .with("--launch", format!("{LAUNCH}/"))
            .wants(&say("written", "written")),
        set("cancelled")
            .mode(&launch(""), 0o755)
            .wants(&say("absent", "written")),
        set("cancelled")
            .no_file(&launch("restart.note"))
            .dir("rt/L-0123456789abcdef")
            .wants(&say("absent", "written")),
        set("cancelled")
            .no_file(&own("restart.json"))
            .wants(&say("written", "absent")),
        set("cancelled")
            .args(&["--exiting-at", "0"])
            .wants(&say("written", "written")),
        l(&[("nonce", "ffff2233445566aa")]).wants(&say("mismatch", "written")),
        l(&[("sid", OTHER)]).wants(&say("mismatch", "written")),
        raw("").wants(&say("mismatch", "written")),
        raw(&l_note(&[]).replace('\n', "\r\n")).wants(&say("mismatch", "written")),
        raw(&(l_note(&[]) + "\n\n")).wants(&say("written", "written")),
        raw(&(l_note(&[]) + "x=1\n")).wants(&say("mismatch", "written")),
        raw(&(l_note(&[]) + "to=2.1.3\n")).wants(&say("mismatch", "written")),
        raw(&l_note(&[]).replace("proto=1\n", "")).wants(&say("mismatch", "written")),
        raw(&l_note(&[]).replace("proto=1\n", "\nproto=1\n")).wants(&say("mismatch", "written")),
        set("cancelled")
            .no_file(&launch("restart.note"))
            .link(&launch("restart.note"), "@D/x")
            .wants(&say("absent", "written")),
        c("{}".into()).wants(&say("written", "mismatch")),
        c("[]".into()).wants(&say("written", "absent")),
        c("x".into()).wants(&say("written", "absent")),
        c(c_note("fg", "armed", 5, &[("nonce", "\"x\"")])).wants(&say("written", "mismatch")),
        c(c_note("fg", "armed", 5, &[("sid", "null")])).wants(&say("written", "mismatch")),
        // what the note holds goes back as it was read
        c(c_note(
            "fg",
            "armed",
            5,
            &[
                ("from", "7"),
                ("to", "\"7\""),
                ("continue", "\"0\""),
                ("job_short", "{\"b\":1,\"a\":[\"\u{e9}\",1.50]}"),
                ("load_id", "\"\u{e9}\""),
            ],
        ))
        .wants(&say("written", "written")),
        // a lock that a dead helper left, and one that is none
        set("go")
            .file(own("restart.lock"), "garbage\n")
            .wants(&say("written", "written")),
        set("go")
            .dir(&own("restart.lock"))
            .wants("70 error: lock open "),
    ]);
    for (k, v) in [
        ("proto", "2"),
        ("state", "sent"),
        ("token", "x"),
        ("at", "0"),
        ("at", "123456789012"),
        ("exiting_at", "5"),
        ("exiting_at", "x"),
        ("from", ""),
        ("model", "a=b"),
        ("model", "a/b"),
        ("effort", "low"),
        ("mode", "x"),
    ] {
        all.push(l(&[(k, v)]));
    }
    same(&stage, &all);
}

#[test]
fn claim_takes_the_note_perl_takes() {
    let stage = Stage::new("rs-claim");
    let note = |c: Case, t: String| c.file(own("restart.json"), t);
    let fg = || {
        note(call("claim", "on"), c_note("fg", "go", NOW_MS - 5000, &[]))
            .args(&["--load-id", "ab12", "--launch", LAUNCH])
            .file(launch("restart.used"), l_note(&[("state", "go")]))
            .wants("0 {\"claimed\":true,\"why\":null,\"route\":\"fg\"")
    };
    let bg = || {
        note(
            call("claim", "off"),
            c_note("bg", "sent", NOW_MS - 5000, &[]),
        )
        .args(&["--load-id", "ab12", "--bg"])
        .wants("0 {\"claimed\":true,\"why\":null,\"route\":\"bg\"")
    };
    let why = |w: &str| format!("0 {{\"claimed\":false,\"why\":\"{w}\",");
    let used = |t: &str| fg().file(launch("restart.used"), t).wants(&why("no-proof"));
    let mut all = vec![
        fg(),
        bg(),
        fg().with("--load-id", "XY"),
        fg().without("--load-id"),
        fg().with("--launch", format!("{LAUNCH}///")),
        bg().file(own("restart.claimed-ab12.json"), "old"),
        bg().dir(&own("restart.claimed-ab12.json"))
            .wants(&why("taken")),
        bg().arg("--bg=0").wants(&why("no-proof")),
        call("claim", "on").wants(&why("none")),
        bg().file(own("restart.json"), "x").wants(&why("none")),
        fg().without("--launch").wants(&why("no-proof")),
        fg().with("--launch", "@D/rt").wants(&why("no-proof")),
        fg().mode(&launch(""), 0o755).wants(&why("no-proof")),
        fg().no_file(&launch("restart.used"))
            .dir("rt/L-0123456789abcdef")
            .wants(&why("no-proof")),
        used(""),
        used(&l_note(&[("nonce", "ffff2233445566aa")])),
        used(&l_note(&[("sid", OTHER)])),
        used(&format!("sid={SID}\r\nnonce={NONCE}\n")),
        used(&format!("nonce=x\nsid=x\nsid={SID}\nnonce={NONCE}")).wants("0 {\"claimed\":true"),
        used(&format!(" nonce={NONCE}\nsid={SID}\n")),
        fg().args(&["--now-ms", &(NOW_MS + 1).to_string()]),
    ];
    for route in ["fg", "bg", "x"] {
        for state in STATES {
            // new, at the limit's two sides, and from the future
            for age in [5000, 599_999, 600_000, -1] {
                let t = c_note(route, state, NOW_MS - age, &[]);
                all.push(note(fg(), t.clone()).args(&["--bg"]).wants(""));
            }
        }
    }
    for (k, v) in [
        ("sid", format!("{OTHER:?}")),
        ("nonce", "\"x\"".into()),
        ("nonce", "null".into()),
        ("at", "null".into()),
        ("at", format!("\"{}\"", NOW_MS - 4)),
        ("at", format!("{}.5", NOW_MS - 4)),
        ("from", "[1,\"a\"]".into()),
        ("to", "12".into()),
        ("continue", "0".into()),
        ("continue", "\"false\"".into()),
        ("launch_token", "null".into()),
        ("launch_token", "[]".into()),
        ("route", "true".into()),
    ] {
        all.push(note(fg(), c_note("fg", "go", NOW_MS - 5, &[(k, &v)])).wants(""));
        all.push(note(bg(), c_note("bg", "sent", NOW_MS - 5, &[(k, &v)])).wants(""));
    }
    // Perl warns that such a time is no number
    let odd = |v: &str| {
        note(bg(), c_note("bg", "sent", 0, &[("at", v)]))
            .wants("")
            .warns()
    };
    all.extend([odd("\"soon\""), odd("\"\""), odd("\"12x\"")]);
    // times past what a float holds, one from the future; a time that is no number
    let at = |now: &str, v: &str| {
        note(bg(), c_note("bg", "sent", 0, &[("at", v)])).args(&["--now-ms", now])
    };
    for (now, v, want) in [
        ("9007199254740992", "9007199254740993", why("no-proof")),
        ("9007199254740992", "\"9007199254740993\"", why("no-proof")),
        (
            "9007199254740993",
            "9007199254740992",
            "0 {\"claimed\":true".into(),
        ),
        ("5", "[]", why("no-proof")),
        ("5", "{}", why("no-proof")),
        ("5", "true", "0 {\"claimed\":true".into()),
    ] {
        all.push(at(now, v).wants(&want));
    }
    // a token beyond ASCII never names a folder
    let e = "rt/L-\u{e9}";
    all.push(
        note(
            fg(),
            c_note("fg", "go", NOW_MS - 5, &[("launch_token", "\"\u{e9}\"")]),
        )
        .with("--launch", format!("@D/{e}"))
        .file(format!("{e}/restart.used"), l_note(&[("state", "go")]))
        .mode(e, 0o700)
        .wants(&why("no-proof")),
    );
    same(&stage, &all);
}

#[test]
fn what_the_launcher_refused_is_told_once() {
    let stage = Stage::new("rs-refused");
    let s = NOW_MS / 1000;
    let file = |n: u8| format!("rt/last-refusal-00000000000000{n:02x}");
    let refusal = |reason: &str, sid: &str, at: i64| {
        format!("proto=1\nreason={reason}\nsid={sid}\nat={at}\n")
    };
    let c = || {
        call("claim", "off")
            .args(&["--launch", LAUNCH])
            .dir("rt/L-0123456789abcdef")
            .file(file(1), refusal("cap", SID, s - 50))
            .file(file(2), refusal("mode-lost", SID, s - 10))
            .file(file(3), refusal("cap", OTHER, s - 10))
            .file(file(4), refusal("cap", OTHER, s - 7 * 86_400))
            .file(file(5), refusal("cap", SID, s - 7 * 86_400 + 1))
            .file(file(6), refusal("Cap", SID, s))
            .file(file(7), refusal("cap", SID, -5))
            .file(
                file(8),
                refusal("cap", SID, s).replace("proto=1", "proto=2"),
            )
            .file(file(9), refusal("cap", "x", s))
            .file(file(10), refusal("cap", SID, s - 10) + "reason=later\n")
            .file("rt/last-refusal-x", refusal("cap", SID, s))
            .link(&file(11), "@D/proc")
            .wants("0 {\"claimed\":false,\"why\":\"none\",")
    };
    let cache = |c: Case| {
        let c = c.without("--launch");
        (1..=3).fold(c, |c, n| {
            let to = format!("cache/{}/last-refusal-00000000000000{n:02x}", "afk-compact");
            c.file(to, refusal("cap", SID, s - i64::from(n)))
        })
    };
    let all = vec![
        c(),
        c().mode("rt", 0o755),
        c().with("--launch", "x"),
        c().without("--launch"),
        cache(c()).env("XDG_CACHE_HOME", "@D/cache"),
        cache(c()).env("XDG_CACHE_HOME", "@D/cache//"),
        cache(c()).env("XDG_CACHE_HOME", "cache"),
        cache(c()).env("HOME", "@D/h/").link("h/.cache", "@D/cache"),
        c().no_env("HOME").without("--launch"),
    ];
    assert_eq!(stage.brand, "afk-compact");
    same(&stage, &all);
}

#[test]
fn respawn_starts_nothing() {
    let stage = Stage::new("rs-respawn");
    let c = || {
        call("respawn", "on")
            .args(&[
                "--short", "a1b2", "--nonce", NONCE, "--to", "2.1.337", "--mode", "default",
            ])
            .args(&["--job-dir", "@D/jobs/a1b2"])
            .file(own("restart.json"), c_note("bg", "armed", NOW_MS, &[]))
            .wants("0 {\"ok\":false,\"pid\":null,\"why\":\"bg-not-shipped\"}\n")
    };
    let usage = "64 usage: restart gate|arm|set|claim|respawn|respawn-cancel --sid S\n";
    let word = |args: &[&str]| case(usage, &["restart"]).args(args);
    let all = vec![
        c(),
        c().without("--short"),
        // the test seam on: the call is Perl's, which refuses here before it starts anything
        c().env("STORE_TEST_RESTART_BG", "1")
            .option("restart_on_update", "\"off\"")
            .handed()
            .wants("0 {\"ok\":false,\"pid\":null,\"why\":\"off\"}\n"),
        word(&[]),
        word(&["--sid", SID]),
        word(&["gates", "--sid", SID]),
        word(&["--sid", SID, "--bg", "Gate"]),
        case(
            "64 usage: --sid is required (no session id;",
            &["restart", "gate"],
        ),
        case(
            "64 usage: --sid is not a session id\n",
            &["restart", "claim", "--sid", "a/b"],
        ),
        case(
            "64 usage: unknown flag --x\n",
            &["restart", "gate", "--x", "1"],
        ),
        case(
            "64 usage: --nonce needs a value\n",
            &["restart", "gate", "--nonce"],
        ),
        // the word may stand behind its flags, and more words are not read
        case(
            "0 {\"claimed\":false",
            &["restart", "--sid", SID, "--root", "@D/w", "claim", "x"],
        ),
    ];
    same(&stage, &all);
}

#[test]
fn a_cancel_settles_the_note_and_checks_the_process() {
    let stage = Stage::new("rs-cancel");
    let c = |note: String| {
        call("respawn-cancel", "off")
            .args(&["--nonce", NONCE])
            .file(own("restart.json"), note)
    };
    let say = |note: bool| format!("0 {{\"ok\":true,\"killed\":false,\"note\":{note}}}\n");
    let mut all = Vec::new();
    for route in ["bg", "fg"] {
        for state in STATES {
            let open = route == "bg" && matches!(state, "armed" | "sent");
            let call = c(c_note(route, state, 5, &[])).wants(&say(open));
            all.push(call.clone().args(&["--state", "failed"]));
            all.push(call.clone().args(&["--state", "sent"]));
            all.push(call);
        }
    }
    let sent = || c(c_note("bg", "sent", 5, &[])).wants(&say(true));
    let pid = |t: &str| sent().file(own("restart-respawn.pid"), t);
    let of = |pid: &str, start: &str| {
        format!("{{\"nonce\":\"{NONCE}\",\"pid\":{pid},\"lstart\":{start}}}\n")
    };
    all.extend([
        sent()
            .with("--nonce", "ffff2233445566aa")
            .wants(&say(false)),
        sent().with("--nonce", "x").wants(&say(false)),
        sent().without("--nonce").wants(&say(false)),
        sent().no_file(&own("restart.json")).wants(&say(false)),
        // a note that cannot be written leaves the process check to run
        sent().dir(&own("restart.lock")).wants(&say(false)),
        // never this test's own process: its start time is another, or not known
        pid(&of("@PID", "\"Tue Oct 20 14:05:12 2020\"")),
        pid(&of("@PID", "null")),
        pid(&of("@PID", "\"\"")),
        pid(&of("\"@PID\"", "[]")),
        pid(&of("99999998", "\"Tue Oct 20 14:05:12 2020\"")),
        pid(&of("0", "\"x\"")),
        pid(&of("-1", "\"x\"")),
        pid(&of("null", "\"x\"")),
        pid(&of("@PID", "\"x\"").replace(NONCE, "ffff2233445566aa")),
        pid("x"),
    ]);
    same(&stage, &all);
}

/// The detached respawn of a cancelled restart gets TERM, with its whole group, from either helper.
#[test]
fn a_cancel_ends_the_recorded_process() {
    use std::os::unix::process::CommandExt;
    use std::os::unix::process::ExitStatusExt;
    let stage = Stage::new("rs-term");
    let lib = stage.plugin.join("helper/lib");
    for side in [Side::Perl, Side::Native] {
        let mut sleeper = std::process::Command::new("/bin/sleep");
        let child = sleeper.arg("100").process_group(0).spawn().unwrap();
        let child = std::cell::RefCell::new(child);
        let id = child.borrow().id();
        // its start time as the helper's record has it
        let start = std::process::Command::new("perl")
            .arg("-I")
            .arg(&lib)
            .args([
                "-e",
                "require util; require identity; print identity::start_time(shift)",
            ])
            .arg(id.to_string())
            .env("TZ", "Europe/Berlin")
            .output()
            .unwrap();
        let start = String::from_utf8(start.stdout).unwrap();
        assert!(!start.is_empty());
        let rec = format!(
            "{{\"nonce\":\"{NONCE}\",\"pid\":{},\"lstart\":\"{start}\"}}\n",
            id
        );
        let c = call("respawn-cancel", "off")
            .args(&["--nonce", NONCE])
            .file(own("restart.json"), c_note("bg", "sent", 5, &[]))
            .file(own("restart-respawn.pid"), rec);
        let seen = common::pair::run(&stage, &stage.dir.join("c"), &c, side);
        let gone = common::wait_until(20, || !matches!(child.borrow_mut().try_wait(), Ok(None)));
        if !gone {
            child.borrow_mut().kill().unwrap();
        }
        let status = child.borrow_mut().wait().unwrap();
        let out = String::from_utf8(seen.out).unwrap();
        assert_eq!(
            out, "{\"ok\":true,\"killed\":true,\"note\":true}\n",
            "{side:?}"
        );
        assert!(gone && status.signal() == Some(15), "{side:?}: {status:?}");
        assert!(
            !seen.left.iter().any(|f| f.contains("restart-respawn.pid")),
            "{side:?}"
        );
    }
}
