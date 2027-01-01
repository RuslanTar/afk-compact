//! `reconcile` (and with `--orphans` the finish of ended sessions) against cmd/reconcile.pl: whole calls
//! through both helpers over the same files (common/twin.rs). `made_states` lays sessions by a drawn
//! number, several calls each; the other tests are the cases a state must have by name.
#![cfg(unix)]

mod common;

use common::twin::{self, Case, NOW, Ran, SID, STARTED, Step, Who, World, text};

const N1: &str = "a1b2c3d4";
const N2: &str = "0f0f0f0f";
const OTHER: &str = "a6a6a6a6-1111-4222-8333-444444444444";
const THIRD: &str = "b7b7b7b7-1111-4222-8333-444444444444";

/// A stage whose Perl has a minute where a run has 2 s and a finish pass 1 s, so that a busy host
/// changes nothing in what Perl does.
fn world(tag: &str) -> World {
    let w = World::new(tag);
    let patch = |file: &str, from: &str, to: &str| {
        let p = w.stage().join("helper").join(file);
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.contains(from), "{file}: {from}");
        std::fs::write(&p, s.replace(from, to)).unwrap();
    };
    patch(
        "cmd/reconcile.pl",
        "budget_ms => 2000",
        "budget_ms => 60000",
    );
    patch("lib/orphans.pm", "$PASS_MS = 1000", "$PASS_MS = 60000");
    w
}

/// The case with each call of `reconcile` made through `__test reconcile_call`, which has time enough.
fn with_time(c: &Case) -> Case {
    let mut c = c.clone();
    for s in c.steps.iter_mut().filter(|s| !s.perl) {
        let words: Vec<String> = s.args[1..].iter().map(|a| json(a)).collect();
        s.stdin = format!("{{\"id\":null,\"in\":[{}]}}\n", words.join(",")).into_bytes();
        s.args = ["__test", "reconcile_call", "--root", "/"]
            .map(String::from)
            .into();
    }
    c
}

/// What `with_time`'s calls answered, as the command itself answers it.
fn as_called(c: &Case, mut n: Ran) -> Ran {
    for ((code, out, _), _) in n
        .iter_mut()
        .zip(&c.steps)
        .filter(|(_, s)| !s.perl)
        .map(|(n, _)| n)
    {
        let text = String::from_utf8(std::mem::take(out)).unwrap();
        // the answer is the last line, unless the command's own line waits for the exit
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let own = |l: &&&str| l.starts_with("{\"id\":null,\"out\":");
        let answer = lines.iter().find(own).unwrap().trim_end();
        let said: String = lines.iter().filter(|l| !own(l)).copied().collect();
        let answer = answer.strip_prefix("{\"id\":null,\"out\":").unwrap();
        *code = answer.trim_end_matches('}').parse().unwrap();
        *out = said.as_bytes().to_vec();
    }
    n
}

/// Every case the same on both sides; what Perl does in each. The command keeps its budgets, which a busy
/// host can miss: when a call differs and took long enough for that, the same call with a minute decides.
fn same(w: &World, all: &[Case]) -> Vec<Ran> {
    twin::all_same(all, |c| {
        let p = w.run(Who::Perl, c);
        let t = std::time::Instant::now();
        let mut n = w.run(Who::Native, c);
        if t.elapsed().as_millis() >= 300 && twin::first_difference(&n, &p).is_some() {
            n = as_called(c, w.run(Who::Native, &with_time(c)));
        }
        (p, n)
    })
}

/// The entry with time enough answers as the command does.
/// A pointer's transcript is looked for by the hook's folder in characters: a dash for each, not for
/// each byte.
#[test]
fn a_transcript_by_a_folder_outside_ascii() {
    let w = world("reconcile-slug");
    let of = |slug: &str| format!("home/.claude/projects/{slug}/{SID}.jsonl");
    let lay = |name: &str, slug: &str| {
        let more = [("cwd", "\"/work/\u{6771}/repo\""), ("transcript", "null")];
        stash(base(name), &w, "1a2b3c", 1200.0, "words\n", &more)
            .file(&of(slug), "")
            .step(call(&w, &["no-transcript"]))
    };
    let ran = same(
        &w,
        &[
            lay("characters", "-work---repo"),
            lay("bytes", "-work-----repo"),
        ],
    );
    let copy = |r: &Ran| {
        let l = r[0]
            .1
            .iter()
            .filter(|f| f.0.to_str().unwrap().contains("/compact/"));
        let l: Vec<_> = l
            .filter_map(|f| f.2.as_deref())
            .map(String::from_utf8_lossy)
            .collect();
        assert_eq!(l.len(), 1, "{:?}", r[0].0);
        l[0].contains("\ntranscript_path: ")
    };
    assert!(copy(&ran[0]) && !copy(&ran[1]));
}

#[test]
fn a_call_with_time_is_the_same_call() {
    let w = world("rec-time");
    let c = put(base("with time"), record(N1, 700.0, "mod-hook", ""))
        .step(call(&w, &["--orphans"]))
        .step(call(&w, &["--full"]));
    let p = w.run(Who::Perl, &c);
    let n = as_called(&c, w.run(Who::Native, &with_time(&c)));
    assert_eq!(twin::first_difference(&n, &p), None);
}

fn brand() -> String {
    let raw = std::fs::read_to_string(twin::repo().join("brand.json")).unwrap();
    let at = raw
        .find("\"marker\"")
        .or_else(|| raw.find("\"name\""))
        .unwrap();
    raw[at..].split('"').nth(3).unwrap().to_string()
}

/// A summary in the plugin's form.
fn summary(nonce: &str, scope: &str, word: &str) -> String {
    let b = brand();
    format!(
        "\u{27ea}{b} v1 n={nonce} s={scope}\u{27eb}\n# LAB-1 \u{2014} {word}\n## Resume here\nStatus: hard-blocked \u{b7} State: x\n\
         Step 1: `ls` \u{2014} for \"it\"\nGate: none\n## User constraints\n- U-1: \"keep tests fast\" \u{2014} scope all\n\
         ## Approvals\nnone\n## Decisions and do-not-re-raise\n- D-1: use jobs \u{2014} because cron is off\n## In flight\nnone\n\
         ## Live state\nnone\n## Open questions\nnone\n## Next steps\n1. Push it \u{b7} todo\n\u{27ea}/{b} n={nonce}\u{27eb}\n"
    )
}

fn at(p: &str) -> String {
    format!("w/.watch/{SID}{p}")
}

/// The time `s` seconds before NOW (12.345 past 14:05), as the helpers' own rows have it.
fn before(s: f64) -> String {
    let ms = (14 * 3600 + 5 * 60 + 12) * 1000 + 345 - (s * 1000.0).round() as i64;
    let (h, m) = (ms / 3_600_000, ms / 60_000 % 60);
    format!(
        "2026-10-21T{h:02}:{m:02}:{:02}.{:03}+03:00",
        ms / 1000 % 60,
        ms % 1000
    )
}

fn q(v: Option<&str>) -> String {
    v.map_or("null".into(), |v| format!("\"{v}\""))
}

/// PostCompact's meta: what `more` names again wins, as in a hash.
fn meta(w: &World, id6: &str, ago: f64, more: &[(&str, &str)]) -> String {
    let (cwd, tp, ts) = (w.at("x"), w.at("x/t.jsonl"), before(ago));
    let mut kv: Vec<(String, String)> = [
        ("id6", format!("\"{id6}\"")),
        ("nonce", "null".into()),
        ("scope", "\"unknown\"".into()),
        ("agent", "null".into()),
        ("trigger", "\"manual\"".into()),
        ("cwd", format!("\"{cwd}\"")),
        ("transcript", format!("\"{tp}\"")),
        ("tokens", "null".into()),
        ("precomputed", "false".into()),
        ("ts", format!("\"{ts}\"")),
        ("dispatch", "null".into()),
        ("deferred", "null".into()),
        ("scope_deferred", "false".into()),
        ("stale", "false".into()),
        ("marker", "null".into()),
        ("join", "null".into()),
    ]
    .map(|(k, v)| (k.to_string(), v))
    .into();
    for (k, v) in more {
        kv.retain(|(o, _)| o != k);
        kv.push((k.to_string(), v.to_string()));
    }
    let kv: Vec<String> = kv.iter().map(|(k, v)| format!("\"{k}\":{v}")).collect();
    format!("{{{}}}\n", kv.join(","))
}

