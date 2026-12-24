//! resumeblock: the one-time claim of a resume injection (plugin/helper/lib/resumeblock.pm `claim`).
//! The block itself, and the armed and pending ones, come with the hooks.

use super::rc::RunCtx;
use super::util;
use crate::jsonc::{PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;

/// %CHANNELS.
pub const CHANNELS: [&str; 3] = ["sessionstart", "prompt.context", "prompt.submit"];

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

/// resumeblock::claim: makes `<watch>/<sid>/resume-claimed/<nonce>` exclusively, holding the
/// channel; the one call that makes it writes the row `resume_inject`.
///
/// The Perl helper makes the file, then writes its channel: a call that loses against it can find
/// the file empty, so it waits for the text, about half a second at most.
pub fn claim(rc: &mut RunCtx, nonce: &[u8], channel: &[u8]) -> Result<Claim, Died> {
    let Some(dir) = rc.sid_dir() else {
        return Ok(Claim::NoWatch);
    };
    let file = util::join(&[&dir, b"/resume-claimed/", nonce]);
    if crate::lock::write_excl(&file, &util::join(&[channel, b"\n"]), 0o600)? {
        let row = vec![
            ("nonce", Val::Str(PStr::bytes(nonce))),
            ("channel", Val::Str(PStr::bytes(channel))),
            ("bytes", Val::Null),
            ("nonok_note", Val::Null),
        ];
        rc.emit("resume_inject", row);
        return Ok(Claim::Claimed);
    }
    for _ in 0..50 {
        if let Some(who) = fs::read_file(&file, None).and_then(|raw| first_word(&raw)) {
            return Ok(Claim::Taken(who));
        }
        timefmt::sleep_ms(10);
    }
    Ok(Claim::Taken(b"unknown".to_vec()))
}
