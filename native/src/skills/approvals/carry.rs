//! carry: which handoff lends its approvals to this session (approvals.pm `own_relation`, the successors'
//! claims, `chain_doc`), and what a new handoff takes over from it (`_carried`, `_carried_context`,
//! `restore_standing`). Fail closed: a claim that does not read cuts, an unknown link carries nothing.

use super::Ap;
use super::denied::Key;
use super::past::Past;
use super::records::{
    Forms, Line, checked_ids, found, record_of, section_lines, section_unread, verify_checked,
};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::skills::perl::{S, apart, join, losing};
use crate::skills::sctx::{self, Sctx};
use crate::skills::store::{Doc, read_doc};
use crate::skills::store_lists;
use crate::skills::sutil::{self, glue, iso_to_epoch, str_at};
use std::collections::{BTreeMap, BTreeSet};

/// `%CARRY_REASON`: the lineage links that approvals carry over.
const CARRY_REASON: [&str; 2] = ["clear", "handoff-resume"];

fn claim_rel(sid: &PStr) -> PStr {
    glue(&[&"successors/", sid, &".json"])
}

/// approvals::claim_path: the claim that a session took this one's line over.
pub fn claim_path(c: &Sctx, sid: &PStr) -> PStr {
    glue(&[&c.root, &"/.sessions/", &claim_rel(sid)])
}

/// approvals::claim_found: the claim in the first read root that holds one.
pub fn claim_found(c: &Sctx, sid: &PStr) -> Option<PStr> {
    if !sctx::valid_sid(sid) {
        return None;
    }
    let p = found(c, &claim_rel(sid));
    (sutil::exists(&p) || sutil::is_link(&p)).then_some(p)
}

/// approvals::successor_claim. `by`: who claimed the session and when; None: the file does not read.
#[derive(Clone, Debug, PartialEq)]
pub struct Claim {
    pub by: Option<(PStr, i64)>,
}

/// approvals::successor_claim; None: nobody claimed the session.
pub fn successor_claim(c: &Sctx, sid: &PStr) -> Option<Claim> {
    let p = claim_found(c, sid)?;
    let read = || {
        let v = sutil::read_object(&p)?;
        let by = str_at(&v, "session_id").filter(sctx::valid_sid)?;
        Some((by, iso_to_epoch(&str_at(&v, "ts")?)?))
    };
    Some(Claim { by: read() })
}

/// approvals::_claim_cut: `line` is the reader's line, from the reader up to the writer.
fn claim_cut(c: &Sctx, d: &Doc, line: &[PStr]) -> Option<&'static str> {
    const CLAIMED: &str = "claimed by a successor";
    for (j, sid) in line.iter().enumerate() {
        let Some(claim) = successor_claim(c, sid) else {
            continue;
        };
        let Some((by, at)) = claim.by else {
            return Some(CLAIMED);
        };
        let after = d.epoch.is_some_and(|e| e > at);
        if j > 0 && util::eq(&line[j - 1], &by) {
            if after {
                return Some("written after the claim");
            }
        } else if !after {
            return Some(CLAIMED);
        }
    }
    None
}

/// approvals::own_relation: the sessions from this one up to the handoff's writer, when it is own; else why
/// it is not.
pub fn own_relation(c: &Sctx, d: &Doc, sid: Option<&PStr>) -> Result<Vec<PStr>, S> {
    let fm = &d.parsed;
    let no = |why: &str| Err(S::from(why));
    if fm.get("export").is_some() {
        return no("export");
    }
    if fm.get("imported_from").is_some() {
        return no("imported");
    }
    if !fm.is("kind", "handoff") {
        return no("not a handoff");
    }
    if !store_lists::in_store(c, &d.path) {
        return no("outside the store");
    }
    let empty = PStr::ascii("");
    let hs = fm.get("session_id").unwrap_or(&empty);
    let chain = sid.map(|x| c.chain(x, 3)).unwrap_or_default();
    // a marker under the former name counts only for a file of the own chain
    let own = |x: &PStr| util::eq(hs, x) || chain.iter().any(|l| util::eq(&l.sid, hs));
    let alias = !hs.b.is_empty() && sid.is_some_and(own);
    let int = store_lists::integrity(c, d, alias).integrity;
    if int != "ok" {
        return no(int);
    }
    let Some(sid) = sid else {
        return no("foreign");
    };
    let mut line = vec![sid.clone()];
    if hs.b.is_empty() || !util::eq(hs, sid) {
        let mut cut: Option<S> = None;
        let mut seen = false;
        for l in &chain {
            let r = S(l.reason.clone());
            let known = r.m(r"\A[a-z][a-z-]{0,23}\z", "");
            let word = if known { r } else { S::from("unknown link") };
            if cut.is_none() && !CARRY_REASON.iter().any(|w| word == *w) {
                cut = Some(word);
            }
            line.push(l.sid.clone());
            if util::eq(&l.sid, hs) {
                if let Some(cut) = cut {
                    return Err(cut);
                }
                seen = true;
                break;
            }
        }
        if !seen {
            return no("foreign");
        }
    }
    match claim_cut(c, d, &line) {
        Some(why) => no(why),
        None => Ok(line),
    }
}

// ------------------------------------------------------------------ a new handoff's carry

/// A file of the own chain (approvals::chain_doc): its body, and of each checked id that is as recorded its
/// one line, where its words were found, and whether they alone were.
#[derive(Clone, Debug, Default)]
pub struct Chain {
    pub text: S,
    pub lines: BTreeMap<S, S>,
    pub origins: BTreeMap<S, &'static str>,
    pub words: BTreeSet<S>,
    /// Its section is not read (mod.rs): none of its approvals stands.
    pub unread: bool,
}

