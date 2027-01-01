//! ledger: the lint's findings on the ledger (lint.pm's `ledger-*` rules and `approval-dropped`): the draft
//! holds only what is new or changed, so it is merged with the own chain's previous file first
//! (corelib/ledgermerge.rs), and what the written file does not hold as the base did is named.

use super::{In, Out, line_no};
use crate::corelib::gsd::list_of;
use crate::corelib::ledgermerge::{self, Merged, With};
use crate::corelib::rc::RunCtx;
use crate::corelib::repomode::Mode;
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::skills::approvals::lint::Checked;
use crate::skills::begin::next_numbers;
use crate::skills::cli::End;
use crate::skills::export::{self, Plan};
use crate::skills::perl::{Re, S, fmt, join, s};
use crate::skills::{core_calls, spec_texts as texts};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What the lint knows of the base beside its text.
pub struct Base<'a> {
    pub text: Option<&'a S>,
    /// It with its withheld lines as they were, only for the reuse check.
    pub known: Option<&'a S>,
    /// Its file's name, and the lines before its text there.
    pub file: &'a S,
    pub at: usize,
    /// The handoff this session saved after begin.
    pub newer: Option<&'a S>,
    /// Without a base: the ids begin counted, as the stage has them.
    pub expected: Option<&'a Val>,
    /// The newest good summary copy after the base, and where it is.
    pub copy: Option<(&'a S, &'a PStr)>,
}

/// The ledger of a draft.
#[derive(Clone, Debug, Default)]
pub struct Ledger {
    pub merged: Merged,
    /// An id given to another item, and the line.
    pub reused: Vec<(String, usize)>,
    pub in_copy: Vec<String>,
}

/// Whether a text may not be written: it holds a private path in repo mode, or a HARD secret.
pub struct Refused<'a> {
    rc: RefCell<&'a mut RunCtx>,
    repo: Option<(&'a Mode, &'a Plan)>,
    classes: Vec<(S, Rc<Re>)>,
    memo: RefCell<HashMap<S, bool>>,
    failed: RefCell<Option<End>>,
}

