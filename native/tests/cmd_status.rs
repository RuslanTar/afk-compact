//! `status` against its Perl twin over the same files: whole calls, each line's text and every file left.
#![cfg(unix)]

mod common;

use common::twin::{Case, NOW_S, Ran, SID, Step, Who, World, all_same};
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;

fn both(w: &World, c: &Case) -> (Ran, Ran) {
    let mut p = w.run(Who::Perl, c);
    for ((_, _, err), _) in &mut p {
        // Perl's own warning about a row with a value missing, which this helper does not print
        // (native/README.md, "The small commands")
        let own = |l: &[u8]| l.is_empty() || l.starts_with(b"Use of uninitialized value");
        if err.split(|c| *c == b'\n').all(own) {
            err.clear();
        }
    }
    (p, w.run(Who::Native, c))
}

fn same(w: &World, all: &[Case]) -> Vec<Ran> {
    all_same(all, |c| both(w, c))
}

/// A call with the session, over the root `w`.
fn call(w: &World, more: &[&str]) -> Step {
    let mut args = ["status", "--sid", SID, "--cwd", &w.at("x")]
        .map(String::from)
        .to_vec();
    args.extend(more.iter().map(|a| a.to_string()));
    Step {
        args,
        ..Step::default()
    }
}

/// The call without a session id.
fn store(w: &World, more: &[&str]) -> Step {
    let mut s = call(w, more);
    s.args.drain(1..3);
    s
}

