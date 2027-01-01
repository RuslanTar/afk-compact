//! measure_handoff: `measure <handoff>` (plugin/helper/lib/skills/measure_handoff.pm): what a handoff says
//! against what is there now. It only reads, and runs no command taken from the handoff.
//!
//! [`command`] is the call, [`facts`] the lines, what the approvals' readers say among them;
//! `__test handoff_facts` compares the second with Perl alone.

use super::approvals::carry::own_relation;
use super::approvals::handoff::handoff_lines;
use super::approvals::summary::protected_line;
use super::cli::End;
use super::perl::{self, S};
use super::sctx::{self, Sctx};
use super::store::{self, Doc};
use super::sutil::{self, abs_or, abs_path, glue, join};
use super::workfacts::{self, Where, Work};
use super::{core, core_calls, gitfacts, live, spec, stamps, store_lists};
use crate::args::{self, Parsed, Stop};
use crate::corelib::{gsd, measure, util};
use crate::jsonc::PStr;
use crate::testkit::{Builtin, Ctx, Tv};
use std::collections::BTreeSet;

/// `measure` without --compact, its options read.
pub fn command(opt: &Parsed) -> Result<i32, Stop> {
    let alone = ["copy", "brief", "facts", "all"];
    if alone
        .iter()
        .any(|k| opt.value(k).is_some() || opt.truthy(k))
    {
        let why = "usage: --copy, --brief, --facts and --all need --compact";
        return Err(Stop::die(why));
    }
    let [handoff] = &opt.rest[..] else {
        let why = "usage: measure --sid S --compact | measure <handoff>";
        return Err(Stop::die(why));
    };
    let handoff = PStr::bytes(handoff);
    let path = abs_path(&handoff).filter(sutil::is_file);
    let Some(d) = path.and_then(|p| store::read_doc(&p)) else {
        util::trace("measure");
        let l = [head(), glue(&[&"handoff: not found ", &handoff])];
        args::out(&join("\n", &l));
        return Ok(0);
    };
    let stop = |e: End| match e {
        End::Perl => Stop::Perl,
        End::Die(p) | End::Usage(p) | End::Refused { why: p, .. } => Stop::Die(p),
    };
    let mut c = Sctx::new("measure", &[]).map_err(stop)?;
    util::trace("measure");
    let id = c.resolve_sid(opt.value("sid").map(PStr::bytes).as_ref());
    let sid = id.sid.clone();
    let cwd = abs_or(&sutil::cwd());
    let l = facts(&mut c, &d, &sid, &cwd, Approvals::Read).map_err(stop)?;
    let l = join("\n", &l);
    if id.source != "token" {
        measure::shown(&c.rc, &l);
    }
    args::out(&l);
    Ok(0)
}

fn head() -> PStr {
    let now = stamps::stamp(Some(sutil::now()));
    PStr::ascii(&format!("Measured facts ({now})"))
}

/// Where [`facts`] takes what the approvals' readers say of a handoff.
#[derive(Clone, Copy, Debug)]
pub enum Approvals {
    /// From them, each at its own place among the lines: git's measurements take time, and another session
    /// may claim the handoff's session meanwhile.
    Read,
    /// Not asked, for the tests: only whether the handoff is this session's own.
    Own(bool),
}

