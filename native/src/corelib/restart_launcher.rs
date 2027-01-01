//! restart_launcher: the terminal route's launch folder (plugin/helper/lib/restart.pm): the ship
//! gates of both routes, the launcher check with its binding, what the launcher refused, the
//! `claude` program. `launcher_above` is identity.pm's. `status` and the `restart` command use it.
//!
//! Its file contract (protocol 1) is tests/launcher/README.md's. Windows has no such launcher: no
//! folder there counts as private, so nothing in one is read, written or removed.

use super::ctx::Ctx;
use super::restart::{self, PROTO, in_dir, json_file, no_slash};
use super::util;
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::proc::ident::{self, Claude};
use crate::proc::run;
use crate::timefmt;

/// $FG_ROUTE and $BG_ROUTE: neither route ships.
const FG_ROUTE: bool = false;
const BG_ROUTE: bool = false;
/// $ANCESTOR_MAX: how far above this claude the launcher may be.
const ANCESTOR_MAX: usize = 8;
/// $CAP_N, $CAP_S: the launcher's own cap, relaunches in so many seconds.
const CAP: (usize, i64) = (3, 3600);
/// $REPORT_MS: how long a refusal is told.
pub const REPORT_MS: i64 = 7 * 86_400 * 1000;

fn seam_on(name: &str) -> bool {
    crate::seams::get(name).is_some_and(|v| v == "1")
}

/// restart::fg_route: the terminal route ships, or its test seam is on.
pub fn fg_route() -> bool {
    FG_ROUTE || seam_on("STORE_TEST_RESTART_FG")
}

/// restart::bg_route: the background route's.
pub fn bg_route() -> bool {
    BG_ROUTE || seam_on("STORE_TEST_RESTART_BG")
}

/// restart::os_name: Perl's `$^O`, or STORE_TEST_OS in test mode.
pub fn os_name() -> Vec<u8> {
    let seam = crate::seams::get("STORE_TEST_OS").filter(|v| !v.is_empty());
    let own = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "MSWin32",
        os => os,
    };
    seam.map_or_else(|| own.into(), |v| fs::os_text(&v))
}

/// restart::vcmp: two x.y.z versions, by their three numbers, each a whole number of any length.
pub fn vcmp(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    let part = |v: &[u8], i: usize| {
        let p = util::split(v, b'.').get(i).map(|p| p.to_vec());
        p.filter(|p| !p.is_empty()).unwrap_or_else(|| b"0".to_vec())
    };
    let whole = |p: &[u8]| {
        let d = p
            .iter()
            .position(|c| *c != b'0')
            .map_or(&b""[..], |i| &p[i..]);
        p.iter()
            .all(u8::is_ascii_digit)
            .then(|| (d.len(), d.to_vec()))
    };
    let one = |i: usize| {
        let (a, b) = (part(a, i), part(b, i));
        match (whole(&a), whole(&b)) {
            (Some(a), Some(b)) => Some(a.cmp(&b)),
            _ => crate::lock::perl_numify(&a).partial_cmp(&crate::lock::perl_numify(&b)),
        }
    };
    let differs = |o: &std::cmp::Ordering| o.is_ne();
    (0..3)
        .filter_map(one)
        .find(differs)
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// restart::launch_env_name: the variable the launcher names its folder in.
pub fn launch_env_name(ctx: &Ctx) -> String {
    let n = String::from_utf8_lossy(&ctx.brand.b).to_uppercase();
    n.replace('-', "_") + "_LAUNCH"
}

/// restart::runtime_dir: `<cache>/<plugin>`; None when neither XDG_CACHE_HOME nor HOME is absolute.
pub fn runtime_dir(ctx: &Ctx) -> Option<Vec<u8>> {
    let abs = |name: &str| util::env(name).filter(|v| util::is_abs(v));
    let base = match abs("XDG_CACHE_HOME") {
        Some(b) => b,
        None => {
            let h = abs("HOME")?;
            let n = h.iter().rposition(|c| *c != b'/').map_or(0, |i| i + 1);
            util::join(&[&h[..n], b"/.cache"])
        }
    };
    let base = match no_slash(&base) {
        b"/" => b"",
        b => b,
    };
    let base = PStr::bytes(&util::join(&[base, b"/"]));
    Some(util::cat(&[&base, &ctx.brand]).b)
}

/// restart::private_dir: None for a folder that is no link, is this user's and has mode 0700; else
/// why not.
pub fn private_dir(p: &[u8]) -> Option<&'static str> {
    if !util::is_abs(p) {
        return Some("relative");
    }
    let path = fs::path(p);
    if path.is_symlink() {
        return Some("symlink");
    }
    let m = std::fs::metadata(&path).ok().filter(|m| m.is_dir());
    let Some(m) = m else { return Some("missing") };
    private(&m)
}

