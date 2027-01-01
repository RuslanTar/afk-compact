//! quotes: the user's own words in a session's transcript (plugin/helper/lib/transcript.pm from `fences`
//! to `_why_near`, without `person_input`, which is corelib/transcript_person.rs): whether each quote of an
//! approval stands in a message the user typed in this session or in an answer of an AskUserQuestion
//! dialog, and the log of those messages. transcript.pm's comments say why each rule is there.
//!
//! What an ask decides for itself (Perl's closures `fits`, `says`, `listed`, `grants`, `hit`) is the trait
//! [`Judge`]; its `i` is the ask's place.
//!
//! A result row that holds a waiting dialog's result twice ends Perl's whole check (it dies); so it does
//! here ([`failed`]).

use super::perl::{Re, S, failed, fmt, holds, join, quote, re, s};
use crate::corelib::transcript_person::{person_input, person_origin, text_parts};
use crate::corelib::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::rc::Rc;

const SHORT_WORDS: usize = 4;
const QUOTE_SCAN_MAX: u64 = 256 * 1024 * 1024;
const ASSISTANT_KEEP: usize = 64 * 1024;
const ASK_TOOL: &str = "AskUserQuestion";
const ASK_KEEP: usize = 256;
const NOTES_ONLY: &str = "(notes only)";
const LOG_MAX: usize = 400;
const LOG_CTX: usize = 16 * 1024;
const ASK_FILLED: [&str; 5] = [
    "answers",
    "annotations",
    "response",
    "followUp",
    "afkTimeoutMs",
];

// ------------------------------------------------------------------ texts

/// transcript::_chars.
pub fn chars(x: &S) -> S {
    S(crate::rx::text(&x.0))
}

/// transcript::_fold.
pub fn fold(x: &S) -> S {
    let mut x = chars(x);
    x.gsub(r"\s+", "", " ");
    x.gsub(r"\A | \z", "", "");
    x
}

/// transcript::_whole.
fn whole(x: &S) -> S {
    fold(x).lc().with(r"[.!\s]+\z", "", "")
}

/// What a line has to do with a code fence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fence {
    No,
    /// An opener or its closer.
    Mark,
    In,
}

/// transcript::fences, for each line.
pub fn fences(l: &[S]) -> Vec<Fence> {
    let mut open: Option<S> = None;
    let mut out = Vec::with_capacity(l.len());
    for x in l {
        let run = x
            .m("$T_FENCE_LINE", "")
            .then(|| x.cap(r"\A[ \t]*(`{3,}|~{3,})", "").map(|c| c.s(1)))
            .flatten();
        out.push(match (&open, run) {
            (Some(o), Some(r))
                if r.0.b[0] == o.0.b[0]
                    && r.size() >= o.size()
                    && x.m(&re(r"\A[ \t]*{}\s*\z", "", &[&quote(&r)]), "") =>
            {
                open = None;
                Fence::Mark
            }
            (Some(_), _) => Fence::In,
            (None, Some(r)) => {
                open = Some(r);
                Fence::Mark
            }
            (None, None) => Fence::No,
        });
    }
    out
}

/// `@ITEM_VERBS`, each form as a whole word.
#[rustfmt::skip]
const ITEM_VERBS: [(&str, &str); 10] = [
    ("force-push", r"(?<![a-z0-9_])force[- ]?push(?:es|ed|ing)?(?![a-z0-9_-])"),
    ("push", r"(?<![a-z0-9_])push(?:es|ed|ing)?(?![a-z0-9_-])"),
    ("merge", r"(?<![a-z0-9_])merg(?:e|es|ed|ing)(?![a-z0-9_-])"),
    ("publish", r"(?<![a-z0-9_])publish(?:es|ed|ing)?(?![a-z0-9_-])"),
    ("deploy", r"(?<![a-z0-9_])deploy(?:s|ed|ing)?(?![a-z0-9_-])"),
    ("rebase", r"(?<![a-z0-9_])rebas(?:e|es|ed|ing)(?![a-z0-9_-])"),
    ("squash", r"(?<![a-z0-9_])squash(?:es|ed|ing)?(?![a-z0-9_-])"),
    ("amend", r"(?<![a-z0-9_])amend(?:s|ed|ing)?(?![a-z0-9_-])"),
    ("delete", r"(?<![a-z0-9_])delet(?:e|es|ed|ing)(?![a-z0-9_-])"),
    ("wipe", r"(?<![a-z0-9_])wip(?:e|es|ed|ing)(?![a-z0-9_-])"),
];

/// transcript::_verbs.
fn verbs(x: &S) -> BTreeSet<&'static str> {
    let t = chars(x).lc();
    let hit = ITEM_VERBS.iter().filter(|(_, p)| t.m(*p, ""));
    let mut v: BTreeSet<_> = hit.map(|(n, _)| *n).collect();
    if v.contains("force-push") {
        v.insert("push");
    }
    v
}

/// transcript::stem.
pub fn stem(w: &S) -> S {
    let mut w = w.lc();
    w.sub(r"(?<=\w\w)(?:ing|ed|es|s|e)\z", "", "");
    w.sub(r"([bdgmnprt])\1\z", "", "$1");
    w.sub(r"(?<=\w)i\z", "", "y");
    w
}

struct List {
    items: BTreeMap<i64, S>,
    fenced: bool,
}

