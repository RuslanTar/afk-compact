//! resumeblock: the one-time claim of a resume injection (plugin/helper/lib/resumeblock.pm `claim`), the
//! armed block of a resumed session (`arm`, `settle_armed`) and who reads the replies (`script_reader`).
//! The block's text is resume_build.rs.

use super::rc::{RunCtx, number};
use super::resume_waits::record;
use super::{nonce, rollup, sessions, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;

/// %CHANNELS. `none`: a facts block with nothing to say was not sent, so no check waits for it.
pub const CHANNELS: [&str; 4] = ["sessionstart", "prompt.context", "prompt.submit", "none"];

/// Who has the claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Claim {
    Claimed,
    /// Another call has it: its channel.
    Taken(Vec<u8>),
    /// No log folder.
    NoWatch,
}

/// The text's first word when it starts with one (`^(\S+)`).
fn first_word(raw: &[u8]) -> Option<Vec<u8>> {
    let end = raw
        .iter()
        .position(|c| matches!(c, b'\t'..=b'\r' | b' '))
        .unwrap_or(raw.len());
    (end > 0).then(|| raw[..end].to_vec())
}

/// What a claim's row says of the block: its length, whether it came with no dispatch (`nonok_note`) and
/// the measured lines left out of it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sent {
    pub bytes: Option<usize>,
    pub nonok: Option<bool>,
    pub cut: Option<i64>,
}

/// resumeblock::claim: makes `<watch>/<sid>/resume-claimed/<nonce>` exclusively, holding the
/// channel; the one call that makes it writes the row `resume_inject`.
pub fn claim(rc: &mut RunCtx, nonce: &[u8], channel: &[u8]) -> Result<Claim, Died> {
    let who = claim_file(rc, nonce, channel)?;
    if who == Claim::Claimed {
        claim_row(rc, nonce, channel, Sent::default());
    }
    Ok(who)
}

/// `claim` without its row, for a text that is printed first: from the claim on nobody else gives it, and the
/// row can wait for the log's lock.
pub fn claim_file(rc: &RunCtx, nonce: &[u8], channel: &[u8]) -> Result<Claim, Died> {
    let Some(dir) = rc.sid_dir() else {
        return Ok(Claim::NoWatch);
    };
    let file = util::join(&[&dir, b"/resume-claimed/", nonce]);
    if crate::lock::write_excl(&file, &util::join(&[channel, b"\n"]), 0o600)? {
        return Ok(Claim::Claimed);
    }
    let who = claimed_by(&file);
    Ok(Claim::Taken(who.unwrap_or_else(|| b"unknown".to_vec())))
}

/// The row of a claim that was made.
pub fn claim_row(rc: &mut RunCtx, nonce: &[u8], channel: &[u8], sent: Sent) {
    let mut row = vec![
        ("nonce", Val::Str(PStr::bytes(nonce))),
        ("channel", Val::Str(PStr::bytes(channel))),
        ("bytes", sent.bytes.map_or(Val::Null, number)),
        ("nonok_note", sent.nonok.map_or(Val::Null, Val::Bool)),
    ];
    row.extend(sent.cut.map(|n| ("cut", Val::Num(Num::Iv(n)))));
    rc.emit("resume_inject", row);
}

/// The channel a claim file names. The Perl helper makes the file, then writes its channel: a call
/// that loses against it can find the file empty, so this waits for the text, 500 ms by the clock,
/// and looks once more when they are over.
pub(crate) fn claimed_by(file: &[u8]) -> Option<Vec<u8>> {
    let read = || fs::read_file(file, None).and_then(|raw| first_word(&raw));
    timefmt::poll(500, 10, read).or_else(read)
}

/// The record's nonce while it still waits for its turn.
fn pending_nonce(j: &Val) -> Option<Vec<u8>> {
    let state = j.get("state").and_then(util::scalar)?;
    let nonce = util::plain_at(j, "nonce")?.b;
    (util::is(&state, "pending") && nonce::valid(&nonce)).then_some(nonce)
}

/// `-f` of a path that is no link.
fn own_file(p: &[u8]) -> bool {
    std::fs::symlink_metadata(fs::path(p)).is_ok_and(|m| m.is_file())
}

