//! `prune` against its Perl twin: the same store through each helper's main, a dry run and the apply of its
//! plan; the answers and every file left must be the same. What must never be deleted is asserted by name
//! too, whatever Perl does.
#![cfg(unix)]

mod common;

use common::stage::{Answer, Left, Who, World, differs};

type Tree<'a> = &'a dyn Fn(&World);

fn words(l: &[&str]) -> Vec<String> {
    l.iter().map(|x| x.to_string()).collect()
}

/// `prune` with these words, where `ROOT/` stands for the world's folder.
fn args(w: &World, more: &[&str]) -> Vec<String> {
    let root = format!("{}/", w.dir.display());
    let mut a = vec!["prune".to_string()];
    a.extend(more.iter().map(|x| x.replace("ROOT/", &root)));
    a
}

fn plan(out: &str) -> Option<String> {
    let l = out.lines().find_map(|l| l.strip_prefix("plan: "))?;
    Some(l.split(' ').next()?.to_string())
}

/// A dry run, then with `apply` the plan it printed; the answers and the files after each.
fn run(w: &World, who: Who, tree: Tree, more: &[&str], apply: bool) -> Vec<(Answer, Left)> {
    w.fresh(tree);
    let a = args(w, more);
    let dry = (w.call(who, ".", &a), w.files());
    let mut out = vec![dry];
    if let Some(h) = plan(&out[0].0.1).filter(|_| apply) {
        let mut a = a;
        a.extend(words(&["--apply", "--plan", &h]));
        out.push((w.call(who, ".", &a), w.files()));
    }
    out
}

/// Both sides the same; the native answers.
fn same(w: &World, tree: Tree, more: &[&str], apply: bool) -> Vec<(Answer, Left)> {
    same_but(w, tree, more, apply, None)
}

/// The same, where Perl warns on stderr with a line that begins so, which this helper does not
/// (native/README.md).
fn same_but(
    w: &World,
    tree: Tree,
    more: &[&str],
    apply: bool,
    warns: Option<&str>,
) -> Vec<(Answer, Left)> {
    let mut p = run(w, Who::Perl, tree, more, apply);
    if let Some(warns) = warns {
        for (a, _) in &mut p {
            let all = a.2.clone();
            let kept = all.split_inclusive('\n').filter(|l| !l.starts_with(warns));
            a.2 = kept.collect();
            assert_ne!(a.2, all, "Perl gives no such warning");
        }
    }
    let n = run(w, Who::Native, tree, more, apply);
    assert_eq!(n.len(), p.len(), "{more:?}: {:?}\n{:?}", n[0].0, p[0].0);
    for (i, (n, p)) in n.iter().zip(&p).enumerate() {
        assert_eq!(n.0, p.0, "{more:?}, call {i}");
        if let Some(d) = differs(&n.1, &p.1) {
            panic!("{more:?}, call {i}: {d}");
        }
    }
    n
}

fn has(l: &Left, end: &str) -> bool {
    l.iter()
        .any(|(p, _, _)| p.to_str().is_some_and(|p| p.ends_with(end)))
}

const HEAD: &str =
    "copy_path\torigin\tbytes\tsha256\tmtime\tcopied_at\tmode\tscan\tregen_cmd\tmeaning\n";
const STATE: &str = "home/.local/state/afk-compact";

fn doc(kind: &str, date: &str, body: &str) -> String {
    format!("---\nkind: {kind}\ndate: {date}\n---\n{body}\n")
}

