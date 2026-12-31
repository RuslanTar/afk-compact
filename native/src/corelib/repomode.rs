//! repomode: the handoff-root mode of one worktree (plugin/helper/lib/repomode.pm, whose header gives
//! the rules), and rc::mode, which logs it.
//!
//! `repo`: the worktree's `<toplevel>/.claude/handoffs.json` is valid, the user's repo_roots accepts
//! this repository and `Roots::repo_check` passes; every other case is `private`, with the reason.
//! Nothing here writes under the repository.

use super::git::{self, Where};
use super::rc::RunCtx;
use super::roots::is_link;
use super::settings_rules;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// repomode.pm's $DECL.
pub const DECL: &str = ".claude/handoffs.json";
const DECL_MAX: usize = 4096;
/// repomode.pm's $DEFAULT_ROOT.
pub const DEFAULT_ROOT: &str = ".claude/handoffs";
const DECL_KEYS: [&str; 3] = ["version", "mode", "root"];
/// The lines of the `.gitignore` that `project init` writes in the export root.
pub const GITIGNORE_LINES: [&str; 5] = [".staging/", "compact/", "evidence/", "*.tmp-*", "*.lock"];
/// repomode.pm's $EXPORTS_MAX: how many names `exports` reads in all.
const EXPORTS_MAX: usize = 20_000;

/// repomode::gitignore_text.
pub fn gitignore_text() -> String {
    let head = "# Written once by the handoff plugin. Only published handoff exports belong in this folder.";
    format!("{head}\n{}\n", GITIGNORE_LINES.join("\n"))
}

/// repomode::declaration's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declaration {
    pub present: bool,
    pub valid: bool,
    /// The export root, relative to the toplevel; with `valid`.
    pub root: Option<Vec<u8>>,
    /// Why it is not valid.
    pub why: Option<&'static str>,
    /// Keys it should not have, sorted; None when the file was no object.
    pub unknown: Option<Vec<PStr>>,
}

/// repomode::declaration.
pub fn declaration(top: &[u8]) -> Declaration {
    let f = util::join(&[top, b"/", DECL.as_bytes()]);
    let Ok(m) = std::fs::symlink_metadata(fs::path(&f)) else {
        return Declaration::default();
    };
    let bad = |why| Declaration {
        present: true,
        why: Some(why),
        ..Declaration::default()
    };
    if !m.is_file() {
        return bad("not-a-file");
    }
    if m.len() > DECL_MAX as u64 {
        return bad("too-large");
    }
    let Some(raw) = fs::read_file(&f, Some(DECL_MAX)) else {
        return bad("unreadable");
    };
    let Ok(Val::Map(kv)) = jsonc::decode(&raw) else {
        return bad("not-json");
    };
    let mut unknown: Vec<PStr> = kv.iter().map(|(k, _)| k.clone()).collect();
    unknown.retain(|k| !DECL_KEYS.iter().any(|d| util::is(k, d)));
    unknown.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
    let j = Val::Map(kv);
    let says = |key: &str, word: &str| util::plain_at(&j, key).is_some_and(|v| util::is(&v, word));
    let default = jsonc::s(DEFAULT_ROOT);
    let root = util::plain(j.get("root").unwrap_or(&default)).filter(|r| valid_root(&r.b));
    let why = if !says("version", "1") {
        Some("version")
    } else if !says("mode", "repo") {
        Some("mode")
    } else if root.is_none() {
        Some("root")
    } else {
        None
    };
    Declaration {
        present: true,
        valid: why.is_none(),
        root: root.filter(|_| why.is_none()).map(|r| r.b),
        why,
        unknown: Some(unknown),
    }
}

/// repomode::valid_root: a relative path of 1 to 4 parts of `[A-Za-z0-9._-]`, none `.` or `..`, none
/// starting with `.git`, none `.planning`, in any letter case.
pub fn valid_root(r: &[u8]) -> bool {
    let part = |c: &[u8]| {
        !c.is_empty()
            && c.iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            && c != b"."
            && c != b".."
            && !c.get(..4).is_some_and(|h| h.eq_ignore_ascii_case(b".git"))
            && !c.eq_ignore_ascii_case(b".planning")
    };
    let parts: Vec<&[u8]> = r.split(|&b| b == b'/').collect();
    parts.len() <= 4 && parts.into_iter().all(part)
}

