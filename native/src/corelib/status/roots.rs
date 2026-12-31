//! `status`: the refused roots, the old default folders, the handoff-root mode and the kept stashes.

use super::{Piece, glue, joined, plural};
use crate::corelib::disposable_legacy::disposable_legacy;
use crate::corelib::paths::{self, Moved};
use crate::corelib::rc::RunCtx;
use crate::corelib::repomode::{self, DEFAULT_ROOT};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::fs;

/// $KEPT_SHOW.
const KEPT_SHOW: usize = 10;

/// `<dir>/`, a root's own slash not doubled.
fn top(dir: &[u8]) -> Vec<u8> {
    if dir == b"/" {
        dir.to_vec()
    } else {
        [dir, b"/"].concat()
    }
}

/// Strictly inside the work tree (both real paths).
fn inside(real: &[u8], wt: &[u8]) -> bool {
    let t = top(wt);
    real.starts_with(&t) && real.len() > t.len()
}

/// `path` is `dir` or below it.
fn under(path: &[u8], dir: &[u8]) -> bool {
    [path, b"/"].concat().starts_with(&[dir, b"/"].concat())
}

fn set(keys: &[&str]) -> String {
    let what = if keys.len() > 1 {
        "folders"
    } else {
        "a folder"
    };
    format!(
        "set {} in /config to {what} outside any git work tree",
        keys.join(" and ")
    )
}

/// One folder to ignore in one work tree.
struct Fix {
    dir: Vec<u8>,
    wt: Vec<u8>,
    paths: Vec<PStr>,
    all: Vec<&'static str>,
    keys: Vec<&'static str>,
}

/// cmd/status.pl `root_lines` (its comment has the rules).
pub fn root_lines(rc: &RunCtx) -> Vec<PStr> {
    let mut out = Vec::new();
    let state = paths::state_default(&rc.ctx, Moved::Handoff)
        .map(|d| fs::dirname(&d))
        .filter(|s| s != b"/");
    let log_unset = rc.settings.bytes("log_dir").is_empty();
    let mut fixes: Vec<Fix> = Vec::new();
    for (key, path) in [
        ("handoff_root", &rc.paths.root),
        ("log_dir", &rc.paths.watch),
        ("disposable_root", &rc.paths.disposable),
    ] {
        if rc.root_ok(key) {
            continue;
        }
        let why = rc.root_reason(key).unwrap_or("");
        out.push(
            format!("root: {key} refused ({why}); copies and evidence under it are not written")
                .piece(),
        );
        let Some(at) = path.as_ref().filter(|_| why == "root-in-git") else {
            continue;
        };
        let Some(wt) = rc.roots.check_path(Some(at)).worktree else {
            continue;
        };
        let holds = |s: &&Vec<u8>| {
            under(at, s) && inside(&fs::real_path(s).unwrap_or_else(|| s.to_vec()), &wt)
        };
        let dir = state.as_ref().filter(holds).unwrap_or(at).clone();
        let n = match fixes.iter().position(|f| f.wt == wt && under(&dir, &f.dir)) {
            Some(n) => n,
            None => {
                fixes.push(Fix {
                    dir,
                    wt,
                    paths: Vec::new(),
                    all: Vec::new(),
                    keys: Vec::new(),
                });
                fixes.len() - 1
            }
        };
        let f = &mut fixes[n];
        f.paths.push(util::abbrev(at));
        f.all.push(key);
        if key != "log_dir" || !log_unset {
            f.keys.push(key);
        }
    }
    out.extend(fixes.iter().map(fix_line));
    out
}

fn fix_line(f: &Fix) -> PStr {
    let real = fs::real_path(&f.dir).unwrap_or_else(|| f.dir.clone());
    let head = glue(&[
        &"  in git, not ignored: ",
        &joined(", ", &f.paths),
        &" (work tree ",
        &home_form(&f.wt),
        &"); to fix, ",
    ]);
    if real == f.wt {
        let keys = if f.keys.is_empty() { &f.all } else { &f.keys };
        return glue(&[&head, &set(keys)]);
    }
    let t = top(&f.wt);
    let line = if inside(&real, &f.wt) {
        glue(&[
            &" (the line /",
            &util::text(&real[t.len()..]),
            &"/ in ",
            &home_form(&[&t[..], b".gitignore"].concat()),
            &")",
        ])
    } else {
        "".piece()
    };
    let or = if f.keys.is_empty() {
        String::new()
    } else {
        format!(", or {}", set(&f.keys))
    };
    glue(&[
        &head,
        &"ignore ",
        &util::abbrev(&f.dir),
        &"/ there",
        &line,
        &or,
    ])
}

/// cmd/status.pl `_home_form`: a real path with the real home folder written `~`.
fn home_form(p: &[u8]) -> PStr {
    if let Some(h) = fs::real_path(&fs::home()).filter(|h| !h.is_empty() && h != b"/") {
        if p == h {
            return "~".piece();
        }
        if let Some(rest) = p.strip_prefix(&[&h[..], b"/"].concat()[..]) {
            return glue(&[&"~/", &util::text(rest)]);
        }
    }
    util::abbrev(p)
}

