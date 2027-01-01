//! util: what slice A needs of plugin/helper/lib/util.pm beyond the leaf modules, and Perl's
//! string operators over `jsonc::PStr` that the core layer's functions share.
//!
//! util.pm's other functions are in the leaf modules; call them there:
//! - home, expand_tilde, dirname, basename, clean_path, real_path, mkdir_p, read_file: `plat::fs`;
//! - now, clock_ms, sleep_ms, iso, iso_ms (`iso(t, true)`), parse_iso, timegm: `timefmt`;
//! - append, write_excl: `lock`; run, which: `proc::run`; rand_hex: `sha`; test_mode: `seams`;
//! - fsb and to_bytes are a string's buffer (`PStr::b`), text is `text` here.
//!
//! util::os has no twin: the native helper is never an MSYS or Cygwin program, so root_form and
//! posix_form carry W-PATH-2's rule for a native Windows build in place of the MSYS one, and
//! `STORE_TEST_OS`, `STORE_TEST_CYGDRIVE` and `STORE_TEST_NO_CYGWIN` are not read.

use crate::jsonc::{PStr, Val};
use crate::plat::fs::Died;
use crate::plat::{self, OsKind, fs};
use std::io::Write;

// ------------------------------------------------------------------ Perl strings

/// util::text of bytes: a byte string with a byte >= 80 that Perl's `utf8::decode` takes becomes
/// a character string; any other stays bytes.
pub fn text(b: &[u8]) -> PStr {
    crate::rx::text(&PStr::bytes(b))
}

/// Perl's `.`: a character string when either part is one (the byte part is then upgraded: its
/// bytes read as Latin-1), else bytes.
pub fn cat(parts: &[&PStr]) -> PStr {
    if parts.iter().all(|p| !p.utf8) {
        return PStr {
            b: parts.iter().flat_map(|p| p.b.iter().copied()).collect(),
            utf8: false,
        };
    }
    PStr {
        b: parts.iter().flat_map(|p| p.upgraded().b).collect(),
        utf8: true,
    }
}

/// Perl's `eq`: the same characters, whatever the flags.
pub fn eq(a: &PStr, b: &PStr) -> bool {
    a.key_form() == b.key_form()
}

/// `eq` with an ASCII literal.
pub fn is(a: &PStr, lit: &str) -> bool {
    a.b == lit.as_bytes()
}

/// Perl's `length`: characters of a character string, bytes of a byte string.
pub fn length(s: &PStr) -> usize {
    if s.utf8 {
        // each character's first byte
        s.b.iter().filter(|&&b| b & 0xC0 != 0x80).count()
    } else {
        s.b.len()
    }
}

/// `substr(s, 0, n)`.
pub fn head(s: &PStr, n: usize) -> PStr {
    if !s.utf8 {
        return PStr {
            b: s.b[..s.b.len().min(n)].to_vec(),
            utf8: false,
        };
    }
    let mut b = Vec::new();
    for cp in s.code_points().into_iter().take(n) {
        crate::jsonc::push_utf8(&mut b, cp);
    }
    PStr { b, utf8: true }
}

/// Perl's `lc`: ASCII letters of a byte string (no locale, no unicode_strings), every letter of a
/// character string, one character at a time (no final-sigma rule, as Perl's).
pub fn lc(s: &PStr) -> PStr {
    if !s.utf8 {
        return PStr {
            b: s.b.to_ascii_lowercase(),
            utf8: false,
        };
    }
    let mut b = Vec::with_capacity(s.b.len());
    for cp in s.code_points() {
        match u32::try_from(cp).ok().and_then(char::from_u32) {
            Some(c) => c
                .to_lowercase()
                .for_each(|l| crate::jsonc::push_utf8(&mut b, u64::from(l as u32))),
            None => crate::jsonc::push_utf8(&mut b, cp),
        }
    }
    PStr { b, utf8: true }
}

/// Perl's `\s` for one character of a character string (White_Space) or a byte string (ASCII).
pub(crate) fn space(cp: u64, chars: bool) -> bool {
    if chars {
        u32::try_from(cp)
            .ok()
            .and_then(char::from_u32)
            .is_some_and(char::is_whitespace)
    } else {
        matches!(cp, 0x09..=0x0d | 0x20)
    }
}

