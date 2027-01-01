//! moved: an own approval line that breaks a rule leaves `## Approvals` for `## Open questions` as a re-ask
//! (approvals.pm `move_lines`, `move_why`), and which sections hold code, where nothing is rewritten
//! (`code_sections`).

use super::records::{Forms, is_approval_line, is_heading, section_lines};
use crate::jsonc::{self, Num, PStr};
use crate::skills::perl::{Cap, S, fmt, join, quote, re, s};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A lint's finding: the rule and where.
pub type Item = (&'static str, S);

/// `line <n>`.
pub fn line_no(n: usize) -> S {
    s(&format!("line {n}"))
}

/// The number of `line <n>`.
pub fn number_of(at: &S) -> Option<usize> {
    let c = at.cap(r"\Aline ([0-9]+)\z", "")?;
    usize::try_from(c.s(1).num()).ok()
}

/// Whether a line opens a main section.
pub fn opens(l: &S) -> bool {
    l.m(r"\A##\s", "")
}

// ------------------------------------------------------------------ code

/// The column after some blanks and markers (ASCII) that start at column `w`.
fn advance(w: usize, x: &[u8]) -> usize {
    let step = |w: usize, c: &u8| if *c == b'\t' { w + 4 - w % 4 } else { w + 1 };
    x.iter().fold(w, step)
}

/// `(?=\S)` at a place of the line. That one character is all it reads: a copy of the rest of the line at
/// each marker makes a line of n markers take n squared steps.
fn solid(l: &S, at: usize) -> bool {
    let b = &l.0.b[at..];
    match b.first() {
        None => false,
        Some(c) if c.is_ascii() => !matches!(c, 0x09..=0x0d | b' '),
        Some(_) => {
            let more = b[1..].iter().take_while(|c| **c & 0xc0 == 0x80).count();
            let n = if l.0.utf8 { 1 + more } else { 1 };
            let c = PStr {
                b: b[..n].to_vec(),
                utf8: l.0.utf8,
            };
            S(c).m(r"\A\S", "")
        }
    }
}

/// Whether one of the line's leading list markers is followed by more than 4 columns.
fn wide_marker(l: &S) -> bool {
    let b = &l.0.b[..];
    let blanks = |from: usize| {
        b[from..]
            .iter()
            .take_while(|c| matches!(c, b' ' | b'\t'))
            .count()
    };
    let (mut p, mut col) = (0, 0);
    loop {
        let m = p + blanks(p);
        let digits = b[m..].iter().take_while(|c| c.is_ascii_digit()).count();
        let end = match (b.get(m), digits) {
            (Some(b'-' | b'*' | b'+'), _) => m + 1,
            (_, 1..=9) if matches!(b.get(m + digits), Some(b'.' | b')')) => m + digits + 1,
            _ => return false,
        };
        let text = end + blanks(end);
        if text == end || !solid(l, text) {
            return false;
        }
        let from = advance(col, &b[p..end]);
        col = advance(from, &b[end..text]);
        if col - from > 4 {
            return true;
        }
        p = text;
    }
}

/// One section while it is read.
#[derive(Default)]
struct Reading {
    lines: Vec<usize>,
    code: bool,
    /// The text columns of the list items the line stands in.
    items: Vec<usize>,
    blank: bool,
    /// The text column of the item that holds the open paragraph.
    open: Option<usize>,
}

impl Reading {
    /// Whether the line, or what is known of the lines before it, makes the section count as code.
    fn is_code(&mut self, l: &S) -> bool {
        if !l.m(r"\S", "") {
            (self.blank, self.open) = (true, None);
            return false;
        }
        if l.m("`{3}|~{3}", "")
            || l.m(
                r"\A[ \t]*(?:(?:[-*+]|[0-9]+[.)])[ \t]+)*(?:>|<[A-Za-z/!?])",
                "",
            )
            || wide_marker(l)
        {
            return true;
        }
        let c = l.cap(
            r"\A([ \t]*)(?:([-*+]|[0-9]{1,9}[.)])([ \t]+|\z))?(.*)\z",
            "s",
        );
        let Some(c) = c else { return true };
        let w = advance(0, &c.s(1).0.b);
        let rule = l.m(
            r"\A[ \t]*(?:-(?:[ \t]*-){2,}|\*(?:[ \t]*\*){2,}|_(?:[ \t]*_){2,})[ \t]*\z|\A {0,3}#{1,6}(?:[ \t]|\z)",
            "",
        );
        // no item starts at a lone marker, nor at a number but 1 inside a paragraph
        let mark = c.o(2).filter(|m| {
            let inside = self.open.is_some_and(|p| w >= p);
            let later = m.0.b[0].is_ascii_digit() && !matches!(&m.0.b[..], b"1." | b"1)");
            rule || !(c.s(4).is_empty() || later && inside)
        });
        while self.items.last().is_some_and(|i| *i > w) {
            self.items.pop();
        }
        let base = self.items.last().copied().unwrap_or(0);
        if w - base >= 4 || (mark.is_none() && w >= 4 && (self.blank || self.items.is_empty())) {
            return true;
        }
        self.blank = false;
        if rule {
            self.open = None;
        } else if mark.is_none() {
            self.open = Some(self.open.map_or(base, |p| p.min(base)));
        } else {
            let col = advance(0, &l.0.b[..c.span(3).1]);
            self.items.push(col);
            self.open = Some(col);
        }
        false
    }
}

/// approvals::code_sections: the places of the lines of each section that holds, or may hold, code, a quote
/// or HTML; where unsure, the section counts.
pub fn code_sections(lines: &[S]) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut r = Reading::default();
    for (i, l) in lines.iter().enumerate() {
        if opens(l) {
            let done = std::mem::take(&mut r);
            out.extend(done.lines.into_iter().filter(|_| done.code));
        }
        r.lines.push(i);
        r.code = r.code || r.is_code(l);
    }
    out.extend(r.lines.into_iter().filter(|_| r.code));
    out
}

