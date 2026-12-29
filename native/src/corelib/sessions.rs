//! Part of plugin/helper/lib/sessions.pm: where the per-process records are (`dir`, `by_pid`).

use super::util;

/// sessions::by_pid: `<handoff root>/.sessions/by-pid`.
pub fn by_pid(root: &[u8]) -> Vec<u8> {
    util::join(&[root, b"/.sessions/by-pid"])
}
