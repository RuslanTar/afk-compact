//! spec: the spec literals of `<root>/assets/handoff-spec.json` (plugin/helper/lib/spec.pm). No
//! heading, marker or pattern of the spec is written in the code.
//!
//! Load it once per command and pass it on, where Perl keeps it in a file variable. The errors are
//! spec.pm's die texts without the newline.

use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::rx::{Flags, Rx, RxErr};
use std::collections::BTreeSet;

/// `^`, a text of printable ASCII and perhaps `$`: the lists of whole lines the spec and
/// canary-baseline.json hold (`copy_trailers`, `none_forms_compaction`). Such a text means the same
/// in Perl and in the whole translation.
fn is_line_form(p: &PStr) -> bool {
    let Some(mut b) = p.b.strip_prefix(b"^") else {
        return false;
    };
    b = b.strip_suffix(b"$").unwrap_or(b);
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let quoted = c == b'\\' && b.get(i + 1).is_some_and(u8::is_ascii_punctuation);
        let own = c == b' ' || c.is_ascii_alphanumeric() || b"/-'\",:;<>=_&%~!".contains(&c);
        if !quoted && !own {
            return false;
        }
        i += if quoted { 2 } else { 1 };
    }
    true
}

/// `qr/$p/` of a pattern the spec or canary-baseline.json holds: [`Rx::of_spec`], and the forms of
/// whole lines beside.
pub fn rx(p: &PStr) -> Result<Rx, RxErr> {
    if is_line_form(p) {
        Rx::new(p, Flags::default())
    } else {
        Rx::of_spec(p)
    }
}

/// Whether [`rx`] leaves one of a value's patterns to Perl.
pub fn left_to_perl(v: &Val) -> bool {
    match v {
        Val::Arr(l) => l.iter().any(left_to_perl),
        Val::Obj(kv) | Val::Map(kv) => match v.get("re") {
            Some(re) => left_to_perl(re),
            None => kv.iter().any(|(_, v)| left_to_perl(v)),
        },
        v => util::plain(v).is_some_and(|p| !is_line_form(&p) && Rx::left_to_perl(&p)),
    }
}

/// The shape of the shipped spec ([`shape`]), its sha256. The unit test `the_shipped_shape` says the new one
/// after a change of plugin/assets/handoff-spec.json.
const SHAPE: &str = "b594a66d567112b9ec6f69e111832e57b5c39f270c46ac64fea6be3434d5a23a";

/// What a value is, without what it says: an object's keys with their values' shapes, a list's different shapes.
/// An empty text is another shape than a text.
fn shape(v: &Val) -> String {
    match v {
        Val::Null => "null".into(),
        Val::Bool(_) => "bool".into(),
        Val::Num(_) => "number".into(),
        Val::Str(p) | Val::NumStr(p) if p.b.is_empty() => "empty".into(),
        Val::Str(_) | Val::NumStr(_) => "text".into(),
        Val::Arr(l) => {
            let all: BTreeSet<String> = l.iter().map(shape).collect();
            format!("[{}]", all.into_iter().collect::<Vec<_>>().join("|"))
        }
        Val::Obj(kv) | Val::Map(kv) => {
            let one = |(k, v): &(PStr, Val)| format!("{:?}:{}", k.b, shape(v));
            let all: BTreeSet<String> = kv.iter().map(one).collect();
            format!("{{{}}}", all.into_iter().collect::<Vec<_>>().join(","))
        }
    }
}

/// The decoded spec (always an object).
#[derive(Clone, Debug)]
pub struct Spec {
    doc: Val,
}

impl Spec {
    /// spec::load.
    pub fn load(ctx: &Ctx) -> Result<Spec, String> {
        let raw = fs::read_file(&ctx.asset_path("handoff-spec.json"), None)
            .ok_or("spec: assets/handoff-spec.json missing")?;
        let doc = jsonc::decode(&raw).map_err(|e| e.0)?;
        if !util::is_hash(&doc) {
            return Err("spec: not an object".into());
        }
        Ok(Spec { doc })
    }

    /// Whether every value of the document, at any depth, is there and of the shipped one's type, and nothing is there
    /// beside. `begin` and `publish` read no other spec: the whole call is Perl's then (rc.rs), so what they read
    /// needs no answer of its own for a damaged value.
    pub fn as_shipped(&self) -> bool {
        crate::sha::hex256(shape(&self.doc).as_bytes()) == SHAPE
    }

    /// spec::get: a key's value, a JSON null included.
    pub fn get(&self, key: &str) -> Result<&Val, String> {
        self.doc
            .get(key)
            .ok_or_else(|| format!("spec: key {key} missing"))
    }

    /// spec::has.
    /// The whole document.
    pub fn doc(&self) -> &Val {
        &self.doc
    }

    pub fn has(&self, key: &str) -> bool {
        self.doc.get(key).is_some()
    }

    /// spec::list: a list key's items; none for a missing key or another type.
    pub fn list(&self, key: &str) -> &[Val] {
        match self.doc.get(key) {
            Some(Val::Arr(a)) => a,
            _ => &[],
        }
    }

