//! watch: slice C's watch core, from R3 on. Empty in R0b.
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
pub mod thresholds;
pub mod transcript_scan;

/// This module's `__test` builtins (testcmd.rs); none yet.
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[]
}
