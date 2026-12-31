//! The watcher's reading half against its Perl twin: the pure functions (a summary's shape, its ledger, a
//! spec's lists, a command's pushes) over made texts; the rows of the two compaction hooks and the
//! transcript sweep beside a run of the watcher's own cases, call by call; and the three in a whole run
//! context, by the files they leave.
#![cfg(unix)]

mod common;
#[path = "common/twin.rs"]
mod twin;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use twin::{Case, Ran, SID, Step, Who, World, all_same, repo, text};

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
    for i in 0..200 {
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
        calls.push(call(
            "measured_stamps",
            &format!("\"block\":{block}"),
            &spec,
        ));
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
        calls.push(call(
            "measured_stamps",
            &format!("\"block\":{block}"),
            &spec,
        ));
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
        // the driver's guard reads its folder
        .current_dir(repo())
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

// ------------------------------------------------------------------ in a run context

/// Stands in the stage for a command: one JSON line in, the event, no line out.
const DRIVER: &str = r#"use strict; use warnings;
package cmd_drive;
require watchcall;
my $in = do { local $/; <STDIN> };
my $j = jsonc::decode($in)->{in};
rc::init(sid => $j->{sid}, flags => { handoff_root => $j->{root} });
if ($j->{event} ne 'sweep') {
    watchcall::call('watch.on_hook', sub { watch::on_hook($j->{event}, $j->{payload}, watchcall::ctx($j->{event}, $j->{given})) });
    exit 0;
}
require watch;
require watch::sweep;
my $ctx = watch::_prepare(watchcall::ctx('Stop', {}), $j->{payload});
watch::ctx::init($ctx);
watch::sweep::finish(watch::sweep::run($ctx, watch::io::mono() + 600));
exit 0;
"#;

fn world(tag: &str) -> World {
    let w = World::new(tag);
    std::fs::write(w.stage().join("helper/cmd/ident.pl"), DRIVER).unwrap();
    w
}

/// Perl's side, then the native one, whose answer line is checked and taken out.
fn both(w: &World, c: &Case) -> (Ran, Ran) {
    let with = |args: &[&str]| {
        let mut c = c.clone();
        for s in &mut c.steps {
            s.args = args.iter().map(|a| a.to_string()).collect();
        }
        c
    };
    let mut p = w.run(Who::Perl, &with(&["ident"]));
    let args = ["__test", "watch_step", "--root", "/"];
    let mut c = with(&args);
    for s in &mut c.steps {
        // the native side reads the same object as bytes, so a value keeps its form
        let line = String::from_utf8(s.stdin.clone()).unwrap();
        let (_, v) = line.split_once("\"in\":").unwrap();
        s.stdin = input(v.trim_end().strip_suffix('}').unwrap()).into_bytes();
    }
    let mut n = w.run(Who::Native, &c);
    for ((_, out, _), _) in &mut n {
        let line = String::from_utf8_lossy(out).into_owned();
        assert_eq!(line, "{\"id\":1,\"out\":null}\n", "{}", c.name);
        out.clear();
    }
    for (_, data) in p
        .iter_mut()
        .chain(&mut n)
        .flat_map(|(_, l)| l.iter_mut())
        .filter_map(inode)
    {
        *data = without_inode(data);
    }
    (p, n)
}

fn inode(f: &mut (PathBuf, u32, Option<Vec<u8>>)) -> Option<(&mut PathBuf, &mut Vec<u8>)> {
    Some((&mut f.0, f.2.as_mut()?))
}

/// The files are made anew for each side, so a transcript has another inode there. That the number is the right
/// one shows in a second run, which goes on from the first, and beside the watcher's cases, where both sides read
/// one file.
fn without_inode(data: &[u8]) -> Vec<u8> {
    const KEY: &[u8] = b"\"inode\":";
    let Some(at) = data.windows(KEY.len()).position(|w| w == KEY) else {
        return data.to_vec();
    };
    let from = at + KEY.len();
    let n = data[from..].iter().take_while(|c| c.is_ascii_digit());
    [&data[..from], b"0", &data[from + n.count()..]].concat()
}

/// One event with these payload fields and this `given`.
fn event(w: &World, ev: &str, payload: &str, given: &str) -> Step {
    let (root, t) = (w.at("w"), w.at(&format!("x/{SID}.jsonl")));
    let line = format!(
        "{{\"id\":1,\"in\":{{\"sid\":\"{SID}\",\"root\":\"{root}\",\"event\":\"{ev}\",\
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

/// A token of a form the shipped rules know, put together here so that no file holds one.
fn secret() -> String {
    format!("ghp{}{}", "_", "A1b2C3d4E5f6".repeat(3))
}

fn summary(marker: bool) -> String {
    let brand = "afk-compact";
    let (open, close) = if marker {
        (
            format!("\u{27ea}{brand} v1 n=0123abcd s=main\u{27eb}\n"),
            format!("\n\u{27ea}/{brand} n=0123abcd\u{27eb}"),
        )
    } else {
        (String::new(), String::new())
    };
    format!(
        "{open}# Port \u{2014} [working]\n## Resume here\nStep 1: go\n## User constraints\n\
         - U-1: keep caf\u{e9} checked 14:05\n## Next steps\n1. go{close}"
    )
}

#[test]
fn hooks_in_a_run_context() {
    let w = world("whooks");
    let sum = |s: &str| format!(",\"trigger\":\"auto\",\"compact_summary\":{}", q(s));
    let post = |s: &str, given: &str| event(&w, "PostCompact", &sum(s), given);
    let pre = |ci: &str, given: &str| {
        let p = format!(",\"trigger\":\"manual\",\"custom_instructions\":{ci}");
        event(&w, "PreCompact", &p, given)
    };
    let with_env = |mut s: Step, k: &'static str, v: &str| {
        s.env.push((k, v.into()));
        s
    };
    const ON: &str = "CLAUDE_PLUGIN_OPTION_WATCHER";
    let own = "\"\u{27ea}afk-compact v1 n=0123abcd s=main\u{27eb} \u{27ea}x\u{27eb}\"";
    let row = |ev: &str, more: &str| {
        format!("{{\"ts\":\"2026-10-21T14:00:00.000+03:00\",\"ev\":\"{ev}\"{more}}}\n")
    };
    let copy = row(
        "copy",
        ",\"result\":\"saved\",\"slot\":\"main\",\"nonce\":\"99999999\",\"id6\":\"aabbcc\",\"rel_path\":\"a/old.md\"",
    ) + &row(
        "copy_attributed",
        ",\"id6\":\"aabbcc\",\"rel_path\":\"a/new.md\"",
    );
    let saved = "---\nkind: x\nledger_carried: 1 line (D-3); sha256 00\n---\n\
        ## User constraints\n- U-1: keep caf\u{e9}\n- U-2: old\n## Decisions and do-not-re-raise\n\
        - [from 0a1b2c3d \u{b7} D-3 \u{b7} x] D-3: a because b\n";
    let dispatch = "{\"nonce\":\"0123abcd\",\"actor\":\"main\",\"tags\":[\"measured\"]}";
    let checkpoint = "{\"measured_block\":\"Measured facts (2026-10-21 14:05 +0300):\\nx 14:05\"}";
    let known = "{\"detect\":{\"scan\":{\"nonce\":\"0123abcd\",\"scope\":\"main\",\"normalized\":\"# caf\u{e9} [working]\\n- U-1: a\"},\"verdict\":\"ok\"}}";
    let native = "{\"detect\":{\"scan\":{\"native\":1,\"normalized\":\"caf\u{e9}\"},\"verdict\":\"native\",\"rec_nonce\":\"0123abcd\"}}";
    let stage = format!("w/repo/b/.staging/{}-0123abcd", &SID[..8]);
    let all = [
        Case::new("instructions of ours").step(pre(own, "{}")),
        Case::new("core's reading").step(pre(
            own,
            "{\"instructions\":{\"found\":0},\"rec_nonce\":\"0123abcd\"}",
        )),
        Case::new("no instructions").step(pre("null", "{}")),
        Case::new("instructions that are a list").step(pre("[1]", "{}")),
        Case::new("not read by core, marked").step(post(&summary(true), "{}")),
        Case::new("not read by core, plain, twice")
            .step(post(&summary(false), "{}"))
            .step(post(&summary(false), "{}")),
        Case::new("a secret").step(post(&format!("x {} y", secret()), "{}")),
        Case::new("an empty summary").step(post("", "{}")),
        Case::new("read by core")
            .file(&at("/dispatch/0123abcd.json"), dispatch)
            .file(&at("/checkpoint/0123abcd.json"), checkpoint)
            .step(post(&summary(true), known)),
        Case::new("a subagent's")
            .file(
                &at("/dispatch/0123abcd.json"),
                dispatch.replace("\"main\"", "\"a1\",\"agent_id\":\"a1\""),
            )
            .step(post(&summary(true), known)),
        Case::new("a damaged record")
            .file(&at("/dispatch/0123abcd.json"), "{")
            .step(post(&summary(true), known)),
        Case::new("Claude Code's own form")
            .file(&at("/dispatch/0123abcd.json"), dispatch)
            .step(post("caf\u{e9}", native)),
        Case::new("a saved copy before it")
            .file(&at(".classic.jsonl"), &copy)
            .file("w/a/new.md", saved)
            .step(post(&summary(true), known)),
        Case::new("a saved copy that is gone")
            .file(&at(".classic.jsonl"), &copy)
            .step(post(&summary(true), known)),
        Case::new("a copy path that climbs out")
            .file(
                &at(".classic.jsonl"),
                copy.replace("a/new.md", "../x/new.md"),
            )
            .file("x/new.md", saved)
            .step(post(&summary(true), known)),
        Case::new("printed times")
            .file(&at("/stamps.log"), "2026\t2026-10-21 14:05 +0300\nno tab\n")
            .file(
                &format!("{stage}/settings.json"),
                format!("{{\"session_id\":\"{SID}\",\"checked_at\":\"2026-10-21 09:00 +0300\"}}"),
            )
            .step(post(
                &(summary(true) + "\n- U-4: x checked 09:00\n- U-5: y checked 08:00"),
                "{}",
            )),
        Case::new("the watcher off").step(with_env(post("x", "{}"), ON, "false")),
        Case::new("no known word").step(with_env(post("x", "{}"), ON, "shadow2")),
        Case::new("a root in git")
            .dir("w/.git")
            .step(post("x", "{}")),
        Case::new("no fingerprints folder")
            .file("w/.watch/fingerprints", "a file")
            .step(post("x", "{}")),
    ];
    let p = all_same(&all, |c| both(&w, c));
    // the cases do what their names say
    let after = |i: usize| text(&p[i].last().unwrap().1, ".classic.jsonl");
    assert!(after(0).contains("\"ci_nonce\":\"0123abcd\""));
    assert!(after(4).contains("\"verdict\":\"ok"));
    assert!(after(5).contains("\"arm_new\":true") && after(5).contains("\"arm_new\":false"));
    assert!(after(6).contains("\"secret_hits\":[\"github-token\"]"));
    assert!(after(8).contains("\"measured_stamp\":\"2026-10-21 14:05 +0300\""));
    assert!(
        after(12).contains("\"ledger_src\":\"copy\"")
            && !after(14).contains("\"ledger_src\":\"copy\"")
    );
    assert!(after(16).is_empty() && after(18).is_empty());
    assert!(after(17).contains("watcher_value_unknown"));
    assert!(after(19).contains("\"error_class\":\"mkdir\""));
}

fn told(kind: &str, at: &str, more: &str) -> String {
    format!(
        "{{\"type\":\"{kind}\",\"uuid\":\"u{at}\",\"sessionId\":\"{SID}\",\
         \"timestamp\":\"2026-10-21T11:{at}:00.000Z\"{more}}}\n"
    )
}

#[test]
fn sweeps_in_a_run_context() {
    let w = world("wsweep");
    let bash = |at: &str, cmd: &str| {
        let more = format!(
            ",\"cwd\":\"/w\",\"message\":{{\"id\":\"m{at}\",\"usage\":{{\"cache_read_input_tokens\":9,\
             \"input_tokens\":1}},\"content\":[{{\"type\":\"tool_use\",\"id\":\"t{at}\",\
             \"name\":\"Bash\",\"input\":{{\"command\":{}}}}}]}}",
            q(cmd)
        );
        told("assistant", at, &more)
    };
    let boundary = |at: &str| {
        let more = ",\"subtype\":\"compact_boundary\",\"compactMetadata\":{\"trigger\":\"auto\",\
            \"preTokens\":500,\"postTokens\":40,\"precomputed\":false}";
        told("system", at, more)
    };
    let prompt = |at: &str, t: &str| {
        told(
            "user",
            at,
            &format!(",\"message\":{{\"content\":{}}}", q(t)),
        )
    };
    let push = ["git push origin", " main"].concat();
    let first =
        prompt("00", "caf\u{e9}") + &bash("01", "ls") + &boundary("02") + &bash("09", &push);
    let idle = told(
        "system",
        "03",
        ",\"content\":\"Compacted while idle \u{2014} x\"",
    );
    let more = prompt("10", "go on") + &bash("11", "git push origin live/a/x1") + &boundary("20");
    let t = format!("x/{SID}.jsonl");
    let sub = format!("x/{SID}/subagents/agent-a1.jsonl");
    let sweep = || event(&w, "sweep", "", "{}");
    let user = |v: &str| {
        let mut s = sweep();
        s.env
            .push(("CLAUDE_PLUGIN_OPTION_PROTECTED_BRANCHES", v.into()));
        s
    };
    let off = at(&format!("/offsets/{SID}.jsonl.off"));
    let long = format!("{{\"type\":\"user\",\"x\":\"{}\"}}\n", "y".repeat(3 << 20));
    let all = [
        Case::new("no transcript").step(sweep()),
        Case::new("two runs, nothing new").file(&t, &first).step(sweep()).step(sweep()),
        Case::new("an idle notice").file(&t, first.clone() + &idle).step(sweep()),
        Case::new("a half line").file(&t, first.clone() + more.trim_end()).step(sweep()),
        Case::new("odd lines")
            .file(&t, first.clone() + "\n{\"a\":\nnull\n[1]\n" + &long + &more)
            .step(sweep()),
        Case::new("the user's branches")
            .file(&t, first.clone() + &boundary("08") + &more)
            .step(user("live**/x*, team-*")),
        Case::new("a damaged state").file(&t, &first).file(&off, "{\"offset\":").step(sweep()),
        Case::new("another file's state")
            .file(&t, first.clone() + &more)
            .file(&off, "{\"path\":\"p\",\"inode\":1,\"size\":9,\"offset\":9,\"last_uuid\":\"u01\",\"carry\":{\"seen_b\":[\"u02\"],\"line\":4},\"session\":{\"a\":1}}\n")
            .step(sweep()),
        Case::new("a subagent's transcript")
            .file(&t, &first)
            .file(&sub, bash("05", "ls") + &boundary("06"))
            .file(&at("/dispatch/0123abcd.json"), "{\"agent_id\":\"a1\"}")
            .step(sweep()),
        Case::new("a handoff turn")
            .file(&at("/handoff-turn/0123abcd.json"), "{\"opened_at\":\"2026-10-21T14:29:58+03:00\",\"reason\":\"halt\"}")
            .file(&t, first.clone() + &told("user", "30", ",\"origin\":{\"kind\":\"plugin\",\"name\":\"afk-compact\"},\"message\":{\"content\":\"x\"}"))
            .step(sweep()),
    ];
    let p = all_same(&all, |c| both(&w, c));
    let after = |i: usize, end: &str| text(&p[i].last().unwrap().1, end);
    assert!(after(2, ".jsonl.off").contains("\"idle_notice\":\"notice\""));
    assert!(after(7, ".jsonl.off").contains("\"session\":{\"a\":1}"));
    assert!(after(8, "agent-a1.jsonl.off").contains("\"b_seq\":1"));
    assert!(after(9, ".jsonl.off").contains("\"ht_used\":{\"0123abcd\":1}"));
}
