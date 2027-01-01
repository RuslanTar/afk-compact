//! Platform layer. unix.rs and windows.rs hold the skeleton's own OS calls
//! (umask, stderr, signals, the exit routine's last resort) and stay the skeleton's: a later
//! step does not add its wrappers there. A step's libc and windows-sys calls live in its own
//! module file, as cfg(unix) / cfg(windows) items, with rows under that file's netgate.tsv
//! heading, so steps in separate worktrees edit different lines. A new file under plat/ needs
//! a `mod` line here (step 9's file) and a netgate.tsv heading: ask first.
//!
//! fs.rs: util.pm's path and file helpers (dirname, basename, mkdir_p, read_file whole; home,
//! clean_path, real_path for the plat step). This file (mod.rs) gets the plat step's W-PATH-1
//! output form and W-FS-5 file names (`__test w_path_1`, `__test w_fs_5`), temp folders,
//! devices; ACLs (W-FS-1) only in RW. Windows runs wait for a Windows machine; both
//! Windows targets build on every step.

pub mod fs;

/// Which OS's rules a pure function applies: `OsKind::HOST` for this build, the other one in a
/// test on any OS (W-PATH-1's output form, W-FS-5's names, W-LOCK-4's record rule), so the
/// Windows rules are checked on macOS and Linux too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsKind {
    Unix,
    Windows,
}

impl OsKind {
    pub const HOST: OsKind = if cfg!(windows) {
        OsKind::Windows
    } else {
        OsKind::Unix
    };

    /// `"unix"` or `"windows"` (a `__test` line's `os`).
    pub fn parse(s: &str) -> Option<OsKind> {
        match s {
            "unix" => Some(OsKind::Unix),
            "windows" => Some(OsKind::Windows),
            _ => None,
        }
    }
}

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// W-PROC-4's console events by wincon.h's numbers (plat/windows.rs holds them to
/// windows-sys's at compile time).
pub mod console {
    pub const CTRL_C: u32 = 0;
    pub const CTRL_BREAK: u32 = 1;
    pub const CTRL_CLOSE: u32 = 2;
    pub const CTRL_LOGOFF: u32 = 5;
    pub const CTRL_SHUTDOWN: u32 = 6;
    /// The test seam's names (`signal=CTRL_C`, seams.rs).
    pub const NAMED: [(&str, u32); 5] = [
        ("CTRL_C", CTRL_C),
        ("CTRL_BREAK", CTRL_BREAK),
        ("CTRL_CLOSE", CTRL_CLOSE),
        ("CTRL_LOGOFF", CTRL_LOGOFF),
        ("CTRL_SHUTDOWN", CTRL_SHUTDOWN),
    ];
}

/// The unix signal (exit::SIGNALS's numbers) a console event stands for, so exit.rs's one
/// signal path gives W-PROC-4's codes (tests/contract/platform.json): Ctrl-C is INT (2);
/// Ctrl-Break and close are TERM (15), and so is shutdown, which ends the machine's session
/// as close ends the console (beyond the rule's three events; README "Decisions"). None: an
/// event the handler leaves to the next one (the system's default). Logoff is one of those:
/// the system sends it only to services, and it does not say which user logs off, so a helper
/// run by a service (a CI runner's agent) must not end when any user logs off. Not HUP for
/// close: `wait` keeps HUP at its default (129 on unix), and the rule gives close 143 there.
/// Pure, so unix tests check the Windows mapping.
pub fn console_event_signal(event: u32) -> Option<i32> {
    match event {
        console::CTRL_C => Some(2),
        console::CTRL_BREAK | console::CTRL_CLOSE | console::CTRL_SHUTDOWN => Some(15),
        _ => None,
    }
}

/// STATUS_CONTROL_C_EXIT (0xC000013A) as std's `ExitStatus::code()` gives it on Windows: the
/// code a process ends with when a console event ends it through the system's default handler.
pub const STATUS_CONTROL_C_EXIT: i32 = 0xC000_013A_u32 as i32;

/// How long proc::run keeps util::run's catch after a child that a console event ended
/// (STATUS_CONTROL_C_EXIT) while this process's own handler has not started yet.
pub const CONSOLE_EVENT_WAIT: std::time::Duration = std::time::Duration::from_millis(1000);

