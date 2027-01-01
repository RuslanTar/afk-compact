//! Test seams (cli.json rule "Test seams (STORE_TEST_*) count only with STORE_TEST_MODE=1";
//! the environment contract, tests/contract/env.json). Every STORE_TEST_* read goes through
//! `get`, which answers None outside test mode.
//!
//! Test mode is STORE_TEST_MODE=1 on a test stage, the rule of the Perl helper's
//! lib/testgate.pm (0.1.17): the plugin root this binary belongs to (three folders above its
//! own real path, <root>/scripts/native/<bin>, never a root from the environment) holds the
//! marker `.store-test-stage`, a regular file (not a link) owned by the user running it
//! (plat::fs::owned_by_me: unix, the file's uid is the real uid; Windows, the file's owner SID is
//! the process token's user SID, stricter than MSYS Perl on a noacl mount, which reports every
//! file as the caller's). Only test
//! stagers write it (the shim suite's trees, tools/windows-kit's snapshot, tools/native-test-check's
//! copies); the plugin as built, released and installed never holds it. So an environment prefix
//! alone turns no seam on in a shipped binary. A dev build (debug assertions on: the build that
//! `cargo build` and `cargo test` make in target/, which the cargo tests, tools/vectors-check and
//! tools/native-linux run) stands in for the marker, as `$testgate::IN_PROCESS` does for a Perl
//! harness: no environment value can set it, and every shipped binary is a release build
//! (tools/native-build), which reads the marker. STORE_TEST_MODE=1 outside a test stage gets one
//! stderr line naming the ignored switches (`note_ignored`, main.pl's testgate::note_ignored).
//! The launcher also starts the native helper without STORE_TEST_MODE outside its own test mode
//! (src/launcher.tmpl, store_native).
//!
//! One seam is native-only: STORE_TEST_NATIVE_DO, the real binary's stand-in for the stub
//! helper's STUB_DO (tests/launcher/stub-helper), so `tests/launcher/shim-suite.sh --native FILE`
//! runs the launcher's crash cases with this binary in place of the sh stubs. Its value is a
//! comma-separated list of actions, run in order after the mode is installed and before the
//! subcommand:
//!   print=TEXT     TEXT and a newline on stdout (flushed)
//!   say=TEXT       TEXT as a command prints a line (args::say: it waits in exit.rs's buffer)
//!   stderr=TEXT    TEXT and a newline on stderr (written as is, also in hook mode)
//!   stdin=PREFIX   PREFIX, all of stdin, a newline on stdout
//!   flood=N        N lines `line <i> of the hook output` on stdout (stops at a write error)
//!   sleep=SECS     sleep (a decimal number of seconds)
//!   child=SECS[;ACTION...]
//!                  run this binary again through proc::run (util::run's runner: a process
//!                  group of its own, a Job Object on Windows) as `store status SECS;ACTION...`
//!                  (so its command line says whose it is) with
//!                  STORE_TEST_NATIVE_DO=ACTION,...,sleep=SECS,exit=0 (the `;`-separated
//!                  actions first), and wait for it: TERM, INT or HUP (a console event on
//!                  Windows) then stops the group and exits 143
//!   pid=PATH       write this process's id and a newline to PATH (through PATH.tmp and a
//!                  rename, so a reader never sees half of it): a test's handshake with
//!                  util::run's child, and how it finds that child afterwards
//!   eventmark=PATH from now on the first signal or console event to reach the exit path
//!                  writes its (unix) number to PATH, before anything else
//!   tmp=PATH       create PATH (empty) and register its removal (`Cleanup::RemoveFile`)
//!   cleanup=WHAT   register a `Cleanup::Call` that panics (`panic`), sleeps 100 s (`hang`)
//!                  or prints `cleanup ran` on stdout (`print`)
//!   catch=SPEC     keep an `exit::catch_signals` until the end; SPEC is `/`-separated
//!                  NAME:CODE pairs, NAME one of TERM, INT, HUP (`catch=TERM:143/INT:130`)
//!   signal=NAME    send PIPE, TERM, INT, HUP or KILL to this process; or a console event
//!                  (W-PROC-4): CTRL_C, CTRL_BREAK, CTRL_CLOSE, CTRL_LOGOFF, CTRL_SHUTDOWN, which
//!                  on Windows runs the console handler on a new thread, as the system does,
//!                  and on unix sends the signal the event stands for (INT or TERM)
//!   panic          panic (exit 70 in command mode, 0 in hook mode)
//!   later=WHAT     hook mode, once the payload is read and before the event's work: panic (`panic`);
//!                  `hang` and `again`: panic too, and the row it writes hangs or panics
//!   abort          std::process::abort (SIGABRT, no clean-ups: a fatal error's stand-in)
//!   exit=N         exit N through the exit routine
//!   perl           hand the call over to Perl now (corelib::handover)
//! An unknown action is an internal error (exit 70; hook mode: exit 0).
//!
//! A second one: STORE_TEST_ANSWER_OUT, a new file in which this process says who answers the call,
//! for a runner that must not take Perl's answer for this helper's: `native` at the start, then
//! `to perl` before a hand-over (corelib::handover), which is refused when that cannot be written; `to
//! perl: <word>` when the call is Perl's by design (corelib/hook/mod.rs: `rulings_pages`, `event`).
//! `take_answer_out` takes the variable out of the environment: the file is about this call alone,
//! and no child of it, whichever helper that is, can write there.

