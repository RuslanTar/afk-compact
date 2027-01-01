//! ledgermerge: the ledger of a handoff whose draft holds only what is new or changed
//! (plugin/helper/lib/ledgermerge.pm, whose header has the rules): [`merge`] puts the rest of the own
//! chain's previous file back, [`verify`] reads the written text against that file with patterns of its own,
//! and [`restore`] puts back what it found missing. Pure: what the lint would refuse comes in as
//! [`With::bad`].
//!
//! A pattern here stands as in Perl, `$NAME` for the `qr//` of that name (`SHARED`). One that gives up ends
//! the call: a line that was not read is never taken for one that is not there.

use super::detect::lines_of;
use super::idrange::{self, Pat, group, re};
use super::ledger::{
    Opts, Place, different_item, entry_text, heading_sec, id, identity, norm_line, ord, quote,
    words,
};
use super::util;
use crate::jsonc::PStr;
use crate::rx::{Groups, Hay, Rx};
use crate::skills::perl::{S, cat, fmt, join, s};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

/// The patterns that stand in others; a `qr//` keeps its own case rule there.
const SHARED: [(&str, &str); 9] = [
    // the ids behind a mark's `by`
    ("$TO", r"(?^:(?:$SEP*(?:$RANGE|[UDX]-[0-9]+\b))+)"),
    ("$BRK", r"(?^:\s*[;·]\s+|$DASH)"),
    ("$SEP", r"(?^:(?:\s|,|\/|&|\+|\b(?:and|or|to|through)\b|–))"),
    ("$QUOTED", r#"(?^:"[^"]*"|“[^”]*”|„[^“”]*[“”]|«[^»]*»)"#),
    // what a quoted text starts with
    ("$OPEN", r#"["“„«]"#),
    ("$CHAR", r#"[^"“„«]"#),
    ("$DASH", r"(?^:\s+(?:—|–|-{1,2})\s+)"),
    ("$STAMPED", r"(?^:(?:\s*\([^()\n]*\))?)"),
    ("$RANGE", ""),
];

fn of(flags: &str, src: &str) -> Pat {
    let mut p = src.to_string();
    for (name, text) in SHARED {
        let range = format!("(?^:{})", idrange::RANGE);
        p = p.replace(name, if text.is_empty() { &range } else { text });
    }
    re(flags, p)
}

macro_rules! pats {
    ($($name:ident = $flags:literal $src:expr;)*) => {
        $(pub(super) static $name: LazyLock<Pat> = LazyLock::new(|| of($flags, $src));)*
    };
}

pats! {
    RANGE = "" "$RANGE";
    ID = "" r"\b([UDX])-0*([0-9]+)\b";
    LEAD_ID = "" r"$SEP*($RANGE|[UDX]-[0-9]+\b)";
    LEAD_END = "" r"\A\s*(?:\z|$OPEN|[:.;|(—–·-])";
    LEAD_SEP = "" r"\A\s*(?:[:.)|]|—|–|-)?\s*";
    ZEROS = "" r"-0+(?=[0-9])";
    QUOTED_OR_CODE = "" r"$QUOTED|`[^`]*`";
    MARK_FIRST = "i" r"\A[\s*_>+-]*superseded:?[*_]*\s*(?=[UDX]-[0-9])([^;]*?)\s+by\b\s*((?:$TO)?)($STAMPED)";
    MARK_CLAUSE = "i" r"[;.,(|·—–]\s*[*_]*superseded:[*_]*\s*(?=[UDX]-[0-9])([^;]*?)\s+by\s+($TO)($STAMPED)(?=\s*(?:\z|[;.,)|·—–\[]))";
    ROW_LEAD = "" r"\A\s*(?:[-*+]\s+)?[*_]*(?:$SEP*(?:$RANGE|[UDX]-[0-9]+\b))+[*_]*\s*[:.)]?";
    MARK_ROW = "i" r"(?:[;,(|·—–]|\s-)\s*(?:status\s+)?superseded\s+by\s+($TO)($STAMPED)";
    FENCE = "" r"\A\s*(?:```|~~~)";
    INDENT = "" r"\A([ \t]*)";
    NEW_ITEM = "" r"\A\s*(?:[-*+|<⟪]|[0-9]+[.)]\s|```|~~~)";
    SPACES = "" r"\s+";
    BULLET = "" r"\A\s*(?:[-*+]\s+)?";
    MORE_IDS = "" r"[;|·]\s*[UDX]-[0-9]+\s*:";
    CLAUSES = "" r"\s*[;|·]\s*(?=[UDX]-[0-9]+\s*:)";
    STRUCK = "" r"\A\(struck\)\s*";
    FULL_USER = "" r"\A(?:ask\b$CHAR*)?$QUOTED";
    QUOTED = "" "$QUOTED";
    FULL_BECAUSE = "i" r"\S(?:$DASH)because\b";
    FULL_OPTION = "i" r"\A(?:rejected|refuted)\s+\S.*?$DASH\S";
    APPROVAL = "i" r"\A(?:\(struck\)\s*)?(?:(?!\w)$CHAR)*(?:approval\b|approved\b(?:(?!\w)$CHAR)*$OPEN)";
    APPROVAL_PARTS = "i" r"$DASHaction\s.*·\s*targets\s";
    WITHHELD = "" r"\bwithheld: .*; the old text is line ([0-9]+) of (\S+)\s*\z";
    MARK_LINE = "i" r"\A[*_]*superseded:?[*_]*\s*[UDX]-[0-9]";
    // the pointer lines the plugin's texts have asked for
    POINTER = "" r"\A(?:$CHAR*\bsettled; full text in $CHAR+|[0-9]+ more ledger lines in \S+)\z";
    KEPT = "" r"\s+—\s+(?:words kept|earlier text):\s+";
    IS_ASK = "" r"\Aask\b";
    ASK_STATUS = "s" r"((?:$CHAR|$QUOTED)*?)$DASH(?=status\b).*\z";
    CLAUSE = "s" r"(?:$BRK)?((?:$QUOTED|(?!$BRK).)+)";
    ASK_QUOTE = "" r"\Aask\s+(?=$OPEN)";
    EMPTY_QUOTE = "" r"\A.\s*.\z";
    NOTE_STATUS = "" r"\A(?:status\s+)?((?:partly|done|superseded)\b.*)";
    CONTEXT_ONLY = "" r"\bcontext only\b";
    USED = "" r"·\s*used\s+[0-9]{4}-";
    STANDING = "" r"·\s*standing\b";
    OPEN_STATUS = "" r"\A((?:$CHAR|$QUOTED)*?$DASH)status\s+(?=(?:open|partly)\b)";
    BOX = "" r"\A\s*⟪";
    NONE_TRIM = "" r"\A\s*(?:[-*]\s+)?|\s+\z";
    NONE = "i" r"\Anone\.?\z";
    // a row of a summary copy that only refers to the handoff
    SAME = "i" r"\A(?:unchanged|carried)(?:\s*[;,.:]\s*(?:full text in|see)\s$CHAR*)?\.?\z";
    COPY_QUOTE = "" r"\A(?:ask\s+)?$QUOTED(?:\s*\([^)]*\))?";
    COPY_DONE = "i" r"\A[\s—–·:,-]*(?:status\s+)?(?:done|answered|superseded)\b[^;]*\z";
    COPY_OPEN = "i" r"\b(?:open|partly|left|binds?)\b";
}

// ------------------------------------------------------------------ small readers

fn cap(p: &Pat, t: &S) -> Option<Groups> {
    p.find(&t.0)
}

fn is(p: &Pat, t: &S) -> bool {
    p.is(&t.0)
}

/// A group's text; '' when it took no part.
fn g(t: &S, m: &Groups, i: usize) -> S {
    group(&t.0, m, i).map(S).unwrap_or_default()
}

fn end_of(m: &Groups) -> usize {
    m[0].map_or(0, |x| x.1)
}

/// `s/p/with/g`, and `s/p//`.
fn all_to(p: &Pat, t: &S, with: &str) -> S {
    S(p.replace_all(&t.0, with))
}

fn cut(p: &Pat, t: &S) -> S {
    S(p.cut_first(&t.0))
}

/// `while ($t =~ /p/g)` from a place on.
fn all_from(p: &Pat, t: &S, mut at: usize) -> Vec<Groups> {
    let mut out = Vec::new();
    while let Some(m) = p.at(&t.0, at) {
        let Some((a, b)) = m[0].filter(|(a, b)| a < b) else {
            break;
        };
        debug_assert!(a >= at);
        at = b;
        out.push(m);
    }
    out
}

/// `split /p/, $t`, for a pattern that matches some text: no empty fields at the end.
fn split(p: &Pat, t: &S) -> Vec<S> {
    let (mut out, mut from) = (Vec::new(), 0);
    for (a, b) in p.all(&t.0).iter().filter_map(|m| m[0]) {
        out.push(t.at(from, a));
        from = b;
    }
    out.push(t.rest(from));
    while out.last().is_some_and(S::is_empty) {
        out.pop();
    }
    out
}

/// `split /\n/, $t, -1`.
fn lines_all(t: &S) -> Vec<S> {
    lines_of(&t.0).into_iter().map(S).collect()
}

fn flat(t: &S) -> S {
    all_to(&SPACES, t, " ")
}

fn rtrim(t: &S) -> S {
    S(util::trim_end(&t.0))
}

fn nonblank(t: &S) -> bool {
    util::has_nonspace(&t.0)
}

fn hit(rx: &Rx, t: &S) -> bool {
    idrange::captures(rx, &Hay::new(&t.0), 0).is_some()
}

fn is_user(id: &str) -> bool {
    id.starts_with("U-")
}

/// `_ids_in`: every id a text names, those of a range first.
fn ids_in(t: &S) -> Vec<String> {
    let mut out = Vec::new();
    for m in RANGE.all(&t.0) {
        out.extend(idrange::ids(&g(t, &m, 0).0, 2000));
    }
    let t = all_to(&RANGE, t, "");
    let word = |m: &Groups, i| String::from_utf8_lossy(&g(&t, m, i).0.b).into_owned();
    out.extend(ID.all(&t.0).iter().map(|m| id(&word(m, 1), &word(m, 2))));
    out
}

/// `_lead`: the ids (or ranges) a text starts with, the text behind them, and whether they are loose: two
/// or more with no separator or end behind them are only mentioned.
struct Lead {
    toks: Vec<S>,
    rest: S,
    loose: bool,
}

fn lead(t: &S) -> Lead {
    let (mut toks, mut end) = (Vec::new(), 0);
    for m in LEAD_ID.run(&t.0) {
        toks.push(g(t, &m, 1));
        end = end_of(&m);
    }
    if toks.is_empty() {
        return Lead {
            toks,
            rest: t.clone(),
            loose: false,
        };
    }
    let rest = t.rest(end);
    let loose = toks.len() > 1 && !is(&LEAD_END, &rest);
    for x in &mut toks {
        if !is(&RANGE, x)
            && let Some((a, b)) = cap(&ZEROS, x).and_then(|m| m[0])
        {
            *x = cat(&[&x.upto(a), &s("-"), &x.rest(b)]);
        }
    }
    Lead {
        toks,
        rest: cut(&LEAD_SEP, &rest),
        loose,
    }
}

/// A mark `Superseded: <ids> by <ids>`.
#[derive(Clone, Debug)]
struct Mark {
    /// `superseded by U-20` on the row of the id itself.
    row: bool,
    /// The ids before `by`, those the mark starts with, and those after `by`.
    old: Vec<String>,
    first: Vec<String>,
    to: Vec<String>,
    text: S,
}

/// `_marks`: the marks of a text outside quoted words and code; `row`: the ids of the entry it is.
fn marks(t: &S, row: &[String]) -> Vec<Mark> {
    let u = all_to(&QUOTED_OR_CODE, t, " ");
    let mut out = Vec::new();
    let mut put = |head: S, ids: S, st: S| {
        let k = lead(&fmt("{}:", &[&head])).toks;
        let by = if ids.is_empty() {
            s("a later line")
        } else {
            ids.clone()
        };
        out.push(Mark {
            row: false,
            old: ids_in(&head),
            first: k.iter().flat_map(ids_in).collect(),
            to: ids_in(&ids),
            text: fmt("- Superseded: {} by {}{}", &[&head, &by, &st]),
        });
    };
    let mut at = 0;
    // (group 3 is the kind of a range in the ids)
    if let Some(m) = cap(&MARK_FIRST, &u) {
        at = end_of(&m);
        put(g(&u, &m, 1), g(&u, &m, 2), g(&u, &m, 4));
    }
    for m in all_from(&MARK_CLAUSE, &u, at) {
        put(g(&u, &m, 1), g(&u, &m, 2), g(&u, &m, 4));
    }
    if !row.is_empty() {
        let v = match cap(&ROW_LEAD, &u) {
            Some(m) => cat(&[&s(";"), &u.rest(end_of(&m))]),
            None => u,
        };
        for m in all_from(&MARK_ROW, &v, 0) {
            let (to, st) = (g(&v, &m, 1), g(&v, &m, 3));
            out.push(Mark {
                row: true,
                old: row.to_vec(),
                first: row.to_vec(),
                to: ids_in(&to),
                text: fmt("- Superseded: {} by {}{}", &[&s(&row.join(", ")), &to, &st]),
            });
        }
    }
    out
}

// ------------------------------------------------------------------ the items

struct Row {
    /// The section it is in; '' for none of the spec's.
    sec: S,
    line: S,
    head: bool,
}

/// `_sections`.
fn sections(text: &S, o: &Opts) -> Vec<Row> {
    let mut sec = S::default();
    let one = |line: S| {
        let h = heading_sec(&line.0, o).map(S);
        let head = h.is_some();
        if let Some(h) = h {
            sec = h;
        }
        Row {
            sec: sec.clone(),
            line,
            head,
        }
    };
    lines_all(text).into_iter().map(one).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Entry,
    Mark,
    Pointer,
}

/// A line led by ids, a mark or a pointer line, with every line that belongs to it (`_items`).
#[derive(Clone, Debug)]
struct Item {
    /// The index of its first and last line.
    n: usize,
    end: usize,
    sec: S,
    kind: Kind,
    indent: usize,
    toks: Vec<S>,
    /// The tokens that are no range.
    ids: Vec<String>,
    loose: bool,
    /// It is led by one id.
    one: bool,
    /// Every id it is about.
    named: Vec<String>,
    /// The text behind the ids, on one line; its lines; them on one line.
    rest: S,
    text: S,
    flat: S,
    /// Equal items have one key; `norm` is it without the id.
    key: S,
    norm: S,
    /// The item written out.
    full: bool,
    appr: bool,
    marks: Vec<Mark>,
    tag: Option<S>,
}

/// `s/\s*$tag_re//g`.
fn untagged(t: &S, o: &Opts) -> S {
    let Some(tag) = &o.tag else { return t.clone() };
    let mut out = S::default();
    let mut from = 0;
    for (a, b) in idrange::all(tag, &Hay::new(&t.0))
        .iter()
        .filter_map(|m| m[0])
    {
        out.push(&rtrim(&t.at(from, a)));
        from = b;
    }
    if from == 0 {
        return t.clone();
    }
    out.push(&t.rest(from));
    out
}

/// `ledger::_text("- U-0: $rest", $o)`: without check stamps and tags.
fn said(rest: &S, o: &Opts) -> S {
    S(entry_text(&fmt("- U-0: {}", &[rest]).0, &o.tag))
}

fn norm_text(l: &S) -> S {
    cut(&BULLET, &S(norm_line(&l.0).0))
}

/// `_item`: what a line starts; None: no item.
fn item(l: &S, o: &Opts) -> Option<Item> {
    let t = norm_text(l);
    let mut it = Item {
        n: 0,
        end: 0,
        sec: S::default(),
        kind: Kind::Mark,
        indent: cap(&INDENT, l).map_or(0, |m| end_of(&m)),
        toks: Vec::new(),
        ids: Vec::new(),
        loose: false,
        one: false,
        named: Vec::new(),
        rest: t.clone(),
        text: S::default(),
        flat: S::default(),
        key: S::default(),
        norm: S::default(),
        full: false,
        appr: false,
        marks: Vec::new(),
        tag: None,
    };
    if is(&MARK_LINE, &t) {
        return Some(it);
    }
    let k = lead(&t);
    if k.toks.is_empty() {
        it.kind = Kind::Pointer;
        return is(&POINTER, &rtrim(&untagged(&t, o))).then_some(it);
    }
    it.kind = Kind::Entry;
    let alone = k.toks.iter().filter(|x| !is(&RANGE, x));
    it.ids = alone
        .map(|x| String::from_utf8_lossy(&x.0.b).into_owned())
        .collect();
    it.one = k.toks.len() == 1 && it.ids.len() == 1;
    (it.toks, it.rest, it.loose) = (k.toks, k.rest, k.loose);
    Some(it)
}

/// `_items`: the items of the ledger sections, and the index of each other line with content. In a draft
/// the lines of a closed code fence are neither.
fn items(text: &S, o: &Opts, draft: bool) -> (Vec<Item>, Vec<usize>) {
    let rows = sections(text, o);
    let led: HashSet<S> = [&o.user, &o.approvals, &o.decisions]
        .into_iter()
        .flatten()
        .filter(|x| !x.b.is_empty())
        .map(|x| S(x.clone()))
        .collect();
    let mut fenced: HashSet<usize> = HashSet::new();
    if draft {
        let mut open = None;
        for (i, r) in rows.iter().enumerate() {
            if is(&FENCE, &r.line) {
                match open.take() {
                    Some(from) => fenced.extend(from..=i),
                    None => open = Some(i),
                }
            }
        }
    }
    let (mut out, mut other): (Vec<Item>, Vec<usize>) = (Vec::new(), Vec::new());
    // whether the last item still takes lines
    let (mut cur, mut blank) = (false, false);
    for (i, r) in rows.iter().enumerate() {
        if r.head || !led.contains(&r.sec) || fenced.contains(&i) {
            cur = false;
            continue;
        }
        if !nonblank(&r.line) {
            blank = true;
            continue;
        }
        if let Some(mut it) = item(&r.line, o) {
            (it.n, it.end, it.sec) = (i, i, r.sec.clone());
            out.push(it);
            cur = true;
        } else if let Some(c) = out.last_mut().filter(|_| cur) {
            let indent = cap(&INDENT, &r.line).map_or(0, |m| end_of(&m));
            if indent > c.indent || (!blank && !is(&NEW_ITEM, &r.line)) {
                c.end = i;
            } else {
                cur = false;
                other.push(i);
            }
        } else {
            other.push(i);
        }
        blank = false;
    }
    for it in &mut out {
        let l: Vec<&S> = rows[it.n..=it.end].iter().map(|r| &r.line).collect();
        finish(it, &l, o);
    }
    (out, other)
}

/// What is read of an item once all its lines are known.
fn finish(it: &mut Item, l: &[&S], o: &Opts) {
    it.text = join("\n", l.iter().copied());
    let more = join(" ", l[1..].iter().copied());
    let line = |x: &S| {
        let x = flat(&fmt("{} {}", &[x, &more]));
        let n = x.size();
        if x.0.b.ends_with(b" ") {
            x.upto(n - 1)
        } else {
            x
        }
    };
    (it.flat, it.rest) = (line(l[0]), line(&it.rest));
    it.norm = said(&it.rest, o).lc();
    let kind = match it.kind {
        Kind::Entry => "entry",
        Kind::Mark => "mark",
        Kind::Pointer => "pointer",
    };
    it.key = fmt("{}|{}|{}", &[&s(kind), &join(",", &it.toks), &it.norm]);
    it.full = it.kind == Kind::Entry && full(&it.toks[0], &it.rest);
    it.named = it.toks.iter().flat_map(ids_in).collect();
    // `U-2: done · U-3: done` is a line of several ids too
    if !it.full && is(&MORE_IDS, &it.rest) {
        it.one = false;
        for c in clauses(&it.rest) {
            it.named.extend(lead(&c).toks.iter().flat_map(ids_in));
        }
    }
    let there = o.approvals.as_ref().is_some_and(|a| util::eq(a, &it.sec.0));
    it.appr = it.kind == Kind::Entry && (there || approval(it));
    let own: &[String] = if it.kind == Kind::Entry { &it.ids } else { &[] };
    it.marks = marks(&it.flat, own);
    it.tag = o.tag.as_ref().and_then(|tag| {
        let m = idrange::captures(tag, &Hay::new(&it.flat.0), 0)?;
        group(&it.flat.0, &m, 0).map(S)
    });
}

/// `_full`: an item written out has the template's form of its kind.
fn full(tok: &S, rest: &S) -> bool {
    let rest = cut(&STRUCK, rest);
    if tok.0.b.starts_with(b"U-") {
        return is(&FULL_USER, &rest);
    }
    let rest = all_to(&QUOTED, &rest, "\"");
    is(&FULL_BECAUSE, &rest) || tok.0.b.starts_with(b"X-") && is(&FULL_OPTION, &rest)
}

/// `_approval`: a U- line outside Approvals that reads as one.
fn approval(it: &Item) -> bool {
    it.toks[0].0.b.starts_with(b"U-")
        && (is(&APPROVAL, &it.rest) || is(&APPROVAL_PARTS, &all_to(&QUOTED, &it.rest, " ")))
}

/// `_clauses`: `done · U-3: done` as `done` and `U-3: done`.
fn clauses(t: &S) -> Vec<S> {
    split(&CLAUSES, t)
}

/// `_each`: an item written out under several ids as one line an id; none for any other line.
fn each(it: &Item) -> Vec<(String, S)> {
    if it.kind != Kind::Entry
        || it.one
        || !it.full
        || it.loose
        || it.appr
        || it.toks.len() != it.ids.len()
    {
        return Vec::new();
    }
    let l = it.text.lines();
    let indent = cap(&INDENT, &l[0]).map(|m| g(&l[0], &m, 1));
    let indent = indent.unwrap_or_default();
    let rest = lead(&norm_text(&l[0])).rest;
    let one = |i: &String| {
        let first = fmt("{}- {}: {}", &[&indent, &s(i), &rest]);
        let all = std::iter::once(&first).chain(&l[1..]);
        (i.clone(), join("\n", all))
    };
    it.ids.iter().map(one).collect()
}

/// `_split`: the text with one line an id for each item under several ids whose key is not in `stay`, and
/// the index of the line each of its lines comes from.
fn one_line_each(text: &S, stay: &HashSet<S>, o: &Opts, draft: bool) -> (S, Vec<usize>) {
    let mut at: HashMap<usize, (usize, Vec<S>)> = HashMap::new();
    for it in items(text, o, draft).0 {
        let l = if stay.contains(&it.key) {
            Vec::new()
        } else {
            each(&it)
        };
        if !l.is_empty() {
            at.insert(it.n, (it.end, l.into_iter().map(|x| x.1).collect()));
        }
    }
    let l = lines_all(text);
    let (mut new, mut from) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < l.len() {
        let end = match at.remove(&i) {
            Some((end, x)) => {
                new.extend(x.iter().flat_map(S::lines));
                end
            }
            None => {
                new.push(l[i].clone());
                i
            }
        };
        from.resize(new.len(), i);
        i = end + 1;
    }
    (join("\n", &new), from)
}

fn keys(l: &[Item]) -> HashSet<S> {
    let l = l.iter().filter(|i| !i.appr);
    l.map(|i| i.key.clone()).collect()
}

/// `one_id`: both texts with one line an id for an item written out under several (a draft's line that the
/// base has too stays), and the draft's line index of each line.
pub fn one_id(base: &S, draft: &S, o: &Opts) -> (S, S, Vec<usize>) {
    let stay = keys(&items(base, o, false).0);
    let (d, from) = one_line_each(draft, &stay, o, true);
    (one_line_each(base, &HashSet::new(), o, false).0, d, from)
}

// ------------------------------------------------------------------ what may not be written

/// The options of a merge: the spec's, and what the caller knows of the two texts.
#[derive(Clone, Copy)]
pub struct With<'a> {
    pub o: &'a Opts,
    /// Whether the lint would refuse the text.
    pub bad: &'a dyn Fn(&S) -> bool,
    /// The name of the base's file, and how many lines stand before the base's text in it.
    pub file: &'a S,
    pub at: usize,
}

/// `place`: where a line of the base stands.
pub fn place(n: usize, w: &With) -> S {
    fmt("line {} of {}", &[&s(&(n + w.at).to_string()), w.file])
}

/// `_held`, `_held_line`: what stands for a text that may not be written.
fn held(n: usize, w: &With) -> S {
    fmt(
        "withheld: a secret or a private path is in it; the old text is {}",
        &[&place(n, w)],
    )
}

fn held_line(toks: &[S], n: usize, w: &With) -> S {
    let ids = if toks.is_empty() {
        S::default()
    } else {
        fmt("{}: ", &[&join(", ", toks)])
    };
    fmt("- {}{}", &[&ids, &held(n, w)])
}

/// `unfold`: the text with each withheld line as it was (`line`: of a file, by its number), only to compare
/// items: never for a file or a message.
pub fn unfold(text: &S, mut line: impl FnMut(&S, usize) -> Option<S>) -> S {
    let one = |l: S| {
        let Some(m) = cap(&WITHHELD, &l) else {
            return l;
        };
        let n = usize::try_from(g(&l, &m, 1).num()).unwrap_or(0);
        line(&g(&l, &m, 2), n).unwrap_or(l)
    };
    let l: Vec<S> = lines_all(text).into_iter().map(one).collect();
    join("\n", &l)
}

// ------------------------------------------------------------------ what a new line must still hold

/// `_fold`.
fn fold(t: &S) -> S {
    flat(&straight(&t.lc()))
}

/// `tr/“”„«»/"""""/`.
fn straight(t: &S) -> S {
    if !t.0.utf8 {
        // of the five only « and » are one byte
        let b = t.0.b.iter();
        let b = b.map(|c| if matches!(c, 0xab | 0xbb) { b'"' } else { *c });
        return S(PStr {
            b: b.collect(),
            utf8: false,
        });
    }
    match std::str::from_utf8(&t.0.b) {
        Ok(x) => S(PStr::chars(&x.replace(['“', '”', '„', '«', '»'], "\""))),
        Err(_) => all_to(&MARKS, t, "\""),
    }
}

static MARKS: LazyLock<Pat> = LazyLock::new(|| re("", "[“”„«»]"));

/// `_parts`: what an entry says itself, then each text kept from before.
fn parts(it: &Item, o: &Opts) -> Vec<S> {
    let t = if it.ids.first().is_some_and(|i| is_user(i)) {
        said(&it.rest, o)
    } else {
        untagged(&it.rest, o)
    };
    split(&KEPT, &t)
}

/// `_core`: a part without an ask's status.
fn core(p: &S) -> S {
    if !is(&IS_ASK, p) {
        return p.clone();
    }
    match cap(&ASK_STATUS, p) {
        Some(m) => {
            let (a, b) = m[0].expect("a match");
            cat(&[&p.upto(a), &g(p, &m, 1), &p.rest(b)])
        }
        None => p.clone(),
    }
}

/// `_clause`: the clause of a text that holds a quoted text.
fn clause(t: &S, q: &S) -> S {
    let l = CLAUSE.run(&t.0);
    let mut l = l.iter().map(|m| g(t, m, 1));
    l.find(|c| c.has(q)).unwrap_or_else(|| q.clone())
}

/// `_missing`: what the lines `new` of the draft lack of a base entry: its whole text when none of them
/// writes the item out, and each quoted text of a U- entry; and how many of those may not be written.
fn missing(b: &Item, new: &[&Item], full_line: bool, w: &With) -> (Vec<S>, usize) {
    let user = is_user(&b.ids[0]);
    let folded: Vec<S> = new.iter().map(|n| fold(&n.rest)).collect();
    let mut have = join("\n", &folded);
    let p = parts(b, w.o);
    let (mut out, mut hid) = (Vec::new(), 0);
    // the first of the texts that may be written: a quoted text with its clause, else alone
    let mut put = |have: &mut S, l: &[S]| match l.iter().find(|t| !(w.bad)(t)) {
        Some(t) => {
            have.add("\n");
            have.push(&fold(t));
            out.push(t.clone());
        }
        None => hid += 1,
    };
    for (n, part) in p.iter().enumerate() {
        let c = cut(&ASK_QUOTE, &core(part));
        // an old remark goes when a newer one takes its place
        if !full_line
            && (n > 0 || p.len() == 1 || full(&s(&b.ids[0]), part))
            && nonblank(&c)
            && !have.has(&fold(&c))
        {
            put(&mut have, std::slice::from_ref(&c));
        }
        if !user {
            continue;
        }
        for (k, m) in QUOTED.all(&part.0).iter().enumerate() {
            let q = g(part, m, 0);
            if is(&EMPTY_QUOTE, &q) || have.has(&fold(&q)) {
                continue;
            }
            let whole = c.index(&q).filter(|_| k == 0).map(|i| c.rest(i));
            let l: Vec<S> = whole.into_iter().chain([clause(part, &q), q]).collect();
            put(&mut have, &l);
        }
    }
    (out, hid)
}

/// `ids`: the ids that lead the entries of the text's ledger sections.
pub fn ids(text: &S, o: &Opts) -> Vec<String> {
    let l = items(text, o, false).0.into_iter();
    let l = l.filter(|i| i.kind == Kind::Entry && !i.appr && !i.loose);
    unique(l.flat_map(|i| i.ids))
}

fn unique(l: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let l = l.into_iter();
    l.filter(|i| seen.insert(i.clone())).collect()
}

fn holds_mark(l: &[Mark], m: &Mark) -> bool {
    let has = |set: &[String], want: &[String]| want.iter().all(|i| set.contains(i));
    l.iter().any(|x| has(&x.old, &m.old) && has(&x.to, &m.to))
}

// ------------------------------------------------------------------ merge

/// A line that goes into the draft.
#[derive(Clone, Debug)]
struct Add {
    text: S,
    sec: Option<S>,
    ids: Vec<String>,
}

/// A base line that may not be written: the id (or `line <n>`) and the line in the base, from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub name: String,
    pub n: usize,
}

/// What the written text lacks of a base line ([`verify`]).
#[derive(Clone, Debug)]
pub struct Lost {
    /// An id, `line <n>` or `mark of <id>`.
    pub name: String,
    pub n: usize,
    pub sec: Option<S>,
    pub text: S,
    pub appr: bool,
}

/// merge's answer.
#[derive(Clone, Debug, Default)]
pub struct Merged {
    pub text: S,
    add: Vec<Add>,
    pub carried: Vec<String>,
    pub words: Vec<String>,
    pub retired: Vec<String>,
    /// Approvals the draft left out: the usable ones, the others.
    pub dropped: Vec<String>,
    pub dropped_used: Vec<String>,
    /// Ids of which only an ask's status or a check stamp changed.
    pub state: Vec<String>,
    pub withheld: Vec<Held>,
    pub renumbered: Vec<(String, String)>,
    /// An id with another text, and the draft's line.
    pub changed: Vec<(String, usize)>,
    /// Base lines that leave and have no id.
    pub unnumbered: Vec<usize>,
    /// `<base line> <id>`: the list that names this row's id.
    told: HashMap<String, &'static str>,
}

impl Merged {
    /// The text of the line put in last.
    pub fn last_added(&self) -> Option<&S> {
        self.add.last().map(|a| &a.text)
    }
}

#[derive(Default)]
struct Edit {
    words: Vec<S>,
    tag: Option<S>,
}

/// A merge while it is made.
struct Merge<'a> {
    w: With<'a>,
    r: Merged,
    once: HashSet<String>,
    ended: HashSet<String>,
    was: HashSet<String>,
    marks: Vec<Mark>,
}

