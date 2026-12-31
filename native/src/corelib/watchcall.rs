//! watchcall: how core calls the watcher (plugin/helper/lib/watchcall.pm). Perl closes stdout around the
//! call; the native watcher prints nothing, so there is nothing to close. `watcher: off` skips it.

use super::rc::RunCtx;
use super::util;
use crate::jsonc::{self, Val};
use crate::watch::ctx::Waits;
use crate::watch::hook;
use std::time::Duration;

/// The most the end pass takes (watchcall.pm's $END_WATCH_MS).
pub const END_WATCH_MS: i64 = 1000;

/// watchcall::error_class of a die text.
pub fn error_class(e: &[u8]) -> &'static str {
    let starts = |words: &[&str]| words.iter().any(|w| e.starts_with(w.as_bytes()));
    // `^(create|open|...)\b`: a word character after it is no end of the word
    let word = |w: &str| {
        e.strip_prefix(w.as_bytes()).is_some_and(|r| {
            !r.first()
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        })
    };
    if starts(&["spec:"]) {
        "spec"
    } else if starts(&["json:"]) {
        "json"
    } else if starts(&["assemble:"]) {
        "assets"
    } else if crate::watch::io::find(e, b"lock-timeout").is_some() {
        "lock-timeout"
    } else if [
        "create",
        "open",
        "write",
        "close",
        "rename",
        "mkdir",
        "lock open",
        "lock write",
    ]
    .into_iter()
    .any(word)
    {
        "io"
    } else {
        "internal"
    }
}

/// watchcall::finished: the watcher's end pass for the session `rc` now stands for, after its last
/// reconcile, as its own SessionEnd would have run it. `transcript`: that session's transcript path.
pub fn finished(rc: &mut RunCtx, waits: Waits, transcript: Val, left_ms: i64) {
    if left_ms < 100 || util::is(&rc.settings.text("watcher"), "off") {
        return;
    }
    let sid = rc.sid().map_or(Val::Null, crate::watch::io::bstr);
    let payload = jsonc::map(vec![("session_id", sid), ("transcript_path", transcript)]);
    let left = Duration::from_millis(left_ms.min(END_WATCH_MS) as u64);
    hook::session_end(rc, payload, waits, left);
}