/// A store with old and young handoffs, copies, sweeps, drafts, links and cache state.
fn store(w: &World) {
    let s = format!("home/.local/state/{}", w.brand());
    let h = format!("{s}/handoffs/repo/topic");
    let d = format!("{s}/disposable");
    let abs = |p: &str| w.at(p);
    let old = "2026-08-01T10:00:00+03:00";
    let young = "2026-10-20T10:00:00+03:00";
    // an old handoff with evidence
    w.put_old(
        &format!("{h}/2026-08-01_old.md"),
        doc("handoff", old, "x"),
        80,
    );
    let e = format!("{h}/evidence/2026-08-01_old");
    w.put_old(&format!("{e}/log.txt"), vec![b'a'; 3000], 80);
    w.put_old(&format!("{e}/sub/deep/big.bin"), vec![0u8; 1_500_000], 80);
    w.put_old(&format!("{e}/sub/kept.log"), "cited by a young one", 80);
    w.put_old(&format!("{e}/ledger.md"), "own text", 80);
    w.put_old(&format!("{e}/inflight.md"), "own text", 80);
    w.put_old(
        &format!("{e}/copy.md"),
        doc("compact-summary", old, "s"),
        80,
    );
    w.put_old(&format!("{e}/note.md"), "no kind", 80);
    let row = |p: &str, scan: &str| format!("{}\t/o\t1\tsha\t1\t2\tcopy\t{scan}\t-\t-\n", abs(p));
    let rows = [
        HEAD.to_string(),
        row(&format!("{e}/log.txt"), "clean"),
        row(&format!("{e}/sub/kept.log"), "clean"),
        "-\t/ref\t1\tsha\t1\t2\tref-only\t-\t-\t-\n\nshort\trow\n".into(),
        row(
            &format!("{d}/2026-08-01/2026-08-01_old/out.txt"),
            "redacted",
        ),
    ];
    w.put_old(&format!("{e}/MANIFEST.tsv"), rows.concat(), 80);
    w.link(&format!("{e}/link"), "log.txt");
    w.link(&format!("{e}/dirlink"), "sub");
    // a unit with no handoff, one below a linked folder
    w.put_old(&format!("{h}/evidence/orphan/f"), "x", 50);
    w.put_old("x/outside/evidence/s/f", "never", 90);
    w.link(&format!("{s}/handoffs/repo/linked"), &abs("x/outside"));
    // a young handoff: its own evidence, and what it cites
    let text = format!(
        "log `{0}/sub/kept.log:12-14` and \"evidence/2026-08-01_spaced/a b.txt\", ./evidence/2026-08-01_dir. \
         ~/cited/x.log:3!",
        abs(&e)
    );
    w.put(
        &format!("{h}/2026-10-20_young.md"),
        doc("handoff", young, &text),
    );
    w.put_old(&format!("{h}/evidence/2026-10-20_young/f"), "x", 80);
    let m = [
        HEAD.to_string(),
        row(&format!("{h}/evidence/2026-08-01_row/r.txt"), "clean"),
    ];
    w.put(
        &format!("{h}/evidence/2026-10-20_young/MANIFEST.tsv"),
        m.concat(),
    );
    for (stem, f) in [
        ("spaced", "a b.txt"),
        ("spaced", "other"),
        ("dir", "in/x"),
        ("row", "r.txt"),
        ("row", "free"),
    ] {
        w.put_old(&format!("{h}/evidence/2026-08-01_{stem}/{f}"), "yy", 70);
    }
    // summary copies and their sweeps
    let copy = "2026-08-02_10-00-00_0b5e7a10_c3-ab12cd";
    w.put_old(
        &format!("{h}/compact/{copy}.md"),
        doc("compact-summary", old, "s"),
        79,
    );
    let un = "2026-08-02_10-00-00_0b5e7a10_zz12cd-2";
    w.put_old(
        &format!("{h}/compact/unattributed/{un}.md"),
        doc("compact-summary", old, "s"),
        79,
    );
    for name in [
        "2026-08-01_old",
        "2026-08-02_09-59-00_0b5e7a10-ab12cd-evidence",
        "2026-08-02_09-59-00_0b5e7a10-zz12cd-evidence",
        "2026-08-02_09-59-00_0b5e7a10-none00-evidence",
        "stash",
        "2026-08-02_10-00-00_0b5e7a10_c3-ab12cd-evidence",
    ] {
        w.put_old(&format!("{d}/2026-08-01/{name}/out.txt"), "sweep", 78);
    }
    w.put_old(&format!("{d}/2026-08-03/alone/f"), "x", 78);
    w.put_old(&format!("{d}/2026-10-20/new/f"), "x", 1);
    w.put_old(&format!("{d}/not-a-day/x/f"), "x", 99);
    // drafts: a young one names a file, an old one names another, a published one a third
    let named = |f: &str| {
        format!(
            "{{\"copy\":\"{}\",\"note\":\"a raw\ttab\"}}\n[1]\nno json\n",
            abs(&format!("{h}/evidence/2026-08-01_draft/{f}"))
        )
    };
    for (st, date, f) in [
        ("a", young, "young"),
        ("b", old, "old"),
        ("c", young, "published"),
    ] {
        let st = format!("{h}/.staging/{st}");
        w.put_old(&format!("{st}/evidence.jsonl"), named(f), 60);
        w.put_old(
            &format!("{st}/settings.json"),
            format!("{{\"date\":\"{date}\"}}"),
            60,
        );
        w.put_old(&format!("{h}/evidence/2026-08-01_draft/{f}"), "zzz", 60);
    }
    w.put_old(&format!("{h}/.staging/c/published"), "", 60);
    for st in ["a", "b", "c"] {
        w.age(&format!("{h}/.staging/{st}"), 60);
    }
    // cache state
    let state = |sid: &str, end: &str| {
        format!(
            "{{\"schema\":\"{}-cache-state/v1\",\"sid\":\"{sid}\"{end}}}",
            w.brand()
        )
    };
    let (a, b, c) = ("0b5e7a10-1111", "1c5e7a10-1111", "2d5e7a10-1111");
    w.put_old(
        &format!("{s}/cache/{a}.v1.json"),
        state(a, ",\"ended_at\":1790000000"),
        1,
    );
    w.put_old(
        &format!("{s}/cache/{b}.v1.json"),
        state(b, ",\"ended_at\":1792580000"),
        30,
    );
    w.put_old(&format!("{s}/cache/{c}.v1.json"), "torn", 8);
    w.put_old(&format!("{s}/cache/.{c}.v1.json.77.0a1b"), "", 8);
    w.put_old(&format!("{s}/cache/other.txt"), "", 99);
}

