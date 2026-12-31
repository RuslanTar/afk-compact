//! `status` against its Perl twin over the same files. Until the command is whole, `__test status` prints the
//! lines that are ready and a status.pl whose `run` prints the same ones stands in the stage
//! (cmd/status.rs). A line's text is compared whole, and every file left.
#![cfg(unix)]

mod common;

use common::twin::{Case, NOW_S, Ran, SID, Step, Who, World, all_same};
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;

/// status.pl's last line, and what stands in its place: `run` with the lines that need another package's
/// function left out.
const LAST: &str = "exit(args::main(\\&run, @ARGV));";
const PARTS: &str = r#"sub parts {
    my ($opt) = args::parse(\@_, known => [qw(sid root log-dir cwd)]);
    my $sid;
    if (args::no_sid($opt->{sid}) || args::reserved_sid($opt->{sid})) {
        rc::init(sid => undef, writer => 'helper', flags => settings::flags_from($opt));
    } else {
        $sid = args::init_sid($opt);
    }
    no warnings qw(redefine once);
    *sessions::count_fresh = sub { 1 };
    require "watch.pm"; require watch::alerts;
    *watch::alerts::text_for = sub { $_[1] };
    if (!defined rc::watch()) { args::out(plugin_lines(), root_lines()); return 0 }
    my @out = (verdict_lines($sid), watcher_lines(), plugin_lines());
    my ($mod, $classic) = defined $sid ? map { _bytes_deep(rollup::stream_rows(rc::stream_path($_))) } qw(mod classic) : ([], []);
    my $headless;
    if (defined $sid) {
        push @out, thresholds($mod);
        $headless = is_headless($mod);
        push @out, headless_lines($headless), blocks($sid, $mod, $classic);
    } else {
        push @out, sprintf('thresholds: settings only (target %s · soft max %s · min_window %s)',
                           target_set(), rc::val('compact_soft_max_tokens'), min_window());
    }
    push @out, smoke_lines(), allow_lines($opt->{cwd}), user_run_lines($sid);
    push @out, root_lines(), legacy_lines(), mode_lines($opt->{cwd}), relaunch_lines(rc::sid_dir()), restart_lines($sid, $mod), prod_lines(), protected_lines(), regex_lines($classic);
    push @out, idle_lines($headless, $mod), keep_warm_lines($headless, $sid, defined $sid ? $mod : undef), usage_lines($sid), settings_keys_line(), values_lines();
    my $q = queue::mode_text();
    $q .= " (this session's queue state unknown: no session id)" if $q eq 'on' && !defined $sid;
    push @out, 'queue: ' . $q;
    push @out, '  queue check (user-run, above) runs your program\'s list once and checks the reply against assets/queue-contract.md'
        if $q ne 'off' && defined ctx::store_cmd();
    push @out, kept_lines(), rulings_setting_line(), health_lines($classic, $sid), watch_lines($sid);
    args::out(@out);
    return 0;
}
exit(args::main(\&parts, @ARGV));
"#;

fn world(tag: &str) -> World {
    let w = World::new(tag);
    let file = w.stage().join("helper/cmd/status.pl");
    let perl = std::fs::read_to_string(&file).unwrap();
    // the thresholds block stands in `run`: it is made a sub of its own, as it is written
    let from = perl.find("    # thresholds\n    my $eff").unwrap();
    let to = perl.find("    my $headless = is_headless($mod);").unwrap();
    let block = &perl[from..to];
    let sub = format!(
        "sub thresholds {{\n    my ($mod) = @_;\n    my @out;\n{block}    return @out;\n}}\n"
    );
    // and so are the blocks about the session
    let cut = |from: &str, to: &str| {
        let at = perl.find(from).unwrap();
        &perl[at..at + perl[at..].find(to).unwrap()]
    };
    let blocks = [
        cut(
            "    my $rolls = rollup::join_copies(",
            "    # halt and continues",
        ),
        cut(
            "    my $now = util::now();\n    my ($rec)",
            "    push @out, smoke_lines()",
        ),
        cut("    my $pol = _last(", "    push @out, store_lines("),
        cut(
            "    my $last_row = ",
            "    push @out, rulings_setting_line()",
        ),
    ]
    .concat();
    let sub = format!(
        "{sub}sub blocks {{\n    my ($sid, $mod, $classic) = @_;\n    my $d = rc::sid_dir();\n    \
         my @all = (@$mod, @$classic);\n    my @out;\n{blocks}    return @out;\n}}\n"
    );
    assert!(perl.contains(LAST));
    let perl = perl.replace(LAST, &(sub + PARTS));
    std::fs::write(&file, perl).unwrap();
    w
}

/// The case for one side: the words as they are, or as `__test status` takes them.
fn side(c: &Case, who: Who) -> Case {
    let mut c = c.clone();
    for s in &mut c.steps {
        if who == Who::Perl {
            s.args.insert(0, "status".into());
            continue;
        }
        let words: Vec<String> = s.args.iter().map(|a| format!("{a:?}")).collect();
        let line = format!(
            "{{\"id\":null,\"in\":{{\"args\":[{}]}}}}\n",
            words.join(",")
        );
        s.stdin = line.into_bytes();
        s.args = ["__test", "status", "--root", "/"]
            .map(String::from)
            .to_vec();
    }
    c
}

fn both(w: &World, c: &Case) -> (Ran, Ran) {
    let mut p = w.run(Who::Perl, &side(c, Who::Perl));
    for ((_, _, err), _) in &mut p {
        // Perl's own warning about a row with a value missing, which this helper does not print
        // (native/README.md, "The small commands")
        let own = |l: &[u8]| l.is_empty() || l.starts_with(b"Use of uninitialized value");
        if err.split(|c| *c == b'\n').all(own) {
            err.clear();
        }
    }
    let mut n = w.run(Who::Native, &side(c, Who::Native));
    for ((_, out, _), _) in &mut n {
        let first = b"{\"id\":null,\"out\":null}\n";
        assert!(
            out.starts_with(first),
            "{}: {}",
            c.name,
            String::from_utf8_lossy(out)
        );
        out.drain(..first.len());
    }
    (p, n)
}

fn same(w: &World, all: &[Case]) -> Vec<Ran> {
    all_same(all, |c| both(w, c))
}

/// A call with the session, over the root `w`.
fn call(w: &World, more: &[&str]) -> Step {
    let mut args = vec!["--sid".to_string(), SID.into(), "--cwd".into(), w.at("x")];
    args.extend(more.iter().map(|a| a.to_string()));
    Step {
        args,
        ..Step::default()
    }
}

/// The call without a session id.
fn store(w: &World, more: &[&str]) -> Step {
    let mut s = call(w, more);
    s.args.drain(..2);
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
    let w = world("st-set");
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
    let w = world("st-mod");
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
    let w = world("st-hook");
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
    let w = world("st-watch");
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
    let w = world("st-usage");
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
    let w = world("st-dirs");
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
    let w = world("st-ver");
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
    let w = world("st-mode");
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
    let w = world("st-ses");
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
            .file(&unfiled, file(",\"read\":true,\"count\":4"))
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
