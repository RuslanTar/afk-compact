//! fix: the mechanical findings publish mends in a copy of the draft (plugin/helper/lib/skills/lint.pm
//! `fix`): an id range is written as its ids, and a missing Next steps item 1 is Step 1. Nothing changes in
//! a section with code, in quotes, or on an approval line.

use super::ids;
use super::items::step1_same;
use super::{Item, Known, known};
use crate::corelib::rc::RunCtx;
use crate::skills::approvals::moved::{code_sections, number_of, opens};
use crate::skills::approvals::records::{is_approval_line, section_lines};
use crate::skills::perl::{S, fmt, join, s};
use crate::skills::spec_texts::{Head, id_range, mains};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// One change, at a line of the draft.
#[derive(Clone, Debug)]
pub struct Fix {
    pub rule: &'static str,
    pub line: usize,
    pub text: S,
}

#[derive(Clone, Debug, Default)]
pub struct Fixed {
    pub body: S,
    pub fixes: Vec<Fix>,
    /// Line number of the new body to that of the draft.
    pub map: BTreeMap<usize, usize>,
    /// New line to the draft lines it was.
    pub was: Known,
}

/// `$add`: the line has these drafts, beside those it is known by.
fn add(was: &mut Known, new: &S, of: Vec<S>) {
    let mut all: BTreeSet<S> = known(was, new).iter().cloned().collect();
    all.extend(of);
    was.insert(new.clone(), all.into_iter().collect());
}

/// A main section: its heading's place and those of its lines.
struct Section {
    head: usize,
    body: std::ops::Range<usize>,
}

fn section(lines: &[S], h: &Head) -> Option<Section> {
    let is = |l: &S| opens(l) && l.index(&h.literal) == Some(0);
    let head = lines.iter().position(is)?;
    let end = lines[head + 1..].iter().position(opens);
    let end = end.map_or(lines.len(), |n| head + 1 + n);
    Some(Section {
        head,
        body: head + 1..end,
    })
}

fn step(l: &S) -> Option<S> {
    l.cap(r"\A\s*Step 1:\s*(.*)\z", "").map(|c| c.s(1))
}

fn item(l: &S) -> Option<S> {
    l.cap(r"\A\s*1\.\s+(.*)\z", "").map(|c| c.s(1))
}

/// skills::lint::fix; without a change the body as it was, and no map.
pub fn fix(rc: &RunCtx, body: &S, blocking: &[Item]) -> Fixed {
    let doc = rc.spec.as_ref().ok();
    let mut lines = body.split_all("\\n", "");
    let at = |rule: &str| {
        let l = blocking.iter().filter(move |b| b.0 == rule);
        l.filter_map(|b| number_of(&b.1)).collect::<Vec<_>>()
    };
    let ranges = at("id-range");
    let range = id_range(doc).filter(|_| !ranges.is_empty());
    let code = code_sections(&lines);
    let mut keep: HashSet<usize> = section_lines(&lines).into_iter().collect();
    keep.extend(&code);
    keep.extend((0..lines.len()).filter(|&i| is_approval_line(&lines[i])));
    let list = |i: usize| {
        let l = lines.get(i).filter(|_| !keep.contains(&i))?;
        ids::listed(l, range.as_ref()?)
    };
    let mut new: BTreeMap<usize, (S, Vec<S>)> = BTreeMap::new();
    for n in ranges {
        if let Some(i) = n.checked_sub(1)
            && !new.contains_key(&i)
            && let Some(x) = list(i)
        {
            new.insert(i, x);
        }
    }
    let heads = mains(doc);
    let first = heads.first().and_then(|h| section(&lines, h));
    let last = heads.last().and_then(|h| section(&lines, h));
    let si = first.and_then(|s| s.body.clone().find(|&i| lines[i].m(r"\A\s*Step 1:", "")));
    let ni = last
        .as_ref()
        .and_then(|s| s.body.clone().find(|&i| lines[i].m(r"\A\s*1\.\s+", "")));
    // a Step 1 and an item 1 that matched keep matching
    if let (Some(a), Some(b)) = (si, ni)
        && (new.contains_key(&a) || new.contains_key(&b))
    {
        let same = |a: &S, b: &S| step1_same(step(a).as_ref(), item(b).as_ref());
        if same(&lines[a], &lines[b]) {
            for i in [a, b] {
                if !new.contains_key(&i)
                    && let Some(x) = list(i)
                {
                    new.insert(i, x);
                }
            }
            let now = |i: usize| new.get(&i).map_or(&lines[i], |x| &x.0);
            if !same(now(a), now(b)) {
                new.remove(&a);
                new.remove(&b);
            }
        }
    }
    let plain: HashSet<S> = (0..lines.len())
        .filter(|i| !new.contains_key(i))
        .map(|i| lines[i].clone())
        .collect();
    let mut was = Known::new();
    let mut fixes = Vec::new();
    for (i, (l, told)) in new {
        add(&mut was, &l, vec![lines[i].clone()]);
        lines[i] = l;
        fixes.push(Fix {
            rule: "id-range",
            line: i + 1,
            text: fmt("publish lists each id: {}", &[&join("; ", &told)]),
        });
    }
    let mut org: Vec<usize> = (1..=lines.len()).collect();
    if !at("step1-mismatch").is_empty()
        && let (Some(si), Some(ns)) = (si, last)
        && !code.contains(&ns.head)
        && !code.contains(&si)
        && !ns.body.clone().any(|i| lines[i].m(r"\A\s*1[.)]", ""))
    {
        let c = lines[si].cap(r"\A\s*Step 1:\s*(.*?)\s*\z", "");
        let text = c.map(|c| c.s(1)).unwrap_or_default();
        if text.with_all("`", "", "").m(r"\S", "") {
            // before the first list line, so a lead-in stays above the list
            let list = |&i: &usize| lines[i].m(r"\A {0,3}(?:[-*+]|[0-9]+[.)])\s", "");
            let li = ns.body.clone().find(list);
            let full = ns.body.clone().rev().find(|&i| lines[i].m(r"\S", ""));
            let i = li.unwrap_or_else(|| full.map_or(ns.head + 1, |i| i + 1));
            let l = fmt("1. {}", &[&text]);
            let d = known(&was, &lines[si]).to_vec();
            let of = if d.is_empty() {
                vec![lines[si].clone()]
            } else {
                d
            };
            add(&mut was, &l, of);
            lines.insert(i, l);
            org.insert(i, ns.head + 1);
            fixes.push(Fix {
                rule: "step1-mismatch",
                line: si + 1,
                text: s("Next steps has no item 1; publish adds Step 1 there as item 1"),
            });
        }
    }
    if fixes.is_empty() {
        return Fixed {
            body: body.clone(),
            ..Fixed::default()
        };
    }
    // a text a fixed line now shares with a line left as it is reads as that line's too
    let shared: Vec<S> = was.keys().filter(|l| plain.contains(l)).cloned().collect();
    for l in shared {
        add(&mut was, &l, vec![l.clone()]);
    }
    fixes.sort_by_key(|f| f.line);
    Fixed {
        body: join("\n", &lines),
        fixes,
        map: org
            .into_iter()
            .enumerate()
            .map(|(i, n)| (i + 1, n))
            .collect(),
        was,
    }
}