/// The lines about a handoff, the approvals' among them, for the session `sid` of the context.
pub fn facts(
    c: &mut Sctx,
    d: &Doc,
    sid: &PStr,
    cwd: &PStr,
    approvals: Approvals,
) -> Result<Vec<PStr>, End> {
    let mut out = vec![head(), glue(&[&"cwd: ", cwd])];
    let (w, work) = workfacts::facts(cwd);
    let commit = d.parsed.get("git_commit").filter(|c| on(c));
    match (&w.worktree, &work) {
        (Some(top), Some(work)) => {
            let rel = relation(top, work, commit);
            git_lines(&mut out, top, work, &rel);
            if let Some(gc) = commit
                && (rel.0.b.starts_with(b"ahead") || rel.0.b.starts_with(b"diverged"))
            {
                out.extend(commits(c, top, d, gc));
            }
        }
        _ => {
            let none = gitfacts::usable().is_none();
            let more = if none { " (git not available)" } else { "" };
            out.push(PStr::ascii(&format!("worktree: not a git work tree{more}")));
        }
    }
    let chain = chain_docs(c, d);
    if chain.len() > 1 {
        let one = |(d, foreign): &(Doc, bool)| {
            let stem = store::stem_of(&d.path);
            if *foreign {
                let s8 = sctx::sid8(&sid_of(d));
                glue(&[&stem, &format!(" (foreign {s8})")])
            } else {
                stem
            }
        };
        let l: Vec<PStr> = chain.iter().map(one).collect();
        out.push(glue(&[&"chain: ", &join(" <- ", &l)]));
    }
    if let Some(wt) = d.parsed.get("worktree").filter(|w| on(w)) {
        let there = if sutil::is_dir(wt) {
            " exists"
        } else {
            " missing"
        };
        out.push(glue(&[&"handoff worktree: ", wt, &there]));
    }
    out.extend(gsd_line(d, &w, || match approvals {
        Approvals::Read => own_relation(c, d, Some(sid)).is_ok(),
        Approvals::Own(own) => own,
    }));
    let driver =
        r"^[ \t]*(?:>[ \t]*)*(?:[-*+][ \t]+)?`?(?:Active driver|Paused driver|Was driving): ";
    if S(d.parsed.body.clone()).m(driver, "m") {
        out.push(driver_now(c, d.parsed.get("session_id"), cwd, &w));
    }
    if let Some(top) = &w.worktree {
        for p in live::live_peers(c, Some(top), Some(sid)) {
            let l = format!("live session: {} pid {} on this checkout", p.sid8, p.pid);
            out.push(PStr::ascii(&l));
        }
    }
    if let Some(hs) = d.parsed.get("session_id").filter(|s| on(s)) {
        let own = core::claude_pid(&mut c.rc).map(|c| c.pid.to_string());
        let all = c.records(None);
        let theirs = all
            .iter()
            .filter(|r| r.live && util::eq(&live::sid_of(r), hs));
        for r in theirs {
            let pid = String::from_utf8_lossy(&r.pid);
            if own.as_deref() != Some(&*pid) && live::record_live(r, &all) {
                let l = format!("handoff session live in another process: pid {pid}");
                out.push(PStr::ascii(&l));
            }
        }
    }
    if let Approvals::Read = approvals {
        let (lines, row) = handoff_lines(c, d, Some(sid));
        let lines = lines.into_iter().chain(protected_line(&c.rc));
        out.extend(lines.map(|l| l.0));
        // before the last scan, which can fail
        if let Some(row) = row {
            c.log("approvals_carry", row.into_iter().collect());
        }
    }
    out.extend(needs_ask(c, d)?);
    Ok(out)
}

fn on(p: &PStr) -> bool {
    !p.b.is_empty() && p.b != b"0"
}

/// `$d->{fm}{session_id} // ''`.
fn sid_of(d: &Doc) -> PStr {
    let s = d.parsed.get("session_id").cloned();
    s.unwrap_or_else(|| PStr::ascii(""))
}

/// Where HEAD stands to the handoff's commit.
fn relation(top: &PStr, work: &Work, commit: Option<&PStr>) -> S {
    let Some(gc) = commit else {
        return S::from("git_commit unknown");
    };
    let short = util::head(gc, 8);
    let there = workfacts::rev_ok(gc) && {
        let object = format!("{}^{{commit}}", String::from_utf8_lossy(&gc.b));
        gitfacts::git(&top.b, &["cat-file", "-e", &object]).is_some()
    };
    if !there {
        return S(glue(&[&"git_commit ", &short, &" not found here"]));
    }
    let head = PStr::ascii("HEAD");
    let full = work.head_full.clone().unwrap_or_else(|| PStr::ascii(""));
    let word = if full.b.starts_with(&gc.b) {
        return S::from("same as git_commit");
    } else if workfacts::is_ancestor(top, gc, &head) {
        "ahead of"
    } else if workfacts::is_ancestor(top, &head, gc) {
        "behind"
    } else {
        "diverged from"
    };
    S(glue(&[&word, &" git_commit ", &short]))
}

