//! spec: the handoff spec as the skills read it (plugin/helper/lib/skills/spec.pm): every string is
//! characters, a key may be dotted, and a missing or damaged key answers None instead of a die text.
//!
//! The document is the run context's (corelib/spec.rs), not read a second time. A pattern that only Perl
//! takes ([`spec::left_to_perl`]) is noted as a failure ([`super::perl::failed`]), never as
//! "no pattern": the call should have gone to Perl before (rc.rs, the spec's keys by command).

use super::perl::{Re, S, failed, s};
use crate::corelib::spec::{self, Spec};
use crate::corelib::util;
use crate::jsonc::Val;
use crate::rx::RxErr;
use std::rc::Rc;

/// skills::spec::get: a key's value, dotted for a nested object; None for a JSON null too.
pub fn get<'a>(spec: Option<&'a Spec>, key: &str) -> Option<&'a Val> {
    let mut parts = key.split('.');
    let mut v = spec?.get(parts.next()?).ok()?;
    for p in parts {
        v = v.get(p)?;
    }
    (!matches!(v, Val::Null)).then_some(v)
}

/// skills::spec::need of one key: it is there and not empty.
pub fn need(spec: Option<&Spec>, key: &str) -> bool {
    match get(spec, key) {
        None => false,
        Some(Val::Arr(a)) => !a.is_empty(),
        Some(Val::Map(m) | Val::Obj(m)) => !m.is_empty(),
        Some(v) => util::plain(v).is_none_or(|p| !p.b.is_empty()),
    }
}

/// A pattern's text compiled as the skills hold it, in characters; None when Perl refuses it.
pub(super) fn compiled(src: &S, f: &'static str) -> Option<Rc<Re>> {
    match spec::rx(&src.0) {
        Ok(_) => Some(Rc::new(Re::new(S(src.0.upgraded()), f))),
        Err(RxErr::Compile(_)) => None,
        Err(e) => {
            failed(e.message());
            None
        }
    }
}

/// `eval { qr/$v/ }` of a spec value; None for a list or an object.
pub fn pattern(v: &Val) -> Option<Rc<Re>> {
    compiled(&S(util::plain(v)?), "")
}

/// skills::spec::regex_at.
pub fn regex_at(spec: Option<&Spec>, key: &str) -> Option<Rc<Re>> {
    let src = S(util::plain(get(spec, key)?)?);
    if src.is_empty() {
        return None;
    }
    compiled(&src, "")
}

/// `skills::spec::lint_ids()->{kind}{id}`.
pub fn lint_id(spec: Option<&Spec>, kind: &str, id: &str) -> bool {
    let l = get(spec, "lint_ids").and_then(|v| v.get(kind));
    list(l)
        .iter()
        .any(|v| util::plain(v).is_some_and(|p| util::is(&p, id)))
}

/// skills::spec::_list.
pub(super) fn list(v: Option<&Val>) -> &[Val] {
    match v {
        None | Some(Val::Null) => &[],
        Some(Val::Arr(a)) => a,
        Some(v) => std::slice::from_ref(v),
    }
}

/// The strings of a list key.
pub fn strings(spec: Option<&Spec>, key: &str) -> Vec<S> {
    list(get(spec, key))
        .iter()
        .filter_map(util::plain)
        .map(S)
        .collect()
}

/// `skills::spec::_heading($h)->{literal}`.
pub(super) fn heading(h: &Val) -> Option<S> {
    let h = if util::is_hash(h) {
        ["heading", "literal", "name"]
            .iter()
            .find_map(|k| h.get(k).filter(|v| !matches!(v, Val::Null)))?
    } else {
        h
    };
    let h = S(util::plain(h)?);
    let c = h.cap(r"\A(#*)\s*(.*?)\s*\z", "")?;
    let (hashes, name) = (c.s(1), c.s(2));
    if name.is_empty() || name.0.b.starts_with(b"<") {
        return None;
    }
    let level = if hashes.is_empty() { 2 } else { hashes.size() };
    Some(super::perl::fmt("{} {}", &[&s(&"#".repeat(level)), &name]))
}

/// The literals of skills::spec::sections_main.
pub fn sections_main(spec: Option<&Spec>) -> Vec<S> {
    list(get(spec, "sections_main"))
        .iter()
        .filter_map(heading)
        .collect()
}

/// skills::spec::outward_classes: (class, pattern), in the spec's order.
pub fn outward_classes(spec: Option<&Spec>) -> Vec<(S, Rc<Re>)> {
    let mut out = Vec::new();
    let mut add = |class: &S, pats: Option<&Val>| {
        for p in list(pats).iter().filter_map(util::plain).map(S) {
            if !p.is_empty()
                && let Some(re) = compiled(&p, "i")
            {
                out.push((class.clone(), re));
            }
        }
    };
    match get(spec, "outward_classes") {
        Some(Val::Map(m) | Val::Obj(m)) => {
            let mut l: Vec<(S, &Val)> = m.iter().map(|(k, v)| (S(k.clone()), v)).collect();
            l.sort_by(|a, b| a.0.cmp(&b.0));
            for (k, v) in l {
                add(&k, Some(v));
            }
        }
        Some(Val::Arr(a)) => {
            for e in a.iter().filter(|e| util::is_hash(e)) {
                let at = |keys: &[&str]| {
                    keys.iter()
                        .find_map(|k| e.get(k).filter(|v| !matches!(v, Val::Null)))
                };
                let class = at(&["id", "class"])
                    .and_then(util::plain)
                    .map_or(s("outward"), S);
                add(&class, at(&["re", "patterns", "pattern"]));
            }
        }
        _ => {}
    }
    out
}
