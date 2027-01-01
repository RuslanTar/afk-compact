//! ledger: the stable ledger (plugin/helper/lib/ledger.pm, whose header has the rules): which U-, D-
//! and X- lines of a previous copy a new body dropped, what the two say differently, and the body
//! with the dropped lines put back. Pure: the spec's literals and patterns come in as [`Opts`].
//!
//! Perl's `\G` loops are here as matches that must start where the last one ended ([`next_at`]).

use super::detect::{joined, lines_of, starts_with};
use super::idrange::{self, Pat, all, captures, group, part, pat, re, replaced, word};
use super::spec::{self, Spec};
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::rx::{Hay, Rx};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// ledger.pm's options: the spec's literals as the readers of a summary take them.
#[derive(Clone, Default)]
pub struct Opts {
    /// `sections_main`, in order.
    pub sections: Vec<PStr>,
    /// The literals of User constraints, Approvals and Decisions.
    pub user: Option<PStr>,
    pub approvals: Option<PStr>,
    pub decisions: Option<PStr>,
    /// `fold_line_re`, and `carry`'s `tag_re`.
    pub fold: Option<Arc<Rx>>,
    pub tag: Option<Arc<Rx>>,
    /// The none-forms of User constraints.
    pub none: Vec<Arc<Rx>>,
    /// A line before which a missing section goes.
    pub end: Option<Arc<Rx>>,
}

impl Opts {
    /// copies::ledger_opts, with the spec's closing line as `end_re`.
    /// A pattern that does not compile is left out, as in Perl; one that only Perl takes has sent the
    /// call there before (rc.rs `spec_patterns`).
    pub fn of_spec(spec: &Spec) -> Opts {
        let key = |k: &str| spec.get(k).ok();
        let ids = key("section_ids").map(jsonc_pairs).unwrap_or_default();
        let literal = |id: &str| {
            let hit = ids
                .iter()
                .find(|(_, v)| util::scalar(v).is_some_and(|v| util::is(&v, id)));
            hit.map(|(k, _)| k.clone())
        };
        let user = literal("main:user-constraints");
        let compiled = |v: Option<&Val>| {
            let src = v.and_then(util::plain)?;
            spec::rx(&src).ok().map(Arc::new)
        };
        let forms = key("none_forms_compaction")
            .map(jsonc_pairs)
            .unwrap_or_default();
        let forms = forms
            .into_iter()
            .find(|(k, _)| user.as_ref().is_some_and(|u| util::eq(u, k)));
        let none = match forms {
            Some((_, Val::Arr(l))) => l.iter().filter_map(|f| compiled(Some(f))).collect(),
            _ => Vec::new(),
        };
        Opts {
            sections: spec
                .list("sections_main")
                .iter()
                .filter_map(util::scalar)
                .collect(),
            user,
            approvals: literal("main:approvals"),
            decisions: literal("main:decisions"),
            fold: spec.re("fold_line_re").ok().map(Arc::new),
            tag: compiled(key("carry").and_then(|c| c.get("tag_re"))),
            none,
            end: spec.re("sentinel_re").ok().map(Arc::new),
        }
    }

    fn ledger_sections(&self) -> impl Iterator<Item = &PStr> {
        [&self.user, &self.approvals, &self.decisions]
            .into_iter()
            .flatten()
    }
}

fn jsonc_pairs(v: &Val) -> Vec<(PStr, Val)> {
    match v {
        Val::Map(kv) | Val::Obj(kv) => kv.clone(),
        _ => Vec::new(),
    }
}

const LIST_SEP: &str = r"(?:\s|,|/|&|\+|\b(?:and|or|to|through)\b|–)";
const BULLET: &str = r"[0-9]{1,3}[.)]|[+•◦‣⁃▪●]";
const IDC: &str = r"(?:\*\*|__)?[\(\[]?[UDX]-[0-9]+[\)\]]?(?:\*\*|__)?";
const STAMP: &str = r"[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ T][0-9]{2}:[0-9]{2}(?::[0-9]{2})?)?(?:\s*(?:Z|[+-][0-9]{2}:?[0-9]{2}))?";