fn git_lines(out: &mut Vec<PStr>, top: &PStr, work: &Work, rel: &S) {
    let or = |p: &Option<PStr>| p.clone().unwrap_or_else(|| PStr::ascii("?"));
    out.push(glue(&[
        &"worktree: ",
        top,
        &" \u{b7} branch ",
        &or(&work.branch),
        &" \u{b7} HEAD ",
        &or(&work.head),
        &" (",
        &rel.0,
        &")",
    ]));
    if !work.measured {
        out.push(PStr::ascii("dirty: not measured"));
    } else if work.dirty_count > 0 {
        let n = work.dirty_count;
        out.push(PStr::ascii(&format!("dirty: {n} files")));
        out.extend(work.porcelain.iter().map(|l| glue(&[&"  ", l])));
    } else {
        out.push(PStr::ascii("dirty: clean"));
    }
    out.push(PStr::ascii(&match (work.ahead, work.behind) {
        (Some(a), Some(b)) => format!("upstream: ahead {a}, behind {b}"),
        _ => "upstream: none".to_string(),
    }));
}

/// skills::measure_handoff::_commits: whose the commits since the handoff are. Its own chain names a commit
/// by its hash, or by two git_commit values it lies between; every other one is foreign.
fn commits(c: &Sctx, top: &PStr, d: &Doc, gc: &PStr) -> Vec<PStr> {
    let since = |from: &PStr| workfacts::commits_since(top, from, 200);
    let Some(all) = since(gc) else {
        return vec![PStr::ascii("commits: not measured")];
    };
    let chain = chain_docs(c, d).into_iter().filter(|(_, foreign)| !foreign);
    let chain: Vec<Doc> = chain.map(|(d, _)| d).collect();
    let named: Vec<S> = chain.iter().map(|d| S(d.parsed.body.clone())).collect();
    let named = perl::join("\n", &named);
    let marks = chain
        .iter()
        .rev()
        .filter_map(|d| d.parsed.get("git_commit"));
    let marks: Vec<&PStr> = marks.collect();
    let mut within: BTreeSet<S> = BTreeSet::new();
    for pair in marks.windows(2) {
        let Some(l) = since(pair[0]) else { continue };
        let after = since(pair[1]).unwrap_or_default();
        let l = l
            .into_iter()
            .filter(|c| !after.iter().any(|a| util::eq(&a.hash, &c.hash)));
        within.extend(l.map(|c| S(c.hash)));
    }
    let n = all.len();
    let (ours, foreign): (Vec<_>, Vec<_>) = all.into_iter().partition(|c| {
        within.contains(&S(c.hash.clone())) || named.has(&S(util::head(&c.hash, 7)))
    });
    let or = |p: &Option<PStr>| p.clone().unwrap_or_else(|| PStr::ascii(""));
    let count = format!(": {n} (ours {})", ours.len());
    let mut out = vec![glue(&[&"commits since ", &util::head(gc, 8), &count])];
    for c in ours.iter().take(10) {
        out.push(glue(&[
            &"  ",
            &or(&c.short),
            &" ",
            &or(&c.author),
            &" ours",
        ]));
    }
    if !foreign.is_empty() {
        let l: Vec<PStr> = foreign.iter().take(5).map(|c| or(&c.short)).collect();
        let who: BTreeSet<S> = foreign.iter().map(|c| S(or(&c.author))).collect();
        let who: Vec<PStr> = who.into_iter().map(|w| w.0).collect();
        out.push(glue(&[
            &format!(
                "foreign: {} commits this chain did not make: ",
                foreign.len()
            ),
            &join(" ", &l),
            &" (authors: ",
            &join(", ", &who),
            &")",
        ]));
    }
    out
}

