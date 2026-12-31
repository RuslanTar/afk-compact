//! `migrate` against the Perl helper (tests/common/pair.rs): the dry run and the copy of both old
//! default folders under a HOME of the case's own, every file left compared with its mode and time;
//! links, special and closed files, running sessions, a full disk, a file that grows.
#![cfg(unix)]

mod common;

use common::pair::{Case, SID, Seen, Stage, case, same_but};

const OLD: &str = "acct/.claude/handoffs";
const NEW: &str = "acct/.local/state/afk-compact/handoffs";
const OLD_D: &str = "acct/.claude/trash-staging";
const NEW_D: &str = "acct/.local/state/afk-compact/disposable";
/// The start of this test's own process in no record.
const WRONG: &str = "Tue Oct 20 14:05:12 2020";

fn dry() -> Case {
    case("0 migrate: dry run, nothing written", &["migrate"])
}

fn apply() -> Case {
    case(
        "0 migrate: copying (nothing is deleted",
        &["migrate", "--apply"],
    )
}

/// A copy's temp name holds its process and a number.
fn mask(s: &mut Seen) {
    let key = b".part-";
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.out.len() {
        out.push(s.out[i]);
        i += 1;
        if out.ends_with(key) {
            let more = |c: &&u8| c.is_ascii_digit() || **c == b'-';
            i += s.out[i..].iter().take_while(more).count();
        }
    }
    s.out = out;
}

/// The dry run and the copy of a case.
fn both(all: &mut Vec<Case>, with: impl Fn(Case) -> Case) {
    all.push(with(dry()));
    all.push(with(apply()));
}

/// What an old folder may hold.
fn full(c: Case) -> Case {
    c.file(format!("{OLD}/repo/a.md"), "one\n")
        .time(format!("{OLD}/repo/a.md"), 1_600_000_100, 1_600_000_000)
        .file(format!("{OLD}/repo/deep/b.md"), "x".repeat(200_000))
        .mode(&format!("{OLD}/repo/deep/b.md"), 0o444)
        .file(format!("{OLD}/repo/run.sh"), "#!/bin/sh\n")
        .mode(&format!("{OLD}/repo/run.sh"), 0o755)
        .file(format!("{OLD}/repo/empty"), "")
        .file(format!("{OLD}/repo/same.md"), "same")
        .file(format!("{NEW}/repo/same.md"), "same")
        .file(format!("{OLD}/repo/other.md"), "old")
        .file(format!("{NEW}/repo/other.md"), "new")
        .file(format!("{OLD}/repo/longer.md"), "older")
        .file(format!("{NEW}/repo/longer.md"), "new")
        .dir(&format!("{OLD}/repo/nothing"))
        .file(format!("{OLD}/repo/\u{e9}\u{4e2d}.md"), "wide")
        .link(&format!("{OLD}/repo/link"), "a.md")
        .link(&format!("{OLD}/repo/gone"), "nosuch")
        .link(&format!("{OLD}/repo/folder"), "@D")
        .fifo(&format!("{OLD}/repo/pipe"))
        .file(format!("{OLD}/.watch/x.jsonl"), "{}")
        .file(format!("{OLD}/repo/.watch/kept"), "{}")
        .file(format!("{OLD}/.staging/s/draft"), "d")
        .file(format!("{OLD}/repo/.staging/s/draft"), "d")
        .file(format!("{OLD}/.sessions/by-pid/1-2.live-abc.json"), "{}")
        .file(format!("{OLD}/.sessions/x.lock"), "")
        .file(format!("{OLD}/.sessions/.lock"), "")
        .file(format!("{OLD}/.sessions/sub/x.lock"), "")
        .file(format!("{OLD}/repo/x.lock"), "")
        .file(format!("{OLD_D}/.staging/kept"), "k")
        .file(format!("{OLD_D}/MANIFEST.tsv"), "a\tb\n")
        .file(format!("{NEW_D}/MANIFEST.tsv"), "a\n")
        .file(format!("{OLD_D}/.sessions/x.lock"), "")
}