pat! {
    ID = re("", r"\b([UDX])-0*([0-9]+)\b");
    LIST_ID = re("", format!(r"{LIST_SEP}*([UDX])-0*([0-9]+)\b"));
    LIST_ANY = re("", format!(r"{LIST_SEP}*(?:{}|[UDX]-[0-9]+\b)", idrange::RANGE));
    LEAD = re("", format!(r"\A(?:{LIST_SEP}*(?:{}|[UDX]-[0-9]+\b))+\s*(?:[:.)]|—|–|-)?\s*", idrange::RANGE));
    RANGE = re("", idrange::RANGE);
    RANGE_FIRST = re("", format!(r"\A(?:{})", idrange::RANGE));
    DASH = re("", r"\s(?:—|–|-{1,2})\s");
    POINTER = re("i", r"\b(?:unchanged|full text in|see (?:the )?handoff)\b");
    // norm_line
    QUOTE_MARKS = re("", format!(
        r"\A\s*(?:>\s?)+(?=\s*(?:\[from [0-9a-f]{{8}}\b|\||(?:[-*]|{BULLET})\s|{IDC}))"));
    FROM = re("", r"\A\s*\[from ([0-9a-f]{8})\b[^\]\n]*\]\s*");
    STRUCK_ID = re("", r"\A(\s*(?:[-*]\s+)?)~~([UDX]-[0-9]+)~~\s*:?\s*");
    STRUCK_LINE = re("", r"\A(\s*(?:[-*]\s+)?)~~([UDX]-[0-9]+)\s*:?\s*(.*?)\s*~~\s*\z");
    TABLE_ROW = re("s", r"\A\s*\|(.*)\z");
    ID_CELL = re("", r"\A(?:\*\*|__)?([UDX]-[0-9]+)(?:\*\*|__)?\z");
    NUMBER_CELL = re("", r"\A[0-9]{1,4}[.)]?\z");
    OTHER_BULLET = re("", format!(r"\A(\s*)(?:{BULLET})\s+(?={IDC})"));
    TASK_BOX = re("", format!(r"\A(\s*(?:[-*]\s+)?)\[[ xX]\]\s+(?={IDC})"));
    BRACKETED = re("", r"\A(\s*(?:[-*]\s+)?)[\(\[]([UDX]-[0-9]+)[\)\]]\s*:?\s*");
    BOLD = re("", r"\A(\s*(?:[-*]\s+)?)(\*\*|__)([UDX]-[0-9]+\b[^*_\n]*?)\2");
    // _line_ids
    TAG_SID = re("", r"\A\[from ([0-9a-f]{8})\b");
    ITEM_MARK = re("", r"\A\s*(?:[-*]\s+)?");
    ENTRY = re("", r"\A[UDX]-[0-9]+\b");
    KEYED = re("", r"\A[UDX]-[0-9]+\s*:");
    MARKED = re("", r"\bSuperseded:\s*[UDX]-[0-9]+\b");
    SETTLED = re("", r"\bsettled;\s*full text in\s");
    LEDGER_FILE = re("", r"\bledger\.md\b");
    SUPERSEDED = re("", r"\bSuperseded:\s*(.*?)\s+by\s");
    // _text and what reads it
    ENTRY_HEAD = re("", r"\A\s*(?:[-*]\s+)?[UDX]-[0-9]+\b\s*(?::|\.|\)|—|-)?\s*");
    VERIFIED = re("", format!(r"\s*\[verified\s+{STAMP}[^\]\n]*\]"));
    CHECKED_IN = re("", format!(r"\s*\(\s*(?:checked|verified)\s+{STAMP}\s*\)"));
    CHECKED = re("", format!(r"\s*\b(?:checked|verified)\s+{STAMP}"));
    SPACES = re("", r"\s+");
    NOT_WORD = re("", r"[^\w./-]+");
    QUOTED = re("", "\"([^\"]+)\"");
    CURLY = re("", "“([^”]+)”");
    IS_APPROVAL = re("i", r"\Aapproval\b");
    IS_ASK = re("i", r"\Aask\b");
    IS_OPTION = re("i", r"\A(?:rejected|refuted)\b");
    IS_DECISION = re("i", r"\bbecause\b");
    APPROVAL_LINE = re("", r"\A\s*(?:[-*]\s+)?U-[0-9]+:\s*approval\b");
    ASK_TEXT = re("", r"\Aask\b");
    HEADING = re("", r"\A(#{1,4})[ \t]+(.*?)\s*\z");
    HEADING_NUMBER = re("", r"\A\s*[0-9]{1,2}[.)]\s*");
    HEADING_MARK = re("", r"\A#+\s*");
}

/// Words that name no item.
const STOP: &[&str] = &[
    "the",
    "and",
    "for",
    "with",
    "not",
    "but",
    "are",
    "was",
    "were",
    "this",
    "that",
    "from",
    "into",
    "onto",
    "its",
    "has",
    "have",
    "had",
    "because",
    "user",
    "agent",
    "external",
    "rejected",
    "refuted",
    "failed",
    "ask",
    "approval",
    "scope",
    "status",
    "open",
    "partly",
    "done",
    "superseded",
    "left",
    "ends",
    "start",
    "unknown",
    "none",
    "per",
    "via",
    "all",
    "any",
];

/// A pattern of the options in a text.
fn hit(rx: &Option<Arc<Rx>>, s: &PStr) -> bool {
    rx.as_ref()
        .is_some_and(|rx| captures(rx, &Hay::new(s), 0).is_some())
}

