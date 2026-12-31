//! `heal-check` and `inventory` against the Perl helper (tests/common/pair.rs), over recorded jobs in every
//! state, recipes, relations, modes and counters. What must never start by itself is asserted by its own
//! answer, whatever Perl does.
#![cfg(unix)]

mod common;

use common::pair::{Case, SID, Seen, Stage, case, same_but};
use std::io::Write;
use std::process::{Command, Stdio};

const ROOT: &str = "acct/.local/state/afk-compact/handoffs";
const NEW: &str = "66666666-6666-4666-8666-666666666666";
const OTHER: &str = "77777777-7777-4777-8777-777777777777";
/// Before the test clock, after the launch.
const THEN: i64 = 1_792_577_000;

/// The number after `key`, or the run of small letters and digits, as `*`.
fn masked(s: &str, key: &str) -> String {
    let mut parts = s.split(key);
    let mut out = parts.next().unwrap_or("").to_string();
    for p in parts {
        let rest = p.trim_start_matches(|c: char| c.is_ascii_digit() || c.is_ascii_lowercase());
        out += &format!("{key}*{rest}");
    }
    out
}

/// A log row holds the helper's own process, a session without an id a new random one, and an id that is
/// a list Perl's address of it.
fn mask(s: &mut Seen) {
    for l in &mut s.left {
        *l = masked(&masked(l, "\\\"pid\\\":"), "anon-");
        *l = masked(l, "ARRAY(0x");
    }
    s.left.sort();
}

fn same(stage: &Stage, cases: &[Case]) {
    same_but(stage, cases, mask);
}

