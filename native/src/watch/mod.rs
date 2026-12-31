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
pub mod ctx;
pub mod heading;
pub mod hook;
pub mod io;
pub mod prune;
pub mod rules;
pub mod spec_lists;
pub mod sweep;
pub mod thresholds;

/// This module's `__test` builtins (testcmd.rs); none yet.
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[]
}
