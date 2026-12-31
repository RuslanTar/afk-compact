//! The local shadow trial, the facts the old skill's own commands would have printed
//! (plugin/helper/lib/trial.pm `place`, `old_chain`, `facts`): the repository, its last commits, the
//! project note, the queue, and the bucket's previous handoff. Everything is read; nothing is written.

use super::git::{self, Git, Host, Where};
use super::gsd::{cat, join};
use super::queue::{self, Lane};
use super::rc::RunCtx;
use super::trial_config::{Config, bucket, component, dir, inside, line, real};
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::timefmt;
use crate::watch::io;

const NOW_MD_MAX: usize = 8192;
/// What is read of a handoff for its frontmatter.
const HEAD_MAX: usize = 8192;
const PREV_MAX: usize = 49_152;
pub const OLD_EXT: &str = ".old-handoff.txt";

/// _left: what is left of the call's time for one git call.
struct Budget {
    from: i64,
    ms: i64,
}

impl Budget {
    fn left(&self) -> u64 {
        (self.from + self.ms - timefmt::clock_ms()).clamp(50, 2000) as u64
    }
}

/// Where the session works: found first, so that a skipped repo costs one look.
pub struct Place {
    at: Where,
    /// The repo as one part of a path.
    pub repo: PStr,
    ticket: PStr,
    /// The repo's name as found.
    pub name: PStr,
    time: Budget,
}

/// A branch's first `[A-Z]+-[0-9]+`.
fn ticket_of(branch: &[u8]) -> Option<PStr> {
    let run = |from: usize, ok: fn(&u8) -> bool| {
        let n = branch[from..].iter().take_while(|c| ok(c)).count();
        from + n
    };
    let mut i = 0;
    while i < branch.len() {
        let end = run(i, u8::is_ascii_uppercase);
        if end > i && branch.get(end) == Some(&b'-') {
            let stop = run(end + 1, u8::is_ascii_digit);
            if stop > end + 1 {
                return Some(PStr::bytes(&branch[i..stop]));
            }
        }
        i = end.max(i + 1);
    }
    None
}

/// place, repo_ticket: the repo is the folder that holds the git common dir, else the working folder; the
/// ticket is the branch's, else `general`.
pub fn place(cwd: &[u8], budget_ms: i64) -> Place {
    let time = Budget {
        from: timefmt::clock_ms(),
        ms: budget_ms,
    };
    let at = git::where_is(&Host, Some(cwd), time.left());
    let mut name = Vec::new();
    if let Some(c) = at.common_dir.as_ref().filter(|c| !c.is_empty()) {
        let slashes = c.iter().rev().take_while(|c| **c == b'/').count();
        name = fs::basename(&fs::dirname(&c[..c.len() - slashes]));
    }
    if name.is_empty() {
        name = fs::basename(cwd);
    }
    let name = PStr::bytes(&name);
    let branch = at.branch.as_ref().filter(|_| at.in_git);
    let ticket = branch.and_then(|b| ticket_of(&b.b));
    Place {
        repo: bucket(&name),
        ticket: ticket.unwrap_or_else(|| PStr::ascii("general")),
        name,
        at,
        time,
    }
}

/// _git_out: what git prints, without the blanks at its end; None when it fails.
fn git_out(cwd: &[u8], args: &[&str], time: &Budget) -> Option<PStr> {
    let r = Host.call(&git::Call {
        cwd: cwd.to_vec(),
        args: args.iter().map(|a| a.as_bytes().to_vec()).collect(),
        stdin: None,
        timeout_ms: time.left(),
    })?;
    let ok = !r.timed_out && r.exit == 0;
    ok.then(|| util::trim_end(&util::text(&r.out)))
}

/// _plain: a plain file that is no link.
fn plain_file(p: &[u8]) -> bool {
    std::fs::symlink_metadata(fs::path(p)).is_ok_and(|m| m.is_file())
}

/// now_md: the project's note, only when it lies in the work tree.
fn now_md(top: &[u8]) -> Option<Vec<u8>> {
    let p = util::join(&[top, b"/.remember/now.md"]);
    if top.is_empty() || !plain_file(&p) {
        return None;
    }
    let (top, own) = (real(top)?, real(&p)?);
    let within = inside(&own, &top) && own != top;
    within.then(|| fs::read_file(&p, Some(NOW_MD_MAX)))?
}

