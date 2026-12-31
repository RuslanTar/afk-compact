//! dispatch_open: which dispatch record is the compaction's that ended just now
//! (plugin/helper/lib/dispatch.pm is_plus, of_actor, open_native, open_record).

use super::dispatch::{Dated, is_native};
use super::util;
use crate::jsonc::{PStr, Val};

/// `$r->{key}` when it is defined, as text.
pub fn text_at(r: &Val, key: &str) -> Option<PStr> {
    r.get(key).and_then(util::scalar)
}

/// `$r->{nonce}` as bytes.
pub fn nonce_of(r: &Val) -> Vec<u8> {
    text_at(r, "nonce").map_or(Vec::new(), |n| n.b)
}

/// The record names an agent.
pub fn has_agent(r: &Val) -> bool {
    r.get("agent_id").is_some_and(|a| *a != Val::Null)
}

/// `($r->{trigger} // '') eq 'precompute'`.
pub fn is_precompute(r: &Val) -> bool {
    text_at(r, "trigger").is_some_and(|t| util::is(&t, "precompute"))
}

/// dispatch::is_plus: a main native compaction whose request gets the added instruction.
pub fn is_plus(rec: Option<&Val>) -> bool {
    let Some(r) = rec.filter(|r| is_native(Some(r)) && !has_agent(r)) else {
        return false;
    };
    let plus = |t: &Val| util::scalar(t).is_some_and(|t| util::is(&t, "native-plus"));
    matches!(r.get("tags"), Some(Val::Arr(l)) if l.iter().any(plus))
}

/// dispatch::of_actor: `who` None: the payload named no actor, any record can be its own; empty: a
/// subagent whose id is not known; else an agent's id.
pub fn of_actor(r: &Val, who: Option<&PStr>) -> bool {
    let Some(who) = who else { return true };
    has_agent(r) && (who.b.is_empty() || text_at(r, "agent_id").is_some_and(|a| util::eq(&a, who)))
}

/// dispatch::open_record's answer.
#[derive(Debug, Default)]
pub struct Open<'a> {
    /// The record of the compaction that ended just now, when it is of the form asked for.
    pub rec: Option<&'a Dated>,
    /// One actor alone has an open record.
    pub sure: bool,
    /// The main session's own record then.
    pub main: Option<&'a Dated>,
}

/// dispatch::open_record over the records, oldest first. `done` and `closed` say which nonces are
/// settled; `native`: a compaction that kept Claude Code's own form (open_native).
pub fn open_record<'a>(
    all: &'a [Dated],
    who: Option<&PStr>,
    done: impl Fn(&[u8]) -> bool,
    closed: impl Fn(&[u8]) -> bool,
    native: bool,
) -> Open<'a> {
    let mut past: Vec<PStr> = Vec::new();
    let mut open: Vec<PStr> = Vec::new();
    let mut found: Vec<&Dated> = Vec::new();
    for r in all.iter().rev() {
        let actor = text_at(&r.rec, "agent_id").unwrap_or_else(|| PStr::ascii(""));
        if past.iter().any(|p| util::eq(p, &actor)) || !of_actor(&r.rec, who) {
            continue;
        }
        let nonce = nonce_of(&r.rec);
        if done(&nonce) {
            past.push(actor);
            continue;
        }
        if closed(&nonce) {
            continue;
        }
        if !open.iter().any(|p| util::eq(p, &actor)) {
            open.push(actor);
        }
        found.push(r);
    }
    let pick = |l: &[&'a Dated]| -> Option<&'a Dated> {
        let own = l.iter().find(|r| !is_precompute(&r.rec));
        let r = own.or_else(|| l.first()).copied()?;
        (is_native(Some(&r.rec)) == native).then_some(r)
    };
    let main: Vec<&Dated> = found
        .iter()
        .filter(|r| !has_agent(&r.rec))
        .copied()
        .collect();
    Open {
        rec: pick(&found),
        sure: open.len() <= 1,
        main: pick(&main),
    }
}
