//! `handoff-turn open|supersede|close` (plugin/helper/cmd/handoff-turn.pl): the mod's records of a
//! handoff turn. Each prints `ok`, or `EXISTS` when it was recorded before; `supersede` and `close`
//! of an ht that was never opened are `REFUSED: no-ht`, exit 3. Only `open` writes a row.

use crate::args::{self, Parsed, Stop};
use crate::corelib::handoff_turn::{self, CLOSE_WHY, REASONS};
use crate::corelib::nonce;
use crate::corelib::rc::Emit;
use crate::jsonc::{Num, PStr, Val};
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| handoff_turn(&args::bytes_of(argv)))
}

/// A flag that reads `[1-9][0-9]{0,8}`.
fn limit(opt: &Parsed, key: &str) -> Result<Num, Stop> {
    let v = opt.value(key).unwrap_or(b"");
    let ok = v.len() <= 9 && v.first() != Some(&b'0') && v.iter().all(u8::is_ascii_digit);
    let n = std::str::from_utf8(v).ok().and_then(|s| s.parse().ok());
    n.filter(|_| ok)
        .map(Num::Iv)
        .ok_or_else(|| Stop::die(&format!("usage: --{key} is a positive number")))
}

/// `ok`, or `EXISTS` when the file was there already.
fn done(made: bool) -> Result<i32, Stop> {
    args::say(if made { "ok" } else { "EXISTS" });
    Ok(0)
}

fn no_ht() -> Result<i32, Stop> {
    args::say("REFUSED: no-ht");
    Ok(3)
}

fn handoff_turn(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let (verb, words) = match argv.split_first() {
        Some((verb, words)) => (Some(verb.as_slice()), words),
        None => (None, argv),
    };
    let opt = super::parse("handoff-turn", verb, words)?;
    let mut rc = args::init_sid("handoff-turn", &opt, None)?;
    let given = |k: &str| opt.value(k).unwrap_or(b"");
    args::need(&opt, &["ht"])?;
    let ht = given("ht");
    if !handoff_turn::valid_ht(ht) {
        return Err(Stop::die("usage: --ht is 8 lowercase hex"));
    }
    let Some(dir) = rc.sid_dir() else {
        return Ok(super::no_watch(&rc));
    };
    let one_of = |words: &[&str], w: &[u8]| words.iter().any(|x| x.as_bytes() == w);
    if verb == Some(&b"supersede"[..]) {
        args::need(&opt, &["nonce"])?;
        let nonce = given("nonce");
        if !nonce::valid(nonce) {
            return Err(Stop::die("usage: --nonce is 8 lowercase hex"));
        }
        if !handoff_turn::has_record(&dir, ht) {
            return no_ht();
        }
        return done(handoff_turn::supersede(&dir, ht, nonce)?);
    }
    if verb == Some(&b"close"[..]) {
        args::need(&opt, &["why"])?;
        let why = given("why");
        if !one_of(&CLOSE_WHY, why) {
            return Err(Stop::die("usage: --why cancelled|ended"));
        }
        if !handoff_turn::has_record(&dir, ht) {
            return no_ht();
        }
        return done(handoff_turn::close_ht(&dir, ht, why)?);
    }
    args::need(&opt, &["reason", "max-calls", "max-tokens"])?;
    let reason = given("reason");
    if !one_of(&REASONS, reason) {
        let l = REASONS.join("|");
        return Err(Stop::die(&format!("usage: --reason {l}")));
    }
    let (calls, tokens) = (limit(&opt, "max-calls")?, limit(&opt, "max-tokens")?);
    let sid = rc.sid().unwrap_or(b"").to_vec();
    if !handoff_turn::open_ht(&dir, &sid, ht, reason, calls, tokens)? {
        return done(false);
    }
    let row = vec![
        ("ht", Val::Str(PStr::bytes(ht))),
        ("reason", Val::Str(PStr::bytes(reason))),
        ("max_calls", Val::Num(calls)),
        ("max_tokens", Val::Num(tokens)),
    ];
    let by = Emit {
        actor: Some(PStr::ascii("main")),
        ..Emit::default()
    };
    rc.emit_with("handoff_turn_open", row, &by);
    done(true)
}