/// Of a base row what a line put back needs.
struct Of<'a> {
    n: usize,
    sec: &'a S,
    toks: &'a [S],
    named: &'a [String],
    marks: &'a [Mark],
}

impl Item {
    fn of(&self) -> Of<'_> {
        Of {
            n: self.n,
            sec: &self.sec,
            toks: &self.toks,
            named: &self.named,
            marks: &self.marks,
        }
    }
}

impl Merge<'_> {
    fn say(&mut self, kind: &'static str, l: &[String]) {
        for i in l {
            if !self.once.insert(format!("{kind} {i}")) {
                continue;
            }
            let to = match kind {
                "carried" => &mut self.r.carried,
                "words" => &mut self.r.words,
                "retired" => &mut self.r.retired,
                "dropped" => &mut self.r.dropped,
                "dropped_used" => &mut self.r.dropped_used,
                _ => &mut self.r.state,
            };
            to.push(i.clone());
        }
    }

    /// The same for an old text that does not come back as it was.
    fn tell(&mut self, n: usize, kind: &'static str, l: &[String]) {
        for i in l {
            self.r.told.insert(format!("{} {i}", n + 1), kind);
        }
        if !matches!(kind, "withheld" | "changed" | "renumbered" | "anew") {
            self.say(kind, l);
        }
    }

    /// Whether a note stands for the text; what a mark ends needs none (an older mark ends no U- item: it
    /// stays beside the mark).
    fn hold(&mut self, n: usize, l: &[String]) -> bool {
        let binds = |i: &String| !self.ended.contains(i) && (is_user(i) || !self.was.contains(i));
        if !l.iter().any(binds) {
            self.tell(n, "retired", l);
            return false;
        }
        let mut all = l.to_vec();
        all.push(format!("line {}", n + 1));
        self.tell(n, "withheld", &all);
        let held = l.iter().map(|i| Held {
            name: i.clone(),
            n: n + 1,
        });
        self.r.withheld.extend(held);
        true
    }

    fn add(&mut self, mut text: S, sec: Option<S>, b: &Of, ids: Vec<String>) {
        let name = if ids.is_empty() {
            vec![format!("line {}", b.n + 1)]
        } else {
            ids.clone()
        };
        if (self.w.bad)(&text) {
            // `U-7: done · U-8: …` starts with one of its ids
            let mut seen: HashSet<String> = b.toks.iter().flat_map(ids_in).collect();
            let named = b.named.iter();
            let more: Vec<String> = named
                .filter(|i| seen.insert((*i).clone()))
                .cloned()
                .collect();
            if !self.hold(b.n, &[name, more.clone()].concat()) {
                return;
            }
            let mut toks = b.toks.to_vec();
            toks.extend(more.iter().map(|i| s(i)));
            text = held_line(&toks, b.n + 1, &self.w);
        } else {
            self.say("carried", &name);
        }
        self.r.add.push(Add { text, sec, ids });
    }

    /// The marks of a row that leaves, as lines of their own; `own`: those the text has too.
    fn hand_over(&mut self, b: &Of, own: bool) {
        for m in b.marks {
            if !own && holds_mark(&self.marks, m) {
                continue;
            }
            self.marks.push(m.clone());
            let o = self.w.o;
            let user = o
                .user
                .as_ref()
                .map_or(b.sec.is_empty(), |u| util::eq(u, &b.sec.0));
            let sec = if user { &o.user } else { &o.decisions };
            let mut t = m.text.clone();
            if (self.w.bad)(&t) {
                t = s(&format!(
                    "- Superseded: {} by {}",
                    m.old.join(", "),
                    m.to.join(", ")
                ));
            }
            self.add(t, sec.clone().map(S), b, m.old.clone());
        }
    }
}

