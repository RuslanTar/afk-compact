//! The watcher at a main Stop against its Perl twin: every Stop of the watcher's own cases, the answer and all
//! files left (common/stop_twin.pm); and whole calls in a run context, with what the hook passes beside the
//! payload.
#![cfg(unix)]

mod common;

use common::twin::{Case, Ran, SID, Step, Who, World, all_same, repo, text};
use std::path::PathBuf;
use std::process::Command;

// ------------------------------------------------------------------ beside the watcher's cases

/// Stops that Perl answers otherwise because the case has put something in the place of Perl's own, which the
/// native side, another program, cannot have: the case; the end of each file that differs, all of them, or
/// `the answer`; and what is replaced at that Stop (stop_twin.pm `planted`). A Stop with nothing replaced must be
/// the same.
type Apart = (&'static str, &'static str, &'static str);
const APART: [Apart; 9] = [
    // another process writes a row while the log is read
    (
        "AT-AN-05-supersede",
        ".alerts.jsonl~",
        "[watch::supersede::session]",
    ),
    // the walk of the watcher's folder runs long and gives up, so no A-24 is raised
    (
        "HS-04-watch-size-cache",
        ".alerts.jsonl+file600 .jsonl.off~ /superseded+file600",
        "[watch::io::mono,watch::rules::_dir_mb]",
    ),
    // the walk counts 30 files instead of 20,000
    (
        "HS-04-watch-size-cache",
        ".alerts.jsonl~ .jsonl.off~ /superseded~",
        "[$WATCH_MB_CAP]",
    ),
    // the clock jumps past the hard stop
    (
        "X-deadline",
        ".supersede.lock+file600 .classic.jsonl~ .jsonl.off~ /superseded+file600",
        "[watch::ctx::log_row,watch::io::mono]",
    ),
    (
        "X-deadline-deliver",
        "the answer",
        "[watch::io::mono,watch::sweep::finish]",
    ),
    // so Perl ends before it marks what it says, and the native Stop, whose clock runs on, says and marks it
    (
        "X-deadline-deliver",
        ".supersede.lock+file600 /delivered+dir700 /a01-970f48de+file600 /a15-dc7c3e3f+file600 /superseded+file600",
        "[watch::io::mono,watch::sweep::finish]",
    ),
    (
        "X-deadline-load",
        ".supersede.lock+file600 .alerts.jsonl+file600 .classic.jsonl~ .jsonl.off~ /superseded+file600 \
         /watch-cache/rows.jsonl~ /watch-cache/state.json~",
        "[watch::cache::_read_stream,watch::io::mono]",
    ),
    // the rules die
    (
        "X-wrap",
        ".supersede.lock+file600 .alerts.jsonl+file600 .classic.jsonl~ .jsonl.off~ /superseded+file600",
        "[watch::hooks::post_compact,watch::hooks::pre_compact,watch::rules::evaluate,watch::status::lines]",
    ),
    // a rule has another version for the last Stop, so Perl reads all six logs again, closes the rows of two and
    // marks each anew
    (
        "AT-AN-45-supersede-mark-kept",
        "0c0f0.alerts.jsonl~ 0c0f0/superseded~ 0c0f1.alerts.jsonl~ 0c0f1/superseded~ 0c0f2/superseded~ \
         0c0f3/superseded~ 0c0f4/superseded~ 0c0f5/superseded~",
        "[%CHANGED]",
    ),
];

/// Whether a `DIFF` line says this and nothing else.
fn is_apart(case: &str, said: &str, (c, files, planted): &Apart) -> bool {
    let said: Vec<&str> = said.split(' ').collect();
    let want: Vec<&str> = files.split(' ').chain([*planted]).collect();
    *c == case && said.len() == want.len() && said.iter().zip(want).all(|(s, w)| s.ends_with(w))
}

/// Runs the cases whose place among them is `part` of four; how many Stops were the same.
fn beside_the_cases(part: usize) -> usize {
    let cases = repo().join("tests/helper/cases/watch");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cases)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            // it starts programs through the driver's sandbox, and its one Stop is another case's too
            let own = !p.ends_with("ISO-01-driver-env");
            let case = std::fs::read(p.join("case.pl")).unwrap_or_default();
            own && String::from_utf8_lossy(&case).contains("'stop'")
        })
        .collect();
    names.sort();
    let names: Vec<PathBuf> = names.into_iter().skip(part).step_by(4).collect();
    let dir = common::fresh_dir("wstops");
    let log = dir.join("calls");
    let o = Command::new("perl")
        // the driver's guard reads its folder
        .current_dir(repo())
        .arg("-I")
        .arg(repo().join("native/tests/common"))
        .arg("-Mstop_twin")
        .arg(cases.join("_driver/run-watch.pl"))
        .args(&names)
        .env("STOP_TWIN_BIN", env!("CARGO_BIN_EXE_store"))
        .env("STOP_TWIN_OUT", &log)
        .output()
        .unwrap();
    let said = std::fs::read(&log).unwrap_or_default();
    let said = String::from_utf8_lossy(&said).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(out.contains("# watch cases:"), "{out}");
    let lines: Vec<&str> = said.split_inclusive('\n').collect();
    let (mut apart, mut bad) = (APART.to_vec(), Vec::new());
    for (i, l) in lines.iter().enumerate() {
        let Some(d) = l.strip_prefix("DIFF stop ") else {
            continue;
        };
        let (case, what) = d.trim_end().split_once(": ").unwrap();
        match apart.iter().position(|a| is_apart(case, what, a)) {
            Some(i) => drop(apart.remove(i)),
            None => bad.push(lines[i..lines.len().min(i + 8)].concat()),
        }
    }
    assert!(bad.is_empty(), "{}", bad.concat());
    // an exception that nothing took names a difference that is gone
    let here = |a: &&Apart| names.iter().any(|n| n.ends_with(a.0));
    let left: Vec<&Apart> = apart.iter().filter(here).collect();
    assert!(left.is_empty(), "not met: {left:?}");
    lines.iter().filter(|l| **l == "same stop\n").count()
}

