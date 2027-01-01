//! lint: publish's checks of a draft's `## Approvals` (approvals.pm `lint`): each own line's shape, whether
//! its words are the user's in this session, and whether its action was refused since. An id counts as
//! checked only when one usable line holds it and its words were found, or the own chain's file holds the
//! same line as checked.

use super::carry::{Chain, carried, carried_context};
use super::denied::Key;
use super::moved::{Item, line_no};
use super::past::Past;
use super::records::{Forms, Line, is_approval_line, section_lines, section_unread};
use super::summary::{Asks, own_span};
use super::{Ap, Asked, Entry};
use crate::corelib::rc::RunCtx;
use crate::jsonc::PStr;
use crate::skills::core_calls::ledger_ended;
use crate::skills::perl::{S, fmt, join, losing, take_lost};
use crate::skills::quotes::{Ask, Found, Given as Answer, Judge, Span, quotes_found};
use crate::skills::{denied, spec};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// What the checks are held against.
pub struct Given<'a> {
    /// The lines carried byte for byte from the base or the own file.
    pub before: &'a HashSet<S>,
    /// The note a carried approval of another session must have.
    pub note: S,
    pub chain: &'a [Chain],
    /// What the session's handoffs say is used, denied or ended.
    pub past: &'a Past,
    pub transcript: Option<&'a PStr>,
    pub sid: &'a PStr,
    /// From when the session's rows count (carry.rs `quote_floor`).
    pub floor: Option<Option<f64>>,
    /// A plugin's handoff turn: only the context-only form.
    pub context_only: bool,
    pub cwd: &'a PStr,
    /// What the call asked git before.
    pub git: &'a Rc<Asked>,
}

#[derive(Clone, Debug, Default)]
pub struct Checked {
    pub blocking: Vec<Item>,
    pub advisory: Vec<Item>,
    pub checked: Vec<S>,
    pub lines: usize,
    pub unchecked: usize,
    pub context: usize,
    pub classes: Vec<S>,
    pub origins: BTreeMap<S, &'static str>,
    /// The checked ids whose words alone were found.
    pub words: BTreeSet<S>,
    /// Of a line whose quote failed: `copy`, `claim` or `pasted`, or how it was spent (past.rs).
    pub why: HashMap<S, &'static str>,
}

/// An own line and what its check said.
struct Own {
    x: Line,
    at: S,
    ok: bool,
    words: bool,
    origin: Option<&'static str>,
    /// The quote check's answer, for a line that was asked for.
    asked: Option<Option<bool>>,
    why: Option<&'static str>,
    /// Something else than its quote is not known ([`lint`]): a yes of the quote check does not count.
    unsure: bool,
}

impl Own {
    fn usable(&self) -> bool {
        !self.x.context && !self.x.e.used
    }

    fn failed(&self) -> bool {
        self.asked == Some(Some(false))
    }

    fn told(&self, r: &mut Checked) {
        match self.asked {
            Some(None) => {
                r.advisory.push(("approval-unchecked", self.at.clone()));
                r.unchecked += 1;
            }
            Some(Some(false)) => {
                r.blocking.push(("approval-quote", self.at.clone()));
                if let Some(w) = self.why {
                    r.why.insert(self.at.clone(), w);
                }
            }
            _ => {}
        }
    }
}

/// An approval that is spent stays so: a line that makes it usable again, or its words under a new id, fails
/// like a quote that is not the user's.
fn spent(own: &mut [Own], past: &Past, ended: &[String]) {
    let used = own.iter().filter(|o| o.x.e.used || o.x.denied);
    let used: Vec<&Line> = used.map(|o| &o.x).collect();
    let usable = own.iter().map(|o| o.usable().then_some(&o.x.e));
    let why: Vec<_> = usable
        .map(|e| e.and_then(|e| past.why(e, ended, &used)))
        .collect();
    for (o, why) in own.iter_mut().zip(why) {
        if why.is_some() {
            (o.asked, o.why) = (Some(Some(false)), why);
        }
    }
}

