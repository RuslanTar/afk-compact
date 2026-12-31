//! `__test <builtin> --root DIR` (tests/vectors/README.md, "the contract R0b implements"),
//! test mode only (main.rs refuses `__test` otherwise, exit 64).
//!
//! - `__test ping` reads no stdin, prints `ok`, exits 0.
//! - `__test <builtin> --root DIR`: one JSON object per stdin line, `{"id", "in"}`; one line per
//!   input on stdout, `{"id", "out"}` or `{"id", "error"}`; exit 0 when every input got an
//!   `out`, 1 when one got an `error`. An unknown builtin, `assembly_runtime_fill` (runner-only)
//!   and a missing `--root` exit 64 with a usage line.
//!
//! Each module owns its builtins: `<module>::test_builtins()` returns them, and REGISTRIES
//! below lists every module, so a later step edits only its own module file. A builtin of
//! tests/vectors/INDEX.tsv (twin yes), or of STEP_BUILTINS, that no module has yet answers
//! every line with `{"error": "not yet ported: <builtin>"}`.
//!
//! The builtin's types and the harness's JSON (`Tv`) are in testkit.rs.
//!
//! A panic in a builtin answers that line with `{"error": "panic: ..."}` only in a build that
//! unwinds (the dev and test profiles). The release and fastrel profiles abort on a panic, so
//! there the panic ends the whole run with exit 70 and no further lines: run vectors against
//! `target/debug/store` (tools/vectors-check says so too).

use crate::testkit::{Builtin, Ctx, Tv};
use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::PathBuf;

/// Every module's registry function. A new module adds one line here.
const REGISTRIES: &[fn() -> &'static [Builtin]] = &[
    crate::jsonc::test_builtins,
    crate::args::test_builtins,
    crate::sha::test_builtins,
    crate::timefmt::test_builtins,
    crate::lock::test_builtins,
    crate::proc::ident::test_builtins,
    crate::proc::run::test_builtins,
    crate::rx::test_builtins,
    crate::secrets::test_builtins,
    crate::plat::test_builtins,
    crate::corelib::test_builtins,
    crate::skills::test_builtins,
    crate::watch::test_builtins,
    crate::watchexport::test_builtins,
];

/// The builtins of tests/vectors/INDEX.tsv with twin `yes` (a test checks the list). A file
/// with twin `process` (w_enc) is no builtin: its runner starts a process per line
/// (tests/vectors/README.md "Process files"), so `__test w_enc` is unknown (exit 64).
pub const VECTOR_BUILTINS: &[&str] = &[
    "json_roundtrip",
    "jsonc_bytes",
    "sha_vectors",
    "stamp_spec",
    "secret_corpus",
    "detect_tsv",
    "settings_prod",
    "repo_check",
    "bd2_pins",
    "assemble_goldens",
    "handoff_turn_api",
    "roots_guard",
    "w_proc_1",
    "w_path_1",
    "w_fs_5",
    "w_path_3",
    "w_proc_4",
    "w_fs_2",
    "w_enc_paths",
    "w_root_check",
    "w_proc_2",
];

/// The builtins a step's own check runs, outside INDEX.tsv (native/README.md "Each step's
/// check"): until their step lands they answer `not yet ported` per line, as the vector
/// builtins do. `regex_spans` (rx.rs; tools/vectors-check --regex-spans), `lock_with`
/// (lock.rs; native/tests/lock.rs), `proc_run` (proc/run.rs; native/tests/proc_run.rs).
pub const STEP_BUILTINS: &[&str] = &["regex_spans", "lock_with", "proc_run"];

/// Runner-only vector files: no native twin, exit 64 (README "twin").
pub const RUNNER_ONLY: &[&str] = &["assembly_runtime_fill"];

/// Process vector files (INDEX.tsv twin `process`): neither a builtin nor runner-only; their
/// runner starts the helper once per line (tests/vectors/README.md "Process files"). A test
/// holds this list to INDEX.tsv, so a new process file is added here on purpose.
pub const PROCESS: &[&str] = &["w_enc"];

/// The builtins R0b has landed. The unit test `ported_builtins_are_registered` holds this list
/// and REGISTRIES equal both ways, so a lost REGISTRIES line (a merge slip) fails `cargo test`;
/// tools/check's X-native runs the vector files of these builtins with `--all-ported`
/// (NATIVE_PORTED_VECTORS, which tools/lib/test_native_check.py holds to this list), so the gate
/// fails too. A step that registers a builtin adds it here and there.
pub const PORTED: &[&str] = &[
    "json_roundtrip",
    "jsonc_bytes",
    "jsonc_encode",
    "sha_vectors",
    "stamp_spec",
    "w_proc_1",
    "timefmt",
    "secret_corpus",
    "bd2_pins",
    "w_path_1",
    "w_fs_5",
    "plat_fs",
    "regex_spans",
    "lock_with",
    "proc_run",
    "proc_ident",
    "args_parse",
    "w_path_3",
    "w_proc_4",
    "w_proc_2",
    "corelib",
    "approvals",
    "w_root_check",
    "assemble_goldens",
    "handoff_lines",
    "detect_tsv",
    "repo_check",
    "handoff_turn_api",
    "watch_end",
    "rollup",
    "skills",
    "watch_call",
    "watch_step",
    "reconcile_run",
    "reconcile_call",
    "handoff_facts",
    "copy_text",
    "w_fs_2",
];

