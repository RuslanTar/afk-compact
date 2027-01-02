//! lint: the publish lint (plugin/helper/lib/skills/lint.pm `lint`). It flags and never edits; fix.rs writes
//! the mechanical ones into a copy. The headings, the marker grammar, the time and id patterns, the carry tag
//! and the classes come from the spec: a key it lacks ends the lint with `spec-missing <key>`.
//!
//! A pattern that cannot be run ends the lint with an error: publish then writes nothing.

pub mod fix;
pub mod ids;
pub mod items;

use super::approvals::Asked;
use super::approvals::carry::Chain;
use super::approvals::lint::{Checked, Given, lint as approvals};
use super::approvals::moved::{line_no, opens};
use super::cli::End;
use super::export;
use super::perl::{Re, S, fmt, join, re, s, take_failure};
use super::spec::{get, lint_id, regex_at};
use super::spec_read::{marker_re, sentinel_re};
use super::spec_texts::{self as texts, Head};
use super::{core_calls, jobs};
use crate::corelib::ledger::Diff;
use crate::corelib::rc::RunCtx;
use crate::corelib::repomode::Mode;
use crate::corelib::{spelled, util};
use crate::jsonc::{PStr, Val};
use crate::secrets::Hit;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

pub use super::approvals::moved::Item;

/// carried_as: a line publish rewrote, and the draft line or lines it was.
pub type Known = HashMap<S, Vec<S>>;

/// lint::_draft_texts.
pub fn known<'a>(l: &'a Known, line: &S) -> &'a [S] {
    l.get(line).map_or(&[], |d| &d[..])
}

/// What the lint reads (lint.pm `%in`).
pub struct In<'a> {
    pub body: &'a S,
    /// The recipes and the stage's own ledger.md and inflight.md, by file name.
    pub recipes: &'a BTreeMap<S, S>,
    pub extra: &'a BTreeMap<S, S>,
    /// The text of the carry base, its kind, and that of the own chain's file beside a foreign base.
    pub previous: Option<&'a S>,
    pub foreign: bool,
    pub own_previous: Option<&'a S>,
    /// The mode's record and the export's place, in repo mode.
    pub repo: Option<(&'a Mode, &'a export::Plan)>,
    pub jobs: &'a HashMap<S, Val>,
    pub times: &'a BTreeSet<S>,
    pub evidence: &'a [Val],
    pub bucket: &'a PStr,
    pub brand: &'a S,
    pub acuity_floor: Option<&'a S>,
    pub queue_off: bool,
    pub chain: &'a [Chain],
    pub transcript: Option<&'a PStr>,
    pub sid: &'a PStr,
    pub floor: Option<Option<f64>>,
    pub context_only: bool,
    pub ledger_base: Option<&'a S>,
    pub known: &'a Known,
    pub cwd: &'a PStr,
    /// What the call asked git before, for the approvals.
    pub git: &'a Rc<Asked>,
}

/// The lint's answer.
#[derive(Clone, Debug)]
pub struct Found {
    pub blocking: Vec<Item>,
    pub advisory: Vec<Item>,
    /// The rating Resume here gives.
    pub acuity: Option<S>,
    pub approvals: Checked,
    pub ledger: Diff,
}

/// The most line numbers `ADVISORY secret-warn` names.
const WARN_LINES: usize = 10;

/// Where a path that does not last starts: only at the start of a path.
const EPHEMERAL: [&str; 5] = [
    r#"(?<![\w.\/~-])/private/tmp/[^\s`'"<>()\[\],;]+"#,
    r#"(?<![\w.\/~-])/tmp/[^\s`'"<>()\[\],;]+"#,
    r#"(?<![\w.\/~-])/private/var/folders/[^\s`'"<>()\[\],;]+"#,
    r#"(?<![\w.\/~-])/var/folders/[^\s`'"<>()\[\],;]+"#,
    r#"(?<![\w/])tasks/[^\s`'"<>()\[\],;]+\.output\b"#,
];

/// A main section of the draft.
struct Section {
    /// Its place in the spec's list.
    idx: Option<usize>,
    line: usize,
    body: Vec<(usize, S)>,
    /// Its `### ` headings: the place among the location's, and the line.
    subs: Vec<(Option<usize>, usize)>,
}

impl Section {
    fn full(&self) -> usize {
        self.body.iter().filter(|(_, l)| l.m(r"\S", "")).count()
    }
}

