//! workfacts: the working tree's facts for begin, publish and `measure <handoff>`
//! (plugin/helper/lib/skills/gitfacts.pm `where` whole, `facts` and the functions after it).

use super::gitfacts::{self, line};
use super::perl::S;
use super::sutil::{self, abs_or, glue};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::fs;

/// skills::gitfacts::where: the repository a folder is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Where {
    pub in_git: bool,
    /// The repository's folder name; outside git, the folder's.
    pub repo: PStr,
    pub worktree: Option<PStr>,
    pub common_dir: Option<PStr>,
}

fn ask(cwd: &PStr, args: &[&str]) -> Option<PStr> {
    line(gitfacts::git(&cwd.b, args)).map(|l| l.0)
}

/// A path git printed, in this platform's form.
fn ask_path(cwd: &PStr, args: &[&str]) -> Option<PStr> {
    ask(cwd, args).map(|p| PStr {
        b: util::posix_form(&p.b),
        utf8: p.utf8,
    })
}

/// skills::gitfacts::where.
pub fn where_is(cwd: &PStr) -> Where {
    let Some(top) = ask_path(cwd, &["rev-parse", "--show-toplevel"]) else {
        return Where {
            in_git: false,
            repo: sutil::basename(&abs_or(cwd)),
            worktree: None,
            common_dir: None,
        };
    };
    let dir = "--git-common-dir";
    let common = ask_path(cwd, &["rev-parse", "--path-format=absolute", dir]);
    let common = common.unwrap_or_else(|| {
        let c = ask_path(cwd, &["rev-parse", dir]);
        let c = c.unwrap_or_else(|| PStr::ascii(".git"));
        if util::is_abs(&c.b) {
            c
        } else {
            glue(&[&top, &"/", &c])
        }
    });
    let common = abs_or(&common);
    Where {
        in_git: true,
        repo: sutil::basename(&sutil::dirname(&common)),
        worktree: Some(top),
        common_dir: Some(common),
    }
}

/// skills::gitfacts::facts beyond `where`, for a folder in git.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub branch: Option<PStr>,
    pub head: Option<PStr>,
    pub head_full: Option<PStr>,
    /// `git status` answered.
    pub measured: bool,
    /// Its first 20 lines, and how many there are.
    pub porcelain: Vec<PStr>,
    pub dirty_count: usize,
    pub behind: Option<i64>,
    pub ahead: Option<i64>,
    /// `merge`, `rebase`, `cherry-pick`, `revert`.
    pub in_progress: Vec<&'static str>,
}

