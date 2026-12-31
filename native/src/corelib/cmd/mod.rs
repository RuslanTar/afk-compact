//! The commands, one file each. `RUN` is what main.rs's SUBCOMMANDS row holds: None until
//! the command's logic is ported, then `Some(run)` with argv after the subcommand name in and the
//! exit code out. A part of a command is never routed: `RUN` is set once all of it is in.

pub mod auto;
pub mod begin;
pub mod cache;
pub mod checkpoint;
pub mod claim;
pub mod dispatch;
pub mod evidence;
pub mod handoff;
pub mod handoff_state;
pub mod handoff_turn;
pub mod heal_check;
pub mod hook;
pub mod ident;
pub mod inventory;
pub mod lane;
pub mod locate;
pub mod log;
pub mod measure;
pub mod migrate;
pub mod notice;
pub mod pin;
pub mod prev_copy;
pub mod project;
pub mod prune;
pub mod publish;
pub mod queue;
pub mod queue_add;
pub mod receipt;
pub mod reconcile;
pub mod report;
pub mod restart;
pub mod restore_evidence;
pub mod risk;
pub mod save_copy;
pub mod settings;
pub mod smoke;
pub mod stamp;
pub mod stash;
pub mod status;
pub mod sweep;
pub mod trial_measure;
pub mod trial_save;
pub mod usage;
pub mod verify;
pub mod wait;
pub mod watch;

use super::rc::RunCtx;
use crate::args::{self, Parsed, Stop};
use std::io::Read;

/// The strict parse of an args subcommand's words (`verb`: argv's first, for one that has verbs).
fn parse(sub: &str, verb: Option<&[u8]>, words: &[Vec<u8>]) -> Result<Parsed, Stop> {
    let spec = args::sub_spec(sub).expect("a subcommand");
    let opt = spec.parse_args_strict(verb, words);
    Ok(opt.expect("an args subcommand")?)
}

/// Perl's `read(STDIN, $raw, $max)`: at most `max` bytes of stdin. What came before a read error
/// counts.
fn read_stdin(max: usize) -> Vec<u8> {
    let mut raw = Vec::new();
    let _ = std::io::stdin()
        .lock()
        .take(max as u64)
        .read_to_end(&mut raw);
    raw
}

/// The answer of a command that needs the log folder and has none: `REFUSED: ` and why the
/// configured one is refused.
fn no_watch(rc: &RunCtx) -> i32 {
    let why = rc.root_reason("log_dir").unwrap_or("no-watch");
    args::say(&format!("REFUSED: {why}"));
    3
}

/// The subcommands with a native `RUN`, sorted: the calls that run.pl's mixed mode sends to this
/// helper. tools/lib/test_native_check.py holds this list to tests/helper/run.pl's @NATIVE_SLICE.
pub const PORTED: &[&str] = &[
    "auto",
    "begin",
    "cache",
    "checkpoint",
    "claim",
    "dispatch",
    "evidence",
    "handoff",
    "handoff-state",
    "handoff-turn",
    "heal-check",
    "hook",
    "ident",
    "inventory",
    "lane",
    "locate",
    "log",
    "measure",
    "migrate",
    "notice",
    "pin",
    "prev-copy",
    "project",
    "prune",
    "publish",
    "queue",
    "queue-add",
    "receipt",
    "reconcile",
    "report",
    "restart",
    "restore-evidence",
    "risk",
    "save-copy",
    "settings",
    "smoke",
    "stamp",
    "stash",
    "status",
    "sweep",
    "trial-measure",
    "trial-save",
    "usage",
    "verify",
    "wait",
    "watch",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ported_is_every_command_with_a_run() {
        let mut run: Vec<&str> = crate::SUBCOMMANDS
            .iter()
            .filter(|s| s.run.is_some())
            .map(|s| s.name)
            .collect();
        run.sort_unstable();
        assert_eq!(PORTED, run);
    }
}
