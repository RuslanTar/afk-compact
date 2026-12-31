//! watch/shape: the shape of one summary (plugin/helper/lib/watch/shape.pm; its ledger half is
//! ledger_shape.rs). Text is read in memory; what leaves is counts, classes and ids.
//!
//! Texts are bytes. The spots where Perl goes on with `\G` are matches that must start where the last
//! one ended ([`Re::starts`]).

use super::files;
use super::heading;
use super::io::space;
use super::ledger_shape;
use super::spec::{Lit, Re, Spec, lit};
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::rx::Hay;
use std::collections::BTreeMap;

/// `@MAIN_ROLES`: the main sections' roles by their place in `sections_main`, used only when the spec
/// lists as many.
const MAIN_ROLES: [&str; 11] = [
    "resume_here",
    "user_constraints",
    "approvals",
    "decisions",
    "in_flight",
    "live_state",
    "open_questions",
    "location",
    "work_done",
    "evidence",
    "next_steps",
];
/// `%NONE_ROLES`, sorted.
const NONE_ROLES: [&str; 4] = [
    "in_flight",
    "live_state",
    "open_questions",
    "user_constraints",
];

/// A stamp, and its short forms from before, for a spec without the keys.
const TIME: &str = "[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}";
const LEGACY: &str = "(?:[0-9]{2}-[0-9]{2} )?[0-9]{2}:[0-9]{2}";
/// `$NEAR_RE`: a date and a time that are no whole stamp.
const NEAR: &str = "[0-9]{4}-[0-9]{2}-[0-9]{2}[ T][0-9]{2}:[0-9]{2}(?![0-9])";
/// The dashes as bytes, for the patterns below.
const EM: &str = r"\xe2\x80\x94";
const EN: &str = r"\xe2\x80\x93";

static NEAR_RE: Lit = Lit::new(|| lit("", NEAR));
static CLOCK: Lit = Lit::new(|| lit("i", r"(?<![0-9:.])[0-9]{1,2}(?::[0-9]{2}| ?[ap]\.?m\b)"));
static CHECKED: Lit = Lit::new(|| lit("", r"\bchecked "));
static VERIFIED: Lit = Lit::new(|| lit("", r"\[verified "));
static MARK: Lit = Lit::new(|| lit("", r"\[(?:verified|checked) "));
static ISO_HEAD: Lit = Lit::new(|| {
    lit(
        "",
        concat!(
            r"\b([0-9]{4}-[0-9]{2}-[0-9]{2})T([0-9]{2}:[0-9]{2})",
            r"(?::[0-9]{2}(?:\.[0-9]+)?)?([+-])([0-9]{2}):?([0-9]{2})\b"
        ),
    )
});
static CLOCK_WORD: Lit = Lit::new(|| lit("", r"\b([0-9]{2}:[0-9]{2})\b"));
static LONG: Lit = Lit::new(|| {
    lit(
        "",
        concat!(
            r"\A([0-9]{4})-([0-9]{2}-[0-9]{2})[ T]([0-9]{2}:[0-9]{2})(?![0-9])",
            r"(?::[0-9]{2}(?:\.[0-9]+)?)?(?: ?(Z|[+-][0-9]{2}:?[0-9]{2}(?![0-9])))?"
        ),
    )
});
static SHORT: Lit = Lit::new(|| {
    lit(
        "",
        concat!(
            r"\A(?:([0-9]{2}-[0-9]{2}) )?([0-9]{2}:[0-9]{2})(?![0-9])",
            r"(?: ?(Z|[+-][0-9]{2}:?[0-9]{2}(?![0-9])))?"
        ),
    )
});
static DAY: Lit = Lit::new(|| lit("", r"\A([0-9]{4})-([0-9]{2}-[0-9]{2})\z"));
static STAMP: Lit = Lit::new(|| {
    lit(
        "",
        r"\A([0-9]{4})-([0-9]{2}-[0-9]{2}) ([0-9]{2}:[0-9]{2}) ([+-][0-9]{4})\z",
    )
});
static STEP_FOR: Lit = Lit::new(|| lit("", &format!(r"\s+{EM}\s+for\s.*$")));
static PROPOSED: Lit = Lit::new(|| lit("", r"\s+\|\s*proposed\s*$"));
static DECISION: Lit = Lit::new(|| lit("", r"^\s*(?:[-*]\s+)?D-[0-9]+\b"));
static BECAUSE: Lit = Lit::new(|| lit("", r"\bbecause\b"));
static RECHECK: Lit = Lit::new(|| lit("", r"\bre-check\b"));

