//! roots: which store roots are unsafe to write under (plugin/helper/lib/roots.pm, whose header and
//! `_ignored` comment give the rules and their reasons). `Roots::repo_check` is
//! the check of a repository's export root.
//!
//! - no absolute path (paths.rs `invalid`): root-invalid, no git call;
//! - inside a `.planning/` folder: root-in-planning;
//! - inside a git work tree and not ignored: root-in-git, with the work tree;
//! - inside one and ignored: ok, `ignored`;
//! - no time left to ask git: root-unchecked.
//!
//! The file system and git are asked through [`Disk`] and `git::Git`, so `__test w_root_check`
//! runs the Windows rules on any OS, with git's answer canned.

use super::git::{self, Forms, Git, Ignored};
use super::paths::Paths;
use crate::plat::{self, OsKind, fs};
use std::cell::RefCell;
use std::collections::HashMap;

/// What a root check asks the file system.
pub trait Disk {
    fn os(&self) -> OsKind;
    /// util::clean_path.
    fn clean(&self, p: &[u8]) -> Option<Vec<u8>>;
    /// util::real_path.
    fn real(&self, p: &[u8]) -> Option<Vec<u8>>;
    /// Perl's `-e`: a link's target.
    fn exists(&self, p: &[u8]) -> bool;
    /// Perl's `-d`.
    fn is_dir(&self, p: &[u8]) -> bool;
}

/// This machine's.
pub struct Host;

impl Disk for Host {
    fn os(&self) -> OsKind {
        OsKind::HOST
    }
    fn clean(&self, p: &[u8]) -> Option<Vec<u8>> {
        fs::clean_path(p, None)
    }
    fn real(&self, p: &[u8]) -> Option<Vec<u8>> {
        fs::real_path(p)
    }
    fn exists(&self, p: &[u8]) -> bool {
        fs::path(p).exists()
    }
    fn is_dir(&self, p: &[u8]) -> bool {
        fs::path(p).is_dir()
    }
}

/// check_path's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    pub ok: bool,
    /// Set exactly when not ok.
    pub reason: Option<&'static str>,
    pub ignored: bool,
    /// The work tree the root is in (real path): with `ignored`, and with root-in-git.
    pub worktree: Option<Vec<u8>>,
}

impl Check {
    pub fn refused(reason: &'static str) -> Check {
        Check {
            reason: Some(reason),
            ..Check::default()
        }
    }
}

/// roots::check's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checks {
    pub handoff_root: Check,
    /// The effective watch folder.
    pub log_dir: Check,
    pub disposable_root: Check,
}

/// repo_check's answer: a refusal's reason, or the root's path and whether git ignores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoRoot {
    pub path: Vec<u8>,
    pub ignored: bool,
}

/// The root checks of one run. Each path is checked once and its answer kept, as Perl's %CACHE
/// does for the process, so one `Roots` serves the whole command.
pub struct Roots<'a> {
    disk: &'a dyn Disk,
    git: &'a dyn Git,
    /// roots.pm's $DEADLINE, in `timefmt::clock_ms` time: one for all of a hook's root checks.
    pub deadline: Option<i64>,
    cache: RefCell<HashMap<Vec<u8>, Check>>,
}