/// transcript::_lists: the numbered lists of a text, and the place of the one that ends it.
fn lists(text: &S) -> (Vec<List>, Option<usize>) {
    let ls = text.lines();
    let fence = fences(&ls);
    let mut out: Vec<List> = Vec::new();
    // the item the next lines belong to, and the indent of the list's first one
    let mut cur: Option<(i64, usize)> = None;
    for (l, f) in ls.iter().zip(fence) {
        if f == Fence::Mark {
            cur = None;
            continue;
        }
        if !l.m(r"\S", "") {
            continue;
        }
        let indent = l.0.b.iter().take_while(|c| matches!(c, b' ' | b'\t'));
        let w: usize = indent.map(|&c| if c == b'\t' { 4 } else { 1 }).sum();
        let item = l.cap("$T_ITEM_RE", "");
        if let Some(c) = item.filter(|_| !cur.is_some_and(|(_, ind)| w > ind)) {
            let n = c.s(1).num();
            let ind = match cur {
                Some((prev, ind)) if n > prev => ind,
                _ => {
                    out.push(List {
                        items: BTreeMap::new(),
                        fenced: f == Fence::In,
                    });
                    w
                }
            };
            cur = Some((n, ind));
            let last = out.last_mut().expect("a list");
            last.items.insert(n, l.clone());
        } else if let Some((n, _)) = cur
            && w > 0
        {
            let last = out.last_mut().and_then(|x| x.items.get_mut(&n));
            let it = last.expect("an item");
            it.add("\n");
            it.push(l);
        } else {
            cur = None;
        }
    }
    let closing = cur.and(out.len().checked_sub(1));
    let closing = closing.filter(|&k| !out[k].fenced);
    (out, closing)
}

/// transcript::_items: the items of that number in an assistant text.
pub fn items(text: &S, n: i64) -> Vec<S> {
    let mut out: Vec<S> = Vec::new();
    let (mut on, mut blank) = (false, false);
    for l in text.lines() {
        let c = l.cap(
            r"\A[ \t|>*_#+-]*(?:Q-)?([0-9]{1,3})(?:\*\*|__)?[ \t]*[.):|\x{b7}\x{2013}\x{2014}]",
            "",
        );
        if let Some(c) = c {
            on = c.s(1).num() == n;
            if on {
                out.push(S::default());
            }
        } else if blank && l.m(r"\A\S", "") {
            on = false;
        }
        blank = !l.m(r"\S", "");
        if on && let Some(x) = out.last_mut() {
            x.push(&l);
            x.add("\n");
        }
    }
    out
}

// ------------------------------------------------------------------ the asks

/// An answer of the user's, as Perl's `grants` gets it. `text`: what it answers; `how`: `item`, `label`,
/// `dialog` or ''; `msg`: the message the words stand in; `num`: the numbered line of it; `at`: its number
/// in the log.
#[derive(Clone, Debug, Default)]
pub struct Given {
    pub words: S,
    pub text: S,
    pub how: &'static str,
    pub msg: Option<S>,
    pub num: Option<i64>,
    pub descs: Vec<S>,
    pub at: usize,
}

/// One quote to look for. `grants`: the judge's `grants` decides instead of `fits` and `says`; `all`: every
/// answer is asked, not the first that fits.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub quote: S,
    pub targets: Vec<S>,
    pub action: S,
    pub both: bool,
    pub verbs: Vec<S>,
    pub grants: bool,
    pub all: bool,
}

pub trait Judge {
    fn fits(&self, i: usize, text: &S) -> bool;
    fn says(&self, i: usize, quote: &S) -> &'static str;
    fn listed(&self, i: usize, words: &S, text: &S) -> bool;
    fn grants(&self, i: usize, g: Given) -> bool;
    /// The number of an answer that counts for the ask.
    fn hit(&self, i: usize, at: usize);
    /// The ask's words stand in an answer that is not read ([`S::unread`]), or that answers such a text.
    fn unread(&self, i: usize);
}

struct Quote {
    quote: S,
    short: bool,
    ids: Vec<Rc<Re>>,
    re: Rc<Re>,
    whole: S,
    qnum: Option<i64>,
    wbody: S,
    says: &'static str,
    averbs: BTreeSet<&'static str>,
}

impl Quote {
    fn new(i: usize, a: &Ask, j: &dyn Judge) -> Quote {
        let q = fold(&a.quote);
        let mut ids = Vec::new();
        for t in &a.targets {
            let mut id = chars(t);
            id.sub(r"\s+@\s.*\z", "s", "");
            id.gsub(r"\A\s+|\s+\z", "", "");
            if id.is_empty() {
                continue;
            }
            let last = id.cap(r"(\S+)\z", "").map(|c| c.s(1));
            let last = last.filter(|l| *l != id && l.len() >= 2);
            ids.push(id);
            ids.extend(last);
        }
        let pick = |on: bool, p: &str| s(if on { p } else { "" });
        // whole tokens: `MR !1` is not in `MR !12`, nor `feat/x` in `feat/x-old`
        let ids = ids.iter().map(|id| {
            let pre = pick(id.m(r"\A\w", ""), r"(?<![\w-])");
            let post = pick(id.m(r"\w\z", ""), r"(?![\w-]|[.\/][\w-])");
            re("{}{}{}", "", &[&pre, &quote(id), &post])
        });
        let ids = ids.collect();
        let pre = pick(q.m(r"\A\w", ""), r"(?<!\w)");
        let post = pick(q.m(r"\w\z", ""), r"(?!\w)");
        let (qnum, body) = match q.cap("$T_ITEM_RE", "") {
            Some(c) => (Some(c.s(1).num()), c.s(2)),
            None => (None, q.clone()),
        };
        Quote {
            short: q.fields(b' ').len() < SHORT_WORDS,
            ids,
            re: re("{}{}{}", "", &[&pre, &quote(&q), &post]),
            whole: whole(&q),
            qnum,
            wbody: whole(&body),
            says: if a.both { j.says(i, &a.quote) } else { "" },
            averbs: verbs(&a.action),
            quote: q,
        }
    }

    fn names(&self, t: &S) -> bool {
        self.ids.iter().any(|r| t.m(r, ""))
    }

    fn stands(&self, folded: &S) -> bool {
        folded.m(&self.re, "")
    }
}

