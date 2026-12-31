//! `auto` against its Perl twin: the recorded walks of the mod's calls (helper-replies.gen.ts, Perl's
//! answers), walks and damaged records of our own through both, and every usage error.
#![cfg(unix)]

mod common;

use common::fresh_dir;
use common::steps::{
    self, NOW_S, Rng, SID, Scenario, Step, Who, World, call, call_env, differs, file, left_file,
};

const FILE: &str = "w/0b5e7a10-1111-4222-8333-444455556666/auto.json";

/// `auto <verb>` on the watch folder `w` with this --json.
fn auto(verb: &str, json: &str) -> Step {
    call(&["auto", verb, "--sid", SID, "--dir", "$D/w", "--json", json])
}

/// The strings of a line of a generated list: `["a", "b", 0],`; a number as its text.
fn strings(line: &str) -> Vec<String> {
    let (mut out, mut it) = (Vec::new(), line.chars().peekable());
    while let Some(c) = it.next() {
        if c.is_ascii_digit() {
            let mut n = c.to_string();
            while let Some(d) = it.next_if(char::is_ascii_digit) {
                n.push(d);
            }
            out.push(n);
        }
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        loop {
            match it.next().expect("a closed string") {
                '"' => break,
                '\\' => match it.next().unwrap() {
                    'n' => s.push('\n'),
                    'u' => {
                        let hex: String = (0..4).map(|_| it.next().unwrap()).collect();
                        s.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
                    }
                    c => s.push(c),
                },
                c => s.push(c),
            }
        }
        out.push(s);
    }
    out
}

/// The lines of a list of the recorded replies.
fn recorded(name: &str) -> Vec<String> {
    let f = steps::repo().join("plugin/tests/unit/_gen/helper-replies.gen.ts");
    let all = std::fs::read_to_string(f).unwrap();
    let from = all.find(&format!("export const {name}:")).unwrap();
    let lines = all[from..].lines().skip(1);
    lines
        .take_while(|l| *l != "]")
        .map(str::to_string)
        .collect()
}

/// The recorded walks as scenarios, each step's recorded reply (empty for one that is no call).
fn walks() -> Vec<(Scenario, Vec<String>)> {
    let (mut out, mut steps, mut replies) = (Vec::new(), Vec::new(), Vec::new());
    for l in recorded("AUTO_WALKS") {
        if l.starts_with("  [") {
            let s = strings(&l);
            let [verb, args, reply] = &s[..] else {
                panic!("{l}")
            };
            match verb.as_str() {
                "transcript" => {
                    let ms: i64 = reply.parse().unwrap();
                    let row = format!(
                        "{{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"Go on. \
                         [{args}]\"}},\"timestamp\":\"{}\"}}\n",
                        utc(ms / 1000)
                    );
                    steps.push(Step::Dir("home/.claude/projects/walks".into(), 0o700));
                    let p = format!("home/.claude/projects/walks/{SID}.jsonl");
                    steps.push(Step::More(p, row.into_bytes()));
                }
                "cut" => steps.push(file(FILE, args)),
                _ => {
                    steps.push(auto(verb, args));
                    replies.push(reply.clone());
                }
            }
        } else if l.starts_with(" ]") {
            let name = format!("walk {}", out.len());
            let own = std::mem::take(&mut steps);
            out.push(((name, own), std::mem::take(&mut replies)));
        }
    }
    out
}

