//! ids: the ledger's ids in a draft (plugin/helper/lib/skills/lint.pm): id ranges and what they cover, the
//! ids a text defines or names alone, and a ledger line's content.

use crate::skills::perl::{Re, S, fmt, re};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// An id: its letter and its number without leading zeros.
pub type Id = (u8, i64);

/// The most ids a range is written out for.
const RANGE_MAX: usize = 50;

fn id(kind: &S, n: &S) -> Id {
    (kind.0.b.first().copied().unwrap_or(0), n.num())
}

/// lint::_defined_ids: what a ledger line or a table row defines, and every id on a line that names
/// ledger.md.
pub fn defined(text: &S) -> HashSet<Id> {
    let mut out = HashSet::new();
    for l in text.lines() {
        let own = l
            .cap(r"\A\s*(?:[-*]\s+)?([UDX])-([0-9]+):", "")
            .or_else(|| l.cap(r"\A\s*\|\s*([QB])-([0-9]+)\b", ""));
        out.extend(own.map(|c| id(&c.s(1), &c.s(2))));
        if l.m(r"\bledger\.md\b", "") {
            out.extend(single(&l));
        }
    }
    out
}

fn single(t: &S) -> Vec<Id> {
    let l = t.all(r"\b([UDXQB])-([0-9]+)\b", "");
    l.iter().map(|c| id(&c.s(1), &c.s(2))).collect()
}

/// lint::_alone_ids: the ids named outside any range.
pub fn alone(text: &S, range: &Rc<Re>) -> HashSet<Id> {
    single(&text.with_all(range, "", " ")).into_iter().collect()
}

/// lint::_range_ids; None: the ends differ in kind, run backwards or span more than 1000 ids.
pub fn covers(range: &S) -> Option<Vec<Id>> {
    let c = range.cap(r"\A([UDXQB])-([0-9]+)\D+?(?:([UDXQB])-)?([0-9]+)\z", "")?;
    let (kind, x) = id(&c.s(1), &c.s(2));
    let y = c.s(4).num();
    if c.o(3).is_some_and(|k| k != c.s(1)) || y < x || y - x > 1000 {
        return None;
    }
    Some((x..=y).map(|n| (kind, n)).collect())
}

/// lint::_range_list: the ids as publish writes them; a zero-padded start keeps its width.
fn written(range: &S) -> Option<S> {
    let ids = covers(range).filter(|l| l.len() <= RANGE_MAX)?;
    let first = range.cap(r"\A[UDXQB]-([0-9]+)", "")?.s(1);
    let padded = first.0.b.starts_with(b"0");
    let w = if padded { first.size() } else { 1 };
    let l: Vec<String> = ids
        .iter()
        .map(|(k, n)| format!("{}-{n:0w$}", char::from(*k)))
        .collect();
    Some(S::from(l.join(", ")))
}

/// lint::_list_ranges: the line with each range written as its ids, and each as `<range> as <ids>`; None
/// when one cannot be, or stands in quotes, code, a command's argument, a file name or a path.
pub fn listed(l: &S, range: &Rc<Re>) -> Option<(S, Vec<S>)> {
    let mut seg = l.split_all(
        r#"("[^"]*"|\x{201c}[^\x{201d}]*\x{201d}|`[^`]*`|(?<![\w'])'[^']*'(?![\w'])|\x{2018}[^\x{2019}]*\x{2019}(?!\w))"#,
        "",
    );
    let bad = Cell::new(false);
    let told: RefCell<Vec<S>> = RefCell::default();
    for (k, x) in seg.iter_mut().enumerate() {
        if k % 2 == 1 {
            bad.set(bad.get() || x.m(range, ""));
            continue;
        }
        x.gsub(range, "", |c: &crate::skills::perl::Cap| {
            let r = c.s(0);
            let ids = written(&r);
            if ids.is_none()
                || c.s.upto(c.start()).m(r"[/=-]\z", "")
                || c.s.rest(c.end()).m(r"\A(?:[/-]|\.\w)", "")
            {
                bad.set(true);
            }
            if let Some(ids) = &ids {
                told.borrow_mut().push(fmt("{} as {}", &[&r, ids]));
            }
            ids.unwrap_or(r)
        });
    }
    let told = told.into_inner();
    if bad.get() || told.is_empty() {
        return None;
    }
    let new = crate::skills::perl::join("", &seg);
    (new != *l).then_some((new, told))
}

/// What leads a line: ids and ranges, after a bullet, a list number, a table bar or bold marks.
pub fn lead(range: &Rc<Re>) -> Rc<Re> {
    let tok = fmt(r"(?:{}|\b[UDXQB]-[0-9]+\b)", &[&range.qr()]);
    re(
        r"\A\s*(?:[-*+]\s+|[0-9]+[.)]\s+|\|\s*)?[*_`]*{}(?:[*_`]*\s*(?:,|\band\b)\s*[*_`]*{})*[*_`]*",
        "",
        &[&tok, &tok],
    )
}

/// lint::_ledger_norm: a U-, D- or X- line's content without its bullet, id and carry tags.
pub fn content(l: &S, tag: Option<&Rc<Re>>) -> Option<S> {
    let c = l.cap(r"\A\s*(?:[-*]\s+)?[UDX]-[0-9]+:\s*(.*)\z", "")?;
    let mut x = c.s(1);
    if let Some(t) = tag {
        x.gsub(t, "", "");
    }
    let x = flat(&x);
    (!x.is_empty()).then_some(x)
}

/// White space as single spaces, none at the ends (lint::_norm).
pub fn flat(x: &S) -> S {
    x.with_all(r"\s+", "", " ").with_all(r"\A | \z", "", "")
}