/// When a process of this machine started, as the records hold it.
fn start_of(pid: u32) -> String {
    let o = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .env("LC_ALL", "C")
        .env("TZ", "Europe/Berlin")
        .output()
        .unwrap();
    let t = String::from_utf8(o.stdout).unwrap();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sha(text: &str) -> String {
    let mut c = Command::new("shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    String::from_utf8(o.stdout).unwrap()[..64].to_string()
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The machine's process 1, which runs whatever a case does.
struct Host {
    start: String,
}

impl Host {
    fn new() -> Host {
        Host { start: start_of(1) }
    }

    fn record(&self, sid: &str, ts: &str) -> String {
        format!(
            "{{\"pid\":1,\"pid_lstart\":\"{}\",\"session_id\":\"{sid}\",\"cwd\":\"/x\",\"ts\":\"{ts}\"}}",
            self.start
        )
    }

    /// The origin session, ended by `why` (none: it runs on), and the new one, its successor, which
    /// runs in process 1; the plugin may start jobs again.
    fn world(&self, c: Case, why: Option<&str>) -> Case {
        let by = format!("{ROOT}/.sessions/by-pid");
        let c = c
            .file(
                format!("{by}/1-1792580000.live-5e55a001.json"),
                self.record(SID, "2026-10-20T10:00:00+03:00"),
            )
            .file(
                format!("{ROOT}/.sessions/{NEW}.lineage.json"),
                format!(
                    "{{\"previous_session_id\":\"{SID}\",\"lineage_reason\":\"handoff-resume\"}}"
                ),
            )
            .option("relaunch_auto", "\"on\"");
        match why {
            None => c.env("STORE_TEST_CLAUDE_PID", format!("1:{}", self.start)),
            Some(why) => c
                .file(format!("{by}/1-1792580000.live-66666666.json"), self.record(NEW, "2026-10-21T14:00:00+03:00"))
                .file(
                    format!("{by}/1-1792580000.ended-5e55a001.json"),
                    format!("{{\"session_id\":\"{SID}\",\"reason\":\"{why}\",\"ts\":\"2026-10-21T13:59:00+03:00\"}}"),
                )
                .env("STORE_TEST_CLAUDE_PID", format!("1:{}", self.start)),
        }
    }

    /// A job's row; `more` replaces or adds fields.
    fn job(&self, id: &str, cmd: &str, more: &str) -> String {
        format!(
            "{{\"v\":1,\"ts\":\"2026-10-21T13:00:01.000+03:00\",\"ev\":\"job\",\"sid\":\"{SID}\",\"task_id\":\"{id}\",\
             \"launched_at\":\"2026-10-21T13:00:00+03:00\",\"owner\":{{\"pid\":1,\"lstart\":\"{}\"}},\"cwd\":\"@D/cwd\",\
             \"command\":{},\"command_sha256\":\"{}\",\"command_withheld\":null,\"is_read_only\":true,\
             \"sandbox_disabled\":false,\"output_path\":\"@D/out/{id}\",\"epoch\":3{more}}}\n",
            self.start,
            quoted(cmd),
            sha(cmd)
        )
    }

    /// A job with its row, its Bash call, its place in the last task list and its output.
    fn lost(&self, c: Case, id: &str, cmd: &str, more: &str, out: &str) -> Case {
        c.file(
            format!("{ROOT}/.watch/{SID}/jobs.jsonl"),
            self.job(id, cmd, more),
        )
        .file(
            format!("acct/.claude/projects/-x/{SID}.jsonl"),
            transcript(id, cmd),
        )
        .file(
            format!("{ROOT}/.watch/{SID}/bg/slot-0.json"),
            slot(id, "running"),
        )
        .file(format!("out/{id}"), out)
        .time(format!("out/{id}"), THEN, THEN)
    }
}

fn transcript(id: &str, cmd: &str) -> String {
    let call = format!(
        "{{\"message\":{{\"content\":[{{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"Bash\",\"input\":{{\"command\":{}}}}}]}}}}\n",
        quoted(cmd)
    );
    let result = format!(
        "{{\"message\":{{\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"t1\"}}]}},\"toolUseResult\":{{\"backgroundTaskId\":\"{id}\"}}}}\n"
    );
    format!("not json \"tool_use\" \"Bash\"\n{call}{result}")
}

fn slot(id: &str, status: &str) -> String {
    format!(
        "{{\"seq\":4,\"ts\":\"2026-10-21T13:50:00+03:00\",\"tasks\":[{{\"id\":\"{id}\",\"kind\":\"shell\",\"status\":\"{status}\",\"output_path\":\"@D/out/{id}\"}}]}}"
    )
}

fn heal(want: &str) -> Case {
    heal_of(want, "b1")
}

fn heal_of(want: &str, item: &str) -> Case {
    case("", &["heal-check", "--origin", SID, "--item", item])
        .wants(&want[..2])
        .holds(want[1..].trim_start())
}

const LS: &str = "ls -la app";

#[test]
fn a_recorded_job() {
    let st = Stage::new("heal-job");
    let h = Host::new();
    let ended = |want: &str| h.world(heal(want), Some("prompt_input_exit"));
    let lost = |want: &str| h.lost(ended(want), "b1", LS, "", "some\n");
    let with = |want: &str, cmd: &str, more: &str| h.lost(ended(want), "b1", cmd, more, "some\n");
    let out = |want: &str, text: &str| h.lost(ended(want), "b1", LS, "", text);
    let write = ",\"is_read_only\":false";
    let slot_at = format!("{ROOT}/.watch/{SID}/bg/slot-0.json");
    let jobs = format!("{ROOT}/.watch/{SID}/jobs.jsonl");
    let talk = format!("acct/.claude/projects/-x/{SID}.jsonl");
    let ok = "0 ok job:b1\nrun: ls -la app\n";
    let count =
        |chain: u32, by: &str| format!("{{\"by_resume\":{{\"{by}\":1}},\"chain\":{chain}}}");
    let counter = format!("{ROOT}/.watch/heal/{SID}/b1.count");
    let own = format!("pid:1:{}", h.start);
    let mut c = vec![
        lost(ok),
        lost(ok).arg("--bump"),
        // the counters
        lost("3 REFUSED: counter\nask-command: ls -la app\n").file(&counter, count(2, "x")),
        lost("3 REFUSED: counter\n")
            .file(&counter, count(1, &own))
            .arg("--bump"),
        lost(ok).file(&counter, count(1, "x")).arg("--bump"),
        lost(ok).file(&counter, "broken").arg("--bump"),
        // the modes
        lost("3 REFUSED: mode-off\n").option("relaunch_auto", "\"off\""),
        lost("3 · would-relaunch\nREFUSED: shadow\n").option("relaunch_auto", "\"shadow\""),
        lost("3 REFUSED: mode-off\n").option("relaunch_auto", "7"),
        lost("0 note: relaunch_auto").env("CLAUDE_PLUGIN_OPTION_RELAUNCH_AUTO", "off"),
        // the output
        out("3 REFUSED: done-unreported\ncollect: /", "x\n__exit 0\n"),
        out("0 verdict: FAILED", "x\n[exited with code 2]"),
        out("3 REFUSED: killed\nask-command", "x\n[killed]"),
        out("3 REFUSED: killed\n", "__exit 0\n[killed]\n"),
        out("3 REFUSED: done-unreported\n", "[killed]\n__exit 0\r\n"),
        out("0 ok", &("__exit 1\n".to_string() + &"y".repeat(300))),
        lost("3 REFUSED: leftover\n").time("out/b1", THEN, 1_792_580_700),
        with(
            "3 REFUSED: lost-low\n",
            LS,
            ",\"output_path\":\"@D/out/none\"",
        ),
        // the task list
        lost("3 V3 in-flight fail (listed completed)").file(&slot_at, slot("b1", "completed")),
        lost("3 V3 in-flight fail (not in the last task list)")
            .file(&slot_at, slot("b2", "running")),
        lost("3 V3 in-flight unmeasured (no sidecar slot)").no_file(&slot_at),
        // the record and the transcript
        lost("3 V1 record fail (command sha differs")
            .file(&jobs, h.job("b1", LS, ",\"command_sha256\":\"00\"")),
        lost("3 V1 record fail (no matching Bash call in the origin")
            .file(&talk, transcript("b1", "ls")),
        lost("3 V1 record fail").file(&talk, transcript("b2", LS)),
        lost("3 V1 record unmeasured (origin transcript not found)").no_file(&talk),
        lost("3 V1 record unmeasured (no matching Bash call in the scanned tail")
            .env("STORE_TEST_TRANSCRIPT_MAX", "60"),
        lost("3 effects unknown\nREFUSED: lost-low\n").no_file(&jobs),
        lost("3 REFUSED: stopped\n").file(
            &jobs,
            h.job("b1", LS, "") + "{\"ev\":\"stop\",\"task_id\":\"b1\"}\n",
        ),
        lost("3 ask-command: none (the command held").file(
            &jobs,
            h.job("b1", LS, ",\"command\":null,\"command_withheld\":[\"pem\"]"),
        ),
        // the folder of the job
        with("0 run: cd '/' && ls -la app\n", LS, ",\"cwd\":\"/\""),
        with("3 V7 runnable fail (cwd missing)", LS, ",\"cwd\":\"/none\""),
        with("3 REFUSED: cwd-quote\n", LS, ",\"cwd\":\"@D/it's\"").dir("it's"),
        with(
            "3 V7 runnable fail (command not found)",
            "nosuchprogram x",
            "",
        ),
        with("0 ok", "A=1 B=2 'ls' x", ""),
        with("0 ok", "/bin/ls x", ""),
        with("3 command not found", "./ls x", ""),
        // a folder on PATH is no program
        with("3 command not found", "tool x", "")
            .dir("bin/tool")
            .env("PATH", "@D/bin:/usr/bin:/bin"),
        with("3 command not found", "caf\u{e9}=1; ls \u{2026}", ""),
        // the effects: whatever is not proven harmless asks
        with("3 effects unknown\nREFUSED: lost-low\n", "make test", write),
        with(
            "3 effects unknown\nREFUSED: lost-low\n",
            LS,
            ",\"sandbox_disabled\":true",
        ),
        with(
            "3 effects outward\nREFUSED: lost-low\n",
            "git push origin x",
            "",
        ),
        with("3 REFUSED: effects-prod-read\n", "cat production.log", ""),
        with("0 ok", "cat production.log", "").option("unattended_prod_reads", "\"allow\""),
        with(
            "3 effects prod-write\nREFUSED: lost-low\n",
            "cat production.log",
            write,
        )
        .option("unattended_prod_reads", "\"allow\""),
    ];
    let token = ["ghp", "_", "0123456789abcdefghijABCDEFGHIJ456789"].concat();
    c.push(with(
        "3 effects outward\nREFUSED: lost-low\n",
        &format!("ls {token}"),
        "",
    ));
    same(&st, &c);
}

#[test]
fn owners_and_relations() {
    let st = Stage::new("heal-owner");
    let h = Host::new();
    let by = format!("{ROOT}/.sessions/by-pid");
    let ended = format!("{by}/1-1792580000.ended-5e55a001.json");
    let at =
        |want: &str, why: Option<&str>| h.lost(h.world(heal(want), why), "b1", LS, "", "some\n");
    let exit = Some("prompt_input_exit");
    let old = ",\"owner\":{\"pid\":1,\"lstart\":\"Sat Jan 6 00:00:00 2001\"}";
    let gone = ",\"owner\":{\"pid\":999999,\"lstart\":\"Sat Jan 6 00:00:00 2001\"}";
    let none = ",\"owner\":null";
    let more = |want: &str, more: &str| h.lost(h.world(heal(want), exit), "b1", LS, more, "some\n");
    let c = [
        // /clear: the process lives on and so may the job
        at(
            "3 owner process still live after /clear 2026-10-21",
            Some("clear"),
        )
        .holds("REFUSED: running\n"),
        at("3 verdict: RUNNING-ELSEWHERE", Some("clear"))
            .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026"),
        at("0 owner ended (time unknown)", Some("gone")),
        // no ended record: the same session, or a later one of the process
        at("3 REFUSED: running\n", None),
        at("3 REFUSED: ended-unexplained\n", None).file(
            format!("{ROOT}/.watch/{SID}/bg/slot-0.json"),
            slot("b9", "x"),
        ),
        at("3 REFUSED: running\n", exit).no_file(&ended),
        at("3 owner session live in another process", exit)
            .no_file(&ended)
            .no_file(&format!("{by}/1-1792580000.live-66666666.json"))
            .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026"),
        more("0 owner ended (time unknown)", old),
        more("0 owner ended (time unknown)", gone),
        more("0 owner ended 2026-10-21", none),
        more(
            "3 owner pid alive; its start time could not be checked",
            ",\"owner\":{\"pid\":1}",
        ),
        more("3 no owner record", none).no_file(&format!("{by}/1-1792580000.live-5e55a001.json")),
        // another session's job is never started
        at("3 REFUSED: relation\nask-command", exit)
            .no_file(&format!("{ROOT}/.sessions/{NEW}.lineage.json")),
        at("3 REFUSED: relation\n", exit)
            .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026"),
        at("3 REFUSED: relation\n", exit).with("--origin", OTHER),
    ];
    same(&st, &c);
    let plain = |want: &str, words: &[&str]| case(want, &["heal-check"]).args(words);
    let usage = [
        plain("64 heal-check: usage: --origin <session id>\n", &[]),
        plain(
            "64 heal-check: usage: --origin <session id>\n",
            &["--origin", "a b"],
        ),
        plain(
            "64 heal-check: usage: --item <runtime id>\n",
            &["--origin", SID],
        ),
        plain(
            "64 heal-check: usage: --item <runtime id>\n",
            &["--origin", SID, "--item", "a/b"],
        ),
        plain(
            "64 heal-check: usage: unexpected argument x\n",
            &["--origin", SID, "--item", "b", "x"],
        ),
        plain("64 ", &["--relation", "successor"]),
        plain(
            "3 signal: V1 record unmeasured (no job record)\n",
            &["--origin", SID, "--item", "b1"],
        ),
    ];
    same(&st, &usage);
}

/// A handoff of the origin with a recipe; `row`: whether MANIFEST names it.
fn handoff(c: Case, recipe: &str, row: bool) -> Case {
    let b = format!("{ROOT}/cwd/topic");
    let e = format!("{b}/evidence/2026-10-21_h");
    let path = format!("@D/{e}/restart/B-1.md");
    let script = format!("@D/{e}/restart/run.sh");
    let mut l = String::from(
        "copy_path\torigin\tbytes\tsha256\tmtime\tcopied_at\tmode\tscan\tregen_cmd\tmeaning\n",
    );
    if row {
        l += &format!("{path}\to\t1\t{}\tm\tc\t600\tfull\t-\t-\n", sha(recipe));
        l += &format!(
            "{script}\to\t1\t{}\tm\tc\t600\tfull\t-\t-\n",
            sha("echo hi\n")
        );
    }
    c.file(
        format!("{b}/2026-10-21_h.md"),
        format!(
            "---\nkind: handoff\nsession_id: {SID}\ndate: 2026-10-21T13:55:00+03:00\nclaude_pid: 1\n---\n## Now\n/not/looked/at\n\n\
             ## In flight\n| B-1 \u{b7} b1 | shell x | a | b | c | d | auto |\n| B-2 | agent | | | | | never |\n| B-3 \u{b7}  | | |\n\
             see /etc/hosts, `/none/caf\u{e9}`; /clear and /etc/hosts.\nLeftover: 1 \u{b7} 9\nLeftover: 999999 \u{b7} 70000\nLeftover: 0 \u{b7}\n\
             ### In flight still\n/bin\n## Next\n/usr\n"
        ),
    )
    .file(format!("{e}/restart/B-1.md"), recipe)
    .file(format!("{e}/restart/run.sh"), "echo hi\n")
    .file(format!("{e}/restart/B-2.md"), "item: B-2\nno id\n")
    .file(format!("{e}/restart/note.md"), "nothing\n")
    .file(format!("{e}/MANIFEST.tsv"), l)
}

fn recipe(class: &str, cmd: &str, more: &str) -> String {
    format!("item: B-1 \u{b7} runtime id b1 \u{b7} class {class}\ncommand: {cmd}\n{more}")
}

#[test]
fn recipes() {
    let st = Stage::new("heal-recipe");
    let h = Host::new();
    let write = ",\"is_read_only\":false";
    let of = |want: &str, item: &str, r: &str, more: &str, row: bool| {
        let c = h.world(heal_of(want, item), Some("prompt_input_exit"));
        handoff(h.lost(c, "b1", LS, more, "some\n"), r, row)
    };
    let auto = |more: &str| recipe("auto", LS, more);
    let script = "script: restart/run.sh\n";
    let deep = "script: evidence/2026-10-21_h/restart/run.sh\n";
    let done = "expected outputs: /none/a, /none/b;\n";
    let made = "expected outputs: @D/out/b1 rel\n";
    let allow = |c: Case| c.option("relaunch_allow", "\"^ls -la\"");
    let c = [
        of("0 ok /", "b1", &auto(""), "", true),
        of("0 ok /", "B-1", &auto(done), "", true),
        of("0 ok /", "B-1", &auto(deep), "", true).arg("--bump"),
        of("3 REFUSED: sha\n", "b1", &auto(script), "", true),
        of("3 REFUSED: sha\n", "b1", &auto(""), "", false),
        of("0 ok /", "b1", &auto("script: none\n"), "", true),
        of("3 REFUSED: class\n", "b1", &recipe("ask", LS, ""), "", true),
        of(
            "3 REFUSED: class\n",
            "b1",
            &recipe("other", LS, ""),
            "",
            true,
        ),
        of(
            "3 REFUSED: recipe-mismatch\n",
            "b1",
            &recipe("auto", "ls -la other", ""),
            "",
            true,
        ),
        of(
            "3 V6 no-effect fail (1 expected output(s)",
            "b1",
            &auto(made),
            "",
            true,
        ),
        // a local job: allowlisted, with its outputs named
        allow(of("0 effects local", "b1", &auto(done), write, true)),
        allow(of(
            "3 effects unknown\nREFUSED: lost-low\n",
            "b1",
            &auto(""),
            write,
            true,
        )),
        of(
            "3 confidence high · effects unknown\nREFUSED: effects-unknown\n",
            "b1",
            &auto(done),
            write,
            true,
        ),
        // without a record the recipe's command is judged by the risk classifier
        of("3 ask-source: handoff", "b1", &auto("cwd: /\n"), "", true)
            .no_file(&format!("{ROOT}/.watch/{SID}/jobs.jsonl")),
        of(
            "3 effects unknown\nREFUSED: lost-low\n",
            "b1",
            "item: B-1 runtime id b1\n",
            "",
            true,
        )
        .no_file(&format!("{ROOT}/.watch/{SID}/jobs.jsonl")),
    ];
    same(&st, &c);
    // each class of the classifier, for a recipe without a record
    let end = "; echo \"__exit $?\"";
    let twice = format!("ls -la x{end}{end}");
    let suffixed = format!("ls -la x{end}");
    let c: Vec<Case> = [
        ("git push origin main", "outward"),
        ("git push origin feat/x", "outward"),
        ("make deploy", "outward"),
        ("kubectl get pods -n prod", "prod-read"),
        ("kubectl delete pod x -n prod", "prod-write"),
        ("./run --env prod", "prod-write"),
        ("git status", "unknown"),
        ("make test", "unknown"),
        ("./x.sh", "unknown"),
        ("ls -la x", "local"),
        ("ls -la x; rm y", "unknown"),
        (&suffixed, "local"),
        (&twice, "local"),
        ("ls -la x > /tmp/y", "local"),
    ]
    .iter()
    .map(|(cmd, class)| {
        let c = of("3 ", "b1", &recipe("auto", cmd, done), "", true);
        let c = c.no_file(&format!("{ROOT}/.watch/{SID}/jobs.jsonl"));
        allow(c.holds(&format!("effects {class}")))
    })
    .collect();
    same(&st, &c);
    // read-only for a foreign command too: in a work tree
    let c = of(
        "3 ",
        "b1",
        &recipe("auto", "git log -3", "cwd: @D/tree\n"),
        "",
        true,
    );
    let c = c
        .no_file(&format!("{ROOT}/.watch/{SID}/jobs.jsonl"))
        .file("tree/.git/HEAD", "ref: refs/heads/x\n")
        .file("tree/.git/objects/x", "")
        .file("tree/.git/refs/x", "")
        .holds("effects none");
    same(&st, &[c]);
    // a chained command is no single one, however the allowlist reads
    let chained = [
        "ls -la && rm x",
        "ls -la; rm x",
        "ls -la | sh",
        "ls -la &",
        "ls -la $(rm x)",
        "ls -la `rm x`",
        "ls -la <(rm x)",
        "ls -la \"$(rm x)\"",
        "ls -la 'open",
        "ls -la ${ rm x; }",
        "ls -la $'\\'' ; x",
    ];
    let single = [
        "ls -la 'a;b'",
        "ls -la \"a&&b\" >&2",
        "ls -la $'a\\';' x",
        "ls -la ${a}",
        "ls -la a\\;b",
    ];
    let job = |want: &str, cmd: &str| {
        let c = h.world(heal(want), Some("prompt_input_exit"));
        let c = h.lost(c, "b1", cmd, write, "some\n");
        allow(handoff(c, &recipe("auto", cmd, done), true))
    };
    let mut c: Vec<Case> = chained
        .iter()
        .map(|x| job("3 effects unknown\n", x))
        .collect();
    c.extend(single.iter().map(|x| job("0 effects local\n", x)));
    c.push(job("0 effects local\n", "ls -la x; echo \"__exit $?\""));
    same(&st, &c);
}

/// With no production class in the spec the built-in one judges, and no production read runs by itself.
#[test]
fn a_spec_without_production_classes() {
    let st = Stage::new("heal-noprod");
    common::no_prod_classes(&st.plugin);
    let h = Host::new();
    let jobs = format!("{ROOT}/.watch/{SID}/jobs.jsonl");
    let done = "expected outputs: /none/a, /none/b;\n";
    let job = |want: &str, cmd: &str, more: &str| {
        let c = h.world(heal(want), Some("prompt_input_exit"));
        let c = h.lost(c, "b1", cmd, more, "some\n");
        handoff(c, &recipe("auto", cmd, done), true)
            .option("relaunch_allow", "\"^[.]/sync\"")
            .option("unattended_prod_reads", "\"allow\"")
            .file("cwd/sync.sh", "#!/bin/sh\n")
            .mode("cwd/sync.sh", 0o755)
    };
    let write = ",\"is_read_only\":false";
    let c = [
        job("0 effects local\n", "./sync.sh test", write),
        job(
            "3 effects prod-write\nREFUSED: effects-prod-write\n",
            "./sync.sh prod",
            write,
        ),
        job("0 effects none\n", "cat x.log", ""),
        job(
            "3 effects prod-read\nREFUSED: effects-prod-read\n",
            "cat prod.log",
            "",
        ),
        // the recipe alone
        job("3 effects prod-read\n", "kubectl get pods -n prod", "").no_file(&jobs),
        case("0 ", &["locate", "--sid", SID])
            .option("unattended_prod_reads", "\"allow\"")
            .holds("production: forbid \u{b7} patterns: prod-token + 0 yours"),
        // the user's own class is a class
        case("0 ", &["locate", "--sid", SID])
            .option("unattended_prod_reads", "\"allow\"")
            .option("prod_patterns", "\"^live\"")
            .holds("production: allow \u{b7} patterns: 1 yours"),
    ];
    same(&st, &c);
}

/// A production class whose id is a list or an object is one all the same.
#[test]
fn a_production_class_with_an_odd_id() {
    let h = Host::new();
    for (tag, id) in [("heal-id-list", "[\"a\"]"), ("heal-id-object", "{}")] {
        let st = Stage::new(tag);
        let l = format!("[{{\"id\":{id},\"re\":\"prod\"}},{{\"id\":\"other\",\"re\":\"zzz\"}}]");
        common::prod_classes(&st.plugin, &l);
        let job = |want: &str, cmd: &str| {
            h.lost(
                h.world(heal(want), Some("prompt_input_exit")),
                "b1",
                cmd,
                "",
                "some\n",
            )
        };
        let c = [
            job("3 REFUSED: effects-prod-read\n", "cat prod.log"),
            job("0 effects none\n", "cat x.log"),
        ];
        same_but(&st, &c, |s| {
            mask(s);
            s.left.iter_mut().for_each(|l| *l = masked(l, "HASH(0x"));
        });
    }
}

#[test]
fn inventories() {
    let st = Stage::new("inventory");
    let h = Host::new();
    let doc = format!("@D/{ROOT}/cwd/topic/2026-10-21_h.md");
    let at = |want: &str, more: &str| {
        let c = h.world(case(want, &["inventory", &doc]), Some("prompt_input_exit"));
        handoff(
            h.lost(c, "b1", LS, more, "some\n"),
            &recipe("auto", LS, "script: restart/run.sh\n"),
            true,
        )
    };
    let jobs = format!("{ROOT}/.watch/{SID}/jobs.jsonl");
    let file = format!("{ROOT}/cwd/topic/2026-10-21_h.md");
    let text = |fm: &str| format!("---\n{fm}---\n## In flight\n/etc/hosts\n");
    let c = [
        at("0 sidecar: ", "")
            .holds("verdict LOST high")
            .holds("row: B-1 · b1 · shell · class auto")
            .holds("script sha missing"),
        at(
            "0 sidecar: ",
            ",\"is_read_only\":false,\"output_path\":null",
        )
        .holds("output none"),
        at("0 sidecar: ", "")
            .file(
                &jobs,
                h.job("b1", "ls", "") + &h.job("b2", LS, "") + &h.job("b1", LS, ""),
            )
            .holds("job: b2"),
        at("0 sidecar: ", "")
            .file(
                format!("{ROOT}/.watch/heal/{SID}/b1.count"),
                "{\"chain\":2}",
            )
            .holds("counter: b1 chain=2"),
        at("0 sidecar: none\n", "").no_file(&format!("{ROOT}/.watch/{SID}/bg/slot-0.json")),
        at("0 sidecar: none\n", "")
            .file(
                &file,
                text("kind: handoff\nsession_id: a b\nclaude_pid: 999999\n"),
            )
            .holds("(not running)"),
        at("0 sidecar: none\n", "").file(&file, "no frontmatter\n"),
        at("0 not local: an imported", "").file(&file, text("kind: handoff\nimported_from: x\n")),
        at("0 ", "").file(&file, text("kind: export\nexport_of: x\n")),
        case(
            "0 not local: a repository export or a file outside",
            &["inventory", "f.md"],
        )
        .file("cwd/f.md", text("")),
        case("3 REFUSED: not-found\n", &["inventory", "none.md"]),
        case("3 REFUSED: not-found\n", &["inventory", "."]),
        case("64 inventory: usage: inventory <handoff>\n", &["inventory"]),
        case(
            "64 inventory: usage: inventory <handoff>\n",
            &["inventory", "a", "b"],
        ),
        case("64 ", &["inventory", "--x"]),
    ];
    same(&st, &c);
}
