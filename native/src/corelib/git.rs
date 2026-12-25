//! git: read-only git facts with time limits (plugin/helper/lib/git.pm). `git::measure` is not
//! here: no slice A command calls it.
//!
//! Every function takes the git to ask as a [`Git`]: [`Host`] is the machine's, a check's own one
//! answers with canned output (the vectors roots_guard and w_root_check). On a Mac where `git` is
//! /usr/bin/git, no git starts unless `xcode-select -p` succeeds: without the Command Line Tools
//! that file is a stub that opens a dialog.

use super::util;
use crate::jsonc::PStr;
use crate::plat::fs;
use crate::proc::run::{self, Outcome};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// git::cmd's default time limit.
pub const TIMEOUT_MS: u64 = 2000;

/// One git call: `git -C <cwd> <args>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub cwd: Vec<u8>,
    pub args: Vec<Vec<u8>>,
    /// None: nothing to read.
    pub stdin: Option<Vec<u8>>,
    pub timeout_ms: u64,
}

pub trait Git {
    /// git::available.
    fn available(&self) -> bool;
    /// git::cmd; None when git is unavailable. `out` is the bytes git printed.
    fn call(&self, c: &Call) -> Option<Outcome>;
}

/// The machine's git.
pub struct Host;

impl Git for Host {
    fn available(&self) -> bool {
        bin().is_some()
    }

    fn call(&self, c: &Call) -> Option<Outcome> {
        let bin = bin()?;
        util::trace("git");
        let mut argv = vec![
            bin.as_os_str().to_owned(),
            "-C".into(),
            util::os_word(&c.cwd),
        ];
        argv.extend(c.args.iter().map(|a| util::os_word(a)));
        let mut env = run::perl_route_env();
        env.extend([
            ("GIT_OPTIONAL_LOCKS".into(), Some("0".into())),
            ("LC_ALL".into(), Some("C".into())),
            ("GIT_TERMINAL_PROMPT".into(), Some("0".into())),
        ]);
        Some(run::run(
            &argv,
            &run::Opts {
                timeout_ms: c.timeout_ms,
                stdin: c.stdin.clone(),
                env,
                ..run::Opts::default()
            },
        ))
    }
}

/// The git to run, looked for once per process; None: unavailable.
fn bin() -> Option<&'static Path> {
    static BIN: OnceLock<Option<PathBuf>> = OnceLock::new();
    BIN.get_or_init(|| run::which("git").filter(|b| usable(b)))
        .as_deref()
}

#[cfg(target_os = "macos")]
fn usable(bin: &Path) -> bool {
    let stub = Path::new("/usr/bin/git");
    let real = fs::real_path(&fs::os_text(bin.as_os_str()));
    if bin != stub && real.as_deref() != Some(b"/usr/bin/git") {
        return true;
    }
    // the second: outside PATH too
    let xs = ["xcode-select", "/usr/bin/xcode-select"];
    let Some(xs) = xs.into_iter().find_map(run::which) else {
        return false;
    };
    let o = run::Opts {
        timeout_ms: 2000,
        env: run::perl_route_env(),
        ..run::Opts::default()
    };
    run::run(&[xs.into_os_string(), "-p".into()], &o).exit == 0
}

#[cfg(not(target_os = "macos"))]
fn usable(_bin: &Path) -> bool {
    true
}

fn words(args: &[&str]) -> Vec<Vec<u8>> {
    args.iter().map(|a| a.as_bytes().to_vec()).collect()
}

/// check_ignore's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ignored {
    Yes,
    No,
    /// Perl's -1.
    TimedOut,
    /// Perl's undef: no git, or an error.
    Unknown,
}

/// git::check_ignore: `check-ignore -q --no-index <path>` in a work tree.
pub fn check_ignore(git: &dyn Git, wt: &[u8], path: &[u8], timeout_ms: u64) -> Ignored {
    let mut args = words(&["check-ignore", "-q", "--no-index"]);
    args.push(path.to_vec());
    let r = git.call(&Call {
        cwd: wt.to_vec(),
        args,
        stdin: None,
        timeout_ms,
    });
    match r {
        None => Ignored::Unknown,
        Some(r) if r.timed_out => Ignored::TimedOut,
        Some(r) if r.exit == 0 => Ignored::Yes,
        Some(r) if r.exit == 1 => Ignored::No,
        Some(_) => Ignored::Unknown,
    }
}

/// check_ignore_forms' answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Forms {
    /// Per path asked, in order: Some(`source\0line\0pattern`) of the pattern that ignores it, or
    /// None (not ignored).
    Answers(Vec<Option<Vec<u8>>>),
    TimedOut,
    Unknown,
}