/// skills::measure_handoff::chain_docs: the handoff and those before it by previous_handoff, ten at most;
/// true for one of a session outside the handoff's own line.
fn chain_docs(c: &Sctx, d: &Doc) -> Vec<(Doc, bool)> {
    let hs = sid_of(d);
    let mut own = vec![hs.clone()];
    if sctx::valid_sid(&hs) {
        own.extend(c.chain(&hs, 3).into_iter().map(|l| l.sid));
    }
    let mut seen = vec![d.path.clone()];
    let mut out = vec![(d.clone(), false)];
    while out.len() < 10 {
        let last = &out[out.len() - 1].0;
        let Some(p) = last.parsed.get("previous_handoff").filter(|p| on(p)) else {
            break;
        };
        if seen.iter().any(|s| util::eq(s, p)) || !sutil::is_file(p) {
            break;
        }
        seen.push(p.clone());
        let Some(n) = store::read_doc(p) else { break };
        let foreign = !own.iter().any(|s| util::eq(s, &sid_of(&n)));
        out.push((n, foreign));
    }
    out
}

/// The GSD state file the handoff names, read now. One that is not this session's own handoff is read only
/// inside this work tree; one of another checkout is marked to be reported.
fn gsd_line(d: &Doc, w: &Where, own: impl FnOnce() -> bool) -> Option<PStr> {
    let p = d.parsed.get("gsd").filter(|p| !p.b.is_empty())?;
    let mut p = PStr {
        b: util::posix_form(&p.b),
        utf8: p.utf8,
    };
    if !p.b.starts_with(b"/")
        && let Some(top) = &w.worktree
    {
        p = glue(&[top, &"/", &p]);
    }
    let none = PStr::ascii("");
    let here = w.worktree.as_ref().unwrap_or(&none);
    if let Some(why) = path_bad(&p, (!own()).then_some(here)) {
        let l = format!("GSD (handoff): not read ({why})");
        return Some(PStr::ascii(&l));
    }
    let l = core_calls::gsd_state(&p)?;
    let more = if path_bad(&p, Some(here)).is_some() {
        " (another checkout: report it, never rewrite it)"
    } else {
        ""
    };
    Some(glue(&[&"GSD (handoff): ", &l, &more]))
}

/// skills::measure_handoff::_gsd_path_bad: why a path is not read; with a work tree ('' for none) it must lie
/// in that checkout, with no `.git` between them.
fn path_bad(p: &PStr, wt: Option<&PStr>) -> Option<&'static str> {
    const OUT: Option<&str> = Some("outside this worktree");
    let s = S(p.clone());
    let state = r"/\.planning/(?:workstreams/[A-Za-z0-9][A-Za-z0-9._-]*/)?STATE\.md\z";
    if !p.b.starts_with(b"/") || s.m(r"(?:\A|/)\.\.?(?:/|\z)", "") || !s.m(state, "") {
        return Some("not a GSD STATE.md path");
    }
    let wt = wt?;
    if wt.b.is_empty() {
        return OUT;
    }
    let real = |p: &PStr, there: bool| if there { abs_or(p) } else { p.clone() };
    let rp = real(p, sutil::exists(p));
    let rw = S(real(wt, sutil::is_dir(wt))).with(r"/+\z", "", "").0;
    if store_lists::under(&rp, &rw).is_none() {
        return OUT;
    }
    let root = r"\A(.*)/\.planning/(?:workstreams/[^/]+/)?STATE\.md\z";
    let mut dir = S(rp).cap(root, "").map(|c| c.s(1));
    for _ in 0..64 {
        let Some(d) = dir.filter(|d| d.len() > S(rw.clone()).len()) else {
            break;
        };
        if sutil::exists(&glue(&[&d.0, &"/.git"])) {
            return OUT;
        }
        dir = Some(d.with(r"/[^/]*\z", "", ""));
    }
    None
}

