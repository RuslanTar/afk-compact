//! `status`'s lines (plugin/helper/cmd/status.pl, whose header has the rules): one file per group of
//! lines, the order of them in cmd/status.rs. A line is text as Perl holds it (`PStr`), so a path that is
//! no UTF-8 prints as it does there. Fixed texts, ids, counts and paths only; never content.
//!
//! Accepted: where a damaged row holds a list or an object in place of a text, Perl prints its address
//! (`HASH(0x55..)`), this helper `REF(0x0)`.

pub mod health;
pub mod idle;
pub mod plugin;
pub mod restart;
pub mod rights;
pub mod roots;
pub mod session;
pub mod usage;
pub mod values;
pub mod window;

use super::util;
use crate::jsonc::{self, Num, PStr, Val};

/// One part of a line: a text of our own (characters when it is not ASCII, as under `use utf8`), a Perl
/// string or a number.
pub trait Piece {
    fn piece(&self) -> PStr;
}

impl Piece for &str {
    fn piece(&self) -> PStr {
        if self.is_ascii() {
            PStr::ascii(self)
        } else {
            PStr::chars(self)
        }
    }
}

impl Piece for String {
    fn piece(&self) -> PStr {
        self.as_str().piece()
    }
}

impl Piece for PStr {
    fn piece(&self) -> PStr {
        self.clone()
    }
}

impl Piece for &PStr {
    fn piece(&self) -> PStr {
        (*self).clone()
    }
}

impl Piece for usize {
    fn piece(&self) -> PStr {
        PStr::ascii(&self.to_string())
    }
}

impl Piece for Num {
    fn piece(&self) -> PStr {
        PStr::ascii(&jsonc::fmt_num(*self))
    }
}

/// The parts joined as Perl's `.` joins them.
pub fn glue(parts: &[&dyn Piece]) -> PStr {
    let parts: Vec<PStr> = parts.iter().map(|p| p.piece()).collect();
    util::cat(&parts.iter().collect::<Vec<_>>())
}

/// `join(sep, parts)`, the separator perhaps not ASCII.
pub fn joined(sep: &str, parts: &[PStr]) -> PStr {
    let sep = sep.piece();
    let mut all: Vec<&PStr> = Vec::with_capacity(parts.len() * 2);
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            all.push(&sep);
        }
        all.push(p);
    }
    util::cat(&all)
}

/// A defined value of a row.
pub fn at<'a>(row: &'a Val, key: &str) -> Option<&'a Val> {
    row.get(key).filter(|v| **v != Val::Null)
}

/// `"$v"` (module text for a list or an object).
pub fn text_of(v: &Val) -> PStr {
    util::scalar(v).unwrap_or_else(|| PStr::ascii("REF(0x0)"))
}

/// `$row->{key} // $default`.
pub fn text_or(row: &Val, key: &str, default: &str) -> PStr {
    at(row, key).map_or_else(|| default.piece(), text_of)
}

/// `($row->{key} // '') eq $word`.
pub fn is_at(row: &Val, key: &str, word: &str) -> bool {
    at(row, key).is_some_and(|v| util::is(&text_of(v), word))
        || word.is_empty() && at(row, key).is_none()
}

/// `$row->{ev} // ''`.
pub fn ev(row: &Val) -> Vec<u8> {
    text_or(row, "ev", "").b
}

/// cmd/status.pl `_last`.
pub fn last<'a>(rows: &'a [Val], name: &str) -> Option<&'a Val> {
    rows.iter().rev().find(|r| ev(r) == name.as_bytes())
}

/// `!ref $v && $v =~ /\A[0-9]+\z/`: the text of a whole number.
pub fn digits(v: Option<&Val>) -> Option<PStr> {
    let p = util::plain(v?)?;
    (!p.b.is_empty() && p.b.iter().all(u8::is_ascii_digit)).then_some(p)
}

/// A number Perl worked out, as it prints it: a whole one has every digit.
pub fn number(f: f64) -> PStr {
    jsonc::nv_add_zero(f).piece()
}

/// The Perl number of a text.
pub fn num(p: &PStr) -> f64 {
    crate::lock::perl_numify(&p.b)
}

/// What the plural takes.
pub fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// rollup::join_copies: each rollup row's `copy` and `copy_path` filled from the newest `copy` row of its
/// nonce, else of its id6, when it was written before its file was saved; `pointer` 1 when that file holds
/// no summary text.
pub fn join_copies(rolls: &mut [Val], copies: &[Val]) {
    let id = |r: &Val, k: &str| util::plain_at(r, k).map(|v| v.key_form().into_owned());
    let mut by = std::collections::HashMap::new();
    for r in copies.iter().filter(|r| ev(r) == b"copy") {
        if util::plain_at(r, "result").is_some_and(|v| is_saved(&v.b)) {
            for k in ["nonce", "id6"] {
                if let Some(v) = id(r, k).filter(|v| !v.is_empty()) {
                    by.insert((k, v), r);
                }
            }
        }
    }
    for r in rolls {
        let found = ["nonce", "id6"]
            .iter()
            .find_map(|k| by.get(&(*k, id(r, k)?)).copied());
        let Some(c) = found else { continue };
        let of = |k: &str| c.get(k).cloned().unwrap_or(Val::Null);
        if at(r, "copy").is_none() {
            put(r, "copy", of("result"));
            if at(r, "copy_path").is_none() {
                put(r, "copy_path", of("rel_path"));
            }
        }
        let same =
            at(r, "copy_path").is_none_or(|p| util::eq(&text_of(p), &text_or(c, "rel_path", "")));
        if util::truthy(c.get("pointer")) && same {
            put(r, "pointer", Val::Num(Num::Iv(1)));
        }
    }
}

/// `/\A(?:saved|unattributed|late|exists)\z/`: the results of a copy that is there.
pub fn is_saved(b: &[u8]) -> bool {
    matches!(b, b"saved" | b"unattributed" | b"late" | b"exists")
}

fn put(row: &mut Val, key: &str, v: Val) {
    if let Val::Map(kv) | Val::Obj(kv) = row {
        kv.retain(|(k, _)| !util::is(k, key));
        kv.push((PStr::ascii(key), v));
    }
}