/// The calls this session was refused, as they are matched with an approval, and whether all of them could
/// be read.
pub fn refused(ap: &Ap, transcript: Option<&PStr>, sid: &PStr) -> (Vec<Key>, bool) {
    let Some(t) = transcript else {
        return (Vec::new(), true);
    };
    let calls = denied::denied_calls(&t.b, &sid.b);
    (
        calls.l.iter().map(|c| ap.deny_key(c)).collect(),
        calls.whole,
    )
}

/// approvals::lint.
///
/// Not as in Perl: what cannot be told makes a line unchecked, and each doubt takes only the answer it is about:
/// - whether the line holds (a section that is not read, mod.rs; a chain file's such section) or was refused since (a
///   refused call that is not read, git's answer lost while the calls were matched): a yes, or a line the chain
///   holds as checked, does not count. Whether the words are the user's is another question, so a quote that fails
///   fails as ever;
/// - whether the words are the user's approval of this action: the user's answer is not read, or the quote check
///   itself asked git (the action's classes, what an answer names or grants, whether words alone carry) and got no
///   answer. Then a no is not known either, unless the words stand [`nowhere`]: that needs no git.
pub fn lint(rc: &mut RunCtx, lines: &[S], a: &Given) -> Checked {
    let mut r = Checked::default();
    let forms = Forms::of(rc);
    if !forms.enabled {
        return r;
    }
    let standing_id = {
        let doc = rc.spec.as_ref().ok();
        spec::lint_id(doc, "advisory", "approval-standing-words")
    };
    let only = a.context_only && forms.context_enabled;
    let denials = !only && forms.denied_enabled;
    // in a plugin's turn every shape fault asks for the context-only form
    let shape = if only {
        "approval-plugin-turn"
    } else {
        "approval-shape"
    };
    let (mut own, mut dup) = shapes(&forms, lines, a, only, denials, shape, &mut r);
    let ended = if own.iter().any(Own::usable) {
        ledger_ended(rc, &join("\n", lines))
    } else {
        Vec::new()
    };
    let ap = Ap::sharing(rc, a.cwd.clone(), a.git.clone());
    let doubt = section_unread(lines);
    if doubt {
        ap.nothing_stands();
    }
    if denials && own.iter().any(|o| !o.x.context) {
        // as in Perl, the refusals that could be read count, and the check goes on
        let (keys, _) = refused(&ap, a.transcript, a.sid);
        own.retain_mut(|o| {
            if o.x.context {
                return true;
            }
            let (hit, gone) = losing(|| ap.denied(&o.x.e, &keys));
            o.unsure = gone;
            if hit {
                r.blocking.push(("approval-denied", o.at.clone()));
            }
            !hit
        });
    }
    for o in own.iter_mut().filter(|o| !o.x.context) {
        o.unsure |= doubt;
    }
    // a spent approval fails whatever else is not known: no doubt makes that weaker
    spent(&mut own, a.past, &ended);
    let all = own.iter_mut().chain(&mut dup);
    let all = all.filter(|o| !o.failed()).collect();
    quotes(&ap, &forms, all, a);
    for o in &own {
        o.told(&mut r);
    }
    // a second line of an id stands while the first one fails
    for o in dup {
        // the last line that holds the id
        let holder = own.iter().rev().find(|h| h.x.e.id == o.x.e.id);
        if holder.is_some_and(|h| !h.failed()) {
            r.blocking.push((shape, o.at));
            continue;
        }
        o.told(&mut r);
        own.push(o);
    }
    if standing_id {
        // the line says standing, the user's words do not: it reads as once
        for o in own.iter().filter(|o| !o.x.context && !o.failed()) {
            if o.x.e.scope.m(r"\Astanding\b", "") && !forms.standing(&o.x.e.quote) {
                r.advisory.push(("approval-standing-words", o.at.clone()));
            }
        }
    }
    r.context = own.iter().filter(|o| o.x.context).count();
    let mut classes = BTreeSet::new();
    for o in own.iter().filter(|o| o.ok && !o.x.context) {
        let id = &o.x.e.id;
        r.checked.push(id.clone());
        r.origins.insert(id.clone(), o.origin.unwrap_or("unknown"));
        if o.words {
            r.words.insert(id.clone());
        }
        classes.extend(ap.classes(&o.x.e).outward);
    }
    // each line that rests on a lost answer is unchecked by now; the classes just read ask git for the gate only
    take_lost();
    r.classes = classes.into_iter().collect();
    r
}

