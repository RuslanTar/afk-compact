//! spec_texts: what the publish lint reads from the spec beside spec.rs and spec_read.rs
//! (plugin/helper/lib/skills/spec.pm): the sections by name, their fixed none-forms and caps, the
//! private-path and clutter classes, the lints' `why` and `fix` lines.

use super::perl::{Re, S, s};
use super::spec::{compiled, get, heading, list, regex_at, sections_main, strings};
use crate::corelib::spec::Spec;
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::rx::{Flags, Rx, RxErr};
use std::collections::BTreeMap;
use std::rc::Rc;

fn object(v: Option<&Val>) -> &[(PStr, Val)] {
    match v {
        Some(Val::Map(m) | Val::Obj(m)) => m,
        _ => &[],
    }
}

/// `$h->{name}` of a heading's literal.
fn name_of(literal: &S) -> S {
    literal.with(r"\A#+ ", "", "")
}

/// A section: `## Location` and `Location`.
#[derive(Clone, Debug)]
pub struct Head {
    pub literal: S,
    pub name: S,
}

/// skills::spec::sections_main.
pub fn mains(spec: Option<&Spec>) -> Vec<Head> {
    let l = sections_main(spec).into_iter();
    l.map(|literal| Head {
        name: name_of(&literal),
        literal,
    })
    .collect()
}

/// skills::spec::sections_location: the literals, all of level 3.
pub fn locations(spec: Option<&Spec>) -> Vec<S> {
    let l = list(get(spec, "sections_location")).iter();
    l.filter_map(heading)
        .map(|h| {
            let mut x = s("### ");
            x.push(&name_of(&h));
            x
        })
        .collect()
}

fn forms(v: &Val) -> Vec<S> {
    list(Some(v))
        .iter()
        .filter_map(util::plain)
        .map(S)
        .collect()
}

/// skills::spec::none_forms: section name to its none-forms.
pub fn none_forms(spec: Option<&Spec>) -> BTreeMap<S, Vec<S>> {
    let mut out: BTreeMap<S, Vec<S>> = BTreeMap::new();
    match get(spec, "none_forms_handoff") {
        Some(Val::Arr(l)) => {
            for e in l.iter().filter(|e| util::is_hash(e)) {
                let Some(h) = e.get("section").and_then(heading) else {
                    continue;
                };
                let of = |k: &str| e.get(k).filter(|v| !matches!(v, Val::Null));
                let f = of("form").or_else(|| of("forms")).map(forms);
                out.entry(name_of(&h))
                    .or_default()
                    .extend(f.unwrap_or_default());
            }
        }
        v => {
            for (k, v) in object(v) {
                if let Some(h) = heading(&Val::Str(k.clone())) {
                    out.insert(name_of(&h), forms(v));
                }
            }
        }
    }
    out
}

/// A fixed none-form: a pattern, or a line as it is written.
pub enum Form {
    Re(Rc<Re>),
    Line(S),
}

impl Form {
    pub fn is(&self, l: &S) -> bool {
        match self {
            Form::Re(r) => l.m(r, ""),
            Form::Line(x) => x == l,
        }
    }
}

/// A none-form's pattern by the whole translation, a changed one too: only the overlap advisory reads it, so
/// it needs no hand-over.
fn whole(f: &S) -> Option<Rc<Re>> {
    let src = f.0.upgraded();
    let r = Rx::new(&src, Flags::default());
    let refused = matches!(r, Err(RxErr::Compile(_)));
    (!refused).then(|| Rc::new(Re::new(S(src), "")))
}

/// skills::spec::none_res.
pub fn none_res(spec: Option<&Spec>) -> Vec<Form> {
    let mut l: Vec<S> = none_forms(spec).into_values().flatten().collect();
    match get(spec, "none_forms_compaction") {
        v @ Some(Val::Map(_) | Val::Obj(_)) => {
            l.extend(object(v).iter().flat_map(|(_, v)| forms(v)));
        }
        Some(v) => l.extend(forms(v)),
        None => {}
    }
    let l = l.into_iter().filter(|f| !f.is_empty());
    l.filter_map(|f| {
        if f.0.b[0] == b'^' {
            whole(&f).map(Form::Re)
        } else {
            Some(Form::Line(f))
        }
    })
    .collect()
}

/// skills::spec::private_path_classes: (id, pattern).
pub fn private_paths(spec: Option<&Spec>) -> Vec<(S, Rc<Re>)> {
    let l = list(get(spec, "private_path_classes")).iter();
    l.filter_map(|e| {
        let re = compiled(&S(util::plain_at(e, "re")?), "")?;
        let id = util::plain_at(e, "id").map(S);
        Some((id.unwrap_or_else(|| s("private")), re))
    })
    .collect()
}

/// A clutter class (skills::spec::clutter_class).
pub struct Clutter {
    pub re: Rc<Re>,
    pub max_lines: Option<i64>,
    pub min_run: Option<i64>,
}

pub fn clutter(spec: Option<&Spec>, id: &str) -> Option<Clutter> {
    let is = |e: &&Val| util::plain_at(e, "id").is_some_and(|x| util::is(&x, id));
    let e = match get(spec, "clutter_classes")? {
        Val::Arr(l) => l.iter().find(is)?,
        v => v.get(id)?,
    };
    let re = util::plain(e).or_else(|| util::plain_at(e, "re"))?;
    let num = |k: &str| {
        let v = S(util::plain_at(e, k)?);
        v.m(r"\A\d+\z", "").then(|| v.num())
    };
    Some(Clutter {
        re: compiled(&S(re), "")?,
        max_lines: num("max_lines"),
        min_run: num("min_run"),
    })
}

/// skills::spec::lint_texts: id to its `why` and `fix`; empty when the spec has none.
pub fn lint_texts(spec: Option<&Spec>) -> BTreeMap<S, (S, S)> {
    let l = object(get(spec, "lint_texts")).iter();
    l.filter_map(|(id, e)| {
        let of = |k: &str| util::plain_at(e, k).map(S);
        Some((S(id.clone()), (of("why")?, of("fix")?)))
    })
    .collect()
}

/// skills::spec::acuity_words, in rising order.
pub fn acuity_words(spec: Option<&Spec>) -> Vec<S> {
    let l = strings(spec, "acuity_words");
    if l.is_empty() {
        return ["stable", "watch", "unstable"].map(s).to_vec();
    }
    l
}

/// skills::spec::section_caps: section name to its characters.
pub fn section_caps(spec: Option<&Spec>) -> BTreeMap<S, i64> {
    let l = object(get(spec, "section_caps")).iter();
    l.filter_map(|(k, v)| {
        let h = heading(&Val::Str(k.clone()))?;
        let n = S(util::plain(v)?);
        n.m(r"\A\d+\z", "").then(|| (name_of(&h), n.num()))
    })
    .collect()
}

/// skills::spec::id_range_re.
pub fn id_range(spec: Option<&Spec>) -> Option<Rc<Re>> {
    regex_at(spec, "id_range_re")
}

/// skills::spec::need: the first key that is missing or empty.
pub fn missing(spec: Option<&Spec>, keys: &[&'static str]) -> Option<&'static str> {
    let mut l = keys.iter().copied();
    l.find(|k| !super::spec::need(spec, k))
}
