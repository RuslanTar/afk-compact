//! copy_status: a saved copy's frontmatter status, read from the summary's own Status word, steps and
//! gate (plugin/helper/lib/copies.pm `copy_status` and what it reads with, whose comments have the
//! rules; plugin/hooks/lib/lane.ts is the third twin). Pure.
//!
//! The text is characters here, whatever it came as; one that is not UTF-8 reads as Latin-1, as in
//! Perl. Perl's `/aa` patterns are `aa` ones, so a class with a character outside ASCII is written
//! as branches.

use super::idrange::{Pat, group, part, pat, word};
use super::ledger::unquoted;
use super::util;
use crate::jsonc::PStr;
use std::collections::HashSet;

/// JS's `\s`: wider than ASCII's.
const JS_SPACE: &str = "(?:[\\t\\n\\x0B\\f\\r ]|\u{a0}|\u{1680}|\u{2000}|\u{2001}|\u{2002}|\u{2003}|\
    \u{2004}|\u{2005}|\u{2006}|\u{2007}|\u{2008}|\u{2009}|\u{200a}|\u{2028}|\u{2029}|\u{202f}|\
    \u{205f}|\u{3000}|\u{feff})";

fn waits_src() -> String {
    let s = JS_SPACE;
    format!(r"(?i:(?:·|•|—|–|:|\(|{s}--?){s}*waits:{s}*(job|you|none)\b(?!{s}*[|/]))")
}

// lane.ts JOB_RE and its parts, word for word.
const WORD: &str = r##"(?:(?!(?:of|from|by|for)\s)[\w.#/"`-]+\s+)"##;
const JOB: &str = r"(?:jobs?|builds?|CI|pipelines?|timers?|agents?|subagents?|workflows?|shells?|runs?|tasks?|tests?|suites?|B-\d+)";
const RESULT: &str = r"(?:results?|outputs?|completion|returns?|notifications?)";
const FINISH: &str = concat!(
    r"(?:finish(?:es|ed)?|ends?|ended|completes?|completed|arrives?|arrived|returns?|returned",
    r"|comes? (?:in|back)|reports? back|reported back|",
    r"fires?|fired|exits?|exited|pass(?:es|ed)?|fail(?:s|ed)?|succeed(?:s|ed)?",
    r"|is (?:done|in|back|green|red|over)|are (?:done|in|back|green|red|over))"
);
const LEAD: &str = r"^(?:\d+\.\s+)?(?:then,?\s+)?";

fn job_src() -> String {
    let result = format!(
        r"(?:notifications?|{JOB}(?:'s)?\s+{RESULT}|(?:results?|outputs?|completion|returns?)\s+(?:of|from)\s+(?:(?:the|that|this|its)\s+)?{WORD}?{JOB})"
    );
    format!(
        r"{LEAD}(?:on|upon|after)\s+(?:{WORD}){{0,4}}?{result}\b|{LEAD}(?:upon|after)\s+(?:(?:the|that|this|its)\s+)?(?:B-\d+\s+)?{JOB}\s*[,;:]|{LEAD}(?:when|after|once|as soon as)\s+(?:{WORD}){{0,4}}?(?:{JOB}(?:'s)?\s+)?(?:{JOB}|{RESULT})\s+(?:{WORD}){{0,2}}?{FINISH}\b"
    )
}