/// `s/$re//g` with a pattern of the options.
fn without(rx: &Rx, s: &PStr) -> PStr {
    replaced(s, &all(rx, &Hay::new(s)), "")
}

/// `$s =~ /\G$re/gc`: the match that starts at `pos`, and where it ends.
fn next_at(re: &Pat, s: &PStr, pos: usize) -> Option<(crate::rx::Groups, usize)> {
    let g = re.at(s, pos)?;
    let (from, to) = g[0]?;
    (from == pos).then_some((g, to))
}

/// `"$k-" . (0 + $digits)`
pub(super) fn id(kind: &str, digits: &str) -> String {
    format!(
        "{kind}-{}",
        jsonc::fmt_num(jsonc::perl_num_from_literal(digits))
    )
}

/// Every id in a text.
fn ids_in(s: &PStr) -> Vec<String> {
    let one = |g: &crate::rx::Groups| id(&word(s, g, 1).unwrap(), &word(s, g, 2).unwrap());
    ID.all(s).iter().map(one).collect()
}

/// The text without what stands in straight or curly quotes.
pub(super) fn unquoted(s: &PStr, with: &str) -> PStr {
    let mut out = Vec::with_capacity(s.b.len());
    let mut rest = s.b.as_slice();
    let find = |b: &[u8], w: &[u8]| b.windows(w.len()).position(|x| x == w);
    while !rest.is_empty() {
        let marks: [(&[u8], &[u8]); 2] = [(b"\"", b"\""), ("“".as_bytes(), "”".as_bytes())];
        let marks = &marks[..if s.utf8 { 2 } else { 1 }];
        let end = marks.iter().find_map(|(open, close)| {
            let inner = rest.strip_prefix(*open)?;
            Some(open.len() + find(inner, close)? + close.len())
        });
        match end {
            Some(n) => {
                out.extend_from_slice(with.as_bytes());
                rest = &rest[n..];
            }
            None => {
                out.push(rest[0]);
                rest = &rest[1..];
            }
        }
    }
    PStr {
        b: out,
        utf8: s.utf8,
    }
}

/// The match replaced by these parts.
fn rebuilt(s: &PStr, g: &crate::rx::Groups, with: &[&PStr]) -> PStr {
    let (from, to) = g[0].expect("a match");
    let (head, tail) = (part(s, 0, from), part(s, to, s.b.len()));
    let mut parts = vec![&head];
    parts.extend(with);
    parts.push(&tail);
    util::cat(&parts)
}

/// ledger::norm_line: the line in the `- U-7: …` form, and the session of a [from] tag written
/// before its marker.
pub fn norm_line(line: &PStr) -> (PStr, Option<String>) {
    let mut l = QUOTE_MARKS.cut_first(line);
    let mut sid = None;
    if let Some(g) = FROM.find(&l) {
        sid = word(&l, &g, 1);
        l = rebuilt(&l, &g, &[]);
    }
    let none = PStr::ascii("");
    let struck = PStr::ascii(": (struck) ");
    if l.b.contains(&b'"') || (l.utf8 && l.b.windows(3).any(|w| w == "“".as_bytes())) {
        let hit = STRUCK_ID.find(&l).or_else(|| STRUCK_LINE.find(&l));
        if let Some(g) = hit {
            let of = |i| group(&l, &g, i).unwrap_or_else(|| none.clone());
            l = rebuilt(&l, &g, &[&of(1), &of(2), &struck, &of(3)]);
        }
    }
    if let Some(cells) = TABLE_ROW.find(&l).and_then(|g| table_cells(&l, &g)) {
        let at = cells.iter().position(|c| ID_CELL.is(c));
        if let Some(at) = at {
            let g = ID_CELL.find(&cells[at]).expect("matched");
            let item = |c: &&PStr| util::has_nonspace(c) && !NUMBER_CELL.is(c);
            let others = cells[at + 1..].iter().chain(&cells[..at]).filter(item);
            let dash = PStr::chars(" — ");
            let mut parts = vec![
                PStr::ascii("- "),
                group(&cells[at], &g, 1).expect("an id"),
                PStr::ascii(": "),
            ];
            for (i, c) in others.enumerate() {
                if i > 0 {
                    parts.push(dash.clone());
                }
                parts.push(c.clone());
            }
            l = util::cat(&parts.iter().collect::<Vec<_>>());
        }
        return (l, sid);
    }
    for (re, end) in [
        (&*OTHER_BULLET, "- "),
        (&*TASK_BOX, ""),
        (&*BRACKETED, ": "),
        (&*BOLD, ""),
    ] {
        let Some(g) = re.find(&l) else { continue };
        let of = |i| group(&l, &g, i).unwrap_or_else(|| none.clone());
        // the bold form's id is its third group, after the mark that must close it
        let id = of(if g.len() > 3 { 3 } else { 2 });
        l = rebuilt(&l, &g, &[&of(1), &id, &PStr::ascii(end)]);
    }
    (l, sid)
}

