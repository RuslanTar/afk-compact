//! GEN by tools/build from src/native/routing.json and src/hooks.json. Do not edit; edit the source and run tools/build.

/// The subcommands the native helper runs (SEL-3).
#[rustfmt::skip]
pub const NATIVE: &[&str] = &["auto", "begin", "cache", "checkpoint", "claim", "dispatch", "evidence", "handoff", "handoff-state", "handoff-turn", "heal-check", "hook", "ident", "inventory", "lane", "locate", "log", "measure", "migrate", "notice", "pin", "prev-copy", "project", "prune", "publish", "queue", "queue-add", "receipt", "reconcile", "report", "restart", "restore-evidence", "risk", "save-copy", "settings", "smoke", "stamp", "stash", "status", "sweep", "trial-measure", "trial-save", "usage", "verify", "wait", "watch"];

/// Whether Windows routes to it at all (TGT-3).
pub const WINDOWS_ROUTED: bool = false;

/// This table's digest, which the program holds so that tools/gates can tell it from another's (tools/lib/winswitch.py).
pub const MARK: &str = "store-entry-table routed=0 1d884f3ebd81b6e7";

/// A hook's watchdog: its event's timeout minus 0.3 s, in ms (HOOK-4).
pub fn watchdog_ms(event: &str) -> i64 {
    match event {
        "PermissionDenied" => 1700,
        "PostCompact" => 14700,
        "PreCompact" => 4700,
        "SessionEnd" => 4700,
        "SessionStart" => 4700,
        "Stop" => 7700,
        "StopFailure" => 1700,
        "SubagentStop" => 2700,
        "UserPromptSubmit" => 4700,
        _ => 1700,
    }
}
