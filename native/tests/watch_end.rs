//! The watcher at a session's end (watchcall::finished, watch.pm's on_hook, rules.pm's a01_end) against
//! its Perl twin: `__test watch_end`, and a Perl command in its place, over the same files. With them the
//! watcher's settings, its root refusal, its cache load, its session model and its alerts.
#![cfg(unix)]

mod common;
#[path = "common/twin.rs"]
mod twin;

use twin::{Case, NOW_S, Ran, SID, Step, Who, World, all_same, text};

/// Stands in the stage for a command: one JSON line in, the call, no line out.
const DRIVER: &str = r#"use strict; use warnings;
package cmd_drive;
require watchcall;
my $in = do { local $/; <STDIN> };
my $j = jsonc::decode($in)->{in};
rc::init(sid => $j->{sid}, flags => { handoff_root => $j->{root} });
watchcall::finished({ waits => $j->{waits} || {}, busy => $j->{busy} }, { transcript => $j->{transcript} }, $j->{left_ms});
exit 0;
"#;

const N1: &str = "a1b2c3d4";
const N2: &str = "0f0f0f0f";
const WAITS: &str = ",\"waits\":{\"n:a1b2c3d4\":\"a1b2c3.post.md\"}";

fn world(tag: &str) -> World {
    let w = World::new(tag);
    std::fs::write(w.stage().join("helper/cmd/ident.pl"), DRIVER).unwrap();
    w
}

/// The case with these words for each call.
fn with(c: &Case, args: &[&str]) -> Case {
    let mut c = c.clone();
    for s in &mut c.steps {
        s.args = args.iter().map(|a| a.to_string()).collect();
    }
    c
}

/// Perl's side, then the native one, whose answer line is checked and taken out.
fn both(w: &World, c: &Case) -> (Ran, Ran) {
    let p = w.run(Who::Perl, &with(c, &["ident"]));
    let mut n = w.run(
        Who::Native,
        &with(c, &["__test", "watch_end", "--root", "/"]),
    );
    for ((_, out, _), _) in &mut n {
        assert_eq!(
            String::from_utf8_lossy(out),
            "{\"id\":null,\"out\":null}\n",
            "{}",
            c.name
        );
        out.clear();
    }
    (p, n)
}

fn same(w: &World, all: &[Case]) -> Vec<Ran> {
    all_same(all, |c| both(w, c))
}

/// The call with more fields.
fn end(w: &World, more: &str) -> Step {
    let (root, t) = (w.at("w"), w.at("x/t.jsonl"));
    let line = format!(
        "{{\"id\":null,\"in\":{{\"sid\":\"{SID}\",\"root\":\"{root}\",\"transcript\":\"{t}\",\
         \"left_ms\":20000{more}}}}}\n"
    );
    Step {
        stdin: line.into_bytes(),
        ..Step::default()
    }
}

fn at(p: &str) -> String {
    format!("w/.watch/{SID}{p}")
}

/// An offset file whose session holds these A-01s.
fn state(held: &str) -> String {
    format!(
        "{{\"path\":\"p\",\"inode\":12,\"size\":9,\"offset\":9,\"carry\":{{\"on\":true,\"f\":0.5,\
         \"n\":null}},\"session\":{{\"a01_held\":[{held}],\"last_stop_ts\":{NOW_S}}}}}\n"
    )
}

fn held(nonce: &str, stash: &str) -> String {
    format!(
        "{{\"id\":\"{nonce}\",\"key\":{{\"session_id\":\"{SID}\",\"actor\":\"main\",\
         \"compaction_seq\":2,\"nonce\":\"{nonce}\"}},\"actor\":\"main\",\"line\":41,\
         \"nonce\":\"{nonce}\",\"t\":{NOW_S},\"stash\":\"{stash}\"}}"
    )
}

/// A row with these fields after its time.
fn row(ev: &str, more: &str) -> String {
    format!(
        "{{\"v\":1,\"ts\":\"2026-10-21T14:05:00.000+03:00\",\"ev\":\"{ev}\",\"sid\":\"{SID}\"{more}}}\n"
    )
}

fn open_alert(id: &str, nonce: &str) -> String {
    let more = format!(
        ",\"alert_id\":\"{id}\",\"rule\":\"A-01\",\"severity\":\"critical\",\
         \"key\":{{\"nonce\":\"{nonce}\"}},\"evidence\":{{}}"
    );
    row("alert", &more)
}

