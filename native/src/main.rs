//! store: the native helper (helper port, R0b skeleton).
//!
//! argv dispatch over the 48 subcommands of tests/contract/cli.json (`hook` included), the
//! test-mode `__test` surface (testcmd.rs), and the hook-mode guard (exit.rs). The order follows
//! plugin/helper/main.pl:
//! 1. umask 077 (unix). Then, in test mode, STORE_TEST_ANSWER_OUT leaves the environment and its
//!    file is made (seams.rs).
//! 2. An unknown or missing subcommand, and `__test` outside test mode: `usage: <subcommand>
//!    [args]` on stderr, exit 64 (main.pl:45).
//! 3. `hook`: stderr to the null device, SIGPIPE ignored, the watchdog at the event's
//!    hooks.json timeout minus 0.3 s, panics and TERM/INT/HUP end in exit 0 (main.pl:49-54,
//!    hook mode). Every other subcommand: SIGPIPE at its default (Perl dies by it), a panic
//!    exits 70 with one stderr line, TERM/INT/HUP exit 128 + the signal (exit.rs).
//! 4. The test seam STORE_TEST_NATIVE_DO (seams.rs; test mode only) runs its actions.
//! 5. The subcommand. One not ported yet answers as Perl does for a missing cmd/<sub>.pl
//!    (main.pl:71-74): `<sub>: not yet ported` on stderr and exit 70; `hook` drains stdin and
//!    exits 0.
//!
//! The leaf modules (jsonc, args, sha, timefmt, lock, proc, rx, secrets, plat) are stubs that
//! later R0b steps fill; each owns its `__test` builtins (testcmd.rs registry).

// The skeleton's leaf APIs (exit.rs, seams.rs, plat) are used by the steps that follow.
#![allow(dead_code)]

mod args;
mod corelib;
/// The files of the Windows entry (src/entry/main.rs, a program of its own) that this one uses too.
mod entry {
    pub mod border;
    pub mod form;
    #[cfg(windows)]
    pub mod owner;
    pub mod table;
}
mod exit;
mod jsonc;
mod lock;
mod plat;
mod proc;
mod rx;
mod seams;
mod secrets;
mod sha;
mod skills;
mod testcmd;
mod testkit;
mod timefmt;
mod watch;
mod watchexport;

use std::ffi::OsString;
use std::io::Read;

/// A subcommand's entry: argv after the subcommand name in, exit code out.
pub type Run = fn(&[OsString]) -> i32;

/// One row per subcommand of tests/contract/cli.json (a test checks the list). `run` is None
/// until the slice that ports it sets it (slice A's: `RUN` in its file under corelib/cmd/).
pub struct Sub {
    pub name: &'static str,
    pub run: Option<Run>,
}

pub const SUBCOMMANDS: &[Sub] = &[
    Sub {
        name: "auto",
        run: corelib::cmd::auto::RUN,
    },
    Sub {
        name: "begin",
        run: corelib::cmd::begin::RUN,
    },
    Sub {
        name: "cache",
        run: corelib::cmd::cache::RUN,
    },
    Sub {
        name: "checkpoint",
        run: corelib::cmd::checkpoint::RUN,
    },
    Sub {
        name: "claim",
        run: corelib::cmd::claim::RUN,
    },
    Sub {
        name: "dispatch",
        run: corelib::cmd::dispatch::RUN,
    },
    Sub {
        name: "evidence",
        run: corelib::cmd::evidence::RUN,
    },
    Sub {
        name: "handoff",
        run: corelib::cmd::handoff::RUN,
    },
    Sub {
        name: "handoff-state",
        run: corelib::cmd::handoff_state::RUN,
    },
    Sub {
        name: "handoff-turn",
        run: corelib::cmd::handoff_turn::RUN,
    },
    Sub {
        name: "heal-check",
        run: corelib::cmd::heal_check::RUN,
    },
    Sub {
        name: "hook",
        run: corelib::cmd::hook::RUN,
    },
    Sub {
        name: "ident",
        run: corelib::cmd::ident::RUN,
    },
    Sub {
        name: "inventory",
        run: corelib::cmd::inventory::RUN,
    },
    Sub {
        name: "lane",
        run: corelib::cmd::lane::RUN,
    },
    Sub {
        name: "ledger",
        run: None,
    },
    Sub {
        name: "locate",
        run: corelib::cmd::locate::RUN,
    },
    Sub {
        name: "log",
        run: corelib::cmd::log::RUN,
    },
    Sub {
        name: "measure",
        run: corelib::cmd::measure::RUN,
    },
    Sub {
        name: "migrate",
        run: corelib::cmd::migrate::RUN,
    },
    Sub {
        name: "notice",
        run: corelib::cmd::notice::RUN,
    },
    Sub {
        name: "pin",
        run: corelib::cmd::pin::RUN,
    },
    Sub {
        name: "prev-copy",
        run: corelib::cmd::prev_copy::RUN,
    },
    Sub {
        name: "project",
        run: corelib::cmd::project::RUN,
    },
    Sub {
        name: "prune",
        run: corelib::cmd::prune::RUN,
    },
    Sub {
        name: "publish",
        run: corelib::cmd::publish::RUN,
    },
    Sub {
        name: "queue",
        run: corelib::cmd::queue::RUN,
    },
    Sub {
        name: "queue-add",
        run: corelib::cmd::queue_add::RUN,
    },
    Sub {
        name: "receipt",
        run: corelib::cmd::receipt::RUN,
    },
    Sub {
        name: "reconcile",
        run: corelib::cmd::reconcile::RUN,
    },
    Sub {
        name: "report",
        run: corelib::cmd::report::RUN,
    },
    Sub {
        name: "restart",
        run: corelib::cmd::restart::RUN,
    },
    Sub {
        name: "restore-evidence",
        run: corelib::cmd::restore_evidence::RUN,
    },
    Sub {
        name: "risk",
        run: corelib::cmd::risk::RUN,
    },
    Sub {
        name: "rulings",
        run: None,
    },
    Sub {
        name: "save-copy",
        run: corelib::cmd::save_copy::RUN,
    },
    Sub {
        name: "settings",
        run: corelib::cmd::settings::RUN,
    },
    Sub {
        name: "smoke",
        run: corelib::cmd::smoke::RUN,
    },
    Sub {
        name: "stamp",
        run: corelib::cmd::stamp::RUN,
    },
    Sub {
        name: "stash",
        run: corelib::cmd::stash::RUN,
    },
    Sub {
        name: "status",
        run: corelib::cmd::status::RUN,
    },
    Sub {
        name: "sweep",
        run: corelib::cmd::sweep::RUN,
    },
    Sub {
        name: "trial-measure",
        run: corelib::cmd::trial_measure::RUN,
    },
    Sub {
        name: "trial-save",
        run: corelib::cmd::trial_save::RUN,
    },
    Sub {
        name: "usage",
        run: corelib::cmd::usage::RUN,
    },
    Sub {
        name: "verify",
        run: corelib::cmd::verify::RUN,
    },
    Sub {
        name: "wait",
        run: corelib::cmd::wait::RUN,
    },
    Sub {
        name: "watch",
        run: corelib::cmd::watch::RUN,
    },
];

