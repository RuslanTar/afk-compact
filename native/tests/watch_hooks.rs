//! The watcher's reading half against its Perl twin: the pure functions (a summary's shape, its ledger, a
//! spec's lists, a command's pushes) over made texts; the rows of the two compaction hooks and the
//! transcript sweep beside a run of the watcher's own cases, call by call.
#![cfg(unix)]

mod common;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

// ------------------------------------------------------------------ JSON for the lines

fn q(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

fn list(l: &[&str]) -> String {
    let l: Vec<String> = l.iter().map(|s| q(s)).collect();
    format!("[{}]", l.join(","))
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

fn unb64(s: &str) -> Vec<u8> {
    let v = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut out = Vec::new();
    let (mut n, mut bits) = (0_u32, 0);
    for c in s.bytes().filter(|c| *c != b'=') {
        n = (n << 6) | u32::from(v(c));
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
            n &= (1 << bits) - 1;
        }
    }
    out
}

// ------------------------------------------------------------------ the pure functions

fn lines_through(mut c: Command, input: &str) -> Vec<String> {
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.as_bytes().to_vec();
    let feed = std::thread::spawn(move || stdin.write_all(&data).unwrap());
    let o = child.wait_with_output().unwrap();
    feed.join().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    out.lines().map(String::from).collect()
}

fn native(input: &str) -> Vec<String> {
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "watch_call", "--root", "/"]);
    c.env("STORE_TEST_MODE", "1");
    let answer = |l: String| match l.split_once("\"out\":{\"$b64\":\"") {
        Some((_, r)) => {
            let b = unb64(r.split('"').next().unwrap());
            String::from_utf8_lossy(&b).into_owned()
        }
        None => l,
    };
    lines_through(c, input).into_iter().map(answer).collect()
}

fn perl(input: &str) -> Vec<String> {
    let mut c = Command::new("perl");
    c.arg(repo().join("native/tests/common/watch_pure.pl"));
    c.arg(repo().join("plugin/helper/lib"));
    lines_through(c, input)
}

fn input(c: &str) -> String {
    format!(
        "{{\"id\":1,\"in\":{{\"$b64\":\"{}\"}}}}\n",
        b64(c.as_bytes())
    )
}

/// Every call must have the same answer on both sides.
fn same(calls: &[String]) {
    let all: String = calls.iter().map(|c| input(c)).collect();
    let (n, p) = (native(&all), perl(&all));
    assert_eq!((n.len(), p.len()), (calls.len(), calls.len()));
    let mut bad = Vec::new();
    for ((c, n), p) in calls.iter().zip(n).zip(p) {
        if n != p {
            // without the spec, which is long
            let c = c.split(",\"spec\":").next().unwrap_or(c);
            bad.push(format!("{c}\n    native {n}\n    perl   {p}"));
        }
    }
    let first = bad[..bad.len().min(6)].join("\n");
    assert!(
        bad.is_empty(),
        "{} of {} differ\n{first}",
        bad.len(),
        calls.len()
    );
}

fn spec() -> String {
    std::fs::read_to_string(repo().join("plugin/assets/handoff-spec.json")).unwrap()
}

/// One call with this spec.
fn call(name: &str, fields: &str, spec: &str) -> String {
    format!("{{\"fn\":\"{name}\",{fields},\"spec\":{spec}}}")
}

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

