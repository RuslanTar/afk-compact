//! sutil: the small tools of the skill commands (plugin/helper/lib/skills/util.pm).
//!
//! In the skills a text is characters and a path is one too: [`text`] decodes what comes in, once, and a
//! string's buffer (`PStr::b`) is what goes out: to a file, to the terminal and to the system. Bytes that
//! are no UTF-8 stay bytes. [`glue`] joins as Perl does, so a byte string beside a character string
//! is read as Latin-1, also in a path.
//!
//! Elsewhere: trace, os_word: corelib/util.rs; trim: `util::trim`.

use super::perl::S;
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;
use std::io::Write;

/// Something [`glue`] joins.
pub trait Part {
    fn part(&self) -> PStr;
}

impl Part for PStr {
    fn part(&self) -> PStr {
        self.clone()
    }
}

/// A literal under `use utf8`.
impl Part for &str {
    fn part(&self) -> PStr {
        super::cli::lit(self)
    }
}

impl Part for String {
    fn part(&self) -> PStr {
        super::cli::lit(self)
    }
}

/// Perl's `.` over all parts, or its `"$a/$b"`.
pub fn glue(parts: &[&dyn Part]) -> PStr {
    let l: Vec<PStr> = parts.iter().map(|p| p.part()).collect();
    util::cat(&l.iter().collect::<Vec<_>>())
}

/// Perl's `join`, the separator a literal under `use utf8`.
pub fn join(sep: &str, l: &[PStr]) -> PStr {
    let sep = super::cli::lit(sep);
    let mut all: Vec<&PStr> = l.iter().flat_map(|p| [&sep, p]).collect();
    all.drain(..all.len().min(1));
    util::cat(&all)
}

/// skills::util::text of a string: bytes that are UTF-8 become characters.
pub fn text(s: &PStr) -> PStr {
    crate::rx::text(s)
}

/// skills::util::text_deep: every string of a value, keys too.
pub fn text_deep(v: &Val) -> Val {
    let pairs = |kv: &Vec<(PStr, Val)>| kv.iter().map(|(k, v)| (text(k), text_deep(v))).collect();
    match v {
        Val::Str(p) => Val::Str(text(p)),
        Val::Arr(l) => Val::Arr(l.iter().map(text_deep).collect()),
        Val::Map(kv) => Val::Map(pairs(kv)),
        Val::Obj(kv) => Val::Obj(pairs(kv)),
        v => v.clone(),
    }
}

/// skills::util::env.
pub fn env(name: &str) -> Option<PStr> {
    util::env(name).map(|v| util::text(&v))
}

/// skills::util::cwd.
pub fn cwd() -> PStr {
    let d = std::env::current_dir().unwrap_or_default();
    util::text(&fs::os_text(d.as_os_str()))
}

/// skills::util::sha256_hex: of the string's bytes, a character string's UTF-8.
pub fn sha256_hex(s: &PStr) -> String {
    crate::sha::hex256(&s.b)
}

/// skills::util::rand_hex: `n` random bytes as 2n digits.
pub fn rand_hex(n: usize) -> String {
    crate::sha::rand_hex_bytes(n)
}

/// A JSON text with each control character that stands raw in a string written as an escape: the skills'
/// reader takes them, jsonc does not. One behind a backslash stays, as both refuse it.
fn escaped(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + 16);
    let (mut inside, mut quoted) = (false, false);
    for &c in raw {
        if inside && !quoted && c < 0x20 {
            out.extend(format!("\\u{c:04x}").bytes());
            continue;
        }
        inside ^= c == b'"' && !quoted;
        quoted = inside && c == b'\\' && !quoted;
        out.push(c);
    }
    out
}

/// A JSON text as [`json_decode`] takes it, each value still of the type it was written with.
pub fn json_typed(raw: &[u8]) -> Option<Val> {
    let v = jsonc::decode(raw).or_else(|_| jsonc::decode(&escaped(raw)));
    v.ok()
}