/// The findings while they are gathered.
#[derive(Default)]
struct Out {
    block: Vec<Item>,
    adv: Vec<Item>,
}

impl Out {
    fn block(&mut self, rule: &'static str, at: S) {
        self.block.push((rule, at));
    }

    fn line(&mut self, rule: &'static str, i: usize) {
        self.block.push((rule, line_no(i + 1)));
    }

    fn adv(&mut self, rule: &'static str, at: S) {
        self.adv.push((rule, at));
    }
}

/// One text a rule of its own reads on: the draft with what every check shares.
struct Draft<'a> {
    a: &'a In<'a>,
    lines: Vec<S>,
    mains: Vec<Head>,
    secs: Vec<Section>,
    tag: Option<Rc<Re>>,
}

impl Draft<'_> {
    /// The first section with this place in the spec's list.
    fn sec(&self, idx: usize) -> Option<&Section> {
        self.secs.iter().find(|s| s.idx == Some(idx))
    }

    /// The section whose name starts so.
    fn named(&self, p: &'static str) -> Option<&Section> {
        self.sec(self.mains.iter().position(|m| m.name.m(p, ""))?)
    }

    fn by_name(&self, name: &S) -> Option<&Section> {
        self.sec(self.mains.iter().position(|m| m.name == *name)?)
    }
}

/// skills::lint::lint.
pub fn lint(rc: &mut RunCtx, a: &In) -> Result<Found, End> {
    take_failure();
    let r = checks(rc, a);
    match take_failure() {
        // no pattern that did not run says a draft is clean
        Some(e) => Err(End::die(&format!("a lint pattern did not run: {e}"))),
        None => r,
    }
}

fn checks(rc: &mut RunCtx, a: &In) -> Result<Found, End> {
    let need = [
        "time_re",
        "claim_tags.verified_re",
        "carry.tag_re",
        "carry.foreign_approval_note",
        "lint_ids",
        "private_path_classes",
    ];
    if let Some(k) = texts::missing(rc.spec.as_ref().ok(), &need) {
        return Err(End::die(&format!("spec-missing {k}")));
    }
    let doc = rc.spec.as_ref().ok();
    let lines = a.body.split_all("\\n", "");
    let mains = texts::mains(doc);
    let tag = regex_at(doc, "carry.tag_re");
    let note = get(doc, "carry.foreign_approval_note")
        .and_then(util::plain)
        .map(S)
        .unwrap_or_default();
    let mut out = Out::default();
    let locs = texts::locations(doc);
    let title = title_first(&lines);
    let secs = sections(&lines, &mains, &locs);
    let d = Draft {
        a,
        lines,
        mains,
        secs,
        tag,
    };
    // the lines carried byte for byte from the base or the own chain's file
    let both: Vec<&S> = [a.previous, a.own_previous].into_iter().flatten().collect();
    let mut before: HashSet<S> = join("\n", both.iter().copied())
        .lines()
        .into_iter()
        .collect();
    // a line publish rewrote whose draft text was carried is carried still
    let more: Vec<S> = a
        .known
        .iter()
        .filter(|(_, d)| !d.is_empty() && d.iter().all(|x| before.contains(x)))
        .map(|(l, _)| l.clone())
        .collect();
    before.extend(more);
    headings(&d, doc, title, &mut out);
    meta(&d, doc, &mut out);
    steps(&d, doc, &mut out);
    paths(&d, &mut out);
    live(&d, &mut out);
    times(&d, doc, &before, &mut out);
    provenance(&d, &note, &mut out);
    let approvals = approvals(
        rc,
        &d.lines,
        &Given {
            before: &before,
            note,
            chain: a.chain,
            transcript: a.transcript,
            sid: a.sid,
            floor: a.floor,
            context_only: a.context_only,
            cwd: a.cwd,
            git: a.git,
        },
    );
    out.block.extend(approvals.blocking.iter().cloned());
    out.adv.extend(approvals.advisory.iter().cloned());
    let none = PStr::ascii("");
    let base = a.ledger_base.map_or(&none, |b| &b.0);
    let ledger = core_calls::ledger_check(rc, base, &a.body.0);
    for (id, n) in &ledger.reused {
        out.block("ledger-id-reuse", s(&format!("line {n} {id}")));
    }
    for (id, n) in &ledger.changed {
        out.adv("ledger-changed", s(&format!("line {n} {id}")));
    }
    if !ledger.ids.is_empty() {
        out.adv("ledger-carried", s(&ledger.ids.join(", ")));
    }
    // the carried lines reach the written file and its export, so they pass the path and secret checks too
    let carried: Vec<(S, S)> = ledger
        .carry
        .iter()
        .map(|(l, ..)| {
            // the last carried line of that text names it
            let ids = ledger.carry.iter().rev().find(|c| util::eq(&c.0, l));
            let id = ids.and_then(|c| c.2.first()).map_or("line", String::as_str);
            (s(&format!("carried {id}")), S(l.clone()))
        })
        .collect();
    let doc = rc.spec.as_ref().ok();
    private_paths(&d, doc, &carried, &mut out);
    ranges(&d, doc, &mut out);
    recipes(a, &mut out);
    queue(&d, doc, &mut out);
    let warned = secret_scan(rc, a, &carried, &mut out)?;
    let doc = rc.spec.as_ref().ok();
    sizes(&d, doc, &mut out);
    let acuity = acuity(&d, doc, &mut out);
    clutter(&d, doc, &mut out);
    if let Some(w) = warned {
        out.adv("secret-warn", w);
    }
    mismatches(a, &mut out);
    overlap(&d, doc, &mut out);
    for (kind, l) in [("blocking", &out.block), ("advisory", &out.adv)] {
        if let Some((id, _)) = l.iter().find(|(id, _)| !lint_id(doc, kind, id)) {
            return Err(End::die(&format!(
                "lint id {id} not in the spec's lint_ids"
            )));
        }
    }
    Ok(Found {
        blocking: out.block,
        advisory: out.adv,
        acuity,
        approvals,
        ledger,
    })
}

