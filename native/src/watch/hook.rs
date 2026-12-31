//! watch/hook: the watcher's entry for one hook event (plugin/helper/lib/watch.pm `on_hook`): it never
//! fails and never prints; an error inside is one `watch_error` row. Here: SessionEnd, which `reconcile`
//! and the cross-session finish send too, and PreCompact and PostCompact (watch/hooks.pm). Every other event
//! is a no-op here.

use super::ctx::{Ctx, Waits};
use super::io::{Die, HARD_STOP};
use super::rules;
use super::spec::Spec;
use super::{hooks, io};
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
    let mut ctx = Ctx::new(rc, payload);
    let start = Instant::now();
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

/// The two events of a compaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compaction {
    Pre,
    Post,
}

/// `on_hook('PreCompact' or 'PostCompact', payload, ctx)`: the event's row. `given`: what core passes
/// beside the payload (hooks.rs).
pub fn compaction(rc: &mut RunCtx, event: Compaction, payload: Val, given: Val) {
    let mut ctx = Ctx::new(rc, payload);
    if !sid_ok(ctx.sid.as_deref()) || !ctx.watcher_on() || ctx.refused(rc).is_some() {
        return;
    }
    let given = io::plain(given);
    let (stage, ev) = match event {
        Compaction::Pre => ("hook-PreCompact", "precompact"),
        Compaction::Post => ("hook-PostCompact", "postcompact"),
    };
    let done = ctx.note_watcher_value().and_then(|_| {
        let spec = Spec::of_run(rc, &ctx);
        let row = match event {
            Compaction::Pre => hooks::pre_compact(&ctx, &spec, &given),
            Compaction::Post => hooks::post_compact(&ctx, &spec, &given, Some(rc)),
        }?;
        Ok(hooks::write(&ctx, ev, row))
    });
    if let Err(Die(class)) = done {
        ctx.error_row(rc, stage, class);
    }
}