/// skills::util::json_decode: as jsonc::decode, with 1 and 0 for true and false, and a control character
/// written raw in a string stands for itself.
pub fn json_decode(raw: &[u8]) -> Option<Val> {
    // an escaped character past 7F is a character in the skills' reader, where jsonc's own string of
    // characters below 100 is bytes; a file that is no UTF-8 keeps its strings as read
    let chars = jsonc::is_lax_utf8(raw);
    let text = |p: PStr| {
        if chars && !p.b.is_ascii() {
            p.upgraded()
        } else {
            p
        }
    };
    fn plain(v: Val, text: &dyn Fn(PStr) -> PStr) -> Val {
        let pairs = |kv: Vec<(PStr, Val)>| {
            let kv = kv.into_iter();
            kv.map(|(k, v)| (text(k), plain(v, text))).collect()
        };
        match v {
            Val::Str(p) => Val::Str(text(p)),
            Val::Bool(b) => Val::Num(Num::Iv(i64::from(b))),
            Val::Arr(l) => Val::Arr(l.into_iter().map(|v| plain(v, text)).collect()),
            Val::Map(kv) => Val::Map(pairs(kv)),
            v => v,
        }
    }
    json_typed(raw).map(|v| plain(v, &text))
}

/// The strings in a JSON text that [`json_decode`] refuses for its nesting alone, where the skills' reader
/// has no limit; None for any other text.
pub fn too_deep(raw: &[u8]) -> Option<Vec<PStr>> {
    let raw = escaped(raw);
    let e = jsonc::decode(&raw).err()?;
    if !e.0.starts_with("json: nesting too deep") {
        return None;
    }
    let (mut out, mut from, mut quoted) = (Vec::new(), None, false);
    for (i, &c) in raw.iter().enumerate() {
        match from {
            None if c == b'"' => from = Some(i),
            None => {}
            Some(_) if quoted => quoted = false,
            Some(_) if c == b'\\' => quoted = true,
            Some(at) if c == b'"' => {
                from = None;
                if let Some(Val::Str(p)) = json_decode(&raw[at..=i]) {
                    out.push(p);
                }
            }
            Some(_) => {}
        }
    }
    Some(out)
}

/// A JSON file's object, read to 65,536 bytes, as the skills read their records.
pub fn read_object(path: &PStr) -> Option<Val> {
    let raw = read_file(path, Some(65536))?;
    json_decode(&raw).filter(util::is_hash)
}

/// `s/\A\s+//`.
pub fn trim_start(s: &PStr) -> PStr {
    let blank = |c: u8| matches!(c, 0x09..=0x0d | 0x20);
    if !s.b.first().is_some_and(|&c| blank(c) || c >= 0x80) {
        return s.clone();
    }
    // with a mark at the end, `trim` takes the start alone
    let mut t = util::trim(&glue(&[s, &"."]));
    t.b.pop();
    t
}

/// `$v->{key}` as a string: None for undef and for a list or an object.
pub fn str_at(v: &Val, key: &str) -> Option<PStr> {
    v.get(key).and_then(util::scalar)
}

// ------------------------------------------------------------------ time

/// skills::util::now: whole seconds (STORE_TEST_NOW in test mode).
pub fn now() -> i64 {
    crate::seams::get("STORE_TEST_NOW")
        .and_then(|v| iso_to_epoch(&util::text(&fs::os_text(&v))))
        .unwrap_or_else(|| {
            let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            d.map_or(0, |d| d.as_secs() as i64)
        })
}

/// skills::util::timegm: month 0 to 11. A month past the year counts no days, and the one before it
/// (-1) December's, as Perl's list index gives them.
fn timegm(s: i64, mi: i64, h: i64, d: i64, mo: i64, y: i64) -> i64 {
    const CUM: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap = i64::from(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0));
    let at = if mo < 0 { mo + 12 } else { mo };
    let cum = usize::try_from(at).ok().and_then(|i| CUM.get(i).copied());
    let days = (y - 1970) * 365 + (y - 1969) / 4 - (y - 1901) / 100
        + (y - 1601) / 400
        + cum.unwrap_or(0)
        + if mo > 1 { leap } else { 0 }
        + d
        - 1;
    days * 86400 + h * 3600 + mi * 60 + s
}

/// skills::util::utc_offset.
pub fn utc_offset(e: i64) -> i64 {
    let Some(t) = timefmt::localtime(e) else {
        return 0;
    };
    let n = i64::from;
    timegm(
        n(t.sec),
        n(t.min),
        n(t.hour),
        n(t.mday),
        n(t.mon) - 1,
        t.year,
    ) - e
}

