//! `status`: what this session's rows and state files say (the blocks of cmd/status.pl `run`): its last
//! compactions, open escalations, the pause of automatic work, the policy, the last hook row.

use super::health::Unfiled;
use super::{Piece, at, digits, ev, glue, is_at, joined, last, text_of, text_or};
use crate::corelib::copies::session_copies;
use crate::corelib::rc::RunCtx;
use crate::corelib::settings_read::num_clamped;
use crate::corelib::summary_form::{native_form, plus_form};
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::timefmt;
use std::collections::HashSet;

/// @ESCALATIONS: the events counted, in the order shown.
const ESCALATIONS: [&str; 27] = [
    "copy_failed",
    "copy_mismatch",
    "copy_late",
    "verdict_mismatch",
    "root_in_git",
    "precompact_marker_orphan",
    "sessionstart_ambiguous",
    "scope_leak",
    "layers_missing",
    "bypass_suspected",
    "mod_off",
    "resume_undelivered",
    "halt",
    "thrash",
    "self_call_hook_ran",
    "keyset_change",
    "order_anomaly",
    "trigger_unknown",
    "version_change",
    "version_hint",
    "compaction_unresolved",
    "lock_stale",
    "watch_error",
    "lane_unknown",
    "config_ambiguous",
    "relaunch_unmatched",
    "jobs_caller_refused",
];

/// The compactions listed.
const LISTED: usize = 5;

/// The `summary form:` line (cmd/status.pl `summary_form_lines`): on native and native-plus only, whether it
/// is on or the rulings pages keep the plugin's own form.
pub fn form_line(rc: &RunCtx) -> Option<PStr> {
    let form = rc.settings.text("summary_form");
    let form = ["native", "native-plus"]
        .into_iter()
        .find(|f| util::is(&form, f))?;
    if plus_form(&rc.settings) {
        return Some(
            "summary form: native-plus (Claude Code's own request, plus one added instruction)"
                .piece(),
        );
    }
    if native_form(&rc.settings) {
        let own = "summary form: native (Claude Code's own; the plugin adds nothing to a compaction request)";
        return Some(own.piece());
    }
    let kept = "but rulings_pages is on and needs the plugin's form";
    Some(format!("summary form: handoff (summary_form is {form}, {kept})").piece())
}

/// The `pointers:` line (cmd/status.pl `summary_form_lines`): how many of the session's saved files hold no
/// summary text, and the transcript that has the newest one's.
pub fn pointer_line(rc: &RunCtx, sid: &[u8]) -> Option<PStr> {
    let mut l = session_copies(rc, sid, "sub", None);
    l.extend(session_copies(rc, sid, "main", None));
    l.retain(|c| c.pointer);
    let paths: Vec<PStr> = l
        .iter()
        .map(|c| text_or(&c.front, "transcript_path", ""))
        .collect();
    let newest = paths.last()?;
    let of: HashSet<_> = paths.iter().map(PStr::key_form).collect();
    let file = if newest.b.is_empty() {
        "".piece()
    } else {
        glue(&[&" ", &util::abbrev_text(newest)])
    };
    let more = match of.len() {
        1 => String::new(),
        n => format!(" and {} more", n - 1),
    };
    let (holds, is) = if l.len() == 1 {
        ("file holds", "summary is")
    } else {
        ("files hold", "summaries are")
    };
    let head = format!(
        "pointers: {} saved {holds} no summary text; the full {is} in Claude Code's transcript",
        l.len()
    );
    Some(glue(&[&head, &file, &more]))
}

/// The `compactions:` block of the rollup rows, their copies joined (rollup::rows, `super::join_copies`).
pub fn compaction_lines(rc: &RunCtx, rolls: &[Val]) -> Vec<PStr> {
    let shown = &rolls[rolls.len().saturating_sub(LISTED)..];
    let fine = |v: &PStr| {
        let b = v.b.strip_suffix(b"\n").unwrap_or(&v.b);
        matches!(b, b"ok" | b"ok-trailer" | b"ok-unclosed" | b"native")
    };
    let bad = |r: &&Val| at(r, "verdict").is_some_and(|v| !fine(&text_of(v)));
    let conflicts = |r: &&Val| util::truthy(r.get("join_conflict"));
    let conflict = match rolls.iter().filter(conflicts).count() {
        0 => String::new(),
        n => format!(" · join_conflict {n}"),
    };
    let mut l = vec![
        format!(
            "compactions: {} in this session; last {} ({} not ok){conflict}:",
            rolls.len(),
            shown.len(),
            shown.iter().filter(bad).count()
        )
        .piece(),
    ];
    l.extend(shown.iter().rev().map(|r| {
        let of = |k: &str| text_or(r, k, "-");
        let kind = if util::truthy(r.get("pointer")) {
            "pointer"
        } else {
            "copy"
        };
        let file = match at(r, "copy_path") {
            Some(p) => {
                let root = rc.root().unwrap_or(b"");
                util::abbrev(&util::join(&[root, b"/", &text_of(p).b]))
            }
            None => text_or(r, "copy", "none"),
        };
        let fields = ["ts", "actor", "seat_state", "trigger", "verdict"].map(of);
        glue(&[
            &"  ",
            &joined(" · ", &fields),
            &format!(" · {kind} "),
            &file,
        ])
    }));
    l
}