/// The cells of a table row, trimmed; None for a row with none.
fn table_cells(l: &PStr, g: &crate::rx::Groups) -> Option<Vec<PStr>> {
    let body = group(l, g, 1)?;
    let cell = |c: &&[u8]| {
        util::trim(&PStr {
            b: c.to_vec(),
            utf8: l.utf8,
        })
    };
    let cells: Vec<PStr> = util::split(&body.b, b'|').iter().map(cell).collect();
    (!cells.is_empty()).then_some(cells)
}

/// What a ledger line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Entry,
    /// A fold of the Decisions section, or a pointer to ledger.md.
    Fold,
    Superseded,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Entry => "entry",
            Kind::Fold => "fold",
            Kind::Superseded => "superseded",
        }
    }
}

/// ledger::line_ids's answer: the ids a line defines or names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineIds {
    pub ids: Vec<String>,
    pub kind: Option<Kind>,
    /// The ids that left the chain on this line.
    pub retired: Vec<String>,
    /// The ids after a mark's `by`.
    pub to: Vec<String>,
    /// An entry's first id, and whether the line is led by it alone.
    pub first: Option<String>,
    pub defines: bool,
    /// An id-led line that only says the text is elsewhere.
    pub pointer: bool,
}

/// Whether a line can name an id or be a fold or pointer line: the patterns need not look at most.
fn may_name(l: &PStr) -> bool {
    let id = |w: &[u8]| matches!(w, [b'U' | b'D' | b'X', b'-', b'0'..=b'9']);
    let holds = |s: &[u8]| l.b.windows(s.len()).any(|w| w == s);
    l.b.windows(3).any(id) || holds(b"settled;") || holds(b"ledger.md")
}

/// ledger::line_ids.
pub fn line_ids(line: &PStr, o: &Opts) -> LineIds {
    if !may_name(line) {
        return LineIds::default();
    }
    let (mut l, mut sid) = norm_line(line);
    if let Some(tag) = &o.tag
        && let Some(g) = captures(tag, &Hay::new(&l), 0)
    {
        let t = group(&l, &g, 0).expect("a match");
        sid = TAG_SID.find(&t).and_then(|g| word(&t, &g, 1));
        l = util::trim_end(&without(tag, &l));
    }
    let t = ITEM_MARK.cut_first(&l);
    let entry = ENTRY.is(&t);
    let uq = unquoted(&l, "");
    let rest = LEAD.cut_first(&t);
    let keyed = KEYED.is(&t);
    let marked = MARKED.is(&uq);
    let kind = if marked && !keyed {
        Some(Kind::Superseded)
    } else if hit(&o.fold, &l)
        || SETTLED.is(&l)
        || (LEDGER_FILE.is(&l) && !keyed && form(&rest) == Form::Status)
    {
        Some(Kind::Fold)
    } else {
        None
    };
    let mark = match kind {
        None | Some(Kind::Superseded) if marked => superseded(&l),
        _ => None,
    };
    let (old, pre, to) = mark.clone().unwrap_or_default();
    if let Some(kind) = kind {
        if kind == Kind::Superseded && mark.is_some() {
            return LineIds {
                ids: [old.clone(), pre].concat(),
                kind: Some(kind),
                retired: old,
                to,
                ..LineIds::default()
            };
        }
        let mut ids = ids_in(&RANGE.replace_all(&l, ""));
        let mut retired = Vec::new();
        if kind == Kind::Fold {
            match &sid {
                Some(sid) => ids = ids.iter().map(|i| format!("{sid}:{i}")).collect(),
                None => retired = ids.clone(),
            }
        }
        return LineIds {
            ids,
            kind: Some(kind),
            retired,
            ..LineIds::default()
        };
    }
    if !entry {
        return LineIds::default();
    }
    if pointer(&rest) {
        return LineIds {
            pointer: true,
            ..LineIds::default()
        };
    }
    let s = RANGE.replace_all(&t, "");
    let mut ids: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for clause in clauses(&s) {
        for g in LIST_ID.run(&clause) {
            let i = id(
                &word(&clause, &g, 1).unwrap(),
                &word(&clause, &g, 2).unwrap(),
            );
            if seen.insert(i.clone()) {
                ids.push(i);
            }
        }
    }
    // the ids leading the line as written (a range there counts as more than one)
    let (mut lead, mut pos) = (0, 0);
    while lead < 2 {
        let Some((_, end)) = next_at(&LIST_ANY, &t, pos) else {
            break;
        };
        (lead, pos) = (lead + 1, end);
    }
    if lead == 1 && RANGE_FIRST.is(&t) {
        lead = 2;
    }
    let Some(first) = ids.first().cloned() else {
        return LineIds::default();
    };
    LineIds {
        ids,
        kind: Some(Kind::Entry),
        retired: old,
        to,
        first: Some(first),
        defines: lead == 1,
        pointer: false,
    }
}