#[cfg(unix)]
fn private(m: &std::fs::Metadata) -> Option<&'static str> {
    use std::os::unix::fs::MetadataExt;
    if Some(m.uid()) != fs::real_uid() {
        return Some("owner");
    }
    (m.mode() & 0o7777 != 0o700).then_some("mode")
}

#[cfg(not(unix))]
fn private(_: &std::fs::Metadata) -> Option<&'static str> {
    Some("owner")
}

/// `-f $p` and no link.
fn plain_file(p: &[u8]) -> bool {
    let m = std::fs::symlink_metadata(fs::path(p));
    m.is_ok_and(|m| m.is_file())
}

/// A launch folder that is the launcher's.
pub struct Launcher {
    pub token: Vec<u8>,
    pub pid: i64,
    /// Its launcher.json.
    pub lj: Val,
    pub dir: Vec<u8>,
}

/// restart::launcher: the launch folder as the launcher made it: private, `L-<token>` in a private
/// folder, its launcher.json of this protocol and token, the launcher alive and above this claude
/// with no other claude between, and bound to no other session. Err: `no-launcher` or
/// `launcher-invalid:<reason>`.
pub fn launcher(launch: Option<&[u8]>, sid: &[u8], claude: &Claude) -> Result<Launcher, String> {
    let Some(launch) = launch.filter(|l| !l.is_empty()) else {
        return Err("no-launcher".into());
    };
    let bad = |why: &str| format!("launcher-invalid:{why}");
    if !util::is_abs(launch) {
        return Err(bad("relative"));
    }
    let dir = no_slash(launch);
    if let Some(why) = private_dir(dir) {
        return Err(bad(why));
    }
    if let Some(why) = private_dir(&fs::dirname(dir)) {
        return Err(bad(&format!("runtime-{why}")));
    }
    let name = fs::basename(dir);
    let token = name.strip_prefix(b"L-").filter(|t| restart::is_hex16(t));
    let token = token.ok_or_else(|| bad("name"))?;
    let lj = json_file(&in_dir(dir, "launcher.json"), 65536);
    let lj = lj.ok_or_else(|| bad("no-launcher-json"))?;
    let is = |key: &str, lit: &[u8]| util::plain_at(&lj, key).is_some_and(|v| v.b == lit);
    if !is("proto", PROTO.as_bytes()) {
        return Err(bad("proto"));
    }
    if !is("token", token) {
        return Err(bad("token"));
    }
    let pid = util::plain_at(&lj, "pid").filter(|p| positive(&p.b));
    let pid = number(&pid.ok_or_else(|| bad("pid"))?.b);
    if !ident::alive(pid, None) {
        return Err(bad("dead"));
    }
    let pid = pid.unwrap_or(0);
    let above = launcher_above(claude.pid, pid, ANCESTOR_MAX);
    if above != "ok" {
        return Err(bad(above));
    }
    if let Some((bound, by)) = bound_sid(dir)
        && bound != sid
        && !rebindable(by.as_ref(), claude)
    {
        return Err(bad("other-session"));
    }
    Ok(Launcher {
        token: token.to_vec(),
        pid,
        dir: dir.to_vec(),
        lj,
    })
}

/// `\A[1-9][0-9]*\z`.
pub fn positive(v: &[u8]) -> bool {
    v.first().is_some_and(|c| *c != b'0') && v.iter().all(u8::is_ascii_digit)
}

/// Digits as a number; None past i64 (no process has it).
pub fn number(v: &[u8]) -> Option<i64> {
    std::str::from_utf8(v).ok()?.parse().ok()
}