fn copy_row(nonce: &str, result: &str) -> String {
    let id6 = &nonce[..6];
    let more = format!(",\"nonce\":\"{nonce}\",\"id6\":\"{id6}\",\"result\":\"{result}\"");
    row("copy", &more)
}

/// A session with one held A-01 whose stash is there, and an open one.
fn base(name: &str) -> Case {
    Case::new(name)
        .file(
            &at("/offsets/t.jsonl.off"),
            state(&held(N1, "a1b2c3.post.md")),
        )
        .file(&at("/pending/a1b2c3.post.md"), "text")
        .file(&at(".alerts.jsonl"), open_alert("a01-1", N2))
        .file("x/t.jsonl", "")
}

#[test]
fn held_and_open_alerts() {
    let w = world("wend");
    let off = at("/offsets/t.jsonl.off");
    let classic = at(".classic.jsonl");
    let rollup = |n: &str, c: &str| {
        row(
            "compaction",
            &format!(",\"nonce\":\"{n}\",\"copy\":\"{c}\""),
        )
    };
    let no_nonce = held("none", "x.md").replace("\"nonce\":\"none\"", "\"nonce\":null");
    let odd = "1,{\"id\":null},{\"id\":\"caf\\u00e9\",\"key\":0,\"line\":1e17,\"nonce\":\"\"},\
               {\"id\":7,\"key\":{\"b\":true,\"a\":\"\\b\\u007f\u{2028}\"}}";
    let long = format!(
        "{{\"id\":\"x\",\"key\":{{\"k\":\"{}\"}}}}",
        "y".repeat(4100)
    );
    let failed = format!(",\"nonce\":\"{N1}\",\"reason\":\"io\"");
    let late = String::from_utf8(end(&w, WAITS).stdin).unwrap();
    let all = [
        base("waits").step(end(&w, WAITS)),
        base("waits, then not")
            .step(end(&w, WAITS))
            .step(end(&w, "")),
        base("gone").step(end(&w, "")).step(end(&w, "")),
        base("busy").step(end(&w, ",\"busy\":1")),
        base("busy, no stash")
            .file(&off, state(&held(N1, "0a0a0a.post.md")))
            .step(end(&w, ",\"busy\":1")),
        base("no state").file(&off, "").step(end(&w, "")),
        base("damaged state")
            .file(&off, "{\"session\":")
            .step(end(&w, "")),
        base("copies landed")
            .file(
                &classic,
                copy_row(N1, "saved") + &copy_row(N2, "late") + "no json \"ev\":\"copy\"\n",
            )
            .step(end(&w, WAITS))
            .step(end(&w, WAITS)),
        base("the mod's copy")
            .file(
                &at(".jsonl"),
                copy_row(N1, "exists") + &copy_row(N2, "mismatch"),
            )
            .step(end(&w, "")),
        base("a half line")
            .file(&classic, copy_row(N1, "saved").trim_end())
            .step(end(&w, "")),
        base("the rollup's")
            .file(
                &at("/compactions.jsonl"),
                rollup(N1, "saved") + &rollup(N2, "exists"),
            )
            .step(end(&w, "")),
        base("the rollup failed")
            .file(
                &at("/compactions.jsonl"),
                rollup(N1, "failed:io") + &rollup(N2, "missing"),
            )
            .file(&classic, copy_row(N2, "late"))
            .step(end(&w, WAITS)),
        base("other rows")
            .file(&classic, row("copy_failed", &failed))
            .file(&at("/events/e1.json"), row("copy_exists", &failed))
            .step(end(&w, WAITS)),
        base("closed already")
            .file(
                &at(".alerts.jsonl"),
                open_alert("a01-1", N2)
                    + &row("alert_closed", ",\"alert_id\":\"a01-1\",\"reason\":\"x\"")
                    + &open_alert("a01-2", "zz")
                    + &open_alert("a01-3", N1),
            )
            .file(&classic, copy_row(N1, "saved") + &copy_row(N2, "saved"))
            .step(end(&w, "")),
        base("by time, no nonce")
            .file(&off, state(&no_nonce))
            .file(&classic, row("copy", ",\"result\":\"saved\""))
            .step(end(&w, "")),
        base("odd entries").file(&off, state(odd)).step(end(&w, "")),
        base("too long for a row")
            .file(&off, state(&long))
            .step(end(&w, "")),
        base("no time").step(Step {
            stdin: late.replace("20000", "99").into(),
            ..Step::default()
        }),
    ];
    let p = same(&w, &all);
    // the cases do what their names say
    let after = |i: usize, step: usize, end: &str| text(&p[i][step].1, end);
    assert!(after(0, 0, ".off").contains("a01_held"));
    assert!(!after(1, 1, ".off").contains("a01_held"));
    assert!(after(1, 1, ".alerts.jsonl").contains("\"copy\":\"missing\""));
    assert!(after(3, 0, ".off").contains("a01_held"));
    assert!(after(7, 1, ".alerts.jsonl").contains("resolved: copy saved"));
    assert_eq!(after(17, 0, ".off"), state(&held(N1, "a1b2c3.post.md")));
}