// ------------------------------------------------------------------ the sections

/// Whether the draft's first line with content is a `# ` title.
fn title_first(lines: &[S]) -> bool {
    let first = lines.iter().find(|l| l.m(r"\S", ""));
    first.is_some_and(|l| l.m(r"\A#\s+\S", ""))
}

fn sections(lines: &[S], mains: &[Head], locs: &[S]) -> Vec<Section> {
    let mut secs: Vec<Section> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if l.m(r"\A#\s+\S", "") {
            continue;
        }
        let line = i + 1;
        if opens(l) {
            secs.push(Section {
                idx: mains.iter().position(|m| l.index(&m.literal) == Some(0)),
                line,
                body: Vec::new(),
                subs: Vec::new(),
            });
            continue;
        }
        let Some(cur) = secs.last_mut() else { continue };
        if l.m(r"\A###\s", "") {
            let at = locs.iter().position(|x| l.index(x) == Some(0));
            cur.subs.push((at, line));
        }
        cur.body.push((line, l.clone()));
    }
    secs
}

/// Headings missing, renamed or out of order, and a heading that tells of an update.
fn headings(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, title: bool, out: &mut Out) {
    if !title {
        out.block("headings", s("title"));
    }
    // the section that holds the location's subsections
    let loc = d.secs.iter().find(|x| x.subs.iter().any(|s| s.0.is_some()));
    let loc = loc.and_then(|x| x.idx);
    let mut last: Option<usize> = None;
    for x in &d.secs {
        match x.idx {
            Some(i) if last.is_none_or(|l| i > l) => last = Some(i),
            _ => out.line("headings", x.line - 1),
        }
    }
    let forms = texts::none_forms(doc);
    let n = d.mains.len();
    for (i, m) in d.mains.iter().enumerate() {
        let required = i == 0 || i + 1 == n || loc == Some(i) || forms.contains_key(&m.name);
        if required && d.by_name(&m.name).is_none() {
            out.block("headings", fmt("missing {}", &[&m.name]));
        }
    }
    for x in &d.secs {
        let here = x.idx.is_some() && x.idx == loc;
        let mut last: Option<usize> = None;
        for &(at, line) in &x.subs {
            match at {
                None if !here => {}
                Some(i) if here && last.is_none_or(|l| i > l) => last = Some(i),
                _ => out.line("headings", line - 1),
            }
        }
    }
    for (i, l) in d.lines.iter().enumerate() {
        if l.m(r"\A#+\s.*(?:\bUPDATE\b|\baddend(?:um|a)\b)", "i") {
            out.line("update-heading", i);
        }
    }
}