/// identity::launcher_above: `ok` when the launcher is among the `max` processes above `pid` with no
/// Claude Code between, `nested` when another one comes first, else `not-ancestor`.
pub fn launcher_above(pid: i64, launcher: i64, max: usize) -> &'static str {
    let step = |pid: i64| ident::parent_and_comm(u32::try_from(pid).ok()?);
    let mut cur = step(pid).map(|(up, _)| i64::from(up));
    for _ in 0..max {
        let Some(at) = cur else { break };
        if at == launcher {
            return "ok";
        }
        if at <= 1 {
            break;
        }
        let up = step(at);
        if up.as_ref().is_some_and(|(_, comm)| ident::is_claude(comm)) {
            return "nested";
        }
        cur = up.map(|(up, _)| i64::from(up));
    }
    "not-ancestor"
}

/// The claude that bound a launch folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Binder {
    pub pid: i64,
    pub lstart: String,
}

/// restart::bound_sid: the session id in `<launch>/sid` (empty for a link or a file that cannot be
/// read) and its binder; None when there is no such file.
pub fn bound_sid(dir: &[u8]) -> Option<(Vec<u8>, Option<Binder>)> {
    let f = in_dir(dir, "sid");
    std::fs::symlink_metadata(fs::path(&f)).ok()?;
    let raw = plain_file(&f)
        .then(|| fs::read_file(&f, Some(512)))
        .flatten();
    let Some(raw) = raw else {
        return Some((Vec::new(), None));
    };
    let mut lines = raw.splitn(2, |c| *c == b'\n');
    let sid = lines.next().unwrap_or(b"").to_vec();
    Some((sid, lines.next().and_then(binder)))
}

/// `\A([1-9][0-9]{0,9}) ([^\n]{1,64})\n?\z`.
fn binder(line: &[u8]) -> Option<Binder> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let at = line.iter().position(|c| *c == b' ')?;
    let (pid, lstart) = (&line[..at], &line[at + 1..]);
    let ok = positive(pid) && pid.len() <= 10 && (1..=64).contains(&lstart.len());
    (ok && !lstart.contains(&b'\n')).then_some(())?;
    Some(Binder {
        pid: number(pid)?,
        lstart: String::from_utf8_lossy(lstart).into_owned(),
    })
}

/// This claude's start time as text.
fn start_of(claude: &Claude) -> Option<PStr> {
    claude.lstart.as_ref().and_then(util::scalar)
}

/// restart::rebindable: the claude that bound the folder is this one, or is gone. On Windows the file does
/// not say which kind of pid it holds (sessions.rs `placed`), so nothing there shows that one gone.
pub fn rebindable(by: Option<&Binder>, claude: &Claude) -> bool {
    rebinds(by, claude, !cfg!(windows))
}

fn rebinds(by: Option<&Binder>, claude: &Claude, placed: bool) -> bool {
    let Some(by) = by else { return false };
    let same = |s: PStr| ident::same_start_text(&String::from_utf8_lossy(&s.b), &by.lstart);
    if by.pid == claude.pid && start_of(claude).is_some_and(same) {
        return true;
    }
    placed && !ident::alive(Some(by.pid), Some(&by.lstart))
}

/// restart::bind_text: the `sid` file: the session, then this claude's pid and start time.
pub fn bind_text(sid: &[u8], claude: &Claude) -> Vec<u8> {
    let mut out = util::join(&[sid, b"\n"]);
    let one_line = |s: &PStr| (1..=64).contains(&util::length(s)) && !s.b.contains(&b'\n');
    if let Some(start) = start_of(claude).filter(one_line) {
        let pid = claude.pid.to_string();
        out.extend(util::join(&[pid.as_bytes(), b" ", &start.b, b"\n"]));
    }
    out
}

/// restart::stamps: how many relaunches the launcher made in the hour before `now` (seconds).
fn stamps(dir: &[u8], now: i64) -> usize {
    let raw = fs::read_file(&in_dir(dir, "stamps"), Some(65536)).unwrap_or_default();
    let recent = |l: &&[u8]| {
        let at = Some(l).filter(|l| positive(l) && l.len() <= 11);
        at.and_then(|l| number(l)).is_some_and(|t| now - t < CAP.1)
    };
    util::split(&raw, b'\n')
        .iter()
        .filter(|l| recent(l))
        .count()
}