const TIMES: &[&str] = &[
    "2026-10-21 14:05 +0300",
    "2026-10-21 14:05",
    "2026-10-21T14:05:12Z",
    "2026-10-21T14:05:12.5+03:00",
    "2026-10-21 14:05 +03:00",
    "10-21 14:05",
    "14:05",
    "14:051",
    "9:05",
    "2 pm",
    "2026-10-20 23:59 -0100",
    "by hand",
    "",
];
const IDS: &[&str] = &[
    "U-1",
    "U-2",
    "U-3",
    "U-07",
    "D-1",
    "D-2",
    "X-9",
    "Q-4",
    "U-12345678901234567890123",
    "B-1",
    "U-1 to U-3",
    "U-1..3",
    "U-1\u{2026}U-4",
    "U-6\u{2013}7",
    "D-3 \u{2013} D-5",
    "D-3 \u{2013} 5 retries",
    "U-1, U-2",
    "U-1/U-2",
    "U-1 and D-2",
    "U-2 & X-9",
    "U-1_a",
];
const SEPS: &[&str] = &[
    ": ",
    " \u{2014} ",
    ". ",
    ") ",
    " - ",
    " ",
    ":",
    "; ",
    " \u{b7} ",
    "|",
];
const WORDS: &[&str] = &[
    "keep the tests",
    "Keep  THE\ttests",
    "unchanged; see handoff",
    "unchanged",
    "full text in x.md",
    "see the handoff",
    "\"unchanged\" said",
    "\u{201c}unchanged\u{201d} he said",
    "ask: x",
    "approval \"go\"",
    "rejected",
    "x because y",
    "caf\u{e9} \u{1f600}",
    "D-1 settled; full text in a.md",
    "U-2: done",
    "",
    "because of it unchanged",
    "[verified by hand]",
    "\u{a0}odd\u{a0}",
    "/tmp/a/b",
    "re-check it",
];
const LINES: &[&str] = &[
    "2026-10-21 14:05:01 ERROR x",
    "```",
    "/Users/a/b",
    "    at x (a.js:10)",
    "1 + 2 = 3",
    "0123456789abcdef",
    "Step 1: run it \u{2014} for now | proposed ",
    "Step 1: run it | proposed",
    "1. run it now",
    "[INFO] x",
    "+3 more: B-1, B-2",
    "- B-1 abc \u{b7} running",
    "Nothing in flight as of the last message (not checked)",
    "x (/tmp/y",
    "a \u{d7} 3",
    "2 \u{d7} 3 = 6",
];

fn stamp(r: &mut Rand) -> String {
    let t = r.of(TIMES);
    match r.below(9) {
        0 => format!("checked {t}"),
        1 => format!("[verified {t}]"),
        2 => format!("[verified {t}: by hand and by a long text that goes on and on]"),
        3 => format!("({t})"),
        4 => format!("( Checked {t} )"),
        5 => format!("[checked {t}]"),
        6 => t.into(),
        7 => format!("[ VERIFIED {t} "),
        _ => String::new(),
    }
}

fn line(r: &mut Rand) -> String {
    let bullet = r.of(&["- ", "* ", "", "  - ", "-", "\t"]);
    match r.below(12) {
        0 => format!("{bullet}Superseded: {} by {}", r.of(IDS), r.of(IDS)),
        1 => {
            let id = r.of(&["D-1", "X-9, D-2", "U-1"]);
            format!("{bullet}{id} settled; full text in /a/b.md")
        }
        2 => format!("{bullet}{}", r.of(WORDS)),
        3 => r.of(LINES).into(),
        _ => {
            let mut s = format!("{bullet}{}{}{}", r.of(IDS), r.of(SEPS), r.of(WORDS));
            for _ in 0..r.below(3) {
                s += r.of(&[" ", ", ", " \u{2014} ", "; ", " \u{b7} ", ""]);
                s += &stamp(r);
            }
            s
        }
    }
}

const MAIN: &[&str] = &[
    "## Resume here",
    "## User constraints",
    "## Approvals",
    "## Decisions and do-not-re-raise",
    "## In flight",
    "## Live state",
    "## Open questions",
    "## Location",
    "## Work done and findings",
    "## Evidence",
    "## Next steps",
];
const SUB: &[&str] = &[
    "## Task as assigned",
    "## Report",
    "## Done",
    "## Findings",
    "## Next action",
];

fn body(r: &mut Rand, main: bool) -> String {
    let mut l = Vec::new();
    if r.below(4) > 0 {
        let word = r.of(&["working", "re-working", "none", "done"]);
        l.push(format!("# Port [{word}]"));
    }
    for h in if main { MAIN } else { SUB } {
        if r.below(6) == 0 {
            continue;
        }
        l.push(match r.below(8) {
            0 => format!("{h} 12"),
            1 => "## Other".into(),
            2 => format!("#{h}"),
            _ => h.to_string(),
        });
        for _ in 0..r.below(6) {
            l.push(line(r));
        }
    }
    l.join("\n") + r.of(&["", "\n", "\n\n"])
}

#[test]
fn shapes_of_made_summaries() {
    let spec = spec();
    let mut r = Rand(0x5eed_1234_abcd);
    let mut calls = Vec::new();
    for i in 0..500 {
        let main = i % 4 != 0;
        let prev = if i % 5 == 0 {
            "null".into()
        } else {
            q(&body(&mut r, main))
        };
        let fields = format!(
            "\"body\":{},\"prev\":{prev},\"is_main\":{},\"measured\":{},\"stamps\":{},\
             \"printed\":{},\"day\":{}",
            q(&body(&mut r, main)),
            u8::from(main),
            r.below(2),
            list(&[r.of(TIMES), r.of(TIMES)]),
            list(&[r.of(&["2026-10-21 14:05 +0300", "x", "2026-10-20 23:59 -0100"])]),
            r.of(&["\"2026-10-21\"", "null", "\"2026-10-20\""]),
        );
        calls.push(call("metrics", &fields, &spec));
    }
    same(&calls);
}