/// shape.pm `chars`: characters of UTF-8, bytes of anything else.
pub fn chars(b: &[u8]) -> usize {
    util::length(&util::text(b))
}

/// A count as a value.
pub(super) fn count(n: usize) -> Val {
    Val::Num(Num::Iv(i64::try_from(n).unwrap_or(i64::MAX)))
}

/// The lines Perl's `split /\n/` gives.
pub(super) fn lines(b: &[u8]) -> Vec<&[u8]> {
    util::split(b, b'\n')
}

pub(super) fn trim(b: &[u8]) -> &[u8] {
    let from = b.iter().take_while(|c| space(**c)).count();
    let end = b[from..].iter().rev().take_while(|c| space(**c)).count();
    &b[from..b.len() - end]
}

fn blank(b: &[u8]) -> bool {
    b.iter().all(|c| space(*c))
}

/// The stamp patterns of a spec (`time_res`), and what shape.pm builds of them.
pub struct Times {
    /// The sources of `time_re` and `time_legacy_re`, or the fallbacks'.
    pub full_src: String,
    pub legacy_src: String,
    full: Re,
    /// `$legacy(?![0-9])`, and the same after a word boundary.
    legacy_end: Re,
    legacy_word: Re,
    /// Either short form after a word boundary.
    any_word: Re,
}

impl Times {
    pub fn of(spec: &Spec) -> Times {
        let src = |k: &str, fallback: &str| {
            // a pattern that compiles as bytes is ASCII, or came as the UTF-8 it is written in
            let own = spec.source(k).and_then(|b| String::from_utf8(b).ok());
            own.unwrap_or_else(|| fallback.into())
        };
        let (full, legacy) = (src("time_re", TIME), src("time_legacy_re", LEGACY));
        let re = |s: String| Re::new(s.as_bytes(), "").expect("parts that compile");
        Times {
            full: re(full.clone()),
            legacy_end: re(format!("(?:{legacy})(?![0-9])")),
            legacy_word: re(format!(r"\b({legacy})(?![0-9])")),
            any_word: re(format!(r"\b(?:{NEAR}|{legacy})(?![0-9])")),
            full_src: full,
            legacy_src: legacy,
        }
    }
}

/// `$stamp` of norm_entry: any form of a stamp.
pub(super) fn any_stamp(t: &Times) -> String {
    format!(
        r"(?:(?:{})|{NEAR}(?::[0-9]{{2}}(?:\.[0-9]+)?)?(?:Z|[+-][0-9]{{2}}:?[0-9]{{2}})?|(?:{}))",
        t.full_src, t.legacy_src
    )
}

// ------------------------------------------------------------------ sections

/// A section of a summary.
pub struct Part<'a> {
    pub key: String,
    pub role: Option<&'static str>,
    pub lines: Vec<&'a [u8]>,
}

/// shape.pm `split_sections`: at the known headings, each a prefix of a `#` line; what comes before the
/// first is `preamble`, an unknown `##` heading `other`.
pub fn split_sections<'a>(
    body: &'a [u8],
    headings: &[Option<Vec<u8>>],
    roles: bool,
) -> Vec<Part<'a>> {
    let part = |key: String, role| Part {
        key,
        role,
        lines: Vec::new(),
    };
    let mut parts = vec![part("preamble".into(), None)];
    for line in lines(body) {
        if line.starts_with(b"#") {
            let hit = headings.iter().enumerate().find_map(|(i, h)| {
                let h = h.as_deref().filter(|h| !h.is_empty())?;
                line.starts_with(h).then_some((i, h))
            });
            if let Some((i, h)) = hit {
                let role = MAIN_ROLES.get(i).copied().filter(|_| roles);
                parts.push(part(heading::slug(&PStr::bytes(h)), role));
                continue;
            }
            if line.starts_with(b"##") {
                parts.push(part("other".into(), None));
                continue;
            }
        }
        parts.last_mut().expect("a part").lines.push(line);
    }
    parts
}