impl<'a> Refused<'a> {
    pub fn new(rc: &'a mut RunCtx, repo: Option<(&'a Mode, &'a Plan)>) -> Refused<'a> {
        let classes = match repo {
            Some(_) => texts::private_paths(rc.spec.as_ref().ok()),
            None => Vec::new(),
        };
        Refused {
            rc: RefCell::new(rc),
            repo,
            classes,
            memo: RefCell::default(),
            failed: RefCell::default(),
        }
    }

    pub fn is(&self, t: &S) -> bool {
        if let Some(known) = self.memo.borrow().get(t) {
            return *known;
        }
        let x = match self.repo {
            Some((m, plan)) => export::body(t, m, plan),
            None => t.clone(),
        };
        let bad = self.classes.iter().any(|(_, r)| x.m(r, "")) || self.secret(t);
        self.memo.borrow_mut().insert(t.clone(), bad);
        bad
    }

    /// A text that could not be scanned counts as one with a secret, and the call ends by [`Refused::end`].
    fn secret(&self, t: &S) -> bool {
        match self.rc.borrow_mut().scan_lines(&t.0) {
            Ok(l) => l.iter().any(|(h, _)| h.class.eq_ignore_ascii_case("HARD")),
            Err(e) => {
                self.failed.borrow_mut().get_or_insert(e.into());
                true
            }
        }
    }

    /// The error of a scan that did not run.
    pub fn end(self) -> Result<(), End> {
        self.failed.into_inner().map_or(Ok(()), Err)
    }
}

/// How an approval's quote failed because it is spent (approvals/past.rs).
const SPENT: [&str; 5] = ["used", "used-here", "denied", "denied-here", "ended"];

/// lint::_ids_or_counts: up to 12 ids are named, more are counted by kind.
fn ids_or_counts(l: &[String]) -> S {
    if l.len() <= 12 {
        return s(&l.join(", "));
    }
    let mut n = [("U", 0), ("D", 0), ("X", 0), ("other", 0)];
    for i in l {
        // the letter of `D-1`, also behind another chain's `<sid8>:`
        let kind = s(i).cap(r"\b([UDX])-[0-9]+\z", "").map(|c| c.s(1));
        let at = kind.and_then(|k| n.iter().position(|(x, _)| k == *x));
        n[at.unwrap_or(3)].1 += 1;
    }
    let n = n.iter().filter(|(_, n)| *n > 0);
    let n: Vec<String> = n.map(|(k, n)| format!("{k} {n}")).collect();
    s(&format!("{} ids ({})", l.len(), n.join(", ")))
}

/// Numbers, a run of them as `20-24`.
fn runs(l: impl Iterator<Item = usize>) -> String {
    let mut r: Vec<(usize, usize)> = Vec::new();
    for n in l {
        match r.last_mut() {
            Some(last) if last.1 + 1 == n => last.1 = n,
            _ => r.push((n, n)),
        }
    }
    let one = |(a, b): &(usize, usize)| match a == b {
        true => a.to_string(),
        false => format!("{a}-{b}"),
    };
    r.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// The first 20 of a list, and how many more there are.
pub fn twenty(l: &[String]) -> String {
    let more = match l.len() {
        n if n > 20 => format!(" +{}", n - 20),
        _ => String::new(),
    };
    l[..l.len().min(20)].join(", ") + &more
}

pub(super) fn ledger(
    rc: &mut RunCtx,
    a: &In,
    approvals: &Checked,
    out: &mut Out,
) -> Result<Ledger, End> {
    let b = &a.ledger;
    let none = S::default();
    let known = b.known.or(b.text).unwrap_or(&none);
    let ck = core_calls::ledger_check(rc, known, a.body);
    if !ck.reused.is_empty() {
        // the free id to take instead: begin's can be out of date (a handoff saved since)
        let own = a.extra.get(&s("ledger.md"));
        let all = [
            b.text,
            Some(a.body),
            a.previous,
            a.own_previous,
            b.copy.map(|c| c.0),
            own,
        ];
        let mut free = next_numbers(all.into_iter().flatten());
        for (id, n) in &ck.reused {
            // a spent approval goes to Open questions, so it needs no id of its own
            let why = approvals.why.get(&line_no(*n));
            if why.is_some_and(|w| SPENT.contains(w)) {
                continue;
            }
            let kind = &id[..1];
            let slot = free.iter_mut().find(|(k, _)| *k == kind);
            let slot = slot.expect("a kind of id");
            let at = format!("line {n} {id} (free: {kind}-{})", slot.1);
            out.block("ledger-id-reuse", s(&at));
            slot.1 += 1;
        }
    }
    let o = core_calls::ledger_opts(rc);
    let bad = Refused::new(rc, a.repo);
    let w = With {
        o: &o,
        bad: &|t| bad.is(t),
        file: b.file,
        at: b.at,
    };
    let mut m = ledgermerge::merge(b.text, a.body, &w);
    bad.end()?;
    let again: HashSet<&String> = ck.reused.iter().map(|x| &x.0).collect();
    m.changed.retain(|(i, _)| !again.contains(i));
    for (id, n) in &m.changed {
        out.adv("ledger-changed", s(&format!("line {n} {id}")));
    }
    // an item without an id is named by its line in that file
    if !m.carried.is_empty() {
        let place = |i: &String| match i
            .strip_prefix("line ")
            .and_then(|n| n.parse::<usize>().ok())
        {
            Some(n) => format!("previous handoff line {}", n + b.at),
            None => i.clone(),
        };
        let l: Vec<String> = m.carried.iter().map(place).collect();
        out.adv("ledger-carried", ids_or_counts(&l));
    }
    if !m.words.is_empty() {
        out.adv("ledger-words", ids_or_counts(&m.words));
    }
    if !m.retired.is_empty() || !m.renumbered.is_empty() {
        let now = m.renumbered.iter().map(|(a, b)| format!("{a} (now {b})"));
        let l: Vec<String> = m.retired.iter().cloned().chain(now).collect();
        out.adv("ledger-retired", s(&l.join(", ")));
    }
    for i in &m.dropped {
        out.adv("approval-dropped", s(i));
    }
    if !m.dropped_used.is_empty() {
        let l = m.dropped_used.join(", ");
        out.adv(
            "approval-dropped",
            s(&format!("{l} (used, superseded or context only)")),
        );
    }
    if !m.unnumbered.is_empty() {
        let many = if m.unnumbered.len() > 1 { "s" } else { "" };
        let l = runs(m.unnumbered.iter().map(|n| n + b.at));
        out.adv(
            "ledger-unnumbered",
            s(&format!("previous handoff line{many} {l}")),
        );
    }
    if let Some(n) = b.newer {
        out.adv("ledger-newer", n.clone());
    }
    // (what is no list ends the call, as in Perl: a damaged record hides no missing line)
    let expected = list_of(b.expected.unwrap_or(&Val::Null)).map_err(|e| End::die(&e))?;
    if !expected.is_empty() {
        let have = ledgermerge::ids(a.body, &o);
        let word = |v: &Val| S(util::scalar(v).unwrap_or_else(|| PStr::ascii("")));
        let gone: Vec<S> = expected
            .iter()
            .map(word)
            .filter(|i| !have.iter().any(|h| *i == h.as_str()))
            .collect();
        if !gone.is_empty() {
            out.adv("ledger-missing", join(", ", &gone));
        }
    }
    // what the user said between the base and now can stand only in a compaction's saved copy: named, never
    // copied by code
    let mut in_copy = Vec::new();
    if let Some((copy, path)) = b.copy {
        in_copy = ledgermerge::in_copy(copy, b.text.unwrap_or(&none), a.body, &o);
        if !in_copy.is_empty() {
            let l = s(&twenty(&in_copy));
            out.adv("ledger-in-copy", fmt("{} in {}", &[&l, &S(path.clone())]));
        }
    }
    Ok(Ledger {
        merged: m,
        reused: ck.reused,
        in_copy,
    })
}