/// The files that no prune of [`store`] may take.
fn nothing_kept_is_gone(l: &Left) {
    for f in [
        "2026-08-01_old.md",
        "2026-10-20_young.md",
        "2026-08-01_old/MANIFEST.tsv",
        "2026-08-01_old/ledger.md",
        "2026-08-01_old/inflight.md",
        "2026-08-01_old/copy.md",
        "2026-08-01_old/link",
        "2026-08-01_old/dirlink",
        "sub/kept.log",
        "2026-08-01_spaced/a b.txt",
        "2026-08-01_dir/in/x",
        "2026-08-01_row/r.txt",
        "2026-08-01_draft/young",
        "2026-10-20_young/f",
        "x/outside/evidence/s/f",
        "2026-10-20/new/f",
        "not-a-day/x/f",
        "cache/1c5e7a10-1111.v1.json",
        "cache/other.txt",
        "compact/2026-08-02_10-00-00_0b5e7a10_c3-ab12cd.md",
    ] {
        assert!(has(l, f), "{f} is gone");
    }
}

#[test]
fn a_store_is_listed_and_pruned() {
    let w = World::new("prune-list");
    assert!(STATE.ends_with(&w.brand()));
    let n = same(&w, &store, &[], true);
    let (out, left) = (&n[1].0, &n[1].1);
    assert_eq!(out.0, 0, "{out:?}");
    nothing_kept_is_gone(left);
    for f in [
        "2026-08-01_old/log.txt",
        "deep/big.bin",
        "/sub/deep",
        "orphan/f",
        "2026-08-01/stash",
        "2026-08-01_draft/old",
        "cache/0b5e7a10-1111.v1.json",
        "/disposable/2026-08-01",
    ] {
        assert!(!has(left, f), "{f} is still there");
    }
    let marked = |l: &Left| {
        l.iter()
            .any(|(_, _, d)| String::from_utf8_lossy(d).contains("\tpruned\t"))
    };
    assert!(marked(left) && !marked(&n[0].1));
    for more in [
        &["--days", "1"][..],
        &["--days", "75"],
        &["--days", "99999"],
        &["--min-mb", "1"],
        &["--min-mb", "0.0001"],
        &["--all"],
    ] {
        nothing_kept_is_gone_unless_young(&same(&w, &store, more, true), more);
    }
}

/// With --days 1 the handoff of the day before is no longer young.
fn nothing_kept_is_gone_unless_young(n: &[(Answer, Left)], more: &[&str]) {
    if more[1..].first() != Some(&"1") || more[0] != "--days" {
        nothing_kept_is_gone(&n.last().unwrap().1);
    }
}