/// shape.pm `size_band`.
pub fn size_band(n: usize, is_main: bool) -> &'static str {
    match (is_main, n) {
        (true, ..6000) => "under-6K",
        (true, ..10_000) => "6-10K",
        (true, ..=12_000) => "10-12K",
        (true, _) => "over-12K",
        (false, ..2000) => "under-2K",
        (false, ..=4000) => "2-4K",
        (false, _) => "over-4K",
    }
}

// ------------------------------------------------------------------ check times

/// shape.pm `measured_stamps`: the stamps of a checkpoint's measured block, its header's first; one
/// `HH:MM` when it has no whole one.
pub fn measured_stamps(block: Option<&Val>, t: &Times) -> Vec<Vec<u8>> {
    let Some(block) = block.and_then(util::plain).filter(|b| !b.b.is_empty()) else {
        return Vec::new();
    };
    let b = &block.b[..];
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut add = |s: Vec<u8>| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    let head = b.split(|c| *c == b'\n').next().unwrap_or(b"");
    if let Some(s) = t.full.group(head, 0) {
        add(s.to_vec());
    } else if let Some(g) = ISO_HEAD.find(head) {
        let g = |i: usize| g[i].map_or(&b""[..], |(a, z)| &head[a..z]);
        add(util::join(&[g(1), b" ", g(2), b" ", g(3), g(4), g(5)]));
    }
    for (from, to) in t.full.all(&Hay::new(&block)).iter().filter_map(|g| g[0]) {
        add(b[from..to].to_vec());
    }
    if out.is_empty()
        && let Some(s) = CLOCK_WORD.group(b, 1)
    {
        out.push(s.to_vec());
    }
    out
}

/// shape.pm `printed_time`: the text starts with a time the helper printed in this session. A part the
/// text leaves out fits any; no date at all is the summary's `day`.
pub fn printed_time(t: &[u8], printed: &[Vec<u8>], day: Option<&[u8]>) -> bool {
    let groups = |re: &Re, s: &[u8], n: usize| -> Option<Vec<Option<Vec<u8>>>> {
        let g = re.find(s)?;
        Some(
            (1..=n)
                .map(|i| g[i].map(|(a, z)| s[a..z].to_vec()))
                .collect(),
        )
    };
    let (mut y, mut md, hm, z) = if let Some(g) = groups(&LONG, t, 4) {
        let [y, md, hm, z] = g.try_into().expect("four groups");
        (y, md, hm, z)
    } else if let Some(g) = groups(&SHORT, t, 3) {
        let [md, hm, z] = g.try_into().expect("three groups");
        (None, md, hm, z)
    } else {
        return false;
    };
    if md.is_none()
        && let Some(g) = day.and_then(|d| groups(&DAY, d, 2))
    {
        let [dy, dmd] = g.try_into().expect("two groups");
        (y, md) = (dy, dmd);
    }
    if md.is_none() {
        return false;
    }
    let z = z.map(|z| match &z[..] {
        b"Z" => b"+0000".to_vec(),
        z => z.iter().copied().filter(|c| *c != b':').collect(),
    });
    printed.iter().any(|p| {
        let Some(g) = groups(&STAMP, p, 4) else {
            return false;
        };
        g[2] == hm && g[1] == md && (y.is_none() || g[0] == y) && (z.is_none() || g[3] == z)
    })
}

/// How a summary's check times are judged: a measured block's stamps, what the helper printed in this
/// session, and the summary's day.
#[derive(Clone, Copy, Default)]
pub struct Known<'a> {
    pub measured: bool,
    pub stamps: &'a [Vec<u8>],
    pub printed: &'a [Vec<u8>],
    pub day: Option<&'a [u8]>,
}

