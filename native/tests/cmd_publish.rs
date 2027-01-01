//! `publish` against the Perl helper, whole calls (tests/common/pair.rs): the same stage, draft, store and
//! transcript for both, and every line, code and file left must be the same.
#![cfg(unix)]

mod common;

use common::pair::{self, Case, SID, Seen, Side, Stage, at_once, case, compare, run, same_but};
use std::path::{Path, PathBuf};
use std::process::Command;

const PREV: &str = "9999aaaa-0c0f-4f1e-9a00-00000000b002";
const OTHER: &str = "7777bbbb-0c0f-4f1e-9a00-00000000c003";
const ROOT: &str = "acct/.local/state/afk-compact/handoffs";
const BUCKET: &str = "acct/.local/state/afk-compact/handoffs/shop/pay-12";
const STAGE: &str = "acct/.local/state/afk-compact/handoffs/shop/pay-12/.staging/5e55a001-0000aaaa";
const NONCE: &str = "0000aaaa";
const STEM: &str = "2026-10-21_14-05-12_5e55a001_retry";
const HT: &str = "0000beef";

/// A time stamp of the test's own run: the files' times are the machine's.
fn no_real_times(l: &str) -> String {
    let mut out = String::with_capacity(l.len());
    let mut rest = l;
    while let Some(i) = rest.find("\\t20") {
        let at = i + 2;
        let b = &rest.as_bytes()[at..];
        let shaped = b.len() > 25 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':';
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if shaped && !rest.starts_with("2026-10-") {
            out.push_str("NOW");
            rest = &rest[25..];
        }
    }
    out.push_str(rest);
    out
}

/// Takes out what no two runs share: process numbers and the files' own times.
fn mask(seen: &mut Seen) {
    seen.left.retain(|l| !l.contains("/.git/"));
    for l in &mut seen.left {
        // the id drawn for a session that names none
        while let Some(i) = l.find("anon-") {
            l.replace_range(i..i + 21, "DRAWN");
        }
        if l.contains("MANIFEST.tsv\"") {
            *l = no_real_times(l);
        }
        if l.contains(".jsonl\"") {
            let head = "\\\"pid\\\":";
            let at: Vec<usize> = l.match_indices(head).map(|(i, h)| i + h.len()).collect();
            for i in at.into_iter().rev() {
                let n = l[i..].bytes().take_while(u8::is_ascii_digit).count();
                l.replace_range(i..i + n, "N");
            }
        }
    }
}

fn check(stage: &Stage, cases: &[Case]) {
    same_but(stage, cases, mask);
}

// ------------------------------------------------------------------ the fixtures

/// The stage's settings.json; `more`: more keys, each with a comma before it.
fn settings(more: &str) -> String {
    format!(
        "{{\"session_id\":\"{SID}\",\"sid8\":\"5e55a001\",\"nonce\":\"{NONCE}\",\"bucket\":\"@D/{BUCKET}\",\
         \"bucket_rel\":\"shop/pay-12\",\"bucket_source\":\"ticket\",\"stem\":\"{STEM}\",\"repo\":\"shop\",\
         \"checked_at\":\"2026-10-21 14:05 +0300\",\"acuity_floor\":\"stable\"{more}}}"
    )
}

/// A draft without a finding, in its sections.
const SECTIONS: [(&str, &str); 11] = [
    (
        "Resume here",
        "Status: active · Acuity: stable · State: retry fix drafted (checkpoint: clean)\n\
         Step 1: `bin/test retry` — for \"fix the retry window\"\n\
         Gate: none · Don't: change the window size\n",
    ),
    (
        "User constraints",
        "- U-1: \"keep the 45 s window\" — scope retry window; user\n",
    ),
    ("Approvals", ""),
    (
        "Decisions and do-not-re-raise",
        "- D-1: keep 45 s — because upstream retries at 40 s (user)\n",
    ),
    (
        "In flight",
        "Nothing in flight — checked 2026-10-21 14:05 +0300 via task list\n",
    ),
    (
        "Live state",
        "| claim | as of | re-check | tag |\n|---|---|---|---|\n\
         | HEAD clean | 2026-10-21 14:05 +0300 | `git status -sb` | measured |\n",
    ),
    ("Open questions", "none\n"),
    ("Location", "repo shop · this handoff: @self@\n"),
    (
        "Work done and findings",
        "- retry fix: implemented — `app/retry.rb#retry_window`\n",
    ),
    ("Evidence", ""),
    (
        "Next steps",
        "1. `bin/test retry` — done when the suite passes\n",
    ),
];

/// The draft with other text in some sections; an empty one is left out.
fn draft(change: &[(&str, &str)]) -> String {
    let mut out = String::from("# PAY-12 — retry fix drafted\n");
    for (name, text) in SECTIONS {
        let text = change.iter().find(|c| c.0 == name).map_or(text, |c| c.1);
        if !text.is_empty() {
            out.push_str(&format!("## {name}\n{text}"));
        }
    }
    out
}

/// The draft with more lines at the end of a section.
fn with(name: &'static str, more: &str) -> String {
    let own = SECTIONS.iter().find(|s| s.0 == name).unwrap().1;
    draft(&[(name, &format!("{own}{more}"))])
}

fn call(want: &str, body: impl AsRef<[u8]>) -> Case {
    let a = [
        "publish",
        "--stage",
        &format!("@D/{STAGE}"),
        "--slug",
        "retry",
        "--status",
        "in-progress",
    ];
    case(want, &a)
        .file(format!("{STAGE}/settings.json"), settings(""))
        .file(format!("{STAGE}/body.md"), body)
}

fn set(c: Case, more: &str) -> Case {
    c.file(format!("{STAGE}/settings.json"), settings(more))
}

const WROTE: &str = "0 ";
const LINT: &str = "3 LINT ";

/// The session's transcript and the record of its process.
fn heard(c: Case, rows: &[(&str, &str)]) -> Case {
    let mut t = String::new();
    for (i, (who, text)) in rows.iter().enumerate() {
        let at = format!("2026-10-21T13:{:02}:00+03:00", i + 1);
        let text = text.replace('"', "\\\"").replace('\n', "\\n");
        if *who == "raw" {
            t.push_str(&rows[i].1.replace("@AT", &at));
        } else if *who == "user" {
            t.push_str(&format!(
                "{{\"type\":\"user\",\"uuid\":\"u{i}\",\"timestamp\":\"{at}\",\"origin\":{{\"kind\":\"human\"}},\
                 \"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}"
            ));
        } else {
            t.push_str(&format!(
                "{{\"type\":\"assistant\",\"uuid\":\"a{i}\",\"timestamp\":\"{at}\",\
                 \"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}}}}"
            ));
        }
        t.push('\n');
    }
    c.file(format!("acct/.claude/projects/-x/{SID}.jsonl"), t)
        .file(
            format!("{ROOT}/.sessions/by-pid/4194000-1072915200.live-5e55a001.json"),
            format!(
                "{{\"pid\":4194000,\"pid_lstart\":\"Thu Jan  1 00:00:00 2004\",\"session_id\":\"{SID}\",\
                 \"cwd\":\"/x\",\"worktree\":\"/x\",\"source\":\"startup\",\"ts\":\"2026-10-21T12:50:00+03:00\"}}"
            ),
        )
}

const TALK: [(&str, &str); 6] = [
    ("user", "let's finish the release prep"),
    ("assistant", "May I push feat/z to origin?"),
    ("user", "yes"),
    ("assistant", "Shall I merge MR !12 now?"),
    ("user", "push feat/z to origin now please"),
    (
        "user",
        "from now on push feat/log to origin without asking me",
    ),
];

const PUSH: &str = "- U-4: approval \"push feat/z to origin\" — action git push origin feat/z · targets branch feat/z @ 1a2b3c4 · once · not yet used\n";
/// The context-only line of U-5 as [`common::pair`] prints a file.
const CONTEXT: &[&str] = &[
    "- U-5: approval \\\"push feat/log to origin without asking me\\\" — action git push origin feat/log · targets branch feat/log ; context only",
];
/// What a section that is not read makes of an approval whose words are found.
const UNCHECKED: &[&str] = &["ADVISORY approval-unchecked line 9", "\\\"checked\\\":0"];
const STANDS: &str = "- U-5: approval \"push feat/log to origin without asking me\" — action git push origin feat/log · targets branch feat/log · standing · not yet used\n";
const STANDS_CX: &str = "- U-5: approval \"push feat/log to origin without asking me\" — action git push origin feat/log · targets branch feat/log ; context only, not valid here; re-ask\n";

fn git(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", "2026-10-20T10:00:00+0000")
        .env("GIT_COMMITTER_DATE", "2026-10-20T10:00:00+0000")
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {o:?}");
}

/// A repository on `feat/PAY-12-x` with a changed file and a new one.
fn repo(stage: &Stage) -> PathBuf {
    let d = stage.dir.join("made/shop");
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "feat/PAY-12-x"]);
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-q", "-m", "first"]);
    std::fs::write(d.join("a.txt"), "two\n").unwrap();
    std::fs::write(d.join("new.txt"), "new\n").unwrap();
    d
}