/// skills::measure_handoff::_driver_now: the driver of the handoff's session, as its transcript shows it now.
fn driver_now(c: &Sctx, hs: Option<&PStr>, cwd: &PStr, w: &Where) -> PStr {
    let Some(hs) = hs.filter(|s| sctx::valid_sid(s)) else {
        return PStr::ascii("Driver now: not measured (no session id)");
    };
    let ask = gsd::Ask {
        sid: Some(&hs.b),
        cwd: Some(&cwd.b),
        worktree: w.worktree.as_ref().map(|p| &p.b[..]),
        ..gsd::Ask::default()
    };
    let what = driver_of(gsd::session(&c.rc, &ask));
    glue(&[&"Driver now (", &sctx::sid8(hs), &"): ", &what])
}

/// The driver a session tells, or why it was not measured.
pub(crate) fn driver_of(r: gsd::Session) -> PStr {
    match (r.status, r.driver) {
        ("unread", _) if !r.lines.is_empty() => PStr::ascii("not measured (a pattern gave up)"),
        ("unread", _) => PStr::ascii("not measured (transcript not found)"),
        ("timeout", _) => PStr::ascii("not measured (timeout)"),
        (_, Some(d)) => d,
        _ => PStr::ascii("none (the loop ended)"),
    }
}

/// skills::measure_handoff::needs_ask: the quoted commands of Live state and In flight that are of an outward
/// class or hold a secret. None is run.
fn needs_ask(c: &mut Sctx, d: &Doc) -> Result<Vec<PStr>, End> {
    let doc = c.rc.spec.as_ref().ok();
    let classes = spec::outward_classes(doc);
    // a class whose pattern was left out may be any command's
    let cut = perl::take_failure().is_some();
    let names = spec::sections_main(doc).into_iter();
    let names = names.map(|h| h.with(r"\A#+ ", "", ""));
    let want: Vec<S> = names
        .filter(|n| n.m(r"\A(?:Live state|In flight)", ""))
        .map(|n| perl::fmt("## {}", &[&n]))
        .collect();
    let mut out = Vec::new();
    let mut within = false;
    for (i, l) in S(d.text.clone()).lines().iter().enumerate() {
        if l.m(r"\A##\s", "") {
            within = want.iter().any(|w| l.index(w) == Some(0));
            continue;
        }
        if !within {
            continue;
        }
        for cmd in l.firsts(r"`([^`]+)`", "") {
            let mut hit = spec::outward_of(&classes, &cmd);
            if cut {
                hit.insert(S::from("outward"));
            }
            if !core::secrets_scan(&mut c.rc, &cmd.0)?.is_empty() {
                hit.insert(S::from("secret"));
            }
            let line = format!(" line {}", i + 1);
            out.extend(hit.iter().map(|k| glue(&[&"needs-ask ", &k.0, &line])));
        }
    }
    Ok(out)
}

/// `__test handoff_facts`: in `{"handoff": P, "sid": S, "cwd": D, "own": "0"|"1"}`, out the lines between two
/// newlines, the approvals' left out (tests/cmd_skills.rs).
pub const BUILTIN: Builtin = Builtin {
    name: "handoff_facts",
    run: answer,
};

fn answer(_: &Ctx, line: &Tv) -> Result<Tv, String> {
    let word = |k: &str| {
        let v = line.get(k).and_then(Tv::as_str);
        v.map(|v| util::text(v.as_bytes())).ok_or(format!("no {k}"))
    };
    let said = |e: End| format!("{e:?}");
    let mut c = Sctx::new("measure", &[]).map_err(said)?;
    let id = c.resolve_sid(Some(&word("sid")?));
    let d = abs_path(&word("handoff")?).and_then(|p| store::read_doc(&p));
    let approved = Approvals::Own(word("own")?.b == b"1");
    let cwd = abs_or(&word("cwd")?);
    let l = facts(&mut c, &d.ok_or("no handoff")?, &id.sid, &cwd, approved);
    Ok(Tv::text(&join("\n", &l.map_err(said)?).b))
}
