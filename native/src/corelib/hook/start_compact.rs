//! hook/start_compact: SessionStart after a compaction (plugin/helper/cmd/hook.pl session_compact,
//! _native_start, _start_json): the resume block, or the facts after a compaction that kept Claude Code's
//! own form, claimed here so that one path alone gives it.

use super::{Call, actor};
use crate::corelib::dispatch::{self, Dated, is_native};
use crate::corelib::dispatch_open::{has_agent, is_precompute, nonce_of, open_record, text_at};
use crate::corelib::measure::{self, Given};
use crate::corelib::resume_build::{self, Ask};
use crate::corelib::resumeblock::{Claim, Sent, claim, claim_file, claim_row};
use crate::corelib::summary_form::native_form;
use crate::corelib::{nonce, util};
use crate::exit;
use crate::jsonc::{self, PStr, Val};
use crate::lock::write_excl;
use crate::plat::fs::{self, Died};
use crate::timefmt::{self, clock_ms};

/// $SESSION_COMPACT_MS: the block is measured within this from the hook's start, and within what the
/// launcher leaves (limit.rs, which measure.rs asks).
const BUDGET_MS: i64 = 3500;
/// How long a start waits for its record.
const WINDOW_S: f64 = 600.0;

/// hook.pl _start_json.
fn start_json(text: PStr) -> PStr {
    let out = jsonc::obj(vec![
        ("hookEventName", jsonc::s("SessionStart")),
        ("additionalContext", Val::Str(text)),
    ]);
    let line = jsonc::encode(&jsonc::obj(vec![("hookSpecificOutput", out)]));
    util::cat(&[&line, &PStr::ascii("\n")])
}

fn says(r: &Val, key: &str, word: &str) -> bool {
    text_at(r, key).is_some_and(|t| util::is(&t, word))
}

/// The one-time marks of the starts that took a record (`ss-seen/<nonce>`).
struct Seen {
    dir: Vec<u8>,
}

impl Seen {
    fn path(&self, nonce: &[u8]) -> Vec<u8> {
        util::join(&[&self.dir, b"/ss-seen/", nonce])
    }

    fn has(&self, nonce: &[u8]) -> bool {
        fs::path(&self.path(nonce)).exists()
    }

    fn take(&self, nonce: &[u8]) -> Result<bool, Died> {
        write_excl(&self.path(nonce), b"", 0o600)
    }
}

/// The records that no start took, newest first. The marks are looked at oldest first, as in Perl: another
/// start can take one between two looks.
fn open_ones<'a>(recent: &[&'a Dated], seen: impl Fn(&[u8]) -> bool) -> Vec<&'a Dated> {
    let open = recent.iter().filter(|r| !seen(&nonce_of(&r.rec)));
    let mut open: Vec<&Dated> = open.copied().collect();
    open.reverse();
    open
}

/// The nonces that are not a native start's: one with a mark, and a subagent's older than a start waits for.
/// The time is taken at each look, as in Perl.
fn past(all: &[Dated], seen: impl Fn(&[u8]) -> bool, now: impl Fn() -> f64) -> Vec<Vec<u8>> {
    let old = |r: &Dated| has_agent(&r.rec) && r.epoch < now() - WINDOW_S;
    let l = all.iter().filter(|r| seen(&nonce_of(&r.rec)) || old(r));
    l.map(|r| nonce_of(&r.rec)).collect()
}

fn left(c: &Call) -> Option<i64> {
    Some(BUDGET_MS - (clock_ms() - c.t0))
}

/// Claims the block and prints it, unless it was claimed before. Perl writes the rows first: they can wait
/// for a log's lock, and a start that is ended there would have claimed a block that nobody gets.
fn give(c: &mut Call, nonce: &[u8], block: &PStr, sent: Sent) -> Result<(), Died> {
    const CHANNEL: &[u8] = b"sessionstart";
    if claim_file(&c.rc, nonce, CHANNEL)? != Claim::Claimed {
        return Ok(());
    }
    exit::out(&start_json(block.clone()).b);
    exit::flush_out();
    claim_row(&mut c.rc, nonce, CHANNEL, sent);
    measure::shown(&c.rc, block);
    Ok(())
}