#[test]
fn both_old_folders_are_copied_as_perl_copies_them() {
    let stage = Stage::new("migrate");
    let mut all = Vec::new();
    both(&mut all, |c| c);
    both(&mut all, full);
    both(&mut all, |c| c.dir(OLD));
    both(&mut all, |c| c.dir(OLD).dir(OLD_D));
    both(&mut all, |c| c.file(format!("{OLD_D}/only"), "x"));
    // the state folder elsewhere, and in the old folder
    both(&mut all, |c| full(c).env("XDG_STATE_HOME", "@D/state"));
    both(&mut all, |c| {
        full(c)
            .env("XDG_STATE_HOME", format!("@D/{OLD}/state"))
            .file(format!("{OLD}/state/z"), "z")
    });
    // a setting of one's own, the old default included
    let set = |c: Case, v: &str| full(c).option("handoff_root", v);
    both(&mut all, |c| set(c, "\"@D/own\""));
    both(&mut all, |c| set(c, "\"~/.claude/handoffs\""));
    both(&mut all, |c| {
        full(c).option("disposable_root", "\"~/d \u{e9}\"")
    });
    both(&mut all, |c| full(c).args(&["--root", "@D/r"]));
    both(&mut all, |c| {
        full(c).args(&["--disposable-root", "~/x", "--log-dir", "@D/l"])
    });
    both(&mut all, |c| {
        full(c).args(&["--root", "~/.local/state/afk-compact/handoffs"])
    });
    // the old folder is a link, to a folder elsewhere and to the new one
    both(&mut all, |c| c.link(OLD, "@D/kept").file("kept/a", "a"));
    both(&mut all, |c| {
        c.link(OLD, &format!("@D/{NEW}"))
            .file(format!("{NEW}/a"), "a")
    });
    both(&mut all, |c| c.link(OLD, "@D/nosuch"));
    // more names than a list shows
    both(&mut all, |c| {
        (0..12).fold(c, |c, n| {
            let c = c.file(format!("{OLD}/f{n}"), "old");
            c.file(format!("{NEW}/f{n}"), "new")
                .file(format!("{OLD}/g{n}"), "g")
        })
    });
    all.push(
        full(apply())
            .args(&["--apply=0"])
            .wants("0 migrate: dry run"),
    );
    same_but(&stage, &all, mask);
}

#[test]
fn what_cannot_be_copied_is_listed_as_perl_lists_it() {
    let stage = Stage::new("migrate-bad");
    let old = |name: &str| format!("{OLD}/{name}");
    let new = |name: &str| format!("{NEW}/{name}");
    let three = |c: Case| c.wants("3 migrate: ");
    let mut all = Vec::new();
    both(&mut all, |c| {
        three(
            c.file(old("d/x"), "x")
                .file(old("e"), "e")
                .mode(&old("d"), 0),
        )
    });
    both(&mut all, |c| three(c.file(old("x"), "x").mode(OLD, 0)));
    all.push(dry().file(old("shut"), "x").mode(&old("shut"), 0));
    all.push(
        three(apply())
            .file(old("shut"), "x")
            .file(old("z"), "z")
            .mode(&old("shut"), 0),
    );
    // the new folder takes no file, or has a file, a link or a folder where one must go
    let ro = |c: Case| {
        c.file(old("d/x"), "x")
            .dir(&new("d"))
            .mode(&new("d"), 0o500)
    };
    all.push(ro(dry()));
    all.push(three(ro(apply())));
    all.push(
        three(apply())
            .file(old("d/x"), "x")
            .file(new("d"), "no folder"),
    );
    both(&mut all, |c| c.file(old("x"), "x").dir(&new("x")));
    both(&mut all, |c| {
        c.file(old("x"), "x").link(&new("x"), "nosuch")
    });
    both(&mut all, |c| {
        c.file(old("x"), "x")
            .file("same", "x")
            .link(&new("x"), "@D/same")
    });
    both(&mut all, |c| {
        c.file(old("d/x"), "x").link(&new("d"), "@D/cwd")
    });
    both(&mut all, |c| {
        let shut = c.file(old("x"), "x").file(new("x"), "x").mode(&old("x"), 0);
        shut.mode(&new("x"), 0)
    });
    // the state folder cannot be made
    all.push(
        apply()
            .file(old("x"), "x")
            .file("acct/.local", "f")
            .wants("70 error: mkdir "),
    );
    all.push(dry().file(old("x"), "x").file("acct/.local", "f"));
    // the disk is full after so many blocks; a writer is still at the file
    let blocks = |n: usize| "b".repeat(n * 65_536 + 1);
    for (seam, n) in [
        ("STORE_TEST_COPY_FAIL_AFTER", 3),
        ("STORE_TEST_COPY_GROW_AFTER", 3),
    ] {
        for after in ["0", "2", "9", "x"] {
            let c = apply().file(old("big"), blocks(n)).file(old("empty"), "");
            all.push(c.env(seam, after).wants(""));
        }
    }
    // a root that the checks refuse: in a work tree
    let repo = |c: Case, at: &str| {
        c.file(format!("{at}/.git/HEAD"), "ref: refs/heads/main\n")
            .dir(&format!("{at}/.git/objects"))
            .dir(&format!("{at}/.git/refs"))
    };
    both(&mut all, |c| {
        repo(full(c), "acct/.claude").holds("trash-staging skipped (root-in-git)")
    });
    both(&mut all, |c| {
        repo(full(c), "acct/.local")
            .wants("3 migrate: ")
            .holds("  new folder refused (root-in-git); nothing copied\ndisposable_root: ")
    });
    both(&mut all, |c| repo(full(c), "acct").wants(""));
    let git = "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin";
    let all: Vec<Case> = all.into_iter().map(|c| c.env("PATH", git)).collect();
    same_but(&stage, &all, mask);
}

