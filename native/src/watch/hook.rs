//! watch/hook: the watcher's entry for one hook event (plugin/helper/lib/watch.pm `on_hook`): it never
//! fails and never prints; an error inside is one `watch_error` row. Here: SessionEnd, which `reconcile`
//! and the cross-session finish send too. PreCompact and PostCompact (watch/hooks.pm) come with the
//! hook command: until then they are no-ops here, as every other event is.

use super::ctx::{Ctx, Waits};
use super::io::{Die, HARD_STOP};
use super::rules;
use crate::corelib::rc::RunCtx;
use crate::jsonc::Val;
use std::time::{Duration, Instant};

/// watch.pm `_sid_ok`.
pub fn sid_ok(sid: Option<&[u8]>) -> bool {
    sid.is_some_and(|s| {
        (8..=64).contains(&s.len())
            && s[0] != b'-'
            && s.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
    })
}

/// `on_hook('SessionEnd', payload, ctx, left)`: after the session's last reconcile, its held A-01s and the
/// open A-01s whose copy landed. `waits` is what that reconcile left; `left` the time it may take.
pub fn session_end(rc: &mut RunCtx, payload: Val, waits: Waits, left: Duration) {
    let start = Instant::now();
    let mut ctx = Ctx::new(rc, payload);
    ctx.waits = waits;
    if !sid_ok(ctx.sid.as_deref()) || !ctx.watcher_on() || ctx.refused(rc).is_some() {
        return;
    }
    let done = ctx.note_watcher_value().and_then(|_| {
        match rules::a01_end(&mut ctx, start.checked_add(left)) {
            Err(e) if e != HARD_STOP => Err(e),
            _ => Ok(()),
        }
    });
    if let Err(Die(class)) = done {
        ctx.error_row(rc, "hook-SessionEnd", class);
    }
}