/// A dispatch record: its path and text.
fn record(nonce: &str, ago: f64, channel: &str, more: &str) -> (String, String) {
    let ts = before(ago);
    let more = if more.contains("\"trigger\"") {
        more.to_string()
    } else {
        format!(",\"trigger\":\"manual\"{more}")
    };
    let more = if more.contains("\"agent_id\"") {
        more
    } else {
        format!(",\"actor\":\"main\",\"agent_id\":null{more}")
    };
    let r = format!(
        "{{\"v\":1,\"nonce\":\"{nonce}\",\"session_id\":\"{SID}\",\"channel\":\"{channel}\",\
         \"ts\":\"{ts}\"{more}}}\n"
    );
    (at(&format!("/dispatch/{nonce}.json")), r)
}

/// A boundary row of a transcript.
fn bound(ago: f64, uuid: &str, more: &str) -> String {
    format!(
        "{{\"type\":\"system\",\"subtype\":\"compact_boundary\",\"uuid\":\"{uuid}\",\"timestamp\":\"{}\",\
         \"version\":\"2.1.300\",\"compactMetadata\":{{\"trigger\":\"manual\",\"preTokens\":150000,\
         \"postTokens\":9000,\"durationMs\":4321{more}}}}}\n",
        before(ago)
    )
}

fn json(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o + "\""
}

/// The user row of a transcript that holds a summary.
fn summary_row(text: &str, parts: bool) -> String {
    let text = json(&format!(
        "This session is being continued from a previous conversation that ran out of context.\n\n{text}\n\
         If you need specific details from before compaction (like x), read it.\nContinue the conversation \
         from where it left off without asking the user."
    ));
    let content = if parts {
        format!("[{{\"type\":\"text\",\"text\":{text}}},{{\"type\":\"image\"}}]")
    } else {
        text
    };
    format!(
        "{{\"type\":\"user\",\"isCompactSummary\":true,\"message\":{{\"role\":\"user\",\"content\":{content}}}}}\n"
    )
}

fn sys(text: &str) -> String {
    format!("{{\"type\":\"system\",\"subtype\":\"informational\",\"content\":\"{text}\"}}\n")
}

fn row(ago: f64, ev: &str, more: &str) -> String {
    format!(
        "{{\"v\":1,\"ts\":\"{}\",\"ev\":\"{ev}\",\"sid\":\"{SID}\"{more}}}\n",
        before(ago)
    )
}

/// The call, with more words.
fn call(w: &World, more: &[&str]) -> Step {
    let (root, tp, cwd) = (w.at("w"), w.at("x/t.jsonl"), w.at("x"));
    let mut args: Vec<String> = ["reconcile", "--sid", SID, "--root", &root]
        .map(String::from)
        .into();
    if !more.contains(&"--transcript") && !more.contains(&"no-transcript") {
        args.extend(["--transcript".into(), tp]);
    }
    if !more.contains(&"--cwd") {
        args.extend(["--cwd".into(), cwd]);
    }
    args.extend(
        more.iter()
            .filter(|m| **m != "no-transcript")
            .map(|s| s.to_string()),
    );
    Step {
        args,
        ..Step::default()
    }
}

/// The same `min` minutes later.
fn later(mut s: Step, min: u32) -> Step {
    let now = NOW.replace("T14:05:", &format!("T14:{:02}:", 5 + min));
    s.env.push(("STORE_TEST_NOW", now.into()));
    s
}

fn base(name: &str) -> Case {
    Case::new(name)
        .dir("x")
        .file("x/t.jsonl", "")
        .file(&at(".classic.jsonl"), row(3000.0, "session_start", ""))
        .file(&format!("w/.watch/.orphans/{SID}"), "")
}

fn put(c: Case, f: (String, String)) -> Case {
    c.file(&f.0, f.1)
}

/// A stash and its meta.
fn stash(c: Case, w: &World, id6: &str, ago: f64, text: &str, more: &[(&str, &str)]) -> Case {
    c.file(&at(&format!("/pending/{id6}.post.md")), text).file(
        &at(&format!("/pending/{id6}.post.json")),
        meta(w, id6, ago, more),
    )
}

const DEFERRED: (&str, &str) = ("scope_deferred", "true");

/// What Perl left after the call `i` of the case, in the file whose path ends so.
fn perl(r: &Ran, i: usize, end: &str) -> String {
    text(&r[i].1, end)
}

fn out(r: &Ran, i: usize) -> String {
    String::from_utf8_lossy(&r[i].0.1).into_owned()
}

// ------------------------------------------------------------------ drawn sessions

/// A small generator of numbers, the same on every host.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }

    fn pct(&mut self, p: usize) -> bool {
        self.below(100) < p
    }

    fn of<'a>(&mut self, l: &[&'a str]) -> &'a str {
        l[self.below(l.len())]
    }
}

struct Files {
    main: String,
    subs: [String; 2],
    classic: String,
    own: String,
    rolls: String,
}

const AGENTS: [&str; 2] = ["aa11bb22cc33", "dd44"];

/// One compaction's files, drawn; what grows goes into `f`.
fn compaction(d: &mut Dice, w: &World, mut c: Case, f: &mut Files, i: usize) -> (Case, String) {
    let ago =
        [3.0, 9.5, 10.5, 31.0, 70.0, 130.0, 595.0, 640.0, 2000.0][d.below(9)] + i as f64 * 0.7;
    let nonce = format!("{:08x}", 0x1a2b_3c4d_u32.wrapping_mul(2 * i as u32 + 1));
    let nonce = nonce.as_str();
    let scope = d.of(&["main", "sub", "unknown", "unknown"]);
    let agent = AGENTS[d.below(2)];
    let native = d.pct(20);
    let word = d.of(&["one", "two", "caf\u{e9}"]);
    let own = summary(nonce, if scope == "sub" { "sub" } else { "main" }, word);
    let body = match d.below(9) {
        0 => "<summary>\n1. Primary Request:\n   text of its own\n</summary>".to_string(),
        1 => "no form at all\n".into(),
        2 => format!("{own}\nOne more line after the end.\n"),
        3 => format!("<analysis>x</analysis>\n<summary>\n{own}</summary>\nafter it"),
        4 => format!("{own}token ghp_{}\n", "aB3dE5fG7h".repeat(4)),
        5 => own.lines().skip(1).collect::<Vec<_>>().join("\n"),
        _ => own.clone(),
    };
    let named = d.pct(75);
    let id6 = if named {
        nonce[..6].to_string()
    } else {
        format!("h{:05x}{}", 0xabc00 + i, d.of(&["", "", "-2"]))
    };
    let recorded = d.pct(75);
    let ch = d.of(&["mod-hook", "mod-self", "classic"]);
    if recorded {
        let sub = scope == "sub" && d.pct(80);
        let mut more = format!(
            ",\"trigger\":\"{}\",\"actor\":\"{}\",\"agent_id\":{}",
            d.of(&["manual", "auto", "plugin", "precompute"]),
            if sub { agent } else { "main" },
            q(sub.then_some(agent))
        );
        more += d.of(&[
            "",
            ",\"idle\":true,\"idle_gap_s\":77,\"resume_pref\":\"prompt.context\"",
            ",\"idle\":false,\"midturn\":true,\"instructions_bytes\":12",
        ]);
        more += if native {
            ",\"tags\":[\"native\"]"
        } else {
            d.of(&["", ",\"tags\":[\"measured\"]", ",\"tags\":[]"])
        };
        c = put(c, record(nonce, ago + 5.0, ch, &more));
    }
    let deferred = d.pct(45);
    let unsure = d.pct(20);
    let nq = format!("\"{nonce}\"");
    let mut m: Vec<(&str, String)> = vec![("scope_deferred", deferred.to_string())];
    let some = |on: bool, v: String| if on { v } else { "null".into() };
    m.push(("nonce", some(named && !unsure && d.pct(80), nq.clone())));
    m.push(("dispatch", some(recorded && d.pct(70), nq.clone())));
    m.push(("deferred", some(d.pct(30), nq.clone())));
    m.push((
        "scope",
        format!("\"{}\"", if deferred { "unknown" } else { scope }),
    ));
    m.push((
        "agent",
        some(scope == "sub" && d.pct(50), format!("\"{agent}\"")),
    ));
    m.push(("precomputed", d.pct(10).to_string()));
    m.push(("tokens", some(d.pct(30), "[1000,null]".into())));
    m.push(("stale", d.pct(8).to_string()));
    m.push(("join", some(d.pct(50), "\"time\"".into())));
    if native {
        m.push(("native", "true".into()));
    }
    if unsure {
        m.push(("unsure", "true".into()));
        m.push(("main_nonce", some(d.pct(60), nq.clone())));
    }
    if d.pct(10) {
        m.push(("transcript", "null".into()));
        m.push(("cwd", "null".into()));
    }
    let m: Vec<(&str, &str)> = m.iter().map(|(k, v)| (*k, v.as_str())).collect();
    if d.pct(85) {
        let p = at(&format!("/pending/{id6}.post.json"));
        c = c.file(&p, meta(w, &id6, ago, &m));
    }
    if d.pct(80) {
        c = c.file(&at(&format!("/pending/{id6}.post.md")), &body);
    }
    if d.pct(20) {
        let text = if d.pct(70) { &body } else { &own };
        c = c.file(&at(&format!("/pending/{nonce}.mod.md")), text);
    }
    // the rows of the transcripts
    let uuid = format!("u-{i}");
    let pc = d.of(&["", "", "", ",\"precomputed\":true"]);
    let b = bound(ago - [0.6, -1.5, 3.0, 0.0][d.below(4)], &uuid, pc);
    if (scope == "sub" || d.pct(15)) && d.pct(80) {
        let s = &mut f.subs[AGENTS.iter().position(|a| *a == agent).unwrap()];
        *s += &b;
        if d.pct(70) {
            *s += &summary_row(&body, d.pct(50));
        }
    }
    if scope != "sub" && d.pct(75) {
        f.main += &b;
        if d.pct(30) {
            f.main += &sys(d.of(&[
                "Compacted while idle (5m)",
                "Compacted using a summary written while you were away x",
                "Other",
            ]));
        }
    }
    if d.pct(60) {
        let ev = d.of(&["precompact", "precompact_shaped"]);
        f.classic += &row(ago + 5.0, ev, &format!(",\"nonce\":\"{nonce}\""));
    }
    if d.pct(45) {
        let actor = d.of(&["main", "main", "unattributed", "sub-unknown", agent]);
        let more = format!(
            ",\"id6\":\"{id6}\",\"nonce\":{},\"actor\":\"{actor}\",\"precomputed\":{},\"copy\":null",
            some(d.pct(85), nq.clone()),
            d.pct(10)
        );
        f.rolls += &row(ago, "compaction", &more);
    }
    if d.pct(12) {
        let more = format!(
            ",\"id6\":\"{id6}\",\"nonce\":\"{nonce}\",\"slot\":\"{}\",\"result\":\"{}\",\"rel_path\":\"gone/compact/x.md\"",
            d.of(&["compact", "subagents"]),
            d.of(&["saved", "mismatch", "failed:io"])
        );
        let s = if d.pct(70) {
            &mut f.classic
        } else {
            &mut f.own
        };
        *s += &row(ago, "copy", &more);
    }
    if d.pct(12) {
        let more = format!(
            ",\"nonce\":\"{nonce}\",\"skip\":\"{}\",\"error_class\":\"{}\"",
            d.of(&["native-ran", "user-first", "x"]),
            d.of(&["headless", "no-command", "other"])
        );
        f.own += &row(
            ago,
            d.of(&["compacted", "compact_rejected", "compact_command"]),
            &more,
        );
    }
    match d.below(12) {
        0 => {
            c = c.file(
                &at(&format!("/resume-claimed/{nonce}")),
                "prompt.context x\n",
            )
        }
        1 => {
            let s = format!("{{\"v\":1,\"state\":\"pending\",\"nonce\":\"{nonce}\"}}\n");
            c = c.file(&at("/resume-pending.json"), s);
        }
        _ => {}
    }
    (c, id6)
}