/// proc::run on Windows, after the child ended and before util::run's catch is dropped: keep
/// waiting (true) or go on. A console event that reaches the child (keyboard Ctrl-Break, the
/// console closing: they go to every process on the console, whatever its group) can end it
/// before this process's handler runs; dropping the catch then would turn the rule's 143 into
/// 130 (Ctrl-C) or the subcommand's own exit. So: once this process's handler has started
/// (`event_seen`), wait for it to end the process (its clean-ups' budget and a margin); after
/// a child that ended with STATUS_CONTROL_C_EXIT, wait up to CONSOLE_EVENT_WAIT for the handler
/// to start; otherwise go on at once. Pure, so unix tests check it.
pub fn console_wait_more(child_exit: i32, event_seen: bool, waited: std::time::Duration) -> bool {
    if event_seen {
        waited < CONSOLE_EVENT_WAIT + crate::exit::CLEANUP_GRACE
    } else {
        child_exit == STATUS_CONTROL_C_EXIT && waited < CONSOLE_EVENT_WAIT
    }
}

/// A console event by the test seam's name (`CTRL_C`, ...).
pub fn console_event_named(name: &str) -> Option<u32> {
    console::NAMED
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, e)| *e)
}

/// The test seam's `signal=CTRL_C` (and the other console names) on unix: the signal the event
/// stands for, sent to this process, so the guard tests run W-PROC-4's console mapping through
/// the real exit path on macOS and Linux (plat/windows.rs runs the console handler instead).
#[cfg(unix)]
pub fn console_event_self(event: u32) -> bool {
    match console_event_signal(event) {
        Some(2) => signal_self("INT"),
        Some(15) => signal_self("TERM"),
        _ => false,
    }
}

/// W-PATH-1, the one output form of a path: under Windows rules a `\\?\` prefix
/// is dropped (`\\?\C:\x` is `C:/x`, `\\?\UNC\srv\share\x` is `//srv/share/x`), each
/// backslash becomes one slash (nothing is collapsed: `C:\a\\b` is `C:/a//b`) and a drive
/// letter is written upper-case. Under unix rules a path is never rewritten (a backslash is a
/// name character there). Pure: tests/vectors/w_path_1.jsonl runs both rule sets on any OS.
/// MSYS's `/c/x` stays as given: W-PATH-2 never reads it (settled;
/// tests/vectors/w_path_1.jsonl msys-drive, no longer pending).
pub fn output_form(p: &[u8], os: OsKind) -> Vec<u8> {
    if os == OsKind::Unix {
        return p.to_vec();
    }
    let mut out = Vec::with_capacity(p.len());
    let rest = if let Some(r) = p.strip_prefix(br"\\?\UNC\") {
        out.extend_from_slice(b"//");
        r
    } else {
        match p.strip_prefix(br"\\?\") {
            Some(r) if r.len() >= 2 && r[0].is_ascii_alphabetic() && r[1] == b':' => r,
            _ => p,
        }
    };
    out.extend(rest.iter().map(|&c| if c == b'\\' { b'/' } else { c }));
    if out.len() >= 2 && out[0].is_ascii_alphabetic() && out[1] == b':' {
        out[0].make_ascii_uppercase();
    }
    out
}

/// A path as the helper prints it (W-PATH-1 under this host's rules), for a path the OS gave
/// (std::fs::canonicalize's `\\?\C:\...` on Windows). A Windows path that is not valid
/// Unicode (a lone surrogate) is kept as the OS gave it.
pub fn out_path(p: std::path::PathBuf) -> std::path::PathBuf {
    if OsKind::HOST == OsKind::Unix {
        return p;
    }
    match p.to_str() {
        Some(t) => match String::from_utf8(output_form(t.as_bytes(), OsKind::Windows)) {
            Ok(o) => o.into(),
            Err(_) => p,
        },
        None => p,
    }
}

/// W-FS-5, a file name built from user data (ticket, branch, lane, bucket, handoff stem; the Windows
/// items): under Windows rules each character Windows forbids in a name (`< > : " / \ | ? *`
/// and the control characters), the escape character `%` itself, a final dot or space, and
/// the first character of a device name (CON, PRN, AUX, NUL, COM0-9, LPT0-9 and COM/LPT with
/// a superscript ¹ ² ³, any letter case, with or without an extension) become `%XX`, the byte
/// in upper-case hex, so the form is reversible. Non-ASCII is kept. Under unix rules a name is
/// never changed. Pure: tests/vectors/w_fs_5.jsonl holds both answers for each name.
pub fn file_name(name: &[u8], os: OsKind) -> Vec<u8> {
    if os == OsKind::Unix {
        return name.to_vec();
    }
    let device = is_device_name(name);
    let mut out = Vec::with_capacity(name.len());
    for (i, &c) in name.iter().enumerate() {
        let last = i + 1 == name.len();
        let esc = matches!(
            c,
            b'<' | b'>' | b':' | b'"' | b'/' | b'\\' | b'|' | b'?' | b'*' | b'%'
        ) || c < 0x20
            || (last && matches!(c, b'.' | b' '))
            || (i == 0 && device);
        if esc {
            out.extend_from_slice(format!("%{c:02X}").as_bytes());
        } else {
            out.push(c);
        }
    }
    out
}

