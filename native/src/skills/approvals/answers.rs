//! answers: a summary's record held against the user's answers (approvals.pm from `_heard` to `_stands`):
//! the one act the words or the question they answer tell, what the record's own line adds to it, and
//! whether the yes is unused and still the user's last word. approvals.pm's comments say why each rule is
//! there.

use super::acts::{Act, Ordinary, id_key, plain_words};
use super::words::{
    LONG, View, around, as_written, asking, asks, english, held, item_of, said, sentences, texts,
    unmarked, unquoted,
};
use super::{Ap, Entry, Hit, Spent, UNREAD};
use crate::skills::perl::{Cap, Re, S, any, fmt, join, losing, quote, re, s};
use crate::skills::quotes::{Given, LogRow, chars, stem};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const READ_MAX: usize = 2 * 1024 * 1024;

/// The one request of the words or of the question they answer (_heard). `own`, `theirs`: the user's and
/// the question's conditions; `from`: the text it was read from; `raw`: the sentence that asks; `asked`:
/// the text answered.
#[derive(Debug)]
pub struct Heard {
    r: Act,
    own: Vec<S>,
    theirs: Vec<S>,
    from: S,
    raw: Option<S>,
    asked: S,
}

/// A record's line in parts (_fields).
#[derive(Debug)]
pub struct Fields {
    asked: Vec<S>,
    action: S,
    targets: S,
    more: Vec<S>,
    /// The ids behind its state, "not yet used (U-4)".
    ids: Vec<S>,
}

/// What a record adds to the act (_line_of): notes, each true for a condition or an order.
struct Line {
    mr: BTreeSet<S>,
    notes: Vec<(S, bool)>,
    seen: Option<S>,
}

/// The act an approval is about.
struct Deed {
    push: bool,
    to: Vec<S>,
    ids: BTreeSet<S>,
}

/// _stands' answer: the entry of a later answer that approves the act again, and the sentences the user
/// wrote later about it.
struct Stands {
    entry: Option<Entry>,
    later: Vec<S>,
}