const USAGE: &str = "usage: __test ping | __test <builtin> --root DIR";

pub fn find(name: &str) -> Option<&'static Builtin> {
    REGISTRIES
        .iter()
        .flat_map(|r| r().iter())
        .find(|b| b.name == name)
}

pub fn main(args: &[OsString]) -> i32 {
    let args: Vec<String> = match args.iter().map(|a| a.clone().into_string()).collect() {
        Ok(a) => a,
        Err(_) => return usage(),
    };
    let Some(name) = args.first() else {
        return usage();
    };
    if name == "ping" {
        if args.len() != 1 {
            return usage();
        }
        let mut o = std::io::stdout().lock();
        let _ = o.write_all(b"ok\n");
        let _ = o.flush();
        return 0;
    }
    let mut root = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--root" if i + 1 < args.len() => {
                root = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => return usage(),
        }
    }
    let Some(root) = root else { return usage() };
    if RUNNER_ONLY.contains(&name.as_str()) {
        crate::exit::err_line(&format!("__test: {name} is runner-only (no native twin)"));
        return 64;
    }
    let builtin = find(name);
    if builtin.is_none()
        && !VECTOR_BUILTINS.contains(&name.as_str())
        && !STEP_BUILTINS.contains(&name.as_str())
    {
        crate::exit::err_line(&format!("__test: unknown builtin {name}"));
        return 64;
    }
    let ctx = Ctx { root };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    let mut failed = false;
    for (no, line) in stdin.lock().split(b'\n').enumerate() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                crate::exit::err_line(&format!("__test: stdin: {e}"));
                return 70;
            }
        };
        if line.iter().all(|b| b.is_ascii_whitespace()) {
            continue;
        }
        let (id, answer) = match Tv::parse(&line) {
            Ok(doc) => {
                let id = doc.get("id").cloned().unwrap_or(Tv::Null);
                let answer = match (doc.get("in"), builtin) {
                    (None, _) => Err(format!("line {}: no \"in\"", no + 1)),
                    (Some(_), None) => Err(format!("not yet ported: {name}")),
                    (Some(input), Some(b)) => {
                        let run = b.run;
                        let ctx = &ctx;
                        let input = input.clone();
                        crate::exit::catch(std::panic::AssertUnwindSafe(move || run(ctx, &input)))
                            .unwrap_or_else(|p| Err(format!("panic: {p}")))
                    }
                };
                (id, answer)
            }
            Err(e) => (Tv::Null, Err(format!("line {}: {e}", no + 1))),
        };
        let reply = match answer {
            Ok(v) => Tv::Obj(vec![("id".into(), id), ("out".into(), v)]),
            Err(e) => {
                failed = true;
                Tv::Obj(vec![("id".into(), id), ("error".into(), Tv::Str(e))])
            }
        };
        let mut text = reply.to_json();
        text.push('\n');
        if out.write_all(text.as_bytes()).is_err() {
            return 70;
        }
    }
    let _ = out.flush();
    if failed { 1 } else { 0 }
}

fn usage() -> i32 {
    crate::exit::err_line(USAGE);
    64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_builtins_match_the_index() {
        let index =
            std::fs::read_to_string(crate::testkit::repo_dir().join("tests/vectors/INDEX.tsv"))
                .unwrap();
        let mut twins = Vec::new();
        let mut runner = Vec::new();
        let mut process = Vec::new();
        for line in index.lines().skip(1) {
            let cols: Vec<&str> = line.split('\t').collect();
            let name = cols[0].trim_end_matches(".jsonl");
            match cols[6] {
                "yes" => twins.push(name.to_string()),
                "no" => runner.push(name.to_string()),
                "process" => process.push(name.to_string()),
                other => panic!("twin {other}"),
            }
        }
        for p in &process {
            assert!(
                find(p).is_none()
                    && !VECTOR_BUILTINS.contains(&p.as_str())
                    && !STEP_BUILTINS.contains(&p.as_str())
                    && !RUNNER_ONLY.contains(&p.as_str()),
                "{p} is a process file, not a builtin or runner-only"
            );
        }
        process.sort();
        assert_eq!(process, PROCESS);
        let mut have: Vec<String> = VECTOR_BUILTINS.iter().map(|s| s.to_string()).collect();
        have.sort();
        twins.sort();
        assert_eq!(have, twins);
        assert_eq!(runner, RUNNER_ONLY);
    }

    #[test]
    fn registries_hold_each_name_once() {
        let mut seen = std::collections::BTreeSet::new();
        for r in REGISTRIES {
            for b in r() {
                assert!(seen.insert(b.name), "{} registered twice", b.name);
                assert!(!RUNNER_ONLY.contains(&b.name), "{} is runner-only", b.name);
                assert_ne!(b.name, "ping");
            }
        }
        for s in STEP_BUILTINS {
            assert!(!VECTOR_BUILTINS.contains(s), "{s} is a vector builtin too");
        }
    }

    #[test]
    fn ported_builtins_are_registered() {
        for n in PORTED {
            assert!(
                find(n).is_some(),
                "{n} is in PORTED but no module registers it"
            );
        }
        let mut seen = std::collections::BTreeSet::new();
        for n in PORTED {
            assert!(seen.insert(*n), "{n} twice in PORTED");
        }
        for r in REGISTRIES {
            for b in r() {
                assert!(
                    PORTED.contains(&b.name),
                    "{} is registered but not in PORTED",
                    b.name
                );
            }
        }
    }
}
