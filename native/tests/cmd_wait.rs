//! `wait` against the Perl helper (tests/common/pair.rs): one look at each condition and guard (`--max 0`), the
//! refusals, the usage errors, and a spec that lacks a key. What needs time to pass is in
//! tests/skills_rest.rs (`waits`), on a clock of its own.
#![cfg(unix)]

mod common;

use common::pair::{Case, SID, Stage, case, same};

/// One look.
fn look(want: &str, words: &[&str]) -> Case {
    case(want, &["wait"]).args(words).args(&["--max", "0"])
}

#[test]
fn one_look() {
    let st = Stage::new("wait-look");
    let log = "a\nready now\r\n__exit 3\ncaf\u{e9} \u{2026} x\n";
    let l = |want: &str, words: &[&str]| look(want, words).file("cwd/log", log);
    let mut c = vec![
        l("0 wait: done file:log after 0s\n", &["--for", "file:log"]),
        l(
            "10 wait: pending after 0s (max 0s)",
            &["--for", "file:none"],
        ),
        l("10 ", &["--for", "file:log/x"]),
        l(
            "0 wait: done exit:log after 0s rc=3 line=3\n",
            &["--for", "exit:log"],
        ),
        l(
            "0 wait: done marker:log:ready after 0s line=2 match=ready\n",
            &["--for", "marker:log:ready"],
        ),
        l("10 ", &["--for", "marker:log:nothing"]),
        l(
            "0 wait: done marker:log:caf",
            &["--for", "marker:log:caf\u{e9}"],
        )
        .handed(),
        // the first condition that holds, in the order of the words
        l(
            "0 wait: done file:log",
            &[
                "--for",
                "file:none",
                "--for",
                "file:log",
                "--for",
                "exit:log",
            ],
        ),
        l(
            "0 wait: done file:@D/cwd/log",
            &["--for", "file:@D/cwd/log"],
        ),
        // pids
        l("10 ", &["--for", "pid-exit:@PID"]),
        l(
            "0 wait: done pid-exit:@PID@1 after 0s note=reused\n",
            &["--for", "pid-exit:@PID@1"],
        ),
        l(
            "0 wait: done pid-exit:999999 after 0s note=not-running-at-start\n",
            &["--for", "pid-exit:999999"],
        ),
        l("0 ", &["--for", "pid-exit:999999@5"]),
        l("10 ", &["--for", "pid-exit:1"]),
        // guards
        l(
            "12 wait: ended file:gone (deleted) before file:none or exit:x\n",
            &[
                "--for",
                "file:none",
                "--for",
                "exit:x",
                "--while",
                "file:gone",
            ],
        ),
        l(
            "10 ",
            &[
                "--for",
                "file:none",
                "--while",
                "file:log",
                "--while",
                "pid:@PID",
            ],
        ),
        l(
            "12 wait: ended pid:999999 (gone)",
            &["--for", "file:none", "--while", "pid:999999"],
        ),
        l(
            "12 wait: ended pid:@PID@7 (reused)",
            &["--for", "file:none", "--while", "pid:@PID@7"],
        ),
        l("0 ", &["--for", "file:log", "--while", "file:gone"]),
        l(
            "0 wait: done exit:log after 0s rc=3 line=3 note=pid-unanchored\n",
            &["--for", "pid-exit:@PID", "--for", "exit:log"],
        ),
        // the deadline is the clock's, the cap comes after it
        l(
            "13 wait: overdue deadline ",
            &["--for", "file:none", "--deadline", "1"],
        ),
        l("13 ", &["--for", "file:none", "--deadline", "000000000009"]),
        l("10 ", &["--for", "file:none", "--deadline", "99999999999"]),
        l("0 ", &["--for", "file:log", "--deadline", "1"]),
        l("10 ", &["--for", "exit:none", "--stall", "5"]),
        l("0 ", &["--for=file:log"]),
        l(
            "10 wait: pending after 0s (max 0s)",
            &["--for", "file:none"],
        )
        .without("--max")
        .args(&["--max", "000"]),
    ];
    let end = |want: &str, data: &[u8]| look(want, &["--for", "exit:e"]).file("cwd/e", data);
    c.extend([
        end(
            "0 wait: done exit:e after 0s rc=0 line=2\n",
            b"x\n[exited with code 0]",
        ),
        end("0 wait: done exit:e after 0s killed line=1\n", b"[killed]"),
        end(
            "0 wait: done exit:e after 0s rc=-9 line=1\n",
            b"__exit -9\r\n",
        ),
        end("0 ", b"__exit -0\n"),
        end("0 ", b"__exit 007"),
        end("0 ", b"__exit 123456789012345678901234\n"),
        end("10 ", b" __exit 0\nx __exit 1\n__exit \n__exit 1 \n"),
        end("10 ", b""),
        end("0 ", b"\n\n\n__exit 1\n__exit 2\n"),
        end("0 ", b"\xff\xfe\n__exit 4\n"),
    ]);
    let long = format!("{}needle\u{e9}\u{7}{}\n", "p".repeat(10), "q".repeat(300));
    let m = |want: &str, spec: &str| look(want, &["--for", spec]).file("cwd/m", &long);
    c.extend([
        m("0 wait: done marker:m:needle", "marker:m:needle\u{e9}").handed(),
        m("0 ", "marker:m:[^x]+").handed(),
        m("0 ", "marker:m:q+"),
        look("0 ", &["--for", "marker:m:x+"]).file("cwd/m", b"x\xff\x01y\xc3\n"),
        // a last line without its end is no marker's yet
        look("10 ", &["--for", "marker:m:tail"]).file("cwd/m", "a\ntail"),
        look("0 ", &["--for", "marker:m:tail"]).file("cwd/m", "a\ntail\n"),
        // one line over 4 MiB is not read
        look("10 ", &["--for", "exit:m"]).file("cwd/m", "y".repeat((1 << 22) + 9)),
        look("0 ", &["--for", "exit:m"]).file("cwd/m", "y".repeat((1 << 22) + 9) + "\n__exit 1\n"),
    ]);
    same(&st, &c);
}

