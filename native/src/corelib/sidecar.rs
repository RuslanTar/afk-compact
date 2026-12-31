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

/// A slot's place among the others: its `seq`. One that is a list or an object is above every number,
/// as the address that Perl compares then.
pub fn seq(slot: &Val) -> f64 {
    match slot.get("seq") {
        Some(Val::Arr(_) | Val::Obj(_) | Val::Map(_)) => f64::INFINITY,
        Some(Val::Bool(b)) => f64::from(u8::from(*b)),
        v => util::number_of(v),
    }
}

/// The slots under `<sid dir>/bg` that may be the newest: that of the highest `seq` (of two with one
/// number the first by name), or every one whose `seq` is a list or an object, since nothing orders those.
pub fn newest_of(sid_dir: &[u8]) -> Vec<Val> {
    let dir = util::join(&[sid_dir, b"/bg"]);
    let mut best: Vec<Val> = Vec::new();
    for name in util::list_dir(&dir) {
        let path = util::join(&[&dir, b"/", &name]);
        let raw = is_slot(&name).then(|| fs::read_file(&path, None)).flatten();
        let doc = raw.and_then(|r| jsonc::decode(&r).ok());
        let Some(slot) = doc.filter(util::is_hash) else {
            continue;
        };
        match best.first().map(seq) {
            Some(b) if seq(&slot) > b => best = vec![slot],
            Some(b) if b.is_infinite() && seq(&slot) == b => best.push(slot),
            Some(_) => {}
            None => best.push(slot),
        }
    }
    best
}

/// sidecar::newest: the first of them.
pub fn newest(sid_dir: &[u8]) -> Option<Val> {
    newest_of(sid_dir).into_iter().next()
}
