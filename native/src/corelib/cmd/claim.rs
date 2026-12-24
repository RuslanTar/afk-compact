//! `claim --sid S --nonce N --channel C` (plugin/helper/cmd/claim.pl): the one-time claim of a
//! resume injection. `CLAIMED`, `TAKEN <channel>`, or `REFUSED: no-watch` with exit 3 (whatever the
//! log folder's own reason is).

use crate::args::{self, Stop};
use crate::corelib::resumeblock::{self, CHANNELS, Claim};
use crate::corelib::{nonce, util};
use crate::jsonc::PStr;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| claim(&args::bytes_of(argv)))
}

fn claim(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("claim", None, argv)?;
    let mut rc = args::init_sid("claim", &opt, None)?;
    args::need(&opt, &["nonce", "channel"])?;
    let given = |k: &str| opt.value(k).unwrap_or(b"");
    let (nonce, channel) = (given("nonce"), given("channel"));
    if !nonce::valid(nonce) {
        return Err(Stop::die("usage: --nonce is 8 lowercase hex"));
    }
    if !CHANNELS.iter().any(|c| c.as_bytes() == channel) {
        let l = CHANNELS.join("|");
        return Err(Stop::die(&format!("usage: --channel {l}")));
    }
    match resumeblock::claim(&mut rc, nonce, channel)? {
        Claim::NoWatch => {
            args::say("REFUSED: no-watch");
            return Ok(3);
        }
        Claim::Claimed => args::say("CLAIMED"),
        Claim::Taken(who) => args::out(&PStr::bytes(&util::join(&[b"TAKEN ", &who]))),
    }
    Ok(0)
}