/// repomode::main_checkout: the folder that holds `.git` when the common dir is one.
pub fn main_checkout(common_dir: Option<&[u8]>) -> Option<Vec<u8>> {
    let mut cd = common_dir?;
    while let [rest @ .., b'/'] = cd {
        cd = rest;
    }
    (cd.ends_with(b"/.git") || cd.ends_with(b"/.git\n")).then(|| fs::dirname(cd))
}

/// repomode::dir_id: what a path names, as `dev:ino`; two spellings of one folder have one.
pub fn dir_id(p: &[u8]) -> Option<String> {
    if p.is_empty() { None } else { fs::dev_ino(p) }
}

/// repomode::same_dir: both name one existing folder, or are the same path.
pub fn same_dir(a: Option<&[u8]>, b: Option<&[u8]>) -> bool {
    let Some((a, b)) = a.zip(b) else {
        return false;
    };
    a == b || dir_id(a).is_some_and(|i| Some(i) == dir_id(b))
}

/// `\Agitdir:[ \t]*([^\r\n]+?)[ \t]*\r?(?:\n|\z)`; None also for a group that is all blanks, whose
/// folder is no git dir either way.
fn gitdir_of(txt: &[u8]) -> Option<&[u8]> {
    let line = txt
        .strip_prefix(b"gitdir:")?
        .split(|&c| c == b'\n')
        .next()?;
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    if line.contains(&b'\r') {
        return None;
    }
    let blank = |c: &u8| matches!(c, b' ' | b'\t');
    let from = line.iter().position(|c| !blank(c))?;
    let to = line.iter().rposition(|c| !blank(c))?;
    Some(&line[from..=to])
}

/// repomode::linked_worktree: is `top` a worktree that git itself made for this common dir? Its
/// `.git` is a plain file naming a folder in `<common_dir>/worktrees/`, whose `gitdir` names that
/// file back; so a folder that only points at an accepted clone does not borrow its acceptance.
pub fn linked_worktree(top: Option<&[u8]>, common_dir: Option<&[u8]>) -> bool {
    linked(top, common_dir).unwrap_or(false)
}

fn linked(top: Option<&[u8]>, common_dir: Option<&[u8]>) -> Option<bool> {
    let (top, cd) = top.zip(common_dir)?;
    let dotgit = util::join(&[top, b"/.git"]);
    if !std::fs::symlink_metadata(fs::path(&dotgit)).ok()?.is_file() {
        return None;
    }
    let real =
        |p: &[u8], base: &[u8]| fs::real_path(&fs::clean_path(&util::posix_form(p), Some(base))?);
    let adm = real(gitdir_of(&fs::read_file(&dotgit, Some(4096))?)?, top)?;
    if !fs::path(&adm).is_dir() {
        return None;
    }
    let trees = fs::clean_path(&util::join(&[cd, b"/worktrees"]), None);
    if !same_dir(Some(&fs::dirname(&adm)), trees.as_deref()) {
        return None;
    }
    let back = fs::read_file(&util::join(&[&adm, b"/gitdir"]), Some(4096))?;
    let back = util::trim_end(&PStr::bytes(&back)).b;
    if back.is_empty() {
        return None;
    }
    let (rb, rd) = (real(&back, &adm)?, fs::real_path(&dotgit)?);
    // one file under two spellings (a case-insensitive file system), not a hard link
    Some(rb == rd || (one_link(&dotgit) && same_dir(Some(&rb), Some(&rd))))
}

#[cfg(unix)]
fn one_link(p: &[u8]) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(fs::path(p)).is_ok_and(|m| m.nlink() == 1)
}

/// Windows: std gives no link count, so a hard link cannot be told and only equal paths count.
#[cfg(windows)]
fn one_link(_p: &[u8]) -> bool {
    false
}