// ------------------------------------------------------------------ why a line cannot stay

/// `%MOVE_WHY`.
fn why(key: &str) -> &'static str {
    match key {
        "short" => {
            "a quote under 4 words counts only as the user's whole message, or one line of a numbered reply, answering your message that names its target; the name may be missing for an ordinary action, never for a gate, a force, a delete or a rewrite"
        }
        "plugin" => {
            "the plugin asked for this handoff, not the user, so an approval in it may only be written in the context-only form"
        }
        "dup" => "another line of Approvals already has this id, and each id may hold one line",
        "copy" => {
            "these words are only in messages copied from another session (a fork or a background copy), not typed in this session"
        }
        "claim" => {
            "these words come before another session took this one over by resuming its handoff, and only messages after that count"
        }
        "pasted" => {
            "the message holding these words also holds an approval line or a re-ask item, so it was pasted and none of its words count"
        }
        "denied-here" => {
            "this handoff records that the action of an approval in the same words was denied"
        }
        "used-here" => {
            "this handoff records an approval in the same words as used, and it was given once"
        }
        "used" => {
            "an earlier handoff of this session line records this approval, or one in the same words, as used, and it was given once"
        }
        "denied" => {
            "an earlier handoff of this session line records that the action of this approval, or of one in the same words, was denied"
        }
        "ended" => {
            "a Superseded line of this session line ended this approval, or one in the same words"
        }
        _ => {
            "these words are not in a message the user typed in this session or in their answer to a question dialog, or do not ask for this push or merge to a protected branch"
        }
    }
}