/// settings::trim: `s/\A\s+//; s/\s+\z//`.
pub fn trim(s: &PStr) -> PStr {
    let cps = s.code_points();
    let from = cps
        .iter()
        .position(|&c| !space(c, s.utf8))
        .unwrap_or(cps.len());
    let to = cps
        .iter()
        .rposition(|&c| !space(c, s.utf8))
        .map_or(from, |i| i + 1);
    let mut b = Vec::with_capacity(s.b.len());
    for &cp in &cps[from..to] {
        if s.utf8 {
            crate::jsonc::push_utf8(&mut b, cp);
        } else {
            b.push(cp as u8);
        }
    }
    PStr { b, utf8: s.utf8 }
}

/// `s/\s+$//`: with no blank left at the end, the final newline goes too.
pub fn trim_end(s: &PStr) -> PStr {
    let cps = s.code_points();
    let to = cps
        .iter()
        .rposition(|&c| !space(c, s.utf8))
        .map_or(0, |i| i + 1);
    head(s, to)
}

/// Perl's `/\S/`.
pub fn has_nonspace(s: &PStr) -> bool {
    s.code_points().iter().any(|&c| !space(c, s.utf8))
}

/// A decoded JSON object (Perl: `ref $v eq 'HASH'`).
pub fn is_hash(v: &Val) -> bool {
    matches!(v, Val::Map(_))
}

/// `"$v"` of a plain scalar or a JSON true or false (jsonc::Bool's `""`: `true`, `false`); None
/// for undef, a list or an object.
pub fn scalar(v: &Val) -> Option<PStr> {
    match v {
        Val::Str(p) | Val::NumStr(p) => Some(p.clone()),
        Val::Num(n) => Some(PStr::ascii(&crate::jsonc::fmt_num(*n))),
        Val::Bool(b) => Some(PStr::ascii(if *b { "true" } else { "false" })),
        Val::Null | Val::Arr(_) | Val::Obj(_) | Val::Map(_) => None,
    }
}

/// `scalar` of a value that is not a reference (`!ref $v`): a JSON true or false is one.
pub fn plain(v: &Val) -> Option<PStr> {
    match v {
        Val::Bool(_) => None,
        _ => scalar(v),
    }
}

/// `"$v->{key}"` when it is defined: a list or an object is its address in Perl, a text that is no word
/// and no pattern's; it is never "missing".
pub fn defined_at(v: &Val, key: &str) -> Option<PStr> {
    match v.get(key)? {
        Val::Null => None,
        v => Some(scalar(v).unwrap_or_else(|| PStr::ascii("REF(0x0)"))),
    }
}

/// `$v->{key}` when it is defined and not a reference.
pub fn plain_at(v: &Val, key: &str) -> Option<PStr> {
    v.get(key).and_then(plain)
}

/// Perl's truth of a value: undef, "", "0" and the number 0 are false, a list or an object is true.
pub fn truthy(v: Option<&Val>) -> bool {
    match v {
        None | Some(Val::Null) => false,
        Some(Val::Bool(b)) => *b,
        Some(Val::Arr(_) | Val::Obj(_) | Val::Map(_)) => true,
        Some(v) => scalar(v).is_some_and(|p| !(p.b.is_empty() || p.b == b"0")),
    }
}

/// util::parse_iso of a value: epoch seconds, or None for no time.
pub fn epoch_of(v: Option<&Val>) -> Option<f64> {
    super::cachestate::epoch(&v.and_then(scalar)?)
}

/// Perl's number of a value: a text's leading number, 0 without one and for undef.
pub fn number_of(v: Option<&Val>) -> f64 {
    v.and_then(crate::secrets::numeric).unwrap_or(0.0)
}

/// `$name =~ /^<prefix>\d+\.json$/` and the like: the digits at the start of `b` and what follows.
pub fn digits(b: &[u8]) -> (&[u8], &[u8]) {
    b.split_at(b.iter().take_while(|c| c.is_ascii_digit()).count())
}

/// Perl's `join($sep, @parts)`.
pub fn join_with(sep: &str, parts: &[PStr]) -> PStr {
    let sep = PStr::ascii(sep);
    let mut all: Vec<&PStr> = Vec::with_capacity(parts.len() * 2);
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            all.push(&sep);
        }
        all.push(p);
    }
    cat(&all)
}