const PRONOUN: &str = concat!(
    r"(?:I|me|my|mine|myself|we|us|our|ours|you|your|yours|he|him|his|she|her|hers|they|them|their|theirs|",
    r"someone|somebody|anyone|anybody|everyone|everybody|nobody|who|whom|whoever)"
);
const PERSON: &str = concat!(
    r"(?:users?|owners?|humans?|people|persons?|reviewers?|approvers?|maintainers?|teams?|teammates?|colleagues?|clients?|customers?|",
    r"vendors?|stakeholders?|managers?|designers?|engineers?|developers?|leads?|QA|PMs?|POs?|CTO|CEO|SREs?|ops|on-call|CAB|legal|operators?|admins?)"
);
const APPROVAL: &str = concat!(
    r"(?:approv\w*|accept(?:s|ed|ing|ance)?|permi(?:ssions?|ts?|tted)|authori[sz](?:e|es|ed|ing|ation)|allow(?:s|ed)?|",
    r"go[- ]ahead|go/no-go|no-go|green[- ]?(?:light(?:s|ed)?|lit)|say-so|final say|thumbs?[- ]?ups?|nods?|bless(?:ing|ed)?|",
    r"acks?|acked|votes?|voted|verdicts?|consent\w*|clearance|sign(?:s|ed|ing)?[- ]?offs?|LGTM|OK|okay|yes|",
    r"confirm\w*|review\w*|feedback|answer\w*|repl(?:y|ies|ied)|respon(?:se|ses|d|ds|ded)|input|instructions?|directions?|",
    r"guidance|decid(?:e|es|ed|ing)|decisions?|choose|chooses|chose|choices?|questions?|ask(?:s|ed|ing)?|request\w*|agree\w*|",
    r"check(?:s|ed|ing)?\s+(?:in\s+)?with|pending|needs?|needed|manual(?:ly)?|gat(?:e|es|ed|ing))"
);

pat! {
    // `·`, `•`, a dash, a colon or a bracket, then `todo` or `done` that ends its words
    MARK = new("mi", r"(·|•|—|–|:|\(|\s--?)\s*(todo|done)(?=\s*$|\s*[;,.()]|\s+\d+\.\s)");
    WAITS = aa("", waits_src());
    GATED = aa("i", r"\b(?:gated|ask user)\b");
    HELD = aa("i", concat!(
        r"\b(?:gated|ask user|pending answer|wait(?:s|ing)? (?:on|for)|await(?:s|ing)?|blocked (?:on|by)",
        r"|needs? (?:an? )?(?:approval|the user|user|owner|you|your))\b"));
    JOB_STEP = aa("i", job_src());
    USER_WINS = aa("i", format!(r"\b(?:{PRONOUN}|{PERSON}|{APPROVAL})(?![\w-])"));
    OWN_REPLY = aa("i", concat!(
        r"(^|,|—|\bthen\b)(\s*(?:\d+\.\s+)?)(?:repl(?:y|ies)|answers?)",
        r"(?=\s*(?:$|[,.;]|·|—|(?:with|and|in)\b))"));
    ASK = aa("i", r"^(?:gated: )?ask user:");
    ACT = aa("i", concat!(
        r"^(?:git (?:-C \S+ )?push|(?:gh|glab) (?:[a-z]+ (?:merge|create|comment)|release (?!view|list|download)[a-z]+)",
        r"|push|merge|deploy|release|publish|post|delete (?:the )?remote (?:branch|branches|tags?))(?![\w/-]|\.\w)(?! [a-z-]+: )"));
    FIELD = aa("i", r"^(?:once|standing(?: \(until [^)]*\))?|checked[\d :+-]*|not yet used|used [\d :+-]+|given .*)$");
    TARGETS = aa("i", r"^targets \S(?!.*; ?context only\b)");
    NO_GATE = aa("i", r"^(?:none|no gate|not gated|no approval needed)\b");
    STAY = aa("i", r"^stay in this Claude Code process\b");
    JS_SPACES = aa("", format!("{JS_SPACE}+"));
    ONE_JS_SPACE = aa("", JS_SPACE);
    STEP_NUMBER = aa("", r"^ ?(?:[0-9]{1,4}\. )? ?");
    UNDER = aa("i", r"\bunder (U-\d{1,4})\b");
    APPROVAL_LINE = aa("i", r"^[ *-]*(U-\d{1,4}):? approval\b");
    ACTION = aa("i", r"\baction \S");
    STANDING = aa("i", r"^standing");
    ONCE = aa("i", r"^once");
    NOT_USED = aa("i", r"^not yet used");
    USED = aa("i", r"^used");
    STEPS = aa("i", r"\b(?:steps?|items?) (\d{1,4}(?!\d)(?: ?(?:,|and|or|&|/|-|–|to) ?\d{1,4}(?!\d))*)");
    STEP_RANGE = aa("i", r"(\d+)(?: ?(?:-|–|to) ?(\d+))?");
    ITEM_NUMBER = new("", r"^([0-9]{1,4})\.");
    STEM_WORD = new("", r"[a-z0-9][a-z0-9_./-]*[a-z0-9]");
    ASKS_USER = aa("i", r"^(?:gated:? )?ask (?:the )?user:? ");
    WHEN = aa("i", r"\b(?:after|once|when|before|until)\b.*\z");
    WAIT_WORDS = aa("i", r"\b(?:wait|block|ask|need|approv|user|owner|answer|decision|choice|pending|gate)");
    ITEM = new("", r"\A([0-9]{1,4})\.\s");
    NEXT_ITEM = new("", r"\s(\d+)\.\s");
    WAITS_END = aa("", format!(r"{}{JS_SPACE}*[;,.)]?{JS_SPACE}*\z", waits_src()));
    STATUS = new("m", r"^\s*Status:\s*([a-z][a-z-]*)");
    STEP_1 = new("m", r"^\s*Step 1:[ \t]*(.*)$");
    STEP_NONE = new("i", r"\A`?none\b");
    STEP_PROPOSED = new("", r"\|\s*proposed\s*\z");
    GATE = new("m", r"^\s*Gate:[ \t]*([^·\n]*)");
    BLOCKED_NOTE = new("m", r"^\s*Status:\s*hard-blocked\b([^·\n]*)");
    FOR_QUOTE = new("", "\\s+—\\s+for\\s+\".*\\z");
    UNSTABLE = new("m", r"(?:^|· )Acuity: unstable\b|checkpoint: MID-STEP\b");
    SEE_HANDOFF = new("i", r"\bsee handoff\b");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    User,
    Job,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Todo,
    Done,
}

