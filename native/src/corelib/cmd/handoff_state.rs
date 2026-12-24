//! `handoff-state --sid S --ht H` (plugin/helper/cmd/handoff-state.pl): one line, and nothing
//! written but the session's once rows:
//!
//! - `none`: nothing is bound to this ht;
//! - `staged <stage> draft=<0|1> finish=<command>`: `none` for a command that cannot be written;
//! - `published <path>`, or `publish-failed <path>` when that file is not in place;
//! - `superseded <nonce>`: a native compaction ran during the turn and nothing was staged.

use crate::args::{self, Stop};
use crate::corelib::handoff_turn::{self, State};
use crate::corelib::util;
use crate::jsonc::PStr;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| handoff_state(&args::bytes_of(argv)))
}

fn handoff_state(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("handoff-state", None, argv)?;
    let rc = args::init_sid("handoff-state", &opt, None)?;
    args::need(&opt, &["ht"])?;
    let ht = opt.value("ht").unwrap_or(b"");
    if !handoff_turn::valid_ht(ht) {
        return Err(Stop::die("usage: --ht is 8 lowercase hex"));
    }
    let Some(dir) = rc.sid_dir() else {
        return Ok(super::no_watch(&rc));
    };
    let line = match handoff_turn::state(&rc, &dir, ht) {
        State::None => b"none".to_vec(),
        State::Published(path) => util::join(&[b"published ", &path]),
        State::PublishFailed(path) => util::join(&[b"publish-failed ", &path]),
        State::Superseded(nonce) => util::join(&[b"superseded ", &nonce]),
        State::Staged {
            stage,
            draft,
            finish,
        } => util::join(&[
            b"staged ",
            &stage,
            if draft { b" draft=1" } else { b" draft=0" },
            b" finish=",
            finish.as_deref().unwrap_or(b"none"),
        ]),
    };
    args::out(&PStr::bytes(&line));
    Ok(0)
}