use std::ffi::OsString;
use std::io::{Read, Write};

/// Test mode: STORE_TEST_MODE=1 on a test stage (see the module text).
#[allow(clippy::disallowed_methods)] // the one reader of STORE_TEST_MODE
pub fn test_mode() -> bool {
    std::env::var_os("STORE_TEST_MODE").is_some_and(|v| v == "1") && stage()
}

/// The STORE_TEST_* names set in the environment while test mode is off, sorted (testgate::ignored).
#[allow(clippy::disallowed_methods)] // names only, never a value: the seams stay behind `get`
pub fn ignored() -> Vec<String> {
    if test_mode() {
        return Vec::new();
    }
    let mut v: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| k.starts_with("STORE_TEST_"))
        .collect();
    v.sort();
    v
}

/// One stderr line `<name>: test switches ignored (not a test stage): <names>` when
/// STORE_TEST_MODE=1 is set outside a test stage (testgate::note_ignored; names, never values).
#[allow(clippy::disallowed_methods)] // the one reader of STORE_TEST_MODE besides test_mode
pub fn note_ignored(name: &str) {
    if !std::env::var_os("STORE_TEST_MODE").is_some_and(|v| v == "1") || test_mode() {
        return;
    }
    crate::exit::err_line(&format!(
        "{name}: test switches ignored (not a test stage): {}",
        ignored().join(", ")
    ));
}

/// The test-stage marker's file name, as lib/testgate.pm's $MARK.
pub const MARK: &str = ".store-test-stage";

/// Whether this binary runs on a test stage: a dev build, or a plugin root that holds the
/// marker. Read once per process: the binary does not move while it runs.
fn stage() -> bool {
    static STAGE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *STAGE.get_or_init(|| cfg!(debug_assertions) || exe_root().is_some_and(|r| marked(&r)))
}

/// The plugin root this binary belongs to, from its own real path (<root>/scripts/native/<bin>):
/// main::plugin_root's fallback, and the only root the test-stage marker is read in.
pub fn exe_root() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(exe).ok()?;
    Some(exe.parent()?.parent()?.parent()?.to_path_buf())
}

/// Whether `root` holds the marker: a regular file, not a link, owned by this user.
pub fn marked(root: &std::path::Path) -> bool {
    let mark = root.join(MARK);
    let Ok(m) = std::fs::symlink_metadata(&mark) else {
        return false;
    };
    m.file_type().is_file() && crate::plat::fs::owned_by_me(&mark)
}