/// What a step's wait marks say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waits {
    Held(Hold),
    None,
}

fn chars(b: &[u8]) -> PStr {
    PStr {
        b: b.to_vec(),
        utf8: true,
    }
}

/// Which of `job`, `you`, `none` the wait marks of an item name.
fn waits_words(item: &PStr) -> Vec<String> {
    let of = |g| word(item, &g, 1).unwrap_or_default().to_ascii_lowercase();
    WAITS.all(item).into_iter().map(of).collect()
}

/// `_waits_of`
fn waits_of(item: &PStr) -> Option<Waits> {
    let m = waits_words(item);
    let has = |w: &str| m.iter().any(|x| x == w);
    Some(match () {
        () if m.is_empty() => return None,
        () if has("you") => Waits::Held(Hold::User),
        () if !has("job") => Waits::None,
        () if GATED.is(item) => Waits::Held(Hold::User),
        () => Waits::Held(Hold::Job),
    })
}

/// `_hold_of`: what holds a step for the idle lane; None when it can run.
fn hold_of(text: &PStr, rows: &HashSet<String>) -> Option<Hold> {
    match waits_of(text) {
        Some(Waits::None) => return form_hold(text, rows),
        Some(Waits::Held(h)) => return Some(h),
        None => {}
    }
    if HELD.is(text) {
        return Some(Hold::User);
    }
    let text = ONE_JS_SPACE.replace_all(text, " ");
    if !JOB_STEP.is(&text) {
        return None;
    }
    // a reply of the session's own is no person's say
    let mut own = Vec::new();
    let mut from = 0;
    for g in OWN_REPLY.all(&text) {
        let ((_, end), (_, kept)) = (g[0].expect("a match"), g[2].expect("a group"));
        own.extend_from_slice(&text.b[from..kept]);
        from = end;
    }
    own.extend_from_slice(&text.b[from..]);
    (!USER_WINS.is(&chars(&own))).then_some(Hold::Job)
}

/// `_plain_step`: a step's words: no number, no marks, no emphasis or code marks, plain spaces.
fn plain_step(t: &PStr) -> PStr {
    let t = WAITS.replace_all(t, " ; ");
    let mut t = MARK.replace_all(&t, " ; ");
    for c in t.b.iter_mut().filter(|c| matches!(c, b'`' | b'*')) {
        *c = b' ';
    }
    STEP_NUMBER.cut_first(&JS_SPACES.replace_all(&t, " "))
}

/// `_form_hold`: what the step itself says, by the template's forms.
fn form_hold(item: &PStr, rows: &HashSet<String>) -> Option<Hold> {
    let m = waits_words(item);
    let t = plain_step(item);
    if m.iter().any(|w| w == "you") || ASK.is(&t) {
        return Some(Hold::User);
    }
    if m.iter().any(|w| w == "job") {
        return Some(Hold::Job);
    }
    (ACT.is(&t) && !covered(&t, rows)).then_some(Hold::User)
}