/// A Windows device name: the part before the first `.`, trailing spaces dropped, is CON,
/// PRN, AUX, NUL, or COM or LPT with one digit 0-9 or superscript ¹ ² ³ (any letter case).
fn is_device_name(name: &[u8]) -> bool {
    let end = name.iter().position(|&c| c == b'.').unwrap_or(name.len());
    let mut base = &name[..end];
    while let [rest @ .., b' '] = base {
        base = rest;
    }
    let low: Vec<u8> = base.iter().map(u8::to_ascii_lowercase).collect();
    match low.as_slice() {
        b"con" | b"prn" | b"aux" | b"nul" => true,
        [b'c', b'o', b'm', rest @ ..] | [b'l', b'p', b't', rest @ ..] => matches!(
            rest,
            [b'0'..=b'9'] | [0xc2, 0xb9] | [0xc2, 0xb2] | [0xc2, 0xb3]
        ),
        _ => false,
    }
}

/// W-PATH-3's absolute rule: under unix rules a path that starts with `/`; under
/// Windows rules, after W-PATH-1's output form, `X:/...` (a drive letter, a colon, a slash) or
/// `//...` (UNC). A drive-relative `C:x`, a bare `C:` and a rooted `/x` are not absolute on
/// Windows (MSYS's `/c/x` is a rooted path with no drive: W-PATH-2 never reads it, as in
/// W-PATH-1). Pure: any OS runs both rules.
pub fn is_absolute(p: &[u8], os: OsKind) -> bool {
    if os == OsKind::Unix {
        return p.starts_with(b"/");
    }
    let p = output_form(p, OsKind::Windows);
    p.starts_with(b"//")
        || (p.len() >= 3 && p[0].is_ascii_alphabetic() && p[1] == b':' && p[2] == b'/')
}

/// An absolute path's root and the rest after it: `/` under unix rules; `X:/` or
/// `//server/share/` under Windows rules (output form; a missing server or share is empty).
/// A path that is not absolute has the root `/` and is all rest (clean_path's fallback when
/// the current folder cannot be read, as Perl's undef base gives `/<p>`).
fn split_root(p: &[u8], os: OsKind) -> (Vec<u8>, &[u8]) {
    if os == OsKind::Windows && is_absolute(p, os) {
        if p.starts_with(b"//") {
            let after = &p[2..];
            let server = after.iter().position(|&c| c == b'/').unwrap_or(after.len());
            let rest = after.get(server + 1..).unwrap_or(b"");
            let share = rest.iter().position(|&c| c == b'/').unwrap_or(rest.len());
            let mut root = b"//".to_vec();
            root.extend_from_slice(&after[..server]);
            root.push(b'/');
            root.extend_from_slice(&rest[..share]);
            root.push(b'/');
            return (root, rest.get(share + 1..).unwrap_or(b""));
        }
        return (p[..3].to_vec(), &p[3..]);
    }
    (b"/".to_vec(), p)
}

/// A clean path that is a root: `/` (either rules; under Windows rules the fallback root of a
/// path made against an unreadable folder), or `X:/` or `//server/share/` under Windows rules.
pub fn is_root(p: &[u8], os: OsKind) -> bool {
    if p == b"/" {
        return true;
    }
    os == OsKind::Windows && is_absolute(p, os) && split_root(p, os).0.len() == p.len()
}

/// A clean path's parent: util::dirname under unix rules; under Windows rules also never
/// shorter than the path's root (`C:/x` gives `C:/`, not the drive-relative `C:`).
pub fn parent(p: &[u8], os: OsKind) -> Vec<u8> {
    let d = fs::cut_name(p);
    if os == OsKind::Windows && is_absolute(p, os) {
        let root = split_root(p, os).0;
        if d.len() < root.len() {
            return root;
        }
    }
    d
}