/// transcript::_matching_item.
fn matching_item(msg: &S, q: &Quote, asst: &S) -> bool {
    let lines = msg.lines();
    let refuses = |l: &S| !l.m("$T_ITEM_RE", "") && fold(l).m("$T_ITEM_NO", "");
    if lines.iter().any(refuses) {
        return false;
    }
    let mut ctx: Option<(bool, Vec<i64>)> = None;
    for l in &lines {
        let Some(c) = l.cap("$T_ITEM_RE", "") else {
            continue;
        };
        let (n, body) = (c.s(1).num(), c.s(2));
        if whole(&body) != q.wbody || q.qnum.is_some_and(|k| k != n) {
            continue;
        }
        let fl = fold(&body);
        if fl.m("$T_ITEM_NO", "") || fl.m(r"[?\x{ff1f}]\s*\z", "") {
            continue;
        }
        let (veto, named) = ctx.get_or_insert_with(|| {
            let (all, closing) = lists(asst);
            let mut every = all.iter().flat_map(|x| x.items.values());
            let veto = every.any(|x| q.names(x));
            let named = closing.map(|k| {
                let l = all[k].items.iter().filter(|(_, x)| q.names(x));
                l.map(|(n, _)| *n).collect()
            });
            (veto, named.unwrap_or_default())
        });
        if *veto {
            if **named == [n] {
                return true;
            }
            continue;
        }
        if q.names(&fl) || !verbs(&fl).is_disjoint(&q.averbs) {
            return true;
        }
    }
    false
}

/// transcript::_whole_or_item.
fn whole_or_item(t: &S, q: &Quote) -> bool {
    if whole(t) == q.whole {
        return true;
    }
    if q.wbody.is_empty() {
        return false;
    }
    let body = |l: &S| l.cap("$T_ITEM_RE", "").map(|c| whole(&c.s(2)));
    t.lines().iter().any(|l| body(l).as_ref() == Some(&q.wbody))
}

// ------------------------------------------------------------------ rows

pub fn hash(v: Option<&Val>) -> Option<&Val> {
    v.filter(|v| util::is_hash(v))
}

/// The value when it is defined and no reference.
pub fn plain(v: Option<&Val>) -> Option<S> {
    v.and_then(util::plain).map(S)
}

/// `($v // '') eq $word`.
pub fn is(v: Option<&Val>, word: &str) -> bool {
    v.and_then(util::scalar).is_some_and(|p| util::is(&p, word))
}

fn on(v: &Val, key: &str) -> bool {
    util::truthy(v.get(key))
}

fn defined(v: Option<&Val>) -> Option<&Val> {
    v.filter(|v| !matches!(v, Val::Null))
}

/// The items of a row's message, when they are a list.
pub fn content(j: &Val) -> &[Val] {
    match hash(j.get("message")).and_then(|m| m.get("content")) {
        Some(Val::Arr(l)) => l,
        _ => &[],
    }
}

/// The objects of that `type`.
pub fn blocks<'a>(l: &'a [Val], kind: &str) -> Vec<&'a Val> {
    let hit = |x: &&Val| util::is_hash(x) && is(x.get("type"), kind);
    l.iter().filter(hit).collect()
}

/// A plain text, or `$_->{text} // ''` of each text part, joined with a line break.
pub fn text_of(c: Option<&Val>) -> S {
    let l = text_parts(c).into_iter().map(|v| match v {
        Val::Null => S::default(),
        v => S(crate::secrets::name_of(v)),
    });
    join("\n", &l.collect::<Vec<_>>())
}

/// transcript::_row_text.
fn row_text(j: &Val) -> S {
    text_of(hash(j.get("message")).and_then(|m| m.get("content")))
}

/// transcript::_row_epoch.
pub fn row_epoch(j: &Val) -> Option<f64> {
    let ts = plain(j.get("timestamp"))?;
    crate::timefmt::parse_iso(&String::from_utf8_lossy(&ts.0.key_form()))
}

/// The row names no other session (`sessionId`).
fn same_session(j: &Val, sid: &S) -> bool {
    let id = j.get("sessionId");
    id.is_none() || plain(id).is_some_and(|x| x == *sid)
}

/// transcript::_own_row.
fn own_row(j: &Val, sid: &S, since: f64) -> bool {
    util::is_hash(j)
        && j.get("forkedFrom").is_none()
        && same_session(j, sid)
        && row_epoch(j).is_some_and(|e| e >= since)
}

/// transcript::_session_start_row.
fn session_start_row(j: &Val) -> bool {
    is(j.get("type"), "attachment")
        && !on(j, "isSidechain")
        && hash(j.get("attachment")).is_some_and(|a| is(a.get("hookEvent"), "SessionStart"))
}

/// transcript::_own_user_row.
fn own_user_row(j: &Val, sid: &S, since: f64) -> bool {
    let not = [
        "isMeta",
        "isCompactSummary",
        "isSidechain",
        "isVisibleInTranscriptOnly",
    ];
    is(j.get("type"), "user") && !not.iter().any(|k| on(j, k)) && own_row(j, sid, since)
}

/// transcript::_own_prompt_row.
fn own_prompt_row(j: &Val, sid: &S, since: f64) -> bool {
    if is(j.get("type"), "user") {
        return own_user_row(j, sid, since);
    }
    is(j.get("type"), "attachment")
        && !on(j, "isSidechain")
        && hash(j.get("attachment")).is_some_and(|a| is(a.get("type"), "queued_command"))
        && own_row(j, sid, since)
}

/// transcript::_why_of.
fn why_of(j: &Val, sid: &S, start: f64, since: f64) -> Option<&'static str> {
    if !util::is_hash(j) {
        return None;
    }
    if j.get("forkedFrom").is_some() || !same_session(j, sid) {
        return Some("copy");
    }
    match row_epoch(j)? {
        e if e < start => Some("copy"),
        e if e < since => Some("claim"),
        _ => None,
    }
}

// ------------------------------------------------------------------ dialogs

struct Question {
    key: S,
    text: S,
    multi: bool,
    labels: BTreeSet<S>,
    header: S,
    desc: BTreeMap<S, S>,
}