#[test]
fn a_running_sessions_files_are_left_out() {
    let stage = Stage::new("migrate-live");
    const TWO: &str = "5e55a002-0c0f-4f1e-9a00-00000000a002";
    let rec = |sid: &str, pid: &str, start: &str| {
        format!("{{\"session_id\":{sid},\"pid\":{pid},\"pid_lstart\":{start}}}")
    };
    let own = format!("{SID:?}");
    let with = |name: &'static str, r: String| {
        move |c: Case| {
            let s = format!("{OLD}/.sessions");
            c.file(format!("{s}/by-pid/{name}"), &r)
                .file(format!("{s}/{SID}.json"), "pin")
                .file(format!("{s}/{SID}.lineage.json"), "lineage")
                .file(format!("{s}/{SID}.lock"), "")
                .file(format!("{s}/{SID}.other"), "o")
                .file(format!("{s}/{TWO}.json"), "pin")
                .file(format!("{s}/.lineage.json"), "x")
                .file(format!("{s}/sub/{SID}.json"), "x")
                .file(format!("{OLD}/{SID}.json"), "x")
        }
    };
    let live = "7-8.live-5e55a001.json";
    let mut all = Vec::new();
    // its start time is not known: it may run
    both(&mut all, with(live, rec(&own, "@PID", "null")));
    both(&mut all, with(live, rec(&own, "\"@PID\"", "\"\"")));
    let two = with(
        "7-8.live-5e55a002.json",
        rec(&format!("{TWO:?}"), "@PID", "null"),
    );
    both(&mut all, |c| two(with(live, rec(&own, "@PID", "null"))(c)));
    for (name, r) in [
        (live, rec(&own, "@PID", &format!("{WRONG:?}"))),
        (live, rec(&own, "99999998", "null")),
        (live, rec(&own, "0", "null")),
        (live, rec(&own, "null", "null")),
        (live, rec(&own, "-1", "null")),
        (live, rec(&own, "[]", "null")),
        (live, rec("null", "@PID", "null")),
        (live, rec("[1]", "@PID", "null")),
        (live, rec("5", "@PID", "null")),
        (live, "[]".into()),
        (live, "x".into()),
        ("7-8.live-.json", rec(&own, "@PID", "null")),
        ("7-8.live-a.b.json", rec(&own, "@PID", "null")),
        ("7.live-x.json", rec(&own, "@PID", "null")),
        ("-7-8.live-x.json", rec(&own, "@PID", "null")),
        ("7-8.live-x.json.tmp", rec(&own, "@PID", "null")),
        ("any-name", rec(&own, "@PID", "null")),
        ("7-8.live-other.json", rec(&own, "@PID", "null")),
        ("7-8.live-l.json", rec("\".lineage\"", "@PID", "null")),
        (
            "7-8.live-l.json",
            rec(
                "\"5e55a001-0c0f-4f1e-9a00-00000000a001.lineage\"",
                "@PID",
                "null",
            ),
        ),
    ] {
        all.push(with(name, r)(apply()));
    }
    // no `ps` says when it started: it may run, whatever the record says
    let now = |zone: &str| {
        let o = std::process::Command::new("/bin/ps")
            .args(["-o", "lstart=", "-p", &std::process::id().to_string()])
            .env("LC_ALL", "C")
            .env("TZ", zone)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    };
    if cfg!(target_os = "macos") {
        for zone in ["Asia/Kolkata", "America/Los_Angeles"] {
            let r = rec(&own, "@PID", &format!("{:?}", now(zone)));
            let c = with(live, r)(apply()).file("bin/ps", "#!/bin/sh\nexit 1\n");
            let c = c.mode("bin/ps", 0o755).env("PATH", "@D/bin:/usr/bin:/bin");
            all.push(c.holds("left out: live session 5e55a001"));
        }
    }
    // it has ended
    let ended = |name: &'static str| {
        let c = with(live, rec(&own, "@PID", "null"))(apply());
        c.file(format!("{OLD}/.sessions/by-pid/{name}"), "{}")
    };
    all.push(ended("7-8.ended-5e55a001.json"));
    all.push(ended("7-9.ended-5e55a001.json"));
    all.push(ended("7-8.ended-5e55a002.json"));
    same_but(&stage, &all, mask);
}

#[test]
fn usage_errors_are_perls() {
    let stage = Stage::new("migrate-usage");
    let usage = "64 usage: migrate [--apply]\n";
    let of = |want: &str, args: &[&str]| case(want, &["migrate"]).args(args);
    let all = vec![
        of(usage, &["now"]),
        of(usage, &["--", "--apply"]),
        of("64 usage: unknown flag --sid\n", &["--sid", SID]),
        of("64 usage: --root needs a value\n", &["--root"]),
        of("0 migrate: dry run", &["--log-dir", "relative"]),
    ];
    same_but(&stage, &all, mask);
}
