//! disposable_legacy: rc.pm's old default disposable root (~/.claude/trash-staging while
//! disposable_root is the default): read, never written, and only when the root checks take it.
//! `status`, `migrate` and `prune` ask for it. A file of its own beside rc.rs.

use super::rc::RunCtx;

/// rc::disposable_legacy and rc::disposable_legacy_refused.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Old {
    /// The folder, when it is there and may be read.
    pub path: Option<Vec<u8>>,
    /// Why a folder that is there is skipped.
    pub refused: Option<&'static str>,
}

/// The check runs at the first call; `Roots` keeps its answer for the next.
pub fn disposable_legacy(rc: &RunCtx) -> Old {
    let Some(path) = &rc.paths.disposable_legacy else {
        return Old::default();
    };
    let c = rc.roots.check_path(Some(path));
    Old {
        path: c.ok.then(|| path.clone()),
        refused: c.reason,
    }
}
