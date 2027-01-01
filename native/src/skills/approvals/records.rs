//! records: a handoff's `## Approvals` lines and what publish recorded of them (approvals.pm `parse_line`
//! to `section_lines`, and "line hashes"): a checked id carries only when the file holds one line with it
//! and that line's hash is the recorded one.

use super::summary::{HEADING, context_enabled, denied_enabled, enabled};
use super::words::standing_words;
use super::{Entry, Row};
use crate::corelib::rc::RunCtx;
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::skills::perl::{Re, S, fmt, re, s};
use crate::skills::sctx::{self, Sctx};
use crate::skills::store::Doc;
use crate::skills::sutil::{self, glue};
use crate::skills::{spec, stamps};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// The words of `%ORIGIN_WORDS`.
const ORIGINS: [&str; 7] = [
    "human", "composer", "bridge", "sdk", "none", "dialog", "unknown",
];

/// approvals::_origin_word.
pub fn origin_word(w: Option<&PStr>) -> &'static str {
    let known = |w: &PStr| ORIGINS.into_iter().find(|o| util::is(w, o));
    w.and_then(known).unwrap_or("unknown")
}

/// One line of `## Approvals`, read. `text` is the line itself, where it came from a file.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub e: Entry,
    pub state: S,
    /// The context-only form.
    pub context: bool,
    /// It holds the question the words answer.
    pub question: bool,
    /// It holds a denial note.
    pub denied: bool,
    pub text: S,
}

impl Line {
    /// The same id, words, action and targets.
    pub fn same(&self, o: &Line) -> bool {
        let (a, b) = (&self.e, &o.e);
        a.id == b.id
            && a.quote == b.quote
            && a.action == b.action
            && a.targets_text == b.targets_text
    }
}

/// `substr($id, 2)` as a number.
pub fn id_number(id: &S) -> i64 {
    id.rest(id.offset(2)).num()
}

/// The spec's patterns for the section's lines, and what the spec knows.
pub struct Forms {
    pub enabled: bool,
    pub context_enabled: bool,
    pub denied_enabled: bool,
    pub tag: Option<Rc<Re>>,
    line: Option<Rc<Re>>,
    context: Option<Rc<Re>>,
    standing: Option<Rc<Re>>,
}

impl Forms {
    pub fn of(rc: &RunCtx) -> Forms {
        let doc = rc.spec.as_ref().ok();
        let on = enabled(rc);
        Forms {
            enabled: on,
            context_enabled: on && context_enabled(rc),
            denied_enabled: on && denied_enabled(rc),
            tag: spec::regex_at(doc, "carry.tag_re"),
            line: spec::regex_at(doc, "approval_re"),
            context: spec::regex_at(doc, "approval_context_re"),
            standing: spec::regex_at(doc, "standing_words_re"),
        }
    }

    pub fn tagged(&self, l: &S) -> bool {
        self.tag.as_ref().is_some_and(|t| l.m(t, ""))
    }

    /// approvals::standing_words.
    pub fn standing(&self, quote: &S) -> bool {
        standing_words(self.standing.as_ref(), quote)
    }

    /// approvals::_finish.
    fn finish(&self, mut x: Line) -> Line {
        let l = x.e.targets_text.split(r",\s+", "").into_iter();
        let l = l.map(|t| t.with_all(r"\A\s+|\s+\z", "", ""));
        x.e.targets = l.filter(|t| t.m(r"\S", "")).collect();
        x.e.used = x.state.m(r"\Aused\b", "");
        x.e.standing = x.e.scope.m(r"\Astanding\b", "") && self.standing(&x.e.quote);
        x
    }

    /// approvals::parse_line.
    pub fn line(&self, l: &S) -> Option<Line> {
        let c = l.cap(self.line.as_ref()?, "")?;
        Some(self.finish(Line {
            e: Entry {
                id: fmt("U-{}", &[&c.s(1)]),
                quote: c.s(2),
                action: c.s(3),
                targets_text: c.s(4),
                scope: c.s(5),
                ..Entry::default()
            },
            state: c.s(7),
            text: l.clone(),
            ..Line::default()
        }))
    }

    /// approvals::parse_context_line.
    pub fn context(&self, l: &S) -> Option<Line> {
        let c = l.cap(self.context.as_ref()?, "")?;
        let x = Line {
            e: Entry {
                id: fmt("U-{}", &[&c.s(1)]),
                quote: c.s(2),
                action: c.s(4),
                targets_text: c.s(5),
                ..Entry::default()
            },
            context: true,
            question: c.o(3).is_some(),
            denied: c.o(6).is_some(),
            text: l.clone(),
            ..Line::default()
        };
        let all = fmt("{} · {}", &[&x.e.action, &x.e.targets_text]);
        (!all.m("$STATE_WORDS", "")).then(|| self.finish(x))
    }

