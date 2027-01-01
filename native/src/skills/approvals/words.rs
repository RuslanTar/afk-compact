//! words: the user's words for a push or merge, read by a closed rule (approvals.pm from `_standing_spans`
//! and `_counted` to `_grants`, with `_around`, `_item_of` and `_unquoted`): a message is read clause by
//! clause, each a request, an assent, a condition or a remark of a closed set, and any other clause makes
//! the approval ask. approvals.pm's comments say why each rule is there.
//!
//! `names` stands for Perl's `$is`: whether a shipped protected name is known as a branch.

use super::Ap;
use super::acts::{Act, Acts, Ordinary, plain_words, tag_among};
use crate::skills::gitfacts;
use crate::skills::perl::{Cap, Re, S, by_git, fmt, join, quote, re, s};
use crate::skills::quotes::{Fence, Given, chars, fences, fold, items, stem};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// How many joined clauses are tried as a request, how many tries a text gets, and how long a sentence
/// may be (`$SPAN`, `$TRIES`, `$LONG`).
const SPAN: usize = 40;
const TRIES: usize = 160;
pub const LONG: usize = 2000;

/// A sentence of a text, with its item number.
pub type Sentence = (Option<i64>, S);

// ------------------------------------------------------------------ standing words

/// approvals::_fold_words: lower case, one apostrophe, each run of white space one space (and the same
/// text with a line break for a run that holds one).
fn fold_words(q: &S) -> (S, S) {
    let mut w = q.lc();
    w.gsub(r"\xe2\x80[\x98\x99]", "", "'");
    w.gsub(r"[\x{2018}\x{2019}`]", "", "'");
    w.gsub(r"(\s+)", "", |c: &Cap| {
        s(if c.s(1).0.b.contains(&b'\n') {
            "\n"
        } else {
            " "
        })
    });
    let one = w.with_all("\\n", "", " ");
    (one, w)
}

/// approvals::standing_words: the user's words themselves make an approval standing.
pub fn standing_words(re: Option<&Rc<Re>>, q: &S) -> bool {
    // of an answer that is not read none is taken (the record asks)
    let Some(re) = re.filter(|_| !q.unread()) else {
        return false;
    };
    let (w, wl) = fold_words(q);
    w.all(re, "").iter().any(|c| {
        let at = c.start();
        // up to the first character of the match, which may stand before the phrase
        let head = w.upto(at + w.rest(at).offset(1));
        let before = head.fields(b' ');
        let last = &before[before.len().saturating_sub(3)..];
        if last
            .iter()
            .any(|x| x.m(r"\A(?:not|don'?t|never|no)[.,;:!?)]*\z", ""))
        {
            return false;
        }
        // "without asking" after a negation anywhere earlier in its sentence is a prohibition
        if w.rest(at).m(r"\A[^a-z'-]?without asking", "") {
            let clause = head.cap(r"([^.;!?]*)\z", "").map(|c| c.s(1));
            if clause.is_some_and(|x| x.m(r"(?:^|[^a-z'])(?:not|don'?t|never|no)(?![a-z'])", "")) {
                return false;
            }
        }
        // the clause that holds the phrase also says one time
        let a = wl.upto(at).cap(r"([^.;!?\n]*)\z", "").map(|c| c.s(1));
        let b = wl.rest(at).cap(r"\A([^.;!?\n]*)", "").map(|c| c.s(1));
        let clause = fmt("{}{}", &[&a.unwrap_or_default(), &b.unwrap_or_default()]);
        !clause.m("$ONCE_WORDS", "")
    })
}

// ------------------------------------------------------------------ sentences

/// approvals::_counted: a text in parentheses only counts, names or tells a state.
fn counted(x: &S) -> bool {
    x.split(", | and ", "").iter().all(|c| {
        !c.m(r"\A$HOLD\z", "")
            && c.m(
                r"\A(?:$COUNTED|$STATUS|$NOFORCE|$FF|yes\/no|[0-9a-z][\w.\/-]*)\z",
                "",
            )
    })
}

/// approvals::_english, kept for the texts of a run.
pub fn english(x: &S) -> S {
    // whether a text is one of characters shows in what is cut from it (Ap::branch_word)
    thread_local!(static KEPT: RefCell<HashMap<(bool, S), S>> = RefCell::default());
    let key = (x.0.utf8, x.clone());
    if let Some(e) = KEPT.with_borrow(|k| k.get(&key).cloned()) {
        return e;
    }
    let e = to_english(x);
    KEPT.with_borrow_mut(|k| {
        if k.len() > 4096 {
            k.clear();
        }
        k.insert(key, e.clone());
    });
    e
}