/// repomode::gitignore_drift: the folder's `.gitignore` is there and lacks a generated line.
pub fn gitignore_drift(dir: &[u8]) -> bool {
    let f = util::join(&[dir, b"/.gitignore"]);
    if !fs::path(&f).is_file() {
        return false;
    }
    let raw = fs::read_file(&f, Some(65_536)).unwrap_or_default();
    let have: Vec<Vec<u8>> = raw
        .split(|&c| c == b'\n')
        .map(|l| util::trim_end(&PStr::bytes(l)).b)
        .collect();
    GITIGNORE_LINES
        .iter()
        .any(|l| !have.iter().any(|h| h == l.as_bytes()))
}

/// repomode::exports: how many export files (`*.md` below the topic folders) a root holds, over at
/// most 6 levels and 20,000 names.
pub fn exports(dir: &[u8]) -> usize {
    if !fs::path(dir).is_dir() || is_link(dir) {
        return 0;
    }
    let (mut n, mut seen) = (0, 0);
    let mut stack = vec![(dir.to_vec(), 0)];
    while seen < EXPORTS_MAX
        && let Some((d, depth)) = stack.pop()
    {
        let names = util::list_dir_max(&d, EXPORTS_MAX - seen);
        seen += names.len();
        for x in names.iter().filter(|x| !x.starts_with(b".")) {
            let p = util::join(&[&d, b"/", x]);
            let Ok(m) = std::fs::symlink_metadata(fs::path(&p)) else {
                continue;
            };
            if m.is_dir() {
                if depth < 6 {
                    stack.push((p, depth + 1));
                }
            } else if depth >= 1 && m.is_file() && is_md(x) {
                n += 1;
            }
        }
    }
    n
}

/// `/\.md$/`
fn is_md(name: &[u8]) -> bool {
    name.strip_suffix(b"\n").unwrap_or(name).ends_with(b".md")
}

/// repomode::decide's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mode {
    /// `repo`; else `private`.
    pub repo: bool,
    /// `accepted` with `repo`, else why it is private.
    pub reason: &'static str,
    pub declared: bool,
    pub accepted: bool,
    pub toplevel: Option<Vec<u8>>,
    pub main_checkout: Option<Vec<u8>>,
    pub decl: Option<Declaration>,
    pub root_rel: Option<Vec<u8>>,
    pub root_path: Option<Vec<u8>>,
    pub ignored: bool,
    pub gitignore_drift: bool,
    pub exports: usize,
    /// The private store lies inside this worktree.
    pub store_inside: bool,
    /// The entries of repo_roots that name no folder.
    pub stale: Vec<PStr>,
}

impl Mode {
    pub fn label(&self) -> &'static str {
        if self.repo { "repo" } else { "private" }
    }
}

/// Drops the kept answers, as a new call starts (the tests' lines).
pub fn forget() {
    CACHE.with_borrow_mut(HashMap::clear);
}

thread_local! {
    /// repomode.pm's %CACHE: one answer a folder for the whole call.
    static CACHE: RefCell<HashMap<Vec<u8>, Rc<Mode>>> = RefCell::new(HashMap::new());
}

/// repomode::decide with the run's settings; `known`: git::where's answer when the caller has it.
/// `fresh`: look again although this call has an answer.
pub fn decide(rc: &mut RunCtx, cwd: Option<&[u8]>, known: Option<&Where>, fresh: bool) -> Rc<Mode> {
    let cwd = fs::clean_path(cwd.unwrap_or(b"."), None).unwrap_or_default();
    if !fresh && let Some(m) = CACHE.with_borrow(|c| c.get(&cwd).cloned()) {
        return m;
    }
    let mut m = Mode::default();
    m.reason = look(rc, &cwd, known, &mut m);
    m.repo = m.reason == "accepted";
    let m = Rc::new(m);
    CACHE.with_borrow_mut(|c| c.insert(cwd, Rc::clone(&m)));
    m
}

