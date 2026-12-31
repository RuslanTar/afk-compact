//! watch/io: files, time, hashes and JSON for the watcher (plugin/helper/lib/watch/io.pm and the
//! writer of watch/json.pm): the part `reconcile` and the hooks reach.
//!
//! JSON is read by `jsonc::decode` (T11-Q3, native/README.md) and then put in watch::json's form:
//! every string its UTF-8 bytes, true and false the numbers 1 and 0. It is written by [`encode`],
//! watch::json's own writer, whose bytes differ from jsonc's: keys sorted, no short form of a
//! backspace or a form feed, U+2028 as it is, a large number as a number.
//!
//! Accepted: a string whose raw bytes are not UTF-8 is read as Latin-1, so it is written back as the
//! UTF-8 of those characters, where watch::json passes the bytes through.
//!
//! The wall clock for budgets (`mono`) is `std::time::Instant` here.

use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::lock::{self, Os};
use crate::plat::fs;
use crate::timefmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

/// watch::io's $MAX_ROW: a row's bytes, its newline included.
pub const MAX_ROW: usize = 4096;
/// The most read_json_file and the cache's records read of a file.
pub const MAX_JSON: usize = 1 << 20;

/// What a watcher function dies with: its class, as Perl's text without the newline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Die(pub &'static str);

/// The run's deadline has passed: nothing of the run is kept.
pub const HARD_STOP: Die = Die("hard-stop");

// ------------------------------------------------------------------ JSON

/// watch::json::decode, None where it dies (module text).
pub fn decode(raw: &[u8]) -> Option<Val> {
    jsonc::decode(raw).ok().map(plain)
}

/// watch::json::bytes, with true and false as watch::json reads them: 1 and 0.
pub fn plain(v: Val) -> Val {
    bytes(v, false)
}

/// watch::json::bytes of a payload, which core's codec has read: its true and false are references there,
/// so they stay what they are, and no text or number is read from them.
pub fn payload(v: Val) -> Val {
    bytes(v, true)
}

fn bytes(v: Val, bools: bool) -> Val {
    match v {
        Val::Bool(b) if !bools => Val::Num(Num::Iv(i64::from(b))),
        Val::Str(p) => Val::Str(PStr::bytes(&utf8(p))),
        Val::NumStr(p) => Val::NumStr(PStr::bytes(&utf8(p))),
        Val::Arr(a) => Val::Arr(a.into_iter().map(|v| bytes(v, bools)).collect()),
        Val::Obj(kv) | Val::Map(kv) => Val::Map(
            kv.into_iter()
                .map(|(k, v)| (PStr::bytes(&utf8(k)), bytes(v, bools)))
                .collect(),
        ),
        v => v,
    }
}

/// A string's UTF-8 bytes; bytes that are not UTF-8 are read as Latin-1.
fn utf8(p: PStr) -> Vec<u8> {
    if p.utf8 || jsonc::is_lax_utf8(&p.b) {
        p.b
    } else {
        p.upgraded().b
    }
}

/// watch::json::encode of a value in this module's form.
pub fn encode(v: &Val) -> Vec<u8> {
    let mut out = Vec::new();
    put(v, &mut out);
    out
}

fn put(v: &Val, out: &mut Vec<u8>) {
    match v {
        Val::Null => out.extend(b"null"),
        Val::Bool(b) => out.extend(if *b { &b"true"[..] } else { b"false" }),
        Val::Num(Num::Nv(f)) if !f.is_finite() => put_str(jsonc::fmt_nv(*f).as_bytes(), out),
        Val::Num(n) => out.extend(jsonc::fmt_num(*n).bytes()),
        Val::Str(p) | Val::NumStr(p) => put_str(&p.b, out),
        Val::Arr(a) => {
            out.push(b'[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                put(x, out);
            }
            out.push(b']');
        }
        Val::Obj(kv) | Val::Map(kv) => {
            let mut kv: Vec<_> = kv.iter().collect();
            kv.sort_by(|a, b| a.0.b.cmp(&b.0.b));
            out.push(b'{');
            for (i, (k, x)) in kv.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                put_str(&k.b, out);
                out.push(b':');
                put(x, out);
            }
            out.push(b'}');
        }
    }
}

