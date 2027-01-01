//! past: approvals that are spent (approvals.pm `spent`, `_spent_why`): one that a handoff of the own line
//! holds as used or denied, or that a Superseded mark ends, stays so, under its id and under its words. What
//! is read here only takes a permission away, so neither the files' integrity nor their hashes matter.

use super::Entry;
use super::records::{Forms, Line};
use crate::corelib::rc::RunCtx;
use crate::jsonc::PStr;
use crate::skills::core_calls::ledger_ended;
use crate::skills::perl::{S, fmt, join};
use crate::skills::store::read_doc;
use crate::skills::sutil;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// An approval that is spent. A usable line held before `limit` is an approval of its own.
struct Gone {
    words: S,
    why: &'static str,
    limit: i64,
}

/// What the session's handoffs say of its approvals (approvals::spent).
#[derive(Default)]
pub struct Past {
    /// Ids spent in the own chain.
    ids: HashMap<S, &'static str>,
    gone: Vec<Gone>,
    /// The usable lines by id and by words, action and targets, each with the time of the first handoff
    /// that has it.
    held: HashMap<(S, S), i64>,
    /// The words each id had in the own chain.
    said: BTreeMap<S, BTreeSet<S>>,
}

/// approvals::_given_once_used. A line that holds a character that is not read (mod.rs) does not count as
/// standing: then it is asked again.
fn once_used(x: &Line) -> bool {
    x.e.used && (!x.e.standing || x.text.unread())
}

/// approvals::_words_key: the words of a quote without case, blanks and punctuation; one without words as it is.
fn words_key(quote: &S) -> S {
    let edges = |t: S| t.with_all(r"\A | \z", "", "");
    let t = edges(quote.lc().with_all(r"\s+", "", " "));
    let w = edges(t.with_all(r"(?:[^\w\x{2100}-\x{10ffff}]|_)+", "", " "));
    if w.is_empty() { t } else { w }
}

/// approvals::_own_key: with its id what makes an approval the same one.
fn own_key(e: &Entry) -> S {
    join("\n", [&e.quote, &e.action, &e.targets_text])
}

/// The times of one list of files: of the first that has an id, the words, or a mark that ends an id.
#[derive(Default)]
struct Seen {
    ids: HashMap<S, i64>,
    words: HashMap<S, i64>,
    ended: BTreeMap<S, i64>,
}

fn first(l: &mut HashMap<S, i64>, k: &S, at: i64) {
    let t = l.entry(k.clone()).or_insert(at);
    *t = at.min(*t);
}

/// approvals::spent: `chain`: files of the own chain; `other`: files of the session elsewhere, of which the
/// words alone count. Each is read with the own files before it, 10 at most.
pub fn past(rc: &RunCtx, chain: Vec<PStr>, other: Option<PStr>) -> Past {
    let forms = Forms::of(rc);
    let mut r = Past::default();
    let mut read: HashSet<S> = HashSet::new();
    for (own, paths) in [(true, chain), (false, other.into_iter().collect())] {
        let mut seen = Seen::default();
        let mut said: BTreeMap<S, BTreeSet<S>> = BTreeMap::new();
        let mut gone: Vec<(S, Gone)> = Vec::new();
        for p in paths {
            let mut next = Some(p);
            for _ in 0..10 {
                let Some(p) = next.take() else { break };
                if !read.insert(S(p.clone())) || !sutil::is_file(&p) {
                    break;
                }
                let Some(d) = read_doc(&p) else { break };
                let at = d.epoch.unwrap_or(0);
                let body = S(d.parsed.body.clone());
                for x in forms.section(&body, true) {
                    let k = words_key(&x.e.quote);
                    said.entry(x.e.id.clone()).or_default().insert(k.clone());
                    first(&mut seen.ids, &x.e.id, at);
                    first(&mut seen.words, &k, at);
                    let why = match x.context {
                        true => x.denied.then_some("denied"),
                        false => once_used(&x).then_some("used"),
                    };
                    if let Some(why) = why {
                        let g = Gone {
                            words: k,
                            why,
                            limit: at,
                        };
                        gone.push((x.e.id, g));
                    } else if own && !x.context && at != 0 {
                        // (without a date it is no older line)
                        let t = r.held.entry((x.e.id.clone(), own_key(&x.e))).or_insert(at);
                        *t = at.min(*t);
                    }
                }
                for i in ledger_ended(rc, &body) {
                    let t = seen.ended.entry(S::from(i)).or_insert(at);
                    *t = at.min(*t);
                }
                let before = if d.parsed.is("previous_kind", "foreign") {
                    "own_previous_handoff"
                } else {
                    "previous_handoff"
                };
                next = d.parsed.get(before).cloned();
            }
        }
        for (i, at) in &seen.ended {
            gone.extend(said.get(i).into_iter().flatten().map(|w| {
                let g = Gone {
                    words: w.clone(),
                    why: "ended",
                    limit: *at,
                };
                (i.clone(), g)
            }));
        }
        for (i, g) in &mut gone {
            // the id and the words both stand there for the first time: two answers in one handoff
            let new = |t: Option<&i64>| t.is_some_and(|t| *t >= g.limit);
            if new(seen.ids.get(i)) && new(seen.words.get(&g.words)) {
                g.limit += 1;
            }
        }
        if own {
            r.ids = seen.ended.into_keys().map(|i| (i, "ended")).collect();
            let l = gone.iter().filter(|(_, g)| g.why != "ended");
            r.ids.extend(l.map(|(i, g)| (i.clone(), g.why)));
            r.said = said;
        }
        r.gone.extend(gone.into_iter().map(|x| x.1));
    }
    r
}

impl Past {
    /// approvals::_spent_why: why an approval is spent: its id is; or the words of a spent one are its words,
    /// hold them, or are a part of them from four words on. `ended`: the ids the draft itself ends; `used`: its
    /// used and denied lines, each of which counts when an own handoff held its id or words already.
    pub fn why(&self, e: &Entry, ended: &[String], used: &[&Line]) -> Option<&'static str> {
        if let Some(why) = self.ids.get(&e.id) {
            return Some(why);
        }
        if ended.iter().any(|i| e.id == i.as_str()) {
            return Some("ended");
        }
        let apart = |w: &S| fmt(" {} ", &[w]);
        let k = apart(&words_key(&e.quote));
        let covers = |w: &S| {
            let w = apart(w);
            let blanks = w.0.b.iter().filter(|c| **c == b' ').count();
            w.has(&k) || k.has(&w) && blanks > 4
        };
        // only a line an own handoff held in time, under this id and as it is, is an approval of its own
        let held = self.held.get(&(e.id.clone(), own_key(e)));
        let old = |g: &&Gone| held.is_none_or(|h| *h >= g.limit) && covers(&g.words);
        if let Some(g) = self.gone.iter().find(old) {
            return Some(g.why);
        }
        if held.is_some() {
            return None;
        }
        let ids = ended
            .iter()
            .filter_map(|i| self.said.get(&S::from(i.as_str())));
        if ids.flatten().any(covers) {
            return Some("ended");
        }
        for u in used.iter().filter(|u| u.denied || once_used(u)) {
            let w = words_key(&u.e.quote);
            let known =
                self.said.contains_key(&u.e.id) || self.said.values().any(|l| l.contains(&w));
            if known && covers(&w) {
                return Some(if u.denied { "denied-here" } else { "used-here" });
            }
        }
        None
    }
}