/// Fills `r` and gives the reason.
fn look(rc: &mut RunCtx, cwd: &[u8], known: Option<&Where>, r: &mut Mode) -> &'static str {
    let t = rc.roots.time_left();
    if t < 50 {
        return "repo-root-unchecked";
    }
    let asked;
    let w = match known {
        Some(w) => w,
        None => {
            asked = git::where_is(&git::Host, Some(cwd), t as u64);
            &asked
        }
    };
    if w.unavailable {
        return "repo-git-unavailable";
    }
    if w.timeout {
        return "repo-root-unchecked";
    }
    let Some(top) = w.toplevel.clone().filter(|_| w.in_git) else {
        return "not-declared";
    };
    r.toplevel = Some(top.clone());
    r.main_checkout = main_checkout(w.common_dir.as_deref());
    let acc = settings_rules::repo_roots(rc.settings.value("repo_roots"));
    r.stale = acc.stale;
    // an entry matches by its real path or by the folder it names
    let ids: Vec<String> = acc.roots.iter().filter_map(|p| dir_id(p)).collect();
    let listed = |p: &Vec<u8>| acc.roots.contains(p) || dir_id(p).is_some_and(|i| ids.contains(&i));
    let real = |p: &[u8]| fs::real_path(p).unwrap_or_else(|| p.to_vec());
    let rtop = real(&top);
    let mut rmain = r.main_checkout.as_deref().map(real);
    // the main checkout counts only for a worktree git made for it
    if rmain.is_some()
        && !same_dir(rmain.as_deref(), Some(&rtop))
        && !linked_worktree(Some(&top), w.common_dir.as_deref())
    {
        rmain = None;
        r.main_checkout = None;
    }
    r.accepted = listed(&rtop) || rmain.as_ref().is_some_and(listed);
    if let Some(root) = rc.root() {
        let slash = |p: &[u8]| util::join(&[p, b"/"]);
        r.store_inside = slash(&real(root)).starts_with(&slash(&rtop));
    }
    let d = r.decl.insert(declaration(&top)).clone();
    r.declared = d.present;
    if !d.present {
        return "not-declared";
    }
    if let Some(u) = d.unknown.filter(|u| !u.is_empty())
        && rc.once("decl_unknown_keys")
    {
        let keys = u.into_iter().map(Val::Str).collect();
        rc.emit("decl_unknown_keys", vec![("keys", Val::Arr(keys))]);
    }
    let Some(rel) = d.root else {
        return "repo-decl-invalid";
    };
    let path = util::join(&[&top, b"/", &rel]);
    r.root_rel = Some(rel.clone());
    r.root_path = Some(path.clone());
    r.exports = exports(&path);
    if !r.accepted {
        return "not-accepted";
    }
    match rc.roots.repo_check(Some(&top), Some(&rel)) {
        Err(why) => return why,
        Ok(c) => r.ignored = c.ignored,
    }
    r.gitignore_drift = gitignore_drift(&path);
    let note = |rc: &mut RunCtx, on: bool, ev: &str| {
        if on && rc.once(ev) {
            rc.emit(ev, vec![("root", Val::Str(PStr::bytes(&rel)))]);
        }
    };
    note(rc, r.ignored, "repo_root_ignored");
    note(rc, r.gitignore_drift, "repo_gitignore_drift");
    "accepted"
}

/// rc::mode: the mode of cwd's worktree, decided once a call; the first call for each mode and reason
/// in a session logs `handoff_mode`.
pub fn mode(rc: &mut RunCtx, cwd: Option<&[u8]>) -> Rc<Mode> {
    let m = decide(rc, cwd, None, false);
    if rc.once(&format!("handoff_mode.{}.{}", m.label(), m.reason)) {
        rc.emit(
            "handoff_mode",
            vec![
                ("mode", jsonc::s(m.label())),
                ("reason", jsonc::s(m.reason)),
                ("declared", Val::Bool(m.declared)),
                ("accepted", Val::Bool(m.accepted)),
            ],
        );
    }
    m
}