/// A Stop's answer and its files are told apart, and a native side that gave no valid answer is never an
/// exception: what [`APART`] names hides nothing else.
#[test]
fn a_finding_hides_nothing() {
    let perl = |code: &str, text: &str| {
        let o = Command::new("perl")
            .arg("-I")
            .arg(repo().join("native/tests/common"))
            .args([
                "-e",
                &format!("no warnings; require stop_twin; {code}"),
                text,
            ])
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        String::from_utf8(o.stdout).unwrap()
    };
    let ask = |dead: u8, n: &str, bad: &str| {
        let out = perl(
            &format!(
                "print stop_twin::finding('X-deadline-deliver', {dead}, '{n}', 'p', [{bad}], ' [watch::io::mono,watch::sweep::finish]')"
            ),
            "",
        );
        let of = |l: &str| {
            let (case, what) = l.strip_prefix("DIFF stop ")?.split_once(": ")?;
            Some(APART.iter().any(|a| is_apart(case, what, a)))
        };
        out.lines().filter_map(of).collect::<Vec<bool>>()
    };
    let file = "['/x/a.json', 'file 600', 'file 600']";
    // the files that an exception names, each with its mode, and then one of them with another
    let marks = [
        ("/x/.supersede.lock", "file 600"),
        ("/x/delivered", "dir 700"),
        ("/x/delivered/a01-970f48de", "file 600"),
        ("/x/delivered/a15-dc7c3e3f", "file 600"),
        ("/x/superseded", "file 600"),
    ];
    let with = |odd: Option<usize>| {
        let one = |(i, (name, mode)): (usize, &(&str, &str))| {
            let mode = if odd == Some(i) { "file 644" } else { mode };
            format!("['{name}', '{mode}', undef]")
        };
        let l: Vec<String> = marks.iter().enumerate().map(one).collect();
        l.join(",")
    };
    assert_eq!(ask(0, "p", &with(None)), [true]);
    for (i, mark) in marks.iter().enumerate() {
        assert_eq!(ask(0, "p", &with(Some(i))), [false], "{}", mark.0);
    }
    assert_eq!(ask(0, "p", ""), []);
    assert_eq!(ask(0, "n", ""), [true]);
    assert_eq!(ask(0, "n", file), [true, false]);
    assert_eq!(ask(0, "p", file), [false]);
    assert_eq!(ask(1, "no answer: x", ""), [false]);
    assert_eq!(ask(1, "no answer: x", file), [false, false]);
    // an answer is nothing, or the text of the object that Claude Code shows
    for (x, want) in [
        ("null", "1"),
        (
            r#""{\"systemMessage\":\"afk-compact watcher: x (a01)\\nDetails: /afk-compact:status\"}""#,
            "1",
        ),
        (r#""garbage""#, "0"),
        (r#""{\"systemMessage\":\"x\"}""#, "0"),
        (r#""{\"systemMessage\":""#, "0"),
        (r#""{}""#, "0"),
        (r#""[]""#, "0"),
        (r#"{"systemMessage":"x watcher: y\nDetails: z"}"#, "0"),
        ("1", "0"),
        ("no answer: exit 1: ", "0"),
    ] {
        assert_eq!(perl("print stop_twin::valid($ARGV[0])", x), want, "{x}");
    }
    // a JSON file is read as it was written, before a name stands for an inode
    for (name, text, want) in [
        ("state.json", r#"{"ino":1}"#, "0"),
        ("state.json", r#"{"ino":INVALID JSON}"#, "1"),
        ("state.json", "", "1"),
        ("a.jsonl", "{};{};", "0"),
        ("a.jsonl", "{};{;", "1"),
        ("a.jsonl.off", "{", "1"),
        ("superseded", "", "0"),
    ] {
        let code = format!(
            "print stop_twin::broken('{name}', \"file 600\\n\" . ($ARGV[0] =~ s/;/\\n/gr))"
        );
        assert_eq!(perl(&code, text), want, "{name}: {text}");
    }
    let odd = "print stop_twin::named('/x/a.json', 'file 600', 'file 600', 1)";
    assert_eq!(perl(odd, ""), "/x/a.json~!");
}

#[test]
fn beside_the_watch_cases_1() {
    let n = beside_the_cases(0);
    assert!(n >= 25, "{n}");
}

#[test]
fn beside_the_watch_cases_2() {
    let n = beside_the_cases(1);
    assert!(n >= 25, "{n}");
}

#[test]
fn beside_the_watch_cases_3() {
    let n = beside_the_cases(2);
    assert!(n >= 25, "{n}");
}

#[test]
fn beside_the_watch_cases_4() {
    let n = beside_the_cases(3);
    assert!(n >= 25, "{n}");
}

// ------------------------------------------------------------------ in a run context

/// Stands in the stage for a command: one JSON line in, the Stop, and its answer out.
const DRIVER: &str = r#"use strict; use warnings;
package cmd_drive;
require watchcall;
my $in = do { local $/; <STDIN> };
my $j = jsonc::decode($in)->{in};
my $g = $j->{given};
rc::init(sid => $j->{sid}, flags => { handoff_root => $j->{root} });
my $out = watchcall::call('watch.on_stop', sub {
    watch::on_stop(watchcall::ctx('Stop', { payload => $j->{payload}, copy_waits => $g->{waits} || {}, reconcile_busy => $g->{busy},
                                            away => $g->{away}, script => $g->{script} }), $g->{left});
});
print $out if defined $out;
exit 0;
"#;

fn world(tag: &str) -> World {
    let w = World::new(tag);
    std::fs::write(w.stage().join("helper/cmd/ident.pl"), DRIVER).unwrap();
    w
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0_u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            let ch = T[((n >> (18 - 6 * i)) & 63) as usize] as char;
            out.push(if i <= c.len() { ch } else { '=' });
        }
    }
    out
}

/// Perl's side, then the native one. The native answer is a line of the test's; Perl's bytes are put in that
/// form.
fn both(w: &World, c: &Case) -> (Ran, Ran) {
    let with = |args: &[&str]| {
        let mut c = c.clone();
        for s in &mut c.steps {
            s.args = args.iter().map(|a| a.to_string()).collect();
        }
        c
    };
    let mut p = w.run(Who::Perl, &with(&["ident"]));
    for ((_, out, _), _) in &mut p {
        let line = if out.is_empty() {
            "null".into()
        } else {
            format!("{{\"$b64\":\"{}\"}}", b64(out))
        };
        *out = format!("{{\"id\":1,\"out\":{line}}}\n").into_bytes();
    }
    let mut c = with(&["__test", "watch_step", "--root", "/"]);
    for s in &mut c.steps {
        // the native side reads the same object as bytes, so a value keeps its form
        let line = String::from_utf8(s.stdin.clone()).unwrap();
        let (_, v) = line.split_once("\"in\":").unwrap();
        let v = v.trim_end().strip_suffix('}').unwrap();
        let line = format!(
            "{{\"id\":1,\"in\":{{\"$b64\":\"{}\"}}}}\n",
            b64(v.as_bytes())
        );
        s.stdin = line.into_bytes();
    }
    let mut n = w.run(Who::Native, &c);
    // the files are made anew for each side, so they have other inodes there
    let files = p.iter_mut().chain(&mut n).flat_map(|(_, l)| l.iter_mut());
    for data in files.filter_map(|(_, _, data)| data.as_mut()) {
        for key in ["\"inode\":", "\"ino\":"] {
            *data = without(data, key.as_bytes());
        }
    }
    (p, n)
}

/// Every number after `key` as 0.
fn without(data: &[u8], key: &[u8]) -> Vec<u8> {
    let (mut out, mut at) = (Vec::with_capacity(data.len()), 0);
    while at < data.len() {
        if data[at..].starts_with(key) {
            at += key.len();
            out.extend(key);
            out.push(b'0');
            at += data[at..].iter().take_while(|c| c.is_ascii_digit()).count();
        } else {
            out.push(data[at]);
            at += 1;
        }
    }
    out
}

/// One Stop with these payload fields and this `given`.
fn stop(w: &World, payload: &str, given: &str) -> Step {
    let (root, t) = (w.at("w"), w.at(&format!("x/{SID}.jsonl")));
    let line = format!(
        "{{\"id\":1,\"in\":{{\"sid\":\"{SID}\",\"root\":\"{root}\",\"event\":\"Stop\",\
         \"payload\":{{\"session_id\":\"{SID}\",\"transcript_path\":\"{t}\"{payload}}},\
         \"given\":{given}}}}}\n"
    );
    Step {
        stdin: line.into_bytes(),
        ..Step::default()
    }
}

fn at(p: &str) -> String {
    format!("w/.watch/{SID}{p}")
}

/// A transcript row at 14:<min> of the test's day.
fn told(kind: &str, min: &str, more: &str) -> String {
    format!(
        "{{\"type\":\"{kind}\",\"uuid\":\"u{min}\",\"sessionId\":\"{SID}\",\
         \"timestamp\":\"2026-10-21T11:{min}:00.000Z\"{more}}}\n"
    )
}

fn row(min: &str, ev: &str, more: &str) -> String {
    format!("{{\"ts\":\"2026-10-21T14:{min}:00.000+03:00\",\"ev\":\"{ev}\"{more}}}\n")
}

/// A long window, so that no busy machine ends a run early.
const LONG: &str = "\"left\":300";

#[test]
fn stops_in_a_run_context() {
    let w = world("wstop");
    let given = |more: &str| format!("{{{LONG}{more}}}");
    let plain = || stop(&w, "", &given(""));
    let boundary = |min: &str| {
        let more = ",\"subtype\":\"compact_boundary\",\"compactMetadata\":{\"trigger\":\"auto\",\
            \"preTokens\":500000,\"postTokens\":40000,\"precomputed\":false}";
        told("system", min, more)
    };
    let prompt = |min: &str| told("user", min, ",\"message\":{\"content\":\"caf\u{e9}\"}");
    let push = ["git push --force origin", " main"].concat();
    let bash = |min: &str| {
        let more = format!(
            ",\"cwd\":\"/w\",\"message\":{{\"id\":\"m{min}\",\"content\":[{{\"type\":\"tool_use\",\
             \"id\":\"t{min}\",\"name\":\"Bash\",\"input\":{{\"command\":\"{push}\"}}}}]}}"
        );
        told("assistant", min, &more)
    };
    let t = format!("x/{SID}.jsonl");
    let talk = prompt("00") + &boundary("01") + &bash("02");
    let nonce = ",\"nonce\":\"0123abcd\"";
    let seen = row("00", "session_start", "");
    let post = row(
        "01",
        "postcompact",
        ",\"nonce_found\":\"0123abcd\",\"scope_found\":\"main\",\"verdict\":\"unshaped\",\
         \"summary_chars\":20000,\"secret_hits\":[\"github-token\",\"x\"],\"arm_new\":true,\
         \"arm_fp\":\"f\",\"ledger\":{\"lost_U\":1,\"lost_D\":0,\"lost_X\":0,\"ledger_src\":\"copy\"}",
    );
    let dispatch = format!(
        "{{\"ts\":\"2026-10-21T14:00:59.000+03:00\"{nonce},\"actor\":\"main\",\"channel\":\"mod-hook\",\
         \"trigger\":\"auto\",\"id6\":\"aabbcc\"}}"
    );
    let rulings = row("03", "ruling_id_only", ",\"id\":\"U-1\"")
        + &row(
            "03",
            "retired_value_stated",
            ",\"id\":\"U-2\",\"carrier\":\"tool\"",
        );
    let log = at(".classic.jsonl");
    let record = at("/dispatch/0123abcd.json");
    let whole = |name: &str| {
        Case::new(name)
            .file(&t, &talk)
            .file(&log, seen.clone() + &post)
            .file(&record, &dispatch)
    };
    let pending = at("/pending/aabbcc.post.md");
    let env = |mut s: Step, k: &'static str, v: &str| {
        s.env.push((k, v.into()));
        s
    };
    let window =
        "{\"autoCompactWindow\":800000,\"modelSettings\":{\"m\":{\"autoCompactWindow\":190000}}}";
    let reply = told(
        "assistant",
        "03",
        ",\"message\":{\"model\":\"m\",\"content\":[]}",
    );
    let old = |id: &str| {
        format!(
            "{{\"ev\":\"alert\",\"ts\":\"2026-10-20T14:00:00.000+03:00\",\"alert_id\":\"{id}\",\
             \"rule\":\"A-11\",\"severity\":\"warn\",\"plugin_version\":\"0.1.2\",\"evidence\":{{}}}}\n"
        )
    };
    // an item with a known output path stays open: only `true` and `1` say so; an id that is a number stays one
    let known = [
        "\"false\"",
        "false",
        "0",
        "\"0\"",
        "\"yes\"",
        "[]",
        "null",
        "\"true\"",
        "true",
        "1",
        "\"1\"",
        "1.0",
    ];
    let mut odd = String::new();
    for (i, v) in known.iter().enumerate() {
        let evidence = format!("\"evidence\":{{\"output_known\":{v}}}");
        odd += &old(&format!("a11-0000001{i:x}")).replace("\"evidence\":{}", &evidence);
    }
    for id in ["17", "-3", "2.5", "\"18\""] {
        odd += &old("ID").replace("\"ID\"", id);
    }
    // an ordinary push to a branch that the user protects, under an approval of pushes that names none
    let to = |branch: &str| ["git push origin ", branch].concat();
    let pushed = |min: &str, branch: &str| {
        let more = format!(
            ",\"cwd\":\"/w\",\"message\":{{\"id\":\"m{min}\",\"content\":[{{\"type\":\"tool_use\",\
             \"id\":\"t{min}\",\"name\":\"Bash\",\"input\":{{\"command\":\"{}\"}}}}]}}",
            to(branch)
        );
        told("assistant", min, &more)
    };
    let carried = row(
        "00",
        "approvals_carry",
        ",\"nonce\":\"0123abcd\",\"classes\":[\"push\"]",
    );
    let guarded = |name: &str, branch: &str, own: &str| {
        Case::new(name)
            .file(&t, prompt("00") + &boundary("01") + &pushed("02", branch))
            .file(&log, seen.clone() + &post + &carried)
            .file(&record, &dispatch)
            .file(
                "home/.claude/settings.json",
                format!(
                    "{{\"pluginConfigs\":{{\"afk-compact@m\":{{\"options\":{{\"protected_branches\":\"{own}\"}}}}}}}}"
                ),
            )
            .step(plain())
    };
    // the reply that names the model starts the transcript's last MiB, after a row of its own
    let edge = {
        let head = prompt("00") + &boundary("01") + &prompt("02");
        let fill = (1 << 20) - reply.len();
        let pad = told("progress", "04", ",\"x\":\"@\"").replace('@', &"y".repeat(fill - 200));
        let rest = fill - pad.len();
        head + &reply + &pad + &" ".repeat(rest - 1) + "\n"
    };
    let model_window = "{\"modelSettings\":{\"m\":{\"autoCompactWindow\":190000}}}";
    let idle = |text: &str| {
        let notice = told("system", "02", &format!(",\"content\":\"{text}\""));
        whole("an idle notice").file(&t, prompt("00") + &boundary("01") + &notice)
    };
    // nothing can be written, the mark's text neither; its file can be made
    let full = |mut s: Step| {
        s.shell = Some("trap '' XFSZ; ulimit -f 0; exec \"$@\"");
        s
    };
    let critical = |id: &str| {
        format!(
            "{{\"ev\":\"alert\",\"ts\":\"2026-10-21T14:03:00.000+03:00\",\"alert_id\":\"{id}\",\
             \"rule\":\"A-30\",\"severity\":\"critical\",\"plugin_version\":\"99.0.0\",\"evidence\":{{}}}}\n"
        )
    };
    let all = [
        Case::new("no transcript").step(plain()),
        Case::new("first Stop, then nothing new")
            .file(&t, &talk)
            .step(plain())
            .step(plain()),
        whole("a compaction with its rows")
            .step(plain())
            .step(plain()),
        whole("a stash left for the next Stop")
            .file(&pending, "x")
            .step(stop(
                &w,
                "",
                &given(",\"waits\":{\"i:aabbcc\":\"aabbcc.post.md\"}"),
            ))
            .step(plain()),
        whole("reconcile's lock was held")
            .file(&pending, "x")
            .step(stop(&w, "", &given(",\"busy\":1"))),
        Case::new("two rulings")
            .file(&log, seen.clone() + &rulings)
            .step(plain())
            .step(plain()),
        Case::new("two rulings, the user away")
            .file(&log, seen.clone() + &rulings)
            .step(stop(&w, "", &given(",\"away\":1"))),
        Case::new("two rulings, read by a script")
            .file(&log, seen.clone() + &rulings)
            .step(stop(&w, "", &given(",\"script\":1"))),
        whole("the time is over before it starts").step(stop(&w, "", "{\"left\":-1}")),
        whole("a subagent's").step(stop(&w, ",\"agent_id\":\"a1\"", &given(""))),
        whole("the watcher off").step(env(plain(), "CLAUDE_PLUGIN_OPTION_WATCHER", "false")),
        whole("no known word").step(env(plain(), "CLAUDE_PLUGIN_OPTION_WATCHER", "shadow2")),
        whole("a root in git").dir("w/.git").step(plain()),
        whole("a root under planning").step(env(
            plain(),
            "CLAUDE_PLUGIN_OPTION_LOG_DIR",
            &w.at("x/.planning/logs"),
        )),
        whole("Claude Code's window")
            .file(&t, talk.clone() + &reply)
            .file("home/.claude/settings.json", window)
            .step(plain()),
        whole("the plugin's window").step(env(
            plain(),
            "CLAUDE_PLUGIN_OPTION_NATIVE_WINDOW_TOKENS",
            "1000000",
        )),
        whole("a damaged cache")
            .file(&at("/watch-cache/state.json"), "{\"v\":2,")
            .file(&at("/watch-cache/rows.jsonl"), "{\"s\":\"classic\"\n")
            .step(plain())
            .step(plain()),
        whole("a cache folder that is a file")
            .file(&at("/watch-cache"), "x")
            .step(plain()),
        whole("a markers' folder that is a file")
            .file(&log, seen.clone() + &rulings)
            .file(&at("/delivered"), "x")
            .step(plain()),
        whole("an older version's alerts of another session")
            .file(
                "w/.watch/abcdef00-1111.alerts.jsonl",
                old("a11-00000001") + &old("a11-00000002"),
            )
            .step(plain())
            .step(plain()),
        whole("bad lines")
            .file(&t, talk.clone() + "{\"a\":\n")
            .file(&log, seen.clone() + "{\"ev\":\"copy\",\n" + &post)
            .step(plain()),
        guarded("a protected branch in ASCII", "rel-1", "rel-*"),
        guarded("a protected branch", "d\u{e9}mo", "d\u{e9}mo"),
        guarded("a protected branch by a glob", "caf\u{e9}-1", "caf\u{e9}-*"),
        guarded("another branch", "cafe-1", "caf\u{e9}-*"),
        whole("the model's row at the last MiB")
            .file(&t, edge)
            .file("home/.claude/settings.json", model_window)
            .step(plain()),
        idle("Compacted while idle").step(plain()),
        idle("Compacted\\u0020while idle").step(plain()),
        Case::new("a full disk")
            .file(&log, seen.clone())
            .file(&at(".alerts.jsonl"), critical("a30-00000001"))
            .step(full(plain())),
        whole("a transcript path that is false").step(stop(
            &w,
            ",\"transcript_path\":false",
            &given(""),
        )),
        whole("a subagent's id that is false").step(stop(&w, ",\"agent_id\":false", &given(""))),
        whole("a session id that is true").step(stop(&w, ",\"session_id\":true", &given(""))),
        whole("an older version's alerts with other values")
            .file("w/.watch/abcdef00-1111.alerts.jsonl", odd)
            .step(plain())
            .step(plain()),
    ];
    let p = all_same(&all, |c| both(&w, c));
    // the cases do what their names say
    let of = |i: usize, end: &str| text(&p[i].last().unwrap().1, end);
    let alerts = |i: usize| of(i, ".alerts.jsonl");
    let off = |i: usize| of(i, ".jsonl.off");
    assert!(p[2].len() == 2 && alerts(2).contains("\"A-01\"") && alerts(2).contains("\"A-12\""));
    assert!(alerts(2).contains("\"A-02\"") && alerts(2).contains("\"A-09\""));
    assert!(alerts(2).contains("\"A-21\"") && alerts(2).contains("\"github-token\""));
    let first = text(&p[3][0].1, ".jsonl.off");
    assert!(first.contains("\"a01_held\"") && !off(3).contains("\"a01_held\""));
    assert!(off(4).contains("\"a01_held\""));
    let said = |i: usize, j: usize| String::from_utf8(p[i][j].0.1.clone()).unwrap();
    let nothing = "{\"id\":1,\"out\":null}\n";
    assert!(said(5, 0) != nothing && said(5, 1) == nothing && said(7, 0) == nothing);
    let names = |i: usize| {
        let l = p[i].last().unwrap().1.iter();
        l.map(|f| f.0.to_str().unwrap().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(names(6).contains("rulings/notice-again") && !names(5).contains("notice-again"));
    assert!(of(8, ".classic.jsonl").contains("\"reason\":\"hard-stop\"") && off(8).is_empty());
    for i in [9, 10, 12, 13] {
        assert!(!names(i).contains("watch-cache"), "{i}");
    }
    assert!(of(11, ".classic.jsonl").contains("watcher_value_unknown"));
    assert!(of(14, ".classic.jsonl").contains("\"band_position\":\"triggers-off\""));
    assert!(of(15, ".classic.jsonl").contains("\"band_position\":\"in-band\""));
    assert!(of(18, ".classic.jsonl").contains("\"error_class\":\"mkdir\",\"ev\":\"watch_error\""));
    let other = of(19, "abcdef00-1111.alerts.jsonl");
    assert_eq!(
        other.matches("superseded: rule changed in 0.1.3").count(),
        2
    );
    assert!(of(20, ".classic.jsonl").contains("\"error_class\":\"bad-json\""));
    for i in [21, 22, 23] {
        assert!(alerts(i).contains("\"A-12\""), "{i}: {}", alerts(i));
    }
    assert!(!alerts(24).contains("\"A-12\""), "{}", alerts(24));
    let edge = of(25, ".classic.jsonl");
    assert!(edge.contains("\"band_position\":\"") && !edge.contains("\"band_position\":null"));
    for i in [26, 27] {
        assert!(of(i, ".classic.jsonl").contains("\"idle_notice\":\"notice\""));
    }
    assert!(said(28, 0) != nothing && names(28).contains("a30-00000001"));
    assert!(!names(29).contains("/offsets/"), "{}", names(29));
    let odd = of(32, "abcdef00-1111.alerts.jsonl");
    let closed: Vec<&str> = odd.lines().filter(|l| l.contains("alert_closed")).collect();
    let id = |id: &str| {
        closed
            .iter()
            .any(|l| l.contains(&format!("\"alert_id\":{id},")))
    };
    assert!(id("\"a11-00000010\"") && !id("\"a11-00000017\""), "{odd}");
    assert!(id("17") && id("\"18\""), "{odd}");
}

#[test]
fn a_difference_is_found() {
    let w = world("wstopd");
    let one = |left: &str| Case::new("x").step(stop(&w, "", left));
    let (p, _) = both(&w, &one("{\"left\":-1}"));
    let (_, n) = both(&w, &one("{\"left\":300}"));
    assert!(common::twin::first_difference(&n, &p).is_some());
}

// ------------------------------------------------------------------ made sessions

/// A small generator, the same at every run.
struct Rand(u64);

impl Rand {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn of<'a>(&mut self, l: &[&'a str]) -> &'a str {
        l[self.below(l.len())]
    }
}

const NONCES: &str = "\"0123abcd\" \"11112222\" \"feed0001\" \"0123abcd\" null";
const NUMBERS: &str = "0 1 3 25 0.25 120000 450000 700000 \"7\" \"x\" null 1e3 -4 true";
/// A field of a row and the values it takes, as JSON texts with a blank between.
const FIELDS: &[(&str, &str)] = &[
    ("nonce", NONCES),
    ("nonce_found", NONCES),
    ("rec_nonce", NONCES),
    ("ci_nonce", NONCES),
    ("ht", "\"aaaa0001\" \"aaaa0002\" null"),
    ("handoff_ht", "\"aaaa0001\" \"aaaa0002\" null"),
    ("op", "\"c-0123abcd\" \"h-1\" \"p-2\" null 7"),
    ("after", "\"planned\" \"pause\" \"other\" null"),
    (
        "result",
        "\"submitted\" \"submitted\" \"halt:x\" \"wrote\" \"ok\" \"saved\" \"failed\" \"late\" null",
    ),
    (
        "error_class",
        "\"headless\" \"no-command\" \"input-ended\" \"rate\" null",
    ),
    ("skip", "\"native-ran\" \"user-first\" \"halt\" null"),
    ("trigger", "\"auto\" \"manual\" \"precompute\" null"),
    (
        "verdict",
        "\"ok\" \"unshaped\" \"truncated\" \"native\" \"stale\" null",
    ),
    ("scope_found", "\"main\" \"sub\" null"),
    ("main_headings", "0 3 null"),
    ("fabricated_check_tokens", "0 2 null"),
    ("summary_chars", "4000 12000 40000 null"),
    ("arm_new", "true false"),
    ("mod_alive_this_turn", "true false null"),
    (
        "secret_hits",
        "[] [\"github-token\"] [\"x\",\"github-token\"]",
    ),
    (
        "ledger",
        "{\"lost_U\":1} {\"lost_D\":2,\"lost_X\":0} {} null",
    ),
    ("continues_last_hour", "2 7 9 \"8\" null"),
    ("prefix_read", NUMBERS),
    ("read_share", NUMBERS),
    ("cache_read_share", NUMBERS),
    ("t0", NUMBERS),
    ("calls", "3 21 \"40\" null"),
    ("relation", "\"unselected\" \"other\" \"own\" null"),
    ("reason", "\"idle\" \"precompact\" \"user\" null"),
    ("why", "\"again\" \"x\" null"),
    ("id", "\"U-1\" \"U-2\" null"),
    ("carrier", "\"text\" \"tool\" \"web\" null"),
    ("mb", NUMBERS),
    ("bytes", "900 12000 null"),
    ("nonok_note", "true false null"),
    ("copy", "\"saved\" \"failed\" \"missing\" null"),
    ("id6", "\"aabbcc\" \"0123ab\" null"),
    ("actor", "\"main\" \"a1\" \"unknown\" null"),
    ("agent_id", "null null \"a1\""),
    ("idle", "true false \"unknown\" null"),
    ("channel", "\"mod-hook\" \"mod-self\" \"classic\" null"),
    ("resume_pref", "\"prompt.context\" null"),
    ("disabled", "null null null \"x\""),
    ("target", "300000 null"),
    ("soft_max", "600000 null"),
    ("window", "1000000 null"),
    ("cc_version", "\"2.1.1\" \"2.1.2\""),
    ("boundary_uuid", "\"u05\" \"u20\" null"),
    ("pre_tokens", NUMBERS),
    ("precomputed", "true false null"),
    ("precompact_ts", "\"2026-10-21T14:05:00.000+03:00\" null"),
    ("classes", "[\"push\",\"deploy\"] [] null"),
    ("approvals_checked", "[\"push\",\"force-push\"] null"),
    ("push_to", "[\"x\"] null"),
    ("item", "\"b1\" \"w1\" null"),
];

const KINDS: &[&str] = &[
    "compact_command",
    "compact_rejected",
    "compact_rejected",
    "compacted",
    "config_effective",
    "continue",
    "continue",
    "copy",
    "copy_failed",
    "copy_attributed",
    "handoff_publish",
    "heal",
    "keyset_change",
    "version_change",
    "postcompact",
    "postcompact",
    "precompact",
    "resume_inject",
    "resume_receipt",
    "stop_failure",
    "sweep_partial",
    "thrash",
    "trigger_unknown",
    "warn_quota",
    "watch_error",
    "handoff_skipped",
    "handoff_user_interjected",
    "handoff_turn_start",
    "handoff_turn_end",
    "approvals_carry",
    "compaction_cold",
    "idle_unshaped",
    "retired_value_stated",
    "ruling_id_only",
    "triggers_off",
    "session_start",
];

fn minute(r: &mut Rand) -> String {
    format!("{:02}", r.below(60))
}

/// Some fields of a row, each once.
fn fields(r: &mut Rand) -> String {
    let mut out = String::new();
    for (k, l) in FIELDS {
        if r.below(3) == 0 {
            let l: Vec<&str> = l.split(' ').collect();
            out += &format!(",\"{k}\":{}", r.of(&l));
        }
    }
    out
}

fn made_row(r: &mut Rand, kinds: &[&str]) -> String {
    let (min, ev) = (minute(r), r.of(kinds));
    match r.below(20) {
        0 => format!("{{\"ev\":\"{ev}\"{}}}\n", fields(r)),
        1 => format!("{{\"ts\":\"{min}\",\"ev\":\"{ev}\"{}}}\n", fields(r)),
        _ => row(&min, ev, &fields(r)),
    }
}

/// The transcript's rows from its first minute to its last.
fn made_talk(r: &mut Rand) -> String {
    let mut out = String::new();
    for i in 0..60 {
        let min = format!("{i:02}");
        let text = |t: &str| format!(",\"message\":{{\"content\":\"{t}\"}}");
        let tool = |name: &str, input: &str| {
            format!(
                ",\"cwd\":\"/w\",\"message\":{{\"id\":\"m{min}\",\"content\":[{{\"type\":\"tool_use\",\
                 \"id\":\"t{min}\",\"name\":\"{name}\",\"input\":{input}}}]}}"
            )
        };
        let plugin = ",\"origin\":{\"kind\":\"plugin\",\"name\":\"afk-compact\"}";
        out += &match r.below(14) {
            0 => {
                let more = format!(
                    ",\"subtype\":\"compact_boundary\",\"compactMetadata\":{{\"trigger\":\"{}\",\
                     \"preTokens\":{},\"postTokens\":40000,\"precomputed\":{}}}",
                    r.of(&["auto", "auto", "manual", "odd"]),
                    r.of(&["90000", "450000", "700000", "970000"]),
                    r.of(&["false", "false", "true"]),
                );
                told("system", &min, &more)
            }
            2 => told("user", &min, &text("go on")),
            3 | 4 => {
                let op = r.of(&["", " [h-1]", " [p-2]", " [c-0123abcd]"]);
                let t = format!("Note from the user's afk-compact plugin: go on{op}\\nx");
                told("user", &min, &(plugin.to_string() + &text(&t)))
            }
            5 => {
                let cmd = [
                    "git push ",
                    r.of(&["--force origin x", "origin x", "origin main"]),
                ];
                let cmd = format!("{{\"command\":\"{}\"}}", cmd.concat());
                told("assistant", &min, &tool("Bash", &cmd))
            }
            6 => told("assistant", &min, &tool("TaskStop", "{\"task_id\":\"w1\"}")),
            7 => {
                let cmd = "{\"command\":\"/p/scripts/afk-compact-store heal-check a\"}";
                told("assistant", &min, &tool("Bash", cmd))
            }
            8 => {
                let t = r.of(&[
                    "Prompt is too long",
                    "Autocompact is thrashing: x",
                    "Error during compaction: x",
                ]);
                let more = format!(
                    ",\"isApiErrorMessage\":true,\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{t}\"}}]}}"
                );
                told("assistant", &min, &more)
            }
            1 | 10 => told("user", &min, &text("again")),
            12 => {
                let more = ",\"attachment\":{\"type\":\"hook_additional_context\",\
                    \"hookEvent\":\"PostToolUse\",\"content\":\"Note from the user's afk-compact plugin: x\"}";
                told("attachment", &min, more)
            }
            9 => {
                told("user", &min, &text("x")).replace(SID, "ffffffff-1111-4222-8333-444455556666")
            }
            _ => told("assistant", &min, &tool("Read", "{}")),
        };
    }
    out
}

fn made(w: &World, seed: u64) -> Case {
    let mut r = Rand(0x9e37_79b9 ^ (seed << 20) ^ 0x5bd1);
    // every other session gets its points from the settings: no row of the mod says them
    let set = seed.is_multiple_of(2);
    let said = ["config_effective", "triggers_off"];
    let kinds = KINDS.iter().filter(|k| !(set && said.contains(k)));
    let kinds: Vec<&str> = kinds.copied().collect();
    let rows = |r: &mut Rand, n: usize| -> String { (0..n).map(|_| made_row(r, &kinds)).collect() };
    let (n, m) = (r.below(40), r.below(40));
    let summary = |min: &str, n: usize| {
        let more = format!(",\"summary_chars\":{n},\"scope_found\":\"main\",\"verdict\":\"ok\"");
        row(min, "postcompact", &more)
    };
    let grown = summary("10", 8000) + &summary("40", 8000 + 900 * seed as usize);
    let mut c = Case::new(&format!("made session {seed}"))
        .file(&at(".classic.jsonl"), rows(&mut r, n) + &grown)
        .file(&at(".jsonl"), rows(&mut r, m))
        .file(&format!("x/{SID}.jsonl"), made_talk(&mut r));
    let kinds = ["compaction", "compaction_boundary", "compaction"];
    let rollup: String = (0..r.below(6)).map(|_| made_row(&mut r, &kinds)).collect();
    c = c.file(&at("/compactions.jsonl"), rollup);
    for (i, nonce) in ["0123abcd", "11112222", "feed0001"].iter().enumerate() {
        if r.below(3) > 0 {
            let own = fields(&mut r).replace("\"nonce\":", "\"other\":");
            // no two at one time: Perl takes those in a hash's order, another one at every run
            let min = format!("{:02}", 20 * i + r.below(20));
            let d = format!(
                "{{\"ts\":\"2026-10-21T14:{min}:00.000+03:00\",\"ev\":\"dispatch\",\"nonce\":\"{nonce}\"{own}}}"
            );
            c = c.file(&at(&format!("/dispatch/{nonce}.json")), d);
        }
    }
    for ht in ["aaaa0001", "aaaa0002"] {
        if r.below(2) == 0 {
            let d = format!(
                "{{\"opened_at\":\"2026-10-21T14:{}:00+03:00\",\"reason\":{}}}",
                minute(&mut r),
                r.of(&["null", "\"idle\"", "\"halt\""]),
            );
            c = c.file(&at(&format!("/handoff-turn/{ht}.json")), d);
        }
    }
    if r.below(2) == 0 {
        let wait = "{\"state\":\"pending\",\"nonce\":\"0123abcd\"}";
        c = c.file(&at("/resume-pending.json"), wait);
    }
    let out = w.at("x/quiet.out");
    let task = |id: &str, kind: &str, more: &str| {
        format!("{{\"id\":\"{id}\",\"type\":\"{kind}\",\"status\":\"running\"{more}}}")
    };
    let tasks = [
        task("b1", "shell", &format!(",\"output_path\":\"{out}\"")),
        task("w1", "workflow", ",\"run_id\":\"wf_1\""),
        task("a1", "subagent", ""),
    ];
    c = c.file(
        &at("/bg/slot-1.json"),
        format!(
            "{{\"ts\":\"2026-10-21T14:{}:00.000+03:00\",\"tasks\":[{}]}}",
            minute(&mut r),
            tasks.join(",")
        ),
    );
    let when = |mut s: Step, t: &str| {
        s.env.push(("STORE_TEST_NOW", t.into()));
        s.env
            .push(("CLAUDE_CODE_TMPDIR", w.dir.join("home").into()));
        if set {
            s.env.push((
                "CLAUDE_PLUGIN_OPTION_NATIVE_WINDOW_TOKENS",
                "1000000".into(),
            ));
        }
        s
    };
    let one = || stop(w, "", &format!("{{{LONG}}}"));
    c.step(when(one(), "2026-10-21T14:58:00.000+03:00"))
        .step(when(one(), "2026-10-21T17:20:00.500+03:00"))
}

/// Sessions of made rows, two Stops each: every rule is raised by some.
#[test]
fn stops_of_made_sessions() {
    let w = world("wmade");
    let all: Vec<Case> = (1..=48).map(|n| made(&w, n)).collect();
    let p = all_same(&all, |c| both(&w, c));
    let alerts: String = p
        .iter()
        .map(|ran| text(&ran.last().unwrap().1, &format!("{SID}.alerts.jsonl")))
        .collect();
    let missing: Vec<String> = (1..=31)
        .map(|n| format!("A-{n:02}"))
        .filter(|rule| !alerts.contains(&format!("\"rule\":\"{rule}\"")))
        .collect();
    assert_eq!(missing, Vec::<String>::new());
}