fn env(mut s: Step, vars: &[(&'static str, &str)]) -> Step {
    s.env
        .extend(vars.iter().map(|(k, v)| (*k, OsString::from(v))));
    s
}

/// The settings file with these options of the plugin and these keys beside them.
fn settings(options: &str, more: &str) -> String {
    format!("{{\"pluginConfigs\":{{\"afk-compact@m\":{{\"options\":{{{options}}}}}}}{more}}}\n")
}

const FILE: &str = "home/.claude/settings.json";

/// A case whose root is `w`, by the settings file, as the watcher's lines read it.
fn base(w: &World, name: &str, options: &str, more: &str) -> Case {
    let root = format!("\"handoff_root\":\"{}\"", w.at("w"));
    let comma = if options.is_empty() { "" } else { "," };
    Case::new(name)
        .file(FILE, settings(&format!("{root}{comma}{options}"), more))
        .dir("x")
}

fn at(p: &str) -> String {
    format!("w/.watch/{p}")
}

fn row(ev: &str, more: &str) -> String {
    format!(
        "{{\"v\":1,\"ts\":\"2026-10-21T14:00:00.000+03:00\",\"ev\":\"{ev}\",\"sid\":\"{SID}\"{more}}}\n"
    )
}

fn stream() -> String {
    at(&format!("{SID}.jsonl"))
}

fn classic() -> String {
    at(&format!("{SID}.classic.jsonl"))
}

fn out(r: &Ran) -> String {
    String::from_utf8_lossy(&r[0].0.1).into_owned()
}

#[test]
fn settings_change_the_lines() {
    let w = World::new("st-set");
    let mut all = Vec::new();
    for (name, options, more) in [
        ("none", "", ""),
        (
            "numbers",
            "\"compact_target_tokens\":50000,\"compact_soft_max_tokens\":300000.5,\"handoff_turn_max_tokens\":70000.9,\
             \"watch_quota_mb\":0.5,\"keep_warm_hours\":\".5\",\"idle_handoff_min_tokens\":150000,\"handoff_reuse_window_min\":90",
            "",
        ),
        (
            "never",
            "\"compact_soft_max_tokens\":100000,\"handoff_turn\":\"false\",\"keep_warm_hours\":0,\"idle_handoff_min_tokens\":900000",
            "",
        ),
        (
            "words",
            "\"idle_handoff_turn\":\"false\",\"idle_compact\":\"off\",\"watcher\":\"Shadow2\",\"rulings_pages\":true,\
             \"resume_proceed\":\"confirm\",\"handoff_turn\":\" Off \"",
            ",\"idleCompaction\":false",
        ),
        (
            "watcher off",
            "\"watcher\":false,\"rulings_pages\":false",
            ",\"autoCompactEnabled\":false",
        ),
        (
            "idle off",
            "\"idle_handoff_turn\":\"off\"",
            ",\"idleCompaction\":false",
        ),
        (
            "compact off",
            "\"idle_compact\":\"off\"",
            ",\"idleCompaction\":false",
        ),
        ("compact off, native on", "\"idle_compact\":\"off\"", ""),
        ("turn off, native on", "\"idle_handoff_turn\":\"off\"", ""),
        (
            "both off",
            "\"idle_compact\":\"off\",\"idle_handoff_turn\":\"off\"",
            "",
        ),
        (
            "patterns",
            "\"prod_patterns\":\"zzprod;(;live\",\"protected_branches\":\"rel/*;..;hot\",\"unattended_prod_reads\":\"maybe\",\
             \"secret_extra_rules\":\"HARD:zz1;NAME:*.x;bad\",\"ticket_pattern\":\"(\"",
            "",
        ),
        (
            "allow",
            "\"unattended_prod_reads\":true,\"ticket_pattern\":\"ZZ-[0-9]+\"",
            "",
        ),
        ("shadow", "\"restart_on_update\":\"shadow\"", ""),
        ("restart off", "\"restart_on_update\":\"off\"", ""),
    ] {
        all.push(
            base(&w, name, options, more)
                .step(call(&w, &[]))
                .step(store(&w, &[])),
        );
    }
    all.push(
        base(&w, "no JSON", "", "")
            .file(FILE, "{")
            .step(call(&w, &["--root", &w.at("w")])),
    );
    all.push(base(&w, "a sid of no session", "", "").step(call(&w, &["--sid", "unknown"])));
    let vars = [
        ("DISABLE_COMPACT", " Yes "),
        ("CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS", " 1500000 "),
        ("STORE_TEST_IDLE_CACHE_S", "300"),
        ("CLAUDE_PLUGIN_ROOT", "/tmp/none"),
    ];
    all.push(base(&w, "the environment", "", "").step(env(call(&w, &[]), &vars)));
    let low = [
        ("CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS", "5"),
        ("STORE_TEST_IDLE_CACHE_S", "5"),
    ];
    all.push(base(&w, "a low minimum", "", "").step(env(call(&w, &[]), &low)));
    let ran = same(&w, &all);
    assert!(out(&ran[1]).contains("min_window "), "{}", out(&ran[1]));
    assert!(
        out(&ran[2]).contains("min_window never"),
        "{}",
        out(&ran[2])
    );
}

#[test]
fn the_mods_rows() {
    let w = World::new("st-mod");
    let eff = |more: &str| row("config_effective", more);
    let case = |name: &str, rows: String| {
        base(&w, name, "\"compact_target_tokens\":400000", "")
            .file(&stream(), rows)
            .step(call(&w, &[]))
    };
    let full = ",\"target\":300000,\"soft_max\":600000,\"window\":400000,\"native_trigger\":367000";
    let clamp = |k: &str, v: &str| {
        row(
            "config_clamped",
            &format!(",\"key\":\"{k}\",\"configured\":{v}"),
        )
    };
    let idle = |n: &str, t: &str, c: &str, more: &str| {
        let f =
            format!(",\"native\":\"{n}\",\"plugin_turn\":\"{t}\",\"plugin_compact\":\"{c}\"{more}");
        row("idle_mode", &f)
    };
    let mut all = vec![
        case("plain", eff(full)),
        case(
            "clamped",
            clamp("target", "400000") + &clamp("soft_max", "500000") + &eff(full),
        ),
        case(
            "a soft point below",
            clamp("target", "400000") + &clamp("soft_max", "350000") + &eff(full),
        ),
        case(
            "a soft point at the target",
            clamp("target", "400000") + &clamp("soft_max", "250000") + &eff(full),
        ),
        case(
            "an earlier clamp",
            clamp("target", "500000") + &eff(&format!("{full},\"clamped\":[\"soft_max\"]")),
        ),
        case(
            "no configured",
            row("config_clamped", ",\"key\":\"window\"") + &eff(full),
        ),
        case(
            "small",
            eff(
                ",\"window\":90000,\"disabled\":\"trigger-disabled-small-window\",\"min_window\":313000",
            ),
        ),
        case(
            "small, never",
            eff(
                ",\"window\":-5,\"disabled\":\"trigger-disabled-small-window\",\"min_window\":\"never\"",
            ),
        ),
        case(
            "small, no window",
            eff(",\"disabled\":\"trigger-disabled-small-window\",\"min_window\":\"x\""),
        ),
        case(
            "off",
            eff(",\"target\":\"1e5\",\"disabled\":\"triggers-off\""),
        ),
        case("triggers off alone", row("triggers_off", "")),
        case(
            "damaged",
            format!(
                "{{\"ev\":\n[1]\n\"config_effective\"\n{}",
                eff(",\"target\":12.50")
            ),
        ),
        case("headless", row("headless", "")),
        case(
            "headless, command",
            row("headless", ",\"compact\":\"command\""),
        ),
        case(
            "headless before",
            row("headless", "") + &row("session", ",\"phase\":\"start\""),
        ),
        case(
            "idle, an old row",
            row("idle_mode", ",\"native\":\"on\",\"plugin_turn\":\"check\""),
        ),
        case(
            "idle, damaged",
            idle(
                "on",
                "check",
                "check",
                ",\"compact_min\":\"x\",\"cache_s\":1234567",
            ),
        ),
    ];
    let (low, high) = (
        ",\"compact_min\":150000",
        ",\"compact_min\":2000000,\"cache_s\":600",
    );
    for (native, turn, compact, more) in [
        ("on", "check", "check", low),
        ("on", "check", "check", high),
        ("on", "off", "check", high),
        ("on", "check", "agents", low),
        ("unknown", "check", "failed", high),
        ("unknown", "check", "off", ""),
        ("on", "off", "failed", ""),
        ("on", "off", "off", ""),
        ("vetoed", "on", "on", low),
        ("vetoed", "on", "on", high),
        ("vetoed", "off", "on", ""),
        ("vetoed", "on", "failed", ""),
        ("vetoed", "off", "failed", ""),
        ("vetoed", "off", "queued", ""),
        ("vetoed", "on", "off", ""),
        ("vetoed", "off", "off", ""),
        ("compaction-off", "on", "off", ""),
        ("compaction-off", "off", "off", ""),
    ] {
        let one = idle(native, turn, compact, more);
        let name = format!("{native} {turn} {compact}{more}");
        if turn == "off" {
            let rows = row("headless", "") + &one;
            all.push(case(&format!("headless {name}"), rows));
        }
        all.push(case(&name, one));
    }
    let warm = |l: &[(&str, &str)]| l.iter().map(|(e, m)| row(e, m)).collect::<String>();
    let start = ("keep_warm_start", "");
    let ping = ("keep_warm_ping", ",\"result\":\"warm\"");
    for (name, rows) in [
        ("warming", vec![start, ping]),
        (
            "warming twice",
            vec![
                start,
                ping,
                ping,
                ("keep_warm_ping", ",\"result\":\"cold\""),
            ],
        ),
        (
            "stopped",
            vec![start, ping, ("keep_warm_stop", ",\"why\":\"turn\"")],
        ),
        (
            "stopped, no reason",
            vec![start, ("keep_warm_stop", ",\"why\":[1]")],
        ),
        (
            "refused",
            vec![("keep_warm_stop", ",\"why\":\"no-jobs\",\"refused\":true")],
        ),
        (
            "refused, odd",
            vec![
                start,
                ("keep_warm_stop", ",\"why\":\"No Jobs\",\"refused\":1"),
            ],
        ),
        (
            "no idle path",
            vec![("keep_warm_stop", ",\"why\":\"no-idle-path\"")],
        ),
        (
            "a stop alone",
            vec![("keep_warm_stop", ",\"why\":\"turn\"")],
        ),
    ] {
        all.push(case(name, warm(&rows)));
    }
    let fresh = |ev: &str, more: &str| case(&format!("{ev}{more}"), row(ev, more));
    let ends = ",\"from\":\"2.1.1\",\"to\":\"2.1.2\"";
    all.extend([
        fresh("refresh_done", ends),
        fresh("refresh_would", ends),
        fresh(
            "refresh_would",
            &format!("{ends},\"items\":[\"a\",\"b\",3]"),
        ),
        fresh("refresh_start", ends),
        fresh("refresh_start", ""),
        fresh(
            "refresh_skipped",
            ",\"why\":\"crons\",\"types\":[\"é\",\"b\"]",
        ),
        fresh("refresh_skipped", ",\"why\":\"odd\""),
        fresh("refresh_failed", ",\"why\":\"exit-refused\""),
        fresh("refresh_failed", ""),
        fresh("refresh_other", ""),
    ]);
    let ran = same(&w, &all);
    let has = |n: usize, t: &str| assert!(out(&ran[n]).contains(t), "{t}\n{}", out(&ran[n]));
    has(1, "clamped from 400000");
    has(1, "\nplanned compaction at 300000");
    has(6, "window 90000 is below 313000");
}

#[test]
fn the_hook_rows() {
    let w = World::new("st-hook");
    let slow = |k: &str, i: &str, why: &str| {
        row(
            "regex_timeout",
            &format!(",\"key\":\"{k}\",\"index\":{i},\"why\":\"{why}\""),
        )
    };
    let case = |name: &str, rows: String| {
        base(&w, name, "", "")
            .file(&classic(), rows)
            .step(call(&w, &[]))
    };
    let all = [
        case(
            "patterns",
            slow("prod_patterns", "1", "load")
                + &slow("ticket_pattern", "1", "error")
                + &slow("prod_patterns", "1", "timeout")
                + &slow("prod_patterns", "1", "budget")
                + &slow("other", "1", "timeout")
                + &slow("relaunch_allow", "1234", "timeout")
                + &slow("relaunch_allow", "2", "new"),
        ),
        case(
            "health",
            row(
                "health_compaction",
                ",\"in_force\":53,\"full\":12,\"retired\":1,\"unfiled\":2",
            ) + &row("pages_delivered", ",\"found\":2,\"pages\":\"2\"")
                + &row("retired_value_stated", "")
                + &row("ruling_id_only", ""),
        ),
        case(
            "pages only",
            row("rulings_pages", ",\"pages\":3,\"retired\":2"),
        ),
        case(
            "health, odd",
            row(
                "health_compaction",
                ",\"in_force\":-1,\"full\":[1],\"retired\":null",
            ) + &row("retired_value_stated", "")
                + &row("retired_value_stated", ""),
        ),
    ];
    let ran = same(&w, &all);
    assert!(out(&ran[1]).contains("health: rulings 53 in force · 12 in full"));
}

fn alert(id: &str, rule: &str, severity: &str, ts: &str) -> String {
    format!(
        "{{\"v\":1,\"ts\":\"{ts}\",\"ev\":\"alert\",\"alert_id\":\"{id}\",\"rule\":\"{rule}\",\"severity\":\"{severity}\"}}\n"
    )
}

fn compaction(nonce: &str, more: &str) -> String {
    row(
        "compaction",
        &format!(",\"actor\":\"main\",\"nonce\":\"{nonce}\"{more}"),
    )
}

#[test]
fn the_watchers_lines() {
    let w = World::new("st-watch");
    let day = "2026-10-21T10:00:00+03:00";
    let old = "2026-10-01T10:00:00+03:00";
    let alerts = at(&format!("{SID}.alerts.jsonl"));
    let rollup = at(&format!("{SID}/compactions.jsonl"));
    let other = "1c5e7a10-1111-4222-8333-444455556666";
    let copy = |n: &str, more: &str| {
        row(
            "copy",
            &format!(
                ",\"nonce\":\"{n}\",\"id6\":\"{}\",\"result\":\"saved\",\"rel_path\":\"r/{n}.md\"{more}",
                &n[..6]
            ),
        )
    };
    let closed = |id: &str, why: &str| {
        row(
            "alert_closed",
            &format!(",\"alert_id\":\"{id}\",\"reason\":\"{why}\""),
        )
    };
    let two = |c: Case| c.step(call(&w, &[])).step(store(&w, &[]));
    let some = alert("a1", "A-05", "warn", day)
        + &alert("a2", "A-01", "critical", day)
        + &alert("a3", "A-30", "critical", old)
        + &alert("a4", "A-02", "info", day)
        + &alert("a5", "A-07", "odd", day);
    let many: String = (0..13)
        .map(|i| alert(&format!("m{i}"), "A-05", "warn", day))
        .collect();
    let all = [
        two(base(&w, "an empty store", "", "")),
        two(base(&w, "alerts", "", "").file(&alerts, &some)),
        two(base(&w, "many", "", "").file(&alerts, &many)),
        two(base(&w, "closed", "", "").file(
            &alerts,
            some.clone()
                + &closed("a1", "superseded: rule changed in 0.1.10")
                + &closed("a2", "superseded: rule changed in 0.1.4")
                + &closed("a4", "superseded: other")
                + &closed("a5", "resolved: rule changed in 0.1.9"),
        )),
        two(base(&w, "compactions", "", "").file(
            &rollup,
            compaction("a0a00001", ",\"copy\":\"saved\"")
                + &compaction("a0a00002", ",\"copy\":\"missing\"")
                + &compaction("a0a00002", ",\"copy\":\"late\"")
                + &compaction("a0a00003", ",\"copy\":null,\"precomputed\":true")
                + &row("compaction", ",\"actor\":\"sub\",\"nonce\":\"b\"")
                + &row("compaction_boundary", ",\"nonce\":\"a0a00001\""),
        )),
        two(base(&w, "copies of an earlier write", "", "")
            .file(
                &rollup,
                compaction("a0a00001", "")
                    + &compaction("a0a00002", ",\"copy\":\"saved\",\"copy_path\":\"r/x\"")
                    + &compaction("none", ",\"id6\":\"a0a000\"")
                    + &compaction("", ""),
            )
            .file(
                &classic(),
                copy("a0a00001", ",\"pointer\":true") + &copy("a0a00002", ",\"pointer\":true"),
            )),
        two(base(&w, "a join conflict", "", "").file(
            &rollup,
            compaction("a0a00001", ",\"pre_tokens\":5,\"copy\":\"missing\"")
                + &row(
                    "compaction_boundary",
                    ",\"nonce\":\"a0a00001\",\"pre_tokens\":6",
                ),
        )),
        two(base(&w, "stashes", "", "")
            .file(&at(&format!("{other}/pending/a1b2c3.post.md")), "x")
            .file(
                &at(&format!("{other}/pending/a1b2c4.post.mismatch.md")),
                "x",
            )
            .file(&at(&format!("{SID}/pending/a1b2c5.mod.mismatch.md")), "x")
            .file(
                &at("2c5e7a10-1111-4222-8333-444455556666/pending/a.mod.md"),
                "x",
            )
            .file("w/.sessions/by-pid/12-34.ended-2c5e7a10.json", "{}")),
        two(base(&w, "a notice seen, a version due", "", "")
            .file(&at("notice/watcher-1.shown"), "")
            .file(
                &at("version.json"),
                "{\"lastVersion\":\"2.1.9\",\"smokeDue\":\"2.1.9\",\"previousVersion\":\"2.1.8\"}",
            )),
        two(base(&w, "no version due", "", "")
            .file(&at("version.json"), "{\"lastVersion\":\"2.1.9\"}")),
        two(base(&w, "a last row", "", "")
            .file(&classic(), row("a", "") + "{\"ev\":\"b\",\"ts\":5}\n")
            .file(&at(&format!("{other}.classic.jsonl")), "")),
        two(base(&w, "sizes", "", "").file(&at("big"), "y".repeat(1_600_000))),
        two(base(&w, "a middle size", "", "").file(&at("sub/mid"), "y".repeat(1536))),
    ];
    let ran = same(&w, &all);
    assert!(
        out(&ran[1])
            .starts_with("attention: rulings at risk (A-30); 3 open alerts (A-01, A-05, A-30)")
    );
    assert!(out(&ran[3]).contains("(the rule changed in 0.1.4 or 0.1.10; rows kept): 3"));
    assert!(out(&ran[5]).contains("2 as pointers"), "{}", out(&ran[5]));
}

#[test]
fn usage_readings() {
    let w = World::new("st-usage");
    let now = NOW_S as i64;
    let e = |kind: &str, pct: &str, reset: &str, at: i64, src: &str, sid8: &str| {
        format!(
            "{{\"kind\":\"{kind}\",\"pct\":{pct},\"resets_at\":{reset},\"at\":{at},\"src\":\"{src}\",\"sid8\":\"{sid8}\"}}"
        )
    };
    let own = &SID[..8];
    let soon = (now + 7000).to_string();
    let near = (now + 7030).to_string();
    let late = (now + 200_000).to_string();
    let past = (now - 5).to_string();
    let case = |name: &str, l: &[String]| {
        let f = format!(
            "{{\"schema\":\"afk-compact-usage/v1\",\"updated_at\":{now},\"readings\":[{}]}}",
            l.join(",")
        );
        base(&w, name, "", "")
            .file("home/.local/state/afk-compact/usage.v1.json", f)
            .step(call(&w, &[]))
            .step(store(&w, &[]))
    };
    let many: Vec<String> = (0..9)
        .map(|i| {
            e(
                &format!("kind_{i}"),
                "5.7",
                &soon,
                now - 40,
                "plugin",
                "aaaaaaaa",
            )
        })
        .collect();
    let all = [
        case(
            "own",
            &[
                e("five_hour", "44", &soon, now - 90, "plugin", own),
                e("five_hour", "45.9", &soon, now - 30, "statusline", own),
                e("seven_day", "21", &late, now - 4000, "plugin", own),
            ],
        ),
        case(
            "decided by another",
            &[
                e("five_hour", "44", &soon, now - 90, "plugin", own),
                e("five_hour", "61", &near, now - 20, "plugin", "bbbbbbbb"),
                e(
                    "five_hour",
                    "99",
                    &soon,
                    now - 300_000,
                    "plugin",
                    "cccccccc",
                ),
            ],
        ),
        case(
            "no reset, passed, ahead",
            &[
                e("five_hour", "10", "null", now - 700, "plugin", own),
                e("seven_day", "10", &past, now - 700, "plugin", own),
                e("spend_limit", "10", "null", now - 7, "plugin", own),
                e("spend_limit", "80", "null", now + 200, "plugin", "bbbbbbbb"),
                e("spend_limit", "70", "null", now - 200, "plugin", "cccccccc"),
                e("spend_limit", "71", &soon, now - 200, "plugin", "cccccccc"),
            ],
        ),
        case("many", &many),
        case("none", &[]),
    ];
    let ran = same(&w, &all);
    assert!(
        out(&ran[1]).contains("decided by another session's later 61%"),
        "{}",
        out(&ran[1])
    );
    assert!(out(&ran[3]).contains("+3 more"));
}

#[test]
fn folders_rules_and_restarts() {
    let w = World::new("st-dirs");
    let git = |c: Case, at: &str| {
        c.file(&format!("{at}/.git/HEAD"), "ref: refs/heads/main\n")
            .file(
                &format!("{at}/.git/config"),
                "[core]\n\trepositoryformatversion = 0\n",
            )
            .dir(&format!("{at}/.git/objects"))
            .dir(&format!("{at}/.git/refs"))
    };
    let allow = |l: &str| format!("{{\"permissions\":{{\"allow\":[{l}]}}}}");
    let old = "\"Bash(\\\"/old/é/scripts/afk-compact-store\\\" wait *)\",5,\"Bash(/a/scripts/afk-compact-store x /b/scripts/afk-compact-store)\"";
    let note = |state: &str, at: i64| {
        format!(
            "{{\"v\":1,\"route\":\"bg\",\"state\":\"{state}\",\"sid\":\"{SID}\",\"nonce\":\"n\",\"to\":\"2.1.9\",\"at\":{at},\"job_short\":\"j1\"}}"
        )
    };
    let now_ms = (NOW_S * 1000.0) as i64;
    let c_at = at(&format!("{SID}/restart.json"));
    let on = "\"restart_on_update\":\"on\"";
    let exec = [("CLAUDE_CODE_EXECPATH", "/x/versions/2.1.5")];
    let all = [
        git(base(&w, "the root in git", "", ""), "w").step(call(&w, &[])),
        git(Case::new("home in git"), "home")
            .dir("x")
            .step(call(&w, &[]))
            .step(store(&w, &[])),
        git(
            Case::new("the state folder in git"),
            "home/.local/state/afk-compact",
        )
        .dir("x")
        .step(call(&w, &[])),
        git(
            base(
                &w,
                "two keys",
                &format!("\"disposable_root\":\"{}\"", w.at("w/d")),
                "",
            ),
            "w",
        )
        .step(store(&w, &[])),
        Case::new("a relative root")
            .file(FILE, settings("\"handoff_root\":\"rel\"", ""))
            .dir("x")
            .step(store(&w, &[])),
        Case::new("old folders")
            .dir("home/.claude/handoffs/r/b1")
            .dir("home/.claude/handoffs/r/.b2")
            .dir("home/.claude/handoffs/.r/b3")
            .dir("home/.claude/trash-staging/a")
            .dir("home/.claude/trash-staging/b")
            .dir("x")
            .step(call(&w, &[])),
        git(Case::new("old folders in git"), "home/.claude")
            .dir("home/.claude/handoffs/r/b1")
            .dir("home/.claude/trash-staging/a")
            .dir("x")
            .step(call(&w, &[])),
        base(&w, "old rules", "", "")
            .file("x/.claude/settings.json", allow(old))
            .file(
                "x/.claude/settings.local.json",
                allow(&format!(
                    "\"{}/scripts/afk-compact-store\"",
                    w.stage().display()
                )),
            )
            .step(call(&w, &[])),
        base(&w, "a failed restart", "", "")
            .file(&c_at, note("sent", now_ms - 700_000))
            .step(call(&w, &[])),
        base(&w, "a reported restart", "", "")
            .file(&c_at, note("reported", now_ms - 700_000))
            .step(call(&w, &[])),
        base(&w, "a young one", "", "")
            .file(&c_at, note("sent", now_ms - 7000))
            .step(call(&w, &[])),
        base(&w, "an old reported one", "", "")
            .file(&c_at, note("reported", now_ms - 700_000_000))
            .step(call(&w, &[])),
        base(&w, "restart on", on, "")
            .step(call(&w, &[]))
            .step(store(&w, &[])),
        base(&w, "restart on, background", on, "")
            .step(env(call(&w, &[]), &[("CLAUDE_CODE_SESSION_KIND", "bg")]))
            .step(env(
                call(&w, &[]),
                &[
                    ("CLAUDE_CODE_SESSION_KIND", "bg"),
                    ("STORE_TEST_RESTART_BG", "1"),
                    exec[0],
                ],
            )),
        base(&w, "Windows", on, "").step(env(call(&w, &[]), &[("STORE_TEST_OS", "MSWin32")])),
    ];
    let ran = same(&w, &all);
    let has = |n: usize, t: &str| assert!(out(&ran[n]).contains(t), "{t}\n{}", out(&ran[n]));
    has(0, "root: handoff_root refused");
    has(1, "to fix, ignore ~/.local/state/afk-compact/");
    has(5, "read-only, 1 bucket");
    has(7, "older plugin folder: /old/é");
    has(8, "claude respawn j1");
    has(12, "--install");
}

/// The drift, with a `claude` on PATH.
#[test]
fn an_installed_version() {
    let w = World::new("st-ver");
    let bin = w.stage().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    for (prints, own) in [
        ("2.1.9 (Claude Code)", "2.1.5"),
        ("2.1.5", "2.1.5"),
        (" 2.1.10\\n", "2.1.9"),
        ("v2.1.10", "2.1.9"),
        ("2.1.10x", "2.1.9"),
    ] {
        let f = bin.join("claude");
        std::fs::write(&f, format!("#!/bin/sh\nprintf '{prints}'\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        let exec = format!("/x/versions/{own}");
        let vars = [
            ("PATH", path.as_str()),
            ("CLAUDE_CODE_EXECPATH", exec.as_str()),
            ("CLAUDE_CODE_SESSION_KIND", "bg"),
            ("STORE_TEST_RESTART_BG", "1"),
        ];
        let c =
            base(&w, prints, "\"restart_on_update\":\"on\"", "").step(env(call(&w, &[]), &vars));
        same(&w, &[c]);
    }
}

#[test]
fn relaunch_repository_mode_and_queue() {
    let w = World::new("st-mode");
    let repo = |c: Case, decl: &str| {
        c.file("x/.git/HEAD", "ref: refs/heads/main\n")
            .file("x/.git/config", "[core]\n\trepositoryformatversion = 0\n")
            .dir("x/.git/objects")
            .dir("x/.git/refs")
            .file("x/.claude/handoffs.json", decl)
    };
    let decl = "{\"version\":1,\"mode\":\"repo\"}";
    let roots = format!("\"repo_roots\":\"{};/none/é\"", w.at("x"));
    let tool = "/bin/cat";
    let job = |more: &str| format!("{{\"v\":1,\"ev\":\"job\",\"task_id\":\"t\"{more}}}\n");
    let jobs = job(",\"output_path\":\"/a\",\"output_path_check\":\"agrees\"")
        + &job(",\"output_path_check\":\"differs\"")
        + "{\"ev\":\"job_done\"}\nno json\n";
    let state = at(&format!("{SID}/queue-state.json"));
    let both = |c: Case| c.step(call(&w, &[])).step(store(&w, &[]));
    let queue = format!("\"queue_cmd\":\"{tool}\"");
    let all = [
        both(
            base(
                &w,
                "relaunch on",
                "\"relaunch_auto\":\" On \",\"relaunch_allow\":\"^ls;x;^a\",\"relaunch_quiet_s\":5",
                "",
            )
            .file(&at(&format!("{SID}/jobs.jsonl")), jobs),
        ),
        both(base(
            &w,
            "relaunch shadow",
            "\"relaunch_auto\":\"shadow\",\"relaunch_allow\":\"^ls\",\"relaunch_quiet_s\":99999",
            "",
        )),
        both(base(&w, "relaunch odd", "\"relaunch_auto\":\"maybe\"", "")),
        both(repo(base(&w, "declared", "", ""), decl)),
        both(repo(base(&w, "accepted", &roots, ""), decl).file("x/.claude/handoffs/r/a.md", "x")),
        both(
            repo(base(&w, "ignored", &roots, ""), decl)
                .file("x/.gitignore", ".claude/handoffs/\n")
                .file("x/.claude/handoffs/.gitignore", "x\n"),
        ),
        both(repo(
            base(&w, "a bad declaration", &roots, ""),
            "{\"mode\":5,\"other\":1}",
        )),
        both(repo(Case::new("the store inside"), decl).file(
            FILE,
            settings(&format!("\"handoff_root\":\"{}\"", w.at("x/store")), ""),
        )),
        both(base(&w, "queue", &queue, "")),
        both(base(
            &w,
            "no queue program",
            "\"queue_cmd\":\"/none/q\"",
            "",
        )),
        both(base(&w, "a damaged queue state", &queue, "").file(&state, "{\"why\":\"x\"}")),
    ];
    let ran = same(&w, &all);
    let has = |n: usize, t: &str| assert!(out(&ran[n]).contains(t), "{t}\n{}", out(&ran[n]));
    has(0, "2 jobs, 1 with an output path, 1 differ from the layout");
    has(0, "relaunch_quiet_s 5 clamped to 30");
    has(3, "this repository asks for repo mode");
    has(4, "handoff mode: repo (accepted)");
    has(4, "stale entry /none/é");
    has(7, "handoff_root must stay outside");
    has(8, "queue check");
    has(9, "degraded (not-executable)");
}

/// A record of automatic work: a pause with its resume due then (ms), and three submits, two in the hour.
fn auto_record(due: f64) -> String {
    let now = NOW_S * 1000.0;
    let send = |kind: &str, ago: f64| {
        format!(
            "{{\"kind\":\"{kind}\",\"open\":0,\"at\":{:.0},\"day\":1}}",
            now - ago
        )
    };
    let sends = [
        send("continue", 60e3),
        send("resume", 120e3),
        send("handoff", 60e3),
        send("continue", 7200e3),
    ];
    format!(
        "{{\"v\":2,\"rev\":1,\"gen\":1,\"acted\":0,\"actor\":null,\"procs\":[],\"op\":{{\"state\":\"pending\",\
         \"kind\":\"resume\",\"due\":{due:.0}}},\"turn\":null,\"halt\":{{\"reason\":\"thrash\"}},\"nonok\":0,\"refills\":[],\
         \"noted\":0,\"sends\":[{}],\"floor\":0,\"lost\":0}}",
        sends.join(",")
    )
}

#[test]
fn the_sessions_state() {
    let w = World::new("st-ses");
    let halt = at(&format!("{SID}/halt.json"));
    let unfiled = at(&format!("{SID}/rulings/unfiled.json"));
    let sent = |ts: &str, result: &str| {
        format!("{{\"ts\":\"{ts}\",\"ev\":\"continue\",\"result\":\"{result}\"}}\n")
    };
    let file = |more: &str| format!("{{\"v\":1,\"sid\":\"{SID}\"{more}}}");
    let rollup = at(&format!("{SID}/compactions.jsonl"));
    let done = ",\"copy\":\"saved\",\"copy_path\":\"r/a.md\",\"verdict\":\"ok\",\"seat_state\":\"seat\",\"trigger\":\"manual\"";
    let pending = "{\"task_id\":\"t1\",\"sha256\":\"s1\"}\n{\"task_id\":\"t2\",\"sha256\":\"s1\"}\n{\"sha256\":\"s1\"}\n";
    let pointer = |actor: &str, nonce: &str, hour: &str, t: &str| {
        format!(
            "---\nsession_id: {SID}\nactor: {actor}\nnonce: {nonce}\ndate: 2026-10-21T{hour}:00:00+03:00\n\
             summary_text: not saved\ntranscript_path: {t}\n---\n"
        )
    };
    let refused = row("keep_warm_stop", ",\"why\":\"no-jobs\",\"refused\":true");
    let cache = format!("home/.local/state/afk-compact/cache/{SID}.v1.json");
    let kept = format!(
        "{{\"schema\":\"afk-compact-cache-state/v1\",\"sid\":\"{SID}\",\"transcript\":\"{}\"}}",
        w.at("x/t.jsonl")
    );
    let said = |at: &str| {
        format!(
            "{{\"type\":\"api-request\",\"querySource\":\"repl_main_thread\",\"timestamp\":\"2026-10-21T{at}.000Z\"}}\n"
        )
    };
    let fresh = format!(
        ",\"read\":true,\"count\":4,\"ds\":\"0:0\",\"ts\":{},\"tp\":\"{}\"",
        said("10:59:00").len(),
        w.at("x/t.jsonl")
    );
    let auto = at(&format!("{SID}/auto.json"));
    let auto_json = |after: f64| auto_record((NOW_S + after) * 1000.0);
    let one = |name: &str| base(&w, name, "\"max_auto_continues_per_hour\":\"3.9\"", "");
    let all = [
        one("escalations")
            .file(
                &stream(),
                row("halt", "")
                    + &row("halt", "")
                    + &row("copy", ",\"result\":\"mismatch\"")
                    + &row("copy_mismatch", "")
                    + &row(
                        "policy",
                        ",\"mods_managed_only\":true,\"hooks_managed_only\":0",
                    ),
            )
            .file(
                &classic(),
                row("copy", ",\"result\":\"mismatch\",\"writer\":\"helper\"")
                    + &row("copy", ",\"result\":\"mismatch\",\"writer\":\"mod\"")
                    + &row("copy", ",\"result\":\"mismatch\",\"trailer\":true")
                    + &row("verdict_mismatch", ",\"trailer\":true")
                    + &row("copy_failed", ""),
            ),
        one("verdicts").file(
            &classic(),
            row("verdict_mismatch", "") + "{\"ev\":\"x\",\"ts\":\"2027\"}\n",
        ),
        one("halted").file(&halt, "{\"active\":true,\"reason\":\"caf\\u00e9\"}"),
        one("halted, no reason").file(&halt, "{\"halted\":1}"),
        one("not halted").file(&halt, "{\"active\":false,\"reason\":\"x\"}"),
        one("a damaged halt").file(&halt, "[1"),
        one("continues").file(
            &stream(),
            sent("2026-10-21T13:30:00+03:00", "submitted")
                + &sent("2026-10-21T13:05:12+03:00", "submitted")
                + &sent("2026-10-21T14:01:00+03:00", "refused")
                + &sent("x", "submitted"),
        ),
        one("unfiled")
            .file(&unfiled, file(&fresh))
            .file("x/t.jsonl", said("10:59:00"))
            .file(&classic(), row("health_compaction", "")),
        one("unfiled, unread")
            .file(&unfiled, file(",\"read\":false,\"count\":4"))
            .file(&classic(), row("health_compaction", "")),
        one("unfiled, stale").file(&unfiled, file(",\"stale\":true")),
        one("unfiled, another's").file(&unfiled, "{\"v\":1,\"sid\":\"x\",\"stale\":true}"),
        one("compactions")
            .file(&rollup, (0..5).map(|i| compaction(&format!("a0a0000{i}"), done)).collect::<String>()
                + &compaction("b0b00001", ",\"pre_tokens\":5,\"verdict\":\"late\"")
                + &compaction("b0b00002", ",\"copy_path\":\"répo/x.md\",\"verdict\":\"ok-other\",\"seat_state\":null")
                + &row("compaction_boundary", ",\"nonce\":\"b0b00001\",\"pre_tokens\":6,\"trigger\":\"auto\""))
            .file(&classic(), row("copy", ",\"nonce\":\"b0b00001\",\"result\":\"late\",\"rel_path\":\"r/b.md\",\"pointer\":true")),
        one("pointers")
            .file(&format!("w/r/b/compact/2026-10-21_10-00-00_{}_c1-x.md", &SID[..8]), pointer("main", "a0a00000", "10", "/x/t1.jsonl"))
            .file(&format!("w/r/b/compact/2026-10-21_11-00-00_{}_c1-x.md", &SID[..8]), pointer("main", "a0a00001", "11", "/x/té.jsonl"))
            .file(&format!("w/r/b/compact/subagents/2026-10-21_12-00-00_{}_c1-x.md", &SID[..8]), pointer("sub", "a0a00002", "12", "/x/t3.jsonl")),
        one("refused, no request since").file(&stream(), &refused).file(&cache, &kept).file("x/t.jsonl", said("10:59:00")),
        one("refused, a request since").file(&stream(), &refused).file(&cache, &kept).file("x/t.jsonl", said("11:01:00")),
        one("a waiting resume").file(&auto, auto_json(600.0)),
        one("a resume tomorrow").file(&auto, auto_json(86400.0)),
        one("a resume that is late").file(&auto, auto_json(-5.0)),
        one("a damaged record").file(&auto, "{").file(&halt, "{\"active\":true}"),
        one("relaunches")
            .file(&at(&format!("{SID}/relaunch-pending.jsonl")), pending)
            .file(&at(&format!("{SID}/jobs.jsonl")), "{\"ev\":\"job\",\"relaunch_of\":\"t1\",\"command_sha256\":\"s1\"}\n"),
    ]
    .map(|c| c.step(call(&w, &[])));
    let ran = same(&w, &all);
    let has = |n: usize, t: &str| assert!(out(&ran[n]).contains(t), "{t}\n{}", out(&ran[n]));
    has(0, "escalations: copy_failed 1, copy_mismatch 2, halt 2\n");
    has(2, "halt: on (café) · continues this hour: 0 of 3\n");
    has(6, "continues this hour: 1 of 3\n");
    has(7, "unfiled 4");
    has(9, "unfiled not checked");
    has(13, "this gap: keep-warm off (no-jobs)");
    has(14, "the last gap: keep-warm off (no-jobs)");
    has(
        15,
        "halt: on (thrash), resumes by itself about 13:15 · continues this hour: 2 of 3",
    );
    has(16, "about 2026-10-22 13:05");
    has(18, "continues this hour: unknown of 3");
    has(
        12,
        "pointers: 3 saved files hold no summary text; the full summaries are in Claude Code's transcript /x/té.jsonl and 2 more",
    );
    has(
        11,
        "compactions: 7 in this session; last 5 (2 not ok) · join_conflict 1:\n",
    );
    has(11, "· late · pointer /");
}

/// The count of rulings with no page: what makes it older than the session.
#[test]
fn a_count_and_what_came_after_it() {
    let w = World::new("st-count");
    let t = "x/t.jsonl";
    let first = "{\"type\":\"user\",\"message\":{\"content\":\"a\"}}\n";
    let bound = "{\"type\":\"system\",\"subtype\":\"compact_boundary\",\"uuid\":\"u1\",\
                 \"timestamp\":\"2026-10-21T10:00:00.000Z\",\"compactMetadata\":{\"trigger\":\"auto\",\"preTokens\":5}}\n";
    let sha = "ab".repeat(32);
    let note = format!(
        "{{\"v\":1,\"list\":[{{\"id6\":\"a1b2c3\",\"sha\":\"{sha}\",\"at\":\"2026-10-21T13:00:00+03:00\"}},5]}}"
    );
    let own = |p: &str| at(&format!("{SID}/{p}"));
    let noted = NOW_S as i64 - 3912;
    let case = |name: &str, ds: &str, more: &str, after: &str| {
        let count = format!(
            "{{\"v\":1,\"sid\":\"{SID}\",\"read\":true,\"count\":7,\"ds\":\"{ds}\",\"ts\":{},\"tp\":\"{}\"{more}}}",
            first.len(),
            w.at(t)
        );
        base(&w, name, "", "")
            .file(&own("rulings/unfiled.json"), count)
            .file(&classic(), row("health_compaction", ""))
            .file(t, format!("{first}{after}"))
            .step(call(&w, &[]))
    };
    let copy = format!(
        "---\nsession_id: {SID}\nactor: main\nnonce: a0a00000\ndate: 2026-10-21T10:00:00+03:00\n---\nx\n"
    );
    let copy_at = format!("w/r/b/compact/2026-10-21_10-00-00_{}_c1-x.md", &SID[..8]);
    let copied = NOW_S as i64 - 14712;
    let all = [
        case("nothing after", "0:0", "", ""),
        case("a turn after", "0:0", "", first),
        case("a compaction after", "0:0", "", bound),
        case("its own compaction", "0:0", ",\"pc\":true", bound),
        case(
            "its own, a turn before",
            "0:0",
            ",\"pc\":true",
            &format!("{first}{bound}"),
        ),
        case(
            "its own and another",
            "0:0",
            ",\"pc\":true",
            &format!("{bound}{bound}"),
        ),
        case("its own, read", "0:0", ",\"pc\":true,\"own\":true", bound),
        case("a document less", "1:5", "", ""),
        case("no document set", "", "", ""),
        case("a shorter transcript", "0:0", ",\"ts\":999999", ""),
        case("a copy", &format!("1:{copied}"), "", "").file(&copy_at, &copy),
        case("a copy since", "0:0", "", "").file(&copy_at, &copy),
        case("a noted stash", &format!("1:{noted}"), "", "")
            .file(&own("rulings/stash.json"), &note)
            .file(&own("pending/a1b2c3.post.md"), "x"),
        case("a noted stash that is gone", &format!("1:{noted}"), "", "")
            .file(&own("rulings/stash.json"), &note),
        case("another transcript", "0:0", ",\"tp\":\"/none\"", ""),
    ];
    let ran = same(&w, &all);
    let has = |n: usize, t: &str| assert!(out(&ran[n]).contains(t), "{t}\n{}", out(&ran[n]));
    for n in [0, 1, 3, 10, 12] {
        has(n, "unfiled 7");
    }
    for n in [2, 4, 5, 6, 7, 11, 13] {
        has(n, "unfiled not checked");
    }
}

#[test]
fn usage_errors_and_no_session() {
    let w = World::new("st-use");
    let words = |l: &[&str]| Step {
        args: l.iter().map(|a| a.to_string()).collect(),
        ..Step::default()
    };
    let cwd = w.at("x");
    let mut all = Vec::new();
    for l in [
        &["status"][..],
        &["status", "--sid"],
        &["status", "--sid", ""],
        &["status", "--sid", "  "],
        &["status", "--sid", "${CLAUDE_SESSION_ID}"],
        &["status", "--sid", "smoke"],
        &["status", "--sid", "anon-5"],
        &["status", "--sid", "a/b"],
        &["status", "--sid", "é"],
        &["status", "--sid", SID, "--sid", "a/b"],
        &["status", "--other", "x"],
        &["status", "--other"],
        &["status", "--json", "--sid", SID],
        &["status", "--cwd"],
        &["status", "--cwd", "", "--sid", SID],
        &["status", "--cwd", "/none/é", "--sid", SID],
        &[
            "status",
            &format!("--sid={SID}"),
            "--cwd",
            &cwd,
            "--compact-target-tokens",
            "5",
        ],
        &["status", "--root", "rel", "--sid", SID],
        &["status", "--log-dir", "rel", "--sid", SID],
    ] {
        all.push(base(&w, &l.join(" "), "", "").step(words(l)));
    }
    let ran = same(&w, &all);
    let codes: Vec<i32> = ran.iter().map(|r| r[0].0.0).collect();
    assert!(codes.contains(&64) && codes[0] == 0, "{codes:?}");
    assert!(out(&ran[0]).contains("\nsession: unknown (no session id); this session's"));
    // refused here, taken by Perl: a word that ends with a newline (PF-2), one nothing reads (PF-3)
    for l in [
        &["status", "--cwd", &format!("{cwd}\n"), "--sid", SID][..],
        &["status", "--sid", &format!("{SID}\n")],
        &["status", "--sid", SID, "more"],
        &["status", "more"],
    ] {
        let n = w.run(Who::Native, &base(&w, "", "", "").step(words(l)));
        let (code, out, err) = &n[0].0;
        assert_eq!((*code, out.len()), (64, 0), "{l:?}");
        assert!(err.starts_with(b"usage: "), "{l:?}");
    }
    // nothing is written without a session
    let first = &ran[0][0].1;
    assert!(!first.iter().any(|f| f.0.ends_with(".watch")), "{first:?}");
}

#[test]
fn no_log_folder() {
    let w = World::new("st-nolog");
    // a refused log folder gives way to the default root's: no log folder needs that one in git too
    let case = |name: &str, git: &str, options: &str| {
        Case::new(name)
            .file(FILE, settings(options, ""))
            .dir("x")
            .file(&format!("{git}/.git/HEAD"), "ref: refs/heads/main\n")
            .file(
                &format!("{git}/.git/config"),
                "[core]\n\trepositoryformatversion = 0\n",
            )
            .dir(&format!("{git}/.git/objects"))
            .dir(&format!("{git}/.git/refs"))
            .step(call(&w, &[]))
            .step(store(&w, &[]))
    };
    let log = format!("\"log_dir\":\"{}\"", w.at("x/logs"));
    let all = [
        case("home", "home", ""),
        case("home, the watcher off", "home", "\"watcher\":false"),
        case(
            "home, a log folder there",
            "home",
            &format!("\"log_dir\":\"{}\"", w.at("home/logs")),
        ),
        case("the log folder", "x", &log),
    ];
    let ran = same(&w, &all);
    assert!(
        out(&ran[0]).starts_with("status: no log folder (root-in-git)\nplugin: "),
        "{}",
        out(&ran[0])
    );
}

#[test]
fn summary_forms_and_notes() {
    let w = World::new("st-form");
    let mut all = Vec::new();
    for form in ["native", "native-plus", "handoff", " Native ", "odd"] {
        for pages in ["", ",\"rulings_pages\":true"] {
            let options = format!("\"summary_form\":\"{form}\"{pages}");
            all.push(
                base(&w, &options, &options, "")
                    .step(call(&w, &[]))
                    .step(store(&w, &[])),
            );
        }
    }
    let odd = "\"handoff_turn_max_tokens\":\"x\",\"protected_branches\":[\"a\",\"é\"],\"watcher\":{},\
               \"idle_handoff_turn\":\"on\"";
    all.push(
        base(&w, "notes", odd, "")
            .step(call(&w, &[]))
            .step(store(&w, &[])),
    );
    let ran = same(&w, &all);
    assert!(out(&ran[0]).contains("\nsummary form: native (Claude"));
    assert!(out(&ran[1]).contains("\nsummary form: handoff (summary_form is native, but"));
    assert!(out(&ran[2]).contains("\nsummary form: native-plus (Claude"));
    assert!(out(&ran[10]).contains("\nnote: "), "{}", out(&ran[10]));
}

/// The plugin's name before its rename, as settings.pm has it.
fn former_name(w: &World) -> String {
    let perl = std::fs::read_to_string(w.stage().join("helper/lib/settings.pm")).unwrap();
    let (_, l) = perl.split_once("our @FORMER_NAMES = ('").unwrap();
    l.split_once('\'').unwrap().0.to_string()
}

#[test]
fn options_under_a_former_name() {
    let w = World::new("st-old");
    let old = former_name(&w);
    let file = |keys: &str| format!("{{\"pluginConfigs\":{{{keys}}}}}");
    let some = format!(
        "\"{old}@é\":{{\"options\":{{\"a\":1,\"b\":2}}}},\"{old}@a\":{{\"options\":{{\"a\":1}}}},\
         \"{old}@none\":{{\"options\":{{}}}},\"{old}@list\":{{\"options\":[1]}},\"{old}@x\":5,\
         \"{old}-more@m\":{{\"options\":{{\"a\":1}}}},\"o@m\":{{\"options\":{{\"a\":1}}}}"
    );
    let key = |m: &str| format!(",\"afk-compact@{m}\":{{\"options\":{{\"cooldown_ms\":20000}}}}");
    let case = |name: &str, text: String| {
        Case::new(name)
            .file(FILE, text)
            .dir("x")
            .step(call(&w, &[]))
            .step(store(&w, &[]))
    };
    let all = [
        case("no key of this name", file(&some)),
        case("a key", file(&(some.clone() + &key("m")))),
        case("two keys", file(&(some.clone() + &key("m") + &key("n")))),
        case("a list", "{\"pluginConfigs\":[1]}".into()),
    ];
    let ran = same(&w, &all);
    let has = |n: usize, t: &str| assert!(out(&ran[n]).contains(t), "{t}\n{}", out(&ran[n]));
    has(
        0,
        &format!("\"{old}@a\" is not read; move it to \"afk-compact@…\""),
    );
    has(
        1,
        &format!("2 plugin options saved under the old name \"{old}@é\" are not read"),
    );
    has(1, "move them to \"afk-compact@m\" in /config\n");
}

/// Bytes that are no UTF-8 in the home folder's path and in --cwd.
#[test]
fn paths_that_are_no_text() {
    use std::os::unix::ffi::OsStringExt;
    let w = World::new("st-bytes");
    let odd = |p: &str| OsString::from_vec([p.as_bytes(), b"/caf\xe9"].concat());
    let mut at_home = store(&w, &[]);
    at_home.env.push(("HOME", odd("/none")));
    let mut at_cwd = call(&w, &[]);
    at_cwd.args.truncate(3);
    at_cwd.last = vec!["--cwd".into(), odd(&w.at("x"))];
    let mut store_cwd = at_cwd.clone();
    store_cwd.args.truncate(1);
    let all = [
        base(&w, "home", "", "").step(at_home),
        base(&w, "cwd", "", "").step(at_cwd).step(store_cwd),
    ];
    same(&w, &all);
}

/// A plugin folder no command line can name, and one that an install replaced.
#[test]
fn a_plugin_folder_with_both_quotes_and_a_notice() {
    let w = World::new("st-q'\"x");
    std::fs::write(w.stage().join(".orphaned_at"), "1792570000000\n").unwrap();
    let due = "{\"lastVersion\":\"2.1.9\",\"smokeDue\":\"2.1.9\"}";
    let c = Case::new("quotes")
        .file(
            "home/.local/state/afk-compact/handoffs/.watch/version.json",
            due,
        )
        .file(
            FILE,
            settings(
                "\"queue_cmd\":\"/bin/cat\",\"restart_on_update\":\"on\"",
                "",
            ),
        )
        .dir("home/.claude/handoffs/r/b1")
        .dir("x")
        .step(call(&w, &[]))
        .step(store(&w, &[]));
    let ran = same(&w, &[c]);
    assert!(
        out(&ran[0]).contains("store_path_unquotable"),
        "{}",
        out(&ran[0])
    );
    assert!(out(&ran[0]).contains("\nplugin notice: this session runs "));
}

/// A session under the launcher, and what the launcher refused.
#[test]
fn a_launcher_and_its_refusals() {
    let w = World::new("st-launch");
    let token = "0123456789abcdef";
    let run = "home/.cache/afk-compact";
    let l = format!("{run}/L-{token}");
    let up = std::os::unix::process::parent_id();
    let json = |pid: u32, proto: &str, t: &str| {
        format!("{{\"proto\":{proto},\"token\":\"{t}\",\"pid\":{pid}}}")
    };
    let proto = {
        let perl = std::fs::read_to_string(w.stage().join("helper/lib/restart.pm")).unwrap();
        let (_, l) = perl.split_once("our $PROTO = ").unwrap();
        l.split_once(';').unwrap().0.trim().to_string()
    };
    let now = NOW_S as i64;
    let refusal = |reason: &str, at: i64, sid: &str| {
        format!("proto={proto}\nreason={reason}\nsid={sid}\nat={at}\n")
    };
    let launch = w.at(&l);
    let vars = [
        ("AFK_COMPACT_LAUNCH", launch.as_str()),
        ("CLAUDE_CODE_EXECPATH", "/x/versions/2.1.5"),
    ];
    let fg = [vars[0], vars[1], ("STORE_TEST_RESTART_FG", "1")];
    let case = |name: &str, data: String| {
        base(&w, name, "\"restart_on_update\":\"on\"", "")
            .file(&format!("{l}/launcher.json"), data)
            .step(env(call(&w, &[]), &vars))
            .step(env(call(&w, &[]), &fg))
            .step(env(store(&w, &[]), &fg))
    };
    let other = "1c5e7a10-1111-4222-8333-444455556666";
    let file = |n: u32| format!("{run}/last-refusal-{n:016x}");
    let all = [
        case("live", json(up, &proto, token)),
        case("bound", json(up, &proto, token)).file(&format!("{l}/sid"), SID),
        case("another's", json(up, &proto, token)).file(&format!("{l}/sid"), other),
        case("not above", json(std::process::id(), &proto, token)),
        case("dead", json(999_999, &proto, token)),
        case("another token", json(up, &proto, "0")),
        case("another protocol", json(up, "99", token)),
        case("refusals", json(up, &proto, token))
            .file(&file(1), refusal("cap", now - 60, SID))
            .file(&file(2), refusal("expired", now - 30, other))
            .file(&file(3), refusal("odd-one", now - 90, SID))
            .file(&file(4), refusal("cap", now - 6_000_000, SID))
            .file(&file(5), refusal("Not A Reason", now, SID))
            .file(&file(6), refusal("cap", now, "x"))
            .file(&file(7), "proto=99\n"),
    ];
    // the launcher's folders are their owner's alone
    let private = |who: Who, c: &Case| {
        let mut c = c.clone();
        for s in &mut c.steps {
            s.private = vec![run.into(), l.clone()];
        }
        w.run(who, &c)
    };
    let ran = all_same(&all, |c| (private(Who::Perl, c), private(Who::Native, c)));
    let has = |n: usize, t: &str| assert!(out(&ran[n]).contains(t), "{t}\n{}", out(&ran[n]));
    has(0, "launcher afk-compact-claude (proto ");
    has(3, "was not started through the launcher");
    has(7, "launcher did not restart session 0b5e7a10 (odd-one");
}
