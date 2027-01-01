//! A call that belongs to Perl: the launcher runs it again with STORE_HELPER=perl, in this
//! process's place.
//!
//! When: the settings hold a pattern that Perl may take and this helper does not support
//! (rc.rs `NeedsPerl`), or `smoke` a baseline of that kind (cmd/smoke.rs). `RunCtx::init` finds that
//! before stdin is read and before anything is written or printed, as smoke does, so the second run
//! is the whole call: the same arguments byte for byte, the same environment (but for `ROOT`),
//! folder and stdin, and its exit code is the call's. A hook's STORE_LAUNCHER_PARENT stays for the
//! launcher, which takes it out: Perl's walk to Claude Code then starts where the first launcher's does.
//!
//! No loop: STORE_HELPER=perl never routes to this helper (src/launcher.tmpl), and a call that has
//! it already is refused here. Without a perl the launcher answers `REFUSED: helper-runtime`, exit
//! 3; so does this helper when it cannot start the launcher. Never an answer about the text.
//! A `hook` that cannot start it prints nothing and exits 0.
//!
//! unix: exec of `/bin/sh <launcher> ...` (as main.pl runs the launcher), so signals, the process id
//! and the streams stay the caller's business; a signal caught here is back at its default.
//! Windows: a child with this process's streams, waited for: the launcher under the `sh` on PATH (Git
//! Bash's, which started this helper), whose `perl` is the one that shell finds; without one, and only
//! once Windows routes, the Windows entry beside the launcher (`<launcher>.exe`, src/entry/), which needs
//! no shell on PATH and finds Git Bash's Perl itself. Perl there takes only a path that starts with `/`
//! for a whole one, so the paths among the arguments go on as Git Bash spells them (entry/border.rs).
//!
//! In test mode the call says so first, in the file STORE_TEST_ANSWER_OUT names, and the launcher gets
//! a STORE_RECORD_NOTE of its own (seams.rs `answer_to_perl`): the first launcher's note names the
//! helper it picked, which was this one.

use super::ctx::{Ctx, LAUNCHER_DIR};
use super::util;
use crate::plat::fs;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const SWITCH: &str = "STORE_HELPER";
const PERL: &str = "perl";
/// What src/launcher.tmpl sets for this helper alone (store_native). The launcher finds its root
/// itself and the Perl helper never reads this, so on the Perl route no child sees it.
const ROOT: &str = "STORE_PLUGIN_ROOT";

/// Runs this call in Perl; on unix it returns only when that cannot start. The exit code.
pub fn to_perl() -> i32 {
    to_perl_for("")
}

/// `to_perl` with a word for the runner's file (seams.rs) that says why the call is Perl's by design.
pub fn to_perl_for(why: &str) -> i32 {
    crate::exit::flush_out();
    let again = util::env(SWITCH).is_some_and(|v| v == PERL.as_bytes());
    let started = Ctx::of_process().filter(|_| !again).and_then(|ctx| {
        let file = launcher(&ctx);
        let way = way(&fs::path(&file))?;
        let note = crate::seams::answer_to_perl(why).ok()?;
        let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
        start(way, &argv, note)
    });
    started.unwrap_or_else(|| {
        if crate::exit::hook_mode() {
            // a hook never fails its session: nothing printed, the payload read, exit 0
            let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
            return 0;
        }
        crate::args::say("REFUSED: helper-runtime");
        3
    })
}

/// What the launcher gets: this call's environment, Perl picked, without `ROOT`.
fn environment(c: &mut std::process::Command, note: Option<OsString>) {
    c.env(SWITCH, PERL).env_remove(ROOT);
    if let Some(note) = note {
        c.env("STORE_RECORD_NOTE", note);
    }
}

/// The launcher's file. `Ctx::launcher` is the text Perl writes for it, whose bytes are another
/// file's for a name outside ASCII.
fn launcher(ctx: &Ctx) -> Vec<u8> {
    let dir = LAUNCHER_DIR.as_bytes();
    util::join(&[&ctx.root, b"/", dir, b"/", &ctx.brand.b, b"-store"])
}

/// What runs the call again.
#[derive(Debug, PartialEq)]
enum Way {
    /// The launcher's script under this shell.
    Shell(PathBuf, PathBuf),
    Entry(PathBuf),
}

