//! watchexport: the report path: `report` and `report verify`. What it makes leaves the user's
//! machine, so nothing passes that is not named: a row by its class (schema.rs, transform.rs), every file
//! by the identity scan (identity.rs) and the secret scan, both of which withhold in doubt (build.rs).
//! The no-network gate reads every file it reaches, and none may be skills/inventory.rs
//! (tests/contract/gates.md).
//!
//! **Output-name rule for the port (the release's RF-10).** `watch report` and `report`
//! pick their output name atomically. Each writes a temp file beside the target with an
//! exclusive create (O_CREAT|O_EXCL, CREATE_NEW), as watch/export.pm's _write_new does, then
//! publishes it with a rename that never replaces (Linux renameat2 RENAME_NOREPLACE, else a link
//! of the temp file to the final name and an unlink of the temp name; macOS renamex_np
//! RENAME_EXCL; Windows MoveFileExW without MOVEFILE_REPLACE_EXISTING). When the report picks
//! the name itself (no --out: `<date>_watch-report[-export].md`, then `-<n>`), a publish that
//! finds the name taken takes the next `-<n>` and tries again. Never copy Perl's check-then-act
//! pick (watch/report.pm:474-481 tests `-e`, then export.pm's _write_new renames after a `!-e`
//! test, :1020). A name clash is never reported as `REFUSED: output folder not writable`; exit
//! 73 stays for a folder that cannot be made or written. An explicit --out that exists is never
//! replaced: it prints `REFUSED: output file exists` and exits 73 (the release's RF-10, 0.1.11:
//! cmd/watch.pl's exit list, watch/export.pm _write_new), as does a taken export zip name. The
//! release's _write_new claims the name by an exclusive create of the target itself and then
//! renames its temp file over that claim; this rule's no-replace publish never shows the empty
//! claimed file, and both refuse a name that is taken. The export zip
//! (export.pm:972) takes the same publish. Evidence: two concurrent `watch report` calls on a
//! copy of tests/scenarios/pf-since-real-dates, with `$WATCH/reports` made first, refused in 2
//! of 40 rounds under Perl on the Mac, so the clash is real and not the mkdir;
//! a Windows run saw the same refusal (pf-since-real-dates).
//! R4 confirms this port rule or switches to the release's method; scenario
//! report-name-concurrent stays unrunnable natively until the report lands (R4).

pub mod audit;
pub mod build;
pub mod bundle;
pub mod cli;
pub mod config;
pub mod content;
pub mod identity;
pub mod inflate;
pub mod keep_warm;
pub mod probes;
pub mod readme;
pub mod report;
pub mod report_stats;
pub mod scan;
pub mod schema;
mod schema_table;
pub mod transform;
pub mod verify;

/// This module's `__test` builtins (testcmd.rs); none yet.
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[]
}
