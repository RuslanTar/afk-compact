//! watchexport/transform: one logged row as the export writes it (plugin/helper/lib/watch/export.pm
//! `transform_row` and what it calls): every field through its class (schema.rs), and what no class
//! takes dropped and counted. No value passes as free text.
//!
//! Values are in the watcher's form (watch/io.rs `decode`); a bool the export makes is `Val::Bool`.

use super::schema::{self, Class};
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::sha;
use crate::watch::{heading, io, spec_lists};
use std::collections::{BTreeMap, BTreeSet};

/// How a value leaves: kept (null too), or dropped.
type Kept = Option<Val>;

/// `$X`: the salt's hasher, the section ids of the spec's headings, and what was dropped.
pub struct Transform {
    salt: Vec<u8>,
    headings: BTreeMap<Vec<u8>, Vec<u8>>,
    /// `ev`, or `ev.field`, and how often.
    pub dropped: BTreeMap<Vec<u8>, i64>,
}

fn text(v: &Val) -> Option<Vec<u8>> {
    util::plain(v).map(|p| p.b)
}

fn one_of(words: &[&str], b: &[u8]) -> bool {
    words.iter().any(|w| w.as_bytes() == b)
}

fn digits(b: &[u8]) -> usize {
    b.iter().take_while(|c| c.is_ascii_digit()).count()
}

/// _is_num's pattern: `\A-?(?:0|[1-9][0-9]{0,17})(?:\.[0-9]{1,12})?(?:[eE][-+]?[0-9]{1,3})?\z`.
fn number_text(b: &[u8]) -> bool {
    let b = b.strip_prefix(b"-").unwrap_or(b);
    let n = digits(b);
    if n == 0 || n > 18 || (b[0] == b'0' && n > 1) {
        return false;
    }
    let mut rest = &b[n..];
    if let Some(r) = rest.strip_prefix(b".") {
        let n = digits(r);
        if !(1..=12).contains(&n) {
            return false;
        }
        rest = &r[n..];
    }
    if let [b'e' | b'E', r @ ..] = rest {
        let r = match r {
            [b'-' | b'+', r @ ..] => r,
            r => r,
        };
        let n = digits(r);
        if !(1..=3).contains(&n) {
            return false;
        }
        rest = &r[n..];
    }
    rest.is_empty()
}

/// `0 + $v` of a number or of a text that is one.
fn plus_zero(v: &Val, text: &[u8]) -> Num {
    match v {
        Val::Num(Num::Nv(f)) if *f == 0.0 => Num::Iv(0),
        Val::Num(n) => *n,
        _ => match jsonc::perl_num_from_literal(&String::from_utf8_lossy(text)) {
            Num::Nv(0.0) => Num::Iv(0),
            n => n,
        },
    }
}

/// The number `_is_num` takes.
pub fn num(v: &Val) -> Option<Num> {
    let t = text(v).filter(|t| number_text(t))?;
    Some(plus_zero(v, &t))
}

/// The class `int`: `\A-?[0-9]{1,15}\z`.
fn int(v: &Val) -> Option<Num> {
    let t = text(v)?;
    let d = t.strip_prefix(b"-").unwrap_or(&t);
    if !(1..=15).contains(&d.len()) || digits(d) != d.len() {
        return None;
    }
    let n = d.iter().fold(0, |n, c| n * 10 + i64::from(c - b'0'));
    Some(Num::Iv(if t.len() > d.len() { -n } else { n }))
}

/// _bool: true and false, 1 and 0, as the numbers or the words.
pub fn boolean(v: &Val) -> Option<bool> {
    if let Val::Bool(b) = v {
        return Some(*b);
    }
    match text(v)?.as_slice() {
        b"1" | b"true" => Some(true),
        b"0" | b"false" => Some(false),
        _ => None,
    }
}

/// _slot: a path as the kind of folder it is in.
fn slot(p: &[u8]) -> &'static str {
    let parts: Vec<&[u8]> = p.split(|c| *c == b'/').collect();
    let has = |w: &[u8], parts: &[&[u8]]| parts.contains(&w);
    if has(b"subagents", &parts) {
        "subagents"
    } else if has(b"unattributed", &parts) {
        "unattributed"
    } else if has(b"compact", &parts[..parts.len().saturating_sub(1)]) {
        "main"
    } else {
        "other"
    }
}