struct Dialog {
    uuid: Option<S>,
    qs: Vec<Question>,
    /// Which part asked it: `copy` or `claim`; None for this session's own.
    why: Option<&'static str>,
}

/// The dialogs that wait for their answer, by the call's id.
#[derive(Default)]
struct Dialogs {
    by_id: HashMap<S, Dialog>,
    order: Vec<S>,
}

impl Dialogs {
    fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    fn any_in(&self, line: &[u8]) -> bool {
        self.by_id.keys().any(|k| holds(line, &k.0.b))
    }

    /// transcript::_dialogs_asked.
    fn asked(&mut self, j: &Val) {
        let content = hash(j.get("message")).and_then(|m| m.get("content"));
        let Some(Val::Arr(l)) = content else {
            return;
        };
        for it in blocks(l, "tool_use") {
            if !is(it.get("name"), ASK_TOOL) {
                continue;
            }
            let Some(id) = plain(it.get("id")).filter(|i| !i.is_empty()) else {
                continue;
            };
            let input = hash(it.get("input"));
            if input.is_some_and(|h| ASK_FILLED.iter().any(|k| h.get(k).is_some())) {
                self.by_id.remove(&id);
                continue;
            }
            let Some(Val::Arr(l)) = input.and_then(|h| h.get("questions")) else {
                continue;
            };
            let qs: Vec<Question> = l.iter().filter_map(question).collect();
            if qs.is_empty() {
                continue;
            }
            if !self.by_id.contains_key(&id) {
                self.order.push(id.clone());
            }
            let uuid = plain(j.get("uuid"));
            let why = None;
            self.by_id.insert(id, Dialog { uuid, qs, why });
        }
        while self.order.len() > ASK_KEEP {
            self.by_id.remove(&self.order.remove(0));
        }
    }

    /// The `why` Perl sets on every known dialog that a copied assistant row names.
    fn mark(&mut self, j: &Val, why: &'static str) {
        for it in content(j).iter().filter(|x| util::is_hash(x)) {
            let known = plain(it.get("id")).and_then(|id| self.by_id.get_mut(&id));
            if let Some(d) = known {
                d.why = Some(why);
            }
        }
    }

    /// transcript::_drop_reused.
    fn drop_reused(&mut self, j: &Val) {
        for it in blocks(content(j), "tool_use") {
            if !is(it.get("name"), ASK_TOOL)
                && let Some(id) = plain(it.get("id"))
            {
                self.by_id.remove(&id);
            }
        }
    }

    /// The first of the row's results that answers a known dialog: that dialog's `why`.
    fn why_of_answered(&self, j: &Val) -> Option<&'static str> {
        let l = content(j).iter().filter(|x| util::is_hash(x));
        let mut l = l.filter_map(|r| self.by_id.get(&plain(r.get("tool_use_id"))?));
        l.next()?.why
    }

    /// transcript::_dialog_answers. `pasted` gets the answers of a dialog one of which was pasted.
    fn answers(&mut self, j: &Val, pasted: &mut Vec<Answer>) -> Vec<Answer> {
        let none = Vec::new;
        let tr = blocks(content(j), "tool_result");
        let ids: Vec<S> = tr
            .iter()
            .filter_map(|r| plain(r.get("tool_use_id")))
            .collect();
        let twice = |(i, id): (usize, &S)| self.by_id.contains_key(id) && ids[..i].contains(id);
        if ids.iter().enumerate().any(twice) {
            failed("a dialog with two results in one row");
        }
        let ds: Vec<Dialog> = ids.iter().filter_map(|id| self.by_id.remove(id)).collect();
        // the structured record belongs to the row, so it names one result only
        let ([r], [d]) = (&tr[..], &ds[..]) else {
            return none();
        };
        if on(r, "is_error") {
            return none();
        }
        if let Some(v) = defined(j.get("sourceToolAssistantUUID")) {
            let same = |x: S| d.uuid.as_ref().is_none_or(|u| *u == x);
            if !util::plain(v).map(S).is_some_and(same) {
                return none();
            }
        }
        // who answered: only the user, not a hook, a rule or a classifier
        if let Some(pd) = j.get("permissionDecision") {
            let by = plain(hash(Some(pd)).and_then(|p| p.get("source")));
            if !by.is_some_and(|b| b == "user_temporary" || b == "user_permanent") {
                return none();
            }
            let decision = defined(pd.get("decision"));
            if decision.is_some() && !is(decision, "accept") {
                return none();
            }
        }
        let Some(u) = hash(j.get("toolUseResult")) else {
            return none();
        };
        let Some(given) = hash(u.get("answers")) else {
            return none();
        };
        if on(u, "afkTimeoutMs") || on(u, "followUp") {
            return none();
        }
        let shown = chars(&text_of(r.get("content")));
        let notes = hash(u.get("annotations"));
        let mut out = Vec::new();
        for q in &d.qs {
            let note = notes.and_then(|n| at(n, &q.key));
            q.answers(at(given, &q.key), note, &shown, &mut out);
        }
        let resp = plain(u.get("response"))
            .map(|x| chars(&x))
            .unwrap_or_default();
        if resp.m(r"\S", "") && shown.has(&resp) {
            let texts: Vec<&S> = d.qs.iter().map(|q| &q.text).collect();
            out.push(Answer {
                ctx: join("\n", texts),
                kind: "response",
                ..Answer::of(resp)
            });
        }
        if out.iter().any(|a| a.text.m("$T_PASTED", "")) {
            pasted.append(&mut out);
        }
        out
    }
}

/// `$h->{$key}` for a key that need not be ASCII; None for a null too.
fn at<'a>(h: &'a Val, key: &S) -> Option<&'a Val> {
    match h {
        Val::Map(m) | Val::Obj(m) => {
            let hit = m.iter().rev().find(|(k, _)| util::eq(k, &key.0));
            defined(hit.map(|(_, v)| v))
        }
        _ => None,
    }
}

