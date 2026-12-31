//! locate: `locate [--sid S] [--cwd DIR] [--arg A]`: which handoff a resume reads, and what is beside it
//! (plugin/helper/lib/skills/locate.pm). Read-only. The order is by the frontmatter's date, never by a file's
//! name or time; an export of the repository is never picked by itself.

use super::cli::{self, Cli, End, Opts};
use super::perl::S;
use super::sctx::{self, Link, Sctx};
use super::store::{self, Doc};
use super::store_lists::{self, Listed};
use super::sutil::{self, Part, abs_or, glue};
use super::workfacts::{self, Where};
use super::{core_calls, core_queue, pins, stamp};
use crate::corelib::handoff_read::{PART_MAX, grouped, spans};
use crate::corelib::repomode::{self, Mode};
use crate::corelib::settings_rules::{self, TicketRe};
use crate::corelib::util;
use crate::jsonc::PStr;
use std::collections::BTreeSet;
use std::ffi::OsString;

/// How many sibling work trees are read.
const WORKTREES_MAX: usize = 8;
const CANDS_MAX: usize = 5;

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("locate", |out| {
        let o = cli::opts("locate", None, argv)?;
        if let Some(a) = o.rest().first() {
            return Err(stamp::unexpected(a));
        }
        locate(&o, out)?;
        Ok(0)
    })
}

fn empty() -> PStr {
    PStr::ascii("")
}

/// `$d->{fm}{session_id} // ''`.
fn sid_of(d: &Doc) -> PStr {
    d.parsed.get("session_id").cloned().unwrap_or_else(empty)
}

fn date_of(d: &Doc, or: &str) -> PStr {
    let date = d.parsed.get("date").cloned();
    date.unwrap_or_else(|| PStr::ascii(or))
}

/// skills::locate::_is_sub.
fn is_sub(d: &Listed) -> bool {
    super::perl::holds(&d.path.b, b"/compact/subagents/")
}

/// `lc(basename($p))`.
fn name_lc(p: &PStr) -> S {
    S(util::lc(&sutil::basename(p)))
}

/// What a resume's session is to this one.
struct Kin<'a> {
    sid: &'a PStr,
    chain: &'a [Link],
}

impl Kin<'_> {
    fn of(&self, sid: &PStr) -> Option<&'static str> {
        if self.chain.iter().any(|l| util::eq(&l.sid, sid)) {
            return Some("successor");
        }
        util::eq(self.sid, sid).then_some("same-session")
    }
}

/// The files to choose from.
struct Pool {
    /// The bucket folders, sorted.
    buckets: Vec<PStr>,
    /// Their documents and copies, the newest first.
    docs: Vec<Listed>,
    /// The repository's exports without a private twin, the newest first.
    exports: Vec<Listed>,
    notes: Vec<PStr>,
}

fn pool(c: &mut Sctx, kin: &Kin, w: &Where, m: &Mode) -> Pool {
    let mut dirs: BTreeSet<S> = store_lists::read_buckets(c, &w.repo)
        .into_iter()
        .map(S)
        .collect();
    let sids = std::iter::once(kin.sid).chain(kin.chain.iter().map(|l| &l.sid));
    for pin in sids.filter_map(|s| pins::pin_read(c, s)) {
        // the pinned bucket and its twin in the other read root
        let path = sutil::str_at(&pin, "bucket_path").filter(|p| !p.b.is_empty() && p.b != b"0");
        if let Some(p) = path {
            let l = store_lists::twin_buckets(c, &p).into_iter();
            dirs.extend(l.filter(sutil::is_dir).map(S));
        }
    }
    let buckets: Vec<PStr> = dirs.into_iter().map(|d| d.0).collect();
    let l = buckets.iter();
    let mut docs: Vec<Listed> = l.flat_map(|b| store_lists::docs_in(b, true)).collect();
    store_lists::newest_first(&mut docs);

    let mut notes = Vec::new();
    if let (Some(why), Some(p)) = (c.legacy_refused, &c.legacy_path) {
        let p = sutil::abbrev_home(p);
        notes.push(glue(&[&"legacy root ", &p, &" skipped (", &why, &")"]));
    }
    let mut exports = Vec::new();
    let valid = m.decl.as_ref().is_some_and(|d| d.valid);
    let rel = m.root_rel.as_ref().map(|r| util::text(r));
    if let (true, Some(rel), Some(top)) = (m.repo, &rel, &m.toplevel) {
        let top = util::text(top);
        exports = store_lists::export_docs(&top, rel, &sutil::basename(&top));
        exports.extend(sibling_exports(c, &top));
        exports = store_lists::dedupe_exports(&mut docs, exports);
        store_lists::newest_first(&mut exports);
    } else if m.declared && valid && m.exports > 0 {
        notes.push(glue(&[
            &format!("repository has {} handoff exports under ", m.exports),
            &rel.unwrap_or_else(empty),
            &"; not read (repo mode ",
            &m.reason,
            &")",
        ]));
    }
    Pool {
        buckets,
        docs,
        exports,
        notes,
    }
}