/// `split /;|\x{b7}|\|/`
fn clauses(s: &PStr) -> Vec<PStr> {
    let (mut out, mut from, mut i) = (Vec::new(), 0, 0);
    let dot: &[u8] = if s.utf8 { "·".as_bytes() } else { b"\xb7" };
    while i < s.b.len() {
        let n = match s.b[i] {
            b';' | b'|' => 1,
            _ if s.b[i..].starts_with(dot) => dot.len(),
            _ => {
                i += 1;
                continue;
            }
        };
        out.push(part(s, from, i));
        i += n;
        from = i;
    }
    out.push(part(s, from, s.b.len()));
    out
}

/// `_pointer`: the rest of an id-led line that points to a text and says no item.
fn pointer(rest: &PStr) -> bool {
    POINTER.is(&unquoted(rest, "")) && form(rest) == Form::Status
}

/// `_superseded` of a line with a `by`: the ids its mark retires (a range names each id), those
/// before the mark and those after `by`.
type Mark = (Vec<String>, Vec<String>, Vec<String>);

fn superseded(l: &PStr) -> Option<Mark> {
    let g = SUPERSEDED.find(l)?;
    let (from, end) = g[0]?;
    let head = group(l, &g, 1)?;
    let ranges = RANGE.all(&head);
    let mut old: Vec<String> = Vec::new();
    for r in &ranges {
        old.extend(idrange::ids(&group(&head, r, 0)?, 64));
    }
    old.extend(ids_in(&replaced(&head, &ranges, "")));
    let named = |s: PStr| ids_in(&RANGE.replace_all(&s, ""));
    let mut pre = named(part(l, 0, from));
    pre.retain(|i| !old.contains(i));
    Some((old, pre, named(part(l, end, l.b.len()))))
}

/// `_text`: an entry's text without bullet, leading id, carry tags and check stamps; spaces folded.
pub(super) fn entry_text(l: &PStr, tag: &Option<Arc<Rx>>) -> PStr {
    let mut t = ENTRY_HEAD.cut_first(&norm_line(l).0);
    if let Some(tag) = tag {
        t = without(tag, &t);
    }
    for re in [&*VERIFIED, &*CHECKED_IN, &*CHECKED] {
        t = re.replace_all(&t, "");
    }
    let t = SPACES.replace_all(&t, " ");
    let b = t.b.strip_prefix(b" ").unwrap_or(&t.b);
    let b = b.strip_suffix(b" ").unwrap_or(b);
    PStr {
        b: b.to_vec(),
        utf8: t.utf8,
    }
}

/// `_words`: the words that tell one item from another.
pub(super) fn words(s: &PStr) -> HashSet<Vec<u8>> {
    let s = util::lc(s);
    let edge = |c: &u8| matches!(c, b'.' | b'/' | b'-');
    let mut out = HashSet::new();
    let mut take = |w: PStr| {
        let digit = w.b.iter().any(u8::is_ascii_digit);
        let stop = STOP.iter().any(|x| util::is(&w, x));
        if !w.b.is_empty() && (digit || util::length(&w) >= 3) && !stop {
            out.insert(w.key_form().into_owned());
        }
    };
    let mut from = 0;
    let gaps = NOT_WORD.all(&s).into_iter().filter_map(|g| g[0]);
    for (start, end) in gaps.chain([(s.b.len(), s.b.len())]) {
        let w = &s.b[from..start];
        from = end;
        let a = w.iter().position(|c| !edge(c)).unwrap_or(w.len());
        let z = w.iter().rposition(|c| !edge(c)).map_or(a, |i| i + 1);
        let of = |b: &[u8]| PStr {
            b: b.to_vec(),
            utf8: s.utf8,
        };
        let w = &w[a..z];
        take(of(w));
        // a path or a dotted name counts as its parts too
        if w.iter().any(|c| matches!(c, b'.' | b'/')) {
            for p in w.split(|c| matches!(c, b'.' | b'/')) {
                take(of(p));
            }
        }
    }
    out
}

/// The first quoted text.
fn quoted(t: &PStr) -> Option<PStr> {
    let one = |re: &Pat| re.find(t).and_then(|g| group(t, &g, 1));
    one(&QUOTED).or_else(|| one(&CURLY))
}

/// `_identity`: the words that name the item: the first quoted text, else what is before a dash.
pub(super) fn identity(t: &PStr) -> HashSet<Vec<u8>> {
    match (quoted(t), DASH.find(t).and_then(|g| g[0])) {
        (Some(q), _) => words(&q),
        (None, Some((at, _))) => words(&part(t, 0, at)),
        (None, None) => words(t),
    }
}

/// `_quote`
pub(super) fn quote(t: &PStr) -> Option<PStr> {
    Some(SPACES.replace_all(&util::lc(&quoted(t)?), " "))
}

