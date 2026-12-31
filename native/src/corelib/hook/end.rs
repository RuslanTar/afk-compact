//! hook/end: SessionEnd (plugin/helper/cmd/hook.pl on_SessionEnd): the ended record, the `session` row, the
//! session's final reconcile, the cross-session finish and the watcher's end pass, all inside the 5 s
//! timeout, counted from the helper's start.

use super::{Call, Done, RECONCILE_MS, pass_now, reconcile_now};
use crate::corelib::orphans::PASS_MS;
use crate::corelib::watchcall::END_WATCH_MS;
use crate::corelib::{cache_start, live_records, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::Died;
use crate::timefmt::clock_ms;
use crate::watch;
use std::time::Duration;

/// $END_BY_MS: when the watcher's end pass is over, from the helper's start.
const END_BY_MS: i64 = 4200;
const REASONS: [&str; 5] = ["clear", "resume", "logout", "prompt_input_exit", "other"];

/// The payload's reason, or `other`; with the newline Perl's `$` takes.
fn reason(p: &Val) -> String {
    let said = p.get("reason").and_then(util::scalar);
    let said = said.map(|t: PStr| String::from_utf8_lossy(&t.b).into_owned());
    let known = |t: &String| REASONS.contains(&t.strip_suffix('\n').unwrap_or(t));
    said.filter(known).unwrap_or_else(|| "other".into())
}

pub fn session_end(c: &mut Call) -> Result<Done, Died> {
    let rc = &mut c.rc;
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let reason = reason(&c.payload);
    if rc.root_ok("handoff_root") {
        let _ = live_records::write_ended(rc, &sid, &reason);
    }
    cache_start::on_end(&rc.ctx, &sid);
    let own = rc.claude().clone();
    let row = vec![
        ("phase", jsonc::s("end")),
        ("source", Val::Null),
        ("reason", jsonc::s(&reason)),
        ("mod_loaded", Val::Null),
        ("previous_session_id", Val::Null),
        ("lineage_reason", Val::Null),
        ("pid", Val::Num(Num::Iv(own.pid))),
        ("pid_lstart", own.lstart.unwrap_or(Val::Null)),
    ];
    rc.emit("session", row);
    let spent = clock_ms() - c.start;
    let left = END_BY_MS - END_WATCH_MS - PASS_MS - spent;
    let did = reconcile_now(rc, &c.payload, left.clamp(0, RECONCILE_MS), true);
    pass_now(rc, PASS_MS);
    if !util::is(&rc.settings.text("watcher"), "off") {
        let left = (END_BY_MS - (clock_ms() - c.start)).clamp(100, END_WATCH_MS);
        let left = Duration::from_millis(left as u64);
        watch::hook::session_end(rc, c.payload.clone(), did.waits, left);
    }
    Ok(Done::default())
}