/// Perl's `split /<sep>/, $bytes`: no empty fields at the end (none at all for an empty text).
pub fn split(b: &[u8], sep: u8) -> Vec<&[u8]> {
    let mut out: Vec<&[u8]> = b.split(|&c| c == sep).collect();
    while out.last().is_some_and(|f| f.is_empty()) {
        out.pop();
    }
    out
}

/// Bytes joined.
pub fn join(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

// ------------------------------------------------------------------ paths

/// util::abbrev: display text (`text`), the home folder written `~`. An empty home and `/` change
/// nothing.
pub fn abbrev(p: &[u8]) -> PStr {
    abbrev_with(&text(p), &text(&fs::home()))
}

/// `abbrev` of a path that may be a character string.
pub fn abbrev_text(p: &PStr) -> PStr {
    abbrev_with(&crate::rx::text(p), &text(&fs::home()))
}

fn abbrev_with(p: &PStr, h: &PStr) -> PStr {
    if h.b.is_empty() || is(h, "/") {
        return p.clone();
    }
    if eq(p, h) {
        return PStr::ascii("~");
    }
    let mut under = h.key_form().into_owned();
    under.push(b'/');
    if !p.key_form().starts_with(&under) {
        return p.clone();
    }
    // the characters after `<home>/`, in p's own form
    let rest = if p.utf8 || p.b.is_ascii() {
        p.b[under.len()..].to_vec()
    } else {
        p.b[length(h) + 1..].to_vec()
    };
    PStr {
        b: join(&[b"~/", &rest]),
        utf8: p.utf8,
    }
}

/// util::root_form: a store root as configured, as an absolute path in this platform's form, or
/// None when it has none (never joined to the current folder; the caller refuses it as
/// root-invalid). `~` first. Unix: a path that starts with `/`, as it is. Windows (W-PATH-2, in
/// place of the MSYS rule): `X:/x`, `X:\x`, UNC and the verbatim forms in W-PATH-1's form; a
/// rooted path with no drive (the MSYS `/c/x` too) and `C:x` have none.
pub fn root_form(p: &[u8]) -> Option<Vec<u8>> {
    if p.is_empty() {
        return None;
    }
    root_form_for(&fs::expand_tilde(p), OsKind::HOST)
}

/// `root_form` after `~`, under either OS's rules.
pub fn root_form_for(p: &[u8], os: OsKind) -> Option<Vec<u8>> {
    plat::is_absolute(p, os).then(|| plat::output_form(p, os))
}

/// util::posix_form: a path another program printed, in this platform's form. Unix: as it is.
/// Windows (Git for Windows prints `C:/x`): W-PATH-1's form of a drive path, else as it is.
pub fn posix_form(p: &[u8]) -> Vec<u8> {
    match root_form_for(p, OsKind::HOST) {
        Some(f) => f,
        None => p.to_vec(),
    }
}

// ------------------------------------------------------------------ files

/// An environment variable's bytes (never a STORE_TEST_* seam: `seams::env`).
///
/// On Windows a path of it is in W-PATH-1's form, and HOME is the home folder whether or not it is set
/// (W-PATH-4: a native program is often given USERPROFILE alone).
pub fn env(name: &str) -> Option<Vec<u8>> {
    const PATHS: [&str; 7] = [
        "CLAUDE_CODE_EXECPATH",
        "CLAUDE_CODE_TMPDIR",
        "CLAUDE_CONFIG_DIR",
        "CLAUDE_PLUGIN_DATA",
        "CLAUDE_PLUGIN_ROOT",
        "CLAUDE_PROJECT_DIR",
        "TMPDIR",
    ];
    if OsKind::HOST == OsKind::Windows && name == "HOME" {
        return Some(fs::home()).filter(|h| !h.is_empty());
    }
    let v = crate::seams::env(name).map(|v| fs::os_text(&v));
    if PATHS.contains(&name) {
        return v.map(|v| plat::output_form(&v, OsKind::HOST));
    }
    v
}

/// $XDG_STATE_HOME as Perl takes it: a value that starts with `/`; any other reads as unset, on Windows
/// `C:\state` and `C:/state` too (Perl under Git Bash and the launcher pass them over, so a helper that
/// took them would keep a second state tree). There `/c/state` is `C:/state`; a folder of Git Bash's own
/// (`/tmp/x`) cannot be told and reads as unset.
pub fn state_home() -> Option<Vec<u8>> {
    let v = crate::seams::env("XDG_STATE_HOME")?;
    state_home_of(&fs::os_text(&v), OsKind::HOST)
}

fn state_home_of(v: &[u8], os: OsKind) -> Option<Vec<u8>> {
    let v = Some(v).filter(|v| v.starts_with(b"/"))?;
    crate::skills::prune_paths::told(v, os)
}

/// The members of a payload from Claude Code that are paths.
const PAYLOAD_PATHS: [&str; 7] = [
    "agent_transcript_path",
    "background_output_path",
    "current_dir",
    "cwd",
    "project_dir",
    "scratchpad_dir",
    "transcript_path",
];

/// A payload of Claude Code's as this helper reads it: on Windows its paths come as `C:\\x` and are kept
/// in W-PATH-1's form (`C:/x`), two levels deep (the status line's `workspace`).
pub fn own_paths(v: &mut Val, os: OsKind) {
    fn walk(v: &mut Val, os: OsKind, deep: usize) {
        let (Val::Map(l) | Val::Obj(l)) = v else {
            return;
        };
        for (k, v) in l {
            match v {
                Val::Str(p) if PAYLOAD_PATHS.iter().any(|n| is(k, n)) => {
                    p.b = plat::output_form(&p.b, os);
                }
                _ if deep > 0 => walk(v, os, deep - 1),
                _ => {}
            }
        }
    }
    if os == OsKind::Windows {
        walk(v, os, 1);
    }
}

/// A byte string as one word of a child's argv: unix as it is; Windows its UTF-8, lossily
/// (W-ENC), with no change of `/` (git takes `C:/x`).
pub fn os_word(b: &[u8]) -> std::ffi::OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(b).to_os_string()
    }
    #[cfg(windows)]
    {
        String::from_utf8_lossy(b).into_owned().into()
    }
}