/// `_share`: the part of the smaller word set that the other one holds.
fn share(x: &HashSet<Vec<u8>>, y: &HashSet<Vec<u8>>) -> Option<f64> {
    let n = x.len().min(y.len());
    (n > 0).then(|| x.intersection(y).count() as f64 / n as f64)
}

/// `_form`: the template form of an entry's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Approval,
    Ask,
    Constraint,
    Option,
    Decision,
    Status,
}

fn form(t: &PStr) -> Form {
    let quoted = t.b.starts_with(b"\"") || (t.utf8 && t.b.starts_with("“".as_bytes()));
    if IS_APPROVAL.is(t) {
        Form::Approval
    } else if IS_ASK.is(t) {
        Form::Ask
    } else if quoted {
        Form::Constraint
    } else if IS_OPTION.is(t) {
        Form::Option
    } else if IS_DECISION.is(t) {
        Form::Decision
    } else {
        Form::Status
    }
}

/// `_different_item`: two texts of one id name different items.
pub(super) fn different_item(p: &PStr, q: &PStr) -> bool {
    let (a, b) = (form(p), form(q));
    if a == Form::Status || b == Form::Status {
        return false;
    }
    if !share(&identity(p), &identity(q)).is_some_and(|s| s < 0.5) {
        return false;
    }
    a != b || share(&words(p), &words(q)).is_some_and(|s| s < 0.5)
}

fn is_ask(l: &PStr) -> bool {
    ASK_TEXT.is(&entry_text(l, &None))
}

/// ledger::heading_sec: the literal of the section a heading line opens, empty for another `## `
/// heading, None for a line that changes no section.
pub fn heading_sec(l: &PStr, o: &Opts) -> Option<PStr> {
    if l.b.first() != Some(&b'#') {
        return None;
    }
    let g = HEADING.find(l)?;
    let level = g[1].map_or(0, |(a, b)| b - a);
    let mut t = util::lc(&group(l, &g, 2)?);
    t.b.retain(|c| !matches!(c, b'*' | b'_' | b'`'));
    let mut t = SPACES.replace_all(&HEADING_NUMBER.cut_first(&t), " ");
    if t.b.starts_with(b" ") {
        t.b.remove(0);
    }
    let opens = |s: &&PStr| {
        let s = SPACES.replace_all(&HEADING_MARK.cut_first(&util::lc(s)), " ");
        !s.b.is_empty() && starts_with(&t, &s)
    };
    let sec = o.sections.iter().find(opens);
    match sec {
        _ if level == 2 => Some(sec.cloned().unwrap_or_else(|| PStr::ascii(""))),
        Some(s) if o.ledger_sections().any(|l| util::eq(l, s)) => Some(s.clone()),
        _ => None,
    }
}

struct Row {
    n: usize,
    text: PStr,
    /// The section it is in; empty for none of the spec's.
    sec: PStr,
    li: LineIds,
}

fn rows(text: &PStr, o: &Opts) -> Vec<Row> {
    let mut sec = PStr::ascii("");
    let mut out = Vec::new();
    for (i, l) in lines_of(text).into_iter().enumerate() {
        if let Some(s) = heading_sec(&l, o) {
            sec = s;
            continue;
        }
        out.push(Row {
            n: i + 1,
            li: line_ids(&l, o),
            text: l,
            sec: sec.clone(),
        });
    }
    out
}

/// ledger::check's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    /// A base line the draft dropped, its section, the ids it brings back.
    pub carry: Vec<(PStr, PStr, Vec<String>)>,
    pub ids: Vec<String>,
    /// An id with another text, and the draft's line.
    pub changed: Vec<(String, usize)>,
    /// An id given to another item.
    pub reused: Vec<(String, usize)>,
    /// Entries the draft holds under another id.
    pub renumbered: usize,
}

/// The place of an id: a whole number as Perl adds it, to the last digit; past 64 bits a double's (the second
/// one tells apart what no longer fits the first).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place(pub i128, f64);

impl Place {
    pub fn whole(n: i128) -> Place {
        Place(n, 0.0)
    }

    pub fn cmp(&self, o: &Place) -> std::cmp::Ordering {
        self.0.cmp(&o.0).then(self.1.total_cmp(&o.1))
    }
}

/// `_ord`: U before D before X, then by number; the ids of another chain's pointer line last; 0: no id.
pub(super) fn ord(id: &str) -> Place {
    let none = Place(0, 0.0);
    let (far, own) = match id.split_once(':') {
        Some((_, own)) => (10_000_000, own),
        None => (0, id),
    };
    let Some((kind, n)) = own.split_once('-') else {
        return none;
    };
    let kind = match kind {
        "U" => 1_000_000,
        "D" => 2_000_000,
        _ => 3_000_000,
    };
    if n.is_empty() || !n.bytes().all(|c| c.is_ascii_digit()) {
        return none;
    }
    let own: i128 = far + kind;
    match n.parse::<u64>() {
        Ok(n) => Place(own + i128::from(n), 0.0),
        Err(_) => {
            let n = own as f64 + n.parse::<f64>().unwrap_or(0.0);
            Place(n as i128, n)
        }
    }
}