/// A shell that cannot read its script ends with 127, so one is taken only for a script that opens.
#[cfg(unix)]
fn way(launcher: &Path) -> Option<Way> {
    std::fs::File::open(launcher).ok()?;
    Some(Way::Shell("/bin/sh".into(), launcher.to_path_buf()))
}

#[cfg(windows)]
fn way(launcher: &Path) -> Option<Way> {
    let mut entry = launcher.as_os_str().to_os_string();
    entry.push(".exe");
    let script = std::fs::File::open(launcher).is_ok();
    let sh = script.then(|| crate::proc::run::which("sh")).flatten();
    let entry = Some(PathBuf::from(entry)).filter(|e| e.is_file());
    windows_way(
        launcher,
        sh.map(Into::into),
        entry,
        crate::entry::table::WINDOWS_ROUTED,
    )
}

/// `sh`: the one on PATH, when the launcher's script opens; `entry`: when it is there.
#[cfg(any(windows, test))]
fn windows_way(
    launcher: &Path,
    sh: Option<PathBuf>,
    entry: Option<PathBuf>,
    routed: bool,
) -> Option<Way> {
    match sh {
        Some(sh) => Some(Way::Shell(sh, launcher.to_path_buf())),
        None => entry.filter(|_| routed).map(Way::Entry),
    }
}

#[cfg(unix)]
fn start(way: Way, argv: &[OsString], note: Option<OsString>) -> Option<i32> {
    use std::os::unix::process::CommandExt;
    let Way::Shell(sh, launcher) = way else {
        return None;
    };
    let mut c = std::process::Command::new(sh);
    c.arg(launcher).args(argv);
    environment(&mut c, note);
    let _ = c.exec();
    None
}

#[cfg(windows)]
fn start(way: Way, argv: &[OsString], note: Option<OsString>) -> Option<i32> {
    use std::os::windows::process::CommandExt;
    // every argument in quotes: an MSYS program expands an unquoted * or ? itself. The launcher finds its
    // root by the `/` in its own name, so that one has no backslash.
    let mut c = match way {
        Way::Entry(e) => std::process::Command::new(e),
        Way::Shell(sh, launcher) => {
            let mut c = std::process::Command::new(sh);
            c.raw_arg(quoted(crate::plat::out_path(launcher).as_os_str()));
            c
        }
    };
    let words: Vec<Vec<u8>> = argv.iter().map(|a| fs::os_text(a)).collect();
    for (new, a) in crate::entry::border::to_git_bash(&words).iter().zip(argv) {
        // (one that stays keeps its own characters)
        let new = new.as_ref();
        let new = new.map(|b| OsString::from(String::from_utf8_lossy(b).into_owned()));
        c.raw_arg(quoted(new.as_ref().unwrap_or(a)));
    }
    environment(&mut c, note);
    let st = c.status().ok()?;
    Some(st.code().unwrap_or(crate::NOT_PORTED_EXIT))
}

/// An argument in double quotes, as a Windows program reads its command line: a backslash counts
/// only before a quote.
#[cfg(windows)]
fn quoted(a: &std::ffi::OsStr) -> OsString {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let mut out = vec![u16::from(b'"')];
    let mut slashes = 0;
    for c in a.encode_wide() {
        if c == u16::from(b'"') {
            out.extend(std::iter::repeat_n(u16::from(b'\\'), slashes + 1));
        }
        slashes = if c == u16::from(b'\\') {
            slashes + 1
        } else {
            0
        };
        out.push(c);
    }
    out.extend(std::iter::repeat_n(u16::from(b'\\'), slashes));
    out.push(u16::from(b'"'));
    OsString::from_wide(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_first_and_the_entry_only_once_windows_routes() {
        let (l, sh, e) = (
            Path::new("l"),
            || Some("sh".into()),
            || Some("l.exe".into()),
        );
        let shell = Some(Way::Shell("sh".into(), "l".into()));
        for routed in [false, true] {
            assert_eq!(windows_way(l, sh(), e(), routed), shell);
            assert_eq!(windows_way(l, sh(), None, routed), shell);
            assert_eq!(windows_way(l, None, None, routed), None);
        }
        // (no `sh`, or a script that does not open)
        assert_eq!(
            windows_way(l, None, e(), true),
            Some(Way::Entry("l.exe".into()))
        );
        assert_eq!(windows_way(l, None, e(), false), None);
    }
}