/// One question of a dialog's call.
fn question(q: &Val) -> Option<Question> {
    let key = plain(hash(Some(q))?.get("question")).filter(|k| !k.is_empty())?;
    let ops: &[Val] = match q.get("options") {
        Some(Val::Arr(l)) => l,
        _ => &[],
    };
    let op = |o: &Val| {
        let label = chars(&plain(o.get("label"))?);
        Some((label, plain(o.get("description")).map(|d| chars(&d))))
    };
    let ops = ops.iter().filter(|o| util::is_hash(o));
    let ops: Vec<(S, Option<S>)> = ops.filter_map(op).collect();
    Some(Question {
        text: chars(&key),
        key,
        multi: on(q, "multiSelect"),
        header: plain(q.get("header"))
            .map(|h| chars(&h))
            .unwrap_or_default(),
        labels: ops.iter().map(|o| o.0.clone()).collect(),
        desc: ops.into_iter().filter_map(|(l, d)| Some((l, d?))).collect(),
    })
}

/// One answer of the user's in a dialog. `ctx`: the question; `whole`: the header, the question and the
/// picked options' descriptions; `descs`: those descriptions.
#[derive(Clone, Debug, Default)]
struct Answer {
    text: S,
    ctx: S,
    kind: &'static str,
    note: Option<S>,
    descs: Vec<S>,
    whole: Option<S>,
}

impl Answer {
    fn of(text: S) -> Answer {
        Answer {
            text,
            ..Answer::default()
        }
    }

    /// `label` for a picked option, else `dialog`.
    fn how(&self) -> &'static str {
        if matches!(self.kind, "label" | "multi") {
            "label"
        } else {
            "dialog"
        }
    }

    /// `$d->{whole} // $d->{ctx}`.
    fn asked(&self) -> &S {
        self.whole.as_ref().unwrap_or(&self.ctx)
    }
}

impl Question {
    fn answers(&self, v: Option<&Val>, note: Option<&Val>, shown: &S, out: &mut Vec<Answer>) {
        let head = fmt("\"{}\"=", &[&self.text]);
        let one = |text: &S, kind: &'static str| Answer {
            kind,
            ..Answer::of(text.clone())
        };
        let free = |x: &S| !self.labels.contains(x);
        let kind = |x: &S| if free(x) { "free" } else { "label" };
        let n = plain(hash(note).and_then(|n| n.get("notes")));
        let n = n.map(|n| chars(&n)).unwrap_or_default();
        let noted = n.m(r"\S", "") && shown.has(&fmt(" notes: {}", &[&n]));
        let mut mine: Vec<Answer> = Vec::new();
        if let Some(Val::Arr(l)) = v {
            let vals = l.iter().filter_map(|x| plain(Some(x)));
            let vals = vals.filter(|x| !x.is_empty()).map(|x| chars(&x));
            let vals: Vec<S> = vals.collect();
            let all = !vals.is_empty() && vals.len() == l.len();
            if all && shown.has(&fmt("{}\"", &[&head])) && vals.iter().all(|x| shown.has(x)) {
                mine.extend(vals.iter().map(|x| one(x, kind(x))));
                if vals.len() > 1 {
                    mine.push(one(&join(", ", &vals), "multi"));
                }
            }
        } else {
            let x = plain(v).filter(|x| !x.is_empty() && *x != NOTES_ONLY);
            let x = x.map(|x| chars(&x));
            if let Some(x) = x.filter(|x| shown.has(&fmt("{}\"{}\"", &[&head, x]))) {
                let l = if self.multi {
                    picked_labels(&x, &self.labels)
                } else {
                    Vec::new()
                };
                let several = l.len() > 1;
                let joined = free(&x) && several;
                mine.push(one(&x, if joined { "multi" } else { kind(&x) }));
                if several {
                    mine.extend(l.iter().map(|x| one(x, "label")));
                }
            }
        }
        if noted {
            mine.push(one(&n, "notes"));
        }
        for mut m in mine {
            m.ctx = self.text.clone();
            m.note = noted.then(|| n.clone());
            let picks = match m.kind {
                "label" => vec![m.text.clone()],
                "multi" => {
                    let l = m.text.split(", ", "").into_iter();
                    l.filter(|x| !free(x)).collect()
                }
                _ => Vec::new(),
            };
            let descs = picks.iter().filter_map(|p| self.desc.get(p).cloned());
            m.descs = descs.collect();
            let parts = [&self.header, &self.text].into_iter().chain(&m.descs);
            m.whole = Some(join("\n", parts.filter(|x| x.m(r"\S", ""))));
            out.push(m);
        }
    }
}

/// transcript::_picked_labels: the labels of a multiSelect answer; none unless every part is one.
fn picked_labels(x: &S, labels: &BTreeSet<S>) -> Vec<S> {
    let mut out = Vec::new();
    let mut rest = x.clone();
    loop {
        let quoted = rest.cap(r#"\A("(?:[^"\\]|\\.)*")"#, "s");
        let (item, end) = match quoted.map(|c| (c.s(1), c.end())) {
            Some((q, end)) => {
                let v = jsonc::decode_str(&q.0).ok();
                match plain(v.as_ref()) {
                    Some(p) => (chars(&p), end),
                    None => return Vec::new(),
                }
            }
            None => match rest.cap(r"\A(.*?)(?=, |\z)", "s") {
                Some(c) => (c.s(1), c.end()),
                None => return Vec::new(),
            },
        };
        out.push(item);
        rest = rest.rest(end);
        if rest.is_empty() {
            break;
        }
        if !rest.sub(r"\A, ", "", "") {
            return Vec::new();
        }
    }
    if out.iter().all(|l| labels.contains(l)) {
        out
    } else {
        Vec::new()
    }
}

// ------------------------------------------------------------------ the scan

/// From when a row of the transcript can be the session's own (transcript.pm "Own rows only", "Coarse
/// start"). `until` is Some for a coarse start; `start`: the session's own start when `since` is a
/// successor's claim.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub since: f64,
    pub until: Option<f64>,
    pub start: Option<f64>,
}