#[test]
fn refusals_and_usage() {
    let st = Stage::new("wait-no");
    let l = |want: &str, words: &[&str]| {
        look(want, words)
            .file("cwd/log", "x\n")
            .dir("cwd/d")
            .fifo("cwd/p")
            .link("cwd/l", "p")
    };
    let long = format!("marker:log:{}", "x".repeat(201));
    let fits = format!("marker:log:{}", "\u{e9}".repeat(200));
    let bare = |want: &str, words: &[&str]| case(want, &["wait"]).args(words);
    let mut c = vec![
        l("3 REFUSED: not-regular p\n", &["--for", "exit:p"]),
        l("3 REFUSED: not-regular p\n", &["--for", "marker:p:x"]),
        l("3 REFUSED: not-regular p\n", &["--for", "file:p"]),
        l("3 REFUSED: not-regular l\n", &["--for", "file:l"]),
        l("3 REFUSED: not-regular d\n", &["--for", "exit:d"]),
        l(
            "3 REFUSED: not-regular /dev/null\n",
            &["--for", "exit:/dev/null"],
        ),
        l(
            "3 REFUSED: not-regular d\n",
            &["--for", "file:none", "--while", "file:d"],
        ),
        l("3 REFUSED: unreadable s/x\n", &["--for", "file:s/x"])
            .file("cwd/s/x", "")
            .mode("cwd/s", 0),
        l("3 REFUSED: unreadable c\n", &["--for", "exit:c"])
            .file("cwd/c", "")
            .mode("cwd/c", 0),
        l("0 ", &["--for", "file:c"])
            .file("cwd/c", "")
            .mode("cwd/c", 0),
        l(
            "64 wait: usage: marker regex longer than 200 chars",
            &["--for", &long],
        ),
        l("10 ", &["--for", &fits]).handed(),
        l(
            "64 wait: usage: marker regex holds (?{",
            &["--for", "marker:log:(?{1})"],
        ),
        l(
            "64 wait: usage: marker regex holds (*",
            &["--for", "marker:log:(*FAIL)"],
        ),
        l(
            "64 wait: usage: marker regex holds a wildcard",
            &["--for", r"marker:log:\p{sc=:x:}"],
        ),
        l("64 wait: usage: bad condition nope\n", &["--for", "nope"]),
        l("64 wait: usage: bad condition file:\n", &["--for", "file:"]),
        l(
            "64 wait: usage: bad condition file:a:b\n",
            &["--for", "file:a:b"],
        ),
        l(
            "64 wait: usage: bad condition caf\u{e9}\n",
            &["--for", "caf\u{e9}"],
        ),
        l(
            "64 wait: usage: bad condition pid-exit:x\n",
            &["--for", "pid-exit:x"],
        ),
        l(
            "64 wait: usage: bad pid in pid-exit:0\n",
            &["--for", "pid-exit:0"],
        ),
        l(
            "64 wait: usage: bad pid in pid-exit:012\n",
            &["--for", "pid-exit:012"],
        ),
        l(
            "64 wait: usage: bad pid in pid-exit:12345678901\n",
            &["--for", "pid-exit:12345678901"],
        ),
        l(
            "64 wait: usage: bad guard exit:log\n",
            &["--for", "file:x", "--while", "exit:log"],
        ),
        l(
            "64 wait: usage: bad pid in pid:0\n",
            &["--for", "file:x", "--while", "pid:0"],
        ),
        l(
            "64 wait: usage: --stall needs a marker: or exit:",
            &["--for", "file:x", "--stall", "3"],
        ),
        l(
            "64 wait: usage: unexpected argument extra\n",
            &["--for", "file:x", "extra"],
        ),
    ];
    for bad in ["-1", "x", "7201", "1.5", "", "99999999999999999999999"] {
        c.push(bare(
            "64 wait: usage: --max must be",
            &["--for", "file:x", "--max", bad],
        ));
    }
    for bad in ["0", "x", "7201", ""] {
        c.push(l(
            "64 wait: usage: --stall must be",
            &["--for", "exit:x", "--stall", bad],
        ));
    }
    for bad in ["x", "", "1234567890123", "-4"] {
        c.push(l(
            "64 wait: usage: --deadline must be",
            &["--for", "exit:x", "--deadline", bad],
        ));
    }
    c.extend([
        bare("64 wait: usage: --for <cond> is required\n", &[]),
        bare("64 ", &["--max", "0"]),
        bare("64 ", &["--nope"]),
        bare("64 ", &["--for"]),
        bare("64 ", &["--for", "file:x", "--max"]),
        bare("64 ", &["--fo", "file:x"]),
    ]);
    same(&st, &c);
    // a pattern that only Perl runs, or refuses with words of its own: the call is Perl's from its start
    let perl = |want: &str, re: &str| l(want, &["--for", &format!("marker:log:{re}")]).handed();
    let handed = [
        perl(
            "0 wait: done marker:log:^x$ after 0s line=1 match=x\n",
            "^x$",
        ),
        perl("0 ", r"\bx"),
        perl("10 ", r"\d+"),
        perl("0 ", "(x)"),
    ];
    let _ = SID;
    same(&st, &handed);
}

