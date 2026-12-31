//! `trial-measure` and `trial-save` against the Perl helper (tests/common/pair.rs): the trial's config and
//! its refusals, the texts and facts of a session, and what is saved of a moment, secrets replaced.
#![cfg(unix)]

mod common;

use common::pair::{self, Case, SID, Side, Stage, case, same};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ROOT: &str = "acct/.local/state/afk-compact/handoffs";
const T: &str = "acct/.cache/afk-compact-trial";
const VER: &str = "2.1.325";
const SID8: &str = "5e55a001";

/// The config's fields; one named in `more` takes that value, `-` leaves it out.
fn json(more: &[(&str, &str)]) -> String {
    let root = format!("\"@D/{ROOT}\"");
    let log = format!("\"@D/{ROOT}/.watch\"");
    let mut kv = vec![
        ("v", "1"),
        ("on", "true"),
        ("trial_until", "\"2026-11-24\""),
        ("handoff_root", &root),
        ("log_dir", &log),
        (
            "cc_versions",
            "[\"2.1.311\",\"2.1.321\",\"2.1.325\",\"3.0.0-x\"]",
        ),
    ];
    for (k, v) in more {
        kv.retain(|(n, _)| n != k);
        if *v != "-" {
            kv.push((k, v));
        }
    }
    let l: Vec<String> = kv.iter().map(|(k, v)| format!("\"{k}\":{v}")).collect();
    format!("{{{}}}", l.join(","))
}

fn with(c: Case, more: &[(&str, &str)]) -> Case {
    c.file(format!("{T}/trial.json"), json(more))
}

fn measure(want: &str) -> Case {
    let c = case(want, &["trial-measure", "--sid", SID, "--cc-version", VER]);
    c.args(&["--cwd", "@D/work"]).dir("work")
}

fn state(state: &str, why: &str) -> String {
    format!("0 {{\"state\":\"{state}\",\"why\":\"{why}\"}}")
}

fn skip(what: &str, why: &str) -> String {
    format!("0 {{\"skip\":\"{what}\",\"state\":\"on\",\"why\":\"{why}\"}}")
}

const ON: &str = "0 {\"facts\":{";

#[test]
fn a_config_that_is_not_on_is_told_as_perl_tells_it() {
    let stage = Stage::new("trial-config");
    let sum = "a".repeat(64);
    let files = |sums: &str| format!("{{\"dir\":\"@D/o\",\"sha256\":{{{sums}}}}}");
    let both = format!(
        "\"create-handoff/SKILL.md\":\"{sum}\",\"create-handoff/references/handoff-template.md\":\"{sum}\""
    );
    let mut all = vec![
        measure("0 {\"state\":\"absent\",\"why\":null}"),
        measure("0 {\"state\":\"absent\"").link(&format!("{T}/trial.json"), "nosuch"),
        measure(&state("bad", "not-a-file")).dir(&format!("{T}/trial.json")),
        measure(&state("bad", "not-a-file"))
            .link(&format!("{T}/trial.json"), "@D/mine")
            .file("mine", json(&[])),
        with(measure(&state("bad", "unreadable")), &[]).mode(&format!("{T}/trial.json"), 0),
        measure(&state("bad", "too-large"))
            .file(format!("{T}/trial.json"), json(&[]) + &" ".repeat(65_536)),
    ];
    for text in ["", "{", "[]", "null", "\"on\"", "{\"v\":1}x"] {
        all.push(measure(&state("bad", "not-json")).file(format!("{T}/trial.json"), text));
    }
    let long = format!("\"/{}\"", "x".repeat(300));
    for (k, v, want) in [
        ("cap", "3", state("bad", "unknown-key:cap")),
        ("caf\u{e9}", "3", state("bad", "unknown-key:caf\u{e9}")),
        ("v", "2", state("bad", "version")),
        ("v", "\"1\"", String::new()),
        ("v", "1.0", String::new()),
        ("v", "true", state("bad", "version")),
        ("v", "-", state("bad", "version")),
        ("on", "1", state("bad", "on")),
        ("on", "null", state("bad", "on")),
        ("on", "false", state("off", "off")),
        ("trial_until", "\"2026-10-21\"", String::new()),
        ("trial_until", "\"2026-10-20\"", state("off", "ended")),
        ("trial_until", "\"2026-10-21\\n\"", String::new()),
        (
            "trial_until",
            "\"2026-10-21 \"",
            state("bad", "trial_until"),
        ),
        ("trial_until", "20261021", state("bad", "trial_until")),
        ("installed", "\"2026-10-01\"", String::new()),
        ("installed", "null", state("bad", "installed")),
        ("installed", "\"2026-1-1\"", state("bad", "installed")),
        ("handoff_root", "\"rel\"", state("bad", "handoff_root")),
        ("handoff_root", "\"/a\\nb\"", state("bad", "handoff_root")),
        ("handoff_root", "[\"/a\"]", state("bad", "handoff_root")),
        ("log_dir", "-", state("bad", "log_dir")),
        ("log_dir", &long, skip("not-owner-config", "log-dir")),
        ("cc_versions", "[]", skip("cc-version", "unlisted")),
        ("cc_versions", "\"2.1.325\"", state("bad", "cc_versions")),
        ("cc_versions", "[2.1]", state("bad", "cc_versions")),
        (
            "cc_versions",
            "[\"2.1.325\\n\"]",
            state("bad", "cc_versions"),
        ),
        (
            "cc_versions",
            "[\"2.1.325\",null]",
            state("bad", "cc_versions"),
        ),
        (
            "cc_versions",
            "[\"\u{ff12}.1.325\"]",
            state("bad", "cc_versions"),
        ),
        ("skip_repos", "null", state("bad", "skip_repos")),
        ("skip_repos", "[\"\"]", state("bad", "skip_repos")),
        ("skip_repos", "[\"a\",[]]", state("bad", "skip_repos")),
        ("skip_repos", "[\"other\"]", String::new()),
        ("m3", "1", state("bad", "m3")),
        ("m3", "null", state("bad", "m3")),
        ("m3", "true", String::new()),
        ("native_tail", "\"true\"", state("bad", "native_tail")),
        ("native_tail", "true", String::new()),
        ("old_skill", "null", state("bad", "old_skill")),
        ("old_skill", "{\"dir\":\"o\"}", state("bad", "old_skill")),
        (
            "old_skill",
            "{\"dir\":\"/o\",\"sha256\":{},\"x\":1,\"a\":2}",
            state("bad", "unknown-key:old_skill.a"),
        ),
        (
            "old_skill",
            "{\"dir\":\"/o\"}",
            state("bad", "old_skill.sha256 is not an object"),
        ),
        (
            "old_skill",
            &files(""),
            state("bad", "old_skill.sha256 lacks create-handoff/SKILL.md"),
        ),
        (
            "old_skill",
            &files(&format!("\"create-handoff/SKILL.md\":\"{sum}\"")),
            state(
                "bad",
                "old_skill.sha256 lacks create-handoff/references/handoff-template.md",
            ),
        ),
        ("old_skill", &files(&both), String::new()),
        (
            "native_prompt",
            &files("\"a\":\"xyz\""),
            state("bad", "native_prompt.sha256 has a bad sum"),
        ),
        (
            "native_prompt",
            &files(&format!("\"a..b/c.\":\"{sum}\"")),
            String::new(),
        ),
    ] {
        let want = if want.is_empty() { ON.into() } else { want };
        all.push(with(measure(&want), &[(k, v)]));
    }
    for bad in ["/a", "", "../a", "a/..", "a/./b", "a\\\\b", "a\\nb"] {
        let v = files(&format!("\"{bad}\":\"{sum}\""));
        let want = state("bad", "native_prompt.sha256 has a bad path");
        all.push(with(measure(&want), &[("native_prompt", &v)]));
    }
    same(&stage, &all);
}