/// git::check_ignore_forms: one `check-ignore -v -n -z --stdin --no-index` call for all paths. git
/// prints four NUL-ended fields per path; output of another shape is `Unknown`. A `!` pattern and
/// an empty line or pattern field mean not ignored.
pub fn check_ignore_forms(git: &dyn Git, wt: &[u8], paths: &[Vec<u8>], timeout_ms: u64) -> Forms {
    let mut stdin = Vec::new();
    for p in paths {
        stdin.extend_from_slice(p);
        stdin.push(0);
    }
    let r = match git.call(&Call {
        cwd: wt.to_vec(),
        args: words(&["check-ignore", "-v", "-n", "-z", "--stdin", "--no-index"]),
        stdin: Some(stdin),
        timeout_ms,
    }) {
        None => return Forms::Unknown,
        Some(r) if r.timed_out => return Forms::TimedOut,
        Some(r) if r.exit != 0 && r.exit != 1 => return Forms::Unknown,
        Some(r) => r,
    };
    let mut f: Vec<&[u8]> = r.out.split(|&c| c == 0).collect();
    if f.last().is_some_and(|l| l.is_empty()) {
        f.pop();
    }
    if paths.is_empty() || f.len() != 4 * paths.len() {
        return Forms::Unknown;
    }
    Forms::Answers(
        f.as_chunks::<4>()
            .0
            .iter()
            .map(|[src, line, pat, _]| {
                (!line.is_empty() && !pat.is_empty() && pat[0] != b'!')
                    .then(|| util::join(&[src, b"\0", line, b"\0", pat]))
            })
            .collect(),
    )
}

/// where's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Where {
    pub in_git: bool,
    /// No git to ask.
    pub unavailable: bool,
    /// The first call ran out of time.
    pub timeout: bool,
    /// The repository's folder name; outside git, the cwd's.
    pub repo: Option<Vec<u8>>,
    pub common_dir: Option<Vec<u8>>,
    pub toplevel: Option<Vec<u8>>,
    pub head: Option<Vec<u8>>,
    /// None on a detached HEAD.
    pub branch: Option<PStr>,
}

/// git::where: the repository a folder is in, by one or two calls and one for the branch.
pub fn where_is(git: &dyn Git, cwd: Option<&[u8]>, timeout_ms: u64) -> Where {
    let mut res = Where {
        repo: cwd.map(fs::basename),
        ..Where::default()
    };
    if !git.available() {
        res.unavailable = true;
        return res;
    }
    let Some(cwd) = cwd.filter(|c| fs::path(c).is_dir()) else {
        return res;
    };
    let call = |args: &[&str]| {
        git.call(&Call {
            cwd: cwd.to_vec(),
            args: words(args),
            stdin: None,
            timeout_ms,
        })
    };
    let Some(r) = call(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-common-dir",
        "--show-toplevel",
        "HEAD",
    ]) else {
        res.unavailable = true;
        return res;
    };
    if r.timed_out {
        res.timeout = true;
        return res;
    }
    let owned = |out: &[u8]| -> Vec<Vec<u8>> {
        util::split(out, b'\n').iter().map(|l| l.to_vec()).collect()
    };
    let mut l = owned(&r.out);
    if r.exit != 0 && l.len() < 2 {
        // a git without --path-format, or a repository with no commit that printed nothing
        let r2 = call(&["rev-parse", "--git-common-dir", "--show-toplevel"]);
        let Some(r2) = r2.filter(|r| r.exit == 0) else {
            return res;
        };
        l = owned(&r2.out);
        if let Some(first) = l.first_mut() {
            *first = fs::clean_path(&util::posix_form(first), Some(cwd)).unwrap_or_default();
        }
    }
    if l.len() < 2 {
        return res;
    }
    res.in_git = true;
    let common = util::posix_form(&l[0]);
    res.toplevel = Some(util::posix_form(&l[1]));
    res.head = l
        .get(2)
        .filter(|h| {
            (7..=64).contains(&h.len()) && h.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        })
        .cloned();
    let mut cd = common.as_slice();
    while let [rest @ .., b'/'] = cd {
        cd = rest;
    }
    res.repo = Some(fs::basename(&fs::dirname(cd)));
    res.common_dir = Some(common);
    res.branch = call(&["symbolic-ref", "--short", "-q", "HEAD"])
        .filter(|b| b.exit == 0)
        .map(|b| util::trim_end(&util::text(&b.out)));
    res
}