impl Chain {
    pub fn origin(&self, id: &S) -> &'static str {
        self.origins.get(id).copied().unwrap_or("unknown")
    }
}

/// approvals::chain_doc; None: the file is not own, so it lends nothing.
pub fn chain_doc(c: &Sctx, path: Option<&PStr>, sid: Option<&PStr>) -> Option<Chain> {
    let path = path.filter(|p| sutil::is_file(p))?;
    let d = read_doc(path)?;
    own_relation(c, &d, sid).ok()?;
    let forms = Forms::of(&c.rc);
    let rec = record_of(c, &d);
    let ids = checked_ids(d.parsed.get("approvals_checked"));
    let (good, _) = verify_checked(&forms, &d, rec.as_ref(), &ids);
    let text = S(d.parsed.body.clone());
    let l = forms.section(&text, false).into_iter();
    let lines = l.filter(|x| good.contains(&x.e.id));
    let lines = lines.map(|x| (x.e.id, x.text)).collect();
    let rec = rec.unwrap_or_default();
    Some(Chain {
        unread: section_unread(&text.lines()),
        text,
        lines,
        origins: rec.origins,
        words: rec.words,
    })
}

/// approvals::_carried: the chain's file that holds this line as checked; its state may go from `not yet
/// used` to `used`.
pub fn carried<'a>(forms: &Forms, x: &Line, chain: &'a [Chain]) -> Option<&'a Chain> {
    chain.iter().find(|d| {
        let p = d.lines.get(&x.e.id).and_then(|l| apart(|| forms.line(l)));
        p.is_some_and(|p| {
            p.same(x) && p.e.scope == x.e.scope && (p.state == "not yet used" || p.state == x.state)
        })
    })
}

/// approvals::_carried_context: the line stands in a chain file's section, in either form.
pub fn carried_context(forms: &Forms, x: &Line, chain: &[Chain]) -> bool {
    // what it finds is context and no approval
    let holds = |d: &Chain| apart(|| forms.section(&d.text, true).iter().any(|p| p.same(x)));
    chain.iter().any(holds)
}

/// What [`restore_standing`] put back.
#[derive(Clone, Debug, Default)]
pub struct Restored {
    pub body: S,
    pub ids: Vec<S>,
    pub origins: BTreeMap<S, &'static str>,
    pub lines: Vec<Line>,
    pub words: BTreeSet<S>,
}

/// approvals::restore_standing: in a plugin's handoff turn each context-only line that the own chain holds
/// as a checked `standing` approval gets that line back, byte for byte. `keys`: the calls this session was
/// refused; an approval that one covers stays context only, and so does one that is spent (past.rs; `ended`:
/// the ids the body itself ends).
///
/// Not as in Perl: with None (the refused calls could not all be read) no approval comes back, and none does
/// whose look for a refusal wanted an answer git did not give, or into a section that is not read (mod.rs).
pub fn restore_standing(
    ap: &Ap,
    forms: &Forms,
    body: &S,
    chain: &[Chain],
    keys: Option<&[Key]>,
    (past, ended): (&Past, &[String]),
) -> Restored {
    let keys = keys.filter(|_| !section_unread(&body.lines()));
    let Some(keys) = keys else {
        return Restored {
            body: body.clone(),
            ..Restored::default()
        };
    };
    let mut lines = body.split_all("\\n", "");
    let section = section_lines(&lines);
    let mut r = Restored::default();
    for &i in &section {
        if forms.tagged(&lines[i]) || !forms.context_enabled {
            continue;
        }
        let Some(x) = forms.context(&lines[i]) else {
            continue;
        };
        if x.question || x.denied || r.ids.contains(&x.e.id) {
            continue;
        }
        if past.why(&x.e, ended, &[]).is_some() {
            continue;
        }
        for d in chain.iter().filter(|d| !d.unread) {
            let Some(l) = d.lines.get(&x.e.id) else {
                continue;
            };
            let Some(p) = forms.line(l).filter(|p| p.e.standing && p.same(&x)) else {
                continue;
            };
            let (hit, gone) = losing(|| ap.denied(&p.e, keys));
            if hit || gone {
                break;
            }
            lines[i] = l.clone();
            let id = x.e.id.clone();
            r.origins.insert(id.clone(), d.origin(&id));
            if d.words.contains(&id) {
                r.words.insert(id.clone());
            }
            r.ids.push(id);
            r.lines.push(p);
            break;
        }
    }
    // an id with another line in the section stays context only
    let read = |i: &usize| forms.line(&lines[*i]).or_else(|| forms.context(&lines[*i]));
    let all: Vec<S> = section.iter().filter_map(read).map(|x| x.e.id).collect();
    let once = |id: &S| all.iter().filter(|x| *x == id).count() == 1;
    if !r.ids.iter().all(once) {
        r = Restored::default();
        r.body = body.clone();
        return r;
    }
    r.body = join("\n", &lines);
    r
}

/// approvals::quote_floor: from when this session's rows count for a quote check. None: the quotes stay
/// unchecked (a claim that does not read); Some(None): from its start; Some(time): from a successor's claim.
pub fn quote_floor(c: &Sctx, sid: &PStr) -> Option<Option<f64>> {
    let Some(claim) = successor_claim(c, sid) else {
        return Some(None);
    };
    let (by, at) = claim.by?;
    Some((!util::eq(&by, sid)).then_some(at as f64))
}