#[test]
fn a_trial_folder_in_a_place_of_others_is_refused() {
    let stage = Stage::new("trial-place");
    let on = |want: String, more: &[(&str, &str)]| with(measure(&want), more);
    let all = vec![
        on(
            state("bad", "dir-in-handoff_root"),
            &[("handoff_root", "\"@D/acct/.cache\"")],
        ),
        on(
            state("bad", "dir-in-handoff_root"),
            &[("handoff_root", "\"/\"")],
        ),
        on(
            state("bad", "dir-in-log_dir"),
            &[("log_dir", "\"@D/acct/.cache/afk-compact-trial/\"")],
        ),
        // by whole parts, and by the real path
        on(
            skip("not-owner-config", "log-dir"),
            &[("log_dir", "\"@D/acct/.cache/afk-compact\"")],
        ),
        on(
            state("bad", "dir-in-log_dir"),
            &[("log_dir", "\"@D/way/afk-compact-trial\"")],
        )
        .link("way", "@D/acct/.cache"),
        on(state("bad", "dir-in-config"), &[]).env("CLAUDE_CONFIG_DIR", "@D/acct/.cache"),
        on(state("bad", "dir-in-git"), &[]).dir("acct/.git"),
        on(state("bad", "dir-in-git"), &[]).file(format!("{T}/.git"), "gitdir: x"),
        // not the account's own config
        on(skip("not-owner-config", "config-dir"), &[]).env("CLAUDE_CONFIG_DIR", "@D/other"),
        on(ON.into(), &[]).env("CLAUDE_CONFIG_DIR", "@D/acct/.claude/"),
        // another folder whose settings.json is the account's own file
        on(ON.into(), &[])
            .env("CLAUDE_CONFIG_DIR", "@D/other")
            .option("queue_cmd", "\"\"")
            .link("other/settings.json", "@D/acct/.claude/settings.json"),
        on(skip("not-owner-config", "handoff-root"), &[]).args(&["--root", "@D/r"]),
        on(skip("not-owner-config", "log-dir"), &[]).args(&["--log-dir", "@D/l"]),
        on(
            skip("not-owner-config", "handoff-root"),
            &[("handoff_root", "\"@D/r\"")],
        ),
        on(
            ON.into(),
            &[("handoff_root", "\"@D/r\""), ("log_dir", "\"@D/l\"")],
        )
        .option("handoff_root", "\"@D/r\"")
        .option("log_dir", "\"@D/l\""),
    ];
    same(&stage, &all);
}

#[test]
fn a_call_that_is_not_for_this_session_is_skipped() {
    let stage = Stage::new("trial-skip");
    let on = |want: String| with(measure(&want), &[("skip_repos", "[\"shop\",\"My Work\"]")]);
    let unlisted = skip("cc-version", "unlisted");
    let unnamed = skip("cc-version", "unknown");
    let skipped = skip("repo-skipped", "skip_repos");
    let usage = |want: &str, args: &[&str]| case(want, &["trial-measure"]).args(args);
    let all = vec![
        on(unlisted.clone()).with("--cc-version", "2.1.3"),
        on(unlisted).with("--cc-version", ""),
        on(unnamed).without("--cc-version"),
        on(ON.into()),
        on(skipped.clone()).with("--cwd", "@D/shop"),
        on(skipped.clone()).with("--cwd", "@D/no/shop/"),
        on(skipped.clone())
            .with("--cwd", "@D/My Work")
            .dir("My Work"),
        // the folder the call runs in
        on(ON.into()).without("--cwd"),
        on(ON.into()).with("--cwd", ""),
        on(ON.into()).with("--cwd", "/"),
        on(ON.into()).with("--budget-ms", "x"),
        on(ON.into()).with("--budget-ms", "900000"),
        usage("64 usage: --sid is required", &[]),
        usage("64 usage: --sid is not a session id", &["--sid", "a b"]),
        usage("64 usage: unknown flag --x", &["--sid", SID, "--x", "1"]),
        usage("64 usage: --cwd needs a value", &["--sid", SID, "--cwd"]),
        case("64 usage: --sid is required", &["trial-save"]).stdin("{}"),
        case(
            "64 usage: unknown flag --cwd",
            &["trial-save", "--sid", SID, "--cwd", "x"],
        ),
    ];
    same(&stage, &all);
}

// ------------------------------------------------------------------ the texts and the facts

fn git(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", "2026-10-20T10:00:00+0000")
        .env("GIT_COMMITTER_DATE", "2026-10-20T10:00:00+0000")
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}");
}

