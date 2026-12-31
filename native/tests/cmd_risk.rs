//! `risk` against its Perl twin: whole calls through each helper's main, over the same files. The answers and
//! every file left must be the same; skills_base.rs compares the classes of some thousand commands. Where
//! git does not answer, the native side may ask more than Perl and never less.
#![cfg(unix)]

mod common;

use common::stage::{Answer, Left, NOW, STARTED, Who, World, differs};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
const OLD: &str = "1c5e7a10-1111-4222-8333-444455556666";
const OLDER: &str = "2d5e7a10-1111-4222-8333-444455556666";

fn git(dir: &Path, args: &[&str]) -> String {
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).args(args);
    c.env_clear().env("PATH", "/usr/bin:/bin").env("HOME", dir);
    c.envs(["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"].map(|k| (k, "t")));
    c.envs(["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"].map(|k| (k, "t@example.com")));
    let o = c.output().unwrap();
    assert!(o.status.success(), "{args:?}: {o:?}");
    String::from_utf8(o.stdout).unwrap().trim_end().to_string()
}

/// Writes the files and commits them; the commit.
fn commit(w: &World, repo: &str, files: &[(&str, &str)]) -> String {
    let dir = w.dir.join(repo);
    std::fs::create_dir_all(&dir).unwrap();
    if !dir.join(".git").exists() {
        git(&dir, &["init", "-q"]);
        git(&dir, &["symbolic-ref", "HEAD", "refs/heads/feat/x"]);
    }
    for (f, x) in files {
        w.put(&format!("{repo}/{f}"), x);
    }
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "--allow-empty", "-m", "x"]);
    git(&dir, &["rev-parse", "HEAD"])
}

const FILES: &[(&str, &str)] = &[
    ("Makefile", "test:\n\t./t\n"),
    ("README.md", "x\n"),
    ("src/app.rb", "x\n"),
    (".gitignore", "ignored/\n"),
];

fn root(w: &World) -> String {
    format!("home/.local/state/{}/handoffs", w.brand())
}

/// This session's record: the work tree and the commit it began on.
fn record(w: &World, repo: &str, head: &str) {
    let data = format!(
        "{{\"session_id\":\"{SID}\",\"pid\":4242,\"pid_lstart\":\"{STARTED}\",\"worktree\":\"{}\",\
         \"head\":{head},\"ts\":\"{NOW}\"}}",
        w.at(repo)
    );
    let f = "4242-1792494312.live-0b5e7a10.json";
    w.put(&format!("{}/.sessions/by-pid/{f}", root(w)), data);
}

/// The two sessions before this one.
fn linked_to(w: &World, reason: &str) {
    let r = root(w);
    let link =
        |p: &str| format!("{{\"previous_session_id\":\"{p}\",\"lineage_reason\":\"{reason}\"}}");
    w.put(&format!("{r}/.sessions/{SID}.lineage.json"), link(OLD));
    w.put(&format!("{r}/.sessions/{OLD}.lineage.json"), link(OLDER));
}

/// The random id of a session without a record.
fn plain(mut t: String) -> String {
    let at: Vec<usize> = t.match_indices("anon-").map(|(i, _)| i + 5).collect();
    for i in at.into_iter().rev() {
        let n = t[i..].bytes().take_while(u8::is_ascii_hexdigit).count();
        t.replace_range(i..i + n, "N");
    }
    t
}

fn files(w: &World) -> Left {
    let one = |(p, m, d): (std::path::PathBuf, u32, Vec<u8>)| {
        let p = plain(p.to_str().unwrap().to_string()).into();
        let d = String::from_utf8(d).map_or_else(|e| e.into_bytes(), |t| plain(t).into_bytes());
        (p, m, d)
    };
    w.files().into_iter().map(one).collect()
}

fn run(w: &World, who: Who, tree: &dyn Fn(&World), args: &[&str]) -> (Answer, Left) {
    w.fresh(tree);
    let dir = format!("{}/", w.dir.display());
    let mut a = vec!["risk".to_string()];
    a.extend(args.iter().map(|x| x.replace("ROOT/", &dir)));
    let r = w.call(who, "x", &a);
    (r, files(w))
}