/// The signature of the rules' row kinds, from Perl.
fn kinds_sig(w: &World) -> String {
    let code = "use watch::rules; \
                print watch::io::fnv8(join(',', $watch::cache::V, sort @watch::rules::KINDS))";
    let o = std::process::Command::new("perl")
        .arg("-I")
        .arg(w.stage().join("helper/lib"))
        .args(["-e", code])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

/// The Stop hook writes the cache; here it is made by hand, once right and once damaged each way.
#[test]
fn a_kept_cache_is_read() {
    let w = world("wendcache");
    let sig = kinds_sig(&w);
    let copy = copy_row(N1, "saved");
    let rows = format!("{{\"s\":\"classic\",\"r\":{}}}\n", copy.trim_end());
    let cache = |name: &str, state: &str, rows: &str| {
        base(name)
            .file(&at("/watch-cache/state.json"), state)
            .file(&at("/watch-cache/rows.jsonl"), rows)
            .step(end(&w, ""))
    };
    let st = |len: usize, src: &str| {
        format!(
            "{{\"v\":2,\"kinds\":\"{sig}\",\"len\":{len},\"src\":{{{src}}},\"dir\":{{\"events\":{{}}}}}}"
        )
    };
    let n = rows.len();
    let good = st(n, "");
    let all = [
        cache("right", &good, &rows),
        cache("short rows", &good, &rows[1..]),
        cache(
            "other kinds",
            &good.replace("\"kinds\":\"", "\"kinds\":\"0"),
            &rows,
        ),
        cache(
            "an older version",
            &good.replace("\"v\":2", "\"v\":1"),
            &rows,
        ),
        cache(
            "a stream gone",
            &st(n, "\"classic\":{\"ino\":1,\"off\":5}"),
            &rows,
        ),
        cache(
            "a stream replaced",
            &st(n, "\"alerts\":{\"ino\":1,\"off\":5}"),
            &rows,
        ),
        cache("no row", &st(3, ""), "{}\n"),
        cache("no json", "{", &rows),
    ];
    let p = same(&w, &all);
    let raised = |i: usize| text(&p[i][0].1, ".alerts.jsonl").lines().count() > 1;
    assert!(!raised(0), "the kept row counts");
    assert!((1..all.len()).all(raised), "a cache that does not fit");
}

#[test]
fn settings_and_roots() {
    let w = world("wendset");
    let one = |c: Case, k: &'static str, v: &str| {
        let mut s = end(&w, "");
        s.env.push((k, v.into()));
        c.step(s)
    };
    const ON: &str = "CLAUDE_PLUGIN_OPTION_WATCHER";
    const LOG: &str = "CLAUDE_PLUGIN_OPTION_LOG_DIR";
    let logs = w.at("x/logs");
    let all = [
        one(base("off"), ON, "false"),
        one(base("the old off"), ON, " OFF "),
        one(base("no known word"), ON, "shadow2"),
        one(base("a placeholder"), ON, "${user_config.watcher}"),
        one(base("a log folder"), LOG, &logs),
        one(base("a log folder in git").dir("x/.git"), LOG, &logs),
        base("a root in git").dir("w/.git").step(end(&w, "")),
    ];
    let p = same(&w, &all);
    let note = |i: usize| text(&p[i][0].1, ".classic.jsonl").contains("watcher_value_unknown");
    assert!(note(2) && !note(3));
    // PF-14: nothing at all is written under a refused root
    let before = state(&held(N1, "a1b2c3.post.md"));
    assert_eq!(text(&p[6][0].1, ".off"), before);
}