/// A session of a few compactions, and one to three calls; the transcripts and streams grow between them.
fn drawn(w: &World, seed: u64) -> Case {
    let mut d = Dice(seed);
    let mut c = Case::new(&format!("seed {seed}")).dir("x");
    let empty = || Files {
        main: sys("Compacted while idle, before any boundary"),
        subs: Default::default(),
        classic: String::new(),
        own: String::new(),
        rolls: String::new(),
    };
    let mut f = empty();
    f.classic = row(3000.0, "session_start", "");
    let n = 1 + d.below(4);
    for i in 0..n {
        c = compaction(&mut d, w, c, &mut f, i).0;
    }
    let lay = |f: &Files| -> Vec<(String, Vec<u8>)> {
        let sub = |a: &str| format!("x/t/subagents/agent-{a}.jsonl");
        let all = [
            ("x/t.jsonl".to_string(), &f.main),
            (sub(AGENTS[0]), &f.subs[0]),
            (sub(AGENTS[1]), &f.subs[1]),
            (at(".classic.jsonl"), &f.classic),
            (at(".jsonl"), &f.own),
            (at("/compactions.jsonl"), &f.rolls),
        ];
        let some = all.into_iter().filter(|(_, s)| !s.is_empty());
        some.map(|(p, s)| (p, s.clone().into_bytes())).collect()
    };
    let mut more = lay(&f);
    c = c.file(&format!("w/.watch/.orphans/{SID}"), "");
    for k in 0..1 + d.below(3) {
        let words: &[&str] = match d.below(6) {
            0 | 1 => &["--final"],
            2 => &["--orphans"],
            _ => &[],
        };
        let mut s = later(call(w, words), [0, 1, 12][k]);
        s.more = std::mem::take(&mut more);
        c = c.step(s);
        // for the next call: a later compaction's rows, and its stash as new files
        let mut g = empty();
        g.main.clear();
        let made = compaction(&mut d, w, Case::new(""), &mut g, n + k).0;
        more = lay(&g);
        more.extend(made.files.into_iter().filter_map(|(p, b)| Some((p, b?))));
    }
    c
}

#[test]
fn made_states() {
    let w = world("rec-drawn");
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let given = std::env::var("RECONCILE_SEEDS").ok();
    let given = given.and_then(|s| {
        let (a, b) = s.split_once("..")?;
        Some(a.parse().ok()?..b.parse().ok()?)
    });
    let all: Vec<Case> = given.unwrap_or(0..40).map(|s| drawn(&w, s)).collect();
    same(&w, &all);
}

// ------------------------------------------------------------------ named cases

#[test]
fn a_deferred_summary_waits_for_its_boundary_row() {
    let w = world("rec-p3");
    let one = summary(N1, "main", "one");
    let rec = |c: Case| put(c, record(N1, 20.0, "mod-hook", ",\"tags\":[]"));
    let named = [
        DEFERRED,
        ("nonce", "\"a1b2c3d4\""),
        ("dispatch", "\"a1b2c3d4\""),
    ];
    let lay = |name: &str, ago: f64| rec(stash(base(name), &w, "a1b2c3", ago, &one, &named));
    let sub = "x/t/subagents/agent-aa11.jsonl";
    let all = [
        lay("no row yet", 4.0).step(call(&w, &[])),
        lay("no row, settled", 14.0).step(call(&w, &[])),
        lay("no row, the end", 4.0).step(call(&w, &["--final"])),
        lay("a main row", 4.0)
            .file("x/t.jsonl", bound(3.0, "u-1", ""))
            .step(call(&w, &[]))
            .step(later(call(&w, &[]), 1)),
        lay("a sub-agent's row", 4.0)
            .file(sub, bound(3.0, "u-1", "") + &summary_row(&one, false))
            .step(call(&w, &[])),
        lay("both rows", 14.0)
            .file("x/t.jsonl", bound(13.0, "u-1", ""))
            .file(sub, bound(12.5, "u-2", ""))
            .step(call(&w, &[])),
    ];
    let r = same(&w, &all);
    let copies = |r: &Ran| -> Vec<String> {
        let l = r[0].1.iter().map(|f| f.0.to_str().unwrap().to_string());
        l.filter(|p| p.contains("/compact/") && p.ends_with(".md"))
            .collect()
    };
    assert_eq!(copies(&r[0]), Vec::<String>::new());
    assert!(copies(&r[1])[0].contains("/unattributed/"));
    assert!(out(&r[2], 0).contains("late=1"), "{}", out(&r[2], 0));
    assert!(!copies(&r[3])[0].contains("/unattributed/"));
    assert!(perl(&r[3], 0, "/compactions.jsonl").contains("\"proof\":\"P3\""));
    assert!(copies(&r[4])[0].contains("/subagents/"));
    assert!(perl(&r[4], 0, "/reconcile.json").contains("\"n\":\"a1b2c3d4\""));
}