#[test]
fn entries_stamps_and_copies() {
    let spec = spec();
    let mut r = Rand(0x1357_9bdf);
    let mut calls = Vec::new();
    const HEADS: [&str; 5] = [
        "Measured facts (2026-10-21 14:05 +0300):",
        "Measured facts (2026-10-21T14:05:12.345+03:00):",
        "Measured facts (2026-10-21T14:05Z):",
        "",
        "at 14:05",
    ];
    for i in 0..60 {
        let l: Vec<String> = (0..20).map(|_| line(&mut r)).collect();
        let l: Vec<&str> = l.iter().map(String::as_str).collect();
        calls.push(call("norm", &format!("\"lines\":{}", list(&l)), &spec));
        let (a, b, c) = (stamp(&mut r), stamp(&mut r), stamp(&mut r));
        let block = q(&format!("{}\n{a}\n{b} x {c}", HEADS[i % 5]));
        calls.push(call("measured_stamps", &format!("\"block\":{block}"), &spec));
        let (n, a, b) = (r.below(4), r.of(IDS), r.of(IDS));
        let note = format!("{n} lines ({a}, {b}, 0a1b2c3d:D-1); sha256 U-3");
        let front = match r.below(6) {
            0 => format!("---\nkind: x\nledger_carried: {note}\n---\n"),
            1 => format!("---\nledger_carried: \"{note}\"\nsummary_text: not saved\n---\n"),
            2 => "---\nsummary_text: \"not saved\"\n---\n".into(),
            3 => format!("---\nledger_carried: {note}\n"),
            4 => String::new(),
            _ => format!("---\nledger_carried: {note}\n---\n\n"),
        };
        let text = front
            + &body(&mut r, true)
            + "\n## Decisions and do-not-re-raise\n- [from 0a1b2c3d \u{b7} D-1 \u{b7} x] D-1: a\n- U-3: b";
        calls.push(call("copy_text", &format!("\"text\":{}", q(&text)), &spec));
    }
    for block in ["null", "\"\"", "[1]", "17", "{}"] {
        calls.push(call("measured_stamps", &format!("\"block\":{block}"), &spec));
    }
    same(&calls);
}

#[test]
fn headers_and_specs() {
    let shipped = spec();
    let mut calls = Vec::new();
    for t in [
        "",
        "plain",
        "\u{27ea}{b} v1 n=0123abcd s=main\u{27eb}",
        "x \u{27ea}{b} v1 n=0123abcd s=sub\u{27eb} y",
        "\u{27ea}{b} v1 n=0123abcd\u{27eb}",
        "\u{27ea}/{b} n=0123abcd\u{27eb}",
        "\u{27ea}other v1\u{27eb}",
        "\u{27ea}open\nclose\u{27eb}",
        "\u{27eb}\u{27ea}",
        "\u{27ea}{b} v1 n=0123abcd s=main\u{27eb}\u{27ea}x\u{27eb}",
        " \u{27ea}/{b} n=0123abcd\u{27eb}",
    ] {
        let t = t.replace("{b}", "afk-compact");
        calls.push(call("foreign", &format!("\"text\":{}", q(&t)), &shipped));
    }
    let odd = r###"{"sections_main":["## A b c d",{"literal":"# X-1"},{"heading":"## 0"},{"text":"__"},{"x":1},null,7],
        "none_forms_compaction":{"b":["x"],"a":"y","c":null},"section_ids":"one","status_words":{},
        "ok_verdicts":["ok","NO","a-b",null,["x"]],"healthy_verdicts":["NO"],
        "clutter_classes":{"b":"x","a":"^y","c":["z"]},
        "outward_classes":[["p","q"],["r"],{"class":"c","pattern":"d"},{"rule":"e","regex":"("}],
        "secret_rules":{"rules":[{"id":"a","class":"hard"},{"id":"b"},{"class":"x"},3]},"alert_texts":{"A-01":["x"]}}"###;
    for s in [&shipped, odd, "{}"] {
        calls.push(call("spec", "\"x\":1", s));
    }
    same(&calls);
}