/// shape.pm `fabricated`: how many `checked <time>` and `[verified <time>` tokens name a time that
/// neither the block nor the helper gave; a `[verified ` mark with no time in it does not count.
pub fn fabricated(body: &[u8], t: &Times, k: Known) -> usize {
    let text = PStr::bytes(body);
    let h = Hay::new(&text);
    let counts = |token: Option<&[u8]>, from: Option<usize>| {
        if k.measured && token.is_some_and(|t| k.stamps.iter().any(|s| s == t)) {
            return false;
        }
        !from.is_some_and(|f| {
            let end = body.len().min(f + 40);
            printed_time(&body[f.min(end)..end], k.printed, k.day)
        })
    };
    let mut n = 0;
    let mut pos = 0;
    while let Some((_, at)) = CHECKED.at(&h, pos).and_then(|g| g[0]) {
        let end = [&t.full, &NEAR_RE, &t.legacy_end]
            .into_iter()
            .find_map(|re| re.starts(&h, at));
        pos = end.unwrap_or(at);
        if let Some(end) = end {
            n += usize::from(counts(Some(&body[at..end]), Some(at)));
        }
    }
    pos = 0;
    while let Some((_, at)) = VERIFIED.at(&h, pos).and_then(|g| g[0]) {
        if let Some(end) = t.full.starts(&h, at) {
            n += usize::from(counts(Some(&body[at..end]), Some(at)));
            pos = end;
            continue;
        }
        let rest = &body[at..body.len().min(at + 40)];
        let o = rest.split(|c| matches!(c, b']' | b'\n')).next();
        let o = o.unwrap_or(b"");
        let token = t.legacy_word.group(o, 1);
        let from = t.any_word.find(o).and_then(|g| g[0]).map(|(f, _)| at + f);
        if from.is_none() && untimed(body, at) {
            pos = at;
            continue;
        }
        n += usize::from(counts(token, from));
        pos = at + o.len();
    }
    n
}

/// shape.pm `untimed_marks`: the marks in brackets that hold no time at all.
pub fn untimed_marks(body: &[u8]) -> usize {
    let text = PStr::bytes(body);
    let marks = MARK.all(&Hay::new(&text));
    let ends = marks.iter().filter_map(|g| g[0]);
    ends.filter(|(_, at)| untimed(body, *at)).count()
}

/// shape.pm `_untimed`: no time of day up to the mark's bracket or line end.
fn untimed(body: &[u8], at: usize) -> bool {
    let rest = &body[at..body.len().min(at + 2000)];
    let words = rest.split(|c| matches!(c, b']' | b'\n')).next();
    !CLOCK.is(words.unwrap_or(b""))
}

// ------------------------------------------------------------------ clutter, headings

/// shape.pm `clutter`: the bytes each class matches, and how often the classes named `tmp` do; None
/// for a spec without classes.
pub fn clutter(body: &[u8], spec: &Spec) -> Option<(Val, Val)> {
    let classes = spec.classes("clutter_classes");
    if classes.is_empty() {
        return None;
    }
    let text = PStr::bytes(body);
    let h = Hay::new(&text);
    let mut c: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    let mut tmp: Option<usize> = None;
    for (id, re) in classes {
        let (mut n, mut hits) = (0, 0);
        for (from, to) in re.all(&h).iter().filter_map(|g| g[0]) {
            if from == to {
                hits += 1;
                if hits > 10_000 {
                    break;
                }
            }
            n += to - from;
            hits += 1;
        }
        if id.to_ascii_lowercase().windows(3).any(|w| w == b"tmp") {
            *tmp.get_or_insert(0) += hits;
        }
        c.insert(id, n);
    }
    Some((counts(c), tmp.map_or(Val::Null, count)))
}

fn counts(c: BTreeMap<Vec<u8>, usize>) -> Val {
    let kv = c.into_iter().map(|(k, n)| (PStr::bytes(&k), count(n)));
    Val::Map(kv.collect())
}

/// shape.pm `arm_fp`: 12 hex digits for the ordered headings of three levels, numbers alike.
pub fn arm_fp(body: &[u8]) -> String {
    let heads: Vec<Vec<u8>> = lines(body)
        .into_iter()
        .filter(|l| {
            let n = l.iter().take_while(|c| **c == b'#').count();
            (1..=3).contains(&n) && l.get(n) == Some(&b' ')
        })
        .map(|l| {
            let mut out = Vec::with_capacity(l.len());
            for (i, c) in l.iter().enumerate() {
                if !c.is_ascii_digit() {
                    out.push(*c);
                } else if i == 0 || !l[i - 1].is_ascii_digit() {
                    out.push(b'N');
                }
            }
            out
        })
        .collect();
    files::sha256_hex(&heads.join(&b'\n'))[..12].to_string()
}