    /// approvals::_section_entries: the section's own lines that read, with the context-only ones too.
    pub fn section(&self, body: &S, context: bool) -> Vec<Line> {
        let lines = body.lines();
        let own = section_lines(&lines).into_iter().map(|i| &lines[i]);
        own.filter(|l| !self.tagged(l))
            .filter_map(|l| {
                let more = || (context && self.context_enabled).then(|| self.context(l));
                self.line(l).or_else(|| more().flatten())
            })
            .collect()
    }
}

/// approvals::is_approval_line.
pub fn is_approval_line(l: &S) -> bool {
    l.m("$LINE_RE", "")
}

/// Whether a line is the section's own heading.
pub fn is_heading(l: &S) -> bool {
    l.m(&re(r"\A{}\s*\z", "", &[&s(HEADING)]), "")
}

/// approvals::section_lines: the places of the lines of `## Approvals`, in order.
pub fn section_lines(lines: &[S]) -> BTreeSet<usize> {
    let mut on = false;
    let mut out = BTreeSet::new();
    for (i, l) in lines.iter().enumerate() {
        if l.m(r"\A##\s", "") {
            on = is_heading(l);
        } else if on {
            out.insert(i);
        }
    }
    out
}

/// Whether a line of `## Approvals` holds a character that makes the section one that is not read (mod.rs).
pub fn section_unread(lines: &[S]) -> bool {
    section_lines(lines).into_iter().any(|i| lines[i].unread())
}

/// approvals::checked_ids: the ids of a frontmatter's approvals_checked.
pub fn checked_ids(v: Option<&PStr>) -> BTreeSet<S> {
    let l = v.map(|v| S(v.clone()).split(r"\s*,\s*", ""));
    let l = l.unwrap_or_default().into_iter();
    l.filter(|x| x.m(r"\AU-[0-9]+\z", "")).collect()
}

// ------------------------------------------------------------------ the store's own files

/// approvals::_found: `<root>/.sessions/<rel>` of the first read root that has it, else of the store root.
pub fn found(c: &Sctx, rel: &PStr) -> PStr {
    let at = |r: &PStr| glue(&[r, &"/.sessions/", rel]);
    let there = |p: &PStr| sutil::exists(p) || sutil::is_link(p);
    let mut l = c.read_roots().into_iter().map(at);
    l.find(there).unwrap_or_else(|| at(&c.root))
}

/// The record's name below `.sessions/`, by the handoff's session and nonce; None: no such record can be.
fn hash_rel(d: &Doc) -> Option<PStr> {
    let sid = d.parsed.get("session_id").filter(|v| sctx::valid_sid(v))?;
    let nonce = d.parsed.get("nonce")?;
    let ok = S(nonce.clone()).m("$NONCE_RE", "");
    ok.then(|| glue(&[&"approvals/", sid, &".", nonce, &".json"]))
}

/// approvals::hash_path: where publish writes it.
pub fn hash_path(c: &Sctx, d: &Doc) -> Option<PStr> {
    Some(glue(&[&c.root, &"/.sessions/", &hash_rel(d)?]))
}

/// approvals::record_hashes, after the handoff is placed and read back: how many lines were hashed, or why
/// none was. The record is created exclusively and never written again; the same one, from a retry, is fine.
pub fn record_hashes(
    c: &Sctx,
    d: &Doc,
    ids: &[S],
    origins: &BTreeMap<S, &'static str>,
    words: &BTreeSet<S>,
) -> Result<usize, &'static str> {
    if ids.is_empty() {
        return Ok(0);
    }
    let p = hash_path(c, d).ok_or("no-key")?;
    let mut h: BTreeMap<S, String> = BTreeMap::new();
    for x in Forms::of(&c.rc).section(&S(d.parsed.body.clone()), false) {
        if !ids.contains(&x.e.id) {
            continue;
        }
        let hash = sutil::sha256_hex(&x.text.0);
        if h.insert(x.e.id, hash).is_some() {
            return Err("duplicate");
        }
    }
    if h.is_empty() {
        return Err("no-line");
    }
    let map = |l: Vec<(PStr, Val)>| Val::Map(l);
    let text = |k: &str| Val::Str(d.parsed.get(k).cloned().unwrap_or(PStr::ascii("")));
    let origin = |id: &S| origins.get(id).copied().unwrap_or("unknown");
    let lines = h.iter().map(|(k, x)| (k.0.clone(), jsonc::s(x)));
    let from = h.keys().map(|k| (k.0.clone(), jsonc::s(origin(k))));
    let mut rec = vec![
        ("v", super::summary::count(1)),
        ("session_id", text("session_id")),
        ("nonce", text("nonce")),
        ("lines", map(lines.collect())),
        ("origins", map(from.collect())),
    ];
    // the ids whose words alone were found: no target was named near them
    let wd: Vec<Val> = h
        .keys()
        .filter(|k| words.contains(k))
        .map(|k| Val::Str(k.0.clone()))
        .collect();
    if !wd.is_empty() {
        rec.push(("words", Val::Arr(wd)));
    }
    let json = glue(&[&stamps::json_encode(&jsonc::map(rec)), &"\n"]);
    let write = || {
        sutil::mkdir_p(&sutil::dirname(&p))?;
        sutil::write_excl(&p, &json, 0o600)
    };
    match write() {
        Err(_) => Err("write"),
        Ok(true) => Ok(h.len()),
        Ok(false) if sutil::read_file(&p, Some(65536)).is_some_and(|b| b == json.b) => Ok(h.len()),
        Ok(false) => Err("exists"),
    }
}