/// Command lines that push, or only say so.
const COMMANDS: &[&str] = &[
    "",
    "git",
    "git push",
    "push main",
    "git push origin main",
    "git push origin HEAD:main",
    "git push origin +main",
    "git push origin :main",
    "git push origin a:b:main",
    "git push origin x:refs/heads/MAIN",
    "git push origin main}",
    "git push --all",
    "git push --mir",
    "git push origin \"*\"",
    "git push -o x origin main",
    "git push origin 'ma'in",
    "git push origin ma\\in",
    "GIT push origin main",
    "git -C /x push origin main",
    "git push origin feature; git push origin release/1",
    "git push origin feature && echo push main",
    "git push origin main\ngit push upstream master",
    "git push origin main > /tmp/log 2>&1",
    "git commit -m 'push it' && git push origin main",
    "cd /w && git push origin main",
    "cd /other && git push origin main",
    "cd /w/ ; git push -u origin main topic",
    "rtk proxy git push origin main",
    "timeout 60 git push origin main",
    "GIT_DIR=x git push origin main",
    "export GIT_SSH=x; git push origin main",
    "git remote add o u; git push o main",
    "git push fork main:prod",
    "sh -c 'git push origin main'",
    "eval git push origin main",
    "(git push origin main)",
    "git push origin v0",
    "git push origin live/a/x1",
    "git push origin team-a rel/9",
    "git push origin caf\u{e9}",
    "git log | grep push main",
];

#[test]
fn pushes() {
    let shipped = spec();
    let mut calls = Vec::new();
    for cmd in COMMANDS {
        for user in ["", "rel/*, v[0-9]", "live**/x*, team-*", "caf\u{e9}"] {
            for cwd in ["\"/w\"", "null"] {
                let f = format!("\"cmd\":{},\"cwd\":{cwd},\"user\":{}", q(cmd), q(user));
                calls.push(call("push", &f, &shipped));
            }
        }
    }
    same(&calls);
}

#[test]
fn a_difference_is_found() {
    let spec = spec();
    let of = |b: &str| {
        let f = format!("\"body\":{},\"is_main\":1", q(b));
        input(&call("metrics", &f, &spec))
    };
    let (a, b) = (of("- U-1: a"), of("- U-1: a\n- U-2: b"));
    assert_ne!(native(&a), perl(&b));
    assert_eq!(native(&a), perl(&a));
}

// ------------------------------------------------------------------ beside the watcher's cases

/// Runs the watcher's cases whose place among them is `part` of four, the native helper beside Perl at every
/// ported call (common/watch_twin.pm); the calls that were compared, by name.
fn beside_the_cases(part: usize) -> Vec<String> {
    let cases = repo().join("tests/helper/cases/watch");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cases)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("case.pl").is_file())
        .collect();
    names.sort();
    let dir = common::fresh_dir("wcases");
    let log = dir.join("calls");
    let o = Command::new("perl")
        .arg("-I")
        .arg(repo().join("native/tests/common"))
        .arg("-Mwatch_twin")
        .arg(cases.join("_driver/run-watch.pl"))
        .args(names.iter().skip(part).step_by(4))
        .env("WATCH_TWIN_BIN", env!("CARGO_BIN_EXE_store"))
        .env("WATCH_TWIN_OUT", &log)
        .output()
        .unwrap();
    let said = std::fs::read(&log).unwrap_or_default();
    let said = String::from_utf8_lossy(&said).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(out.contains("# watch cases:"), "{out}");
    let bad: Vec<&str> = said.split_inclusive('\n').collect();
    let at = bad.iter().position(|l| l.starts_with("DIFF"));
    let at = at.map(|i| bad[i..bad.len().min(i + 3)].concat());
    assert_eq!(at, None);
    let calls = said.lines().filter_map(|l| l.strip_prefix("same "));
    calls.map(String::from).collect()
}

fn all_kinds(calls: &[String]) {
    for k in ["post_compact", "sweep"] {
        let n = calls.iter().filter(|c| *c == k).count();
        assert!(n >= 10, "{k}: {n}");
    }
}

#[test]
fn beside_the_watch_cases_1() {
    all_kinds(&beside_the_cases(0));
}

#[test]
fn beside_the_watch_cases_2() {
    all_kinds(&beside_the_cases(1));
}

#[test]
fn beside_the_watch_cases_3() {
    all_kinds(&beside_the_cases(2));
}

#[test]
fn beside_the_watch_cases_4() {
    all_kinds(&beside_the_cases(3));
}