/// `ledger::_quote($x->{flat}) // ''`.
fn words_of(it: &Item) -> S {
    quote(&it.flat.0).map(S).unwrap_or_default()
}

/// The base's item under several ids as one item an id.
fn apart(b: &Item, l: Vec<(String, S)>) -> Vec<Item> {
    let one = |(i, t): (String, S)| Item {
        toks: vec![s(&i)],
        named: vec![i.clone()],
        one: true,
        flat: flat(&t),
        key: fmt("entry|{}|{}", &[&s(&i), &b.norm]),
        text: t,
        ids: vec![i],
        ..b.clone()
    };
    l.into_iter().map(one).collect()
}

/// merge: the draft with what it left out of the base.
pub fn merge(base: Option<&S>, draft: &S, w: &With) -> Merged {
    let o = w.o;
    let Some(base) = base.filter(|b| nonblank(b)) else {
        return Merged {
            text: draft.clone(),
            ..Merged::default()
        };
    };
    let (bi, bo) = items(base, o, false);
    let bkey = keys(&bi);
    let (draft, drawn_from) = one_line_each(draft, &bkey, o, true);
    let (di, d_other) = items(&draft, o, true);
    let (bl, dl) = (base.lines(), draft.lines());
    let bsec = sections(base, o);
    // the draft's lines of one id; the ask status a line of several ids gives each
    let mut dkey: HashMap<&S, usize> = HashMap::new();
    let mut dnorm: HashMap<&S, usize> = HashMap::new();
    let mut new: HashMap<&String, Vec<usize>> = HashMap::new();
    let mut remark: HashMap<String, S> = HashMap::new();
    let mut appr: HashMap<&String, usize> = HashMap::new();
    let mut drawn: Vec<Mark> = Vec::new();
    for (k, d) in di.iter().enumerate() {
        drawn.extend(d.marks.iter().cloned());
        if d.appr {
            for i in &d.ids {
                appr.entry(i).or_insert(k);
            }
            continue;
        }
        dkey.entry(&d.key).or_insert(k);
        if d.kind != Kind::Entry || d.loose || bkey.contains(&d.key) {
            continue;
        }
        if d.full {
            if d.one {
                dnorm.entry(&d.norm).or_insert(k);
                new.entry(&d.ids[0]).or_default().push(k);
            }
            continue;
        }
        if d.one {
            new.entry(&d.ids[0]).or_default().push(k);
            continue;
        }
        let c = clauses(&d.rest);
        let first = (d.toks.clone(), c.first().cloned().unwrap_or_default());
        let more = c.iter().skip(1).map(|x| {
            let l = lead(x);
            (l.toks, l.rest)
        });
        for (toks, t) in std::iter::once(first).chain(more) {
            if let Some(m) = cap(&NOTE_STATUS, &t) {
                for i in toks.iter().flat_map(ids_in) {
                    remark.entry(i).or_insert_with(|| g(&t, &m, 1));
                }
            }
        }
    }
    // a mark can also stand in a line without an id
    drawn.extend(d_other.iter().flat_map(|&i| marks(&dl[i], &[])));
    let ended: HashSet<String> = drawn
        .iter()
        .filter(|m| !m.row)
        .flat_map(|m| m.first.iter().cloned())
        .collect();
    let before: Vec<&Mark> = bi.iter().flat_map(|b| &b.marks).collect();
    let was: HashSet<String> = before.iter().flat_map(|m| m.old.iter().cloned()).collect();
    let mut by: HashMap<String, String> = HashMap::new();
    for m in drawn.iter().chain(before.iter().copied()) {
        for i in m.first.iter().filter(|_| !m.to.is_empty()) {
            by.entry(i.clone()).or_insert_with(|| m.to.join(", "));
        }
    }
    // a mark line of the base comes back itself (or the draft has it), so no entry hands over the same
    let lines = bi.iter().filter(|b| b.kind == Kind::Mark);
    let marks_now = drawn.iter().chain(lines.flat_map(|b| &b.marks)).cloned();
    let mut x = Merge {
        w: *w,
        r: Merged::default(),
        once: HashSet::new(),
        ended,
        was,
        marks: marks_now.collect(),
    };
    let mut edit: BTreeMap<usize, Edit> = BTreeMap::new();
    // an item of the base under several ids is one item an id once the draft says anything of one of them, or
    // when it may not be put back
    let mut all: Vec<Item> = Vec::new();
    for b in &bi {
        let touched = |i: &String| new.contains_key(i) || x.ended.contains(i);
        let l = if !dkey.contains_key(&b.key) && (b.ids.iter().any(touched) || (w.bad)(&b.text)) {
            each(b)
        } else {
            Vec::new()
        };
        if l.is_empty() {
            all.push(b.clone());
        } else {
            all.extend(apart(b, l));
        }
    }
    let decisions = o.decisions.clone().map(S);
    let mut notes: Vec<(&Item, Option<S>)> = Vec::new();
    for b in &all {
        if b.appr {
            // the draft's approval of that id is the same one when it has the same words
            let q = words_of(b);
            let have = b.ids.iter().filter(|i| appr.contains_key(i));
            let have: Vec<String> = have.cloned().collect();
            let same = |i: &String| appr.get(i).is_some_and(|&d| words_of(&di[d]) == q);
            let gone: Vec<String> = b.ids.iter().filter(|i| !same(i)).cloned().collect();
            x.say("state", &have);
            let unusable = b.tag.is_some()
                || is(&CONTEXT_ONLY, &b.flat)
                || is(&USED, &b.flat) && !is(&STANDING, &b.flat);
            for i in &gone {
                let over = unusable || x.ended.contains(i) || x.was.contains(i);
                let kind = if over { "dropped_used" } else { "dropped" };
                x.tell(b.n, kind, std::slice::from_ref(i));
            }
            if !gone.is_empty() || !dkey.contains_key(&b.key) {
                x.hand_over(&b.of(), false);
            }
            continue;
        }
        if b.kind == Kind::Mark {
            let m = b.marks.first();
            if dkey.contains_key(&b.key) || m.is_some_and(|m| holds_mark(&drawn, m)) {
                continue;
            }
            if m.is_some() && (w.bad)(&b.text) {
                x.hand_over(&b.of(), true);
                continue;
            }
            let ids = m.map_or_else(|| ids_in(&b.text), |m| m.old.clone());
            x.add(b.text.clone(), Some(b.sec.clone()), &b.of(), ids);
            continue;
        }
        if let Some(&d) = dkey.get(&b.key) {
            if di[d].text != b.text {
                // a refreshed check stamp
                x.say("state", &b.ids);
            }
            if let (Some(t), None) = (&b.tag, &di[d].tag) {
                edit.entry(di[d].n).or_default().tag = Some(t.clone());
            }
            continue;
        }
        let user = b.toks.first().is_some_and(|t| t.0.b.starts_with(b"U-"));
        let to = match b.kind {
            Kind::Pointer => Some(b.sec.clone()),
            _ if user => o.user.clone().map(S),
            _ => decisions.clone(),
        };
        let lines: Vec<&Item> = match b.ids.first().filter(|_| b.one) {
            Some(i) => new.get(i).into_iter().flatten().map(|&d| &di[d]).collect(),
            None => Vec::new(),
        };
        // a U- line with every quoted text of the old line is the item too, wherever they stand in it
        let quotes: Vec<S> = if user {
            QUOTED
                .all(&b.rest.0)
                .iter()
                .map(|m| fold(&g(&b.rest, m, 0)))
                .collect()
        } else {
            Vec::new()
        };
        let holds = |n: &&&Item| {
            let t = || fold(&n.rest);
            n.full || !quotes.is_empty() && quotes.iter().all(|q| t().has(q))
        };
        let full_line: Option<&Item> = lines.iter().find(holds).copied();
        let leaves = !b.ids.is_empty()
            && b.ids.len() == b.toks.len()
            && full_line.is_none()
            && !b.ids.iter().any(|i| is_user(i) || !x.ended.contains(i));
        if leaves {
            x.tell(b.n, "retired", &b.ids);
            x.hand_over(&b.of(), false);
            continue;
        }
        if user && full_line.is_none() {
            let now = |i: &&String| x.ended.contains(*i) && !x.was.contains(*i);
            let l: Vec<String> = b.ids.iter().filter(now).cloned().collect();
            x.say("retired", &l);
        }
        if b.kind == Kind::Entry && !b.one && !b.full {
            notes.push((b, to));
            continue;
        }
        if !b.one {
            x.add(b.text.clone(), to, &b.of(), b.ids.clone());
            continue;
        }
        let i = &b.ids[0];
        let only = std::slice::from_ref(i);
        if lines.is_empty() {
            if let Some(&d) = dnorm.get(&b.norm) {
                x.r.renumbered.push((i.clone(), di[d].ids[0].clone()));
                x.tell(b.n, "renumbered", only);
                x.hand_over(&b.of(), false);
                continue;
            }
            // an ask still open whose end stands on another line gets that status, so it is not open again
            let st = if x.ended.contains(i) || x.was.contains(i) {
                by.get(i).map(|t| s(&format!("superseded by {t}")))
            } else {
                remark.get(i).cloned()
            };
            let mut t = b.text.clone();
            if let Some(st) = st.filter(|_| is(&IS_ASK, &b.rest))
                && let Some(m) = cap(&OPEN_STATUS, &t)
            {
                let (head, tail) = (g(&t, &m, 1), t.rest(end_of(&m)));
                t = fmt("{}status {}; was: {}", &[&head, &st, &tail]);
            }
            x.add(t, to, &b.of(), b.ids.clone());
            continue;
        }
        // the draft has a line of the item: it is the item now, and takes what it lacks of the old text
        let d = full_line.unwrap_or(lines[0]);
        x.hand_over(&b.of(), false);
        if let (Some(t), None) = (&b.tag, &d.tag) {
            edit.entry(d.n).or_default().tag = Some(t.clone());
        }
        let (mut keep, mut hid) = missing(b, &lines, full_line.is_some(), w);
        // what may not be written needs no note when the item written out quotes a new text in its place
        let mut old: HashSet<S> = quotes.into_iter().collect();
        let clean = match full_line.filter(|_| user) {
            Some(f) => {
                let l = QUOTED.all(&f.rest.0);
                let l = l.iter().map(|m| fold(&g(&f.rest, m, 0)));
                l.filter(|q| old.insert(q.clone()) && !is(&EMPTY_QUOTE, q))
                    .count()
            }
            None => 0,
        };
        let anew = hid > 0 && hid <= clean;
        if anew {
            hid = 0;
        }
        if !keep.is_empty() {
            x.tell(b.n, "words", only);
        }
        if hid > 0 && x.hold(b.n, only) {
            keep.push(held(b.n + 1, w));
        }
        if anew {
            x.tell(b.n, "anew", only);
        }
        let done = !keep.is_empty() || hid > 0;
        let head = if user {
            "words kept: {}"
        } else {
            "earlier text: {}"
        };
        let keep = keep.iter().map(|k| fmt(head, &[k]));
        edit.entry(d.n).or_default().words.extend(keep);
        if done {
            // (hid: ended, so named as retired)
            continue;
        }
        let ask = |it: &Item| fold(&core(&parts(it, o).into_iter().next().unwrap_or_default()));
        if is(&IS_ASK, &b.rest) && ask(b) == ask(d) {
            x.say("state", only);
            continue;
        }
        if !anew {
            x.tell(b.n, "changed", only);
        }
        if x.once.insert(format!("c {i}")) {
            x.r.changed.push((i.clone(), drawn_from[d.n] + 1));
        }
    }
    // a note stays while nothing changed: until the draft ends or writes anew each id it speaks of
    let old: HashSet<&S> = bi.iter().map(|b| &b.key).collect();
    let mut wrote = x.ended.clone();
    let anew = di.iter().filter(|d| d.one && !old.contains(&d.key));
    wrote.extend(anew.map(|d| d.ids[0].clone()));
    for (b, to) in notes {
        if b.named.iter().any(|i| !wrote.contains(i)) {
            x.add(b.text.clone(), to, &b.of(), b.ids.clone());
            continue;
        }
        x.r.unnumbered.push(b.n + 1);
        x.hand_over(&b.of(), false);
    }
    let have: HashSet<S> = dl.iter().map(rtrim).collect();
    for i in bo {
        let v = rtrim(&bl[i]);
        if have.contains(&v) || is(&BOX, &v) {
            continue;
        }
        let row = Of {
            n: i,
            sec: &bsec[i].sec,
            toks: &[],
            named: &[],
            marks: &marks(&v, &[]),
        };
        x.hand_over(&row, false);
        if !is_none(&v, o) {
            x.r.unnumbered.push(i + 1);
        }
    }
    let mut r = x.r;
    for l in [
        &mut r.carried,
        &mut r.words,
        &mut r.retired,
        &mut r.dropped,
        &mut r.dropped_used,
    ] {
        l.sort_by(|a, b| place_of(a).cmp(&place_of(b)));
    }
    r.withheld.sort_by(|a, b| {
        let c = place_of(&a.name).cmp(&place_of(&b.name));
        c.then(a.n.cmp(&b.n))
    });
    r.text = write(&draft, &di, &edit, &r.add, o);
    r
}

