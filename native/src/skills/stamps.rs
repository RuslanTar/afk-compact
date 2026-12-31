//! stamps: the rest of the skills' small tools (plugin/helper/lib/skills/util.pm) beside sutil.rs: the
//! time stamps, the JSON writer, a file's hash, a plain copy and a free name.

use super::sutil::{self, glue, list_dir};
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;
use std::io::{ErrorKind, Read};

fn at(e: Option<i64>) -> f64 {
    e.unwrap_or_else(sutil::now) as f64
}

/// skills::util::iso_local: `2026-10-21T14:05:12+02:00`, of now without a time.
pub fn iso_local(e: Option<i64>) -> String {
    timefmt::iso(at(e), false)
}

/// skills::util::stamp: `2026-10-21 14:05 +0200`.
pub fn stamp(e: Option<i64>) -> String {
    timefmt::stamp(at(e))
}

/// skills::util::ymd: `2026-10-21`.
pub fn ymd(e: Option<i64>) -> String {
    timefmt::day(at(e))
}

/// skills::util::stem_time: `2026-10-21_14-05-12`.
pub fn stem_time(e: Option<i64>) -> String {
    timefmt::file_stamp(at(e))
}

/// skills::util::blen: the length in bytes of what is written.
pub fn blen(s: &PStr) -> usize {
    s.b.len()
}

/// skills::util::json_encode: an object's keys sorted; every control character but the newline, the
/// return and the tab as `\u00xx`; a number that is no plain decimal in quotes.
pub fn json_encode(v: &Val) -> PStr {
    let mut out = Vec::new();
    write(v, &mut out);
    util::cat(&out.iter().collect::<Vec<_>>())
}

fn write(v: &Val, out: &mut Vec<PStr>) {
    let mut lit = |s: &str| out.push(PStr::ascii(s));
    match v {
        Val::Null => lit("null"),
        Val::Bool(b) => lit(if *b { "true" } else { "false" }),
        Val::Num(n) => {
            let t = jsonc::fmt_num(*n);
            lit(&if plain_number(&t) {
                t
            } else {
                format!("\"{t}\"")
            });
        }
        Val::Str(p) | Val::NumStr(p) => quoted(p, out),
        Val::Arr(l) => {
            lit("[");
            for (i, v) in l.iter().enumerate() {
                if i > 0 {
                    out.push(PStr::ascii(","));
                }
                write(v, out);
            }
            out.push(PStr::ascii("]"));
        }
        Val::Obj(kv) | Val::Map(kv) => {
            lit("{");
            let mut kv: Vec<&(PStr, Val)> = kv.iter().collect();
            kv.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
            for (i, (k, v)) in kv.into_iter().enumerate() {
                if i > 0 {
                    out.push(PStr::ascii(","));
                }
                quoted(k, out);
                out.push(PStr::ascii(":"));
                write(v, out);
            }
            out.push(PStr::ascii("}"));
        }
    }
}

/// `\A-?(?:0|[1-9][0-9]{0,15})(?:\.[0-9]+)?\z`
fn plain_number(t: &str) -> bool {
    let t = t.strip_prefix('-').unwrap_or(t);
    let (whole, part) = t.split_once('.').map_or((t, None), |(w, p)| (w, Some(p)));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    digits(whole)
        && whole.len() <= 16
        && (whole == "0" || !whole.starts_with('0'))
        && part.is_none_or(digits)
}

/// skills::util::_jstr.
fn quoted(s: &PStr, out: &mut Vec<PStr>) {
    let mut b = Vec::with_capacity(s.b.len() + 2);
    b.push(b'"');
    for &c in &s.b {
        match c {
            b'"' | b'\\' => b.extend([b'\\', c]),
            b'\n' => b.extend(b"\\n"),
            b'\r' => b.extend(b"\\r"),
            b'\t' => b.extend(b"\\t"),
            0..=0x1f | 0x7f => b.extend(format!("\\u{c:04x}").as_bytes()),
            c => b.push(c),
        }
    }
    b.push(b'"');
    out.push(PStr { b, utf8: s.utf8 });
}

/// skills::util::sha256_file; None when the file cannot be opened.
pub fn sha256_file(path: &PStr) -> Option<String> {
    sutil::read_file(path, None).map(|d| crate::sha::hex256(&d))
}

/// skills::util::copy_file's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copied {
    Done,
    /// The source cannot be opened.
    Missing,
    /// The target is there already.
    Exists,
}

/// skills::util::copy_file: the bytes to a new file whose mode is `mode`.
pub fn copy_file(src: &PStr, dst: &PStr, mode: u32) -> Result<Copied, Died> {
    let Ok(mut from) = std::fs::File::open(fs::path(&src.b)) else {
        return Ok(Copied::Missing);
    };
    let to = fs::path(&dst.b);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode);
    }
    let mut out = match o.open(&to) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(Copied::Exists),
        Err(e) => return Err(Died::at("create", &dst.b, &e)),
    };
    let mut buf = vec![0; 65536];
    loop {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => std::io::Write::write_all(&mut out, &buf[..n])
                .map_err(|e| Died::at("write", &dst.b, &e))?,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(Died::at("read", &src.b, &e)),
        }
    }
    crate::lock::close(out).map_err(|e| Died::at("close", &dst.b, &e))?;
    util::set_mode(&to, mode);
    Ok(Copied::Done)
}

/// skills::util::unique_path: `<dir>/<base><ext>`, with -2 to -99 while the name is taken.
pub fn unique_path(dir: &PStr, base: &PStr, ext: impl sutil::Part) -> Result<PStr, Died> {
    for n in 1..=99 {
        let more = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let p = glue(&[dir, &"/", base, &more, &ext]);
        if !sutil::exists(&p) {
            return Ok(p);
        }
    }
    Err(Died(glue(&[&"no free name for ", base]).b))
}

/// The files of a folder whose name ends so, as `<dir>/<name>`: `/\.md\z/ && -f`.
pub fn files_ending(dir: &PStr, end: &str) -> Vec<PStr> {
    let names = list_dir(dir).into_iter();
    names
        .filter(|n| n.b.ends_with(end.as_bytes()))
        .map(|n| glue(&[dir, &"/", &n]))
        .filter(sutil::is_file)
        .collect()
}