#[test]
fn a_stash_whose_copy_is_there_is_settled() {
    let w = world("rec-held");
    let (one, two) = (summary(N1, "main", "one"), summary(N1, "main", "two"));
    let saved = |name: &str| {
        let c = put(base(name), record(N1, 60.0, "classic", ""));
        let c = stash(
            c,
            &w,
            "a1b2c3",
            50.0,
            &one,
            &[("nonce", "\"a1b2c3d4\""), ("scope", "\"main\"")],
        );
        c.step(call(&w, &[]))
    };
    let again = |text: &str, name: &str| {
        let mut s = later(call(&w, &[]), 1);
        s.more = vec![(at(&format!("/pending/{name}")), text.as_bytes().to_vec())];
        s
    };
    let secret = two.replace("Push it", &format!("Push ghp_{}", "aB3dE5fG7h".repeat(4)));
    let all = [
        saved("the same text").step(again(&one, "a1b2c3d4.mod.md")),
        saved("another text").step(again(&two, "a1b2c3d4.mod.md")),
        saved("another text with a secret").step(again(&secret, "a1b2c3d4.mod.md")),
        saved("a foreign text").step(again("not ours", "a1b2c3d4.mod.md")),
        saved("text after its end").step(again(
            &format!("<summary>\n{one}</summary>\nand more"),
            "a1b2c3d4.mod.md",
        )),
        saved("the hook's text once more").step(again(&two, "a1b2c3.post.md")),
        saved("a stub").step(again("{\"v\":1,\"stub\":true}\n", "a1b2c3.post.md")),
    ];
    let r = same(&w, &all);
    assert!(out(&r[0], 0).contains("late=1"));
    let kept = perl(&r[2], 1, ".mismatch.md");
    assert!(kept.contains("two") && !kept.contains("ghp_"), "{kept}");
}

#[test]
fn a_sub_agents_copy_gets_its_name() {
    let w = world("rec-fill");
    let one = summary(N1, "sub", "one");
    let lay = |name: &str| {
        let c = put(base(name), record(N1, 60.0, "classic", ""));
        stash(
            c,
            &w,
            "a1b2c3",
            50.0,
            &one,
            &[("nonce", "\"a1b2c3d4\""), ("scope", "\"sub\"")],
        )
    };
    let sub = |a: &str| format!("x/t/subagents/agent-{a}.jsonl");
    let plain = "<summary>\nno marker here\n</summary>";
    let unmarked = |name: &str| {
        stash(
            base(name),
            &w,
            "h12345",
            50.0,
            plain,
            &[("scope", "\"sub\"")],
        )
    };
    let both = |c: Case, texts: [&str; 2]| {
        c.file(&sub("aa11"), bound(49.0, "u-1", "") + texts[0])
            .file(&sub("bb22"), bound(48.0, "u-2", "") + texts[1])
            .step(call(&w, &[]))
            .step(later(call(&w, &[]), 1))
    };
    let (mine, other) = (summary_row(&one, true), summary_row("x", false));
    let theirs = summary_row(plain, false);
    let all = [
        both(lay("by the nonce"), [&other, &mine]),
        both(
            lay("by the text"),
            [&mine.replace("n=a1b2c3d4", "n=zz"), &mine],
        ),
        both(unmarked("by the text, no marker"), [&other, &theirs]),
        both(
            lay("by the nonce, no scope"),
            [&other, &mine.replace(" s=sub", "")],
        ),
        both(lay("two agents"), ["", ""]),
        lay("one agent, by time")
            .file(&sub("aa11"), bound(49.0, "u-1", ""))
            .step(call(&w, &[])),
        lay("a short read")
            .file(&sub("aa11"), bound(49.0, "u-1", "") + &mine + &mine)
            .step(Step {
                env: vec![("STORE_TEST_READ_MAX", "900".into())],
                ..call(&w, &[])
            })
            .step(later(call(&w, &[]), 1)),
        lay("an odd agent")
            .file(&sub("-x"), bound(49.0, "u-1", ""))
            .step(call(&w, &[])),
    ];
    let r = same(&w, &all);
    let classic = |i: usize| perl(&r[i], 0, ".classic.jsonl");
    assert!(classic(0).contains("\"proof\":\"a\""), "{}", classic(0));
    assert!(classic(3).contains("\"proof\":\"a\""), "{}", classic(3));
    assert!(classic(4).contains("copy_attribution_ambiguous"));
    assert!(classic(5).contains("\"proof\":\"c\""));
}

#[test]
fn dispatches_and_rows_without_an_outcome() {
    let w = world("rec-rows");
    let roll = |ago, more: &str| {
        let more = format!(",\"nonce\":\"{N1}\",\"id6\":\"a1b2c3\",\"actor\":\"main\"{more}");
        row(ago, "compaction", &more)
    };
    let rolls = at("/compactions.jsonl");
    let idle = ",\"idle\":true,\"resume_pref\":\"prompt.context\"";
    let pending = format!("{{\"v\":1,\"state\":\"pending\",\"nonce\":\"{N1}\"}}");
    let all = [
        put(
            put(base("both kinds"), record(N1, 700.0, "mod-hook", "")),
            record(N2, 800.0, "mod-self", ",\"trigger\":\"precompute\""),
        )
        .step(call(&w, &[]))
        .step(later(call(&w, &[]), 1)),
        put(base("closed by the mod"), record(N1, 700.0, "mod-hook", ""))
            .file(
                &at(".jsonl"),
                row(
                    690.0,
                    "compacted",
                    &format!(",\"nonce\":\"{N1}\",\"skip\":\"native-ran\""),
                ),
            )
            .step(call(&w, &[])),
        put(
            base("a week old"),
            record(N1, 7.0 * 86400.0 - 300.0, "mod-hook", ""),
        )
        .step(call(&w, &[])),
        base("a boundary alone")
            .file(
                "x/t.jsonl",
                bound(100.0, "u-1", "") + &bound(12.0, "u-2", ""),
            )
            .step(call(&w, &[]))
            .step(later(call(&w, &[]), 1)),
        base("a rollup alone")
            .file(&rolls, roll(200.0, ""))
            .step(call(&w, &[])),
        base("sizes and an idle row")
            .file(&rolls, roll(98.0, ""))
            .file(
                "x/t.jsonl",
                bound(100.0, "u-1", "") + &sys("Compacted while idle") + &bound(12.0, "u-2", ""),
            )
            .step(call(&w, &[]))
            .step(later(call(&w, &[]), 12)),
        put(
            base("an idle block waits"),
            record(N1, 210.0, "mod-hook", idle),
        )
        .file(&rolls, roll(200.0, ""))
        .file(&at("/resume-pending.json"), &pending)
        .step(call(&w, &["--final"])),
        put(
            base("an idle block is gone"),
            record(N1, 210.0, "mod-hook", idle),
        )
        .file(&rolls, roll(200.0, ""))
        .step(call(&w, &["--final"])),
    ];
    let r = same(&w, &all);
    assert!(
        out(&r[0], 0).contains("unresolved=1 precompute_not_reused=1"),
        "{}",
        out(&r[0], 0)
    );
    assert!(out(&r[0], 1).contains("unresolved=0 precompute_not_reused=0"));
    assert!(out(&r[1], 0).contains("unresolved=0"));
    assert!(
        out(&r[3], 0).contains("order_anomaly=1"),
        "{}",
        out(&r[3], 0)
    );
    assert!(perl(&r[5], 0, "/compactions.jsonl").contains("compaction_boundary"));
    assert!(out(&r[6], 0).contains("undelivered=0"));
    assert!(out(&r[7], 0).contains("undelivered=1"));
}

/// The record of a lock that this very process holds.
fn held_lock() -> String {
    let host = std::process::Command::new("hostname").output().unwrap();
    let host = String::from_utf8(host.stdout).unwrap();
    format!(
        "{{\"pid\":{},\"pid_lstart\":\"{STARTED}\",\"host\":\"{}\",\"sid\":\"{SID}\",\"actor\":\"main\",\"ts\":\"{NOW}\"}}\n",
        std::process::id(),
        host.trim()
    )
}

/// A session's record under `.sessions/by-pid`.
fn process(sid: &str, state: &str, pid: &str, host: &str) -> (String, String) {
    let r = format!(
        "{{\"pid\":{pid},\"pid_lstart\":\"{STARTED}\",\"host\":\"{host}\",\"session_id\":\"{sid}\",\
         \"source\":\"startup\",\"ts\":\"{}\"}}",
        before(900.0)
    );
    let (sid8, n) = (&sid[..8], pid.trim_matches('"'));
    (format!("w/.sessions/by-pid/{n}-1.{state}-{sid8}.json"), r)
}