/// `ledger::_ord($i) || 9e9`.
fn place_of(i: &str) -> Place {
    match ord(i) {
        n if n.0 == 0 => Place::whole(9_000_000_000),
        n => n,
    }
}

/// `_none`: a line that only says that there is nothing.
fn is_none(v: &S, o: &Opts) -> bool {
    let v = all_to(&NONE_TRIM, v, "");
    is(&NONE, &v) || o.none.iter().any(|r| hit(r, &v))
}

/// `%RANK`.
fn rank(id: &[u8]) -> usize {
    match id.first() {
        Some(b'U') => 1,
        Some(b'D') => 2,
        Some(b'X') => 3,
        _ => 0,
    }
}

/// `_write`: the draft with its edited lines and the added items: an entry goes behind the section's last
/// entry of its kind, else before the first entry of a later kind or mark, else to the end, as marks and
/// pointers do; a lone none-form gives way; a missing section goes before the next one.
fn write(draft: &S, di: &[Item], edit: &BTreeMap<usize, Edit>, add: &[Add], o: &Opts) -> S {
    let mut l = lines_all(draft);
    let nl = l.last().is_some_and(S::is_empty);
    if nl {
        l.pop();
    }
    for (&n, e) in edit {
        // words go to the item's first line; behind its last one when a quote runs over the line's end
        let marks = l[n].0.b.iter().filter(|c| **c == b'"').count();
        let last = || di.iter().rev().find(|d| d.n == n).map_or(n, |d| d.end);
        let at = if marks % 2 == 1 { last() } else { n };
        l[at] = rtrim(&l[at]);
        for w in &e.words {
            l[at].push(&fmt(" — {}", &[w]));
        }
        if let Some(t) = &e.tag {
            l[at].push(&fmt(" {}", &[t]));
        }
    }
    let rows = sections(&join("\n", &l), o);
    let mut before: BTreeMap<usize, Vec<S>> = BTreeMap::new();
    let mut drop: HashSet<usize> = HashSet::new();
    let secs = [&o.user, &o.decisions].into_iter().flatten();
    for sec in secs.filter(|x| !x.b.is_empty()).map(|x| S(x.clone())) {
        let a: Vec<&Add> = add
            .iter()
            .filter(|a| a.sec.as_ref() == Some(&sec))
            .collect();
        if a.is_empty() {
            continue;
        }
        let inside: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].sec == sec).collect();
        let Some(&first) = inside.first() else {
            let w = o.sections.iter().position(|x| util::eq(x, &sec.0));
            let later = &o.sections[w.map_or(o.sections.len(), |w| w + 1)..];
            let opens = |r: &Row| r.head && later.iter().any(|x| util::eq(x, &r.sec.0));
            let at = rows.iter().position(opens).unwrap_or(l.len());
            let to = before.entry(at).or_default();
            to.push(sec);
            to.extend(a.iter().map(|a| a.text.clone()));
            continue;
        };
        let full = |i: &usize| !rows[*i].head && nonblank(&l[*i]);
        let body: Vec<usize> = inside.iter().copied().filter(full).collect();
        let end = 1 + body.last().copied().unwrap_or(first);
        if let [one] = body[..]
            && is_none(&l[one], o)
        {
            drop.insert(one);
        }
        let own: Vec<&Item> = di.iter().filter(|d| d.sec == sec).collect();
        let mut places: HashMap<u8, usize> = HashMap::new();
        for a in a {
            let kind = a.ids.first().and_then(|i| i.bytes().next());
            let line = a.text.lines().into_iter().next().unwrap_or_default();
            let entry = || item(&line, o).is_some_and(|i| i.kind == Kind::Entry);
            let at = match kind.filter(|_| entry()) {
                None => end,
                Some(k) => *places.entry(k).or_insert_with(|| {
                    let of = |d: &&&Item| {
                        d.kind == Kind::Entry
                            && d.toks.first().is_some_and(|t| t.0.b.first() == Some(&k))
                    };
                    let later = |d: &&&Item| {
                        d.kind == Kind::Mark
                            || d.kind == Kind::Entry
                                && d.toks.first().map_or(1, |t| rank(&t.0.b)) > rank(&[k])
                    };
                    match (own.iter().rev().find(of), own.iter().find(later)) {
                        (Some(last), _) => last.end + 1,
                        (None, Some(next)) => next.n,
                        (None, None) => end,
                    }
                }),
            };
            before.entry(at).or_default().push(a.text.clone());
        }
    }
    let mut out: Vec<S> = Vec::new();
    for i in 0..=l.len() {
        out.extend(before.remove(&i).unwrap_or_default());
        if i < l.len() && !drop.contains(&i) {
            out.push(l[i].clone());
        }
    }
    let mut t = join("\n", &out);
    if nl {
        t.add("\n");
    }
    t
}