#[test]
fn usage_and_refusals() {
    let w = World::new("prune-usage");
    let none = |_: &World| {};
    for more in [
        &["x"][..],
        &["--days", "0"],
        &["--days", "01"],
        &["--days", "100000"],
        &["--days", "-1"],
        &["--days"],
        &["--days", ""],
        &["--days", "7\u{e9}"],
        &["--min-mb", "x"],
        &["--min-mb", "1."],
        &["--min-mb", "1234567"],
        &["--min-mb", "-1"],
        &["--plan", "abc"],
        &["--apply"],
        &["--apply", "--plan", "abc"],
        &["--no-such"],
        &["--root"],
        &["--days", "0", "--plan", "x"],
        &["--days", "3", "--min-mb", "0.0"],
        &["--root", ""],
        &["--root", "nowhere"],
        &["--protect", "rel/x"],
        &["--protect", ""],
        &["--protect", "~"],
        &["--protect", "/"],
    ] {
        same(&w, &none, more, false);
        same(&w, &store, more, false);
    }
    // a plan that is no longer true deletes nothing
    let n = same(&w, &store, &["--apply", "--plan", "000000000000"], false);
    assert!(
        n[0].0.0 == 3 && n[0].0.1.contains("REFUSED: plan-changed"),
        "{:?}",
        n[0].0
    );
    nothing_kept_is_gone(&n[0].1);
    assert!(has(&n[0].1, "2026-08-01_old/log.txt"));
}

/// Just under a whole number of days: in a text the number itself counts, not its 15 digits. A JSON number
/// comes from settings.pm `_decimal` with 15 digits, so there both helpers take the whole one.
#[test]
fn days_just_under_a_whole_number() {
    let w = World::new("prune-under");
    let old = format!("home/.local/state/{}/handoffs/r/b/evidence", w.brand());
    let tree = |v: &'static str| {
        let old = old.clone();
        move |w: &World| {
            w.options(&[("disposable_keep_days", v)]);
            for days in [5, 20, 30] {
                w.put_old(&format!("{old}/s{days}/f"), "x", days);
            }
        }
    };
    const UNDER: &str = "14 days (the default; disposable_keep_days is under 1 day)";
    for (v, says, five) in [
        ("0.9999999999999999", "1 days (disposable_keep_days)", false),
        ("\"0.9999999999999999\"", UNDER, true),
        ("20.999999999999997", "21 days (disposable_keep_days)", true),
        (
            "\"20.999999999999997\"",
            "20 days (disposable_keep_days)",
            true,
        ),
    ] {
        let n = same(&w, &tree(v), &[], true);
        let left = &n.last().unwrap().1;
        let out = &n[0].0.1;
        assert!(out.contains(&format!("older than {says}")), "{v}: {out}");
        assert!(has(left, "s5/f") == five && !has(left, "s30/f"), "{v}");
    }
}

/// A young draft's row, or its settings, nested deeper than jsonc reads: the copy it names stays.
#[test]
fn a_draft_nested_deep_keeps_its_copies() {
    let w = World::new("prune-deep");
    let h = format!("home/.local/state/{}/handoffs/repo/topic", w.brand());
    let deep = format!("{}{}", "[".repeat(600), "]".repeat(600));
    let (row, plain) = (format!(",\"x\":{deep}"), String::new());
    for (in_row, in_set) in [(&row, &plain), (&plain, &row)] {
        let tree = |w: &World| {
            let e = format!("{h}/evidence/2026-08-01_draft");
            for f in ["named x", "free"] {
                w.put_old(&format!("{e}/{f}"), "zzz", 60);
            }
            let st = format!("{h}/.staging/a");
            let copy = w.at(&format!("{e}/named\\u0020x"));
            w.put_old(
                &format!("{st}/evidence.jsonl"),
                format!("{{\"copy\":\"{copy}\"{in_row}}}\n"),
                60,
            );
            w.put_old(
                &format!("{st}/settings.json"),
                format!("{{\"date\":\"2026-10-20T10:00:00+03:00\"{in_set}}}"),
                60,
            );
            w.age(&st, 60);
        };
        let deep = "Deep recursion on subroutine \"skills::util::_jval\" at ";
        let n = same_but(&w, &tree, &[], true, Some(deep));
        let left = &n.last().unwrap().1;
        assert!(has(left, "named x"), "{:?}", n[0].0);
    }
}