#[test]
fn ended_sessions_are_finished() {
    let w = world("rec-orphans");
    let other = |p: &str| format!("w/.watch/{OTHER}{p}");
    let one = summary(N1, "main", "one");
    // a session with a deferred stash whose main boundary row is there
    let theirs = |c: Case, sid: &str| {
        let d = |p: &str| format!("w/.watch/{sid}{p}");
        let (p, r) = record(N1, 60.0, "mod-hook", "");
        let m = meta(
            &w,
            "a1b2c3",
            50.0,
            &[
                DEFERRED,
                ("nonce", "\"a1b2c3d4\""),
                ("dispatch", "\"a1b2c3d4\""),
            ],
        );
        c.file(&p.replace(SID, sid), r.replace(SID, sid))
            .file(&d("/pending/a1b2c3.post.json"), m)
            .file(&d("/pending/a1b2c3.post.md"), &one)
            .file("x/t.jsonl", bound(49.0, "u-1", ""))
            .file(&format!("w/.watch/.orphans/{sid}"), "")
    };
    let ended = |c: Case, sid: &str| {
        put(
            put(c, process(sid, "live", "1", "h")),
            process(sid, "ended", "1", "h"),
        )
    };
    let plain = |name: &str| Case::new(name).dir("x").dir("w/.watch");
    let marked = |name: &str| theirs(plain(name), OTHER);
    let orphans = &["no-transcript", "--orphans"][..];
    let full = &["no-transcript", "--orphans", "--full"][..];
    let held = |what: &str| {
        let off = other("/offsets/t.jsonl.off");
        let a01 = format!(
            "{{\"path\":\"p\",\"inode\":1,\"size\":1,\"offset\":1,\"session\":{{\"a01_held\":[{{\"id\":\"{N1}\",\
             \"key\":{{\"nonce\":\"{N1}\"}},\"actor\":\"main\",\"line\":1,\"nonce\":\"{N1}\",\"t\":1792580000,\
             \"stash\":\"a1b2c3.post.md\"}}]}}}}"
        );
        ended(marked(what), OTHER).file(&off, a01)
    };
    let live = process(OTHER, "live", "1", "h");
    let src = "x/live.json";
    let live2 = live.0.replace("/1-1.", "/2-1.");
    let gap = format!("{OTHER}={}={}", w.at(src), w.at(&live2));
    let cursor =
        |more: &str| format!("{{\"v\":1,\"done\":false,\"plugin_version\":\"x\"{more}}}\n");
    let all = [
        ended(marked("ended"), OTHER)
            .step(call(&w, orphans))
            .step(later(call(&w, orphans), 1)),
        put(marked("live"), live.clone()).step(call(&w, full)),
        marked("no record").step(call(&w, full)),
        ended(marked("no marker"), OTHER)
            .step(call(&w, full))
            .step(call(&w, full)),
        ended(theirs(ended(marked("two"), OTHER), THIRD), THIRD).step(call(&w, orphans)),
        ended(marked("back before the lock"), OTHER)
            .file(src, live.1.replace("\"pid\":1", "\"pid\":2"))
            .step(Step {
                env: vec![("STORE_TEST_FINISH_GOLIVE", gap.into())],
                ..call(&w, orphans)
            }),
        held("with a held alert").step(call(&w, orphans)),
        ended(marked("its lock is held"), OTHER)
            .file(&other("/reconcile.lock"), held_lock())
            .step(call(&w, full)),
        ended(marked("a cursor of another version"), OTHER)
            .file("w/.watch/.orphans/.fullscan", cursor(",\"after\":\"zz\""))
            .step(call(&w, orphans)),
        ended(marked("a damaged cursor"), OTHER)
            .file("w/.watch/.orphans/.fullscan", "{\"v\":")
            .step(call(&w, orphans)),
        ended(marked("a seam that cannot copy"), OTHER)
            .file(src, "x")
            .step(Step {
                env: vec![(
                    "STORE_TEST_FINISH_GOLIVE",
                    format!("{OTHER}={}={}/a/b", w.at(src), w.at(src)).into(),
                )],
                ..call(&w, orphans)
            }),
        plain("nothing at all")
            .step(call(&w, full))
            .step(call(&w, orphans)),
        ended(marked("not a session's names"), OTHER)
            .file("w/.watch/.orphans/no sid", "")
            .file("w/.watch/.orphans/.x", "")
            .dir("w/.watch/short/pending")
            .step(call(&w, full)),
    ];
    let r = same(&w, &all);
    assert!(
        out(&r[0], 0).contains("; orphans finished=1 kept=0 left=0"),
        "{}",
        out(&r[0], 0)
    );
    assert!(
        perl(&r[0], 0, &format!("{OTHER}.classic.jsonl")).contains("\"finished_by\":\"0b5e7a10\"")
    );
    assert!(out(&r[1], 0).contains("finished=0"));
    assert!(out(&r[4], 0).contains("finished=2"), "{}", out(&r[4], 0));
    assert!(out(&r[5], 0).contains("finished=0"), "{}", out(&r[5], 0));
    let n = all
        .iter()
        .position(|c| c.name == "its lock is held")
        .unwrap();
    assert!(out(&r[n], 0).contains("finished=0"), "{}", out(&r[n], 0));
}

#[test]
fn calls_that_are_refused_and_damaged_files() {
    let w = world("rec-bad");
    let one = summary(N1, "main", "one");
    let lay = |name: &str| {
        let c = put(base(name), record(N1, 60.0, "classic", ""));
        stash(
            c,
            &w,
            "a1b2c3",
            50.0,
            &one,
            &[("nonce", "\"a1b2c3d4\""), ("scope", "\"main\"")],
        )
    };
    let words = |a: &[&str]| Step {
        args: a.iter().map(|s| s.to_string()).collect(),
        ..Step::default()
    };
    let root = w.at("w");
    let st = at("/reconcile.json");
    let lock = held_lock();
    let odd = "{\"v\":1,\"copied\":[],\"logged\":{\"caf\\u00e9\":1},\"bounds\":[{\"u\":7,\"e\":1792580000.5,\"by\":\"-\"}],\
               \"own\":{\"x\":[1.50,\"\\u2028\"]},\"rolls_l\":[{\"nonce\":true,\"e\":1792580000}],\"done\":{\"a1b2c3\":0}}";
    let all = [
        lay("no sid").step(words(&["reconcile"])),
        lay("a bad sid").step(words(&["reconcile", "--sid", "../x", "--root", &root])),
        lay("an unknown option").step(call(&w, &["--what"])),
        lay("a value that is missing").step(words(&["reconcile", "--sid"])),
        lay("--full alone").step(call(&w, &["--full"])),
        lay("a relative root").step(words(&["reconcile", "--sid", SID, "--root", "w"])),
        lay("no transcript").step(call(&w, &["no-transcript"])),
        lay("a transcript that is missing").step(call(&w, &["--transcript", &w.at("x/none")])),
        lay("a transcript that is a folder").step(call(&w, &["--transcript", &w.at("x")])),
        lay("an empty transcript").step(call(&w, &["--transcript", ""])),
        lay("a relative folder").step(call(&w, &["--cwd", "x"])),
        lay("a folder that is missing").step(call(&w, &["--cwd", &w.at("none")])),
        lay("no state").file(&st, "").step(call(&w, &[])),
        lay("a cut state").file(&st, "{\"v\":1,\"copied\":").step(call(&w, &[])),
        lay("a state of another form").file(&st, "[1]").step(call(&w, &[])),
        lay("a state of another version").file(&st, "{\"v\":2,\"done\":{\"a1b2c3\":1}}").step(call(&w, &[])),
        lay("an odd state").file(&st, odd).step(call(&w, &[])).step(later(call(&w, &[]), 1)),
        lay("a cut meta")
            .file(&at("/pending/a1b2c3.post.json"), "{\"id6\":")
            .step(call(&w, &[])),
        lay("an odd meta")
            .file(
                &at("/pending/a1b2c3.post.json"),
                "{\"ts\":7,\"scope\":\"sub\",\"nonce\":null,\"agent\":\"0\"}",
            )
            .step(call(&w, &["--final"])),
        lay("a cut record")
            .file(&at(&format!("/dispatch/{N1}.json")), "{\"nonce\":")
            .step(call(&w, &[])),
        lay("odd rows")
            .file(&at(".classic.jsonl"), b"\xff\xfe\n{\"ev\":\"copy\"}\n{\"ev\":\"copy\",\"id6\":1}\nhalf \"ev\":\"copy\"")
            .file("x/t.jsonl", b"compact_boundary\n{\"subtype\":\"compact_boundary\"}\n{\"subtype\":\"compact_boundary\",\"uuid\":\"\xc3\xa9\",\"compactMetadata\":7}\n")
            .step(call(&w, &[])),
        lay("other files in pending")
            .file(&at("/pending/x.post.md"), "x")
            .file(&at("/pending/A1B2C3.post.md"), "x")
            .file(&at("/pending/a1b2c3.post.mismatch.md"), "x")
            .step(call(&w, &["--final"])),
        lay("the lock is held").file(&at("/reconcile.lock"), &lock).step(call(&w, &[])),
        lay("a lock left behind")
            .file(&at("/reconcile.lock"), lock.replace("2026\"", "2025\""))
            .step(call(&w, &[])),
        lay("no evidence")
            .file("home/.claude/settings.json", "{}")
            .step(Step {
                env: vec![("CLAUDE_PLUGIN_OPTION_AUTO_EVIDENCE", "0".into())],
                ..call(&w, &[])
            }),
    ];
    let r = same(&w, &all);
    assert_eq!(r[0][0].0.0, 64);
    assert!(String::from_utf8_lossy(&r[4][0].0.2).contains("--full needs --orphans"));
    assert!(out(&r[6], 0).contains("late=1"));
    let n = all
        .iter()
        .position(|c| c.name == "the lock is held")
        .unwrap();
    assert!(out(&r[n], 0).contains("late=0"), "{}", out(&r[n], 0));
}