/// Reads the section's lines: the own ones, and a second plain context-only line of an id apart.
fn shapes(
    forms: &Forms,
    lines: &[S],
    a: &Given,
    only: bool,
    denials: bool,
    shape: &'static str,
    r: &mut Checked,
) -> (Vec<Own>, Vec<Own>) {
    let section = section_lines(lines);
    let (mut own, mut dup): (Vec<Own>, Vec<Own>) = (Vec::new(), Vec::new());
    for (i, l) in lines.iter().enumerate() {
        let tagged = forms.tagged(l);
        let at = line_no(i + 1);
        if !section.contains(&i) {
            if is_approval_line(l) && !tagged && !a.before.contains(l) {
                r.blocking.push((shape, at));
            }
            continue;
        }
        if !l.m(r"\S", "") {
            continue;
        }
        r.lines += 1;
        if tagged {
            if !(is_approval_line(l) && l.m("\"[^\"]+\"", "") && l.has(&a.note)) {
                r.blocking.push((shape, at));
            }
            continue;
        }
        let x = if only {
            forms.context(l).filter(|x| !x.question && !x.denied)
        } else {
            let more = || forms.context(l).filter(|_| forms.context_enabled);
            forms.line(l).or_else(more)
        };
        let Some(x) = x else {
            // a denial note belongs on a context-only line alone
            let rule = if denials && l.m(r"\bdenied\b", "i") {
                "approval-denied"
            } else {
                shape
            };
            r.blocking.push((rule, at));
            continue;
        };
        if denials && !x.context {
            let from = l.index(&fmt(" — action {} · targets ", &[&x.e.action]));
            if from.is_some_and(|f| l.rest(f).m(r"·\s*denied\b", "i")) {
                r.blocking.push(("approval-denied", at));
                continue;
            }
        }
        let known = own.iter().chain(&dup).any(|o| o.x.e.id == x.e.id);
        let waits = x.context && !x.question && !x.denied;
        if known && !waits {
            r.blocking.push((shape, at));
            continue;
        }
        let o = Own {
            x,
            at,
            ok: false,
            words: false,
            origin: None,
            asked: None,
            why: None,
            unsure: false,
        };
        if known { &mut dup } else { &mut own }.push(o);
    }
    (own, dup)
}

/// A judge that takes every answer, and notes for which asks there was one.
#[derive(Default)]
struct Anyone(RefCell<BTreeSet<usize>>);

impl Judge for Anyone {
    fn fits(&self, _: usize, _: &S) -> bool {
        true
    }
    fn says(&self, _: usize, _: &S) -> &'static str {
        "act"
    }
    fn listed(&self, _: usize, _: &S, _: &S) -> bool {
        false
    }
    fn grants(&self, _: usize, _: Answer) -> bool {
        true
    }
    fn hit(&self, i: usize, _: usize) {
        self.0.borrow_mut().insert(i);
    }
    fn unread(&self, i: usize) {
        self.0.borrow_mut().insert(i);
    }
}

