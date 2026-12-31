//! gitfacts: git facts for the skills (plugin/helper/lib/skills/gitfacts.pm `usable`, `git`, `line`,
//! `where`). Each call has 2 seconds. On a Mac where `git` is /usr/bin/git no git starts unless
//! `xcode-select -p` succeeds. The rule for that is this module's own, not corelib/git.rs's: here a
//! link to /usr/bin/git counts as another git, as in Perl.

use super::perl::{S, failed};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::fs;
use crate::proc::run;
use std::path::PathBuf;
use std::sync::OnceLock;

const TIMEOUT_MS: u64 = 2000;

fn opts() -> run::Opts {
    run::Opts {
        timeout_ms: TIMEOUT_MS,
        env: run::perl_route_env(),
        ..run::Opts::default()
    }
}

/// The program ended by itself with an exit code of its own: no signal, no time limit, no failed start.
fn ended(exit: i32) -> bool {
    matches!(exit, 0..=125 | 128)
}

/// The git to run, looked for once per process, and whether that could be told.
fn looked() -> &'static (Option<PathBuf>, bool) {
    static BIN: OnceLock<(Option<PathBuf>, bool)> = OnceLock::new();
    BIN.get_or_init(|| {
        let bin = which("git");
        let stub = cfg!(target_os = "macos")
            && bin.as_deref() == Some(std::path::Path::new("/usr/bin/git"));
        if !stub {
            return (bin, true);
        }
        let exit = run::run(&["xcode-select".into(), "-p".into()], &opts()).exit;
        (bin.filter(|_| exit == 0), ended(exit))
    })
}

/// The git to run.
pub fn usable() -> Option<&'static PathBuf> {
    looked().0.as_ref()
}

/// skills::util::which: an empty part of PATH is no folder, and a folder is no program.
pub(super) fn which(name: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        return run::which(name);
    }
    let path = util::env("PATH").unwrap_or_default();
    let mut dirs = path.split(|&c| c == b':').filter(|d| !d.is_empty());
    dirs.find_map(|d| {
        let p = fs::path(&util::join(&[d, b"/", name.as_bytes()]));
        (run::executable(&p) && !p.is_dir()).then_some(p)
    })
}

/// skills::gitfacts::git: git's exit code (-1: it did not start) and what it printed.
fn run_git(cwd: &[u8], args: &[std::ffi::OsString]) -> (i32, Vec<u8>) {
    // Perl starts it by its name, so the PATH is searched once more
    if usable().is_none() {
        return (-1, Vec::new());
    }
    util::trace("git");
    let mut argv = vec!["git".into(), "-C".into(), util::os_word(cwd)];
    argv.extend_from_slice(args);
    let r = run::run(&argv, &opts());
    (r.exit, r.out)
}

/// skills::gitfacts::git: `git -C <cwd> <args>`: what it printed, or None when it did not end with 0.
pub fn git(cwd: &[u8], args: &[&str]) -> Option<S> {
    let args: Vec<_> = args.iter().map(std::ffi::OsString::from).collect();
    let (exit, out) = run_git(cwd, &args);
    (exit == 0).then(|| S::text(&out))
}

/// [`git`] for a reader that must not take a lost answer for "nothing there": a call that did not end by
/// itself is noted ([`failed`]). (Perl reads what a git killed by a signal had printed, and nothing at the
/// time limit.)
pub fn git_sure(cwd: &[u8], args: &[&str]) -> Option<S> {
    if usable().is_none() {
        if !looked().1 {
            failed("whether git can run");
        }
        return None;
    }
    let args: Vec<_> = args.iter().map(std::ffi::OsString::from).collect();
    let (exit, out) = run_git(cwd, &args);
    if !ended(exit) {
        failed("a git call that did not end by itself");
    }
    (exit == 0).then(|| S::text(&out))
}

/// skills::gitfacts::check_ignore: whether git ignores the path; None when it does not say.
pub fn check_ignore(top: Option<&PStr>, path: &PStr) -> Option<bool> {
    let args = ["check-ignore", "-q", "--"].map(std::ffi::OsString::from);
    let args = [&args[..], &[util::os_word(&path.b)]].concat();
    match run_git(&top?.b, &args).0 {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

/// How a git call went. `cut`: its output reached the cap, so its end may be missing.
#[derive(Clone, Debug)]
pub struct Ran {
    /// git's exit code; -1 when it did not start or ran out of time, 128 + N when signal N ended it.
    pub exit: i32,
    pub out: S,
    pub timed_out: bool,
    pub cut: bool,
}

impl Ran {
    /// It ended in time and its output is all there.
    pub fn whole(&self) -> bool {
        !self.timed_out && !self.cut
    }

    /// [`line`] of a call that ended with 0.
    pub fn line(&self) -> Option<S> {
        line((self.exit == 0).then(|| self.out.clone()))
    }
}

/// skills::gitfacts::git with all it answers; `last`: one more word, as bytes.
pub fn ran(cwd: &[u8], args: &[&str], last: Option<&[u8]>) -> Ran {
    if usable().is_none() {
        return Ran {
            exit: -1,
            out: S::default(),
            timed_out: false,
            cut: false,
        };
    }
    util::trace("git");
    let mut argv = vec!["git".into(), "-C".into(), util::os_word(cwd)];
    argv.extend(args.iter().map(std::ffi::OsString::from));
    argv.extend(last.map(util::os_word));
    let o = opts();
    let r = run::run(&argv, &o);
    Ran {
        exit: r.exit,
        out: S::text(&r.out),
        timed_out: r.timed_out,
        cut: r.out.len() >= o.max_out,
    }
}

/// skills::gitfacts::line: an answer without the white space at its end; None for an empty one.
pub fn line(r: Option<S>) -> Option<S> {
    let v = r?.with(r"\s+\z", "", "");
    (!v.is_empty()).then_some(v)
}

/// `skills::gitfacts::where($cwd)->{repo}`: the name of the repository's folder, else of `cwd`.
/// Asked by [`git_sure`].
pub fn repo(cwd: &[u8]) -> S {
    let ask = |args: &[&str]| line(git_sure(cwd, args)).map(|l| util::posix_form(&l.0.b));
    let Some(top) = ask(&["rev-parse", "--show-toplevel"]) else {
        return S::text(&basename(&abs(cwd)));
    };
    let common = ask(&["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    let common = common.unwrap_or_else(|| {
        let c = ask(&["rev-parse", "--git-common-dir"]).unwrap_or_else(|| b".git".to_vec());
        if util::is_abs(&c) {
            c
        } else {
            util::join(&[&top, b"/", &c])
        }
    });
    S::text(&basename(&fs::dirname(&abs(&common))))
}

/// `skills::util::abs_path($p) // $p`.
fn abs(p: &[u8]) -> Vec<u8> {
    fs::real_path(p).unwrap_or_else(|| p.to_vec())
}

/// File::Basename::basename: slashes at the end count for nothing.
fn basename(p: &[u8]) -> Vec<u8> {
    let mut p = p;
    while let [rest @ .., b'/'] = p
        && !rest.is_empty()
    {
        p = rest;
    }
    if p == b"/" {
        b"/".to_vec()
    } else {
        fs::basename(p)
    }
}