/// util::clean_path's fold (util.pm:161-176) under either OS's rules (W-PATH-3): `p` made
/// absolute against `base` when it is not (`base/p`), empty and `.` parts dropped, `..` folded
/// (above the root it stays at the root), no symlink resolution; the result is the root (`/`,
/// `X:/` or `//server/share/`) and the parts joined by `/`. Under Windows rules both paths
/// are put in W-PATH-1's output form first, so `\` separates parts. `~` is the caller's (it
/// needs home()). Pure: unix tests run the Windows rules too.
pub fn clean_with(p: &[u8], base: &[u8], os: OsKind) -> Vec<u8> {
    let p = output_form(p, os);
    let p = if is_absolute(&p, os) {
        p
    } else {
        let mut full = output_form(base, os);
        full.push(b'/');
        full.extend_from_slice(&p);
        full
    };
    let (mut out, rest) = split_root(&p, os);
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in rest.split(|&c| c == b'/') {
        match part {
            b"" | b"." => {}
            b".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    out.extend_from_slice(&parts.join(&b'/'));
    out
}

/// W-PATH-2's resolve (tests/vectors/w_path_3.jsonl's resolve lines): `p` as one
/// folded absolute path, or None (refused). Under Windows rules `p` is read in its W-PATH-1
/// form; an absolute one (`X:/`, `//`, the verbatim forms) is folded as is, never joined to
/// `cwd` (W-PATH-3); a rooted path with no drive (`\x`, `/x`, the MSYS `/c/x`; settled
/// that way) and a drive-relative one (`C:x`) are refused, as neither is a W-PATH-1
/// form nor relative to the cwd; any other path is relative, joined to `cwd` (refused when
/// `cwd` is not absolute under the same rules) and folded. Under unix rules util::clean_path's
/// fold against `cwd` (`clean_with`; an empty `cwd`, Perl's undef base, gives `/<p>`). Pure:
/// unix tests run the Windows rules too.
pub fn resolve(p: &[u8], cwd: &[u8], os: OsKind) -> Option<Vec<u8>> {
    if os == OsKind::Unix {
        return Some(clean_with(p, cwd, os));
    }
    let q = output_form(p, os);
    if is_absolute(&q, os) {
        return Some(clean_with(&q, b"", os));
    }
    let drive_relative = q.len() >= 2 && q[0].is_ascii_alphabetic() && q[1] == b':';
    if q.starts_with(b"/") || drive_relative || !is_absolute(cwd, os) {
        return None;
    }
    Some(clean_with(&q, cwd, os))
}

/// W-PATH-2's `same` (w_path_3.jsonl): two absolute paths, each folded (`resolve`), name one
/// path: under Windows rules each character compared by its one-to-one upper case (as
/// `is_inside`), under unix rules the bytes. None when either is not absolute.
pub fn same_path(a: &[u8], b: &[u8], os: OsKind) -> Option<bool> {
    if !is_absolute(a, os) || !is_absolute(b, os) {
        return None;
    }
    let (a, b) = (resolve(a, b"", os)?, resolve(b, b"", os)?);
    Some(match os {
        OsKind::Unix => a == b,
        OsKind::Windows => fold_case(&a) == fold_case(&b),
    })
}

/// W-PATH-3's prefix check (unsafe roots, inside-repo, private-path classes): `p` is `root`
/// or a path under it, by whole parts. Both should be clean (clean_with); a trailing `/` on
/// `root` is ignored. Under unix rules the bytes are compared (as Perl compares today; its
/// `.planning` and `.git` component checks fold case on every OS and stay their callers').
/// Under Windows rules both are put in W-PATH-1's output form and compared case-insensitively
/// (NTFS's default): a UTF-8 path's characters by their one-character upper case (a character
/// whose upper case is longer, such as ß, stays as it is, like NTFS's upcase table), other
/// bytes by ASCII case.
pub fn is_inside(p: &[u8], root: &[u8], os: OsKind) -> bool {
    let (p, root) = match os {
        OsKind::Unix => (p.to_vec(), root.to_vec()),
        OsKind::Windows => (
            fold_case(&output_form(p, os)),
            fold_case(&output_form(root, os)),
        ),
    };
    let mut r = root.as_slice();
    while let [rest @ .., b'/'] = r {
        r = rest;
    }
    p == r || (p.starts_with(r) && p.get(r.len()) == Some(&b'/'))
}

/// Windows' case folding for path comparison (is_inside).
fn fold_case(p: &[u8]) -> Vec<u8> {
    match std::str::from_utf8(p) {
        Ok(s) => s
            .chars()
            .map(|c| {
                let mut up = c.to_uppercase();
                match (up.next(), up.next()) {
                    (Some(u), None) => u,
                    _ => c,
                }
            })
            .collect::<String>()
            .into_bytes(),
        Err(_) => p.to_ascii_uppercase(),
    }
}

/// This module's `__test` builtins (testcmd.rs): `w_path_1` (`{"os", "path"}` to `{"path"}`)
/// and `w_fs_5` (`{"name"}` to `{"unix", "windows"}`), pure functions of their input on any OS;
/// and `plat_fs` (tools/native-test-check, the kit's `native-test` step), plat::fs on this
/// host's file system: `{"fn", "path"}` with fn `dev_ino`, `real_path`, `clean_path`,
/// `read_file` (answer `{"v": text or null}`) or `mkdir_p` (`{"v": null}`, or mkdir_p's error),
/// `path` a byte value; and `{"fn": "argv"}`, this process's own argv words as
/// args::bytes_of reads them (W-ENC's argv side: on Windows the OS's UTF-16 as lossy UTF-8),
/// answer `{"v": [text, ...]}`; and `{"fn": "env"}`, this process's whole environment in the
/// OS's order (seams::whole_env_for_child, names and values as fs::os_text gives them), answer
/// `{"v": [[name, value], ...]}`, and `{"fn": "exe"}`, the file this process runs
/// (current_exe), answer `{"v": text}` (both for tools/native-test-check's run-own-start-args);
/// and `{"fn": "home"}`, fs::home (W-PATH-4) from this process's HOME and USERPROFILE, answer
/// `{"v": text}` (tools/native-test-check's home-env), and `{"fn": "account_home"}`, the system's
/// own answer (fs::account_home), `{"v": text or null}` (its account-home).
pub fn test_builtins() -> &'static [crate::testkit::Builtin] {
    &[
        crate::testkit::Builtin {
            name: "w_path_1",
            run: w_path_1,
        },
        crate::testkit::Builtin {
            name: "w_fs_5",
            run: w_fs_5,
        },
        crate::testkit::Builtin {
            name: "plat_fs",
            run: plat_fs,
        },
        crate::testkit::Builtin {
            name: "w_path_3",
            run: w_path_3,
        },
    ]
}

/// `__test w_path_3` (tests/vectors/README.md, w_path_3's row): `{"fn", "os", ...}`, pure on
/// any OS. `absolute` (`path`) to `{"absolute"}`; `same` (`a`, `b`) to `{"same"}`; `inside`
/// (`root`, `path`) to `{"inside"}`, both folded first; `resolve` (`cwd`, `path`) to
/// `{"path": text or null}`. `same` and `inside` take absolute paths only (an error line
/// otherwise: the vectors give none, and W-PATH-3's prefix checks run on resolved paths).
fn w_path_3(
    ctx: &crate::testkit::Ctx,
    input: &crate::testkit::Tv,
) -> Result<crate::testkit::Tv, String> {
    use crate::testkit::Tv;
    let os = input
        .get("os")
        .and_then(Tv::as_str)
        .and_then(OsKind::parse)
        .ok_or("in.os: not \"unix\" or \"windows\"")?;
    let arg = |k: &str| -> Result<Vec<u8>, String> {
        ctx.bytes(input.get(k).ok_or_else(|| format!("in: no {k}"))?)
    };
    let not_abs = |k: &str| format!("in.{k}: not absolute (same and inside take absolute paths)");
    let (key, v) = match input.get("fn").and_then(Tv::as_str) {
        Some("absolute") => ("absolute", Tv::Bool(is_absolute(&arg("path")?, os))),
        Some("same") => {
            let (a, b) = (arg("a")?, arg("b")?);
            let same = same_path(&a, &b, os).ok_or_else(|| not_abs("a or b"))?;
            ("same", Tv::Bool(same))
        }
        Some("inside") => {
            let (root, p) = (arg("root")?, arg("path")?);
            if !is_absolute(&root, os) {
                return Err(not_abs("root"));
            }
            if !is_absolute(&p, os) {
                return Err(not_abs("path"));
            }
            // an absolute path always resolves (folded as it is)
            let fold = |x: &[u8]| resolve(x, b"", os).unwrap_or_default();
            ("inside", Tv::Bool(is_inside(&fold(&p), &fold(&root), os)))
        }
        Some("resolve") => {
            let r = resolve(&arg("path")?, &arg("cwd")?, os);
            ("path", r.map_or(Tv::Null, |p| Tv::text(&p)))
        }
        _ => return Err("in.fn: not absolute, same, inside or resolve".into()),
    };
    Ok(Tv::Obj(vec![(key.into(), v)]))
}

fn plat_fs(
    ctx: &crate::testkit::Ctx,
    input: &crate::testkit::Tv,
) -> Result<crate::testkit::Tv, String> {
    use crate::testkit::Tv;
    let f = input.get("fn").and_then(Tv::as_str);
    if f == Some("argv") {
        let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
        let words = crate::args::bytes_of(&argv);
        return Ok(Tv::Obj(vec![(
            "v".into(),
            Tv::Arr(words.iter().map(|w| Tv::text(w)).collect()),
        )]));
    }
    if f == Some("exe") {
        let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
        return Ok(Tv::Obj(vec![(
            "v".into(),
            Tv::text(&fs::os_text(exe.as_os_str())),
        )]));
    }
    if f == Some("home") {
        return Ok(Tv::Obj(vec![("v".into(), Tv::text(&fs::home()))]));
    }
    if f == Some("account_home") {
        let v = fs::account_home().map_or(Tv::Null, |h| Tv::text(&h));
        return Ok(Tv::Obj(vec![("v".into(), v)]));
    }
    if f == Some("env") {
        let pairs = crate::seams::whole_env_for_child()
            .iter()
            .map(|(k, v)| Tv::Arr(vec![Tv::text(&fs::os_text(k)), Tv::text(&fs::os_text(v))]))
            .collect();
        return Ok(Tv::Obj(vec![("v".into(), Tv::Arr(pairs))]));
    }
    let p = ctx.bytes(input.get("path").ok_or("in: no path")?)?;
    let text = |v: Option<Vec<u8>>| v.map_or(Tv::Null, |b| Tv::text(&b));
    let v = match f {
        Some("dev_ino") => text(fs::dev_ino(&p).map(String::into_bytes)),
        Some("real_path") => text(fs::real_path(&p)),
        Some("clean_path") => text(fs::clean_path(&p, None)),
        Some("read_file") => text(fs::read_file(&p, None)),
        Some("mkdir_p") => {
            fs::mkdir_p(&p)?;
            Tv::Null
        }
        _ => {
            return Err(
                "in.fn: not dev_ino, real_path, clean_path, read_file, mkdir_p, argv, exe, env, home or account_home"
                    .into(),
            );
        }
    };
    Ok(Tv::Obj(vec![("v".into(), v)]))
}

fn w_path_1(
    ctx: &crate::testkit::Ctx,
    input: &crate::testkit::Tv,
) -> Result<crate::testkit::Tv, String> {
    use crate::testkit::Tv;
    let os = input
        .get("os")
        .and_then(Tv::as_str)
        .and_then(OsKind::parse)
        .ok_or("in.os: not \"unix\" or \"windows\"")?;
    let p = ctx.bytes(input.get("path").ok_or("in: no path")?)?;
    Ok(Tv::Obj(vec![(
        "path".into(),
        Tv::text(&output_form(&p, os)),
    )]))
}

fn w_fs_5(
    ctx: &crate::testkit::Ctx,
    input: &crate::testkit::Tv,
) -> Result<crate::testkit::Tv, String> {
    use crate::testkit::Tv;
    let n = ctx.bytes(input.get("name").ok_or("in: no name")?)?;
    Ok(Tv::Obj(vec![
        ("unix".into(), Tv::text(&file_name(&n, OsKind::Unix))),
        ("windows".into(), Tv::text(&file_name(&n, OsKind::Windows))),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(p: &str) -> String {
        String::from_utf8(output_form(p.as_bytes(), OsKind::Windows)).unwrap()
    }

    fn n(s: &str) -> String {
        String::from_utf8(file_name(s.as_bytes(), OsKind::Windows)).unwrap()
    }

    #[test]
    fn output_form_edges() {
        assert_eq!(w(r"\\?\C:\x"), "C:/x");
        assert_eq!(w(r"\\?\UNC\srv\s\x"), "//srv/s/x");
        assert_eq!(w(r"\\srv\s"), "//srv/s");
        assert_eq!(w("c:"), "C:");
        assert_eq!(w(""), "");
        // a verbatim prefix before something that is no drive stays (slashes only)
        assert_eq!(w(r"\\?\Volume{x}\a"), "//?/Volume{x}/a");
        assert_eq!(w("1:/x"), "1:/x");
        assert_eq!(output_form(br"/a\b", OsKind::Unix), br"/a\b");
        let host = out_path(std::path::PathBuf::from("/x/y"));
        if OsKind::HOST == OsKind::Unix {
            assert_eq!(host, std::path::PathBuf::from("/x/y"));
        }
    }

    #[test]
    fn file_name_edges() {
        assert_eq!(n(""), "");
        assert_eq!(n("CON .txt"), "%43ON .txt");
        assert_eq!(n("con."), "%63on%2E");
        assert_eq!(n("COM"), "COM");
        assert_eq!(n("LPT²"), "%4CPT²");
        assert_eq!(n("COM⁴"), "COM⁴");
        assert_eq!(n("a\0b"), "a%00b");
        assert_eq!(n("\x7f"), "\x7f");
        assert_eq!(file_name(b"a:b", OsKind::Unix), b"a:b");
    }

    fn cw(p: &str, base: &str, os: OsKind) -> String {
        String::from_utf8(clean_with(p.as_bytes(), base.as_bytes(), os)).unwrap()
    }

    /// W-PATH-3's absolute rule under both rule sets, on any OS.
    #[test]
    fn w_path_3_absolute() {
        for (p, unix, windows) in [
            ("/x", true, false),
            ("/", true, false),
            ("C:/x", false, true),
            ("c:/x", false, true),
            (r"C:\x", false, true),
            ("C:/", false, true),
            (r"\\?\C:\x", false, true),
            ("//srv/share/x", true, true),
            (r"\\srv\share\x", false, true),
            ("C:", false, false),
            ("C:x", false, false),
            (r"\x", false, false),
            ("x/y", false, false),
            ("", false, false),
            ("1:/x", false, false),
        ] {
            assert_eq!(is_absolute(p.as_bytes(), OsKind::Unix), unix, "unix {p:?}");
            assert_eq!(
                is_absolute(p.as_bytes(), OsKind::Windows),
                windows,
                "windows {p:?}"
            );
        }
    }

    /// clean_with under unix rules is util::clean_path's fold; under Windows rules it keeps
    /// the drive or UNC root and folds `..` below it.
    #[test]
    fn w_path_3_clean() {
        let u = OsKind::Unix;
        let w = OsKind::Windows;
        assert_eq!(cw("/a/./b//../c/", "/base", u), "/a/c");
        assert_eq!(cw("x/../../..", "/base/d", u), "/");
        assert_eq!(cw("x", "/base", u), "/base/x");
        assert_eq!(cw("x", "", u), "/x");
        assert_eq!(cw(r"a\b", "/base", u), r"/base/a\b");
        assert_eq!(cw("C:/x", "/base", u), "/base/C:/x");
        assert_eq!(cw(r"c:\a\.\b\..\c", "D:/base", w), "C:/a/c");
        assert_eq!(cw("C:/../..", "D:/base", w), "C:/");
        assert_eq!(cw("x/../y", r"d:\base\", w), "D:/base/y");
        assert_eq!(cw(r"\\srv\share\a\..\..\b", "C:/", w), "//srv/share/b");
        assert_eq!(cw(r"\\?\UNC\srv\share\a", "C:/", w), "//srv/share/a");
        assert_eq!(cw(r"\\?\C:\a\\b", "C:/", w), "C:/a/b");
        assert_eq!(cw("/x", "C:/base", w), "C:/base/x");
        // a base that cannot be read (empty): `/` is the root, as Perl's undef base gives
        assert_eq!(cw("x", "", w), "/x");
    }

    /// W-PATH-2's resolve: clean_with's fold, but under Windows rules a rooted path with no
    /// drive and a drive-relative one are refused (clean_with alone joins them to the base:
    /// `w_path_3_clean` above), and so is a relative path against a cwd that is not absolute.
    #[test]
    fn w_path_3_resolve() {
        let u = OsKind::Unix;
        let w = OsKind::Windows;
        let r = |p: &str, cwd: &str, os| {
            resolve(p.as_bytes(), cwd.as_bytes(), os).map(|v| String::from_utf8(v).unwrap())
        };
        let some = |s: &str| Some(s.to_string());
        assert_eq!(r(r"x\y", "C:/work", w), some("C:/work/x/y"));
        assert_eq!(r(r"..\..\x", r"C:\", w), some("C:/x"));
        assert_eq!(r(r"d:\other\x", "C:/work", w), some("D:/other/x"));
        assert_eq!(r(r"\\?\D:\x", "C:/work", w), some("D:/x"));
        assert_eq!(r(r"\\srv\share\..\x", "C:/work", w), some("//srv/share/x"));
        for refused in [r"\x", "/srv/x", "/c/x", "C:x", r"d:x\y"] {
            assert_eq!(r(refused, "C:/work", w), None, "{refused:?}");
        }
        assert_eq!(r("x", "", w), None);
        assert_eq!(r("x", "/srv", w), None);
        // a drive-form root resolves to itself, never joined to the cwd (W-PATH-3)
        assert_eq!(r(r"C:\w\t", "C:/w/t", w), some("C:/w/t"));
        assert_eq!(r("./x//y/../z", "/srv/work", u), some("/srv/work/x/z"));
        assert_eq!(r("../../x", "/", u), some("/x"));
        assert_eq!(r("x", "", u), some("/x"));
        assert_eq!(r("C:x", "/srv", u), some("/srv/C:x"));
        assert_eq!(same_path(b"C:/Work/", br"c:\work", w), Some(true));
        assert_eq!(same_path(b"/srv/Work", b"/srv/work", u), Some(false));
        assert_eq!(same_path(b"x", b"x", u), None);
        assert_eq!(same_path(b"C:/x", b"C:x", w), None);
    }

    /// The prefix checks: the profile example, a profile folder's .claude against the same path in
    /// other letter cases.
    #[test]
    fn w_path_3_inside() {
        let u = OsKind::Unix;
        let w = OsKind::Windows;
        let root = b"C:/Profiles/X/.claude";
        assert!(is_inside(b"c:/profiles/x/.CLAUDE/x", root, w));
        assert!(!is_inside(b"c:/profiles/x/.CLAUDE/x", root, u));
        assert!(is_inside(br"c:\profiles\x\.claude", root, w));
        assert!(is_inside(
            b"C:/Profiles/X/.claude/",
            b"C:/Profiles/X/.claude/",
            w
        ));
        assert!(!is_inside(b"C:/Profiles/X/.claudex", root, w));
        assert!(!is_inside(b"C:/Profiles/X", root, w));
        assert!(!is_inside(b"D:/Profiles/X/.claude", root, w));
        assert!(is_inside(b"C:/a", b"C:/", w));
        assert!(is_inside(b"/a/b", b"/", u));
        assert!(is_inside(b"/a/b", b"/a", u));
        assert!(!is_inside(b"/A/b", b"/a", u));
        assert!(!is_inside(b"/ab", b"/a", u));
        assert!(is_inside(b"//SRV/Share/x", b"//srv/share", w));
        // non-ASCII letters fold too; a character whose upper case is longer stays
        assert!(is_inside(
            "C:/Profiles/ÉLODIE/x".as_bytes(),
            "c:/profiles/élodie".as_bytes(),
            w
        ));
        assert!(!is_inside(
            "C:/STRASSE/x".as_bytes(),
            "C:/straße".as_bytes(),
            w
        ));
        // bytes that are not UTF-8: ASCII case only
        assert!(is_inside(b"C:/A\xff/x", b"c:/a\xff", w));
        assert!(!is_inside(b"C:/a\xe9/x", b"C:/a\xc9", w));
    }

    /// W-PROC-4's console events: which signal each stands for, and the seam's names.
    #[test]
    fn console_events_stand_for_int_and_term() {
        use console::*;
        assert_eq!(console_event_signal(CTRL_C), Some(2));
        for e in [CTRL_BREAK, CTRL_CLOSE, CTRL_SHUTDOWN] {
            assert_eq!(console_event_signal(e), Some(15), "event {e}");
        }
        // logoff goes on to the next handler: it reaches only services, for any user's logoff
        for e in [CTRL_LOGOFF, 3, 4, 7, u32::MAX] {
            assert_eq!(console_event_signal(e), None, "event {e}");
        }
        assert_eq!(console_event_named("CTRL_BREAK"), Some(CTRL_BREAK));
        assert_eq!(console_event_named("CTRL_CLOSE"), Some(2));
        assert_eq!(console_event_named("INT"), None);
        assert_eq!(console_event_named("ctrl_c"), None);
        for (_, e) in NAMED {
            if let Some(sig) = console_event_signal(e) {
                assert!(crate::exit::SIGNALS.contains(&sig), "event {e}");
            }
        }
    }

    /// proc::run's wait for its own console handler after a child ended (Windows).
    #[test]
    fn console_wait_after_the_child() {
        use std::time::Duration;
        let ms = Duration::from_millis;
        assert_eq!(STATUS_CONTROL_C_EXIT, -1073741510);
        // the handler started: wait for it to end the process, within its budget and a margin
        assert!(console_wait_more(0, true, ms(0)));
        assert!(console_wait_more(
            STATUS_CONTROL_C_EXIT,
            true,
            CONSOLE_EVENT_WAIT
        ));
        assert!(console_wait_more(
            1,
            true,
            CONSOLE_EVENT_WAIT + crate::exit::CLEANUP_GRACE - ms(1)
        ));
        assert!(!console_wait_more(
            1,
            true,
            CONSOLE_EVENT_WAIT + crate::exit::CLEANUP_GRACE
        ));
        // a child an event ended, the handler not started yet: wait up to CONSOLE_EVENT_WAIT
        assert!(console_wait_more(STATUS_CONTROL_C_EXIT, false, ms(0)));
        assert!(console_wait_more(
            STATUS_CONTROL_C_EXIT,
            false,
            CONSOLE_EVENT_WAIT - ms(1)
        ));
        assert!(!console_wait_more(
            STATUS_CONTROL_C_EXIT,
            false,
            CONSOLE_EVENT_WAIT
        ));
        // any other end, no event: go on at once
        for code in [0, 1, 143, 130, -1, 0xC000_0005_u32 as i32] {
            assert!(!console_wait_more(code, false, ms(0)), "{code}");
        }
    }
}
