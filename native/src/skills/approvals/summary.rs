//! summary: a compaction summary's approvals, read and checked (approvals.pm `summary_lines`, `_ask`,
//! `_report` and what they ask, with `_approvals` of cmd/measure.pl and `quotes_found` of skills/core.pm).
//!
//! Kept from Perl: a record no form reads that says both `standing` and `used` counts as unused (its state
//! is read behind a match that resets `$1`); the word `used` on its line still makes it ask.

use super::acts::Ordinary;
use super::denied::Key;
use super::words::{english, standing_words};
use super::{Ap, Entry, Hit, Spent, UNREAD, printed};
use crate::args::SidForm;
use crate::corelib::rc::RunCtx;
use crate::corelib::{frontmatter, session_path, sessions, settings_rules, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::skills::perl::{Re, S, any, apart, fmt, join, losing, re, s, take_failure};
use crate::skills::quotes::{Ask, Given, Judge, Span, quotes_found};
use crate::skills::{denied, spec};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::ErrorKind::{NotADirectory, NotFound};
use std::rc::Rc;

pub(super) const HEADING: &str = "## Approvals";
const ENTRY_MAX: usize = 160;
/// How many answers with the same words are looked at for one approval, the newest first.
const LOOK: usize = 40;
pub(super) const ASK_FIRST: &str =
    ". Ask the user before acting on it, even if the summary calls it approved.";

/// The `approvals_carry` row's fields: counts and class ids, never a text.
pub type Row = BTreeMap<&'static str, Val>;

pub(super) fn count(n: usize) -> Val {
    Val::Num(Num::Iv(i64::try_from(n).unwrap_or(i64::MAX)))
}

pub(super) fn strings(l: impl IntoIterator<Item = S>) -> Val {
    Val::Arr(l.into_iter().map(|x| Val::Str(x.0)).collect())
}

// ------------------------------------------------------------------ the call

/// cmd/measure.pl `_approvals` and the protected line before it: the lines of `measure --copy`. `copy`:
/// the saved copy of the summary; `transcript`: None when none was given; `cwd`: None: the current folder.
pub fn checked_lines(
    rc: &mut RunCtx,
    copy: &[u8],
    transcript: Option<&[u8]>,
    cwd: Option<&[u8]>,
) -> Vec<PStr> {
    let here = || std::env::current_dir().map(|d| fs::os_text(d.as_os_str()));
    let cwd = match cwd {
        Some(c) => c.to_vec(),
        None => here().unwrap_or_default(),
    };
    let lines = checked(rc, copy, transcript, &cwd);
    let mut out = printed(protected_line(rc).into_iter().collect());
    out.extend(printed(lines));
    out
}

fn checked(rc: &mut RunCtx, copy: &[u8], transcript: Option<&[u8]>, cwd: &[u8]) -> Vec<S> {
    let raw = fs::path(copy)
        .is_file()
        .then(|| fs::read_file(copy, Some(1 << 20)));
    let Some(raw) = raw.flatten() else {
        return vec![s("Approvals: not checked (copy pending)")];
    };
    // copies::is_pointer: a saved file that holds no summary text
    let kept = frontmatter::read(&raw).and_then(|k| util::plain_at(&k, "summary_text"));
    if kept.is_some_and(|t| util::is(&t, "not saved")) {
        return vec![s("Approvals: not checked (no summary text saved)")];
    }
    let sid = rc.sid().unwrap_or_default().to_vec();
    let given = transcript.filter(|t| !t.is_empty()).map(<[u8]>::to_vec);
    let given = given
        .or_else(|| session_path::transcript_path(None, &sid, &[&PStr::bytes(cwd)]).map(|p| p.b));
    // what failed before this check is not its failure
    take_failure();
    let (lines, row) = summary_lines(rc, &S::text(&raw), given.as_deref(), cwd, &sid);
    if take_failure().is_some() {
        return vec![s(
            "Approvals: could not be checked (the check failed). Ask the user before acting on any approval the summary records.",
        )];
    }
    if let Some(row) = row {
        rc.emit("approvals_carry", row.into_iter().collect());
    }
    lines
}

/// approvals::protected_line.
pub fn protected_line(rc: &RunCtx) -> Option<S> {
    let b = settings_rules::list(rc.settings.value("protected_branches"));
    let b = rc.protected.globs.iter().map(|g| S(b[g.at - 1].clone()));
    let b: Vec<S> = b.map(|x| x.with_all(r"[^\x21-\x7e]+", "", "?")).collect();
    if b.is_empty() {
        return None;
    }
    let mut t = S::default();
    let mut n = 0;
    for x in &b {
        if t.len() + x.len() > 200 {
            break;
        }
        if n > 0 {
            t.add(", ");
        }
        t.push(x);
        n += 1;
    }
    if b.len() > n {
        t.add(&format!(" and {} more", b.len() - n));
    }
    Some(fmt(
        "Always ask before a push or merge to a branch in protected_branches, even when approved: {}",
        &[&t],
    ))
}

// ------------------------------------------------------------------ claims

/// skills::util::iso_to_epoch.
fn iso_to_epoch(x: &S) -> Option<f64> {
    let c = x.cap(
        r"\A(\d{4})-(\d\d)-(\d\d)[T ](\d\d):(\d\d)(?::(\d\d)(?:\.\d+)?)?\s*(Z|[+-]\d\d:?\d\d)?\z",
        "",
    )?;
    let n = |k: usize| c.s(k).num();
    if !(1..=12).contains(&n(2)) {
        return None;
    }
    let e = crate::timefmt::timegm(n(6), n(5), n(4), n(3), n(2), n(1));
    let off = match c.o(7) {
        None => crate::timefmt::localtime(e)?.gmtoff,
        Some(z) if z == "Z" => 0,
        Some(z) => {
            let d = z.with_all("[^0-9]", "", "").num();
            let off = (d / 100) * 3600 + (d % 100) * 60;
            if z.0.b[0] == b'-' { -off } else { off }
        }
    };
    Some((e - off) as f64)
}

/// approvals::quote_floor: from when the session's rows count: None: the quotes stay unchecked; Some(None):
/// from its start; Some(time): from a successor's claim on.
pub(super) fn quote_floor(rc: &RunCtx, sid: &[u8]) -> Option<Option<f64>> {
    let root = rc.root().filter(|r| !r.is_empty())?;
    if !SidForm::Ctx.valid(sid) {
        return Some(None);
    }
    let legacy = rc.legacy().filter(|l| !l.is_empty());
    let mut claim = None;
    for r in [Some(root), legacy].into_iter().flatten() {
        let p = util::join(&[r, b"/.sessions/successors/", sid, b".json"]);
        match fs::path(&p).symlink_metadata() {
            Ok(_) => {
                claim = Some(p);
                break;
            }
            Err(e) if matches!(e.kind(), NotFound | NotADirectory) => {}
            // whether there is a claim cannot be told
            Err(_) => return None,
        }
    }
    let Some(p) = claim else {
        return Some(None);
    };
    // a claim that does not read as one session id and a time leaves the quotes unchecked
    let raw = fs::read_file_skills(&p, Some(65536))?;
    let c = jsonc::decode(&raw).ok().filter(util::is_hash)?;
    let by = util::plain_at(&c, "session_id").filter(|b| SidForm::Ctx.valid(&b.b))?;
    let at = iso_to_epoch(&S(util::plain_at(&c, "ts")?))?;
    Some((by.b != sid).then_some(at))
}

/// The span of the session's own rows (skills::core::quotes_found); None: no record of its start.
pub(super) fn own_span(rc: &RunCtx, sid: &[u8], after: Option<f64>) -> Option<Span> {
    let o = sessions::own_start(rc, sid)?;
    let mut span = Span {
        since: o.since,
        until: o.coarse.then_some(o.until),
        start: None,
    };
    if let Some(a) = after.filter(|a| *a > o.since) {
        span = Span {
            since: if o.coarse && o.until > a { o.until } else { a },
            until: None,
            start: Some(o.since),
        };
    }
    Some(span)
}

// ------------------------------------------------------------------ the asks

/// What decides whether an answer counts for an ask (approvals::_ask).
enum Mode {
    /// The words and the question alone tell the act.
    Heard,
    /// A push or merge to a shipped protected name in a summary: every answer is kept.
    Keep(Rc<Ordinary>),
    Grants(Rc<Ordinary>),
    Plain,
}

struct Asked {
    e: Entry,
    mode: Mode,
    verbs: Vec<S>,
}

/// The asks of one check, and the answers that count for each, the newest first.
pub(super) struct Asks<'a, 'b> {
    ap: &'a Ap<'b>,
    l: Vec<Asked>,
    last: RefCell<Vec<Option<Given>>>,
    hits: RefCell<Vec<VecDeque<Hit>>>,
    /// The asks whose check wanted an answer git did not give, or rests on a text that is not read.
    lost: RefCell<BTreeSet<usize>>,
}

impl<'a, 'b> Asks<'a, 'b> {
    pub(super) fn new(ap: &'a Ap<'b>) -> Asks<'a, 'b> {
        Asks {
            ap,
            l: Vec::new(),
            last: RefCell::default(),
            hits: RefCell::default(),
            lost: RefCell::default(),
        }
    }

    /// Whether what was found for ask `i` rests on an answer git did not give, or on a text that is not read.
    pub(super) fn is_lost(&self, i: usize) -> bool {
        self.lost.borrow().contains(&i)
    }

    /// A judgement of ask `i`; none once git failed it, so that a git which hangs is not waited for at
    /// every answer of the user's.
    fn judged<T: Default>(&self, i: usize, f: impl FnOnce() -> T) -> T {
        if self.is_lost(i) {
            return T::default();
        }
        let (r, gone) = losing(f);
        if gone {
            self.lost.borrow_mut().insert(i);
        }
        r
    }

    /// approvals::_ask; `derive`: in a summary every answer that holds the words is kept. A record that says
    /// more than an ordinary push or merge is marked `heard`.
    pub(super) fn add(&mut self, e: &mut Entry, derive: bool) -> Ask {
        if e.unread_text() {
            // its words are looked for, and nothing else of it is asked
            self.lost.borrow_mut().insert(self.l.len());
            self.push(e, Mode::Plain, Vec::new());
            return Ask {
                quote: e.quote.clone(),
                targets: e.targets.clone(),
                action: e.action.clone(),
                ..Ask::default()
            };
        }
        let c = self.judged(self.l.len(), || self.ap.classes(e));
        let verbs = self.ap.verbs_of(e);
        let more = e.unread || c.gate.is_some();
        let mode = if derive && c.prod.is_none() && c.mine.is_empty() && more {
            e.heard = true;
            Mode::Heard
        } else {
            match &c.ord {
                Some(o) if derive => Mode::Keep(o.clone()),
                Some(o) => Mode::Grants(o.clone()),
                None => Mode::Plain,
            }
        };
        let ask = Ask {
            quote: e.quote.clone(),
            targets: e.targets.clone(),
            action: e.action.clone(),
            both: matches!(mode, Mode::Heard) || c.plain || c.ord.is_some(),
            verbs: verbs.clone(),
            grants: !matches!(mode, Mode::Plain),
            all: matches!(mode, Mode::Heard | Mode::Keep(_)),
        };
        self.push(e, mode, verbs);
        ask
    }

    fn push(&mut self, e: &Entry, mode: Mode, verbs: Vec<S>) {
        let e = e.clone();
        self.l.push(Asked { e, mode, verbs });
        self.last.borrow_mut().push(None);
        self.hits.borrow_mut().push(VecDeque::new());
    }

    fn granted(&self, e: &Entry, o: &Ordinary, g: &Given) -> bool {
        let record = fmt("{} {}", &[&e.action, &e.targets_text]);
        self.ap.grants(&record, &[], o, g).is_some()
    }
}

impl Judge for Asks<'_, '_> {
    fn fits(&self, i: usize, text: &S) -> bool {
        let a = &self.l[i];
        !matches!(a.mode, Mode::Heard) && self.judged(i, || self.ap.fits(&a.e, &a.verbs, text))
    }

    fn says(&self, i: usize, quote: &S) -> &'static str {
        let a = &self.l[i];
        if matches!(a.mode, Mode::Heard) {
            ""
        } else {
            self.judged(i, || self.ap.says(&a.e, &a.verbs, quote))
        }
    }

    fn listed(&self, i: usize, words: &S, text: &S) -> bool {
        let e = &self.l[i].e;
        self.judged(i, || {
            self.ap.listed(&e.action, &e.targets_text, words, text)
        })
    }

    fn grants(&self, i: usize, g: Given) -> bool {
        let a = &self.l[i];
        let now = || {
            self.judged(i, || match &a.mode {
                Mode::Heard => self.ap.heard_act(&a.e, &g).is_some(),
                Mode::Keep(o) => {
                    self.granted(&a.e, o, &g) || self.ap.conditional(&a.e, &g).is_some()
                }
                Mode::Grants(o) => self.granted(&a.e, o, &g),
                Mode::Plain => false,
            })
        };
        if matches!(a.mode, Mode::Grants(_) | Mode::Plain) {
            return now();
        }
        // of numbered lines the one that answers its own item
        if g.num.is_some() && !now() {
            return false;
        }
        self.last.borrow_mut()[i] = Some(g);
        true
    }

    fn hit(&self, i: usize, at: usize) {
        if !matches!(self.l[i].mode, Mode::Heard | Mode::Keep(_)) {
            return;
        }
        let last = self.last.borrow();
        let hits = &mut self.hits.borrow_mut()[i];
        if let Some(g) = last[i].as_ref().filter(|g| g.at == at)
            && hits.front().is_none_or(|h| h.at != at)
        {
            hits.push_front(g.clone());
        }
        hits.truncate(LOOK);
    }

    fn unread(&self, i: usize) {
        self.lost.borrow_mut().insert(i);
    }
}