/// The exit code and stderr line of a subcommand that is not ported yet (Perl's missing
/// cmd/<sub>.pl: an internal error, exit 70).
pub const NOT_PORTED_EXIT: i32 = 70;

fn find(name: &[u8]) -> Option<&'static Sub> {
    SUBCOMMANDS.iter().find(|s| s.name.as_bytes() == name)
}

fn usage() -> ! {
    exit::err_line("usage: <subcommand> [args]");
    exit::exit(64)
}

/// The plugin root: STORE_PLUGIN_ROOT (the launcher sets it, a physical path), else the folder
/// two levels above this binary (<root>/scripts/native/<bin>), in W-PATH-1's output form
/// (`plat::out_path`: on Windows canonicalize's `\\?\` prefix dropped, `C:/...`;
/// ROOT 6's R0b backstop).
pub fn plugin_root() -> Option<std::path::PathBuf> {
    if let Some(r) = seams::env("STORE_PLUGIN_ROOT")
        && !r.is_empty()
    {
        return Some(r.into());
    }
    Some(plat::out_path(seams::exe_root()?))
}

fn main() {
    // a hook's time budgets count from here
    corelib::hook::mark_start();
    plat::set_umask_077();
    seams::take_answer_out();
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Some(first) = argv.first() else { usage() };
    let name = first.as_encoded_bytes();
    if name == b"__test" {
        if !seams::test_mode() {
            usage();
        }
        exit::install(exit::Mode::Command, "__test");
        let code = testcmd::main(&argv[1..]);
        exit::exit(code);
    }
    let Some(sub) = find(name) else { usage() };
    let argv = args::operands(argv);
    if sub.name == "hook" {
        exit::install(exit::Mode::Hook, "hook");
        let event = argv.get(1).map(|e| e.as_encoded_bytes()).unwrap_or(b"");
        exit::watchdog(exit::hook_deadline(event));
    } else {
        exit::install(exit::Mode::Command, sub.name);
    }
    // STORE_TEST_MODE=1 outside a test stage: every test switch is ignored; say so once, as
    // main.pl does (testgate::note_ignored), except in a hook or the status-line meter
    if sub.name != "hook" && !(sub.name == "cache" && argv[1..].iter().any(|a| a == "--bar")) {
        seams::note_ignored(sub.name);
    }
    seams::run_native_do(&argv);
    let code = match sub.run {
        Some(run) => run(&argv[1..]),
        None if sub.name == "hook" => {
            let mut sink = Vec::new();
            let _ = std::io::stdin().lock().read_to_end(&mut sink);
            0
        }
        None => {
            exit::err_line(&format!("{}: not yet ported", sub.name));
            NOT_PORTED_EXIT
        }
    };
    exit::exit(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_file(rel: &str) -> String {
        let p = testkit::repo_dir().join(rel);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    #[test]
    fn subcommands_match_the_cli_contract() {
        let cli = testkit::Tv::parse(repo_file("tests/contract/cli.json").as_bytes()).unwrap();
        let subs = cli.get("subcommands").expect("subcommands");
        let mut want: Vec<&str> = subs.keys().collect();
        want.sort();
        let mut have: Vec<&str> = SUBCOMMANDS.iter().map(|s| s.name).collect();
        have.sort();
        assert_eq!(have, want);
        let count = cli
            .get("subcommand_count")
            .and_then(|c| c.as_i64())
            .unwrap();
        assert_eq!(SUBCOMMANDS.len() as i64, count);
    }

    #[test]
    fn subcommands_are_sorted_and_unique() {
        for w in SUBCOMMANDS.windows(2) {
            assert!(w[0].name < w[1].name, "{} before {}", w[0].name, w[1].name);
        }
    }
}