/// `_covered`: the text names recorded approvals (`under U-2`), and each stands.
fn covered(t: &PStr, rows: &HashSet<String>) -> bool {
    let under = UNDER.all(t);
    let stands = |g| rows.contains(&word(t, g, 1).unwrap_or_default().to_ascii_uppercase());
    !under.is_empty() && under.iter().all(stands)
}

/// `split /<sep>/, $t, -1`
fn split_on(t: &PStr, sep: &str) -> Vec<PStr> {
    let (mut out, mut from) = (Vec::new(), 0);
    let at = |from: usize| {
        let mut w = t.b[from..].windows(sep.len());
        w.position(|w| w == sep.as_bytes()).map(|i| i + from)
    };
    while let Some(i) = at(from) {
        out.push(chars(&t.b[from..i]));
        from = i + sep.len();
    }
    out.push(chars(&t.b[from..]));
    out
}

/// `_approval_rows`: the approvals that are standing, or one-time and not used.
fn approval_rows(t: &PStr) -> HashSet<String> {
    let mut out = HashSet::new();
    for l in section(t, "approvals").unwrap_or_default() {
        let Some(g) = APPROVAL_LINE.find(&l) else {
            continue;
        };
        let id = word(&l, &g, 1).unwrap_or_default().to_ascii_uppercase();
        let says = split_on(&unquoted(&l, " "), "·");
        let mut says = says.iter().map(util::trim);
        let head = says.next().unwrap_or_else(|| chars(b""));
        let all: Vec<PStr> = says.collect();
        let f: Vec<&PStr> = all.iter().filter(|x| !TARGETS.is(x)).collect();
        let has = |re: &Pat| f.iter().any(|x| re.is(x));
        let ok = ACTION.is(&head)
            && f.len() < all.len()
            && f.iter().all(|x| FIELD.is(x))
            && (has(&STANDING) || (has(&ONCE) && has(&NOT_USED) && !has(&USED)));
        if ok {
            out.insert(id);
        } else {
            out.remove(&id);
        }
    }
    out
}

/// `_step_numbers`: the steps a text names by number (`steps 2 and 3`, `items 2-4`).
fn step_numbers(t: &PStr) -> HashSet<u32> {
    let mut out = HashSet::new();
    for g in STEPS.all(t) {
        let l = group(t, &g, 1).expect("a group");
        for r in STEP_RANGE.all(&l) {
            let n = |i| word(&l, &r, i).and_then(|d| d.parse::<u32>().ok());
            let first = n(1).unwrap_or(0);
            out.extend(first..=n(2).unwrap_or(first));
        }
    }
    out
}

fn number_of(item: &PStr) -> u32 {
    let g = ITEM_NUMBER.find(item);
    let n = g.and_then(|g| word(item, &g, 1)?.parse().ok());
    n.unwrap_or(0)
}

/// `_gate_of`: what the Gate line holds: the steps it names, and whether a part names none.
fn gate_of(g: &PStr) -> (HashSet<u32>, bool) {
    let mut g = g.clone();
    g.b.retain(|c| *c != b'`');
    let mut steps = HashSet::new();
    let mut step1 = false;
    for p in split_on(&g, ";").iter().map(util::trim) {
        if p.b.is_empty() || NO_GATE.is(&p) || STAY.is(&p) {
            continue;
        }
        let n = step_numbers(&p);
        step1 |= n.is_empty();
        steps.extend(n);
    }
    (steps, step1 && !NO_GATE.is(&g))
}

const STOP: &[&str] = &[
    "the", "and", "for", "from", "into", "with", "that", "this", "these", "those", "its", "are",
    "was", "been", "has", "have", "had", "will", "when", "after", "once", "before", "until",
    "user", "owner", "ask", "asks", "wait", "waits", "waiting", "blocked", "need", "needs",
    "approval", "answer", "question", "step", "steps", "then", "first", "last", "next", "all",
    "any", "new", "one", "two", "not", "none", "yet", "done", "todo", "only", "also", "still",
    "out", "off",
];

