//! git: read-only git facts with time limits (plugin/helper/lib/git.pm).
//!
//! Every function takes the git to ask as a [`Git`]: [`Host`] is the machine's, a check's own one
//! answers with canned output (the vectors roots_guard and w_root_check). On a Mac where `git` is
//! /usr/bin/git, no git starts unless `xcode-select -p` succeeds: without the Command Line Tools
//! that file is a stub that opens a dialog.

use super::hook::limit;
use super::util;
use crate::jsonc::PStr;
use crate::plat::fs;
use crate::proc::run::{self, Outcome};
use crate::timefmt;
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
    /// `call`, and whether it ran out of a time that was less than it asked for (hook/limit.rs).
    fn call_cut(&self, c: &Call) -> (Option<Outcome>, bool) {
        (self.call(c), false)
    }
}

/// The machine's git.
pub struct Host;

impl Git for Host {
    fn available(&self) -> bool {
        bin(limit::for_child).is_some()
    }

    fn call(&self, c: &Call) -> Option<Outcome> {
        Some(started(bin(limit::for_child)?, c))
    }
}

/// The same for the root checks: `xcode-select` has all its time there, however late the hook is. A root
/// that no git was asked about is refused.
pub struct Whole;

impl Git for Whole {
    fn available(&self) -> bool {
        bin(Some).is_some()
    }

    fn call(&self, c: &Call) -> Option<Outcome> {
        Some(started(bin(Some)?, c))
    }
}

fn started(bin: &Path, c: &Call) -> Outcome {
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
    run::run(
        &argv,
        &run::Opts {
            timeout_ms: c.timeout_ms,
            stdin: c.stdin.clone(),
            env,
            ..run::Opts::default()
        },
    )
}

/// The git to run, looked for once per process; None: unavailable. `time`: what the look may take of the
/// time it asks for; one that this cut says nothing of git, and is not kept.
fn bin(time: fn(u64) -> Option<u64>) -> Option<&'static Path> {
    static BIN: OnceLock<Option<PathBuf>> = OnceLock::new();
    if let Some(known) = BIN.get() {
        return known.as_deref();
    }
    let found = match run::which("git") {
        Some(b) => usable(&b, time)?.then_some(b),
        None => None,
    };
    BIN.get_or_init(|| found).as_deref()
}

/// Whether that git is no stub; None: the look was cut.
#[cfg(target_os = "macos")]
fn usable(bin: &Path, time: fn(u64) -> Option<u64>) -> Option<bool> {
    const ASK_MS: u64 = 2000;
    let stub = Path::new("/usr/bin/git");
    let real = fs::real_path(&fs::os_text(bin.as_os_str()));
    if bin != stub && real.as_deref() != Some(b"/usr/bin/git") {
        return Some(true);
    }
    // the second: outside PATH too
    let xs = run::which("xcode-select").or_else(|| {
        let own = PathBuf::from("/usr/bin/xcode-select");
        run::executable(&own).then_some(own)
    });
    let Some(xs) = xs else {
        return Some(false);
    };
    let timeout_ms = time(ASK_MS)?;
    let o = run::Opts {
        timeout_ms,
        env: run::perl_route_env(),
        ..run::Opts::default()
    };
    let r = run::run(&[xs.into_os_string(), "-p".into()], &o);
    let cut = r.timed_out && timeout_ms < ASK_MS;
    (!cut).then_some(r.exit == 0)
}

#[cfg(not(target_os = "macos"))]
fn usable(_bin: &Path, _time: fn(u64) -> Option<u64>) -> Option<bool> {
    Some(true)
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

/// measure's status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    Ok,
    Timeout,
    Unavailable,
    #[default]
    NotGit,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Timeout => "timeout",
            Status::Unavailable => "unavailable",
            Status::NotGit => "not-git",
        }
    }
}

/// measure's answer. All but `status` and `ms` are set for [`Status::Ok`] alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measure {
    pub status: Status,
    /// None on a detached HEAD.
    pub branch: Option<PStr>,
    /// 12 digits; None with no commit.
    pub head: Option<Vec<u8>>,
    /// The first 20 lines of `git status --porcelain`.
    pub porcelain: Vec<PStr>,
    /// How many lines there are.
    pub count: usize,
    pub ahead: u64,
    pub behind: u64,
    /// `set`, `none` or `gone`; ahead and behind are known for `set` alone.
    pub upstream: &'static str,
    /// `merge` or `rebase` while one is under way.
    pub op: Option<&'static str>,
    pub toplevel: Option<Vec<u8>>,
    pub ms: i64,
}

/// `git status --branch`'s first line after `## `.
struct Head {
    branch: Option<PStr>,
    ahead: u64,
    behind: u64,
    upstream: &'static str,
}

fn head_line(rest: &PStr) -> Head {
    let own = |b: &[u8]| PStr {
        b: b.to_vec(),
        utf8: rest.utf8,
    };
    // s/ \[([^\]]*)\]$//
    let (mut b, mut track) = (&rest.b[..], &b""[..]);
    if let Some(body) = b.strip_suffix(b"]") {
        let from = body.iter().rposition(|&c| c == b']').map_or(0, |i| i + 1);
        if let Some(at) = body[from..].windows(2).position(|w| w == b" [") {
            (b, track) = (&b[..from + at], &body[from + at + 2..]);
        }
    }
    b = b.strip_prefix(b"No commits yet on ").unwrap_or(b);
    let dots = b.windows(3).position(|w| w == b"...");
    let (name, up) = dots.map_or((b, &b""[..]), |i| (&b[..i], &b[i + 3..]));
    let number = |word: &[u8]| {
        let at = track.windows(word.len()).position(|w| w == word);
        let (n, _) = util::digits(&track[at? + word.len()..]);
        std::str::from_utf8(n).ok()?.parse().ok()
    };
    Head {
        branch: (!b.is_empty() && !name.starts_with(b"HEAD")).then(|| own(name)),
        ahead: number(b"ahead ").unwrap_or(0),
        behind: number(b"behind ").unwrap_or(0),
        upstream: match (up, track) {
            (b"", _) => "none",
            (_, b"gone") => "gone",
            _ => "set",
        },
    }
}