/// `\A[a-z][<more>]{0,max}\z`.
fn word_of(b: &[u8], max: usize, more: impl Fn(u8) -> bool) -> bool {
    let ok = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit() || more(*c);
    (1..=max + 1).contains(&b.len()) && b[0].is_ascii_lowercase() && b.iter().all(ok)
}

/// `$RX{word}`.
pub fn word(b: &[u8]) -> bool {
    word_of(b, 31, |c| matches!(c, b'_' | b'-'))
}

/// Whether a text has a form: `0` is a digit, `h` a hex digit, any other character itself.
fn form(b: &[u8], form: &[u8]) -> bool {
    b.len() == form.len()
        && b.iter().zip(form).all(|(c, f)| match f {
            b'0' => c.is_ascii_digit(),
            b'h' => matches!(c, b'0'..=b'9' | b'a'..=b'f'),
            f => c == f,
        })
}

/// `$RX{version}`: three numbers, and a short mark after a `-` at most.
fn version(b: &[u8]) -> bool {
    let (head, tail) = match b.iter().position(|c| *c == b'-') {
        Some(i) => (&b[..i], Some(&b[i + 1..])),
        None => (b, None),
    };
    let parts: Vec<&[u8]> = head.split(|c| *c == b'.').collect();
    let n = |p: &[u8], max| (1..=max).contains(&p.len()) && digits(p) == p.len();
    let tail = tail.is_none_or(|t| {
        let ok = |c: &u8| c.is_ascii_alphanumeric() || *c == b'.';
        (1..=20).contains(&t.len()) && t.iter().all(ok)
    });
    tail && matches!(parts[..], [a, b, c] if n(a, 4) && n(b, 4) && n(c, 6))
}

/// `$RX{ts}`: a row's time.
fn ts(b: &[u8]) -> bool {
    const HEAD: &[u8] = b"0000-00-00T00:00:00";
    if b.len() <= HEAD.len() || !form(&b[..HEAD.len()], HEAD) {
        return false;
    }
    let mut rest = &b[HEAD.len()..];
    if let Some(r) = rest.strip_prefix(b".") {
        let n = digits(r);
        if !(1..=6).contains(&n) {
            return false;
        }
        rest = &r[n..];
    }
    match rest {
        b"Z" => true,
        [b'+' | b'-', r @ ..] => form(r, b"00:00") || form(r, b"0000"),
        _ => false,
    }
}

/// `$RX{model}`: a plain model id, with a short mark in brackets at most.
fn model(b: &[u8]) -> bool {
    let (id, mark) = match b.iter().position(|c| *c == b'[') {
        Some(i) => (&b[..i], Some(&b[i + 1..])),
        None => (b, None),
    };
    let mark = mark.is_none_or(|m| {
        let ok = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
        let own = m.strip_suffix(b"]");
        own.is_some_and(|m| (1..=8).contains(&m.len()) && m.iter().all(ok))
    });
    mark && word_of(id, 63, |c| matches!(c, b'.' | b'_' | b'-'))
}

fn id6(b: &[u8]) -> bool {
    let (id, n) = b.split_at(b.len().min(6));
    let n = n.is_empty()
        || n.strip_prefix(b"-")
            .is_some_and(|d| (1..=3).contains(&d.len()) && digits(d) == d.len());
    n && (form(id, b"hhhhhh") || id.len() == 6 && id[0] == b'h' && form(&id[1..], b"hhhhh"))
}

fn split_colon(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let i = b.iter().position(|c| *c == b':')?;
    Some((&b[..i], &b[i + 1..]))
}

/// `$RX{class}` for the classes that are a pattern (`word` apart).
fn pattern(c: &Class, b: &[u8]) -> bool {
    let kind = |b: &[u8]| word_of(b, 31, |c| c == b'_');
    match c {
        Class::Nonce | Class::Hex8 => form(b, b"hhhhhhhh"),
        Class::Hex12 => schema::is_hash12(b),
        Class::Id6 => id6(b),
        Class::Stamp => form(b, b"0000-00-00 00:00 +0000") || form(b, b"0000-00-00 00:00 -0000"),
        Class::Ts => ts(b),
        Class::Version => version(b),
        Class::Model => model(b),
        Class::Rule => b.len() == 4 && b[0].is_ascii_uppercase() && form(&b[1..], b"-00"),
        Class::Window => split_colon(b).is_some_and(|(k, n)| {
            kind(k) && (n == b"unknown" || (1..=4).contains(&n.len()) && digits(n) == n.len())
        }),
        Class::Wsrc => split_colon(b)
            .is_some_and(|(k, s)| kind(k) && one_of(&["plugin", "statusline", "peer"], s)),
        _ => false,
    }
}