/// The folders in a folder whose names do not start with a dot.
fn folders(dir: &[u8]) -> Vec<Vec<u8>> {
    let shown = util::list_dir(dir)
        .into_iter()
        .filter(|n| !n.starts_with(b"."));
    shown
        .map(|n| util::join(&[dir, b"/", &n]))
        .filter(|p| fs::path(p).is_dir())
        .collect()
}

/// cmd/status.pl `legacy_lines`: the old default folders while the new defaults are in use: read only, or
/// skipped by the root checks.
pub fn legacy_lines(rc: &RunCtx) -> Vec<PStr> {
    let mut out = Vec::new();
    let mut read = false;
    let mut say = |what: &str, dir: &[u8], rest: String| {
        out.push(glue(&[
            &format!("legacy {what} root "),
            &util::abbrev(dir),
            &rest,
        ]));
    };
    if let Some(l) = rc.legacy() {
        let n: usize = folders(l).iter().map(|repo| folders(repo).len()).sum();
        read = true;
        say(
            "handoff",
            l,
            format!(": read-only, {n} bucket{}", plural(n)),
        );
    } else if let (Some(l), Some(why)) = (&rc.paths.legacy, rc.legacy_refused()) {
        say("handoff", l, format!(": skipped ({why})"));
    }
    let old = disposable_legacy(rc);
    if let Some(d) = &old.path {
        let n = folders(d).len();
        read = true;
        say(
            "disposable",
            d,
            format!(": read-only, {n} folder{}", plural(n)),
        );
    } else if let (Some(d), Some(why)) = (&rc.paths.disposable_legacy, old.refused) {
        say("disposable", d, format!(": skipped ({why})"));
    }
    if read {
        out.push(
            "  migrate (user-run, above) lists what it would copy into the new folders; --apply copies; nothing is deleted"
                .piece(),
        );
    }
    out
}

/// cmd/status.pl `mode_lines`: the handoff-root mode of the folder's worktree, how to accept a repository
/// that asks for repo mode, and what is off about its export root.
pub fn mode_lines(rc: &mut RunCtx, cwd: Option<&[u8]>) -> Vec<PStr> {
    let m = repomode::mode(rc, cwd);
    let mut l = vec![format!("handoff mode: {} ({})", m.label(), m.reason).piece()];
    let declared = m.decl.as_ref().and_then(|d| d.root.as_deref());
    let root = m.root_rel.as_deref().or(declared);
    let root = util::text(root.unwrap_or(DEFAULT_ROOT.as_bytes()));
    if m.declared && !m.accepted {
        let top = m.main_checkout.as_deref().or(m.toplevel.as_deref());
        l.push(glue(&[
            &"  this repository asks for repo mode; to accept it, add ",
            &util::text(top.unwrap_or(b"")),
            &" to repo_roots in /config (or in your settings file by hand)",
        ]));
    }
    if m.ignored {
        l.push(glue(&[
            &"  exports in ",
            &root,
            &" are git-ignored; they will not be committed",
        ]));
    }
    if m.gitignore_drift {
        l.push(glue(&[
            &"  ",
            &root,
            &"/.gitignore lacks the generated lines; the plugin never edits it",
        ]));
    }
    if m.declared && m.root_rel.is_some() {
        let n = format!("  exports in this worktree: {} under ", m.exports);
        l.push(glue(&[&n, &root]));
    }
    if m.declared && m.store_inside {
        l.push(
            "handoff_root must stay outside the repository; repo mode only exports into it".piece(),
        );
    }
    let stale = m.stale.iter().map(crate::rx::text);
    l.extend(stale.map(|s| glue(&[&"  repo_roots: stale entry ", &s, &" (not a folder)"])));
    l
}

/// cmd/status.pl `kept_lines`: the stashes kept after a real copy mismatch, in every session folder.
pub fn kept_lines(rc: &RunCtx) -> Vec<PStr> {
    let Some(w) = rc.watch() else {
        return Vec::new();
    };
    let mut kept: Vec<Vec<u8>> = Vec::new();
    for s in util::list_dir(w) {
        let dir = util::join(&[w, b"/", &s, b"/pending"]);
        if s.starts_with(b".") || !fs::path(&dir).is_dir() {
            continue;
        }
        let mine =
            |n: &Vec<u8>| n.ends_with(b".post.mismatch.md") || n.ends_with(b".mod.mismatch.md");
        let names = util::list_dir(&dir).into_iter().filter(mine);
        kept.extend(names.map(|n| util::join(&[&dir, b"/", &n])));
    }
    if kept.is_empty() {
        return Vec::new();
    }
    kept.sort();
    let mut l = vec![
        format!(
            "kept mismatch stashes: {} (redacted; the plugin never deletes them)",
            kept.len()
        )
        .piece(),
    ];
    let shown = kept.iter().take(KEPT_SHOW);
    l.extend(shown.map(|p| glue(&[&"  ", &util::abbrev(p)])));
    if kept.len() > KEPT_SHOW {
        l.push(format!("  (+{} more)", kept.len() - KEPT_SHOW).piece());
    }
    l
}