/// Prints the text, if any. A record's mark is taken before anything is measured, as in Perl: of two starts
/// at once, one of them in Perl perhaps, the other looks at the next record.
pub fn session_compact(c: &mut Call) -> Result<(), Died> {
    let (Some(dir), Some(watch)) = (c.rc.sid_dir(), c.rc.watch().map(<[u8]>::to_vec)) else {
        return Ok(());
    };
    let sid = c.rc.sid().unwrap_or(b"").to_vec();
    let now = timefmt::now();
    let all = dispatch::all(&watch, &sid);
    let seen = Seen { dir };
    let by_form = native_form(&c.rc.settings) || all.iter().any(|r| is_native(Some(&r.rec)));
    if by_form && native_start(c, &seen, &all)? {
        return Ok(());
    }
    let recent = |r: &&Dated| !is_precompute(&r.rec) && r.epoch >= now - WINDOW_S;
    let recent: Vec<&Dated> = all.iter().filter(recent).collect();
    let open = open_ones(&recent, |n| seen.has(n));
    let mut pick = None;
    let (nonce, midturn) = if let Some(first) = open.first() {
        if open.len() > 1 {
            let row = vec![
                ("candidates", crate::corelib::rc::number(open.len())),
                (
                    "nonce",
                    first.rec.get("nonce").cloned().unwrap_or(Val::Null),
                ),
            ];
            c.rc.emit("sessionstart_ambiguous", row);
        }
        for r in &open {
            if seen.take(&nonce_of(&r.rec))? {
                pick = Some(&r.rec);
                break;
            }
        }
        let Some(r) = pick else { return Ok(()) };
        c.rc.note_dispatch(Some(r));
        if !says(r, "resume_pref", "sessionstart") {
            return Ok(());
        }
        let mid = says(r, "channel", "classic") && says(r, "trigger", "auto");
        let nonce = String::from_utf8_lossy(&nonce_of(r)).into_owned();
        (nonce, util::truthy(r.get("midturn")) || mid)
    } else if recent.is_empty() {
        // neither layer shaped this compaction
        let nonce = nonce::draw(Some(&sid), Some(&watch))?;
        (nonce, says(&c.payload, "trigger", "auto"))
    } else {
        return Ok(());
    };
    let nonok = pick.is_none();
    let sub = actor::sub_payload(&c.payload)
        || pick.is_some_and(has_agent)
        || actor::subagent_how(&c.payload).is_some();
    let transcript = util::plain_at(&c.payload, "transcript_path");
    let cwd = util::plain_at(&c.payload, "cwd");
    let given = Given {
        transcript: transcript.as_ref().map(|t| t.b.as_slice()),
        budget_ms: left(c),
        named: true,
        ..Given::default()
    };
    let cwd = cwd.as_ref().map(|c| c.b.as_slice());
    let remeasure = measure::compact(&mut c.rc, cwd, Some(nonce.as_bytes()), given)?;
    let ask = Ask {
        nonce: &nonce,
        midturn,
        nonok,
        sub,
        measured_at: now,
        remeasure,
    };
    let (block, cut) = resume_build::build(&mut c.rc, ask)?;
    let sent = Sent {
        bytes: Some(util::length(&block)),
        nonok: Some(nonok),
        cut: Some(cut),
    };
    give(c, nonce.as_bytes(), &block, sent)
}