/// skills::util::iso_to_epoch: `2026-10-21T14:05[:12[.345]]`, then white space and a zone or none (local
/// time). A digit of another script is one, and counts as Perl numbers a text: not at all.
pub fn iso_to_epoch(iso: &PStr) -> Option<i64> {
    let iso = S(iso.clone());
    let c = iso.cap(
        r"\A(\d{4})-(\d\d)-(\d\d)[T ](\d\d):(\d\d)(?::(\d\d)(?:\.\d+)?)?\s*(Z|[+-]\d\d:?\d\d)?\z",
        "",
    )?;
    let n = |t: S| crate::lock::perl_numify(&t.0.b) as i64;
    let at = |k: usize| n(c.s(k));
    let e = timegm(at(6), at(5), at(4), at(3), at(2) - 1, at(1));
    let Some(zone) = c.o(7) else {
        return Some(e - utc_offset(e));
    };
    let Some(z) = zone.cap(r"([+-])(\d\d):?(\d\d)", "") else {
        return Some(e);
    };
    let off = n(z.s(2)) * 3600 + n(z.s(3)) * 60;
    Some(if z.s(1) == "-" { e + off } else { e - off })
}

// ------------------------------------------------------------------ files

/// skills::util::read_file: what opens but cannot be read, a folder too, reads as an empty file; what does not
/// open is None, never an empty file.
pub fn read_file(path: &PStr, max: Option<usize>) -> Option<Vec<u8>> {
    fs::read_file_skills(&path.b, max)
}

/// skills::util::read_text: a character cut at `max` is left out.
pub fn read_text(path: &PStr, max: Option<usize>) -> Option<PStr> {
    let data = read_file(path, max)?;
    let t = util::text(&data);
    if t.utf8 || data.is_ascii() || max.is_none_or(|m| data.len() < m) {
        return Some(t);
    }
    let cut = (1..=3).filter_map(|n| {
        let head = data.get(..data.len().checked_sub(n)?)?;
        jsonc::is_lax_utf8(head).then(|| util::text(head))
    });
    Some(cut.into_iter().next().unwrap_or(t))
}

/// skills::util::list_dir: the names in a folder, sorted by their characters; none when it cannot be
/// read.
pub fn list_dir(dir: &PStr) -> Vec<PStr> {
    let l = util::list_dir(&dir.b);
    let mut l: Vec<PStr> = l.iter().map(|n| util::text(n)).collect();
    l.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
    l
}

/// skills::util::mkdir_p: the folder and its missing parents, each set to mode 0700 (util::mkdir_p leaves what the
/// umask and a set-group-ID folder make of it).
pub fn mkdir_p(dir: &PStr) -> Result<(), Died> {
    fs::mkdir_p_then(&dir.b, |p| util::set_mode(p, 0o700))
}

/// skills::util::write_excl: false when the file is there already.
pub fn write_excl(path: &PStr, content: &PStr, mode: u32) -> Result<bool, Died> {
    let p = fs::path(&path.b);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode);
    }
    let mut f = match o.open(&p) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(Died::at("create", &path.b, &e)),
    };
    f.write_all(&content.b)
        .map_err(|e| Died::at("write", &path.b, &e))?;
    crate::lock::close(f).map_err(|e| Died::at("close", &path.b, &e))?;
    util::set_mode(&p, mode);
    Ok(true)
}

/// skills::util::write_replace: the whole file through a temp file beside it, for the skills' own files.
pub fn write_replace(path: &PStr, content: &PStr, mode: u32) -> Result<(), Died> {
    let n = u32::from_str_radix(&crate::sha::rand_hex(7), 16).unwrap_or(0) % 1_000_000;
    let tmp = glue(&[path, &format!(".tmp-{}-{n}", std::process::id())]);
    if !write_excl(&tmp, content, mode)? {
        return Err(Died([b"tmp exists: ", &tmp.b[..]].concat()));
    }
    std::fs::rename(fs::path(&tmp.b), fs::path(&path.b))
        .map_err(|e| Died::at("rename", &path.b, &e))
}

// ------------------------------------------------------------------ paths

/// Perl's `-d`.
pub fn is_dir(p: &PStr) -> bool {
    fs::path(&p.b).is_dir()
}

/// Perl's `-f`.
pub fn is_file(p: &PStr) -> bool {
    fs::path(&p.b).is_file()
}

/// Perl's `-e`: a link's target.
pub fn exists(p: &PStr) -> bool {
    fs::path(&p.b).exists()
}

/// Perl's `-l`.
pub fn is_link(p: &PStr) -> bool {
    fs::path(&p.b).is_symlink()
}

/// The file system's `lstat`.
pub fn lstat(p: &PStr) -> Option<std::fs::Metadata> {
    std::fs::symlink_metadata(fs::path(&p.b)).ok()
}