/// approvals::move_why; `reason`: `copy`, `claim`, `pasted` or how the approval was spent.
fn move_why(forms: &Forms, rule: &str, l: &S, reason: Option<&'static str>) -> &'static str {
    if rule == "approval-plugin-turn" {
        let plain = forms.context(l).is_some_and(|e| !e.question && !e.denied);
        return why(if plain { "dup" } else { "plugin" });
    }
    if let Some(r) = reason {
        return why(r);
    }
    let q = l.cap(r#"\bU-[0-9]+:\s*approval\s+"(.+?)""#, "");
    let q = q.map(|c| c.s(1)).unwrap_or_default();
    let n = q.split(r"\s+", "").iter().filter(|w| !w.is_empty()).count();
    why(if (1..4).contains(&n) { "short" } else { "long" })
}

// ------------------------------------------------------------------ the move

/// The highest question number, as Perl's `$qn` holds it: `$qn = $1 if $1 > $qn` keeps the digits as
/// written, a later number compared with them makes them a number, and `++` counts each in its own way.
enum LastQ {
    Digits(String),
    Num(Num),
}

fn number(d: &str) -> Num {
    match d.parse::<u64>() {
        Ok(n) => i64::try_from(n).map_or(Num::Uv(n), Num::Iv),
        Err(_) => Num::Nv(d.parse().unwrap_or(f64::MAX)),
    }
}

fn above(a: Num, b: Num) -> bool {
    let whole = |n: Num| match n {
        Num::Iv(i) => u64::try_from(i).ok(),
        Num::Uv(u) => Some(u),
        Num::Nv(_) => None,
    };
    let float = |n: Num| match n {
        Num::Iv(i) => i as f64,
        Num::Uv(u) => u as f64,
        Num::Nv(f) => f,
    };
    match (whole(a), whole(b)) {
        (Some(a), Some(b)) => a > b,
        _ => float(a) > float(b),
    }
}

impl LastQ {
    fn of(l: impl Iterator<Item = S>) -> LastQ {
        let mut last = LastQ::Num(Num::Iv(0));
        for d in l {
            let d = String::from_utf8_lossy(&d.0.b).into_owned();
            let held = match &last {
                LastQ::Digits(h) => number(h),
                LastQ::Num(n) => *n,
            };
            last = if above(number(&d), held) {
                LastQ::Digits(d)
            } else {
                LastQ::Num(held)
            };
        }
        last
    }

    /// `++$qn`, as text.
    fn next(&mut self) -> String {
        match self {
            LastQ::Digits(d) => {
                let kept = d.trim_end_matches('9');
                let nines = "0".repeat(d.len() - kept.len());
                *d = match kept.as_bytes().last() {
                    Some(c) => format!("{}{}{nines}", &kept[..kept.len() - 1], char::from(c + 1)),
                    None => format!("1{nines}"),
                };
                d.clone()
            }
            LastQ::Num(n) => {
                *n = match *n {
                    Num::Iv(i) => i.checked_add(1).map_or(Num::Uv(1 << 63), Num::Iv),
                    Num::Uv(u) => u.checked_add(1).map_or(Num::Nv(u as f64), Num::Uv),
                    Num::Nv(f) => Num::Nv(f + 1.0),
                };
                jsonc::fmt_num(*n)
            }
        }
    }
}

/// A line that moved. `line`, `refs` and the two lists are line numbers of the text that was given.
#[derive(Clone, Debug, Default)]
pub struct Moved {
    pub line: usize,
    pub id: S,
    pub q: S,
    pub rule: &'static str,
    pub why: &'static str,
    /// The lines whose `U-<n>` now reads the new id.
    pub refs: Vec<usize>,
    /// The lines whose "see Approvals" now names Open questions, or both.
    pub see: Vec<usize>,
    pub see_both: Vec<usize>,
}

/// approvals::move_lines.
#[derive(Clone, Debug, Default)]
pub struct Moves {
    pub body: S,
    pub moved: Vec<Moved>,
    /// The findings that still stand.
    pub keep: Vec<Item>,
    /// New line to the line it was.
    pub was: HashMap<S, S>,
    /// Line number of the new body to that of the old.
    pub map: BTreeMap<usize, usize>,
}

/// The item a moved line becomes, behind its id.
fn asked_again(forms: &Forms, l: &S) -> S {
    let mut what = match forms.line(l).or_else(|| forms.context(l)) {
        Some(x) => {
            let e = &x.e;
            let p = re(
                r#""{}"( \(answer to ".+?"\))? — action "#,
                "",
                &[&quote(&e.quote)],
            );
            let ask = l.cap(&p, "").map(|c| c.s(1)).unwrap_or_default();
            let mut w = fmt(
                "{} · targets {} · words recorded as the user's: \"{}\"{}",
                &[&e.action, &e.targets_text, &e.quote, &ask],
            );
            if x.denied {
                let note = l.cap(r"( · denied [^·]+?)(?: · given .+)?\z", "");
                w.push(&note.map(|c| c.s(1)).unwrap_or_default());
            }
            w
        }
        None => fmt(
            "as written: {}",
            &[&l.with(r"\A.*?\bU-[0-9]+:\s*approval\s*", "", "")],
        ),
    };
    // never an approval line outside the section
    what.gsub(r"\b(U-[0-9]+):(\s*approval\b)", "", "$1$2");
    what
}

pub fn move_lines(
    forms: &Forms,
    body: &S,
    items: &[Item],
    reasons: &HashMap<S, &'static str>,
    other: &[Option<&S>],
) -> Moves {
    let mut lines = body.split_all("\\n", "");
    let section = section_lines(&lines);
    let mut mv: BTreeMap<usize, &'static str> = BTreeMap::new();
    let mut keep = Vec::new();
    for it in items {
        let rule = matches!(it.0, "approval-quote" | "approval-plugin-turn");
        let i = number_of(&it.1).filter(|_| rule);
        let i = i.and_then(|n| n.checked_sub(1)).filter(|i| {
            section.contains(i) && is_approval_line(&lines[*i]) && !forms.tagged(&lines[*i])
        });
        match i {
            Some(i) => {
                mv.entry(i).or_insert(it.0);
            }
            None => keep.push(it.clone()),
        }
    }
    let open = s("## Open questions");
    let oq = lines
        .iter()
        .position(|l| opens(l) && l.index(&open) == Some(0));
    let Some(oq) = oq.filter(|_| !mv.is_empty()) else {
        return Moves {
            body: body.clone(),
            keep: items.to_vec(),
            ..Moves::default()
        };
    };
    let texts = lines.iter().chain(other.iter().copied().flatten());
    let mut last_q = LastQ::of(texts.flat_map(|t| t.firsts(r"\bQ-([0-9]+)\b", "")));
    let mut moved: Vec<Moved> = Vec::new();
    let mut add: Vec<(S, usize, bool)> = Vec::new();
    for (&i, &rule) in &mv {
        let l = &lines[i];
        let reason = reasons.get(&line_no(i + 1)).copied();
        let why = move_why(forms, rule, l, reason);
        let id = l.cap(r"\b(U-[0-9]+):\s*approval\b", "").map(|c| c.s(1));
        let id = id.unwrap_or_default();
        let q = s(&format!("Q-{}", last_q.next()));
        let item = fmt(
            "- {}: re-ask before acting: {} (was {}; not carried: {}) · owner user · raised by agent · unasked",
            &[&q, &asked_again(forms, l), &id, &s(why)],
        );
        add.push((item, i + 1, true));
        moved.push(Moved {
            line: i + 1,
            id,
            q,
            rule,
            why,
            ..Moved::default()
        });
    }
    let was = references(forms, &mut lines, &section, &mv, &mut moved);
    // each line with its number in the old body, and whether it is new
    let mut all: Vec<(S, usize, bool)> = lines
        .into_iter()
        .enumerate()
        .map(|(i, l)| (l, i + 1, false))
        .collect();
    let end = all[oq + 1..].iter().position(|l| opens(&l.0));
    let end = end.map_or(all.len(), |n| oq + 1 + n);
    let full: Vec<usize> = (oq + 1..end).filter(|&i| all[i].0.m(r"\S", "")).collect();
    match full[..] {
        [one] if all[one].0.m(r"\A\s*none\s*\z", "") => {
            all.splice(one..=one, add);
        }
        _ => {
            // a `Queued:` line stays last
            let queued = (oq + 1..end).find(|&i| all[i].0.m(r"\A[\s>|*-]*Queued:", ""));
            let at = queued.unwrap_or_else(|| full.last().map_or(oq + 1, |l| l + 1));
            if at > oq + 1 && all[at - 1].0.m(r"\A\s*\|", "") {
                add.insert(0, (S::default(), add[0].1, true));
            }
            all.splice(at..at, add);
        }
    }
    all.retain(|(_, n, new)| *new || !mv.contains_key(&(n - 1)));
    // a section without a line left is dropped
    let left: Vec<S> = all.iter().map(|l| l.0.clone()).collect();
    let own = section_lines(&left);
    let head = left.iter().position(is_heading);
    if let Some(head) = head.filter(|_| !own.iter().any(|&i| left[i].m(r"\S", ""))) {
        let mut i = 0;
        all.retain(|_| {
            i += 1;
            i - 1 != head && !own.contains(&(i - 1))
        });
    }
    let map = all.iter().enumerate().map(|(i, l)| (i + 1, l.1)).collect();
    Moves {
        body: join("\n", all.iter().map(|l| &l.0)),
        moved,
        keep,
        was,
        map,
    }
}

/// The references to a moved id, and the "see Approvals" pointers, outside the section, code and quotes: new
/// line to the line it was.
fn references(
    forms: &Forms,
    lines: &mut [S],
    section: &BTreeSet<usize>,
    mv: &BTreeMap<usize, &'static str>,
    moved: &mut [Moved],
) -> HashMap<S, S> {
    let mut n: HashMap<S, usize> = HashMap::new();
    for m in moved.iter() {
        *n.entry(m.id.clone()).or_default() += 1;
    }
    let once = moved.iter().enumerate().filter(|(_, m)| n[&m.id] == 1);
    let mut to: HashMap<S, usize> = once.map(|(k, m)| (m.id.clone(), k)).collect();
    let mut kept: BTreeSet<S> = BTreeSet::new();
    let mut drop = true;
    for (i, l) in lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !mv.contains_key(i))
    {
        if let Some(c) = l.cap(r"\A\s*(?:[-*+]\s+)?(U-[0-9]+):", "") {
            to.remove(&c.s(1));
        }
        if section.contains(&i) {
            kept.extend(l.cap(r"\b(U-[0-9]+):\s*approval\b", "").map(|c| c.s(1)));
            drop &= !l.m(r"\S", "");
        }
    }
    let code = code_sections(lines);
    let (mut see, mut see_both, mut was) = (Vec::new(), Vec::new(), HashMap::new());
    for (i, l) in lines.iter_mut().enumerate() {
        if code.contains(&i)
            || section.contains(&i)
            || mv.contains_key(&i)
            || forms.tagged(l)
            || l.m(r"\(was U-[0-9]+; not carried:", "")
        {
            continue;
        }
        let mut seg = l.split_all("(\"[^\"]*\"|“[^”]*”|`[^`]*`)", "");
        let hits: RefCell<Vec<usize>> = RefCell::default();
        let cites = RefCell::new(0);
        for x in seg.iter_mut().step_by(2) {
            // not an end of an id range, nor a file name, nor the second id of a range in words
            x.gsub(
                r"(?<![\w-])(?<!\.\.)(?<!–)(U-[0-9]+)(?![\w-])(?!\.\.|–)(?!\.\w)",
                "",
                |c: &Cap| {
                    let id = c.s(1);
                    let k = to.get(&id);
                    match k {
                        Some(&k) if !c.s.upto(c.start()).m(r"\bU-[0-9]+ to \z", "") => {
                            hits.borrow_mut().push(k);
                            moved[k].q.clone()
                        }
                        _ => {
                            *cites.borrow_mut() += usize::from(kept.contains(&id));
                            id
                        }
                    }
                },
            );
        }
        let hits = hits.into_inner();
        let both = !drop && *cites.borrow() > 0;
        let mut pointers = 0;
        if drop || !hits.is_empty() {
            for x in seg.iter_mut().step_by(2) {
                pointers += x.gsub(
                    r"\b([Ss]ee (?:the )?)(## )?Approvals\b",
                    "",
                    if both {
                        "$1$2Approvals and $2Open questions"
                    } else {
                        "$1$2Open questions"
                    },
                );
            }
        }
        for k in hits {
            if moved[k].refs.last() != Some(&(i + 1)) {
                moved[k].refs.push(i + 1);
            }
        }
        if pointers > 0 {
            if both { &mut see_both } else { &mut see }.push(i + 1);
        }
        let new = join("", &seg);
        if new != *l {
            was.insert(new.clone(), std::mem::replace(l, new));
        }
    }
    if let Some(m) = moved.last_mut() {
        (m.see, m.see_both) = (see, see_both);
    }
    was
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_behind_a_marker() {
        let chars = |t: &str| S(PStr::bytes(t.as_bytes()).upgraded());
        let text = |t: &str| S(crate::corelib::util::text(t.as_bytes()));
        for (t, is) in [
            ("a", true),
            ("-", true),
            ("", false),
            (" ", false),
            ("\t", false),
            ("\u{b}", false),
            ("\r", false),
            ("\u{1f}", true),
            ("\u{e9}t\u{e9}", true),
            ("\u{85}", false),
            ("\u{a0}", false),
            ("\u{2003}x", false),
            ("\u{1f600}", true),
        ] {
            let l = text(&format!("- {t}"));
            assert_eq!(solid(&l, 2), is, "{t:?}");
            // as the pattern itself says of the rest
            assert_eq!(l.rest(2).m(r"\A\S", ""), is, "{t:?}");
        }
        // bytes: neither 85 nor A0 is a blank there
        for c in [0x85, 0xa0, 0xe9] {
            let l = S(PStr::bytes(&[b'-', b' ', c]));
            assert_eq!(solid(&l, 2), l.rest(2).m(r"\A\S", ""), "{c:x}");
        }
        assert!(wide_marker(&chars(&format!(
            "{}-      x",
            "- ".repeat(300)
        ))));
        assert!(!wide_marker(&chars(&format!("{}x", "- ".repeat(300)))));
    }
}