// ------------------------------------------------------------------ the second reader

/// verify's own patterns.
mod own {
    use super::{LazyLock, Pat, of};
    pats! {
        NOT_LETTER = "" r"[^a-z]+";
        EDGE_BLANK = "" r"\A | \z";
        HEADING = "" r"\A(#{1,4})\s";
        ROW = "" r#"\A(?:[0-9]{1,3}[.)])?[^\w"“„«]*(?=[UDX]-[0-9])"#;
        ROW_ID = "" r"(?:\s|[,\/&+]|(?:and|or)\b)*([UDX])-([0-9]+)\b[*_)\]]*";
        INDENTED = "" r"\A\s";
        STARTS = "" r"\A(?:[-*+|<⟪]|[0-9]+[.)]\s|```|~~~)";
        TAGS = "" r"\s*\[(?:verified|from) [^\]]*\]";
        CHECKED = "" r"\s*\(?\b(?:checked|verified) [0-9]{4}-[0-9-]+(?:[ t][0-9:]+)?(?: ?(?:z|[+-][0-9:]+))?\)?";
        MARK = "i" r"(?:\A\W*(?:[UDX]-[0-9]+\W+)?|[;.,(|·—–]\W*)superseded\W+([UDX]-[0-9][^;]*?)\s+by\s+([UDX]-[0-9][^(;.]*)";
        OWN_MARK = "i" r"\bsuperseded\s+by\s+([UDX]-[0-9][^(;.]*)";
        BOX = "" r"\A⟪";
        NONE = "i" r"\A(?:[-*]\s+)?none(?: stated)?\W*\z";
        IDS = "" r#"\A.*?[udx]-[0-9]+[^\w"]*(?:(?:and |or )?[udx]-[0-9]+[^\w"]*)*"#;
        CLAUSES = "" r";|\||·|\s(?:—|–|--?)(?=\s)";
        EDGES = "" r"\A\s+|\s+\z";
        WORD = "" r"\w";
        STATUS = "" r"\Astatus\b";
    }
}