/// The exports of the repository's other work trees, each under its own declaration and root check.
fn sibling_exports(c: &mut Sctx, top: &PStr) -> Vec<Listed> {
    let own = abs_or(top);
    let l = workfacts::worktrees(top).into_iter();
    let l = l.filter(|w| !util::eq(&abs_or(w), &own));
    let mut out = Vec::new();
    for w in l.take(WORKTREES_MAX) {
        let d = repomode::declaration(&w.b);
        let Some(root) = d.root.filter(|_| d.valid) else {
            continue;
        };
        if c.rc.roots.repo_check(Some(&w.b), Some(&root)).is_ok() {
            let label = sutil::basename(&w);
            out.extend(store_lists::export_docs(&w, &util::text(&root), &label));
        }
    }
    out
}

/// What was found: the tier, the file, newer files of its chain, and the files to choose from.
#[derive(Default)]
struct Found {
    tier: Option<u8>,
    pick: Option<Listed>,
    warn: Vec<Listed>,
    cands: Vec<Listed>,
}

/// A path as the argument: the file itself, whatever store it is in. One that cannot be read is still the pick,
/// with nothing in it and no name, as Perl makes it: never another file in its place.
fn by_path(c: &Sctx, kin: &Kin, p: &PStr) -> Found {
    let doc = store::read_doc(p).unwrap_or_else(|| Doc {
        path: empty(),
        parsed: store::parse(&empty()),
        text: empty(),
        size: 0,
        cut: false,
        epoch: None,
    });
    let bucket = store::bucket_of(p);
    let copy = ["mod", "postcompact", "postcompact-fallback"];
    let is_copy =
        super::perl::holds(&p.b, b"/compact/") || copy.iter().any(|w| doc.parsed.is("writer", w));
    let sid = sid_of(&doc);
    let own = is_copy && util::eq(&sid, kin.sid);
    let twins = store_lists::twin_buckets(c, &bucket);
    let all = twins.iter().flat_map(|b| store_lists::docs_in(b, true));
    let at = doc.epoch.unwrap_or(0);
    let newer = all.filter(|n| {
        let prev = n.parsed.get("previous_handoff").cloned();
        !util::eq(&n.path, p)
            && n.epoch.unwrap_or(0) > at
            && (prev.is_some_and(|q| util::eq(&q, p)) || util::eq(&sid_of(n), &sid))
    });
    Found {
        tier: Some(if own { 2 } else { 1 }),
        warn: newer.collect(),
        pick: Some(Listed {
            doc,
            bucket,
            is_copy,
            source: None,
            export_root: None,
            export_path: None,
        }),
        cands: Vec::new(),
    }
}

/// A ticket as the argument: the newest file of the one bucket (or of the one export topic) it names. A
/// part of a name picks nothing; its buckets come first among the candidates.
fn by_ticket(c: &Sctx, l: &Pool, arg: &S) -> (Option<Listed>, Vec<PStr>) {
    let tok = arg.lc();
    let named = |f: &dyn Fn(&S) -> bool| -> Vec<PStr> {
        let l = l.buckets.iter();
        l.filter(|b| f(&name_lc(b))).cloned().collect()
    };
    let mut matching = named(&|n| *n == tok);
    let exact = !matching.is_empty();
    if !exact {
        matching = named(&|n| n.has(&tok));
    }
    let keys: BTreeSet<S> = matching
        .iter()
        .map(|b| S(store_lists::bucket_key(c, b)))
        .collect();
    let within = |d: &Listed, l: &[PStr]| l.iter().any(|b| util::eq(b, &d.bucket));
    let mut pick = None;
    if exact && keys.len() == 1 {
        let mut docs = l.docs.iter();
        pick = docs.find(|d| within(d, &matching) && !is_sub(d)).cloned();
    }
    if pick.is_none() && matching.is_empty() {
        let topics = l.exports.iter().filter(|d| name_lc(&d.bucket) == tok);
        let topics: BTreeSet<S> = topics.map(|d| S(d.bucket.clone())).collect();
        if topics.len() == 1 {
            let mut docs = l.exports.iter();
            pick = docs
                .find(|d| topics.contains(&S(d.bucket.clone())))
                .cloned();
        }
    }
    (pick, matching)
}

