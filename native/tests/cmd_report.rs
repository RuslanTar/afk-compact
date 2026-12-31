//! `report` and `report verify` against cmd/report.pl: whole calls through both helpers over the same files
//! (common/twin.rs). A zip is compared by its entries: name, time, form, attributes and bytes, the
//! manifest's time spent and runtime apart. Perl stores its entries here unless a case says otherwise, so
//! the size limit cuts the same rows on both sides.
#![cfg(unix)]

mod common;

use common::twin::{self, Case, Left, Ran, Step, Who, World};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

const SALT: [u8; 32] = *b"0123456789abcdef0123456789abcdef";
const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
const ZIP: &str = "report-2026-10-21_13-05-12-00112233.zip";

fn brand() -> String {
    let raw = std::fs::read_to_string(twin::repo().join("plugin/.claude-plugin/plugin.json"));
    let raw = raw.unwrap();
    let at = raw.find("\"name\"").unwrap();
    raw[at..].split('"').nth(3).unwrap().to_string()
}

// ------------------------------------------------------------------ zips

fn n16(b: &[u8], p: usize) -> usize {
    usize::from(u16::from_le_bytes([b[p], b[p + 1]]))
}

fn n32(b: &[u8], p: usize) -> usize {
    u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize
}

/// A stored zip as text: a line per entry with its headers' fixed parts, then its bytes.
fn listing(z: &[u8]) -> Vec<u8> {
    let end = z.windows(4).rposition(|w| w == b"PK\x05\x06");
    let end = end.expect("an end record");
    let mut p = n32(z, end + 16);
    let mut out = format!("{} entries\n", n16(z, end + 10)).into_bytes();
    for _ in 0..n16(z, end + 10) {
        let (size, name) = (n32(z, p + 24), n16(z, p + 28));
        let at = n32(z, p + 42);
        let head = format!(
            "== {:?} local {:?} ext {:o} {}\n",
            &z[p + 4..p + 16],
            &z[at + 4..at + 14],
            n32(z, p + 38),
            z[p + 46..p + 46 + name].escape_ascii()
        );
        out.extend(head.bytes());
        if n16(z, p + 10) == 0 {
            let body = &z[at + 30 + name..at + 30 + name + size];
            out.extend(plain(body));
        } else {
            out.extend(b"(deflated)\n");
        }
        p += 46 + name;
    }
    out
}

/// The manifest without what differs between two runs: the time spent and the runtime.
fn plain(body: &[u8]) -> Vec<u8> {
    let Ok(t) = std::str::from_utf8(body) else {
        return body.to_vec();
    };
    if !t.contains("\"export_schema\":") {
        return body.to_vec();
    }
    let mut t = t.to_string();
    for (key, end) in [("\"ms\":", ","), ("\"runtime\":", ",")] {
        let at = t.find(key).unwrap() + key.len();
        let n = t[at..].find(end).unwrap();
        t.replace_range(at..at + n, "_");
    }
    t.into_bytes()
}

/// The answers with each zip as its listing, and without the zip's size (the manifest's time spent).
fn read_zips(ran: Ran) -> Ran {
    let one = |mut l: Left| {
        for (p, _, d) in &mut l {
            if p.to_str().is_some_and(|p| p.ends_with(ZIP))
                && let Some(d) = d
                && d.starts_with(b"PK")
            {
                *d = listing(d);
            }
        }
        l
    };
    let line = |out: Vec<u8>| -> Vec<u8> {
        let Some(at) = out.windows(5).position(|w| w == b".zip ") else {
            return out;
        };
        if !out.starts_with(b"REPORT ") {
            return out;
        }
        let end = at + out[at..].iter().position(|c| *c == b'\n').unwrap();
        let dry: &[u8] = if out[at..end].ends_with(b"written)") {
            b" (dry run)"
        } else {
            b""
        };
        [&out[..at], b".zip", dry, &out[end..]].concat()
    };
    ran.into_iter()
        .map(|((code, out, err), l)| ((code, line(out), err), one(l)))
        .collect()
}

fn same(w: &World, all: &[Case]) -> Vec<Ran> {
    let run = |who, c: &Case| read_zips(w.run(who, c));
    twin::all_same(all, |c| (run(Who::Perl, c), run(Who::Native, c)))
}

// ------------------------------------------------------------------ calls

/// `report` with this handoff root, with no git and stored entries.
fn call(w: &World, args: &[&str]) -> Step {
    let mut a = vec!["report".to_string()];
    a.extend(
        args.iter()
            .map(|s| s.replace("{d}", w.dir.to_str().unwrap())),
    );
    Step {
        args: a,
        env: vec![
            ("CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", w.at("w").into()),
            ("STORE_TEST_ZIP_STORE", "1".into()),
            ("STORE_TEST_NO_GIT", "1".into()),
        ],
        ..Step::default()
    }
}

impl Step2 for Step {
    fn env(mut self, k: &'static str, v: &str) -> Step {
        self.env.retain(|(n, _)| *n != k);
        self.env.push((k, v.into()));
        self
    }
}

