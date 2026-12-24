//! corelib: the port of plugin/helper/lib's core layer (R1, slice A) and of the commands built on
//! it (`cmd`). Not named `core`: that would shadow the `core` crate (native/README.md, Layout).
//!
//! Functions are ported, not whole Perl modules, so a file here may hold part of its Perl twin.

pub mod bucket;
pub mod cachestate;
pub mod cmd;
pub mod copies;
pub mod ctx;
pub mod dispatch;
pub mod frontmatter;
pub mod git;
pub mod handoff_turn;
pub mod handover;
pub mod jobrec;
pub mod log;
pub mod nonce;
pub mod notice;
pub mod paths;
pub mod queue;
pub mod rc;
pub mod restart;
pub mod resumeblock;
pub mod roots;
pub mod sessions;
pub mod settings;
pub mod settings_read;
pub mod settings_rules;
pub mod settings_source;
// GEN by tools/build, which does not run rustfmt
#[rustfmt::skip]
pub mod settings_table;
pub mod spec;
pub mod testcall;
pub mod testrc;
pub mod testroots;
pub mod usagerec;
pub mod user_secrets;
pub mod userre;
pub mod util;

/// This module's `__test` builtins (testcmd.rs): `corelib` (testcall.rs) and the vectors'
/// `w_root_check` (testroots.rs).
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[
        crate::testkit::Builtin {
            name: "corelib",
            run: testcall::call,
        },
        crate::testkit::Builtin {
            name: "w_root_check",
            run: testroots::w_root_check,
        },
    ]
}