/// A row of a text: a line led by ids, with its lines.
struct Read {
    /// The number of its first line.
    n: usize,
    ids: Vec<String>,
    sec: usize,
    lines: Vec<S>,
    raw: Vec<S>,
}

fn heading_name(t: &S) -> S {
    let t = all_to(&own::NOT_LETTER, &t.lc(), " ");
    all_to(&own::EDGE_BLANK, &t, "")
}

const APPROVALS: usize = 2;

/// verify's `$pick`; `want`: the names of User constraints, Decisions and Approvals.
fn pick(text: &S, want: &[(S, usize)]) -> Vec<Read> {
    let (mut on, mut blank) = (None, false);
    let mut out: Vec<Option<Read>> = Vec::new();
    for (i, l) in text.lines().iter().enumerate() {
        if let Some(m) = cap(&own::HEADING, l) {
            let h = heading_name(l);
            let hit = want.iter().find(|(w, _)| h.index(w) == Some(0));
            if hit.is_some() || g(l, &m, 1).size() == 2 {
                on = hit.map(|x| x.1);
            }
            out.push(None);
            continue;
        }
        if !nonblank(l) {
            blank = true;
            continue;
        }
        let Some(sec) = on else { continue };
        let t = all_to(&own::EDGES, l, "");
        let mut ids = Vec::new();
        if let Some(m) = cap(&own::ROW, &t) {
            let t = t.rest(end_of(&m));
            for m in own::ROW_ID.run(&t.0) {
                let word = |i| String::from_utf8_lossy(&g(&t, &m, i).0.b).into_owned();
                ids.push(id(&word(1), &word(2)));
            }
        }
        let goes_on = || is(&own::INDENTED, l) || !blank && !is(&own::STARTS, &t);
        match out.last_mut() {
            Some(Some(last)) if ids.is_empty() && goes_on() => {
                last.lines.push(t);
                last.raw.push(l.clone());
            }
            _ => out.push(Some(Read {
                n: i + 1,
                ids,
                sec,
                lines: vec![t],
                raw: vec![l.clone()],
            })),
        }
        blank = false;
    }
    out.into_iter().flatten().collect()
}

