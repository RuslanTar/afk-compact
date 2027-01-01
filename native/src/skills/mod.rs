//! skills: slice D's modules, from R3 on. Empty in R0b.
//!
//! skills/inventory.rs (the inventory TCP probe) is the no-network gate's one named
//! exception, and no file reached from watchexport/ may be it (tests/contract/gates.md).

pub mod approvals;
pub mod begin;
pub mod begin_fit;
pub mod cli;
pub mod clone_patches;
pub mod core;
pub mod core_calls;
pub mod core_queue;
pub mod denied;
pub mod evidence_cmd;
pub mod export;
pub mod gitfacts;
pub mod heal;
pub mod inventory;
pub mod jobs;
pub mod lint;
pub mod live;
pub mod locate;
pub mod measure_handoff;
pub mod patterns;
pub mod perl;
pub mod pins;
pub mod project_cmd;
pub mod prune;
pub mod prune_guard;
pub mod publish;
pub mod publish_base;
pub mod publish_place;
pub mod quotes;
pub mod restore;
pub mod risk;
pub mod risk_paths;
pub mod sctx;
pub mod session_cmds;
pub mod spec;
pub mod spec_read;
pub mod spec_texts;
pub mod stage;
pub mod stamp;
pub mod stamps;
pub mod store;
pub mod store_lists;
pub mod sutil;
pub mod testlists;
pub mod testrest;
pub mod testskills;
pub mod wait;
pub mod wait_scan;
pub mod workfacts;

/// This module's `__test` builtins (testcmd.rs): `skills` (testskills.rs), and the approvals'.
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[
        crate::testkit::Builtin {
            name: "skills",
            run: testskills::call,
        },
        approvals::testcall::BUILTIN,
        approvals::handoff::BUILTIN,
        measure_handoff::BUILTIN,
    ]
}