/// skills::gitfacts::facts: None for the second outside git.
pub fn facts(cwd: &PStr) -> (Where, Option<Work>) {
    let w = where_is(cwd);
    let Some(top) = w.worktree.clone() else {
        return (w, None);
    };
    // in Perl's order: a commit made meanwhile is seen by the later ones alone
    let branch = ask(&top, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let head = ask(&top, &["rev-parse", "--short", "HEAD"]);
    let head_full = ask(&top, &["rev-parse", "HEAD"]);
    let st = gitfacts::git(&top.b, &["status", "--porcelain"]);
    let lines = st.as_ref().map_or(Vec::new(), S::lines);
    let lines: Vec<PStr> = lines
        .into_iter()
        .filter(|l| !l.is_empty())
        .map(|l| l.0)
        .collect();
    let counts = ask(
        &top,
        &["rev-list", "--left-right", "--count", "@{upstream}...HEAD"],
    );
    let counts = counts.map(S);
    let counts = counts
        .as_ref()
        .and_then(|c| c.cap(r"\A(\d+)\s+(\d+)\z", ""));
    let gd = ask_path(&top, &["rev-parse", "--path-format=absolute", "--git-dir"]);
    let gd = gd.unwrap_or_else(|| glue(&[&top, &"/.git"]));
    let there = |n: &str| sutil::exists(&glue(&[&gd, &"/", &n]));
    let folder = |n: &str| sutil::is_dir(&glue(&[&gd, &"/", &n]));
    let states = [
        ("merge", there("MERGE_HEAD")),
        ("rebase", folder("rebase-merge") || folder("rebase-apply")),
        ("cherry-pick", there("CHERRY_PICK_HEAD")),
        ("revert", there("REVERT_HEAD")),
    ];
    let work = Work {
        branch,
        head,
        head_full,
        measured: st.is_some(),
        dirty_count: lines.len(),
        porcelain: lines.into_iter().take(20).collect(),
        behind: counts.as_ref().map(|c| c.s(1).num()),
        ahead: counts.as_ref().map(|c| c.s(2).num()),
        in_progress: states
            .iter()
            .filter(|(_, on)| *on)
            .map(|(n, _)| *n)
            .collect(),
    };
    (w, Some(work))
}

/// skills::gitfacts::work_hash: a hash of the work tree's changes and of its untracked files; None when
/// git does not answer. A diff over 4 MiB is hashed as far as it was read, as in Perl.
pub fn work_hash(top: &PStr) -> Option<String> {
    const MAX: u64 = 10 * 1024 * 1024;
    let d = gitfacts::git(&top.b, &["diff", "HEAD", "--binary"])?;
    let u = gitfacts::git(
        &top.b,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    )?;
    let mut acc = S::from(format!("diff:{}\n", sutil::sha256_hex(&d.0)));
    let mut files: Vec<S> = u.fields(0);
    files.retain(|f| !f.is_empty());
    files.sort();
    for f in files {
        let p = glue(&[top, &"/", &f.0]);
        let m = std::fs::metadata(fs::path(&p.b)).ok();
        let small = m.as_ref().filter(|m| m.is_file() && m.len() <= MAX);
        let h = match (small, &m) {
            (Some(_), _) => super::stamps::sha256_file(&p).unwrap_or_else(|| "unreadable".into()),
            (None, m) => format!("size:{}", m.as_ref().map_or(0, |m| m.len())),
        };
        acc.push(&f);
        acc.add(&format!("\t{h}\n"));
    }
    Some(sutil::sha256_hex(&acc.0))
}

/// skills::gitfacts::rev_ok: a commit id or HEAD, never an option.
pub fn rev_ok(r: &PStr) -> bool {
    let id = (7..=64).contains(&r.b.len()) && r.b.iter().all(u8::is_ascii_hexdigit);
    id || r.b == b"HEAD"
}

/// One commit.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub hash: PStr,
    pub short: Option<PStr>,
    pub author: Option<PStr>,
    pub ctime: Option<PStr>,
}

/// skills::gitfacts::commits_since: the commits of `<base>..HEAD`, `max` (Perl's default 200) at most.
pub fn commits_since(top: &PStr, base: &PStr, max: usize) -> Option<Vec<Commit>> {
    if !rev_ok(base) {
        return None;
    }
    let count = format!("--max-count={max}");
    let range = format!("{}..HEAD", String::from_utf8_lossy(&base.b));
    let args = ["log", &count, "--format=%H%x09%h%x09%an%x09%ct", &range];
    let out = gitfacts::git(&top.b, &args)?;
    let commit = |l: &S| {
        let mut f = l.fields(b'\t').into_iter().map(|f| f.0);
        Some(Commit {
            hash: f.next().filter(|h| !h.b.is_empty() && h.b != b"0")?,
            short: f.next(),
            author: f.next(),
            ctime: f.next(),
        })
    };
    Some(out.lines().iter().filter_map(commit).collect())
}

/// skills::gitfacts::is_ancestor.
pub fn is_ancestor(top: &PStr, a: &PStr, b: &PStr) -> bool {
    let word = |p: &PStr| String::from_utf8_lossy(&p.b).into_owned();
    rev_ok(a)
        && rev_ok(b)
        && gitfacts::git(&top.b, &["merge-base", "--is-ancestor", &word(a), &word(b)]).is_some()
}

/// skills::gitfacts::worktrees: the work trees of a repository.
pub fn worktrees(top: &PStr) -> Vec<PStr> {
    let out = gitfacts::git(&top.b, &["worktree", "list", "--porcelain"]);
    let lines = out.as_ref().map_or(Vec::new(), S::lines);
    let one = |l: &S| {
        let p = l.cap(r"\Aworktree (.+)\z", "")?.s(1).0;
        Some(PStr {
            b: util::posix_form(&p.b),
            utf8: p.utf8,
        })
    };
    lines.iter().filter_map(one).collect()
}