impl<'a> Roots<'a> {
    /// This machine's disk and git, no deadline.
    pub fn host() -> Roots<'static> {
        Roots::new(&Host, &git::Whole)
    }

    pub fn new(disk: &'a dyn Disk, git: &'a dyn Git) -> Roots<'a> {
        Roots {
            disk,
            git,
            deadline: None,
            cache: RefCell::new(HashMap::new()),
        }
    }

    /// roots::check over the effective paths.
    pub fn check(&self, p: &Paths) -> Checks {
        let c = |invalid: bool, path: Option<&[u8]>| {
            if invalid {
                Check::refused("root-invalid")
            } else {
                self.check_path(path)
            }
        };
        Checks {
            handoff_root: c(p.invalid.handoff_root, p.root.as_deref()),
            log_dir: c(p.invalid.log_dir, p.watch.as_deref()),
            disposable_root: c(p.invalid.disposable_root, p.disposable.as_deref()),
        }
    }

    /// roots::check_path.
    pub fn check_path(&self, path: Option<&[u8]>) -> Check {
        let Some(path) = path.filter(|p| !p.is_empty()) else {
            return Check::refused("root-unset");
        };
        if let Some(c) = self.cache.borrow().get(path) {
            return c.clone();
        }
        let r = self.look(path);
        self.cache.borrow_mut().insert(path.to_vec(), r.clone());
        r
    }

    fn look(&self, path: &[u8]) -> Check {
        // clean_path gives none only on Windows, for a path that names no place there
        let Some(clean) = self.disk.clean(path) else {
            return Check::refused("root-invalid");
        };
        let real = self.disk.real(&clean).unwrap_or(clean);
        // letter case ignored: on a case-insensitive file system .Planning is .planning
        if real
            .split(|&c| c == b'/')
            .any(|p| p.eq_ignore_ascii_case(b".planning"))
        {
            return Check::refused("root-in-planning");
        }
        let Some(wt) = self.worktree_of(&real) else {
            return Check {
                ok: true,
                ..Check::default()
            };
        };
        match self.ignored(&wt, &real) {
            Ignored::TimedOut => Check::refused("root-unchecked"),
            Ignored::Yes => Check {
                ok: true,
                ignored: true,
                worktree: Some(wt),
                reason: None,
            },
            Ignored::No | Ignored::Unknown => Check {
                worktree: Some(wt),
                ..Check::refused("root-in-git")
            },
        }
    }

    /// roots::_worktree_of: the nearest folder up from the path that holds `.git`.
    fn worktree_of(&self, path: &[u8]) -> Option<Vec<u8>> {
        let os = self.disk.os();
        let mut p = self.disk.real(path)?;
        loop {
            if self.disk.exists(&under(&p, b".git")) {
                return Some(p);
            }
            if plat::is_root(&p, os) {
                return None;
            }
            p = plat::parent(&p, os);
        }
    }

    /// roots::_time_left, in ms: at most 2,000.
    pub fn time_left(&self) -> i64 {
        match self.deadline {
            Some(d) => (d - crate::timefmt::clock_ms()).min(2000),
            None => 2000,
        }
    }

    /// roots::repo_check: may a repository's exports go to `<toplevel>/<root>`? The checks in Perl's
    /// order: inside the toplevel's real path, no link from the toplevel down, no part `.git` or
    /// `.planning`, no nested repository, then git's ignore test under the hook's deadline.
    pub fn repo_check(
        &self,
        top: Option<&[u8]>,
        root: Option<&[u8]>,
    ) -> Result<RepoRoot, &'static str> {
        const ESCAPE: &str = "repo-root-escape";
        let given = |p: Option<&'_ [u8]>| p.filter(|p| !p.is_empty()).map(<[u8]>::to_vec);
        let top = given(top).ok_or(ESCAPE)?;
        let root = given(root).ok_or(ESCAPE)?;
        let rtop = self.disk.real(&top).ok_or(ESCAPE)?;
        if root.starts_with(b"/") || plat::is_absolute(&root, self.disk.os()) {
            return Err(ESCAPE);
        }
        let parts: Vec<&[u8]> = root
            .split(|&c| c == b'/')
            .filter(|p| !p.is_empty() && *p != b".")
            .collect();
        if parts.is_empty() || parts.contains(&&b".."[..]) {
            return Err(ESCAPE);
        }
        let mut p = rtop.clone();
        let mut inside = rtop;
        inside.push(b'/');
        for c in parts {
            // letter case ignored: on a case-insensitive file system .GIT is the .git folder
            if c.get(..4).is_some_and(|h| h.eq_ignore_ascii_case(b".git")) {
                return Err("repo-root-in-git-dir");
            }
            if c.eq_ignore_ascii_case(b".planning") {
                return Err("repo-root-in-planning");
            }
            p.push(b'/');
            p.extend_from_slice(c);
            let link = is_link(&p);
            if !link && !self.disk.exists(&p) {
                continue;
            }
            if link {
                return Err("repo-root-symlink");
            }
            let mut real = self.disk.real(&p).unwrap_or_else(|| p.clone());
            real.push(b'/');
            if !real.starts_with(&inside) {
                return Err(ESCAPE);
            }
            let git = [&p[..], b"/.git"].concat();
            if self.disk.is_dir(&p) && (self.disk.exists(&git) || is_link(&git)) {
                return Err("repo-root-nested");
            }
        }
        let t = self.time_left();
        if t < 50 {
            return Err("repo-root-unchecked");
        }
        // the slash at the end says "a folder", so a folder pattern matches a root not made yet
        let asked = [&p[..], b"/"].concat();
        let top = &inside[..inside.len() - 1];
        let ignored = match git::check_ignore(self.git, top, &asked, t as u64) {
            Ignored::TimedOut => return Err("repo-root-unchecked"),
            Ignored::Unknown if !self.git.available() => return Err("repo-git-unavailable"),
            i => i == Ignored::Yes,
        };
        Ok(RepoRoot { path: p, ignored })
    }

    /// roots::_ignored: is the root ignored, so that nothing written under it shows in git? One
    /// git call at most.
    fn ignored(&self, wt: &[u8], real: &[u8]) -> Ignored {
        let t = self.time_left();
        if t < 50 {
            return Ignored::TimedOut;
        }
        let t = t as u64;
        if self.disk.is_dir(real) {
            return git::check_ignore(self.git, wt, real, t);
        }
        let top = under(wt, b"");
        let Some(rel) = real.strip_prefix(top.as_slice()).filter(|r| !r.is_empty()) else {
            return Ignored::Unknown;
        };
        if !nfc_stable(rel) {
            return git::check_ignore(self.git, wt, real, t);
        }
        let as_written = [b"./", rel].concat();
        let as_folder = [b"./", rel, b"/"].concat();
        match git::check_ignore_forms(self.git, wt, &[as_written, as_folder], t) {
            Forms::TimedOut => Ignored::TimedOut,
            Forms::Unknown => Ignored::Unknown,
            Forms::Answers(a) => {
                let (written, folder) = (&a[0], &a[1]);
                match folder {
                    None => Ignored::No,
                    Some(m) if m.ends_with(b"/") || written.as_ref() == Some(m) => Ignored::Yes,
                    Some(_) => Ignored::No,
                }
            }
        }
    }
}

/// Perl's `-l`.
pub fn is_link(p: &[u8]) -> bool {
    std::fs::symlink_metadata(fs::path(p)).is_ok_and(|m| m.file_type().is_symlink())
}

/// `<dir>/<name>`, the slash not doubled after a root.
fn under(dir: &[u8], name: &[u8]) -> Vec<u8> {
    let mut p = dir.to_vec();
    if !p.ends_with(b"/") {
        p.push(b'/');
    }
    p.extend_from_slice(name);
    p
}

/// roots.pm's byte pattern of a path that NFC leaves as it is: ASCII, U+00A0 to U+017F, and
/// Cyrillic but its combining marks (U+0483 to U+0489).
fn nfc_stable(rel: &[u8]) -> bool {
    let mut b = rel;
    loop {
        b = match b {
            [] => return true,
            [0..=0x7f, rest @ ..]
            | [0xc2, 0xa0..=0xbf, rest @ ..]
            | [0xc3..=0xc5 | 0xd0 | 0xd1 | 0xd3, 0x80..=0xbf, rest @ ..]
            | [0xd2, 0x80..=0x82 | 0x8a..=0xbf, rest @ ..] => rest,
            _ => return false,
        };
    }
}
