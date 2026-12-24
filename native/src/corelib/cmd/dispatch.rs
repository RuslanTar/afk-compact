//! `dispatch` (plugin/helper/cmd/dispatch.pl): writes one dispatch record and its row. Prints `ok`;
//! a nonce that has a record is `REFUSED: nonce-exists`, exit 3.
//!
//! A trigger the plugin does not know is recorded as `unknown`, a model that is no plain model id is
//! left out. With no `--idle` a mod record says `idle: false`, a classic one null.

use crate::args::{self, AVal, Stop};
use crate::corelib::dispatch::{self, CHANNELS, Dispatch, PREFS, TAGS, TRIGGERS};
use crate::corelib::rc::Emit;
use crate::corelib::{handoff_turn, nonce};
use crate::jsonc::{PStr, Val};
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| dispatch(&args::bytes_of(argv)))
}

fn one_of(words: &[&str], w: &[u8]) -> bool {
    words.iter().any(|x| x.as_bytes() == w)
}

fn digits(b: &[u8]) -> bool {
    !b.is_empty() && b.iter().all(u8::is_ascii_digit)
}

/// `true` or `false`.
fn truth(b: &[u8]) -> Option<bool> {
    match b {
        b"true" => Some(true),
        b"false" => Some(false),
        _ => None,
    }
}

/// `die $text unless $ok`.
fn check(ok: bool, text: &str) -> Result<(), Stop> {
    if ok { Ok(()) } else { Err(Stop::die(text)) }
}

fn dispatch(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("dispatch", None, argv)?;
    let mut rc = args::init_sid("dispatch", &opt, None)?;
    args::need(&opt, &["nonce", "actor", "trigger", "channel"])?;
    let given = |k: &str| opt.value(k).unwrap_or(b"");
    let (nonce, actor, channel) = (given("nonce"), given("actor"), given("channel"));
    check(nonce::valid(nonce), "usage: --nonce is 8 lowercase hex")?;
    check(
        one_of(&CHANNELS, channel),
        "usage: --channel mod-hook|mod-self|classic",
    )?;
    let id = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-');
    check(
        actor.len() <= 64 && actor.iter().all(id),
        "usage: --actor main|unknown|<agentId>",
    )?;
    let resume_pref = opt.value("resume-pref").unwrap_or(if actor == b"main" {
        b"prompt.context"
    } else {
        b"none"
    });
    check(
        one_of(&PREFS, resume_pref),
        "usage: --resume-pref prompt.context|sessionstart|prompt.submit|none",
    )?;
    let tags: Vec<&[u8]> = given("tags")
        .split(|&c| c == b',')
        .filter(|t| !t.is_empty())
        .collect();
    check(
        tags.iter().all(|t| one_of(&TAGS, t)),
        "usage: --tags from midturn,auto,chain,measured,handoff,queue",
    )?;
    let handoff_ht = opt.value("handoff-ht");
    check(
        handoff_ht.is_none_or(handoff_turn::valid_ht),
        "usage: --handoff-ht is 8 lowercase hex",
    )?;
    let midturn = truth(opt.value("midturn").unwrap_or(b"false"))
        .ok_or_else(|| Stop::die("usage: --midturn true|false"))?;
    let instructions_sha8 = opt.value("instr-sha8");
    check(
        instructions_sha8.is_none_or(nonce::valid),
        "usage: --instr-sha8 is 8 hex",
    )?;
    let instructions_bytes = opt.value("instr-bytes");
    check(
        instructions_bytes.is_none_or(digits),
        "usage: --instr-bytes is a number",
    )?;
    let idle = match opt.get("idle").and_then(AVal::bytes) {
        None => None,
        Some(b"1") => Some(true),
        Some(b"0") => Some(false),
        Some(w) => Some(truth(w).ok_or_else(|| Stop::die("usage: --idle true|false"))?),
    };
    let idle_gap_s = opt.value("idle-gap-s");
    check(
        idle_gap_s.is_none_or(digits),
        "usage: --idle-gap-s is a number",
    )?;
    let trigger = given("trigger");
    let Some(watch) = rc.watch().map(<[u8]>::to_vec) else {
        return Ok(super::no_watch(&rc));
    };
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let claude = rc.claude().clone();
    let cc_version = opt.value("cc-version");
    let record = Dispatch {
        nonce,
        sid: &sid,
        actor,
        trigger: if one_of(&TRIGGERS, trigger) {
            trigger
        } else {
            b"unknown"
        },
        channel,
        resume_pref,
        midturn,
        idle: idle.or(channel.starts_with(b"mod-").then_some(false)),
        idle_gap_s,
        tags,
        instructions_sha8,
        instructions_bytes,
        cc_version,
        cc_version_src: cc_version.filter(|v| !v.is_empty()).map(|_| "mod"),
        load_id: opt.value("load-id"),
        pid: claude.pid,
        pid_lstart: claude.lstart.as_deref(),
        handoff_ht,
        model: opt.value("model").filter(|m| dispatch::valid_model(m)),
    }
    .record();
    if !dispatch::write(&watch, &sid, nonce, &record)? {
        args::say("REFUSED: nonce-exists");
        return Ok(3);
    }
    let of = |k: &'static str| (k, record.get(k).cloned().unwrap_or(Val::Null));
    let mut row = vec![
        of("nonce"),
        of("trigger"),
        of("agent_id"),
        ("compaction_seq", Val::Null),
        of("channel"),
        of("resume_pref"),
        of("midturn"),
        of("idle"),
        of("idle_gap_s"),
        of("tags"),
        of("instructions_bytes"),
    ];
    let given = ["handoff_ht", "model"].map(of);
    row.extend(given.into_iter().filter(|(_, v)| *v != Val::Null));
    let by = Emit {
        actor: Some(PStr::bytes(actor)),
        ..Emit::default()
    };
    rc.emit_with("dispatch", row, &by);
    args::say("ok");
    Ok(0)
}