impl Transform {
    pub fn new(salt: &[u8], spec: Option<&Val>) -> Transform {
        Transform {
            salt: salt.to_vec(),
            headings: heading_ids(spec),
            dropped: BTreeMap::new(),
        }
    }

    /// hasher: the first 12 hex digits of HMAC-SHA256(salt, value); None for an empty value.
    pub fn hash(&self, v: &[u8]) -> Option<String> {
        if v.is_empty() {
            return None;
        }
        let mut h = sha::hmac_sha256_hex(&self.salt, v);
        h.truncate(12);
        Some(h)
    }

    fn hashed(&self, v: &[u8]) -> Val {
        self.hash(v).map_or(Val::Null, |h| jsonc::s(&h))
    }

    fn drop(&mut self, path: Vec<u8>) {
        *self.dropped.entry(path).or_default() += 1;
    }

    /// xvalue: one value through one class. `path`: `ev.field`, for what an object in it drops.
    fn value(&mut self, class: &Class, v: &Val, path: &[u8]) -> Kept {
        if *v == Val::Null {
            return Some(Val::Null);
        }
        let other = || Some(jsonc::s("other"));
        match class {
            Class::List(item) => {
                let Val::Arr(l) = v else { return None };
                let keep = l.iter().filter_map(|i| self.value(item, i, path));
                return Some(Val::Arr(keep.filter(|x| *x != Val::Null).collect()));
            }
            Class::Counts(keys) => {
                let (Val::Map(kv) | Val::Obj(kv)) = v else {
                    return None;
                };
                let mut out: BTreeMap<Vec<u8>, Num> = BTreeMap::new();
                // by the keys' order: a sum of fractions depends on it
                let mut kv: Vec<&(PStr, Val)> = kv.iter().collect();
                kv.sort_by(|a, b| a.0.b.cmp(&b.0.b));
                for (k, n) in kv {
                    let own = self.value(keys, &Val::Str(k.clone()), path);
                    let key = own.as_ref().and_then(text);
                    let Some(n) = num(n) else { continue };
                    let key = key.unwrap_or_else(|| b"other".to_vec());
                    let at = out.entry(key).or_insert(Num::Iv(0));
                    *at = add(*at, n);
                }
                return Some(object(out.into_iter().map(|(k, n)| (k, Val::Num(n)))));
            }
            Class::Obj(fields) => {
                let (Val::Map(kv) | Val::Obj(kv)) = v else {
                    return None;
                };
                return Some(self.fields(&|f| schema::class_of(fields, f), kv, path));
            }
            Class::Num => return num(v).map(Val::Num),
            Class::Int => return int(v).map(Val::Num),
            Class::Bool => return boolean(v).map(Val::Bool),
            Class::Or(inner, words) => {
                return match text(v) {
                    Some(t) if one_of(words, &t) => Some(v.clone()),
                    _ => self.value(inner, v, path),
                };
            }
            Class::Drop => return None,
            _ => {}
        }
        // every other class is a text's
        let t = text(v)?;
        match class {
            Class::Enum(words) if one_of(words, &t) => Some(v.clone()),
            Class::Enum(_) => other(),
            Class::Pre(words, _) if one_of(words, &t) => Some(v.clone()),
            Class::Pre(_, prefixes) => match split_colon(&t) {
                Some((p, w)) if one_of(prefixes, p) => {
                    let w = if word(w) { w } else { b"other" };
                    Some(io::bstr(&util::join(&[p, b":", w])))
                }
                _ => other(),
            },
            Class::Hash => Some(self.hashed(&t)),
            Class::Actor => {
                let keep = ["main", "unknown", "sub", "sub-unknown", "unattributed"];
                Some(if one_of(&keep, &t) {
                    v.clone()
                } else {
                    self.hashed(&t)
                })
            }
            Class::Slot => Some(jsonc::s(slot(&t))),
            Class::Tool if t == b"mcp" || t.starts_with(b"mcp__") => Some(jsonc::s("mcp")),
            Class::Tool if schema::builtin_tool(&t) => Some(v.clone()),
            Class::Tool => other(),
            Class::Heading if schema::section_kept(&t) => Some(v.clone()),
            Class::Heading => match self.headings.get(&t) {
                Some(id) => Some(io::bstr(id)),
                None => other(),
            },
            Class::Word if word(&t) => Some(v.clone()),
            Class::Word => other(),
            c => pattern(c, &t).then(|| v.clone()),
        }
    }