fn in_order<'a>(ids: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut ids: Vec<String> = ids.cloned().collect();
    ids.sort_by(|a, b| ord(a).cmp(&ord(b)).then_with(|| a.cmp(b)));
    ids
}

/// ledger::check: what the draft dropped, changed or gave a used id, against the previous body.
pub fn check(base: &PStr, draft: &PStr, o: &Opts) -> Diff {
    let mut res = Diff::default();
    let is_sec = |s: &PStr, l: &[&Option<PStr>]| {
        !s.b.is_empty() && l.iter().any(|x| x.as_ref().is_some_and(|x| util::eq(x, s)))
    };
    let ledger = |s: &PStr| is_sec(s, &[&o.user, &o.decisions]);
    let compared = |s: &PStr| is_sec(s, &[&o.user, &o.decisions, &o.approvals]);
    let norm = |l: &PStr| util::lc(&entry_text(l, &o.tag)).key_form().into_owned();
    let approval = |l: &PStr| APPROVAL_LINE.is(l);
    let draft = rows(draft, o);
    let mut present: HashSet<&String> = HashSet::new();
    let mut texts: HashSet<Vec<u8>> = HashSet::new();
    let mut dfirst: HashMap<&String, &Row> = HashMap::new();
    for r in draft.iter().filter(|r| compared(&r.sec)) {
        present.extend(r.li.ids.iter().chain(&r.li.retired));
        if r.li.kind != Some(Kind::Entry) {
            continue;
        }
        texts.insert(norm(&r.text));
        let Some(id) = r.li.first.as_ref().filter(|_| r.li.defines) else {
            continue;
        };
        if let Some(f) = dfirst.get(id) {
            let text = |r: &Row| entry_text(&r.text, &o.tag);
            if !approval(&f.text) && !approval(&r.text) && different_item(&text(f), &text(r)) {
                res.reused.push((id.clone(), r.n));
            }
        } else {
            dfirst.insert(id, r);
        }
    }
    if !util::has_nonspace(base) {
        return res;
    }
    let base = rows(base, o);
    let mut bfirst: HashMap<&String, &Row> = HashMap::new();
    let mut taken: HashSet<&String> = HashSet::new();
    let mut carried: HashSet<String> = HashSet::new();
    for r in &base {
        let Some(kind) = r.li.kind else { continue };
        let first = r.li.first.as_ref();
        if compared(&r.sec) {
            if let Some(id) = first.filter(|_| r.li.defines) {
                bfirst.entry(id).or_insert(r);
            }
            taken.extend(r.li.retired.iter().chain(&r.li.to));
        }
        if !ledger(&r.sec) || (kind == Kind::Entry && approval(&r.text)) {
            continue;
        }
        let miss: Vec<String> =
            r.li.ids
                .iter()
                .filter(|i| !present.contains(i))
                .cloned()
                .collect();
        if miss.is_empty() {
            continue;
        }
        if kind == Kind::Entry && texts.contains(&norm(&r.text)) {
            res.renumbered += 1;
            continue;
        }
        // an entry goes to the section of its kind, another line to the one it was in
        let to = match first {
            Some(id) if id.starts_with("U-") => o.user.clone(),
            Some(_) => o.decisions.clone(),
            None => Some(r.sec.clone()),
        };
        carried.extend(miss.iter().cloned());
        res.carry
            .push((r.text.clone(), to.unwrap_or_else(|| PStr::ascii("")), miss));
    }
    res.ids = in_order(carried.iter());
    for id in in_order(dfirst.keys().copied()) {
        let d = dfirst[&id];
        let Some(b) = bfirst.get(&id) else {
            // a new entry for an id the base folded, superseded or named after `by`
            if taken.contains(&id) {
                res.reused.push((id, d.n));
            }
            continue;
        };
        let (bt, dt) = (entry_text(&b.text, &o.tag), entry_text(&d.text, &o.tag));
        if util::eq(&util::lc(&bt), &util::lc(&dt)) {
            continue;
        }
        if different_item(&bt, &dt) {
            res.reused.push((id, d.n));
            continue;
        }
        if approval(&b.text) || approval(&d.text) {
            continue;
        }
        let same_quote = match (quote(&bt), quote(&dt)) {
            (Some(x), Some(y)) => util::eq(&x, &y),
            _ => false,
        };
        if !(same_quote && is_ask(&b.text) && is_ask(&d.text)) {
            res.changed.push((id, d.n));
        }
    }
    res.reused.sort_by_key(|r| r.1);
    res
}