#[test]
fn another_spec() {
    let st = Stage::new("wait-spec");
    let file = st.plugin.join("assets/handoff-spec.json");
    let whole = std::fs::read_to_string(&file).unwrap();
    let c = [look("", &["--for", "exit:e"]).file("cwd/e", "[killed]\n__exit 5\n")];
    let with = |want: &str, spec: &str| {
        std::fs::write(&file, spec).unwrap();
        same(&st, &c.clone().map(|c| c.wants(want)));
    };
    let changed = |a: &str, b: &str| {
        assert!(whole.contains(a), "{a}");
        whole.replacen(a, b, 1)
    };
    for key in [
        "cond_res",
        "exit_markers",
        "alarm_slack_s",
        "match_text_max_chars",
    ] {
        let spec = changed(&format!("\"{key}\""), "\"other\"");
        with(&format!("3 REFUSED: spec-missing wait.{key}\n"), &spec);
    }
    with(
        "3 REFUSED: spec-missing wait.exit_codes.usage\n",
        &changed("\"usage\": 64", "\"usage\": 256"),
    );
    with(
        "3 REFUSED: spec-missing wait.exit_codes.internal\n",
        &changed("\"internal\": 70", "\"interna\": 70"),
    );
    with("7 wait: done", &changed("\"done\": 0", "\"done\": 7"));
    with("0 wait: done exit:e after 0s killed", &whole);
    with(
        "0 wait: done exit:e after 0s rc=5 line=2",
        &changed("\"means\": \"killed\"", "\"means\": \"x\""),
    );
    with("3 REFUSED: spec-invalid\n", "[]");
    std::fs::remove_file(&file).unwrap();
    same(&st, &c.map(|c| c.wants("3 REFUSED: spec-missing\n")));
}

/// A job whose parent became the helper (a shell that ran `job & store wait ..`): its end is seen, though
/// nobody else reaps it.
#[test]
fn an_ended_child_of_the_helper() {
    const START: &str = "pipe(my $r, my $w); my $p = fork; exit 0 if !$p; close $w; <$r>; \
                         exec @ARGV, 'wait', '--for', \"pid-exit:$p\", '--max', '60'";
    let main = common::pair::repo().join("plugin/helper/main.pl");
    let native = env!("CARGO_BIN_EXE_store").to_string();
    let perl = main.to_str().unwrap().to_string();
    for helper in [vec!["perl".to_string(), perl], vec![native]] {
        let o = std::process::Command::new("perl")
            .args(["-e", START])
            .args(&helper)
            .env("STORE_PLUGIN_ROOT", common::pair::repo().join("plugin"))
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(out.starts_with("wait: done pid-exit:"), "{helper:?}: {o:?}");
    }
}

/// Two starts an hour apart that New York's clock calls the same: each is told from the other.
#[cfg(target_os = "linux")]
#[test]
fn a_start_in_the_hour_set_back() {
    let st = Stage::new("wait-dst");
    let hz = std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output();
    let hz = String::from_utf8(hz.unwrap().stdout).unwrap();
    let hz: i64 = hz.trim().parse().unwrap();
    let (boot, first, second) = (1_762_000_000i64, 1_762_061_400i64, 1_762_065_000i64);
    let call = |want: &str, start: i64, asked: i64| {
        let ticks = (start - boot) * hz;
        look(want, &["--for", &format!("pid-exit:@PID@{asked}")])
            .env("TZ", "America/New_York")
            .env("STORE_TEST_PROC_ROOT", "@D/proc")
            .file("proc/stat", format!("cpu 1\nbtime {boot}\n"))
            .file(
                format!("proc/{}/stat", std::process::id()),
                format!("1 (x) S 1 1 1 0 -1 4194368 95 0 0 0 0 0 0 0 20 0 1 0 {ticks} 1 1\n"),
            )
    };
    let c = [
        call("10 ", first, first),
        call("10 ", second, second),
        call("0 wait: done pid-exit:@PID@", first, second).holds("note=reused"),
        call("0 wait: done pid-exit:@PID@", second, first).holds("note=reused"),
    ];
    same(&st, &c);
}
