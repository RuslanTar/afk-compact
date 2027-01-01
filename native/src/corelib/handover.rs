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
//! Windows: a child with this process's streams, waited for: the Windows entry beside the launcher
//! (`<launcher>.exe`, src/entry/) where the plugin has one, which needs no shell on PATH and finds Git
//! Bash's Perl itself; else the launcher under the `sh` on PATH (Git Bash's, which started this helper). Perl there takes only a path that starts with `/` for a whole one, so a drive path
//! that a path flag or a bare word names is handed on as Git Bash spells it (`/c/x`).
//!
//! In test mode the call says so first, in the file STORE_TEST_ANSWER_OUT names, and the launcher gets
//! a STORE_RECORD_NOTE of its own (seams.rs `answer_to_perl`): the first launcher's note names the
//! helper it picked, which was this one.

use super::ctx::{Ctx, LAUNCHER_DIR};
use super::util;
use crate::plat::fs;
use std::ffi::OsString;
use std::path::Path;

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
        let file = fs::path(&file);
        // a shell that cannot read its script ends with 127
        std::fs::File::open(&file).ok()?;
        let note = crate::seams::answer_to_perl(why).ok()?;
        let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
        start(&file, &argv, note)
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

/// The arguments as Perl under Git Bash reads them: the module text. Other flags' values are texts.
#[cfg(any(windows, test))]
fn for_git_bash(argv: &[Vec<u8>]) -> Vec<Vec<u8>> {
    use crate::plat::OsKind;
    let path = |v: &[u8]| -> Option<Vec<u8>> {
        let t = crate::skills::prune_paths::told(v, OsKind::Windows)?;
        let drive = t[1] == b':' && v[0] != b'/';
        drive.then(|| [b"/", t[..1].to_ascii_lowercase().as_slice(), &t[2..]].concat())
    };
    let is_path = |f: &[u8]| crate::args::PATH_FLAGS.iter().any(|p| p.as_bytes() == f);
    let mut out = Vec::with_capacity(argv.len());
    // the flag whose value may come next
    let mut flag: Option<&[u8]> = None;
    for a in argv {
        let named = a.strip_prefix(b"--");
        let new = match (named, flag) {
            (Some(f), _) => f.iter().position(|&c| c == b'=').and_then(|i| {
                let v = path(&f[i + 1..]).filter(|_| is_path(&f[..i]))?;
                Some([b"--", &f[..=i], &v].concat())
            }),
            (None, Some(f)) => path(a).filter(|_| is_path(f)),
            (None, None) => path(a),
        };
        flag = named.filter(|f| !f.contains(&b'='));
        out.push(new.unwrap_or_else(|| a.clone()));
    }
    out
}

#[cfg(unix)]
fn start(launcher: &Path, argv: &[OsString], note: Option<OsString>) -> Option<i32> {
    use std::os::unix::process::CommandExt;
    let mut c = std::process::Command::new("/bin/sh");
    c.arg(launcher).args(argv);
    environment(&mut c, note);
    let _ = c.exec();
    None
}

#[cfg(windows)]
fn start(launcher: &Path, argv: &[OsString], note: Option<OsString>) -> Option<i32> {
    use std::os::windows::process::CommandExt;
    let mut entry = launcher.as_os_str().to_os_string();
    entry.push(".exe");
    let entry = Some(std::path::PathBuf::from(entry)).filter(|e| e.is_file());
    let shell = entry.is_none();
    let mut c = match entry {
        Some(e) => std::process::Command::new(e),
        None => std::process::Command::new(crate::proc::run::which("sh")?),
    };
    // every argument in quotes: an MSYS program expands an unquoted * or ? itself. The launcher finds its
    // root by the `/` in its own name, so that one has no backslash.
    let launcher = crate::plat::out_path(launcher.to_path_buf());
    if shell {
        c.raw_arg(quoted(launcher.as_os_str()));
    }
    let words: Vec<Vec<u8>> = argv.iter().map(|a| fs::os_text(a)).collect();
    for ((new, was), a) in for_git_bash(&words).iter().zip(&words).zip(argv) {
        // (one that stays keeps its own characters)
        let new = (new != was).then(|| OsString::from(String::from_utf8_lossy(new).into_owned()));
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
    #[test]
    fn paths_as_git_bash_spells_them() {
        let f = |l: &[&str]| {
            let l: Vec<Vec<u8>> = l.iter().map(|x| x.as_bytes().to_vec()).collect();
            let out = super::for_git_bash(&l);
            let out: Vec<String> = out
                .into_iter()
                .map(|x| String::from_utf8(x).unwrap())
                .collect();
            out.join("|")
        };
        assert_eq!(
            f(&["risk", "--cmd-file", r"C:\t\a b.txt"]),
            "risk|--cmd-file|/c/t/a b.txt"
        );
        assert_eq!(
            f(&["risk", "--cmd-file=D:/t/x", "--cwd", "d:/r"]),
            "risk|--cmd-file=/d/t/x|--cwd|/d/r"
        );
        assert_eq!(
            f(&["measure", "C:/h.md", "--json"]),
            "measure|/c/h.md|--json"
        );
        // a text stays, and a path that Git Bash reads already
        for l in [
            &["queue-add", "--question", "C:/x or D:/y?"][..],
            &["begin", "--topic", "C:/x"],
            &["begin", "--topic=C:/x"],
            &["risk", "--cmd-file", "/c/x", "--cwd", "rel/x"],
            &["risk", "--cmd-file", "C:x"],
            &["log", "{\"a\":\"C:/x\"}"],
        ] {
            assert_eq!(f(l), l.join("|"));
        }
    }
}