/// `_stems`: the words that name a thing, cut to their stems.
fn stems(t: &PStr) -> HashSet<Vec<u8>> {
    const ENDS: [&[u8]; 7] = [b"ments", b"ment", b"ing", b"ed", b"es", b"s", b"e"];
    let t = util::lc(t);
    let mut out = HashSet::new();
    for g in STEM_WORD.all(&t) {
        let mut w = group(&t, &g, 0).expect("a match").b;
        if w.len() < 3 || STOP.iter().any(|s| s.as_bytes() == w) {
            continue;
        }
        if w.iter().all(u8::is_ascii_lowercase) {
            if let Some(end) = ENDS.iter().find(|e| w.ends_with(e)) {
                w.truncate(w.len() - end.len());
            }
            w.truncate(5);
        }
        out.insert(w);
    }
    out
}

/// `_shares`: how many words two texts have in common.
fn shares(a: &PStr, b: &PStr) -> usize {
    stems(a).intersection(&stems(b)).count()
}

/// `_head_of`: what a step does, without its condition.
fn head_of(item: &PStr) -> PStr {
    let t = ASKS_USER.cut_first(&plain_step(item));
    let text = String::from_utf8_lossy(&t.b);
    let end = text.find([',', ';', ':', '(', ')', '—', '–']);
    let t = match end {
        Some(i) => chars(&text.as_bytes()[..i]),
        None => t,
    };
    WHEN.cut_first(&t)
}

/// `_status_holds`: the note of `Status: hard-blocked (...)` names this step as what is blocked.
fn status_holds(note: &PStr, item: &PStr) -> bool {
    let parts: Vec<PStr> = note
        .b
        .split(|c| matches!(c, b';' | b',' | b'(' | b')'))
        .map(chars)
        .collect();
    let waits: Vec<&PStr> = parts.iter().filter(|p| WAIT_WORDS.is(p)).collect();
    let looked = if waits.is_empty() {
        parts.iter().collect()
    } else {
        waits
    };
    let (n, head) = (number_of(item), head_of(item));
    looked
        .iter()
        .any(|p| step_numbers(p).contains(&n) || shares(p, &head) > 0)
}

/// `_section`: the body of the first `## <heading>` section, its heading's inline text first.
fn section(t: &PStr, heading: &str) -> Option<Vec<PStr>> {
    let lines = super::detect::lines_of(t);
    let want = format!("## {heading}");
    let opens =
        |l: &PStr| l.b.contains(&b'#') && util::lc(&util::trim(l)).b.starts_with(want.as_bytes());
    let at = lines.iter().position(opens)?;
    let mut out = Vec::new();
    let head = &lines[at];
    if let Some(c) = head.b.iter().position(|c| *c == b':') {
        let inline = util::trim(&part(head, c + 1, head.b.len()));
        if !inline.b.is_empty() {
            out.push(inline);
        }
    }
    for l in &lines[at + 1..] {
        let ends: [&[u8]; 4] = [b"# ", b"## ", "⟪/".as_bytes(), b"</summary>"];
        if ends.iter().any(|e| l.b.starts_with(e)) {
            break;
        }
        out.push(l.clone());
    }
    Some(out)
}

/// `_step_mark`: the last `·` mark outside brackets; else the others, `todo` if any is.
fn step_mark(item: &PStr) -> Option<Mark> {
    let t = WAITS.replace_all(item, "");
    let (mut dot, mut other) = (None, None);
    for g in MARK.all(&t) {
        let at = g[0].expect("a match").0;
        if depth_at(&t.b[..at]) > 0 {
            continue;
        }
        let mark = match word(&t, &g, 2) {
            Some(w) if w.eq_ignore_ascii_case("todo") => Mark::Todo,
            _ => Mark::Done,
        };
        if word(&t, &g, 1).as_deref() == Some("·") {
            dot = Some(mark);
        } else if other != Some(Mark::Todo) {
            other = Some(mark);
        }
    }
    dot.or(other)
}

/// `_depth_at`: how many brackets are open at the end of `b`.
fn depth_at(b: &[u8]) -> usize {
    b.iter().fold(0usize, |d, c| match c {
        b'(' => d + 1,
        b')' => d.saturating_sub(1),
        _ => d,
    })
}