/// Frontmatter, a marker or a closing line in the draft.
fn meta(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, out: &mut Out) {
    let (mre, sre) = (marker_re(doc), sentinel_re(doc));
    let b = d.a.brand;
    let own = [fmt("\u{27ea}{} v1 ", &[b]), fmt("\u{27ea}/{} n=", &[b])];
    for (i, l) in d.lines.iter().enumerate() {
        let hit = i == 0 && l.m(r"\A---\s*\z", "")
            || mre.as_ref().is_some_and(|r| l.m(r, ""))
            || sre.as_ref().is_some_and(|r| l.m(r, ""))
            || !b.is_empty() && own.iter().any(|o| l.has(o));
        if hit {
            out.line("meta-in-draft", i);
        }
    }
}

/// Resume here: 5 lines at most, its Step 1 is Next steps item 1; a section with a none-form has content.
fn steps(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, out: &mut Out) {
    let first = d.sec(0);
    let last = d.mains.last().and_then(|m| d.by_name(&m.name));
    if let Some(r) = first.filter(|r| r.full() > 5) {
        out.line("resume-lines", r.line - 1);
    }
    if let (Some(r), Some(n)) = (first, last) {
        let one = |x: &Section, p: &'static str| {
            let mut l = x.body.iter();
            l.find_map(|(_, l)| l.cap(p, "").map(|c| c.s(1)))
        };
        let s1 = one(r, r"\A\s*Step 1:\s*(.*)\z");
        let n1 = one(n, r"\A\s*1\.\s+(.*)\z");
        if !items::step1_same(s1.as_ref(), n1.as_ref()) {
            out.line("step1-mismatch", r.line - 1);
        }
    }
    for name in texts::none_forms(doc).into_keys() {
        if d.by_name(&name).is_some_and(|x| x.full() == 0) {
            out.block("none-form", name);
        }
    }
}

// ------------------------------------------------------------------ paths and times

/// lint::_test_exempt: the test seam's folder does not count as ephemeral.
fn test_exempt(p: &S) -> bool {
    let Some(x) = crate::seams::get("STORE_TEST_EPHEMERAL_EXEMPT") else {
        return false;
    };
    let x = S::text(&crate::plat::fs::os_text(&x));
    let whole = x.m(r"\A/[^/]", "") || cfg!(windows) && crate::corelib::util::is_abs(&x.0.b);
    if !whole || x.m(r"(?:\A|/)\.\.?(?:/|\z)", "") {
        return false;
    }
    let short = |p: &S| {
        p.with(r"\A/private(?=/(?:tmp|var)/)", "", "")
            .with(r"/+\z", "", "")
    };
    let (x, p) = (short(&x), short(p));
    p == x || p.index(&fmt("{}/", &[&x])) == Some(0)
}

fn found_paths(l: &S) -> Vec<S> {
    let one = |p: &&'static str| {
        let l = l.all(*p, "");
        l.iter()
            .map(|c| c.s(0).with(r"[.:]+\z", "", ""))
            .collect::<Vec<_>>()
    };
    EPHEMERAL.iter().flat_map(one).collect()
}

/// A path that does not last needs a durable copy or a Volatile: line.
fn paths(d: &Draft, out: &mut Out) {
    let mut covered: Vec<S> = Vec::new();
    for r in d.a.evidence {
        let status = util::plain_at(r, "status").map(S).unwrap_or_default();
        if status.m(r"\A(copied|dup|redacted|ref-only)\z", "") {
            let l = ["src", "origin"].into_iter();
            covered.extend(l.filter_map(|k| util::plain_at(r, k)).map(S));
        }
    }
    let under = |a: &S, b: &S| a.index(&fmt("{}/", &[b])) == Some(0);
    let is_covered = |p: &S| covered.iter().any(|c| c == p || under(c, p) || under(p, c));
    let mut volatile: HashSet<S> = HashSet::new();
    for l in &d.lines {
        if let Some(c) = l.cap(r"\A\s*[-*]?\s*Volatile:\s*(.*)\z", "") {
            volatile.extend(found_paths(&c.s(1)));
        }
    }
    let mut seen: HashSet<S> = HashSet::new();
    for (i, l) in d.lines.iter().enumerate() {
        if l.m(r"\A\s*[-*]?\s*Volatile:", "") {
            continue;
        }
        for p in found_paths(l) {
            if seen.insert(p.clone())
                && !volatile.contains(&p)
                && !is_covered(&p)
                && !test_exempt(&p)
            {
                out.line("ephemeral-path", i);
            }
        }
    }
}

