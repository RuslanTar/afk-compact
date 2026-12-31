//! queue_check: a decoded JSON value against a schema of assets/queue-stub.v1.schema.json's kind
//! (plugin/helper/cmd/queue.pl `check_value`): the keywords const, enum, type, anyOf, pattern,
//! minLength, maxLength, minimum, items, minItems, maxItems, required and properties.
//!
//! A pattern of the shipped file is run by the whole translation of rx.rs, any other as a user's:
//! `left_to_perl` says whether a schema holds one that is Perl's, and is asked before the check.

use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::rx::{Flags, Hay, Rx, RxErr};

/// The shipped schema's patterns.
const SHIPPED: [&str; 3] = [
    r"^(lane|auto):[A-Za-z0-9._/-]+$",
    r"^[A-Za-z0-9._:/-]{1,64}$",
    r"^[^\n]+$",
];

fn a(s: &str) -> PStr {
    PStr::ascii(s)
}

/// `_type`: the JSON type of a value.
pub fn kind(v: &Val) -> &'static str {
    let whole = |s: &PStr| {
        let d = s.b.strip_prefix(b"-").unwrap_or(&s.b);
        !d.is_empty() && d.iter().all(u8::is_ascii_digit)
    };
    match v {
        Val::Null => "null",
        Val::Bool(_) => "boolean",
        Val::Obj(_) | Val::Map(_) => "object",
        Val::Arr(_) => "array",
        Val::Num(Num::Nv(f)) if !f.is_finite() => "string",
        Val::Num(_) if util::scalar(v).as_ref().is_some_and(whole) => "integer",
        Val::Num(_) => "number",
        Val::Str(_) | Val::NumStr(_) => "string",
    }
}

fn is_number(kind: &str) -> bool {
    matches!(kind, "integer" | "number")
}

/// `_show`: a value as JSON.
pub fn show(v: &Val) -> PStr {
    jsonc::encode(v)
}

/// `_same`: the same value; a list or an object is the same as nothing.
pub fn same(x: &Val, y: &Val) -> bool {
    let (kx, ky) = (kind(x), kind(y));
    if kx != ky && !(is_number(kx) && is_number(ky)) {
        return false;
    }
    match (x, y) {
        (Val::Null, _) => true,
        (Val::Bool(x), Val::Bool(y)) => x == y,
        _ => {
            let both = util::plain(x).zip(util::plain(y));
            both.is_some_and(|(x, y)| util::eq(&x, &y))
        }
    }
}

/// A pattern of a schema: its `$` at the end means the end of the text.
fn pattern(p: &PStr) -> Result<Rx, RxErr> {
    let shipped = SHIPPED.iter().any(|s| util::is(p, s));
    let mut p = p.clone();
    if p.b.ends_with(b"$") && !p.b.ends_with(b"\\$") {
        p.b.pop();
        p.b.extend_from_slice(b"\\z");
    }
    if shipped {
        Rx::new(&p, Flags::default())
    } else {
        Rx::of_spec(&p)
    }
}

/// Whether a schema holds a pattern that this helper does not run as Perl does (one that Perl refuses
/// too: its die text is Perl's).
pub fn left_to_perl(schema: &Val) -> bool {
    match schema {
        Val::Arr(l) => l.iter().any(left_to_perl),
        Val::Map(kv) => kv.iter().any(|(k, v)| {
            let own = util::is(k, "pattern")
                .then(|| util::plain(v))
                .flatten()
                .is_some_and(|p| pattern(&p).is_err());
            own || left_to_perl(v)
        }),
        _ => false,
    }
}

fn list<'a>(s: &'a Val, key: &str) -> Option<&'a [Val]> {
    match s.get(key) {
        Some(Val::Arr(l)) => Some(l),
        _ => None,
    }
}

/// A limit of the schema: the number, and the text it is shown as.
fn limit(s: &Val, key: &str) -> Option<(f64, PStr)> {
    let v = s.get(key).filter(|v| **v != Val::Null)?;
    Some((util::number_of(Some(v)), util::scalar(v)?))
}

/// `is <kind>, not <types>`.
fn other_type(kind: &str, want: &[PStr]) -> PStr {
    let want = util::join_with(" or ", want);
    util::cat(&[&a(&format!("is {kind}, not ")), &want])
}

/// `check_value`: None when `v` meets the schema, else what is wrong with it.
pub fn check(v: &Val, s: &Val) -> Option<PStr> {
    if !util::is_hash(s) {
        return None;
    }
    if let Some(c) = s.get("const").filter(|c| !same(v, c)) {
        return Some(util::cat(&[&a("is "), &show(v), &a(", not "), &show(c)]));
    }
    if let Some(l) = list(s, "enum").filter(|l| !l.iter().any(|e| same(v, e))) {
        let all: Vec<PStr> = l.iter().map(show).collect();
        let all = util::join_with(", ", &all);
        return Some(util::cat(&[&a("is "), &show(v), &a(", not one of "), &all]));
    }
    let t = kind(v);
    let want: Option<Vec<PStr>> = match s.get("type") {
        None | Some(Val::Null) => None,
        Some(Val::Arr(l)) => Some(l.iter().filter_map(util::scalar).collect()),
        Some(one) => Some(util::scalar(one).into_iter().collect()),
    };
    if let Some(want) = want {
        let fits = |w: &PStr| util::is(w, t) || (util::is(w, "number") && t == "integer");
        if !want.iter().any(fits) {
            return Some(other_type(t, &want));
        }
    }
    if let Some(l) = list(s, "anyOf") {
        let why: Vec<Option<PStr>> = l.iter().map(|s| check(v, s)).collect();
        // None: one of them fits
        if let Some(why) = why.into_iter().collect::<Option<Vec<PStr>>>() {
            return Some(no_branch(t, &why));
        }
    }
    match t {
        "string" => check_text(&util::scalar(v)?, s),
        "integer" | "number" => {
            let (min, shown) = limit(s, "minimum")?;
            (util::number_of(Some(v)) < min).then(|| util::cat(&[&a("is below "), &shown]))
        }
        "array" => check_items(v, s),
        "object" => check_keys(v, s),
        _ => None,
    }
}

