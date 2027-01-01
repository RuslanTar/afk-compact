//! items: a draft's lines one by one (plugin/helper/lib/skills/lint.pm): whether Step 1 is Next steps item 1,
//! a recipe line's `<...>` stand-ins, the lines the helper pasted, and those the overlap counts.

use super::ids::flat;
use crate::skills::perl::S;
use crate::skills::spec_texts::Form;
use crate::skills::sutil;

/// Whether a text holds a backticked command: a span with white space inside.
fn has_command(t: &S) -> bool {
    t.firsts("`([^`]*)`", "")
        .iter()
        .any(|x| x.m(r"\S\s+\S", ""))
}

/// The text without its backticks, its white space folded.
fn bare(t: &S) -> S {
    flat(&t.with_all("`", "", ""))
}

/// Whether `raw` is `head`, then a dash and a detail that holds no command.
fn is_detail(raw: &S, head: &S) -> bool {
    for c in raw.all(r"\s+\x{2014}\s+", "") {
        if bare(&raw.upto(c.start())) == *head {
            return !has_command(&raw.rest(c.end()));
        }
    }
    false
}

/// lint::_step1_same: the two texts name the same command or edit.
pub fn step1_same(s1: Option<&S>, n1: Option<&S>) -> bool {
    let (Some(s1), Some(n1)) = (s1, n1) else {
        return false;
    };
    // the form's marks are not the step's words
    let clean = |t: &S| {
        t.with_all(
            r"\s*[·—–]\s*waits:\s*(?:job|you|none)\b(?!\s*[|\/])",
            "i",
            "",
        )
        .with(r"\s*·\s*(?:todo|done)\s*\z", "i", "")
    };
    let (mut s1, mut n1) = (clean(s1), clean(n1));
    if bare(&s1).is_empty() {
        return false;
    }
    if bare(&s1) == bare(&n1) {
        return true;
    }
    s1.sub(r"\s+\x{2014}\s+for\b.*\z", "", "");
    n1.sub(r"\s+\x{2014}\s+done when\b.*\z", "", "");
    for t in [&mut s1, &mut n1] {
        let c = t.cap(
            r"\s*(?:(?:\||\x{2014})\s*)?(?:\bas\s+)?proposed(\s*\([^()]*\))?\s*\z",
            "",
        );
        let at = c
            .filter(|c| !c.o(1).is_some_and(|note| has_command(&note)))
            .map(|c| c.start());
        if let Some(at) = at {
            *t = t.upto(at);
        }
    }
    let (fs, fnn) = (bare(&s1), bare(&n1));
    if fs.is_empty() {
        return false;
    }
    if fs == fnn || is_detail(&n1, &fs) {
        return true;
    }
    s1.cap(r"\A\s*`([^`]+)`", "").is_some_and(|c| {
        let c = bare(&c.s(1));
        (fs == c || is_detail(&s1, &c)) && (fnn == c || is_detail(&n1, &c))
    })
}

const STAND_IN: &str = "<[A-Za-z][A-Za-z ,;:'|-]{0,80}>";

/// Whether a stand-in of the text points at a text stated elsewhere.
fn points(t: &S) -> bool {
    let l = t.all(STAND_IN, "");
    l.iter().any(|c| {
        c.s(0).m(
            r"\b(?:above|below|earlier|previous|prior|same|that|those|its|said|verbatim)\b",
            "i",
        )
    })
}

/// lint::_placeholder: the recipe line holds a stand-in that is no value the job prints, no word of an
/// agent's prompt and no counter of an agent's label.
pub fn placeholder(l: &S) -> bool {
    let mut l = l.clone();
    // this one key counts in small letters only
    if l.m(r"\A\s*spawns:", "") {
        l.gsub(
            r#"((?:[(\[,]|\A\s*spawns:|\bagent:|\blabel\b[:=]?)[ \t]*["'`]?)([A-Za-z0-9_][A-Za-z0-9_-]*-)<n>(?![\w/.<-])"#,
            "",
            "$1$2",
        );
    }
    if l.m(r"\A\s*script:\s*none\b", "i") {
        return false;
    }
    if l.m(r"\A\s*expected outputs:", "i") {
        return l.all(STAND_IN, "").iter().any(|c| {
            !l.behind(c.start(), b"=-") || l.next(c.end(), 1).m(r"\A\/", "") || points(&c.s(0))
        });
    }
    if let Some(c) = l.cap(r#"(?<![-\w])prompt\s*[=:]\s*["'`]?"#, "") {
        let tail = l.rest(c.end());
        return tail.m(
            r#"\A<[A-Za-z][A-Za-z ,;:'|-]{0,80}>["'`]?\s*(?:[),;]|\z)"#,
            "",
        ) || points(&tail)
            || tail.m(
                r"<[A-Za-z][A-Za-z ,;:'|-]{0,80}>/|/<[A-Za-z][A-Za-z ,;:'|-]{0,80}>",
                "",
            )
            || l.upto(c.end()).m(STAND_IN, "");
    }
    l.m(STAND_IN, "")
}

/// lint::_pasted: an Evidence:, Disposable:, Ref-only: or Volatile: line.
fn pasted(l: &S) -> bool {
    l.m(
        r"\A\s*(?:[-*]\s+)?(?:Evidence|Disposable|Ref-only|Volatile):",
        "",
    )
}

/// lint::_helper_pasted: what the helper itself printed; a Volatile: line with the model's own reason is
/// not.
pub fn helper_pasted(l: &S) -> bool {
    pasted(l)
        && (!l.m(r"\A\s*(?:[-*]\s+)?Volatile:", "")
            || S(sutil::text(&l.0)).m(r" — (?:missing at |withheld\b)", ""))
}

/// lint::_counts: whether the overlap counts the line.
pub fn counts(l: &S, none: &[Form]) -> bool {
    l.m(r"\S", "")
        && !l.m(r"\A#", "")
        && !l.m(r"\A\s*(?:[-*]\s+)?(?:[UDXQ]-\d+|Superseded:)", "")
        && !pasted(l)
        && !l.m(r"\A\s*\|\s*:?-{2,}", "")
        && {
            let n = flat(l);
            !none.iter().any(|f| f.is(&n))
        }
}

/// lint::_items: the items of the entries whose text starts with `head` (`Changes\b`, `Must read\b`):
/// backticked spans, else what `;` parts, and the sub-items.
pub fn items(body: &[(usize, S)], head: &'static str) -> usize {
    let (mut n, mut on) = (0, false);
    for (_, l) in body {
        if let Some(c) = l.cap(r"\A[-*]\s+(.*)\z", "") {
            let t = c.s(1);
            on = t.m(head, "");
            if !on {
                continue;
            }
            let t = t.with(r"\A[^:]*:\s*", "", "");
            let spans = t.all("`[^`]+`", "").len();
            n += if spans > 0 {
                spans
            } else {
                t.fields(b';').iter().filter(|x| x.m(r"\S", "")).count()
            };
        } else if on {
            if l.m(r"\A\s+[-*]\s+\S", "") {
                n += 1;
            } else if l.m(r"\S", "") {
                on = false;
            }
        }
    }
    n
}