// ------------------------------------------------------------------ the bucket's handoffs

/// _stamp_of: a file name's `YYYY-MM-DD_HH-MM-SS`; empty without one.
fn stamp_of(name: &[u8]) -> &[u8] {
    let like = b"0000-00-00_00-00-00";
    let ok = |(c, f): (&u8, &u8)| match f {
        b'0' => c.is_ascii_digit(),
        f => c == f,
    };
    match name.get(..like.len()) {
        Some(s) if s.iter().zip(like).all(ok) => s,
        _ => b"",
    }
}

/// `\r?\n` at a place: how long it is.
fn end_of_line(b: &[u8]) -> Option<usize> {
    match b {
        [b'\n', ..] => Some(1),
        [b'\r', b'\n', ..] => Some(2),
        _ => None,
    }
}

/// The value of a `previous_handoff:` line, its quotes and the blanks around it cut; None for a line of
/// another form.
fn previous(l: &[u8]) -> Option<&[u8]> {
    let blank = |c: &&u8| matches!(c, b' ' | b'\t');
    let l = l.strip_prefix(b"previous_handoff:")?;
    let l = &l[l.iter().take_while(blank).count()..];
    let l = &l[..l.len() - l.iter().rev().take_while(blank).count()];
    let cut = l.strip_prefix(b"\"").unwrap_or(l);
    let cut = cut.strip_suffix(b"\"").unwrap_or(cut);
    (!cut.contains(&b'"')).then_some(cut)
}

/// _front: whether a handoff's frontmatter has a `kind:`, and its previous handoff.
fn front(text: &PStr) -> (bool, Option<PStr>) {
    let body = || {
        let rest = text.b.strip_prefix(b"---")?;
        let rest = &rest[end_of_line(rest)?..];
        let close = |i: &usize| {
            let r = &rest[*i..];
            let r = end_of_line(r).and_then(|n| r[n..].strip_prefix(b"---"));
            r.is_some_and(|r| end_of_line(r).is_some())
        };
        Some(&rest[..(0..rest.len()).find(close)?])
    };
    let Some(fm) = body() else {
        return (false, None);
    };
    let mut lines = fm.split(|c| *c == b'\n');
    let kind = lines.clone().any(|l| l.starts_with(b"kind:"));
    let prev = lines.find_map(previous).map(|v| PStr {
        b: v.to_vec(),
        utf8: text.utf8,
    });
    (kind, prev)
}

fn head_of(p: &[u8]) -> (bool, Option<PStr>) {
    let head = fs::read_file(p, Some(HEAD_MAX));
    head.map_or((false, None), |h| front(&util::text(&h)))
}

struct Handoff {
    path: PStr,
    name: Vec<u8>,
    shadow: bool,
}

impl Handoff {
    /// Its text, as much as is shown.
    fn text(&self) -> PStr {
        let raw = fs::read_file(&self.path.b, Some(PREV_MAX));
        util::text(&raw.unwrap_or_default())
    }
}