/// What Perl's PostCompact hook leaves, settled by each side's command.
#[test]
fn after_the_hook() {
    let w = world("rec-hook");
    let hook = |text: &str, more: &str| {
        Step {
        args: ["hook", "PostCompact"].map(String::from).into(),
        stdin: format!(
            "{{\"session_id\":\"{SID}\",\"transcript_path\":\"{}\",\"cwd\":\"{}\",\
             \"hook_event_name\":\"PostCompact\",\"trigger\":\"manual\",\"compact_summary\":{}{more}}}",
            w.at("x/t.jsonl"),
            w.at("x"),
            json(text)
        )
        .into_bytes(),
        env: vec![("STORE_HANDOFF_ROOT", w.at("w").into())],
        perl: true,
        ..Step::default()
    }
    };
    let one = summary(N1, "main", "one");
    let native = "<summary>\n1. Primary Request:\n   text of its own\n</summary>";
    let then = |c: Case, more: String| {
        let mut s = later(call(&w, &[]), 1);
        s.more = vec![("x/t.jsonl".into(), more.into_bytes())];
        c.step(s).step(later(call(&w, &["--final"]), 12))
    };
    let mut all = Vec::new();
    let (no_marker, no_scope) = (one.replace("\u{27ea}", ""), one.replace(" s=main", ""));
    for (n, text) in [&one[..], native, "", &no_marker, &no_scope]
        .iter()
        .enumerate()
    {
        for (m, rec) in ["", "mod-hook", "classic", "native"].iter().enumerate() {
            let mut c = base(&format!("text {n}, record {m}"));
            if m > 0 {
                let (ch, tags) = match *rec {
                    "native" => ("mod-hook", ",\"tags\":[\"native\"]"),
                    ch => (ch, ""),
                };
                c = put(c, record(N1, 5.0, ch, tags));
            }
            all.push(then(c.step(hook(text, "")), bound(-0.5, "u-1", "")));
        }
    }
    same(&w, &all);
}

/// The seams, a refused root, evidence, other names, settings.
#[test]
fn settings_roots_and_seams() {
    let w = world("rec-edge");
    let one = summary(N1, "main", "one");
    let sub = summary(N1, "sub", "one");
    let main = [("nonce", "\"a1b2c3d4\""), ("scope", "\"main\"")];
    let named = [
        DEFERRED,
        ("nonce", "\"a1b2c3d4\""),
        ("dispatch", "\"a1b2c3d4\""),
    ];
    let rec = |c: Case| put(c, record(N1, 60.0, "classic", ""));
    let lay = |name: &str| stash(rec(base(name)), &w, "a1b2c3", 50.0, &one, &main);
    let deferred = |name: &str| stash(rec(base(name)), &w, "a1b2c3", 50.0, &one, &named);
    let env = |k: &'static str, v: &str| Step {
        env: vec![(k, v.into())],
        ..call(&w, &[])
    };
    let evidence = |c: Case| {
        let slot = format!(
            "{{\"seq\":2,\"tasks\":[{{\"output_path\":\"{0}/tasks/a.output\"}},{{\"output_path\":\"{0}/tasks/b.output\"}},\
             {{\"output_path\":\"{0}/tasks/none.output\"}}]}}",
            w.at("x")
        );
        c.file(&at("/bg/slot-1.json"), slot)
            .file("x/tasks/a.output", "some words\n")
            .file(
                "x/tasks/b.output",
                format!("ghp_{}\n", "aB3dE5fG7h".repeat(4)),
            )
    };
    // the handoff root in a git work tree that does not ignore it; the log folder elsewhere
    let refused = |more: &[&str]| {
        let (root, log) = (w.at("x/repo/h"), w.at("w/.watch"));
        let mut s = call(&w, &[&["--log-dir", &log], more].concat());
        let i = s.args.iter().position(|a| a == "--root").unwrap();
        s.args[i + 1] = root;
        s
    };
    let in_repo = |c: Case| {
        c.file("x/repo/.git/HEAD", "ref: refs/heads/main\n")
            .file(
                "x/repo/.git/config",
                "[core]\n\trepositoryformatversion = 0\n\tbare = false\n",
            )
            .dir("x/repo/.git/objects")
            .dir("x/repo/.git/refs")
            .dir("x/repo/h")
    };
    let agent = "x/t/subagents/agent-aa11.jsonl";
    let fill = |name: &str| {
        stash(
            rec(base(name)),
            &w,
            "a1b2c3",
            50.0,
            &sub,
            &[main[0], ("scope", "\"sub\"")],
        )
        .file(agent, bound(49.0, "u-1", "") + &summary_row(&sub, false))
    };
    let form = |v: &str| Step {
        env: vec![("CLAUDE_PLUGIN_OPTION_SUMMARY_FORM", v.into())],
        ..call(&w, &[])
    };
    let cafe = w.at("x/caf\u{e9}/t\u{2028}.jsonl");
    let unsure = |name: &str, more: &[(&str, &str)]| {
        let mut m = vec![
            DEFERRED,
            ("unsure", "true"),
            ("main_nonce", "\"a1b2c3d4\""),
            ("deferred", "\"a1b2c3d4\""),
        ];
        m.extend(more);
        let ch = ",\"tags\":[\"native\"]";
        let c = put(base(name), record(N1, 60.0, "mod-hook", ch));
        let text = "<summary>\n1. Primary Request:\n   words\n</summary>";
        stash(c, &w, "h1a2b3", 50.0, text, &m)
    };
    let all = [
        evidence(lay("evidence"))
            .step(call(&w, &[]))
            .step(later(call(&w, &[]), 1)),
        evidence(deferred("evidence, a deferred one"))
            .file("x/t.jsonl", bound(49.0, "u-1", ""))
            .step(call(&w, &[])),
        evidence(lay("no evidence")).step(env("CLAUDE_PLUGIN_OPTION_AUTO_EVIDENCE", "false")),
        in_repo(lay("a refused root"))
            .step(refused(&[]))
            .step(refused(&["--final"])),
        in_repo(deferred("a refused root, a deferred one")).step(refused(&[
            "--final",
            "--orphans",
            "--full",
        ])),
        lay("no flock here").step(env("STORE_TEST_NO_FLOCK", "1")),
        fill("a name that does not read back").step(env("STORE_TEST_FILL_CORRUPT", "1")),
        deferred("a short read of the main one")
            .file("x/t.jsonl", sys(&"x".repeat(400)) + &bound(49.0, "u-1", ""))
            .step(env("STORE_TEST_READ_MAX", "300"))
            .step(env("STORE_TEST_READ_MAX", "300"))
            .step(env("STORE_TEST_READ_MAX", "300")),
        lay("odd limits").step(env("STORE_TEST_READ_MAX", "x")),
        lay("the native form").step(form("native")),
        unsure("unsure, a main row", &[("native", "true")])
            .file("x/t.jsonl", bound(49.0, "u-1", ""))
            .step(call(&w, &[]))
            .step(later(call(&w, &[]), 1)),
        unsure("unsure, a sub-agent's row", &[("native", "true")])
            .file(agent, bound(49.0, "u-1", ""))
            .step(call(&w, &[])),
        unsure(
            "unsure, no row",
            &[("native", "true"), ("scope_deferred", "false")],
        )
        .step(call(&w, &["--final"])),
        deferred("other letters")
            .file("x/caf\u{e9}/t\u{2028}.jsonl", bound(49.0, "u-1", ""))
            .file(
                "x/caf\u{e9}/t\u{2028}/subagents/agent-aa11.jsonl",
                bound(40.0, "\u{e9}", ""),
            )
            .step(call(
                &w,
                &["--transcript", &cafe, "--cwd", &w.at("x/caf\u{e9}")],
            ))
            .step(later(
                call(&w, &["--transcript", &cafe, "--cwd", &w.at("x/caf\u{e9}")]),
                1,
            )),
        lay("other letters in the meta")
            .file(
                &at("/pending/a1b2c3.post.json"),
                meta(
                    &w,
                    "a1b2c3",
                    50.0,
                    &[
                        main[0],
                        ("scope", "\"sub\""),
                        ("agent", "\"caf\u{e9}\""),
                        ("trigger", "\"caf\\u00e9\""),
                        ("transcript", &format!("\"{cafe}\"")),
                    ],
                ),
            )
            .step(call(&w, &[])),
    ];
    let r = same(&w, &all);
    let rolls = perl(&r[0], 0, "/compactions.jsonl");
    assert!(rolls.contains("\"redacted\":2"), "{rolls}");
    let copies = |r: &Ran| {
        r[0].1
            .iter()
            .filter(|f| f.0.to_str().unwrap().contains("/compact/"))
            .count()
    };
    assert!(copies(&r[0]) > 0);
    for i in [3, 4] {
        assert_eq!(copies(&r[i]), 0, "a refused root");
        assert!(!perl(&r[i], 0, "/pending/a1b2c3.post.md").is_empty());
    }
    assert!(perl(&r[6], 0, ".classic.jsonl").contains("copy_attribution_failed"));
}