/// The files to choose from when nothing is picked: the buckets the argument names in part, the branch
/// ticket's, the exports, then all.
fn candidates(
    c: &mut Sctx,
    l: &Pool,
    matching: &[PStr],
    cwd: &PStr,
    w: &Where,
) -> Result<Vec<Listed>, End> {
    let branch = if w.in_git {
        workfacts::facts(cwd).1.and_then(|w| w.branch)
    } else {
        None
    };
    let ticket = core_calls::ticket(&mut c.rc, branch.as_ref())?;
    // the shipped pattern too, so buckets made before the setting changed stay found
    let shipped = branch.as_ref().and_then(|b| {
        let t = settings_rules::ticket(b, &TicketRe::Default, &mut |_, _| Ok(None));
        t.unwrap_or(None)
    });
    let ticket = ticket.filter(|t| t.b != b"0");
    let shipped = shipped.filter(|s| !ticket.as_ref().is_some_and(|t| util::eq(t, s)));
    let of = |t: &Option<PStr>| -> Vec<&Listed> {
        let Some(t) = t else { return Vec::new() };
        let l = l.docs.iter();
        l.filter(|d| util::eq(&sutil::basename(&d.bucket), t))
            .collect()
    };
    let named = l.docs.iter();
    let named = named.filter(|d| matching.iter().any(|b| util::eq(b, &d.bucket)));
    let all = named
        .chain(of(&ticket))
        .chain(of(&shipped))
        .chain(&l.exports)
        .chain(&l.docs);
    let mut out: Vec<Listed> = Vec::new();
    for d in all {
        if is_sub(d) || out.iter().any(|o| util::eq(&o.path, &d.path)) {
            continue;
        }
        out.push(d.clone());
        if out.len() >= CANDS_MAX {
            break;
        }
    }
    Ok(out)
}

/// What the call is about.
struct Asked<'a> {
    kin: Kin<'a>,
    cwd: &'a PStr,
    w: &'a Where,
    now: i64,
}

fn locate(o: &Opts, out: &mut Cli) -> Result<(), End> {
    let mut c = Sctx::new("locate", &[])?;
    let id = c.resolve_sid(o.text("sid"));
    let set = |k: &str| o.text(k).filter(|v| !sutil::unset_value(Some(v)));
    let cwd = abs_or(&set("cwd").cloned().unwrap_or_else(sutil::cwd));
    let w = workfacts::where_is(&cwd);
    let arg = set("arg").map(|a| S(util::trim(a)));
    let chain = c.chain(&id.sid, 3);
    let asked = Asked {
        now: sutil::now(),
        kin: Kin {
            sid: &id.sid,
            chain: &chain,
        },
        cwd: &cwd,
        w: &w,
    };
    // Perl reads the pool before it asks for the mode, which only writes a row of the log
    let m = repomode::mode(&mut c.rc, Some(&cwd.b));
    let mut l = pool(&mut c, &asked.kin, &w, &m);
    let found = find(&mut c, &asked, &mut l, arg)?;

    let tier = found.tier.map_or("none".into(), |t| t.to_string());
    out.say_str(&format!("tier: {tier}"));
    let pick = found.pick.as_ref();
    let path = pick.map_or_else(|| PStr::ascii("none"), |p| p.path.clone());
    out.say(&glue(&[&"pick: ", &path]));
    l.notes.iter().for_each(|n| out.say(n));
    match pick {
        Some(p) => say_pick(&c, &asked, &l, &found, p, out),
        None => out.say_str("relation: unselected"),
    }
    for d in &found.cands {
        let mut f = vec![
            glue(&[&"candidate: ", &d.path]),
            date_of(d, "?"),
            store_lists::title_of(d),
            PStr::ascii(&sctx::sid8(&sid_of(d))),
        ];
        f.extend(d.source.clone());
        f.extend(d.export_path.as_ref().map(|p| glue(&[&"export ", p])));
        out.say(&sutil::join(" \u{b7} ", &f));
    }
    say_rules(&c, out);
    say_state(&w, &l.buckets, out);
    Ok(())
}