/// old_chain: the bucket's handoffs of the old skill, the newest first: this trial's shadows, and the old
/// skill's own files (no `kind:`, and dated before the install or after no file of the plugin's). Also how
/// many files follow one of the plugin's.
fn old_chain(rc: &RunCtx, cfg: &Config, pl: &Place) -> (Vec<Handoff>, i64) {
    let (repo, ticket) = (&pl.repo, &pl.ticket);
    let (mut all, mut flagged) = (Vec::new(), 0);
    if !component(repo) || !component(ticket) {
        return (all, flagged);
    }
    let own = cat!(dir(&rc.ctx), "/old/", repo, "/", ticket);
    for name in util::list_dir_max(&own.b, 2000) {
        let path = cat!(own, "/", PStr::bytes(&name));
        if line(&name).ends_with(OLD_EXT.as_bytes()) && plain_file(&path.b) {
            all.push(Handoff {
                path,
                name,
                shadow: true,
            });
        }
    }
    // the real bucket has the repo's name as found
    let odd = [&b""[..], b".", b".."].contains(&pl.name.b.as_slice())
        || pl.name.b.iter().any(|c| matches!(c, b'/' | 0));
    let name = PStr::bytes(if odd { &repo.b } else { &pl.name.b });
    let root = PStr {
        b: fs::clean_path(&cfg.handoff_root.b, None).unwrap_or_default(),
        utf8: cfg.handoff_root.utf8,
    };
    let real_bucket = cat!(root, "/", name, "/", ticket);
    for name in util::list_dir_max(&real_bucket.b, 2000) {
        let path = cat!(real_bucket, "/", PStr::bytes(&name));
        let stamp = stamp_of(&name);
        if !line(&name).ends_with(b".md") || stamp.is_empty() || !plain_file(&path.b) {
            continue;
        }
        let (kind, prev) = head_of(&path.b);
        if kind {
            continue;
        }
        let installed = cfg.installed.as_ref();
        let before = installed.is_some_and(|i| stamp[..10] < i.b[..]);
        let follows = |p: PStr| {
            let mut to = PStr {
                b: fs::expand_tilde(&p.b),
                utf8: p.utf8,
            };
            if !to.b.starts_with(b"/") {
                to = cat!(real_bucket, "/", to);
            }
            fs::path(&to.b).is_file() && head_of(&to.b).0
        };
        if !before && prev.filter(|p| !p.b.is_empty()).is_some_and(follows) {
            flagged += 1;
            continue;
        }
        all.push(Handoff {
            path,
            name,
            shadow: false,
        });
    }
    // Perl sorts the names downwards, equal ones as they came
    all.sort_by(|a, b| (stamp_of(&b.name), &b.name).cmp(&(stamp_of(&a.name), &a.name)));
    (all, flagged)
}

// ------------------------------------------------------------------ the facts

/// The queue's line, by the queue tool's own list; nothing is recorded.
fn queue_line(rc: &mut RunCtx, sid: &[u8]) -> PStr {
    let cmd = util::plain(rc.settings.value("queue_cmd")).filter(|c| !c.b.is_empty());
    let Some(cmd) = cmd else {
        return PStr::ascii("nothing queued (not measured)");
    };
    let status = match queue::lane(rc, sid, &cmd, 1500, true) {
        Lane::Ok(n) => {
            let none = cat!("lane ", n.lane, ": nothing queued");
            return n.queued_line.unwrap_or(none);
        }
        Lane::Off => "off",
        Lane::Timeout => "timeout",
        Lane::Unknown { .. } => "unknown",
    };
    PStr::ascii(&format!("nothing queued (queue status: {status})"))
}