/// A message the user typed in this session or an answer in a dialog, by its number. `ctx`: the text before
/// it, or the dialog's question.
#[derive(Clone, Debug)]
pub struct LogRow {
    pub n: usize,
    pub ts: Option<f64>,
    pub text: S,
    pub ctx: S,
    pub how: &'static str,
    pub note: Option<S>,
    pub descs: Vec<S>,
}

impl LogRow {
    /// Whether a text of it is not read ([`S::unread`]).
    pub fn unread(&self) -> bool {
        let l = [&self.text, &self.ctx].into_iter();
        l.chain(&self.note).chain(&self.descs).any(S::unread)
    }
}

/// For each ask: whether its quote was found (None: not in the part of a longer file that was read), the
/// class word of the row it was found in, and that of a row that holds its words alone.
#[derive(Debug, Default)]
pub struct Found {
    pub res: Vec<Option<bool>>,
    pub origins: Vec<Option<&'static str>>,
    pub words: Vec<Option<&'static str>>,
    /// For a quote that is not found: `copy`, `claim` or `pasted` when its words are only in a row that does
    /// not count for that reason.
    pub why: Vec<Option<&'static str>>,
    pub log: Vec<LogRow>,
}

struct Scan<'a> {
    asks: &'a [Ask],
    j: &'a dyn Judge,
    q: Vec<Quote>,
    found: Vec<bool>,
    origins: Vec<Option<&'static str>>,
    words: Vec<Option<&'static str>>,
    veto: Vec<bool>,
    /// Why a quote found nowhere else does not count: `copy`, `claim` or `pasted`.
    near: Vec<Option<&'static str>>,
    log: Vec<LogRow>,
    at: usize,
}