#[test]
fn a_difference_is_found() {
    let w = world("wendself");
    let (p, mut n) = both(&w, &base("self").step(end(&w, "")));
    assert_eq!(twin::first_difference(&n, &p), None);
    let files = &mut n[0].1;
    let f = files.iter_mut().filter_map(|f| f.2.as_mut());
    f.into_iter().find(|d| !d.is_empty()).unwrap()[0] ^= 1;
    assert!(twin::first_difference(&n, &p).is_some());
}

/// The Perl side of `__test rollup`.
const ROLLUP: &str = r#"use strict; use warnings;
package cmd_drive;
my $in = do { local $/; <STDIN> };
for my $l (split /\n/, $in) {
    my $j = jsonc::decode($l)->{in};
    my ($f, @a) = ($j->{fn}, @{ $j->{args} });
    rc::init(sid => $j->{sid}, flags => { handoff_root => $j->{root} });
    my $d = rc::sid_dir();
    my $dec = sub { defined $a[0] ? jsonc::decode($a[0]) : undef };
    my $v = $f eq 'write' ? (rollup::write(%{ $dec->() }, ts => $a[1]) ? 1 : 0)
          : $f eq 'resume_state' ? rollup::resume_state($d, $a[0], $a[1], $a[2])
          : $f eq 'idle_facts' ? [rollup::idle_facts($dec->(), $a[1])]
          : $f eq 'acuity_floor' ? rollup::acuity_floor($d, $a[0])
          : $f eq 'stream_rows' ? rollup::stream_rows(rc::stream_path('mod'), evs => ['compacted', 'x.y'])
          : $f eq 'count' ? do { my $w = scope::stored_count($d); scope::set_count($d, 7, { sid => $d, actor => 'main' }); [$w, scope::stored_count($d)] }
          : $f eq 'waits' ? resumeblock::waits($d, $a[0])
          : $f eq 'boundary' ? transcript::boundary($a[0]) : transcript::idle_notice($a[0]);
    delete $v->{ts} if $f eq 'boundary' && $v;
    my $t = jsonc::encode_bytes($v);
    utf8::decode($t);
    print jsonc::encode_bytes(jsonc::obj(id => undef, out => $t)), "\n";
}
exit 0;
"#;

/// The calls' lines, each `{"fn", "args"}` in the form of ROLLUP.
struct Calls {
    root: String,
    lines: Vec<String>,
}

impl Calls {
    fn add(&mut self, f: &str, args: &[Option<&str>]) {
        let quoted = |a: &str| format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\""));
        let args: Vec<String> = args
            .iter()
            .map(|a| a.map_or("null".into(), quoted))
            .collect();
        let (root, args) = (&self.root, args.join(","));
        self.lines.push(format!(
            "{{\"id\":null,\"in\":{{\"sid\":\"{SID}\",\"root\":\"{root}\",\"fn\":\"{f}\",\"args\":[{args}]}}}}\n"
        ));
    }
}

