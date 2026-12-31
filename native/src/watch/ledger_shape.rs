//! watch/ledger_shape: the ledger half of a summary's shape (plugin/helper/lib/watch/shape.pm
//! `norm_entry`, `_ledger`, `uncarried`, `ledger_diff`): which U-, D- and X- lines of the chain's
//! previous summary a new one lost.
//!
//! This is the watcher's own reading of a line, in bytes, and not corelib::ledger's; only a copy's carried
//! lines are read with that one's `line_ids` (`uncarried`).

use super::io::space;
use super::shape::{DASHES, Times, any_stamp, chars, count, lines, trim};
use super::spec::{Lit, Re, Spec, lit};
use crate::corelib::idrange;
use crate::corelib::ledger::{self, Opts};
use crate::corelib::spec::rx;
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::rx::Hay;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// `$LIST_SEP`: between the ids of a list.
const LIST_SEP: &str = r"(?:\s|,|\/|&|\+|\b(?:and|or|to|through)\b|\xe2\x80\x93)";

/// `$RANGE`: idrange::re's grammar over bytes, one group (the kind).
fn range() -> String {
    idrange::RANGE
        .replace('…', r"\xe2\x80\xa6")
        .replace('–', r"\xe2\x80\x93")
}

static RANGE: Lit = Lit::new(|| lit("", &range()));
static RANGE_FIRST: Lit = Lit::new(|| lit("", &format!(r"\A(?:{})", range())));
static ID: Lit = Lit::new(|| lit("", r"\b([UDX])-([0-9]+)\b"));
static LIST_ID: Lit = Lit::new(|| lit("", &format!(r"{LIST_SEP}*([UDX])-([0-9]+)\b")));
static LEAD: Lit = Lit::new(|| {
    lit(
        "",
        &format!(
            r"\A(?:{LIST_SEP}*(?:{}|[UDX]-[0-9]+\b))+\s*(?::|\.|\)|{}|{}|-)?\s*",
            range(),
            DASHES.0,
            DASHES.1
        ),
    )
});
static ITEM_WORD: Lit = Lit::new(|| lit("i", r"\A(?:approval|ask|rejected|refuted)\b"));
static BECAUSE: Lit = Lit::new(|| lit("i", r"\bbecause\b"));
static QUOTED: Lit = Lit::new(|| lit("", r#""[^"]*"|\xe2\x80\x9c.*?\xe2\x80\x9d"#));
static POINTER: Lit = Lit::new(|| lit("i", r"\b(?:unchanged|full text in|see (?:the )?handoff)\b"));
static SUPERSEDED: Lit = Lit::new(|| lit("", r"\bSuperseded:"));
static ENTRY_ID: Lit = Lit::new(|| {
    lit(
        "",
        &format!(r"\A[UDX]-[0-9]+\b(?:\s*(?::|\.|\)|{}|-))?\s*", DASHES.0),
    )
});
static CARRIED: Lit = Lit::new(|| lit("", r"(?:\b([0-9a-f]{8}):)?\b([UDX])-0*([0-9]+)\b"));

/// `s/^\s*(?:[-*]\s+)?//`.
fn bare(line: &[u8]) -> &[u8] {
    let skip = |b: &[u8]| b.iter().take_while(|c| space(**c)).count();
    let t = &line[skip(line)..];
    match t {
        [b'-' | b'*', rest @ ..] if skip(rest) > 0 => &rest[skip(rest)..],
        _ => t,
    }
}

/// `/\A([UDX])-([0-9]+)\b/` with these kinds: the id as written.
fn led_by<'a>(t: &'a [u8], kinds: &[u8]) -> Option<&'a [u8]> {
    if !kinds.contains(t.first()?) || t.get(1) != Some(&b'-') {
        return None;
    }
    let end = 2 + t[2..].iter().take_while(|c| c.is_ascii_digit()).count();
    let word = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
    (end > 2 && !t.get(end).is_some_and(word)).then(|| &t[..end])
}

