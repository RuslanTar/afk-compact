//! corelib: the port of plugin/helper/lib's core layer (R1, slice A) and of the commands built on
//! it (`cmd`). Not named `core`: that would shadow the `core` crate (native/README.md, Layout).
//!
//! Functions are ported, not whole Perl modules, so a file here may hold part of its Perl twin.

pub mod alias_scan;
pub mod assemble;
pub mod autorec;
pub mod bucket;
pub mod cache_bar;
pub mod cache_report;
pub mod cache_start;
pub mod cachestate;
pub mod checkpoint;
pub mod cmd;
pub mod compact_boundary;
pub mod copies;
pub mod copies_lane;
pub mod copies_save;
pub mod copy_status;
pub mod ctx;
pub mod detect;
pub mod dispatch;
pub mod dispatch_open;
pub mod disposable_legacy;
pub mod evidence;
pub mod files_gate;
pub mod frontmatter;
pub mod git;
pub mod git_words;
pub mod gsd;
pub mod handoff_read;
pub mod handoff_turn;
pub mod handover;
pub mod hook;
pub mod idrange;
pub mod job_stop;
pub mod jobrec;
pub mod keyset;
pub mod ledger;
pub mod ledgermerge;
pub mod live_records;
pub mod load_records;
pub mod lock_view;
pub mod log;
pub mod measure;
pub mod migrate;
pub mod nonce;
pub mod notice;
pub mod orphans;
pub mod paths;
pub mod plugver;
pub mod postcompact;
pub mod postcompact_run;
pub mod push_words;
pub mod queue;
pub mod queue_check;
pub mod rc;
pub mod reconcile;
pub mod reconcile_state;
pub mod repomode;
pub mod restart;
pub mod restart_gate;
pub mod restart_launcher;
pub mod restart_note;
pub mod resume_build;
pub mod resume_waits;
pub mod resumeblock;
pub mod rollup;
pub mod rollup_rows;
pub mod roots;
pub mod rulings_count;
pub mod scope;
pub mod session_path;
pub mod sessions;
pub mod settings;
pub mod settings_edit;
pub mod settings_read;
pub mod settings_rules;
pub mod settings_source;
// GEN by tools/build, which does not run rustfmt
#[rustfmt::skip]
pub mod settings_table;
pub mod settings_view;
pub mod settings_write;
pub mod sidecar;
pub mod sidecar_write;
pub mod spec;
pub mod start_times;
pub mod status;
pub mod statusline;
pub mod summary_form;
pub mod sweep;
pub mod testbase;
pub mod testcall;
pub mod testcopies;
pub mod testrc;
pub mod testroots;
pub mod testvectors;
pub mod transcript_person;
pub mod transcript_rows;
pub mod transcript_tail;
pub mod transcript_version;
pub mod trial_config;
pub mod trial_facts;
pub mod trial_save;
pub mod turn_mode;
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
            name: "assemble_goldens",
            run: assemble::goldens,
        },
        crate::testkit::Builtin {
            name: "w_root_check",
            run: testroots::w_root_check,
        },
        crate::testkit::Builtin {
            name: "repo_check",
            run: testvectors::repo_check,
        },
        crate::testkit::Builtin {
            name: "handoff_turn_api",
            run: testvectors::handoff_turn_api,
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