    /// _fields: an object's fields by the classes given; what has none, or does not pass, is counted.
    fn fields(
        &mut self,
        class: &dyn Fn(&[u8]) -> Option<&'static Class>,
        kv: &[(PStr, Val)],
        path: &[u8],
    ) -> Val {
        let mut out = Vec::new();
        for (f, v) in kv {
            if f.b.starts_with(b"_") {
                continue;
            }
            let at = util::join(&[path, b".", &f.b]);
            let Some(c) = class(&f.b) else {
                self.drop(at);
                continue;
            };
            match self.value(c, v, &at) {
                Some(v) => out.push((f.b.clone(), v)),
                None if *c != Class::Drop => self.drop(at),
                None => {}
            }
        }
        object(out)
    }

    /// transform_row: the exported row; None when the whole row is dropped (and counted).
    pub fn row(&mut self, row: &Val) -> Option<Val> {
        let (Val::Map(kv) | Val::Obj(kv)) = row else {
            return None;
        };
        let ev = match row.get("ev") {
            None | Some(Val::Null) => b"compaction".to_vec(),
            Some(v) => text(v).filter(|e| word(e)).unwrap_or_default(),
        };
        let Some((name, own)) = schema::row(&ev) else {
            self.drop(if ev.is_empty() { b"other".to_vec() } else { ev });
            return None;
        };
        let class =
            |f: &[u8]| schema::class_of(own, f).or_else(|| schema::class_of(schema::envelope(), f));
        let mut out = self.fields(&class, kv, name.as_bytes());
        io::set(&mut out, "ev", jsonc::s(name));
        Some(out)
    }
}

fn add(a: Num, b: Num) -> Num {
    let float = |n: Num| match n {
        Num::Iv(i) => i as f64,
        Num::Uv(u) => u as f64,
        Num::Nv(f) => f,
    };
    if let (Num::Iv(x), Num::Iv(y)) = (a, b)
        && let Some(n) = x.checked_add(y)
    {
        return Num::Iv(n);
    }
    jsonc::nv_add_zero(float(a) + float(b))
}

/// A JSON object.
pub fn object(kv: impl IntoIterator<Item = (Vec<u8>, Val)>) -> Val {
    Val::Map(kv.into_iter().map(|(k, v)| (PStr::bytes(&k), v)).collect())
}

/// heading_ids: the fixed section ids of the spec's headings (`section_ids`, from spec_version 2 on), by
/// the heading itself, its slug (what a row's section_chars holds) and the id. An older spec has none; a
/// slug two ids share maps to nothing.
pub fn heading_ids(spec: Option<&Val>) -> BTreeMap<Vec<u8>, Vec<u8>> {
    let mut out = BTreeMap::new();
    let ids = spec
        .and_then(|s| s.get("section_ids"))
        .filter(|t| util::is_hash(t));
    let (Some(spec), Some(Val::Map(ids) | Val::Obj(ids))) = (spec, ids) else {
        return out;
    };
    if schema::spec_version(Some(spec)).is_none_or(|v| v < 2) {
        return out;
    }
    let mut slugs: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>> = BTreeMap::new();
    for (key, form) in [("sections_main", "main:"), ("sections_subagent", "sub:")] {
        for lit in spec_lists::list(spec, key).iter().filter_map(text) {
            let id = ids.iter().find(|(k, _)| k.b == lit);
            let Some(id) = id.and_then(|(_, v)| text(v)) else {
                continue;
            };
            if !schema::section_id(&id) || !id.starts_with(form.as_bytes()) {
                continue;
            }
            let slug = heading::slug(&PStr::bytes(&lit)).into_bytes();
            slugs.entry(slug).or_default().insert(id.clone());
            out.insert(lit, id.clone());
            out.insert(id.clone(), id);
        }
    }
    for (slug, ids) in slugs {
        if let (1, Some(id)) = (ids.len(), ids.first()) {
            out.entry(slug).or_insert_with(|| id.clone());
        }
    }
    out
}