/// An absolute path in this platform's form (Perl: `m{\A/}`).
pub fn is_abs(p: &[u8]) -> bool {
    plat::is_absolute(p, OsKind::HOST)
}

/// Perl's `m{^/}`, asked of a path that Claude Code, a person or a handoff names: on Windows one with a
/// drive (`C:/x`) is such a path too.
pub fn rooted(p: &[u8]) -> bool {
    p.starts_with(b"/") || is_abs(p)
}

/// util::list_dir: the names in a folder, sorted by their bytes; none when it cannot be read.
pub fn list_dir(dir: &[u8]) -> Vec<Vec<u8>> {
    let Ok(rd) = std::fs::read_dir(fs::path(dir)) else {
        return Vec::new();
    };
    let mut out: Vec<Vec<u8>> = rd.flatten().map(|e| fs::os_text(&e.file_name())).collect();
    out.sort();
    out
}

/// util::list_dir_max: at most `max` names of a folder, in the order the system gives them; reading
/// stops there, so a huge folder costs no more than the bound.
pub fn list_dir_max(dir: &[u8], max: usize) -> Vec<Vec<u8>> {
    if max == 0 {
        return Vec::new();
    }
    let Ok(rd) = std::fs::read_dir(fs::path(dir)) else {
        return Vec::new();
    };
    rd.map_while(Result::ok)
        .take(max)
        .map(|e| fs::os_text(&e.file_name()))
        .collect()
}

/// The last `n` bytes of a file, the line they start in cut or whole, and where they start; None when it
/// cannot be opened. A read that fails (a folder) gives none.
pub fn last_bytes(path: &[u8], n: u64) -> Option<(Vec<u8>, u64)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(fs::path(path)).ok()?;
    let size = f.metadata().map_or(0, |m| m.len());
    let start = size.saturating_sub(n);
    let mut data = Vec::new();
    if f.seek(SeekFrom::Start(start)).is_err() || f.read_to_end(&mut data).is_err() {
        data.clear();
    }
    Some((data, start))
}

/// util::read_tail: the last `n` bytes of a file, without the line they start in; None when it cannot
/// be opened. A read that fails (a folder) gives none.
pub fn read_tail(path: &[u8], n: u64) -> Option<Vec<u8>> {
    let (mut data, start) = last_bytes(path, n)?;
    if start > 0
        && let Some(end) = data.iter().position(|&c| c == b'\n')
    {
        data.drain(..=end);
    }
    Some(data)
}

