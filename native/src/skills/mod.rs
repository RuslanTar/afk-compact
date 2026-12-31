//! skills: slice D's modules, from R3 on. Empty in R0b.
//!
//! skills/inventory.rs (the inventory TCP probe) is the no-network gate's one named
//! exception, and no file reached from watchexport/ may be it (tests/contract/gates.md).

pub mod approvals;
pub mod cli;
pub mod core;
pub mod denied;
pub mod gitfacts;
pub mod patterns;
pub mod perl;
pub mod prune;
pub mod prune_guard;
pub mod quotes;
pub mod risk;
pub mod risk_paths;
pub mod sctx;
pub mod spec;
pub mod store;
pub mod sutil;

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[approvals::testcall::BUILTIN]
}
