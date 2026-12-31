//! corelib: the port of plugin/helper/lib's core layer (R1, slice A) and of the commands built on
//! it (`cmd`). Not named `core`: that would shadow the `core` crate (native/README.md, Layout).
//!
//! Functions are ported, not whole Perl modules, so a file here may hold part of its Perl twin.

pub mod bucket;
pub mod cachestate;
pub mod checkpoint;
pub mod cmd;
pub mod copies;
pub mod copies_save;
pub mod copy_status;
pub mod ctx;
pub mod detect;
pub mod dispatch;
pub mod evidence;
pub mod files_gate;
pub mod frontmatter;
pub mod git;
pub mod git_words;
pub mod gsd;
pub mod handoff_turn;
pub mod handover;
pub mod idrange;
pub mod jobrec;
pub mod ledger;
pub mod log;
pub mod measure;
pub mod nonce;
pub mod notice;
pub mod orphans;
pub mod paths;
pub mod plugver;
pub mod postcompact;
pub mod queue;
pub mod rc;
pub mod reconcile;
pub mod reconcile_state;
pub mod restart;
pub mod resume_waits;
pub mod resumeblock;
pub mod rollup;
pub mod roots;
pub mod scope;
pub mod session_path;
pub mod sessions;
pub mod settings;
pub mod settings_read;
pub mod settings_rules;
pub mod settings_source;
// GEN by tools/build, which does not run rustfmt
#[rustfmt::skip]
pub mod settings_table;
pub mod sidecar;
pub mod spec;
pub mod sweep;
pub mod testbase;
pub mod testcall;
pub mod testcopies;
pub mod testrc;
pub mod testroots;
pub mod transcript_person;
pub mod transcript_rows;
pub mod transcript_tail;
pub mod usagerec;
pub mod user_secrets;
pub mod userre;
pub mod util;
pub mod watchcall;

/// This module's `__test` builtins (testcmd.rs): `corelib` (testcall.rs) and the vectors'
/// `w_root_check` (testroots.rs) and `detect_tsv` (detect.rs); `copy_text` (testcopies.rs).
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
        crate::testkit::Builtin {
            name: "detect_tsv",
            run: detect::detect_tsv,
        },
        crate::testkit::Builtin {
            name: "copy_text",
            run: testcopies::copy_text,
        },
    ]
}
