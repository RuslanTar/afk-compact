//! resume_waits: whether a compaction's resume block still waits for a turn
//! (plugin/helper/lib/resumeblock.pm waits, _record).

use super::nonce;
use super::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;

/// resumeblock::_record: a record of version 1.
pub fn record(path: &[u8]) -> Option<Val> {
    let raw = fs::read_file(path, Some(1024 * 1024))?;
    let j = jsonc::decode(&raw).ok().filter(util::is_hash)?;
    let v = j.get("v").and_then(util::scalar)?;
    util::is(&v, "1").then_some(j)
}

/// resumeblock::waits: no claim, and the mod's record of the nonce (resume-pending.json, or
/// resume-armed.json) is still pending.
pub fn waits(sid_dir: &[u8], nonce: &[u8]) -> bool {
    let at = |rest: &[u8]| util::join(&[sid_dir, b"/", rest]);
    if !nonce::valid(nonce) || fs::path(&at(&util::join(&[b"resume-claimed/", nonce]))).exists() {
        return false;
    }
    [&b"resume-pending.json"[..], b"resume-armed.json"]
        .into_iter()
        .any(|f| {
            let p = at(f);
            let plain = std::fs::symlink_metadata(fs::path(&p)).is_ok_and(|m| m.is_file());
            let j = plain.then(|| record(&p)).flatten();
            let is = |k: &str, want: &[u8]| {
                let v = j.as_ref().and_then(|j| j.get(k));
                v.and_then(util::scalar).is_some_and(|p| p.b == want)
            };
            is("state", b"pending") && is("nonce", nonce)
        })
}