fn put_str(s: &[u8], out: &mut Vec<u8>) {
    out.push(b'"');
    for &c in s {
        match c {
            b'"' | b'\\' => out.extend([b'\\', c]),
            b'\n' => out.extend(b"\\n"),
            b'\r' => out.extend(b"\\r"),
            b'\t' => out.extend(b"\\t"),
            0..=0x1f | 0x7f => out.extend(format!("\\u{c:04x}").bytes()),
            _ => out.push(c),
        }
    }
    out.push(b'"');
}

/// A byte string value.
pub fn bstr(b: &[u8]) -> Val {
    Val::Str(PStr::bytes(b))
}

/// `$v->{key}` as text when it is defined and no list or object.
pub fn text_at(v: &Val, key: &str) -> Option<Vec<u8>> {
    util::plain_at(v, key).map(|p| p.b)
}

/// `($v->{key} // '')` as text; a list or an object is a text that equals no word.
pub fn word_at(v: &Val, key: &str) -> Vec<u8> {
    match v.get(key) {
        Some(Val::Arr(_) | Val::Obj(_) | Val::Map(_)) => b"REF(0x0)".to_vec(),
        Some(x) => util::scalar(x).map_or_else(Vec::new, |p| p.b),
        None => Vec::new(),
    }
}

/// `"$v"` of a value, empty for null; a list or an object is a text that equals no word.
pub fn text_of(v: &Val) -> Vec<u8> {
    match v {
        Val::Arr(_) | Val::Obj(_) | Val::Map(_) => b"REF(0x0)".to_vec(),
        v => util::scalar(v).map_or_else(Vec::new, |p| p.b),
    }
}

/// A number as Perl reads it in numeric context.
pub fn number(v: &Val) -> f64 {
    match v {
        Val::Num(Num::Iv(i)) => *i as f64,
        Val::Num(Num::Uv(u)) => *u as f64,
        Val::Num(Num::Nv(f)) => *f,
        Val::Str(p) | Val::NumStr(p) => lock::perl_numify(&p.b),
        Val::Bool(b) => f64::from(u8::from(*b)),
        Val::Null | Val::Arr(_) | Val::Obj(_) | Val::Map(_) => 0.0,
    }
}

/// `$v->{key} = x` in a hash.
pub fn set(v: &mut Val, key: &str, x: Val) {
    if let Val::Map(kv) | Val::Obj(kv) = v {
        match kv.iter_mut().find(|(k, _)| util::is(k, key)) {
            Some(slot) => slot.1 = x,
            None => kv.push((PStr::ascii(key), x)),
        }
    }
}

/// `delete $v->{key}`.
pub fn delete(v: &mut Val, key: &str) {
    if let Val::Map(kv) | Val::Obj(kv) = v {
        kv.retain(|(k, _)| !util::is(k, key));
    }
}

/// `$v->{key}` to change, when it is there.
pub fn get_mut<'a>(v: &'a mut Val, key: &str) -> Option<&'a mut Val> {
    match v {
        Val::Map(kv) | Val::Obj(kv) => kv
            .iter_mut()
            .find(|(k, _)| util::is(k, key))
            .map(|(_, v)| v),
        _ => None,
    }
}

/// Perl's `\s` for one byte.
pub fn space(c: u8) -> bool {
    matches!(c, 0x09..=0x0d | b' ')
}

/// `/"ev"\s*:\s*"(?:<names>)"/` on a line's bytes: `is` answers for the value of any `"ev"` there.
pub fn has_ev(line: &[u8], is: impl Fn(&[u8]) -> bool) -> bool {
    const KEY: &[u8] = b"\"ev\"";
    let blanks = |s: &[u8]| s.iter().take_while(|c| space(**c)).count();
    let mut at = 0;
    while let Some(i) = find(&line[at..], KEY) {
        at += i + KEY.len();
        let r = &line[at..];
        let r = &r[blanks(r)..];
        let Some(r) = r.strip_prefix(b":") else {
            continue;
        };
        let Some(r) = r[blanks(r)..].strip_prefix(b"\"") else {
            continue;
        };
        if let Some(end) = r.iter().position(|c| *c == b'"')
            && is(&r[..end])
        {
            return true;
        }
    }
    false
}

/// Perl's `index`: where `needle` first is.
pub fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    let (first, n) = (needle[0], needle.len());
    let mut at = 0;
    while at + n <= hay.len() {
        let i = hay[at..=hay.len() - n].iter().position(|c| *c == first)?;
        at += i;
        if &hay[at..at + n] == needle {
            return Some(at);
        }
        at += 1;
    }
    None
}