impl Scan<'_> {
    /// transcript::_log.
    fn note(&mut self, j: &Val, row: LogRow) {
        self.at += 1;
        let long = row.ctx.len() > LOG_CTX;
        self.log.push(LogRow {
            n: self.at,
            ts: row_epoch(j),
            ctx: if long { row.ctx.tail(LOG_CTX) } else { row.ctx },
            ..row
        });
        if self.log.len() > LOG_MAX {
            self.log.remove(0);
        }
    }

    /// Not as in Perl: an answer that is not read, or what it answers, counts for no ask, and each ask whose words
    /// stand in it is told. (The log keeps it.)
    fn unread<'t>(&self, t: &S, all: impl IntoIterator<Item = &'t S>) -> bool {
        if !t.unread() && !all.into_iter().any(S::unread) {
            return false;
        }
        let ft = fold(t);
        for (i, q) in self.q.iter().enumerate() {
            let stands = if q.short {
                whole_or_item(t, q)
            } else {
                q.stands(&ft)
            };
            if stands && self.open(i) {
                self.j.unread(i);
            }
        }
        true
    }

    /// Whether the ask still looks for its quote.
    fn open(&self, i: usize) -> bool {
        !(self.found[i] && !self.asks[i].all) && !self.q[i].quote.is_empty()
    }

    fn words_found(&mut self, i: usize, kind: &'static str) {
        self.words[i].get_or_insert(kind);
        self.j.hit(i, self.at);
    }

    fn take(&mut self, i: usize, kind: &'static str) {
        self.found[i] = true;
        self.j.hit(i, self.at);
        self.origins[i] = Some(kind);
    }

    fn give(&self, i: usize, g: Given) -> bool {
        self.j.grants(i, Given { at: self.at, ..g })
    }

    /// transcript::_why_near; `cat`: the reason.
    fn why_near(&mut self, cat: &'static str, t: &S, ctx: &S) {
        let pasted = cat == "pasted";
        let ft = fold(t);
        for i in 0..self.q.len() {
            let q = &self.q[i];
            if self.found[i] || self.near[i].is_some() || q.quote.is_empty() {
                continue;
            }
            let holds = if !q.short {
                q.stands(&ft)
            } else if pasted {
                ft.has(&fmt("\"{}\"", &[&q.quote]))
            } else {
                q.names(ctx) && whole_or_item(t, q)
            };
            self.near[i] = holds.then_some(cat);
        }
    }

    /// transcript::_answers.
    fn answers(&self, i: usize, d: &Answer) -> bool {
        let how = d.how();
        let note = d.note.as_ref().filter(|_| how == "label");
        let parts = std::iter::once(&d.text).chain(note);
        let msg = join("\n", parts.filter(|x| x.m(r"\S", "")));
        self.give(
            i,
            Given {
                words: d.text.clone(),
                text: d.ctx.clone(),
                how,
                msg: Some(msg),
                descs: d.descs.clone(),
                ..Given::default()
            },
        )
    }

    /// transcript::_approves. `item`: the message and the number of the line in it.
    fn approves(
        &self,
        i: usize,
        words: &S,
        text: &S,
        how: &'static str,
        item: Option<(&S, i64)>,
    ) -> bool {
        if self.asks[i].grants {
            let g = Given {
                words: words.clone(),
                text: text.clone(),
                how,
                msg: Some(item.map_or(words, |x| x.0).clone()),
                num: item.map(|x| x.1),
                ..Given::default()
            };
            return self.give(i, g);
        }
        let yes = if how == "label" {
            !fold(words).m("$T_ITEM_NO", "")
        } else {
            self.agrees(i, words)
        };
        let picked = matches!(how, "label" | "dialog");
        yes && if picked {
            self.j.fits(i, &fmt("{}\n{}", &[text, words]))
        } else {
            self.j.fits(i, text)
        }
    }

    /// transcript::_agrees.
    fn agrees(&self, i: usize, t: &S) -> bool {
        if fold(t).m(r"$T_ITEM_NO|[?\x{ff1f}]\s*\z", "") {
            return false;
        }
        let asked = |w: &S| self.asks[i].verbs.contains(&stem(w));
        whole(t).m("$T_ASSENT", "") || t.firsts("([A-Za-z]+)", "").iter().any(asked)
    }

    /// transcript::_words_item.
    fn words_item(&self, i: usize, msg: &S, asst: &S) -> bool {
        let q = &self.q[i];
        let lines = msg.lines();
        let refuses =
            |l: &S| fold(l).m("$T_ITEM_NO", "") && !(q.qnum.is_some() && l.m("$T_ITEM_RE", ""));
        if lines.iter().any(refuses) {
            return false;
        }
        lines.iter().any(|l| {
            let Some(c) = l.cap("$T_ITEM_RE", "") else {
                return false;
            };
            let (n, body) = (c.s(1).num(), c.s(2));
            let fits = |x: &&S| self.approves(i, &body, x, "item", Some((msg, n)));
            // every item of the number is asked: the judge keeps the last that fits
            whole(&body) == q.wbody
                && !q.qnum.is_some_and(|k| k != n)
                && items(asst, n).iter().filter(fits).count() > 0
        })
    }

    /// transcript::_long_fits. `msg`: the message, for the ask's `grants`.
    fn long_fits(&self, i: usize, text: &S, msg: Option<&S>) -> bool {
        let (a, q) = (&self.asks[i], &self.q[i]);
        if a.grants {
            let g = Given {
                words: q.quote.clone(),
                text: text.clone(),
                msg: msg.cloned(),
                ..Given::default()
            };
            return self.give(i, g);
        }
        !a.both || q.says == "act" || q.says == "open" && self.j.fits(i, text)
    }

    /// One answer of an own dialog, held against every ask.
    fn dialog(&mut self, j: &Val, d: &Answer) {
        self.note(
            j,
            LogRow {
                n: 0,
                ts: None,
                text: d.text.clone(),
                ctx: d.ctx.clone(),
                how: d.how(),
                note: d.note.clone(),
                descs: d.descs.clone(),
            },
        );
        let beside = [&d.ctx, d.asked()].into_iter().chain(&d.note);
        if self.unread(&d.text, beside.chain(&d.descs)) {
            return;
        }
        let ft = fold(&d.text);
        let fw = whole(&d.text);
        for i in 0..self.q.len() {
            let (q, a) = (&self.q[i], &self.asks[i]);
            let stands = if q.short {
                fw == q.whole
            } else {
                q.stands(&ft)
            };
            if !self.open(i) || !stands || self.j.listed(i, &d.text, &d.ctx) {
                continue;
            }
            if q.short {
                let named = q.names(&d.ctx);
                let ok = if named && !a.both {
                    true
                } else if a.grants {
                    self.answers(i, d)
                } else {
                    self.approves(i, &d.text, d.asked(), d.how(), None)
                };
                if !named || !ok {
                    if ok {
                        self.words_found(i, "dialog");
                    }
                    continue;
                }
            } else {
                let ok = if a.grants {
                    self.answers(i, d)
                } else {
                    self.long_fits(i, &fmt("{}\n{}", &[d.asked(), &d.text]), None)
                };
                if !ok {
                    continue;
                }
            }
            self.take(i, "dialog");
        }
    }

    /// One typed message, held against every ask; `asst`: the assistant's text before it.
    fn typed(&mut self, kind: &'static str, t: &S, asst: &S) {
        if self.unread(t, [asst]) {
            return;
        }
        let ft = fold(t);
        let fw = whole(t);
        let numbered = ft.m("$T_ITEM_RE", "");
        for i in 0..self.q.len() {
            if !self.open(i) {
                continue;
            }
            let q = &self.q[i];
            if !q.short {
                if q.stands(&ft) && self.long_fits(i, asst, Some(t)) && !self.j.listed(i, t, asst) {
                    self.take(i, kind);
                }
                continue;
            }
            let plain = !numbered && q.qnum.is_none();
            let named = q.names(asst);
            let ok = if named && !self.asks[i].both {
                true
            } else if !asst.m(r"\S", "") {
                false
            } else if plain {
                fw == q.whole && self.approves(i, t, asst, "", None)
            } else {
                !q.wbody.is_empty() && self.words_item(i, t, asst)
            };
            let ok = ok && !self.j.listed(i, t, asst);
            if !named || !ok {
                if ok {
                    self.words_found(i, kind);
                }
                continue;
            }
            // the whole message when neither it nor the quote is numbered, else one whole numbered
            // line of it that answers the matching item
            if plain {
                if fw != q.whole {
                    continue;
                }
            } else if q.wbody.is_empty() || !matching_item(t, q, asst) {
                if whole_or_item(t, q) {
                    self.veto[i] = true;
                }
                continue;
            }
            self.take(i, kind);
        }
    }
}

/// `$text .= "\n" . _chars(_row_text($j))`, the last [`ASSISTANT_KEEP`] characters of it.
fn grow(text: &mut S, j: &Val) {
    text.add("\n");
    text.push(&chars(&row_text(j)));
    if text.len() > ASSISTANT_KEEP {
        *text = text.tail(ASSISTANT_KEEP);
    }
}

/// The lines of a file, one at a time.
struct Rows {
    f: BufReader<std::fs::File>,
    line: Vec<u8>,
}

impl Rows {
    fn next(&mut self) -> bool {
        self.line.clear();
        match self.f.read_until(b'\n', &mut self.line) {
            Ok(n) => n > 0,
            Err(e) => {
                failed(&format!("the transcript: {e}"));
                false
            }
        }
    }
}