/// shape.pm `_pointer_line`: an id-led line that only says its text is elsewhere.
fn pointer_line(t: &[u8]) -> bool {
    let rest = LEAD.cut(t);
    if ITEM_WORD.is(&rest)
        || rest.starts_with(b"\"")
        || rest.starts_with(b"\xe2\x80\x9c")
        || BECAUSE.is(&rest)
    {
        return false;
    }
    POINTER.is(&QUOTED.cut_all(&rest))
}

/// The check stamps at an entry's end, with what is before them (norm_entry's loop).
fn trailing_stamp(t: &Times) -> Re {
    let stamp = any_stamp(t);
    let sep = format!(r"(?:\s|,|;|\xc2\xb7|{}|{}|-)*", DASHES.0, DASHES.1);
    let src = format!(
        r"{sep}(?:\[\s*(?i:verified)\s+{stamp}[^\]\n]{{0,40}}\]|\(\s*(?:(?i:checked)\s+|(?i:verified)\s+)?{stamp}\s*\)|(?i:checked|verified)\s+{stamp}|{stamp})\s*\z"
    );
    Re::new(src.as_bytes(), "").expect("parts that compile")
}

/// shape.pm `norm_entry`: an entry's text without its id, bullet and closing check stamps, in small
/// letters and single spaces.
pub struct Entries(Re);

impl Entries {
    pub fn of(t: &Times) -> Entries {
        Entries(trailing_stamp(t))
    }

    pub fn norm(&self, line: &[u8]) -> Vec<u8> {
        let mut t: Cow<[u8]> = ENTRY_ID.cut(bare(line));
        while let Some((from, _)) = self.0.find(&t).and_then(|g| g[0]) {
            // the match goes to the text's end
            t = t[..from].to_vec().into();
        }
        let mut out = Vec::with_capacity(t.len());
        for c in t.iter() {
            if !space(*c) {
                out.push(c.to_ascii_lowercase());
            } else if out.last() != Some(&b' ') {
                out.push(b' ');
            }
        }
        trim(&out).to_vec()
    }
}

/// shape.pm `_ledger`: the ids a summary holds, by how.
#[derive(Default)]
struct Ledger<'a> {
    entries: BTreeSet<Vec<u8>>,
    /// On a Superseded or fold line.
    named: BTreeSet<Vec<u8>>,
    /// In an entry line's id list or a merged clause's.
    carried: BTreeSet<Vec<u8>>,
    text: BTreeMap<Vec<u8>, Vec<u8>>,
    by_text: BTreeSet<Vec<u8>>,
    chars: usize,
    folded: usize,
    other: Vec<&'a [u8]>,
}

fn id_at(s: &[u8], g: &crate::rx::Groups, i: usize) -> Vec<u8> {
    let part = |i: usize| g[i].map_or(&b""[..], |(a, z)| &s[a..z]);
    util::join(&[part(i), b"-", part(i + 1)])
}

fn read<'a>(body: &'a [u8], fold: Option<&Re>, norm: &Entries) -> Ledger<'a> {
    let mut l = Ledger::default();
    for line in lines(body) {
        let t = bare(line);
        let is_fold = fold.is_some_and(|f| f.is(line));
        if is_fold || t.starts_with(b"Superseded:") || SUPERSEDED.is(line) {
            let s = PStr::bytes(&RANGE.cut_all(line));
            for g in ID.all(&Hay::new(&s)) {
                let new = l.named.insert(id_at(&s.b, &g, 1));
                l.folded += usize::from(is_fold && new);
            }
            continue;
        }
        if let Some(id) = led_by(t, b"UDX") {
            l.chars += chars(line) + 1;
            if pointer_line(t) {
                continue;
            }
            // a line led by a range defines none of its ids
            let ranged = RANGE_FIRST.is(t);
            if !ranged {
                l.entries.insert(id.to_vec());
            }
            for clause in clauses(&RANGE.cut_all(t)) {
                let h = Hay::new(&clause);
                let mut pos = 0;
                while let Some(g) = LIST_ID.at(&h, pos) {
                    match g[0] {
                        Some((from, to)) if from == pos => pos = to,
                        _ => break,
                    }
                    l.carried.insert(id_at(&clause.b, &g, 1));
                }
            }
            let text = if ranged { Vec::new() } else { norm.norm(line) };
            if !text.is_empty() {
                l.by_text.insert(text.clone());
                l.text.entry(id.to_vec()).or_insert(text);
            }
            continue;
        }
        if led_by(t, b"Q").is_some() {
            continue;
        }
        let o = trim(line);
        if !o.is_empty() {
            l.other.push(o);
        }
    }
    l
}