#[test]
fn the_settings_and_the_roots() {
    let w = World::new("prune-roots");
    let days = |v: &'static str| {
        move |w: &World| {
            store(w);
            w.options(&[("disposable_keep_days", v)]);
        }
    };
    for v in ["0", "30", "60.5", "0.5", "\"45\"", "\"x\"", "-3", "null"] {
        same(&w, &days(v), &[], true);
    }
    // a number that Perl writes with an exponent is no number to its check
    same(&w, &days("100000000000000000000000"), &[], true);
    // so many days that their seconds are no integer: everything is young
    for v in [
        "106751991167301",
        "9007199254740993",
        "9223372036854775807",
        "18446744073709551615",
        "9007199254740993.5",
        "9223372036854775806.5",
    ] {
        let n = same(&w, &days(v), &[], true);
        assert!(has(&n[1].1, "2026-08-01_old/log.txt"), "{v}: {:?}", n[1].0);
    }
    // the old default folders and --root folders are listed, never written
    let more = |w: &World| {
        store(w);
        w.put_old("home/.claude/handoffs/r/b/evidence/s/f", "x", 60);
        w.put_old("home/.claude/trash-staging/2026-08-01/s/f", "x", 60);
        w.put_old("x/other/r/b/evidence/s/f", "x", 60);
        w.put_old("x/days/2026-08-01/s/f", "x", 60);
        for i in 0..45 {
            w.put_old(
                &format!("x/many/r/b/evidence/s{i}/f"),
                vec![b'x'; 1 + i % 7 * 1024],
                60,
            );
        }
        w.link("x/again", "other");
    };
    let roots = [
        "--root",
        "ROOT/x/other",
        "--root",
        "ROOT/x/days",
        "--root",
        "ROOT/x/again",
        "--root",
        "ROOT/x/many",
        "--root",
        "ROOT/w",
    ];
    let n = same(&w, &more, &roots, true);
    for f in [
        "handoffs/r/b/evidence/s/f",
        "trash-staging/2026-08-01/s/f",
        "other/r/b/evidence/s/f",
        "days/2026-08-01/s/f",
    ] {
        assert!(has(&n[1].1, f), "{f} is gone");
    }
    // a root in a git work tree: a dry run lists, an apply is refused
    let git = |w: &World| {
        w.put_old("w/repo/h/r/b/evidence/s/f", "x", 60);
        let git = std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(w.at("w/repo"))
            .env("HOME", w.at("home"))
            .status();
        assert!(git.unwrap().success());
        w.options(&[("handoff_root", &format!("\"{}\"", w.at("w/repo/h")))]);
    };
    let n = same(&w, &git, &[], true);
    assert!(
        n[1].0.1.starts_with("REFUSED: ") && has(&n[1].1, "b/evidence/s/f"),
        "{:?}",
        n[1].0
    );
}

/// Every way to name a protected folder refuses, and deletes nothing.
#[test]
fn protected_folders() {
    let w = World::new("prune-keep");
    let state = format!("home/.local/state/{}", w.brand());
    let tree = |w: &World| {
        store(w);
        w.link("x/alias", &w.at(&state));
        w.put("x/keep/f", "x");
    };
    let up = format!("{}/x/alias/../", w.dir.display());
    let refused = [
        format!("ROOT/{state}"),
        format!("ROOT/{state}/handoffs"),
        format!("ROOT/{state}/handoffs/repo/topic/evidence"),
        format!("ROOT/{state}/disposable/2026-08-01"),
        format!("ROOT/{state}/cache"),
        format!("ROOT/{state}/handoffs/none/yet"),
        format!("ROOT/{state}/x/../handoffs"),
        "ROOT/x/alias".into(),
        "ROOT/x/alias/handoffs".into(),
        "ROOT/home".into(),
        "~".into(),
        "/".into(),
        "relative".into(),
        up,
    ];
    let before = |n: &(Answer, Left)| {
        w.fresh(&tree);
        n.1 == w.files()
    };
    for p in &refused {
        for more in [
            &["--protect", p][..],
            &["--protect", p, "--apply", "--plan", "x"],
        ] {
            let n = same(&w, &tree, more, false);
            assert!(
                n[0].0.0 == 3 && n[0].0.1.starts_with("REFUSED: protected-root\n"),
                "{more:?} {:?}",
                n[0].0
            );
            assert!(before(&n[0]), "{more:?} changed something");
        }
    }
    if cfg!(target_os = "macos") {
        let p = format!("ROOT/{state}/HANDOFFS");
        let n = same(&w, &tree, &["--protect", &p], false);
        assert_eq!(n[0].0.0, 3);
        let n = same(
            &w,
            &tree,
            &[
                "--protect",
                &format!("/System/Volumes/Data{}", w.at(&state)),
            ],
            false,
        );
        assert_eq!(n[0].0.0, 3);
    }
    for p in ["ROOT/x/keep", "ROOT/x/none", "ROOT/home2"] {
        let n = same(&w, &tree, &["--protect", p], true);
        assert_eq!((n.len(), n[1].0.0), (2, 0), "{:?}", n[0].0);
    }
    // the setting
    let set = |w: &World| {
        tree(w);
        w.options(&[(
            "prune_protected_roots",
            &format!("\" ;{};~/x\"", w.at(&state)),
        )]);
    };
    assert_eq!(same(&w, &set, &[], false)[0].0.0, 3);
}

