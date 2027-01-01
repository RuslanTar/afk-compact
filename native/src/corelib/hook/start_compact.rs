//! hook/start_compact: SessionStart after a compaction (plugin/helper/cmd/hook.pl session_compact,
//! _native_start, _start_json): the resume block, or the facts after a compaction that kept Claude Code's
//! own form, claimed here so that one path alone gives it.

use super::{Call, actor, limit};
use crate::corelib::dispatch::{self, Dated, is_native};
use crate::corelib::dispatch_open::{has_agent, is_precompute, nonce_of, open_record, text_at};
use crate::corelib::measure::{self, Given};
use crate::corelib::resume_build::{self, Ask};
use crate::corelib::resumeblock::{Claim, Sent, claim, claim_sent};
use crate::corelib::summary_form::native_form;
use crate::corelib::{nonce, util};
use crate::jsonc::{self, PStr, Val};
use crate::lock::write_excl;
use crate::plat::fs::{self, Died};
use crate::timefmt::{self, clock_ms};

/// $SESSION_COMPACT_MS: the block is measured within this from the hook's start, and within what the
/// launcher leaves (limit.rs).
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

/// The session's records and the one-time marks of the starts that took one.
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

fn left(c: &Call) -> Option<i64> {
    Some(limit::within(BUDGET_MS - (clock_ms() - c.t0)))
}

/// The text of a block, and the lines left out of it.
fn block_of(
    c: &mut Call,
    nonce: &str,
    pick: Option<&Val>,
    midturn: bool,
    now: f64,
) -> Result<(PStr, i64), Died> {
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
        nonce,
        midturn,
        nonok: pick.is_none(),
        sub,
        measured_at: now,
        remeasure,
    };
    resume_build::build(&mut c.rc, ask)
}

/// The text to print, if any. A record's mark is taken once its block is there, after the last wait: a start
/// that is ended before leaves it to another. Of two starts at once one gets it, and the other looks at the
/// next record, as in Perl, which takes the mark first.
pub fn session_compact(c: &mut Call) -> Result<Option<PStr>, Died> {
    let (Some(dir), Some(watch)) = (c.rc.sid_dir(), c.rc.watch().map(<[u8]>::to_vec)) else {
        return Ok(None);
    };
    let sid = c.rc.sid().unwrap_or(b"").to_vec();
    let now = timefmt::now();
    let all = dispatch::all(&watch, &sid);
    let seen = Seen { dir };
    let by_form = native_form(&c.rc.settings) || all.iter().any(|r| is_native(Some(&r.rec)));
    if by_form && let Some(text) = native_start(c, &seen, &all)? {
        return Ok(text.map(start_json));
    }
    let recent = |r: &&Dated| !is_precompute(&r.rec) && r.epoch >= now - WINDOW_S;
    let recent: Vec<&Dated> = all.iter().filter(recent).collect();
    let open = recent.iter().rev();
    let open: Vec<&&Dated> = open.filter(|r| !seen.has(&nonce_of(&r.rec))).collect();
    let mut made = None;
    if let Some(first) = open.first() {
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
        for r in open.iter().map(|r| &r.rec) {
            let nonce = nonce_of(r);
            c.rc.note_dispatch(Some(r));
            if !says(r, "resume_pref", "sessionstart") {
                if seen.take(&nonce)? {
                    return Ok(None);
                }
                continue;
            }
            let mid = says(r, "channel", "classic") && says(r, "trigger", "auto");
            let mid = util::truthy(r.get("midturn")) || mid;
            let nonce = String::from_utf8_lossy(&nonce).into_owned();
            let block = block_of(c, &nonce, Some(r), mid, now)?;
            if seen.take(nonce.as_bytes())? {
                made = Some((nonce, block));
                break;
            }
        }
    } else if recent.is_empty() {
        // neither layer shaped this compaction
        let nonce = nonce::draw(Some(&sid), Some(&watch))?;
        let auto = says(&c.payload, "trigger", "auto");
        let block = block_of(c, &nonce, None, auto, now)?;
        made = Some((nonce, block));
    }
    let Some((nonce, (block, cut))) = made else {
        return Ok(None);
    };
    let sent = Sent {
        bytes: Some(util::length(&block)),
        nonok: Some(recent.is_empty()),
        cut: Some(cut),
    };
    if claim_sent(&mut c.rc, nonce.as_bytes(), b"sessionstart", sent)? != Claim::Claimed {
        return Ok(None);
    }
    measure::shown(&c.rc, &block);
    Ok(Some(start_json(block)))
}

/// hook.pl _native_start. None: not such a compaction; Some(None): nothing to print.
fn native_start(c: &mut Call, seen: &Seen, all: &[Dated]) -> Result<Option<Option<PStr>>, Died> {
    let sid = c.rc.sid().unwrap_or(b"").to_vec();
    let now = timefmt::now();
    // a subagent's record older than a start waits for is not this start's either
    let done: Vec<Vec<u8>> = (all.iter())
        .filter(|r| seen.has(&nonce_of(&r.rec)) || (has_agent(&r.rec) && r.epoch < now - WINDOW_S))
        .map(|r| nonce_of(&r.rec))
        .collect();
    let who = actor::who(&c.payload);
    let o = open_record(
        all,
        who.as_ref(),
        |n| done.iter().any(|d| d == n),
        |_| false,
        true,
    );
    let rec = o.rec.map(|r| &r.rec);
    let young = all.iter().any(|r| r.epoch >= now - WINDOW_S);
    if rec.is_none() && !(native_form(&c.rc.settings) && !young) {
        return Ok(None);
    }
    let nonce = match rec {
        Some(r) => nonce_of(r),
        None => nonce::draw(Some(&sid), c.rc.watch())?.into_bytes(),
    };
    // the record's mark; false: another start has it
    let take = || rec.map_or(Ok(true), |_| seen.take(&nonce));
    if rec.is_some() {
        c.rc.note_dispatch(rec);
    }
    let pre = rec.is_some_and(is_precompute);
    // a subagent gets no block; nor does a start that may be one's
    let others = who.is_some()
        || rec.is_some_and(has_agent)
        || (pre && !o.sure)
        || rec.is_some_and(|r| !pre && !says(r, "resume_pref", "sessionstart"));
    if others {
        take()?;
        return Ok(Some(None));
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
    // after the last wait, as in session_compact
    if !take()? {
        return Ok(Some(None));
    }
    if block.b.is_empty() {
        // the mod's after-step may still have something to say
        if classic || pre {
            claim(&mut c.rc, &nonce, b"none")?;
        }
        return Ok(Some(None));
    }
    let sent = Sent {
        bytes: Some(util::length(&block)),
        ..Sent::default()
    };
    if claim_sent(&mut c.rc, &nonce, b"sessionstart", sent)? != Claim::Claimed {
        return Ok(Some(None));
    }
    measure::shown(&c.rc, &block);
    Ok(Some(Some(block)))
}