/// Each row of the Live state table says as of when.
fn live(d: &Draft, out: &mut Out) {
    let Some(x) = d.named(r"\ALive state") else {
        return;
    };
    let rows = x
        .body
        .iter()
        .filter(|(_, l)| l.m(r"\A\s*\|", "") && !l.m(r"\A\s*\|\s*:?-{2,}", ""));
    for (n, l) in rows.skip(1) {
        let cells = l.fields(b'|');
        if !cells.get(2).is_some_and(|c| c.m(r"\S", "")) {
            out.line("live-asof", n - 1);
        }
    }
}

/// lint::_foreign_carried: the tagged ledger lines that are the foreign base's; their stamps are its own.
fn foreign_lines(d: &Draft) -> HashSet<usize> {
    let mut out = HashSet::new();
    let (Some(prev), Some(tag)) = (d.a.previous.filter(|_| d.a.foreign), &d.tag) else {
        return out;
    };
    let base: HashSet<S> = contents(d, prev);
    let on = |l: &S| l.m(tag, "") && ids::content(l, Some(tag)).is_some_and(|c| base.contains(&c));
    for (i, l) in d.lines.iter().enumerate().filter(|(_, l)| l.m(tag, "")) {
        let k = known(d.a.known, l);
        if if k.is_empty() {
            on(l)
        } else {
            k.iter().all(on)
        } {
            out.insert(i);
        }
    }
    out
}

fn contents(d: &Draft, t: &S) -> HashSet<S> {
    let l = t.lines();
    l.iter()
        .filter_map(|l| ids::content(l, d.tag.as_ref()))
        .collect()
}

/// The `checked` and `[verified` times are whole stamps that the helper printed.
fn times(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, before: &HashSet<S>, out: &mut Out) {
    let theirs = foreign_lines(d);
    let time = regex_at(doc, "time_re");
    let verified = regex_at(doc, "claim_tags.verified_re");
    let one = time.as_ref().map(|t| re("({})", "", &[&t.qr()]));
    let checked = time
        .as_ref()
        .map(|t| re(r"\bchecked[ \t]+({})(?![0-9])", "", &[&t.qr()]));
    let whole = time.as_ref().map(|t| re(r"\A{}(?![0-9])", "", &[&t.qr()]));
    let own = |i: &usize, l: &S| !before.contains(l) && !theirs.contains(i);
    for (i, l) in d.lines.iter().enumerate().filter(|(i, l)| own(i, l)) {
        let mut t = checked.as_ref().map_or(Vec::new(), |c| l.firsts(c, ""));
        if let (Some(v), Some(one)) = (&verified, &one) {
            for c in l.all(v, "") {
                t.extend(c.s(0).cap(one, "").map(|c| c.s(1)));
            }
        }
        for _ in t.iter().filter(|t| !d.a.times.contains(t)) {
            out.line("unprinted-time", i);
        }
    }
    for (i, l) in d.lines.iter().enumerate().filter(|(i, l)| own(i, l)) {
        let short = l.all(r"(?:\bchecked|\[verified)[ \t]+", "").iter().any(|c| {
            let at = l.rest(c.end());
            !whole.as_ref().is_some_and(|w| at.m(w, ""))
                && at.m(r"\A(?:[0-9]{4}-[0-9]{2}-[0-9]{2}[ T])?(?:[0-9]{2}-[0-9]{2} )?[0-9]{1,2}:[0-9]{2}(?![0-9])", "")
        });
        if short {
            out.line("time-format", i);
        }
    }
}

/// With a foreign base its ledger lines carry a `[from ...]` tag, and a tagged approval is context only.
fn provenance(d: &Draft, note: &S, out: &mut Out) {
    if let Some(prev) = d.a.previous.filter(|_| d.a.foreign) {
        let theirs = contents(d, prev);
        let own = d.a.own_previous.map(|o| contents(d, o)).unwrap_or_default();
        for (i, l) in d.lines.iter().enumerate() {
            if d.tag.as_ref().is_some_and(|t| l.m(t, "")) {
                continue;
            }
            let mut all = std::iter::once(l).chain(known(d.a.known, l));
            if all.any(|x| {
                let c = ids::content(x, d.tag.as_ref());
                c.is_some_and(|c| theirs.contains(&c) && !own.contains(&c))
            }) {
                out.line("carry-provenance", i);
            }
        }
    }
    if let Some(tag) = &d.tag {
        for (i, l) in d.lines.iter().enumerate() {
            if l.m(tag, "")
                && l.m(r"\bU-[0-9]+:\s*approval\b", "")
                && (!l.has(note) || l.m(r"\bnot yet used\b|\bused\b", ""))
            {
                out.line("carry-approval", i);
            }
        }
    }
}