#[rustfmt::skip]
fn to_english(x: &S) -> S {
    let mut x = chars(x);
    x.gsub(r"[\x{2018}\x{2019}\x{2bc}]", "", "'");
    x.gsub(r#"[`"*\x{201c}\x{201d}\x{201e}\x{ab}\x{bb}]"#, "", "");
    x.gsub(r"\s+", "", " ");
    x.gsub(r"\A | \z", "", "");
    x.gsub("$B(?:pls|plz|pleas)$E", "i", "please");
    x.gsub("$B(can|could) u$E", "i", "$1 you");
    x.gsub("${B}u (?=(?:can|may)$E)", "i", "you ");
    x.gsub("$B(?:psuh|pushh|puhs)$E", "i", "push");
    x.gsub("$B(?:merg|mrege|megre)$E", "i", "merge");
    x.gsub("${B}go ahed$E", "i", "go ahead");
    x.gsub(r"${B}commit ?\+ ?push$E", "i", "commit and push");
    x.sub(r"\A(?:a )?direct (?=push to )", "i", "");
    x.sub(r"\Apush,? tag,? (?:and )?release\z", "i", "push, tag and release");
    x.gsub("${B}cut (?:the|a) release$E", "i", "release it");
    x.gsub("$B(merge(?: (?:it|$MR[0-9]+))?) (?:with|as)(?: an?)? squash(?: commit)?$E", "i", "$1");
    x.gsub("$B(?:пуш|пушик)$E", "i", "push");
    x.gsub("$B(?^i:(?:з?роби(?:ти|мо)?|зробіть|с?дела(?:й|йте|ть)|mach(?:e|en|st)?)(?: (?:bitte|einen|den|ein|das|мені|мне))*) (?=(?:push|merge|commit)$E)", "i", "");
    x.gsub("$B(?^i:(?:з?роби(?:ти|мо)?|зробіть|с?дела(?:й|йте|ть)|mach(?:e|en|st)?)(?: (?:bitte|einen|den|ein|das|мені|мне))*) (?:реліз|релиз|release)$E", "i", "release it");
    x.gsub("$B(?:залий|залей)(?= (?:(?:все|всё|зміни|изменения|це|это) )?(?:в|у|на) )", "i", "push");
    x.gsub(r"\x{1f44d}[\x{1f3fb}-\x{1f3ff}]?", "", " yes ");
    x.gsub(r"\A +| +\z", "", "");
    x.gsub("  +", "", " ");
    x.gsub("$B(?:за|з|с)?пуш(?:и|ь|ити|ить|іть|те|ни|ай)?$E|${B}пушимо?$E|$B(?:за)?push(?:e|en|ити|ить|и|ь)$E", "i", "push");
    x.gsub("$B(?:за|з|с)?мерд?ж(?:и|ь|ити|ить|іть|те)?$E|$B(?:влий|влити|злий|злити|влей|влить|слей|слить|mergen?)$E", "i", "merge");
    if x.m("$B(?:push|merge)$E", "i") && !x.m("$B(?:in this|in the|in order)$E", "i") {
        x.gsub(r"$B(?:в|у|на|до|во|auf|nach|zu|in den|in)(?= (?:(?:branch|гілку|ветку|den branch) )?[A-Za-z0-9_][A-Za-z0-9_.\/-]*(?:[ ,.!?]|\z))", "i", "to");
    }
    x.gsub("$B(?:гілку|ветку|den branch)$E", "i", "branch");
    if x.m("$B(?:push|merge)$E", "i") {
        x.gsub("$B(?:це|його|її|это|его|её|es|das)$E", "i", "it");
    }
    x.gsub("$B(?:(?:die )?änderungen|зміни|изменения)$E", "i", "changes");
    x.gsub("$B(?:і|й|та|и|und)$E", "i", "and");
    x.gsub("$B(?:але|но|aber)$E", "i", "but");
    x.gsub(" & ", "", " and ");
    x.gsub("$B(?:squash|approve)(?: (?:it|![0-9]+|the [MP]R))? and merge$E", "i", "merge");
    x.gsub("(?<=[0-9]) and then (?=[!#]?[0-9])", "", " and ");
    x.gsub(r"$B(push|commit) (?:this|that|everything|all of it)(?= to | and |\z)", "i", "$1 it");
    x.sub(r" ?[:;]-?[)D]\z", "", "");
    // what stands in parentheses goes when it only counts, names or tells a state
    x.gsub(r" \(([^()]*)\)(?=[ ,.!?]|\z)", "", |c: &Cap| {
        let t = c.s(1);
        if counted(&t) { S::default() } else { fmt(" ({})", &[&t]) }
    });
    // the German verb stands last
    x.sub(r"$B((?:it |changes )?to [\w.\/-]+(?: now| jetzt)?) (push|merge)$E", "i", "$2 $1");
    x
}

/// approvals::_sentences.
pub fn sentences(text: &S) -> Vec<Sentence> {
    let mut out = Vec::new();
    for mut l in chars(text).split("\\n+", "") {
        l.sub(r"\A\s*(?:[-*+#|\x{2022}]+\s+)*(?:\*\*|__)?", "", "");
        let c = l
            .cap(
                r"\A(?:Q-)?([0-9]{1,3})(?:\*\*|__)?\s*[.):|\x{b7}](?:\*\*|__)?(?=\s|\z)\s*",
                "",
            )
            .or_else(|| {
                l.cap(
                    r"\A([0-9]{1,3}) (?:[-\x{2013}\x{2014}] )?(?=(?:$YES)$E)",
                    "i",
                )
            });
        let n = c.map(|c| (c.s(1).num(), c.end()));
        if let Some((_, end)) = n {
            l = l.rest(end);
        }
        let parts = l.split(r"(?<=[.!?\x{ff1f};])\s+", "").into_iter();
        let parts = parts.filter(|x| x.m(r"[^\W_]|\x{1f44d}", ""));
        out.extend(parts.map(|x| (n.map(|n| n.0), x)));
    }
    out
}

/// The sentences' texts.
pub fn texts(l: Vec<Sentence>) -> Vec<S> {
    l.into_iter().map(|x| x.1).collect()
}

/// approvals::_clauses: each clause with the separator before it.
fn clauses(x: &S) -> Vec<(S, S)> {
    let x = x.with(r"[\s.!?\x{ff1f};,:|]+\z", "", "");
    let p = x.split(
        r"(, (?:and |but )?| (?:and|but) |,(?=\S)|;| [-\x{2013}\x{2014}]+ | ?[()] ?)",
        "",
    );
    let mut out = Vec::new();
    let mut sep = S::default();
    for (i, t) in p.into_iter().enumerate() {
        if i % 2 == 1 {
            sep.push(&t);
        } else if t.m(r"\S", "") {
            out.push((std::mem::take(&mut sep), t));
        }
    }
    out
}

/// A sentence that asks, without its end marks.
pub fn unmarked(x: &S) -> S {
    english(x).with(r"[.!?\x{ff1f}\s]+\z", "", "")
}

/// `$t =~ /[?\x{ff1f}]/`.
pub fn asks(x: &S) -> bool {
    x.m(r"[?\x{ff1f}]", "")
}

/// approvals::_unquoted: the text without what it only quotes.
pub fn unquoted(text: &S) -> S {
    let l = chars(text).lines();
    let f = fences(&l);
    let own = l.iter().zip(f);
    let own = own.filter(|(x, f)| *f == Fence::No && !x.m(r"\A\s*>", ""));
    let mut t = join("\n", own.map(|(x, _)| x));
    t.gsub(
        r#"(\b(?:ask(?:s|ed)?|says?|said|wr[io]tes?|told|reads?|prompt|question)\b[^\n"\x{201c}\x{ab}]{0,60})["\x{201c}\x{ab}][^"\x{201d}\x{bb}\n]*[?\x{ff1f}]["\x{201d}\x{bb}]"#,
        "i",
        "$1",
    );
    t.gsub(
        r#"(?<![\w'])((?!i\b|we\b)[\w-]+ (?:asks|asked|says|said|wrote|writes)[^\n.?!:"]{0,40}:)[^\n.?!]*[?\x{ff1f}]"#,
        "i",
        "$1",
    );
    t
}

/// approvals::_item_of: a long answer to a numbered item answers that item.
pub fn item_of(text: &S, how: &'static str, l: &[Sentence]) -> (S, &'static str) {
    let no = l.iter().find_map(|x| x.0);
    if let Some(no) = no.filter(|_| how.is_empty())
        && let [one] = &items(text, no)[..]
    {
        return (one.clone(), "item");
    }
    (text.clone(), how)
}

/// approvals::_around: the sentences of the message that count for the quote.
pub fn around(quote: &S, msg: Option<&S>, num: Option<i64>) -> Vec<Sentence> {
    let Some(msg) = msg else {
        return sentences(quote);
    };
    let l = chars(msg).lines();
    let f = fences(&l);
    let own = l.iter().zip(f);
    let own = own.filter(|(x, f)| *f == Fence::No && !x.m(r"\A\s*>", ""));
    let own: Vec<&S> = own.map(|(x, _)| x).collect();
    let whole = own.len() == l.len();
    let m = sentences(&join("\n", own));
    let mut n = BTreeSet::new();
    if let Some(k) = num {
        n.insert(k);
    } else {
        let folded = |l: &[Sentence]| -> Vec<S> { l.iter().map(|x| fold(&x.1)).collect() };
        let at = join(" ", &folded(&sentences(quote)));
        let at = at.0.key_form().into_owned();
        let mut all: Vec<u8> = Vec::new();
        let mut spans = Vec::new();
        for (i, x) in folded(&m).iter().enumerate() {
            if i > 0 && !all.is_empty() {
                all.push(b' ');
            }
            // Perl counts from the end of the sentence before and one space
            let from = spans.last().map_or(0, |e: &(usize, usize)| e.1 + 1);
            all.extend_from_slice(&x.0.key_form());
            spans.push((from, all.len()));
        }
        let p = if at.is_empty() {
            Some(all.len())
        } else {
            all.windows(at.len()).rposition(|w| w == at)
        };
        let Some(p) = p else {
            return if whole { m } else { Vec::new() };
        };
        let hit = |e: &(usize, usize)| e.1 > p && e.0 < p + at.len();
        for (x, _) in m.iter().zip(&spans).filter(|(_, e)| hit(e)) {
            match x.0 {
                None => return m,
                Some(k) => n.insert(k),
            };
        }
    }
    let keep = |x: &Sentence| x.0.is_none_or(|k| n.contains(&k));
    m.into_iter().filter(keep).collect()
}

/// approvals::_as_written: a condition as the text has it.
pub fn as_written(c: &S, text: &S) -> S {
    let t = chars(text);
    let words = c.firsts(r"(\w+)", "").into_iter().map(|w| {
        if w == "to" {
            s("(?:to|in|on|at)")
        } else {
            quote(&w)
        }
    });
    let p = join(r"[^\w\n]+", &words.collect::<Vec<_>>());
    if let Some(c) = t.cap(&re(r"(?<!\w)({}\)?)(?!\w)", "i", &[&p]), "") {
        let x = c.s(1).with_all(r"\s+", "", " ");
        let n = |b: u8| x.0.b.iter().filter(|c| **c == b).count();
        return if n(b'(') < n(b')') {
            x.with(r"\)\z", "", "")
        } else {
            x
        };
    }
    let q = texts(sentences(&t)).into_iter().rev().find(asks);
    q.unwrap_or_else(|| c.clone()).with_all(r"\s+", "", " ")
}

// ------------------------------------------------------------------ conditions

/// The words of a condition that name something: small words and states of a check are none.
fn naming(c: &S) -> Vec<S> {
    let l = c.firsts(r"([^\W_]+)", "").into_iter();
    l.filter(|w| {
        !w.m(r"\A(?:after|once|when|whenever|if|as|soon|the|its|it|this|that|a|an|all|both|each|and|is|are|has|have|been|green|pass|passes|passed|done|succeeds?|succeeded|finish|finishes|finished)\z", "i")
    })
    .collect()
}

/// approvals::_held: the record (its action and targets, joined with a space) holds the same condition.
pub fn held(c: &S, record: &S) -> bool {
    if c.m(r"\A$FREE\z", "") {
        return true;
    }
    let have = record.firsts(r"($WHEN|\b(?:gated|reviewed|approved|tested)\b)", "i");
    // CI, a pipeline, checks and tests are one thing here
    let one = |w: &S| {
        if w.m(r"\A(?:ci|pipelines?|checks?|tests?|suites?|builds?)\z", "i") {
            s("ci")
        } else {
            stem(w)
        }
    };
    let have = join(" ", &have).firsts(r"([^\W\d_]+)", "");
    let have: BTreeSet<S> = have.iter().map(one).collect();
    let w = naming(c);
    !w.is_empty() && w.iter().all(|w| have.contains(&one(w)))
}

/// approvals::_worded: each word of the condition that names something stands in the record.
fn worded(c: &S, record: &S) -> bool {
    let have: BTreeSet<S> = record.firsts(r"([^\W_]+)", "").iter().map(stem).collect();
    naming(c).iter().all(|w| have.contains(&stem(w)))
}

// ------------------------------------------------------------------ clauses

/// What a reading knows of the record: its acts, merge requests, tags, and the stems of its verbs.
#[derive(Clone, Debug, Default)]
pub struct View {
    acts: Acts,
    ids: BTreeSet<S>,
    tag: BTreeSet<S>,
    verbs: BTreeSet<S>,
}

impl View {
    pub fn of(o: &Ordinary) -> View {
        let mut verbs: BTreeSet<S> = o.acts.iter().map(|a| stem(&s(a))).collect();
        if o.acts.contains("release") {
            verbs.insert(stem(&s("ship")));
        }
        View {
            acts: o.acts.clone(),
            ids: o.ids.clone(),
            tag: o.tag.clone(),
            verbs,
        }
    }
}

/// approvals::_assent: 1, or 2 for a weak one, and the conditions beside it.
fn assent(t: &S) -> Option<(u8, Vec<S>)> {
    const YES: &str = r"\A(?:$YES)\z";
    if asks(t) {
        return None;
    }
    if t.m(r"\A(?:$OPEN )*$NOASK\z", "") {
        return Some((1, Vec::new()));
    }
    let mut x = t.with("(?<=go ahead) with (?:it|this|that)$E", "i", "");
    let mut cond = Vec::new();
    while !x.m(YES, "i") && x.sub(r"\A$OPEN +", "i", "") {}
    while !x.m(YES, "i") {
        if x.sub(r" $TAIL\z", "i", "") {
            continue;
        }
        let c = x.cap(r" ($CONN .+)\z", "i").map(|c| (c.s(1), c.start()));
        let Some((c, at)) = c else {
            break;
        };
        x = x.upto(at);
        cond.push(c);
    }
    let yes = r"\A(?:$YES|$SURE)(?:[ \/]+(?:$YES|$SURE|$TAIL))*\z";
    x.m(yes, "i")
        .then(|| (if x.m("$WEAK", "") { 2 } else { 1 }, cond))
}

/// What stands before a remark: a request, and a request or a clear assent.
#[derive(Clone, Copy, Debug, Default)]
struct Before {
    req: bool,
    done: bool,
}

/// approvals::_remark: 1 for a clause that says nothing about whether to act, 2 for work on the change
/// itself, 0 for any other.
#[rustfmt::skip]
fn remark(t: &S, sep: &S, st: Before, asked: bool, o: &View) -> u8 {
    let mut t = t.clone();
    if !t.m(r"\A$GOES$ONWARD\z", "") {
        t.sub(r"\A(?:$YES) ", "i", "");
    }
    if let Some(a) = t.cap(r"\A$NOACT\z", "i").map(|c| c.s(1).lc()) {
        let k = a.cap(r"(deploy|releas|publish|tag|force|merg|rebas|squash|[pm]r\z|request)", "").map(|c| c.s(1));
        let act = match k.as_ref().map_or(&b""[..], |k| &k.0.b[..]) {
            b"releas" | b"publish" => "release",
            b"merg" => "merge",
            b"pr" | b"mr" | b"request" => "mr",
            b"tag" => "tag",
            _ => "",
        };
        return u8::from(!o.acts.contains(act));
    }
    if t.m(r"\A$THANKS\z", "") || t.m(r"\Asquash(?: it| them)?\z", "i") && o.acts.contains("merge") {
        return 1;
    }
    let mut x = t.with_all("$CALM|$NOASK", "", " ");
    // "then start the docs": the word orders the work behind the act, and only what follows may do so
    let then = st.done
        && x.sub(r"\A(?:(?:and|also) )*(?:then|afterwards|after that|потім|потом|далі|дальше|danach|dann|next(?: (?:task|step|topic|item|up))?:)(?= \S)", "i", "");
    if x.m("$HOLD", "") {
        return 0;
    }
    if t.m(r"\A(?:$THANKFOR|(?!but\z)$OPEN(?: $OPEN)*)\z", "") {
        return 1;
    }
    if sep.m("but", "") || t.m(r"\Abut ", "i") {
        return 0;
    }
    let wish = if then { x.with(r"\A +", "", "") } else { t.clone() };
    if wish.m(r"\A(?:$OPEN )*$TELL\z", "") {
        return 1;
    }
    let words = x.with_all(r"\b(?:merge|pull) requests?\b", "i", "").firsts(r"([^\W\d_]+)", "");
    if words.iter().any(|w| o.verbs.contains(&stem(w))) {
        return 0;
    }
    if t.m(r"\A(?:$OPEN )*(?:$STATUS|$CHECKED|$WHOLE)\z", "")
        || t.m(r"\A(?:$OPEN )*$VERSION\z", "") && (asked || !t.m("$B(?:next|new)$E", "i"))
    {
        if asked {
            return 1;
        }
        // not of another merge request or version than the record's
        let ids = t.firsts("$MR([0-9]+)", "");
        let own = |i: &S| o.ids.iter().any(|x| x.num() == i.num());
        if !o.ids.is_empty() && !ids.iter().all(own) {
            return 0;
        }
        let tags = t.firsts(r"(?<![\w.])($TAG)$E", "");
        return u8::from(tags.iter().all(|x| tag_among(x, &o.tag)));
    }
    if t.m(r"\A(?:$OPEN )*$CALM(?: $CALMED)*\z", "") {
        return 1;
    }
    if asked {
        if t.m("$WORKS", "")
            || t.m(r"\A(?:$COUNTED|(?:the |these |both |all )?(?:[\w-]+ ){0,3}(?:merge requests?|MRs?|PRs?|commits?|changes|files?|branch(?:es)?)(?: (?:of|from|in|on) [\w .\/-]+)?|[\w.\/-]+)\z", "")
        {
            return 1;
        }
        if !st.done {
            return 0;
        }
        if then {
            return 1;
        }
        let more = sep.m("and", "") && t.m(" ", "") || t.m(r"\A(?:and|also) \S", "i");
        // not a clause with a subject of its own
        let own = t.m(r"\A(?:(?:and|also) )*(?:(?i:i|you|he|she|it|we|they|that|this|there|the|a|an|my|our|your|his|her|their|ich|du|er|sie|wir|я|ти|ты|він|он|вона|она|ми|мы|вони|они)$E|[A-Z\x{410}-\x{42f}])", "");
        return u8::from(more && !own);
    }
    if st.done {
        let mut y = x.with(r"\A +", "", "");
        while y.sub(r"\A(?:$OPEN|also) +", "i", "") {}
        if then {
            y.sub(r"\A(?:we|i)(?: (?:can|will))? (?=\S)", "i", "");
        }
        let and = sep.m("and", "");
        if y.m(r"\A$GOES$ONWARD\z", "")
            || (then || st.req || and || t.m(r"\A(?:and|also) ", "i")) && y.m(r"\A$NEXT$ONWARD\z", "")
            // releases behind a push the user asked for: more than the record, not another way to it
            || st.req && and && y.m(r"\Acreate (?:the |a )?releases?\z", "")
            || (then || st.req && and || y.m(r" (?:then|after that|afterwards)\z", "")) && y.m(r"\A$STARTS$ONWARD\z", "")
            || (then || st.req) && y.m(r"\A$LOOKS$ONWARD\z", "")
            || then && y.m(r"\A$DOC$ONWARD\z", "")
        {
            return 1;
        }
    }
    if t.m("$WORKS", "") { 2 } else { 0 }
}

/// What a list of sentences says (approvals::_read). `yes`: 1, or 2 for a weak assent, 0 for none; `other`:
/// how many remarks stand beside it, `beside`; `first`, `last`: that clause is a request.
#[derive(Debug, Default)]
pub struct Said {
    pub req: Vec<Act>,
    pub yes: u8,
    pub cond: Vec<S>,
    pub other: usize,
    pub first: bool,
    pub last: bool,
    pub beside: Vec<S>,
}

/// approvals::_merged.
fn merged(l: &[Act]) -> Act {
    let mut m = Act::default();
    for r in l {
        m.acts.extend(&r.acts);
        m.to.extend_from_slice(&r.to);
        m.src.extend_from_slice(&r.src);
        m.ids.extend_from_slice(&r.ids);
        m.rem.extend_from_slice(&r.rem);
        m.tags.extend_from_slice(&r.tags);
        m.all = m.all || r.all;
    }
    m
}

/// approvals::_own_terms: Claude ties its own act to a condition or a time beside the question.
#[rustfmt::skip]
fn own_terms(l: &[S], at: usize) -> bool {
    for (i, t) in l.iter().enumerate() {
        if i == at {
            continue;
        }
        if t.len() > LONG {
            return true;
        }
        let near = i + 1 >= at;
        let mut x = english(t);
        x.gsub(r"$B(?:before|until|till|once|when|if|after|unless|as soon as) (?:you(?:r (?:yes|ok|okay|go|approval|go-ahead))?$E(?: (?:say|agree|approve|confirm|give|are|want|like|tell)\b[\w ']*)?)", "i", "");
        x.gsub("$B(?:after|once) (?:the|that|this|it) ?(?:push|merge|is (?:in|pushed|merged))$E", "i", "");
        // "I would open a pull request for that": another way than the one asked about
        if near && x.m("$B(?:would|i'd|we'd|rather|recommend|suggest|propose|prefer)$E.*(?:$B(?:PR|MR|pull request|merge request)s?$E|$B(?:not|n't|against)$E)", "i") {
            return true;
        }
        if !x.m("$TERMS", "") {
            continue;
        }
        let act = x.m("$B(?:push|merge|do (?:it|that|this|so))(?:e?s)?$E", "i");
        if !near && !act {
            continue;
        }
        // told of the past, it is no condition
        if x.m(r"$SELF (?:(?:will|would|can|shall|plan to|want to|only|then|first|also|now|just|have to|need to|must) )*(?!(?:have|had|did|was|were|\w+ed)$E)\w", "i")
            || near && x.m(r"$B(?:it|that|this|push|merge)$E.*(?:\b(?:will|would|could|should)\b|happens?|goes|comes|starts?|follows)", "i")
            || act && x.m(r"\A$CONN ", "")
        {
            return true;
        }
    }
    false
}

/// The sentence of a text that asks (approvals::_asking). `noun`: it follows a noun lead; `raw`: as written.
#[derive(Clone, Debug)]
pub struct Asking {
    pub text: S,
    pub noun: bool,
    pub raw: S,
}

/// approvals::_asking.
#[rustfmt::skip]
pub fn asking(text: &S, how: &str) -> Option<Asking> {
    let mut text = unquoted(text);
    let item = how == "item";
    if item {
        text.gsub(r" ?\| ?", "", "\n");
    }
    let mut l = texts(sentences(&text));
    l.retain(|x| x.m(r"[^\W\d_]", ""));
    let told = |x: &S| asks(x) || english(x).m(r"\A(?:please )?(?:confirm|approve)$E|$YOUR|$IFYOU", "i");
    let mut i = l.iter().rposition(told).or((item && !l.is_empty()).then_some(0))?;
    let mut raw = l[i].clone();
    let mut x = unmarked(&l[i]);
    x.sub(r"(?<=\w),? (?=(?:without|no|not) )$NOACT\z", "i", "");
    let mut will = false;
    if x.m("$TAGQ", "") {
        i = i.checked_sub(1)?;
        x = unmarked(&l[i]);
        raw = fmt("{} {}", &[&l[i], &raw]);
        will = true;
    } else if x.sub(r", $TAGQ\z", "", "") {
        will = true;
    }
    if x.m(r"\A(?:can|could|will|would) you (?!like|want)", "i") {
        return None;
    }
    if x.sub("$IFYOU", "", "") {
        will = true;
    }
    if own_terms(&l, i) {
        return None;
    }
    x.sub(r"\A(?:чи|ob) +|\A(?:next(?: step)?|last step|now|ready|done): ", "i", "");
    if x.m("$OTHER", "") || x.with_all("$CALM|$NOASK", "", " ").m("$HOLD", "") {
        return None;
    }
    let mut noun = false;
    if !(will && x.sub("$WILL +", "", "")) {
        let lead = x.cap(r"\A(.*?)$LEAD:? +", "i").map(|c| (c.s(1), c.end()));
        if let Some((pre, end)) = lead {
            noun = true;
            // what follows a colon only describes it
            x = x.rest(end).with_all(": ", "", ", ");
            if pre.m(r"\A$CONN ", "") {
                return None;
            }
        }
    }
    // "Shall I still push?"
    x.sub(r"\A(?:still|now|then) (?=\w)", "i", "");
    Some(Asking { text: x, noun, raw })
}

impl Ap<'_> {
    /// approvals::_request: what a clause asks for; None when it is no request in this grammar.
    #[rustfmt::skip]
    fn request(&self, t: &S, names: bool, noun: bool) -> Option<Act> {
        if asks(t) {
            return None;
        }
        let mut x = t.clone();
        let (mut noun, mut standing) = (noun, false);
        let mut cond = Vec::new();
        while let Some((o, end)) = x.cap(r"\A($OPEN|(?:$YES)$E) +", "i").map(|c| (c.s(1).lc(), c.end())) {
            x = x.rest(end);
            standing = standing || o == "feel free to";
            noun = noun || o.m(r"\Ago ahead with\z|\A(?:i )?(?:approved?|confirm(?:ed)?)\z", "");
        }
        loop {
            if let Some((o, at)) = x.cap(r"[, ]+($TAIL)\z", "i").map(|c| (c.s(1), c.start())) {
                x = x.upto(at);
                standing = standing || o.m(r"\A(?:from now on|any ?time|always)\z", "i");
            } else if let Some((o, at)) = x.cap(r"[, ]+($CONN .+)\z", "i").map(|c| (c.s(1), c.start())) {
                x = x.upto(at);
                cond.push(o);
            } else {
                break;
            }
        }
        if noun {
            x.sub(r"\A(?:the |this |a )?(push|merge|release|tag)(?:e?s)?(?: of)?$E", "i", "$1");
        }
        // nothing else can begin a request
        if !x.m(r"\A(?:(?:do )?$ACTS|ff|squash(?:-merge)?|git)$E", "i") {
            return None;
        }
        if x.m(" without ", "") {
            x.sub(r" (?=without )$NOACT\z", "", "");
        }
        // "all three", "both of them", "them all": the ones the text names
        x.sub(r"\A(merge|push) (?:them |these )?(?:all|both)(?: (?:of )?(?:them|these|the)| two| three| four| five| [2-9])*(?= (?:in)?to |\z)", "i", "$1 them");
        x.sub(r"\A(push|merge) (?:directly|straight|now)(?= (?:in)?to )", "i", "$1");
        x.gsub(r" (?:your|our|my) (?=\w)", "i", " the ");
        x.sub(r"\A(?:do )?(push|merge)(?: (?:please|bitte))?(?= |\z)", "i", "$1");
        x.sub(r"\A(push|merge) what(?:ever)?(?:'s| is) ready(?= (?:in)?to |\z)", "i", "$1 it");
        // "the retry fix": a few words that name nothing may tell what is pushed
        let told = x.cap(r"\A(?:push|merge) the ((?:[\w-]+ ){1,4})(?:fix(?:es)?|changes?|commits?|updates?|work)(?= (?:in)?to )", "i");
        if let Some((w, (a, b))) = told.map(|c| (c.s(1), c.span(1))) {
            let more = w.m("$HOLD", "") || w.m("$CONN", "") || w.m("$OTHER", "")
                || w.m("$B(?:$ACTS|and|to|from|in|on|of)$E|[0-9]", "")
                || self.names(&w) != Default::default();
            if !more {
                x = fmt("{}{}", &[&x.upto(a), &x.rest(b)]);
            }
        }
        let mut r = Act::default();
        if x.m("$LIST", "") {
            for a in x.firsts("($ACTS)", "") {
                let a = a.lc();
                let a = match &a.0.b[..] {
                    b"push" => "push",
                    b"merge" | b"fast-forward" => "merge",
                    b"tag" => "tag",
                    b"release" => "release",
                    b"ship" | b"publish" => "ship",
                    _ => continue,
                };
                r.acts.insert(a);
            }
            if r.acts.is_empty() {
                return None;
            }
            r.all = standing;
        } else if let Some(c) = x.cap("$SHIPS", "") {
            r.acts.insert(match &c.s(1).lc().0.b[..] {
                b"release" => "release",
                b"tag" => "tag",
                _ => "ship",
            });
            if c.o(2).is_some_and(|a| !a.is_empty()) {
                r.acts.insert("release");
            }
            r.tags = x.firsts("(?<= )($TAG)$E", "");
        } else {
            let mut p = plain_words(&x);
            self.slugs(&mut p);
            r = self.act(p.clone(), names, &BTreeMap::new(), &self.repo().word)?;
            r.text = Some(p);
            // "push to main and continue": a word that is no branch here names none
            let branch = |b: &S| names && self.is_shipped(b) || self.branch_word(b);
            if !r.to.iter().all(branch) {
                return None;
            }
        }
        r.cond = cond;
        Some(r)
    }

    /// approvals::_read; None when the sentences hold a clause that is none it knows.
    #[rustfmt::skip]
    pub fn read(&self, l: &[S], o: &View, names: bool, noun: bool, asked: bool) -> Option<Said> {
        let mut out = Said::default();
        let mut tries = 0;
        let mut work = false;
        for s0 in l {
            let mut x = s0.clone();
            if x.len() > if asked { 8 * LONG } else { LONG } {
                return None;
            }
            if !asked {
                // a line that ends in a colon tells what the next one is
                if x.m(r":\s*\z", "") {
                    return None;
                }
                // "can you push to main?" asks for it
                if x.sub(r"\A((?:(?:$OPEN|(?:$YES)),? )*)(?:can|could) you ([^?]+)\?\z", "i", "$1$2") && x.m("$B$ACTS$E", "") {
                    x = fmt("please {}", &[&x]);
                }
            }
            if asks(&x) {
                return None;
            }
            x.sub(r"\A(approved|confirmed|agreed|yes|ok|okay): ", "i", "$1, ");
            let polite = (x != *s0).then_some(out.req.len());
            let c = clauses(&x);
            // 2: the clause before is a yes; 0: the next verb may be somebody else's
            let mut known = 1;
            let mut before = S::default();
            let mut i = 0;
            'clause: while i < c.len() {
                let mut t0 = c[i].1.clone();
                if known == 2 {
                    t0.sub(r"\Athen ", "i", "");
                }
                let mut head = fmt("{} ", &[&t0]);
                while head.sub(r"\A(?:$OPEN|(?:$YES)$E) +", "i", "") {}
                if head.is_empty() || head.m(r"\A(?:(?:the|this|a|do) )?(?:$ACTS(?:e?s)?|ff|squash(?:-merge)?|git)$E", "i") {
                    let end = (i + SPAN).min(c.len() - 1);
                    for j in (i..=end).rev() {
                        tries += 1;
                        if tries > TRIES {
                            return None;
                        }
                        let mut t = t0.clone();
                        for (sep, x) in &c[i + 1..=j] {
                            t.push(sep);
                            t.push(x);
                        }
                        let Some(r) = self.request(&t, names, noun && i == 0) else {
                            continue;
                        };
                        // "Dmytro will commit" + "and push to main"
                        if known == 0 {
                            return None;
                        }
                        out.cond.extend_from_slice(&r.cond);
                        out.req.push(r);
                        work = false;
                        out.first = out.first || i == 0;
                        out.last = true;
                        i = j + 1;
                        known = 1;
                        continue 'clause;
                    }
                }
                let (sep, t) = &c[i];
                let last = std::mem::replace(&mut before, t.clone());
                i += 1;
                if let Some((y, cond)) = assent(t) {
                    if out.yes == 0 || y == 1 {
                        out.yes = y;
                    }
                    out.cond.extend(cond);
                    known = 2;
                    continue;
                }
                if t.m(r"\A$CONN ", "") {
                    out.cond.push(t.clone());
                    known = 1;
                    continue;
                }
                // "go ahead and open the MR" agrees to that
                if last.m("$GOON", "") && sep.m("and", "") {
                    return None;
                }
                let req = !out.req.is_empty();
                match remark(t, sep, Before { req, done: req || out.yes == 1 }, asked, o) {
                    0 => return None,
                    2 => work = true,
                    _ => {}
                }
                if t.m(r"\A(?:$THANKS|$OPEN(?: $OPEN)*)\z", "") {
                    continue;
                }
                out.last = false;
                // only work on the change itself may stand before an "and push"
                let open = i < c.len() && !c[i].0.m(r"[,()\x{2013}\x{2014}-]", "") && !t.m("$WORKS", "");
                known = u8::from(!open);
                out.other += 1;
                out.beside.push(t.clone());
            }
            if polite == Some(out.req.len()) {
                return None;
            }
        }
        // work on the change with no request behind it: "yes, fix the typo" is about that work
        (!work).then_some(out)
    }

    /// approvals::_described: a picked option's description fits a yes.
    #[rustfmt::skip]
    fn described(&self, d: &S, o: &Ordinary) -> bool {
        let mine = |b: &S| o.to.contains(b) || o.src.contains(b);
        let bare = View { acts: o.acts.clone(), ..View::default() };
        for t in texts(sentences(d)) {
            let mut x = english(&t).with(r"[\s.!;:,]+\z", "", "");
            x.sub(r"\A(?:i |it |this |that )?(?:will |'ll )?(push|merg|releas|tag|commit)(?:e?s)?(?= )", "i", |c: &Cap| {
                let v = c.s(1);
                if v == "merg" { s("merge") } else if v == "releas" { s("release") } else { v }
            });
            if x.m(r"\Amerge ", "") {
                x.sub("(?: with| as) a (?:merge|squash) commit$E", "i", "");
            }
            if let Some(r) = self.request(&x, true, false) {
                let within = r.acts.is_subset(&o.acts) && r.to.iter().chain(&r.src).all(mine) && r.rem.is_empty();
                if !r.cond.is_empty() || !(self.covers(&r, o) || within) {
                    return false;
                }
                continue;
            }
            // what comes after the act is no condition of it
            x.gsub("$B(?:after|once) (?:the|that|this) (?:push|merge)$E", "i", "");
            for c in x.split(", | and |; ", "") {
                if c.m(r"\A(?:$NOFORCE|$FF)\z", "")
                    || c.m(r"\A$NOACT\z", "i") && remark(&c, &S::default(), Before::default(), false, &bare) > 0
                {
                    continue;
                }
                if c.m("$HOLD", "") || c.m("$OTHER", "") || c.m("$B$CONN", "") || asks(&c)
                    // somebody else's part in it, a thing still owed, or a way the record does not tell
                    || c.m(r"$B(?:you|needs?|requires?|missing|still|pending|then|forc(?:e|ed|es|ing)|(?:re|over)writ\w+|reviews|approves|confirms|signs|looks|waits?|waiting)$E", "i")
                    || c.m("$B(?:beforehand|in between|just|local|(?:does|do|handles?|takes?) (?:it|that|this|over|care|a look))$E", "i")
                    || c.m(r"$B(?!commits?$E)(?:$ACTS|deploy|rebas|squash|publish|open|creat)\w*$E|$B(?:PR|MR|pull request|merge request)s?$E", "i")
                {
                    return false;
                }
            }
            let n = self.names(&x);
            if !n.branch.iter().all(mine) || n.remote.iter().any(|r| *r != o.remote) {
                return false;
            }
        }
        true
    }

    /// approvals::_grants: Some when the words approve the recorded action, with the question's conditions
    /// that the record words otherwise, as written. `record`: its action and targets, joined with a space;
    /// `conds`: conditions the block prints beside the act.
    pub fn grants(&self, record: &S, conds: &[S], o: &Ordinary, g: &Given) -> Option<Vec<S>> {
        let l = around(&g.words, g.msg.as_ref(), g.num);
        if l.is_empty() {
            return None;
        }
        let (text, how) = item_of(&g.text, g.how, &l);
        let q = said(&l);
        let view = View::of(o);
        let w = self.read(&q, &view, true, false, false)?;
        if how == "label" && !g.descs.iter().all(|d| self.described(d, o)) {
            return None;
        }
        let ask = asking(&text, how);
        let mut theirs = Vec::new();
        let mut r;
        if w.req.is_empty() {
            let a = ask.as_ref()?;
            if w.yes == 0 || w.yes == 2 && w.other > 0 {
                return None;
            }
            let one = std::slice::from_ref(&a.text);
            let said = self.read(one, &view, true, a.noun, true)?;
            // the request must be what is asked: after a lead or in an item it stands first, else last
            let stands = if a.noun || how == "item" {
                said.first
            } else {
                said.last
            };
            if said.req.is_empty() || !stands {
                return None;
            }
            r = merged(&said.req);
            theirs = said.cond;
        } else {
            r = merged(&w.req);
        }
        let known = |c: &S| conds.contains(c) || held(c, record);
        if !w.cond.iter().chain(&theirs).all(known) {
            return None;
        }
        let other = |c: &&S| !c.m(r"\A$FREE\z", "") && !worded(c, record);
        let open = theirs.iter().filter(other).map(|c| as_written(c, &text));
        let open = open.collect();
        let words = self.names(&join("\n", &q));
        if words.remote.iter().any(|x| *x != o.remote) {
            return None;
        }
        // "release it" is all three acts when the text answered lists them
        if r.acts.contains("release") && o.acts.contains("release") {
            let l = texts(sentences(&text));
            if l.iter().any(|x| x.len() > LONG) {
                return None;
            }
            let all = l.iter().any(|x| {
                let x = fmt(" {}", &[&english(x)]);
                x.m(" push$E.* tag$E.* release$E", "i") && !x.m("$HOLD", "")
            });
            if all {
                r.acts.extend(["push", "tag"]);
            }
        }
        if !self.covers(&r, o) {
            return None;
        }
        // a standing list of acts does not say that one protected branch goes into another
        if r.all {
            return (!o.bare.iter().any(|b| self.is_shipped(b))).then_some(open);
        }
        let mine = |b: &S| o.to.contains(b) || o.src.contains(b);
        if r.to.is_empty() {
            // a request that names no branch is about what the words around it name
            if !words.branch.iter().all(mine) {
                return None;
            }
            let in_ask = ask.as_ref().map(|a| self.names(&a.text));
            let picked = matches!(how, "label" | "dialog");
            let near = match &in_ask {
                Some(n) if !picked && !n.branch.is_empty() => n.clone(),
                _ => self.names(&text),
            };
            let merge = o.acts.contains("merge");
            let b = near.branch.iter().filter(|b| !merge || self.is_shipped(b));
            let b: BTreeSet<&S> = b.collect();
            if !b.is_empty() && !o.to.iter().all(|t| b.contains(t)) {
                return None;
            }
            if in_ask.as_ref().is_some_and(|n| !n.branch.iter().all(mine)) {
                return None;
            }
            let rem = in_ask.unwrap_or_else(|| self.names(&text)).remote;
            if !rem.is_empty() && !rem.contains(&o.remote) {
                return None;
            }
        } else if w.req.is_empty() && !words.branch.iter().all(mine) {
            return None;
        }
        // a source or a merge request that the request leaves out must be the one the text names
        let n = self.names(&text);
        if r.ids.is_empty() && !n.mr.is_empty() && !o.ids.is_subset(&n.mr) {
            return None;
        }
        let left = o
            .src
            .iter()
            .filter(|b| !r.src.contains(b) && !r.to.contains(b));
        let left: Vec<&S> = left.collect();
        if !left.is_empty() {
            let b: Vec<&S> = n.branch.iter().filter(|b| !o.to.contains(b)).collect();
            let args = ["rev-parse", "--abbrev-ref", "HEAD"];
            let here = gitfacts::line(by_git(|| gitfacts::git_sure(&self.cwd.b, &args)));
            let same = if b.is_empty() {
                left.len() == 1 && *left[0] == here.unwrap_or_default()
            } else {
                b == left
            };
            if !same {
                return None;
            }
        }
        Some(open)
    }
}

/// The user's sentences in English, an option's "(recommended)" left out.
pub fn said(l: &[Sentence]) -> Vec<S> {
    let bare = |x: &Sentence| x.1.with(r" ?\(recommended\)\z", "i", "");
    l.iter().map(|x| english(&bare(x))).collect()
}