/// Both sides the same; the answer.
fn same(w: &World, tree: &dyn Fn(&World), args: &[&str]) -> Answer {
    let p = run(w, Who::Perl, tree, args);
    let n = run(w, Who::Native, tree, args);
    assert_eq!(n.0, p.0, "{args:?}");
    if let Some(d) = differs(&n.1, &p.1) {
        panic!("{args:?}: {d}");
    }
    n.0
}

/// `ask`, where the call may go to Perl for a pattern that is not the shipped one; whether it did.
fn ask_routed(w: &World, cmd: &str) -> bool {
    w.put("c/cmd", cmd);
    let args = ["--cmd-file", "ROOT/c/cmd", "--cwd", "ROOT/g/repo"];
    if run(w, Who::Native, &|_| {}, &args).0.1 != "REFUSED: helper-runtime\n" {
        same(w, &|_| {}, &args);
        return false;
    }
    let p = run(w, Who::Perl, &|_| {}, &args);
    assert_eq!(run(w, Who::Routed, &|_| {}, &args), p, "{cmd}");
    true
}

/// `risk` of one command in a repository.
fn ask(w: &World, tree: &dyn Fn(&World), repo: &str, cmd: &str) -> Answer {
    w.put("c/cmd", cmd);
    let cwd = format!("ROOT/{repo}");
    same(w, tree, &["--cmd-file", "ROOT/c/cmd", "--cwd", &cwd])
}

fn first(a: &Answer) -> &str {
    a.1.lines().next().unwrap_or("")
}

#[test]
fn words_of_the_call() {
    let w = World::new("risk-usage");
    commit(&w, "g/repo", FILES);
    let cmds: [(&str, Vec<u8>); 14] = [
        ("ok", b"git status\n".to_vec()),
        ("crlf", b"git status\r\n".to_vec()),
        ("two", b"git status\n\n".to_vec()),
        ("empty", Vec::new()),
        ("blank", b" \t\n\n".to_vec()),
        ("nul", b"git status\0".to_vec()),
        ("full", format!("git log {}", "a".repeat(8184)).into_bytes()),
        ("long", format!("git log {}", "a".repeat(8185)).into_bytes()),
        ("latin", b"git log -- caf\xe9".to_vec()),
        ("wide", "git log -- caf\u{e9}\u{a0}x".into()),
        ("nbsp", "\u{a0}".into()),
        ("away", b"cat /etc/hosts".to_vec()),
        ("b\u{e9}", b"git status".to_vec()),
        ("closed", b"git status".to_vec()),
    ];
    for (f, x) in &cmds {
        w.put(&format!("c/{f}"), x);
    }
    let closed = std::fs::Permissions::from_mode(0o0);
    std::fs::set_permissions(w.dir.join("c/closed"), closed).unwrap();
    let cwd = "ROOT/g/repo";
    let mut codes = Vec::new();
    for (f, _) in &cmds {
        let f = format!("ROOT/c/{f}");
        codes.push(same(&w, &|_| {}, &["--cmd-file", &f, "--cwd", cwd]).0);
        same(&w, &|_| {}, &["--cmd-file", &f, "--source", "own"]);
    }
    assert!(codes.contains(&0) && codes.contains(&64), "{codes:?}");
    for a in [
        &[][..],
        &["x"],
        &["--cmd-file"],
        &["--cmd-file", ""],
        &["--cmd-file", "ROOT/c"],
        &["--cmd-file", "ROOT/c/none"],
        &["--cmd-file", "ROOT/c/ok", "x", "y"],
        &["--cmd-file", "ROOT/c/ok", "--source", ""],
        &["--cmd-file", "ROOT/c/ok", "--source", "Own"],
        &["--cmd-file", "ROOT/c/ok", "--cwd", "ROOT/none"],
        &["--cmd-file", "ROOT/c/ok", "--cwd", "ROOT/c/ok"],
        &["--cmd-file", "ROOT/c/ok", "--cwd", ""],
        &["--cmd-file", "ROOT/c/ok", "--cwd", "~"],
        &["--cmd-file", "../c/ok", "--cwd", "../g/repo/src"],
        &["--cmd-file", "ROOT/c/ok", "--nope"],
        &["--cmd", "ROOT/c/ok", "--so", "own"],
    ] {
        same(&w, &|_| {}, a);
    }
}