// ------------------------------------------------------------------ time

/// watch::io::now: the wall clock, or STORE_TEST_NOW in test mode.
pub fn now() -> f64 {
    timefmt::now()
}

/// watch::io::parse_iso: ISO 8601 with `Z`, an offset or none (local time); a final newline is no
/// match, as in util::parse_iso it is one, and a local time is read by the offset of its own number.
pub fn parse_iso(s: &[u8]) -> Option<f64> {
    let n = |from: usize, len: usize| -> Option<i64> {
        let d = s.get(from..from + len)?;
        d.iter()
            .all(u8::is_ascii_digit)
            .then(|| d.iter().fold(0, |n, c| n * 10 + i64::from(c - b'0')))
    };
    let at = |i: usize, c: &[u8]| s.get(i).is_some_and(|x| c.contains(x));
    let date = (n(0, 4)?, n(5, 2)?, n(8, 2)?);
    let time = (n(11, 2)?, n(14, 2)?, n(17, 2)?);
    if !(at(4, b"-") && at(7, b"-") && at(10, b"T ") && at(13, b":") && at(16, b":")) {
        return None;
    }
    let t = timefmt::timegm(time.2, time.1, time.0, date.2, date.1, date.0);
    let mut i = 19;
    let mut secs = t as f64;
    if at(i, b".") {
        let d = s[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if d == 0 {
            return None;
        }
        let frac = std::str::from_utf8(&s[i..=i + d]).ok()?;
        secs += format!("0{frac}").parse::<f64>().ok()?;
        i += 1 + d;
    }
    match s.get(i) {
        None => Some(secs - local_offset(secs.trunc() as i64) as f64),
        Some(b'Z') if s.len() == i + 1 => Some(secs),
        Some(sign @ (b'+' | b'-')) => {
            let colon = usize::from(at(i + 3, b":"));
            let off = n(i + 1, 2)? * 3600 + n(i + 3 + colon, 2)? * 60;
            let off = if *sign == b'+' { off } else { -off };
            (s.len() == i + 5 + colon).then_some(secs - off as f64)
        }
        _ => None,
    }
}

fn local_offset(t: i64) -> i64 {
    timefmt::localtime(t).map_or(0, |l| {
        let n = i64::from;
        timefmt::timegm(n(l.sec), n(l.min), n(l.hour), n(l.mday), n(l.mon), l.year) - t
    })
}

/// watch::io::iso: local time with its offset and milliseconds, rounded (a row's `ts`).
pub fn iso(t: f64) -> String {
    let mut sec = t.trunc() as i64;
    let mut ms = ((t - sec as f64) * 1000.0 + 0.5).trunc() as i64;
    if ms >= 1000 {
        sec += 1;
        ms -= 1000;
    }
    let off = local_offset(sec);
    let sign = if off < 0 { '-' } else { '+' };
    let whole = timefmt::iso(sec as f64, false);
    let end = whole.find('T').map_or(whole.len(), |i| i + 9);
    let a = off.abs();
    format!(
        "{}.{ms:03}{sign}{:02}:{:02}",
        &whole[..end],
        a / 3600,
        a % 3600 / 60
    )
}

// ------------------------------------------------------------------ hashes

/// watch::io::fnv8: FNV-1a, 32 bits, as 8 hex digits.
pub fn fnv8(s: &[u8]) -> String {
    let h = s.iter().fold(0x811c_9dc5_u32, |h, c| {
        (h ^ u32::from(*c)).wrapping_mul(0x0100_0193)
    });
    format!("{h:08x}")
}

// ------------------------------------------------------------------ files

/// watch::io::append_row: one row as one line under the file's lock.
pub fn append_row(path: &[u8], row: &Val) -> Result<(), Die> {
    let mut line = encode(row);
    line.push(b'\n');
    if line.len() > MAX_ROW {
        return Err(Die("row-too-large"));
    }
    lock::append(path, &line).map_err(|e| {
        Die(if e.starts_with("mkdir") {
            "mkdir"
        } else if e.starts_with("open") {
            "open"
        } else {
            "write"
        })
    })
}

/// watch::io::excl_create: Ok(false) when the file was there or could not be made. It is made at its own
/// name and stays when its text cannot be written (a full disk): the mark is the file, and a caller that
/// was told false would say nothing.
pub fn excl_create(path: &[u8], content: &[u8]) -> Result<bool, Die> {
    fs::mkdir_p(&fs::dirname(path)).map_err(|_| Die("mkdir"))?;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let Ok(mut f) = o.open(fs::path(path)) else {
        return Ok(false);
    };
    let _ = f.write(content);
    Ok(true)
}

/// watch::io::read_json_file: at most 1 MB; None for anything that does not decode.
pub fn read_json_file(path: &[u8]) -> Option<Val> {
    let raw = fs::read_file(path, Some(MAX_JSON)).filter(|r| !r.is_empty())?;
    decode(&raw)
}

/// Whether a line is worth decoding.
pub type Wanted = dyn Fn(&[u8]) -> bool;

/// watch::io::read_jsonl: the objects of a JSONL file, a line decoded only when `want` takes it, and
/// the number of lines that are none.
pub fn read_jsonl(path: &[u8], want: Option<&Wanted>) -> (Vec<Val>, usize) {
    let (mut rows, mut bad) = (Vec::new(), 0);
    let raw = fs::read_file(path, None).unwrap_or_default();
    for line in raw.split_inclusive(|c| *c == b'\n') {
        if line.iter().all(|c| space(*c)) || want.is_some_and(|w| !w(line)) {
            continue;
        }
        match decode(line) {
            Some(v @ Val::Map(_)) => rows.push(v),
            _ => bad += 1,
        }
    }
    (rows, bad)
}

/// watch::io::open_locked: the file under a lock that is not waited for. None when it cannot be
/// opened, and when the lock is not got: another holder's, or no lock on this file system (Perl
/// counts any failed flock as busy).
pub fn open_locked(path: &[u8]) -> Option<File> {
    fs::mkdir_p(&fs::dirname(path)).ok()?;
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let f = o.open(fs::path(path)).ok()?;
    (lock::os_lock(&f, false) == Os::Locked).then_some(f)
}

/// watch::io::read_handle.
pub fn read_handle(f: &mut File) -> Vec<u8> {
    let mut data = Vec::new();
    if f.seek(SeekFrom::Start(0)).is_ok() {
        // what came before an error counts
        let _ = f.read_to_end(&mut data);
    }
    data
}

/// watch::io::rewrite_handle.
pub fn rewrite_handle(f: &mut File, content: &[u8]) -> bool {
    f.seek(SeekFrom::Start(0)).is_ok() && f.set_len(0).is_ok() && f.write_all(content).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_written_as_the_watcher_writes_it() {
        let v = decode(b"{\"b\":true,\"a\":[1.50,\"\\u00e9\\u007f\\b\\u2028\",1e400,1e16,null]}");
        let want =
            "{\"a\":[1.5,\"\u{e9}\\u007f\\u0008\u{2028}\",\"Inf\",10000000000000000,null],\"b\":1}";
        assert_eq!(encode(&v.unwrap()), want.as_bytes());
    }

    #[test]
    fn an_ev_is_found_past_others() {
        let copy = |e: &[u8]| e == b"copy";
        assert!(has_ev(b"{\"ev\" :\t\"copy\"}", copy));
        assert!(has_ev(b"{\"x\":\"ev\",\"ev\":\"a\",\"ev\":\"copy\"}", copy));
        assert!(!has_ev(b"{\"ev\":\"copy_late\"}", copy));
        assert!(!has_ev(b"{\"ev\":\"copy", copy));
    }

    #[test]
    fn times() {
        assert_eq!(parse_iso(b"1970-01-01T00:00:01.5Z"), Some(1.5));
        assert_eq!(parse_iso(b"1970-01-01 01:00:00+01:00"), Some(0.0));
        assert_eq!(parse_iso(b"1970-01-01 01:00:00+0100"), Some(0.0));
        for bad in [
            &b"1970-01-01T00:00:01Z\n"[..],
            b"1970-01-01T00:00:01.Z",
            b"1970-01-01T00:00:01+01",
            b"1970-01-01",
        ] {
            assert_eq!(parse_iso(bad), None, "{bad:?}");
        }
        assert_eq!(parse_iso(iso(1.9996).as_bytes()), Some(2.0));
    }

    #[test]
    fn a_hash() {
        assert_eq!(fnv8(b""), "811c9dc5");
        assert_eq!(fnv8(b"a"), "e40c292c");
    }
}