fn utc(t: i64) -> String {
    let day = t - t.rem_euclid(86400);
    let s = t - day;
    // 2026-10-21 is day 20747
    let d = day / 86400 - 20_747;
    let (m, d) = if d < 11 { (10, 21 + d) } else { (11, d - 10) };
    format!(
        "2026-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// What the mod's tests hold as Perl's answers, given by the native helper.
#[test]
fn the_recorded_walks_have_the_same_replies() {
    let w = World::new("auto-walks");
    let all = walks();
    assert!(all.len() > 20, "{} walks", all.len());
    let d = fresh_dir("auto-walk");
    let mut n = 0;
    for ((name, steps), replies) in &all {
        let ran = w.run(Who::Native, &d, steps);
        for (i, (((code, out, err), _), want)) in ran.iter().zip(replies).enumerate() {
            let out = String::from_utf8_lossy(out);
            assert_eq!((*code, &err[..]), (0, &b""[..]), "{name} call {i}");
            assert_eq!(out.trim_end(), want, "{name} call {i}");
            n += 1;
        }
    }
    assert!(n > 600, "{n} calls");
    // the recorded refusals: malformed fields, exit 64
    let args = recorded("AUTO_ARGS");
    let calls = args.iter().map(|l| strings(l));
    let calls: Vec<Vec<String>> = calls.filter(|s| s.len() == 3).collect();
    assert!(calls.len() > 500, "{} calls", calls.len());
    let steps: Vec<Step> = calls.iter().map(|s| auto(&s[0], &s[1])).collect();
    for (r, s) in w.run(Who::Native, &d, &steps).iter().zip(&calls) {
        assert_eq!(r.0.0.to_string(), s[2], "{s:?}");
    }
}

/// The recorded walks through Perl too: the files after each call.
#[test]
fn the_recorded_walks_leave_the_same_files() {
    let w = World::new("auto-files");
    let all: Vec<Scenario> = walks().into_iter().map(|(s, _)| s).collect();
    let ran = w.same(&all);
    let last = &ran[0].last().unwrap().1;
    assert!(left_file(last, "/auto.json").starts_with(b"{\"acted\":"));
    let mode = last.iter().find(|(p, ..)| p.ends_with("auto.json"));
    assert_eq!(mode.unwrap().1, 0o600);
}

#[test]
fn a_difference_is_found() {
    let w = World::new("auto-self");
    let step = |gen_: u8| {
        let base = base(1, 1, NOW_S * 1000);
        vec![auto(
            "pause",
            &format!("{{{base},\"reason\":\"cap\",\"gen\":{gen_}}}"),
        )]
    };
    let (p, n) = w.both(0, &step(0));
    assert_eq!(differs(&step(0), &n, &p), None);
    let (_, n) = w.both(0, &step(1));
    assert!(differs(&step(0), &n, &p).unwrap().contains("held"));
}

/// What every call carries: load, process, now.
fn base(load: usize, process: usize, now: i64) -> String {
    let (pid, start) = [
        ("999999991", "long ago"),
        ("1", ""),
        ("1", "there"),
        ("", ""),
    ][process];
    format!(
        "\"load\":\"l{load}\",\"pid\":\"{pid}\",\"start\":\"{start}\",\"born\":{load},\
         \"now\":{now},\"max\":2,\"rnd\":\"{now:08x}\""
    )
}

/// Steps drawn at random, more kinds of each than the recorded walks hold: odd processes, a missing or
/// a wrong generation, `max` 0, ids that were used, a transcript that has some of them, a cut record.
#[test]
fn walks_at_random_are_the_same() {
    let w = World::new("auto-random");
    let mut all = Vec::new();
    for seed in 0..60u64 {
        let mut r = Rng(seed * 7919 + 13);
        let mut now = NOW_S * 1000;
        let mut steps = Vec::new();
        let mut gen_ = 0;
        for k in 0..28 {
            now += *r.pick(&[10, 10, 60_000, 60_000, 900_000, 3_600_000, 14_400_000]);
            let load = *r.pick(&[1, 1, 1, 2, 2, 3]);
            let mut o = base(load, *r.pick(&[1, 1, 1, 1, 2, 0, 3]), now);
            if r.next(12) == 0 {
                o = o.replace("\"max\":2", "\"max\":0");
            }
            let id = format!("c-{}", r.next(5));
            let g = *r.pick(&[gen_, gen_, gen_, 0, 1, -1]);
            let left = *r.pick(&["null", "\"finished\"", "\"asks-user\""]);
            let at = now - *r.pick(&[0, 0, 0, 70_000, 5_000_000]);
            let there = *r.pick(&[
                "{\"turn\":0,\"dialogs\":[],\"draft\":0}",
                "{\"turn\":0,\"dialogs\":[],\"draft\":false}",
                "{\"turn\":1,\"dialogs\":[],\"draft\":0}",
                "{\"turn\":0,\"dialogs\":[\"ag1\",{\"b\":1}],\"draft\":1}",
            ]);
            let bit = |r: &mut Rng| r.next(2);
            let verb = *r.pick(&[
                "open",
                "interrupt",
                "interrupt",
                "there",
                "turn",
                "turn",
                "done",
                "done",
                "seen",
                "compacted",
                "settle",
                "pend",
                "pend",
                "reserve",
                "reserve",
                "reserve",
                "authorise",
                "authorise",
                "sent",
                "sent",
                "unsent",
                "pause",
                "cycle",
                "evidence",
                "evidence",
                "lift",
            ]);
            let kind = *r.pick(&["continue", "continue", "resume", "digest", "handoff"]);
            // the place that a reserve gave holds its own rnd as the token: `now` of that call
            let own = match verb {
                "open" => {
                    let import = "\"import\":{\"stamps\":[1792580000000,\"1792580100000\"],\
                                  \"halt\":{\"reason\":\"cap\",\"left\":\"finished\"}}";
                    let import = if r.next(4) == 0 { import } else { "\"x\":1" };
                    format!("\"at\":{at},{import}")
                }
                "interrupt" => {
                    gen_ += 1;
                    let how = r.pick(&[
                        "message", "message", "message", "esc", "esc", "clear", "exit",
                    ]);
                    format!("\"how\":\"{how}\",\"at\":{at},\"runs\":{}", bit(&mut r))
                }
                "there" => match r.next(3) {
                    0 => format!("\"there\":{there}"),
                    1 => format!("\"there\":{there},\"left\":{left}"),
                    _ => format!("\"answered\":{at},\"runs\":{}", bit(&mut r)),
                },
                "turn" => match r.next(4) {
                    0 => format!("\"calls\":{}", r.next(5)),
                    1 => "\"note\":1".into(),
                    _ => format!(
                        "\"kind\":\"{}\",\"why\":\"precompact\",\"turn\":\"t{k}\",\"led\":{}",
                        r.pick(&["continue", "handoff", "person", "other"]),
                        ["true", "false"][bit(&mut r)]
                    ),
                },
                "done" => format!(
                    "\"answer\":{},\"gen\":{g},\"left\":{left},\"closes\":{},\"led\":{},\"there\":{there}",
                    bit(&mut r),
                    bit(&mut r),
                    bit(&mut r)
                ),
                "settle" => format!("\"id\":\"{id}\",\"early\":{}", bit(&mut r)),
                "seen" => format!("\"id\":\"{id}\""),
                "compacted" => format!(
                    "\"id\":\"{id}\",\"finished\":{},\"free\":{},\"user\":{}",
                    bit(&mut r),
                    bit(&mut r),
                    bit(&mut r)
                ),
                "pend" => format!(
                    "\"id\":\"{id}\",\"kind\":\"continue\",\"gen\":{g},\"due\":{},\"left\":{left},\
                     \"early\":{},\"asks\":{},\"after\":\"auto\"",
                    now + *r.pick(&[0, 600_000]),
                    bit(&mut r),
                    r.next(3)
                ),
                "reserve" => format!("\"id\":\"{id}\",\"kind\":\"{kind}\",\"gen\":{g}"),
                "authorise" => format!(
                    "\"id\":\"{id}\",\"kind\":\"{kind}\",\"gen\":{g},\"token\":\"{:08x}\",\"why\":\"idle\"",
                    now - 10
                ),
                "sent" => format!(
                    "\"id\":\"{id}\",\"at\":{at},\"refused\":{},\"unsure\":{},\"drop\":{}",
                    bit(&mut r),
                    usize::from(r.next(4) == 0),
                    bit(&mut r)
                ),
                "unsent" => format!(
                    "\"id\":\"{id}\",\"token\":\"{:08x}\",\"drop\":{}",
                    now - 10,
                    bit(&mut r)
                ),
                "pause" => format!(
                    "\"reason\":\"{}\",\"gen\":{g},\"left\":{left}",
                    r.pick(&["cap", "thrash", "2-nonok"])
                ),
                "evidence" => format!(
                    "\"gen\":{g},{}",
                    r.pick(&[
                        "\"verdict\":0",
                        "\"verdict\":1",
                        "\"compacted\":1",
                        "\"target\":1",
                        "\"target\":0",
                        "\"noted\":1"
                    ])
                ),
                "lift" => format!("\"at\":{at}"),
                _ => "\"x\":null".into(),
            };
            steps.push(auto(verb, &format!("{{{o},{own}}}")));
            // a reserve is mostly followed by its yes, with the place's token
            if verb == "reserve" && r.next(3) > 0 {
                let own = format!(
                    "\"id\":\"{id}\",\"kind\":\"{kind}\",\"gen\":{g},\"token\":\"{now:08x}\""
                );
                now += 10;
                let o = base(load, 1, now);
                steps.push(auto("authorise", &format!("{{{o},{own}}}")));
            }
            if r.next(9) == 0 {
                let row = format!("{{\"type\":\"user\",\"c\":\"[{id}]\"}}\n");
                let p = format!(
                    "home/.claude/projects/{}/{SID}.jsonl",
                    r.pick(&["a", "a", "a", "b"])
                );
                let dir = p.rsplit_once('/').unwrap().0.to_string();
                steps.push(Step::Dir(dir, 0o700));
                steps.push(Step::More(p, row.into_bytes()));
            }
            if r.next(40) == 0 {
                steps.push(file(FILE, "{\"v\":2,\"rev\""));
            }
        }
        all.push((format!("seed {seed}"), steps));
    }
    let ran = w.same(&all);
    // the draws reach most kinds of answer (the recorded walks: all)
    let mut seen = std::collections::BTreeSet::new();
    for r in ran.iter().flatten() {
        let out = String::from_utf8_lossy(&r.0.1).into_owned();
        let from = out.find("\"r\":\"").map(|i| i + 5);
        let word = from.and_then(|i| out[i..].split('"').next());
        seen.extend(word.map(str::to_string));
    }
    for want in [
        "ok", "other", "stale", "took", "taken", "halted", "paused", "on", "graver", "none",
        "mine", "old",
    ] {
        assert!(seen.contains(want), "no walk gives {want}: {seen:?}");
    }
}

/// A record that was there: of every damaged form it is put aside or used as Perl does.
#[test]
fn records_that_were_there() {
    let w = World::new("auto-records");
    let good = |more: &str| {
        format!(
            "{{\"v\":2,\"rev\":3,\"gen\":1,\"acted\":0,\"actor\":null,\"procs\":[],\"op\":null,\
             \"turn\":null,\"halt\":null,\"nonok\":0,\"refills\":[],\"noted\":0,\"sends\":[],\
             \"floor\":0,\"lost\":0{more}}}\n"
        )
    };
    let op = "{\"id\":\"c-1\",\"kind\":\"continue\",\"after\":null,\"gen\":1,\"state\":\"pending\",\
              \"due\":1,\"seen\":1,\"left\":null,\"retry\":0,\"of\":null,\"early\":0,\"asks\":0,\
              \"token\":null,\"by\":null,\"at\":null}";
    let records: Vec<Vec<u8>> = vec![
        good("").into(),
        good(",\"unknown\":{\"b\":[1.5,null,true],\"a\":\"\\u00e9\"}").into(),
        good(&format!(",\"op\":{op}")).into(),
        good(&format!(",\"op\":{}", op.replace("pending", "gone"))).into(),
        good(&format!(",\"op\":{}", op.replace("continue", "work"))).into(),
        good(",\"op\":[]").into(),
        good(",\"op\":{}").into(),
        good(",\"procs\":[{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"born\":1}]").into(),
        good(",\"procs\":[1]").into(),
        good(",\"procs\":{}").into(),
        good(",\"v\":\"2\"").into(),
        good(",\"v\":3").into(),
        good(",\"v\":true").into(),
        good(",\"gen\":-1").into(),
        good(",\"gen\":1.5").into(),
        good(",\"gen\":null").into(),
        good(",\"lost\":[]").into(),
        good(",\"halt\":0").into(),
        good(",\"noted\":5,\"v\":4").into(),
        good(",\"halt\":{\"reason\":\"cap\"},\"v\":4").into(),
        good(",\"lost\":1792580000000,\"noted\":1792580000000").into(),
        good(",\"lost\":1792580000000,\"floor\":1792580000001").into(),
        b"".to_vec(),
        b"{".to_vec(),
        b"[]".to_vec(),
        b"null".to_vec(),
        b"{\"v\":2}".to_vec(),
        b"\xff\xfe".to_vec(),
        good(",\"x\":\"\u{e9}\"").into_bytes(),
        [good("").as_bytes(), b"x"].concat(),
    ];
    let now = NOW_S * 1000;
    let step = |verb: &str, own: &str| auto(verb, &format!("{{{},{own}}}", base(1, 1, now)));
    let mut all = Vec::new();
    for (i, rec) in records.iter().enumerate() {
        for (verb, own) in [
            ("open", format!("\"at\":{now}")),
            ("interrupt", format!("\"how\":\"message\",\"at\":{now}")),
            ("compacted", "\"id\":\"c-1\"".into()),
            (
                "reserve",
                "\"id\":\"c-1\",\"kind\":\"continue\",\"gen\":1".into(),
            ),
        ] {
            let mut steps = vec![file(FILE, rec), step(verb, &own)];
            steps.push(step("seen", "\"id\":\"c-1\""));
            all.push((format!("record {i} {verb}"), steps));
        }
    }
    // no record: a verb that changes nothing still leaves the first one; what a cut write left goes
    let dir = FILE.strip_suffix("/auto.json").unwrap();
    let old = format!("{dir}/auto.json.tmp-1-aaaa");
    let new = format!("{dir}/auto.json.tmp-2-bbbb");
    for verb in ["cycle", "interrupt"] {
        let own = "\"how\":\"message\",\"at\":5";
        let mut steps = vec![file(&old, "x"), Step::Old(old.clone(), 90), file(&new, "x")];
        steps.push(step(verb, own));
        steps.push(step("evidence", "\"noted\":1"));
        all.push((format!("left over {verb}"), steps));
    }
    // a record that cannot be read, a folder in its place, a folder that cannot be made
    let one = step("cycle", "\"x\":1");
    all.push((
        "unreadable".into(),
        vec![Step::File(FILE.into(), good("").into(), 0), one.clone()],
    ));
    all.push((
        "a folder".into(),
        vec![Step::Dir(FILE.into(), 0o700), one.clone()],
    ));
    all.push(("a file above".into(), vec![file("w", "x"), one.clone()]));
    all.push((
        "a lock that is a folder".into(),
        vec![Step::Dir(format!("{dir}/auto.lock"), 0o700), one],
    ));
    w.same(&all);
}

/// The calls the command refuses, and the ones without `--dir`: the settings say where the folder is.
#[test]
fn usage_errors_and_the_folder_from_the_settings() {
    let w = World::new("auto-usage");
    let ok = format!("{{{}}}", base(1, 1, NOW_S * 1000));
    let with = |more: &str| format!("{{{},{more}}}", base(1, 1, NOW_S * 1000));
    let long = "a".repeat(65);
    let jsons: Vec<(&str, String)> = vec![
        ("cycle", "[]".into()),
        ("cycle", "{".into()),
        ("cycle", String::new()),
        ("cycle", "{}".into()),
        ("cycle", ok.replace("\"max\":2", "\"max\":\"2\"")),
        ("cycle", ok.replace("\"max\":2", "\"max\":2.0")),
        ("cycle", ok.replace("\"max\":2", "\"max\":1e2")),
        ("cycle", ok.replace("\"max\":2", "\"max\":true")),
        ("cycle", ok.replace("\"max\":2", "\"max\":null")),
        ("cycle", ok.replace("\"pid\":\"1\"", "\"pid\":1")),
        ("cycle", ok.replace("\"pid\":\"1\",", "")),
        ("cycle", ok.replace("\"load\":\"l1\"", "\"load\":\"L1\"")),
        ("cycle", ok.replace("\"load\":\"l1\"", "\"load\":7")),
        (
            "cycle",
            ok.replace("\"load\":\"l1\"", &format!("\"load\":\"{long}\"")),
        ),
        ("cycle", with("\"gen\":-1")),
        ("cycle", with("\"due\":-1")),
        ("cycle", with("\"note\":null")),
        ("cycle", with("\"id\":null")),
        ("cycle", with("\"id\":\"a\\n\"")),
        ("cycle", with("\"token\":5")),
        ("cycle", with("\"kind\":\"person\"")),
        ("cycle", with("\"reason\":\"caps\"")),
        ("cycle", with("\"there\":5")),
        ("cycle", with("\"there\":{\"dialogs\":[]}")),
        ("turn", ok.clone()),
        ("turn", with("\"kind\":\"digest\"")),
        ("turn", with("\"kind\":\"person\",\"how\":\"never\"")),
        ("there", ok.clone()),
        ("there", with("\"there\":{\"dialogs\":{}}")),
        ("interrupt", with("\"at\":5")),
        ("interrupt", with("\"how\":\"message\"")),
        ("reserve", with("\"id\":\"a\",\"kind\":\"continue\"")),
        ("sent", with("\"at\":5")),
        ("pause", ok.clone()),
        ("lift", ok.clone()),
    ];
    let mut all: Vec<Scenario> = jsons
        .iter()
        .map(|(v, j)| (format!("{v} {j}"), vec![auto(v, j)]))
        .collect();
    let words: Vec<Vec<&str>> = vec![
        vec!["auto"],
        vec!["auto", "none"],
        vec!["auto", "Cycle"],
        vec!["auto", "cycle"],
        vec!["auto", "cycle", "--json"],
        vec!["auto", "cycle", "--json", ""],
        vec!["auto", "cycle", "--json", &ok],
        vec!["auto", "cycle", "--json", &ok, "--dir", "w"],
        vec!["auto", "cycle", "--json", &ok, "--dir", ""],
        vec!["auto", "cycle", "--json", &ok, "--dir", "$D/w"],
        vec![
            "auto", "cycle", "--json", &ok, "--dir", "$D/w", "--sid", "unknown",
        ],
        vec![
            "auto", "cycle", "--json", &ok, "--dir", "$D/w", "--sid", "a/b",
        ],
        vec![
            "auto",
            "cycle",
            "--json",
            &ok,
            "--dir",
            "$D/w",
            "--sid",
            "${CLAUDE_SESSION_ID}",
        ],
        vec!["auto", "cycle", "--json", &ok, "--sid", "unknown"],
        vec!["auto", "cycle", "--json", &ok, "--sid", "a/b"],
        vec![
            "auto",
            "cycle",
            "--json",
            &ok,
            "--sid",
            "${CLAUDE_SESSION_ID}",
        ],
        vec![
            "auto",
            "cycle",
            "--json",
            &ok,
            "--sid",
            SID,
            "--keep-days",
            "3",
        ],
        vec!["auto", "cycle", "--json", &ok, "--sid", SID, "--none", "3"],
        vec!["auto", "cycle", "--json", &ok, "--sid", SID],
        vec![
            "auto", "cycle", "--json", &ok, "--sid", SID, "--root", "$D/r",
        ],
        vec![
            "auto",
            "cycle",
            "--json",
            &ok,
            "--sid",
            SID,
            "--log-dir",
            "$D/l",
        ],
        vec![
            "auto",
            "cycle",
            "--json",
            &ok,
            "--sid",
            SID,
            "--log-dir",
            "relative",
        ],
        vec![
            "auto",
            "cycle",
            "--json",
            &ok,
            "--sid",
            SID,
            "--log-dir",
            "/",
        ],
    ];
    all.extend(words.iter().map(|x| (x.join(" "), vec![call(x)])));
    // the settings' own folder, and one inside a git work tree
    let set = |json: &str| {
        file(
            "home/.claude/settings.json",
            json.replace("NAME", &w.brand()),
        )
    };
    let cycle = ["auto", "cycle", "--json", &ok, "--sid", SID];
    let options = |o: &str| format!("{{\"pluginConfigs\":{{\"NAME@x\":{{\"options\":{{{o}}}}}}}}}");
    all.push((
        "log_dir set".into(),
        vec![
            set(&options("\"log_dir\":\"$D/logs\"")),
            call(&cycle),
            call(&cycle),
        ],
    ));
    all.push((
        "log_dir in a work tree".into(),
        vec![
            file("tree/.git/HEAD", "ref: refs/heads/main\n"),
            Step::Dir("tree/.git/objects".into(), 0o700),
            Step::Dir("tree/.git/refs".into(), 0o700),
            set(&options("\"log_dir\":\"$D/tree/logs\"")),
            call(&cycle),
        ],
    ));
    all.push((
        "root in .planning".into(),
        vec![call(&[&cycle[..], &["--root", "$D/.planning/w"]].concat())],
    ));
    let odd = [&cycle[..], &["--root", "relative"]].concat();
    all.push((
        "nowhere to write".into(),
        vec![call_env(&odd, b"", &[("HOME", "$D/x/.planning/acct")])],
    ));
    all.push((
        "no home".into(),
        vec![call_env(&cycle, b"", &[("HOME", "/dev/null/x")])],
    ));
    let ran = w.same(&all);
    let codes: Vec<i32> = ran.iter().map(|r| r[0].0.0).collect();
    for code in [0, 3, 64] {
        assert!(codes.contains(&code), "no call exits {code}: {codes:?}");
    }
}

/// An `import` of a shape Perl dies on ends the call with nothing written; where it is not read, or is
/// empty, the load opens.
#[test]
fn an_import_that_is_damaged() {
    let w = World::new("auto-import");
    let open = |import: &str| {
        let more = format!("\"at\":1792580000000,\"import\":{import}}}");
        auto(
            "open",
            &format!("{{{},{more}", base(0, 0, 1_792_580_000_000)),
        )
    };
    let d = fresh_dir("auto-import-own");
    for (import, dies) in [
        ("{\"stamps\":\"bad\"}", true),
        ("{\"stamps\":{}}", true),
        ("{\"stamps\":true}", true),
        ("{\"halt\":\"cap\"}", true),
        ("{\"halt\":[]}", true),
        ("[]", true),
        ("\"x\"", true),
        ("7", true),
        ("{\"stamps\":[]}", false),
        ("{\"stamps\":0,\"halt\":\"\"}", false),
        ("{\"stamps\":false}", false),
        ("{}", false),
        ("\"\"", false),
        ("false", false),
        ("null", false),
    ] {
        let steps = [open("null"), open(import)];
        // a record that is there, and none
        for steps in [&steps[..], &steps[1..]] {
            let [p, n] = [Who::Perl, Who::Native].map(|who| w.run(who, &d, steps));
            for (i, (p, n)) in p.iter().zip(&n).enumerate() {
                let what = format!("{import}, call {i} of {}", steps.len());
                assert_eq!((p.0.0, &p.0.1), (n.0.0, &n.0.1), "{what}");
                assert_eq!(p.1, n.1, "{what}");
                if i == steps.len() - 1 && steps.len() == 1 {
                    assert_eq!(p.0.0, if dies { 70 } else { 0 }, "{what}");
                }
            }
        }
    }
}