/// Repo mode: a path of this machine left in the text the export would write.
fn private_paths(
    d: &Draft,
    doc: Option<&crate::corelib::spec::Spec>,
    carried: &[(S, S)],
    out: &mut Out,
) {
    let Some((m, plan)) = d.a.repo else { return };
    let classes = texts::private_paths(doc);
    let ids = |l: &S| {
        let l: Vec<S> = classes
            .iter()
            .filter(|(_, r)| l.m(r, ""))
            .map(|(id, _)| id.clone())
            .collect();
        (!l.is_empty()).then(|| join(",", &l))
    };
    let text = export::body(d.a.body, m, plan).split_all("\\n", "");
    for (i, l) in text.iter().enumerate() {
        if let Some(ids) = ids(l) {
            out.block("private-path", fmt("{} {}", &[&line_no(i + 1), &ids]));
        }
    }
    for (name, l) in carried {
        if let Some(ids) = ids(&export::body(l, m, plan)) {
            out.block("private-path", fmt("{} {}", &[name, &ids]));
        }
    }
}

// ------------------------------------------------------------------ the ledger's ids, the recipes

/// An id range that hides a ledger id (lint.pm says which ranges those are).
fn ranges(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, out: &mut Out) {
    let Some(range) = texts::id_range(doc) else {
        return;
    };
    let file = |n: &str| d.a.extra.get(&s(n));
    let all = [
        Some(d.a.body),
        d.a.previous,
        d.a.own_previous,
        file("ledger.md"),
        file("inflight.md"),
    ];
    let chain = ids::defined(&join("\n", all.into_iter().flatten()));
    let alone = ids::alone(d.a.body, &range);
    let lead = ids::lead(&range);
    for (i, l) in d.lines.iter().enumerate() {
        let found = l.all(&range, "");
        if found.is_empty() {
            continue;
        }
        let end = l.cap(&lead, "").map(|c| c.end());
        let shaped = end.is_some_and(|e| l.rest(e).m(r"\A\s*(?:[:|\x{b7}]|\z)", ""));
        let pointer = l.m(r"\b(?:ledger|inflight)\.md\b|;\s*full text in\b", "");
        let hit = found.iter().any(|c| {
            let Some(ids) = ids::covers(&c.s(0)) else {
                return true;
            };
            let hidden: Vec<&ids::Id> = ids.iter().filter(|x| !alone.contains(x)).collect();
            let leads = end.is_some_and(|e| c.start() < e);
            pointer
                || hidden.iter().any(|x| chain.contains(x))
                || leads && !hidden.is_empty() && (shaped || ids.iter().any(|x| chain.contains(x)))
        });
        if hit {
            out.line("id-range", i);
        }
    }
}

fn recipes(a: &In, out: &mut Out) {
    let durable: HashSet<S> = a
        .evidence
        .iter()
        .filter(|r| util::plain_at(r, "where").is_some_and(|w| util::is(&w, "keep")))
        .filter(|r| util::truthy(r.get("copy")))
        .filter_map(|r| util::plain_at(r, "copy").map(S))
        .collect();
    for (name, t) in a.recipes {
        for (i, l) in t.lines().iter().enumerate() {
            let at = || fmt("restart/{}:{}", &[name, &s(&(i + 1).to_string())]);
            if items::placeholder(l) || l.m(r"\b(?:TODO|TBD|FIXME)\b", "") {
                out.block("recipe-placeholder", at());
            }
            if let Some(c) = l.cap(r"\A\s*script:\s*(\S+)", "") {
                let p = c.s(1);
                if p.m(r"\Anone\z", "i") {
                    continue;
                }
                if !durable.contains(&script_path(&p, a.bucket)) {
                    out.block("recipe-script", at());
                }
            }
            if let Some(c) = l.cap(r"\A\s*spawns:\s*(.*)\z", "") {
                let v = c.s(1);
                if v.m("agent", "i") && !(v.m(r"\bmodel\s+\S", "") && v.m(r"\beffort\s+\S", "")) {
                    out.block("recipe-spawn", at());
                }
            }
        }
    }
}