/// `_last_mark`: the step mark; with none, an item with a wait mark is to do.
fn last_mark(item: &PStr) -> Option<Mark> {
    step_mark(item).or_else(|| WAITS.is(item).then_some(Mark::Todo))
}

/// `_items`: the items of a Next steps section.
fn items(next: &[PStr]) -> Vec<PStr> {
    let mut out = Vec::new();
    for raw in next {
        let line = util::trim(raw);
        let Some(g) = ITEM.find(&line) else { continue };
        let mut number: u32 = word(&line, &g, 1).and_then(|d| d.parse().ok()).unwrap_or(0) + 1;
        let mut start = 0;
        for g in NEXT_ITEM.all(&line) {
            let at = g[0].expect("a match").0;
            // Perl's number of a text: its ASCII digits at the start
            let digits = word(&line, &g, 1).unwrap_or_default();
            let ascii = digits.bytes().take_while(u8::is_ascii_digit).count();
            let n = digits[..ascii].trim_start_matches('0');
            if n != number.to_string() {
                continue;
            }
            // `start` can pass `at` only after a cut, never here
            let cur = part(&line, start, at);
            if step_mark(&cur).is_none() && !WAITS_END.is(&cur) {
                continue;
            }
            out.push(util::trim(&cur));
            start = g[1].expect("a group").0;
            number += 1;
        }
        out.push(util::trim(&part(&line, start, line.b.len())));
    }
    out.retain(|i| ITEM.is(i));
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step1 {
    None,
    Proposed,
    Set,
    Missing,
}

/// The lane facts of a summary that copy_status and copies_lane.rs go by (`_read_lane`).
pub(super) struct Lane {
    pub(super) status: Option<String>,
    pub(super) todo: usize,
    pub(super) done: usize,
    pub(super) unmarked: usize,
    /// Steps to do that can run.
    free: usize,
    pub(super) elsewhere: bool,
    pub(super) listed: bool,
    pub(super) step1: Step1,
    /// `Gate: none`, and nothing else holds Step 1.
    gate_none: bool,
    /// What an automatic continue goes by: a step to do that no form holds, and one that a form holds on
    /// the user.
    pub(super) starts: bool,
    pub(super) asks: bool,
    pub(super) unstable: bool,
}

fn read_lane(t: &PStr) -> Lane {
    // every blank but a newline becomes a space, a run of them one
    let mut plain = Vec::new();
    let mut from = 0;
    for (a, z) in JS_SPACES.all(t).into_iter().filter_map(|g| g[0]) {
        plain.extend_from_slice(&t.b[from..a]);
        let mut blank = false;
        for &c in &t.b[a..z] {
            if c == b'\n' {
                plain.push(c);
                blank = false;
            } else if !blank {
                plain.push(b' ');
                blank = true;
            }
        }
        from = z;
    }
    plain.extend_from_slice(&t.b[from..]);
    let t = &chars(&plain);
    let lines = |l: &[PStr]| {
        let l: Vec<&[u8]> = l.iter().map(|l| l.b.as_slice()).collect();
        chars(&l.join(&b'\n'))
    };
    let mut at = lines(&section(t, "resume here").unwrap_or_default());
    if at.b.is_empty() {
        at = t.clone();
    }
    let field = |re: &Pat| re.find(&at).and_then(|g| group(&at, &g, 1));
    let status = field(&STATUS).map(|w| String::from_utf8_lossy(&w.b).into_owned());
    let step = field(&STEP_1).map_or_else(|| chars(b""), |s| util::trim(&s));
    let step1 = if step.b.is_empty() {
        Step1::Missing
    } else if STEP_NONE.is(&step) {
        Step1::None
    } else if STEP_PROPOSED.is(&step) {
        Step1::Proposed
    } else {
        Step1::Set
    };
    let g = field(&GATE).map_or_else(|| chars(b""), |g| util::trim(&g));
    let next = section(t, "next steps");
    let listed = next.is_some();
    let next = next.unwrap_or_default();
    let list = items(&next);
    let marks: Vec<Option<Mark>> = list.iter().map(last_mark).collect();
    let rows = approval_rows(t);
    let (gate_steps, gate_step1) = gate_of(&g);
    let note = field(&BLOCKED_NOTE);
    // Step 1 is the first Next steps item not done; what holds one of the two holds both.
    let at1 = marks.iter().position(|m| *m != Some(Mark::Done));
    let own = FOR_QUOTE.cut_first(&step);
    let todo = |i: usize| marks[i] == Some(Mark::Todo);
    let apart = at1.is_some_and(|a| {
        let near = shares(&own, &head_of(&list[a]));
        (0..list.len()).any(|i| i != a && todo(i) && shares(&own, &head_of(&list[i])) > near)
    });
    let own1 = match step1 {
        Step1::None => None,
        _ => form_hold(&own, &rows),
    };
    let gated1 = gate_step1 || gate_steps.contains(&at1.map_or(1, |a| number_of(&list[a])));
    let form = |i: usize| {
        let x = &list[i];
        let held = gate_steps.contains(&number_of(x))
            || note.as_ref().is_some_and(|n| status_holds(n, x))
            || (Some(i) == at1 && !apart && (gate_step1 || own1 == Some(Hold::User)));
        if held {
            Some(Hold::User)
        } else {
            form_hold(x, &rows)
        }
    };
    let forms: Vec<Option<Hold>> = (0..list.len())
        .map(|i| if todo(i) { form(i) } else { None })
        .collect();

    // The idle lane: the first item's wait mark, while it is to do, is Step 1's.
    let first = at1.filter(|&a| todo(a));
    let mut mark1 = first.and_then(|a| waits_of(&list[a]));
    if mark1 == Some(Waits::Held(Hold::Job))
        && (GATED.is(&own) || waits_of(&own) == Some(Waits::Held(Hold::User)))
    {
        mark1 = Some(Waits::Held(Hold::User));
    }
    let held1 = match mark1 {
        _ if gated1 => Some(Hold::User),
        None => hold_of(&own, &rows),
        Some(Waits::None) => at1.and_then(|a| forms[a]),
        Some(Waits::Held(h)) => Some(h),
    };
    let held = |i: usize| match waits_of(&list[i]) {
        Some(Waits::None) => forms[i],
        _ if Some(i) == at1 && mark1 == Some(Waits::Held(Hold::User)) => Some(Hold::User),
        _ => hold_of(&list[i], &rows),
    };
    let step1_free = step1 == Step1::Set
        && !g.b.is_empty()
        && !gated1
        && own1.is_none()
        && at1.is_none_or(|a| forms[a].is_none());
    let to_do: Vec<usize> = (0..list.len()).filter(|&i| todo(i)).collect();
    Lane {
        status,
        todo: to_do.len(),
        unmarked: marks.iter().filter(|m| m.is_none()).count(),
        free: to_do.iter().filter(|&&i| held(i).is_none()).count(),
        elsewhere: SEE_HANDOFF.is(&lines(&next)),
        listed,
        step1,
        gate_none: !g.b.is_empty() && held1.is_none(),
        done: marks.iter().filter(|m| **m == Some(Mark::Done)).count(),
        starts: step1_free || to_do.iter().any(|&i| forms[i].is_none()),
        asks: forms.contains(&Some(Hold::User)),
        unstable: UNSTABLE.is(&at),
    }
}

/// The lane facts of a summary's text, read as characters.
pub(super) fn lane_of(body: &PStr) -> Lane {
    let t = util::text(&body.b);
    read_lane(&if t.utf8 || t.b.is_ascii() {
        chars(&t.b)
    } else {
        t.upgraded()
    })
}

/// copies::copy_status: `completed`, `blocked` or `in-progress`.
pub fn copy_status(body: &PStr) -> &'static str {
    let f = lane_of(body);
    let done = matches!(f.step1, Step1::None | Step1::Proposed);
    match f.status.as_deref() {
        Some("finished" | "done")
            if f.listed && f.todo == 0 && f.unmarked == 0 && !f.elsewhere && done =>
        {
            "completed"
        }
        Some("hard-blocked" | "soft-blocked" | "blocked" | "waiting-owner" | "waiting-job")
            if f.free == 0 && !(f.step1 == Step1::Set && f.gate_none) =>
        {
            "blocked"
        }
        _ => "in-progress",
    }
}