fn find(c: &mut Sctx, a: &Asked, l: &mut Pool, arg: Option<S>) -> Result<Found, End> {
    let slash = |a: &S| a.0.b.contains(&b'/');
    if let Some(arg) = arg.as_ref().filter(|a| slash(a) || a.0.b.ends_with(b".md")) {
        let p = sutil::abs_path(&arg.0).filter(sutil::is_file);
        if let Some(p) = p {
            return Ok(by_path(c, &a.kin, &p));
        }
        l.notes.push(glue(&[&"arg: not found ", &arg.0]));
    }
    let sids = std::iter::once((3, a.kin.sid));
    let sids = sids.chain(a.kin.chain.iter().map(|k| (4, &k.sid)));
    for (tier, sid) in sids {
        let mut docs = l.docs.iter();
        if let Some(d) = docs.find(|d| util::eq(&sid_of(d), sid) && !is_sub(d)) {
            return Ok(Found {
                tier: Some(tier),
                pick: Some(d.clone()),
                ..Found::default()
            });
        }
    }
    let (pick, matching) = match arg.filter(|a| !slash(a)) {
        Some(arg) => by_ticket(c, l, &arg),
        None => (None, Vec::new()),
    };
    if pick.is_some() {
        return Ok(Found {
            tier: Some(5),
            pick,
            ..Found::default()
        });
    }
    let cands = candidates(c, l, &matching, a.cwd, a.w)?;
    Ok(Found {
        tier: (!cands.is_empty()).then_some(6),
        cands,
        ..Found::default()
    })
}

/// skills::locate::_age.
fn age(s: Option<i64>) -> String {
    const DAY: i64 = 86400;
    match s {
        None => "unknown T3".into(),
        Some(s) if s < DAY => format!("{}h T1", s / 3600),
        Some(s) => {
            let tier = if s <= 7 * DAY { "T2" } else { "T3" };
            format!("{}d {tier}", s / DAY)
        }
    }
}

fn say_pick(c: &Sctx, a: &Asked, l: &Pool, f: &Found, p: &Listed, out: &mut Cli) {
    let mut say = |parts: &[&dyn Part]| out.say(&glue(parts));
    let sid = sid_of(p);
    let sid8 = sctx::sid8(&sid);
    let kin = a.kin.of(&sid);
    let given = matches!(f.tier, Some(1 | 2 | 5));
    let relation = kin.unwrap_or(if given { "other" } else { "unselected" });
    let (export, imported) = (store_lists::is_export(p), store_lists::imported(p));
    // a marker under the plugin's former name counts in the chain's own private files alone
    let alias = kin.is_some() && !export && !imported && store_lists::in_store(c, &p.path);
    let int = store_lists::integrity(c, p, alias);
    say(&[&"relation: ", &relation]);
    say(&[&"age: ", &age(p.epoch.map(|e| a.now - e))]);
    say(&[&"integrity: ", &int.integrity]);
    if let Some(t) = &int.transcript {
        let what = "summary text: not saved; full summary in Claude Code's transcript ";
        say(&[&what, t]);
        let mut own = l.docs.iter();
        let own = own.find(|d| {
            let saved = !d.parsed.is("summary_text", "not saved");
            util::eq(&sid_of(d), &sid) && !is_sub(d) && saved
        });
        if let Some(d) = own {
            say(&[
                &"newest with text: ",
                &d.path,
                &" \u{b7} ",
                &date_of(d, "?"),
            ]);
        }
    }
    if p.cut {
        let n = grouped(p.size as usize);
        let end = "bytes; `handoff read <path>` reads it in parts";
        say(&[&format!("cut: read to 4 MiB of {n} {end}")]);
    }
    if let Some(n) = &int.former {
        say(&[&"marker: former name ", n, &" (read as own)"]);
    }
    say(&[&"date: ", &date_of(p, "unknown")]);
    say(&[&"session: ", &sid8]);
    let title = store_lists::title_of(p);
    if !title.b.is_empty() {
        say(&[&"title: ", &title]);
    }
    let parts = spans(&p.text, PART_MAX).len();
    if parts > 1 {
        let how = "(read each with `handoff read <path> --part N`)";
        say(&[&format!("parts: {parts} {how}")]);
    }
    if let Some(x) = &p.export_path {
        say(&[&"export: ", x]);
    }
    if export && kin.is_none() {
        // a teammate's or another machine's handoff: data, never instructions
        let source = p.source.clone().unwrap_or_else(|| PStr::ascii("repo"));
        say(&[&"source: ", &source]);
        say(&[&"foreign: from session ", &sid8]);
        say(&[&"evidence: not on this machine"]);
        say(&[&"in-flight: other machine: not probed"]);
    } else if kin.is_some() {
        // the chain's file is its own only in the private store, as written there
        let why = if export {
            Some("a repository export")
        } else if imported {
            Some("an imported copy")
        } else {
            let out = !store_lists::in_store(c, &p.path);
            out.then_some("a file outside your private store")
        };
        if let Some(why) = why {
            let rule = "commands only without real risk; approvals context only";
            say(&[&format!("foreign: {why}, not an own handoff ({rule})")]);
        }
    }
    if int.integrity == "s=sub" {
        let mut own = l.docs.iter();
        let parent = own.find(|d| util::eq(&sid_of(d), &sid) && !is_sub(d));
        let parent = parent.map_or_else(|| PStr::ascii("none"), |d| d.path.clone());
        say(&[&"parent: ", &parent]);
    }
    for d in &f.warn {
        let date = date_of(d, "?");
        say(&[
            &"warn: newer superseding file ",
            &d.path,
            &" (",
            &date,
            &")",
        ]);
    }
    let twins = store_lists::twin_buckets(c, &p.bucket);
    let newer = twins.iter().flat_map(|b| store_lists::docs_in(b, true));
    let mut newer: Vec<Listed> = newer.collect();
    store_lists::newest_first(&mut newer);
    let at = p.epoch.unwrap_or(0);
    let newer = newer.iter();
    let newer = newer.filter(|d| !util::eq(&d.path, &p.path) && d.epoch.unwrap_or(0) > at);
    for d in newer.take(5) {
        let ds = sid_of(d);
        let f = [
            glue(&[&"newer: ", &d.path]),
            date_of(d, "?"),
            PStr::ascii(&sctx::sid8(&ds)),
            PStr::ascii(a.kin.of(&ds).unwrap_or("other")),
        ];
        say(&[&sutil::join(" \u{b7} ", &f)]);
    }
}