#[test]
fn builds_and_starts() {
    let w = World::new("risk-build");
    let start = commit(&w, "g/repo", FILES);
    let quoted = |h: &str| format!("\"{h}\"");
    let at_start = |w: &World| record(w, "g/repo", &quoted(&start));
    let none = "risk: none (test-build)";
    assert_eq!(first(&ask(&w, &at_start, "g/repo", "make test")), none);
    // a session without a record, a record without a commit, one git does not have, one that is none
    let asks = |tree: &dyn Fn(&World), what: &str, cmd: &str| {
        let a = ask(&w, tree, "g/repo", cmd);
        assert!(
            a.1.starts_with("risk: ask (") && a.1.contains(what),
            "{a:?}"
        );
    };
    asks(&|_| {}, "is not known", "make test");
    for h in [
        "null",
        "\"--output=x\"",
        "[1]",
        "1234567",
        &quoted(&"0".repeat(40)),
    ] {
        asks(&|w| record(w, "g/repo", h), "is not known", "make test");
    }
    // predecessors: through clear and handoff-resume, not through a fork
    let linked = |reason: &'static str| {
        let start = start.clone();
        move |w: &World| {
            record(w, "g/repo", "\"0000000\"");
            linked_to(w, reason);
            let r = root(w);
            let old = format!(
                "{{\"session_id\":\"{OLDER}\",\"worktree\":\"{}\",\"head\":\"{start}\",\
                 \"ts\":\"2026-10-01T00:00:00Z\"}}",
                w.at("g/repo/")
            );
            let f = format!("{r}/.sessions/by-pid/7-1790000000.ended-2d5e7a10.json");
            w.put(&f, old);
        }
    };
    for reason in ["clear", "handoff-resume"] {
        let a = ask(&w, &linked(reason), "g/repo", "make test");
        assert_eq!(first(&a), none, "{reason}");
    }
    asks(&linked("fork"), "is not known", "make test");
    // a predecessor's record: torn it counts for nothing; one that Perl's reader alone takes is not known
    let odd = |data: &'static str| {
        let (start, f) = (start.clone(), "7-1790000000.ended-2d5e7a10.json");
        move |w: &World| {
            linked_to(w, "clear");
            record(w, "g/repo", &format!("\"{start}\""));
            w.put(&format!("{}/.sessions/by-pid/{f}", root(w)), data);
        }
    };
    let torn = ask(&w, &odd("{\"session_id\":"), "g/repo", "make test");
    assert_eq!(first(&torn), none);
    let raw = odd("{\"session_id\":\"2d5e7a10-1111-4222-8333-444455556666\",\"cwd\":\"a\tb\"}");
    let args = ["--cmd-file", "ROOT/c/cmd", "--cwd", "ROOT/g/repo"];
    let a = run(&w, Who::Native, &raw, &args).0;
    assert!(a.1.contains("is not known"), "{a:?}");
    // recorded commands
    let jobs = |w: &World| {
        at_start(w);
        let row = "{\"command\":\"./x.sh a\"}\n{\"command\":\"cp a ~/b\"}\n";
        w.put(&format!("{}/.watch/{OLD}/jobs.jsonl", root(w)), row);
    };
    let a = ask(&w, &jobs, "g/repo", "./x.sh a");
    assert_eq!(first(&a), "risk: none (recorded)");
    asks(&jobs, "write-outside", "cp a ~/b");
    // another file changed, then a definition: untracked, changed, committed
    w.put("g/repo/src/app.rb", "y\n");
    assert_eq!(first(&ask(&w, &at_start, "g/repo", "make test")), none);
    w.put("g/repo/ignored/Makefile", "test:\n");
    let a = ask(&w, &at_start, "g/repo/ignored", "make test");
    assert!(a.1.contains("defines no such"), "{a:?}");
    for f in ["a b/Makefile", "caf\u{e9}.mk", "sub/.envrc", "x.gradle"] {
        w.put(&format!("g/repo/{f}"), "x");
        asks(&at_start, "differs from HEAD", "make test");
        asks(&jobs, "a recorded command asks too", "./x.sh a");
        std::fs::remove_file(w.dir.join("g/repo").join(f)).unwrap();
    }
    let now = commit(
        &w,
        "g/repo",
        &[("sub/caf\u{e9}.mk", "x\n"), ("go.mod", "x\n")],
    );
    asks(&at_start, "changed since", "make test");
    asks(&jobs, "a recorded command asks too", "./x.sh a");
    let at_now = |w: &World| record(w, "g/repo", &quoted(&now));
    assert_eq!(first(&ask(&w, &at_now, "g/repo", "make test")), none);
    // renamed and not committed: as in Perl the old name is not seen
    git(&w.dir.join("g/repo"), &["mv", "go.mod", "go.txt"]);
    assert_eq!(first(&ask(&w, &at_now, "g/repo", "make test")), none);
    // an index that cannot be read
    w.put("g/repo/.git/index", "torn");
    asks(&at_now, "could not be checked", "make test");
}