/// facts: the text for the old arm, and what the record needs of it.
pub fn facts(rc: &mut RunCtx, sid: &[u8], cwd: &[u8], cfg: &Config, pl: &Place) -> Val {
    let git = |args: &[&str]| {
        let own = pl.at.in_git.then_some(cwd)?;
        git_out(own, args, &pl.time)
    };
    let branch = pl.at.branch.clone().filter(|_| pl.at.in_git);
    let head = git(&["rev-parse", "--short", "HEAD"]);
    let log = git(&["log", "--oneline", "-10"]);
    let stat = git(&["diff", "--stat"]);
    let status = git(&["status", "--porcelain=v1", "--untracked-files=normal"]);
    let dirty = status.map(|s| {
        let l = util::split(&s.b, b'\n').into_iter().map(|l| PStr {
            b: l.to_vec(),
            utf8: s.utf8,
        });
        l.filter(util::has_nonspace).count() as i64
    });
    let note = now_md(pl.at.toplevel.as_deref().unwrap_or(cwd));
    let queue = queue_line(rc, sid);
    let (chain, flagged) = old_chain(rc, cfg, pl);
    let mine = util::join(&[b"_", &sid[..sid.len().min(8)], b"_"]);
    let own = chain
        .iter()
        .position(|h| h.shadow && io::find(&h.name, &mine).is_some());
    let shown = |h: &Handoff| cat!(util::abbrev_text(&h.path), "\n", h.text());
    let earlier = match own {
        None => PStr::ascii("none"),
        Some(0) => {
            let path = util::abbrev_text(&chain[0].path);
            cat!(path, " (the previous handoff above)")
        }
        Some(i) => shown(&chain[i]),
    };
    let or_none = |t: &Option<PStr>| {
        let t = t.clone();
        t.unwrap_or_else(|| PStr::ascii("(not available)"))
    };
    let stat = match &stat {
        Some(s) if s.b.is_empty() => PStr::ascii("(no changes)"),
        s => or_none(s),
    };
    let mut repo = cat!("Repository: ", pl.repo);
    if !util::eq(&pl.repo, &pl.name) {
        let name = util::text(&pl.name.b);
        repo = cat!(repo, " (the folder ", name, ", as one path part)");
    }
    let prev = chain.first().map_or_else(|| PStr::ascii("none"), shown);
    let text = [
        cat!("Date: ", timefmt::iso(timefmt::now(), false)),
        repo,
        cat!("Ticket bucket: ", pl.ticket),
        cat!("$ git branch --show-current\n", or_none(&branch)),
        cat!("$ git rev-parse --short HEAD\n", or_none(&head)),
        cat!("$ git log --oneline -10\n", or_none(&log)),
        cat!("$ git diff --stat\n", stat),
        cat!(
            ".remember/now.md:\n",
            note.map_or_else(|| PStr::ascii("absent"), |n| util::text(&n))
        ),
        cat!("Queue list:\n", queue),
        cat!(
            "Previous handoff in this bucket (newest by file name):\n",
            prev
        ),
        cat!("This session's earlier handoff (Step 0): ", earlier),
    ];
    let opt = |t: Option<PStr>| t.map_or(Val::Null, Val::Str);
    let int = |n: i64| Val::Num(Num::Iv(n));
    let measured = timefmt::iso(timefmt::now(), false);
    jsonc::map(vec![
        ("text", Val::Str(join("\n\n", &text))),
        ("repo", Val::Str(pl.repo.clone())),
        ("ticket", Val::Str(pl.ticket.clone())),
        ("worktree", opt(pl.at.toplevel.as_deref().map(util::text))),
        ("branch", opt(branch)),
        ("head", opt(head)),
        ("dirty", dirty.map_or(Val::Null, int)),
        ("old_chain_flagged", int(flagged)),
        ("measured_at", jsonc::s(&measured)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_is_the_first_of_a_branch() {
        for (b, want) in [
            ("feat/ABC-12-x", Some("ABC-12")),
            ("AB-CD-3", Some("CD-3")),
            ("aBC-1", Some("BC-1")),
            ("A-", None),
            ("main", None),
            ("X1-2", None),
        ] {
            let got = ticket_of(b.as_bytes()).map(|p| String::from_utf8(p.b).unwrap());
            assert_eq!(got.as_deref(), want, "{b}");
        }
    }

    #[test]
    fn a_handoffs_front_is_read_as_the_perl_patterns_read_it() {
        let f = |t: &str| {
            let (kind, prev) = front(&PStr::ascii(t));
            (kind, prev.map(|p| String::from_utf8(p.b).unwrap()))
        };
        let v = |p: &str| (false, Some(p.to_string()));
        assert_eq!(f("---\nkind: x\n---\n"), (true, None));
        assert_eq!(f("---\nkind: x\n---"), (false, None));
        assert_eq!(f("---\n---\nkind: x\n---\n"), (true, None));
        assert_eq!(f("x\n---\nkind: x\n---\n"), (false, None));
        assert_eq!(f("---\r\na: b\r\nprevious_handoff: x\r\n---\r\n"), v("x"));
        assert_eq!(f("---\nprevious_handoff: \" a b \" \n---\n"), v(" a b "));
        assert_eq!(f("---\nprevious_handoff:\n---\n"), v(""));
        assert_eq!(f("---\nprevious_handoff: \"\n---\n"), v(""));
        assert_eq!(
            f("---\nprevious_handoff: a\"b\nprevious_handoff: c\"\n---\n"),
            v("c")
        );
    }
}