#[test]
fn rollup_scope_and_transcript_rows() {
    let w = World::new("rollup");
    std::fs::write(w.stage().join("helper/cmd/ident.pl"), ROLLUP).unwrap();
    let mut c = Calls {
        root: w.at("w"),
        lines: Vec::new(),
    };
    let row = r#"{"actor":"sub-unknown","nonce":"a1b2c3d4","pre_tokens":12,"evidence":{"b":1,"a":null},"idle":true}"#;
    c.add("write", &[Some(row), None]);
    c.add("write", &[Some(row), Some("2026-10-21T10:00:00+03:00")]);
    let claims = [N1, N2, "00000001", "00000002", "00000003", "00000004"];
    for nonce in claims.iter().map(|n| Some(*n)).chain([None]) {
        for (scope, channel) in [
            ("main", "none"),
            ("sub", "classic"),
            ("sub", "mod-hook"),
            ("unknown", "x"),
        ] {
            c.add("resume_state", &[nonce, Some(scope), Some(channel)]);
        }
        c.add("acuity_floor", &[nonce]);
        c.add("waits", &[nonce]);
    }
    for rec in [
        None,
        Some(r#"{"channel":"mod-self","idle":true,"idle_gap_s":300}"#),
        Some(r#"{"channel":"mod-hook","idle":true,"idle_gap_s":"0300"}"#),
        Some(r#"{"channel":"mod-hook","idle":false,"idle_gap_s":1.5}"#),
        Some(r#"{"channel":"mod-hook","idle":null}"#),
        Some(r#"{"channel":"classic","idle":true}"#),
    ] {
        for native in [None, Some("notice"), Some("return")] {
            c.add("idle_facts", &[rec, native]);
        }
    }
    c.add("stream_rows", &[]);
    c.add("count", &[]);
    c.add("count", &[]);
    for l in [
        r#"{"subtype":"compact_boundary","uuid":"u","timestamp":"2026-10-21T10:00:00.250Z","version":"2.1","compactMetadata":{"trigger":"auto","preTokens":9,"postTokens":"8","durationMs":1.5,"precomputed":true}}"#,
        r#"{"subtype":"compact_boundary","version":{"a":1},"compactMetadata":[]}"#,
        r#"{"subtype":"other","x":"compact_boundary"}"#,
        "compact_boundary",
    ] {
        c.add("boundary", &[Some(l)]);
    }
    for l in [
        r#"{"type":"system","content":"Compacted while idle, x"}"#,
        r#"{"type":"system","content":"Compacted using a summary written while you were away"}"#,
        r#"{"type":"system","content":" Compacted while idle"}"#,
        r#"{"type":"user","content":"Compacted while idle","x":"system"}"#,
        r#"{"type":"system","content":["Compacted while idle"]}"#,
    ] {
        c.add("idle_notice", &[Some(l)]);
    }
    let n = c.lines.len();
    let stream = concat!(
        "{\"ev\":\"compacted\",\"n\":1}\n{\"ev\":\"xzy\"}\n",
        "{\"ev\":\"x.y\"}\n[\"ev\"]\n{\"ev\":\"compacted\""
    );
    let odd = r#"{"acuity_floor":"odd","inventory":[1,{"kind":"cron","status":"running"},{"status":"pending"}]}"#;
    let cron = r#"{"inventory":[{"kind":"cron","status":"running"}]}"#;
    let case = Case::new("functions")
        .file(&at("/resume-claimed/a1b2c3d4"), "prompt.context x\n")
        .file(&at("/resume-claimed/0f0f0f0f"), "dropped:session-end\n")
        .file(&at("/resume-claimed/00000001"), "none")
        .file(&at("/resume-claimed/00000002"), " none")
        .file(
            &at("/checkpoint/a1b2c3d4.json"),
            r#"{"acuity_floor":"watch"}"#,
        )
        .file(
            &at("/checkpoint/0f0f0f0f.json"),
            r#"{"git":{"in_progress":["merge"]}}"#,
        )
        .file(&at("/checkpoint/00000001.json"), odd)
        .file(&at("/checkpoint/00000002.json"), cron)
        .file(&at("/checkpoint/00000003.json"), "[1]")
        .file(
            &at("/resume-pending.json"),
            r#"{"v":1,"state":"pending","nonce":"00000003"}"#,
        )
        .file(
            &at("/resume-armed.json"),
            r#"{"v":"1","state":"pending","nonce":"00000004"}"#,
        )
        .file(&at(".jsonl"), stream)
        .file(&at("/boundaries.count"), "n 012\n")
        .step(Step {
            stdin: c.lines.concat().into(),
            ..Step::default()
        });
    let p = all_same(&[case], |c| {
        let native = ["__test", "rollup", "--root", "/"];
        let p = w.run(Who::Perl, &with(c, &["ident"]));
        (p, w.run(Who::Native, &with(c, &native)))
    });
    let (code, out, err) = &p[0][0].0;
    assert_eq!((*code, err.as_slice()), (0, &b""[..]));
    assert_eq!(out.iter().filter(|c| **c == b'\n').count(), n);
}

/// With no flock on the file system the session's state counts as held: the pass does nothing.
#[test]
fn no_flock_is_busy() {
    let w = world("wendflock");
    let main = w.stage().join("helper/main.pl");
    let real = std::fs::read_to_string(&main).unwrap();
    let none =
        "BEGIN { require Errno; *CORE::GLOBAL::flock = sub (*$) { $! = Errno::ENOLCK(); 0 } }\n";
    std::fs::write(&main, format!("{none}{real}")).unwrap();
    let mut s = end(&w, "");
    s.env.push(("STORE_TEST_NO_FLOCK", "1".into()));
    let p = same(&w, &[base("no flock").step(s)]);
    assert!(text(&p[0][0].1, ".off").contains("a01_held"));
}