/// `split /;|\xc2\xb7|\|/`.
fn clauses(s: &[u8]) -> Vec<PStr> {
    let (mut out, mut from, mut i) = (Vec::new(), 0, 0);
    while i < s.len() {
        let n = match s[i] {
            b';' | b'|' => 1,
            0xc2 if s.get(i + 1) == Some(&0xb7) => 2,
            _ => {
                i += 1;
                continue;
            }
        };
        out.push(PStr::bytes(&s[from..i]));
        i += n;
        from = i;
    }
    out.push(PStr::bytes(&s[from..]));
    out
}

/// shape.pm `ledger_diff`'s answer. `lost`: U, D and X.
#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    /// None without a previous summary, and so for the next two and `overlap_pct`.
    pub lost: Option<[usize; 3]>,
    pub renumbered: usize,
    pub carried: usize,
    pub overlap_pct: usize,
    pub folded: usize,
    pub ledger_chars: usize,
    pub src: String,
}

impl Diff {
    pub fn value(&self) -> Val {
        let known = |n: usize| self.lost.map_or(Val::Null, |_| count(n));
        let lost = |i: usize| self.lost.map_or(Val::Null, |l| count(l[i]));
        jsonc::map(vec![
            ("lost_U", lost(0)),
            ("lost_D", lost(1)),
            ("lost_X", lost(2)),
            ("renumbered", known(self.renumbered)),
            ("carried", known(self.carried)),
            ("folded", count(self.folded)),
            ("ledger_chars", count(self.ledger_chars)),
            ("overlap_pct", known(self.overlap_pct)),
            ("ledger_src", jsonc::s(&self.src)),
        ])
    }
}

/// shape.pm `ledger_diff`: an old id is lost when the new ledger has neither the id nor an entry with
/// the same text.
pub fn ledger_diff(body: &[u8], prev: Option<&[u8]>, src: &str, spec: &Spec, t: &Times) -> Diff {
    let fold = spec.regex("fold_line_re");
    let norm = Entries::of(t);
    let cur = read(body, fold.as_ref(), &norm);
    let mut d = Diff {
        lost: None,
        renumbered: 0,
        carried: 0,
        overlap_pct: 0,
        folded: cur.folded,
        ledger_chars: cur.chars,
        src: "none".into(),
    };
    let Some(prev) = prev else { return d };
    let old = read(prev, fold.as_ref(), &norm);
    let mut lost = [0; 3];
    for id in &old.entries {
        if cur.entries.contains(id) || cur.named.contains(id) {
            continue;
        }
        if cur.carried.contains(id) {
            d.carried += 1;
        } else if old.text.get(id).is_some_and(|t| cur.by_text.contains(t)) {
            d.renumbered += 1;
        } else {
            lost[b"UDX".iter().position(|k| *k == id[0]).unwrap_or(0)] += 1;
        }
    }
    let before: BTreeSet<&[u8]> = old.other.into_iter().collect();
    let n = cur.other.len();
    let same = cur.other.iter().filter(|o| before.contains(**o)).count();
    d.lost = Some(lost);
    // whole numbers: int(100 * same / n + 0.5)
    d.overlap_pct = (200 * same + n).checked_div(2 * n).unwrap_or(0);
    d.src = src.into();
    d
}

