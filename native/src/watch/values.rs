//! watch/values: small readers and writers of the watcher's JSON values, for the rules of a Stop: Perl's
//! `defined`, truth and numbers of a hash's key.

use super::io;
use crate::corelib::cachestate::{decimal, float};
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};

/// `$v->{key}` when it is defined.
pub fn at<'a>(v: &'a Val, key: &str) -> Option<&'a Val> {
    v.get(key).filter(|v| **v != Val::Null)
}

/// `$v->{key}`, null when it is not there.
pub fn get(v: &Val, key: &str) -> Val {
    v.get(key).cloned().unwrap_or(Val::Null)
}

/// The first of the keys that is defined (`$v->{a} // $v->{b}`), as an alert's id part.
pub fn part(v: &Val, keys: &[&str]) -> Option<Vec<u8>> {
    keys.iter().find_map(|k| at(v, k)).map(io::text_of)
}

/// The key's value when it is a plain one, as text.
pub fn text(v: &Val, key: &str) -> Option<Vec<u8>> {
    io::text_at(v, key)
}

/// `$v->{key}` in a condition.
pub fn has(v: &Val, key: &str) -> bool {
    util::truthy(v.get(key))
}

/// `($v->{key} // '') eq word`.
pub fn is(v: &Val, key: &str, word: &str) -> bool {
    at(v, key).is_some_and(|v| io::text_of(v) == word.as_bytes())
}

/// `($v->{key} // 0)` as a number.
pub fn number(v: &Val, key: &str) -> f64 {
    v.get(key).map_or(0.0, io::number)
}

/// rules.pm `_num`: the value of a number, or of a text that is one.
pub fn exact(v: Option<&Val>) -> Option<f64> {
    decimal(v?, true).map(float)
}

/// `/\A[0-9]+\z/` of a plain value, as a number.
pub fn digits(v: Option<&Val>) -> Option<f64> {
    let t = v.and_then(util::plain)?.b;
    let ok = !t.is_empty() && t.iter().all(u8::is_ascii_digit);
    ok.then(|| crate::lock::perl_numify(&t))
}

pub fn int(n: i64) -> Val {
    Val::Num(Num::Iv(n))
}

pub fn num(x: f64) -> Val {
    Val::Num(jsonc::nv_add_zero(x))
}

/// `int $x`.
pub fn int_of(x: f64) -> Val {
    num(x.trunc())
}

/// A text, or null.
pub fn opt(b: Option<&[u8]>) -> Val {
    b.map_or(Val::Null, io::bstr)
}

/// `$v->{<bytes>}`.
pub fn key<'a>(v: &'a Val, k: &[u8]) -> Option<&'a Val> {
    match v {
        Val::Map(kv) => kv.iter().find(|(own, _)| own.b == k).map(|(_, v)| v),
        _ => None,
    }
}

/// `$v->{<bytes>} = x`.
pub fn put(v: &mut Val, k: &[u8], x: Val) {
    if let Val::Map(kv) = v {
        match kv.iter_mut().find(|(own, _)| own.b == k) {
            Some(slot) => slot.1 = x,
            None => kv.push((PStr::bytes(k), x)),
        }
    }
}

/// `$v->{key} ||= {}` (or `[]`): the value there when it is of that kind, else the empty one.
pub fn own<'a>(v: &'a mut Val, key: &str, empty: Val) -> &'a mut Val {
    let same = |x: &Val| std::mem::discriminant(x) == std::mem::discriminant(&empty);
    if !v.get(key).is_some_and(same) {
        io::set(v, key, empty);
    }
    io::get_mut(v, key).expect("set above")
}

/// The items of a list; none for another value.
pub fn items(v: Option<&Val>) -> &[Val] {
    match v {
        Some(Val::Arr(l)) => l,
        _ => &[],
    }
}

/// `$v->{key} = $l` when it has entries, else `delete $v->{key}`.
pub fn keep_list(v: &mut Val, key: &str, l: Vec<Val>) {
    if l.is_empty() {
        io::delete(v, key);
    } else {
        io::set(v, key, Val::Arr(l));
    }
}

/// `@l = @l[-$n .. -1] if @l > $n`.
pub fn last<T>(l: &mut Vec<T>, n: usize) {
    l.drain(..l.len().saturating_sub(n));
}