/// A STORE_TEST_* seam's value, only in test mode.
#[allow(clippy::disallowed_methods)] // the one reader of the seams
pub fn get(name: &str) -> Option<OsString> {
    debug_assert!(name.starts_with("STORE_TEST_"), "{name} is not a test seam");
    if !test_mode() {
        return None;
    }
    std::env::var_os(name)
}

/// STORE_TEST_ANSWER_OUT's path, and its file once `native` is in it.
static ANSWER: std::sync::OnceLock<(OsString, Option<std::fs::File>)> = std::sync::OnceLock::new();

/// Makes STORE_TEST_ANSWER_OUT's file and removes the variable from this process's environment, so
/// from every child's. A file that is there, or cannot be written, is left alone: the runner then
/// finds no answer. Outside test mode nothing is read, removed or made. `main` calls it while the
/// process has one thread.
pub fn take_answer_out() {
    const NAME: &str = "STORE_TEST_ANSWER_OUT";
    let Some(path) = get(NAME) else { return };
    // SAFETY: at main's start; no other thread exists yet that could read the environment.
    unsafe { std::env::remove_var(NAME) };
    let new = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path);
    let file = new.and_then(|mut f| f.write_all(b"native\n").map(|()| f));
    let _ = ANSWER.set((path, file.ok()));
}

/// Says that Perl answers this call. The name of the note the launcher then leaves when it starts
/// Perl; None when nobody asked. An error: it could not be said. `why`: a word, or none.
pub fn answer_to_perl(why: &str) -> std::io::Result<Option<OsString>> {
    let Some((path, file)) = ANSWER.get() else {
        return Ok(None);
    };
    let mut file = file
        .as_ref()
        .ok_or_else(|| std::io::Error::other("no answer file"))?;
    let word = if why.is_empty() { "" } else { ": " };
    file.write_all(format!("to perl{word}{why}\n").as_bytes())?;
    let mut note = path.clone();
    note.push(".launcher");
    Ok(Some(note))
}

/// Any other environment variable (HOME, TZ, STORE_PLUGIN_ROOT, ...): clippy.toml refuses
/// std::env::var and var_os elsewhere, so a STORE_TEST_* name cannot skip `get`.
#[allow(clippy::disallowed_methods)] // the one reader of the rest of the environment
pub fn env(name: &str) -> Option<OsString> {
    assert!(
        !name.starts_with("STORE_TEST_"),
        "{name} is a test seam: seams::get"
    );
    std::env::var_os(name)
}

/// This process's whole environment, every entry as the OS lists it, in its order (STORE_TEST_*
/// and the Windows `=C:` entries included), for two uses only: the environment block of a child
/// that proc::run starts by its own name on Windows (`sys::spawn_own`), which std's
/// Command would otherwise build from the same list, and `__test plat_fs`'s `env` answer
/// (tools/native-test-check's run-own-start-args compares the environment two children read).
/// Never read a setting from it: `env` and `get` are the readers, and a STORE_TEST_* value here
/// is not gated by test mode.
#[allow(clippy::disallowed_methods)] // the one whole-environment read, for a child's block
pub fn whole_env_for_child() -> Vec<(OsString, OsString)> {
    std::env::vars_os().collect()
}

/// Runs STORE_TEST_NATIVE_DO's actions (test mode only; see the module text).
pub fn run_native_do(_argv: &[OsString]) {
    let Some(v) = get("STORE_TEST_NATIVE_DO") else {
        return;
    };
    let v = v.to_string_lossy().into_owned();
    for action in v.split(',') {
        if action.is_empty() {
            continue;
        }
        let (name, arg) = match action.split_once('=') {
            Some((n, a)) => (n, a),
            None => (action, ""),
        };
        run_action(name, arg);
    }
}

static LATER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The action `later=WHAT` left for a hook (see the module text).
pub fn run_later() {
    let Some(what) = LATER.get() else { return };
    match what.as_str() {
        "hang" => crate::exit::on_hook_panic(Box::new(|| {
            std::thread::sleep(std::time::Duration::from_secs(100));
        })),
        "again" => crate::exit::on_hook_panic(Box::new(|| panic!("planted panic in its row"))),
        _ => {}
    }
    panic!("planted panic (STORE_TEST_NATIVE_DO later={what})");
}