/// transcript::quotes_found; None: the transcript cannot be read, or nothing can be shown to be the
/// session's own.
pub fn quotes_found(
    path: &[u8],
    asks: &[Ask],
    sid: &S,
    span: Span,
    judge: &dyn Judge,
) -> Option<Found> {
    let p = fs::path(path);
    if !p.is_file() || sid.is_empty() {
        return None;
    }
    let coarse = span.until.is_some();
    let since = span.since;
    let until = span.until.unwrap_or(since);
    // Perl takes digits alone for a time, so none before 1970
    if since < 0.0 || coarse && until <= since {
        return None;
    }
    let mut file = std::fs::File::open(&p).ok()?;
    let start = span.start.filter(|s| *s < since).unwrap_or(since);
    let q = asks
        .iter()
        .enumerate()
        .map(|(i, a)| Quote::new(i, a, judge));
    let q: Vec<Quote> = q.collect();
    let n = q.len();
    let need_asst = q.iter().zip(asks).any(|(q, a)| q.short || a.both);
    let mut c = Scan {
        asks,
        j: judge,
        found: vec![false; n],
        origins: vec![None; n],
        words: vec![None; n],
        veto: vec![false; n],
        near: vec![None; n],
        log: Vec::new(),
        at: 0,
        q,
    };
    let size = file.metadata().map_or(0, |m| m.len());
    let partial = size > QUOTE_SCAN_MAX;
    if partial {
        file.seek(SeekFrom::Start(size - QUOTE_SCAN_MAX)).ok()?;
    }
    let mut rows = Rows {
        f: BufReader::with_capacity(1 << 16, file),
        line: Vec::new(),
    };
    if partial {
        rows.next();
    }
    let (mut asst, mut any_asst) = (S::default(), S::default());
    let (mut asked, mut xasked) = (Dialogs::default(), Dialogs::default());
    let (mut window, mut anchored) = (coarse && !partial, false);
    let empty = S::default();
    while rows.next() {
        let line = &rows.line;
        let has = |x: &str| holds(line, x.as_bytes());
        let decode = || jsonc::decode(line).ok();
        let mut row: Option<Val> = None;
        let mut early = false;
        if window {
            row = decode();
            if let Some(j) = &row
                && let Some(e) = row_epoch(j)
            {
                if e >= until {
                    window = false;
                } else if e < since {
                    anchored = false;
                } else if session_start_row(j) {
                    anchored = true;
                } else {
                    early = anchored;
                }
            }
        }
        let known = || asked.any_in(line) || xasked.any_in(line);
        if has("\"assistant\"") && (need_asst || has(ASK_TOOL) || has("\"tool_use\"") && known()) {
            row = decode();
            let main = |j: &&Val| util::is_hash(j) && is(j.get("type"), "assistant");
            if let Some(j) = row.as_ref().filter(main) {
                asked.drop_reused(j);
                xasked.drop_reused(j);
                if on(j, "isSidechain") {
                    continue;
                }
                if need_asst {
                    grow(&mut any_asst, j);
                }
                if own_row(j, sid, until) {
                    if need_asst {
                        grow(&mut asst, j);
                    }
                    asked.asked(j);
                } else if let Some(w) = why_of(j, sid, start, since) {
                    xasked.asked(j);
                    xasked.mark(j, w);
                }
                continue;
            }
        }
        if !has("\"user\"") && !has("\"queued_command\"") {
            continue;
        }
        let result = has("\"tool_use_id\"");
        // a tool result: only the user's answer in a dialog counts
        if result && asked.is_empty() && xasked.is_empty() {
            continue;
        }
        let Some(j) = row.or_else(decode).filter(util::is_hash) else {
            continue;
        };
        if result {
            let mut pasted = Vec::new();
            if !own_user_row(&j, sid, until) {
                let not = ["isMeta", "isCompactSummary", "isSidechain"];
                if !xasked.is_empty()
                    && let Some(cat) = why_of(&j, sid, start, since)
                    && is(j.get("type"), "user")
                    && !not.iter().any(|k| on(&j, k))
                    && person_origin(&j, None).is_some()
                {
                    for a in xasked.answers(&j, &mut pasted) {
                        c.why_near(cat, &a.text, &a.ctx);
                    }
                }
                continue;
            }
            if person_origin(&j, None).is_none() {
                continue;
            }
            // an own answer to a dialog asked in a copied part never counts
            if !xasked.is_empty() {
                let copy = xasked.why_of_answered(&j) == Some("copy");
                let l = xasked.answers(&j, &mut pasted);
                for a in l.iter().filter(|_| copy) {
                    c.why_near("copy", &a.text, &a.ctx);
                }
                for a in pasted.drain(..) {
                    c.why_near("pasted", &a.text, &empty);
                }
            }
            if asked.is_empty() {
                continue;
            }
            let l = asked.answers(&j, &mut pasted);
            for a in &pasted {
                c.why_near("pasted", &a.text, &empty);
            }
            for a in &l {
                c.dialog(&j, a);
            }
            continue;
        }
        if !own_prompt_row(&j, sid, until) && !(early && own_user_row(&j, sid, since)) {
            if let Some(cat) = why_of(&j, sid, start, since)
                && let Some(p) = person_input(&j)
            {
                c.why_near(cat, &S(p.text), &any_asst);
                any_asst = S::default();
            }
            continue;
        }
        let Some(p) = person_input(&j) else {
            continue;
        };
        any_asst = S::default();
        let t = S(p.text);
        if t.m("$T_PASTED", "") {
            c.why_near("pasted", &t, &empty);
            asst = S::default();
            continue;
        }
        c.note(
            &j,
            LogRow {
                n: 0,
                ts: None,
                text: t.clone(),
                ctx: asst.clone(),
                how: "",
                note: None,
                descs: Vec::new(),
            },
        );
        c.typed(p.kind, &t, &asst);
        asst = S::default();
    }
    let res = |&found: &bool| match found {
        true => Some(true),
        false if partial => None,
        false => Some(false),
    };
    let alone = |i: usize| !c.found[i] && !c.veto[i] && c.near[i].is_none();
    Some(Found {
        res: c.found.iter().map(res).collect(),
        words: (0..n).map(|i| c.words[i].filter(|_| alone(i))).collect(),
        why: (0..n)
            .map(|i| c.near[i].filter(|_| !c.found[i] && !partial))
            .collect(),
        origins: c.origins,
        log: c.log,
    })
}
