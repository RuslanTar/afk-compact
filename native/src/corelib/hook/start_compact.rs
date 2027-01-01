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
use crate::lock::{Os, open_rw, os_lock, write_excl};
use crate::plat::fs::{self, Died};
use crate::timefmt::{self, clock_ms};
use std::fs::File;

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

/// The one-time marks of the starts that took a record (`ss-seen/<nonce>`), and what a start holds while it
/// measures for one: the OS's lock on `ss-seen/<nonce>.begun`, which goes with the process however it ends.
/// Perl takes the mark first, so a second start never looks at the record of one that waits; here it is the
/// lock that tells it. The file goes with its start's [`Turn`]: one that nobody holds is of a start that was
/// ended.
struct Seen {
    dir: Vec<u8>,
}

/// A start's hold on a record. No file: this file system has no such lock, and the mark alone decides.
struct Turn(Option<(File, Vec<u8>)>);

impl Drop for Turn {
    fn drop(&mut self) {
        // before the lock goes: nobody then finds the file of a start that was not ended
        if let Some((_, path)) = &self.0 {
            let _ = std::fs::remove_file(fs::path(path));
        }
    }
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

    fn begun(&self, nonce: &[u8]) -> Vec<u8> {
        util::join(&[&self.path(nonce), b".begun"])
    }

    /// Another start has the record: it took the mark, or it measures for it now. One that was ended has left
    /// it to the next start, but for no longer than a start waits for its record, and not when a compaction
    /// has written one since: that start is the later compaction's.
    fn gone(&self, r: &Dated, all: &[Dated], now: f64) -> bool {
        let nonce = nonce_of(&r.rec);
        if self.has(&nonce) {
            return true;
        }
        let Ok(f) = File::open(fs::path(&self.begun(&nonce))) else {
            return false;
        };
        match os_lock(&f, false) {
            Os::Busy => true,
            Os::Unsupported => false,
            Os::Locked => {
                let newest = all.last().is_some_and(|l| std::ptr::eq(l, r));
                self.has(&nonce) || !newest || r.epoch < now - WINDOW_S
            }
        }
    }

    /// Holds the record while this start measures for it; None: another start does, or has its mark by now.
    fn begin(&self, nonce: &[u8]) -> Option<Turn> {
        let path = self.begun(nonce);
        let _ = fs::mkdir_p(&fs::dirname(&path));
        let Ok(f) = open_rw(&path) else {
            return Some(Turn(None));
        };
        match os_lock(&f, false) {
            Os::Busy => return None,
            Os::Unsupported => {
                let _ = std::fs::remove_file(fs::path(&path));
                return Some(Turn(None));
            }
            Os::Locked => {}
        }
        let turn = Turn(Some((f, path)));
        (!self.has(nonce)).then_some(turn)
    }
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

/// Prints the text, if any. A record's mark is taken once its block is there, after the last wait: a start
/// that is ended before leaves it to another. Until then the start holds the record (`Seen`), so of two
/// starts at once the other looks at the next one, as in Perl, which takes the mark first: a subagent's start,
/// whose payload is the main session's own, does not get the block that the main one measures for.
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
    let open = recent.iter().rev();
    let mut open: Vec<&&Dated> = open.filter(|r| !seen.gone(r, &all, now)).collect();
    // the newest one that no other start holds is this one's from here on
    let mut turn = None;
    while let Some(first) = open.first() {
        turn = seen.begin(&nonce_of(&first.rec));
        if turn.is_some() {
            break;
        }
        open.remove(0);
    }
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
            let Some(_turn) = turn.take().or_else(|| seen.begin(&nonce)) else {
                continue;
            };
            c.rc.note_dispatch(Some(r));
            if !says(r, "resume_pref", "sessionstart") {
                if seen.take(&nonce)? {
                    return Ok(());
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
        return Ok(());
    };
    let sent = Sent {
        bytes: Some(util::length(&block)),
        nonok: Some(recent.is_empty()),
        cut: Some(cut),
    };
    give(c, nonce.as_bytes(), &block, sent)
}

/// hook.pl _native_start. False: not such a compaction. A record that another start has by the time its mark
/// is due is that one's, and the look begins again without it, as in Perl, whose second start comes after the
/// mark.
fn native_start(c: &mut Call, seen: &Seen, all: &[Dated]) -> Result<bool, Died> {
    let sid = c.rc.sid().unwrap_or(b"").to_vec();
    let now = timefmt::now();
    // a subagent's record older than a start waits for is not this start's either
    let mut done: Vec<Vec<u8>> = (all.iter())
        .filter(|r| seen.gone(r, all, now) || (has_agent(&r.rec) && r.epoch < now - WINDOW_S))
        .map(|r| nonce_of(&r.rec))
        .collect();
    let who = actor::who(&c.payload);
    let young = all.iter().any(|r| r.epoch >= now - WINDOW_S);
    loop {
        let o = open_record(
            all,
            who.as_ref(),
            |n| done.iter().any(|d| d == n),
            |_| false,
            true,
        );
        let rec = o.rec.map(|r| &r.rec);
        if rec.is_none() && !(native_form(&c.rc.settings) && !young) {
            return Ok(false);
        }
        let nonce = match rec {
            Some(r) => nonce_of(r),
            None => nonce::draw(Some(&sid), c.rc.watch())?.into_bytes(),
        };
        // held until this start has the record's mark, or its end
        let Some(_turn) = rec.map_or(Some(Turn(None)), |_| seen.begin(&nonce)) else {
            done.push(nonce);
            continue;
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
        let classic = rec.is_none_or(|r| says(r, "channel", "classic"));
        let mut block = PStr::ascii("");
        if !others {
            let auto = says(rec.unwrap_or(&c.payload), "trigger", "auto");
            let mid = rec.is_some_and(|r| util::truthy(r.get("midturn"))) || (classic && auto);
            let transcript = util::plain_at(&c.payload, "transcript_path");
            let transcript = transcript.as_ref().map(|t| t.b.as_slice());
            let cwd = util::plain_at(&c.payload, "cwd");
            let cwd = cwd.as_ref().map(|c| c.b.as_slice());
            let ms = left(c);
            let measured = measure::facts(&mut c.rc, cwd, Some(&nonce), transcript, ms)?;
            block = resume_build::facts(&c.rc, &measured, mid);
        }
        // after the last wait, as in session_compact
        if !take()? {
            done.push(nonce);
            continue;
        }
        if others {
            return Ok(true);
        }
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
        return Ok(true);
    }
}