// ------------------------------------------------------------------ elements

/// `(?<![A-Za-z-])\Q$w\E(?![A-Za-z-])`.
fn has_word(line: &[u8], w: &[u8]) -> bool {
    let part = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_alphabetic() || *c == b'-');
    (0..=line.len().saturating_sub(w.len())).any(|i| {
        line[i..].starts_with(w)
            && !(i > 0 && part(line.get(i - 1)))
            && !part(line.get(i + w.len()))
    })
}

/// `/^\s*<lead>\s*(.*)$/` on one line: the text after it.
fn after<'a>(line: &'a [u8], lead: &[u8]) -> Option<&'a [u8]> {
    let from = |b: &'a [u8]| &b[b.iter().take_while(|c| space(**c)).count()..];
    from(line).strip_prefix(lead).map(from)
}

fn holds(text: &[u8], words: &[Option<Vec<u8>>]) -> bool {
    let mut l = words.iter().flatten().filter(|w| !w.is_empty());
    l.any(|w| super::io::find(text, w).is_some())
}

/// shape.pm `elements` of a main summary; None when no section has a role.
pub fn elements(parts: &[Part], spec: &Spec) -> Option<Val> {
    let mut by: BTreeMap<&str, &Part> = BTreeMap::new();
    for p in parts {
        if let Some(r) = p.role {
            by.entry(r).or_insert(p);
        }
    }
    if by.is_empty() {
        return None;
    }
    let nonblank = |role: &str| -> Vec<&[u8]> {
        let l = by.get(role).map_or(&[][..], |p| &p.lines);
        l.iter().copied().filter(|l| !blank(l)).collect()
    };
    let mut e: Vec<(&str, Val)> = Vec::new();
    let resume = nonblank("resume_here");
    e.push(("resume_here_lines", count(resume.len())));
    e.push((
        "resume_here_le5",
        Val::Bool((1..=5).contains(&resume.len())),
    ));

    let words = spec.list("status_words");
    if !words.is_empty() {
        let title = parts[0].lines.iter().find(|l| l.starts_with(b"# "));
        let ok = title.is_some_and(|t| words.iter().flatten().any(|w| has_word(t, w)));
        e.push(("status_word_ok", Val::Bool(ok)));
    }

    let step1 = resume.iter().find_map(|l| after(l, b"Step 1:"));
    e.push(("step1_present", Val::Bool(step1.is_some())));
    if let Some(s) = step1 {
        let cmd = STEP_FOR.cut(s);
        let cmd = PROPOSED.cut(&cmd);
        let cmd = trim(&cmd);
        let next = nonblank("next_steps");
        let first = next.iter().find_map(|l| after(l, b"1."));
        let same = !cmd.is_empty() && first.is_some_and(|f| f.starts_with(cmd));
        e.push(("step1_matches_next", Val::Bool(same)));
    }

    let none = spec.list("none_forms_compaction");
    let missing = NONE_ROLES.iter().filter(|r| nonblank(r).is_empty()).count();
    e.push(("none_sections_missing", count(missing)));
    if !none.is_empty() {
        let used = NONE_ROLES.iter().filter_map(|r| by.get(r));
        let used = used.filter(|p| holds(&p.lines.join(&b'\n'), &none)).count();
        e.push(("none_forms_used", count(used)));
    }

    // a literal the spec lacks leaves its element null
    let row = spec.regex("inflight_compact_row_re");
    let more = spec.regex("more_compaction_re");
    let max = spec.get("inflight_max_rows").and_then(util::plain);
    let max = max.filter(|m| !m.b.is_empty() && m.b.iter().all(u8::is_ascii_digit));
    let max = max.map(|m| crate::lock::perl_numify(&m.b));
    let flight = nonblank("in_flight");
    let hits = |re: &Re| flight.iter().filter(|l| re.is(l)).count();
    let rows = row.as_ref().map(hits);
    e.push(("inflight_rows", rows.map_or(Val::Null, count)));
    let over = rows.zip(max).map(|(n, max)| Val::Bool(n as f64 > max));
    e.push(("inflight_over_8", over.unwrap_or(Val::Null)));
    let more = more.as_ref().map(|re| Val::Bool(hits(re) > 0));
    e.push(("inflight_more_marker", more.unwrap_or(Val::Null)));

    let bare = |l: &&&[u8]| DECISION.is(l) && !BECAUSE.is(l);
    let n = nonblank("decisions").iter().filter(bare).count();
    e.push(("decisions_without_because", count(n)));
    let unchecked = |l: &&&[u8]| !holds(l, &none) && !RECHECK.is(l);
    let n = nonblank("live_state").iter().filter(unchecked).count();
    e.push(("live_rows_without_recheck", count(n)));
    Some(jsonc::map(e))
}

