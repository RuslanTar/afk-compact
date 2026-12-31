//! postcompact: what the classic PostCompact hook shares with the commands
//! (plugin/helper/lib/postcompact.pm `seat_state`, `_trigger`). The hook's own steps come with the hooks.

use super::rc::{Emit, RunCtx};
use super::transcript_tail::last_prompt_epoch;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::proc::ident::same_start_text;

fn channel(rec: &Val) -> Vec<u8> {
    let c = rec.get("channel").and_then(util::scalar);
    c.map_or(Vec::new(), |c| c.b)
}

/// postcompact::seat_state: which layer had the compaction (`none`, `mod-hook`, `mod-self`,
/// `classic-only`), and for the last one why: `bypass_suspected` when the mod was alive in this
/// process since the last prompt, else `mod_off`.
pub fn seat_state(
    rc: &mut RunCtx,
    rec: Option<&Val>,
    transcript: Option<&[u8]>,
) -> (&'static str, Option<&'static str>) {
    let Some(rec) = rec else {
        return ("none", None);
    };
    match channel(rec).as_slice() {
        b"mod-hook" => return ("mod-hook", None),
        b"mod-self" => return ("mod-self", None),
        _ => {}
    }
    let off = ("classic-only", Some("mod_off"));
    let raw = rc
        .sid_dir()
        .and_then(|d| fs::read_file(&util::join(&[&d, b"/mod-alive.json"]), None));
    let alive = raw.and_then(|raw| jsonc::decode(&raw).ok());
    let Some(alive) = alive.filter(util::is_hash) else {
        return off;
    };
    let own = match rc.envelope(&Emit::default()).pid {
        Val::Null => -1.0,
        pid => util::number_of(Some(&pid)),
    };
    let pid = alive.get("pid").filter(|p| **p != Val::Null);
    if !pid.is_some_and(|p| util::number_of(Some(p)) == own) {
        return off;
    }
    let text = |v: &Val| util::scalar(v).map(|s| String::from_utf8_lossy(&s.b).into_owned());
    let mine = rc.claude().lstart.as_ref().and_then(text);
    let theirs = alive.get("pid_lstart").and_then(text);
    if let (Some(a), Some(b)) = (mine, theirs)
        && !same_start_text(&a, &b)
    {
        return off;
    }
    let seen = util::epoch_of(alive.get("ts"));
    match last_prompt_epoch(transcript) {
        Some(turn) if seen.is_none_or(|t| t < turn - 2.0) => off,
        _ => ("classic-only", Some("bypass_suspected")),
    }
}

/// postcompact::_trigger: what started a compaction: the plugin's own call, the record's word, else
/// the hook payload's (`manual`, `auto`; any other: `unknown`).
pub fn trigger(rec: Option<&Val>, payload: Option<&Val>) -> Val {
    let said = payload.and_then(util::scalar);
    let known = |t: &PStr| {
        let t = t.b.strip_suffix(b"\n").unwrap_or(&t.b);
        matches!(t, b"manual" | b"auto")
    };
    let t = said.filter(known).map_or(jsonc::s("unknown"), Val::Str);
    let Some(rec) = rec else { return t };
    match channel(rec).as_slice() {
        b"mod-self" => jsonc::s("plugin"),
        b"mod-hook" => match rec.get("trigger") {
            None | Some(Val::Null) => t,
            Some(own) => own.clone(),
        },
        _ => t,
    }
}