/// Stands in the stage for `ident`: reconcile::run with a budget and a least time for a sweep, its counts
/// out. The budgets are none or a minute, so no host is too slow.
const DRIVER: &str = r#"use strict; use warnings;
package cmd_drive;
my $in = do { local $/; <STDIN> };
my $j = jsonc::decode($in)->{in};
rc::init(sid => $j->{sid}, flags => { handoff_root => $j->{root} });
$reconcile::SWEEP_MIN_MS = $j->{sweep_min_ms};
my $n = reconcile::run(transcript => $j->{transcript}, cwd => $j->{cwd}, budget_ms => $j->{budget_ms}, final => $j->{final},
                       cutoff => reconcile::cutoff());
delete $n->{lock_error};
print jsonc::encode_bytes(jsonc::obj(id => undef, out => jsonc::encode_bytes($n))), "\n";
exit 0;
"#;

/// A run that has no time, or too little for a sweep, names the stashes it leaves.
#[test]
fn what_a_run_out_of_time_leaves() {
    let w = world("rec-budget");
    std::fs::write(w.stage().join("helper/cmd/ident.pl"), DRIVER).unwrap();
    let one = summary(N1, "main", "one");
    let run = |ms: u32, sweep_min: u32, last: u8| {
        Step {
        stdin: format!(
            "{{\"id\":null,\"in\":{{\"sid\":\"{SID}\",\"root\":\"{}\",\"transcript\":\"{}\",\"cwd\":\"{}\",\
             \"budget_ms\":{ms},\"sweep_min_ms\":{sweep_min},\"final\":{last}}}}}\n",
            w.at("w"),
            w.at("x/t.jsonl"),
            w.at("x")
        )
        .into_bytes(),
        ..Step::default()
    }
    };
    let main = [("nonce", "\"a1b2c3d4\""), ("scope", "\"main\"")];
    let named = [
        DEFERRED,
        main[0],
        ("dispatch", "\"0f0f0f0f\""),
        ("deferred", "\"caf\u{e9}\""),
    ];
    let rec = |c: Case| put(c, record(N1, 700.0, "mod-hook", ""));
    let late = |c: Case| {
        c.step(run(60_000, 900_000, 0))
            .step(run(60_000, 900_000, 1))
    };
    let none = |c: Case| c.step(run(0, 500, 0)).step(run(0, 500, 1));
    let odd = |c: Case| {
        c.file(&at("/pending/h12345-2.post.md"), "x")
            .file(&at("/pending/0a0a0a0a.mod.md"), &one)
            .file(&at("/pending/a1b2c3d4.mod.md"), &one)
            .file(&at("/pending/x.md"), "x")
    };
    let proven = |name: &str| {
        stash(rec(base(name)), &w, "a1b2c3", 50.0, &one, &named)
            .file("x/t.jsonl", bound(49.0, "u-1", ""))
    };
    let lay = |name: &str| stash(rec(base(name)), &w, "a1b2c3", 50.0, &one, &main);
    let all = [
        none(odd(lay("no time"))),
        none(odd(proven("no time, a deferred one"))),
        late(lay("no time to sweep")),
        late(proven("no time to sweep a deferred one")),
        late(odd(lay("no time to sweep, more stashes"))),
        late(stash(
            base("one of no scope is saved"),
            &w,
            "h12345",
            50.0,
            "x",
            &[],
        )),
        odd(proven("time enough")).step(run(60_000, 500, 0)),
    ];
    let words = |c: &Case, a: &[&str]| {
        let mut c = c.clone();
        for s in &mut c.steps {
            s.args = a.iter().map(|a| a.to_string()).collect();
        }
        c
    };
    let r = twin::all_same(&all, |c| {
        let p = w.run(Who::Perl, &words(c, &["ident"]));
        let c = words(c, &["__test", "reconcile_run", "--root", "/"]);
        let n = w.run(Who::Native, &c);
        (p, n)
    });
    let line = out(&r[0], 0);
    assert!(
        line.contains("i:h12345-2") && line.contains("n:a1b2c3d4"),
        "{line}"
    );
    assert!(out(&r[2], 0).contains("waited\\\":1"), "{}", out(&r[2], 0));
    assert!(out(&r[3], 0).contains("n:0f0f0f0f"), "{}", out(&r[3], 0));
    assert!(out(&r[6], 0).contains("saved\\\":"), "{}", out(&r[6], 0));
}

/// What is left of a run: the names of the files, an address in one as 0.
fn names(r: &Ran) -> Vec<String> {
    let name = |p: &std::path::Path| {
        let p = p.to_str().unwrap();
        match p.split_once("(0x") {
            Some((a, b)) => {
                let b = b.trim_start_matches(|c: char| c.is_ascii_hexdigit());
                format!("{a}(0x{b}")
            }
            None => p.to_string(),
        }
    };
    let l = r
        .iter()
        .enumerate()
        .flat_map(|(i, s)| s.1.iter().map(move |f| (i, f)));
    let l = l.filter(|(_, f)| f.2.is_some());
    l.map(|(i, f)| format!("{i} {}", name(&f.0))).collect()
}