/// ledger::carry: the draft with the carried lines in their sections.
pub fn carry(draft: &PStr, res: &Diff, o: &Opts) -> PStr {
    if res.carry.is_empty() {
        return draft.clone();
    }
    let mut lines = lines_of(draft);
    let final_nl = lines.last().is_some_and(|l| l.b.is_empty());
    if final_nl {
        lines.pop();
    }
    for sec in [&o.user, &o.decisions].into_iter().flatten() {
        if sec.b.is_empty() {
            continue;
        }
        let own = res.carry.iter().filter(|c| util::eq(&c.1, sec));
        let add: Vec<PStr> = own.map(|c| c.0.clone()).collect();
        if !add.is_empty() {
            insert(&mut lines, sec, add, o);
        }
    }
    let mut t = joined(&lines);
    if final_nl {
        t.b.push(b'\n');
    }
    t
}

/// `_heading_at`: the place of the section a line opens; Some(None) for another heading.
fn heading_at(l: &PStr, o: &Opts) -> Option<Option<usize>> {
    let s = heading_sec(l, o)?;
    let at = o.sections.iter().position(|x| util::eq(x, &s));
    Some(at.filter(|_| !s.b.is_empty()))
}

fn insert(lines: &mut Vec<PStr>, sec: &PStr, add: Vec<PStr>, o: &Opts) {
    let want = o.sections.iter().position(|s| util::eq(s, sec));
    let heads: Vec<Option<Option<usize>>> = lines.iter().map(|l| heading_at(l, o)).collect();
    let end_line = |from: usize| {
        let at = lines[from..].iter().position(|l| hit(&o.end, l));
        at.map(|i| i + from)
    };
    let start = want.and_then(|w| heads.iter().position(|h| *h == Some(Some(w))));
    let Some(start) = start else {
        // The section is missing: it goes before the first later section, else before the closing
        // line, else at the end.
        let later =
            |h: &Option<Option<usize>>| matches!((h, want), (Some(Some(h)), Some(w)) if *h > w);
        let at = heads.iter().position(later).or_else(|| end_line(0));
        let at = at.unwrap_or(lines.len());
        lines.splice(at..at, std::iter::once(sec.clone()).chain(add));
        return;
    };
    let next = heads[start + 1..].iter().position(Option::is_some);
    let next = next.map(|i| start + 1 + i).or_else(|| end_line(start + 1));
    let end = next.unwrap_or(lines.len());
    let body = |lines: &[PStr], end: usize| -> Vec<usize> {
        (start + 1..end)
            .filter(|&i| util::has_nonspace(&lines[i]))
            .collect()
    };
    // A lone none-form (`none stated`) gives way to the carried lines.
    if let [only] = body(lines, end)[..] {
        let v = util::trim_end(&ITEM_MARK.cut_first(&lines[only]));
        if o.none
            .iter()
            .any(|re| captures(re, &Hay::new(&v), 0).is_some())
        {
            lines.splice(only..=only, add);
            return;
        }
    }
    // Each entry goes after the section's last entry of its kind, else before the first entry of a
    // later kind (U, D, X) or a Superseded line, else after the section's last line; a fold or
    // pointer line goes last.
    let place = |l: &PStr| util::has_nonspace(l).then(|| rank(&line_ids(l, o)));
    let mut places: Vec<Option<u8>> = lines[start + 1..end].iter().map(place).collect();
    for l in add {
        let k = rank(&line_ids(&l, o));
        let last = |want: &dyn Fn(u8) -> bool| places.iter().rposition(|p| p.is_some_and(want));
        let mut at = None;
        if matches!(k, 1..=3) {
            let later = || places.iter().position(|p| p.is_some_and(|p| p > k));
            at = last(&|p| p == k).map(|i| i + 1).or_else(later);
        }
        let at = at.unwrap_or_else(|| last(&|_| true).map_or(0, |i| i + 1));
        places.insert(at, Some(k));
        lines.insert(start + 1 + at, l);
    }
}

/// A line's place in the template: U, D and X entries, then a Superseded line; 0 for any other.
fn rank(li: &LineIds) -> u8 {
    match (li.kind, li.first.as_deref().unwrap_or("").as_bytes()) {
        (Some(Kind::Superseded), _) => 4,
        (Some(Kind::Entry), [b'U', ..]) => 1,
        (Some(Kind::Entry), [b'D', ..]) => 2,
        (Some(Kind::Entry), _) => 3,
        _ => 0,
    }
}

/// ledger::copy_note: the frontmatter value a summary copy records.
pub fn copy_note(res: &Diff, sha: &str) -> String {
    let n = res.carry.len();
    let s = if n == 1 { "" } else { "s" };
    format!("{n} line{s} ({}); sha256 {sha}", res.ids.join(", "))
}