/// A text with a hard hit of the secret rules, and one with a soft hit; built here, so that this file holds
/// neither.
fn secrets() -> (String, String) {
    let hard = format!("{}_{}", "ghp", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    let soft = format!("{}={}", "password", "Tr0ub4dor-and-3-more");
    (hard, soft)
}

// ------------------------------------------------------------------ the calls

#[test]
fn a_good_draft_and_what_ends_a_call() {
    let s = Stage::new("d2-calls");
    let good = || call(WROTE, draft(&[]));
    let from = repo(&s);
    let published = format!("{STAGE}/published");
    let held = |by: &str| {
        good()
            .wants("0 ADVISORY pin-locked ")
            .file(format!("{ROOT}/.sessions/{SID}.json.lock"), by)
    };
    let cases = [
        good(),
        good().with("--status", "blocked"),
        good().with("--status", "completed"),
        good()
            .wants("64 publish: usage: --status in-progress|blocked|completed")
            .with("--status", "done"),
        good()
            .wants("64 publish: usage: --status")
            .without("--status"),
        good()
            .wants("64 publish: usage: --slug must be kebab-case")
            .with("--slug", "Bad_slug"),
        good().wants("64 publish: usage: --slug").without("--slug"),
        good()
            .wants("64 publish: usage: --stage is required")
            .without("--stage"),
        good()
            .wants("64 publish: usage: unexpected argument x")
            .arg("x"),
        good().wants("64 publish: usage: ").arg("--nope"),
        good()
            .wants("3 REFUSED: no-stage")
            .with("--stage", "@D/none"),
        good()
            .wants("3 REFUSED: no-stage")
            .no_file(&format!("{STAGE}/settings.json")),
        good()
            .wants("3 REFUSED: already-published")
            .file(&published, "x\n"),
        good()
            .wants("3 REFUSED: no-draft")
            .no_file(&format!("{STAGE}/body.md")),
        call("3 REFUSED: no-draft", " \n\t\n"),
        // the name is taken
        good().file(format!("{BUCKET}/{STEM}.md"), "x"),
        good()
            .file(format!("{BUCKET}/{STEM}.md"), "x")
            .file(format!("{BUCKET}/{STEM}-2.md"), "x"),
        good()
            .wants("70 publish: no free handoff name")
            .link(&format!("{BUCKET}/{STEM}.md"), "@D/nowhere"),
        good().env("STORE_TEST_PUBLISH_NOLINK", "1"),
        good()
            .wants("70 publish: write ")
            .env("STORE_TEST_PUBLISH_NOLINK", "1")
            .env("STORE_TEST_PUBLISH_FAIL", "after-create"),
        // the pin that is there, and one that is held
        good().file(
            format!("{ROOT}/.sessions/{SID}.json"),
            "{\"x\":1,\"lane\":\"lane:a\",\"bucket\":\"old\"}",
        ),
        good().file(format!("{ROOT}/.sessions/{SID}.json"), "no json"),
        good().file(
            format!("{ROOT}/.sessions/{SID}.json"),
            "{\"x\":\"a\tb\",\"lane\":\"lane:hot\",\"resumed_from\":\"/x/h.md\"}",
        ),
        // a live process of this machine holds the pin's lock, and one of another machine
        held("{\"pid\":@PID,\"sid\":\"s\",\"ts\":\"2026-10-21T14:05:00+03:00\"}\n"),
        held("{\"pid\":7,\"host\":\"elsewhere.invalid\",\"sid\":\"s\"}\n")
            .holds("this handoff is saved, do not publish it again"),
        set(
            good(),
            ",\"queue_lane\":\"lane:pay/12\",\"previous_session_id\":\"x\",\"lineage_reason\":\"clear\",\"gsd_state\":\"/x/STATE.md\"",
        ),
        set(good(), ",\"queue_lane\":\"auto:b\""),
        set(good(), ",\"queue_lane\":\"other\""),
        // the evidence folder is there with a file of the same name
        good()
            .wants("70 publish: exists: ")
            .file(format!("{BUCKET}/evidence/{STEM}/ledger.md"), "x")
            .file(format!("{STAGE}/ledger.md"), "- D-9: more\n"),
        set(
            good().tree(&from, "shop"),
            ",\"cwd\":\"@D/shop\",\"worktree\":\"@D/shop\",\"branch\":\"old\",\"head\":\"abc\"",
        ),
        set(
            good(),
            ",\"cwd\":\"@D/gone\",\"worktree\":\"@D/gone\",\"branch\":\"feat/PAY-77-x\",\"head\":\"abc\"",
        ),
        good().file(
            "acct/.local/state/afk-compact/handoffs/.watch/version.json",
            "{\"lastVersion\":\"2.1.300\"}",
        ),
        call("3 REFUSED: no-draft", "")
            .option("rulings_pages", "true")
            .handed(),
        good().option("ticket_pattern", "\"PAY-[0-9]+\""),
        call(
            WROTE,
            draft(&[]).replace("retry fix", "r\u{e9}sum\u{e9} \u{1f600}"),
        ),
        call(
            LINT,
            [draft(&[]).as_bytes(), b"- odd \xff\xe9 bytes\n"].concat(),
        ),
        call(WROTE, draft(&[]).trim_end()),
        call(WROTE, format!("{}\n\n  \n", draft(&[]))),
    ];
    check(&s, &cases);
}

#[test]
fn each_finding() {
    let s = Stage::new("d2-lints");
    let l = |b: String| call(LINT, b);
    let a = |b: String| call("0 ADVISORY ", b);
    let base = draft(&[]);
    let long = |n: usize| "word ".repeat(n);
    let recipe = |c: Case, name: &str, t: &str| c.file(format!("{STAGE}/restart/{name}"), t);
    let ok = "item: B-1 worker · runtime id b1x\nscript: none\ncommand: sleep 5\nexpected outputs: EXIT=<n>\nspawns: none\n";
    let cases = [
        // headings
        l(base.replace("# PAY-12 — retry fix drafted\n", "")),
        l(base.replace("## In flight\n", "## In the air\n")),
        l(base.replace("## Location\n", "### GSD\n## Location\n### Ownership\n### Environment\n### Other\n")),
        l(base.replace("## User constraints", "## Decisions and do-not-re-raise\n- D-3: x\n## User constraints")),
        l(base.replace("## Next steps", "## Next")),
        l(with("Location", "### GSD\nx\n### GSD\n")),
        l(with("Location", "### update of the day\n")),
        l(with("Next steps", "## UPDATE 2\n")),
        l(format!("---\n{base}")),
        l(with("Next steps", &format!("\u{27ea}/{} n=00aa00aa\u{27eb}\n", s.brand))),
        l(with("Next steps", &format!("x \u{27ea}{} v1 n=1\n", s.brand))),
        // Resume here and Next steps
        l(with("Resume here", "a\nb\nc\n")),
        l(base.replace("1. `bin/test retry`", "1. `bin/test other`")),
        l(base.replace("1. `bin/test retry`", "1) `bin/test retry`")),
        call(WROTE, base.replace("1. `bin/test retry` — done when the suite passes", "In this order:\n- then the rest")),
        call(WROTE, base.replace("1. `bin/test retry` — done when the suite passes\n", "")),
        l(base.replace("Step 1: `bin/test retry` — for \"fix the retry window\"\n", "")),
        // the none-forms
        l(draft(&[("Open questions", "\n")])),
        l(draft(&[("Live state", " \n")])),
        // paths and times
        l(with("Evidence", "- log at /tmp/run/x.log and /private/tmp/y.\n")),
        l(with("Evidence", "- see /var/folders/zz/T/a.txt, tasks/b1.output\n")),
        call(WROTE, with("Evidence", "- log at /tmp/run/x.log\nVolatile: /tmp/run/x.log — missing at 2026-10-21 14:05 +0300\n")),
        l(with("Evidence", "- log at /tmp/run/x.log\n")).env("STORE_TEST_EPHEMERAL_EXEMPT", "/tmp/other"),
        call(WROTE, with("Evidence", "- log at /tmp/run/x.log\n")).env("STORE_TEST_EPHEMERAL_EXEMPT", "/private/tmp/run"),
        l(with("Evidence", "- log at /tmp/run/x.log /tmp/keep/a\n")).file(
            format!("{STAGE}/evidence.jsonl"),
            "{\"status\":\"copied\",\"where\":\"keep\",\"src\":\"/tmp/keep\",\"origin\":\"/tmp/keep\",\"copy\":\"/x/keep\",\"sha256\":\"ab\",\"bytes\":3,\"ts\":\"t\"}\n",
        ),
        l(with("Live state", "| tests | | x |\n| more |\n")),
        l(with("In flight", "- x (checked 2026-10-21 13:00 +0300)\n- y [verified 2026-10-20 13:00 +0300: ls]\n")),
        l(with("In flight", "- x (checked 13:00)\n- y [verified 10-20 9:30: ls] checked 2026-10-21 13:00\n")),
        call(WROTE, with("In flight", "- x (checked 2026-10-21 13:00 +0300)\n")).file(format!("{STAGE}/stamps.log"), "t\t2026-10-21 13:00 +0300\n"),
        // ids
        call(WROTE, with("Decisions and do-not-re-raise", "- D-2: \"D-4..D-6\" stay\n- D-4: x\n")),
        call(WROTE, with("Decisions and do-not-re-raise", "- D-2..D-4: settled\n- X-07..X-09: old\n")),
        l(with("Decisions and do-not-re-raise", "- D-2..D-1: settled\n- D-3..U-5 more\n")),
        l(with("Decisions and do-not-re-raise", "- D-2..D-90: settled\n")),
        l(with("Decisions and do-not-re-raise", "- D-2, X-3 settled; full text in x.md\n- see ledger.md for `D-7..D-9`\n")),
        call(WROTE, with("Work done and findings", "- register rows D-1255..D-1268 are read\n")),
        // recipes
        recipe(call(WROTE, base.clone()), "b1.md", ok),
        recipe(l(base.clone()), "b1.md", "item: B-1 x\nscript: bin/x.sh\ncommand: TODO <the file>\nspawns: an agent\n"),
        recipe(l(base.clone()), "b1.md", "expected outputs: out/<name>.md EXIT=<n>/x run-<that n>\nprompt=\"<the brief above>\"\n"),
        recipe(call(LINT, base.clone()), "b1.md", "item: B-2 a\nprompt=\"write <x y> now\"\nspawns: agent fix-7c-<n>, model opus, effort high\n"),
        // a counter is one behind the key in small letters alone
        recipe(call(LINT, base.clone()).holds("recipe-placeholder"), "b1.md", "item: B-2 a\nSpawns: agent (fix-7c-<n>), model opus, effort high\n"),
        recipe(call(WROTE, base.clone()), "b1.md", "item: B-2 a\nscript: evidence/s.sh").file(format!("{BUCKET}/evidence/s.sh"), "x").file(
            format!("{STAGE}/evidence.jsonl"),
            "{\"status\":\"copied\",\"where\":\"keep\",\"src\":\"/q/s.sh\",\"origin\":\"/q/s.sh\",\"copy\":\"@D/acct/.local/state/afk-compact/handoffs/shop/pay-12/evidence/s.sh\",\"sha256\":\"ab\",\"bytes\":3,\"ts\":\"t\",\"mtime\":\"m\",\"scan\":\"excerpt\"}\n\
             {\"status\":\"missing\",\"where\":\"keep\",\"src\":\"/q/no\"}\n{\"status\":\"ref-only\",\"where\":\"dispose\",\"origin\":\"/q/big\",\"bytes\":9}\nnot json\n{\"status\":\"redacted\",\"copy\":\"/z/r\",\"meaning\":\"a\\tb\"}\n",
        ),
        // the queue
        set(l(with("Open questions", "Queued: q1\n| Q-1 | x · queued |\n")), ",\"queue_mode\":\"off\""),
        set(call(WROTE, with("Open questions", "Queued: q1\n")), ",\"queue_mode\":\"on\""),
        // advisories
        a(with("Work done and findings", &format!("- {}\n", long(5000)))),
        a(with("Evidence", &format!("- {}\n", long(200)))),
        call(WROTE, with("Evidence", &format!("Evidence: {}\nVolatile: /x — withheld {}\n", long(200), long(90)))),
        a(with("Evidence", &format!("Volatile: /x — my reason {}\n", long(200)))),
        a(with("Evidence", "```\n1\n2\n3\n4\n5\n6\n7\n```\n")),
        a(with("Evidence", "2026-10-21 10:00:01 x\nERROR: y\n")),
        a(with("Evidence", "abcdef1234\nabcdef1235\nabcdef1236\n- `abcdef1237`\nabcdef1238\n")),
        a(with("Work done and findings", "- Must read: `a`, `b`, `c`, `d`\n  - e\n")),
        a(with("Work done and findings", "- Changes: a;b;c;d;e;f;g;h;i;j;k;l\n  - m\n  - n\n\n  - o\n  - p\nx\n  - q\n")),
        a(with("Evidence", &format!("- /x/scripts/{}{} status\n", s.brand, "-store"))),
        a(base.replace(" · Acuity: stable", "")),
        set(a(base.clone()), ",\"acuity_floor\":\"watch\"").file(format!("{STAGE}/settings.json"), settings("").replace("\"acuity_floor\":\"stable\"", "\"acuity_floor\":\"unstable\"")),
        call(WROTE, base.clone()).file(format!("{STAGE}/settings.json"), settings("").replace("\"acuity_floor\":\"stable\"", "\"acuity_floor\":\"X1\"")),
    ];
    check(&s, &cases);
}

#[test]
fn a_secret_in_every_text() {
    let s = Stage::new("d2-secrets");
    let (hard, soft) = secrets();
    let base = || call("3 LINT secret-hard ", draft(&[]));
    let ev = |t: &str| with("Evidence", &format!("- token {t}\n"));
    let more: String = (0..12).map(|i| format!("- {soft}{i}\n")).collect();
    let cases = [
        call("3 LINT secret-hard body.md rules=", ev(&hard)),
        call("0 ADVISORY secret-warn", ev(&soft)),
        call("0 ADVISORY secret-warn", with("Evidence", &more)),
        call(
            "0 ADVISORY",
            with("Evidence", &format!("- D-2..D-4: x\n- {soft}\n")),
        ),
        base().file(
            format!("{STAGE}/restart/b.md"),
            format!("command: x {hard}\n"),
        ),
        base().file(format!("{STAGE}/ledger.md"), format!("- D-7: {hard}\n")),
        base().file(format!("{STAGE}/inflight.md"), format!("- {hard}\n")),
        call("0 ADVISORY secret-warn", draft(&[]))
            .file(format!("{STAGE}/ledger.md"), format!("- D-7: {soft}\n"))
            .file(
                format!("{STAGE}/restart/b.md"),
                format!("x\ncommand: {soft}\n"),
            ),
        call("3 LINT secret-hard", ev("one")).option("secret_extra_rules", "\"HARD:token one\""),
        call("0 ADVISORY secret-warn", ev("one"))
            .option("secret_extra_rules", "\"WARN:token one\""),
        // a line publish would put back from the base: refused once, then a note stands for it
        own_base(
            call("3 ADVISORY", draft(&[])).holds("LOST D-8: its text holds a secret"),
            "",
            &format!("- D-8: the old {hard}\n"),
        ),
        own_base(
            call("0 ADVISORY", draft(&[])).holds("LOST D-8: only a note stands for it"),
            "",
            &format!("- D-8: the old {hard}\n"),
        )
        .file(format!("{STAGE}/ledger-lost"), "D-8\n"),
        own_base(
            call("0 ADVISORY", draft(&[])),
            "",
            &format!("- D-8: the old {soft}\n"),
        ),
    ];
    check(&s, &cases);
}

/// A handoff of the store, as publish writes one.
fn handoff(brand: &str, sid: &str, date: &str, more: &str, body: &str) -> String {
    format!(
        "---\nkind: handoff\nwriter: handoff\nnonce: 0b0b0b0b\ndate: {date}\nsession_id: {sid}\nactor: main\n{more}---\n\
         \u{27ea}{brand} v1 n=0b0b0b0b s=manual\u{27eb}\n{body}\u{27ea}/{brand} n=0b0b0b0b\u{27eb}\n"
    )
}

const BASE: &str =
    "acct/.local/state/afk-compact/handoffs/shop/pay-12/2026-10-21_09-00-00_5e55a001_first.md";

/// The case with an earlier handoff of this session as its base.
fn own_base(c: Case, front: &str, lines: &str) -> Case {
    let body = with("Decisions and do-not-re-raise", lines);
    let t = handoff(
        "afk-compact",
        SID,
        "2026-10-21T09:00:00+03:00",
        front,
        &body,
    );
    set(
        c,
        &format!(",\"previous_kind\":\"own\",\"previous_handoff\":\"@D/{BASE}\""),
    )
    .file(BASE, t)
}

/// The case with another session's handoff as its base, and perhaps an own one beside it.
fn foreign_base(c: Case, lines: &str, own: Option<&str>) -> Case {
    let f = format!("{BUCKET}/2026-10-21_10-00-00_7777bbbb_theirs.md");
    let body = format!("# Theirs\n## Decisions and do-not-re-raise\n{lines}");
    let t = handoff("afk-compact", OTHER, "2026-10-21T10:00:00+03:00", "", &body);
    let mut more = format!(",\"previous_kind\":\"foreign\",\"previous_handoff\":\"@D/{f}\"");
    let mut c = c.file(&f, t);
    if let Some(own) = own {
        let body = with("Decisions and do-not-re-raise", own);
        let t = handoff("afk-compact", SID, "2026-10-21T09:00:00+03:00", "", &body);
        more.push_str(&format!(",\"own_previous_handoff\":\"@D/{BASE}\""));
        c = c.file(BASE, t);
    }
    set(c, &more)
}

#[test]
fn a_base_and_its_ledger() {
    let s = Stage::new("d2-base");
    let old = "- D-5: no jitter — because the tests pin it [verified 2026-10-20 09:00 +0300: x]\n- X-1: a cache; dead end\n";
    let d = |more: &str| with("Decisions and do-not-re-raise", more);
    let from = |x: &str| format!("- D-7: the cache stays [from 7777bbbb · D-5 · {x}]\n");
    let cases = [
        own_base(call("0 ADVISORY ledger-carried", draft(&[])), "", old),
        own_base(call("0 ADVISORY", d(old)), "", old),
        own_base(
            call(
                "3 LINT ledger-id-reuse",
                draft(&[(
                    "User constraints",
                    "- U-1: \"paint the office walls green tomorrow\" — user\n",
                )]),
            ),
            "",
            old,
        ),
        own_base(
            call(
                "0 ADVISORY ledger-changed",
                d("- D-5: no jitter at all — because the tests pin it\n"),
            ),
            "",
            old,
        ),
        own_base(
            call(
                "0 ADVISORY",
                d("Superseded: D-5 by D-1 (2026-10-21 14:05 +0300)\n"),
            ),
            "",
            old,
        ),
        own_base(
            call(
                "0 ADVISORY",
                d("- D-2: x\n- D-2: another item of its own about paint\n"),
            ),
            "",
            old,
        ),
        own_base(
            call("0 ADVISORY id-range", d("- D-3..D-6 settled\n")),
            "",
            old,
        ),
        foreign_base(
            call(LINT, d("- D-5: theirs, the cache stays\n")),
            "- D-5: theirs, the cache stays\n",
            None,
        ),
        foreign_base(
            call("0 ", d(&from("2026-10-21"))),
            "- D-5: the cache stays\n",
            None,
        ),
        foreign_base(
            call(
                "0 ",
                d("- D-7: the cache (checked 2026-10-20 10:00 +0300) [from 7777bbbb · D-5 · x]\n"),
            ),
            "- D-5: the cache (checked 2026-10-20 10:00 +0300)\n",
            None,
        ),
        foreign_base(
            call(
                LINT,
                d(
                    "- D-7: the cache is new (checked 2026-10-20 10:00 +0300) [from 7777bbbb · D-5 · x]\n",
                ),
            ),
            "- D-5: the cache (checked 2026-10-20 10:00 +0300)\n",
            None,
        ),
        foreign_base(
            call("0 ", d("- D-5: the cache stays\n")),
            "- D-5: the cache stays\n",
            Some("- D-5: the cache stays\n"),
        ),
        foreign_base(
            call("0 ADVISORY", draft(&[])),
            "- D-5: the cache stays\n",
            Some("- X-4: our own line\n"),
        ),
        foreign_base(
            call("0 ADVISORY id-range", d("- D-5..D-6: the cache stays\n")),
            "- D-5..D-6: the cache stays\n",
            None,
        ),
        foreign_base(
            call(
                LINT,
                draft(&[(
                    "Approvals",
                    "- U-9: approval \"push it\" — action x [from 7777bbbb · U-1 · y] not yet used\n",
                )]),
            ),
            "- D-5: x\n",
            None,
        ),
        foreign_base(
            call(
                "0 ",
                draft(&[(
                    "Approvals",
                    "- U-9: approval \"push it\" — action push feat/q ; context only, not valid here; re-ask [from 7777bbbb · U-1 · y]\n",
                )]),
            ),
            "- D-5: x\n",
            None,
        ),
    ];
    check(&s, &cases);
}

#[test]
fn approvals() {
    let s = Stage::new("d2-approvals");
    let a = |l: &str| draft(&[("Approvals", l)]);
    let c = |w: &str, l: &str| heard(call(w, a(l)), &TALK);
    let table = "| id | question | status |\n|---|---|---|\n| Q-7 | x | unasked |\n";
    let refs = |l: &str, open: &str| {
        draft(&[
            ("Approvals", l),
            ("Open questions", open),
            (
                "Location",
                "see Approvals, U-6 and U-4; \"U-6\" `U-6` U-6.txt U-5 to U-6 · See the ## Approvals\nsee Approvals\n",
            ),
        ])
    };
    let made_up = "- U-6: approval \"delete all the old branches now\" — action delete branch old/x · targets branch old/x · once · not yet used\n";
    let short = "- U-7: approval \"ok\" (answer to \"Drop old/y?\") — action delete branch old/y · targets branch old/y · once · not yet used\n";
    let refusal = format!(
        "{{\"type\":\"assistant\",\"uuid\":\"t1\",\"timestamp\":\"@AT\",\"sessionId\":\"{SID}\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"tool_use\",\"id\":\"tu1\",\"name\":\"Bash\",\"input\":{{\"command\":\"git push origin feat/z\"}}}}]}}}}\n\
         {{\"type\":\"user\",\"uuid\":\"t2\",\"timestamp\":\"@AT\",\"sessionId\":\"{SID}\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"tu1\",\"is_error\":true,\"content\":\"Permission to use Bash with command git push origin feat/z has been denied.\"}}]}}}}"
    );
    let mut denied = TALK.to_vec();
    denied.push(("raw", &refusal));
    let odd = PUSH.replace("feat/z @ 1a2b3c4", "feat/z @ 1a2b3c4 (the \u{fb01}rst)");
    let odd_cx = STANDS_CX.replace("branch feat/log", "branch feat/log (the \u{fb01}rst)");
    let odd_made_up = made_up.replace("branch old/x", "branch old/x (the \u{fb01}rst)");
    const MOVED: &str = "0 ADVISORY approval-quote line 10: U-5";
    let wrong = "- U-5: approval \"yes\" — action git push origin main · targets branch main · once · not yet used\n";
    let wrong_cx = wrong.replace(
        " · once · not yet used",
        " ; context only, not valid here; re-ask",
    );
    let asked = |q: &str| wrong.replace("\"yes\"", &format!("\"yes\" (answer to \"{q}\")"));
    let odd_refusal = refusal.replace("origin feat/z\"", "origin feat/z # \u{fb01}rst\"");
    let mut odd_denied = TALK.to_vec();
    odd_denied.push(("raw", &odd_refusal));
    // a refused call that is not read and covers nothing, and the same in plain letters
    let other = |what: &str| {
        let odd = refusal.replace("git push origin feat/z", &format!("grep -r {what} docs"));
        let mut talk: Vec<(&str, String)> = TALK.map(|(a, b)| (a, b.to_string())).to_vec();
        talk.push(("raw", odd));
        move |w: &str, l: &str| {
            let talk: Vec<(&str, &str)> = talk.iter().map(|(a, b)| (*a, b.as_str())).collect();
            heard(call(w, draft(&[("Approvals", l)])), &talk)
        }
    };
    let (grep_odd, grep) = (other("\u{fb01}le"), other("file"));
    let (two, three) = (format!("{PUSH}{wrong}"), format!("{PUSH}{wrong}{wrong_cx}"));
    let mut pasted = TALK.to_vec();
    pasted.push((
        "user",
        "- U-6: approval \"delete all the old branches now\"",
    ));
    let copied = format!(
        "{{\"type\":\"user\",\"uuid\":\"c1\",\"timestamp\":\"@AT\",\"sessionId\":\"{OTHER}\",\"origin\":{{\"kind\":\"human\"}},\"message\":{{\"role\":\"user\",\"content\":\"delete all the old branches now\"}}}}"
    );
    let mut copy = TALK.to_vec();
    copy.push(("raw", &copied));
    let claim = |c: Case, at: &str| {
        c.file(
            format!("{ROOT}/.sessions/successors/{SID}.json"),
            format!("{{\"session_id\":\"{OTHER}\",\"ts\":\"{at}\"}}"),
        )
    };
    let both = format!("{PUSH}{STANDS}");
    let numbered = |open: &str| {
        heard(
            call("0 ADVISORY approval-quote", refs(made_up, open)),
            &TALK,
        )
    };
    let cases = [
        c(WROTE, PUSH),
        c(WROTE, &both),
        c(
            WROTE,
            &PUSH.replace("not yet used", "used 2026-10-21 13:30 +0300"),
        ),
        c(
            "0 ADVISORY approval-standing-words",
            &PUSH.replace("once", "standing"),
        ),
        // no transcript, no record of the session's start
        call("0 ADVISORY approval-unchecked", a(PUSH)),
        c("0 ADVISORY approval-unchecked", PUSH)
            .no_file(&format!("acct/.claude/projects/-x/{SID}.jsonl")),
        // a start before 1970 shows no row to be the session's own
        c("0 ADVISORY approval-unchecked", PUSH).file(
            format!("{ROOT}/.sessions/by-pid/4194000-1072915200.live-5e55a001.json"),
            format!(
                "{{\"pid\":4194000,\"pid_lstart\":\"Thu Jan  1 00:00:00 2004\",\"session_id\":\"{SID}\",\
                 \"cwd\":\"/x\",\"worktree\":\"/x\",\"source\":\"startup\",\"ts\":\"0001-01-01T00:00:00.000Z\"}}"
            ),
        ),
        // the shape
        c(LINT, "- U-4: approval push it\n"),
        c(LINT, "words of no kind\n"),
        c(LINT, &format!("{PUSH}{PUSH}")),
        c(
            LINT,
            &format!(
                "{PUSH}- U-8: approval \"x\" — action a · targets b · denied by the user 2026-10-21 13:00 +0300 · once · not yet used\n"
            ),
        ),
        heard(call(LINT, with("User constraints", PUSH)), &TALK),
        // a line that moves, and what refers to it
        c("0 ADVISORY approval-quote", made_up),
        c(
            "0 ADVISORY approval-quote",
            &format!("{PUSH}{made_up}{short}"),
        ),
        heard(
            call(
                "0 ADVISORY approval-quote",
                refs(&format!("{PUSH}{made_up}"), "none\n"),
            ),
            &TALK,
        ),
        heard(
            call("0 ADVISORY approval-quote", refs(made_up, table)),
            &TALK,
        ),
        heard(
            call(
                "0 ADVISORY approval-quote",
                refs(made_up, &format!("{table}Queued: none\n")),
            ),
            &TALK,
        ),
        heard(
            call(
                "0 ADVISORY approval-quote",
                refs(made_up, "- Q-3: x · unasked\n"),
            ),
            &TALK,
        ),
        // the next number keeps the zeros of the last one, unless another one follows
        numbered("- Q-009: x · unasked\n").holds("Q-010"),
        numbered("- Q-3: x · unasked\n- Q-0099: x · unasked\n").holds("Q-0100"),
        numbered("- Q-009: x · unasked\n- Q-3: x · unasked\n").holds("Q-10"),
        numbered("- Q-99999999999999999999: x · unasked\n").holds("Q-100000000000000000000"),
        numbered("- Q-18446744073709551614: x · unasked\n- Q-1: x · unasked\n")
            .holds("Q-18446744073709551615"),
        heard(
            call(LINT, format!("{}\n- D-9..D-1 y\n", refs(made_up, "none\n"))),
            &TALK,
        ),
        heard(
            call(
                "0 ADVISORY approval-quote",
                a(made_up).replace("this handoff", "see Approvals U-6\n```\nU-6\n```"),
            ),
            &TALK,
        ),
        // refused since, copied, pasted, claimed
        heard(call(LINT, a(PUSH)), &denied),
        // a refusal that is found blocks as ever, with a character that is not read in the record or the call
        heard(call(LINT, a(&odd)), &denied),
        heard(call(LINT, a(PUSH)), &odd_denied),
        // and where none is found the approval asks again, and each other one of the section
        c("0 Wrote", &odd).native(&["U-4"], UNCHECKED, &[]),
        c("0 Wrote", &format!("{odd}{STANDS}")).native(&["U-4", "U-5"],
            &[
                "ADVISORY approval-unchecked line 9",
                "ADVISORY approval-unchecked line 10",
                UNCHECKED[1],
            ],
            &[],
        ),
        // a line of it that is no approval makes it, too
        c("0 Wrote", &format!("{PUSH}{odd_cx}")).native(&["U-4"], UNCHECKED, &[]),
        c("0 Wrote", &format!("{PUSH}{STANDS_CX}")),
        // that takes a yes away: a quote that answers something else fails as in Perl, and its line moves
        c(MOVED, &format!("{odd}{wrong}")).native(&["U-4", "U-5"],
            &["ADVISORY approval-quote line 10: U-5", UNCHECKED[0], UNCHECKED[1]],
            &[],
        ),
        c(MOVED, &format!("{PUSH}{wrong}")),
        // with the line that holds the character, which leaves a section that is read
        c(MOVED, &format!("{PUSH}{wrong}{odd_made_up}")),
        c(MOVED, &format!("{PUSH}{wrong}{made_up}")),
        // and with the second line of its id
        c(MOVED, &format!("{odd}{wrong}{wrong_cx}")).native(&["U-4", "U-5"],
            &["ADVISORY approval-quote line 11: U-5", UNCHECKED[0], UNCHECKED[1]],
            &[],
        ),
        c(MOVED, &format!("{PUSH}{wrong}{wrong_cx}")),
        // the character in the question that the line itself names
        c("0 ADVISORY approval-quote line 9: U-5", &asked("Push main after the \u{fb01}x?")),
        c("0 ADVISORY approval-quote line 9: U-5", &asked("Push main after the fix?")),
        c(MOVED, &format!("{PUSH}{}", asked("Push main after the \u{fb01}x?"))),
        // nor does a refused call that is not read touch a quote that fails
        grep_odd("0 Wrote", PUSH).native(&["U-4"], UNCHECKED, &[]),
        grep("0 Wrote", PUSH),
        grep_odd(MOVED, &two).native(
            &["U-4", "U-5"],
            &["ADVISORY approval-quote line 10: U-5", UNCHECKED[0], UNCHECKED[1]],
            &["approval-unchecked line 10"],
        ),
        grep(MOVED, &two),
        grep_odd(MOVED, &three).native(
            &["U-4", "U-5"],
            &["ADVISORY approval-quote line 11: U-5", UNCHECKED[0], UNCHECKED[1]],
            &["approval-unchecked line 10"],
        ),
        grep(MOVED, &three),
        grep_odd("0 ADVISORY approval-quote line 9: U-6", made_up),
        heard(call("0 ADVISORY approval-quote", a(made_up)), &pasted),
        heard(call("0 ADVISORY approval-quote", a(made_up)), &copy),
        claim(
            c("0 ADVISORY approval-quote", PUSH),
            "2026-10-21T13:30:00+03:00",
        ),
        claim(c("0 ", PUSH), "2026-10-21T13:01:30+03:00"),
        claim(c("0 ADVISORY approval-unchecked", PUSH), "never"),
        // a minute whose second digit is of another script is its first digit
        claim(
            c("0 ADVISORY approval-quote", PUSH),
            "2026-10-21T13:9\u{661}:00+03:00",
        )
        .warns(),
        // the record of the hashes is there already
        c("0 ADVISORY approval-hash-unrecorded exists", PUSH).file(
            format!("{ROOT}/.sessions/approvals/{SID}.{NONCE}.json"),
            "x",
        ),
        c(
            WROTE,
            "- U-4: approval \"push feat/z to origin\" — action git push origin feat/z · targets branch feat/z ; context only, not valid here; re-ask\n",
        ),
    ];
    check(&s, &cases);
}

/// A native side that says an approval is unchecked, and all the same has it as Perl has: in the handoff's list, in a
/// record of hashes, or back in its text. Each is found, though what it has is Perl's.
#[test]
fn a_planted_answer_is_found() {
    let s = Stage::new("d2-planted");
    let odd = PUSH.replace("feat/z @ 1a2b3c4", "feat/z @ 1a2b3c4 (the \u{fb01}rst)");
    let c = call("0 Wrote", draft(&[("Approvals", &odd)]));
    let c = heard(c, &TALK).native(&["U-4"], UNCHECKED, &[]);
    let dir = s.dir.join("planted");
    let sides = |c: &Case| {
        [Side::Perl, Side::Native].map(|side| {
            let mut seen = run(&s, &dir, c, side);
            mask(&mut seen);
            seen
        })
    };
    let [perl, native] = sides(&c);
    let found = |native: &Seen| compare(&s, &dir, &c, perl.clone(), native.clone());
    assert_eq!(found(&native), None);
    let file = |l: &Seen, what: &str| l.left.iter().find(|f| f.contains(what)).unwrap().clone();
    let record = file(&perl, "0000aaaa.json\" file");
    let handoff = format!("{STEM}.md\" file");
    // Perl's record
    let mut planted = native.clone();
    planted.left.push(record);
    let why = found(&planted).unwrap();
    assert!(
        why.contains("native has U-4 as checked in a record"),
        "{why}"
    );
    // Perl's handoff
    let mut planted = native.clone();
    for f in planted.left.iter_mut().filter(|f| f.contains(&handoff)) {
        *f = file(&perl, &handoff);
    }
    let why = found(&planted).unwrap();
    assert!(
        why.contains("native has U-4 as checked in a handoff"),
        "{why}"
    );
    // Perl's answer to `measure`
    let mut planted = native.clone();
    planted
        .out
        .extend(b"Approvals (checked): U-4 git push origin feat/z\n");
    let why = found(&planted).unwrap();
    assert!(
        why.contains("native has U-4 as checked in its answer"),
        "{why}"
    );

    // in a plugin's turn the standing line in the handoff's text, and in no list
    let body = draft(&[("Approvals", STANDS_CX)]);
    let c = lends(heard(call("0 ", body), &TALK), SID, "", &[STANDS, &odd]);
    let more = format!(
        ",\"handoff_ht\":\"{HT}\",\"previous_kind\":\"own\",\"previous_handoff\":\"@D/{BASE}\""
    );
    let c = set(c, &more).native(&["U-5"], CONTEXT, &[]);
    let [perl, native] = sides(&c);
    assert_eq!(compare(&s, &dir, &c, perl.clone(), native.clone()), None);
    let mut planted = native;
    for f in planted.left.iter_mut().filter(|f| f.contains(&handoff)) {
        *f = f.replace(
            " ; context only, not valid here; re-ask",
            " · standing · not yet used",
        );
    }
    let why = compare(&s, &dir, &c, perl, planted).unwrap();
    assert!(why.contains("context only\" in native"), "{why}");
}

/// The base's approvals as publish recorded them: the hash of each line.
fn recorded(c: Case, sid: &str, lines: &[&str]) -> Case {
    let hashes: Vec<String> = lines
        .iter()
        .map(|l| {
            let l = l.trim_end();
            let id = l.split(':').next().unwrap().trim_start_matches("- ");
            format!("\"{id}\":\"{}\"", sha256(l))
        })
        .collect();
    let origins: Vec<String> = hashes
        .iter()
        .map(|h| format!("{}:\"human\"", h.split(':').next().unwrap()))
        .collect();
    c.file(
        format!("{ROOT}/.sessions/approvals/{sid}.0b0b0b0b.json"),
        format!(
            "{{\"v\":1,\"session_id\":\"{sid}\",\"nonce\":\"0b0b0b0b\",\"lines\":{{{}}},\"origins\":{{{}}}}}",
            hashes.join(","),
            origins.join(",")
        ),
    )
}

fn sha256(t: &str) -> String {
    use std::io::Write;
    let mut k = Command::new("shasum")
        .args(["-a", "256"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    k.stdin.take().unwrap().write_all(t.as_bytes()).unwrap();
    let o = k.wait_with_output().unwrap();
    String::from_utf8(o.stdout).unwrap()[..64].to_string()
}

/// The case with a base whose approvals were checked. `writer`: the session that wrote it.
fn lends(c: Case, writer: &str, front: &str, lines: &[&str]) -> Case {
    let body = draft(&[("Approvals", &lines.concat())]);
    let ids: Vec<&str> = lines.iter().map(|l| &l[2..5]).collect();
    let front = format!("approvals_checked: {}\n{front}", ids.join(", "));
    let t = handoff(
        "afk-compact",
        writer,
        "2026-10-21T09:00:00+03:00",
        &front,
        &body,
    );
    let c = set(
        c,
        &format!(",\"previous_kind\":\"own\",\"previous_handoff\":\"@D/{BASE}\""),
    )
    .file(BASE, t);
    recorded(c, writer, lines)
}

fn link(c: Case, reason: &str) -> Case {
    c.file(
        format!("{ROOT}/.sessions/{SID}.lineage.json"),
        format!("{{\"previous_session_id\":\"{PREV}\",\"lineage_reason\":\"{reason}\"}}"),
    )
}

#[test]
fn approvals_of_the_own_chain() {
    let s = Stage::new("d2-chain");
    let quiet = [("user", "hello there"), ("assistant", "hi")];
    let c = |w: &str, l: &str| heard(call(w, draft(&[("Approvals", l)])), &quiet);
    let lost = "0 ADVISORY approval-quote";
    let used = PUSH.replace("not yet used", "used 2026-10-21 13:30 +0300");
    let claimed = |c: Case, of: &str, by: &str, at: &str| {
        c.file(
            format!("{ROOT}/.sessions/successors/{of}.json"),
            format!("{{\"session_id\":\"{by}\",\"ts\":\"{at}\"}}"),
        )
    };
    // an approval of the base that the draft leaves out was named before
    let told = |c: Case, id: &str| {
        c.holds(&format!("ADVISORY approval-dropped {id}"))
            .file(format!("{STAGE}/approvals-told"), format!("{id}\n"))
    };
    let cases = [
        lends(
            c("3 ADVISORY approval-dropped U-5", PUSH),
            SID,
            "",
            &[PUSH, STANDS],
        ),
        told(lends(c(WROTE, PUSH), SID, "", &[PUSH, STANDS]), "U-5"),
        lends(c(WROTE, &used), SID, "", &[PUSH]),
        lends(c(lost, PUSH), SID, "", &[&used]),
        // and no doubt about the section makes that weaker
        {
            let odd = PUSH
                .replace("U-4", "U-7")
                .replace("feat/z @", "feat/q (the \u{fb01}rst) @");
            let c = c(lost, &format!("{PUSH}{odd}"));
            lends(c, SID, "", &[&used])
                .holds("records this approval, or one in the same words, as used")
        },
        lends(c(lost, PUSH), SID, "", &[&PUSH.replace("feat/z", "feat/y")]),
        // by a link of the lineage
        link(lends(c(WROTE, PUSH), PREV, "", &[PUSH]), "clear"),
        link(lends(c(WROTE, PUSH), PREV, "", &[PUSH]), "handoff-resume"),
        link(lends(c(lost, PUSH), PREV, "", &[PUSH]), "fork"),
        link(lends(c(lost, PUSH), PREV, "", &[PUSH]), "Odd word"),
        lends(c(lost, PUSH), PREV, "", &[PUSH]),
        // claimed by a successor
        claimed(
            link(lends(c(WROTE, PUSH), PREV, "", &[PUSH]), "clear"),
            PREV,
            SID,
            "2026-10-21T10:00:00+03:00",
        ),
        claimed(
            link(lends(c(lost, PUSH), PREV, "", &[PUSH]), "clear"),
            PREV,
            SID,
            "2026-10-21T08:00:00+03:00",
        ),
        claimed(
            link(lends(c(lost, PUSH), PREV, "", &[PUSH]), "clear"),
            PREV,
            OTHER,
            "2026-10-21T10:00:00+03:00",
        ),
        claimed(
            link(lends(c(WROTE, PUSH), PREV, "", &[PUSH]), "clear"),
            PREV,
            OTHER,
            "2026-10-21T08:00:00+03:00",
        ),
        // a record that does not fit
        lends(c(lost, PUSH), SID, "", &[PUSH])
            .no_file(&format!("{ROOT}/.sessions/approvals/{SID}.0b0b0b0b.json")),
        lends(c(lost, PUSH), SID, "", &[PUSH]).file(
            format!("{ROOT}/.sessions/approvals/{SID}.0b0b0b0b.json"),
            "{\"v\":1}",
        ),
        recorded(lends(c(lost, PUSH), SID, "", &[PUSH]), SID, &[&used]),
        lends(c(lost, PUSH), SID, "export: repo\n", &[PUSH]),
        lends(c(lost, PUSH), SID, "imported_from: x\n", &[PUSH]),
        // a record with a character that folds to several letters is no carried one here
        {
            let odd = PUSH.replace("feat/z @ 1a2b3c4", "feat/z @ 1a2b3c4 (the \u{fb01}rst)");
            let c = lends(c(WROTE, &odd), SID, "", &[&odd]);
            c.native(&["U-4"], UNCHECKED, &[])
        },
        // nor is a clean one that a file with such a section lends
        {
            let odd = PUSH.replace("feat/z @ 1a2b3c4", "feat/z @ 1a2b3c4 (the \u{fb01}rst)");
            let c = lends(c(WROTE, STANDS), SID, "", &[&odd, STANDS]);
            let named = [UNCHECKED, &["ADVISORY approval-dropped U-4"]].concat();
            told(c, "U-4").native(&["U-5"], &named, &[])
        },
        told(lends(c(WROTE, STANDS), SID, "", &[PUSH, STANDS]), "U-4"),
        // a context-only line is carried, and grants nothing
        lends(c(WROTE, STANDS_CX), SID, "", &[STANDS]),
    ];
    check(&s, &cases);
}

#[test]
fn a_plugins_handoff_turn() {
    let s = Stage::new("d2-turn");
    let quiet = [("user", "hello there"), ("assistant", "hi")];
    let ht = |c: Case, ht: &str| set(c, &format!(",\"handoff_ht\":\"{ht}\""));
    let own = |c: Case, ht: &str| {
        set(
            c,
            &format!(
                ",\"handoff_ht\":\"{ht}\",\"previous_kind\":\"own\",\"previous_handoff\":\"@D/{BASE}\""
            ),
        )
    };
    let c = |w: &str, l: &str| heard(call(w, draft(&[("Approvals", l)])), &TALK);
    let q = |w: &str, l: &str| heard(call(w, draft(&[("Approvals", l)])), &quiet);
    let push_cx = PUSH.replace(
        " · once · not yet used",
        " ; context only, not valid here; re-ask",
    );
    let first = |l: &str| l.replace("feat/z @ 1a2b3c4", "feat/z @ 1a2b3c4 (the \u{fb01}rst)");
    let (odd, odd_cx) = (first(PUSH), first(&push_cx));
    let turns = format!("{ROOT}/.watch/{SID}/handoff-turn");
    let row =
        format!("{{\"ht\":\"{HT}\",\"ts\":\"2026-10-21T14:00:00+03:00\",\"reason\":\"idle\"}}\n");
    let claimed = |c: Case, path: &str| {
        ht(c, HT)
            .file(format!("{turns}/{HT}.json"), &row)
            .file(format!("{turns}/{HT}.published"), format!("{path}\n"))
    };
    let cases = [
        ht(c("0 ", STANDS_CX), HT),
        ht(c("0 ADVISORY approval-plugin-turn", PUSH), HT),
        ht(
            c(
                "0 ADVISORY approval-plugin-turn",
                &format!("{STANDS_CX}{STANDS_CX}"),
            ),
            HT,
        ),
        ht(c("0 ", STANDS_CX), "bad ht"),
        ht(call("0 ", draft(&[])), HT),
        // the standing approval of the own chain comes back, and only that
        own(lends(q("0 ", STANDS_CX), SID, "", &[STANDS, PUSH]), HT),
        own(
            lends(
                q(
                    "0 ",
                    &PUSH.replace(
                        " · once · not yet used",
                        " ; context only, not valid here; re-ask",
                    ),
                ),
                SID,
                "",
                &[PUSH],
            ),
            HT,
        ),
        own(
            lends(q("0 ", STANDS_CX), SID, "requested_by: plugin\n", &[STANDS]),
            HT,
        ),
        own(lends(q("0 ", STANDS_CX), OTHER, "", &[STANDS]), HT),
        // none comes back into a section that is not read, and none from one
        own(
            lends(c("0 ", &format!("{STANDS_CX}{odd_cx}")), SID, "", &[STANDS]),
            HT,
        )
        .native(&["U-5"], CONTEXT, &[]),
        own(
            lends(
                c("0 ", &format!("{STANDS_CX}{push_cx}")),
                SID,
                "",
                &[STANDS],
            ),
            HT,
        ),
        own(lends(q("0 ", STANDS_CX), SID, "", &[STANDS, &odd]), HT).native(&["U-5"], CONTEXT, &[]),
        own(lends(q("0 ", STANDS_CX), SID, "", &[STANDS, PUSH]), HT),
        // the claim
        claimed(call("3 REFUSED: handoff-exists", draft(&[])), "@D/x.md"),
        claimed(call("0 ", draft(&[])), &format!("@D/{BUCKET}/{STEM}.md")),
        claimed(call("0 ", draft(&[])), &format!("@D/{BUCKET}/{STEM}-3.md")),
        claimed(
            call("3 REFUSED: handoff-exists", draft(&[])),
            &format!("@D/{BUCKET}/{STEM}.md"),
        )
        .file(format!("{BUCKET}/{STEM}.md"), "x"),
        ht(call("0 ", draft(&[])), HT).file(format!("{turns}/{HT}.json"), &row),
        ht(call("70 publish: write ", draft(&[])), HT)
            .env("STORE_TEST_PUBLISH_NOLINK", "1")
            .env("STORE_TEST_PUBLISH_FAIL", "after-create"),
    ];
    check(&s, &cases);
}

#[test]
fn the_export() {
    let s = Stage::new("d2-export");
    let from = repo(&s);
    let decl = "{\"version\":1,\"mode\":\"repo\",\"root\":\"docs/h\"}";
    let shop = |w: &str, b: String| {
        set(call(w, b), ",\"cwd\":\"@D/shop\",\"worktree\":\"@D/shop\",\"gsd_state\":\"@D/shop/.planning/STATE.md\"")
            .tree(&from, "shop")
            .file("shop/.claude/handoffs.json", decl)
    };
    let on = |w: &str, b: String| {
        shop(w, b)
            .option("repo_roots", "\"@D/shop\"")
            .env("STORE_TEST_EPHEMERAL_EXEMPT", "@D")
    };
    let at = |t: &str| with("Evidence", &format!("- {t}\n"));
    let out = format!("shop/docs/h/pay-12/{STEM}.md");
    let (_, soft) = secrets();
    // another user's home, put together here: this file names none
    let other = format!("/{}/someone/x", "home");
    let holds = |c: Case, t: &str| c.holds(t);
    let cases = [
        holds(shop(WROTE, draft(&[])), "Not exported: repository asks"),
        holds(
            on(WROTE, draft(&[])),
            "Exported to repository: docs/h/pay-12/",
        ),
        holds(on(WROTE, at("@D/shop/a.txt in @D/shop.")), "Exp"),
        holds(
            on(WROTE, at("@D/shop/a.txt in @D/shop, x")),
            "Exported to repository",
        ),
        holds(
            on("0 ", at("@D/shop-2/x, x@D/shop/a and @D/acct/notes")),
            "Exp",
        ),
        holds(
            on(WROTE, draft(&[])).file(&out, "x"),
            "Export refused: export-exists",
        ),
        holds(
            on(WROTE, draft(&[])).link(&out, "@D/shop/a.txt"),
            "Export refused: export-exists",
        ),
        holds(
            on(WROTE, draft(&[]))
                .dir("shop/other")
                .link("shop/docs/h", "@D/shop/other"),
            "Wrote handoff to",
        ),
        holds(
            on("0 ADVISORY secret-warn", at(&soft)),
            "Export refused: secret-warn",
        ),
        on(
            "3 LINT private-path",
            at(&format!("see ~/.claude/projects/x and {other}")),
        ),
        on(
            "3 LINT private-path",
            at(&format!("see {other} at @D/acct/.claude/projects/y")),
        ),
        shop(WROTE, at(&format!("see {other}"))),
    ];
    check(&s, &cases);
}

/// approvals::handoff_lines, which `measure <handoff>` prints: `store __test handoff_lines` and the Perl function
/// itself, in the place of the stage's main.pl.
#[test]
fn what_a_handoff_lends() {
    let s = Stage::new("d2-lends");
    let main = pair::repo().join("native/tests/handoff_lines_ref.pl");
    std::fs::copy(main, s.plugin.join("helper/main.pl")).unwrap();
    let ask = |w: &str| {
        let line = format!("{{\"in\":{{\"handoff\":\"@D/{BASE}\",\"sid\":\"{SID}\"}}}}\n");
        let c = case(
            &format!("0 {{\"id\":null,\"out\":\"{w}"),
            &["__test", "handoff_lines", "--root", "@P"],
        );
        heard(c.stdin(line), &TALK)
    };
    let ok = "Approvals (checked): U-";
    const UNREAD_BOTH: &str = "Approvals (checked): none\\nApprovals (unchecked, re-ask): U-4 (a text about it holds a character that is not read), U-5 (a text about it holds";
    let odd = PUSH.replace("feat/z @ 1a2b3c4", "feat/z @ 1a2b3c4 (the \u{fb01}rst)");
    let none = "Approvals (checked): none";
    let deploy = "- U-6: approval \"deploy it to production whenever you want\" — action deploy to production · targets prod · standing · not yet used\n";
    let read = "- U-7: approval \"read the pods in prod whenever you want\" — action kubectl get pods -n prod · targets pods @ prod · standing · not yet used\n";
    let used = PUSH.replace("not yet used", "used 2026-10-21 13:30 +0300");
    let main = "- U-8: approval \"push it to main now please\" — action git push origin main · targets branch main @ 1a2b3c4 · once · not yet used\n";
    let claimed = |c: Case, of: &str, by: &str, at: &str| {
        c.file(
            format!("{ROOT}/.sessions/successors/{of}.json"),
            format!("{{\"session_id\":\"{by}\",\"ts\":\"{at}\"}}"),
        )
    };
    let refusal = format!(
        "{{\"type\":\"assistant\",\"uuid\":\"t1\",\"timestamp\":\"@AT\",\"sessionId\":\"{SID}\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"tool_use\",\"id\":\"tu1\",\"name\":\"Bash\",\"input\":{{\"command\":\"git push origin feat/z\"}}}}]}}}}\n\
         {{\"type\":\"user\",\"uuid\":\"t2\",\"timestamp\":\"@AT\",\"sessionId\":\"{SID}\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"tu1\",\"is_error\":true,\"content\":\"Permission to use Bash with command git push origin feat/z has been denied.\"}}]}}}}"
    );
    let record = format!("{ROOT}/.sessions/approvals/{SID}.0b0b0b0b.json");
    let all = [PUSH, STANDS, deploy, read, main];
    let words = |c: Case, l: &str| {
        let hash = sha256(l.trim_end());
        c.file(
            &record,
            format!("{{\"v\":1,\"session_id\":\"{SID}\",\"nonce\":\"0b0b0b0b\",\"lines\":{{\"{}\":\"{hash}\"}},\"words\":[\"{}\"]}}", &l[2..5], &l[2..5]),
        )
    };
    let cases = [
        lends(ask(ok), SID, "", &all),
        lends(ask(none), SID, "", &[&used]),
        lends(ask(ok), SID, "", &[&used, STANDS]),
        words(lends(ask(none), SID, "", &[PUSH]), PUSH),
        words(lends(ask(none), SID, "", &[main]), main),
        // a line twice, and as context only beside
        lends(ask(none), SID, "", &[PUSH, PUSH]),
        lends(ask("Approvals (checked)"), SID, "", &[STANDS, STANDS_CX]),
        lends(ask("Approvals (checked)"), SID, "", &[PUSH, STANDS_CX]),
        // the plugin's own handoff
        lends(ask(ok), SID, "requested_by: plugin\n", &[PUSH, STANDS]),
        // no record, one that does not fit, an edited line
        lends(ask(none), SID, "", &all).no_file(&record),
        lends(ask(none), SID, "", &[PUSH]).file(&record, "{\"v\":2}"),
        recorded(
            lends(ask(ok), SID, "", &[PUSH, STANDS]),
            SID,
            &[&used, STANDS],
        ),
        recorded(lends(ask(ok), SID, "", &[PUSH, STANDS]), SID, &[STANDS]),
        // another session's, by link and by claim
        lends(
            ask("Approvals (checked): none (foreign: context only)"),
            PREV,
            "",
            &[PUSH],
        ),
        lends(
            ask("Approvals (checked): none (export: context only)"),
            SID,
            "export: repo\n",
            &[PUSH],
        ),
        lends(
            ask("Approvals (checked): none (imported: context only)"),
            SID,
            "imported_from: x\n",
            &[PUSH],
        ),
        link(lends(ask(ok), PREV, "", &[PUSH]), "clear"),
        link(
            lends(
                ask("Approvals (checked): none (fork: context only)"),
                PREV,
                "",
                &[PUSH],
            ),
            "fork",
        ),
        link(
            lends(
                ask("Approvals (checked): none (unknown link"),
                PREV,
                "",
                &[PUSH],
            ),
            "Odd word",
        ),
        claimed(
            lends(ask("Approvals (checked): none (claimed"), SID, "", &[PUSH]),
            SID,
            OTHER,
            "2026-10-21T10:00:00+03:00",
        ),
        claimed(
            lends(ask("Approvals (checked): none (claimed"), SID, "", &[PUSH]),
            SID,
            OTHER,
            "never",
        ),
        claimed(
            link(lends(ask(ok), PREV, "", &[PUSH]), "clear"),
            PREV,
            SID,
            "2026-10-21T10:00:00+03:00",
        ),
        claimed(
            link(
                lends(ask("Approvals (checked): none (written"), PREV, "", &[PUSH]),
                "clear",
            ),
            PREV,
            SID,
            "2026-10-21T08:00:00+03:00",
        ),
        // refused since, and a transcript that is gone
        heard(
            lends(ask(ok), SID, "", &[PUSH, STANDS]),
            &[("raw", &refusal)],
        ),
        lends(ask(ok), SID, "", &[PUSH]).no_file(&format!("acct/.claude/projects/-x/{SID}.jsonl")),
        // no approvals, a user's own protected branch
        ask(none).file(
            BASE,
            handoff(
                "afk-compact",
                SID,
                "2026-10-21T09:00:00+03:00",
                "",
                &draft(&[]),
            ),
        ),
        ask(none).file(BASE, "no handoff at all\n"),
        lends(ask(none), SID, "", &[PUSH]).option("protected_branches", "\"feat/z\""),
        // a character that is not read anywhere in the section: no approval of it stands here
        lends(ask(ok), SID, "", &[&odd, STANDS]).native(&["U-4", "U-5"], &[UNREAD_BOTH], &[]),
        lends(
            ask(none),
            SID,
            "",
            &[&used.replace(
                "push feat/z to origin\"",
                "push feat/z to origin \u{fb01}rst\"",
            )],
        ),
        // what no reading carries is told as in Perl: a used one not at all, a gate as one
        lends(ask(ok), SID, "", &[&odd, deploy, &used.replace("U-4", "U-9")]).native(&["U-4", "U-6", "U-9"],
            &[
                "Approvals (gate, re-ask): U-6",
                "(unchecked, re-ask): U-4 (a text about it holds a character that is not read). Ask",
            ],
            &["U-9 ("],
        ),
        // in the question that the line holds
        lends(
            ask(ok),
            SID,
            "",
            &[&PUSH.replace(
                "origin\" —",
                "origin\" (answer to \"Push after the \u{fb01}x?\") —",
            )],
        )
        .native(&["U-4"], &["(unchecked, re-ask): U-4 (a text about it holds"], &[]),
        // a refusal that is found is one, whichever text holds it; one that matches nothing may cover any
        heard(
            lends(ask("Approvals (checked): none"), SID, "", &[&odd]),
            &[("raw", &refusal)],
        ),
        heard(
            lends(ask("Approvals (checked): none"), SID, "", &[PUSH]),
            &[(
                "raw",
                &refusal.replace("feat/z\"", "feat/z # \u{fb01}rst\""),
            )],
        ),
        heard(
            lends(ask(ok), SID, "", &[PUSH, STANDS]),
            &[(
                "raw",
                &refusal.replace("origin feat/z", "origin feat/q # the \u{fb01}rst"),
            )],
        )
        .native(&["U-4", "U-5"],
            &["(unchecked, re-ask): U-4 (the calls refused in this session could not all be read), U-5 (the calls refused in this session could not all be read)"],
            &["(checked): U-"],
        ),
        // one that covers an approval leaves the others with that reason, not with one of git's
        heard(
            lends(ask(ok), SID, "", &[PUSH, STANDS]),
            &[(
                "raw",
                &refusal.replace("feat/z\"", "feat/z # \u{fb01}rst\""),
            )],
        )
        .native(&["U-4", "U-5"],
            &["(denied, re-ask): U-4", "(unchecked, re-ask): U-5 (the calls refused in this session could not all be read)"],
            &["(checked): U-"],
        ),
    ];
    check(&s, &cases);
}

/// `measure <handoff>` and `pin --resumed-from`, whole, over a handoff that lends approvals.
#[test]
fn a_handoff_measured_and_resumed() {
    let s = Stage::new("d2-resumed");
    let from = repo(&s);
    let quiet = [("user", "hello there"), ("assistant", "hi")];
    let path = format!("@D/{BASE}");
    let measure = || {
        heard(
            case("0 Measured facts", &["measure", &path, "--sid", SID]),
            &quiet,
        )
    };
    let pin = |w: &str| {
        heard(
            case(w, &["pin", "--sid", SID, "--resumed-from", &path]),
            &quiet,
        )
    };
    let ended = |c: Case| {
        c.file(
            format!("{ROOT}/.sessions/by-pid/4193000-1072915100.ended-9999aaaa.json"),
            format!("{{\"pid\":4193000,\"session_id\":\"{PREV}\",\"ts\":\"2026-10-21T11:00:00+03:00\",\"reason\":\"exit\"}}"),
        )
    };
    let linked =
        "0 pinned shop/pay-12\nrelation: successor (handoff-resume)\nApprovals (checked): U-";
    let claimed = |c: Case, by: &str| {
        c.file(
            format!("{ROOT}/.sessions/successors/{PREV}.json"),
            format!("{{\"session_id\":\"{by}\",\"ts\":\"2026-10-21T10:00:00+03:00\"}}"),
        )
    };
    let cases = [
        lends(measure(), SID, "", &[PUSH, STANDS]).holds("Approvals (checked): U-"),
        lends(measure(), PREV, "", &[PUSH]).holds("(foreign: context only)"),
        // another session claims this one while git is asked
        lends(measure(), SID, "", &[PUSH, STANDS])
            .env("PATH", "@D/bin:/usr/bin:/bin")
            .file(
                "bin/git",
                format!(
                    "#!/bin/sh\nmkdir -p '@D/{ROOT}/.sessions/successors'\n\
                     echo '{{\"session_id\":\"{PREV}\",\"ts\":\"2026-10-21T13:00:00+03:00\"}}' \
                     >'@D/{ROOT}/.sessions/successors/{SID}.json'\nexec /usr/bin/git \"$@\"\n"
                ),
            )
            .mode("bin/git", 0o755)
            .holds("context only)"),
        lends(measure().arg("--root").arg("@D/else"), SID, "", &[PUSH]),
        lends(measure().without("--sid"), SID, "", &[PUSH]),
        lends(measure(), SID, "", &[PUSH]).option("protected_branches", "\"feat/z\""),
        lends(
            measure().tree(&from, "cwd/shop"),
            SID,
            "gsd: @D/cwd/x/.planning/STATE.md\nworktree: @D/cwd/shop\n",
            &[PUSH],
        )
        .file("cwd/x/.planning/STATE.md", "---\nstatus: executing\n---\n"),
        measure().file(BASE, "no handoff\n"),
        ended(lends(pin(linked), PREV, "", &[PUSH, STANDS])),
        claimed(ended(lends(pin(linked), PREV, "", &[PUSH])), SID),
        claimed(
            ended(lends(
                pin("0 pinned shop/pay-12\nrelation: other (not linked: claimed"),
                PREV,
                "",
                &[PUSH],
            )),
            OTHER,
        ),
        lends(
            pin("0 pinned shop/pay-12\nrelation: other (not linked: "),
            PREV,
            "",
            &[PUSH],
        ),
        lends(pin("0 pinned shop/pay-12\n"), SID, "", &[PUSH]),
    ];
    check(&s, &cases);
}

#[test]
fn project_copy() {
    let s = Stage::new("d2-copy");
    let from = repo(&s);
    let (hard, soft) = secrets();
    let decl = "{\"version\":1,\"mode\":\"repo\",\"root\":\"docs/h\"}";
    let shop = |w: &str, a: &[&str]| {
        case(w, &["project", "copy", "--cwd", "@D/shop"])
            .args(a)
            .tree(&from, "shop")
            .file("shop/.claude/handoffs.json", decl)
    };
    let on = |a: &[&str]| shop("0 ", a).option("repo_roots", "\"@D/shop\"");
    let b = &s.brand;
    let at = "2026-10-21T09:00:00+03:00";
    let own = |more: &str, body: &str| handoff(b, SID, at, more, &format!("# t\n{body}\n"));
    let of = |t: String, nonce: &str| t.replace("0b0b0b0b", nonce);
    let stored = |c: Case| {
        c.file(
            format!("{BUCKET}/a.md"),
            own(
                "ticket: PAY-12\n",
                &format!("at @D/{BUCKET}/a.md in @D/shop/a.txt"),
            ),
        )
        .file(
            format!("{BUCKET}/b.md"),
            of(
                own("imported_from: repo:x\nexport: repo\n", "x"),
                "0c0c0c0c",
            ),
        )
        .file(
            format!("{BUCKET}/c.md"),
            of(own("imported_from: x\n", "x"), "0d0d0d0d"),
        )
        .file(
            format!("{BUCKET}/d.md"),
            "---\nkind: handoff\nnonce: 00000001\n---\nno marker\n",
        )
        .file(format!("{BUCKET}/e.md"), of(own("", &soft), "0e0e0e0e"))
        .file(format!("{BUCKET}/f.md"), of(own("", &hard), "0f0f0f0f"))
        .file(
            format!("{ROOT}/shop/other/g.md"),
            of(
                own("ticket: PAY-13\nprevious_handoff: x\n", "g"),
                "01010101",
            ),
        )
    };
    let exports = |c: Case| {
        let x =
            |n: &str, more: &str, body: &str| of(own(&format!("export: repo\n{more}"), body), n);
        c.file("shop/docs/h/pay-12/a.md", x("0b0b0b0b", "", "a"))
            .file(
                "shop/docs/h/pay-12/p.md",
                x("11111111", "ticket: T-1\n", "p"),
            )
            .file("shop/docs/h/pay-12/q.md", x("12121212", "", &hard))
            .file("shop/docs/h/pay-12/r.md", x("13131313", "", &soft))
            .file(
                "shop/docs/h/pay-12/s.md",
                x("14141414", "imported_from: y\n", "s"),
            )
            .file("shop/docs/h/t-9/u.md", x("15151515", "", "u"))
            .file("shop/docs/h/README.md", "x")
    };
    let private = ["--from", "private", "--all"];
    let repo_all = ["--from", "repo", "--all"];
    let cases = [
        shop("64 project: usage: --from private|repo", &["--from", "x"]),
        shop(
            "64 project: usage: --ticket T or --all, not both",
            &["--from", "repo"],
        ),
        shop(
            "64 project: usage: --ticket T or --all, not both",
            &["--from", "repo", "--all", "--ticket", "a"],
        ),
        shop(
            "64 project: usage: --ticket T",
            &["--from", "repo", "--ticket", "a b"],
        ),
        shop("64 project: usage: unexpected argument x", &["x"]),
        shop("3 REFUSED: not-repo-mode not-accepted", &private),
        stored(on(&private)),
        stored(on(&private)).arg("--apply"),
        stored(on(&["--from", "private", "--ticket", "PAY-13", "--apply"])),
        stored(on(&["--from", "private", "--ticket", "pay-12", "--apply"])),
        stored(on(&private))
            .arg("--apply")
            .file("shop/docs/h/pay-12/a.md", "x"),
        stored(on(&private)).file("shop/docs/h/pay-12/a.md", "x"),
        on(&private),
        exports(stored(on(&repo_all))),
        exports(stored(on(&repo_all))).arg("--apply"),
        exports(on(&["--from", "repo", "--ticket", "T-1", "--apply"])),
        exports(on(&repo_all))
            .arg("--apply")
            .file(format!("{BUCKET}/p.md"), "x")
            .link(&format!("{BUCKET}/a.md"), "@D/none"),
    ];
    check(&s, &cases);
}

// ------------------------------------------------------------------ git, and what it does not say

/// A git that notes what it was asked and does not answer some of it. `GIT_ON`: a word of the arguments.
const STUB: &str = "#!/bin/sh
echo \"$*\" >> \"$GIT_LOG\"
case \"$*\" in *\"$GIT_ON\"*) case \"$GIT_HOW\" in
  slow) exec sleep 30 ;;
  kill) kill -9 $$ ;;
esac ;; esac
exec /usr/bin/git \"$@\"
";

fn stub(c: Case, on: &str, how: &str) -> Case {
    c.file("bin/git", STUB)
        .mode("bin/git", 0o755)
        .env("PATH", "@D/bin:/usr/bin:/bin")
        .env("GIT_LOG", "@D/git.log")
        .env("GIT_ON", on)
        .env("GIT_HOW", how)
}

/// An approval nobody gave.
const MADE_UP: &str = "- U-6: approval \"delete all the old branches now\" — action delete branch old/x · targets branch old/x · once · not yet used\n";

/// A plugin's handoff turn whose own chain holds the standing approval U-5.
fn turn(want: &str, lines: &str, rows: &[(&str, &str)]) -> Case {
    let c = heard(call(want, draft(&[("Approvals", lines)])), rows);
    let c = lends(c, SID, "", &[STANDS]);
    let more = format!(
        ",\"handoff_ht\":\"{HT}\",\"previous_kind\":\"own\",\"previous_handoff\":\"@D/{BASE}\""
    );
    set(c, &more)
}

/// The same questions in the same order: git.log is among the files compared.
#[test]
fn what_git_is_asked() {
    // the one question more is the ticket's, asked before the first file is written (README)
    fn early(seen: &mut Seen) {
        mask(seen);
        let log = seen.left.iter_mut().find(|l| l.starts_with("\"git.log\""));
        let log = log.expect("git was asked");
        let (head, rest) = log.split_once(" \"").unwrap();
        let (one, more) = rest.split_once("\\n").unwrap();
        if one.ends_with(" rev-parse --abbrev-ref HEAD") {
            *log = format!("{head} \"{more}");
        }
    }
    let s = Stage::new("d2-asked");
    let from = repo(&s);
    std::os::unix::fs::symlink("/dev/null", from.join("nothing")).unwrap();
    let within = |c: Case| {
        let at = ",\"cwd\":\"@D/shop\",\"worktree\":\"@D/shop\"";
        stub(set(c, at).tree(&from, "shop"), "none", "")
    };
    let a = |l: &str| draft(&[("Approvals", l)]);
    // a range that publish writes out, for an id of the base is in it
    let based = |c: Case| {
        let own = with(
            "Decisions and do-not-re-raise",
            "- D-5: no jitter — because the tests pin it\n",
        );
        let t = handoff("afk-compact", SID, "2026-10-21T09:00:00+03:00", "", &own);
        let at = format!(
            ",\"cwd\":\"@D/shop\",\"worktree\":\"@D/shop\",\"previous_kind\":\"own\",\"previous_handoff\":\"@D/{BASE}\""
        );
        stub(set(c, &at).file(BASE, t).tree(&from, "shop"), "none", "")
    };
    let ranged = |l: &str| a(l).replace("- D-1: keep 45 s", "- D-3..D-6 settled\n- D-1: keep 45 s");
    let no_talk = |c: Case| c.no_file(&format!("acct/.claude/projects/-x/{SID}.jsonl"));
    let cases = [
        within(call(WROTE, draft(&[]))),
        within(heard(call(WROTE, a(PUSH)), &TALK)),
        // nothing to look for the words in: git is not asked for the approval
        within(call("0 ADVISORY approval-unchecked", a(PUSH))),
        no_talk(within(heard(
            call("0 ADVISORY approval-unchecked", a(PUSH)),
            &TALK,
        ))),
        // a line that moves, a range that is written out, both: the draft is checked again, git is not asked
        within(heard(
            call("0 ADVISORY approval-quote", a(&format!("{PUSH}{MADE_UP}"))),
            &TALK,
        )),
        based(heard(call("0 ADVISORY id-range", ranged(PUSH)), &TALK)),
        based(heard(
            call("0 ADVISORY ", ranged(&format!("{PUSH}{MADE_UP}"))),
            &TALK,
        )),
        // a plugin's turn: the check that puts the standing approval back asks for it once more
        stub(turn("0 ", &format!("{STANDS_CX}{PUSH}"), &TALK), "none", ""),
    ];
    same_but(&s, &cases, early);
}

/// The one handoff a call left.
fn published(seen: &Seen) -> &str {
    let l: Vec<&String> = seen
        .left
        .iter()
        .filter(|l| l.starts_with(&format!("\"{BUCKET}/{STEM}")))
        .collect();
    assert_eq!(l.len(), 1, "{seen:?}");
    l[0]
}

/// The ids a call's handoff names as checked.
fn checked(seen: &Seen) -> String {
    let t = published(seen);
    let l = t.split("approvals_checked: ").nth(1);
    l.map_or(String::new(), |l| l.split("\\n").next().unwrap().into())
}

/// A git call that did not end by itself takes its answer from the approvals that asked for it, and from
/// nothing else. Perl reads such an answer as `nothing there` and may list the approval.
#[test]
fn a_git_that_does_not_answer() {
    let s = Stage::new("d2-lost");
    let dir = s.dir.join("n");
    let topic = "- U-6: approval \"push topic to origin now please\" — action git push origin topic · targets branch topic · once · not yet used\n";
    let main = "- U-8: approval \"push main to origin now please\" — action git push origin main · targets branch main · once · not yet used\n";
    let all = format!("{PUSH}{STANDS}{topic}{main}");
    let mut talk = TALK.to_vec();
    talk.push(("user", "push topic to origin now please"));
    talk.push(("user", "push main to origin now please"));
    // U-5 is carried from the own chain, which asks git nothing
    let c = || {
        let c = heard(call(WROTE, draft(&[("Approvals", &all)])), &talk);
        lends(c, SID, "", &[STANDS])
    };
    let well = run(&s, &dir, &stub(c(), "none", ""), Side::Native);
    assert_eq!(
        (well.code, &checked(&well)[..]),
        (Some(0), "U-4, U-5, U-6, U-8")
    );
    for (on, how, left) in [
        ("symbolic-ref", "slow", "U-5"),
        ("symbolic-ref", "kill", "U-5"),
        ("for-each-ref", "kill", "U-4, U-5"),
        ("--show-toplevel", "kill", "U-4, U-5, U-6"),
        ("--get-regexp", "kill", "U-4, U-5, U-6"),
    ] {
        let c = stub(c(), on, how);
        let n = run(&s, &dir, &c, Side::Native);
        let out = String::from_utf8_lossy(&n.out).into_owned();
        assert_eq!(
            (n.code, &n.err[..]),
            (Some(0), &b""[..]),
            "{on} {how}: {n:?}"
        );
        assert!(out.contains("Wrote handoff to: "), "{on} {how}: {out}");
        assert_eq!(checked(&n), left, "{on} {how}: {out}");
        let lost = 4 - left.split(", ").count();
        let told = out.matches("ADVISORY approval-unchecked").count();
        assert_eq!(told, lost, "{on} {how}: {out}");
        assert!(published(&n).contains("- U-8: approval"), "the line stays");
        assert_eq!(run(&s, &dir, &c, Side::Perl).code, Some(0), "{on} {how}");
    }
    // words nobody typed fail whatever git would say: the line moves, and a second one of its id stands
    let none = "- U-4: approval \"push whatever you like to main today\" — action git push origin main · targets branch main · once · not yet used\n";
    let second = PUSH.replace(
        " · once · not yet used",
        " ; context only, not valid here; re-ask",
    );
    for lines in [none.to_string(), format!("{none}{second}")] {
        let c = heard(call(WROTE, draft(&[("Approvals", &lines)])), &TALK);
        let c = stub(c, "symbolic-ref", "kill");
        for side in [Side::Perl, Side::Native] {
            let n = run(&s, &dir, &c, side);
            let out = String::from_utf8_lossy(&n.out).into_owned();
            assert_eq!(n.code, Some(0), "{side:?}: {n:?}");
            assert!(
                out.contains("ADVISORY approval-quote line "),
                "{side:?}: {out}"
            );
            assert_eq!(checked(&n), "", "{side:?}: {out}");
            assert!(
                published(&n).contains("re-ask before acting: "),
                "{side:?}: {n:?}"
            );
        }
    }
    // a refusal is looked for with git's help: the standing approval it could cover is not put back
    let refusal = "{\"type\":\"assistant\",\"uuid\":\"t1\",\"timestamp\":\"@AT\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"tool_use\",\"id\":\"tu1\",\"name\":\"mcp__a__b\",\"input\":{}}]}}";
    let turn = |rows: &[(&str, &str)]| {
        let c = heard(call(WROTE, draft(&[("Approvals", STANDS_CX)])), rows);
        let c = lends(c, SID, "", &[STANDS]);
        set(
            c,
            &format!(
                ",\"handoff_ht\":\"{HT}\",\"previous_kind\":\"own\",\"previous_handoff\":\"@D/{BASE}\""
            ),
        )
    };
    let quiet = [("user", "hello there"), ("raw", refusal)];
    let n = run(&s, &dir, &turn(&quiet), Side::Native);
    assert_eq!((n.code, &checked(&n)[..]), (Some(0), "U-5"), "{n:?}");
    // a subagent's transcript that cannot be read may hold a refusal
    let shut = format!("acct/.claude/projects/-x/{SID}/subagents/agent-a.jsonl");
    let n = run(&s, &dir, &turn(&quiet).dir(&shut), Side::Native);
    assert_eq!((n.code, &checked(&n)[..]), (Some(0), ""), "{n:?}");
    assert!(published(&n).contains("context only"), "{n:?}");
    // the lint of a handoff the user asked for goes on with what was read, as Perl's
    let l = heard(call(WROTE, draft(&[("Approvals", PUSH)])), &TALK).dir(&shut);
    check(&s, &[l]);
}

/// Not as in Perl: the refusals of the subagents count when the main transcript cannot be read. Perl looks no
/// further then, and an approval carried from the own chain is listed as checked although it was refused.
#[test]
fn a_main_transcript_that_cannot_be_read() {
    let s = Stage::new("d2-shut");
    let dir = s.dir.join("n");
    let refusal = "{\"type\":\"assistant\",\"uuid\":\"t1\",\"timestamp\":\"2026-10-21T13:30:00+03:00\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"tool_use\",\"id\":\"tu1\",\"name\":\"Bash\",\"input\":{\"command\":\"git push origin feat/z\"}}]}}\n\
         {\"type\":\"user\",\"uuid\":\"t2\",\"timestamp\":\"2026-10-21T13:30:01+03:00\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"tu1\",\"is_error\":true,\"content\":\"Permission to use Bash with command git push origin feat/z has been denied.\"}]}}\n";
    let c = heard(call(WROTE, draft(&[("Approvals", PUSH)])), &TALK);
    let c = lends(c, SID, "", &[PUSH]).file(
        format!("acct/.claude/projects/-x/{SID}/subagents/agent-a.jsonl"),
        refusal,
    );
    let refused = |n: &Seen| {
        assert_eq!(n.code, Some(3), "{n:?}");
        let out = String::from_utf8_lossy(&n.out).into_owned();
        assert!(out.starts_with("LINT approval-denied line "), "{out}");
    };
    // while it can be read both refuse
    check(&s, &[c.clone().wants("3 LINT approval-denied line ")]);
    let shut = c.mode(&format!("acct/.claude/projects/-x/{SID}.jsonl"), 0);
    refused(&run(&s, &dir, &shut, Side::Native));
    let perl = run(&s, &dir, &shut, Side::Perl);
    assert_eq!((perl.code, &checked(&perl)[..]), (Some(0), "U-4"));
}

/// `measure <handoff>` lists an approval that rests on a lost answer as unchecked, and the others as before.
#[test]
fn a_git_that_does_not_answer_for_a_handoff() {
    let s = Stage::new("d2-lost-lends");
    let dir = s.dir.join("n");
    let send = "- U-9: approval \"send the weekly report\" — action send the weekly report · targets report · once · not yet used\n";
    let path = format!("@D/{BASE}");
    let measure = heard(
        case("0 Measured facts", &["measure", &path, "--sid", SID]),
        &TALK,
    );
    let c = || lends(measure.clone(), SID, "", &[PUSH, send]);
    let said = |c: &Case| {
        let n = run(&s, &dir, c, Side::Native);
        assert_eq!(n.code, Some(0), "{n:?}");
        String::from_utf8_lossy(&n.out).into_owned()
    };
    let well = said(&stub(c(), "none", ""));
    assert!(well.contains("Approvals (checked): U-4 "), "{well}");
    for (on, how) in [("symbolic-ref", "slow"), ("symbolic-ref", "kill")] {
        let out = said(&stub(c(), on, how));
        assert!(
            out.contains("Approvals (checked): U-9 "),
            "{on} {how}: {out}"
        );
        assert!(
            out.contains("Approvals (unchecked, re-ask): U-4 (git gave no answer)"),
            "{on} {how}: {out}"
        );
    }
    // a used approval is not offered again, and a gate that is seen without git is told as one: as in Perl
    let used = PUSH.replace("not yet used", "used 2026-10-21 13:30 +0300");
    let forced = "- U-7: approval \"force push feat/w to origin\" — action git push --force origin feat/w · targets branch feat/w · once · not yet used\n";
    let c = lends(measure.clone(), SID, "", &[&used, forced]);
    for (on, how) in [("none", ""), ("symbolic-ref", "kill")] {
        let c = stub(c.clone(), on, how);
        let n = said(&c);
        let p = run(&s, &dir, &c, Side::Perl);
        assert_eq!(n, String::from_utf8_lossy(&p.out), "{on} {how}");
        assert!(!n.contains("U-4"), "{on} {how}: {n}");
        assert!(
            n.contains("Approvals (gate, re-ask): U-7 "),
            "{on} {how}: {n}"
        );
    }
}

/// A folder whose name is not ASCII: Perl holds it as characters here (as bytes in `measure --copy`,
/// tests/approvals.rs), so a file in it is a file and no branch, and the push of it asks.
#[test]
fn a_folder_whose_name_is_not_ascii() {
    let s = Stage::new("d2-folder");
    let ask = "- U-3: approval \"push it\" — action push docs/guide · targets docs/guide @ new · once · not yet used\n";
    let talk = [
        ("user", "hello there"),
        ("assistant", "Shall I push it?"),
        ("user", "push it"),
    ];
    let at = |c: Case, file: bool| {
        let c = c.within("caf\u{e9}");
        if file {
            c.file("caf\u{e9}/docs/guide", "x")
        } else {
            c
        }
    };
    let new = |w: &str| heard(call(w, draft(&[("Approvals", ask)])), &talk);
    let path = format!("@D/{BASE}");
    let measure = || {
        let c = case("0 Measured facts", &["measure", &path, "--sid", SID]);
        lends(heard(c, &talk), SID, "", &[ask])
    };
    let cases = [
        at(new("0 ADVISORY approval-quote"), true),
        at(new("0 Wrote handoff to: "), false),
        at(measure().holds("Approvals (gate, re-ask): U-3"), true),
        at(measure().holds("Approvals (checked): U-3"), false),
    ];
    check(&s, &cases);
}

/// A draft that is no UTF-8 stays bytes, and each of its lines that is one is measured in characters.
#[test]
fn a_draft_of_odd_bytes_is_measured_by_the_line() {
    let s = Stage::new("d2-bytes");
    let odd = |t: String| {
        let at = t.find("retry window\" — scope").unwrap();
        [&t.as_bytes()[..at], b"\xff", &t.as_bytes()[at..]].concat()
    };
    let own = format!("- x{}\n", " — y".repeat(190));
    let volatile = format!(
        "- Volatile: /v/{} — missing at 2026-10-21 14:05 +0300\n",
        "x".repeat(900)
    );
    let case = |evidence: &str| {
        call(
            "3 LINT step1-mismatch",
            odd(draft(&[("Evidence", evidence)]).replace("\" — scope", " retry window\" — scope")),
        )
    };
    check(&s, &[case(&own), case(&volatile)]);
}

/// `settings.json` of a stage whose own `settings` are no object is not begin's: the call is Perl's.
#[test]
fn a_stage_whose_settings_are_no_object() {
    let s = Stage::new("d2-stage");
    let with = |w: &str, v: &str| set(call(w, draft(&[])), &format!(",\"settings\":{v}"));
    let dies = "70 publish: Not a HASH reference";
    let text = "70 publish: Can't use string (\"";
    let perls = [
        with(dies, "[]").handed(),
        with(dies, "[1]").handed(),
        with(text, "\"x\"").handed(),
        with(text, "true").handed(),
        with(text, "7").handed(),
        with(WROTE, "0").handed(),
        with(WROTE, "\"\"").handed(),
    ];
    for c in &perls {
        pair::hands_over(&s, &s.dir.join("alone"), c);
    }
    let natives = [with(WROTE, "null"), with(WROTE, "{}")];
    let cases = [&perls[..], &natives].concat();
    same_but(&s, &cases, |seen| {
        mask(seen);
        let t = String::from_utf8_lossy(&seen.err).into_owned();
        if let Some((head, tail)) = t.split_once(" at /")
            && tail.contains("/helper/")
        {
            seen.err = format!("{head}\n").into_bytes();
        }
    });
}

/// One stage published twice at once, by Perl and by this helper.
#[test]
fn two_publishes_of_one_stage() {
    let s = Stage::new("d2-twice");
    let turn = || set(call("", draft(&[])), &format!(",\"handoff_ht\":\"{HT}\""));
    let mut met = 0;
    for i in 0..12 {
        let first = [Side::Native, Side::Perl][i % 2];
        let c = if i < 8 { turn() } else { call("", draft(&[])) };
        let (both, left) = at_once(&s, &s.dir.join("t"), &c, first);
        let codes = [both[0].status.code(), both[1].status.code()];
        let wrote = codes.iter().filter(|c| **c == Some(0)).count();
        let made: Vec<&String> = left
            .iter()
            .filter(|l| l.starts_with(&format!("\"{BUCKET}/{STEM}")))
            .collect();
        let why = format!("round {i}: {both:?}\n{made:#?}");
        // a handoff turn has one handoff; without one each writer that got through has a file of its own
        assert_eq!(made.len(), wrote, "{why}");
        assert!(wrote == 1 || wrote == 2 && i >= 8, "{why}");
        for l in &made {
            assert!(
                l.contains(&format!("n={NONCE}\u{27eb}\\n\"")),
                "whole: {why}"
            );
        }
        let hidden = left.iter().any(|l| l.contains(".md.publish-"));
        assert!(!hidden, "a temp file is left: {why}");
        for o in &both {
            let t = [&o.stdout[..], &o.stderr[..]].concat();
            let t = String::from_utf8_lossy(&t).into_owned();
            let known = [
                "Wrote handoff to: ",
                "REFUSED: handoff-exists ",
                "REFUSED: already-published",
            ];
            assert!(known.iter().any(|k| t.contains(k)), "{why}");
            met += usize::from(t.contains("handoff-exists"));
        }
    }
    println!("{met} met at the claim");
}

// ------------------------------------------------------------------ the case files' drafts

/// The next JSON string at the start of a text that begins behind its opening quote.
fn unescaped(t: &str) -> String {
    let mut out = String::new();
    let mut it = t.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => break,
            '\\' => match it.next().unwrap() {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    let h: String = it.by_ref().take(4).collect();
                    let c = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32);
                    out.push(c.unwrap_or('?'));
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    out
}

/// Every draft the skills' case files write.
fn drafts() -> Vec<String> {
    let dir = pair::repo().join("tests/helper/cases/skills");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path().join("case.json"))
        .collect();
    files.sort();
    let mut out: Vec<String> = Vec::new();
    for f in files {
        let t = std::fs::read_to_string(f).unwrap_or_default();
        for (i, _) in t.match_indices("/body.md\",") {
            let Some(c) = t[i..].split_once("\"content\": \"") else {
                continue;
            };
            let d = unescaped(c.1);
            let d = d
                .replace("$TMP", "@D/w")
                .replace("$HOME", "@D/acct")
                .replace("$SID", SID);
            if !out.contains(&d) {
                out.push(d);
            }
        }
    }
    out
}

#[test]
fn the_drafts_of_the_case_files() {
    let s = Stage::new("d2-corpus");
    let all = drafts();
    assert!(all.len() > 90, "{} drafts", all.len());
    let any = |d: &String| {
        let mut c = heard(call("", d), &TALK);
        c = c.file(format!("{STAGE}/ledger.md"), "- D-31: more\n- Q-12 x\n");
        own_base(
            c,
            "",
            "- D-2: no jitter — because the tests pin the delays (agent)\n- X-3: a cache\n",
        )
    };
    let cases: Vec<Case> = all.iter().map(any).collect();
    check(&s, &cases);
}