/// hook.pl _native_start. False: not such a compaction.
fn native_start(c: &mut Call, seen: &Seen, all: &[Dated]) -> Result<bool, Died> {
    let sid = c.rc.sid().unwrap_or(b"").to_vec();
    let done = past(all, |n| seen.has(n), timefmt::now);
    let who = actor::who(&c.payload);
    let o = open_record(
        all,
        who.as_ref(),
        |n| done.iter().any(|d| d == n),
        |_| false,
        true,
    );
    let rec = o.rec.map(|r| &r.rec);
    let young = || all.iter().any(|r| r.epoch >= timefmt::now() - WINDOW_S);
    if rec.is_none() && !(native_form(&c.rc.settings) && !young()) {
        return Ok(false);
    }
    let nonce = match rec {
        Some(r) => nonce_of(r),
        None => nonce::draw(Some(&sid), c.rc.watch())?.into_bytes(),
    };
    if let Some(r) = rec {
        if !seen.take(&nonce)? {
            return Ok(true);
        }
        c.rc.note_dispatch(Some(r));
    }
    let pre = rec.is_some_and(is_precompute);
    // a subagent gets no block; nor does a start that may be one's
    let others = who.is_some()
        || rec.is_some_and(has_agent)
        || (pre && !o.sure)
        || rec.is_some_and(|r| !pre && !says(r, "resume_pref", "sessionstart"));
    if others {
        return Ok(true);
    }
    let classic = rec.is_none_or(|r| says(r, "channel", "classic"));
    let auto = says(rec.unwrap_or(&c.payload), "trigger", "auto");
    let mid = rec.is_some_and(|r| util::truthy(r.get("midturn"))) || (classic && auto);
    let transcript = util::plain_at(&c.payload, "transcript_path");
    let transcript = transcript.as_ref().map(|t| t.b.as_slice());
    let cwd = util::plain_at(&c.payload, "cwd");
    let cwd = cwd.as_ref().map(|c| c.b.as_slice());
    let ms = left(c);
    let measured = measure::facts(&mut c.rc, cwd, Some(&nonce), transcript, ms)?;
    let block = resume_build::facts(&c.rc, &measured, mid);
    if block.b.is_empty() {
        // the mod's after-step may still have something to say
        if classic || pre {
            claim(&mut c.rc, &nonce, b"none")?;
        }
        return Ok(true);
    }
    let sent = Sent {
        bytes: Some(util::length(&block)),
        ..Sent::default()
    };
    give(c, &nonce, &block, sent)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn made(nonce: &str, agent: Val, epoch: f64) -> Dated {
        let rec = jsonc::obj(vec![("nonce", jsonc::s(nonce)), ("agent_id", agent)]);
        Dated { rec, epoch }
    }

    /// Two records are open and the newer one is taken right after the first look: Perl, which begins with the
    /// older one, sees the mark.
    #[test]
    fn a_mark_set_between_two_looks_is_seen() {
        let all = [("aaaa0001", 1.0), ("aaaa0002", 2.0)].map(|(n, t)| made(n, Val::Null, t));
        let recent: Vec<&Dated> = all.iter().collect();
        let nonces = |l: Vec<&Dated>| l.iter().map(|r| nonce_of(&r.rec)).collect::<Vec<_>>();
        let taken = Cell::new(false);
        let seen = |n: &[u8]| taken.replace(true) && n == b"aaaa0002";
        assert_eq!(nonces(open_ones(&recent, seen)), [b"aaaa0001"]);
        let none = |_: &[u8]| false;
        assert_eq!(nonces(open_ones(&recent, none)), [b"aaaa0002", b"aaaa0001"]);
    }

    /// A subagent's record becomes too old during the looks.
    #[test]
    fn the_time_is_taken_at_each_look() {
        let all = ["aaaa0001", "aaaa0002"].map(|n| made(n, jsonc::s("a1"), 1000.0));
        let clock = Cell::new(1000.0 + WINDOW_S);
        let now = || clock.replace(clock.get() + 1.0);
        assert_eq!(past(&all, |_| false, now), [b"aaaa0002"]);
    }
}
