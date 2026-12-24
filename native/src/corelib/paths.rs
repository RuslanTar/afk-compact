//! paths: where things live (plugin/helper/lib/paths.pm, whose header gives the reasons for the
//! state folder). `paths::follow` and `sid_dir` are not here: no slice A command calls the first,
//! and the second is `<watch>/<sid>`.
//!
//! The settings come resolved (`settings_read::Resolved`); Perl also takes a plain hash of values,
//! which no slice A command passes. On Windows a path is absolute by W-PATH-3's rule
//! (`plat::is_absolute`), XDG_STATE_HOME's value too.

use super::ctx::Ctx;
use super::settings::Source;
use super::settings_read::Resolved;
use super::util;
use crate::jsonc::PStr;
use crate::plat::fs;

/// Stands for the plugin's name in a fallback default.
pub const NAME_TOKEN: &str = "<plugin>";

/// The two settings whose default moved out of ~/.claude (%MOVED).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    Handoff,
    Disposable,
}

impl Moved {
    pub fn key(self) -> &'static str {
        match self {
            Moved::Handoff => "handoff_root",
            Moved::Disposable => "disposable_root",
        }
    }

    /// The default when the manifest has none.
    pub fn fallback(self) -> &'static str {
        match self {
            Moved::Handoff => "~/.local/state/<plugin>/handoffs",
            Moved::Disposable => "~/.local/state/<plugin>/disposable",
        }
    }

    /// The default before 0.1.2: read, never written.
    pub fn legacy(self) -> &'static str {
        match self {
            Moved::Handoff => "~/.claude/handoffs",
            Moved::Disposable => "~/.claude/trash-staging",
        }
    }
}

/// The roots that have no absolute form in this platform (`util::root_form`): refused as
/// root-invalid with no git call (roots.rs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Invalid {
    pub handoff_root: bool,
    pub log_dir: bool,
    pub disposable_root: bool,
}

/// paths::for's answer. A root is None when its setting reads as an empty path (`~` with an
/// empty HOME).
#[derive(Clone, Debug, PartialEq)]
pub struct Paths {
    pub root: Option<Vec<u8>>,
    pub watch: Option<Vec<u8>>,
    pub disposable: Option<Vec<u8>>,
    pub watch_default: Vec<u8>,
    pub invalid: Invalid,
    pub from_default: bool,
    pub legacy: Option<Vec<u8>>,
    pub disposable_from_default: bool,
    pub disposable_legacy: Option<Vec<u8>>,
    /// (old default, root) of each root that comes from its default.
    pub moved: Vec<(Vec<u8>, Vec<u8>)>,
}

/// paths::for.
pub fn for_settings(ctx: &Ctx, s: &Resolved) -> Paths {
    // the path, and whether it has no absolute form (then it is read against the current folder,
    // so a caller that prints it has a path; nothing is written there)
    let form = |key: &str| -> (Option<Vec<u8>>, bool) {
        let raw = s.bytes(key);
        if raw.is_empty() {
            return (None, false);
        }
        match util::root_form(&raw) {
            Some(f) => (fs::clean_path(&f, None), false),
            None => (Some(fs::clean_path(&raw, None).unwrap_or(raw)), true),
        }
    };
    let default = |m: Moved| state_default(ctx, m).unwrap_or_default();
    let mut invalid = Invalid::default();

    let (given, bad) = form("handoff_root");
    let is_def = from_default(ctx, s, given.as_deref(), Moved::Handoff);
    invalid.handoff_root = bad && !is_def;
    let root = if is_def {
        Some(default(Moved::Handoff))
    } else {
        given
    };
    let (log, bad) = form("log_dir");
    let watch = if s.bytes("log_dir").is_empty() {
        // unset, log_dir follows handoff_root, an invalid one too
        invalid.log_dir = invalid.handoff_root;
        Some(util::join(&[root.as_deref().unwrap_or(b""), b"/.watch"]))
    } else {
        invalid.log_dir = bad;
        log
    };
    let (given, bad) = form("disposable_root");
    let d_def = from_default(ctx, s, given.as_deref(), Moved::Disposable);
    invalid.disposable_root = bad && !d_def;
    let disposable = if d_def {
        Some(default(Moved::Disposable))
    } else {
        given
    };
    let on = |yes: bool, m: Moved, p: &Option<Vec<u8>>| {
        p.as_deref()
            .filter(|_| yes)
            .map(|p| (legacy(p, m), moved(p, m)))
            .unwrap_or_default()
    };
    let (legacy, m1) = on(is_def, Moved::Handoff, &root);
    let (disposable_legacy, m2) = on(d_def, Moved::Disposable, &disposable);
    Paths {
        root,
        watch,
        disposable,
        watch_default: util::join(&[&default(Moved::Handoff), b"/.watch"]),
        invalid,
        from_default: is_def,
        legacy,
        disposable_from_default: d_def,
        disposable_legacy,
        moved: m1.into_iter().chain(m2).collect(),
    }
}