/// util::copy_file: the file's bytes to `dst`, whose mode is `mode`; how many. With `excl` None when
/// `dst` is there already; else what was there is replaced. A copy that fails leaves the part it wrote.
pub fn copy_file(src: &[u8], dst: &[u8], excl: bool, mode: u32) -> Result<Option<u64>, Died> {
    use std::io::Read;
    let mut from = std::fs::File::open(fs::path(src)).map_err(|e| Died::at("open", src, &e))?;
    fs::mkdir_p(&fs::dirname(dst))?;
    let to = fs::path(dst);
    let mut o = std::fs::OpenOptions::new();
    o.write(true);
    if excl {
        o.create_new(true);
    } else {
        o.create(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode);
    }
    let mut out = match o.open(&to) {
        Ok(f) => f,
        Err(e) if excl && e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None),
        Err(e) => return Err(Died::at("create", dst, &e)),
    };
    let mut total = 0;
    let mut buf = vec![0; 1 << 16];
    loop {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                crate::lock::write_all(&mut out, &buf[..n])?;
                total += n as u64;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Died::at("read", src, &e)),
        }
    }
    crate::lock::close(out).map_err(|e| Died::at("close", dst, &e))?;
    set_mode(&to, mode);
    Ok(Some(total))
}

/// Perl's Cwd::abs_path (Cwd.xs's bsd_realpath): each part looked up in turn and links followed. A last
/// part that does not exist is no error, any other is None.
#[cfg(unix)]
pub fn abs_path(p: &[u8]) -> Option<Vec<u8>> {
    const LINKS_MAX: usize = if cfg!(target_os = "macos") { 32 } else { 20 };
    if p.is_empty() || p.contains(&0) {
        return None;
    }
    let mut done: Vec<u8> = b"/".to_vec();
    if p[0] != b'/' {
        done = fs::os_text(std::env::current_dir().ok()?.as_os_str());
    }
    let up = |done: &mut Vec<u8>| {
        let at = done.iter().rposition(|&c| c == b'/').unwrap_or(0);
        done.truncate(at.max(1));
    };
    let mut left = p.to_vec();
    let mut links = 0;
    while !left.is_empty() {
        let end = left.iter().position(|&c| c == b'/');
        let rest = end.map_or(Vec::new(), |i| left[i + 1..].to_vec());
        let part = left[..end.unwrap_or(left.len())].to_vec();
        left = rest;
        match part.as_slice() {
            b"" | b"." => continue,
            b".." => {
                up(&mut done);
                continue;
            }
            _ => {}
        }
        if done.last() != Some(&b'/') {
            done.push(b'/');
        }
        done.extend_from_slice(&part);
        let here = fs::path(&done);
        match std::fs::symlink_metadata(&here) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && end.is_none() => {
                return Some(done);
            }
            Err(_) => return None,
            Ok(m) if m.is_symlink() => {
                links += 1;
                if links > LINKS_MAX {
                    return None;
                }
                let mut to = fs::os_text(std::fs::read_link(&here).ok()?.as_os_str());
                if to.first() == Some(&b'/') {
                    done = b"/".to_vec();
                } else {
                    up(&mut done);
                }
                if end.is_some() {
                    to.push(b'/');
                    to.extend_from_slice(&left);
                }
                left = to;
            }
            Ok(_) => {}
        }
    }
    Some(done)
}

/// The real path of a file that exists, in W-PATH-1's form.
#[cfg(windows)]
pub fn abs_path(p: &[u8]) -> Option<Vec<u8>> {
    let real = std::fs::canonicalize(fs::path(p)).ok()?;
    Some(plat::output_form(
        &fs::os_text(real.as_os_str()),
        OsKind::HOST,
    ))
}

/// util::write_atomic: the whole file by a temp name beside it (`<path>.tmp-<pid>-<4 hex>`) and a
/// rename. Err: util.pm's die texts without the newline. A write the system reports only as the file
/// is closed (a quota, a network folder) ends it before the rename, so the file there stays. The temp
/// file goes when the rename fails, and stays after a write or a close that failed, as in Perl; on a
/// signal it goes too (exit.rs's clean-ups), where Perl leaves it.
pub fn write_atomic(path: &[u8], data: &[u8], mode: u32) -> Result<(), Died> {
    write_atomic_with(path, data, mode, false, crate::lock::close)
}