    /// spec::re: a string key as a pattern. Not kept: a caller that asks twice keeps the answer.
    pub fn re(&self, key: &str) -> Result<Rx, String> {
        Rx::of_spec(&self.pattern(key)?).map_err(|e| match e {
            RxErr::Compile(_) => format!("spec: {key} does not compile"),
            e => format!("spec: {key}: {}", e.message()),
        })
    }

    fn pattern(&self, key: &str) -> Result<PStr, String> {
        match self.get(key)? {
            Val::Null => Ok(PStr::ascii("")),
            v => util::plain(v).ok_or_else(|| format!("spec: {key} is not a string")),
        }
    }

    /// Whether a key holds a pattern that Perl may take and this helper does not run: a string; a
    /// list's or an object's strings, or the `re` of its objects; `secret_rules` with its deny names. A
    /// dotted key goes into an object. That is no damaged spec: what Perl does without a pattern is
    /// not its answer.
    pub fn unsupported(&self, key: &str) -> bool {
        if key == "secret_rules" {
            return crate::secrets::left_to_perl(&self.doc);
        }
        let v = key.split('.').try_fold(&self.doc, |v, part| v.get(part));
        v.is_some_and(left_to_perl)
    }

    /// spec::deny_names and deny_except alone (`secrets::names_from_spec`).
    pub fn deny_names(&self) -> Result<crate::secrets::Rules, String> {
        crate::secrets::names_from_spec(&self.doc)
    }

    /// spec::secret_rules, with its deny names (`secrets::rules_from_spec`).
    pub fn secret_rules(&self) -> Result<crate::secrets::Rules, String> {
        crate::secrets::rules_from_spec(&self.doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped() -> Val {
        let p = crate::testkit::repo_dir().join("plugin/assets/handoff-spec.json");
        jsonc::decode(&std::fs::read(p).unwrap()).unwrap()
    }

    #[test]
    fn the_shipped_shape() {
        let now = crate::sha::hex256(shape(&shipped()).as_bytes());
        assert!(now == SHAPE, "SHAPE should be \"{now}\"");
    }

    /// The way to each value of a document, and whether it goes through a list.
    fn ways(v: &Val, way: &[usize], in_list: bool, out: &mut Vec<(Vec<usize>, bool)>) {
        out.push((way.to_vec(), in_list));
        let mut go = |v, i, l| ways(v, &[way, &[i]].concat(), l, out);
        match v {
            Val::Arr(l) => l.iter().enumerate().for_each(|(i, v)| go(v, i, true)),
            Val::Map(kv) => (kv.iter().enumerate()).for_each(|(i, (_, v))| go(v, i, in_list)),
            _ => {}
        }
    }

    fn at<'a>(v: &'a mut Val, way: &[usize]) -> &'a mut Val {
        let Some((i, rest)) = way.split_first() else {
            return v;
        };
        match v {
            Val::Arr(l) => at(&mut l[*i], rest),
            Val::Map(kv) => at(&mut kv[*i].1, rest),
            _ => unreachable!(),
        }
    }

    /// Any value of another type, any key that is gone and any key more is told, wherever it is.
    #[test]
    fn another_shape_is_told() {
        let doc = shipped();
        let own = shape(&doc);
        let mut all = Vec::new();
        ways(&doc, &[], false, &mut all);
        assert!(all.len() > 500);
        let key = || PStr::ascii("no such key");
        for (way, in_list) in &all {
            let others = [
                Val::Null,
                Val::Bool(true),
                Val::Num(crate::jsonc::Num::Iv(1)),
                Val::Str(PStr::ascii("")),
                Val::Str(PStr::ascii("x")),
                Val::Arr(Vec::new()),
                Val::Map(Vec::new()),
            ];
            let mut d = doc.clone();
            let was = at(&mut d, way).clone();
            // (told here by the values themselves: `shape` is what is tested)
            let alike = |o: &Val| match (o, &was) {
                (Val::Null, Val::Null) | (Val::Bool(_), Val::Bool(_)) => true,
                (Val::Num(_), Val::Num(_)) => true,
                (Val::Str(a), Val::Str(b)) => a.b.is_empty() == b.b.is_empty(),
                (Val::Arr(a), Val::Arr(b)) => a.is_empty() && b.is_empty(),
                (Val::Map(a), Val::Map(b)) => a.is_empty() && b.is_empty(),
                _ => false,
            };
            for o in others.into_iter().filter(|o| !alike(o)) {
                *at(&mut d, way) = o.clone();
                assert_ne!(shape(&d), own, "{was:?} is {o:?}");
            }
            if let Val::Map(kv) = &was {
                *at(&mut d, way) = Val::Map([&kv[..], &[(key(), Val::Null)]].concat());
                assert_ne!(shape(&d), own, "{was:?} with a key more");
                // (the rules of a list hold different keys)
                for i in (0..kv.len()).filter(|_| !in_list) {
                    let mut less = kv.clone();
                    less.remove(i);
                    *at(&mut d, way) = Val::Map(less);
                    assert_ne!(shape(&d), own, "{:?} is gone", kv[i].0);
                }
            }
        }
    }
}