fn bare(t: &S) -> S {
    let t = flat(&straight(&t.lc()));
    all_to(&own::CHECKED, &all_to(&own::TAGS, &t, ""), "")
}

/// verify's `$marks`: of each mark the ids before `by` and those after; `own_row`: with the one that stands on
/// the row of an id.
fn marks_of(x: &Read, own_row: bool) -> Vec<(Vec<String>, Vec<String>)> {
    let mut out = Vec::new();
    for l in &x.lines {
        let t = all_to(&QUOTED_OR_CODE, l, " ");
        for m in own::MARK.all(&t.0) {
            out.push((ids_in(&g(&t, &m, 1)), ids_in(&g(&t, &m, 2))));
        }
        if own_row && let Some(m) = cap(&own::OWN_MARK, &t) {
            out.push((x.ids.clone(), ids_in(&g(&t, &m, 1))));
        }
    }
    out
}

/// verify: what the written text lacks of the base (ledgermerge.pm has the order of its questions).
pub fn verify(base: Option<&S>, last: &S, r: &Merged, w: &With) -> Vec<Lost> {
    let o = w.o;
    let named = [&o.user, &o.decisions, &o.approvals];
    let want: Vec<(S, usize)> = named
        .iter()
        .enumerate()
        .filter_map(|(i, n)| Some((heading_name(&S((*n).clone()?)), i)))
        .collect();
    let now = pick(last, &want);
    let have: HashSet<&S> = now.iter().flat_map(|x| &x.lines).collect();
    let all = bare(&join(" ", now.iter().flat_map(|x| &x.lines)));
    let (mut appr, mut mine) = (HashSet::new(), HashMap::<&String, S>::new());
    for x in &now {
        if x.sec == APPROVALS {
            appr.extend(&x.ids);
        }
        let t = bare(&join(" ", &x.lines));
        for i in &x.ids {
            let m = mine.entry(i).or_default();
            m.add(" ");
            m.push(&t);
        }
    }
    let mut marked: HashSet<String> = HashSet::new();
    for (old, to) in now.iter().flat_map(|x| marks_of(x, true)) {
        for i in &old {
            marked.extend(to.iter().map(|t| format!("{i} {t}")));
        }
    }
    let mut lost: Vec<Lost> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let none = S::default();
    for x in pick(base.unwrap_or(&none), &want) {
        let t = join(" ", &x.lines);
        if is(&own::BOX, &t) || is(&own::NONE, &t) || x.lines.iter().all(|l| have.contains(l)) {
            continue;
        }
        let mut gone = |name: String, text: Option<S>| {
            if seen.insert(format!("{} {name}", x.n)) {
                lost.push(Lost {
                    name,
                    n: x.n,
                    sec: named[x.sec].clone().map(S),
                    text: text.unwrap_or_else(|| join("\n", &x.raw)),
                    appr: x.sec == APPROVALS,
                });
            }
        };
        let told = |i: &str| r.told.get(&format!("{} {i}", x.n)).copied();
        let line = format!("line {}", x.n);
        if x.sec == APPROVALS {
            for i in &x.ids {
                if !appr.contains(i) && told(i).is_none() {
                    gone(i.clone(), None);
                }
            }
            continue;
        }
        let m = marks_of(&x, false);
        for (old, to) in &m {
            let to = to.first().map_or("", String::as_str);
            for i in old
                .iter()
                .filter(|i| !marked.contains(&format!("{i} {to}")))
            {
                let t = s(&format!("- Superseded: {i} by {to}"));
                gone(format!("mark of {i}"), Some(t));
            }
        }
        if r.unnumbered.contains(&x.n) {
            continue;
        }
        let at = place(x.n, w).lc();
        if x.ids.is_empty() {
            if m.is_empty() && !(told(&line).is_some() && all.has(&at)) {
                gone(line, None);
            }
            continue;
        }
        let body = cut(&own::IDS, &bare(&t));
        // its clauses; those of an ask before its status are the ask
        let l = split(&own::CLAUSES, &body);
        let l = l.iter().map(|c| all_to(&own::EDGES, c, ""));
        let mut say: Vec<S> = l.filter(|c| is(&own::WORD, c)).collect();
        let st = say.iter().position(|c| is(&own::STATUS, c));
        let ask: Vec<S> = match st.filter(|_| is(&IS_ASK, &body)) {
            Some(st) => say[..st].to_vec(),
            None => Vec::new(),
        };
        if let Some(st) = st {
            say.remove(st);
        }
        let q = body.split_all("\"", "");
        for i in &x.ids {
            let own = mine.get(i).cloned().unwrap_or_default();
            if !own.is_empty() && say.iter().all(|c| own.has(c)) {
                continue;
            }
            let how = told(i).or_else(|| told(&line));
            if how == Some("withheld") {
                if !own.has(&at) {
                    gone(i.clone(), None);
                }
                continue;
            }
            if how.is_none() && (ask.is_empty() || ask.iter().any(|c| !own.has(c))) {
                gone(i.clone(), None);
                continue;
            }
            if !is_user(i) || matches!(how, Some("dropped" | "dropped_used" | "retired" | "anew")) {
                continue;
            }
            let inside = (1..q.len().saturating_sub(1)).step_by(2).map(|k| &q[k]);
            if inside.filter(|q| is(&own::WORD, q)).any(|q| !all.has(q)) {
                gone(i.clone(), None);
            }
        }
    }
    lost
}