/// watch::io::write_atomic: the same, and the temp file goes whatever failed.
pub fn write_atomic_tidy(path: &[u8], data: &[u8], mode: u32) -> Result<(), Died> {
    write_atomic_with(path, data, mode, true, crate::lock::close)
}

/// `write_atomic` with `close` closing the temp file (a test makes it fail).
fn write_atomic_with(
    path: &[u8],
    data: &[u8],
    mode: u32,
    tidy: bool,
    close: impl FnOnce(std::fs::File) -> std::io::Result<()>,
) -> Result<(), Died> {
    fs::mkdir_p(&fs::dirname(path))?;
    let mut tmp = path.to_vec();
    tmp.extend_from_slice(
        format!(".tmp-{}-{}", std::process::id(), crate::sha::rand_hex(4)).as_bytes(),
    );
    let tp = fs::path(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode);
    }
    let mut f = o.open(&tp).map_err(|e| Died::at("create", &tmp, &e))?;
    let token = crate::exit::register(crate::exit::Cleanup::RemoveFile(tp.clone()));
    let done = f
        .write_all(data)
        .map_err(|e| Died::from(format!("write: {}", fs::os_reason(&e))))
        .and_then(|()| {
            close(f).map_err(|e| Died::at("close", &tmp, &e))?;
            set_mode(&tp, mode);
            fs::rename(&tp, &fs::path(path)).map_err(|e| {
                let e = Died::at("rename", path, &e);
                let _ = std::fs::remove_file(&tp);
                e
            })
        });
    let _ = crate::exit::unregister(token);
    if tidy && done.is_err() {
        let _ = std::fs::remove_file(&tp);
    }
    done
}

/// Perl's `chmod $mode, $path`, its result not read. Windows has no such mode.
pub fn set_mode(p: &std::path::Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = (p, mode);
}