/// State, metas and records of a form no helper writes: where Perl's run dies the stash stays, and no
/// value that is there reads as none.
#[test]
fn a_damaged_file_never_settles_a_stash() {
    let w = world("rec-damaged");
    let one = summary(N1, "main", "one");
    let rec = |more: &str| record(N1, 60.0, "mod-hook", more);
    let st = at("/reconcile.json");
    let agent = "x/t/subagents/agent-aa11.jsonl";
    let mod_stash = |name: &str, more: &str| {
        put(base(name), rec(more)).file(&at("/pending/a1b2c3d4.mod.md"), &one)
    };
    let state = |json: &str| {
        let c = mod_stash(json, "").file(&st, format!("{{\"v\":1,{json}}}"));
        c.file("x/t.jsonl", bound(49.0, "u-9", ""))
            .step(call(&w, &["no-transcript"]))
            .step(later(call(&w, &["--final"]), 1))
    };
    let main = [("nonce", "\"a1b2c3d4\""), ("scope", "\"main\"")];
    let meta_with = |more: &[(&str, &str)]| {
        let mut m = main.to_vec();
        m.extend(more);
        let c = put(base(&format!("meta {more:?}")), rec(""));
        stash(c, &w, "a1b2c3", 50.0, &one, &m)
            .file("x/t.jsonl", bound(49.0, "u-1", ""))
            .step(call(&w, &[]))
            .step(later(call(&w, &["--final"]), 1))
    };
    let row = "{\"u\":\"u-1\",\"e\":1792580000}";
    let subs = format!("\"subs\":{{\"{}\":1}}", w.at(agent));
    let subs0 = subs.replace(":1}", ":0}");
    // a sub-agent stash, so that the agents' files are read
    let with_agent = |json: &str| {
        let sub = [("scope", "\"sub\"")];
        stash(state(json), &w, "0f0f0f", 50.0, "x", &sub).file(agent, bound(49.0, "u-2", ""))
    };
    let deferred = |json: &str, tags: &str| {
        let m = [DEFERRED, main[0], ("dispatch", "\"a1b2c3d4\"")];
        let c = put(base(&format!("deferred {json} {tags}")), rec(tags))
            .file(&st, format!("{{\"v\":1,{json}}}"));
        stash(c, &w, "a1b2c3", 50.0, &one, &m)
            .file("x/t.jsonl", bound(49.0, "u-1", ""))
            .step(call(&w, &[]))
    };
    let exact = [
        state("\"bounds\":[1]"),
        state(&format!("\"bounds\":[{row},\"x\"]")),
        state("\"bounds\":[[1]]"),
        state("\"bounds\":[true]"),
        state("\"bounds\":[null]"),
        state("\"sbounds\":[1]"),
        with_agent("\"sbounds\":[\"\"]"),
        with_agent(&subs),
        with_agent(&subs0),
        state("\"rolls_l\":[1]"),
        state("\"rolls_l\":[null]"),
        state(&format!("\"rolls_l\":[[]],\"bounds\":[{row}]")),
        state("\"copied\":{\"a1b2c3\":null}"),
        state("\"done\":{\"a1b2c3\":[]},\"fill\":{\"a1b2c3\":{}},\"logged\":[1]"),
        state("\"pre\":[null,\"x\"],\"subc\":{\"a1b2c3\":1}"),
        deferred("\"rolls_l\":[1]", ""),
        deferred("\"copied\":{\"a1b2c3\":null,\"n:a1b2c3d4\":\"x\"}", ""),
        deferred("\"pre\":[]", ",\"tags\":\"x\""),
        deferred("\"pre\":[]", ",\"tags\":{}"),
        deferred("\"pre\":[]", ",\"tags\":0"),
        meta_with(&[("scope", "\"other\"")]),
        meta_with(&[("scope", "\"other\""), ("nonce", "null"), ("stale", "true")]),
        meta_with(&[("scope", "\"\""), ("nonce", "null")]),
        meta_with(&[("tokens", "\"x\"")]),
    ];
    // Perl warns of an undef or a word it counts with; the helper says nothing
    let quiet = |mut r: Ran| {
        for ((_, _, err), _) in &mut r {
            let text = String::from_utf8_lossy(err).into_owned();
            let warns = |l: &&str| !l.starts_with("Use of uninit") && !l.contains("isn't numeric");
            *err = text
                .split_inclusive('\n')
                .filter(warns)
                .collect::<String>()
                .into_bytes();
        }
        r
    };
    let r = twin::all_same(&exact, |c| {
        (
            quiet(w.run(Who::Perl, c)),
            as_called(c, w.run(Who::Native, &with_time(c))),
        )
    });
    for r in &r[..4] {
        let left = perl(r, 1, "/pending/a1b2c3d4.mod.md");
        assert!(!left.is_empty(), "Perl keeps the stash");
    }
    // rows with a list or an address in them: the files' names alone
    let named = [
        mod_stash("an agent that is a list", ",\"agent_id\":[]").step(call(&w, &[])),
        mod_stash("an agent that is a hash", ",\"agent_id\":{\"a\":1}").step(call(&w, &[])),
        mod_stash("an agent that is false", ",\"agent_id\":false").step(call(&w, &[])),
        state("\"copied\":{\"n:a1b2c3d4\":[1]}"),
        deferred("\"copied\":{\"a1b2c3\":{}}", ""),
        deferred("\"mism\":{\"a1b2c3\":[1]},\"copied\":{\"a1b2c3\":\"\"}", ""),
        meta_with(&[("scope", "[\"main\"]")]),
        meta_with(&[("scope", "\"unknown\""), ("nonce", "{}")]),
        meta_with(&[("scope", "\"sub\""), ("agent", "[1]")]),
        meta_with(&[("cwd", "[1]")]),
        meta_with(&[
            ("scope", "\"unknown\""),
            ("nonce", "null"),
            ("unsure", "true"),
            ("main_nonce", "[1]"),
        ]),
    ];
    let mut bad = Vec::new();
    for c in &named {
        let (p, n) = (names(&w.run(Who::Perl, c)), names(&w.run(Who::Native, c)));
        if n != p {
            let only = |a: &[String], b: &[String]| -> Vec<String> {
                a.iter().filter(|x| !b.contains(x)).cloned().collect()
            };
            let (n, p) = (only(&n, &p), only(&p, &n));
            bad.push(format!("{}\n  native {n:?}\n  perl {p:?}", c.name));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The line is out before the exit: an error comes after it, and a stdout nobody can write to is no error.
#[test]
fn the_line_is_written_at_once() {
    let w = world("rec-flush");
    let sh = |name: &str, line: &'static str| {
        base(name).step(Step {
            shell: Some(line),
            ..call(&w, &["--orphans"])
        })
    };
    let all = [
        sh("one pipe", "exec \"$@\" 2>&1"),
        sh("a stdout open for reading", "exec \"$@\" 1</dev/null"),
        sh("no stdout", "exec \"$@\" 1>&-"),
        sh(
            "nothing can be written",
            "trap '' XFSZ; ulimit -f 0; exec \"$@\" 2>&1",
        ),
    ];
    let r = same(&w, &all);
    assert_eq!(r[1][0].0.0, 0);
    assert!(out(&r[3], 0).contains("lock write"), "{}", out(&r[3], 0));
}

/// AT-ST-06's source half (tests/contract/gates.md, `no-age-rule`): no code line of the modules that
/// settle a stash or a copy reads a file's time.
fn file_time(code: &str) -> Option<&str> {
    const WORDS: [&str; 8] = [
        "mtime",
        "atime",
        "ctime",
        "birthtime",
        "last_write_time",
        "last_access_time",
        "creation_time",
        "filetime",
    ];
    const CALLS: [&str; 6] = [
        ".modified(",
        ".accessed(",
        ".created(",
        "libc::stat",
        "libc::fstat",
        "libc::lstat",
    ];
    let bad = |l: &&str| WORDS.iter().chain(&CALLS).any(|w| l.contains(w));
    let mut lines = code.lines().filter(|l| !l.trim_start().starts_with("//"));
    lines.find(bad)
}

#[test]
fn no_file_time_decides() {
    let src = twin::repo().join("native/src/corelib");
    for f in [
        "reconcile",
        "reconcile_state",
        "copies",
        "copies_save",
        "copy_status",
        "postcompact",
    ] {
        let code = std::fs::read_to_string(src.join(format!("{f}.rs"))).unwrap();
        assert_eq!(file_time(&code), None, "{f}.rs");
    }
    // each form is seen, a comment is not one
    for line in [
        "let t = m.modified()?;",
        "m.accessed()",
        "m.created()",
        "m.mtime_nsec()",
        "m.st_atime()",
        "m.ctime()",
        "m.st_birthtime()",
        "m.last_write_time()",
        "m.last_access_time()",
        "m.creation_time()",
        "filetime::set(p)",
        "libc::stat(p, b)",
        "libc::fstat(f, b)",
        "libc::lstat(p, b)",
    ] {
        assert!(file_time(&format!("a\n  {line}\n")).is_some(), "{line}");
    }
    assert_eq!(file_time("    // the mtime says nothing\n"), None);
}

#[test]
fn a_difference_shows() {
    let w = world("rec-red");
    let c = put(base("red"), record(N1, 700.0, "mod-hook", "")).step(call(&w, &[]));
    let p = w.run(Who::Perl, &c);
    let mut n = w.run(Who::Native, &c);
    assert_eq!(twin::first_difference(&n, &p), None);
    let f = n[0].1.iter_mut().find(|f| f.0.ends_with("reconcile.json"));
    f.unwrap().2.as_mut().unwrap()[5] ^= 1;
    assert!(twin::first_difference(&n, &p).is_some());
}