/// restart::launcher_why: what of the launch does not allow a relaunch in `mode`.
pub fn launcher_why(l: &Launcher, mode: &str, now: i64) -> Option<&'static str> {
    if mode == "bypassPermissions" && l.lj.get("bypass_ok") != Some(&Val::Bool(true)) {
        return Some("bypass-not-available");
    }
    let files = match l.lj.get("file_flags") {
        Some(Val::Arr(a)) => a.as_slice(),
        _ => &[],
    };
    let readable = |v: &Val| {
        util::plain(v).is_some_and(|p| {
            let path = fs::path(&p.b);
            util::is_abs(&p.b) && path.is_file() && std::fs::File::open(path).is_ok()
        })
    };
    if !files.iter().all(readable) {
        return Some("launch-file");
    }
    (stamps(&l.dir, now) >= CAP.0).then_some("launcher-cap")
}

/// What the launcher refused.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub sid: Option<Vec<u8>>,
    pub reason: Vec<u8>,
    /// Seconds.
    pub at: i64,
}

/// restart::refusals: the launcher's `last-refusal-<token>` files in the launch folder's parent, else
/// the runtime folder, the newest first. `sid`: that session's alone. `take`: each one read is
/// removed, and so is any older than REPORT_MS.
pub fn refusals(ctx: &Ctx, sid: Option<&[u8]>, launch: Option<&[u8]>, take: bool) -> Vec<Refusal> {
    let dir = match launch.filter(|l| util::is_abs(l)) {
        Some(l) => Some(fs::dirname(no_slash(l))),
        None => runtime_dir(ctx),
    };
    let Some(dir) = dir.filter(|d| private_dir(d).is_none()) else {
        return Vec::new();
    };
    let now = timefmt::now() as i64;
    let mut out = Vec::new();
    for name in util::list_dir(&dir) {
        let token = name.strip_prefix(b"last-refusal-");
        if !token.is_some_and(restart::is_hex16) {
            continue;
        }
        let path = util::join(&[&dir, b"/", &name]);
        let raw = plain_file(&path).then(|| fs::read_file(&path, Some(4096)));
        let Some(r) = raw.flatten().and_then(|raw| refusal(&raw)) else {
            continue;
        };
        let gone = || {
            let _ = std::fs::remove_file(fs::path(&path));
        };
        if take && (now - r.at) * 1000 >= REPORT_MS {
            gone();
            continue;
        }
        if sid.is_some_and(|s| r.sid.as_deref() != Some(s)) {
            continue;
        }
        out.push(r);
        if take {
            gone();
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.at));
    out
}

/// A refusal file's text: `proto`, `reason`, `sid` and `at` lines, the last of each.
fn refusal(raw: &[u8]) -> Option<Refusal> {
    let of = |key: &str| {
        let lines = raw.split(|c| *c == b'\n').rev();
        let mut values = lines.filter_map(|l| l.strip_prefix(key.as_bytes())?.strip_prefix(b"="));
        values.next()
    };
    let reason = of("reason")?;
    let word = reason.first()?.is_ascii_lowercase()
        && reason.len() <= 32
        && reason.iter().all(|c| c.is_ascii_lowercase() || *c == b'-');
    let at = of("at")?;
    let time = (1..=11).contains(&at.len()) && at.iter().all(u8::is_ascii_digit);
    (of("proto")? == PROTO.as_bytes() && word && time).then_some(())?;
    Some(Refusal {
        sid: of("sid").filter(|s| restart::is_sid(s)).map(<[u8]>::to_vec),
        reason: reason.to_vec(),
        at: number(at)?,
    })
}

/// restart::claude_bin: `claude` on PATH, else ~/.local/bin/claude when it can run.
pub fn claude_bin() -> Option<Vec<u8>> {
    if let Some(p) = run::which("claude") {
        return Some(fs::os_text(p.as_os_str()));
    }
    let own = util::join(&[&fs::home(), b"/.local/bin/claude"]);
    run::executable(&fs::path(&own)).then_some(own)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jsonc;

    /// This claude's own binding is its own on every system; another's pid that is not placed (Windows)
    /// never shows it gone.
    #[test]
    fn an_unplaced_binder_is_never_gone() {
        const T: &str = "Tue Oct 20 14:05:12 2026";
        let claude = Claude {
            pid: 4242,
            lstart: Some(jsonc::s(T)),
            found: true,
        };
        let by = |pid: i64| Binder {
            pid,
            lstart: T.into(),
        };
        for placed in [true, false] {
            assert!(rebinds(Some(&by(4242)), &claude, placed));
            assert!(!rebinds(None, &claude, placed));
            assert_eq!(rebinds(Some(&by(999_999_999)), &claude, placed), placed);
        }
    }
}