/// restore: the text with the lines [`verify`] missed, as the base has them; for one that may not be
/// written, the note.
pub fn restore(last: &S, lost: &[Lost], w: &With) -> S {
    let it = items(last, w.o, true).0;
    let mut seen: HashSet<S> = HashSet::new();
    let mut add = Vec::new();
    for x in lost {
        let ids = ids_in(&s(&x.name));
        let text = if (w.bad)(&x.text) {
            let toks: Vec<S> = ids.iter().map(|i| s(i)).collect();
            held_line(&toks, x.n, w)
        } else {
            x.text.clone()
        };
        if seen.insert(text.clone()) {
            add.push(Add {
                text,
                sec: x.sec.clone(),
                ids,
            });
        }
    }
    write(last, &it, &BTreeMap::new(), &add, w.o)
}

/// ended: the ids that a Superseded mark of the text ends.
pub fn ended(text: &S, o: &Opts) -> Vec<String> {
    let (it, other) = items(text, o, true);
    let l = text.lines();
    let more = other.iter().flat_map(|&i| marks(&l[i], &[]));
    let all = it.into_iter().flat_map(|i| i.marks).chain(more);
    unique(all.flat_map(|m| m.first))
}

/// in_copy: the U- ids of a later summary copy that neither the base nor the draft covers, each with why.
pub fn in_copy(copy: &S, base: &S, draft: &S, o: &Opts) -> Vec<String> {
    let ci = items(copy, o, false).0;
    let bi = items(base, o, false).0;
    let di = items(draft, o, true).0;
    let marked: HashSet<&String> = bi
        .iter()
        .chain(&di)
        .flat_map(|x| x.marks.iter().flat_map(|m| &m.old))
        .collect();
    let mut have: Vec<HashSet<Vec<u8>>> = Vec::new();
    let mut by_id = |l: &'_ [Item]| -> HashMap<String, S> {
        let mut out = HashMap::new();
        for x in l.iter().filter(|x| x.kind == Kind::Entry) {
            for i in &x.ids {
                out.entry(i.clone()).or_insert_with(|| x.rest.clone());
            }
            have.push(words(&x.flat.0));
        }
        out
    };
    let (b, d) = (by_id(&bi), by_id(&di));
    let covered = |c: &Item| {
        let w = identity(&c.rest.0);
        !w.is_empty() && have.iter().any(|h| w.iter().all(|x| h.contains(x)))
    };
    let (mut out, mut seen) = (Vec::new(), HashSet::<String>::new());
    let mut say = |seen: &mut HashSet<String>, i: &String, why: &str| {
        if seen.insert(i.clone()) {
            out.push(if why.is_empty() {
                i.clone()
            } else {
                format!("{i} ({why})")
            });
        }
    };
    for c in &ci {
        for i in c.marks.iter().flat_map(|m| &m.old) {
            if is_user(i) && !marked.contains(i) && (b.contains_key(i) || d.contains_key(i)) {
                say(&mut seen, i, "superseded there");
            }
        }
        if c.kind != Kind::Entry || is(&SAME, &c.rest) {
            continue;
        }
        let rest = cut(&COPY_QUOTE, &c.rest);
        let done = is(&COPY_DONE, &rest) && !is(&COPY_OPEN, &rest);
        for i in &c.ids {
            if !is_user(i) || marked.contains(i) || seen.contains(i) {
                continue;
            }
            if let Some(x) = d.get(i) {
                if different_item(&c.rest.0, &x.0) {
                    say(&mut seen, i, "other words");
                }
                continue;
            }
            if done || covered(c) {
                continue;
            }
            let why = if c.appr {
                "approval"
            } else if b.contains_key(i) {
                "other words"
            } else {
                ""
            };
            say(&mut seen, i, why);
        }
    }
    out
}