/// A recipe's script: as named (the Perl helper's `/c/x` as `C:/x`, as the evidence rows are read), or below
/// the bucket.
pub fn script_path(p: &S, bucket: &PStr) -> S {
    if util::rooted(&p.0.b) {
        S(spelled::own(&p.0))
    } else {
        fmt("{}/{}", &[&S(bucket.clone()), p])
    }
}

/// With no queue configured nothing was queued.
fn queue(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, out: &mut Out) {
    if !d.a.queue_off || !lint_id(doc, "blocking", "queue-off") {
        return;
    }
    let typed = |l: &S| l.m(r"\A[\s>|*-]*Queued:", "");
    for (i, _) in d.lines.iter().enumerate().filter(|(_, l)| typed(l)) {
        out.line("queue-off", i);
    }
    let Some(x) = d.named(r"\AOpen questions") else {
        return;
    };
    for (n, l) in &x.body {
        if !typed(l) && l.m(r"·\s*queued\b", "") {
            out.line("queue-off", n - 1);
        }
    }
}

// ------------------------------------------------------------------ secrets

/// A HARD hit in any text that is written blocks; the WARN hits' rules and lines come back.
fn secret_scan(
    rc: &mut RunCtx,
    a: &In,
    carried: &[(S, S)],
    out: &mut Out,
) -> Result<Option<S>, End> {
    let body = s("body.md");
    let named = |(n, t): (&S, &S)| (fmt("restart/{}", &[n]), t.clone());
    let mut l: Vec<(S, S)> = vec![(body.clone(), a.body.clone())];
    l.extend(a.recipes.iter().map(named));
    l.extend(a.extra.iter().map(|(n, t)| (n.clone(), t.clone())));
    let own = l.len();
    l.extend(carried.iter().cloned());
    let (mut rules, mut at) = (BTreeSet::new(), Vec::new());
    for (k, (name, t)) in l.iter().enumerate() {
        let hits = rc.scan_lines(&t.0)?;
        let is_hard = |h: &Hit| h.class.eq_ignore_ascii_case("HARD");
        let mut hard: BTreeSet<S> = BTreeSet::new();
        let mut lines: BTreeSet<usize> = BTreeSet::new();
        for (h, n) in hits {
            let rule = S::text(h.rule.as_bytes());
            if is_hard(&h) {
                hard.insert(rule);
            } else if k < own {
                // a carried line warned when it was published
                rules.insert(rule);
                lines.extend(n.unwrap_or_default());
            }
        }
        at.extend(lines.iter().map(|n| {
            let n = s(&n.to_string());
            if *name == body {
                n
            } else {
                fmt("{}:{}", &[name, &n])
            }
        }));
        if !hard.is_empty() {
            let ids = join(",", &hard);
            out.block("secret-hard", fmt("{} rules={}", &[name, &ids]));
        }
    }
    if rules.is_empty() {
        return Ok(None);
    }
    if at.len() > WARN_LINES {
        let more = at.len() - WARN_LINES;
        at.truncate(WARN_LINES);
        at.push(s(&format!("+{more}")));
    }
    let mut w = fmt("rules={}", &[&join(",", &rules)]);
    if !at.is_empty() {
        w.push(&fmt(" lines={}", &[&join(",", &at)]));
    }
    Ok(Some(w))
}

// ------------------------------------------------------------------ advisories

fn sizes(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, out: &mut Out) {
    let size = d.a.body.size();
    if size > 20480 {
        out.adv("size", s(&format!("{size} B")));
    }
    for (name, cap) in texts::section_caps(doc) {
        let Some(x) = d.by_name(&name) else { continue };
        // in Evidence the lines the helper pasted are its text, not a choice to cut
        let skip = name.m(r"\AEvidence\b", "");
        let own = x
            .body
            .iter()
            .filter(|(_, l)| !(skip && items::helper_pasted(l)));
        let n: usize = own.map(|(_, l)| l.len() + 1).sum();
        if n as i64 > cap {
            let at = format!("{n}>{cap}");
            out.adv("section-cap", fmt("## {} {}", &[&name, &s(&at)]));
        }
    }
    if !d.a.brand.is_empty() && lint_id(doc, "advisory", "store-path") {
        let p = fmt("/scripts/{}{}", &[d.a.brand, &s("-store")]);
        for (i, _) in d.lines.iter().enumerate().filter(|(_, l)| l.has(&p)) {
            out.adv("store-path", line_no(i + 1));
        }
    }
}

