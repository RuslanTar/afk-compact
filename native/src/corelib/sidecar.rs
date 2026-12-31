//! sidecar: the newest slot of a session's background tasks (plugin/helper/lib/sidecar.pm `newest`).
//! What writes the slots comes with the hooks.

use super::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;

/// `/^slot-\d+\.json$/`, a final newline allowed.
fn is_slot(name: &[u8]) -> bool {
    let name = name.strip_suffix(b"\n").unwrap_or(name);
    let rest = name.strip_prefix(b"slot-").map(util::digits);
    rest.is_some_and(|(n, end)| !n.is_empty() && end == b".json")
}

/// sidecar::newest: the slot object of the highest `seq` under `<sid dir>/bg`; of two with one
/// number the first by name.
pub fn newest(sid_dir: &[u8]) -> Option<Val> {
    let dir = util::join(&[sid_dir, b"/bg"]);
    let mut best: Option<(f64, Val)> = None;
    for name in util::list_dir(&dir) {
        let path = util::join(&[&dir, b"/", &name]);
        let raw = is_slot(&name).then(|| fs::read_file(&path, None)).flatten();
        let doc = raw.and_then(|r| jsonc::decode(&r).ok());
        let Some(slot) = doc.filter(util::is_hash) else {
            continue;
        };
        let seq = util::number_of(slot.get("seq"));
        if best.as_ref().is_none_or(|(b, _)| seq > *b) {
            best = Some((seq, slot));
        }
    }
    best.map(|(_, slot)| slot)
}