trait Step2 {
    fn env(self, k: &'static str, v: &str) -> Step;
}

/// A case whose salt and install id are there, with one session's log.
fn case(name: &str) -> Case {
    Case::new(name)
        .file("w/.watch/export-salt", SALT)
        .file("w/.watch/install-id", "00112233aabbccdd\n")
        .file(
            &format!("w/.watch/{SID}.classic.jsonl"),
            concat!(
                r#"{"v":1,"ts":"2026-10-21T10:00:00+02:00","ev":"thrash","sid":"s-1","compactions":2,"extra":1}"#,
                "\n",
                r#"{"v":1,"ts":"2026-10-19T10:00:00+02:00","ev":"smoke_pass","sid":"s-1","version":"2.1.300","cc_version":"2.1.300"}"#,
                "\n"
            ),
        )
        .dir("home/Downloads")
}

fn zip_of(r: &Ran, step: usize) -> String {
    let l = &r[step].1;
    let z = l
        .iter()
        .find(|(p, _, _)| p.extension().is_some_and(|e| e == "zip"));
    String::from_utf8_lossy(z.unwrap().2.as_ref().unwrap()).into_owned()
}

fn out(r: &Ran, step: usize) -> String {
    String::from_utf8_lossy(&r[step].0.1).into_owned()
}

/// The user's settings file with one option.
fn options(key: &str, value: &str) -> String {
    let own = format!("{{\"options\":{{\"{key}\":\"{value}\"}}}}");
    format!("{{\"pluginConfigs\":{{\"{}@m\":{own}}}}}", brand())
}

#[test]
fn usage_errors() {
    let w = World::new("report-usage");
    let bad: &[&[&str]] = &[
        &["x"],
        &["--since"],
        &["--since", "31d "],
        &["--since", "0d"],
        &["--since", "123456d"],
        &["--since="],
        &["--since", "2026-02-31"],
        &["--since", "2025-02-29"],
        &["--since", "2026-13-01"],
        &["--since", "2026-10-00"],
        &["--since", "2026-10-1"],
        &["--out"],
        &["--out", ""],
        &["--out="],
        &["--max-mb"],
        &["--max-mb", "0"],
        &["--max-mb", "12345"],
        &["--max-mb=0"],
        &["--dry-run", "verify"],
        &["--with-summaries=1"],
        &["verify"],
        &["verify", "--zip"],
        &["verify", "--zip", ""],
        &["verify", "--zip="],
        &["verify", "x"],
        &["verify", "--dry-run"],
    ];
    let all: Vec<Case> = bad
        .iter()
        .map(|a| case(&format!("{a:?}")).step(call(&w, a)))
        .collect();
    for r in same(&w, &all) {
        assert_eq!(r[0].0.0, 64);
    }
}

#[test]
fn normal_calls() {
    let w = World::new("report-normal");
    let one = |name: &str, args: &[&str]| case(name).step(call(&w, args));
    let mut all = vec![
        one("dry", &["--dry-run"]),
        one("real", &[]),
        one("since days", &["--since", "1d"]),
        one("since a day", &["--since=2026-10-20", "--dry-run"]),
        one("since a leap day", &["--since", "2024-02-29"]),
        one("since later", &["--since", "2027-01-01"]),
        one("out", &["--out", "{d}/home"]),
        one(
            "out twice",
            &["--out={d}/w", "--out", "{d}/home", "--max-mb=3"],
        ),
        one("no such out", &["--out", "{d}/none"]),
        one("out is a file", &["--out", "{d}/w/.watch/install-id"]),
        one("dry, no such out", &["--out", "{d}/none", "--dry-run"]),
        one(
            "both kinds, none there",
            &["--with-summaries", "--with-handoffs"],
        ),
        Case::new("nothing there").step(call(&w, &["--dry-run"])),
        case("nothing logged")
            .file(&format!("w/.watch/{SID}.classic.jsonl"), "")
            .step(call(&w, &[])),
        case("no downloads: under the logs")
            .file("home/Downloads/.git/x", "")
            .step(call(&w, &[])),
        case("the name is taken")
            .file(&format!("home/Downloads/{}-{ZIP}", brand()), "mine")
            .step(call(&w, &[])),
        case("twice").step(call(&w, &[])).step(call(&w, &[])),
        case("a short salt")
            .file("w/.watch/export-salt", "short")
            .step(call(&w, &[])),
        case("a bad id")
            .file("w/.watch/install-id", "XYZ")
            .step(call(&w, &[]))
            .step(call(&w, &["--dry-run"])),
        case("another log folder")
            .file(
                "x/logs/a-1.jsonl",
                "{\"ev\":\"thrash\",\"compactions\":4}\n",
            )
            .file("x/logs/export-salt", SALT)
            .file("x/logs/install-id", "00112233aabbccdd\n")
            .step(call(&w, &[]).env("CLAUDE_PLUGIN_OPTION_LOG_DIR", &w.at("x/logs//"))),
        case("the notice was shown")
            .file("w/.watch/notice/watcher-1.shown", "")
            .step(call(&w, &[]).env("CLAUDE_PLUGIN_OPTION_WATCHER", "off")),
    ];
    for (name, home) in [("no home", ""), ("a home with a slash", "home//")] {
        let home = if home.is_empty() {
            String::new()
        } else {
            w.at(home)
        };
        let c = case(name).file("w/r1/b1/compact/a.md", "a summary\n");
        all.push(c.step(call(&w, &["--with-summaries"]).env("HOME", &home)));
    }
    all.push(one("a relative folder", &["--out", "home/../home"]));
    // a home whose Downloads is no folder of its own
    let mut home = call(&w, &[]);
    home = home.env("HOME", &w.at("x"));
    all.push(case("no downloads").dir("x").step(home));
    let ran = same(&w, &all);
    let find = |n: &str| &ran[all.iter().position(|c| c.name == n).unwrap()];
    assert!(out(find("real"), 0).starts_with("REPORT "));
    assert!(zip_of(find("real"), 0).contains("\"thrash\""));
    assert_eq!(find("the name is taken")[0].0.0, 73);
    assert_eq!(find("no such out")[0].0.0, 73);
    assert_eq!(find("a short salt")[0].0.0, 70);
    assert!(out(find("no downloads: under the logs"), 0).contains("/.watch/reports/"));
    assert!(!zip_of(find("since days"), 0).contains("smoke_pass\""));
    // a dry run leaves nothing
    assert!(
        find("nothing there")[0]
            .1
            .iter()
            .all(|(p, _, _)| p.ends_with("home"))
    );
}

#[test]
fn a_refused_root_writes_nothing() {
    let w = World::new("report-refused");
    let planning = w.at("x/.planning/h");
    let log = w.at("x/.planning/logs");
    let set = |s: Step, k| s.env(k, if k.ends_with("ROOT") { &planning } else { &log });
    let (root, dir) = (
        "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT",
        "CLAUDE_PLUGIN_OPTION_LOG_DIR",
    );
    let all = [
        case("the root").step(set(call(&w, &[]), root)),
        case("the log folder").step(set(call(&w, &["--with-handoffs"]), dir)),
        case("a relative root").step(call(&w, &[]).env(root, "w")),
        case("in a work tree")
            .file("w/.git/HEAD", "ref: refs/heads/x\n")
            .dir("w/.git/objects")
            .dir("w/.git/refs")
            .step(call(&w, &[])),
        case("a dry run").step(set(call(&w, &["--dry-run"]), root)),
    ];
    let ran = same(&w, &all);
    for (r, c) in ran.iter().zip(&all).take(4) {
        assert_eq!((r[0].0.0, &out(r, 0)[..9]), (3, "REFUSED: "), "{}", c.name);
        assert!(
            !r[0]
                .1
                .iter()
                .any(|(p, _, _)| p.extension().is_some_and(|e| e == "zip"))
        );
    }
    assert_eq!(ran[4][0].0.0, 0);
}

/// Every event and field of the schema with good, odd and wrong values, keep-warm gaps, rows that are none.
#[test]
fn every_class_of_every_row() {
    let w = World::new("report-rows");
    let logs = w.at("logs");
    let script = twin::repo().join("native/tests/export_rows.pl");
    let ok = Command::new("perl")
        .arg(script)
        .args([
            w.stage().join("helper/lib"),
            w.stage().join("assets/handoff-spec.json"),
        ])
        .arg(&logs)
        .status()
        .unwrap();
    assert!(ok.success());
    let mut c = case("rows");
    let mut add = |dir: &str| {
        for e in std::fs::read_dir(w.at(&format!("logs/{dir}"))).unwrap() {
            let e = e.unwrap();
            if e.path().is_file() {
                let name = e.file_name().into_string().unwrap();
                let data = std::fs::read(e.path()).unwrap();
                c = c.clone().file(&format!("w/.watch/{dir}{name}"), data);
            }
        }
    };
    ["", "8d-dir/", "8d-dir/events/"]
        .iter()
        .for_each(|d| add(d));
    let c = c.step(call(&w, &[])).step(call(
        &w,
        &[
            "--out",
            "{d}/home",
            "--since",
            "2026-10-21",
            "--max-mb",
            "1",
        ],
    ));
    let ran = same(&w, &[c]);
    let z = zip_of(&ran[0], 0);
    let files = z.matches(".jsonl\n").count();
    assert!(files > 20, "{files} files of rows\n{}", out(&ran[0], 0));
    assert!(
        out(&ran[0], 1).contains("TRUNCATED: "),
        "{}",
        out(&ran[0], 1)
    );
}

fn front(more: &str) -> String {
    format!("---\nkind: handoff\nwriter:  handoff \n{more}---\ntext\n")
}

/// Summaries and handoffs: which are offered, and each file's scans.
#[test]
fn summaries_and_handoffs() {
    let w = World::new("report-content");
    let home = w.at("home");
    let lay = |name: &str| {
        case(name)
            .file("w/myrepo/mybucket/compact/a.md", "a plain summary\n")
            .file("w/myrepo/mybucket/compact/b.md", format!("in {home}/x\n"))
            .file("w/myrepo/mybucket/compact/c.md", "of MyBucket\n")
            .file(
                "w/myrepo/mybucket/compact/d.md",
                "key AKIAIOSFODNN7EXAMPLQ and\n",
            )
            .file("w/myrepo/mybucket/compact/bytes.md", b"\xff\xfe caf\xe9\n")
            .file("w/myrepo/mybucket/compact/empty.md", "")
            .file(
                "w/myrepo/mybucket/compact/large.md",
                vec![b'a'; (1 << 20) + 1],
            )
            .file("w/myrepo/mybucket/compact/whole.md", vec![b'\n'; 1 << 20])
            .file("w/myrepo/mybucket/compact/.hidden.md", "x")
            .file("w/myrepo/mybucket/compact/x.txt", "x")
            .file("w/myrepo/mybucket/compact/subagents/s.md", "x")
            .file("w/.dot/b/compact/a.md", "x")
            .file("w/myrepo/mybucket/h1.md", front("topic: a\n"))
            .file("w/myrepo/mybucket/h2.md", front("imported_from: x\n"))
            .file("w/myrepo/mybucket/h3.md", front("imported_from:\t \n"))
            .file("w/myrepo/mybucket/h4.md", front("export:\n"))
            .file("w/myrepo/mybucket/h5.md", front("").replace('\n', "\r\n"))
            .file("w/myrepo/mybucket/h6.md", format!("\n{}", front("")))
            .file("w/myrepo/mybucket/h7.md", front("writer: other\n"))
            .file(
                "w/myrepo/mybucket/h8.md",
                front("").replace("---\ntext", "--- \ntext"),
            )
            .file(
                "w/myrepo/mybucket/h9.md",
                front(&format!("x: {}\n", "y".repeat(16384))),
            )
            .file("w/other/b/h.md", front("").replace("text", "see myrepo"))
            // a second `\r` before the block's end is the last line's own
            .file(
                "w/other/b/cr.md",
                "---\nkind: handoff\nwriter: handoff\nimported_from:\r\r\n---\nCarriage\n",
            )
            .file(
                "w/other/b/cr2.md",
                "---\nkind: handoff\nwriter: handoff\nimported_from:\r\n---\nReturn\n",
            )
    };
    let mut all: Vec<Case> = [
        &["--dry-run"][..],
        &["--with-summaries"],
        &["--with-handoffs"],
        &["--with-summaries", "--with-handoffs"],
        &["--with-summaries", "--with-handoffs", "--dry-run"],
        &["--with-summaries", "--since", "2026-10-21"],
        &["--with-summaries", "--since", "2026-01-01"],
    ]
    .iter()
    .map(|a| lay(&format!("{a:?}")).step(call(&w, a)))
    .collect();
    all.push(lay("another home").step(call(&w, &["--with-summaries"]).env("HOME", &w.at("ho"))));
    let ran = same(&w, &all);
    let z = zip_of(&ran[3], 0);
    assert!(z.contains("a plain summary") && z.contains("topic: a"));
    assert!(z.contains("Return\n") && !z.contains("Carriage\n"));
    assert!(
        !z.contains("MyBucket") && !z.contains("AKIAIOSFODNN7EXAMPLQ") && !z.contains("see myrepo")
    );
    assert!(!z.contains(&home));
    let o = out(&ran[3], 0);
    assert_eq!(o.matches("WITHHELD ").count(), 4, "{o}");
    assert!(o.contains("from ~/") || o.contains("from /"), "{o}");
}

/// A name of the user's in each file the export makes, and a hit of a user's rule in each.
#[test]
fn a_name_or_a_secret_in_every_file() {
    let w = World::new("report-planted");
    let row = |k: &str, v: &str, ev: &str| {
        format!("{{\"ts\":\"2026-10-21T10:00:00Z\",\"ev\":\"{ev}\",\"{k}\":\"{v}\"}}\n")
    };
    let plants = [
        ("rows", row("mode", "plantedname", "project_copy")),
        ("probes", row("error_class", "plantedname", "watch_error")),
        (
            "keep-warm",
            row("plugin_version", "2.1.1-plantedname", "keep_warm_stop"),
        ),
        ("the manifest", row("plantedname", "x", "thrash")),
        ("a hashed value", row("sid", "plantedname", "thrash")),
        (
            "a value that is dropped",
            row("push_to", "plantedname", "approvals_carry"),
        ),
        ("a listed word", row("trigger", "plantedname", "precompact")),
        ("the config", row("sid", "600000", "thrash")),
        ("sizes", row("sid", "x", "thrash")),
    ];
    let options = |rule: &str| options("secret_extra_rules", rule);
    let mut all = Vec::new();
    for (name, row) in &plants {
        let word = if *name == "the config" {
            "600000"
        } else {
            "PlantedName"
        };
        let word = if *name == "sizes" { "54321" } else { word };
        let lay = |by: &str| {
            case(&format!("{name}: {by}"))
                .file("w/.watch/a-1.jsonl", row)
                .file("w/.watch/more/bg/x", vec![b'x'; 54321])
        };
        all.push(lay("a name").step(call(&w, &[]).env("USER", word)));
        let rule = format!("WARN:x;HARD:{}", word.to_lowercase());
        let rule = rule.replace("WARN:x;", "WARN:no[t]here;");
        all.push(
            lay("a rule")
                .file("home/.claude/settings.json", options(&rule))
                .step(call(&w, &[])),
        );
    }
    // a user's rule over a summary, and the shipped rules with a rule that is none
    all.push(
        case("a rule over a summary")
            .file("w/r1/b1/compact/a.md", "the codename is Bluebird\n")
            .file(
                "home/.claude/settings.json",
                options("HARD:[Bb]luebird;HARD:("),
            )
            .step(call(&w, &["--with-summaries"])),
    );
    let ran = same(&w, &all);
    let find = |n: &str| &ran[all.iter().position(|c| c.name == n).unwrap()];
    for n in ["rows", "probes", "keep-warm", "the config", "sizes"] {
        for by in ["a name", "a rule"] {
            let r = find(&format!("{n}: {by}"));
            assert!(out(r, 0).contains("WITHHELD "), "{n}, {by}: {}", out(r, 0));
            assert!(!zip_of(r, 0).contains("plantedname"), "{n}, {by}");
        }
    }
    for by in ["a name", "a rule"] {
        assert_eq!(find(&format!("the manifest: {by}"))[0].0.0, 70);
        for n in ["a hashed value", "a value that is dropped", "a listed word"] {
            let r = find(&format!("{n}: {by}"));
            assert!(!zip_of(r, 0).contains("plantedname"), "{n}, {by}");
            assert!(!out(r, 0).contains("WITHHELD "), "{n}, {by}: {}", out(r, 0));
        }
    }
    assert!(out(find("a rule over a summary"), 0).contains("(secret: user-hard-1)"));
}

/// The names of the repositories of the setting: folders, and git's remotes.
#[test]
fn names_of_repositories() {
    let w = World::new("report-repos");
    let git = "[core]\n\trepositoryformatversion = 0\n[remote \"origin\"]\n\turl = \
               git@forge.example:bigteam/hiddenproject.git\n[remote \"b\"]\n\turl = https://u@Elsewhere.example:8080/x/\n";
    let lay = |name: &str, text: &str| {
        case(name)
            .file("x/srv/workrepo/.git/HEAD", "ref: refs/heads/main\n")
            .file("x/srv/workrepo/.git/config", git)
            .dir("x/srv/workrepo/.git/objects")
            .dir("x/srv/workrepo/.git/refs")
            .file("w/r1/b1/compact/a.md", text)
            .file(
                "home/.claude/settings.json",
                options("repo_roots", &w.at("x/srv/workrepo")),
            )
            .file("home/.claude/handoffs/oldrepo/oldbucket/x.md", "x")
    };
    let mut all = Vec::new();
    for text in [
        "hiddenproject",
        "BigTeam",
        "forge.example",
        "elsewhere",
        "elsewhere.example",
        "workrepo",
        "oldrepo",
        "oldbucket",
        "nothing of it",
    ] {
        let mut s = call(&w, &["--with-summaries"]);
        s.env.retain(|(k, _)| *k != "STORE_TEST_NO_GIT");
        all.push(lay(text, text).step(s));
    }
    let ran = same(&w, &all);
    let held: Vec<bool> = ran
        .iter()
        .map(|r| out(r, 0).contains("WITHHELD "))
        .collect();
    assert_eq!(
        held,
        [true, true, true, false, true, true, true, true, false]
    );
}

/// `--out` through a link and `..`: the link is followed first, and that folder is the one checked.
#[test]
fn an_out_folder_through_a_link() {
    let w = World::new("report-out-link");
    let one = |who: Who, to: &str| {
        w.run(
            who,
            &case("lay")
                .dir("x/a/b")
                .dir("x/links")
                .step(call(&w, &["x"])),
        );
        symlink(w.dir.join("x/a/b"), w.dir.join("x/links/l")).unwrap();
        read_zips(vec![w.step(who, &call(&w, &["--out", to]))])
    };
    for (to, at) in [
        ("{d}/x/links/l/..", "x/a"),
        ("{d}/x/links/l/../../links/l", "x/a/b"),
        ("{d}/x/links/l/", "x/a/b"),
        ("x/links/../links/l/..", "x/a"),
    ] {
        let (p, n) = (one(Who::Perl, to), one(Who::Native, to));
        assert_eq!(twin::first_difference(&n, &p), None, "{to}");
        let all = n[0].1.iter().map(|f| &f.0);
        let zips: Vec<_> = all
            .filter(|p| p.extension().is_some_and(|e| e == "zip"))
            .collect();
        assert_eq!(zips.len(), 1, "{to}");
        assert!(zips[0].parent().unwrap().ends_with(at), "{to}: {zips:?}");
    }
}

/// What a stand-in for git does at its first `remote -v`: the names are read once before the user's texts
/// are found, and again after, and the user's rules with the texts.
#[test]
fn a_name_or_a_rule_that_appears_meanwhile_counts() {
    let w = World::new("report-meanwhile");
    let path = format!("{}:/usr/bin:/bin", w.at("x/bin"));
    let rules = |rule: &str| {
        let own = format!(
            "\"repo_roots\":\"{}\",\"secret_extra_rules\":\"{rule}\"",
            w.at("x/repo")
        );
        format!(
            "{{\"pluginConfigs\":{{\"{}@m\":{{\"options\":{{{own}}}}}}}}}",
            brand()
        )
    };
    let lay = |name: &str, does: &str| {
        let git = format!(
            "#!/bin/sh\ncd '{}' || exit 1\n[ -e x/again ] && {{ {}; exit 0; }}\n: > x/again\n{does}\n",
            w.dir.display(),
            "printf 'o\\tgit@h.example:latename/r.git (fetch)\\n'"
        );
        let mut s = call(&w, &["--with-summaries"]).env("PATH", &path);
        s.env.retain(|(k, _)| *k != "STORE_TEST_NO_GIT");
        case(name)
            .file("x/bin/git", git)
            .file("x/later.json", rules("HARD:private[w]ord"))
            .dir("x/repo")
            .file("w/r1/b1/compact/a.md", "of latename\n")
            .file("w/r1/b1/compact/b.md", "a privateword\n")
            .file("w/r1/b1/compact/c.md", "plain text\n")
            .file("home/.claude/settings.json", rules(""))
            .step(s)
    };
    let all = [
        lay("a remote", "exit 1"),
        lay(
            "a bucket",
            "mkdir -p w/r1/newbucket/compact; echo of newbucket > w/r1/newbucket/compact/n.md",
        ),
        lay("a rule", "cat x/later.json > home/.claude/settings.json"),
    ];
    let one = |who: Who, c: &Case| {
        // laid first, so that the stand-in can be made to run
        let first = Case {
            steps: vec![call(&w, &["x"])],
            ..c.clone()
        };
        w.run(who, &first);
        let git = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(w.dir.join("x/bin/git"), git).unwrap();
        // the bucket's own files get the time of the run
        let mut r = read_zips(vec![w.step(who, &c.steps[0])]);
        assert!(w.dir.join("x/again").exists(), "{}: no git ran", c.name);
        for f in &mut r[0].1 {
            f.2 =
                f.2.take()
                    .filter(|_| f.0.extension().is_none_or(|e| e != "zip"));
        }
        r
    };
    let ran = twin::all_same(&all, |c| (one(Who::Perl, c), one(Who::Native, c)));
    let held = |i: usize| out(&ran[i], 0).matches("WITHHELD summaries/").count();
    assert_eq!([held(0), held(1), held(2)], [1, 2, 2]);
}

/// Commands that write nothing under the roots check none: no git runs, whatever the roots are; and a
/// FIFO at a file of the logs that they do not need is not opened.
#[test]
fn what_only_reads_starts_no_git_and_opens_no_fifo() {
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let w = World::new("report-quiet");
    let path = format!("{}:/usr/bin:/bin", w.at("x/bin"));
    let words = |a: &[&str]| {
        let mut s = call(&w, &[]).env("PATH", &path);
        s.args = a.iter().map(|a| a.to_string()).collect();
        s
    };
    let m = format!(
        "{{\"schema\":\"{0}-report/1\",\"plugin\":\"{0}\"}}",
        brand()
    );
    let bundle = zip(&[("manifest.json", m.as_bytes())], 0o100600);
    for (args, fifos) in [
        (
            &["report", "verify", "--zip", "x/a.zip"][..],
            &["version.json"][..],
        ),
        (&["watch", "audit", "--input", "x/in"], &["version.json"]),
        (&["watch", "report", "--input", "x/in"], &["version.json"]),
        (&["watch", "prune", "--days", "30"], &["version.json"]),
        (&["report", "--dry-run"], &["export-salt", "install-id"]),
    ] {
        let one = |who: Who| {
            let mut c = case("quiet")
                .file("x/a.zip", &bundle)
                .file("x/in/a-1.jsonl", "{\"ev\":\"thrash\",\"compactions\":4}\n")
                .file("x/repo/.git/HEAD", "ref: refs/heads/main\n")
                .dir("x/repo/keep")
                .file(
                    "x/bin/git",
                    format!(
                        "#!/bin/sh\necho \"$*\" >> '{}'\nexit 1\n",
                        w.at("x/git.log")
                    ),
                )
                .file(
                    "home/.claude/settings.json",
                    options("disposable_root", &w.at("x/repo/keep")),
                )
                .step(call(&w, &["x"]));
            for f in fifos {
                c.files.retain(|(p, _)| !p.ends_with(f));
            }
            w.run(who, &c);
            let git = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(w.dir.join("x/bin/git"), git).unwrap();
            let at = |f: &str| w.dir.join("w/.watch").join(f);
            for f in fifos {
                let made = Command::new("mkfifo").arg(at(f)).status().unwrap();
                assert!(made.success());
            }
            let (done, met) = (AtomicBool::new(false), AtomicBool::new(false));
            let answer = std::thread::scope(|s| {
                // opens only while a reader waits, and lets it go on
                s.spawn(|| {
                    while !done.load(SeqCst) {
                        for f in fifos {
                            let mut o = std::fs::OpenOptions::new();
                            o.write(true).custom_flags(libc::O_NONBLOCK);
                            if o.open(at(f)).is_ok() {
                                met.store(true, SeqCst);
                            }
                        }
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                });
                // (the files are read once the FIFOs are gone)
                let a = w.answer(who, &words(args));
                done.store(true, SeqCst);
                a
            });
            for f in fifos {
                std::fs::remove_file(at(f)).unwrap();
            }
            assert!(!met.load(SeqCst), "{args:?} {who:?}: a FIFO was opened");
            assert!(
                !w.dir.join("x/git.log").exists(),
                "{args:?} {who:?}: git ran"
            );
            read_zips(vec![(answer, w.files())])
        };
        let (p, n) = (one(Who::Perl), one(Who::Native));
        assert_eq!(twin::first_difference(&n, &p), None, "{args:?}");
        assert_eq!(n[0].0.0, 0, "{args:?}");
    }
}

/// Forms that Perl reads in its own way: white space after the install id, a root of `0`, sums of
/// fractions by the keys' order, a folder with a log's name.
#[test]
fn small_forms() {
    let w = World::new("report-forms");
    let sums = "{\"ts\":\"2026-10-21T10:00:00Z\",\"ev\":\"compaction\",\"checkpoint_ms\":\
                {\"C\":989.825616194323,\"B\":0.43855595383,\"A\":40.452345920192}}\n";
    let all = [
        case("an id").file("w/.watch/install-id", b"0011223300112233\x0b\x0c\r\n"),
        case("an id and more").file("w/.watch/install-id", "0011223300112233 x\n"),
        case("sums").file("w/.watch/a-1.jsonl", sums),
        case("folders")
            .file(&format!("w/.watch/{SID}/jobs.jsonl/chunk"), "123")
            .file(&format!("w/.watch/{SID}/compactions.jsonl/chunk"), "1234")
            .file("w/.watch/a-1/jobs.jsonl", "12"),
    ]
    .map(|c| c.step(call(&w, &[])));
    let ran = same(&w, &all);
    assert!(zip_of(&ran[2], 0).contains("1030.71651806834"));
    let zero = case("a root of 0")
        .file("home/.local/state/x", "")
        .step(call(&w, &["--dry-run"]).env("CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", "0"));
    same(&w, &[zero]);
}

/// The settings as config.json has them.
#[test]
fn settings_in_the_config() {
    let w = World::new("report-config");
    let options = |o: &str| {
        format!(
            "{{\"pluginConfigs\":{{\"{}@m\":{{\"options\":{{{o}}}}}}}}}",
            brand()
        )
    };
    let one = |name: &str, o: &str| {
        case(name)
            .file("home/.claude/settings.json", options(o))
            .step(call(&w, &[]))
    };
    let all = [
        one("defaults", ""),
        one(
            "numbers",
            r#""compact_soft_max_tokens":900000,"compact_target_tokens":"7","stall_min":1.5,"native_window_tokens":5000"#,
        ),
        one(
            "clamped",
            r#""native_window_tokens":300000,"handoff_turn_max_tokens":1,"cache_ttl_s":-4,"evidence_quota_mb":99999999"#,
        ),
        one(
            "words",
            r#""watcher":"off","handoff_turn":"off","triggers":false,"summary_form":"No Such","resume_channel":"classic""#,
        ),
        one(
            "lists and paths",
            r#""prod_patterns":"a;b;c","protected_branches":["x","y"],"disposable_root":"~/elsewhere","otel_log_path":"/srv/x.log""#,
        ),
        one(
            "no value",
            r#""stall_min":"many","triggers":"perhaps","log_dir":null"#,
        ),
    ];
    let ran = same(&w, &all);
    let z = zip_of(&ran[2], 0);
    assert!(
        z.contains("\"handoff_turn_max_tokens\":{\"clamped\":true,"),
        "{z}"
    );
    assert!(!zip_of(&ran[4], 0).contains("elsewhere"));
}

/// Each side reads the other's zips, whatever is wrong with them.
#[test]
fn verify_reads_both() {
    let w = World::new("report-verify");
    let name = format!("home/Downloads/{}-{ZIP}", brand());
    let lay = |n: &str| {
        case(n)
            .file(
                "w/r1/b1/compact/a.md",
                "see https://x.example/y and /private/z\n".repeat(90),
            )
            .file(
                "w/.watch/a-1.jsonl",
                "{\"ev\":\"thrash\",\"compactions\":4}\n".repeat(900),
            )
    };
    let deflated = |args: &[&str]| {
        let mut s = call(&w, args);
        s.env.retain(|(k, _)| *k != "STORE_TEST_ZIP_STORE");
        s
    };
    let zip = |who: Who, s: Step| -> Vec<u8> {
        w.run(who, &lay("make").step(s));
        std::fs::read(w.dir.join(&name)).unwrap()
    };
    let perl = zip(Who::Perl, deflated(&["--with-summaries"]));
    let stored = zip(Who::Perl, call(&w, &["--with-summaries"]));
    let native = zip(Who::Native, call(&w, &[]));
    let is_deflated = |z: &[u8]| z.windows(4).any(|w| w == b"PK\x01\x02") && n16(z, 8) == 8;
    assert!(is_deflated(&perl) && !is_deflated(&stored) && !is_deflated(&native));
    let check = |n: &str, z: &[u8]| {
        case(n)
            .file("x/a.zip", z)
            .step(call(&w, &["verify", "--zip", "{d}/x/a.zip"]))
    };
    let mut all = vec![
        check("Perl's", &perl),
        check("Perl's, stored", &stored),
        check("native", &native),
        check("empty", b""),
        check("cut", &perl[..perl.len() / 2]),
        case("no file").step(call(&w, &["verify", "--zip=none.zip"])),
        case("a folder").step(call(&w, &["verify", "--zip", "w"])),
    ];
    // bytes changed here and there: headers, names, deflated data, the directory
    for (i, z) in [&perl, &stored].into_iter().enumerate() {
        for k in 0..40 {
            let at = if k < 20 {
                z.len() - 1 - k * 37
            } else {
                (k - 20) * z.len() / 20
            };
            let mut bad = z.clone();
            bad[at] ^= 1 << (k % 8);
            all.push(check(&format!("zip {i}, byte {at}"), &bad));
        }
    }
    let ran = same(&w, &all);
    for r in &ran[..3] {
        assert_eq!(out(r, 0), "VERIFY OK\n");
    }
    let bad = ran[7..].iter().filter(|r| r[0].0.0 == 1).count();
    assert!(bad > 50, "{bad}");
}

/// A zip of these entries, stored: `mode` is the last one's Unix mode.
fn zip(entries: &[(&str, &[u8])], mode: u32) -> Vec<u8> {
    let crc = |d: &[u8]| {
        !d.iter().fold(u32::MAX, |c, b| {
            (0..8).fold(c ^ u32::from(*b), |c, _| {
                (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
            })
        })
    };
    let (mut out, mut cd) = (Vec::new(), Vec::new());
    for (i, (name, data)) in entries.iter().enumerate() {
        let mode = if i + 1 == entries.len() {
            mode
        } else {
            0o100600
        };
        let n = |x: usize| (x as u32).to_le_bytes();
        let tail = [
            &crc(data).to_le_bytes()[..],
            &n(data.len()),
            &n(data.len()),
            &(name.len() as u16).to_le_bytes(),
            &[0, 0],
        ]
        .concat();
        cd.extend(
            [
                b"PK\x01\x02",
                &[20, 3, 20, 0, 0, 8, 0, 0, 0, 0, 0, 0][..],
                &tail,
                &[0; 6],
            ]
            .concat(),
        );
        cd.extend(
            [
                &(mode << 16).to_le_bytes()[..],
                &n(out.len()),
                name.as_bytes(),
            ]
            .concat(),
        );
        out.extend(
            [
                b"PK\x03\x04",
                &[20, 0, 0, 8, 0, 0, 0, 0, 0, 0][..],
                &tail,
                name.as_bytes(),
                data,
            ]
            .concat(),
        );
    }
    let n = (entries.len() as u16).to_le_bytes();
    let (size, at) = (
        (cd.len() as u32).to_le_bytes(),
        (out.len() as u32).to_le_bytes(),
    );
    [
        &out[..],
        &cd,
        b"PK\x05\x06\0\0\0\0",
        &n,
        &n,
        &size,
        &at,
        &[0, 0],
    ]
    .concat()
}

/// Bundles the export would never make.
#[test]
fn verify_finds_what_is_wrong() {
    let w = World::new("report-problems");
    let b = brand();
    let m = |more: &str| format!("{{\"schema\":\"{b}-report/1\",\"plugin\":\"{b}\"{more}}}");
    let sha_x = "2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881";
    let listed = |name: &str, bytes: &str| {
        format!(",\"files\":[{{\"name\":\"{name}\",\"bytes\":{bytes},\"sha256\":\"{sha_x}\"}}]")
    };
    let id = "0123456789ab";
    let (rows, sum, hand) = (
        format!("rows/{id}.jsonl"),
        format!("summaries/{id}.md"),
        format!("handoffs/{id}.md"),
    );
    let heading = |id: &str| {
        format!(
            "{{\"ev\":\"handoff_shape\",\"sections\":[\"{id}\"],\"section_chars\":{{\"{id}\":3}}}}\n"
        )
    };
    // every event, so that whichever holds a heading field is among them
    let every = |id: &str| -> String {
        let table =
            std::fs::read_to_string(twin::repo().join("native/src/watchexport/schema_table.rs"))
                .unwrap();
        let mut ev = "";
        let mut out = heading(id);
        for l in table.lines() {
            if let Some(e) = l.strip_prefix("    (\"").and_then(|l| l.split('"').next()) {
                ev = e;
            }
            if l.contains("Class::Heading") {
                let f = l
                    .trim_start()
                    .trim_start_matches("(\"")
                    .split('"')
                    .next()
                    .unwrap();
                let v = if l.contains("Counts") {
                    format!("{{\"{id}\":3}}")
                } else {
                    format!("[\"{id}\"]")
                };
                out += &format!("{{\"ev\":\"{ev}\",\"{f}\":{v}}}\n");
            }
        }
        out
    };
    let mut all: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |n: &str, manifest: &str, files: &[(&str, &[u8])], mode: u32| {
        let mut l: Vec<(&str, &[u8])> = vec![("manifest.json", manifest.as_bytes())];
        l.extend(files);
        all.push((n.to_string(), zip(&l, mode)));
    };
    let plain = 0o100600;
    add("only a manifest", &m(""), &[], plain);
    add("no JSON", "{", &[], plain);
    add("a list", "[]", &[], plain);
    add(
        "another schema",
        &format!("{{\"schema\":\"x-report/1\",\"plugin\":\"{b}\"}}"),
        &[],
        plain,
    );
    add(
        "no plugin",
        &format!("{{\"schema\":\"{b}-report/1\"}}"),
        &[],
        plain,
    );
    for n in [
        "../x",
        "/x",
        "a\\b",
        "x.txt",
        "rows/0123456789aB.jsonl",
        "rows/x.jsonl",
        "a//b",
        "caf\u{e9}",
    ] {
        add(n, &m(""), &[(n, b"x")], plain);
    }
    add(
        "a link",
        &m(&listed("config.json", "1")),
        &[("config.json", b"x")],
        0o120777,
    );
    add(
        "listed",
        &m(&listed("config.json", "1")),
        &[("config.json", b"x")],
        plain,
    );
    add(
        "listed as text",
        &m(&listed("config.json", "\"1\"")),
        &[("config.json", b"x")],
        plain,
    );
    add(
        "another size",
        &m(&listed("config.json", "2")),
        &[("config.json", b"x")],
        plain,
    );
    add(
        "no size",
        &m(&listed("config.json", "null")),
        &[("config.json", b"x")],
        plain,
    );
    add(
        "another hash",
        &m(&listed("config.json", "1")),
        &[("config.json", b"y")],
        plain,
    );
    add("missing", &m(&listed("config.json", "1")), &[], plain);
    add(
        "twice",
        &m(""),
        &[("config.json", b"1"), ("config.json", b"2")],
        plain,
    );
    add("a readme", &m(""), &[("README.txt", b"x")], plain);
    for (n, flags) in [
        ("no flag", ""),
        ("a flag", ",\"with_summaries\":true,\"summaries_n\":1"),
        ("a number", ",\"with_summaries\":1,\"summaries_n\":\"1\""),
        ("a word", ",\"with_summaries\":\"true\""),
        (
            "another count",
            ",\"with_summaries\":true,\"summaries_n\":2",
        ),
        (
            "no count",
            ",\"with_summaries\":true,\"with_handoffs\":true",
        ),
        (
            "the other kind's",
            ",\"with_handoffs\":true,\"handoffs_n\":0",
        ),
    ] {
        let text = b"/private/x a@b.example http://x.example";
        add(
            &format!("a summary: {n}"),
            &m(flags),
            &[(&sum, text)],
            plain,
        );
        add(
            &format!("a handoff: {n}"),
            &m(flags),
            &[(&hand, text)],
            plain,
        );
    }
    add(
        "a secret in a summary",
        &m(",\"with_summaries\":true,\"summaries_n\":1"),
        &[(&sum, b"AKIAIOSFODNN7EXAMPLQ")],
        plain,
    );
    let user = format!("{{\"a\":\"/U{}/x\"}}", "sers");
    for t in [
        user.as_str(),
        "{\"a\":\"C:\\\\x\"}",
        "{\"a\":\"/var/folders/x\"}",
        "{\"a\":\"Me+x@host.example\"}",
        "{\"a\":\"me@host\"}",
        "{\"a\":\"HTTP://x\"}",
        "{\"a\":\"AKIAIOSFODNN7EXAMPLQ\"}",
        "{\"AKIAIOSFODNN7EXAMPLQ\":1}",
        "{\"a\":{\"AKIAIOSFODNN7EXAMPLQ\":1}}",
        "x: \"AKIAIOSFODNN7EXAMPLQ",
    ] {
        add(
            t,
            &m(""),
            &[("config.json", t.as_bytes()), (&rows, t.as_bytes())],
            plain,
        );
    }
    for v in [
        "",
        ",\"spec_version\":null",
        ",\"spec_version\":0",
        ",\"spec_version\":1",
        ",\"spec_version\":2",
        ",\"spec_version\":\"3\"",
        ",\"spec_version\":[]",
        ",\"spec_version\":2.5",
        ",\"spec_version\":12345",
    ] {
        for id in ["main:next-steps", "main:3", "other"] {
            let r = every(id);
            add(
                &format!("{v}: {id}"),
                &m(v),
                &[(&rows, r.as_bytes())],
                plain,
            );
        }
    }
    // the end record's two counts, of this disk and in all: the second is the one read
    let extra = zip(
        &[
            ("manifest.json", m("").as_bytes()),
            ("notes.txt", b"private text /private/someone"),
        ],
        plain,
    );
    for (disk, total) in [(1, 2), (2, 1), (0, 2), (2, 0), (2, 3), (3, 2)] {
        let mut z = extra.clone();
        let at = z.len() - 14;
        z[at..at + 4].copy_from_slice(&[disk, 0, total, 0]);
        all.push((format!("{disk} on the disk, {total} in all"), z));
    }
    let all: Vec<Case> = all
        .iter()
        .map(|(n, z)| {
            case(n)
                .file("x/a.zip", z)
                .step(call(&w, &["verify", "--zip", "{d}/x/a.zip"]))
        })
        .collect();
    let ran = same(&w, &all);
    let find = |n: &str| out(&ran[all.iter().position(|c| c.name == n).unwrap()], 0);
    assert_eq!(find("listed"), "VERIFY OK\n");
    assert_eq!(find("a link"), "VERIFY FAIL symlink: config.json\n");
    assert!(
        find(": main:next-steps").contains("section ids: "),
        "{}",
        find(": main:next-steps")
    );
    assert!(find(",\"spec_version\":2: main:3").contains("not a fixed section id"));
    assert!(find("a secret in a summary").contains("secret "));
    assert!(find("1 on the disk, 2 in all").contains("VERIFY FAIL name: notes.txt\n"));
    assert!(!find("2 on the disk, 1 in all").contains("notes.txt"));
}

/// What `World` lays with no link: links are never followed or written through.
#[test]
fn links() {
    let w = World::new("report-links");
    let name = format!("{}-{ZIP}", brand());
    let one = |who: Who, k: usize| {
        let c = case("links")
            .file("w/r1/b1/compact/a.md", "a summary\n")
            .file("x/out.md", "from elsewhere\n")
            .file("x/logs.jsonl", "{\"ev\":\"thrash\",\"compactions\":77}\n");
        // the files are laid by a first call that does nothing
        w.run(who, &c.step(call(&w, &["x"])));
        let at = |p: &str| w.dir.join(p);
        match k {
            0 => {
                symlink(at("x/out.md"), at("w/r1/b1/compact/l.md")).unwrap();
                symlink(at("w/r1"), at("w/r2")).unwrap();
                symlink(at("x/logs.jsonl"), at("w/.watch/b-1.jsonl")).unwrap();
            }
            1 => symlink(at("x/none"), at("home/Downloads").join(&name)).unwrap(),
            2 => {
                std::fs::remove_dir(at("home/Downloads")).unwrap();
                symlink(at("x"), at("home/Downloads")).unwrap();
            }
            _ => std::fs::set_permissions(
                at("home/Downloads"),
                std::fs::Permissions::from_mode(0o500),
            )
            .unwrap(),
        }
        let r = w.step(who, &call(&w, &["--with-summaries"]));
        let links: Vec<bool> = ["x/none", "home/Downloads"]
            .map(|p| at(p).exists())
            .to_vec();
        if k == 3 {
            std::fs::set_permissions(at("home/Downloads"), std::fs::Permissions::from_mode(0o700))
                .unwrap();
        }
        (read_zips(vec![r]), links)
    };
    for k in 0..4 {
        let (p, n) = (one(Who::Perl, k), one(Who::Native, k));
        assert_eq!(twin::first_difference(&n.0, &p.0), None, "{k}");
        assert_eq!(n.1, p.1, "{k}");
        match k {
            0 => assert!(
                !zip_of(&n.0, 0).contains("elsewhere")
                    && !zip_of(&n.0, 0).contains("\"compactions\":77")
            ),
            1 => assert_eq!(n.0[0].0.0, 73),
            _ => assert!(
                out(&n.0, 0).contains("/.watch/reports/"),
                "{}",
                out(&n.0, 0)
            ),
        }
    }
}

/// The first real run makes the salt and the install id, for the owner alone; a dry run makes neither.
#[test]
fn the_keys_are_made_once() {
    let w = World::new("report-keys");
    let base = Case::new("keys").file(
        "w/.watch/a-1.jsonl",
        "{\"ev\":\"thrash\",\"compactions\":4}\n",
    );
    let r = w.run(
        Who::Native,
        &base
            .clone()
            .step(call(&w, &["--dry-run"]))
            .step(call(&w, &["--out", "{d}/home"]))
            .step(call(&w, &["--out", "{d}/w"])),
    );
    let get = |step: usize, end: &str| {
        let l = &r[step].1;
        l.iter().find(|(p, _, _)| p.ends_with(end)).cloned()
    };
    assert!(get(0, "w/.watch/export-salt").is_none() && get(0, "w/.watch/install-id").is_none());
    let salt = get(1, "w/.watch/export-salt").unwrap();
    let id = get(1, "w/.watch/install-id").unwrap();
    assert_eq!((salt.1, salt.2.as_ref().unwrap().len()), (0o600, 32));
    assert_eq!((id.1, id.2.as_ref().unwrap().len()), (0o600, 17));
    assert_eq!(get(2, "w/.watch/export-salt").unwrap().2, salt.2);
    // and what is made has Perl's modes
    let modes = |who| -> Vec<(std::path::PathBuf, u32)> {
        let r = w.run(who, &base.clone().step(call(&w, &[])));
        assert_eq!(r[0].0.0, 0);
        let l = r[0].1.iter().map(|(p, m, _)| (p.clone(), *m));
        l.filter(|(p, _)| p.extension().is_none_or(|e| e != "zip"))
            .collect()
    };
    assert_eq!(modes(Who::Native), modes(Who::Perl));
    let zips = r[2]
        .1
        .iter()
        .filter(|(p, m, _)| p.extension().is_some_and(|e| e == "zip") && *m == 0o600);
    assert_eq!(zips.count(), 2);
}