fn run_action(name: &str, arg: &str) {
    let mut out = std::io::stdout();
    match name {
        "print" => {
            let _ = out.write_all(arg.as_bytes());
            let _ = out.write_all(b"\n");
            let _ = out.flush();
        }
        "say" => crate::args::say(arg),
        "stderr" => {
            let mut e = std::io::stderr();
            let _ = e.write_all(arg.as_bytes());
            let _ = e.write_all(b"\n");
        }
        "stdin" => {
            let mut all = Vec::new();
            let _ = std::io::stdin().lock().read_to_end(&mut all);
            let _ = out.write_all(arg.as_bytes());
            let _ = out.write_all(&all);
            let _ = out.write_all(b"\n");
            let _ = out.flush();
        }
        "flood" => {
            let n: u64 = arg.parse().unwrap_or(0);
            let mut o = out.lock();
            for i in 0..n {
                if writeln!(o, "line {i} of the hook output").is_err() {
                    break;
                }
            }
            let _ = o.flush();
        }
        "perl" => crate::exit::exit(crate::corelib::handover::to_perl()),
        "sleep" => std::thread::sleep(secs(arg)),
        "child" => child(arg),
        "pid" => {
            let tmp = format!("{arg}.tmp");
            let wrote = std::fs::write(&tmp, format!("{}\n", std::process::id()))
                .and_then(|()| std::fs::rename(&tmp, arg));
            if let Err(e) = wrote {
                panic!("STORE_TEST_NATIVE_DO: pid={arg}: {e}");
            }
        }
        "eventmark" => crate::exit::mark_signals_at(arg.into()),
        "signal" => {
            let sent = match crate::plat::console_event_named(arg) {
                Some(ev) => crate::plat::console_event_self(ev),
                None => crate::plat::signal_self(arg),
            };
            if !sent {
                panic!("STORE_TEST_NATIVE_DO: no signal {arg} here");
            }
            // A signal sent to this process arrives at once; give the signal thread a moment.
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        "panic" => panic!("planted panic (STORE_TEST_NATIVE_DO)"),
        "later" => {
            let _ = LATER.set(arg.to_string());
        }
        #[allow(clippy::disallowed_methods)] // the seam's planted fatal error
        "abort" => std::process::abort(),
        "exit" => crate::exit::exit(arg.parse().unwrap_or(70)),
        "tmp" => {
            if let Err(e) = std::fs::write(arg, b"") {
                panic!("STORE_TEST_NATIVE_DO: tmp={arg}: {e}");
            }
            crate::exit::register(crate::exit::Cleanup::RemoveFile(arg.into()));
        }
        "cleanup" => {
            let f: Box<dyn FnOnce() + Send> = match arg {
                "panic" => Box::new(|| panic!("planted clean-up panic (STORE_TEST_NATIVE_DO)")),
                "hang" => Box::new(|| std::thread::sleep(std::time::Duration::from_secs(100))),
                "print" => Box::new(|| {
                    let mut o = std::io::stdout();
                    let _ = o.write_all(b"cleanup ran\n");
                    let _ = o.flush();
                }),
                _ => panic!("STORE_TEST_NATIVE_DO: no cleanup={arg}"),
            };
            crate::exit::register(crate::exit::Cleanup::Call(f));
        }
        "catch" => {
            let mut codes = [None; 3];
            for pair in arg.split('/') {
                let (n, c) = pair.split_once(':').unwrap_or((pair, ""));
                let at = ["TERM", "INT", "HUP"]
                    .iter()
                    .position(|x| *x == n)
                    .unwrap_or_else(|| panic!("STORE_TEST_NATIVE_DO: catch={arg}: no signal {n}"));
                codes[at] = Some(
                    c.parse()
                        .unwrap_or_else(|_| panic!("STORE_TEST_NATIVE_DO: catch={arg}: code {c}")),
                );
            }
            std::mem::forget(crate::exit::catch_signals(codes));
        }
        _ => panic!("STORE_TEST_NATIVE_DO: unknown action {name}"),
    }
}

/// `child=`'s argument: the sleep, and the child's own actions (each followed by a comma).
fn child_spec(arg: &str) -> (std::time::Duration, String) {
    let mut parts = arg.split(';');
    let wait = secs(parts.next().unwrap_or(""));
    let first: String = parts
        .filter(|a| !a.is_empty())
        .map(|a| format!("{a},"))
        .collect();
    (wait, first)
}

fn secs(arg: &str) -> std::time::Duration {
    std::time::Duration::from_secs_f64(arg.parse::<f64>().unwrap_or(0.0).clamp(0.0, 3600.0))
}

/// The slow child of util::run, through the real runner on every OS: this binary sleeping in
/// test mode (no `sleep` program needed, so the same seam runs on Windows), after the actions
/// given after `;`. proc::run takes util::run's catch and registers the group's clean-up
/// itself.
fn child(arg: &str) {
    let me = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => panic!("STORE_TEST_NATIVE_DO: child={arg}: no path to this binary: {e}"),
    };
    let (wait, first) = child_spec(arg);
    let o = crate::proc::run::Opts {
        timeout_ms: wait.as_millis() as u64 + 10_000,
        env: vec![
            ("STORE_TEST_MODE".into(), Some("1".into())),
            (
                "STORE_TEST_NATIVE_DO".into(),
                Some(format!("{first}sleep={},exit=0", wait.as_secs_f64()).into()),
            ),
        ],
        ..Default::default()
    };
    let argv = [me.into_os_string(), "status".into(), arg.into()];
    let r = crate::proc::run::run(&argv, &o);
    if !r.started {
        panic!("STORE_TEST_NATIVE_DO: child={arg}: cannot start this binary again");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn secs_parse() {
        assert_eq!(super::secs("1.5").as_millis(), 1500);
        assert_eq!(super::secs("x").as_millis(), 0);
        assert_eq!(super::secs("-3").as_millis(), 0);
    }

    #[test]
    fn whole_env_for_child_lists_the_environment() {
        let all = super::whole_env_for_child();
        let path = super::env("PATH");
        assert_eq!(
            all.iter()
                .find(|(k, _)| k == "PATH" || cfg!(windows) && k.eq_ignore_ascii_case("PATH"))
                .map(|(_, v)| v.clone()),
            path
        );
        assert!(all.iter().all(|(k, _)| !k.is_empty()));
    }

    #[test]
    fn marked_reads_a_regular_file_of_this_user_only() {
        let base = crate::testkit::fresh_dir("seams-mark").unwrap();
        std::fs::create_dir_all(base.join("plain")).unwrap();
        assert!(!super::marked(&base.join("plain")), "no marker");
        std::fs::write(base.join("plain").join(super::MARK), "stage\n").unwrap();
        assert!(
            super::marked(&base.join("plain")),
            "a regular file of this user"
        );
        std::fs::create_dir_all(base.join("dir").join(super::MARK)).unwrap();
        assert!(!super::marked(&base.join("dir")), "a folder is no marker");
        #[cfg(unix)]
        {
            std::fs::create_dir_all(base.join("link")).unwrap();
            std::os::unix::fs::symlink(
                base.join("plain").join(super::MARK),
                base.join("link").join(super::MARK),
            )
            .unwrap();
            assert!(
                !super::marked(&base.join("link")),
                "a link to a marker is none"
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn exe_root_is_three_folders_above_this_binary() {
        let exe = std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
        let want = exe.parent().unwrap().parent().unwrap().parent().unwrap();
        assert_eq!(super::exe_root().as_deref(), Some(want));
    }

    #[test]
    fn child_spec_parse() {
        let (w, first) = super::child_spec("30");
        assert_eq!((w.as_secs(), first.as_str()), (30, ""));
        let (w, first) = super::child_spec("0.5;pid=/t/p;catch=TERM:99/INT:99;");
        assert_eq!(w.as_millis(), 500);
        assert_eq!(first, "pid=/t/p,catch=TERM:99/INT:99,");
    }
}