/// Whole seconds of a file's last change (Perl's `(stat)[9]`).
pub fn mtime(m: &std::fs::Metadata) -> i64 {
    #[cfg(unix)]
    {
        std::os::unix::fs::MetadataExt::mtime(m)
    }
    #[cfg(not(unix))]
    {
        let t = m.modified().ok();
        let d = t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        d.map_or(0, |d| d.as_secs() as i64)
    }
}

/// `$path =~ s{\A<from>(?=/|\z)}{<to>}`.
fn swap_head(p: &PStr, from: &PStr, to: &PStr) -> Option<PStr> {
    let n = util::length(from);
    let (head, rest) = split_chars(p, n);
    let under = rest.b.is_empty() || rest.b[0] == b'/';
    (util::eq(&head, from) && under).then(|| util::cat(&[to, &rest]))
}

/// The first `n` characters and the rest.
fn split_chars(p: &PStr, n: usize) -> (PStr, PStr) {
    let head = util::head(p, n);
    let rest = PStr {
        b: p.b[head.b.len()..].to_vec(),
        utf8: p.utf8,
    };
    (head, rest)
}

/// skills::util::expand_tilde: HOME alone, empty when it is not set.
pub fn expand_tilde(p: &PStr) -> PStr {
    let home = env("HOME").unwrap_or_else(|| PStr::ascii(""));
    swap_head(p, &PStr::ascii("~"), &home).unwrap_or_else(|| p.clone())
}

/// skills::util::abbrev_home: the home folder as `~`, for display.
pub fn abbrev_home(p: &PStr) -> PStr {
    let home = env("HOME").filter(|h| !h.b.is_empty());
    home.and_then(|h| swap_head(p, &h, &PStr::ascii("~")))
        .unwrap_or_else(|| p.clone())
}

/// skills::util::abs_path: the real path; a path whose folder is missing comes back as it is, joined to
/// the current folder.
pub fn abs_path(p: &PStr) -> Option<PStr> {
    if p.b.is_empty() {
        return None;
    }
    let mut p = expand_tilde(p);
    if !util::is_abs(&p.b) {
        p = glue(&[&cwd(), &"/", &p]);
    }
    Some(real_of(&p.b).map_or(p, |r| util::text(&r)))
}

/// `skills::util::abs_path($p) // $p`.
pub fn abs_or(p: &PStr) -> PStr {
    abs_path(p).unwrap_or_else(|| p.clone())
}

/// `Cwd::abs_path` of an absolute path: every link followed; the last part may be missing; None when
/// another one is. The names stay as they are written (on macOS realpath gives the disk's own letter
/// case, and Perl does not).
#[cfg(unix)]
pub fn real_of(p: &[u8]) -> Option<Vec<u8>> {
    /// The system's limit for a path, its end included.
    const MAX: usize = if cfg!(target_os = "macos") {
        1024
    } else {
        4096
    };
    const LINKS: usize = if cfg!(target_os = "macos") { 32 } else { 20 };
    if p.len() >= MAX {
        return None;
    }
    let mut out: Vec<u8> = b"/".to_vec();
    let mut left: Vec<u8> = p.strip_prefix(b"/")?.to_vec();
    let mut links = 0;
    let up = |out: &mut Vec<u8>| {
        if out.len() > 1 {
            out.pop();
            let at = out.iter().rposition(|&c| c == b'/').unwrap_or(0);
            out.truncate(at + 1);
        }
    };
    while !left.is_empty() {
        let cut = left.iter().position(|&c| c == b'/');
        let next = left[..cut.unwrap_or(left.len())].to_vec();
        left = cut.map_or_else(Vec::new, |i| left[i + 1..].to_vec());
        if !out.ends_with(b"/") {
            out.push(b'/');
        }
        match next.as_slice() {
            b"" | b"." => continue,
            b".." => {
                up(&mut out);
                continue;
            }
            _ => {}
        }
        out.extend_from_slice(&next);
        if out.len() >= MAX {
            return None;
        }
        let at = fs::path(&out);
        match std::fs::symlink_metadata(&at) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && cut.is_none() => {
                return Some(out);
            }
            Err(_) => return None,
            Ok(m) if m.file_type().is_symlink() => {
                if links > LINKS {
                    return None;
                }
                links += 1;
                let mut to = fs::os_text(std::fs::read_link(&at).ok()?.as_os_str());
                if to.starts_with(b"/") {
                    out.truncate(1);
                } else {
                    // the folder the link is in
                    out.push(b'/');
                    up(&mut out);
                }
                if cut.is_some() {
                    if !to.ends_with(b"/") {
                        to.push(b'/');
                    }
                    to.extend_from_slice(&left);
                }
                left = to;
            }
            Ok(_) => {}
        }
    }
    if out.len() > 1 && out.ends_with(b"/") {
        out.pop();
    }
    Some(out)
}

