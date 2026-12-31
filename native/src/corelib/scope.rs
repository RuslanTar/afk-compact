//! scope: how many main boundary rows are accounted for (plugin/helper/lib/scope.pm stored_count,
//! set_count). `prove`, the hooks' scope proof, is not here.

use super::rc::RunCtx;
use super::util;
use crate::lock::Owner;
use crate::plat::fs;

fn path(sid_dir: &[u8]) -> Vec<u8> {
    util::join(&[sid_dir, b"/boundaries.count"])
}

/// scope::stored_count: the first number in `boundaries.count`, else 0.
pub fn stored_count(sid_dir: &[u8]) -> f64 {
    let raw = fs::read_file(&path(sid_dir), None).unwrap_or_default();
    let from = raw.iter().position(u8::is_ascii_digit);
    from.map_or(0.0, |i| crate::lock::perl_numify(util::digits(&raw[i..]).0))
}

/// scope::set_count, under seq.lock. A lock or a file that cannot be had changes nothing.
pub fn set_count(rc: &mut RunCtx, sid_dir: &[u8], count: usize, owner: &Owner) {
    let lock = util::join(&[sid_dir, b"/seq.lock"]);
    let _ = rc.with_lock(&lock, owner, 5000, |_| {
        util::write_atomic(&path(sid_dir), format!("{count}\n").as_bytes(), 0o600)
    });
}