/// Why no branch of an anyOf fits: one phrase when each wants another type.
fn no_branch(t: &str, why: &[PStr]) -> PStr {
    let head = format!("is {t}, not ");
    let types: Vec<PStr> = why
        .iter()
        .filter_map(|w| {
            let rest = w.b.strip_prefix(head.as_bytes())?;
            let line = !rest.is_empty() && !rest.contains(&b'\n');
            line.then(|| PStr {
                b: rest.to_vec(),
                utf8: w.utf8,
            })
        })
        .collect();
    if types.len() == why.len() {
        return other_type(t, &types);
    }
    util::join_with("; or it ", why)
}

fn check_text(v: &PStr, s: &Val) -> Option<PStr> {
    if let Some(p) = s.get("pattern").and_then(util::scalar) {
        // a pattern that does not compile, or an engine's limit, never counts as a match
        let hit = pattern(&p).and_then(|re| re.is_match(&Hay::new(v)));
        if !hit.unwrap_or(false) {
            return Some(util::cat(&[&a("does not match "), &p]));
        }
    }
    let n = util::length(v);
    if limit(s, "minLength").is_some_and(|(min, _)| (n as f64) < min) {
        return Some(a("is empty"));
    }
    let (max, shown) = limit(s, "maxLength")?;
    let over = a(&format!("is {n} characters, over "));
    (n as f64 > max).then(|| util::cat(&[&over, &shown]))
}

fn check_items(v: &Val, s: &Val) -> Option<PStr> {
    let Val::Arr(l) = v else { return None };
    let n = l.len() as f64;
    if let Some((_, shown)) = limit(s, "minItems").filter(|(min, _)| n < *min) {
        return Some(util::cat(&[&a("has fewer than "), &shown, &a(" items")]));
    }
    if let Some((_, shown)) = limit(s, "maxItems").filter(|(max, _)| n > *max) {
        return Some(util::cat(&[&a("has more than "), &shown, &a(" items")]));
    }
    let each = s.get("items").filter(|i| util::is_hash(i))?;
    l.iter().enumerate().find_map(|(i, v)| {
        let why = check(v, each)?;
        Some(util::cat(&[&a(&format!("item {i} ")), &why]))
    })
}

/// A key of an object, by its characters.
pub fn at<'a>(v: &'a Val, key: &PStr) -> Option<&'a Val> {
    let (Val::Obj(kv) | Val::Map(kv)) = v else {
        return None;
    };
    kv.iter()
        .rev()
        .find(|(k, _)| util::eq(k, key))
        .map(|e| &e.1)
}

/// `sort keys %$v`.
pub fn sorted_keys(v: &Val) -> Vec<PStr> {
    let (Val::Obj(kv) | Val::Map(kv)) = v else {
        return Vec::new();
    };
    let mut keys: Vec<PStr> = kv.iter().map(|(k, _)| k.clone()).collect();
    keys.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
    keys.dedup_by(|a, b| util::eq(a, b));
    keys
}

fn check_keys(v: &Val, s: &Val) -> Option<PStr> {
    let required = list(s, "required").unwrap_or(&[]);
    let mut required = required.iter().filter_map(util::scalar);
    if let Some(k) = required.find(|k| at(v, k).is_none()) {
        return Some(util::cat(&[&a("lacks \""), &k, &a("\"")]));
    }
    let props = s.get("properties")?;
    sorted_keys(props).iter().find_map(|k| {
        let why = check(at(v, k)?, at(props, k)?)?;
        Some(util::cat(&[&a("\""), k, &a("\" "), &why]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Val {
        let f = crate::testkit::repo_dir().join("plugin/assets/queue-stub.v1.schema.json");
        jsonc::decode(&std::fs::read(f).unwrap()).unwrap()
    }

    /// Every pattern of the shipped schema is one of SHIPPED, and the other way round.
    #[test]
    fn the_shipped_schema_is_this_helpers() {
        fn patterns(v: &Val, out: &mut Vec<String>) {
            match v {
                Val::Arr(l) => l.iter().for_each(|v| patterns(v, out)),
                Val::Map(kv) => kv.iter().for_each(|(k, v)| match v {
                    Val::Str(p) if util::is(k, "pattern") => {
                        out.push(String::from_utf8(p.b.clone()).unwrap());
                    }
                    _ => patterns(v, out),
                }),
                _ => {}
            }
        }
        let mut found = Vec::new();
        patterns(&schema(), &mut found);
        found.sort();
        let mut want = SHIPPED.map(String::from).to_vec();
        want.sort();
        assert_eq!(found, want);
        assert!(!left_to_perl(&schema()));
        let odd = |p: &str| {
            let j = format!("{{\"properties\":{{\"x\":{{\"anyOf\":[{{\"pattern\":{p:?}}}]}}}}}}");
            left_to_perl(&jsonc::decode(j.as_bytes()).unwrap())
        };
        assert!(odd(r"^\d+$") && odd("(") && !odd("^[a-z]+$"));
    }
}