/// Those of the asks `of` whose words are in no message or answer that could count, whatever git would say of
/// their action: each is looked for in both ways an answer is judged, by a judge that takes all.
fn nowhere(path: &PStr, l: &[Ask], of: &[usize], sid: &PStr, span: Span) -> BTreeSet<usize> {
    let ways = |k: &usize| {
        [true, false].map(|grants| Ask {
            both: grants,
            grants,
            all: false,
            ..l[*k].clone()
        })
    };
    let wide: Vec<Ask> = of.iter().flat_map(ways).collect();
    let any = Anyone::default();
    if of.is_empty() || quotes_found(&path.b, &wide, &S(sid.clone()), span, &any).is_none() {
        return BTreeSet::new();
    }
    let hits = any.0.borrow();
    let none = |n: usize| !hits.contains(&(2 * n)) && !hits.contains(&(2 * n + 1));
    let of = of.iter().enumerate().filter(|(n, _)| none(*n));
    of.map(|(_, k)| *k).collect()
}

/// Looks for the words of each line the own chain does not hold as checked.
fn quotes(ap: &Ap, forms: &Forms, all: Vec<&mut Own>, a: &Given) {
    let mut ask: Vec<&mut Own> = Vec::new();
    for o in all {
        if o.x.context {
            o.ok = carried_context(forms, &o.x, a.chain);
        } else if let Some(d) = carried(forms, &o.x, a.chain) {
            if o.unsure || d.unread {
                o.asked = Some(None);
                continue;
            }
            o.ok = true;
            o.words = d.words.contains(&o.x.e.id);
            o.origin = Some(d.origin(&o.x.e.id));
        }
        if !o.ok {
            ask.push(o);
        }
    }
    // without a transcript, or a time from which its rows count, Perl asks nothing, git neither
    if a.transcript.is_none() || a.floor.is_none() {
        ask.into_iter().for_each(|o| o.asked = Some(None));
        return;
    }
    if ask.is_empty() {
        return;
    }
    // (the session's start as it is by now, as in Perl: after the refused calls were read)
    let span = a.floor;
    let span = span.and_then(|f| own_span(&ap.rc.borrow(), &a.sid.b, f));
    let mut asks = Asks::new(ap);
    let l: Vec<Ask> = ask
        .iter()
        .map(|o| asks.add(&mut Entry::clone(&o.x.e), false))
        .collect();
    let found: Option<Found> = match (a.transcript, span) {
        (Some(t), Some(span)) => quotes_found(&t.b, &l, &S(a.sid.clone()), span, &asks),
        _ => None,
    };
    let lost: Vec<usize> = (0..ask.len()).filter(|&k| asks.is_lost(k)).collect();
    let nowhere = match (a.transcript, span) {
        (Some(t), Some(span)) => nowhere(t, &l, &lost, a.sid, span),
        _ => BTreeSet::new(),
    };
    for (k, o) in ask.into_iter().enumerate() {
        let alone = found
            .as_ref()
            .filter(|f| f.res[k] != Some(true) && f.words[k].is_some());
        let (carry, gone) = losing(|| alone.is_some() && !o.x.context && ap.words_carry(&o.x.e));
        if gone || asks.is_lost(k) {
            let f = found.as_ref().filter(|_| nowhere.contains(&k));
            let f = f.filter(|f| f.res[k] == Some(false));
            o.asked = Some(f.map(|_| false));
            o.why = f.and_then(|f| f.why[k]);
            continue;
        }
        let mut v = found.as_ref().and_then(|f| f.res[k]);
        let mut origin = found.as_ref().and_then(|f| f.origins[k]);
        // the words alone are enough for an action that is no gate
        if v != Some(true)
            && carry
            && let Some(w) = found.as_ref().and_then(|f| f.words[k])
        {
            (v, origin) = (Some(true), Some(w));
            o.words = true;
        }
        if o.unsure && v == Some(true) {
            (v, o.words) = (None, false);
        }
        o.asked = Some(v);
        match v {
            Some(true) => {
                o.ok = true;
                o.origin = Some(origin.unwrap_or("unknown"));
            }
            Some(false) => o.why = found.as_ref().and_then(|f| f.why[k]),
            None => {}
        }
    }
}