/// Any of these patterns, each with modifiers of its own, stands in the text. (Together in one pattern
/// they would say the same and be compiled anew at each place.)
fn some(x: &S, l: &[&'static str]) -> bool {
    l.iter().any(|p| x.m(*p, ""))
}

/// The remote's word in a pattern: a text of this module with a pattern made at run time put in, `/i`.
fn rei(p: &str, parts: &[&S]) -> Rc<Re> {
    re(p, "i", parts)
}

/// approvals::_split_notes.
fn split_notes(e: &mut Entry, l: Vec<(S, bool)>) {
    let bare = |x: S| x.with(r#"\A"([^"]*)"\z"#, "", "$1");
    e.notes.clear();
    e.adds.clear();
    for (t, more) in l {
        if more { &mut e.adds } else { &mut e.notes }.push(bare(t));
    }
}

/// approvals::_same_words.
fn same_words(x: &S) -> S {
    let l = chars(x)
        .with_all(r"['\x{2019}]", "", "")
        .firsts(r"(\w+)", "");
    let one = |w: &S| {
        let w = w.lc();
        if w == "i" || w == "you" || w == "we" {
            s("i")
        } else if ["may", "shall", "should", "can", "could"]
            .iter()
            .any(|x| w == *x)
        {
            s("shall")
        } else {
            w
        }
    };
    join(" ", &l.iter().map(one).collect::<Vec<_>>())
}

/// approvals::_asked_so: each question a record quotes is the sentence that asks, a part of it, or that
/// sentence with what stands around it in the text.
fn asked_so(asked: &[S], raw: Option<&S>, ctx: &S) -> bool {
    if asked.is_empty() {
        return true;
    }
    let words = |x: &S| fmt(" {}", &[&same_words(x)]);
    let q = words(&raw.cloned().unwrap_or_default());
    let all = words(ctx);
    q != " "
        && asked
            .iter()
            .map(words)
            .all(|x| x == " " || q.has(&x) || x.has(&q) && all.has(&x))
}

/// approvals::_fields.
#[rustfmt::skip]
fn fields(e: &Entry, ctx: &S) -> Fields {
    let mut t = e.rest.clone().unwrap_or_default().with_all(r"\s+", "", " ");
    let asked = RefCell::new(Vec::new());
    let said = fmt(" {}", &[&same_words(ctx)]);
    let known = |q: &S| said.has(&fmt(" {}", &[&same_words(q)]));
    let take = |q: S| { asked.borrow_mut().push(q); s(" ") };
    const INTRO: &str = r"(?^i:(?:\b(?:in|the|my|your|U-[0-9]+['\x{2019}]s|as|an?|to|this|text|question|answer(?:ing|ed|s)?|repl(?:y|ied|ying)|response|asked|quoting|for)\b[ :]*)+)";
    let intro = s(INTRO);
    // the user's yes in a report is no question and no text answered
    t.gsub(r#"\b(answered )["\x{201c}](yes)["\x{201d}]"#, "i", "$1$2");
    t.gsub(&re(r#" ?(?:\(|\x{2014} ?|, ?)? ?(?:{})?"([^\n]*?\?)"(?=[ )\x{b7}\x{2014},.;:]|\z)\)?"#, "", &[&intro]), "", |c: &Cap| {
        let q = c.s(1);
        if !q.0.b.contains(&b'"') || known(&q) { take(q) } else { c.s(0) }
    });
    // a question ends at its own closing quote mark
    t.gsub(&re(r#" ?(?:\(|\x{2014} ?|, ?)? ?(?:{})?"([^"\n]*\?)"(?=[ )\x{b7}\x{2014},.;:]|\z)\)?"#, "", &[&intro]), "", |c: &Cap| take(c.s(1)));
    // other quoted words are the text answered, or a part to be read
    t.gsub(&re(r#" ?(?:\(|\x{2014} ?|, ?)? ?({})"([^"]*)"\)?"#, "", &[&intro]), "", |c: &Cap| {
        let q = c.s(2);
        if c.s(1).m("answer|question|asked", "i") || known(&q) { take(q) } else { c.s(0) }
    });
    t.gsub("[`*]", "", "");
    t.gsub(r" [-\x{2013}\x{2014}] ", "", " \u{2014} ");
    let mut more = Vec::new();
    if let Some(p) = e.pre.as_ref().filter(|p| p.m(r"\w|~~", "")) {
        more.push(p.with(r"[\s:]+\z", "", ""));
    }
    // an action behind its own word; what stands before the word is another text
    if let Some((b, end)) = t.cap(r"\A(.*?)\baction:? ", "i").map(|c| (c.s(1), c.end())) {
        t = t.rest(end);
        if b.m(r"\w", "") {
            more.push(b);
        }
    }
    t.sub(r"\A[\s\x{2014},:;.\x{b7}]+", "", "");
    let mut f = t.split(r" ?\x{b7} ?", "").into_iter();
    let mut act = f.next().unwrap_or_default();
    let mut tgt = S::default();
    for mut p in f {
        if p.sub(r"\Atargets?:? ", "i", "") {
            if tgt.is_empty() { tgt = p } else { more.push(p) }
        } else if p == "once" || p == "standing" {
            // the scope
        } else if let Some(c) = p.cap(r"\Astanding ?\((.*)\)\z", "") {
            // the limit of a standing approval
            more.push(c.s(1));
        } else if let Some(c) = p.cap(r"\Agiven [0-9a-f]{8}(?: [0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ T][0-9:]+\S*)?)?(.*)\z", "") {
            more.push(c.s(1));
        } else {
            more.push(p);
        }
    }
    // the state may close any part
    let ids = RefCell::new(Vec::new());
    for x in [&mut act, &mut tgt].into_iter().chain(&mut more) {
        x.sub(r"(?:\A|[ ,\x{2014}]+)(?:once[ ,\x{2014}]+)?not yet used\b(?: ($IDTAG)(?=$STOP))?", "", |c: &Cap| {
            ids.borrow_mut().extend(c.o(1));
            s(" \u{2014} ")
        });
        if e.used {
            x.sub(r"(?:\A|[ ,\x{2014}]+)used(?: [0-9]{4}-[0-9]{2}-[0-9]{2}.*)?\z", "", "");
        }
        x.sub(r"(?<!~)[\s\x{2014},:;.]+\z", "", "");
        x.sub(r"\A[\s\x{2014},:;.]+", "", "");
    }
    for x in [&mut act, &mut tgt] {
        // "once - CI is green", "once CI is green - docs commit": one text
        x.sub(r"((?<![\w-])(?:$JOIN|$IFS[^;()\x{2014}]*)) \x{2014} (?=\w)", "", "$1 \u{e009} ");
        if let Some((b, at)) = x.cap(r" \x{2014} (.*)\z", "").map(|c| (c.s(1), c.start())) {
            *x = x.upto(at);
            more.push(b);
        }
    }
    more.retain(|x| x.m(r"\w|~~", ""));
    Fields { asked: asked.into_inner(), action: act, targets: tgt, more, ids: ids.into_inner() }
}

/// approvals::_parts, and what stands between them: before the first part, before the next one and so on, and
/// behind the last. `targets`: a parenthesis of a target's state stays with it.
fn parts(t: &S, targets: bool) -> (Vec<S>, Vec<S>) {
    let mut t = t.clone();
    let hidden = RefCell::new(Vec::new());
    let hide = |c: &Cap| {
        let mut h = hidden.borrow_mut();
        h.push(c.s(1));
        s(&format!("\u{1}{}\u{2}", h.len() - 1))
    };
    t.gsub(r"($ELSE)(?=\s*(?:[,;.)]|\z))", "", hide);
    if targets {
        t.gsub("($PAREN)", "", hide);
    }
    let hidden = hidden.borrow();
    let back = |c: &Cap| {
        let n = usize::try_from(c.s(1).num()).unwrap_or(usize::MAX);
        hidden.get(n).cloned().unwrap_or_default()
    };
    let (mut l, mut sep, mut gap) = (Vec::new(), Vec::new(), S::default());
    let x = t.split(
        r"(\s*[;()\x{e008}]\s*|,\s+|\s+[\x{2014}\x{e009}]\s+|\.\s+|:\s+)",
        "",
    );
    for x in x.chunks(2) {
        let c = x[0].with_all(r"\x{1}([0-9]+)\x{2}", "", back);
        let w = c.cap(r"\A([\s.,:\x{2014}]*)(.*?)([\s.,:]*)\z", "s");
        match w.filter(|w| w.s(2).m(r"\w|~~", "")) {
            Some(w) => {
                l.push(w.s(2));
                gap.push(&w.s(1));
                sep.push(std::mem::replace(&mut gap, w.s(3)));
            }
            None => gap.push(&c),
        }
        if let Some(by) = x.get(1) {
            gap.push(by);
        }
    }
    sep.push(gap);
    (l, sep)
}

/// The signs that split a text, as signs of _plain's own, which do not.
fn covered(x: &S) -> S {
    x.with_all("[,().:]", "", |c: &Cap| {
        s(match c.s(0).0.b[0] {
            b',' => "\u{e001}",
            b'(' => "\u{e002}",
            b')' => "\u{e003}",
            b'.' => "\u{e004}",
            _ => "\u{e005}",
        })
    })
}

/// approvals::_shown.
fn shown(x: &S) -> S {
    x.with_all(r"[\x{e000}-\x{e006}\x{e008}\x{e009}]", "", |c: &Cap| {
        s(match c.s(0).0.b[..] {
            [_, _, 0x81] => ",",
            [_, _, 0x82] => "(",
            [_, _, 0x83] => ")",
            [_, _, 0x84] => ".",
            [_, _, 0x85] => ":",
            [_, _, 0x89] => "\u{2014}",
            _ => "",
        })
    })
}

/// approvals::_plain: the text of a whole field with its reports and pointers set apart, for [`part`]. `names`:
/// the names of the act; `act`: the text right behind it.
#[rustfmt::skip]
fn plain(t: &S, conds: &[S], names: &S, act: bool) -> S {
    let mut t = t.with_all("$REPORT", "", |c: &Cap| fmt("{}\u{e000}{}", &[&c.s(1), &covered(&c.s(2))]));
    let name = rei(r"\A(?:(?:to|on|the|remote|branch) )*(?:{})\z", &[names]);
    t.gsub("$POINTER", "", |c: &Cap| {
        let (m, pre) = (c.s(0), c.s.upto(c.start()));
        let tag = m.m(r"\A\(", "");
        let x = pre.with(r".*(?:[;,()]|\.\s|:\s)", "s", "").with_all(r"\A\s+|\s+\z", "", "");
        let word = x.m(r"\w", "");
        let k = if tag && word { part(&x, conds, Some(names)) } else { None };
        let apart = if !tag {
            c.o(1).is_none() || !pre.m(r"$IFS|\b[UA]-[0-9]", "")
        } else if !word {
            act && !pre.m(r"\S", "")
        } else {
            x.m(&name, "")
                || k == Some(0) && x.m(r"$SHAS|\A$AS_STEP\z", "") && !x.m(r"$B(?:at|is|was|on|of|as|the|its)\z", "i")
        };
        if apart {
            m.with(r"\A(\s*)(.*)\z", "", |c: &Cap| fmt("{}\u{e008}\u{e006}{}\u{e008}", &[&c.s(1), &covered(&c.s(2))]))
        } else if k == Some(2) {
            m.with_all("[()]", "", |c: &Cap| covered(&c.s(0)))
        } else {
            m
        }
    });
    t
}

/// What [`part`] says of a part, and its notes.
#[derive(Default)]
struct Told {
    k: u8,
    notes: Vec<S>,
}

/// Each part with its answer, itself a note when that is more than 0; None when one asks.
fn tell(p: &[S], one: impl Fn(&S) -> Option<u8>) -> Option<Vec<Told>> {
    let one = |c: &S| {
        let k = one(c)?;
        let notes = if k > 0 { vec![c.clone()] } else { Vec::new() };
        Some(Told { k, notes })
    };
    p.iter().map(one).collect()
}

/// The notes of a record's line as they are gathered: each true for a condition; the ids that only point to
/// another entry; the length in characters.
#[derive(Default)]
struct Notes {
    l: Vec<(S, bool)>,
    ids: Vec<S>,
    len: usize,
}

impl Notes {
    /// approvals::_whole: the notes of one text of [`parts`]; None when it asks. A condition is one text, from
    /// its connector to the end of the sentence, the bracket or the field, and what holds the approval is
    /// looked for in all of it.
    fn whole(
        &mut self,
        (p, sep): &(Vec<S>, Vec<S>),
        told: &[Told],
        conds: &[S],
        st: Option<&S>,
    ) -> Option<()> {
        const REPORT: &str = r"\A\x{e000}";
        self.len += told
            .iter()
            .flat_map(|r| &r.notes)
            .map(|x| shown(x).len())
            .sum::<usize>();
        let mut next = 0;
        while next < p.len() {
            let i = next;
            let (c, r) = (&p[i], &told[i]);
            // "once (this session)": how often, not when
            let cut = c.m(r"\A$JOIN\z", "")
                && i + 1 < p.len()
                && told[i + 1].k > 0
                && !p[i + 1].m(REPORT, "")
                && !sep[i + 1].m(r"\.\s|\)", "")
                && !(c.m(r"once\z", "i") && p[i + 1].m(r"\A(?:(?:in|for) )?this [\w-]+\z", "i"));
            let mut t = match &r.notes[..] {
                [one] if r.k == 2 => one.clone(),
                _ => c.clone(),
            };
            let mut j = i;
            if cut || r.k == 2 {
                let mut open = 0;
                while j + 1 < p.len() {
                    let gap = &sep[j + 1];
                    let Some(now) = brackets(open, gap).filter(|_| !gap.m(r"\.\s", "")) else {
                        break;
                    };
                    open = now;
                    j += 1;
                    t.push(gap);
                    t.push(&p[j]);
                }
                // the brackets that end behind it
                let ends = sep[j + 1]
                    .0
                    .b
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| **b == b')');
                if let Some(at) = open.checked_sub(1).and_then(|n| ends.map(|x| x.0).nth(n)) {
                    t.push(&sep[j + 1].upto(at + 1));
                }
            }
            next = j + 1;
            // the question's own condition is printed as the question has it
            if cut && part(&fmt("{} {}", &[c, &p[i + 1]]), conds, st)? == 0 && j == i + 1 {
                continue;
            }
            if j == i {
                self.l.extend(r.notes.iter().map(|x| (shown(x), r.k == 2)));
                if r.k == 0 && c.m(r"\b[UA]-[0-9]", "") {
                    self.ids.push(shown(c));
                    self.len += c.len();
                }
                continue;
            }
            let l = (i..=j).filter(|n| told[*n].k > 0 && !p[*n].m(REPORT, ""));
            let all = join(" ", l.map(|n| &p[n])).with_all("$ELSE", "", "");
            if some(&all, &["$STOPS", "$NEEDS"]) {
                return None;
            }
            self.l.push((shown(&t), true));
        }
        Some(())
    }

    /// All notes, with the pointers when there are other words; None when they are too long to print.
    fn done(mut self) -> Option<Vec<(S, bool)>> {
        if self.len > 200 {
            return None;
        }
        if !self.l.is_empty() {
            self.l.extend(self.ids.into_iter().map(|x| (x, false)));
        }
        Some(self.l)
    }
}

/// How many brackets are open behind the text; None when one closes that was not opened.
fn brackets(open: usize, x: &S) -> Option<usize> {
    x.0.b.iter().try_fold(open, |n, b| match b {
        b'(' => Some(n + 1),
        b')' => n.checked_sub(1),
        _ => Some(n),
    })
}

/// approvals::_part: 0 when the text is known and harmless or the question's own condition, 1 for a note, 2
/// for a condition or an order that the summary adds, None when it asks. `st`: the names of the act, when
/// the text stands behind a commit.
#[rustfmt::skip]
fn part(t: &S, conds: &[S], st: Option<&S>) -> Option<u8> {
    if t.m(r"\A\x{e000}", "") {
        return Some(1);
    }
    if t.m(r"\A\x{e006}", "") {
        return Some(0);
    }
    let t = &t.with(r"\s*\x{e002}[^\x{e003}]*\x{e003}+\z", "", "");
    if t.m(r"\A(?:(?:not |un)verified|$BARRED|$LASTLY)\z", "i") {
        return Some(1);
    }
    if t.m(r"\A(?:$ITEM|$AS_STEP|$NARROW|once(?: only)?|only once|now|please|not (?:before|earlier|sooner))\z", "i") {
        return Some(0);
    }
    // "once CI is green, else ask"
    if let Some(c) = t.cap(r"\A(.+?)$ELSE\z", "").map(|c| c.s(1)) {
        let k = part(&c, conds, st)?;
        return (k == 2 || k == 0 && c.m("$IFS", "")).then_some(2);
    }
    // another ruling's number says something of the approval, unless the text only points to it
    if t.with_all("$REFERS", "", "").m(r"\b[UA]-[0-9]", "")
        || t.m(r"\A(?:(?:(?:the|this) )?(?:approval|yes|it) (?:has |is |was )?)?ended$E", "i")
    {
        return None;
    }
    // another repository
    if t.m(r"\b(?!(?:the|this|local|current|same|whole|in|at|of|main)\b)[\w-]+ repo(?:sitory|s)?\b", "i") {
        return None;
    }
    // "docs only": what the page or commit is about
    if let Some(w) = t.cap(r"\A([\w-]+) only\z", "i").map(|c| c.s(1))
        && !some(&w, &["$WIDER", "$HOLD", "$HELD"])
    {
        return Some(1);
    }
    // the question's own condition, told as one
    if t.m(r"\A(?:(?:only|and) )?$CONN", "i") {
        let words = |x: &S| -> BTreeSet<S> {
            let l = x.firsts(r"([\w.]*\w)", "").into_iter();
            l.filter(|w| !w.m(r"\A(?:after|once|when|whenever|if|as|soon|the|a|an|its|it|is|are|has|have|been|and|only|in|on|of|to|that|this)\z", "i"))
                .map(|w| stem(&w))
                .collect()
        };
        let h = words(t);
        if !h.is_empty() && conds.iter().any(|c| h.is_subset(&words(c))) {
            return Some(0);
        }
    }
    // the yes is still owed
    if t.m("$OWED", "") {
        return None;
    }
    // "as step 3 of the plan when CI is green": the rest speaks for itself
    if let Some(end) = t.cap(r"\A$AS_STEP(?= )", "i").map(|c| c.end()) {
        return part(&t.rest(end).with(r"\A ", "", ""), conds, st);
    }
    if let Some(x) = t.cap(r"\A(.*?)$IFS", "").map(|c| c.s(1)) {
        // "tip when the session began" tells of a time that is over
        let past = st.is_some() && !t.m("$NEEDS", "") && t.m(r"$B(?:when)$E.*$B(?:was|were|began|ran|\w+ed)$E", "i");
        let now = past && t.m("$B(?:is|are|has|have)$E", "i");
        if !past || now {
            if some(t, &["$WIDER", "$STOPS", "$NEEDS"]) || t.m(r"$B(?:then|and|also|plus|or)$E.*$B(?:push|merg|commit)\w*$E", "i") {
                return None;
            }
            // Perl reads $1 behind the last match, which has no group: then it is empty
            let x = if now { S::default() } else { x };
            if x.m(r"$B(?:not|never|\w+n['\x{2019}]t)$E", "i") {
                return None;
            }
            let x = x.with_all("$B(?:use|valid|only|just|first|to be|be|is|pushed|merged)$E", "i", "");
            return if some(&x, &["$HOLD", "$HELD", r"\b[UA]-[0-9]"]) { None } else { Some(2) };
        }
    }
    if t.m(r"\A$ORDER\z", "") && t.m("step [0-9]|U-[0-9]", "i")
        && !some(t, &["$WIDER", "$HOLD", "$HELD", "$STOPS", "$NEEDS"])
    {
        return Some(2);
    }
    if let Some(st) = st {
        let left = rei(r"(?<![\w\/-])(?:{})(?![\w\/-])|$SINCE|$SHAS|$B(?:local|remote|tip|head|commits?|state|current|branch|at|the|its|is|was|on|of|as)$E|=", &[st]);
        let x = t.with_all(&left, "", "");
        let bare = t.with_all(r"$B(?:without|no|not) (?:any |local |new |other |uncommitted |further )*(?:changes?|commits?|edits?)$E|$B(?:ignored by)$E", "i", "");
        if t.m("$STOPS", "") || t.m("$B(?:re-?)?ask (?:again|first|before)$E", "i") || bare.m("$WIDER", "") {
            return None;
        }
        if !x.m(r"\w", "") {
            return Some(0);
        }
        // it ran already, another act goes with it, or the commit is that of another branch
        let other = rei(r"$B(?:local|remote|branch) (?!(?:tip|head|commits?|copy|state|branch|clone|checkout|ref|is|was|at|(?:{}))(?![\w\/-]))([\w.\/-]+) (?:tip |head |at |\@ ?)*$SHAS", &[st]);
        if t.m(r"(?<!not )(?<!not yet )(?<!be )$B(?:pushed|merged|executed)$E|$B(?:then|and|also|plus)$E.*$B(?:push|merg|ship|publish|tag)\w*$E", "i")
            || t.m(&other, "")
        {
            return None;
        }
        return Some(1);
    }
    if some(t, &["$WIDER", "$HOLD", "$HELD", "$B$CONN"])
        || t.m(r"$B(?:push|merg|ship|publish|tag)\w*$E|$B(?:all|every|any) (?:the |other )?(?:branch|remote|repo)\w*$E|$B(?:void\w*|lapsed|froz\w+|forbid\w*|forbad\w*|prohibit\w*|banned|disallow\w*|overrul\w*|overrid\w*)$E", "i")
    {
        return None;
    }
    Some(1)
}

/// approvals::_only: what matches a whole clause that limits the approval to its own act.
fn only(push: bool, names: &S) -> Rc<Re> {
    let doing = s(if push {
        "(?^i:pushing|(?:the |this |a |one )?(?:plain |normal |ordinary )?push(?: of)?)"
    } else {
        "(?^i:merging|(?:the |this |a |one )?merge(?: of)?)"
    });
    let thing = rei(
        r"(?:(?:the|local|remote|branch) )*(?:{})(?![\w\/-]|\.\w)(?: branch)?",
        &[names],
    );
    let thing = thing.qr();
    rei(
        r"\A(?:(?:it|this|that|(?:the|this) approval) )?(?:(?:only |just )?(?:covers?|covering|allows?|includes?|is for|for)(?: only| just)?|only|just) {}(?: {})?(?: (?:to|into) {})?(?: only| alone)?\z",
        &[&doing, &thing, &thing],
    )
}

/// The names as alternatives of a pattern, the longest first.
fn by_length(mut l: Vec<S>) -> S {
    l.sort_by_key(|x| std::cmp::Reverse(x.len()));
    any(&l)
}

fn mr_forms(i: &S) -> [S; 4] {
    ["MR !{}", "PR !{}", "!{}", "#{}"].map(|p| fmt(p, &[i]))
}

/// approvals::_used_at.
fn used_at(rest: &S) -> Option<f64> {
    let c = rest.cap(
        r"\b(?:used|done|pushed|merged) ([0-9]{4})-([0-9]{2})-([0-9]{2})[ T]([0-9]{2}):([0-9]{2})",
        "",
    )?;
    let l: Vec<String> = (1..=5)
        .map(|k| String::from_utf8_lossy(&c.s(k).0.b).into_owned())
        .collect();
    crate::timefmt::parse_iso(&format!("{}-{}-{}T{}:{}:00", l[0], l[1], l[2], l[3], l[4]))
}

/// approvals::_refusal: the text refuses and says nothing else.
fn refusal(x: &S) -> bool {
    let mut x = english(x).with_all("$CALM|$NOASK", "", " x ");
    x.gsub(r"[^\w\s']+", "", " ");
    if x.gsub("$HOLD", "", " ") == 0 {
        return false;
    }
    x.gsub("$B(?:$FILL)$E", "", " ");
    !x.m(r"\w", "")
}

impl Ap<'_> {
    /// approvals::_heard.
    fn heard(&self, g: &Given) -> Option<Heard> {
        let l = around(&g.words, g.msg.as_ref(), g.num);
        if l.is_empty() {
            return None;
        }
        let (asked, how) = item_of(&g.text, g.how, &l);
        let q = said(&l);
        let own = join("\n", &texts(l));
        self.risky(&asked, &own)?;
        let view = View::default();
        let w = self.read(&q, &view, true, false, false)?;
        let ask = asking(&asked, how);
        if let [r] = &w.req[..] {
            if some_of(&w.beside, "$WORKS") {
                return None;
            }
            return Some(Heard {
                r: r.clone(),
                own: w.cond,
                theirs: Vec::new(),
                from: own,
                raw: ask.map(|a| a.raw),
                asked,
            });
        }
        if !w.req.is_empty() || w.yes == 0 {
            return None;
        }
        let ask = ask?;
        let one = std::slice::from_ref(&ask.text);
        let a = self.read(one, &view, true, ask.noun, true)?;
        // exactly one act: a yes to "fix the typo and push main" is no yes to the push alone
        let known = |t: &S| t.m(r"\A(?:$OPEN )*(?:$STATUS|$CHECKED|$COUNTED|$CALM)\z", "");
        let [r] = &a.req[..] else {
            return None;
        };
        a.beside.iter().all(known).then(|| Heard {
            r: r.clone(),
            own: w.cond,
            theirs: a.cond,
            from: asked.clone(),
            raw: Some(ask.raw),
            asked,
        })
    }

    /// approvals::_heard_act: the one ordinary push or merge that the user's words ask for, or that the
    /// question asks for which they answer, as an entry of its own.
    pub fn heard_act(&self, e: &Entry, g: &Given) -> Option<Entry> {
        // every record is held against every answer: what an answer says is read once
        let mut key = vec![0];
        let num = s(&g.num.map(|n| n.to_string()).unwrap_or_default());
        let none = S::default();
        let msg = g.msg.as_ref().unwrap_or(&none);
        for x in [&g.words, &g.text, &s(g.how), msg, &num]
            .into_iter()
            .chain(&g.descs)
        {
            key.extend_from_slice(&x.0.key_form());
            key.push(0);
        }
        let kept = self.heard.borrow().get(&key).cloned();
        let h = kept.unwrap_or_else(|| {
            let (h, gone) = losing(|| self.heard(g).map(Rc::new));
            if !gone {
                self.heard.borrow_mut().insert(key.clone(), h.clone());
            }
            h
        })?;
        let r = &h.r;
        let push = r.acts.contains("push");
        if r.acts.len() != 1
            || !push && !r.acts.contains("merge")
            || r.to.len() != 1
            || r.all
            || !r.tags.is_empty()
        {
            return None;
        }
        let text = r.text.as_ref()?;
        let to = &r.to[0];
        if !push && r.ids.is_empty() == r.src.is_empty() {
            return None;
        }
        let conds: Vec<S> = h.own.iter().chain(&h.theirs).cloned().collect();
        let l = self.line_of(e, push, r, &conds, h.raw.as_ref(), &h.asked)?;
        // of several merge requests the record's own
        let own = |i: &&i64| l.mr.is_empty() || l.mr.contains(&id_key(**i));
        let ids: Vec<i64> = r.ids.iter().filter(own).copied().collect();
        let action = if ids.is_empty() || push {
            text.clone()
        } else {
            let l: Vec<S> = ids.iter().map(|i| s(&format!("!{i}"))).collect();
            fmt("merge {} into {}", &[&join(" and ", &l), to])
        };
        let mut targets = vec![fmt("branch {}", &[to])];
        let src = r.src.iter().filter(|b| *b != to);
        targets.extend(src.map(|b| fmt("branch {}", &[b])));
        targets.extend(ids.iter().map(|i| s(&format!("MR !{i}"))));
        let mut x = Entry {
            id: e.id.clone(),
            quote: e.quote.clone(),
            scope: e.scope.clone(),
            used: e.used,
            standing: e.standing,
            record: Some(Rc::new(e.clone())),
            words: true,
            targets_text: join(", ", &targets),
            targets,
            action,
            ..Entry::default()
        };
        let c = self.classes(&x);
        if c.gate.is_some() || c.loose || self.listed(&x.action, &x.targets_text, &g.words, &g.text)
        {
            return None;
        }
        let o = match c.ord {
            Some(o) => o,
            None => Rc::new(self.ordinary(&x, true)?),
        };
        let rest = fmt("{} ", &[&e.rest.clone().unwrap_or_default()]);
        if !h.own.iter().all(|c| held(c, &rest)) {
            return None;
        }
        // another act inside a condition would be read as approved
        let acts =
            |c: &S| c.len() > 300 || c.m("$WIDER", "") || c.m("$B$ACTS(?:e?s|e?d|ing)?$E", "i");
        if conds.iter().any(acts) {
            return None;
        }
        for x in [&x.action, &x.targets_text].into_iter().chain(&h.own) {
            key.extend_from_slice(&x.0.key_form());
            key.push(0);
        }
        let kept = self.granted.borrow().get(&key).copied();
        let ok = kept.unwrap_or_else(|| {
            let record = fmt("{} {}", &[&x.action, &x.targets_text]);
            let (ok, gone) = losing(|| self.grants(&record, &conds, &o, g).is_some());
            if !gone {
                self.granted.borrow_mut().insert(key, ok);
            }
            ok
        });
        if !ok {
            return None;
        }
        x.conds = conds.iter().map(|c| as_written(c, &h.from)).collect();
        x.seen = l.seen.map(|c| fmt("{} @ {}", &[to, &c]));
        split_notes(&mut x, l.notes);
        Some(x)
    }

    /// approvals::_conditional.
    pub fn conditional(&self, e: &Entry, g: &Given) -> Option<Entry> {
        self.heard_act(e, g).filter(|h| !h.conds.is_empty())
    }

    /// approvals::_line_of.
    #[rustfmt::skip]
    fn line_of(&self, e: &Entry, push: bool, r: &Act, conds: &[S], raw: Option<&S>, ctx: &S) -> Option<Line> {
        let rest = e.rest.as_ref().filter(|x| x.len() <= 2000)?;
        let to = &r.to[0];
        let mut key = Vec::new();
        for x in [e.pre.as_ref().unwrap_or(&S::default()), rest, ctx] {
            key.extend_from_slice(&x.0.key_form());
            key.push(0);
        }
        key.push(u8::from(e.used));
        let kept = self.lines.borrow().get(&key).cloned();
        let f = kept.unwrap_or_else(|| {
            let f = Rc::new(fields(e, ctx));
            self.lines.borrow_mut().insert(key, f.clone());
            f
        });
        // the question the record quotes is the one found, whole or a part of it
        if !asked_so(&f.asked, raw, ctx) {
            return None;
        }
        let all = join(" · ", [&f.action, &f.targets].into_iter().chain(&f.more));
        let all = all.with_all(r"\((?:fix(?:es)?|closes?|refs?|see) #[0-9]+\)", "i", "");
        let mut rem: BTreeSet<S> = r.rem.iter().map(S::lc).collect();
        if rem.is_empty() {
            rem.insert(s("origin"));
        }
        let b: BTreeSet<&S> = std::iter::once(to).chain(&r.src).collect();
        let i: BTreeSet<S> = r.ids.iter().map(|n| id_key(*n)).collect();
        let n = self.names(&all.with_all(":", "", " : "));
        if !n.branch.iter().all(|x| b.contains(x)) || !n.mr.is_subset(&i) {
            return None;
        }
        let repo = self.repo();
        let words = all.firsts(r"([\w.-]+)", "");
        let mut told = words.iter().map(S::lc).filter(|w| repo.remote.contains(w));
        if !n.remote.is_subset(&rem) || told.any(|w| !rem.contains(&w)) {
            return None;
        }
        let other = |x: &S| !b.contains(x) && !rem.contains(&x.lc()) && *x != "HEAD";
        if all.firsts(&re(r"([\w./-]+):{}\b", "", &[&quote(to)]), "").iter().any(other) {
            return None;
        }
        // a merge names what it merges
        if !push && n.mr.is_empty() && !r.src.iter().any(|x| n.branch.contains(x)) {
            return None;
        }
        // the act: the shortest beginning of the action that parses to it
        let own = &f.action;
        let mut x = own.clone();
        x.sub(r"\A(push|merg)(?:ing|e? of)(?= )", "i", |c: &Cap| s(if c.s(1).lc() == "merg" { "merge" } else { "push" }));
        x.sub(r"\A((?:git )?push|merge) only(?= )", "i", "$1");
        let qto = quote(to);
        x.sub(&rei(r"\Apush (?:the|this) (?:current|checked-out) branch(?: \((?={}\))|, )({})\)?", &[&qto, &qto]), "", "push $1");
        if !x.0.b.is_ascii() && x.m("[^\\x00-\\x7f]", "") && x.m(r"[^\W_a-zA-Z0-9]", "") {
            x = english(&x);
        }
        let mut names: Vec<S> = b.iter().map(|x| (*x).clone()).collect();
        for r in &rem {
            names.extend([fmt("{}/{}", &[r, to]), r.clone()]);
        }
        names.extend(i.iter().flat_map(mr_forms));
        let names = by_length(names);
        let thing = rei(r"(?:(?:the|local|remote|branch|repo) )*(?:{})(?![\w\/-]|\.\w)(?: branch)?(?:$AT_STATE)?(?:$PAREN)*", &[&names]).qr();
        let act = if push { "push" } else { "merge" };
        let mut rest = match self.act_at(&x, act, to) {
            Some(mut rest) => {
                if push {
                    let p = rei(r"\A(?:$AT_STATE|$PAREN| branch\b| (?:to|on|at|\x{2192}|->) (?:the )?(?:remote |branch )*(?:{})(?![\w\/-]|\.\w))", &[&names]);
                    while rest.sub(&p, "", "") {}
                }
                rest
            }
            None => {
                // the bare verb: the targets begin with the branch, a merge's with its source or request
                if !x.m(&rei(r"\A(?:git )?{}\z", &[&s(act)]), "") || !f.targets.m(&re(r"\A{}", "", &[&thing]), "") {
                    return None;
                }
                let first: Vec<S> = if push {
                    std::iter::once(to.clone()).chain(rem.iter().map(|r| fmt("{}/{}", &[r, to]))).collect()
                } else {
                    let ids = i.iter().flat_map(|i| mr_forms(i).into_iter().take(3));
                    r.src.iter().cloned().chain(ids).collect()
                };
                if !f.targets.m(&re(r"\A(?:(?:the|local|branch) )*(?:{})(?![\w\/-])", "", &[&any(&first)]), "") {
                    return None;
                }
                S::default()
            }
        };
        while rest.sub(r"\A(?:$AT_STATE|$PAREN| only(?! (?:as|per|under)$E| ?\()| (?:with|as|by) $GENTLE| to the remote| (?:of|in|from) (?:this|the) (?:(?:main|current|same) )?(?:repo(?:sitory)?|worktree|checkout|clone))(?= |[,;:.]|\z)", "i", "") {}
        // what is tied to the act by a small word is another object, place or way
        let named = rest.cap(r"\A in the ([\w-]+) repo", "i").map(|c| fmt(" {} ", &[&c.s(1).lc()]));
        if named.is_none_or(|w| w.m(&re(r"\A{} \z", "", &[&repo.word]), "")) {
            rest.sub(r"\A in (?:this|the) (?:[\w-]+ )?repo(?:sitory)?(?= |[,;:.]|\z)", "i", "");
        }
        if !rest.m(r"\A $LASTLY(?=[ ,;:.)]|\z)", "") {
            if rest.m(r"\A ?(?:to|of|from|into|onto|on|in|over|at|via|through|for|by|under|against|instead)\b", "i") {
                return None;
            }
            // so is another word right behind the branch, but for one that tells of the act
            if rest.cap(r"\A ([^\W_][\w-]*)", "").is_some_and(|c| !c.s(1).m(r"\A(?:as|per|incl|including|containing|with|without|using|after|once|when|if|as|provided|assuming|following|now|please|right|immediately|directly|then|and|plus|only|no|not)\z", "i")) {
                return None;
            }
            if rest.m(r"\A [^,;:.(\x{2014}\x{e009}]* (?:to|onto|into) ", "i") && !rest.m(r"\A $IFS", "") {
                return None;
            }
        }
        if let Some(w) = rest.cap(r"\A(?:,| and| &| \+| plus|, and)\s*([\w.\/-]+)(.*)\z", "is").map(|c| c.s(1)) {
            if !rest.m(r"\A,\s", "") && !w.m(r"\A(?:then|report|tell|watch|pull|update|continue|check|let|go|start|show|write|note)\z", "i") {
                return None;
            }
            if rest.m(r"\A,\s*[\w.\/-]+\s*\z", "") && part(&w, &[], None) != Some(0) {
                return None;
            }
        }
        let mut notes = Notes { ids: f.ids.clone(), ..Notes::default() };
        let same = only(push, &names);
        let itself = rei(r"\A(?:(?:to|on) )?(?:(?:the )?remote )?(?:{})\z", &[&names]);
        // a note that names the branch again, or a repository, tells of another place
        let place = rei(r"(?<![\w\/-])(?:{})(?![\w\/-])|\brepo(?:sitory|s)?\b|\@", &[&names]);
        let one = |c: &S, at: bool, st: bool| -> Option<u8> {
            if c.m(&same, "") || c.m(&itself, "") {
                return Some(0);
            }
            let k = part(c, conds, st.then_some(&names))?;
            let tied = if st { r"\A(?:to|into|onto)\b" } else { r"\A(?:to|of|from|into|onto|on|in|over|at|via|through|for|by|and)\b" };
            let away = k == 1 && (!st && c.m(&place, "") || at && c.m(tied, "i") && !c.m(r"\A$LASTLY\z", ""));
            (!away).then_some(k)
        };
        let take = |notes: &mut Notes, t: &S| -> Option<()> {
            let p = parts(t, false);
            let told = tell(&p.0, |c| one(c, false, false))?;
            notes.whole(&p, &told, conds, None)
        };
        if x != *own && rest.m(r"\w", "") {
            // text of another script is put in English to be read, so its note is the action as it stands
            if some(own, &["$HOLD", "$HELD", "$WIDER", "$B$CONN"]) {
                return None;
            }
            take(&mut notes, &rest)?;
            notes.l = vec![(own.clone(), false)];
        } else {
            take(&mut notes, &plain(&rest, conds, &names, true))?;
        }
        let from = any(&rem);
        // when the commit was read, told by the question's own condition, which is printed
        let tgt = f.targets.with_all(r"(\([^()]*$SHAS (?:$SINCE)), before ([^(),;]+)\)", "", |c: &Cap| {
            let (a, b) = (c.s(1), c.s(2));
            if part(&fmt("after {}", &[&b]), conds, None) == Some(0) {
                fmt("{})", &[&a])
            } else {
                fmt("{}, before {})", &[&a, &b])
            }
        });
        // what stands behind the state of a branch tells where the commit comes from: text of a state
        let bare = rei(r"(?:(?:the|local|remote|branch|repo) )*(?:{})(?![\w\/-]|\.\w)(?: branch)?", &[&names]).qr();
        let into = re(r"\A(?:to|into)(?= {}(?:\z| ))", "", &[&thing]);
        let things = re(r"\A{}(?:(?: ?(?:\x{2192}|->|\/|&) ?| (?:to|into|and|on|at|in) | ){})*\z", "", &[&thing, &thing]);
        let remote = rei(r"\A(?:remote )?(?:{}) \@ (?:branch )?{}\z", &[&from, &qto]);
        let state = rei(r"\A{}(?:(?: ?(?:\x{2192}|->|\/|&) ?| (?:to|into|and|on) | ){})*(?: ?\@ ?| (?=(?:at|as|from|is|was|still|now)\b|$SHAS))(?!repo HEAD)", &[&bare, &bare]);
        let another = rei(r"\A(?!(?:tip|head|commit|now|still|seen|currently|(?:{}))(?![\w\/-]))[\w.\/-]+ $SHAS", &[&names]);
        let head = re(r"\A(?:{} )?(?:is |was )?at (?:the )?(?:repo(?:sitory)? )?(?:HEAD|tip)(?: $SHAS)?(?= |\z)", "", &[&thing]);
        let first = re(r"\A{}(?= )", "", &[&thing]);
        let any_name = re(r"\b(?:{})\b", "", &[&names]);
        let mut st = false;
        let p = parts(&plain(&tgt, conds, &names, false), true);
        let mut told: Vec<Told> = Vec::new();
        for t in &p.0 {
            let (mut t, was) = (t.clone(), st);
            told.push(Told::default());
            st = st || t.m(r"\@|$SHAS|\b(?:tip|head|commit)\b", "i");
            // "main @ 6e3a688, to origin/main"
            if t.sub(&into, "", "") {
                t.sub(r"\A ", "", "");
            }
            if t.m(&things, "") || t.m(&remote, "") {
                continue;
            }
            // Perl drops the branch and its state here even where the next test then fails
            if t.sub(&state, "", "") && !t.m(r"\A(?:is |was )?at (?:the )?(?:repo(?:sitory)? )?(?:HEAD|tip)(?: $SHAS)? ", "") {
                if t.m(r"\A(?:as|from) (?:an? |the (?:other|fork))", "i") {
                    return None;
                }
                st = true;
                // "origin @ dev": a single word is a name
                if t.m(r"\A[\w.\/-]+\z", "") && part(&t, &[], Some(&names)) != Some(0)
                    || t.m(&another, "") && !t.m(r"\A$SHAS", "")
                {
                    return None;
                }
            } else if t.sub(&head, "", "") {
                if !t.m(r"\w", "") {
                    continue;
                }
            } else if t.sub(&first, "", "") {
                if t.m(r"\A (?:to|of|from|into|onto|on|in|over|at|via|through|for|by|and)\b", "i") {
                    return None;
                }
            } else if !was && (t.m(r"\@|\x{2192}|->|\A[\w.\/:-]+\z", "") || t.m(&any_name, "")) {
                return None;
            }
            let last = told.last_mut()?;
            for c in parts(&t, false).0 {
                let k = one(&c, true, st)?;
                last.k = last.k.max(k);
                if k > 0 {
                    last.notes.push(c);
                }
            }
        }
        notes.whole(&p, &told, conds, Some(&names))?;
        for t in &f.more {
            take(&mut notes, &plain(t, conds, &names, false))?;
        }
        let notes = notes.done()?;
        let seen = rei(r"(?<![\w\/.-]){}(?: branch)?(?: (?:to|into|\x{2192}|->) (?:{}))?(?: \@ ?| \(| at (?:the )?(?:repo(?:sitory)? )?(?=HEAD |tip ))(?:(?:the|its|local|current|branch|commit|tip|head|is|was|{}) )*([0-9a-f]{7,40})\b", &[&qto, &names, &qto]);
        let line = fmt("{} · {}", &[&f.action, &f.targets]);
        Some(Line { mr: n.mr, notes, seen: line.cap(&seen, "").map(|c| c.s(1)) })
    }

    /// approvals::_act_at: what follows the shortest beginning of the text that is that act to that branch.
    fn act_at(&self, x: &S, act: &str, to: &S) -> Option<S> {
        if !x.m(&rei(r"\A(?:git |squash[- ])?{}\b", &[&s(act)]), "") {
            return None;
        }
        let x = self.untitled(x);
        let w = &self.repo().word;
        let none = BTreeMap::new();
        let ends = x.all(r"(?<=[\w!])(?=[ ,;:.)]|\z)", "").into_iter();
        for at in ends.take(24).map(|c| c.end()) {
            let Some(p) = self.act(plain_words(&x.upto(at)), true, &none, w) else {
                continue;
            };
            if p.acts.iter().all(|a| *a == act) && join(" ", &p.to) == *to {
                return Some(x.rest(at));
            }
        }
        None
    }

    /// approvals::_outside: the notes of the text beside a plain record's own fields.
    fn outside(
        &self,
        e: &Entry,
        conds: &[S],
        o: &Ordinary,
        raw: Option<&S>,
        ctx: &S,
    ) -> Option<Vec<(S, bool)>> {
        if e.rest.as_ref().is_some_and(|x| x.len() > 2000) {
            return None;
        }
        let b: Vec<S> = o.to.iter().chain(&o.src).cloned().collect();
        let mut l = b.clone();
        l.push(o.remote.clone());
        l.extend(b.iter().map(|x| fmt("{}/{}", &[&o.remote, x])));
        l.extend(o.ids.iter().flat_map(mr_forms));
        let same = only(!o.acts.contains("merge"), &by_length(l));
        let names = by_length(b.iter().chain([&o.remote]).cloned().collect());
        let f = fields(e, ctx);
        if !asked_so(&f.asked, raw, ctx) {
            return None;
        }
        let beside = |x: &&S| !e.action.has(x) && !e.targets_text.has(x);
        let m: Vec<&S> = f.more.iter().filter(beside).collect();
        // beside its fields too the record names no other remote, branch or merge request (Perl's
        // separator stands in single quotes, so it is this text itself)
        let all = join(r" \x{b7} ", m.iter().copied());
        let all = all.with_all(r"\((?:fix(?:es)?|closes?|refs?|see) #[0-9]+\)", "i", "");
        let n = self.names(&all);
        if !n.branch.iter().all(|x| b.contains(x)) || !n.mr.is_subset(&o.ids) {
            return None;
        }
        let rem = self.remotes(&S::default(), &all);
        if rem.iter().any(|r| *r != o.remote) {
            return None;
        }
        let mut notes = Notes {
            ids: f.ids.clone(),
            ..Notes::default()
        };
        let one = |c: &S| {
            if c.m(&same, "") {
                Some(0)
            } else {
                part(c, conds, None)
            }
        };
        for x in m {
            let p = parts(&plain(x, conds, &names, false), false);
            notes.whole(&p, &tell(&p.0, one)?, conds, None)?;
        }
        notes.done()
    }

    /// approvals::_risky: None when the push or merge itself deploys, touches production or goes around a
    /// rule, so that it asks; else the sentences beside the question that tell of such a thing.
    #[rustfmt::skip]
    fn risky(&self, text: &S, words: &S) -> Option<Vec<S>> {
        let tells = |x: &S| {
            let x = english(x).with_all("$B$NOACT", "", "");
            x.split(r"[,;:()]| (?:and|but|so|then|und|і|та|и) | [\x{2013}\x{2014}-] ", "").iter().any(|c| {
                let at = c.cap("$RISKY", "").map(|m| m.start());
                at.is_some_and(|at| !c.upto(at).m(r"$B(?:no|not|nothing|never|nobody|none|without|kein\w*|nicht|ohne|не|нічого|ничего|без)$E(?! (?:only|just)\b)|n't\b", "i"))
            })
        };
        if tells(words) {
            return None;
        }
        let l = texts(sentences(&unquoted(text)));
        let at = l.iter().rposition(asks);
        let mut also = Vec::new();
        for (i, t) in l.iter().enumerate() {
            if t.len() > LONG || !tells(t) {
                continue;
            }
            let x = english(t);
            // "OK?" asks for the sentence before it
            if at.is_some_and(|at| i == at || i + 1 == at && unmarked(&l[at]).m("$TAGQ", "")) {
                return None;
            }
            if x.m(r"$B(?:push|merg)\w*$E|\A(?:(?:and|but|so|then|note|also)[,:]? )*(?:it|this|that)$E", "i")
                || self.names(&x).branch.iter().any(|b| !b.m(r"\Aprod", "i"))
            {
                return None;
            }
            if at.is_some_and(|at| i + 3 >= at) {
                also.push(t.with_all(r"\s+", "", " "));
            }
        }
        (also.iter().map(S::len).sum::<usize>() <= 200).then_some(also)
    }

    /// One answer held against the record: the entry to print, or None when it does not grant the act.
    fn try_answer(&self, e: &Entry, o: Option<&Ordinary>, g: &Given) -> Option<Entry> {
        let l = around(&g.words, g.msg.as_ref(), g.num);
        if l.is_empty() {
            return None;
        }
        let asked = item_of(&g.text, g.how, &l).0;
        let also = self.risky(&asked, &join("\n", &texts(l)))?;
        let h = match o {
            None => self.heard_act(e, g),
            Some(o) => {
                let record = fmt("{} {}", &[&e.action, &e.targets_text]);
                match self.grants(&record, &[], o, g) {
                    Some(conds) => Some(Entry { conds, ..e.clone() }),
                    None => self.conditional(e, g),
                }
            }
        };
        h.map(|h| Entry { also, ..h })
    }

    /// approvals::_settle: the entry to print, or None when the approval asks; then its reason, when one
    /// of these rules is it.
    ///
    /// Not as in Perl: it asks too when a later answer, or a line of a used approval that may be of the same act, is
    /// not read (mod.rs).
    pub fn settle(
        &self,
        e: &Entry,
        hits: &[Hit],
        log: &[LogRow],
        all: &[Entry],
        spent: &[Spent],
    ) -> Result<Entry, Option<String>> {
        let ord = if e.heard { None } else { self.classes(e).ord };
        let o = ord.as_deref();
        if !e.heard && o.is_none() {
            return Err(None);
        }
        let found = hits
            .iter()
            .find_map(|g| Some((self.try_answer(e, o, g)?, g)));
        let Some((mut h, g)) = found else {
            return Err(None);
        };
        if let Some(o) = o.filter(|_| h.record.is_none()) {
            let l = around(&g.words, g.msg.as_ref(), g.num);
            let (text, how) = item_of(&g.text, g.how, &l);
            let raw = asking(&text, how).map(|a| a.raw);
            let m = self.outside(e, &h.conds, o, raw.as_ref(), &text);
            split_notes(&mut h, m.ok_or(None)?);
        }
        if log.iter().any(|r| r.n > g.at && r.unread()) {
            return Err(Some(UNREAD.into()));
        }
        let act = match (&h.record, &ord) {
            (None, Some(o)) => Rc::clone(o),
            _ => Rc::new(self.ordinary(&h, false).ok_or(None)?),
        };
        let deed = Deed {
            push: !act.acts.contains("merge"),
            to: act.to.clone(),
            ids: act.ids.clone(),
        };
        if !e.standing && !e.used {
            let yes = log.iter().find(|r| r.n == g.at).and_then(|r| r.ts);
            let late = |rest: &S| match (used_at(rest), yes) {
                (Some(at), Some(yes)) => yes < at + 60.0,
                _ => true,
            };
            let none = S::default();
            let told = all.iter().filter(|u| u.used && u.id != e.id);
            let told = told.map(|u| (&u.id, u.rest.as_ref().unwrap_or(&none), Some(u)));
            let lines = spent.iter().filter(|u| u.id != e.id);
            let lines = lines.map(|u| (&u.id, &u.rest, None));
            for (id, rest, u) in told.chain(lines) {
                if (u.is_some_and(Entry::unread_text) || rest.unread()) && late(rest) {
                    return Err(Some(UNREAD.into()));
                }
                let same = u.is_some_and(|u| self.tells(u, &deed)) || self.spends(rest, &deed);
                if same && late(rest) {
                    let id = String::from_utf8_lossy(&id.0.b).into_owned();
                    return Err(Some(format!("{id} of the same act is used")));
                }
            }
        }
        let last = self.stands(&deed, g.at, log, &|g| self.try_answer(e, o, g));
        let Some(last) = last else {
            let why = "the user wrote or answered something newer about it";
            return Err(Some(why.into()));
        };
        Ok(Entry {
            notes: h.notes.clone(),
            adds: h.adds.clone(),
            later: last.later,
            ..last.entry.unwrap_or(h)
        })
    }

    /// approvals::_spends: a used record of another form names the act's verb and its branch or one of its
    /// merge requests.
    fn spends(&self, t: &S, d: &Deed) -> bool {
        let verb = if d.push {
            r"$B(?:push|updat|send|sent|publish|upload|sync)\w*"
        } else {
            r"$B(?:merg|land)\w*"
        };
        if !t.m(verb, "i")
            || d.push && t.m(r"$B(?:merg|rebas)\w*", "i") && !t.m(r"$B(?:push)\w*", "i")
        {
            return false;
        }
        let n = self.names(t);
        !n.mr.is_disjoint(&d.ids) || d.ids.is_empty() && d.to.iter().any(|b| n.branch.contains(b))
    }

    /// approvals::_tells: the record's action tells of that act.
    fn tells(&self, e: &Entry, d: &Deed) -> bool {
        let f = fields(e, &S::default());
        let a = english(&f.action);
        if !a.m(if d.push { r"\bpush" } else { r"\bmerg" }, "i") {
            return false;
        }
        let n = self.names(&fmt("{} · {}", &[&a, &f.targets]));
        if !d.ids.is_empty() && !n.mr.is_empty() {
            return !n.mr.is_disjoint(&d.ids);
        }
        d.to.iter().any(|b| n.branch.contains(b)) || n.branch.is_empty() && n.mr.is_empty()
    }

    /// approvals::_stands: None when the approval no longer stands.
    #[rustfmt::skip]
    fn stands(&self, d: &Deed, n: usize, log: &[LogRow], answer: &dyn Fn(&Given) -> Option<Entry>) -> Option<Stands> {
        // the log keeps the last answers only
        if log.first().is_some_and(|r| r.n > n + 1) {
            return None;
        }
        let rows: Vec<&LogRow> = log.iter().filter(|r| r.n > n).collect();
        if rows.iter().map(|r| r.text.len() + r.ctx.len()).sum::<usize>() > READ_MAX {
            return None;
        }
        let verb = if d.push { r"$B(?:push\w*|пуш\w*|запуш\w*)$E" } else { r"$B(?:merg\w*|мерд?ж\w*|змерд?ж\w*)$E" };
        let verb = |x: &S| x.m(verb, "i");
        let at = re(r"(?<![\w\/-])(?:{})(?![\w\/-]|\.\w)", "", &[&any(&d.to)]);
        // "the main point" is no branch
        let branch = |x: &S| x.with_all(r"\b(?:the|an?|our|your|my|this|these|those|its|one|two|three) main (?!(?:branch|is|was|now|and|or|to)\b)(?=[a-z])", "i", "").m(&at, "");
        let ours = |x: &S| {
            let m = self.names(x);
            (m.branch.is_empty() || d.to.iter().any(|b| m.branch.contains(b)))
                && (m.mr.is_empty() || d.ids.is_empty() || !m.mr.is_disjoint(&d.ids))
        };
        let clean = |x: &S| {
            let l: Vec<S> = texts(sentences(x)).iter().map(english).collect();
            let w = self.read(&l, &View::default(), false, false, false);
            w.is_some_and(|w| w.yes > 0 && w.cond.is_empty() && w.req.is_empty())
        };
        let my_yes = |x: &S| x.m("$B(?:my|the) (?:yes|ok|okay|approvals?|go-ahead|permission)$E", "i");
        let mut entry = None;
        let (mut later, mut soft): (Vec<S>, Vec<S>) = (Vec::new(), Vec::new());
        let mut first = true;
        for r in rows {
            if r.text.m("$HALT", "") {
                return None;
            }
            let given = Given { words: r.text.clone(), text: r.ctx.clone(), how: r.how, msg: Some(r.text.clone()), num: None, descs: r.descs.clone(), at: r.n };
            let l = texts(sentences(&unquoted(&r.ctx)));
            // "OK?" asks for the sentence before it; a dialog's question may lack its mark
            let mut on = BTreeSet::new();
            for (i, x) in l.iter().enumerate() {
                if asks(x) || !r.how.is_empty() && i + 1 == l.len() {
                    on.insert(i);
                    if i > 0 && unmarked(x).m("$TAGQ", "") {
                        on.insert(i - 1);
                    }
                }
            }
            let ask = on.iter().map(|&i| &l[i]).filter(|x| x.len() <= LONG);
            let mut ask: Vec<S> = ask.map(english).collect();
            let x = if verb(&r.ctx) { asking(&r.ctx, r.how).map(|a| a.text) } else { None };
            if ask.is_empty() {
                ask.extend(x.clone());
            }
            let about = ask.iter().chain(&x).any(|x| verb(x) && ours(x));
            let sent = ask.iter().any(|x| {
                x.m("$B(?:send|put|move|bring|upload|sync|land|ship|publish|update|get)$E", "i")
                    && (branch(x) || x.m(r"$B(?:origin|the (?:\w+ )?commits?)$E", "i"))
                    && ours(x)
            });
            let left = ask.iter().any(|x| {
                (branch(x) || verb(x)) && ours(x) && x.m("$LEAVE", "")
                    || x.m(r"$B(?:(?:hold|wait|stop|cancel)$E(?: (?:with|off|on))* (?:it|this|that)(?: (?:back|off|up))?|still want (?:it|this|that)|keep (?:it|this|that) (?:local\w*|back))(?: for now)?\W*\z", "i")
            });
            let mut bare = ask.last().cloned().unwrap_or_default();
            bare.gsub(r"[.!?\x{ff1f},]+", "", " ");
            while bare.sub(r"\A\s*(?:$LEADS)(?=\s|\z)", "", "") {}
            bare.gsub(r"\A\s+|\s+\z", "", "");
            let open = !ask.is_empty() && bare.m(r"\A(?:(?:go ahead|go on|proceed|continue|carry on|weiter(?:machen)?|fortfahren|продовж\w*|продолж\w*|$GENERAL (?:with )?(?:it|this|that|them))(?: with (?:it|this|that))?)?(?: ?\b(?:anyway|now|still|then|too|here|please))*\z", "i");
            let dialog = !r.how.is_empty() && ask.iter().any(|x| branch(x) && ours(x));
            if dialog && !about {
                let picked = join("\n", std::iter::once(&r.text).chain(&r.note).chain(&r.descs));
                if some(&english(&picked), &["$LEAVE", "$HOLD"]) {
                    return None;
                }
            }
            if about || sent || left || open {
                match answer(&given) {
                    Some(h) => {
                        (entry, first) = (Some(h), true);
                        later.clear();
                        soft.clear();
                    }
                    None => {
                        let limits = |x: &S| some(x, &["$HOLD", "$B$CONN"]);
                        if about || left || !clean(&r.text) || r.descs.iter().any(limits) {
                            return None;
                        }
                    }
                }
                continue;
            }
            if first && r.how.is_empty() {
                first = false;
                let head = r.text.cap(r"\A([^,.!;\n]+)[,.!;]", "").map(|c| c.s(1));
                if ask.is_empty()
                    && (refusal(&r.text)
                        || head.is_some_and(|h| h.m("$HALT", ""))
                        || r.text.m(r"\A\s*(?:no|nope|nah|нет|нєт|ні|nein)\s*(?:[,.!;:]|[-\x{2013}\x{2014}] )", "i"))
                {
                    return None;
                }
            }
            let mut l = texts(sentences(&r.text));
            if let Some(n) = &r.note {
                l.extend(texts(sentences(n)));
            }
            for x in l {
                if x.len() > LONG {
                    if verb(&x) {
                        return None;
                    }
                    continue;
                }
                let t = english(&x).with_all("$CALM|$NOASK|$B$NOACT", "", " ");
                // an order to push or merge something is no limit of this one, but may be another way
                let order = t.m(r"\A(?:(?:$OPEN|(?:$YES)$E),? )*(?:push|merge)$E", "i");
                // in an answer a leading yes or no belongs to the question
                let mut own = english(&x).with_all("$CALM|$NOASK", "", " ");
                if !ask.is_empty() {
                    own.sub(r"\A\s*(?:yes|no|nope|так|ні|да|нет|ja|nein)(?=[\s,.!;:]|\z)", "i", "");
                }
                let another = if order {
                    !some(&t, &["$HOLD", "$HELD", "$B$CONN"])
                } else {
                    !(verb(&t) || branch(&t)) && ours(&t)
                        && (some(&own, &["$HOLD", "$HELD", "$LEAVE", "$B$CONN"]) || own.m("$B(?:PR|MR|(?:pull|merge) request)$E", "i"))
                };
                if another && !my_yes(&t) {
                    let mut x = x.with_all(r"\s+", "", " ");
                    if x.len() > 100 {
                        x = fmt("{}\u{2026}", &[&x.head(99)]);
                    }
                    if soft.len() > 1 {
                        soft.pop();
                    }
                    soft.push(x);
                }
                if !(verb(&t) || branch(&t) || my_yes(&t)) || !ours(&t) {
                    continue;
                }
                // "after the push, tell me the hash": what comes behind the act
                let u = t.with_all(r"$B(?:after|once|when|as soon as) (?:you(?:'re| are| have)? )?(?:(?:done|finished|ready) )?(?:with )?(?:the|that|this|your) (?:push|merge)(?: is (?:done|in|through|finished))?$E(?! (?:is|has|was|by)\b)", "i", "");
                if let Some(h) = answer(&given) {
                    (entry, first) = (Some(h), true);
                    later.clear();
                    soft.clear();
                    break;
                }
                if some(&u, &["$HOLD", "$HELD", "$B$CONN"]) {
                    return None;
                }
                if !order {
                    later.push(x.with_all(r"\s+", "", " "));
                }
            }
            if later.len() > 2 || later.iter().map(S::len).sum::<usize>() > 200 {
                return None;
            }
        }
        later.extend(soft);
        Some(Stands { entry, later })
    }
}

/// One of the texts holds the pattern.
fn some_of(l: &[S], p: &'static str) -> bool {
    l.iter().any(|x| x.m(p, ""))
}