/// A repository on `branch` with 12 commits, a changed file and two new ones.
fn repo(stage: &Stage, name: &str, branch: &str) -> PathBuf {
    let d = stage.dir.join("made").join(name);
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", branch]);
    for i in 0..12 {
        std::fs::write(d.join("a.txt"), format!("{i}\n")).unwrap();
        git(&d, &["add", "."]);
        git(&d, &["commit", "-q", "-m", &format!("commit {i} \u{e9}")]);
    }
    std::fs::write(d.join("a.txt"), "changed\n").unwrap();
    std::fs::write(d.join("n\u{e9} w.txt"), "").unwrap();
    std::fs::write(d.join("new.txt"), "").unwrap();
    d
}

fn sum(data: &str) -> String {
    use std::io::Write;
    let mut c = Command::new("shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(data.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    String::from_utf8(o.stdout[..64].to_vec()).unwrap()
}

const SKILL: &str =
    "# Old \u{e9}\nSave to {RUN_HANDOFFS}/x and {RUN_HANDOFFS}.\nRun \"{RUN_QUEUE_CMD}\" list\n";
const TEMPLATE: &str = "# Template\n---\nqueue: {RUN_QUEUE_CMD}\n";
const HEAD: &str = "HEAD \u{4e2d}\n";
const TAIL: &str = "\nTAIL\n";

/// The old skill's two files and the native prompt's parts for one version, with the config that lists them.
fn texts(c: Case, more: &[(&str, &str)]) -> Case {
    let old = format!(
        "{{\"dir\":\"@D/old\",\"sha256\":{{\"create-handoff/SKILL.md\":\"{}\",\
         \"create-handoff/references/handoff-template.md\":\"{}\"}}}}",
        sum(SKILL),
        sum(TEMPLATE)
    );
    let mut l = Vec::new();
    for t in ["t0", "t1"] {
        l.push(format!("\"{VER}/control.{t}.head.txt\":\"{}\"", sum(HEAD)));
        l.push(format!("\"{VER}/control.{t}.tail.txt\":\"{}\"", sum(TAIL)));
    }
    l.push(format!("\"3.0.0-x/control.t0.head.txt\":\"{}\"", sum(HEAD)));
    let native = format!("{{\"dir\":\"@D/lab\",\"sha256\":{{{}}}}}", l.join(","));
    let mut all = vec![
        ("old_skill", old.as_str()),
        ("native_prompt", native.as_str()),
    ];
    all.extend(more);
    let mut c = with(c, &all)
        .file("old/create-handoff/SKILL.md", SKILL)
        .file(
            "old/create-handoff/references/handoff-template.md",
            TEMPLATE,
        )
        .file("lab/3.0.0-x/control.t0.head.txt", HEAD);
    for t in ["t0", "t1"] {
        c = c
            .file(format!("lab/{VER}/control.{t}.head.txt"), HEAD)
            .file(format!("lab/{VER}/control.{t}.tail.txt"), TAIL);
    }
    c
}

#[test]
fn the_texts_and_the_prompt_in_force_are_perls() {
    let stage = Stage::new("trial-texts");
    let on = || texts(measure(ON), &[]);
    let ok = "\"status\":\"ok\"";
    let cache = |v: &str| on().file("acct/.claude.json", format!("{{\"a\":1,{v},\"z\":2}}"));
    let hook = |v: &str| {
        let v = format!("{{\"hooks\":{v}}}");
        on().file("acct/.claude/settings.json", v)
    };
    let mut all = vec![
        on().holds(ok)
            .holds("HEAD \u{4e2d}")
            .holds("\"skill\":\"# Old \u{e9}"),
        texts(measure(ON), &[("m3", "true"), ("native_tail", "true")]),
        with(measure(ON), &[]).holds("not-configured"),
        // a transcript of this session
        on().file(format!("acct/.claude/projects/p/{SID}.jsonl"), "{}")
            .holds("\"transcript_flag\":1"),
        // versions: too old, with one part listed alone, with none, no version
        on().with("--cc-version", "2.1.311")
            .holds("cc-version-before-payload"),
        on().with("--cc-version", "2.1.321")
            .holds("unlisted:2.1.321/control.t0.head.txt"),
        on().with("--cc-version", "3.0.0-x")
            .holds("unlisted:3.0.0-x/control.t0.tail.txt"),
        // a file changed, missing, too large, closed
        on().file("old/create-handoff/SKILL.md", "x")
            .holds("sum:create-handoff/SKILL.md"),
        on().no_file("old/create-handoff/references/handoff-template.md")
            .holds("missing:"),
        on().file("old/create-handoff/SKILL.md", "x".repeat(262_145))
            .holds("too-large:"),
        on().mode("old/create-handoff/SKILL.md", 0)
            .holds("missing:"),
        on().file(format!("lab/{VER}/control.t0.tail.txt"), "x")
            .holds("sum:"),
        on().no_file(&format!("lab/{VER}/control.t0.head.txt"))
            .holds("missing:"),
        // the queue command in the text
        on().option("queue_cmd", "\"/x/q \u{e9}\"")
            .holds("/x/q \u{e9}"),
        on().option("queue_cmd", "\"{RUN_HANDOFFS}\""),
    ];
    for v in [
        "",
        "x",
        "a <summary> b",
        " \u{a0}\u{feff}\n<summary>\u{e9}\u{3000}\u{85}",
        "\u{85}<summary>",
    ] {
        all.push(on().env("CLAUDE_CODE_CURRIED_TRINKET", v));
    }
    all.push(on().env("CLAUDE_CODE_CURRIED_TRINKET", b"<summary>\xa0\xff\xa0"));
    for v in [
        r#""tengu_curried_trinket":"<summary> a \"b\" \u00e9\\""#,
        r#""tengu_curried_trinket" : "\ud83d\ude00<summary>\n""#,
        r#""tengu_curried_trinket":true"#,
        r#""tengu_curried_trinket":{"a":"<summary>"}"#,
        r#""tengu_curried_trinket":"<summary>\q""#,
        r#""tengu_curried_trinket":"no""#,
        r#""tengu_curried_trinket","tengu_curried_trinket":"<summary>""#,
        "\"tengu_curried_trinket\":\"<summary>\n\u{e9}\"",
        r#""tengu_compact_cache_prefix":true"#,
        r#""tengu_compact_cache_prefix":1,"tengu_compact_cache_prefix": false"#,
        r#""tengu_compact_cache_prefix":"true""#,
    ] {
        all.push(cache(v));
        all.push(cache(v).env("CLAUDE_CODE_CURRIED_TRINKET", "none"));
        all.push(cache(v).with("--cc-version", "2.1.311"));
    }
    // the cache file of the config folder in force
    all.push(
        on().env("CLAUDE_CONFIG_DIR", "@D/acct/.claude")
            .file(
                "acct/.claude/.claude.json",
                r#"{"tengu_curried_trinket":"<summary>"}"#,
            )
            .holds("payload-prompt"),
    );
    let own = "@P/scripts/afk-compact-store";
    for v in [
        "{}".to_string(),
        "[]".into(),
        "{\"PreCompact\":{}}".into(),
        "{\"PreCompact\":[]}".into(),
        "{\"PreCompact\":[1,{\"hooks\":1},{\"hooks\":[1]}]}".into(),
        format!("{{\"PreCompact\":[{{\"hooks\":[{{\"command\":\"{own} hook\"}}]}}]}}"),
        format!(
            "{{\"PreCompact\":[{{\"hooks\":[{{\"command\":\"{own}\"}},{{\"command\":\"mine\"}}]}}]}}"
        ),
        "{\"PreCompact\":[{\"hooks\":[{}]}]}".into(),
        "{\"PreCompact\":[{\"hooks\":[{\"command\":[\"/afk-compact-store\"]}]}]}".into(),
        "{\"PreCompact\":[{\"hooks\":[{\"command\":\"afk-compact-store\"}]}]}".into(),
    ] {
        all.push(hook(&v));
    }
    all.push(
        on().file("acct/.claude/settings.json", "{")
            .holds("\"precompact_hooks\":null"),
    );
    same(&stage, &all);
}

const QUEUE: &str = "#!/bin/sh\necho '{\"schema\":\"@S\",\"lane\":\"lane:a\",\"items\":[@I]}'\n";

/// The schema word a queue program answers with (queue.pm).
fn schema(stage: &Stage) -> String {
    let t = std::fs::read_to_string(stage.plugin.join("helper/lib/queue.pm")).unwrap();
    let at = t.find("$SCHEMA = ").expect("queue.pm's schema");
    t[at..].split('\'').nth(1).unwrap().to_string()
}

#[test]
fn the_facts_of_a_repository_are_perls() {
    let stage = Stage::new("trial-facts");
    let shop = repo(&stage, "shop", "feat/LAB-42-retry");
    let odd = repo(&stage, "My Sh\u{f6}p", "main");
    let empty = stage.dir.join("made/none");
    std::fs::create_dir_all(&empty).unwrap();
    git(&empty, &["init", "-q", "-b", "AB-1"]);
    let detached = repo(&stage, "loose", "X-1");
    git(&detached, &["checkout", "-q", "--detach"]);
    let at = |c: Case, r: &Path, to: &str| c.tree(r, to).with("--cwd", format!("@D/{to}"));
    let on = || with(measure(ON), &[]);
    let inst = || with(measure(ON), &[("installed", "\"2026-10-15\"")]);
    let b = format!("{ROOT}/shop/LAB-42");
    let own = format!("{T}/old/shop/LAB-42");
    let day = |d: &str, name: &str| format!("{b}/2026-10-{d}_09-00-00_{name}.md");
    let shadow = |d: &str, s: &str| format!("{own}/2026-10-{d}_09-00-00_{s}_x.old-handoff.txt");
    let plugins = "---\nkind: handoff\nx: y\n---\nPLUGIN\n";
    let built = |on: &str| format!("---\nrepository: shop\nprevious_handoff: {on}\n---\nBUILT\n");
    let chain = |c: Case| {
        at(c, &shop, "shop")
            .file(day("10", "older"), "OLDER\n")
            .file(
                day("12", "genuine"),
                "---\nrepository: shop\n---\nGENUINE \u{e9}\n",
            )
            .file(day("20", "plugin"), plugins)
    };
    let after = |on: &str| chain(inst()).file(day("20", "z"), built(on));
    let q = |reply: &str| {
        let text = QUEUE.replace("@S", &schema(&stage)).replace("@I", reply);
        at(on(), &shop, "shop")
            .option("queue_cmd", "\"@D/q\"")
            .file("q", text)
            .mode("q", 0o755)
    };
    let mut all = vec![
        on(),
        at(on(), &shop, "shop").holds("LAB-42").holds("\"dirty\":3"),
        // a folder below the top
        at(on(), &shop, "shop")
            .file("shop/sub/x", "")
            .with("--cwd", "@D/shop/sub"),
        at(on(), &odd, "My Sh\u{f6}p").holds("as one path part"),
        at(on(), &empty, "none").holds("\"head\":null"),
        at(on(), &detached, "loose").holds("\"branch\":null"),
        at(on(), &shop, "shop").with("--cwd", "@D/nosuch"),
        // the project's note: read, cut, a link inside, a link out
        at(on(), &shop, "shop").file("shop/.remember/now.md", "note \u{e9}\n"),
        at(on(), &shop, "shop").file("shop/.remember/now.md", "\u{e9}".repeat(5000)),
        at(on(), &shop, "shop").file(
            "shop/.remember/now.md",
            format!("x{}", "\u{e9}".repeat(5000)),
        ),
        at(on(), &shop, "shop").link("shop/.remember/now.md", "../a.txt"),
        at(on(), &shop, "shop")
            .link("shop/.remember", "@D/out")
            .file("out/now.md", "OUT"),
        at(on(), &shop, "shop").file("shop/.remember/now.md", ""),
        on().file("work/.remember/now.md", "no repository"),
        // the queue
        q("").holds("lane lane:a: nothing queued"),
        q("{\"id\":\"p/1\"},{\"id\":\"p/2\"}").holds("Queued: 2 open"),
        q("nonsense").holds("queue status: unknown"),
        at(on(), &shop, "shop")
            .option("queue_cmd", "\"@D/none\"")
            .holds("queue status: unknown"),
        // the bucket's handoffs
        chain(on())
            .holds("GENUINE")
            .holds("\"old_chain_flagged\":0"),
        chain(inst()).holds("GENUINE"),
        after("2026-10-20_09-00-00_plugin.md").holds("\"old_chain_flagged\":1"),
        after("\"@D/x.md\"")
            .file("x.md", plugins)
            .holds("\"old_chain_flagged\":1"),
        after("~/x.md")
            .file("acct/x.md", plugins)
            .holds("\"old_chain_flagged\":1"),
        after("2026-10-12_09-00-00_genuine.md").holds("BUILT"),
        after("nosuch.md").holds("BUILT"),
        after("").holds("BUILT"),
        after("\"").holds("BUILT"),
        // dated before the install: genuine whatever it follows
        chain(inst())
            .file(day("14", "early"), built("2026-10-20_09-00-00_plugin.md"))
            .holds("BUILT"),
        // no handoffs: another ending, no time in the name, a link, a folder
        at(on(), &shop, "shop")
            .file(format!("{b}/2026-10-12_09-00-00_x.txt"), "x")
            .file(format!("{b}/note.md"), "x")
            .link(&day("13", "l"), "@D/x")
            .dir(&day("14", "d"))
            .file("x", "x")
            .holds("newest by file name):\\nnone"),
        // two of one time: by name
        chain(on()).file(day("12", "zz"), "ZZ").holds("ZZ"),
        chain(on()).file(day("13", "long"), "\u{e9}".repeat(30_000)),
        chain(on()).file(day("13", "raw"), b"\xff\xe9 raw"),
        chain(on()).file(day("13", "crlf"), "---\r\nkind: x\r\n---\r\n"),
        // this trial's shadows: the newest of all, or this session's own further back
        chain(on())
            .file(shadow("19", SID8), "MINE")
            .holds("(the previous handoff above)"),
        chain(on())
            .file(shadow("19", "aaaaaaaa"), "THEIRS")
            .file(shadow("18", SID8), "MINE")
            .file(shadow("17", SID8), "EARLIER")
            .holds("THEIRS")
            .holds("MINE"),
        chain(on())
            .link(&shadow("19", SID8), "@D/x")
            .file("x", "x")
            .holds("GENUINE"),
        chain(on()).file(format!("{own}/{SID8}_no-time.old-handoff.txt"), "UNDATED"),
        // the bucket of a name that is no path part: as found among the handoffs
        at(on(), &odd, "My Sh\u{f6}p").file(
            format!("{ROOT}/My Sh\u{f6}p/general/2026-10-12_09-00-00_x.md"),
            "ODD",
        ),
    ];
    // a config root whose name is not ASCII, with a name that is not either
    let wide = &[("handoff_root", "\"@D/r\u{e9}\""), ("log_dir", "\"@D/l\"")];
    for r in [&shop, &odd] {
        let name = r.file_name().unwrap().to_str().unwrap();
        let ticket = if name == "shop" { "LAB-42" } else { "general" };
        all.push(
            at(with(measure(ON), wide), r, name)
                .option("handoff_root", "\"@D/r\u{e9}\"")
                .option("log_dir", "\"@D/l\"")
                .file(
                    format!("r\u{e9}/{name}/{ticket}/2026-10-12_09-00-00_x.md"),
                    "WIDE",
                ),
        );
    }
    same(&stage, &all);
}

// ------------------------------------------------------------------ trial-save

fn save(want: &str, stdin: &str) -> Case {
    let c = case(want, &["trial-save", "--sid", SID]).stdin(stdin);
    with(c, &[])
}

/// The object of one call: its kind, a moment id, and the fields given.
fn moment(kind: &str, more: &str) -> String {
    let more = if more.is_empty() {
        String::new()
    } else {
        format!(",{more}")
    };
    format!("{{\"kind\":\"{kind}\",\"moment_id\":\"{SID8}-1a2b3c4d\"{more}}}")
}

const PLACE: &str = "\"repo\":\"work\",\"ticket\":\"LAB-42\"";
const SAVED: &str = "0 {\"native\":{";
const RECORD: &str = "0 {\"record\":\"@D/";

fn none(why: &str) -> String {
    format!("0 {{\"why\":\"{why}\",\"written\":false}}")
}

/// A JSON string.
fn quoted(t: &str) -> String {
    let mut out = String::from("\"");
    for c in t.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

#[test]
fn what_is_no_moment_is_refused_as_perl_refuses_it() {
    let stage = Stage::new("trial-refuse");
    let bad = "64 usage: bad moment_id\n";
    let place = "64 usage: bad repo or ticket\n";
    let mut all = vec![
        save("64 usage: stdin is not a JSON object\n", ""),
        save("64 usage: stdin is not a JSON object\n", "[]"),
        save("64 usage: stdin is not a JSON object\n", "{\"kind\":"),
        save(
            "64 usage: stdin is too large\n",
            &" ".repeat(4 * 1_048_576 + 1),
        ),
        save("64 usage: kind is ", "{}"),
        save("64 usage: kind is ", &moment("moments", "")),
        save("64 usage: kind is ", "{\"kind\":[\"skip\"]}"),
        save(bad, "{\"kind\":\"skip\"}"),
        save(
            bad,
            "{\"kind\":\"skip\",\"moment_id\":\"5e55a002-1a2b3c4d\"}",
        ),
        save(
            bad,
            &format!("{{\"kind\":\"skip\",\"moment_id\":\"{SID8}-1a2b3c4D\"}}"),
        ),
        save(
            bad,
            &format!("{{\"kind\":\"skip\",\"moment_id\":\"{SID8}-../../x\"}}"),
        ),
        save(&none("bad-skip"), &moment("skip", "")),
        save(
            &none("bad-skip"),
            &moment("skip", "\"moment\":{\"status\":\"ok\"}"),
        ),
        save(
            &none("bad-failed"),
            &moment("failed", "\"moment\":{\"status\":\"skipped:cold\"}"),
        ),
        save(place, &moment("moment", "")),
        save(place, &moment("moment", "\"repo\":\"\",\"ticket\":\"x\"")),
        save(place, &moment("moment", "\"repo\":\"x\",\"ticket\":true")),
        save("64 usage: arm is old or native\n", &moment("late", PLACE)),
        save(
            "64 usage: arm is old or native\n",
            &moment("late", &format!("{PLACE},\"arm\":\"x\"")),
        ),
        save(&none("absent"), &moment("skip", "")).no_file(&format!("{T}/trial.json")),
        with(
            save(&none("off:off"), &moment("skip", "")),
            &[("on", "false")],
        ),
        with(save(&none("bad:m3"), &moment("skip", "")), &[("m3", "1")]),
        with(
            save(&none("repo-skipped"), &moment("moment", PLACE)),
            &[("skip_repos", "[\"work\"]")],
        ),
        save(&none("not-owner-config"), &moment("moment", PLACE))
            .env("CLAUDE_CONFIG_DIR", "@D/other"),
        // a skip is recorded there too
        save(
            RECORD,
            &moment("skip", "\"moment\":{\"status\":\"skipped:cold\"}"),
        )
        .env("CLAUDE_CONFIG_DIR", "@D/other"),
        save(&none("exists"), &moment("moment", PLACE))
            .file(format!("{T}/moments/2026-10/{SID8}-1a2b3c4d.json"), "x"),
        save(
            &none("exists"),
            &moment("skip", "\"moment\":{\"status\":\"skipped:cold\"}"),
        )
        .link(
            &format!("{T}/moments/2026-10/{SID8}-1a2b3c4d.json"),
            "nosuch",
        ),
        // the trial's folder cannot take a file
        save(
            "70 error: ",
            &moment("skip", "\"moment\":{\"status\":\"skipped:cold\"}"),
        )
        .file(format!("{T}/moments"), "a file"),
    ];
    // Perl's `$` takes a final newline
    all.push(save(RECORD, &format!(
        "{{\"kind\":\"skip\",\"moment_id\":\"{SID8}-1a2b3c4d\\n\",\"moment\":{{\"status\":\"skipped:cold\\n\"}}}}"
    )));
    all.push(save(SAVED, &moment("skip\\n", PLACE)));
    all.push(save(
        "0 {\"old\":{",
        &moment("late", &format!("{PLACE},\"arm\":\"old\\n\"")),
    ));
    same(&stage, &all);
}

#[test]
fn a_records_fields_are_kept_or_dropped_as_perl_does() {
    let stage = Stage::new("trial-fields");
    let odd = [
        "null",
        "true",
        "false",
        "0",
        "1",
        "-1",
        "5",
        "1.5",
        "1.50",
        "2.0",
        "1e3",
        "-0",
        "-0.0",
        "0.1234567",
        "123456789012345",
        "1234567890123456",
        "\"\"",
        "\"0\"",
        "\"1\"",
        "\"0\\n\"",
        "\"1\\n\"",
        "\"-12\"",
        "\"007\"",
        "\"1.25\"",
        "\"1.\"",
        "\"12\\n\"",
        "\"ok\"",
        "\"ok\\n\"",
        "\"rejected\"",
        "\"lost\"",
        "\"skipped:cold\"",
        "\"skipped:cold\\n\"",
        "\"skipped:x\"",
        "\"save-failed\"",
        "\"m3-idle\"",
        "\"Ab_c.d:e/f-1\"",
        "\"a b\"",
        "\"caf\\u00e9\"",
        "\"/a/b c\"",
        "\"/a\\nb\"",
        "\"/a\\u0000b\"",
        "\"rel/a\"",
        "\"0a1b2c3d\"",
        "12345678",
        "\"0A1b2c3d\"",
        "\"2026-10-21T14:05:12Z\"",
        "\"2026-10-21T14:05:12.123+03:00\"",
        "\"2026-10-21T14:05:12.1234Z\"",
        "\"2026-10-21T14:05:12\"",
        "\"claude-x-5[1m]\"",
        "\"claude-x-5\"",
        "\"arn:aws:x/y\"",
        "\"claude[]\"",
        "\"control\"",
        "\"payload\\n\"",
        "\"env\"",
        "\"cached\"",
        "[]",
        "{}",
        "[\"five_hour:92\",\"arm:unknown\",\"x\",3,null,[],\"a:1\\n\"]",
    ];
    let long = [
        format!("\"/{}\"", "a".repeat(1023)),
        format!("\"/{}\"", "\u{e9}".repeat(1023)),
        format!("\"/{}\"", "a".repeat(1024)),
        format!("\"{}\"", "\u{e9}".repeat(255)),
        format!("\"{}\"", "b".repeat(256)),
        format!("\"{}\"", "a".repeat(64)),
        format!("\"{}\\n\"", "a".repeat(64)),
        format!("\"{}\"", "a".repeat(65)),
        format!("[{}]", ["\"w:1\""; 12].join(",")),
    ];
    let values: Vec<&str> = odd
        .iter()
        .copied()
        .chain(long.iter().map(String::as_str))
        .collect();
    let moment_keys = [
        "session_id",
        "kind",
        "trigger",
        "position",
        "ht",
        "ht_rerun",
        "turn_id",
        "nonce",
        "opened_at",
        "plugin_side",
        "facts_age_s",
        "model",
        "cc_version",
        "worktree",
        "branch",
        "head",
        "dirty",
        "old_chain_flagged",
        "tokens",
        "windows",
        "reply",
        "text",
        "v",
    ];
    let arm_keys = [
        "status",
        "started_at",
        "ended_at",
        "http_status",
        "error",
        "input_tokens",
        "output_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "read_share",
        "reads_est",
        "late",
        "filled_sha256",
        "adapter_sha256",
        "cc_version",
        "head_sha256",
        "tail_sha256",
        "prompt_arm",
        "prompt_sha256",
        "arm_source",
        "cache_prefix_flag",
        "transcript_flag",
        "precompact_hooks",
        "tail_supplied",
        "compact_text_added",
        "tail_line_sha256",
        "skill_sha256",
        "path",
        "redacted",
    ];
    let mut all = Vec::new();
    for (i, v) in values.iter().enumerate() {
        // every key with this value; the status apart, which decides whether a record is made
        let of = |keys: &[&str]| -> String {
            let l: Vec<String> = keys.iter().map(|k| format!("\"{k}\":{v}")).collect();
            l.join(",")
        };
        let arm = of(&arm_keys);
        let m = of(&moment_keys);
        all.push(save(SAVED, &moment("moment", &format!(
            "{PLACE},\"moment\":{{{m},\"status\":{v}}},\"old\":{{{arm}}},\"native\":{{{arm}}}"
        ))));
        let failed = format!(
            "\"moment\":{{{m},\"status\":\"save-failed\"}},\"old\":{{{arm}}},\"native\":{v}"
        );
        all.push(save(RECORD, &moment("failed", &failed)));
        let skipped = format!("\"moment\":{{{m},\"status\":\"skipped:near-limit\"}}");
        if i % 3 == 0 {
            all.push(save(RECORD, &moment("skip", &skipped)));
        }
        // the repo and the ticket
        let named = format!("\"repo\":{v},\"ticket\":{v}");
        all.push(save("", &moment("moment", &named)));
    }
    let hex = "b".repeat(64);
    all.push(save(SAVED, &moment("moment", &format!(
        "{PLACE},\"old\":{{\"skill_sha256\":{{\"a/b\":\"{hex}\",\"../c\":\"{hex}\",\"d\":\"x\",\"e\":null,\"\u{e9}\":\"{hex}\"}}}},\
         \"native\":{{\"skill_sha256\":{{}}}}"
    ))));
    same(&stage, &all);
}

/// Texts with a secret of many a kind, made from parts so that no scan of this repository finds one.
fn secrets() -> Vec<String> {
    let j = |a: &str, b: &str| format!("{a}{b}");
    let word = "Ab1".repeat(16);
    vec![
        j("AK", "IAABCDEFGHIJKLMNOP"),
        j("gh", &format!("p_{word}")),
        j("github_", &format!("pat_{word}{word}")),
        j("gl", "pat-ABCDEFGHIJKLMNOPQRSTUV"),
        j("xo", "xb-1234567890-abcdef"),
        j("sk-", "ant-abcdefghijklmnopqrstuvwxyz"),
        j("sk-", "abcdefghij0123456789"),
        j("npm", &format!("_{}", &word[..36])),
        j("Bear", "er abcdefghijklmnop0123456789"),
        j("https://us", "er:hunter22@example.invalid/x"),
        j("pass", "word = hunter2hunter2"),
        j(
            "-----BEG",
            &format!("IN RSA PRIVATE KEY-----\n{word}\n{word}\n-----END RSA PRIVATE KEY-----"),
        ),
        j(
            "eyJ",
            "hbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijk",
        ),
        j("Coo", "kie: session=0123456789abcdef"),
    ]
}

#[test]
fn a_reply_is_saved_with_its_secrets_replaced() {
    let stage = Stage::new("trial-secrets");
    let both = |old: &str, native: &str| {
        let (old, native) = (quoted(old), quoted(native));
        moment(
            "moment",
            &format!(
                "{PLACE},\"moment\":{{\"kind\":\"m3-auto\"}},\"old\":{{\"status\":\"ok\",\"reply\":{old}}},\
             \"native\":{{\"status\":\"ok\",\"reply\":{native}}}"
            ),
        )
    };
    let start = |slug: &str| format!("=== OLD-HANDOFF START {slug} ===\n");
    const END: &str = "=== OLD-HANDOFF END ===\n";
    let mut all = Vec::new();
    for s in secrets() {
        let old = format!("{}here {s} and\n\"{s}\"\n{END}{s}", start("a-b"));
        let native = format!("<analysis>{s}</analysis><summary>\u{e9} {s}\nkey: {s}</summary>");
        all.push(save(SAVED, &both(&old, &native)));
        // unframed, twice, and beside a letter outside ASCII
        all.push(save(SAVED, &both(&format!("{s}\n{s}\u{4e2d}"), &s)));
        // in the slug, in the ticket, in the fields of the record
        let low = s
            .to_lowercase()
            .replace(['_', ' ', '.', '=', ':', '/', '@', '\n'], "-");
        all.push(save(SAVED, &both(&format!("{}x\n", start(&low)), "x")));
    }
    let every = secrets().join("\n");
    all.push(save(SAVED, &both(&every, &every)));
    // the user's own rules
    let own = save(SAVED, &both("a zebra-77 b\nplum", "zebra-1"));
    all.push(own.option("secret_extra_rules", "\"HARD:zebra-[0-9]+\\nWARN:plum\""));
    // what is saved holds none of them, whatever Perl does (the case's own input stands beside HOME's)
    for (c, s) in all.iter().step_by(3).zip(secrets()) {
        let seen = pair::run(&stage, &stage.dir.join("own"), c, Side::Native);
        let saved = seen.left.iter().filter(|l| l.starts_with("\"acct/.cache/"));
        let saved: Vec<&String> = saved.collect();
        let marks = saved.iter().filter(|l| l.contains("[redacted:")).count();
        assert_eq!(marks, 2, "{saved:#?}");
        let first = s.lines().next().unwrap();
        assert!(!saved.iter().any(|l| l.contains(first)), "{s}");
    }
    same(&stage, &all);
}

/// A spec without secret rules, or with none that can be read: no reply reaches the disk.
#[test]
fn without_rules_no_reply_is_saved() {
    for (i, rules) in ["[]", "{\"rules\":[]}", "null", "[{\"id\":\"x\"}]"]
        .iter()
        .enumerate()
    {
        let stage = Stage::new(&format!("trial-no-rules-{i}"));
        let p = stage.plugin.join("assets/handoff-spec.json");
        let t = std::fs::read_to_string(&p).unwrap();
        let at = t.find("\"secret_rules\"").unwrap();
        // the first of a repeated key loses: the value put in stands last
        let end = t.rfind('}').unwrap();
        assert!(at < end);
        std::fs::write(
            &p,
            format!("{},\"secret_rules\":{rules}}}", t[..end].trim_end()),
        )
        .unwrap();
        let arm = "{\"status\":\"ok\",\"reply\":\"text\"}";
        let stdin = moment("moment", &format!("{PLACE},\"old\":{arm},\"native\":{arm}"));
        same(&stage, &[save(SAVED, &stdin).holds("no-scan")]);
    }
}

#[test]
fn replies_of_every_form_are_saved_as_perl_saves_them() {
    let stage = Stage::new("trial-replies");
    let arm = |status: &str, reply: &str| format!("{{\"status\":\"{status}\",\"reply\":{reply}}}");
    let old = |reply: &str| {
        let a = arm("ok", &quoted(reply));
        save(SAVED, &moment("moment", &format!("{PLACE},\"old\":{a}")))
    };
    let native = |reply: &str| {
        let a = arm("ok", &quoted(reply));
        save(SAVED, &moment("moment", &format!("{PLACE},\"native\":{a}")))
    };
    let mut all = Vec::new();
    for t in [
        "plain",
        " \n",
        "=== OLD-HANDOFF START a-b ===\nbody\n=== OLD-HANDOFF END ===\nafter",
        "before\n=== OLD-HANDOFF START a-b === \t\nbody\n=== OLD-HANDOFF END === \t\nafter",
        "=== OLD-HANDOFF START ===\nbody",
        "=== OLD-HANDOFF START  ===\nbody",
        "=== OLD-HANDOFF START Bad Slug ===\nbody",
        "=== OLD-HANDOFF START ../../x ===\nbody",
        "=== OLD-HANDOFF START a === ===\nbody",
        "=== OLD-HANDOFF START a ===\r\nbody\r\n=== OLD-HANDOFF END ===\r\n",
        "=== OLD-HANDOFF START a ===",
        "=== OLD-HANDOFF START 0 ===\nbody",
        "=== OLD-HANDOFF START a ===\n=== OLD-HANDOFF END ===",
        "=== OLD-HANDOFF END ===\n=== OLD-HANDOFF START a ===\nx\n=== OLD-HANDOFF START b ===\n",
        "x === OLD-HANDOFF START a ===\nbody",
        "=== OLD-HANDOFF START \u{e9} ===\nb\u{4e2d}dy",
        "=== OLD-HANDOFF START aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa ===\nx",
        "REUSE",
        "REUSED x",
        "REUSE nosuch",
        "REUSE /nosuch",
        "\n \u{a0}REUSE\t@D/x \nmore",
        "REUSE ~/.cache/afk-compact-trial/trial.json",
    ] {
        all.push(old(t).file("x", "x"));
    }
    for t in [
        "<summary>s</summary>",
        "a<analysis>x</analysis>b<analysis>y</analysis><summary>s</summary><summary>t</summary>",
        "<summary>open",
        "<analysis>open <summary>s</summary>",
        "<analysis><summary>in</summary></analysis>out",
        "\u{e9} none",
        "0",
    ] {
        all.push(native(t));
    }
    // REUSE of a shadow of this bucket, another bucket's, a link into it, one of another ending
    let shadow =
        |bucket: &str| format!("{T}/old/{bucket}/2026-10-20_09-00-00_aaaaaaaa_x.old-handoff.txt");
    for (path, to) in [
        (shadow("work/LAB-42"), shadow("work/LAB-42")),
        (shadow("work/LAB-43"), shadow("work/LAB-43")),
        (
            shadow("work/LAB-42"),
            format!("{T}/old/work/LAB-42/../LAB-42/2026-10-20_09-00-00_aaaaaaaa_x.old-handoff.txt"),
        ),
        (
            format!("{T}/old/work/LAB-42/x.txt"),
            format!("{T}/old/work/LAB-42/x.txt"),
        ),
        (shadow("work/LAB-42/sub"), shadow("work/LAB-42/sub")),
    ] {
        all.push(
            old(&format!("REUSE @D/{to}"))
                .file(&path, "x")
                .dir(&format!("{T}/old/work/LAB-42")),
        );
        all.push(
            old("REUSE @D/way \t")
                .file(&path, "x")
                .link("way", &format!("@D/{to}")),
        );
    }
    all.push(
        old(&format!("REUSE ~/{}", &shadow("work/LAB-42")[5..])).file(shadow("work/LAB-42"), "x"),
    );
    // a reply with another status, of another kind, none
    for a in [
        arm("cancelled", "\"text\""),
        arm("rejected", "\"text\""),
        arm("ok", "\"\""),
        arm("ok", "null"),
        arm("ok", "5"),
        arm("ok", "[\"text\"]"),
        arm("ok", "true"),
        "\"text\"".into(),
        "null".into(),
    ] {
        all.push(save(
            SAVED,
            &moment("moment", &format!("{PLACE},\"old\":{a},\"native\":{a}")),
        ));
        for one in ["old", "native"] {
            let l = format!("{PLACE},\"arm\":\"{one}\",\"old\":{a},\"native\":{a}");
            all.push(save("0 {\"", &moment("late", &l)));
        }
    }
    // names of the file: a clash, the moment's kind, the repo's and the ticket's bucket
    let text = arm("ok", "\"text\"");
    let two = format!("\"old\":{text},\"native\":{text}");
    let taken = |n: &str| {
        format!("{T}/native/work/LAB-42/2026-10-21_13-05-12_{SID8}_{n}.native-summary.txt")
    };
    all.push(save(SAVED, &moment("moment", &format!("{PLACE},{two}"))).file(taken("moment"), "x"));
    all.push(
        save(SAVED, &moment("moment", &format!("{PLACE},{two}")))
            .file(taken("moment"), "x")
            .link(&taken("moment-2"), "nosuch"),
    );
    let mut full = save(
        "70 error: trial: no free shadow name",
        &moment("moment", &format!("{PLACE},{two}")),
    );
    for i in 1..=20 {
        let n = if i > 1 {
            format!("moment-{i}")
        } else {
            "moment".into()
        };
        full = full.file(taken(&n), "x");
    }
    all.push(full);
    for kind in ["m1-owner", "m3-idle\\n", "a/b", "x y"] {
        let m = format!("{PLACE},\"moment\":{{\"kind\":\"{kind}\"}},{two}");
        all.push(save(SAVED, &moment("moment", &m)));
    }
    let long = "n".repeat(101);
    for name in [
        "My Project",
        "\u{e9}t\u{e9}",
        ".",
        "..",
        "/",
        "../../x",
        "...a",
        "--a--",
        "a\\nb",
        "a\\n",
        "5",
        &long,
        "a..b",
        "\u{4e2d}",
        "-",
        "a/b/c",
    ] {
        let m = format!("\"repo\":\"{name}\",\"ticket\":\"{name}\",{two}");
        let c = save(SAVED, &moment("moment", &m));
        // Perl warns of a path that ends in a newline
        all.push(if name.ends_with("\\n") { c.warns() } else { c });
    }
    // the skip-list names a repo as found, or by its bucket
    let m = format!("\"repo\":\"My Project\",\"ticket\":\"x\",{two}");
    all.push(with(
        save(&none("repo-skipped"), &moment("moment", &m)),
        &[("skip_repos", "[\"My Project\"]")],
    ));
    // the largest reply that is saved, and one letter more
    for n in [1_048_576, 1_048_577] {
        let a = arm(
            "ok",
            &format!(
                "\"{}\"",
                "\u{e9} ".repeat(n / 2) + if n % 2 == 1 { "x" } else { "" }
            ),
        );
        all.push(save(
            SAVED,
            &moment("moment", &format!("{PLACE},\"native\":{a}")),
        ));
    }
    same(&stage, &all);
}