// ------------------------------------------------------------------ reading the summary

/// approvals::_names_something.
fn names_something(x: &S) -> bool {
    let x = x.with_all(r"<[^<>]*>|…|\.\.\.", "", "");
    !x.m(r#"\A[\s`'"*_]*action[\s`'"*_.:]*\z"#, "i") && x.m(r"[^\W_]", "")
}

/// approvals::_said_nothing.
fn said_nothing(l: &S) -> bool {
    let x = l.with_all(r"\A[\s*+|>~(-]+|[\s|*).]+\z", "", "");
    if !x.m(r"\w", "")
        || x.m(r"\A(?:none|nothing|n\/a)(?: (?:yet|else|more|given|recorded|so far))?\z", "i")
        || x.m(r"\A(?:there (?:are|is) )?no (?:other|more|further) (?:standing )?approvals?(?: (?:were |was |is |are )?(?:given|recorded|pending|needed|found))?\z", "i")
    {
        return true;
    }
    let head = |c: &S| {
        c.m(r"\A(?:ids?|words|quote|approval|action|targets?|scope|state|status|once|standing|answer|question|used|notes?|)\z", "i")
    };
    l.m(r"\A\s*\|", "") && x.split(r"\s*[|\/]\s*", "").iter().all(head)
}

/// What a summary's text holds: the records, the ids of lines that are none, and text that tells of used
/// approvals or belongs to no record.
#[derive(Default)]
struct Read {
    e: Vec<Entry>,
    seen: BTreeSet<S>,
    unread: Vec<S>,
    loose: Vec<S>,
    spent: Vec<Spent>,
}

impl Read {
    fn fresh(&mut self, id: &S) -> bool {
        self.seen.insert(id.clone())
    }

    fn list(&mut self, ids: Vec<S>) {
        for id in ids {
            if self.fresh(&id) {
                self.unread.push(id);
            }
        }
    }

    /// approvals::_finish, and the record is kept.
    fn finish(&mut self, standing: Option<&Rc<Re>>, state: &str, mut e: Entry) {
        let l = e.targets_text.split(r",\s+", "").into_iter();
        let l = l.map(|x| x.with_all(r"\A\s+|\s+\z", "", ""));
        e.targets = l.filter(|x| x.m(r"\S", "")).collect();
        e.used = state == "used";
        // a scope is the model's label: standing only when the user's own words say so too
        e.standing = e.scope.m(r"\Astanding\b", "") && standing_words(standing, &e.quote);
        self.e.push(e);
    }

    #[rustfmt::skip]
    fn new(text: &S, tag: Option<&Rc<Re>>, standing: Option<&Rc<Re>>) -> Read {
        let mut r = Read::default();
        let head = re(r"\A{}\s*(?::|\z)", "", &[&s(HEADING)]);
        // a line that is indented, or in the section one that begins no item, belongs to the item before it
        let mut lines: Vec<S> = Vec::new();
        let mut sec = false;
        for l in text.lines() {
            if l.m(r"\A#{1,6} ", "") {
                sec = l.m(&head, "");
            } else if let Some(last) = lines.last_mut()
                && last.m(r"\bapprov\w*\b", "i")
                && !last.m(r#"\A#(?!.*\bapproval:?[ \t]+")"#, "")
                && l.m(r"\S", "")
                && !l.m(r"\b[UA]-[0-9]+:?[ \t]+approval\b", "")
                && (l.m(r"\A[ \t]+", "") || sec && !l.m(r"\A(?:(?:[*+-]|[0-9]+[.)]|\|)[ \t]|\s*\z|#|<|\W*\b[A-Z]{1,3}-[0-9])", ""))
            {
                last.push(&l.with(r"\A[ \t]*(?:[*+-][ \t]+)?", "", " \u{2014} "));
                continue;
            }
            lines.push(l);
        }
        let mut named = Vec::new();
        let mut on = false;
        for l in &lines {
            if l.m(r"\A#{1,6} ", "") {
                on = l.m(&head, "");
            }
            if !tag.is_some_and(|t| l.m(t, "")) {
                r.line(l, on, standing, &mut named);
            }
        }
        // "U-1 and U-2: approval": the first is no line of its own
        r.list(named);
        r
    }

    /// One line of the summary; `on`: in the section.
    #[rustfmt::skip]
    fn line(&mut self, l: &S, on: bool, standing: Option<&Rc<Re>>, named: &mut Vec<S>) {
        let was = self.unread.len() + self.e.len();
        let (mut got, mut context) = (BTreeSet::new(), BTreeSet::new());
        let mut rest: BTreeMap<S, (S, S)> = BTreeMap::new();
        let mut before: BTreeMap<S, S> = BTreeMap::new();
        // a context-only approval grants nothing; only its own segment is skipped
        let all = l.all(r#"(?<![\w-])([UA]-[0-9]+):?[ \t]+approval:?[ \t]+"([^"]*)"((?:(?!\b[UA]-[0-9]+:?[ \t]+approval\b).)*)"#, "");
        let mut pre = all.first().map(|c| l.upto(c.start())).unwrap_or_default();
        for c in all {
            let (id, q, mut seg) = (c.s(1), c.s(2), c.s(3));
            pre.sub(r"\A(?:#+ *Approvals:?|[\s>*+|-]+)+", "i", "");
            before.entry(id.clone()).or_insert_with(|| pre.clone());
            named.extend(pre.all(r"\b[UA]-[0-9]+\b", "").iter().map(|c| c.s(0)));
            // "Expired:" before the next id is that one's
            let next = seg.cap(r"([^;.\x{b7}|]*:\s*(?:\*\*)?)\z", "").map(|c| (c.s(1), c.start()));
            pre = match next {
                Some((p, at)) => { seg = seg.upto(at); p }
                None => S::default(),
            };
            if seg.m(r";[ \t]*context only\b", "") {
                context.insert(id);
            } else {
                rest.entry(id).or_insert((q, seg));
            }
        }
        for c in l.all("$LOOSE_RE", "") {
            let id = c.s(1);
            // the template's placeholder is no action: not read, asked again
            if context.contains(&id) || !names_something(&c.s(3)) {
                continue;
            }
            got.insert(id.clone());
            if !self.fresh(&id) {
                continue;
            }
            let targets_text = c.o(4).filter(names_something).unwrap_or_default();
            let state = if c.s(6) == "used" { "used" } else { "" };
            self.finish(standing, state, Entry {
                quote: c.s(2),
                action: c.s(3),
                targets_text,
                scope: c.o(5).unwrap_or_else(|| s("once")),
                rest: rest.get(&id).map(|r| r.1.clone()),
                pre: before.get(&id).cloned(),
                id,
                ..Entry::default()
            });
        }
        for c in l.all("$LOOSE_ANY_RE", "") {
            let id = c.s(1);
            if got.contains(&id) || context.contains(&id) || !self.fresh(&id) {
                continue;
            }
            // a line of no known shape: its words may still answer a question that tells the act
            let told = rest.get(&id).filter(|(q, seg)| q.m(r"\S", "") && seg.len() <= 2000);
            let state = told.and_then(|(_, seg)| seg.cap(r"\b(not yet used|used)\b", "").map(|c| c.s(1)));
            let (Some((q, seg)), Some(state)) = (told, state) else {
                self.unread.push(id);
                continue;
            };
            let stands = seg.m(r"\x{b7}[ \t]*standing\b", "");
            self.finish(standing, if state == "used" && !stands { "used" } else { "" }, Entry {
                quote: q.clone(),
                action: seg.clone(),
                rest: Some(seg.clone()),
                pre: before.get(&id).cloned(),
                unread: true,
                scope: s(if stands { "standing" } else { "once" }),
                id,
                ..Entry::default()
            });
        }
        // a line with another id, or with none, is no approval this check can hold to an id
        self.list(l.firsts(r#"\b(?![UA]-)([A-Z]{1,3}-[0-9]+):?[ \t]+approval:?[ \t]+["\x{201c}]"#, ""));
        let none = got.is_empty() && context.is_empty();
        if !none {
            return;
        }
        // a line that is not read is listed wherever one of its words could decide; that doubt takes it out of
        // nothing: it stays other text of the section, which may hold every approval
        let vague = l.unread();
        if !l.m(r"\bnot yet used\b", "")
            && (on || l.m(r#"\b[UA]-[0-9]+:?[ \t]+approval:?[ \t]+""#, ""))
            && (vague || l.m("$B(?:used|done|spent|executed|completed|pushed|merged)$E", "i"))
        {
            let id = l.cap(r"\b([UA]-[0-9]+)\b", "").map(|c| c.s(1));
            self.spent.push(Spent { id: id.unwrap_or_default(), rest: l.clone() });
        }
        if !on || l.m(r"\A(?:#|\s*<[!]--)", "") || l.m(r"\bcontext only\b", "") {
            return;
        }
        let loose = l.m(r"\w", "") && self.unread.len() + self.e.len() == was && !said_nothing(l);
        if loose {
            self.loose.push(l.clone());
        }
        if l.m(r"\|\s*:?-+:?\s*\|", "") {
            return;
        }
        let id = l.cap(r"\A[\s*+|>~-]*(?:approval +)?([A-Z]{1,3}-[0-9]+[a-z]?)(?![\w-])", "i").map(|c| c.s(1));
        let approves = l.m(r"\bapprov(?:al|ed)\b", "i");
        let tells = (vague || approves) && (id.is_some() || l.m(r#"["\x{201c}\x{ab}]"#, ""));
        let own = id.as_ref().is_some_and(|i| i.m(r"\A[UA]-", "i"));
        if !tells && !own {
            return;
        }
        if id.as_ref().is_some_and(|i| self.e.iter().any(|e| e.id == *i)) {
            return;
        }
        if id.is_some() && (approves || own) && self.loose.last() == Some(l) {
            self.loose.pop();
        }
        self.list(vec![id.unwrap_or_else(|| s("a line without an id"))]);
    }
}

// ------------------------------------------------------------------ the check

/// approvals::enabled: the spec knows the section.
pub fn enabled(rc: &RunCtx) -> bool {
    let doc = rc.spec.as_ref().ok();
    spec::need(doc, "approval_re")
        && spec::lint_id(doc, "blocking", "approval-shape")
        && spec::lint_id(doc, "blocking", "approval-quote")
        && spec::lint_id(doc, "advisory", "approval-unchecked")
        && spec::sections_main(doc).iter().any(|l| *l == HEADING)
}

/// approvals::context_enabled, the section known.
pub(super) fn context_enabled(rc: &RunCtx) -> bool {
    let doc = rc.spec.as_ref().ok();
    spec::regex_at(doc, "approval_context_re").is_some()
        && spec::lint_id(doc, "blocking", "approval-plugin-turn")
}

/// approvals::denied_enabled, the section known.
pub(super) fn denied_enabled(rc: &RunCtx) -> bool {
    let doc = rc.spec.as_ref().ok();
    context_enabled(rc) && spec::lint_id(doc, "blocking", "approval-denied")
}

/// approvals::summary_lines: the lines of `measure --compact --copy`, and the row.
#[rustfmt::skip]
pub fn summary_lines(rc: &mut RunCtx, text: &S, transcript: Option<&[u8]>, cwd: &[u8], sid: &[u8]) -> (Vec<S>, Option<Row>) {
    if !enabled(rc) {
        return (Vec::new(), None);
    }
    let span = quote_floor(rc, sid).and_then(|after| own_span(rc, sid, after));
    let denials = denied_enabled(rc);
    let ap = Ap::new(rc, PStr::bytes(cwd));
    // it gives each record and line on, whatever it holds; those that are not read are asked for below
    let Read { mut e, mut unread, loose, spent, .. } = apart(|| Read::new(text, ap.tag.as_ref(), ap.standing.as_ref()));
    if e.is_empty() {
        let mut row = Row::from([("source", jsonc::s("summary")), ("checked", count(0)), ("gate", count(0)), ("classes", Val::Arr(Vec::new()))]);
        if !unread.is_empty() {
            row.insert("unread", count(unread.len()));
        }
        let mut out = vec![s("Approvals (checked): none")];
        out.extend(unread_line(&unread));
        return (out, Some(row));
    }
    let mut asks = Asks::new(&ap);
    let mut l: Vec<Ask> = e.iter_mut().map(|e| asks.add(e, true)).collect();
    // a record whose act is read from the words themselves is asked for in its own wording too
    let mut plain: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, x) in e.iter().enumerate().filter(|(_, x)| x.heard && !x.unread) {
        plain.insert(k, l.len());
        l.push(asks.add(&mut x.clone(), false));
    }
    let res = match (transcript, span) {
        (Some(t), Some(span)) => quotes_found(t, &l, &S(PStr::bytes(sid)), span, &asks),
        _ => None,
    };
    let hits = asks.hits.take();
    let kept = |i: usize| matches!(asks.l[i].mode, Mode::Heard | Mode::Keep(_));
    let (mut ok, mut no): (Vec<Entry>, Vec<Entry>) = (Vec::new(), Vec::new());
    for k in 0..e.len() {
        let is_found = |n: usize| res.as_ref().is_some_and(|r| r.res[n] == Some(true));
        let words = |n: usize| res.as_ref().and_then(|r| r.words[n]);
        let origin = |n: usize| res.as_ref().and_then(|r| r.origins[n]).unwrap_or("unknown");
        let mut x = e[k].clone();
        let twin = plain.get(&k).is_some_and(|n| asks.is_lost(*n));
        if x.unread_text() || twin || asks.is_lost(k) {
            if x.unread {
                unread.push(x.id);
            } else {
                x.asks = Some(UNREAD.into());
                no.push(x);
            }
            continue;
        }
        // a push or merge to a shipped protected name: the answer that counts, and whether it still does
        if kept(k) {
            let hit = if is_found(k) { Some(origin(k)) } else { words(k) };
            if let Some(hit) = hit {
                let hits: Vec<Hit> = hits[k].iter().cloned().collect();
                let log = res.as_ref().map_or(&[][..], |r| &r.log);
                match ap.settle(&x, &hits, log, &e, &spent) {
                    Ok(mut h) => {
                        h.origin = Some(hit);
                        h.words = h.words || !is_found(k);
                        if x.heard || is_found(k) || ap.words_carry(&x) {
                            ok.push(h);
                        } else {
                            no.push(x);
                        }
                        continue;
                    }
                    Err(why) => {
                        x.asks = why.clone();
                        e[k].asks = why;
                    }
                }
            }
            if !x.heard {
                no.push(x);
                continue;
            }
        }
        if x.unread {
            unread.push(x.id);
            continue;
        }
        let n = plain.get(&k).copied().unwrap_or(k);
        if is_found(n) {
            x.origin = Some(origin(n));
            ok.push(x);
        } else if let Some(w) = words(n).filter(|_| ap.words_carry(&x)) {
            x.origin = Some(w);
            x.words = true;
            ok.push(x);
        } else {
            no.push(x);
        }
    }
    // text of the section that belongs to no record is about them all
    let bare = |x: &S| x.with_all(r"\A[\s*+|>~-]+|[\s|*]+\z", "", "").with_all(r"\s+", "", " ");
    let mut section = join("; ", &loose.iter().map(bare).collect::<Vec<_>>());
    let mut mine: BTreeSet<S> = e.iter().map(|x| x.id.clone()).collect();
    for x in e.iter().filter(|x| !x.unread_text()) {
        mine.extend(ap.names(&fmt("{} \u{b7} {}", &[&x.action, &x.targets_text])).branch);
    }
    let mine = re(r"(?<![\w\/-])(?:{})(?![\w\/-])", "", &[&any(&mine)]);
    // text that is not read may hold any of them
    let vague = loose.iter().any(S::unread);
    // and what a record that is not read names is not known: any text may be about it
    let all = vague || e.iter().any(Entry::unread_text);
    // a line about another act alone holds none of them
    let about = loose.iter().filter(|l| {
        if all {
            return true;
        }
        let x = english(l).with_all(r"$B(?:force[- ]?push\w*)$E", "i", "FORCE");
        !x.m(r"FORCE|$B(?:deploy\w*|tag(?:s|ged|ging)?|releas\w+|delet\w+)$E", "i")
            || x.m(r"$B(?:push\w*|merg\w*|all|none|approvals|every\w*|any\w*|both|these|those|they|them)$E", "i")
            || x.m(&mine, "")
    });
    let about = join("; ", about);
    if section.len() > 200 && about.len() <= 200 {
        section = fmt("{}\u{2026}", &[&section.head(199)]);
    }
    let holds = |x: &S| {
        let x = english(x);
        x.m("$HOLD", "") || x.m("$HELD", "")
            || x.m(r"$B(?:void\w*|all|none|withdr\w+|revok\w+|expir\w*|lapsed|invalid|no longer|subject to)$E", "i")
    };
    if !ok.is_empty() && !about.is_empty() && (vague || about.len() > 200 || holds(&about)) {
        for mut x in ok.drain(..) {
            x.asks = Some("other text of the section may hold it".into());
            no.push(x);
        }
    }
    // an approval whose action a call of this session was refused for asks again
    let mut gone = transcript.is_none_or(|t| !fs::path(t).is_file());
    let mut den = Vec::new();
    if !ok.is_empty() && denials {
        let calls = transcript.map(|t| denied::denied_calls(t, sid)).unwrap_or_default();
        let keys: Vec<Key> = calls.l.iter().map(|c| ap.deny_key(c)).collect();
        let (vague, keys): (Vec<Key>, Vec<Key>) = keys.into_iter().partition(|k| k.unread);
        let hit = |x: &Entry| ap.denied(x, &keys) || x.record.as_ref().is_some_and(|r| ap.denied(r, &keys));
        if !keys.is_empty() {
            (den, ok) = ok.into_iter().partition(hit);
        }
        // a refusal may stand in what was not read
        if !calls.whole || !vague.is_empty() {
            gone = true;
            for mut x in ok.drain(..) {
                x.asks = Some("the calls refused in this session could not all be read".into());
                no.push(x);
            }
        }
    }
    let (mut out, mut row) = report(&ap, "summary", &ok, &no, &den);
    if gone {
        row.insert("denied_unread", count(1));
    }
    if !section.is_empty() && row.get("checked").is_some_and(|n| *n != count(0)) {
        out.push(fmt("Approvals (other text of the section): \"{}\" (if this limits, holds or ends an approval, ask first)", &[&section]));
    }
    if !unread.is_empty() {
        out.extend(unread_line(&unread));
        row.insert("unread", count(unread.len()));
    }
    (out, Some(row))
}

// ------------------------------------------------------------------ the lines

fn unread_line(ids: &[S]) -> Option<S> {
    let l = join(", ", ids);
    (!ids.is_empty()).then(|| fmt("Approvals (not read, re-ask): {}{}", &[&l, &s(ASK_FIRST)]))
}

/// approvals::_entry.
fn entry(e: &Entry) -> S {
    let mut t = fmt("{} {}", &[&e.id, &e.action]);
    if !e.targets.is_empty() {
        t = fmt("{} → {}", &[&t, &join(", ", &e.targets)]);
    }
    if t.len() > ENTRY_MAX {
        t = fmt("{}…", &[&t.head(ENTRY_MAX - 1)]);
    }
    t
}

fn quoted(l: &[S]) -> S {
    let l: Vec<S> = l.iter().map(|x| fmt("\"{}\"", &[x])).collect();
    join(", ", &l)
}

/// approvals::_unmet: each condition of the question that the record leaves out, and each it adds.
fn unmet(e: &Entry) -> S {
    let l = e.conds.iter().chain(&e.adds);
    let l: Vec<S> = l
        .map(|c| fmt("; not before this is met: \"{}\"", &[c]))
        .collect();
    join("", &l)
}

/// approvals::_noted: what the summary's line adds, word for word, marked as its own.
fn noted(e: &Entry) -> S {
    let act = if e.action.m(r"\bmerge\b", "i") {
        "merge"
    } else {
        "push"
    };
    let ends = "this limits, holds or ends the approval, ask first";
    let itself = format!("the {act} itself does this, ask first");
    let mut out = S::default();
    for (by, l, when) in [
        ("the summary adds", &e.notes, ends),
        ("the question also said", &e.also, itself.as_str()),
        ("the user wrote later", &e.later, ends),
    ] {
        if !l.is_empty() {
            out.push(&fmt("; {}: {} (if {})", &[&s(by), &quoted(l), &s(when)]));
        }
    }
    out
}

/// approvals::_report. `source`: `summary` or `handoff`; `ok`: the approvals that stand; `no`, `den`: those not found and those refused.
pub(super) fn report(
    ap: &Ap,
    source: &'static str,
    ok: &[Entry],
    no: &[Entry],
    den: &[Entry],
) -> (Vec<S>, Row) {
    let (mut carry, mut gate) = (Vec::new(), Vec::new());
    let (mut cls, mut to) = (BTreeSet::new(), BTreeSet::new());
    for e in ok {
        let c = ap.classes(e);
        if c.gate.is_some() || e.words && c.loose {
            gate.push(e);
            continue;
        }
        if e.used && !e.standing {
            continue;
        }
        carry.push(e);
        cls.extend(c.outward);
        to.extend(c.to.unwrap_or_default());
    }
    let why = |e: &Entry| {
        let mine = if e.unread_text() {
            Vec::new()
        } else {
            ap.classes(e).mine
        };
        if !mine.is_empty() {
            let are = if mine.len() > 1 { " are" } else { " is" };
            return fmt(
                " ({}{} in protected_branches)",
                &[&join(", ", &mine), &s(are)],
            );
        }
        e.asks
            .as_ref()
            .map_or(S::default(), |a| s(&format!(" ({a})")))
    };
    let list = |sep: &str, l: Vec<S>| join(sep, &l);
    let heard = |e: &&&Entry| e.record.is_some();
    let full: Vec<&&Entry> = carry.iter().filter(|e| !e.words).collect();
    let heard: Vec<&&Entry> = carry.iter().filter(heard).collect();
    let words: Vec<&&Entry> = carry
        .iter()
        .filter(|e| e.words && e.record.is_none())
        .collect();
    let line = |e: &&&Entry| {
        let seen = e.seen.as_ref().filter(|_| e.record.is_some());
        let seen = seen
            .map(|x| fmt(" (the summary saw {})", &[x]))
            .unwrap_or_default();
        fmt("{}{}{}{}", &[&entry(e), &seen, &unmet(e), &noted(e)])
    };
    let all = |l: &[&&Entry]| list("; ", l.iter().map(line).collect());
    let mut out = vec![fmt(
        "Approvals (checked): {}",
        &[&if full.is_empty() {
            s("none")
        } else {
            all(&full)
        }],
    )];
    if !words.is_empty() {
        out.push(fmt("Approvals (checked words only; the target is the {}'s: compare its present state before acting): {}", &[&s(source), &all(&words)]));
    }
    if !heard.is_empty() {
        out.push(fmt("Approvals (checked words only; act read from the user's words or the question they answered, not from the {}, whose limits still hold: compare the target's present state before acting): {}", &[&s(source), &all(&heard)]));
    }
    let ask = s(ASK_FIRST);
    if !gate.is_empty() {
        let l = gate.iter().map(|e| fmt("{}{}", &[&entry(e), &why(e)]));
        out.push(fmt(
            "Approvals (gate, re-ask): {}{}",
            &[&list("; ", l.collect()), &ask],
        ));
    }
    if !den.is_empty() {
        let l = den.iter().map(|e| e.id.clone());
        out.push(fmt(
            "Approvals (denied, re-ask): {}{}",
            &[&list(", ", l.collect()), &ask],
        ));
    }
    if !no.is_empty() {
        let l = no.iter().map(|e| fmt("{}{}", &[&e.id, &why(e)]));
        out.push(fmt(
            "Approvals (unchecked, re-ask): {}{}",
            &[&list(", ", l.collect()), &ask],
        ));
    }
    let mut row = Row::from([
        ("source", jsonc::s(source)),
        ("checked", count(carry.len())),
        ("gate", count(gate.len())),
        ("unchecked", count(no.len())),
        ("classes", strings(cls)),
    ]);
    if !den.is_empty() {
        row.insert("denied", count(den.len()));
    }
    if words.len() + heard.len() > 0 {
        row.insert("words", count(words.len() + heard.len()));
    }
    if !to.is_empty() {
        let mut l: Vec<S> = to
            .iter()
            .map(|t| s(&crate::sha::hex256(&t.0.b)[..12]))
            .collect();
        l.sort();
        row.insert("push_to", strings(l));
    }
    if !carry.is_empty() {
        let mut n: BTreeMap<&str, usize> = BTreeMap::new();
        for e in &carry {
            *n.entry(e.origin.unwrap_or("unknown")).or_default() += 1;
        }
        row.insert(
            "origins",
            jsonc::map(n.into_iter().map(|(k, v)| (k, count(v))).collect()),
        );
    }
    (out, row)
}