// ------------------------------------------------------------------ all of them

/// What `metrics` reads.
#[derive(Clone, Copy)]
pub struct Input<'a> {
    pub body: &'a [u8],
    pub spec: &'a Spec,
    pub times: &'a Times,
    pub is_main: bool,
    pub known: Known<'a>,
    /// The chain's previous summary and where it comes from.
    pub prev: Option<&'a [u8]>,
    pub prev_src: &'a str,
}

/// shape.pm `metrics`' answer.
#[derive(Clone, Debug)]
pub struct Metrics {
    pub summary_chars: usize,
    pub size_band: &'static str,
    pub section_chars: Val,
    pub elements: Val,
    pub fabricated: usize,
    pub untimed: usize,
    pub ledger: Val,
    pub clutter: Val,
    pub tmp_paths: Val,
}

/// shape.pm `metrics`.
pub fn metrics(a: &Input) -> Metrics {
    let main = a.spec.list("sections_main");
    let headings = if a.is_main {
        main
    } else {
        a.spec.list("sections_subagent")
    };
    let roles = a.is_main && headings.len() == MAIN_ROLES.len();
    let parts = split_sections(a.body, &headings, roles);
    let mut sec: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    for p in &parts {
        let n: usize = p.lines.iter().map(|l| chars(l) + 1).sum();
        *sec.entry(p.key.clone().into_bytes()).or_default() += n;
    }
    let total = chars(a.body);
    let (clutter, tmp_paths) = clutter(a.body, a.spec).unwrap_or((Val::Null, Val::Null));
    let elements = roles.then(|| elements(&parts, a.spec)).flatten();
    Metrics {
        summary_chars: total,
        size_band: size_band(total, a.is_main),
        section_chars: if headings.is_empty() {
            Val::Null
        } else {
            counts(sec)
        },
        elements: elements.unwrap_or(Val::Null),
        fabricated: fabricated(a.body, a.times, a.known),
        untimed: untimed_marks(a.body),
        ledger: ledger_shape::ledger_diff(a.body, a.prev, a.prev_src, a.spec, a.times).value(),
        clutter,
        tmp_paths,
    }
}

/// The dashes, for ledger_shape.
pub(super) const DASHES: (&str, &str) = (EM, EN);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands() {
        let of = |main| [0, 2000, 4001, 6000, 10_000, 12_001].map(|n| size_band(n, main));
        let main = [
            "under-6K", "under-6K", "under-6K", "6-10K", "10-12K", "over-12K",
        ];
        assert_eq!(of(true), main);
        let sub = [
            "under-2K", "2-4K", "over-4K", "over-4K", "over-4K", "over-4K",
        ];
        assert_eq!(of(false), sub);
    }

    #[test]
    fn a_printed_time_may_leave_parts_out() {
        let p = [b"2026-10-21 14:05 +0300".to_vec()];
        let on = |t: &str, day: &str| printed_time(t.as_bytes(), &p, Some(day.as_bytes()));
        for t in [
            "2026-10-21T14:05:09+03:00]",
            "10-21 14:05",
            "14:05 +0300",
            "14:05",
        ] {
            assert!(on(t, "2026-10-21"), "{t}");
        }
        for t in ["2025-10-21 14:05", "14:05Z", "14:051", "x"] {
            assert!(!on(t, "2026-10-21"), "{t}");
        }
        assert!(!on("14:05", "2026-10-22"));
    }
}