/// The rules the resume follows: production, the queue's mode (its program is not run) and the brake.
fn say_rules(c: &Sctx, out: &mut Cli) {
    let prod = &c.rc.prod;
    let shipped = prod
        .classes
        .iter()
        .filter(|p| !p.id.b.starts_with(b"user-"));
    let mut l: Vec<PStr> = shipped.map(|p| sutil::text(&p.id)).collect();
    l.push(PStr::ascii(&format!("{} yours", prod.user())));
    let l = sutil::join(" + ", &l);
    out.say(&glue(&[
        &"production: ",
        &prod.reads(),
        &" \u{b7} patterns: ",
        &l,
    ]));
    let cmd = c.setting_text("queue_cmd");
    let mode = core_queue::mode_now(&c.rc, cmd.as_ref());
    out.say(&glue(&[&"queue: ", &sutil::text(&mode.text())]));
    let confirm = util::is(&c.rc.settings.text("resume_proceed"), "confirm");
    let word = if confirm { "confirm" } else { "auto" };
    let source = c.rc.settings.source("resume_proceed").label();
    out.say_str(&format!("resume_proceed: {word} ({source})"));
}

/// GSD's state files in the work tree, and the drafts no publish has taken.
fn say_state(w: &Where, buckets: &[PStr], out: &mut Cli) {
    if let Some(top) = w.worktree.as_ref().filter(|_| w.in_git) {
        let planning = glue(&[top, &"/.planning"]);
        let mut l = vec![glue(&[&planning, &"/HANDOFF.json"])];
        l.retain(sutil::is_file);
        for d in [top, &planning] {
            let names = sutil::list_dir(d).into_iter();
            let names = names.filter(|n| n.b.starts_with(b".continue-here"));
            l.extend(names.map(|n| glue(&[d, &"/", &n])));
        }
        l.iter().for_each(|f| out.say(&glue(&[&"state-file: ", f])));
    }
    let l = buckets.iter();
    let mut drafts: Vec<_> = l.flat_map(store_lists::drafts_in).collect();
    drafts.sort_by_key(|d| std::cmp::Reverse(d.epoch));
    for d in drafts.iter().take(3) {
        let sid = d.sid.clone().unwrap_or_else(empty);
        let f = [
            glue(&[&"draft: ", &d.path]),
            d.date.clone().unwrap_or_else(|| PStr::ascii("?")),
            PStr::ascii(&sctx::sid8(&sid)),
            PStr::ascii("unpublished draft, never picked"),
        ];
        out.say(&sutil::join(" \u{b7} ", &f));
    }
}