/// shape.pm `uncarried`: a saved copy's body without the lines the helper carried into it, given its
/// `ledger_carried` note.
pub fn uncarried(body: &[u8], note: &[u8], spec: &Spec) -> Vec<u8> {
    let ids = match super::io::find(note, b"sha256") {
        Some(i) => &note[..i],
        None => note,
    };
    let ids = PStr::bytes(ids);
    let part = |g: &crate::rx::Groups, i: usize| g[i].map(|(a, z)| &ids.b[a..z]);
    let carried: BTreeSet<String> = CARRIED
        .all(&Hay::new(&ids))
        .iter()
        .map(|g| {
            let text = |i: usize| String::from_utf8_lossy(part(g, i).unwrap_or(b"")).into_owned();
            let sid = part(g, 1).map_or(String::new(), |_| text(1) + ":");
            format!("{sid}{}-{}", text(2), number(&text(3)))
        })
        .collect();
    if carried.is_empty() {
        return body.to_vec();
    }
    // read as the helper reads them: lines and patterns as characters
    let compiled = |v: Option<&Val>| {
        let v = match v {
            Some(Val::Arr(l)) => l.first(),
            v => v,
        };
        let src = util::text(&v.and_then(util::plain)?.b);
        if src.b.is_empty() {
            return None;
        }
        rx(&src).ok().map(Arc::new)
    };
    let opts = Opts {
        fold: compiled(spec.get("fold_line_re")),
        tag: compiled(spec.get("carry").and_then(|c| c.get("tag_re"))),
        ..Opts::default()
    };
    let ledger: Vec<&PStr> = match spec.get("section_ids") {
        Some(Val::Map(kv)) => kv
            .iter()
            .filter(|(_, v)| {
                util::plain(v).is_some_and(|v| {
                    util::is(&v, "main:user-constraints") || util::is(&v, "main:decisions")
                })
            })
            .map(|(k, _)| k)
            .collect(),
        _ => Vec::new(),
    };
    let mut inside = ledger.is_empty();
    let mut keep: Vec<&[u8]> = Vec::new();
    for line in body.split(|c| *c == b'\n') {
        let heading = line.starts_with(b"##") && line.get(2).is_some_and(|c| space(*c));
        if !ledger.is_empty() && heading {
            inside = ledger.iter().any(|h| line.starts_with(&h.b));
        } else if inside {
            let ids = ledger::line_ids(&util::text(line), &opts).ids;
            if ids.iter().any(|i| carried.contains(i)) {
                continue;
            }
        }
        keep.push(line);
    }
    keep.join(&b'\n')
}

/// `$digits + 0` as text, for digits without leading zeros.
fn number(digits: &str) -> String {
    let n = crate::lock::perl_numify(digits.as_bytes());
    match digits.parse::<u64>() {
        Ok(n) => n.to_string(),
        Err(_) => jsonc::fmt_nv(n),
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape;
    use super::*;
    use crate::testkit::repo_dir;

    fn spec() -> Spec {
        let raw = std::fs::read(repo_dir().join("plugin/assets/handoff-spec.json")).unwrap();
        Spec::of(super::super::io::decode(&raw).unwrap())
    }

    #[test]
    fn entries_are_compared_without_id_and_stamps() {
        let n = Entries::of(&shape::Times::of(&spec()));
        for l in [
            "- U-3: Keep  THE tests \u{2014} checked 2026-10-21 14:05 +0300",
            "D-12. keep the tests [verified 14:05 by hand] (10-21 14:05)",
            "* X-1 \u{2014} keep the tests; Checked 2026-10-21T14:05:01.5Z \u{b7} 14:05",
        ] {
            assert_eq!(n.norm(l.as_bytes()), b"keep the tests", "{l}");
        }
    }

    #[test]
    fn what_a_summary_lost() {
        let s = spec();
        let t = shape::Times::of(&s);
        let old =
            "- U-1: a\n- U-2: b\n- U-3: c\n- D-1: x because y\n- D-2: z\n- X-9: q\nplain\nother\n";
        let new = "- U-1: a2\n- U-7: B\n- D-1 to D-2: unchanged; see handoff\n- U-8, U-3: k\n plain\nnew\n";
        let d = ledger_diff(new.as_bytes(), Some(old.as_bytes()), "copy", &s, &t);
        assert_eq!(d.lost, Some([0, 2, 1]));
        assert_eq!((d.renumbered, d.carried, d.overlap_pct), (1, 1, 50));
        assert_eq!(ledger_diff(b"", None, "copy", &s, &t).src, "none");
    }
}