/// util::trace: in test mode, one line of STORE_TEST_TRACE's file per step.
pub fn trace(step: &str) {
    if let Some(f) = crate::seams::get("STORE_TEST_TRACE").filter(|f| !f.is_empty()) {
        let _ = crate::lock::append(&fs::os_text(&f), format!("{step}\n").as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Perl takes of $XDG_STATE_HOME, and no more: a value that starts with `/`.
    #[test]
    fn the_state_home_is_perls() {
        let of =
            |v: &str, os| state_home_of(v.as_bytes(), os).map(|b| String::from_utf8(b).unwrap());
        for (v, want) in [
            (r"C:\state", None),
            ("C:/state", None),
            (r"c:\state", None),
            ("/c/state", Some("C:/state")),
            ("/c/state/", Some("C:/state")),
            ("//srv/share/state", Some("//srv/share/state")),
            ("/tmp/state", None),
            ("state", None),
            ("", None),
        ] {
            assert_eq!(of(v, OsKind::Windows).as_deref(), want, "{v}");
        }
        assert_eq!(of("/x/state/", OsKind::Unix).as_deref(), Some("/x/state/"));
        for v in [r"C:\state", "C:/state", "state", ""] {
            assert_eq!(of(v, OsKind::Unix), None, "{v}");
        }
    }

    /// A payload's paths come with backslashes on Windows and are kept with `/`; its texts are not touched.
    #[test]
    fn a_payload_s_paths_in_one_form() {
        let sent = br#"{"cwd":"c:\\w\\repo","prompt":"a\\b","scratchpad_dir":null,"transcript_path":"C:\\t\\x.jsonl","workspace":{"current_dir":"C:\\w"}}"#;
        let kept = br#"{"cwd":"C:/w/repo","prompt":"a\\b","scratchpad_dir":null,"transcript_path":"C:/t/x.jsonl","workspace":{"current_dir":"C:/w"}}"#;
        for (os, want) in [(OsKind::Windows, &kept[..]), (OsKind::Unix, &sent[..])] {
            let mut v = crate::jsonc::decode(sent).unwrap();
            own_paths(&mut v, os);
            assert_eq!(crate::jsonc::encode_bytes(&v), want, "{os:?}");
        }
        assert!(rooted(b"/w") && !rooted(b"w"));
        assert_eq!(rooted(b"C:/w"), cfg!(windows));
    }

    /// The disk says only at the close that the data did not get there: the file that was there
    /// stays whole, and the caller hears of it.
    #[test]
    fn a_close_that_fails_leaves_the_old_file() {
        let d = crate::testkit::fresh_dir("util-close").unwrap();
        let f = d.join("state.json");
        let path = fs::os_text(f.as_os_str());
        write_atomic(&path, b"good\n", 0o600).unwrap();
        let full = |f: std::fs::File| {
            drop(f);
            Err(std::io::Error::from(std::io::ErrorKind::StorageFull))
        };
        let e = write_atomic_with(&path, b"cut", 0o600, false, full).unwrap_err();
        assert!(e.to_string().starts_with("close "), "{e:?}");
        assert_eq!(std::fs::read(&f).unwrap(), b"good\n");
        // and what was written stays beside it, as Perl leaves it
        let left = list_dir(&fs::os_text(d.as_os_str()));
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(left.iter().any(|n| n.starts_with(b"state.json.tmp-")));
        // a rename that fails takes it away
        std::fs::create_dir_all(d.join("dir/x")).unwrap();
        let dir = fs::os_text(d.join("dir").as_os_str());
        let e = write_atomic(&dir, b"no", 0o600).unwrap_err();
        assert!(e.to_string().starts_with("rename "), "{e:?}");
        assert_eq!(list_dir(&fs::os_text(d.as_os_str())).len(), 3);
        write_atomic(&path, b"new\n", 0o600).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new\n");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn root_form_under_windows_rules() {
        let f = |p: &str| {
            root_form_for(p.as_bytes(), OsKind::Windows).map(|b| String::from_utf8(b).unwrap())
        };
        assert_eq!(f(r"c:\a\b").as_deref(), Some("C:/a/b"));
        assert_eq!(f("C:/a").as_deref(), Some("C:/a"));
        assert_eq!(f(r"\\srv\share\x").as_deref(), Some("//srv/share/x"));
        for bad in ["/c/x", r"\x", "/x", "C:x", "x", "C:", ""] {
            assert_eq!(f(bad), None, "{bad}");
        }
    }

    #[test]
    fn perl_strings() {
        let c = PStr::chars;
        let b = |s: &[u8]| PStr::bytes(s);
        assert_eq!(cat(&[&b(b"\xc3\xa9"), &b(b"x")]), b(b"\xc3\xa9x"));
        // a byte part beside a character part is read as Latin-1, as Perl's join does
        assert_eq!(cat(&[&b(b"\xe9"), &c("\u{3b1}")]), c("\u{e9}\u{3b1}"));
        assert!(eq(&b(b"\xe9"), &c("\u{e9}")) && !eq(&b(b"\xc3\xa9"), &c("\u{e9}")));
        assert_eq!(lc(&b(b"A\xc9")), b(b"a\xc9"));
        assert_eq!(lc(&c("A\u{c9}\u{212a}")), c("a\u{e9}k"));
        assert_eq!(trim(&c("\u{a0} x \u{3000}")), c("x"));
        assert_eq!(trim(&b(b"\xa0 x\x0b")), b(b"\xa0 x"));
        assert_eq!(trim(&b(b" \t")), b(b""));
        assert_eq!(head(&c("\u{e9}\u{e9}x"), 2), c("\u{e9}\u{e9}"));
        assert_eq!(split(b"a\n\nb\n\n", b'\n'), [&b"a"[..], b"", b"b"]);
        assert!(split(b"", b'\n').is_empty());
    }

    #[test]
    fn abbrev_keeps_the_form_of_the_path() {
        let a = |p: PStr, h: &[u8]| abbrev_with(&p, &text(h));
        assert_eq!(a(text(b"/h/x"), b"/h"), PStr::ascii("~/x"));
        assert_eq!(a(text(b"/h"), b"/h"), PStr::ascii("~"));
        assert_eq!(a(text(b"/hx"), b"/h"), PStr::ascii("/hx"));
        assert_eq!(a(text(b"/x"), b"/"), PStr::ascii("/x"));
        assert_eq!(a(text("/h/é".as_bytes()), b"/h"), PStr::chars("~/é"));
        assert_eq!(
            a(text("/é/x".as_bytes()), "/é".as_bytes()),
            PStr::chars("~/x")
        );
        assert_eq!(a(text(b"/h/\xff"), b"/h"), PStr::bytes(b"~/\xff"));
    }
}