/// resumeblock::_other_live: another process of this session id still runs.
fn other_live(rc: &mut RunCtx, sid: &[u8]) -> bool {
    if !rc.root_ok("handoff_root") {
        return false;
    }
    let me = sessions::key(rc.claude()).into_bytes();
    let live = sessions::records_for(rc, sid).live;
    live.iter()
        .any(|l| l.key != me && sessions::record_live(&l.rec))
}

/// resumeblock::arm: at a resume, the block still pending for this session id goes to the first turn: its
/// record is renamed to resume-armed.json, so one process has it. Nothing for a record of another
/// session, a settled or claimed one, a link, or while another process of the session runs. True: that
/// process alone stood in the way.
pub fn arm(rc: &mut RunCtx, dir: &[u8], sid: &[u8]) -> bool {
    let file = util::join(&[dir, b"/resume-pending.json"]);
    let armed = util::join(&[dir, b"/resume-armed.json"]);
    let Some(j) = own_file(&file).then(|| record(&file)).flatten() else {
        return false;
    };
    let own = util::plain_at(&j, "session_id").is_some_and(|s| util::eq(&s, &PStr::bytes(sid)));
    let Some(nonce) = pending_nonce(&j).filter(|_| own) else {
        return false;
    };
    let claimed = util::join(&[dir, b"/resume-claimed/", &nonce]);
    if fs::path(&claimed).exists() || fs::path(&armed).is_symlink() {
        return false;
    }
    if other_live(rc, sid) {
        return true;
    }
    let _ = std::fs::rename(fs::path(&file), fs::path(&armed));
    false
}

/// resumeblock::settle_armed: at a main Stop, an armed block the first turn did not take is settled
/// without its text: `delivered:<channel>` when its nonce is claimed, else `undelivered`.
pub fn settle_armed(dir: &[u8], sid: &[u8]) -> Result<(), Died> {
    let file = util::join(&[dir, b"/resume-armed.json"]);
    let j = own_file(&file).then(|| record(&file)).flatten();
    let Some(nonce) = j.as_ref().and_then(pending_nonce) else {
        return Ok(());
    };
    let claim = util::join(&[dir, b"/resume-claimed/", &nonce]);
    let resume = match fs::path(&claim).exists() {
        false => "undelivered".to_string(),
        true => {
            let raw = fs::read_file(&claim, None).unwrap_or_default();
            let word = raw
                .iter()
                .take_while(|c| c.is_ascii_lowercase() || **c == b'.');
            let who: String = word.map(|c| char::from(*c)).collect();
            format!(
                "delivered:{}",
                if who.is_empty() { "unknown" } else { &who }
            )
        }
    };
    let mut line = jsonc::encode_bytes(&jsonc::obj(vec![
        ("v", Val::Num(Num::Iv(1))),
        ("state", jsonc::s("settled")),
        ("session_id", Val::Str(PStr::bytes(sid))),
        ("nonce", Val::Str(PStr::bytes(&nonce))),
        ("resume", jsonc::s(&resume)),
        ("ts", jsonc::s(&timefmt::iso(timefmt::now(), false))),
    ]));
    line.push(b'\n');
    util::write_atomic(&file, &line, 0o600)
}

/// %SCRIPT_ENTRYPOINTS: `claude -p` and the Agent SDK.
const SCRIPT_ENTRYPOINTS: [&[u8]; 3] = [b"sdk-cli", b"sdk-ts", b"sdk-py"];

/// resumeblock::script_reader: a script reads this session's replies: CLAUDE_CODE_ENTRYPOINT names one,
/// or, with none set, the mod logged the session as headless.
pub fn script_reader(rc: &RunCtx) -> bool {
    match util::env("CLAUDE_CODE_ENTRYPOINT").filter(|e| !e.is_empty()) {
        Some(e) => SCRIPT_ENTRYPOINTS.contains(&e.as_slice()),
        None => {
            let rows = rollup::stream_rows(rc.stream_path(b"mod").as_deref(), &["headless"]);
            let ev = |r: &Val| r.get("ev").and_then(util::scalar);
            rows.iter()
                .any(|r| ev(r).is_some_and(|e| util::is(&e, "headless")))
        }
    }
}
