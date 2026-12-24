//! corelib: the port of plugin/helper/lib's core layer (R1, slice A) and of the commands built on
//! it (`cmd`). Not named `core`: that would shadow the `core` crate (native/README.md, Layout).
//!
//! Functions are ported, not whole Perl modules, so a file here may hold part of its Perl twin.

pub mod cmd;
pub mod settings;
// GEN by tools/build, which does not run rustfmt
#[rustfmt::skip]
pub mod settings_table;
pub mod testcall;
pub mod userre;
pub mod util;

/// This module's `__test` builtins (testcmd.rs): `corelib` (testcall.rs).
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[crate::testkit::Builtin {
        name: "corelib",
        run: testcall::call,
    }]
}