/// git::measure: the work tree's state, by three calls within `budget_ms` (each gets at least 50 ms;
/// None: 2000).
pub fn measure(git: &dyn Git, cwd: Option<&[u8]>, budget_ms: Option<i64>) -> Measure {
    let t0 = timefmt::clock_ms();
    let deadline = t0 + budget_ms.unwrap_or(2000);
    let left = || (deadline - timefmt::clock_ms()).max(50).unsigned_abs();
    let ends = |status: Status| Measure {
        status,
        ms: timefmt::clock_ms() - t0,
        ..Measure::default()
    };
    let at_once = |status: Status| Measure {
        ms: 0,
        ..ends(status)
    };
    if !git.available() {
        return at_once(Status::Unavailable);
    }
    let Some(cwd) = cwd.filter(|c| fs::path(c).is_dir()) else {
        return at_once(Status::NotGit);
    };
    let asked = |args: &[&str]| Call {
        cwd: cwd.to_vec(),
        args: words(args),
        stdin: None,
        timeout_ms: left(),
    };
    let call = |args: &[&str]| git.call(&asked(args));
    let Some(r) = call(&[
        "status",
        "--porcelain=v1",
        "--branch",
        "--untracked-files=normal",
    ]) else {
        return at_once(Status::Unavailable);
    };
    if r.timed_out || timefmt::clock_ms() >= deadline {
        return ends(Status::Timeout);
    }
    if r.exit != 0 {
        return ends(Status::NotGit);
    }
    let text = util::text(&r.out);
    let own = |b: &[u8]| PStr {
        b: b.to_vec(),
        utf8: text.utf8,
    };
    let mut lines = util::split(&text.b, b'\n');
    let mut first = None;
    if let Some(l) = lines.first().and_then(|l| l.strip_prefix(b"## ")) {
        first = Some(head_line(&own(l)));
        lines.remove(0);
    }
    let first = first.unwrap_or(Head {
        branch: None,
        ahead: 0,
        behind: 0,
        upstream: "none",
    });
    let h = call(&["rev-parse", "--short=12", "HEAD"]);
    if h.as_ref().is_some_and(|h| h.timed_out) {
        return ends(Status::Timeout);
    }
    let word = |b: &[u8]| -> Option<Vec<u8>> {
        let n = b.iter().take_while(|c| !matches!(c, b'\t'..=b'\r' | b' '));
        let n = n.count();
        (n > 0).then(|| b[..n].to_vec())
    };
    let head = h.filter(|h| h.exit == 0).and_then(|h| word(&h.out));
    // one call for the git folder and the work tree's top, so no caller asks for them again
    let dirs = asked(&["rev-parse", "--absolute-git-dir", "--show-toplevel"]);
    let (dirs, cut) = git.call_cut(&dirs);
    // Perl says nothing of an operation when this call took all its time; one that a session start's limit
    // cut is told, as Perl would have had its answer
    let _ = cut;
    if dirs.as_ref().is_some_and(|d| d.timed_out) && limit::within(1) < 1 {
        return ends(Status::Timeout);
    }
    let (mut op, mut toplevel) = (None, None);
    if let Some(d) = dirs.filter(|d| d.exit == 0) {
        let l = util::split(&d.out, b'\n');
        let form = |i: usize| l.get(i).map(|p| util::posix_form(p));
        if let Some(d) = form(0).filter(|d| util::has_nonspace(&PStr::bytes(d))) {
            let under = |n: &str| fs::path(&util::join(&[&d, n.as_bytes()]));
            if under("/MERGE_HEAD").exists() {
                op = Some("merge");
            }
            if under("/rebase-merge").is_dir() || under("/rebase-apply").is_dir() {
                op = Some("rebase");
            }
        }
        toplevel = form(1).filter(|t| util::is_abs(t));
    }
    Measure {
        status: Status::Ok,
        branch: first.branch,
        head,
        count: lines.len(),
        porcelain: lines.iter().take(20).map(|l| own(l)).collect(),
        ahead: first.ahead,
        behind: first.behind,
        upstream: first.upstream,
        op,
        toplevel,
        ms: timefmt::clock_ms() - t0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A git whose last call runs out of time; `.0`: of less time than it asked for.
    struct Late(bool);

    impl Git for Late {
        fn available(&self) -> bool {
            true
        }

        fn call(&self, c: &Call) -> Option<Outcome> {
            let last = c.args.iter().any(|a| a == b"--absolute-git-dir");
            Some(Outcome {
                exit: if last { -1 } else { 0 },
                out: if last { vec![] } else { b"## main\n".to_vec() },
                timed_out: last,
                ms: 0,
                started: true,
            })
        }

        fn call_cut(&self, c: &Call) -> (Option<Outcome>, bool) {
            (self.call(c), self.0)
        }
    }

    /// Who gave the call its time says whether it was cut, not a second look at the clock.
    #[test]
    fn a_cut_last_call_is_a_timeout() {
        let of = |cut: bool| measure(&Late(cut), Some(b"/"), Some(60_000)).status;
        assert_eq!((of(true), of(false)), (Status::Timeout, Status::Ok));
    }
}