#[test]
fn settings_and_spec() {
    let w = World::new("risk-settings");
    commit(&w, "g/repo", FILES);
    let set = |w: &World| {
        w.options(&[
            ("prod_patterns", "\"live;eu-[0-9]\""),
            ("protected_branches", "\"mine/*;deep/**\""),
            ("log_dir", &format!("\"{}\"", w.at("home/logs"))),
        ]);
        w.put("home/logs/s/jobs.jsonl", "{\"command\":\"./x.sh\"}\n");
    };
    for (cmd, what) in [
        ("cat live.yml", "user-prod-1"),
        ("kubectl get pods -n prod", "prod-token"),
        ("./x --to EU-1 eu-2", "user-prod-2"),
        ("git push origin mine/x", "protected-push"),
        ("git push origin Deep/a/b", "protected-push"),
        ("git push origin feat/x", "classes: push"),
    ] {
        let a = ask(&w, &set, "g/repo", cmd);
        assert!(a.1.contains(what), "{cmd}: {a:?}");
    }
    // a secret's value is neither printed nor logged
    let token = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    let cmd = format!("./x --token {token}");
    let a = ask(&w, &set, "g/repo", &cmd);
    assert!(a.1.contains("credential-value"), "{a:?}");
    let left = files(&w);
    let row = |p: &Path| p.extension().is_some_and(|e| e == "jsonl");
    let held = |d: &[u8]| String::from_utf8_lossy(d).contains(&token);
    assert!(!a.1.contains(&token) && !a.2.contains(&token));
    assert!(!left.iter().any(|(_, _, d)| held(d)));
    assert!(left.iter().any(|(p, _, d)| row(p) && !d.is_empty()));

    let spec = "stage/assets/handoff-spec.json";
    let shipped = std::fs::read_to_string(w.dir.join(spec)).unwrap();
    let cmds = ["git status", "git push origin main", "cat prod.yml", "./x"];
    let with = |key: &str, new: &str| {
        let at = shipped.find(&format!("\"{key}\":")).unwrap();
        // the key renamed, and one of its name with the new value before it
        let new = format!("\"{key}\": {new}, \"was_{key}\":");
        [&shipped[..at], &new, &shipped[at + key.len() + 3..]].concat()
    };
    let mut routed = Vec::new();
    for key in [
        "readonly_cmd_re",
        "test_build_re",
        "risk_classes",
        "outward_classes",
        "explicit_gate_classes",
        "protected_branch_re",
        "prod_classes",
    ] {
        for new in ["\"\"", "[]", "null"] {
            w.put(spec, with(key, new));
            for cmd in cmds {
                routed.push(ask_routed(&w, cmd));
            }
        }
    }
    for (key, new) in [
        ("readonly_cmd_re", "\"^git status$\""),
        ("protected_branch_re", "\"^feat\""),
        ("protected_branch_re", "\"(\""),
        (
            "outward_classes",
            "[{\"id\":\"x\",\"re\":\"git\"},{\"id\":\"y\",\"re\":\"(\"},{\"re\":\"x\"},3]",
        ),
        (
            "risk_classes",
            "[{\"id\":\"network\",\"re\":\"x\"},{\"id\":\"other\",\"re\":\"x\"}]",
        ),
    ] {
        w.put(spec, with(key, new));
        for cmd in cmds {
            routed.push(ask_routed(&w, cmd));
        }
    }
    let n = routed.iter().filter(|r| **r).count();
    assert!(n < routed.len() / 3, "{n} of {} went to Perl", routed.len());
    for broken in ["{", "[]"] {
        w.put(spec, broken);
        ask(&w, &|_| {}, "g/repo", "git status");
    }
    // a pattern that is Perl's: the call goes there
    w.put(
        spec,
        with(
            "outward_classes",
            "[{\"id\":\"x\",\"re\":\"(?<!a)git(?=x)\"}]",
        ),
    );
    w.put("c/cmd", "git status");
    let args = ["--cmd-file", "ROOT/c/cmd", "--cwd", "ROOT/g/repo"];
    let p = run(&w, Who::Perl, &|_| {}, &args);
    assert_eq!(p.0.0, 0, "{p:?}");
    assert_eq!(run(&w, Who::Routed, &|_| {}, &args), p);
    assert_eq!(run(&w, Who::Native, &|_| {}, &args).0.0, 3);
}