/// What publish recorded of a handoff.
#[derive(Clone, Debug, Default)]
pub struct Record {
    /// approvals::hashes_of.
    pub lines: HashMap<S, PStr>,
    /// approvals::origins_of.
    pub origins: BTreeMap<S, &'static str>,
    /// approvals::words_of.
    pub words: BTreeSet<S>,
}

fn pairs(v: Option<&Val>) -> &[(PStr, Val)] {
    match v {
        Some(Val::Map(m) | Val::Obj(m)) => m,
        _ => &[],
    }
}

/// approvals::_record_of with its readers; None: there is none, or it does not fit the file.
pub fn record_of(c: &Sctx, d: &Doc) -> Option<Record> {
    let p = found(c, &hash_rel(d)?);
    if !sutil::is_file(&p) || sutil::is_link(&p) {
        return None;
    }
    let r = sutil::read_object(&p)?;
    let same = |k: &str| {
        let own = d.parsed.get(k).cloned().unwrap_or(PStr::ascii(""));
        sutil::str_at(&r, k).map_or(own.b.is_empty(), |v| util::eq(&v, &own))
    };
    let one = sutil::str_at(&r, "v").is_some_and(|v| util::is(&v, "1"));
    let lines = r.get("lines").filter(|l| util::is_hash(l));
    if !one || lines.is_none() || !same("session_id") || !same("nonce") {
        return None;
    }
    let id = |k: &PStr| S(k.clone()).m(r"\AU-[0-9]+\z", "");
    let hex = |v: &Val| util::plain(v).filter(|x| S(x.clone()).m(r"\A[0-9a-f]{64}\z", ""));
    let words = match r.get("words") {
        Some(Val::Arr(l)) => l.iter().filter_map(util::plain).map(S).collect(),
        _ => BTreeSet::new(),
    };
    Some(Record {
        lines: pairs(lines)
            .iter()
            .filter(|(k, _)| id(k))
            .filter_map(|(k, v)| Some((S(k.clone()), hex(v)?)))
            .collect(),
        origins: pairs(r.get("origins"))
            .iter()
            .filter(|(k, _)| id(k))
            .map(|(k, v)| (S(k.clone()), origin_word(util::plain(v).as_ref())))
            .collect(),
        words,
    })
}

/// approvals::verify_checked: the checked ids whose one line is as recorded, and why another is not. An id
/// without a line in the section is in neither.
pub fn verify_checked(
    forms: &Forms,
    d: &Doc,
    rec: Option<&Record>,
    ids: &BTreeSet<S>,
) -> (BTreeSet<S>, BTreeMap<S, &'static str>) {
    let mut lines: HashMap<S, Vec<S>> = HashMap::new();
    for x in forms.section(&S(d.parsed.body.clone()), false) {
        lines.entry(x.e.id).or_default().push(x.text);
    }
    let (mut good, mut why) = (BTreeSet::new(), BTreeMap::new());
    for id in ids {
        let Some(l) = lines.get(id) else { continue };
        let no = match rec.map(|r| r.lines.get(id)) {
            None => "no hash recorded",
            Some(None) => "not in the publish record",
            Some(Some(h)) if l.len() == 1 && util::is(h, &sutil::sha256_hex(&l[0].0)) => {
                good.insert(id.clone());
                continue;
            }
            Some(_) => "changed since publish",
        };
        why.insert(id.clone(), no);
    }
    (good, why)
}

/// The row of a check that carries nothing.
pub fn empty_row() -> Row {
    use super::summary::count;
    Row::from([
        ("source", jsonc::s("handoff")),
        ("checked", count(0)),
        ("gate", count(0)),
        ("classes", Val::Arr(Vec::new())),
    ])
}