#[cfg(windows)]
pub fn real_of(p: &[u8]) -> Option<Vec<u8>> {
    let parent = fs::path(&fs::dirname(p));
    (fs::path(p).exists() || parent.is_dir()).then(|| fs::real_path(p))?
}

/// util::real_path: the real path of the nearest existing folder, then the missing parts. Bytes.
/// `fs::real_path` with [`real_of`]'s reading of the names.
pub fn core_real_path(p: &[u8]) -> Option<Vec<u8>> {
    let mut head = fs::clean_path(p, None)?;
    let mut tail: Vec<Vec<u8>> = Vec::new();
    while !fs::path(&head).exists() {
        let up = fs::dirname(&head);
        if up == head {
            break;
        }
        tail.insert(0, fs::basename(&head));
        head = up;
    }
    let mut out = real_of(&head).unwrap_or(head);
    for t in &tail {
        if out != b"/" {
            out.push(b'/');
        }
        out.extend_from_slice(t);
    }
    Some(out)
}

/// File::Basename::dirname.
pub fn dirname(p: &PStr) -> PStr {
    let strip = |b: &[u8]| -> Vec<u8> {
        let n = b.iter().rposition(|&c| c != b'/').map_or(1, |i| i + 1);
        b[..n.min(b.len())].to_vec()
    };
    let split = |b: &[u8]| -> (Vec<u8>, bool) {
        match b.iter().rposition(|&c| c == b'/') {
            Some(i) => (b[..=i].to_vec(), i + 1 == b.len()),
            None => (b"./".to_vec(), b.is_empty()),
        }
    };
    let (dir, bare) = split(&p.b);
    let mut dir = strip(&dir);
    if bare {
        dir = strip(&split(&dir).0);
    }
    PStr {
        b: dir,
        utf8: p.utf8,
    }
}

/// File::Basename::basename.
pub fn basename(p: &PStr) -> PStr {
    let end = p.b.iter().rposition(|&c| c != b'/').map_or(1, |i| i + 1);
    let b = &p.b[..end.min(p.b.len())];
    let name = match b.iter().rposition(|&c| c == b'/') {
        Some(i) if i + 1 < b.len() => &b[i + 1..],
        Some(_) => b,
        None if b.is_empty() => b"./",
        None => b,
    };
    PStr {
        b: name.to_vec(),
        utf8: p.utf8,
    }
}

/// skills::util::unset_value.
pub fn unset_value(v: Option<&PStr>) -> bool {
    crate::args::unset_value(v.map(|p| p.b.as_slice()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A file that is away for a moment reads whole or not at all: never as an empty one.
    #[test]
    fn a_file_that_comes_and_goes() {
        let d = crate::testkit::fresh_dir("sutil-away").unwrap();
        let (f, away) = (d.join("f.md"), d.join("away"));
        std::fs::write(&f, "text").unwrap();
        let path = util::text(&fs::os_text(f.as_os_str()));
        let over = std::sync::atomic::AtomicBool::new(false);
        let (mut whole, mut none) = (0, 0);
        std::thread::scope(|t| {
            t.spawn(|| {
                while !over.load(std::sync::atomic::Ordering::Relaxed) {
                    std::fs::rename(&f, &away).unwrap();
                    std::fs::rename(&away, &f).unwrap();
                }
            });
            for n in 0..60_000 {
                match read_file(&path, Some([1000, 2][n % 2])) {
                    None => none += 1,
                    Some(b) if b == b"text" || b == b"te" => whole += 1,
                    Some(b) => {
                        over.store(true, std::sync::atomic::Ordering::Relaxed);
                        panic!("read {n}: {b:?}");
                    }
                }
            }
            over.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        assert!(whole > 0, "{whole} {none}");
        // what opens and cannot be read is an empty one, as in Perl
        let dir = util::text(&fs::os_text(d.as_os_str()));
        assert_eq!(read_file(&dir, Some(9)), Some(Vec::new()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