/// A git that does not answer one call: too slow, cut off, killed, failed.
const STUB: &str = "#!/bin/sh
case \"$*\" in *\"$RISK_ON\"*) case \"$RISK_HOW\" in
  slow) exec sleep 4 ;;
  cut) exec head -c 5000000 /dev/zero ;;
  kill) kill -9 $$ ;;
  fail) exit 3 ;;
esac ;; esac
exec /usr/bin/git \"$@\"
";

fn classes(a: &Answer) -> Vec<String> {
    let l = a.1.lines().find_map(|l| l.strip_prefix("risk: ask ("));
    let l = l.map(|l| l.trim_end_matches(')').split(", ").map(String::from));
    l.map(|l| l.collect()).unwrap_or_default()
}

#[test]
fn a_git_that_does_not_answer_asks() {
    let mut w = World::new("risk-git");
    let start = commit(&w, "g/repo", FILES);
    let repo = w.dir.join("g/repo");
    git(&repo, &["update-ref", "refs/remotes/origin/live", "HEAD"]);
    let head = "refs/remotes/origin/HEAD";
    git(&repo, &["symbolic-ref", head, "refs/remotes/origin/live"]);
    w.put("bin/git", STUB);
    let own = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(w.dir.join("bin/git"), own).unwrap();
    let tree = |w: &World| record(w, "g/repo", &format!("\"{start}\""));
    let args = ["--cmd-file", "ROOT/c/cmd", "--cwd", "ROOT/g/repo"];
    let mut more = Vec::new();
    for (on, cmd) in [
        ("--show-toplevel", "git status"),
        ("--show-toplevel", "git push origin feat/x"),
        ("status --porcelain", "make test"),
        ("diff --name-only", "make test"),
        ("ls-files", "make test"),
        ("@{upstream}", "git push"),
        ("refs/remotes/origin/HEAD", "git push origin feat/x"),
        ("-q HEAD", "git push"),
    ] {
        w.put("c/cmd", cmd);
        w.env = vec![(
            "PATH".into(),
            format!("{}:/usr/bin:/bin", w.at("bin")).into(),
        )];
        let well = same(&w, &tree, &args);
        assert!(!well.1.contains("protected-push"), "{cmd}: {well:?}");
        for how in ["slow", "cut", "kill", "fail"] {
            w.env.truncate(1);
            w.env.push(("RISK_ON".into(), on.into()));
            w.env.push(("RISK_HOW".into(), how.into()));
            let p = run(&w, Who::Perl, &tree, &args).0;
            let n = run(&w, Who::Native, &tree, &args).0;
            assert_eq!((n.0, &n.2), (0, &String::new()), "{on} {how}: {n:?}");
            let (nc, pc) = (classes(&n), classes(&p));
            assert!(!nc.is_empty(), "{on} {how}: {n:?}");
            assert!(pc.iter().all(|c| nc.contains(c)), "{on} {how}: {n:?} {p:?}");
            if cmd.contains("push") {
                assert!(n.1.contains("protected-push"), "{on} {how}: {n:?}");
            }
            if n != p {
                more.push(format!("{on} {how}: {:?} for {:?}", n.1, p.1));
            }
        }
    }
    println!("asks more than Perl:\n{}", more.join("\n"));
}
