//! watch: the watcher. Here so far: what a session's end reaches (part B's `reconcile`, and the
//! SessionEnd hook); the sweep, the rules of a Stop, the delivery and the reports are slice C's.
//!
//! **Refusal rule for the port (H-1).** The rule is
//! tests/contract/cli.json PF-14 rules 1-5 (perl_has c341efa1, release-0.1.1c's merge of
//! v011-roots-guard) with tests/vectors/roots_guard.jsonl; this text does not restate it. Do not
//! copy the pre-c341efa1 no-op guard (refused() read a `{refused}` key roots::check never
//! returns). Native-only: Perl's `roots: check-unavailable` (a roots.pm it cannot load) has no
//! native case, since the check is compiled in.
//!
//! Until PF-14 states them (a spec-lane edit is pending; drop this paragraph when it lands), two
//! points of Perl's _root_refusal (watch/ctx.pm) that rule 1 leaves loose: its second log_dir
//! check is ctx init's watch dir (the folder core passed, else the log_dir setting, else
//! `<root>/.watch`), and a path with no util::clean_path form is skipped.

use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::watchcall;
use crate::jsonc::{self, Val};
use crate::testkit::{Builtin, Ctx, Tv};

pub mod alerts;
pub mod cache;
pub mod cache_save;
pub mod compactions;
pub mod ctx;
pub mod deliver;
pub mod evaluate;
pub mod event_rules;
pub mod files;
pub mod heading;
pub mod hook;
pub mod hooks;
pub mod hturn;
pub mod io;
pub mod ledger_shape;
pub mod prune;
pub mod rows;
pub mod rules;
pub mod session_rules;
pub mod shape;
pub mod spec;
pub mod spec_lists;
pub mod status;
pub mod stop;
pub mod supersede;
pub mod sweep;
pub mod task_dirs;
pub mod testcall;
pub mod thresholds;
pub mod transcript_scan;

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[
        Builtin {
            name: "watch_end",
            run: t_watch_end,
        },
        Builtin {
            name: "watch_call",
            run: testcall::run,
        },
    ]
}

/// `watch_end` (native/tests/watch_end.rs): watchcall::finished for a session: `{"sid", "root",
/// "transcript"?, "waits": {key: file}, "busy": 0|1, "left_ms"}` -> null. What it does is in the files.
fn t_watch_end(_: &Ctx, line: &Tv) -> Result<Tv, String> {
    let text = |k: &str| line.get(k).and_then(Tv::as_str);
    let init = Init {
        sub: "reconcile",
        sid: text("sid").map(|s| s.as_bytes().to_vec()),
        flags: vec![("handoff_root", jsonc::s(text("root").ok_or("root")?))],
        ..Init::default()
    };
    let mut rc = RunCtx::start(init).map_err(|_| "a call for Perl")?;
    let mut waits = ctx::Waits::default();
    if let Some(w) = line.get("waits") {
        for k in w.keys() {
            let f = w.get(k).and_then(Tv::as_str).ok_or("waits")?;
            waits.files.insert(k.into(), f.into());
        }
    }
    waits.busy = line.get("busy").and_then(Tv::as_i64) == Some(1);
    let transcript = text("transcript").map_or(Val::Null, |t| io::bstr(t.as_bytes()));
    let left = line.get("left_ms").and_then(Tv::as_i64).ok_or("left_ms")?;
    watchcall::finished(&mut rc, waits, transcript, left);
    Ok(Tv::Null)
}