/// The rating in Resume here, against the floor `begin` measured.
fn acuity(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, out: &mut Out) -> Option<S> {
    let r = regex_at(doc, "acuity_re")?;
    let mut body = d.sec(0).map_or(&[][..], |x| &x.body).iter();
    let got = body.find_map(|(_, l)| l.cap(&r, "").map(|c| c.s(1)));
    let words = texts::acuity_words(doc);
    let rank = |w: &S| words.iter().rposition(|x| x == w);
    match (&got, d.a.acuity_floor) {
        (None, _) => out.adv("acuity", s("missing")),
        (Some(a), Some(f)) => {
            if let (Some(a), Some(b)) = (rank(a), rank(f))
                && a < b
            {
                out.adv("acuity", fmt("below {}", &[f]));
            }
        }
        _ => {}
    }
    got
}

fn clutter(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, out: &mut Out) {
    if let Some(c) = texts::clutter(doc, "code-block")
        && let Some(max) = c.max_lines
    {
        // the open fence's line, and how many lines it holds
        let mut open: Option<(usize, i64)> = None;
        for (i, l) in d.lines.iter().enumerate() {
            if l.m(&c.re, "") {
                open = match open {
                    Some((at, n)) => {
                        if n > max {
                            out.adv("code-block", line_no(at));
                        }
                        None
                    }
                    None => Some((i + 1, 0)),
                };
            } else if let Some(o) = &mut open {
                o.1 += 1;
            }
        }
    }
    let logs = ["log-line", "stack-line"].map(|c| texts::clutter(doc, c));
    let log = |l: &&S| logs.iter().flatten().any(|c| l.m(&c.re, ""));
    let n = d.lines.iter().filter(log).count();
    if let Some(at) = d.lines.iter().position(|l| log(&l)) {
        out.adv("log-lines", s(&format!("line {} n={n}", at + 1)));
    }
    if let Some(c) = texts::clutter(doc, "hash-run")
        && let Some(min) = c.min_run.and_then(|n| usize::try_from(n).ok())
        && min > 0
    {
        let mut run = 0;
        for (i, l) in d.lines.iter().enumerate() {
            run = if l.m(&c.re, "") { run + 1 } else { 0 };
            if run == min {
                out.adv("hash-lines", line_no(i + 2 - run));
            }
        }
    }
    if let Some(x) = d.named(r"\AWork done") {
        let changed = items::items(&x.body, r"\AChanges\b");
        let read = items::items(&x.body, r"\AMust read\b");
        if changed > 15 {
            out.adv("changes", s(&format!("n={changed}")));
        }
        if read > 3 {
            out.adv("must-read", s(&format!("n={read}")));
        }
    }
}

/// The runtime id a recipe's `item:` line names.
pub fn runtime_id(t: &S) -> Option<S> {
    t.cap(r"^\s*item:\s*B-\d+.*?runtime id\s+([A-Za-z0-9._:-]+)", "m")
        .map(|c| c.s(1))
}

/// A recipe whose command is not the one the plugin recorded for its task.
fn mismatches(a: &In, out: &mut Out) {
    for (name, t) in a.recipes {
        let job = runtime_id(t).and_then(|id| a.jobs.get(&id));
        let Some(cmd) = job.and_then(jobs::command_of) else {
            continue;
        };
        let own = t
            .cap(r"^\s*command:[ \t]*(.*?)[ \t]*$", "m")
            .map(|c| c.s(1));
        if own != Some(S(core_calls::recipe_command(&cmd))) {
            out.adv("recipe-mismatch", fmt("restart/{}", &[name]));
        }
    }
}

/// How much of the draft is the base's own text.
fn overlap(d: &Draft, doc: Option<&crate::corelib::spec::Spec>, out: &mut Out) {
    let Some(prev) = d.a.previous else { return };
    let none = texts::none_res(doc);
    let own = |l: &S| items::counts(l, &none).then(|| ids::flat(l));
    let base: HashSet<S> = prev.lines().iter().filter_map(own).collect();
    let mine: Vec<S> = d.lines.iter().filter_map(own).collect();
    if mine.is_empty() {
        return;
    }
    let shared = mine.iter().filter(|l| base.contains(l)).count();
    if shared as f64 / mine.len() as f64 >= 0.30 {
        out.adv("overlap", s(&format!("{}%", 100 * shared / mine.len())));
    }
}