/// A name that is not ASCII: the native helper hands the call to Perl before anything is deleted, and refuses
/// it when there is none.
#[test]
fn names_beyond_ascii_are_perls() {
    let w = World::new("prune-names");
    let state = format!("home/.local/state/{}", w.brand());
    let odd_root = |w: &World| {
        store(w);
        w.put_old("w/h\u{f6}m/r/b/evidence/s/f", "x", 60);
        w.link("x/plain", &w.at("w/h\u{f6}m"));
    };
    let odd_file = |w: &World| {
        store(w);
        w.put_old(
            &format!("{state}/handoffs/repo/topic/evidence/orphan/caf\u{e9}"),
            "x",
            60,
        );
    };
    let refused = (3, "REFUSED: helper-runtime\n".to_string(), String::new());
    for more in [
        &["--root", "ROOT/w/h\u{f6}m"][..],
        &["--root", "ROOT/x/plain"],
        &["--protect", "ROOT/w/h\u{f6}m"],
        &["--protect", "ROOT/x/plain/none"],
        &["--protect", "ROOT/none/\u{f6}"],
    ] {
        for more in [more.to_vec(), [more, &["--apply", "--plan", "x"]].concat()] {
            let n = run(&w, Who::Native, &odd_root, &more, false);
            w.fresh(&odd_root);
            assert_eq!(n[0], (refused.clone(), w.files()), "{more:?}");
        }
        let p = run(&w, Who::Perl, &odd_root, more, true);
        assert_eq!(run(&w, Who::Routed, &odd_root, more, true), p, "{more:?}");
    }
    // a file to delete: listed natively, deleted by Perl
    same(&w, &odd_file, &[], false);
    let n = run(&w, Who::Native, &odd_file, &[], true);
    w.fresh(&odd_file);
    assert_eq!(n[1], (refused, w.files()));
    let p = run(&w, Who::Perl, &odd_file, &[], true);
    assert_eq!(run(&w, Who::Routed, &odd_file, &[], true), p);
    assert!(!has(&p[1].1, "caf\u{e9}"));
}

/// What cannot be deleted is told, and its row is not marked.
#[test]
fn a_file_that_stays() {
    use std::os::unix::fs::PermissionsExt;
    let w = World::new("prune-stays");
    let e = format!("home/.local/state/{}/handoffs/r/b/evidence", w.brand());
    let mode = |w: &World, m: u32| {
        let p = w.dir.join(&e).join("s");
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
    };
    let tree = |w: &World| {
        let rows = ["s/f", "t/f"].map(|f| {
            format!(
                "{}\t/o\t1\ts\t1\t2\tcopy\tclean\t-\t-",
                w.at(&format!("{e}/{f}"))
            )
        });
        w.put_old(&format!("{e}/t/MANIFEST.tsv"), rows.join("\n"), 60);
        w.put_old(&format!("{e}/s/f"), "x", 60);
        w.put_old(&format!("{e}/t/f"), "x", 60);
        mode(w, 0o500);
    };
    // the folder must be open again before it is made anew
    let open = |who| {
        let r = run(&w, who, &tree, &[], true);
        mode(&w, 0o700);
        r
    };
    let (p, n) = (open(Who::Perl), open(Who::Native));
    assert_eq!(n, p);
    // (root may delete it all the same)
    if n[1].0.0 == 3 {
        assert!(n[1].0.1.contains("failed: ") && has(&n[1].1, "s/f") && !has(&n[1].1, "t/f"));
    }
}
