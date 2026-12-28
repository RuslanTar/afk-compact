//! skills: slice D's modules, from R3 on. Empty in R0b.
//!
//! skills/inventory.rs (the inventory TCP probe) is the no-network gate's one named
//! exception, and no file reached from watchexport/ may be it (tests/contract/gates.md).

/// This module's `__test` builtins (testcmd.rs); none yet.
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[]
}