/// The `escalations:` line of the mod's rows and the hooks'. A verdict_mismatch by Claude Code's trailer
/// alone (`trailer`) is none; a second summary under one nonce that the classic saver found counts as
/// copy_mismatch, which the mod logs by itself.
pub fn escalation_line(mods: &[Val], classic: &[Val]) -> PStr {
    let by_trailer = |r: &Val| util::truthy(r.get("trailer"));
    let count = |name: &str| {
        let own =
            |r: &&Val| ev(r) == name.as_bytes() && !(name == "verdict_mismatch" && by_trailer(r));
        let second = |r: &&Val| {
            name == "copy_mismatch"
                && is_at(r, "ev", "copy")
                && is_at(r, "result", "mismatch")
                && !is_at(r, "writer", "mod")
                && !by_trailer(r)
        };
        mods.iter().chain(classic).filter(own).count() + classic.iter().filter(second).count()
    };
    let all: Vec<String> = ESCALATIONS
        .iter()
        .map(|e| (e, count(e)))
        .filter(|(_, n)| *n > 0)
        .map(|(e, n)| format!("{e} {n}"))
        .collect();
    if all.is_empty() {
        return "escalations: none".piece();
    }
    format!("escalations: {}", all.join(", ")).piece()
}

/// The `halt:` line. `record`: the session's record of automatic work and how many of its submits count
/// toward the hour (autorec::load, in_hour), None there for an hour after a record that could not be read.
/// Without one, what a version up to 0.1.25 left: halt.json and the mod's `continue` rows.
pub fn halt_line(rc: &RunCtx, mods: &[Val], record: Option<(&Val, Option<usize>)>) -> PStr {
    let now = timefmt::now();
    let old = || {
        let file = util::join(&[&rc.sid_dir()?, b"/halt.json"]);
        jsonc::decode(&fs::read_file(&file, None)?).ok()
    };
    let halt = match record {
        Some((r, _)) => r.get("halt").cloned(),
        None => old(),
    };
    let on = |h: &Val| {
        let set = |k: &str| util::truthy(h.get(k));
        util::is_hash(h) && (record.is_some() || set("active") || set("halted"))
    };
    let halt = halt.filter(on);
    // a waiting resume says when the pause ends by itself, shown while that is ahead
    let resume = record.and_then(|(r, _)| r.get("op"));
    let due = resume
        .filter(|op| halt.is_some() && is_at(op, "kind", "resume"))
        .map(|op| util::number_of(op.get("due")) / 1000.0)
        .filter(|due| *due > now);
    let ends = due.map_or(String::new(), |due| {
        let day = timefmt::day(due);
        let day = if day == timefmt::day(now) {
            String::new()
        } else {
            format!("{day} ")
        };
        format!(", resumes by itself about {day}{}", timefmt::hhmm(due))
    });
    let state = match &halt {
        Some(h) => glue(&[&"on (", &text_or(h, "reason", "unknown"), &")", &ends]),
        None => "off".piece(),
    };
    let sent = |r: &&Val| {
        is_at(r, "ev", "continue")
            && is_at(r, "result", "submitted")
            && now - util::epoch_of(at(r, "ts")).unwrap_or(0.0) <= 3600.0
    };
    let sent = match record {
        Some((_, n)) => n.map_or("unknown".piece(), |n| n.piece()),
        None => mods.iter().filter(sent).count().piece(),
    };
    let key = "max_auto_continues_per_hour";
    let max = match num_clamped(&rc.ctx, &rc.settings, key) {
        Some((n, _)) => n.piece(),
        None => rc.settings.text(key),
    };
    glue(&[
        &"halt: ",
        &state,
        &" · continues this hour: ",
        &sent,
        &" of ",
        &max,
    ])
}

/// The `policy:` line.
pub fn policy_line(mods: &[Val]) -> PStr {
    let Some(p) = last(mods, "policy") else {
        return "policy: no mod row yet".piece();
    };
    let yes = |k: &str| {
        if util::truthy(p.get(k)) { "yes" } else { "no" }
    };
    format!(
        "policy: mods managed only {} · hooks managed only {}",
        yes("mods_managed_only"),
        yes("hooks_managed_only")
    )
    .piece()
}

/// The `last hook row:` line: the greatest time as text.
pub fn last_hook_line(classic: &[Val]) -> PStr {
    let times = classic.iter().map(|r| text_or(r, "ts", ""));
    let newest = times.max_by(|a, b| a.key_form().cmp(&b.key_form()));
    glue(&[
        &"last hook row: ",
        &newest.unwrap_or_else(|| "none".piece()),
    ])
}

/// cmd/status.pl `_unfiled_now`: what `<watch>/<sid>/rulings/unfiled.json` says. `find`: the session's
/// transcript, asked for when the file names none that is there (gsd::transcript_path); `fresh`: the count is
/// not older than the transcript's newest compaction (sessions::count_fresh).
pub fn unfiled(
    rc: &RunCtx,
    find: impl FnOnce() -> Option<Vec<u8>>,
    fresh: impl FnOnce(&Val, Option<&[u8]>) -> bool,
) -> Option<Unfiled> {
    let file = util::join(&[&rc.sid_dir()?, b"/rulings/unfiled.json"]);
    let j = jsonc::decode(&fs::read_file(&file, Some(65536))?).ok()?;
    let own = at(&j, "sid")
        .map(text_of)
        .is_some_and(|s| Some(&s.b[..]) == rc.sid());
    if !own || util::number_of(j.get("v")) != 1.0 {
        return None;
    }
    if j.get("stale") == Some(&Val::Bool(true)) {
        return Some(Unfiled::Stale);
    }
    if j.get("read") != Some(&Val::Bool(true)) {
        return None;
    }
    let named = util::plain_at(&j, "tp").map(|p| p.b);
    let there = named.filter(|p| fs::path(p).is_file()).or_else(find);
    if !fresh(&j, there.as_deref()) {
        return Some(Unfiled::Stale);
    }
    let n = digits(j.get("count")).filter(|p| p.b.len() <= 9)?;
    Some(Unfiled::Count(
        std::str::from_utf8(&n.b).ok()?.parse().ok()?,
    ))
}