/// paths::default_root: the manifest's default for the key, else the fallback (unexpanded).
pub fn default_root(ctx: &Ctx, m: Moved) -> Vec<u8> {
    ctx.default_of(m.key())
        .and_then(util::plain)
        .filter(|d| !d.b.is_empty())
        .unwrap_or_else(|| named(ctx, m.fallback()))
        .b
}

/// paths::state_default: the default root, expanded and clean; under $XDG_STATE_HOME when that is
/// an absolute path and the default lies under ~/.local/state. None only on Windows, when there is
/// no home folder.
pub fn state_default(ctx: &Ctx, m: Moved) -> Option<Vec<u8>> {
    let d = default_root(ctx, m);
    let below = d
        .strip_prefix(b"~/.local/state")
        .filter(|r| r.len() > 1 && r.starts_with(b"/"));
    if let Some(below) = below
        && let Some(x) = util::env("XDG_STATE_HOME").filter(|x| util::is_abs(x))
    {
        return fs::clean_path(&[x.as_slice(), below].concat(), None);
    }
    fs::clean_path(&d, None)
}

/// paths::from_default: the key comes from the default: unset in every source, or a value equal
/// to the default as written or as state_default reads it (a plugin load passes the manifest's
/// defaults as values).
pub fn from_default(ctx: &Ctx, s: &Resolved, given: Option<&[u8]>, m: Moved) -> bool {
    if s.source(m.key()) == Source::Default {
        return true;
    }
    let Some(given) = given else { return false };
    let as_written = fs::clean_path(&default_root(ctx, m), None);
    [as_written, state_default(ctx, m)]
        .into_iter()
        .flatten()
        .any(|d| d == given)
}

/// paths::named: `<plugin>` in a fallback default is the plugin's name.
pub fn named(ctx: &Ctx, v: &str) -> PStr {
    let mut out = PStr::ascii("");
    for (i, part) in v.split(NAME_TOKEN).enumerate() {
        if i > 0 {
            out = util::cat(&[&out, &ctx.brand]);
        }
        out = util::cat(&[&out, &PStr::ascii(part)]);
    }
    out
}

/// paths::legacy: the old default folder, when it is there and is not the root itself.
pub fn legacy(root: &[u8], m: Moved) -> Option<Vec<u8>> {
    let l = fs::clean_path(m.legacy().as_bytes(), None)?;
    if l == root || !fs::path(&l).is_dir() {
        return None;
    }
    match (fs::real_path(&l), fs::real_path(root)) {
        (Some(a), Some(b)) if a == b => None,
        _ => Some(l),
    }
}

/// paths::_moved: (old default, root), whether or not the old folder is still there; None when it
/// is the root itself.
fn moved(root: &[u8], m: Moved) -> Option<(Vec<u8>, Vec<u8>)> {
    let l = fs::clean_path(m.legacy().as_bytes(), None)?;
    (l != root).then(|| (l, root.to_vec()))
}
